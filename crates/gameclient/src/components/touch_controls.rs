//! `CTouchControls` (game/client/components/touch_controls.cpp): the
//! on-screen touch buttons, virtual joysticks and direct touch input, plus
//! the button-placement model used by the touch controls editor in the
//! ingame menu.
//!
//! Buttons own their behavior as a [`BehaviorKind`] (the original's
//! `CTouchButtonBehavior` subclasses). The pointers the original keeps
//! between buttons and the component (`m_pTouchControls`,
//! `m_pSelectedButton`, ...) are indices or explicit parameters here.

use renet_client::{ClientState, TouchFinger, Warning};
use renet_console::CLIENT_ID_UNSPECIFIED;
use renet_engine::parse_json;
use renet_engine::serde_json::{self, Map, Value};
use renet_engine::storage::{IOFLAG_WRITE, TYPE_ALL, TYPE_SAVE};
use renet_game::vmath::{Vec2, distance, length, normalize, normalize_pre_length};
use renet_graphics::{ColorRgba, Corners};
use renet_text::{
    FontPreset, TEXT_RENDER_FLAG_NO_X_BEARING, TEXT_RENDER_FLAG_NO_Y_BEARING,
    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH, TEXTALIGN_MC,
};
use renet_ui::{LabelProperties, UiRect};

use crate::component::{Component, Ctx, TouchFingerState};
use crate::components::camera::CameraEnv;
use crate::components::controls::{Controls, MouseInputType};
use crate::localization::localize;

pub const BUTTON_SIZE_SCALE: i32 = 1_000_000;
pub const BUTTON_SIZE_MINIMUM: i32 = 50_000;
pub const BUTTON_SIZE_MAXIMUM: i32 = 500_000;

const LONG_TOUCH_DURATION: i64 = 500_000_000;
const BIND_REPEAT_INITIAL_DELAY: i64 = 250_000_000;
const BIND_REPEAT_RATE: i64 = 1_000_000_000 / 15;

const CONFIGURATION_FILENAME: &str = "touch_controls.json";

pub const ACTION_AIM: usize = 0;
pub const ACTION_FIRE: usize = 1;
pub const ACTION_HOOK: usize = 2;
pub const NUM_ACTIONS: usize = 3;

const ACTION_NAMES: [&str; 3] = ["Aim", "Fire", "Hook"];
const ACTION_SWAP_NAMES: [&str; 3] = ["", "Active: Fire", "Active: Hook"];
const ACTION_COMMANDS: [&str; 3] = ["", "+fire", "+hook"];

/// `time_get_nanoseconds()`.
fn now_ns() -> i64 {
    crate::components::menus::time_get_nanoseconds()
}

fn log_error(line: &str) {
    renet_client::logger::error("touch_controls", line);
}

/// `EDirectTouchIngameMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectTouchIngameMode {
    Disabled,
    Action,
    Aim,
    AimRelative,
    Fire,
    Hook,
}

impl DirectTouchIngameMode {
    pub const ALL: [DirectTouchIngameMode; 6] = [
        Self::Disabled,
        Self::Action,
        Self::Aim,
        Self::AimRelative,
        Self::Fire,
        Self::Hook,
    ];
}

/// `DIRECT_TOUCH_INGAME_MODE_NAMES`.
pub const DIRECT_TOUCH_INGAME_MODE_NAMES: [&str; 6] =
    ["disabled", "action", "aim", "aim-relative", "fire", "hook"];

/// `EDirectTouchSpectateMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectTouchSpectateMode {
    Disabled,
    Aim,
}

impl DirectTouchSpectateMode {
    pub const ALL: [DirectTouchSpectateMode; 2] = [Self::Disabled, Self::Aim];
}

/// `DIRECT_TOUCH_SPECTATE_MODE_NAMES`.
pub const DIRECT_TOUCH_SPECTATE_MODE_NAMES: [&str; 2] = ["disabled", "aim"];

/// `EButtonVisibility` (as indices).
pub mod visibility {
    pub const INGAME: usize = 0;
    pub const ZOOM_ALLOWED: usize = 1;
    pub const VOTE_ACTIVE: usize = 2;
    pub const DUMMY_ALLOWED: usize = 3;
    pub const DUMMY_CONNECTED: usize = 4;
    pub const RCON_AUTHED: usize = 5;
    pub const DEMO_PLAYER: usize = 6;
    pub const EXTRA_MENU_1: usize = 7;
    pub const EXTRA_MENU_5: usize = 11;
    pub const NUM_VISIBILITIES: usize = 12;
}
use visibility::NUM_VISIBILITIES;

/// `m_aVisibilityFunctions[...].m_pId`.
pub const VISIBILITY_IDS: [&str; NUM_VISIBILITIES] = [
    "ingame",
    "zoom-allowed",
    "vote-active",
    "dummy-allowed",
    "dummy-connected",
    "rcon-authed",
    "demo-player",
    "extra-menu",
    "extra-menu-2",
    "extra-menu-3",
    "extra-menu-4",
    "extra-menu-5",
];

/// `MAX_EXTRA_MENU_NUMBER`.
pub const MAX_EXTRA_MENU_NUMBER: i32 =
    (visibility::EXTRA_MENU_5 - visibility::EXTRA_MENU_1 + 1) as i32;

/// `EButtonShape`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonShape {
    Rect,
    Circle,
}

impl ButtonShape {
    pub const ALL: [ButtonShape; 2] = [Self::Rect, Self::Circle];
}

/// `SHAPE_NAMES`.
pub const SHAPE_NAMES: [&str; 2] = ["rect", "circle"];

/// `CButtonLabel::EType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelType {
    Plain,
    Localized,
    Icon,
}

impl LabelType {
    pub const ALL: [LabelType; 3] = [Self::Plain, Self::Localized, Self::Icon];
}

/// `LABEL_TYPE_NAMES`.
pub const LABEL_TYPE_NAMES: [&str; 3] = ["plain", "localized", "icon"];

fn parse_label_type(s: &str) -> Option<LabelType> {
    LABEL_TYPE_NAMES
        .iter()
        .position(|n| *n == s)
        .map(|i| LabelType::ALL[i])
}

/// `CButtonLabel`.
#[derive(Clone, Debug, PartialEq)]
pub struct ButtonLabel {
    pub ty: LabelType,
    pub label: String,
}

/// `CUnitRect`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnitRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl UnitRect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        UnitRect { x, y, w, h }
    }

    /// `Distance`.
    pub fn distance(&self, other: &UnitRect) -> f32 {
        let dx = other.x as f32 + other.w as f32 / 2.0 - self.x as f32 - self.w as f32 / 2.0;
        let dy = other.y as f32 + other.h as f32 / 2.0 - self.y as f32 - self.h as f32 / 2.0;
        let s = BUTTON_SIZE_SCALE as f32;
        length(Vec2::new(dx / s, dy / s))
    }

    /// `IsOverlap`.
    pub fn is_overlap(&self, other: &UnitRect) -> bool {
        (self.x < other.x + other.w)
            && (self.x + self.w > other.x)
            && (self.y < other.y + other.h)
            && (self.y + self.h > other.y)
    }
}

/// `CButtonVisibility`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonVisibility {
    pub ty: usize,
    pub parity: bool,
}

/// `CBindToggleTouchButtonBehavior::CCommand`.
#[derive(Clone, Debug, PartialEq)]
pub struct BindCommand {
    pub label: String,
    pub label_type: LabelType,
    pub command: String,
}

impl Default for BindCommand {
    fn default() -> Self {
        BindCommand {
            label: String::new(),
            label_type: LabelType::Plain,
            command: String::new(),
        }
    }
}

/// The joystick behaviors (`CJoystick*TouchButtonBehavior`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoystickKind {
    Action,
    Aim,
    AimRelative,
    Fire,
    Hook,
}

/// The `CTouchButtonBehavior` subclasses with their own state.
#[derive(Clone, Debug)]
pub enum BehaviorKind {
    IngameMenu,
    ExtraMenu {
        /// `m_Number` (0-based).
        number: i32,
        label: String,
    },
    Emoticon,
    Spectate,
    SwapAction {
        active_action: usize,
    },
    UseAction {
        active_action: usize,
    },
    Joystick {
        kind: JoystickKind,
        active_action: usize,
    },
    Bind {
        label: String,
        label_type: LabelType,
        command: String,
        repeating: bool,
        last_update_time: i64,
        accumulated_repeating_time: i64,
    },
    BindToggle {
        commands: Vec<BindCommand>,
        active_command_index: usize,
    },
}

/// `CPredefinedTouchButtonBehavior::BEHAVIOR_TYPE` etc.
pub const BEHAVIOR_TYPE_PREDEFINED: &str = "predefined";
pub const BEHAVIOR_TYPE_BIND: &str = "bind";
pub const BEHAVIOR_TYPE_BIND_TOGGLE: &str = "bind-toggle";

/// The predefined behavior IDs, in the order of the factory table.
pub const PREDEFINED_IDS: [&str; 11] = [
    "ingame-menu",
    "extra-menu",
    "emoticon",
    "spectate",
    "swap-action",
    "use-action",
    "joystick-action",
    "joystick-aim",
    "joystick-aim-relative",
    "joystick-fire",
    "joystick-hook",
];

impl BehaviorKind {
    /// `CExtraMenuTouchButtonBehavior(Number)`.
    pub fn extra_menu(number: i32) -> Self {
        let label = if number == 0 {
            "\u{f0c9}".to_owned()
        } else {
            format!("\u{f0c9}{}", number + 1)
        };
        BehaviorKind::ExtraMenu { number, label }
    }

    /// `CBindTouchButtonBehavior(pLabel, LabelType, pCommand)`.
    pub fn bind(label: &str, label_type: LabelType, command: &str) -> Self {
        BehaviorKind::Bind {
            label: label.to_owned(),
            label_type,
            command: command.to_owned(),
            repeating: false,
            last_update_time: 0,
            accumulated_repeating_time: 0,
        }
    }

    /// `CBindToggleTouchButtonBehavior(vCommands)`.
    pub fn bind_toggle(commands: Vec<BindCommand>) -> Self {
        BehaviorKind::BindToggle {
            commands,
            active_command_index: 0,
        }
    }

    /// A predefined behavior without parameters (all but `extra-menu`).
    pub fn predefined(id: &str) -> Option<Self> {
        Some(match id {
            "ingame-menu" => BehaviorKind::IngameMenu,
            "extra-menu" => Self::extra_menu(0),
            "emoticon" => BehaviorKind::Emoticon,
            "spectate" => BehaviorKind::Spectate,
            "swap-action" => BehaviorKind::SwapAction {
                active_action: NUM_ACTIONS,
            },
            "use-action" => BehaviorKind::UseAction {
                active_action: NUM_ACTIONS,
            },
            "joystick-action" => Self::joystick(JoystickKind::Action),
            "joystick-aim" => Self::joystick(JoystickKind::Aim),
            "joystick-aim-relative" => Self::joystick(JoystickKind::AimRelative),
            "joystick-fire" => Self::joystick(JoystickKind::Fire),
            "joystick-hook" => Self::joystick(JoystickKind::Hook),
            _ => return None,
        })
    }

    fn joystick(kind: JoystickKind) -> Self {
        BehaviorKind::Joystick {
            kind,
            active_action: NUM_ACTIONS,
        }
    }

    /// `GetBehaviorType()`.
    pub fn behavior_type(&self) -> &'static str {
        match self {
            BehaviorKind::Bind { .. } => BEHAVIOR_TYPE_BIND,
            BehaviorKind::BindToggle { .. } => BEHAVIOR_TYPE_BIND_TOGGLE,
            _ => BEHAVIOR_TYPE_PREDEFINED,
        }
    }

    /// `CPredefinedTouchButtonBehavior::GetPredefinedType()` (`m_pId`).
    pub fn predefined_id(&self) -> Option<&'static str> {
        Some(match self {
            BehaviorKind::IngameMenu => "ingame-menu",
            BehaviorKind::ExtraMenu { .. } => "extra-menu",
            BehaviorKind::Emoticon => "emoticon",
            BehaviorKind::Spectate => "spectate",
            BehaviorKind::SwapAction { .. } => "swap-action",
            BehaviorKind::UseAction { .. } => "use-action",
            BehaviorKind::Joystick { kind, .. } => match kind {
                JoystickKind::Action => "joystick-action",
                JoystickKind::Aim => "joystick-aim",
                JoystickKind::AimRelative => "joystick-aim-relative",
                JoystickKind::Fire => "joystick-fire",
                JoystickKind::Hook => "joystick-hook",
            },
            _ => return None,
        })
    }
}

