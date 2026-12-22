//! `CInput` (engine/client/input.cpp), the SDL half: event polling and
//! translation into [`InputState`], mouse modes, clipboard, text input.
//! Touch is not ported yet (see docs/porting/sdl.md).

use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::rc::Rc;
use std::sync::atomic::Ordering;

use renet_client::input::{
    EngineInput, FLAG_PRESS, FLAG_RELEASE, FLAG_REPEAT, InputState, JoystickInfo, TouchFinger,
    joystick_hat_keys, translate_key_event, translate_mouse_button, translate_mouse_wheel,
};
use renet_console::keys::{
    KEY_AC_BACK, KEY_ESCAPE, KEY_JOY_AXIS_0_LEFT, KEY_JOY_HAT0_RIGHT, KEY_JOY_HAT0_UP,
    KEY_JOYSTICK_BUTTON_0, KEY_UNKNOWN, NUM_JOYSTICK_AXES, NUM_JOYSTICK_BUTTONS,
    NUM_JOYSTICK_BUTTONS_PER_HAT, NUM_JOYSTICK_HATS,
};
use renet_graphics::Graphics;

use crate::backend::WINDOW;
use crate::ffi::*;

/// The `g_Config` values `CInput` reads, fetched per update.
#[derive(Clone, Copy, Debug, Default)]
pub struct InputConfig {
    pub inp_ignored_modifiers: i32,
    pub inp_translated_keys: bool,
}

/// The controller `g_Config` values `CInput` reads.
#[derive(Clone, Debug, Default)]
struct ControllerConfig {
    enable: bool,
    guid: String,
    x: i32,
    y: i32,
    tolerance: i32,
}

/// `CInput::CJoystick`.
struct Joystick {
    index: i32,
    delegate: *mut SDL_Joystick,
    num_axes: i32,
    num_buttons: i32,
    num_balls: i32,
    num_hats: i32,
    name: String,
    guid: String,
    instance_id: i32,
}

impl Joystick {
    /// `CJoystick(pInput, Index, pDelegate)`.
    fn new(index: i32, delegate: *mut SDL_Joystick) -> Self {
        // SAFETY: `delegate` is an open joystick.
        unsafe {
            let name_ptr = SDL_JoystickName(delegate);
            let name = if name_ptr.is_null() {
                String::new()
            } else {
                renet_console::cstr::copy_trunc_str(&CStr::from_ptr(name_ptr).to_string_lossy(), 64)
            };
            let mut guid = [0 as std::ffi::c_char; 34];
            SDL_JoystickGetGUIDString(SDL_JoystickGetGUID(delegate), guid.as_mut_ptr(), 34);
            Joystick {
                index,
                delegate,
                num_axes: SDL_JoystickNumAxes(delegate),
                num_buttons: SDL_JoystickNumButtons(delegate),
                num_balls: SDL_JoystickNumBalls(delegate),
                num_hats: SDL_JoystickNumHats(delegate),
                name,
                guid: CStr::from_ptr(guid.as_ptr()).to_string_lossy().into_owned(),
                instance_id: SDL_JoystickInstanceID(delegate),
            }
        }
    }

    fn info(&self) -> JoystickInfo {
        JoystickInfo {
            index: self.index,
            name: self.name.clone(),
            num_axes: self.num_axes,
            num_buttons: self.num_buttons,
            num_balls: self.num_balls,
            num_hats: self.num_hats,
        }
    }

    /// `GetAxisValue(Axis)`.
    fn axis_value(&self, axis: i32) -> f32 {
        // SAFETY: open joystick; SDL returns 0 for an invalid axis.
        let v = i32::from(unsafe { SDL_JoystickGetAxis(self.delegate, axis) });
        (v - SDL_JOYSTICK_AXIS_MIN) as f32 / (SDL_JOYSTICK_AXIS_MAX - SDL_JOYSTICK_AXIS_MIN) as f32
            * 2.0
            - 1.0
    }

    /// `GetHatValue(Hat, aHatKeys)`.
    fn hat_value(&self, hat: i32) -> [i32; 2] {
        // SAFETY: open joystick.
        let v = unsafe { SDL_JoystickGetHat(self.delegate, hat) };
        joystick_hat_keys(hat, i32::from(v))
    }
}

