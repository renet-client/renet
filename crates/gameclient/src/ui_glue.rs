//! The engine side of the UI crate's interfaces: the engine input as
//! [`UiInput`] (`IInput` as `CUi`/`CLineInput` see it) and the client clock
//! as [`UiClient`].

use renet_client::input::EngineInput;
use renet_console::keys;
use renet_ui::input::{UiClient, UiInput};

/// `IInput` for the UI.
pub struct EngineUiInput<'a>(pub &'a mut dyn EngineInput);

impl UiInput for EngineUiInput<'_> {
    fn key_is_pressed(&self, key: i32) -> bool {
        self.0.key_is_pressed(key)
    }
    fn key_press(&self, key: i32) -> bool {
        self.0.state().key_press(key)
    }
    fn modifier_is_pressed(&self) -> bool {
        self.0.modifier_is_pressed()
    }
    fn shift_is_pressed(&self) -> bool {
        self.0.shift_is_pressed()
    }
    fn alt_is_pressed(&self) -> bool {
        self.0.key_is_pressed(keys::KEY_LALT) || self.0.key_is_pressed(keys::KEY_RALT)
    }
    fn clipboard_text(&mut self) -> String {
        self.0.clipboard_text()
    }
    fn set_clipboard_text(&mut self, text: &str) {
        self.0.set_clipboard_text(text);
    }
    fn start_text_input(&mut self) {
        self.0.start_text_input();
    }
    fn stop_text_input(&mut self) {
        self.0.stop_text_input();
    }
    fn ensure_screen_keyboard_shown(&mut self) {
        self.0.ensure_screen_keyboard_shown();
    }
    fn touch_finger_states(&self) -> Vec<renet_ui::input::TouchFingerState> {
        self.0
            .state()
            .touch_finger_states()
            .iter()
            .map(|s| renet_ui::input::TouchFingerState {
                position: renet_graphics::Vec2::new(s.position.0, s.position.1),
                delta: renet_graphics::Vec2::new(s.delta.0, s.delta.1),
            })
            .collect()
    }
    fn composition(&self) -> &str {
        self.0.state().composition()
    }
    fn composition_cursor(&self) -> i32 {
        self.0.composition_cursor()
    }
    fn set_composition_window_position(&mut self, x: f32, y: f32, h: f32) {
        self.0.set_composition_window_position(x, y, h);
    }
}

/// `IClient::GlobalTime` / `RenderFrameTime` for the UI.
pub struct EngineUiClient {
    pub global_time: f32,
    pub render_frame_time: f32,
}

impl EngineUiClient {
    pub fn from_client(client: &renet_client::Client) -> Self {
        EngineUiClient {
            global_time: client.global_time(),
            render_frame_time: client.render_frame_time(),
        }
    }
}

impl UiClient for EngineUiClient {
    fn global_time(&self) -> f32 {
        self.global_time
    }
    fn render_frame_time(&self) -> f32 {
        self.render_frame_time
    }
}

/// Runs `f` with the UI (`Ui()` with its graphics, text renderer, input and
/// clock) and the rest of the game client. The engine input is lent to the
/// UI for the call (`ctx.client.input` is a headless stand-in meanwhile),
/// and the graphics and text renderer are borrowed by the UI: inside `f`,
/// draw through `ui.gfx` and `ui.text`. `None` without a text renderer
/// (headless).
pub fn with_ui<R>(
    ctx: &mut crate::component::Ctx<'_>,
    f: impl FnOnce(&mut renet_ui::UiCtx<'_>, &mut crate::component::Ctx<'_>) -> R,
) -> Option<R> {
    let text_rc = ctx.media.text.clone()?;
    let gfx_rc = ctx.media.graphics.clone();
    let ui_client = EngineUiClient::from_client(ctx.client);
    let stand_in = renet_client::UiStandInInput::snapshot(&*ctx.client.input);
    let mut input: Box<dyn EngineInput> =
        std::mem::replace(&mut ctx.client.input, Box::new(stand_in));
    let was_ui_sounds = ctx.gs.extented.menu_ui_sounds != 0;
    let (r, sound_events, sound_previews) = {
        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.borrow_mut();
        let mut ui = ctx.media.ui.borrow_mut();
        {
            // the g_Config values CUi reads
            let c = ctx.client.config();
            ui.config = renet_ui::UiConfig {
                ui_mousesens: c.ui_mousesens,
                ui_controller_sens: c.ui_controller_sens,
                ui_smooth_scroll_time: c.ui_smooth_scroll_time,
                cl_back_button: c.cl_back_button,
                cl_back_button_x: c.cl_back_button_x,
                cl_back_button_y: c.cl_back_button_y,
            };
            let ext = &ctx.gs.extented;
            ui.anim_config = renet_ui::UiAnimConfig {
                menu_anim_hover: ext.menu_anim_hover != 0,
                menu_anim_settings: ext.menu_anim_settings != 0,
                menu_anim_other: ext.menu_anim_other != 0,
            };
            ui.ui_sounds_enabled = ext.menu_ui_sounds != 0;
        }
        let mut ui_input = EngineUiInput(&mut *input);
        let r = {
            let mut uictx = ui.ctx(&mut gfx, &mut text, &mut ui_input, &ui_client);
            f(&mut uictx, ctx)
        };
        let events = ui.take_sound_events();
        let previews = ui.take_sound_previews();
        (r, events, previews)
    };
    let stand_in = std::mem::replace(&mut ctx.client.input, input);
    // `SetActiveJoystick` from the UI pass, applied to the real input
    if let Some(index) = stand_in.pending_active_joystick()
        && let Some(guid) = ctx.client.input.set_active_joystick(index)
    {
        ctx.client.config_mut().inp_controller_guid = guid;
    }
    let now_ui_sounds = ctx.gs.extented.menu_ui_sounds != 0;
    if !sound_events.is_empty() || !sound_previews.is_empty() || (!was_ui_sounds && now_ui_sounds) {
        let storage = ctx.client.storage.clone();
        let cfg = ctx.client.config().clone();
        let sound = ctx.media.sound.borrow();
        let mut events = sound_events;
        if !was_ui_sounds && now_ui_sounds {
            events.push(renet_ui::UiSoundKind::Checkbox);
        }
        ctx.gs
            .ui_sounds
            .play_events(&sound, &storage, &cfg, &ctx.gs.extented, &events);
        for clip_choice in sound_previews {
            ctx.gs
                .ui_sounds
                .play_preview(&sound, &storage, &cfg, &ctx.gs.extented, clip_choice);
        }
    }
    Some(r)
}