/// The state of the component that behaviors read and change.
#[derive(Clone, Debug)]
pub struct SharedState {
    /// `m_aExtraMenuActive`.
    pub extra_menu_active: [bool; MAX_EXTRA_MENU_NUMBER as usize],
    /// `m_ActionSelected`.
    pub action_selected: usize,
    /// `m_JoystickPressCount`.
    pub joystick_press_count: i32,
}

/// `NextActiveAction`.
fn next_active_action(action: usize) -> usize {
    match action {
        ACTION_FIRE => ACTION_HOOK,
        ACTION_HOOK => ACTION_FIRE,
        _ => panic!("Action invalid for NextActiveAction"),
    }
}

const NO_FINGER: TouchFinger = TouchFinger {
    device_id: 0,
    finger_id: 0,
};

/// `CTouchButtonBehavior`.
#[derive(Clone, Debug)]
pub struct Behavior {
    pub active: bool,
    pub finger: TouchFinger,
    pub active_position: Vec2,
    pub accumulated_delta: Vec2,
    pub activation_start_time: i64,
    pub kind: BehaviorKind,
}

/// The parts of the button a behavior reads.
#[derive(Clone, Copy)]
struct ButtonGeom {
    screen_rect: UiRect,
    shape: ButtonShape,
}

fn exec_stroked(ctx: &mut Ctx<'_>, stroke: bool, line: &str) {
    ctx.client
        .console
        .execute_line_stroked(stroke, line, CLIENT_ID_UNSPECIFIED, true);
    ctx.run_pending();
}

fn set_menus_active(ctx: &mut Ctx<'_>) {
    crate::with_slot!(ctx, menus, |m, cx| m.set_active(cx, true));
}

/// `vec2 * vec2`.
fn mul(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x * b.x, a.y * b.y)
}
/// `vec2 / vec2`.
fn div(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x / b.x, a.y / b.y)
}

/// `Graphics()->CalcScreenParams(Graphics()->ScreenAspect(), Zoom, ...)`.
fn world_screen_size(ctx: &mut Ctx<'_>, zoom: f32) -> Vec2 {
    let aspect = ctx.media.graphics.borrow().screen_aspect();
    let (w, h) = renet_graphics::screen::calc_screen_params(aspect, zoom);
    Vec2::new(w, h)
}

/// The spectator branch of the mouse updates: move the free camera.
fn move_spectator_mouse(ctx: &mut Ctx<'_>, delta: Vec2, world: Vec2) {
    let d = ctx.dummy();
    let (cw, ch) = (ctx.gs.collision.width(), ctx.gs.collision.height());
    let c = ctx.comps.controls();
    c.mouse_pos[d] += -mul(delta, world);
    c.mouse_input_type[d] = MouseInputType::Relative;
    c.mouse_pos[d].x = c.mouse_pos[d]
        .x
        .clamp(-201.0 * 32.0, (cw as f32 + 201.0) * 32.0);
    c.mouse_pos[d].y = c.mouse_pos[d]
        .y
        .clamp(-201.0 * 32.0, (ch as f32 + 201.0) * 32.0);
}

/// `m_aMousePos[Dummy] += Delta * WorldScreenSize` + `ClampMousePos()`.
fn move_relative_mouse(ctx: &mut Ctx<'_>, delta: Vec2, world: Vec2) {
    let d = ctx.dummy();
    let spec = ctx.gs.snap.spec_info;
    let size = (ctx.gs.collision.width(), ctx.gs.collision.height());
    let c = ctx.comps.controls.as_deref_mut().expect("controls is busy");
    c.mouse_pos[d] += mul(delta, world);
    c.mouse_input_type[d] = MouseInputType::Relative;
    c.clamp_mouse_pos(
        ctx.client.config(),
        d,
        spec.active && spec.spectator_id < 0,
        size,
    );
}

impl Behavior {
    pub fn new(kind: BehaviorKind) -> Self {
        Behavior {
            active: false,
            finger: NO_FINGER,
            active_position: Vec2::default(),
            accumulated_delta: Vec2::default(),
            activation_start_time: 0,
            kind,
        }
    }

    /// `Reset`.
    pub fn reset(&mut self) {
        self.active = false;
    }

    /// `IsActive()`.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// `IsActive(Finger)`.
    pub fn is_active_finger(&self, finger: &TouchFinger) -> bool {
        self.active && self.finger == *finger
    }

    /// `GetLabel`.
    pub fn label(&self, sh: &SharedState) -> ButtonLabel {
        let l = |ty: LabelType, s: &str| ButtonLabel {
            ty,
            label: s.to_owned(),
        };
        match &self.kind {
            BehaviorKind::IngameMenu => l(LabelType::Icon, "\u{f14e}"),
            BehaviorKind::ExtraMenu { label, .. } => {
                if self.active && now_ns() - self.activation_start_time >= LONG_TOUCH_DURATION {
                    l(LabelType::Icon, "\u{f550}")
                } else {
                    l(LabelType::Icon, label)
                }
            }
            BehaviorKind::Emoticon => l(LabelType::Localized, "Emoticon"),
            BehaviorKind::Spectate => l(LabelType::Localized, "Spectator mode"),
            BehaviorKind::SwapAction { active_action } => {
                if *active_action != NUM_ACTIONS {
                    l(LabelType::Localized, ACTION_NAMES[*active_action])
                } else if sh.joystick_press_count != 0 {
                    l(
                        LabelType::Localized,
                        ACTION_NAMES[next_active_action(sh.action_selected)],
                    )
                } else {
                    l(LabelType::Localized, ACTION_SWAP_NAMES[sh.action_selected])
                }
            }
            BehaviorKind::UseAction { active_action } => {
                if *active_action != NUM_ACTIONS {
                    l(LabelType::Localized, ACTION_NAMES[*active_action])
                } else {
                    l(LabelType::Localized, ACTION_NAMES[sh.action_selected])
                }
            }
            BehaviorKind::Joystick {
                kind,
                active_action,
            } => {
                if *active_action != NUM_ACTIONS {
                    l(LabelType::Localized, ACTION_NAMES[*active_action])
                } else {
                    l(
                        LabelType::Localized,
                        ACTION_NAMES[joystick_selected_action(*kind, sh)],
                    )
                }
            }
            BehaviorKind::Bind {
                label, label_type, ..
            } => l(*label_type, label),
            BehaviorKind::BindToggle {
                commands,
                active_command_index,
            } => {
                let c = &commands[*active_command_index];
                l(c.label_type, &c.label)
            }
        }
    }

    /// `SetActive`.
    fn set_active(
        &mut self,
        ctx: &mut Ctx<'_>,
        sh: &mut SharedState,
        geom: ButtonGeom,
        fs: &TouchFingerState,
        screen_size: Vec2,
    ) {
        let r = geom.screen_rect;
        let top_left = Vec2::new(r.x, r.y);
        let size = Vec2::new(r.w, r.h);
        let position = div(
            clamp_touch_position(geom, mul(fs.position, screen_size)) - top_left,
            size,
        );
        let delta = div(mul(fs.delta, screen_size), size);
        if !self.active {
            self.active = true;
            self.active_position = position;
            self.accumulated_delta = delta;
            self.activation_start_time = now_ns();
            self.finger = fs.finger;
            self.on_activate(ctx, sh);
        } else if self.finger == fs.finger {
            self.active_position = position;
            self.accumulated_delta += delta;
            self.on_update(ctx, sh);
        } else {
            panic!("Touch button must be inactive or use same finger");
        }
    }

    /// `SetInactive`.
    fn set_inactive(&mut self, ctx: &mut Ctx<'_>, sh: &mut SharedState, by_finger: bool) {
        if self.active {
            self.active = false;
            self.on_deactivate(ctx, sh, by_finger);
        }
    }

    /// `OnActivate`.
    fn on_activate(&mut self, ctx: &mut Ctx<'_>, sh: &mut SharedState) {
        match &mut self.kind {
            BehaviorKind::SwapAction { active_action } => {
                if sh.joystick_press_count != 0 {
                    *active_action = next_active_action(sh.action_selected);
                    let cmd = ACTION_COMMANDS[*active_action];
                    exec_stroked(ctx, true, cmd);
                } else {
                    sh.action_selected = next_active_action(sh.action_selected);
                }
            }
            BehaviorKind::UseAction { active_action } => {
                *active_action = sh.action_selected;
                let cmd = ACTION_COMMANDS[*active_action];
                exec_stroked(ctx, true, cmd);
            }
            BehaviorKind::Joystick {
                kind,
                active_action,
            } => {
                *active_action = joystick_selected_action(*kind, sh);
                let action = *active_action;
                self.on_update(ctx, sh);
                if action != ACTION_AIM {
                    exec_stroked(ctx, true, ACTION_COMMANDS[action]);
                }
                sh.joystick_press_count += 1;
            }
            BehaviorKind::Bind {
                command, repeating, ..
            } => {
                let cmd = command.clone();
                *repeating = false;
                exec_stroked(ctx, true, &cmd);
            }
            BehaviorKind::BindToggle {
                commands,
                active_command_index,
            } => {
                let cmd = commands[*active_command_index].command.clone();
                *active_command_index = (*active_command_index + 1) % commands.len();
                ctx.client
                    .console
                    .execute_line(&cmd, CLIENT_ID_UNSPECIFIED, true);
                ctx.run_pending();
            }
            _ => {}
        }
    }

    /// `OnDeactivate`.
    fn on_deactivate(&mut self, ctx: &mut Ctx<'_>, sh: &mut SharedState, by_finger: bool) {
        match &mut self.kind {
            BehaviorKind::IngameMenu => {
                if by_finger {
                    set_menus_active(ctx);
                }
            }
            BehaviorKind::ExtraMenu { number, .. } => {
                if !by_finger {
                    return;
                }
                if now_ns() - self.activation_start_time >= LONG_TOUCH_DURATION {
                    set_menus_active(ctx);
                } else {
                    let n = *number as usize;
                    sh.extra_menu_active[n] = !sh.extra_menu_active[n];
                }
            }
            BehaviorKind::Emoticon => {
                if by_finger {
                    exec_stroked(ctx, true, "+emote");
                }
            }
            BehaviorKind::Spectate => {
                if by_finger {
                    exec_stroked(ctx, true, "+spectate");
                }
            }
            BehaviorKind::SwapAction { active_action } => {
                if *active_action != NUM_ACTIONS {
                    let cmd = ACTION_COMMANDS[*active_action];
                    *active_action = NUM_ACTIONS;
                    exec_stroked(ctx, false, cmd);
                }
            }
            BehaviorKind::UseAction { active_action } => {
                let cmd = ACTION_COMMANDS[*active_action];
                *active_action = NUM_ACTIONS;
                exec_stroked(ctx, false, cmd);
            }
            BehaviorKind::Joystick { active_action, .. } => {
                let action = *active_action;
                *active_action = NUM_ACTIONS;
                if action != ACTION_AIM {
                    exec_stroked(ctx, false, ACTION_COMMANDS[action]);
                }
                sh.joystick_press_count -= 1;
            }
            BehaviorKind::Bind { command, .. } => {
                let cmd = command.clone();
                exec_stroked(ctx, false, &cmd);
            }
            BehaviorKind::BindToggle { .. } => {}
        }
    }

    /// `OnUpdate`.
    fn on_update(&mut self, ctx: &mut Ctx<'_>, _sh: &mut SharedState) {
        match &mut self.kind {
            BehaviorKind::Joystick { kind, .. } => {
                let spec_active = ctx.gs.snap.spec_info.active;
                let zoom = if spec_active {
                    ctx.comps.camera().zoom
                } else {
                    1.0
                };
                if spec_active {
                    let world = world_screen_size(ctx, zoom);
                    move_spectator_mouse(ctx, self.accumulated_delta, world);
                    self.accumulated_delta = Vec2::new(0.0, 0.0);
                } else if *kind == JoystickKind::AimRelative {
                    let world = world_screen_size(ctx, zoom);
                    move_relative_mouse(ctx, self.accumulated_delta, world);
                    self.accumulated_delta = Vec2::new(0.0, 0.0);
                } else {
                    let absolute = (self.active_position - Vec2::new(0.5, 0.5)) * 2.0;
                    let cfg = ctx.client.config();
                    let max = Controls::get_max_mouse_distance(cfg);
                    let min = Controls::get_min_mouse_distance(cfg);
                    let d = ctx.dummy();
                    let c = ctx.comps.controls();
                    c.mouse_pos[d] = absolute * (max - min) + normalize(absolute) * min;
                    c.mouse_input_type[d] = MouseInputType::Absolute;
                    if length(c.mouse_pos[d]) < 0.001 {
                        c.mouse_pos[d].x = 0.001;
                        c.mouse_pos[d].y = 0.0;
                    }
                }
            }
            BehaviorKind::Bind {
                command,
                repeating,
                last_update_time,
                accumulated_repeating_time,
                ..
            } => {
                let now = now_ns();
                if *repeating {
                    *accumulated_repeating_time += now - *last_update_time;
                    *last_update_time = now;
                    if *accumulated_repeating_time >= BIND_REPEAT_RATE {
                        *accumulated_repeating_time -= BIND_REPEAT_RATE;
                        let cmd = command.clone();
                        exec_stroked(ctx, true, &cmd);
                    }
                } else if now - self.activation_start_time >= BIND_REPEAT_INITIAL_DELAY {
                    *repeating = true;
                    *last_update_time = now;
                    *accumulated_repeating_time = 0;
                }
            }
            _ => {}
        }
    }

