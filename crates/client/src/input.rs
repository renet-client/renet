//! The platform-independent part of `engine/client/input.{h,cpp}`
//! (`CInput`): the per-frame event list, the key state arrays, the input
//! counter, the update-time average, key-name lookup and the SDL → key code
//! translation rules. A platform backend (SDL, or nothing when headless)
//! feeds raw events into [`InputState`]; the client talks to it through
//! [`EngineInput`].

use renet_console::keys::{self, KEY_FIRST, KEY_LAST, KEY_UNKNOWN};
use renet_net::time::time_freq;

/// `IInput::FLAG_PRESS` …
pub const FLAG_PRESS: i32 = 1 << 0;
pub const FLAG_RELEASE: i32 = 1 << 1;
pub const FLAG_TEXT: i32 = 1 << 2;
pub const FLAG_REPEAT: i32 = 1 << 3;

/// `IInput::CEvent`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputEvent {
    pub flags: i32,
    pub key: i32,
    pub input_count: u32,
    /// `m_aText[32]` (`SDL_TEXTINPUTEVENT_TEXT_SIZE`).
    pub text: String,
}

/// The input interface the engine client uses (`IEngineInput`).
pub trait EngineInput {
    /// `Init`.
    fn init(&mut self) {}
    /// `Update`: polls the platform; `true` when the window asked to quit.
    fn update(&mut self) -> bool;
    fn shutdown(&mut self) {}
    fn key_is_pressed(&self, key: i32) -> bool;
    fn modifier_is_pressed(&self) -> bool {
        self.key_is_pressed(keys::KEY_LCTRL)
            || self.key_is_pressed(keys::KEY_RCTRL)
            || self.key_is_pressed(keys::KEY_LGUI)
            || self.key_is_pressed(keys::KEY_RGUI)
    }
    fn shift_is_pressed(&self) -> bool {
        self.key_is_pressed(keys::KEY_LSHIFT) || self.key_is_pressed(keys::KEY_RSHIFT)
    }
    /// `MouseModeRelative`.
    fn mouse_mode_relative(&mut self) {}
    /// `MouseModeAbsolute`.
    fn mouse_mode_absolute(&mut self) {}
    /// `MouseRelative`: the relative motion since the last call, if the
    /// window has mouse focus and the input is grabbed.
    fn mouse_relative(&mut self) -> Option<(f32, f32)> {
        None
    }
    /// `NativeMousePos`.
    fn native_mouse_pos(&self) -> (f32, f32) {
        (0.0, 0.0)
    }
    /// `NativeMousePressed(Index)`.
    fn native_mouse_pressed(&self, _index: i32) -> bool {
        false
    }
    /// `GetClipboardText`.
    fn clipboard_text(&mut self) -> String {
        String::new()
    }
    /// `SetClipboardText`.
    fn set_clipboard_text(&mut self, _text: &str) {}
    /// `StartTextInput`.
    fn start_text_input(&mut self) {}
    /// `StopTextInput`.
    fn stop_text_input(&mut self) {}
    /// `EnsureScreenKeyboardShown`.
    fn ensure_screen_keyboard_shown(&mut self) {}
    /// Returns `true` once if the platform requested saving config (e.g. Android minimize).
    fn take_save_config_request(&mut self) -> bool {
        false
    }
    /// Opens an external `https://` URL via the platform handler (`SDL_OpenURL`).
    fn open_url(&self, _url: &str) -> bool {
        false
    }
    /// `SetCompositionWindowPosition`.
    fn set_composition_window_position(&mut self, _x: f32, _y: f32, _h: f32) {}
    /// `GetCompositionCursor`.
    fn composition_cursor(&self) -> i32 {
        0
    }
    /// `GetDropFile`: a file dropped on the window since the last call.
    fn take_drop_file(&mut self) -> Option<String> {
        None
    }
    /// Takes the `g_Config` values the input reads (the original reads them
    /// live; this is called before `Init` and every `Update`).
    fn sync_config(&mut self, _config: &renet_console::Config) {}
    /// `NumJoysticks`.
    fn num_joysticks(&self) -> usize {
        0
    }
    /// `GetJoystick(Index)`.
    fn joystick(&self, _index: usize) -> Option<JoystickInfo> {
        None
    }
    /// `GetActiveJoystick()`.
    fn active_joystick(&self) -> Option<JoystickInfo> {
        None
    }
    /// `SetActiveJoystick(Index)`: returns the GUID the original writes to
    /// `inp_controller_guid`.
    fn set_active_joystick(&mut self, _index: usize) -> Option<String> {
        None
    }
    /// `GetActiveJoystick()->GetAxisValue(Axis)`.
    fn active_joystick_axis_value(&self, _axis: i32) -> f32 {
        0.0
    }
    /// `GetActiveJoystick()->GetHatValue(Hat, aHatKeys)`.
    fn active_joystick_hat_value(&self, _hat: i32) -> [i32; 2] {
        [KEY_UNKNOWN; 2]
    }
    /// `GetActiveJoystick()->Relative(&x, &y)`.
    fn active_joystick_relative(&mut self) -> Option<(f32, f32)> {
        None
    }
    /// `GetActiveJoystick()->Absolute(&x, &y)`.
    fn active_joystick_absolute(&mut self) -> Option<(f32, f32)> {
        None
    }
    /// `CursorRelative(&x, &y)`: the mouse, then the active joystick.
    fn cursor_relative(&mut self) -> Option<(f32, f32, CursorType)> {
        if let Some((x, y)) = self.mouse_relative() {
            return Some((x, y, CursorType::Mouse));
        }
        self.active_joystick_relative()
            .map(|(x, y)| (x, y, CursorType::Joystick))
    }
    /// For [`UiStandInInput`]: the joystick a `SetActiveJoystick` asked for.
    fn pending_active_joystick(&self) -> Option<usize> {
        None
    }
    /// The shared event/key state, for the game client.
    fn state(&self) -> &InputState;
    fn state_mut(&mut self) -> &mut InputState;
}

