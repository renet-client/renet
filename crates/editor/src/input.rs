//! The engine input and client clock as the UI crate's [`UiInput`] and
//! [`UiClient`] (the editor's copy of the game client's `ui_glue`).

use renet_client::input::EngineInput;
use renet_console::keys;
use renet_ui::input::{UiClient, UiInput};

/// `IInput` for the editor's UI.
pub struct EditorUiInput<'a>(pub &'a mut dyn EngineInput);

impl UiInput for EditorUiInput<'_> {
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
pub struct EditorUiClient {
    pub global_time: f32,
    pub render_frame_time: f32,
}

impl UiClient for EditorUiClient {
    fn global_time(&self) -> f32 {
        self.global_time
    }
    fn render_frame_time(&self) -> f32 {
        self.render_frame_time
    }
}