    /// `WriteToConfiguration` of the behavior.
    fn write_to_configuration(&self, out: &mut Map<String, Value>) {
        match &self.kind {
            BehaviorKind::Bind {
                label,
                label_type,
                command,
                ..
            } => {
                out.insert("type".to_owned(), Value::String(BEHAVIOR_TYPE_BIND.to_owned()));
                out.insert("label".to_owned(), Value::String(label.clone()));
                out.insert(
                    "label-type".to_owned(),
                    Value::String(LABEL_TYPE_NAMES[*label_type as usize].to_owned()),
                );
                out.insert("command".to_owned(), Value::String(command.clone()));
            }
            BehaviorKind::BindToggle { commands, .. } => {
                out.insert(
                    "type".to_owned(),
                    Value::String(BEHAVIOR_TYPE_BIND_TOGGLE.to_owned()),
                );
                let arr = commands
                    .iter()
                    .map(|c| {
                        let mut obj = Map::new();
                        obj.insert("label".to_owned(), Value::String(c.label.clone()));
                        obj.insert(
                            "label-type".to_owned(),
                            Value::String(LABEL_TYPE_NAMES[c.label_type as usize].to_owned()),
                        );
                        obj.insert("command".to_owned(), Value::String(c.command.clone()));
                        Value::Object(obj)
                    })
                    .collect();
                out.insert("commands".to_owned(), Value::Array(arr));
            }
            kind => {
                out.insert(
                    "type".to_owned(),
                    Value::String(BEHAVIOR_TYPE_PREDEFINED.to_owned()),
                );
                out.insert(
                    "id".to_owned(),
                    Value::String(kind.predefined_id().unwrap_or_default().to_owned()),
                );
                if let BehaviorKind::ExtraMenu { number, .. } = kind {
                    out.insert("number".to_owned(), Value::from(number + 1));
                }
            }
        }
    }
}

/// `SelectedAction()` of the joystick behaviors.
fn joystick_selected_action(kind: JoystickKind, sh: &SharedState) -> usize {
    match kind {
        JoystickKind::Action => sh.action_selected,
        JoystickKind::Aim | JoystickKind::AimRelative => ACTION_AIM,
        JoystickKind::Fire => ACTION_FIRE,
        JoystickKind::Hook => ACTION_HOOK,
    }
}

/// `CTouchButton::ClampTouchPosition`.
fn clamp_touch_position(geom: ButtonGeom, mut p: Vec2) -> Vec2 {
    let r = geom.screen_rect;
    match geom.shape {
        ButtonShape::Rect => {
            p.x = p.x.clamp(r.x, r.x + r.w);
            p.y = p.y.clamp(r.y, r.y + r.h);
        }
        ButtonShape::Circle => {
            let center = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
            let max_length = r.w.min(r.h) / 2.0;
            let dir = p - center;
            let len = length(dir);
            if len > max_length {
                p = normalize_pre_length(dir, len) * max_length + center;
            }
        }
    }
    p
}

/// `CTouchButton`.
#[derive(Clone, Debug)]
pub struct TouchButton {
    pub unit_rect: UnitRect,
    pub screen_rect: UiRect,
    pub shape: ButtonShape,
    pub background_corners: i32,
    pub visibilities: Vec<ButtonVisibility>,
    pub behavior: Behavior,
    pub visibility_cached: bool,
    pub visibility_start_time: i64,
}

impl TouchButton {
    /// `CTouchButton(pTouchControls)` with a behavior.
    pub fn new(behavior: BehaviorKind) -> Self {
        TouchButton {
            unit_rect: UnitRect::new(0, 0, BUTTON_SIZE_MINIMUM, BUTTON_SIZE_MINIMUM),
            screen_rect: UiRect::default(),
            shape: ButtonShape::Rect,
            background_corners: Corners::ALL,
            visibilities: Vec::new(),
            behavior: Behavior::new(behavior),
            visibility_cached: false,
            visibility_start_time: 0,
        }
    }

    fn geom(&self) -> ButtonGeom {
        ButtonGeom {
            screen_rect: self.screen_rect,
            shape: self.shape,
        }
    }

    /// `UpdateScreenFromUnitRect`.
    pub fn update_screen_from_unit_rect(&mut self, screen_size: Vec2) {
        self.screen_rect = calculate_screen_from_unit_rect(screen_size, self.unit_rect, self.shape);
    }

    /// `IsInside`.
    pub fn is_inside(&self, p: Vec2) -> bool {
        let r = self.screen_rect;
        match self.shape {
            ButtonShape::Rect => p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h,
            ButtonShape::Circle => {
                distance(p, Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0)) <= r.w.min(r.h) / 2.0
            }
        }
    }

    /// `UpdateVisibilityGame` / `UpdateVisibilityEditor` with the values of
    /// the visibility functions (or the virtual visibilities).
    pub fn update_visibility(&mut self, values: &[bool; NUM_VISIBILITIES]) {
        let prev = self.visibility_cached;
        self.visibility_cached = self.visibilities.iter().all(|v| values[v.ty] == v.parity);
        if self.visibility_cached && !prev {
            self.visibility_start_time = now_ns();
        }
    }

    /// `IsVisible`.
    pub fn is_visible(&self) -> bool {
        self.visibility_cached
    }

    /// `WriteToConfiguration`.
    fn write_to_configuration(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("x".to_owned(), Value::from(self.unit_rect.x));
        obj.insert("y".to_owned(), Value::from(self.unit_rect.y));
        obj.insert("w".to_owned(), Value::from(self.unit_rect.w));
        obj.insert("h".to_owned(), Value::from(self.unit_rect.h));
        obj.insert(
            "shape".to_owned(),
            Value::String(SHAPE_NAMES[self.shape as usize].to_owned()),
        );
        let vis = self
            .visibilities
            .iter()
            .map(|v| {
                Value::String(format!(
                    "{}{}",
                    if v.parity { "" } else { "-" },
                    VISIBILITY_IDS[v.ty]
                ))
            })
            .collect();
        obj.insert("visibilities".to_owned(), Value::Array(vis));
        let mut behavior = Map::new();
        self.behavior.write_to_configuration(&mut behavior);
        obj.insert("behavior".to_owned(), Value::Object(behavior));
        Value::Object(obj)
    }
}

/// `CalculateHitbox`.
pub fn calculate_hitbox(screen_size: Vec2, rect: UnitRect, shape: ButtonShape) -> UnitRect {
    match shape {
        ButtonShape::Rect => rect,
        ButtonShape::Circle => {
            let mut hitbox = rect;
            let sx = screen_size.x;
            let sy = screen_size.y;
            if sx * (rect.w as f32) < sy * (rect.h as f32) {
                hitbox.y =
                    (hitbox.y as f32 + (sy * rect.h as f32 - sx * rect.w as f32) / 2.0 / sy) as i32;
                hitbox.h = (sx * rect.w as f32 / sy) as i32;
            } else if sx * (rect.w as f32) > sy * (rect.h as f32) {
                hitbox.x =
                    (hitbox.x as f32 + (sx * rect.w as f32 - sy * rect.h as f32) / 2.0 / sx) as i32;
                hitbox.w = (sy * rect.h as f32 / sx) as i32;
            }
            hitbox
        }
    }
}

/// `CalculateScreenFromUnitRect`.
pub fn calculate_screen_from_unit_rect(
    screen_size: Vec2,
    unit: UnitRect,
    shape: ButtonShape,
) -> UiRect {
    let unit = calculate_hitbox(screen_size, unit, shape);
    let s = BUTTON_SIZE_SCALE as f32;
    UiRect {
        x: unit.x as f32 * screen_size.x / s,
        y: unit.y as f32 * screen_size.y / s,
        w: unit.w as f32 * screen_size.x / s,
        h: unit.h as f32 * screen_size.y / s,
    }
}

/// `CalculateScreenSize`.
pub fn calculate_screen_size(aspect: f32) -> Vec2 {
    let screen_height = 400.0f32 * 3.0;
    let screen_width = screen_height * aspect;
    Vec2::new(screen_width, screen_height)
}

/// `CActionState`.
#[derive(Clone, Copy, Debug)]
struct ActionState {
    active: bool,
    finger: TouchFinger,
}

/// A reference to `m_pSelectedButton`-like pointers: a button in the list
/// or the sample button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonRef {
    Index(usize),
    Sample,
}

/// `EPopupType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupType {
    ButtonChanged,
    NoSpace,
    ButtonInvisible,
    NumPopups,
}

/// `CPopupParam`.
#[derive(Clone, Copy, Debug)]
pub struct PopupParam {
    pub popup_type: PopupType,
    pub old_selected_button: Option<usize>,
    pub new_selected_button: Option<usize>,
    pub keep_menu_open: bool,
}

impl Default for PopupParam {
    fn default() -> Self {
        PopupParam {
            popup_type: PopupType::NumPopups,
            old_selected_button: None,
            new_selected_button: None,
            keep_menu_open: false,
        }
    }
}

/// `EIssueType`.
pub const ISSUE_CACHE_SETTINGS: usize = 0;
pub const ISSUE_SAVE_SETTINGS: usize = 1;
pub const ISSUE_CACHE_POSITION: usize = 2;
pub const NUM_ISSUES: usize = 3;

/// `CIssueParam`.
#[derive(Clone, Copy, Debug)]
pub struct IssueParam {
    pub resolved: bool,
    pub target_button: Option<ButtonRef>,
}

impl Default for IssueParam {
    fn default() -> Self {
        IssueParam {
            resolved: true,
            target_button: None,
        }
    }
}

/// `CTouchControls`.
pub struct TouchControls {
    pub direct_touch_ingame: DirectTouchIngameMode,
    pub direct_touch_spectate: DirectTouchSpectateMode,
    pub background_color_inactive: ColorRgba,
    pub background_color_active: ColorRgba,
    pub touch_buttons: Vec<TouchButton>,
    pub sh: SharedState,
    direct_touch_last_action: usize,
    direct_touch_action_states: [ActionState; NUM_ACTIONS],
    stale_fingers: Vec<TouchFinger>,
    pub editing_active: bool,
    pub editing_changes: bool,

    // editor
    targets: Vec<(i32, i32)>,
    last_update_rects: Vec<UnitRect>,
    x_sorted_rects: Vec<UnitRect>,
    y_sorted_rects: Vec<UnitRect>,
    last_width: i32,
    last_height: i32,
    prevent_saving: bool,
    active_finger_state: Option<TouchFingerState>,
    zoom_finger_state: Option<TouchFingerState>,
    long_press_finger_state: Option<TouchFingerState>,
    zoom_start_pos: Vec2,
    accumulated_delta: Vec2,
    deleted_finger_state: Vec<TouchFingerState>,
    pub virtual_visibilities: [bool; NUM_VISIBILITIES],
    pub sample_button: Option<Box<TouchButton>>,
    pub shown_rect: Option<UnitRect>,
    pub selected_button: Option<usize>,
    pub unsaved_changes: bool,
    pub preview_all_buttons: bool,
    popup_param: PopupParam,
    issue_param: [IssueParam; NUM_ISSUES],
    /// The last `CalculateScreenSize()`, for code without the graphics.
    screen_size: Vec2,
}

impl Default for TouchControls {
    fn default() -> Self {
        Self::new()
    }
}

/// `DefaultBackgroundColorInactive()`.
pub const DEFAULT_BACKGROUND_COLOR_INACTIVE: ColorRgba = ColorRgba {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.25,
};
/// `DefaultBackgroundColorActive()`.
pub const DEFAULT_BACKGROUND_COLOR_ACTIVE: ColorRgba = ColorRgba {
    r: 0.2,
    g: 0.2,
    b: 0.2,
    a: 0.25,
};

