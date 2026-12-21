//! The input the UI reads: the slice of `IInput` (`engine/input.h`) that
//! `CUi`, `CLineInput`, `CScrollRegion` and `CListBox` call.
//!
//! The engine client implements [`UiInput`] on top of its input state (key
//! states, touch fingers, clipboard, IME composition and candidates) and
//! converts its events into [`InputEvent`] for [`crate::Ui::on_input`].

use renet_graphics::Vec2;

pub use renet_console::keys;

/// `IInput::FLAG_PRESS` …
pub const FLAG_PRESS: i32 = 1 << 0;
pub const FLAG_RELEASE: i32 = 1 << 1;
pub const FLAG_TEXT: i32 = 1 << 2;
pub const FLAG_REPEAT: i32 = 1 << 3;

/// `IInput::CEvent`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputEvent {
    pub flags: i32,
    pub key: i32,
    pub input_count: u32,
    /// `m_aText` (at most 31 bytes upstream).
    pub text: String,
}

/// `IInput::ECursorType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorType {
    None,
    Mouse,
    Joystick,
}

/// `IInput::CTouchFingerState`: the finger's normalized position and delta
/// (the finger identity and press time are not used by the UI).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TouchFingerState {
    pub position: Vec2,
    pub delta: Vec2,
}

/// What the UI asks of the input system.
pub trait UiInput {
    /// `KeyIsPressed`.
    fn key_is_pressed(&self, key: i32) -> bool;
    /// `KeyPress`: pressed during this update.
    fn key_press(&self, key: i32) -> bool;
    /// `ModifierIsPressed` (Ctrl or GUI).
    fn modifier_is_pressed(&self) -> bool;
    /// `ShiftIsPressed`.
    fn shift_is_pressed(&self) -> bool;
    /// `AltIsPressed`.
    fn alt_is_pressed(&self) -> bool;
    /// `TouchFingerStates`.
    fn touch_finger_states(&self) -> Vec<TouchFingerState> {
        Vec::new()
    }
    /// `GetClipboardText`.
    fn clipboard_text(&mut self) -> String;
    /// `SetClipboardText`.
    fn set_clipboard_text(&mut self, text: &str);
    /// `StartTextInput`.
    fn start_text_input(&mut self);
    /// `StopTextInput`.
    fn stop_text_input(&mut self);
    /// `EnsureScreenKeyboardShown`.
    fn ensure_screen_keyboard_shown(&mut self) {}
    /// `GetComposition`.
    fn composition(&self) -> &str {
        ""
    }
    /// `HasComposition`.
    fn has_composition(&self) -> bool {
        !self.composition().is_empty()
    }
    /// `GetCompositionCursor` (a byte offset into the composition).
    fn composition_cursor(&self) -> i32 {
        0
    }
    /// `GetCompositionLength`.
    fn composition_length(&self) -> i32 {
        self.composition().len() as i32
    }
    /// `GetCandidate`.
    fn candidate(&self, _index: i32) -> &str {
        ""
    }
    /// `GetCandidateCount`.
    fn candidate_count(&self) -> i32 {
        0
    }
    /// `GetCandidateSelectedIndex`.
    fn candidate_selected_index(&self) -> i32 {
        -1
    }
    /// `SetCompositionWindowPosition`.
    fn set_composition_window_position(&mut self, _x: f32, _y: f32, _h: f32) {}
}

/// The engine client the UI reads its clock from (`IClient::GlobalTime`,
/// `IClient::RenderFrameTime`).
pub trait UiClient {
    /// `GlobalTime` in seconds.
    fn global_time(&self) -> f32;
    /// `RenderFrameTime` in seconds.
    fn render_frame_time(&self) -> f32;
}

/// Fixed client times, for callers (and tests) that read them once a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClientTimes {
    pub global_time: f32,
    pub render_frame_time: f32,
}

impl UiClient for ClientTimes {
    fn global_time(&self) -> f32 {
        self.global_time
    }
    fn render_frame_time(&self) -> f32 {
        self.render_frame_time
    }
}
