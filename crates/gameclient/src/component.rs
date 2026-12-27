//! `CComponent` (`component.{h,cpp}`) and the component list of
//! `CGameClient`.
//!
//! A component is a [`Component`] trait object stored in a slot of
//! [`Components`]. The game client calls the hooks of all components in
//! the order of `m_vpAll` ([`RENDER_ORDER`]) and the input hooks in the
//! order of `m_vpInput` ([`INPUT_ORDER`]), exactly like the original.
//!
//! What a component reached through `CComponentInterfaces` (the game
//! client, the engine, graphics, sound, ...) is the [`Ctx`] passed to every
//! hook. While one component's hook runs, that component is taken out of
//! its slot, so it uses `self`; every other component is reachable through
//! `ctx.comps`.
//!
//! Components that are purely visual are ported separately: their slots
//! hold a stand-in until a real implementation is installed with
//! [`Components::install`]. Components whose functions other code calls
//! (chat, menus, effects, ...) have a small interface trait here
//! ([`ChatApi`], [`MenusApi`], ...), so any crate can implement them.

use std::any::Any;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use renet_client::input::InputEvent;
use renet_client::{Client, ClientState};
use renet_console::{ConResult, Console};
use renet_game::vmath::Vec2;
use renet_graphics::Graphics;
use renet_protocol::game::NetMsg;
use renet_render::render_tools::RenderTools;
use renet_sound::Sound;
use renet_text::TextRender;

use crate::state::GameState;

/// `IInput::ECursorType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorType {
    None,
    Mouse,
    Joystick,
}

/// `IInput::CTouchFingerState`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchFingerState {
    pub finger: renet_client::TouchFinger,
    pub position: Vec2,
    pub delta: Vec2,
    /// Nanoseconds.
    pub press_time: i64,
}

impl From<&renet_client::TouchFingerState> for TouchFingerState {
    fn from(s: &renet_client::TouchFingerState) -> Self {
        TouchFingerState {
            finger: s.finger,
            position: Vec2::new(s.position.0, s.position.1),
            delta: Vec2::new(s.delta.0, s.delta.1),
            press_time: s.press_time,
        }
    }
}

/// The engine services a component uses besides the engine client
/// (`IGraphics`, `ITextRender`, `ISound`, `CRenderTools`). They are shared
/// with the engine's graphics/sound adapters, so a hook borrows them only
/// for as long as it draws or plays.
pub struct Media {
    pub graphics: Rc<RefCell<Graphics>>,
    /// `None` when the text renderer could not be created (no FreeType
    /// fonts); text drawing is then skipped.
    pub text: Option<Rc<RefCell<TextRender>>>,
    /// Create the text renderer once graphics are initialized (when
    /// `text` is `None`).
    pub create_text: bool,
    pub sound: Rc<RefCell<Sound>>,
    /// `CRenderTools` (after `Init`).
    pub render_tools: RefCell<Option<RenderTools>>,
    /// `CUi` (`GameClient()->Ui()`), shared by the components.
    pub ui: RefCell<renet_ui::Ui>,
    /// Where the engine's graphics (its debug overlay and graphs) find the
    /// text renderer once it exists.
    pub engine_text: Rc<RefCell<Option<Rc<RefCell<TextRender>>>>>,
}

/// Work a console callback queued for the game client: console callbacks
/// only get `&mut Console`, so commands of the game client and its
/// components run as soon as control is back in the game client (right
/// after the console call it made, or at the start of its next callback).
pub enum Deferred {
    /// Runs with the game client's context.
    Ctx(Box<dyn FnOnce(&mut Ctx<'_>)>),
    /// Runs at the top level of the game client, where engine calls that
    /// call back into the game client (`EnterGame`, `Disconnect`, ...) are
    /// possible.
    Top(Box<dyn FnOnce(&mut crate::gameclient::GameClient, &mut Client)>),
}

/// The queue of [`Deferred`] work, shared with the console callbacks.
#[derive(Clone, Default)]
pub struct CmdQueue(pub Rc<RefCell<VecDeque<Deferred>>>);

impl CmdQueue {
    pub fn push_ctx(&self, f: impl FnOnce(&mut Ctx<'_>) + 'static) {
        self.0.borrow_mut().push_back(Deferred::Ctx(Box::new(f)));
    }
    pub fn push_top(
        &self,
        f: impl FnOnce(&mut crate::gameclient::GameClient, &mut Client) + 'static,
    ) {
        self.0.borrow_mut().push_back(Deferred::Top(Box::new(f)));
    }
    pub(crate) fn pop(&self) -> Option<Deferred> {
        self.0.borrow_mut().pop_front()
    }
    pub(crate) fn push_front(&self, d: Deferred) {
        self.0.borrow_mut().push_front(d);
    }
    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }
}

/// What a component hook can reach: the engine client (`IClient`, and
/// through it the console, config, storage, demo player/recorders, server
/// browser, friends, ...), the game client's state, the other components
/// and the media services.
pub struct Ctx<'a> {
    pub client: &'a mut Client,
    pub gs: &'a mut GameState,
    pub comps: &'a mut Components,
    pub media: &'a Media,
    pub cmds: &'a CmdQueue,
}

impl Ctx<'_> {
    /// `g_Config`.
    pub fn config(&self) -> &renet_console::Config {
        self.client.config()
    }
    /// `g_Config.m_ClDummy` as an index.
    pub fn dummy(&self) -> usize {
        self.client.cl_dummy()
    }