impl TouchControls {
    pub fn new() -> Self {
        TouchControls {
            direct_touch_ingame: DirectTouchIngameMode::Action,
            direct_touch_spectate: DirectTouchSpectateMode::Aim,
            background_color_inactive: DEFAULT_BACKGROUND_COLOR_INACTIVE,
            background_color_active: DEFAULT_BACKGROUND_COLOR_ACTIVE,
            touch_buttons: Vec::new(),
            sh: SharedState {
                extra_menu_active: [false; MAX_EXTRA_MENU_NUMBER as usize],
                action_selected: ACTION_FIRE,
                joystick_press_count: 0,
            },
            direct_touch_last_action: ACTION_FIRE,
            direct_touch_action_states: [ActionState {
                active: false,
                finger: NO_FINGER,
            }; NUM_ACTIONS],
            stale_fingers: Vec::new(),
            editing_active: false,
            editing_changes: false,
            targets: Vec::new(),
            last_update_rects: Vec::new(),
            x_sorted_rects: Vec::new(),
            y_sorted_rects: Vec::new(),
            last_width: -10,
            last_height: -10,
            prevent_saving: false,
            active_finger_state: None,
            zoom_finger_state: None,
            long_press_finger_state: None,
            zoom_start_pos: Vec2::default(),
            accumulated_delta: Vec2::default(),
            deleted_finger_state: Vec::new(),
            virtual_visibilities: [false; NUM_VISIBILITIES],
            sample_button: None,
            shown_rect: None,
            selected_button: None,
            unsaved_changes: false,
            preview_all_buttons: false,
            popup_param: PopupParam::default(),
            issue_param: [IssueParam::default(); NUM_ISSUES],
            screen_size: calculate_screen_size(4.0 / 3.0),
        }
    }

    /// `CalculateScreenSize()` (the cached one).
    pub fn screen_size(&self) -> Vec2 {
        self.screen_size
    }

    fn refresh_screen_size(&mut self, ctx: &Ctx<'_>) {
        let aspect = ctx.media.graphics.borrow().screen_aspect();
        self.screen_size = calculate_screen_size(aspect);
    }

    /// `CalculateHitbox` with the current screen size.
    pub fn hitbox(&self, rect: UnitRect, shape: ButtonShape) -> UnitRect {
        calculate_hitbox(self.screen_size, rect, shape)
    }

    /// `CalculateScreenFromUnitRect`.
    pub fn screen_from_unit_rect(&self, rect: UnitRect, shape: ButtonShape) -> UiRect {
        calculate_screen_from_unit_rect(self.screen_size, rect, shape)
    }

    /// `SetDirectTouchIngame`.
    pub fn set_direct_touch_ingame(&mut self, mode: DirectTouchIngameMode) {
        self.direct_touch_ingame = mode;
        self.editing_changes = true;
    }

    /// `SetDirectTouchSpectate`.
    pub fn set_direct_touch_spectate(&mut self, mode: DirectTouchSpectateMode) {
        self.direct_touch_spectate = mode;
        self.editing_changes = true;
    }

    /// The values of `m_aVisibilityFunctions`.
    fn visibility_values(&self, ctx: &mut Ctx<'_>) -> [bool; NUM_VISIBILITIES] {
        let mut v = [false; NUM_VISIBILITIES];
        v[visibility::INGAME] = !ctx.gs.snap.spec_info.active;
        // (the graphics may be lent to the UI pass; ZoomAllowed does not use them)
        let tile_buffering = ctx
            .media
            .graphics
            .try_borrow()
            .is_ok_and(|g| g.is_tile_buffering_enabled());
        let env = CameraEnv::from_ctx_with_tile_buffering(ctx, tile_buffering);
        v[visibility::ZOOM_ALLOWED] = ctx.comps.camera().zoom_allowed(&env);
        v[visibility::VOTE_ACTIVE] = ctx.comps.voting().is_voting();
        v[visibility::DUMMY_ALLOWED] = ctx.client.dummy_allowed();
        v[visibility::DUMMY_CONNECTED] = ctx.client.dummy_connected();
        v[visibility::RCON_AUTHED] = ctx.client.rcon_authed();
        v[visibility::DEMO_PLAYER] = ctx.client.state() == ClientState::DemoPlayback;
        v[visibility::EXTRA_MENU_1..=visibility::EXTRA_MENU_5]
            .copy_from_slice(&self.sh.extra_menu_active);
        v
    }

    /// `ResetVirtualVisibilities`.
    pub fn reset_virtual_visibilities(&mut self, ctx: &mut Ctx<'_>) {
        self.virtual_visibilities = self.visibility_values(ctx);
    }

    /// `ReverseVirtualVisibilities`.
    pub fn reverse_virtual_visibilities(&mut self, number: usize) {
        self.virtual_visibilities[number] = !self.virtual_visibilities[number];
    }

    /// `NextDirectTouchAction`.
    fn next_direct_touch_action(&self, spec_active: bool) -> usize {
        if spec_active {
            match self.direct_touch_spectate {
                DirectTouchSpectateMode::Disabled => NUM_ACTIONS,
                DirectTouchSpectateMode::Aim => ACTION_AIM,
            }
        } else {
            match self.direct_touch_ingame {
                DirectTouchIngameMode::Disabled => NUM_ACTIONS,
                DirectTouchIngameMode::Action => self.sh.action_selected,
                DirectTouchIngameMode::Aim | DirectTouchIngameMode::AimRelative => ACTION_AIM,
                DirectTouchIngameMode::Fire => ACTION_FIRE,
                DirectTouchIngameMode::Hook => ACTION_HOOK,
            }
        }
    }

    /// `UpdateButtonsGame`.
    fn update_buttons_game(&mut self, ctx: &mut Ctx<'_>, states: &[TouchFingerState]) {
        let values = self.visibility_values(ctx);
        for b in &mut self.touch_buttons {
            b.update_visibility(&values);
        }

        let spec_active = ctx.gs.snap.spec_info.active;
        let direct_touch_action = self.next_direct_touch_action(spec_active);
        let screen_size = self.screen_size;

        let mut remaining: Vec<TouchFingerState> = states.to_vec();

        if !self.stale_fingers.is_empty() {
            self.stale_fingers
                .retain(|f| remaining.iter().any(|s| s.finger == *f));
            let stale = &self.stale_fingers;
            remaining.retain(|s| !stale.contains(&s.finger));
        }

        let mut got_direct_finger_state = false;
        let mut direct_finger_state: Option<TouchFingerState> = None;
        for action in ACTION_AIM..NUM_ACTIONS {
            if !self.direct_touch_action_states[action].active {
                continue;
            }
            let finger = self.direct_touch_action_states[action].finger;
            let pos = remaining.iter().position(|s| s.finger == finger);
            match pos {
                Some(p) if direct_touch_action != NUM_ACTIONS => {
                    if action == self.direct_touch_last_action {
                        got_direct_finger_state = true;
                        direct_finger_state = Some(remaining[p]);
                    }
                    remaining.remove(p);
                }
                _ => {
                    self.direct_touch_action_states[action].active = false;
                    if action != ACTION_AIM {
                        exec_stroked(ctx, false, ACTION_COMMANDS[action]);
                    }
                }
            }
        }

        // Activate visible, inactive buttons with hovered finger.
        for i in 0..self.touch_buttons.len() {
            {
                let b = &self.touch_buttons[i];
                if !b.is_visible() || b.behavior.is_active() {
                    continue;
                }
            }
            let finger_inside = {
                let b = &self.touch_buttons[i];
                remaining.iter().position(|s| {
                    b.visibility_start_time < s.press_time
                        && b.is_inside(mul(s.position, screen_size))
                })
            };
            let Some(fi) = finger_inside else {
                continue;
            };
            let fs = remaining[fi];
            let other_hovered = self.touch_buttons.iter().enumerate().any(|(j, o)| {
                j != i && o.is_visible() && o.is_inside(mul(fs.position, screen_size))
            });
            if other_hovered {
                remaining.remove(fi);
                continue;
            }
            if let Some(prev) = self
                .touch_buttons
                .iter()
                .position(|o| o.behavior.is_active_finger(&fs.finger))
            {
                self.touch_buttons[prev]
                    .behavior
                    .set_inactive(ctx, &mut self.sh, true);
            }
            let geom = self.touch_buttons[i].geom();
            self.touch_buttons[i]
                .behavior
                .set_active(ctx, &mut self.sh, geom, &fs, screen_size);
        }

        // Deactivate touch buttons only when the respective finger is released.
        for i in 0..self.touch_buttons.len() {
            if !self.touch_buttons[i].is_visible() {
                if self.touch_buttons[i].behavior.is_active() {
                    let finger = self.touch_buttons[i].behavior.finger;
                    self.stale_fingers.push(finger);
                    if let Some(p) = remaining.iter().position(|s| s.finger == finger) {
                        remaining.remove(p);
                    }
                }
                self.touch_buttons[i]
                    .behavior
                    .set_inactive(ctx, &mut self.sh, false);
                continue;
            }
            if !self.touch_buttons[i].behavior.is_active() {
                continue;
            }
            let finger = self.touch_buttons[i].behavior.finger;
            match remaining.iter().find(|s| s.finger == finger).copied() {
                None => self.touch_buttons[i]
                    .behavior
                    .set_inactive(ctx, &mut self.sh, true),
                Some(fs) => {
                    let geom = self.touch_buttons[i].geom();
                    self.touch_buttons[i].behavior.set_active(
                        ctx,
                        &mut self.sh,
                        geom,
                        &fs,
                        screen_size,
                    );
                }
            }
        }

        // Remove remaining fingers for active buttons after updating the buttons.
        for b in &self.touch_buttons {
            if !b.behavior.is_active() {
                continue;
            }
            let p = remaining
                .iter()
                .position(|s| s.finger == b.behavior.finger)
                .expect("Active button finger not found");
            remaining.remove(p);
        }

        // Activate action if there is an unhandled pressed down finger.
        let mut activate_action = NUM_ACTIONS;
        if direct_touch_action != NUM_ACTIONS
            && !remaining.is_empty()
            && !self.direct_touch_action_states[direct_touch_action].active
        {
            got_direct_finger_state = true;
            let fs = remaining.remove(0);
            direct_finger_state = Some(fs);
            self.direct_touch_action_states[direct_touch_action].active = true;
            self.direct_touch_action_states[direct_touch_action].finger = fs.finger;
            self.direct_touch_last_action = direct_touch_action;
            activate_action = direct_touch_action;
        }

        // Update mouse position based on the finger responsible for the last active action.
        if got_direct_finger_state && let Some(fs) = direct_finger_state {
            let zoom = if spec_active {
                ctx.comps.camera().zoom
            } else {
                1.0
            };
            let world = world_screen_size(ctx, zoom);
            if spec_active {
                move_spectator_mouse(ctx, fs.delta, world);
            } else if self.direct_touch_ingame == DirectTouchIngameMode::AimRelative {
                move_relative_mouse(ctx, fs.delta, world);
            } else {
                let d = ctx.dummy();
                let c = ctx.comps.controls();
                c.mouse_pos[d] = mul(fs.position - Vec2::new(0.5, 0.5), world);
                c.mouse_input_type[d] = MouseInputType::Absolute;
            }
        }

        // Activate action after the mouse position is set.
        if activate_action != ACTION_AIM && activate_action != NUM_ACTIONS {
            exec_stroked(ctx, true, ACTION_COMMANDS[activate_action]);
        }
    }

    /// `ResetButtons`.
    fn reset_buttons(&mut self) {
        for b in &mut self.touch_buttons {
            b.behavior.reset();
        }
        for a in &mut self.direct_touch_action_states {
            a.active = false;
        }
    }

    /// `UpdateBackgroundCorners` of button `i`.
    fn update_background_corners(&mut self, i: usize) {
        let me = &self.touch_buttons[i];
        if me.shape != ButtonShape::Rect {
            self.touch_buttons[i].background_corners = Corners::NONE;
            return;
        }
        let u = me.unit_rect;
        let mut corners = Corners::ALL;
        if u.x == 0 {
            corners &= !Corners::L;
        }
        if u.x + u.w == BUTTON_SIZE_SCALE {
            corners &= !Corners::R;
        }
        if u.y == 0 {
            corners &= !Corners::T;
        }
        if u.y + u.h == BUTTON_SIZE_SCALE {
            corners &= !Corners::B;
        }
        let point_in_or_on = |px: i32, py: i32, r: UnitRect| {
            px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h
        };
        for (j, other) in self.touch_buttons.iter().enumerate() {
            if j == i || other.shape != ButtonShape::Rect || !other.is_visible() {
                continue;
            }
            let o = other.unit_rect;
            if corners & Corners::TL != 0 && point_in_or_on(u.x, u.y, o) {
                corners &= !Corners::TL;
            }
            if corners & Corners::TR != 0 && point_in_or_on(u.x + u.w, u.y, o) {
                corners &= !Corners::TR;
            }
            if corners & Corners::BL != 0 && point_in_or_on(u.x, u.y + u.h, o) {
                corners &= !Corners::BL;
            }
            if corners & Corners::BR != 0 && point_in_or_on(u.x + u.w, u.y + u.h, o) {
                corners &= !Corners::BR;
            }
            if corners == Corners::NONE {
                break;
            }
        }
        self.touch_buttons[i].background_corners = corners;
    }