/// `CInput` over SDL.
pub struct SdlInput {
    state: InputState,
    graphics: Rc<RefCell<Graphics>>,
    config: Box<dyn Fn() -> InputConfig>,
    /// The `g_Config` values from the last [`EngineInput::sync_config`].
    synced_config: Option<InputConfig>,
    controller: ControllerConfig,
    input_grabbed: bool,
    mouse_focus: bool,
    composition_cursor: i32,
    /// `m_vJoysticks`.
    joysticks: Vec<Joystick>,
    /// `m_pActiveJoystick`, an index into `joysticks`.
    active_joystick: Option<usize>,
    /// The `inp_controller_guid` the active joystick was last picked for
    /// (the `ConchainJoystickGuidChanged` chain).
    active_guid: Option<String>,
    joysticks_initialized: bool,
    save_config_requested: bool,
}

impl SdlInput {
    pub fn new(graphics: Rc<RefCell<Graphics>>, config: Box<dyn Fn() -> InputConfig>) -> Self {
        SdlInput {
            state: InputState::new(),
            graphics,
            config,
            synced_config: None,
            controller: ControllerConfig::default(),
            input_grabbed: false,
            mouse_focus: true,
            composition_cursor: 0,
            joysticks: Vec::new(),
            active_joystick: None,
            active_guid: None,
            joysticks_initialized: false,
            save_config_requested: false,
        }
    }

    /// `InitJoysticks`.
    fn init_joysticks(&mut self) {
        // SAFETY: plain SDL calls.
        unsafe {
            if SDL_WasInit(SDL_INIT_JOYSTICK) == 0 && SDL_InitSubSystem(SDL_INIT_JOYSTICK) < 0 {
                log::error!(
                    target: "joystick",
                    "Unable to init SDL joystick system: {}",
                    crate::ffi::error()
                );
                return;
            }
        }

        // SAFETY: plain SDL call.
        let num_joysticks = unsafe { SDL_NumJoysticks() };
        log::info!(target: "joystick", "{num_joysticks} joystick(s) found");
        for i in 0..num_joysticks {
            self.open_joystick(i);
        }
        self.update_active_joystick();
        self.joysticks_initialized = true;
    }

    /// `OpenJoystick(JoystickIndex)`.
    fn open_joystick(&mut self, joystick_index: i32) -> bool {
        // SAFETY: plain SDL call.
        let delegate = unsafe { SDL_JoystickOpen(joystick_index) };
        if delegate.is_null() {
            log::error!(
                target: "joystick",
                "Could not open joystick {joystick_index}: '{}'",
                crate::ffi::error()
            );
            return false;
        }
        if self.joysticks.iter().any(|j| j.delegate == delegate) {
            // Joystick has already been added, drop the extra reference from SDL_JoystickOpen
            // SAFETY: the extra reference is ours.
            unsafe { SDL_JoystickClose(delegate) };
            return false;
        }
        let joystick = Joystick::new(self.joysticks.len() as i32, delegate);
        log::info!(
            target: "joystick",
            "Opened joystick {joystick_index} '{}' ({} axes, {} buttons, {} balls, {} hats)",
            joystick.name,
            joystick.num_axes,
            joystick.num_buttons,
            joystick.num_balls,
            joystick.num_hats
        );
        self.joysticks.push(joystick);
        true
    }

    /// `UpdateActiveJoystick`.
    fn update_active_joystick(&mut self) {
        self.active_guid = Some(self.controller.guid.clone());
        self.active_joystick = None;
        if self.joysticks.is_empty() {
            return;
        }
        self.active_joystick = self
            .joysticks
            .iter()
            .position(|j| j.guid == self.controller.guid);
        // Fall back to first joystick if no match was found
        if self.active_joystick.is_none() {
            self.active_joystick = Some(0);
        }
    }