/// `IInput::ECursorType` (without `CURSOR_NONE`, which is `None`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorType {
    Mouse,
    Joystick,
}

/// What `IInput::IJoystick` reports about a joystick.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JoystickInfo {
    /// `GetIndex`.
    pub index: i32,
    /// `GetName`.
    pub name: String,
    /// `GetNumAxes`.
    pub num_axes: i32,
    /// `GetNumButtons`.
    pub num_buttons: i32,
    /// `GetNumBalls`.
    pub num_balls: i32,
    /// `GetNumHats`.
    pub num_hats: i32,
}

/// `CInput`'s event and key state.
#[derive(Clone, Debug)]
pub struct InputState {
    events: Vec<InputEvent>,
    last_update: i64,
    update_time: f32,
    current_key_states: Vec<bool>,
    frame_key_states: Vec<bool>,
    input_counter: u32,
    composition: String,
    drop_file: String,
    /// `m_vTouchFingerStates`.
    touch_finger_states: Vec<TouchFingerState>,
    same_frame_touch_downs: Vec<TouchFinger>,
    deferred_touch_ups: Vec<TouchFinger>,
}

/// `IInput::CTouchFinger`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TouchFinger {
    pub device_id: i64,
    pub finger_id: i64,
}

/// `IInput::CTouchFingerState`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchFingerState {
    /// `m_Finger`.
    pub finger: TouchFinger,
    /// `m_Position`, normalized to the rendered image.
    pub position: (f32, f32),
    /// `m_Delta`, reset at the end of each frame.
    pub delta: (f32, f32),
    /// `m_PressTime` in nanoseconds.
    pub press_time: i64,
}

impl Default for InputState {
    fn default() -> Self {
        Self::new()
    }
}

impl InputState {
    /// `CInput()`.
    pub fn new() -> Self {
        InputState {
            events: Vec::with_capacity(32),
            last_update: 0,
            update_time: 0.0,
            current_key_states: vec![false; KEY_LAST as usize],
            frame_key_states: vec![false; KEY_LAST as usize],
            input_counter: 1,
            composition: String::new(),
            drop_file: String::new(),
            touch_finger_states: Vec::new(),
            same_frame_touch_downs: Vec::new(),
            deferred_touch_ups: Vec::new(),
        }
    }

    /// `TouchFingerStates`.
    pub fn touch_finger_states(&self) -> &[TouchFingerState] {
        &self.touch_finger_states
    }

    /// `ClearTouchDeltas`.
    pub fn clear_touch_deltas(&mut self) {
        for state in &mut self.touch_finger_states {
            state.delta = (0.0, 0.0);
        }
    }