    /// `CTouchButton::Render(Selected, Rect)`.
    pub fn render_button(
        &self,
        ui: &mut renet_ui::UiCtx<'_>,
        button: &TouchButton,
        selected: Option<bool>,
        rect: Option<UnitRect>,
    ) {
        let screen_rect = match rect {
            Some(r) => self.screen_from_unit_rect(r, button.shape),
            None => button.screen_rect,
        };
        let mut color = if button.behavior.is_active() || selected.unwrap_or(false) {
            self.background_color_active
        } else {
            self.background_color_inactive
        };
        if !selected.unwrap_or(true) {
            color = self.background_color_inactive;
        }
        match button.shape {
            ButtonShape::Rect => {
                let corners = if self.editing_active {
                    Corners::NONE
                } else {
                    button.background_corners
                };
                screen_rect.draw(ui.gfx, color, corners, 10.0);
            }
            ButtonShape::Circle => {
                let c = screen_rect.center();
                let radius = screen_rect.w.min(screen_rect.h) / 2.0;
                ui.gfx.texture_clear();
                ui.gfx.quads_begin();
                ui.gfx.set_color(color);
                let segments = (renet_console::color::round_truncate(radius / 4.0) & !1).max(32);
                ui.gfx.draw_circle(c.x, c.y, radius, segments);
                ui.gfx.quads_end();
            }
        }

        let font_size = 22.0;
        let label = button.behavior.label(&self.sh);
        let label_rect = screen_rect.margin(10.0);
        let props = LabelProperties {
            max_width: label_rect.w,
            ..Default::default()
        };
        if label.ty == LabelType::Icon {
            ui.text.set_font_preset(FontPreset::IconFont);
            ui.text.set_render_flags(
                TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                    | TEXT_RENDER_FLAG_NO_X_BEARING
                    | TEXT_RENDER_FLAG_NO_Y_BEARING,
            );
            ui.do_label(&label_rect, &label.label, font_size, TEXTALIGN_MC, &props);
            ui.text.set_render_flags(0);
            ui.text.set_font_preset(FontPreset::DefaultFont);
        } else {
            let text = if label.ty == LabelType::Localized {
                localize(&label.label)
            } else {
                label.label.clone()
            };
            ui.do_label(&label_rect, &text, font_size, TEXTALIGN_MC, &props);
        }
    }

    /// `RenderButtonsGame` (visibilities already updated).
    fn render_buttons_game(&mut self, ui: &mut renet_ui::UiCtx<'_>) {
        let screen_size = self.screen_size;
        for i in 0..self.touch_buttons.len() {
            if !self.touch_buttons[i].is_visible() {
                continue;
            }
            self.update_background_corners(i);
            self.touch_buttons[i].update_screen_from_unit_rect(screen_size);
            let b = self.touch_buttons[i].clone();
            self.render_button(ui, &b, None, None);
        }
    }

    /// `RenderButtonsEditor` (visibilities already updated).
    fn render_buttons_editor(&mut self, ui: &mut renet_ui::UiCtx<'_>) {
        let screen_size = self.screen_size;
        for i in 0..self.touch_buttons.len() {
            if Some(i) == self.selected_button {
                continue;
            }
            if self.touch_buttons[i].visibility_cached || self.preview_all_buttons {
                self.touch_buttons[i].update_screen_from_unit_rect(screen_size);
                let b = self.touch_buttons[i].clone();
                self.render_button(ui, &b, Some(false), None);
            }
        }
        if let (Some(sample), Some(shown)) = (&self.sample_button, self.shown_rect) {
            let sample = (**sample).clone();
            self.render_button(ui, &sample, Some(true), Some(shown));
        }
    }

    // ---- configuration ----

    /// `LoadConfigurationFromFile`.
    pub fn load_configuration_from_file(&mut self, ctx: &mut Ctx<'_>, storage_type: i32) -> bool {
        let Some(data) = ctx
            .client
            .storage
            .read_file(CONFIGURATION_FILENAME, storage_type)
        else {
            log_error(&format!(
                "Failed to read configuration from '{CONFIGURATION_FILENAME}'"
            ));
            return false;
        };
        self.parse_configuration(&data)
    }

    /// `LoadConfigurationFromClipboard`.
    pub fn load_configuration_from_clipboard(&mut self, ctx: &mut Ctx<'_>) -> bool {
        let clipboard = ctx.client.input.clipboard_text();
        self.parse_configuration(clipboard.as_bytes())
    }

    /// `SaveConfigurationToFile`.
    pub fn save_configuration_to_file(&mut self, ctx: &mut Ctx<'_>) -> bool {
        let Some((mut file, _)) =
            ctx.client
                .storage
                .open_file(CONFIGURATION_FILENAME, IOFLAG_WRITE, TYPE_SAVE)
        else {
            log_error(&format!(
                "Failed to open '{CONFIGURATION_FILENAME}' for writing configuration"
            ));
            return false;
        };
        let cfg = self.write_configuration();
        let _ = serde_json::to_writer_pretty(&mut file, &cfg);
        let _ = std::io::Write::write_all(&mut file, b"\n");
        true
    }

    /// `SaveConfigurationToClipboard`.
    pub fn save_configuration_to_clipboard(&mut self, ctx: &mut Ctx<'_>) {
        let cfg = self.write_configuration();
        let mut buf = serde_json::to_vec_pretty(&cfg).unwrap_or_default();
        buf.push(b'\n');
        let s = String::from_utf8(buf).unwrap_or_default();
        ctx.client.input.set_clipboard_text(&s);
    }

    /// `ParseConfiguration`.
    pub fn parse_configuration(&mut self, data: &[u8]) -> bool {
        let configuration = match parse_json(data) {
            Ok(v) => v,
            Err(e) => {
                log_error(&format!(
                    "Failed to parse configuration (invalid json): '{e}'"
                ));
                return false;
            }
        };
        if !configuration.is_object() {
            log_error("Failed to parse configuration: root must be an object");
            return false;
        }

        let Some(direct_touch_ingame) =
            parse_direct_touch_ingame_mode(configuration.get("direct-touch-ingame"))
        else {
            return false;
        };
        let Some(direct_touch_spectate) =
            parse_direct_touch_spectate_mode(configuration.get("direct-touch-spectate"))
        else {
            return false;
        };
        let Some(color_inactive) = parse_color(
            configuration.get("background-color-inactive"),
            "background-color-inactive",
            Some(DEFAULT_BACKGROUND_COLOR_INACTIVE),
        ) else {
            return false;
        };
        let Some(color_active) = parse_color(
            configuration.get("background-color-active"),
            "background-color-active",
            Some(DEFAULT_BACKGROUND_COLOR_ACTIVE),
        ) else {
            return false;
        };

        let Some(touch_buttons) = configuration.get("touch-buttons").and_then(Value::as_array)
        else {
            log_error(
                "Failed to parse configuration: attribute 'touch-buttons' must specify an array",
            );
            return false;
        };

        let mut parsed = Vec::with_capacity(touch_buttons.len());
        for (index, button) in touch_buttons.iter().enumerate() {
            let Some(b) = parse_button(button) else {
                log_error(&format!(
                    "Failed to parse configuration: could not parse button at index '{index}'"
                ));
                return false;
            };
            parsed.push(b);
        }

        self.direct_touch_ingame = direct_touch_ingame;
        self.direct_touch_spectate = direct_touch_spectate;
        self.background_color_inactive = color_inactive;
        self.background_color_active = color_active;
        self.touch_buttons = parsed;
        let screen_size = self.screen_size;
        for b in &mut self.touch_buttons {
            b.update_screen_from_unit_rect(screen_size);
        }

        self.selected_button = None;
        self.sample_button = None;
        self.unsaved_changes = false;
        true
    }

    /// `WriteConfiguration`.
    fn write_configuration(&self) -> Value {
        let mut obj = Map::new();
        obj.insert(
            "direct-touch-ingame".to_owned(),
            Value::String(
                DIRECT_TOUCH_INGAME_MODE_NAMES[self.direct_touch_ingame as usize].to_owned(),
            ),
        );
        obj.insert(
            "direct-touch-spectate".to_owned(),
            Value::String(
                DIRECT_TOUCH_SPECTATE_MODE_NAMES[self.direct_touch_spectate as usize].to_owned(),
            ),
        );
        obj.insert(
            "background-color-inactive".to_owned(),
            Value::String(format!(
                "{:08X}",
                renet_ui::color::pack_alpha_last(self.background_color_inactive, true)
            )),
        );
        obj.insert(
            "background-color-active".to_owned(),
            Value::String(format!(
                "{:08X}",
                renet_ui::color::pack_alpha_last(self.background_color_active, true)
            )),
        );
        let buttons = self
            .touch_buttons
            .iter()
            .map(TouchButton::write_to_configuration)
            .collect();
        obj.insert("touch-buttons".to_owned(), Value::Array(buttons));
        Value::Object(obj)
    }

    // ---- editor model ----