    /// `CloseJoysticks`.
    fn close_joysticks(&mut self) {
        // SAFETY: plain SDL calls.
        unsafe {
            if SDL_WasInit(SDL_INIT_JOYSTICK) != 0 {
                SDL_QuitSubSystem(SDL_INIT_JOYSTICK);
            }
        }
        self.joysticks.clear();
        self.active_joystick = None;
    }

    /// `GetJoystickDeadzone`.
    fn joystick_deadzone(&self) -> f32 {
        (self.controller.tolerance as f32 / 50.0).min(0.995)
    }

    /// `GetActiveJoystick()` matching an event's `which`.
    fn active_for_event(&self, which: i32) -> bool {
        self.controller.enable
            && self
                .active_joystick
                .is_some_and(|i| self.joysticks[i].instance_id == which)
    }

    /// `HandleJoystickAxisMotionEvent`.
    fn handle_joystick_axis_motion(&mut self, which: i32, axis: u8, value: i16) {
        if !self.active_for_event(which) {
            return;
        }
        let axis = i32::from(axis);
        if axis >= NUM_JOYSTICK_AXES {
            return;
        }

        let left_key = KEY_JOY_AXIS_0_LEFT + 2 * axis;
        let right_key = left_key + 1;
        let dead_zone = self.joystick_deadzone();
        let value = f32::from(value);

        if value <= SDL_JOYSTICK_AXIS_MIN as f32 * dead_zone && !self.state.key_is_pressed(left_key)
        {
            self.state.add_key_event(left_key, FLAG_PRESS);
        } else if value > SDL_JOYSTICK_AXIS_MIN as f32 * dead_zone
            && self.state.key_is_pressed(left_key)
        {
            self.state.add_key_event(left_key, FLAG_RELEASE);
        }

        if value >= SDL_JOYSTICK_AXIS_MAX as f32 * dead_zone
            && !self.state.key_is_pressed(right_key)
        {
            self.state.add_key_event(right_key, FLAG_PRESS);
        } else if value < SDL_JOYSTICK_AXIS_MAX as f32 * dead_zone
            && self.state.key_is_pressed(right_key)
        {
            self.state.add_key_event(right_key, FLAG_RELEASE);
        }
    }

    /// `HandleJoystickButtonEvent`.
    fn handle_joystick_button(&mut self, which: i32, button: u8, down: bool) {
        if !self.active_for_event(which) {
            return;
        }
        let button = i32::from(button);
        if button >= NUM_JOYSTICK_BUTTONS {
            return;
        }
        let key = button + KEY_JOYSTICK_BUTTON_0;
        self.state
            .add_key_event(key, if down { FLAG_PRESS } else { FLAG_RELEASE });
    }

    /// `HandleJoystickHatMotionEvent`.
    fn handle_joystick_hat_motion(&mut self, which: i32, hat: u8, value: u8) {
        if !self.active_for_event(which) {
            return;
        }
        let hat = i32::from(hat);
        if hat >= NUM_JOYSTICK_HATS {
            return;
        }

        let hat_keys = joystick_hat_keys(hat, i32::from(value));

        for key in KEY_JOY_HAT0_UP + hat * NUM_JOYSTICK_BUTTONS_PER_HAT
            ..=KEY_JOY_HAT0_RIGHT + hat * NUM_JOYSTICK_BUTTONS_PER_HAT
        {
            if key != hat_keys[0] && key != hat_keys[1] && self.state.key_is_pressed(key) {
                self.state.add_key_event(key, FLAG_RELEASE);
            }
        }

        for current_key in hat_keys {
            if current_key != KEY_UNKNOWN && !self.state.key_is_pressed(current_key) {
                self.state.add_key_event(current_key, FLAG_PRESS);
            }
        }
    }

    /// `HandleJoystickAddedEvent`.
    fn handle_joystick_added(&mut self, which: i32) {
        if self.open_joystick(which) {
            self.update_active_joystick();
        }
    }