    /// `HandleTouchDownEvent` (position and delta already converted to the
    /// viewport).
    pub fn touch_down(&mut self, finger: TouchFinger, position: (f32, f32), delta: (f32, f32)) {
        self.deferred_touch_ups.retain(|&f| f != finger);
        if !self.same_frame_touch_downs.contains(&finger) {
            self.same_frame_touch_downs.push(finger);
        }
        if let Some(existing) = self
            .touch_finger_states
            .iter_mut()
            .find(|s| s.finger == finger)
        {
            existing.position = position;
            existing.delta.0 += delta.0;
            existing.delta.1 += delta.1;
            return;
        }
        self.touch_finger_states.push(TouchFingerState {
            finger,
            position,
            delta,
            press_time: {
                let t = i128::from(renet_net::time::time_get());
                let f = i128::from(time_freq());
                (t * 1_000_000_000 / f) as i64
            },
        });
    }

    /// `HandleTouchUpEvent`.
    pub fn touch_up(&mut self, finger: TouchFinger) {
        if self.same_frame_touch_downs.contains(&finger) {
            if !self.deferred_touch_ups.contains(&finger) {
                self.deferred_touch_ups.push(finger);
            }
            return;
        }
        if let Some(pos) = self
            .touch_finger_states
            .iter()
            .position(|s| s.finger == finger)
        {
            self.touch_finger_states.remove(pos);
        }
    }

    /// `HandleTouchMotionEvent`.
    pub fn touch_motion(&mut self, finger: TouchFinger, position: (f32, f32), delta: (f32, f32)) {
        if let Some(state) = self
            .touch_finger_states
            .iter_mut()
            .find(|s| s.finger == finger)
        {
            state.position = position;
            state.delta.0 += delta.0;
            state.delta.1 += delta.1;
        }
    }

    /// `AddKeyEvent`.
    ///
    /// # Panics
    /// On an invalid key or flags, like the `dbg_assert`s upstream.
    pub fn add_key_event(&mut self, key: i32, flags: i32) {
        assert!((KEY_FIRST..KEY_LAST).contains(&key), "Key invalid: {key}");
        assert!(
            flags & (FLAG_PRESS | FLAG_RELEASE) != 0
                && flags & !(FLAG_PRESS | FLAG_RELEASE | FLAG_REPEAT) == 0,
            "Flags invalid (unknown flag): {flags}"
        );
        assert!(
            flags & FLAG_REPEAT == 0 || flags & FLAG_PRESS != 0,
            "Flags invalid (key repeat implies key press): {flags}"
        );
        self.events.push(InputEvent {
            flags,
            key,
            input_count: self.input_counter,
            text: String::new(),
        });
        if flags & FLAG_PRESS != 0 {
            self.current_key_states[key as usize] = true;
            self.frame_key_states[key as usize] = true;
        }
        if flags & FLAG_RELEASE != 0 {
            self.current_key_states[key as usize] = false;
        }
    }

    /// The `AddKeyEventChecked` lambda of `Update`.
    pub fn add_key_event_checked(&mut self, key: i32, flags: i32, ignore_keys: bool) {
        if key != KEY_UNKNOWN
            && !ignore_keys
            && (flags & FLAG_PRESS == 0 || !self.has_composition())
        {
            self.add_key_event(key, flags);
        }
    }

    /// `AddTextEvent` (the text is cut to 31 bytes like `str_copy` into `m_aText`).
    pub fn add_text_event(&mut self, text: &str) {
        self.events.push(InputEvent {
            flags: FLAG_TEXT,
            key: KEY_UNKNOWN,
            input_count: self.input_counter,
            text: renet_console::cstr::copy_trunc_str(text, 32),
        });
    }

    /// The start of `Update`: the update-time average and the input counter.
    pub fn begin_update(&mut self, now: i64) {
        if !self.deferred_touch_ups.is_empty() {
            self.touch_finger_states
                .retain(|s| !self.deferred_touch_ups.contains(&s.finger));
            self.deferred_touch_ups.clear();
        }
        self.same_frame_touch_downs.clear();
        if self.last_update != 0 {
            let diff = (now - self.last_update) as f32 / time_freq() as f32;
            self.update_time = if self.update_time == 0.0 {
                diff
            } else {
                self.update_time * 0.8 + diff * 0.2
            };
        }
        self.last_update = now;
        // keep the counter between 1..0xFFFFFFFF, 0 means not pressed
        self.input_counter = (self.input_counter % u32::MAX) + 1;
    }

    /// `SDL_WINDOWEVENT_FOCUS_LOST`: every key counts as released.
    pub fn focus_lost(&mut self) {
        self.current_key_states.fill(false);
    }

    /// `SDL_TEXTINPUT`.
    pub fn text_input(&mut self, text: &str) {
        self.composition.clear();
        self.add_text_event(text);
    }