    /// `UpdateButtonsEditor`.
    fn update_buttons_editor(&mut self, ctx: &mut Ctx<'_>, states: &[TouchFingerState]) {
        let mut visible_rects: Vec<UnitRect> = Vec::new();
        let screen_size = self.screen_size;
        let mut long_press = false;
        let vv = self.virtual_visibilities;
        for b in &mut self.touch_buttons {
            b.update_visibility(&vv);
        }

        if states.is_empty() {
            self.prevent_saving = false;
        }

        if !self.deleted_finger_state.is_empty() {
            self.deleted_finger_state
                .retain(|t| states.iter().any(|s| s.finger == t.finger));
        }
        if states.len() > 1 {
            self.deleted_finger_state.extend_from_slice(&states[1..]);
        }

        if !states.is_empty()
            && !self
                .deleted_finger_state
                .iter()
                .any(|s| states[0].finger == s.finger)
        {
            if let Some(lp) = self.long_press_finger_state
                && lp.finger != states[0].finger
            {
                self.accumulated_delta = Vec2::new(0.0, 0.0);
            }
            self.long_press_finger_state = Some(states[0]);
        } else {
            self.long_press_finger_state = None;
        }

        if let Some(lp) = self.long_press_finger_state {
            self.accumulated_delta += lp.delta;
            if length(self.accumulated_delta) > 0.005 {
                self.accumulated_delta = Vec2::new(0.0, 0.0);
                self.deleted_finger_state.push(lp);
                self.long_press_finger_state = None;
                self.prevent_saving = true;
            } else {
                let now = now_ns();
                if !self.prevent_saving && now - lp.press_time > LONG_TOUCH_DURATION {
                    long_press = true;
                    self.deleted_finger_state.push(lp);
                    self.accumulated_delta = Vec2::new(0.0, 0.0);
                }
            }
        }

        if !states.is_empty() {
            self.active_finger_state = Some(states[0]);
        } else {
            self.active_finger_state = None;
            if let (Some(sample), Some(shown)) = (&mut self.sample_button, self.shown_rect) {
                sample.unit_rect = shown;
            }
        }
        if states.len() > 1 {
            if self.zoom_finger_state.is_none() {
                self.zoom_start_pos =
                    self.active_finger_state.expect("active").position - states[1].position;
            }
            self.zoom_finger_state = Some(states[1]);
            self.prevent_saving = true;
            if let (Some(sample), Some(shown)) = (&mut self.sample_button, self.shown_rect) {
                sample.unit_rect.x = shown.x;
                sample.unit_rect.y = shown.y;
            }
        } else {
            self.zoom_finger_state = None;
            self.zoom_start_pos = Vec2::new(0.0, 0.0);
            if let (Some(sample), Some(shown)) = (&mut self.sample_button, self.shown_rect) {
                sample.unit_rect.w = shown.w;
                sample.unit_rect.h = shown.h;
            }
        }

        let menus_active = ctx.comps.menus().is_active();
        for i in 0..self.touch_buttons.len() {
            if self.touch_buttons[i].visibility_cached {
                if self.selected_button == Some(i) {
                    continue;
                }
                let lp_inside = long_press
                    && !states.is_empty()
                    && self.long_press_finger_state.is_some_and(|lp| {
                        self.touch_buttons[i].is_inside(mul(lp.position, screen_size))
                    });
                if lp_inside {
                    long_press = false;
                    let lp = self.long_press_finger_state.take().expect("long press");
                    self.deleted_finger_state.push(lp);
                    if self.unsaved_changes {
                        if let (Some(sample), Some(shown)) =
                            (&mut self.sample_button, self.shown_rect)
                        {
                            sample.unit_rect = shown;
                        }
                        self.popup_param.keep_menu_open = false;
                        self.popup_param.old_selected_button = self.selected_button;
                        self.popup_param.new_selected_button = Some(i);
                        self.popup_param.popup_type = PopupType::ButtonChanged;
                        set_menus_active(ctx);
                        return;
                    }
                    self.selected_button = Some(i);
                    let (rect, shape) =
                        (self.touch_buttons[i].unit_rect, self.touch_buttons[i].shape);
                    if self.is_rect_overlapping(rect, shape) {
                        let free = self.update_position(rect, shape, false);
                        self.unsaved_changes = true;
                        let Some(free) = free else {
                            self.popup_param.popup_type = PopupType::NoSpace;
                            self.popup_param.keep_menu_open = true;
                            set_menus_active(ctx);
                            return;
                        };
                        self.touch_buttons[i].unit_rect = free;
                        self.touch_buttons[i].update_screen_from_unit_rect(screen_size);
                    }
                    self.issue_param[ISSUE_CACHE_SETTINGS].target_button =
                        Some(ButtonRef::Index(i));
                    self.issue_param[ISSUE_CACHE_SETTINGS].resolved = false;
                    self.remake_sample_button();
                    let src = self.touch_buttons[i].clone();
                    self.update_sample_button(&src);
                    continue;
                }
                visible_rects.push(
                    self.hitbox(self.touch_buttons[i].unit_rect, self.touch_buttons[i].shape),
                );
            } else if self.selected_button == Some(i) && !menus_active {
                self.popup_param.popup_type = PopupType::ButtonInvisible;
                set_menus_active(ctx);
                return;
            }
        }

        if self.sample_button.is_none() {
            return;
        }

        if long_press {
            let lp = self.long_press_finger_state.take().expect("long press");
            let shown = self.shown_rect.expect("shown rect");
            let r = self.screen_from_unit_rect(shown, ButtonShape::Rect);
            let p = mul(lp.position, screen_size);
            let is_inside = p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h;
            self.deleted_finger_state.push(lp);
            if self.unsaved_changes && !is_inside {
                if let Some(sample) = &mut self.sample_button {
                    sample.unit_rect = shown;
                }
                self.popup_param.new_selected_button = None;
                self.popup_param.old_selected_button = self.selected_button;
                self.popup_param.keep_menu_open = false;
                self.popup_param.popup_type = PopupType::ButtonChanged;
                set_menus_active(ctx);
            } else if !is_inside {
                self.unsaved_changes = false;
                self.reset_button_pointers();
                self.issue_param[ISSUE_CACHE_SETTINGS].resolved = true;
                self.issue_param[ISSUE_SAVE_SETTINGS].resolved = true;
                self.issue_param[ISSUE_CACHE_POSITION].resolved = true;
            }
        }

        if self.sample_button.is_some() {
            let (sample_rect, sample_shape) = {
                let s = self.sample_button.as_ref().expect("sample");
                (s.unit_rect, s.shape)
            };
            if let (Some(active), None) = (self.active_finger_state, self.zoom_finger_state) {
                let d = active.delta * BUTTON_SIZE_SCALE as f32;
                let mut r = sample_rect;
                r.x = (r.x as f32 + d.x) as i32;
                r.y = (r.y as f32 + d.y) as i32;
                self.sample_button.as_mut().expect("sample").unit_rect = r;
                let hitbox = self.hitbox(r, sample_shape);
                self.shown_rect = self.find_position_xy(&visible_rects, hitbox);
                let shown = self.shown_rect.unwrap_or_else(|| {
                    panic!(
                        "Unexpected nullopt in m_ShownRect. Original rect: {} {} {} {}",
                        hitbox.x, hitbox.y, hitbox.w, hitbox.h
                    )
                });
                if let Some(sel) = self.selected_button {
                    let sr = self.touch_buttons[sel].unit_rect;
                    let movement =
                        (sr.x - shown.x).unsigned_abs() + (sr.y - shown.y).unsigned_abs();
                    if movement > 10000 {
                        self.unsaved_changes = true;
                    }
                }
            } else if let (Some(active), Some(zoom)) =
                (self.active_finger_state, self.zoom_finger_state)
            {
                let mut shown = sample_rect;
                let s = BUTTON_SIZE_SCALE as f32;
                let dx =
                    ((active.position.x - zoom.position.x).abs() - self.zoom_start_pos.x.abs()) * s;
                let dy =
                    ((active.position.y - zoom.position.y).abs() - self.zoom_start_pos.y.abs()) * s;
                shown.w = (sample_rect.w as f32 + dx) as i32;
                shown.h = (sample_rect.h as f32 + dy) as i32;
                self.shown_rect = Some(self.find_size_wh(visible_rects.clone(), shown));
                self.unsaved_changes = true;
            } else {
                self.shown_rect = Some(sample_rect);
            }
            if states.is_empty() {
                self.accumulated_delta = Vec2::new(0.0, 0.0);
                let old = self.shown_rect;
                let (sample_rect, sample_shape) = {
                    let s = self.sample_button.as_ref().expect("sample");
                    (s.unit_rect, s.shape)
                };
                let hitbox = self.hitbox(sample_rect, sample_shape);
                self.shown_rect = self.find_position_xy(&visible_rects, hitbox);
                let shown = self.shown_rect.unwrap_or_else(|| {
                    panic!(
                        "Unexpected nullopt in m_ShownRect. Original rect: {} {} {} {}",
                        hitbox.x, hitbox.y, hitbox.w, hitbox.h
                    )
                });
                self.unsaved_changes |= old != self.shown_rect;
                let sample = self.sample_button.as_mut().expect("sample");
                sample.unit_rect = shown;
                self.issue_param[ISSUE_CACHE_POSITION].target_button = Some(ButtonRef::Sample);
                self.issue_param[ISSUE_CACHE_POSITION].resolved = false;
                sample.update_screen_from_unit_rect(screen_size);
            }
            if self.shown_rect.is_some_and(|r| r.x == -1) {
                self.unsaved_changes = true;
                self.popup_param.popup_type = PopupType::NoSpace;
                self.popup_param.keep_menu_open = true;
                set_menus_active(ctx);
                return;
            }
            if let Some(sample) = &mut self.sample_button {
                sample.update_screen_from_unit_rect(screen_size);
            }
        }
    }

    /// `FindPositionXY`.
    pub fn find_position_xy(
        &mut self,
        visible_rects: &[UnitRect],
        mut my: UnitRect,
    ) -> Option<UnitRect> {
        my.x = my.x.clamp(0, BUTTON_SIZE_SCALE - my.w);
        my.y = my.y.clamp(0, BUTTON_SIZE_SCALE - my.h);
        if !visible_rects.iter().any(|r| my.is_overlap(r)) {
            return Some(my);
        }
        if visible_rects != self.last_update_rects.as_slice()
            || my.w != self.last_width
            || my.h != self.last_height
        {
            self.last_width = my.w;
            self.last_height = my.h;
            self.last_update_rects = visible_rects.to_vec();
            let rects = self.last_update_rects.clone();
            self.build_position_xy(rects, my);
        }
        let mut result: Option<UnitRect> = None;
        let consider = |result: &mut Option<UnitRect>, sample: UnitRect| {
            if result.is_none_or(|r| my.distance(&r) > my.distance(&sample)) {
                *result = Some(sample);
            }
        };
        for &(tx, ty) in &self.targets {
            consider(&mut result, UnitRect::new(tx, ty, my.w, my.h));
        }
        let mut best_x = -BUTTON_SIZE_SCALE;
        let mut best_y = -BUTTON_SIZE_SCALE;
        let mut cur = 0;
        let target_rects: Vec<UnitRect> = self
            .x_sorted_rects
            .iter()
            .filter(|r| !(r.y + r.h <= my.y || my.y + my.h <= r.y))
            .copied()
            .collect();
        for r in &target_rects {
            if cur >= r.x + r.w {
                continue;
            }
            let sample = UnitRect::new(cur, my.y, my.w, my.h);
            if cur + my.w <= BUTTON_SIZE_SCALE && !sample.is_overlap(r) {
                best_x = if (cur - my.x).abs() < (best_x - my.x).abs() {
                    cur
                } else {
                    best_x
                };
                best_x = if (r.x - my.w - my.x).abs() < (best_x - my.x).abs() {
                    r.x - my.w
                } else {
                    best_x
                };
            }
            cur = r.x + r.w;
        }
        if cur + my.w <= BUTTON_SIZE_SCALE {
            best_x = if (cur - my.x).abs() < (best_x - my.x).abs() {
                cur
            } else {
                best_x
            };
        }

        let target_rects: Vec<UnitRect> = self
            .y_sorted_rects
            .iter()
            .filter(|r| !(r.x + r.w <= my.x || my.x + my.w <= r.x))
            .copied()
            .collect();
        cur = 0;
        for r in &target_rects {
            if cur >= r.y + r.h {
                continue;
            }
            let sample = UnitRect::new(my.x, cur, my.w, my.h);
            if cur + my.h <= BUTTON_SIZE_SCALE && !sample.is_overlap(r) {
                best_y = if (cur - my.y).abs() < (best_y - my.y).abs() {
                    cur
                } else {
                    best_y
                };
                best_y = if (r.y - my.h - my.y).abs() < (best_y - my.y).abs() {
                    r.y - my.h
                } else {
                    best_y
                };
            }
            cur = r.y + r.h;
        }
        if cur + my.h <= BUTTON_SIZE_SCALE {
            best_y = if (cur - my.y).abs() < (best_y - my.y).abs() {
                cur
            } else {
                best_y
            };
        }

        if best_x != -BUTTON_SIZE_SCALE {
            consider(&mut result, UnitRect::new(best_x, my.y, my.w, my.h));
        }
        if best_y != -BUTTON_SIZE_SCALE {
            consider(&mut result, UnitRect::new(my.x, best_y, my.w, my.h));
        }
        result
    }

    /// `BuildPositionXY`.
    fn build_position_xy(&mut self, mut rects: Vec<UnitRect>, my: UnitRect) {
        self.targets.clear();
        self.x_sorted_rects = rects.clone();
        self.y_sorted_rects = rects.clone();
        self.x_sorted_rects.sort_by_key(|r| r.x);
        self.y_sorted_rects.sort_by_key(|r| r.y);
        rects.sort_by_key(|r| r.x);

        let mut tree = SegTree::init(&rects);

        let mut candidate_x = std::collections::BTreeSet::new();
        for r in &rects {
            let pos = r.x + r.w;
            if pos + my.w <= BUTTON_SIZE_SCALE {
                candidate_x.insert(pos);
            }
            let pos = r.x - my.w;
            if pos >= 0 {
                candidate_x.insert(pos);
            }
        }
        candidate_x.insert(0);
        candidate_x.insert(BUTTON_SIZE_SCALE - my.w);

        // priority_queue whose top is the rect with the smallest right edge
        let mut out: std::collections::BinaryHeap<std::cmp::Reverse<(i32, usize)>> =
            std::collections::BinaryHeap::new();
        let mut index = 0usize;
        for &current_x in &candidate_x {
            while index < rects.len() && rects[index].x < current_x + my.w {
                let seg = tree.discretization(rects[index].y, rects[index].y + rects[index].h);
                tree.add(seg.0, seg.1, 0);
                out.push(std::cmp::Reverse((rects[index].x + rects[index].w, index)));
                index += 1;
            }
            while let Some(&std::cmp::Reverse((right, top))) = out.peek() {
                if right > current_x {
                    break;
                }
                let r = rects[top];
                let seg = tree.discretization(r.y, r.y + r.h);
                tree.delete(seg.0, seg.1, 0);
                out.pop();
            }
            for (a, b) in tree.query(my.h) {
                self.targets.push((current_x, a));
                self.targets.push((current_x, b - my.h));
            }
        }
    }