    /// `HandleJoystickRemovedEvent`.
    fn handle_joystick_removed(&mut self, which: i32) {
        if let Some(pos) = self.joysticks.iter().position(|j| j.instance_id == which) {
            let removed = self.joysticks.remove(pos);
            log::info!(
                target: "joystick",
                "Closed joystick {} '{}'",
                removed.index,
                removed.name
            );
            // SAFETY: the joystick was opened by us and is no longer listed.
            unsafe { SDL_JoystickClose(removed.delegate) };
            // Adjust indices of following joysticks
            for j in &mut self.joysticks[pos..] {
                j.index -= 1;
            }
            self.update_active_joystick();
        }
    }

    /// `TouchPositionToViewport`.
    fn touch_position_to_viewport(&self, position: (f32, f32)) -> (f32, f32) {
        // Touch positions are normalized to the drawable area, whereas the rendered image can
        // be smaller than it and offset horizontally within it. Positions on the area that is
        // not rendered to are clamped to the image.
        let g = self.graphics.borrow();
        let drawable = g.drawable_size();
        let screen = g.screen_size();
        let x = (position.0 * drawable.x - g.viewport_x() as f32) / screen.x;
        let y = position.1 * drawable.y / screen.y;
        (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
    }

    /// `TouchDeltaToViewport`.
    fn touch_delta_to_viewport(&self, delta: (f32, f32)) -> (f32, f32) {
        // The scale between the drawable area and the rendered image applies to deltas as well.
        let g = self.graphics.borrow();
        let drawable = g.drawable_size();
        let screen = g.screen_size();
        let x = delta.0 * drawable.x / screen.x;
        let y = delta.1 * drawable.y / screen.y;
        (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0))
    }

    /// `CJoystick::Relative` / `Absolute`'s common checks and raw position.
    fn active_joystick_raw_pos(&self) -> Option<(f32, f32)> {
        if !self.mouse_focus || !self.input_grabbed || !self.controller.enable {
            return None;
        }
        let j = &self.joysticks[self.active_joystick?];
        Some((
            j.axis_value(self.controller.x),
            j.axis_value(self.controller.y),
        ))
    }

    fn handle_text_editing(&mut self, text: &str, start: i32) {
        if !text.is_empty() {
            self.state.set_composition(text);
            // str_utf8_forward `start` times over the composition
            let mut cursor = 0usize;
            let bytes = text.as_bytes();
            for _ in 0..start.max(0) {
                if cursor >= bytes.len() {
                    break;
                }
                let mut pos = cursor;
                renet_shared::str::utf8_decode(bytes, &mut pos);
                cursor = pos.min(bytes.len());
            }
            self.composition_cursor = cursor as i32;
            self.state.add_text_event("");
        } else {
            self.state.set_composition("");
            self.composition_cursor = 0;
        }
    }
}

impl EngineInput for SdlInput {
    /// `CInput::Init`.
    fn init(&mut self) {
        self.stop_text_input();
        self.mouse_mode_relative();
        self.init_joysticks();
    }

    /// `CInput::Shutdown`.
    fn shutdown(&mut self) {
        self.close_joysticks();
    }

    fn sync_config(&mut self, config: &renet_console::Config) {
        self.synced_config = Some(InputConfig {
            inp_ignored_modifiers: config.inp_ignored_modifiers,
            inp_translated_keys: config.inp_translated_keys != 0,
        });
        self.controller = ControllerConfig {
            enable: config.inp_controller_enable != 0,
            guid: config.inp_controller_guid.clone(),
            x: config.inp_controller_x,
            y: config.inp_controller_y,
            tolerance: config.inp_controller_tolerance,
        };
        // `ConchainJoystickGuidChanged`
        if self.joysticks_initialized
            && self.active_guid.as_deref() != Some(self.controller.guid.as_str())
        {
            self.update_active_joystick();
        }
    }

    fn num_joysticks(&self) -> usize {
        self.joysticks.len()
    }

    fn joystick(&self, index: usize) -> Option<JoystickInfo> {
        self.joysticks.get(index).map(Joystick::info)
    }

    fn active_joystick(&self) -> Option<JoystickInfo> {
        self.active_joystick.map(|i| self.joysticks[i].info())
    }

    fn set_active_joystick(&mut self, index: usize) -> Option<String> {
        let guid = self.joysticks.get(index)?.guid.clone();
        self.active_joystick = Some(index);
        self.controller.guid = guid.clone();
        self.active_guid = Some(guid.clone());
        Some(guid)
    }