    /// `SDL_DROPFILE`.
    pub fn set_drop_file(&mut self, file: &str) {
        self.drop_file = renet_console::cstr::copy_trunc_str(file, 512);
    }

    /// `GetDropFile`.
    pub fn take_drop_file(&mut self) -> Option<String> {
        if self.drop_file.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.drop_file))
        }
    }

    /// `GetComposition`.
    pub fn composition(&self) -> &str {
        &self.composition
    }

    pub fn set_composition(&mut self, composition: &str) {
        self.composition = composition.to_owned();
    }

    pub fn has_composition(&self) -> bool {
        !self.composition.is_empty()
    }

    /// `ConsumeEvents`: the events of the current update.
    pub fn consume_events(&self, mut consumer: impl FnMut(&InputEvent)) {
        for e in &self.events {
            // Only propagate valid input events
            if e.input_count == self.input_counter {
                consumer(e);
            }
        }
    }

    /// `Clear`.
    pub fn clear(&mut self) {
        self.frame_key_states.fill(false);
        self.events.clear();
        self.clear_touch_deltas();
    }

    /// `GetUpdateTime`.
    pub fn update_time(&self) -> f32 {
        self.update_time
    }

    pub fn input_counter(&self) -> u32 {
        self.input_counter
    }

    /// `KeyIsPressed`.
    pub fn key_is_pressed(&self, key: i32) -> bool {
        assert!((KEY_FIRST..KEY_LAST).contains(&key), "Key invalid: {key}");
        self.current_key_states[key as usize]
    }

    /// `KeyPress`.
    pub fn key_press(&self, key: i32) -> bool {
        assert!((KEY_FIRST..KEY_LAST).contains(&key), "Key invalid: {key}");
        self.frame_key_states[key as usize]
    }
}

/// `CInput::FindKeyByName`.
pub fn find_key_by_name(name: &str) -> i32 {
    keys::find_key_by_name(name.as_bytes())
}

/// `TranslateMouseButtonEventKey` (SDL button number → key).
pub fn translate_mouse_button(button: u8) -> i32 {
    match button {
        1 => keys::KEY_MOUSE_1, // SDL_BUTTON_LEFT
        3 => keys::KEY_MOUSE_2, // SDL_BUTTON_RIGHT
        2 => keys::KEY_MOUSE_3, // SDL_BUTTON_MIDDLE
        4 => keys::KEY_MOUSE_4, // SDL_BUTTON_X1
        5 => keys::KEY_MOUSE_5, // SDL_BUTTON_X2
        6 => keys::KEY_MOUSE_6,
        7 => keys::KEY_MOUSE_7,
        8 => keys::KEY_MOUSE_8,
        9 => keys::KEY_MOUSE_9,
        _ => KEY_UNKNOWN,
    }
}

/// `TranslateMouseWheelEventKey`.
pub fn translate_mouse_wheel(x: i32, y: i32) -> i32 {
    if y > 0 {
        keys::KEY_MOUSE_WHEEL_UP
    } else if y < 0 {
        keys::KEY_MOUSE_WHEEL_DOWN
    } else if x > 0 {
        keys::KEY_MOUSE_WHEEL_RIGHT
    } else if x < 0 {
        keys::KEY_MOUSE_WHEEL_LEFT
    } else {
        KEY_UNKNOWN
    }
}

/// `TranslateKeyEventKey`: `KEY_UNKNOWN` if an ignored modifier
/// (`inp_ignored_modifiers`) is held, else the scancode (or the scancode of
/// the key symbol with `inp_translated_keys`, given as `translated`).
pub fn translate_key_event(
    modifiers: i32,
    ignored_modifiers: i32,
    scancode: i32,
    translated: Option<i32>,
) -> i32 {
    if modifiers & ignored_modifiers != 0 {
        return KEY_UNKNOWN;
    }
    translated.unwrap_or(scancode)
}

/// `CJoystick::GetJoystickHatKeys`.
pub fn joystick_hat_keys(hat: i32, hat_value: i32) -> [i32; 2] {
    // SDL_HAT_UP = 1, RIGHT = 2, DOWN = 4, LEFT = 8
    let mut keys_out = [KEY_UNKNOWN; 2];
    if hat_value & 1 != 0 {
        keys_out[0] = keys::KEY_JOY_HAT0_UP + hat * 4;
    } else if hat_value & 4 != 0 {
        keys_out[0] = keys::KEY_JOY_HAT0_DOWN + hat * 4;
    }
    if hat_value & 8 != 0 {
        keys_out[1] = keys::KEY_JOY_HAT0_LEFT + hat * 4;
    } else if hat_value & 2 != 0 {
        keys_out[1] = keys::KEY_JOY_HAT0_RIGHT + hat * 4;
    }
    keys_out
}