    /// `FindSizeWH`.
    pub fn find_size_wh(&self, mut rects: Vec<UnitRect>, mut my: UnitRect) -> UnitRect {
        my.w = my.w.clamp(BUTTON_SIZE_MINIMUM, BUTTON_SIZE_MAXIMUM);
        my.h = my.h.clamp(BUTTON_SIZE_MINIMUM, BUTTON_SIZE_MAXIMUM);
        my.w = my.w.min(BUTTON_SIZE_SCALE - my.x);
        my.h = my.h.min(BUTTON_SIZE_SCALE - my.y);
        rects.retain(|r| my.is_overlap(r));
        if rects.is_empty() {
            return my;
        }
        rects.sort_by(|l, r| {
            if l.x != r.x {
                l.x.cmp(&r.x)
            } else {
                r.y.cmp(&l.y)
            }
        });
        let (mut read, mut write, mut comp) = (1usize, 1usize, 0usize);
        while read < rects.len() {
            if rects[read].y >= rects[comp].y {
                read += 1;
                continue;
            }
            rects[write] = rects[read];
            comp = write;
            write += 1;
            read += 1;
        }
        rects.truncate(write);

        let mut delta = i64::MAX;
        let mut result = my;
        let calc = |nh: i64, nw: i64| -> i64 {
            (my.h as i64 - nh) * (my.h as i64 - nh) + (my.w as i64 - nw) * (my.w as i64 - nw)
        };
        for index in 0..rects.len() - 1 {
            let limit_h = rects[index].y - my.y;
            let limit_w = rects[index + 1].x - my.x;
            if limit_h.min(limit_w) >= BUTTON_SIZE_MINIMUM
                && delta > calc(limit_h as i64, limit_w as i64)
            {
                delta = calc(limit_h as i64, limit_w as i64);
                result.h = limit_h;
                result.w = limit_w;
            }
        }
        let limit_h = rects.last().expect("non-empty").y - my.y;
        let limit_w = rects[0].x - my.x;
        if limit_h >= BUTTON_SIZE_MINIMUM && delta > calc(limit_h as i64, my.w as i64) {
            delta = calc(limit_h as i64, my.w as i64);
            result.h = limit_h;
            result.w = my.w;
        }
        if limit_w >= BUTTON_SIZE_MINIMUM && delta > calc(my.h as i64, limit_w as i64) {
            result.h = my.h;
            result.w = limit_w;
        }
        result
    }

    /// `NewButton`: the index of the new button.
    pub fn new_button(&mut self) -> usize {
        let mut b = TouchButton::new(BehaviorKind::bind("", LabelType::Plain, ""));
        b.update_screen_from_unit_rect(self.screen_size);
        self.touch_buttons.push(b);
        self.touch_buttons.len() - 1
    }

    /// `DeleteSelectedButton`.
    pub fn delete_selected_button(&mut self) {
        if let Some(i) = self.selected_button {
            self.touch_buttons.remove(i);
        }
        self.reset_button_pointers();
        self.unsaved_changes = false;
    }

    fn virtually_visible(&self, b: &TouchButton) -> bool {
        b.visibilities
            .iter()
            .all(|v| v.parity == self.virtual_visibilities[v.ty])
    }

    /// `IsRectOverlapping`.
    pub fn is_rect_overlapping(&self, my: UnitRect, shape: ButtonShape) -> bool {
        let my = self.hitbox(my, shape);
        self.touch_buttons.iter().enumerate().any(|(i, b)| {
            self.selected_button != Some(i)
                && self.virtually_visible(b)
                && my.is_overlap(&self.hitbox(b.unit_rect, b.shape))
        })
    }

    /// `UpdatePosition`.
    pub fn update_position(
        &mut self,
        my: UnitRect,
        shape: ButtonShape,
        ignore: bool,
    ) -> Option<UnitRect> {
        let my = self.hitbox(my, shape);
        let rects: Vec<UnitRect> = self
            .touch_buttons
            .iter()
            .enumerate()
            .filter(|(i, b)| {
                !(self.selected_button == Some(*i) && !ignore) && self.virtually_visible(b)
            })
            .map(|(_, b)| self.hitbox(b.unit_rect, b.shape))
            .collect();
        self.find_position_xy(&rects, my)
    }

    /// `ResetButtonPointers`.
    pub fn reset_button_pointers(&mut self) {
        self.selected_button = None;
        self.sample_button = None;
        self.shown_rect = None;
    }

    /// `RemakeSampleButton`.
    pub fn remake_sample_button(&mut self) {
        self.sample_button = Some(Box::new(TouchButton::new(BehaviorKind::bind(
            "",
            LabelType::Plain,
            "",
        ))));
    }

    /// `IsButtonEditing`.
    pub fn is_button_editing(&self) -> bool {
        self.selected_button.is_some() || self.sample_button.is_some()
    }

    /// `RequiredPopup`.
    pub fn required_popup(&mut self) -> PopupParam {
        let r = self.popup_param;
        self.popup_param.popup_type = PopupType::NumPopups;
        r
    }

    /// `AnyIssueNotResolved`.
    pub fn any_issue_not_resolved(&self) -> bool {
        self.issue_param.iter().any(|i| !i.resolved)
    }

    /// `Issues`.
    pub fn issues(&mut self) -> [IssueParam; NUM_ISSUES] {
        let r = self.issue_param;
        for i in &mut self.issue_param {
            i.resolved = true;
        }
        r
    }

    /// `UpdateSampleButton`.
    pub fn update_sample_button(&mut self, src: &TouchButton) {
        let label = src.behavior.label(&self.sh);
        let screen_size = self.screen_size;
        let sample = self
            .sample_button
            .as_mut()
            .expect("Sample button not created");
        sample.unit_rect = src.unit_rect;
        sample.shape = src.shape;
        sample.visibilities = src.visibilities.clone();
        sample.behavior = Behavior::new(BehaviorKind::bind(&label.label, label.ty, ""));
        sample.unit_rect = calculate_hitbox(screen_size, sample.unit_rect, sample.shape);
        sample.update_screen_from_unit_rect(screen_size);
    }

    /// `GetButtonsEditor` (updates the editor visibilities).
    pub fn update_buttons_visibility_editor(&mut self) {
        let vv = self.virtual_visibilities;
        for b in &mut self.touch_buttons {
            b.update_visibility(&vv);
        }
    }

    /// The button a [`ButtonRef`] names.
    pub fn button(&self, r: ButtonRef) -> Option<&TouchButton> {
        match r {
            ButtonRef::Index(i) => self.touch_buttons.get(i),
            ButtonRef::Sample => self.sample_button.as_deref(),
        }
    }

    /// The button a [`ButtonRef`] names, mutably.
    pub fn button_mut(&mut self, r: ButtonRef) -> Option<&mut TouchButton> {
        match r {
            ButtonRef::Index(i) => self.touch_buttons.get_mut(i),
            ButtonRef::Sample => self.sample_button.as_deref_mut(),
        }
    }

    /// `m_pSelectedButton->...` convenience.
    pub fn selected(&self) -> Option<&TouchButton> {
        self.selected_button.and_then(|i| self.touch_buttons.get(i))
    }
}

/// `ParseDirectTouchIngameMode`.
fn parse_direct_touch_ingame_mode(v: Option<&Value>) -> Option<DirectTouchIngameMode> {
    match v {
        Some(Value::Bool(b)) => Some(if *b {
            DirectTouchIngameMode::Action
        } else {
            DirectTouchIngameMode::Disabled
        }),
        Some(Value::String(s)) => {
            match DIRECT_TOUCH_INGAME_MODE_NAMES.iter().position(|n| n == s) {
                Some(i) => Some(DirectTouchIngameMode::ALL[i]),
                None => {
                    log_error(&format!(
                        "Failed to parse configuration: attribute 'direct-touch-ingame' specifies unknown value '{s}'"
                    ));
                    None
                }
            }
        }
        _ => {
            log_error(
                "Failed to parse configuration: attribute 'direct-touch-ingame' must specify a string",
            );
            None
        }
    }
}

/// `ParseDirectTouchSpectateMode`.
fn parse_direct_touch_spectate_mode(v: Option<&Value>) -> Option<DirectTouchSpectateMode> {
    match v {
        Some(Value::Bool(b)) => Some(if *b {
            DirectTouchSpectateMode::Aim
        } else {
            DirectTouchSpectateMode::Disabled
        }),
        Some(Value::String(s)) => {
            match DIRECT_TOUCH_SPECTATE_MODE_NAMES.iter().position(|n| n == s) {
                Some(i) => Some(DirectTouchSpectateMode::ALL[i]),
                None => {
                    log_error(&format!(
                        "Failed to parse configuration: attribute 'direct-touch-spectate' specifies unknown value '{s}'"
                    ));
                    None
                }
            }
        }
        _ => {
            log_error(
                "Failed to parse configuration: attribute 'direct-touch-spectate' must specify a string",
            );
            None
        }
    }
}

/// `ParseColor`.
fn parse_color(v: Option<&Value>, attribute: &str, default: Option<ColorRgba>) -> Option<ColorRgba> {
    if v.is_none() && default.is_some() {
        return default;
    }
    let Some(s) = v.and_then(Value::as_str) else {
        log_error(&format!(
            "Failed to parse configuration: attribute '{attribute}' must specify a string"
        ));
        return None;
    };
    match renet_console::color::color_parse_rgba(s.as_bytes()) {
        Some(c) => Some(ColorRgba::new(c.x, c.y, c.z, c.a)),
        None => {
            log_error(&format!(
                "Failed to parse configuration: attribute '{attribute}' specifies invalid color value '{s}'"
            ));
            None
        }
    }
}

/// `ParseButton`.
fn parse_button(obj: &Value) -> Option<TouchButton> {
    if !obj.is_object() {
        log_error("Failed to parse touch button: must be an object");
        return None;
    }
    let parse_position_size = |attribute: &str, min: i32, max: i32| -> Option<i32> {
        match obj.get(attribute).and_then(Value::as_i64) {
            Some(v) if (min as i64..=max as i64).contains(&v) => Some(v as i32),
            _ => {
                log_error(&format!(
                    "Failed to parse touch button: attribute '{attribute}' must specify an integer between '{min}' and '{max}'"
                ));
                None
            }
        }
    };
    let w = parse_position_size("w", BUTTON_SIZE_MINIMUM, BUTTON_SIZE_MAXIMUM)?;
    let h = parse_position_size("h", BUTTON_SIZE_MINIMUM, BUTTON_SIZE_MAXIMUM)?;
    let x = parse_position_size("x", 0, BUTTON_SIZE_SCALE - w)?;
    let y = parse_position_size("y", 0, BUTTON_SIZE_SCALE - h)?;

    let Some(shape_str) = obj.get("shape").and_then(Value::as_str) else {
        log_error("Failed to parse touch button: attribute 'shape' must specify a string");
        return None;
    };
    let Some(shape_index) = SHAPE_NAMES.iter().position(|n| *n == shape_str) else {
        log_error(&format!(
            "Failed to parse touch button: attribute 'shape' specifies unknown value '{shape_str}'"
        ));
        return None;
    };

    let Some(visibilities) = obj.get("visibilities").and_then(Value::as_array) else {
        log_error("Failed to parse touch button: attribute 'visibilities' must specify an array");
        return None;
    };
    let mut parsed_visibilities: Vec<ButtonVisibility> = Vec::new();
    for (index, v) in visibilities.iter().enumerate() {
        let Some(s) = v.as_str() else {
            log_error(&format!(
                "Failed to parse touch button: attribute 'visibilities' does not specify string at index '{index}'"
            ));
            return None;
        };
        let parity = !s.starts_with('-');
        let name = if parity { s } else { &s[1..] };
        let Some(ty) = VISIBILITY_IDS.iter().position(|n| *n == name) else {
            log_error(&format!(
                "Failed to parse touch button: attribute 'visibilities' specifies unknown value '{name}' at index '{index}'"
            ));
            return None;
        };
        if parsed_visibilities.iter().any(|o| o.ty == ty) {
            log_error(&format!(
                "Failed to parse touch button: attribute 'visibilities' specifies duplicate value '{name}' at '{index}'"
            ));
            return None;
        }
        parsed_visibilities.push(ButtonVisibility { ty, parity });
    }

    let Some(behavior) = parse_behavior(obj.get("behavior")) else {
        log_error(
            "Failed to parse touch button: failed to parse attribute 'behavior' (see details above)",
        );
        return None;
    };

    let mut b = TouchButton::new(behavior);
    b.unit_rect = UnitRect::new(x, y, w, h);
    b.shape = ButtonShape::ALL[shape_index];
    b.visibilities = parsed_visibilities;
    Some(b)
}

/// `ParseBehavior`.
fn parse_behavior(obj: Option<&Value>) -> Option<BehaviorKind> {
    let Some(obj) = obj.filter(|v| v.is_object()) else {
        log_error("Failed to parse touch button behavior: must be an object");
        return None;
    };
    let Some(ty) = obj.get("type").and_then(Value::as_str) else {
        log_error("Failed to parse touch button behavior: attribute 'type' must specify a string");
        return None;
    };
    match ty {
        BEHAVIOR_TYPE_PREDEFINED => parse_predefined_behavior(obj),
        BEHAVIOR_TYPE_BIND => parse_bind_behavior(obj),
        BEHAVIOR_TYPE_BIND_TOGGLE => parse_bind_toggle_behavior(obj),
        other => {
            log_error(&format!(
                "Failed to parse touch button behavior: attribute 'type' specifies unknown value '{other}'"
            ));
            None
        }
    }
}