    fn active_joystick_axis_value(&self, axis: i32) -> f32 {
        self.active_joystick
            .map_or(0.0, |i| self.joysticks[i].axis_value(axis))
    }

    fn active_joystick_hat_value(&self, hat: i32) -> [i32; 2] {
        self.active_joystick
            .map_or([KEY_UNKNOWN; 2], |i| self.joysticks[i].hat_value(hat))
    }

    /// `CJoystick::Relative`.
    fn active_joystick_relative(&mut self) -> Option<(f32, f32)> {
        let (x, y) = self.active_joystick_raw_pos()?;
        let len = (x * x + y * y).sqrt();
        let dead_zone = self.joystick_deadzone();
        if len > dead_zone {
            let factor = 2500.0
                * self.state.update_time()
                * ((len - dead_zone) / (1.0 - dead_zone)).max(0.001)
                / len;
            Some((x * factor, y * factor))
        } else {
            None
        }
    }

    /// `CJoystick::Absolute`.
    fn active_joystick_absolute(&mut self) -> Option<(f32, f32)> {
        let (x, y) = self.active_joystick_raw_pos()?;
        let dead_zone = self.joystick_deadzone();
        if x * x + y * y > dead_zone * dead_zone {
            Some((x, y))
        } else {
            None
        }
    }