    /// `Console()->Register(...)` for a command that runs with the game
    /// client's context: `parse` runs inside the console (with its config
    /// and the arguments) and returns the work to do, if any.
    pub fn register(
        &mut self,
        name: &str,
        params: &str,
        flags: i32,
        help: &str,
        parse: impl Fn(&mut Console, &ConResult) -> Option<Box<dyn FnOnce(&mut Ctx<'_>)>> + 'static,
    ) {
        let q = self.cmds.clone();
        self.client.console.register(
            name,
            params,
            flags,
            Rc::new(move |c, r| {
                if let Some(f) = parse(c, r) {
                    q.0.borrow_mut().push_back(Deferred::Ctx(f));
                }
            }),
            help,
        );
    }

    /// `Console()->Chain(name, cb)` where the callback looks at the
    /// command before the chained command runs; the returned closure runs
    /// with the context afterwards.
    pub fn chain_before(
        &mut self,
        name: &str,
        before: impl Fn(&mut Console, &ConResult) -> Option<Box<dyn FnOnce(&mut Ctx<'_>)>> + 'static,
    ) {
        let q = self.cmds.clone();
        self.client.console.chain(
            name,
            Rc::new(move |c, r, next| {
                let f = before(c, r);
                next(c, r);
                if let Some(f) = f {
                    q.0.borrow_mut().push_back(Deferred::Ctx(f));
                }
            }),
        );
    }

    /// `Console()->Chain(...)`: the original callback runs first (inside the
    /// console), then `after` decides what to queue.
    pub fn chain(
        &mut self,
        name: &str,
        after: impl Fn(&mut Console, &ConResult) -> Option<Box<dyn FnOnce(&mut Ctx<'_>)>> + 'static,
    ) {
        let q = self.cmds.clone();
        self.client.console.chain(
            name,
            Rc::new(move |c, r, next| {
                next(c, r);
                if let Some(f) = after(c, r) {
                    q.0.borrow_mut().push_back(Deferred::Ctx(f));
                }
            }),
        );
    }

    /// Runs the queued context work until the queue is empty or top-level
    /// work comes next (which stays queued for the game client).
    pub fn run_pending(&mut self) {
        while let Some(d) = self.cmds.pop() {
            match d {
                Deferred::Ctx(f) => f(self),
                d @ Deferred::Top(_) => {
                    self.cmds.push_front(d);
                    break;
                }
            }
        }
    }

    /// `CComponentInterfaces::LocalTime()`.
    pub fn local_time(&self) -> f32 {
        if let Some(t) = renet_video::current_local_time() {
            return t;
        }
        self.client.local_time()
    }

    /// `CComponentInterfaces::Time()`.
    pub fn time(&self) -> i64 {
        if let Some(t) = renet_video::current_time() {
            return t;
        }
        renet_net::time::time_get()
    }
}

/// `CComponent`. All hooks have the original's empty defaults.
pub trait Component: Any {
    /// `Sizeof()` (sent in the checksum).
    fn sizeof(&self) -> usize {
        std::mem::size_of_val(self)
    }
    fn on_state_change(&mut self, _ctx: &mut Ctx<'_>, _new: ClientState, _old: ClientState) {}
    fn on_console_init(&mut self, _ctx: &mut Ctx<'_>) {}
    fn on_init(&mut self, _ctx: &mut Ctx<'_>) {}
    fn on_shutdown(&mut self, _ctx: &mut Ctx<'_>) {}
    fn on_reset(&mut self, _ctx: &mut Ctx<'_>) {}
    fn on_window_resize(&mut self, _ctx: &mut Ctx<'_>) {}
    fn on_update(&mut self, _ctx: &mut Ctx<'_>) {}
    fn on_render(&mut self, _ctx: &mut Ctx<'_>) {}
    fn on_new_snapshot(&mut self, _ctx: &mut Ctx<'_>) {}
    fn on_release(&mut self, _ctx: &mut Ctx<'_>) {}
    fn on_map_load(&mut self, _ctx: &mut Ctx<'_>) {}
    /// `OnMessage(Msg, pRawMsg)`: the (translated) 0.6 game message.
    fn on_message(&mut self, _ctx: &mut Ctx<'_>, _msg: &NetMsg) {}
    fn on_cursor_move(&mut self, _ctx: &mut Ctx<'_>, _x: f32, _y: f32, _ty: CursorType) -> bool {
        false
    }
    fn on_input(&mut self, _ctx: &mut Ctx<'_>, _event: &InputEvent) -> bool {
        false
    }
    fn on_touch_state(&mut self, _ctx: &mut Ctx<'_>, _states: &mut Vec<TouchFingerState>) -> bool {
        false
    }
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// Implements the `as_any` boilerplate of [`Component`].
#[macro_export]
macro_rules! component_any {
    () => {
        fn as_any(&self) -> &dyn ::std::any::Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn ::std::any::Any {
            self
        }
    };
}

/// What other code calls on `CChat`.
pub trait ChatApi: Component {
    /// `AddLine(ClientId, Team, pLine)`.
    fn add_line(&mut self, ctx: &mut Ctx<'_>, client_id: i32, team: i32, line: &str);
    /// `Echo(pString)`.
    fn echo(&mut self, ctx: &mut Ctx<'_>, line: &str) {
        self.add_line(ctx, crate::components::chat::CLIENT_MSG, 0, line);
    }
    /// `SendChat(Team, pLine)`.
    fn send_chat(&mut self, ctx: &mut Ctx<'_>, team: i32, line: &str);
    /// `IsActive()`.
    fn is_active(&self) -> bool {
        false
    }
    /// Closes open chat input on external coordinate shift.
    fn close_from_move(&mut self, _ctx: &mut Ctx<'_>) {}
}

/// What other code calls on `CMenus`.
pub trait MenusApi: Component {
    fn is_init(&self) -> bool;
    fn is_active(&self) -> bool;
    fn can_display_warning(&self) -> bool;
    fn set_active(&mut self, ctx: &mut Ctx<'_>, active: bool);
    /// Clears cached preview lists in the Assets settings tab.
    fn clear_asset_preview_lists(&mut self, _gfx: &mut renet_graphics::Graphics) {}
    /// Updates menu background music playback state.
    fn update_music_state(&mut self, _ctx: &mut Ctx<'_>) {}
    /// `RenderLoading(pCaption, pContent, IncreaseCounter)`.
    fn render_loading(
        &mut self,
        _ctx: &mut Ctx<'_>,
        _caption: &str,
        _content: &str,
        _increase: i32,
    ) {
    }
    fn finish_loading(&mut self, _ctx: &mut Ctx<'_>) {}
    /// `PopupWarning(pTopic, pBody, pButton, Duration)`.
    fn popup_warning(
        &mut self,
        ctx: &mut Ctx<'_>,
        topic: &str,
        body: &str,
        button: &str,
        duration_ns: i64,
    );
    /// `PopupMessage(pTitle, pMessage, pButtonLabel)`.
    fn popup_message(&mut self, _ctx: &mut Ctx<'_>, _title: &str, _message: &str, _button: &str) {}
}

/// What other code calls on `CEffects` (and, through it, `CDamageInd` and
/// `CParticles`).
pub trait EffectsApi: Component {
    fn air_jump(&mut self, _ctx: &mut Ctx<'_>, _pos: Vec2, _alpha: f32, _volume: f32) {}
    fn damage_indicator(&mut self, _ctx: &mut Ctx<'_>, _pos: Vec2, _dir: Vec2, _alpha: f32) {}
    fn explosion(&mut self, _ctx: &mut Ctx<'_>, _pos: Vec2, _alpha: f32) {}
    fn hammer_hit(&mut self, _ctx: &mut Ctx<'_>, _pos: Vec2, _alpha: f32, _volume: f32) {}
    fn confetti(&mut self, _ctx: &mut Ctx<'_>, _pos: Vec2, _alpha: f32) {}
    fn player_spawn(&mut self, _ctx: &mut Ctx<'_>, _pos: Vec2, _alpha: f32, _volume: f32) {}
    fn player_death(&mut self, _ctx: &mut Ctx<'_>, _pos: Vec2, _client_id: i32, _alpha: f32) {}
    fn skid_trail(
        &mut self,
        _ctx: &mut Ctx<'_>,
        _pos: Vec2,
        _vel: Vec2,
        _direction: i32,
        _alpha: f32,
        _volume: f32,
    ) {
    }
    fn powerup_shine(&mut self, _ctx: &mut Ctx<'_>, _pos: Vec2, _size: Vec2, _alpha: f32) {}
    fn freezing_flakes(&mut self, _ctx: &mut Ctx<'_>, _pos: Vec2, _size: Vec2, _alpha: f32) {}
    fn sparkle_trail(&mut self, _ctx: &mut Ctx<'_>, _pos: Vec2, _alpha: f32) {}
    fn smoke_trail(
        &mut self,
        _ctx: &mut Ctx<'_>,
        _pos: Vec2,
        _vel: Vec2,
        _alpha: f32,
        _time_passed: f32,
    ) {
    }
    fn bullet_trail(&mut self, _ctx: &mut Ctx<'_>, _pos: Vec2, _alpha: f32, _time_passed: f32) {}
}

/// What other code calls on `CGameConsole`.
pub trait GameConsoleApi: Component {
    fn force_update_remote_completion_suggestions(&mut self, _ctx: &mut Ctx<'_>) {}
    fn require_username(&mut self, _ctx: &mut Ctx<'_>, _username_req: bool) {}
    /// `PrintLine(CONSOLETYPE_REMOTE, pLine)`.
    fn print_remote_line(&mut self, _ctx: &mut Ctx<'_>, _line: &str) {}
    /// `Toggle(Type)`.
    fn toggle_console(&mut self, _ctx: &mut Ctx<'_>, _ty: i32) {}
    fn is_active(&self) -> bool {
        false
    }
}

/// `IsActive()` of a visual component (`CScoreboard`, `CSpectator`, ...).
pub trait ActiveApi: Component {
    fn is_active(&self) -> bool {
        false
    }
}

/// What other code calls on `CKeyBinder`.
pub trait KeyBinderApi: Component {
    fn has_pending_key_reader(&self) -> bool {
        false
    }
    /// `IsActive`.
    fn is_active(&self) -> bool {
        false
    }
    /// `AbortPendingKey`.
    fn abort_pending_key(&mut self) -> bool {
        false
    }
    /// `DoKeyReader`.
    fn do_key_reader(
        &mut self,
        _ui: &mut renet_ui::UiCtx<'_>,
        _reader_button: &renet_ui::ButtonContainer,
        _clear_button: &renet_ui::ButtonContainer,
        _rect: &renet_ui::UiRect,
        current_bind: renet_console::binds::BindSlot,
        _activate: bool,
    ) -> crate::components::key_binder::KeyReaderResult {
        crate::components::key_binder::KeyReaderResult {
            bind: current_bind,
            aborted: false,
        }
    }
}

/// What other code calls on `CBroadcast`.
pub trait BroadcastApi: Component {
    /// `DoBroadcast(pText)` (client-side broadcast).
    fn do_broadcast(&mut self, _ctx: &mut Ctx<'_>, _text: &str) {}
}

/// A slot of the component list.
pub type Slot<T> = Option<Box<T>>;

macro_rules! components {
    (
        concrete { $($cid:ident => $cfield:ident : $cty:ty),* $(,)? }
        dynamic { $($did:ident => $dfield:ident : $dty:ty = $ddefault:expr),* $(,)? }
    ) => {
        /// The identity of each component (one per member of `m_vpAll`).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum ComponentId { $($cid,)* $($did,)* }

        /// The components of the game client. Each slot is `None` only
        /// while that component's hook runs.
        pub struct Components {
            $(pub $cfield: Slot<$cty>,)*
            $(pub $dfield: Slot<$dty>,)*
        }

        impl Components {
            /// All components with their default implementations.
            pub fn new() -> Self {
                Components {
                    $($cfield: Some(Box::new(<$cty>::default())),)*
                    $($dfield: Some($ddefault),)*
                }
            }

            /// Calls `f` with the component `id` taken out of its slot.
            pub fn with<R>(
                &mut self,
                id: ComponentId,
                f: impl FnOnce(&mut dyn Component, &mut Components) -> R,
            ) -> R {
                match id {
                    $(ComponentId::$cid => {
                        let mut c = self.$cfield.take().expect(concat!(stringify!($cfield), " is busy"));
                        let r = f(&mut *c, self);
                        self.$cfield = Some(c);
                        r
                    })*
                    $(ComponentId::$did => {
                        let mut c = self.$dfield.take().expect(concat!(stringify!($dfield), " is busy"));
                        let r = f(&mut *c, self);
                        self.$dfield = Some(c);
                        r
                    })*
                }
            }

            $(
                pub fn $cfield(&mut self) -> &mut $cty {
                    self.$cfield.as_deref_mut().expect(concat!(stringify!($cfield), " is busy"))
                }
            )*
            $(
                pub fn $dfield(&mut self) -> &mut $dty {
                    self.$dfield.as_deref_mut().expect(concat!(stringify!($dfield), " is busy"))
                }
            )*
        }
    };
}

use crate::components::*;

components! {
    concrete {
        Skins => skins: skins::Skins,
        Skins7 => skins7: skins7::Skins7,
        CountryFlags => country_flags: countryflags::CountryFlags,
        MapImages => map_images: map_images::MapImages,
        Binds => binds: binds::Binds,
        BindsSpecial => binds_special: binds::BindsSpecial,
        Controls => controls: controls::Controls,
        Camera => camera: camera::Camera,
        MultiView => multi_view: multiview::MultiView,
        Sounds => sounds: sounds::Sounds,
        Voting => voting: voting::Voting,
        RaceDemo => race_demo: race_demo::RaceDemo,
        MapSounds => map_sounds: mapsounds::MapSoundsComponent,
        Censor => censor: censor::Censor,
        Ghost => ghost: ghost::Ghost,
        Emoticon => emoticon: emoticon::Emoticon,
        BindWheel => bind_wheel: bindwheel::BindWheel,
        Scoreboard => scoreboard: scoreboard::Scoreboard,
        Statboard => statboard: statboard::Statboard,
        MenuBackground => menu_background: background::MenuBackground,
        ImportantAlert => important_alert: important_alert::ImportantAlert,
        TouchControls => touch_controls: touch_controls::TouchControls,
    }
    dynamic {
        Effects => effects: dyn EffectsApi = Box::new(effects::Effects::new()),
        Particles => particles: dyn Component = Box::new(particles::Particles::new()),
        Background => background: dyn Component = Box::new(crate::components::background::Background::new()),
        MapLayersBackground => map_layers_background: dyn Component = Box::new(map_layers::MapLayers::new(renet_render::RenderType::Background, true)),
        ParticlesTrail => particles_trail: dyn Component = Box::new(particles::RenderGroup(particles::GROUP_PROJECTILE_TRAIL)),
        ParticlesTrailExtra => particles_trail_extra: dyn Component = Box::new(particles::RenderGroup(particles::GROUP_TRAIL_EXTRA)),
        Items => items: dyn Component = Box::new(items::Items::new()),
        Players => players: dyn Component = Box::new(players::Players::new()),
        MapLayersForeground => map_layers_foreground: dyn Component = Box::new(map_layers::MapLayers::new(renet_render::RenderType::Foreground, true)),
        ParticlesExplosions => particles_explosions: dyn Component = Box::new(particles::RenderGroup(particles::GROUP_EXPLOSIONS)),
        NamePlates => name_plates: dyn Component = Box::new(nameplates::NamePlates::new()),
        ParticlesExtra => particles_extra: dyn Component = Box::new(particles::RenderGroup(particles::GROUP_EXTRA)),
        ParticlesGeneral => particles_general: dyn Component = Box::new(particles::RenderGroup(particles::GROUP_GENERAL)),
        FreezeBars => freeze_bars: dyn Component = Box::new(freezebars::FreezeBars::new()),
        DamageInd => damage_ind: dyn Component = Box::new(damageind::DamageInd::new()),
        Hud => hud: dyn Component = Box::new(crate::components::hud::Hud::new()),
        Spectator => spectator: dyn ActiveApi = Box::new(crate::components::spectator::Spectator::new()),
        InfoMessages => info_messages: dyn Component = Box::new(crate::components::infomessages::InfoMessages::new()),
        Chat => chat: dyn ChatApi = Box::new(chat::HeadlessChat::default()),
        Broadcast => broadcast: dyn BroadcastApi = Box::new(crate::components::broadcast::Broadcast::new()),
        DebugHud => debug_hud: dyn Component = Box::new(crate::components::debughud::DebugHud::new()),
        Motd => motd: dyn ActiveApi = Box::new(crate::components::motd::Motd::new()),
        Menus => menus: dyn MenusApi = Box::new(crate::components::menus::Menus::new()),
        KeyBinder => key_binder: dyn KeyBinderApi = Box::new(crate::components::key_binder::KeyBinder::default()),
        GameConsole => game_console: dyn GameConsoleApi = Box::new(crate::components::console::GameConsole::new()),
    }
}

impl Default for Components {
    fn default() -> Self {
        Self::new()
    }
}

/// `m_vpAll`: the order of every hook (render order).
pub const RENDER_ORDER: [ComponentId; 47] = {
    use ComponentId::*;
    [
        Skins,
        Skins7,
        CountryFlags,
        MapImages,
        Effects, // doesn't render anything, just updates effects
        Binds,
        BindsSpecial,
        Controls,
        Camera,
        MultiView,
        Sounds,
        Voting,
        Particles, // doesn't render anything, just updates all the particles
        RaceDemo,
        MapSounds,
        Censor,
        Background, // render instead of m_MapLayersBackground when g_Config.m_ClOverlayEntities == 100
        MapLayersBackground, // first to render
        ParticlesTrail,
        ParticlesTrailExtra,
        Items,
        Ghost,
        Players,
        MapLayersForeground,
        ParticlesExplosions,
        NamePlates,
        ParticlesExtra,
        ParticlesGeneral,
        FreezeBars,
        DamageInd,
        Hud,
        Spectator,
        Emoticon,
        BindWheel,
        InfoMessages,
        Chat,
        Broadcast,
        ImportantAlert,
        DebugHud,
        TouchControls,
        Scoreboard,
        Statboard,
        Motd,
        Menus,
        KeyBinder,
        GameConsole,
        MenuBackground,
    ]
};

/// `m_vpInput`: the input stack.
pub const INPUT_ORDER: [ComponentId; 14] = {
    use ComponentId::*;
    [
        KeyBinder, // this will take over all input when we want to bind a key
        BindsSpecial,
        GameConsole,
        Chat, // chat has higher prio, due to that you can quit it by pressing esc
        Scoreboard,
        Motd, // for pressing esc to remove it
        Spectator,
        Emoticon,
        BindWheel,
        ImportantAlert,
        Menus,
        Controls,
        TouchControls,
        Binds,
    ]
};

impl Components {
    /// Replaces the component in slot `id` (e.g. a visual component ported
    /// in another crate). The slot's type must match: concrete slots take
    /// their own type, interface slots take any implementation.
    pub fn install_dyn(
        &mut self,
        id: ComponentId,
        component: Box<dyn Component>,
    ) -> Result<(), Box<dyn Component>> {
        use ComponentId::*;
        let slot: &mut Slot<dyn Component> = match id {
            Particles => &mut self.particles,
            Background => &mut self.background,
            MapLayersBackground => &mut self.map_layers_background,
            ParticlesTrail => &mut self.particles_trail,
            ParticlesTrailExtra => &mut self.particles_trail_extra,
            Items => &mut self.items,
            Players => &mut self.players,
            MapLayersForeground => &mut self.map_layers_foreground,
            ParticlesExplosions => &mut self.particles_explosions,
            NamePlates => &mut self.name_plates,
            ParticlesExtra => &mut self.particles_extra,
            ParticlesGeneral => &mut self.particles_general,
            FreezeBars => &mut self.freeze_bars,
            DamageInd => &mut self.damage_ind,
            Hud => &mut self.hud,
            InfoMessages => &mut self.info_messages,
            DebugHud => &mut self.debug_hud,
            _ => return Err(component),
        };
        *slot = Some(component);
        Ok(())
    }

    /// Typed access to any component (`None` while it is busy or when the
    /// slot holds another type).
    pub fn get<T: Component>(&mut self, id: ComponentId) -> Option<&mut T> {
        self.peek_mut(id)?.as_any_mut().downcast_mut::<T>()
    }

    fn peek_mut(&mut self, id: ComponentId) -> Option<&mut dyn Component> {
        use ComponentId::*;
        macro_rules! s {
            ($f:ident) => {
                self.$f.as_deref_mut().map(|c| c as &mut dyn Component)
            };
        }
        match id {
            Skins => s!(skins),
            Skins7 => s!(skins7),
            CountryFlags => s!(country_flags),
            MapImages => s!(map_images),
            Binds => s!(binds),
            BindsSpecial => s!(binds_special),
            Controls => s!(controls),
            Camera => s!(camera),
            MultiView => s!(multi_view),
            Sounds => s!(sounds),
            Voting => s!(voting),
            RaceDemo => s!(race_demo),
            MapSounds => s!(map_sounds),
            Censor => s!(censor),
            Ghost => s!(ghost),
            Emoticon => s!(emoticon),
            BindWheel => s!(bind_wheel),
            ImportantAlert => s!(important_alert),
            Effects => s!(effects),
            Particles => s!(particles),
            Background => s!(background),
            MapLayersBackground => s!(map_layers_background),
            ParticlesTrail => s!(particles_trail),
            ParticlesTrailExtra => s!(particles_trail_extra),
            Items => s!(items),
            Players => s!(players),
            MapLayersForeground => s!(map_layers_foreground),
            ParticlesExplosions => s!(particles_explosions),
            NamePlates => s!(name_plates),
            ParticlesExtra => s!(particles_extra),
            ParticlesGeneral => s!(particles_general),
            FreezeBars => s!(freeze_bars),
            DamageInd => s!(damage_ind),
            Hud => s!(hud),
            Spectator => s!(spectator),
            InfoMessages => s!(info_messages),
            Chat => s!(chat),
            Broadcast => s!(broadcast),
            DebugHud => s!(debug_hud),
            TouchControls => s!(touch_controls),
            Scoreboard => s!(scoreboard),
            Statboard => s!(statboard),
            Motd => s!(motd),
            Menus => s!(menus),
            KeyBinder => s!(key_binder),
            GameConsole => s!(game_console),
            MenuBackground => s!(menu_background),
        }
    }
}

impl Ctx<'_> {
    /// Runs `f` on component `id` with a context whose `comps` are the
    /// other components.
    pub fn with_component<R>(
        &mut self,
        id: ComponentId,
        f: impl FnOnce(&mut dyn Component, &mut Ctx<'_>) -> R,
    ) -> R {
        let client = &mut *self.client;
        let gs = &mut *self.gs;
        let media = self.media;
        let cmds = self.cmds;
        self.comps.with(id, |c, comps| {
            let mut ctx = Ctx {
                client,
                gs,
                comps,
                media,
                cmds,
            };
            f(c, &mut ctx)
        })
    }

    /// Calls a hook on every component in [`RENDER_ORDER`].
    pub fn for_all(&mut self, mut f: impl FnMut(&mut dyn Component, &mut Ctx<'_>)) {
        for id in RENDER_ORDER {
            self.with_component(id, &mut f);
            self.run_pending();
        }
    }

    /// Calls a hook with each component's identifier in [`RENDER_ORDER`].
    pub fn for_all_with_id(
        &mut self,
        mut f: impl FnMut(ComponentId, &mut dyn Component, &mut Ctx<'_>),
    ) {
        for id in RENDER_ORDER {
            self.with_component(id, |c, cx| f(id, c, cx));
            self.run_pending();
        }
    }
}

/// Runs `f` with one interface slot taken out, e.g.
/// `with_slot!(ctx, chat, |c, ctx| c.add_line(ctx, -1, 0, "x"))`.
#[macro_export]
macro_rules! with_slot {
    ($ctx:expr, $field:ident, |$c:ident, $cx:ident| $body:expr) => {{
        let __ctx: &mut $crate::component::Ctx<'_> = $ctx;
        let mut __c = __ctx
            .comps
            .$field
            .take()
            .expect(concat!(stringify!($field), " is busy"));
        let __r = {
            let $c = &mut *__c;
            let $cx = &mut *__ctx;
            $body
        };
        __ctx.comps.$field = Some(__c);
        __r
    }};
}