/// `ParsePredefinedBehavior`.
fn parse_predefined_behavior(obj: &Value) -> Option<BehaviorKind> {
    let Some(id) = obj.get("id").and_then(Value::as_str) else {
        log_error(&format!(
            "Failed to parse touch button behavior of type '{BEHAVIOR_TYPE_PREDEFINED}': attribute 'id' must specify a string"
        ));
        return None;
    };
    if id == "extra-menu" {
        return parse_extra_menu_behavior(obj);
    }
    let r = BehaviorKind::predefined(id);
    if r.is_none() {
        log_error(&format!(
            "Failed to parse touch button behavior of type '{BEHAVIOR_TYPE_PREDEFINED}': attribute 'id' specifies unknown value '{id}'"
        ));
    }
    r
}

/// `ParseExtraMenuBehavior`.
fn parse_extra_menu_behavior(obj: &Value) -> Option<BehaviorKind> {
    let number = obj.get("number");
    let n = match number {
        None => 0,
        Some(v) => match v.as_i64() {
            Some(num) if (1..=MAX_EXTRA_MENU_NUMBER as i64).contains(&num) => (num - 1) as i32,
            _ => {
                log_error(&format!(
                    "Failed to parse touch button behavior of type '{BEHAVIOR_TYPE_PREDEFINED}' and ID 'extra-menu': attribute 'number' must specify an integer between '1' and '{MAX_EXTRA_MENU_NUMBER}'"
                ));
                return None;
            }
        },
    };
    Some(BehaviorKind::extra_menu(n))
}

fn parse_label_type_value(
    v: Option<&Value>,
    err_type: impl Fn() -> String,
    err_value: impl Fn(&str) -> String,
) -> Option<LabelType> {
    match v {
        None => Some(LabelType::Plain),
        Some(Value::String(s)) => match parse_label_type(s) {
            Some(t) => Some(t),
            None => {
                log_error(&err_value(s));
                None
            }
        },
        _ => {
            log_error(&err_type());
            None
        }
    }
}

/// `ParseBindBehavior`.
fn parse_bind_behavior(obj: &Value) -> Option<BehaviorKind> {
    let t = BEHAVIOR_TYPE_BIND;
    let Some(label) = obj.get("label").and_then(Value::as_str) else {
        log_error(&format!(
            "Failed to parse touch button behavior of type '{t}': attribute 'label' must specify a string"
        ));
        return None;
    };
    let label_type = parse_label_type_value(
        obj.get("label-type"),
        || {
            format!(
                "Failed to parse touch button behavior of type '{t}': attribute 'label-type' must specify a string"
            )
        },
        |s| {
            format!(
                "Failed to parse touch button behavior of type '{t}': attribute 'label-type' specifies unknown value '{s}'"
            )
        },
    )?;
    let Some(command) = obj.get("command").and_then(Value::as_str) else {
        log_error(&format!(
            "Failed to parse touch button behavior of type '{t}': attribute 'command' must specify a string"
        ));
        return None;
    };
    Some(BehaviorKind::bind(label, label_type, command))
}

/// `ParseBindToggleBehavior`.
fn parse_bind_toggle_behavior(obj: &Value) -> Option<BehaviorKind> {
    let t = BEHAVIOR_TYPE_BIND_TOGGLE;
    let Some(commands) = obj.get("commands").and_then(Value::as_array) else {
        log_error(&format!(
            "Failed to parse touch button behavior of type '{t}': attribute 'commands' must specify an array with at least 2 entries"
        ));
        return None;
    };
    if commands.len() < 2 {
        log_error(&format!(
            "Failed to parse touch button behavior of type '{t}': attribute 'commands' must specify an array with at least 2 entries"
        ));
        return None;
    }
    let mut parsed = Vec::with_capacity(commands.len());
    for (i, c) in commands.iter().enumerate() {
        if !c.is_object() {
            log_error(&format!(
                "Failed to parse touch button behavior of type '{t}': failed to parse command at index '{i}': attribute 'commands' must specify an array of objects"
            ));
            return None;
        }
        let Some(label) = c.get("label").and_then(Value::as_str) else {
            log_error(&format!(
                "Failed to parse touch button behavior of type '{t}': failed to parse command at index '{i}': attribute 'label' must specify a string"
            ));
            return None;
        };
        let label_type = parse_label_type_value(
            c.get("label-type"),
            || {
                format!(
                    "Failed to parse touch button behavior of type '{t}': failed to parse command at index '{i}': attribute 'label-type' must specify a string"
                )
            },
            |s| {
                format!(
                    "Failed to parse touch button behavior of type '{t}': failed to parse command at index '{i}': attribute 'label-type' specifies unknown value '{s}'"
                )
            },
        )?;
        let Some(command) = c.get("command").and_then(Value::as_str) else {
            log_error(&format!(
                "Failed to parse touch button behavior of type '{t}': failed to parse command at index '{i}': attribute 'command' must specify a string"
            ));
            return None;
        };
        parsed.push(BindCommand {
            label: label.to_owned(),
            label_type,
            command: command.to_owned(),
        });
    }
    Some(BehaviorKind::bind_toggle(parsed))
}

/// The segment tree of `BuildPositionXY` (`CTree`).
struct SegTree {
    order: Vec<i32>,
    /// (x, y, z, w) per node.
    tree: Vec<[i32; 4]>,
    zone: Vec<(i32, i32)>,
}

impl SegTree {
    fn init(rects: &[UnitRect]) -> Self {
        let mut order = Vec::with_capacity(rects.len() * 2 + 2);
        for r in rects {
            order.push(r.y);
            order.push(r.y + r.h);
        }
        order.push(0);
        order.push(BUTTON_SIZE_SCALE);
        order.sort_unstable();
        order.dedup();
        let mut t = SegTree {
            tree: vec![[-1, -1, 0, 0]; order.len() * 4],
            zone: Vec::new(),
            order,
        };
        let end = t.order.len() as i32 - 2;
        t.new_node(0, end, 0);
        t
    }

    fn new_node(&mut self, start: i32, end: i32, cur: usize) {
        if self.tree[cur][0] != -1 {
            return;
        }
        self.tree[cur] = [start, end, 0, 0];
    }

    fn add(&mut self, start: i32, end: i32, cur: usize) {
        self.tree[cur][2] += 1;
        if self.tree[cur][0] == start && self.tree[cur][1] == end {
            self.tree[cur][3] += 1;
            return;
        }
        let mid = (self.tree[cur][0] + self.tree[cur][1]) / 2;
        let y = self.tree[cur][1];
        let x = self.tree[cur][0];
        self.new_node(mid + 1, y, cur * 2 + 2);
        self.new_node(x, mid, cur * 2 + 1);
        if start <= mid {
            self.add(start, mid.min(end), cur * 2 + 1);
        }
        if end > mid {
            self.add((mid + 1).max(start), end, cur * 2 + 2);
        }
    }

    fn delete(&mut self, start: i32, end: i32, cur: usize) {
        self.tree[cur][2] -= 1;
        if self.tree[cur][0] == start && self.tree[cur][1] == end {
            self.tree[cur][3] -= 1;
            return;
        }
        let mid = (self.tree[cur][0] + self.tree[cur][1]) / 2;
        if start <= mid {
            self.delete(start, mid.min(end), cur * 2 + 1);
        }
        if end > mid {
            self.delete((mid + 1).max(start), end, cur * 2 + 2);
        }
    }

    fn inner_query(&mut self, start: usize) {
        let mut stack = vec![start];
        while let Some(cur) = stack.pop() {
            let n = self.tree[cur];
            if n[3] > 0 {
                self.zone.push((n[0], n[1]));
                continue;
            }
            if n[0] == n[1] || n[2] == 0 {
                continue;
            }
            if self.tree[cur * 2 + 2][0] != -1 && self.tree[cur * 2 + 2][2] > 0 {
                stack.push(cur * 2 + 2);
            }
            if self.tree[cur * 2 + 1][0] != -1 && self.tree[cur * 2 + 1][2] > 0 {
                stack.push(cur * 2 + 1);
            }
        }
    }

    fn query(&mut self, length: i32) -> Vec<(i32, i32)> {
        self.zone.clear();
        self.inner_query(0);
        if self.zone.is_empty() {
            return vec![(0, BUTTON_SIZE_SCALE)];
        }
        for z in &mut self.zone {
            z.0 = self.order[z.0 as usize];
            z.1 = self.order[z.1 as usize + 1];
        }
        if self.zone[0].0 < length {
            self.zone[0].0 = 0;
        }
        for i in 1..self.zone.len() {
            if self.zone[i - 1].1 + length <= self.zone[i].0 {
                continue;
            }
            self.zone[i].0 = self.zone[i - 1].0;
            self.zone[i - 1].0 = -1;
        }
        let last = self.zone.len() - 1;
        if self.zone[last].1 + length > BUTTON_SIZE_SCALE {
            self.zone[last].1 = BUTTON_SIZE_SCALE;
        }
        self.zone.retain(|z| z.0 != -1);
        let mut free = Vec::with_capacity(self.zone.len());
        if self.zone[0].0 != 0 {
            free.push((0, self.zone[0].0));
        }
        for i in 1..self.zone.len() {
            free.push((self.zone[i - 1].1, self.zone[i].0));
        }
        if self.zone.last().expect("non-empty").1 != BUTTON_SIZE_SCALE {
            free.push((self.zone.last().expect("non-empty").1, BUTTON_SIZE_SCALE));
        }
        free
    }

    fn discretization(&self, start: i32, end: i32) -> (i32, i32) {
        let a = self.order.partition_point(|&v| v < start) as i32;
        let b = self.order.partition_point(|&v| v < end) as i32 - 1;
        (a, b)
    }
}

impl Component for TouchControls {
    crate::component_any!();

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        self.refresh_screen_size(ctx);
        if !self.load_configuration_from_file(ctx, TYPE_ALL) {
            ctx.client.add_warning(Warning::new(
                &localize("Error loading touch controls"),
                &localize(
                    "Could not load touch controls from file. See local console for details.",
                ),
            ));
        }
    }

    fn on_reset(&mut self, _ctx: &mut Ctx<'_>) {
        self.reset_buttons();
        self.editing_active = false;
    }

    fn on_window_resize(&mut self, ctx: &mut Ctx<'_>) {
        self.refresh_screen_size(ctx);
        self.reset_buttons();
        let screen_size = self.screen_size;
        for b in &mut self.touch_buttons {
            b.update_screen_from_unit_rect(screen_size);
        }
    }

    fn on_touch_state(&mut self, ctx: &mut Ctx<'_>, states: &mut Vec<TouchFingerState>) -> bool {
        if ctx.config().cl_touch_controls == 0 {
            return false;
        }
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return false;
        }
        if ctx.comps.chat().is_active()
            || ctx.comps.game_console().is_active()
            || ctx.comps.menus().is_active()
            || ctx.comps.emoticon().is_active()
            || ctx.comps.spectator().is_active()
            || self.preview_all_buttons
        {
            self.reset_buttons();
            return false;
        }
        self.refresh_screen_size(ctx);

        let s = states.clone();
        if self.editing_active {
            self.update_buttons_editor(ctx, &s);
        } else {
            self.update_buttons_game(ctx, &s);
        }
        states.clear();
        true
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        if ctx.config().cl_touch_controls == 0 {
            return;
        }
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return;
        }
        if ctx.comps.chat().is_active()
            || ctx.comps.emoticon().is_active()
            || ctx.comps.spectator().is_active()
        {
            return;
        }
        self.refresh_screen_size(ctx);
        let screen_size = self.screen_size;

        if self.editing_active {
            self.update_buttons_visibility_editor();
            crate::ui_glue::with_ui(ctx, |ui, _| {
                ui.gfx.map_screen_to_size(screen_size.x, screen_size.y);
                self.render_buttons_editor(ui);
            });
            return;
        }
        self.selected_button = None;
        self.sample_button = None;
        self.unsaved_changes = false;
        let values = self.visibility_values(ctx);
        for b in &mut self.touch_buttons {
            b.update_visibility(&values);
        }
        crate::ui_glue::with_ui(ctx, |ui, _| {
            ui.gfx.map_screen_to_size(screen_size.x, screen_size.y);
            self.render_buttons_game(ui);
        });
    }
}