    fn update(&mut self) -> bool {
        self.state.begin_update(renet_net::time::time_get());
        let cfg = self.synced_config.unwrap_or_else(|| (self.config)());
        let mut ignore_keys = false;
        let mut ev = SDL_Event::default();
        // SAFETY: SDL_PollEvent writes one event into `ev`; pointers inside
        // events are valid until freed as SDL documents.
        while unsafe { SDL_PollEvent(&mut ev) } != 0 {
            let add_key = |state: &mut InputState, key: i32, flags: i32| {
                if key != KEY_UNKNOWN
                    && !ignore_keys
                    && (flags & FLAG_PRESS == 0 || !state.has_composition())
                {
                    state.add_key_event(key, flags);
                }
            };
            match ev.type_() {
                SDL_TEXTEDITING => {
                    let text = ev.text();
                    self.handle_text_editing(&text, ev.edit_start());
                }
                SDL_TEXTEDITING_EXT => {
                    let p = ev.edit_ext_text_ptr();
                    let text = if p.is_null() {
                        String::new()
                    } else {
                        // SAFETY: SDL hands us an allocated NUL-terminated string.
                        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
                    };
                    self.handle_text_editing(&text, ev.edit_ext_start());
                    // SAFETY: the event's text is ours to free.
                    unsafe { SDL_free(p.cast()) };
                }
                SDL_TEXTINPUT => {
                    self.composition_cursor = 0;
                    self.state.text_input(&ev.text());
                }
                SDL_KEYDOWN | SDL_KEYUP => {
                    let translated = if cfg.inp_translated_keys {
                        // SAFETY: plain SDL query.
                        Some(unsafe { SDL_GetScancodeFromKey(ev.key_sym()) })
                    } else {
                        None
                    };
                    let mut key = translate_key_event(
                        ev.key_mod() as i32,
                        cfg.inp_ignored_modifiers,
                        ev.key_scancode(),
                        translated,
                    );
                    if cfg!(target_os = "android") && key == KEY_AC_BACK {
                        // Map the Android back button to Escape for menus and popups.
                        key = KEY_ESCAPE;
                    }
                    let flags = if ev.type_() == SDL_KEYDOWN {
                        FLAG_PRESS | if ev.key_repeat() != 0 { FLAG_REPEAT } else { 0 }
                    } else {
                        FLAG_RELEASE
                    };
                    add_key(&mut self.state, key, flags);
                }
                SDL_MOUSEBUTTONDOWN => add_key(
                    &mut self.state,
                    translate_mouse_button(ev.button_button()),
                    FLAG_PRESS,
                ),
                SDL_MOUSEBUTTONUP => add_key(
                    &mut self.state,
                    translate_mouse_button(ev.button_button()),
                    FLAG_RELEASE,
                ),
                SDL_MOUSEWHEEL => add_key(
                    &mut self.state,
                    translate_mouse_wheel(ev.wheel_x(), ev.wheel_y()),
                    FLAG_PRESS | FLAG_RELEASE,
                ),
                SDL_WINDOWEVENT => match ev.window_event() {
                    SDL_WINDOWEVENT_DISPLAY_CHANGED => {
                        self.graphics
                            .borrow_mut()
                            .switch_window_screen(ev.window_data1(), false);
                    }
                    SDL_WINDOWEVENT_SIZE_CHANGED => {
                        self.graphics.borrow_mut().got_resized(
                            ev.window_data1(),
                            ev.window_data2(),
                            -1,
                        );
                    }
                    SDL_WINDOWEVENT_FOCUS_GAINED => {
                        if self.input_grabbed {
                            self.mouse_mode_relative();
                            // SAFETY: plain SDL call.
                            unsafe {
                                SDL_GetRelativeMouseState(
                                    std::ptr::null_mut(),
                                    std::ptr::null_mut(),
                                )
                            };
                        }
                        self.mouse_focus = true;
                        ignore_keys = true;
                    }
                    SDL_WINDOWEVENT_FOCUS_LOST => {
                        self.state.focus_lost();
                        self.mouse_focus = false;
                        ignore_keys = true;
                        if self.input_grabbed {
                            self.mouse_mode_absolute();
                            self.input_grabbed = true;
                        }
                    }
                    SDL_WINDOWEVENT_MINIMIZED => {
                        if cfg!(target_os = "android") {
                            self.save_config_requested = true;
                        }
                        self.graphics
                            .borrow_mut()
                            .window_destroy_ntf(ev.window_id());
                    }
                    SDL_WINDOWEVENT_MAXIMIZED | SDL_WINDOWEVENT_RESTORED => {
                        self.graphics.borrow_mut().window_create_ntf(ev.window_id())
                    }
                    _ => {}
                },
                SDL_FINGERDOWN => {
                    let (touch_id, finger_id) = ev.tfinger_ids();
                    let pos = self.touch_position_to_viewport(ev.tfinger_pos());
                    let delta = self.touch_delta_to_viewport(ev.tfinger_delta());
                    self.state.touch_down(
                        TouchFinger {
                            device_id: touch_id,
                            finger_id,
                        },
                        pos,
                        delta,
                    );
                }
                SDL_FINGERUP => {
                    let (touch_id, finger_id) = ev.tfinger_ids();
                    self.state.touch_up(TouchFinger {
                        device_id: touch_id,
                        finger_id,
                    });
                }
                SDL_FINGERMOTION => {
                    let (touch_id, finger_id) = ev.tfinger_ids();
                    let pos = self.touch_position_to_viewport(ev.tfinger_pos());
                    let delta = self.touch_delta_to_viewport(ev.tfinger_delta());
                    self.state.touch_motion(
                        TouchFinger {
                            device_id: touch_id,
                            finger_id,
                        },
                        pos,
                        delta,
                    );
                }
                SDL_JOYAXISMOTION => {
                    self.handle_joystick_axis_motion(
                        ev.joy_which(),
                        ev.joy_index(),
                        ev.joy_axis_value(),
                    );
                }
                SDL_JOYBUTTONUP | SDL_JOYBUTTONDOWN => {
                    self.handle_joystick_button(
                        ev.joy_which(),
                        ev.joy_index(),
                        ev.type_() == SDL_JOYBUTTONDOWN,
                    );
                }
                SDL_JOYHATMOTION => {
                    self.handle_joystick_hat_motion(
                        ev.joy_which(),
                        ev.joy_index(),
                        ev.joy_hat_value(),
                    );
                }
                SDL_JOYDEVICEADDED => self.handle_joystick_added(ev.joy_which()),
                SDL_JOYDEVICEREMOVED => self.handle_joystick_removed(ev.joy_which()),
                SDL_QUIT => return true,
                SDL_DROPFILE => {
                    let p = ev.drop_file_ptr();
                    if !p.is_null() {
                        // SAFETY: SDL hands us an allocated NUL-terminated string.
                        let file = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
                        self.state.set_drop_file(&file);
                        // SAFETY: ours to free.
                        unsafe { SDL_free(p.cast()) };
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn key_is_pressed(&self, key: i32) -> bool {
        self.state.key_is_pressed(key)
    }

    fn mouse_mode_relative(&mut self) {
        self.input_grabbed = true;
        // SAFETY: plain SDL calls.
        unsafe { SDL_SetRelativeMouseMode(1) };
        self.graphics.borrow_mut().set_window_grab(true);
        // SAFETY: plain SDL call.
        unsafe { SDL_GetRelativeMouseState(std::ptr::null_mut(), std::ptr::null_mut()) };
    }

    fn mouse_mode_absolute(&mut self) {
        self.input_grabbed = false;
        // SAFETY: plain SDL call.
        unsafe { SDL_SetRelativeMouseMode(0) };
        self.graphics.borrow_mut().set_window_grab(false);
    }

    fn mouse_relative(&mut self) -> Option<(f32, f32)> {
        if !self.mouse_focus || !self.input_grabbed {
            return None;
        }
        let (mut x, mut y) = (0, 0);
        // SAFETY: plain SDL call.
        unsafe { SDL_GetRelativeMouseState(&mut x, &mut y) };
        if x != 0 || y != 0 {
            Some((x as f32, y as f32))
        } else {
            None
        }
    }

    fn native_mouse_pos(&self) -> (f32, f32) {
        let (mut x, mut y) = (0, 0);
        // SAFETY: plain SDL call.
        unsafe { SDL_GetMouseState(&mut x, &mut y) };
        (x as f32, y as f32)
    }

    fn native_mouse_pressed(&self, index: i32) -> bool {
        // SAFETY: plain SDL call.
        let b = unsafe { SDL_GetMouseState(std::ptr::null_mut(), std::ptr::null_mut()) };
        b & (1 << (index - 1)) != 0
    }

    fn clipboard_text(&mut self) -> String {
        // SAFETY: SDL returns an allocated string (empty on error) that we free.
        unsafe {
            let p = SDL_GetClipboardText();
            if p.is_null() {
                return String::new();
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            SDL_free(p.cast());
            s
        }
    }

    fn set_clipboard_text(&mut self, text: &str) {
        let c = CString::new(text.replace('\0', "")).unwrap();
        // SAFETY: valid NUL-terminated string.
        unsafe { SDL_SetClipboardText(c.as_ptr()) };
    }

    fn start_text_input(&mut self) {
        // SAFETY: plain SDL calls.
        unsafe {
            SDL_EventState(SDL_SYSWMEVENT, SDL_ENABLE);
            SDL_StartTextInput();
        }
    }

    fn stop_text_input(&mut self) {
        // SAFETY: plain SDL calls.
        unsafe {
            SDL_StopTextInput();
            SDL_EventState(SDL_SYSWMEVENT, SDL_DISABLE);
        }
        self.state.set_composition("");
        self.composition_cursor = 0;
    }

    fn ensure_screen_keyboard_shown(&mut self) {
        // SAFETY: plain SDL queries/calls.
        unsafe {
            if SDL_HasScreenKeyboardSupport() == 0
                || self.graphics.borrow_mut().is_screen_keyboard_shown()
            {
                return;
            }
            SDL_StopTextInput();
            SDL_StartTextInput();
        }
    }

    fn take_save_config_request(&mut self) -> bool {
        std::mem::take(&mut self.save_config_requested)
    }

    fn open_url(&self, url: &str) -> bool {
        crate::open_url(url)
    }

    fn composition_cursor(&self) -> i32 {
        self.composition_cursor
    }

    fn state(&self) -> &InputState {
        &self.state
    }

    fn state_mut(&mut self) -> &mut InputState {
        &mut self.state
    }
}

/// Whether a window exists (for callers that need to know before init).
pub fn has_window() -> bool {
    !WINDOW.load(Ordering::Relaxed).is_null()
}