/// The headless input (`HEADLESS_CLIENT`): no window, no events.
#[derive(Debug, Default)]
pub struct HeadlessInput {
    state: InputState,
}

impl EngineInput for HeadlessInput {
    fn update(&mut self) -> bool {
        self.state.begin_update(renet_net::time::time_get());
        false
    }
    fn key_is_pressed(&self, key: i32) -> bool {
        self.state.key_is_pressed(key)
    }
    fn take_drop_file(&mut self) -> Option<String> {
        self.state.take_drop_file()
    }
    fn state(&self) -> &InputState {
        &self.state
    }
    fn state_mut(&mut self) -> &mut InputState {
        &mut self.state
    }
}

/// What the game client's UI pass sees of the engine input while the UI
/// holds the real one: the key state of [`HeadlessInput`] plus a snapshot of
/// the joysticks, taken when the UI pass starts. `SetActiveJoystick` is
/// recorded and applied to the real input afterwards.
#[derive(Debug, Default)]
pub struct UiStandInInput {
    inner: HeadlessInput,
    joysticks: Vec<JoystickInfo>,
    active: Option<JoystickInfo>,
    axis_values: Vec<f32>,
    hat_values: Vec<[i32; 2]>,
    /// The index a `SetActiveJoystick` asked for.
    pub pending_active_joystick: Option<usize>,
}

impl UiStandInInput {
    /// Snapshots the joysticks of `input`.
    pub fn snapshot(input: &dyn EngineInput) -> Self {
        let joysticks: Vec<JoystickInfo> = (0..input.num_joysticks())
            .filter_map(|i| input.joystick(i))
            .collect();
        let active = input.active_joystick();
        let axis_values = (0..keys::NUM_JOYSTICK_AXES)
            .map(|a| input.active_joystick_axis_value(a))
            .collect();
        let hat_values = (0..keys::NUM_JOYSTICK_HATS)
            .map(|h| input.active_joystick_hat_value(h))
            .collect();
        UiStandInInput {
            inner: HeadlessInput::default(),
            joysticks,
            active,
            axis_values,
            hat_values,
            pending_active_joystick: None,
        }
    }
}

impl EngineInput for UiStandInInput {
    fn update(&mut self) -> bool {
        self.inner.update()
    }
    fn key_is_pressed(&self, key: i32) -> bool {
        self.inner.key_is_pressed(key)
    }
    fn take_drop_file(&mut self) -> Option<String> {
        self.inner.take_drop_file()
    }
    fn num_joysticks(&self) -> usize {
        self.joysticks.len()
    }
    fn joystick(&self, index: usize) -> Option<JoystickInfo> {
        self.joysticks.get(index).cloned()
    }
    fn active_joystick(&self) -> Option<JoystickInfo> {
        self.active.clone()
    }
    fn pending_active_joystick(&self) -> Option<usize> {
        self.pending_active_joystick
    }
    fn set_active_joystick(&mut self, index: usize) -> Option<String> {
        if index < self.joysticks.len() {
            self.pending_active_joystick = Some(index);
            self.active = self.joysticks.get(index).cloned();
        }
        None
    }
    fn active_joystick_axis_value(&self, axis: i32) -> f32 {
        usize::try_from(axis)
            .ok()
            .and_then(|a| self.axis_values.get(a))
            .copied()
            .unwrap_or(0.0)
    }
    fn active_joystick_hat_value(&self, hat: i32) -> [i32; 2] {
        usize::try_from(hat)
            .ok()
            .and_then(|h| self.hat_values.get(h))
            .copied()
            .unwrap_or([KEY_UNKNOWN; 2])
    }
    fn state(&self) -> &InputState {
        self.inner.state()
    }
    fn state_mut(&mut self) -> &mut InputState {
        self.inner.state_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::{InputState, TouchFinger};

    #[test]
    fn same_frame_touch_tap_persists_until_next_update() {
        let mut state = InputState::new();
        let finger = TouchFinger {
            device_id: 1,
            finger_id: 42,
        };
        state.begin_update(1_000_000);
        state.touch_down(finger, (0.5, 0.5), (0.0, 0.0));
        state.touch_up(finger);
        assert_eq!(state.touch_finger_states().len(), 1);

        state.begin_update(2_000_000);
        assert!(state.touch_finger_states().is_empty());
    }
}
