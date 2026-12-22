//! The SDL2 C API subset ReNet uses (SDL 2.0.18+ ABI, as DDNet requires).
#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::os::raw::{c_char, c_int, c_void};

pub type SDL_Window = c_void;
pub type SDL_GLContext = *mut c_void;

pub const SDL_INIT_VIDEO: u32 = 0x0000_0020;
pub const SDL_INIT_JOYSTICK: u32 = 0x0000_0200;

pub const SDL_WINDOW_FULLSCREEN: u32 = 0x0000_0001;
pub const SDL_WINDOW_OPENGL: u32 = 0x0000_0002;
pub const SDL_WINDOW_SHOWN: u32 = 0x0000_0004;
pub const SDL_WINDOW_HIDDEN: u32 = 0x0000_0008;
pub const SDL_WINDOW_BORDERLESS: u32 = 0x0000_0010;
pub const SDL_WINDOW_RESIZABLE: u32 = 0x0000_0020;
pub const SDL_WINDOW_MINIMIZED: u32 = 0x0000_0040;
pub const SDL_WINDOW_MAXIMIZED: u32 = 0x0000_0080;
pub const SDL_WINDOW_INPUT_GRABBED: u32 = 0x0000_0100;
pub const SDL_WINDOW_INPUT_FOCUS: u32 = 0x0000_0200;
pub const SDL_WINDOW_MOUSE_FOCUS: u32 = 0x0000_0400;
pub const SDL_WINDOW_FULLSCREEN_DESKTOP: u32 = SDL_WINDOW_FULLSCREEN | 0x0000_1000;
pub const SDL_WINDOW_ALLOW_HIGHDPI: u32 = 0x0000_2000;
pub const SDL_WINDOW_VULKAN: u32 = 0x1000_0000;

pub const fn SDL_WINDOWPOS_UNDEFINED_DISPLAY(x: c_int) -> c_int {
    (0x1FFF_0000u32 | x as u32) as c_int
}

pub const fn SDL_WINDOWPOS_CENTERED_DISPLAY(x: c_int) -> c_int {
    (0x2FFF_0000u32 | x as u32) as c_int
}

// SDL_GLattr
pub const SDL_GL_DOUBLEBUFFER: c_int = 5;
pub const SDL_GL_MULTISAMPLEBUFFERS: c_int = 13;
pub const SDL_GL_MULTISAMPLESAMPLES: c_int = 14;
pub const SDL_GL_CONTEXT_MAJOR_VERSION: c_int = 17;
pub const SDL_GL_CONTEXT_MINOR_VERSION: c_int = 18;
pub const SDL_GL_CONTEXT_PROFILE_MASK: c_int = 21;
pub const SDL_GL_CONTEXT_PROFILE_CORE: c_int = 0x0001;
pub const SDL_GL_CONTEXT_PROFILE_COMPATIBILITY: c_int = 0x0002;

// SDL_EventType
pub const SDL_QUIT: u32 = 0x100;
pub const SDL_WINDOWEVENT: u32 = 0x200;
pub const SDL_SYSWMEVENT: u32 = 0x201;
pub const SDL_KEYDOWN: u32 = 0x300;
pub const SDL_KEYUP: u32 = 0x301;
pub const SDL_TEXTEDITING: u32 = 0x302;
pub const SDL_TEXTINPUT: u32 = 0x303;
pub const SDL_TEXTEDITING_EXT: u32 = 0x305;
pub const SDL_MOUSEMOTION: u32 = 0x400;
pub const SDL_MOUSEBUTTONDOWN: u32 = 0x401;
pub const SDL_MOUSEBUTTONUP: u32 = 0x402;
pub const SDL_MOUSEWHEEL: u32 = 0x403;
pub const SDL_JOYAXISMOTION: u32 = 0x600;
pub const SDL_JOYHATMOTION: u32 = 0x602;
pub const SDL_JOYBUTTONDOWN: u32 = 0x603;
pub const SDL_JOYBUTTONUP: u32 = 0x604;
pub const SDL_JOYDEVICEADDED: u32 = 0x605;
pub const SDL_JOYDEVICEREMOVED: u32 = 0x606;
pub const SDL_FINGERDOWN: u32 = 0x700;
pub const SDL_FINGERUP: u32 = 0x701;
pub const SDL_FINGERMOTION: u32 = 0x702;
pub const SDL_DROPFILE: u32 = 0x1000;

pub const SDL_JOYSTICK_AXIS_MIN: i32 = -32768;
pub const SDL_JOYSTICK_AXIS_MAX: i32 = 32767;
pub const SDL_HAT_UP: u8 = 0x01;
pub const SDL_HAT_RIGHT: u8 = 0x02;
pub const SDL_HAT_DOWN: u8 = 0x04;
pub const SDL_HAT_LEFT: u8 = 0x08;

/// `SDL_Joystick` (opaque).
#[repr(C)]
pub struct SDL_Joystick {
    _private: [u8; 0],
}

/// `SDL_JoystickGUID`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SDL_JoystickGUID {
    pub data: [u8; 16],
}

// SDL_WindowEventID
pub const SDL_WINDOWEVENT_MOVED: u8 = 4;
pub const SDL_WINDOWEVENT_SIZE_CHANGED: u8 = 6;
pub const SDL_WINDOWEVENT_MINIMIZED: u8 = 7;
pub const SDL_WINDOWEVENT_MAXIMIZED: u8 = 8;
pub const SDL_WINDOWEVENT_RESTORED: u8 = 9;
pub const SDL_WINDOWEVENT_FOCUS_GAINED: u8 = 12;
pub const SDL_WINDOWEVENT_FOCUS_LOST: u8 = 13;
pub const SDL_WINDOWEVENT_DISPLAY_CHANGED: u8 = 18;

pub const SDL_ENABLE: c_int = 1;
pub const SDL_DISABLE: c_int = 0;
pub const SDL_MESSAGEBOX_ERROR: u32 = 0x0000_0010;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SDL_version {
    pub major: u8,
    pub minor: u8,
    pub patch: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SDL_Rect {
    pub x: c_int,
    pub y: c_int,
    pub w: c_int,
    pub h: c_int,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SDL_DisplayMode {
    pub format: u32,
    pub w: c_int,
    pub h: c_int,
    pub refresh_rate: c_int,
    pub driverdata: *mut c_void,
}

impl Default for SDL_DisplayMode {
    fn default() -> Self {
        SDL_DisplayMode {
            format: 0,
            w: 0,
            h: 0,
            refresh_rate: 0,
            driverdata: std::ptr::null_mut(),
        }
    }
}

/// `SDL_Event` (a 56-byte union); read with the accessors below.
#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub struct SDL_Event {
    pub raw: [u8; 56],
}

impl Default for SDL_Event {
    fn default() -> Self {
        SDL_Event { raw: [0; 56] }
    }
}

impl SDL_Event {
    fn u32_at(&self, o: usize) -> u32 {
        u32::from_ne_bytes(self.raw[o..o + 4].try_into().unwrap())
    }
    fn i32_at(&self, o: usize) -> i32 {
        i32::from_ne_bytes(self.raw[o..o + 4].try_into().unwrap())
    }
    pub fn type_(&self) -> u32 {
        self.u32_at(0)
    }
    /// `key.repeat`
    pub fn key_repeat(&self) -> u8 {
        self.raw[13]
    }
    /// `key.keysym.scancode`
    pub fn key_scancode(&self) -> i32 {
        self.i32_at(16)
    }
    /// `key.keysym.sym`
    pub fn key_sym(&self) -> i32 {
        self.i32_at(20)
    }
    /// `key.keysym.mod`
    pub fn key_mod(&self) -> u16 {
        u16::from_ne_bytes([self.raw[24], self.raw[25]])
    }
    /// `text.text` / `edit.text` (char[32] at offset 12).
    pub fn text(&self) -> String {
        let t = &self.raw[12..44];
        let end = t.iter().position(|&b| b == 0).unwrap_or(t.len());
        String::from_utf8_lossy(&t[..end]).into_owned()
    }
    pub fn edit_start(&self) -> i32 {
        self.i32_at(44)
    }
    pub fn edit_length(&self) -> i32 {
        self.i32_at(48)
    }
    /// `editExt.text` (char* at offset 16), `editExt.start`, `editExt.length`.
    pub fn edit_ext_text_ptr(&self) -> *mut c_char {
        usize::from_ne_bytes(self.raw[16..24].try_into().unwrap()) as *mut c_char
    }
    pub fn edit_ext_start(&self) -> i32 {
        self.i32_at(24)
    }
    pub fn edit_ext_length(&self) -> i32 {
        self.i32_at(28)
    }
    /// `button.button`
    pub fn button_button(&self) -> u8 {
        self.raw[16]
    }
    /// `wheel.x`, `wheel.y`
    pub fn wheel_x(&self) -> i32 {
        self.i32_at(16)
    }
    pub fn wheel_y(&self) -> i32 {
        self.i32_at(20)
    }
    /// `window.windowID`, `window.event`, `window.data1/2`
    pub fn window_id(&self) -> u32 {
        self.u32_at(8)
    }
    pub fn window_event(&self) -> u8 {
        self.raw[12]
    }
    pub fn window_data1(&self) -> i32 {
        self.i32_at(16)
    }
    pub fn window_data2(&self) -> i32 {
        self.i32_at(20)
    }
    /// `jaxis.which` / `jbutton.which` / `jhat.which` / `jdevice.which`
    pub fn joy_which(&self) -> i32 {
        self.i32_at(8)
    }
    /// `jaxis.axis` / `jbutton.button` / `jhat.hat`
    pub fn joy_index(&self) -> u8 {
        self.raw[12]
    }
    /// `jaxis.value`
    pub fn joy_axis_value(&self) -> i16 {
        i16::from_ne_bytes([self.raw[16], self.raw[17]])
    }
    /// `jhat.value`
    pub fn joy_hat_value(&self) -> u8 {
        self.raw[13]
    }
    fn i64_at(&self, o: usize) -> i64 {
        i64::from_ne_bytes(self.raw[o..o + 8].try_into().unwrap())
    }
    fn f32_at(&self, o: usize) -> f32 {
        f32::from_ne_bytes(self.raw[o..o + 4].try_into().unwrap())
    }
    /// `tfinger.touchId`, `tfinger.fingerId`
    pub fn tfinger_ids(&self) -> (i64, i64) {
        (self.i64_at(8), self.i64_at(16))
    }
    /// `tfinger.x`, `tfinger.y`
    pub fn tfinger_pos(&self) -> (f32, f32) {
        (self.f32_at(24), self.f32_at(28))
    }
    /// `tfinger.dx`, `tfinger.dy`
    pub fn tfinger_delta(&self) -> (f32, f32) {
        (self.f32_at(32), self.f32_at(36))
    }
    /// `drop.file` (char* at offset 8)
    pub fn drop_file_ptr(&self) -> *mut c_char {
        usize::from_ne_bytes(self.raw[8..16].try_into().unwrap()) as *mut c_char
    }
}

unsafe extern "C" {
    pub fn SDL_GetVersion(ver: *mut SDL_version);
    pub fn SDL_SetHint(name: *const c_char, value: *const c_char) -> c_int;
    pub fn SDL_WasInit(flags: u32) -> u32;
    pub fn SDL_InitSubSystem(flags: u32) -> c_int;
    pub fn SDL_QuitSubSystem(flags: u32);
    pub fn SDL_GetError() -> *const c_char;

    pub fn SDL_NumJoysticks() -> c_int;
    pub fn SDL_JoystickOpen(device_index: c_int) -> *mut SDL_Joystick;
    pub fn SDL_JoystickClose(joystick: *mut SDL_Joystick);
    pub fn SDL_JoystickNumAxes(joystick: *mut SDL_Joystick) -> c_int;
    pub fn SDL_JoystickNumButtons(joystick: *mut SDL_Joystick) -> c_int;
    pub fn SDL_JoystickNumBalls(joystick: *mut SDL_Joystick) -> c_int;
    pub fn SDL_JoystickNumHats(joystick: *mut SDL_Joystick) -> c_int;
    pub fn SDL_JoystickName(joystick: *mut SDL_Joystick) -> *const c_char;
    pub fn SDL_JoystickGetGUID(joystick: *mut SDL_Joystick) -> SDL_JoystickGUID;
    pub fn SDL_JoystickGetGUIDString(guid: SDL_JoystickGUID, psz_guid: *mut c_char, cb_guid: c_int);
    pub fn SDL_JoystickInstanceID(joystick: *mut SDL_Joystick) -> i32;
    pub fn SDL_JoystickGetAxis(joystick: *mut SDL_Joystick, axis: c_int) -> i16;
    pub fn SDL_JoystickGetHat(joystick: *mut SDL_Joystick, hat: c_int) -> u8;
    pub fn SDL_free(mem: *mut c_void);

    pub fn SDL_GL_SetAttribute(attr: c_int, value: c_int) -> c_int;
    pub fn SDL_GetNumVideoDisplays() -> c_int;
    pub fn SDL_GetDisplayName(index: c_int) -> *const c_char;
    pub fn SDL_GetDisplayBounds(index: c_int, rect: *mut SDL_Rect) -> c_int;
    pub fn SDL_GetDesktopDisplayMode(index: c_int, mode: *mut SDL_DisplayMode) -> c_int;
    pub fn SDL_GetNumDisplayModes(index: c_int) -> c_int;
    pub fn SDL_GetDisplayMode(index: c_int, mode_index: c_int, mode: *mut SDL_DisplayMode)
    -> c_int;
    pub fn SDL_CreateWindow(
        title: *const c_char,
        x: c_int,
        y: c_int,
        w: c_int,
        h: c_int,
        flags: u32,
    ) -> *mut SDL_Window;
    pub fn SDL_DestroyWindow(window: *mut SDL_Window);
    pub fn SDL_GetWindowFlags(window: *mut SDL_Window) -> u32;
    pub fn SDL_GetWindowSize(window: *mut SDL_Window, w: *mut c_int, h: *mut c_int);
    pub fn SDL_SetWindowSize(window: *mut SDL_Window, w: c_int, h: c_int);
    pub fn SDL_GetWindowDisplayIndex(window: *mut SDL_Window) -> c_int;
    pub fn SDL_SetWindowGrab(window: *mut SDL_Window, grabbed: c_int);
    pub fn SDL_MinimizeWindow(window: *mut SDL_Window);
    pub fn SDL_SetWindowFullscreen(window: *mut SDL_Window, flags: u32) -> c_int;
    pub fn SDL_SetWindowBordered(window: *mut SDL_Window, bordered: c_int);
    pub fn SDL_SetWindowResizable(window: *mut SDL_Window, resizable: c_int);
    pub fn SDL_SetWindowPosition(window: *mut SDL_Window, x: c_int, y: c_int);
    pub fn SDL_RestoreWindow(window: *mut SDL_Window);
    pub fn SDL_GetCurrentDisplayMode(index: c_int, mode: *mut SDL_DisplayMode) -> c_int;
    pub fn SDL_SetWindowDisplayMode(window: *mut SDL_Window, mode: *const SDL_DisplayMode)
    -> c_int;
    pub fn SDL_GetClosestDisplayMode(
        index: c_int,
        mode: *const SDL_DisplayMode,
        closest: *mut SDL_DisplayMode,
    ) -> *mut SDL_DisplayMode;
    pub fn SDL_FlashWindow(window: *mut SDL_Window, operation: c_int) -> c_int;

    pub fn SDL_GL_CreateContext(window: *mut SDL_Window) -> SDL_GLContext;
    pub fn SDL_GL_DeleteContext(ctx: SDL_GLContext);
    pub fn SDL_GL_MakeCurrent(window: *mut SDL_Window, ctx: SDL_GLContext) -> c_int;
    pub fn SDL_GL_GetDrawableSize(window: *mut SDL_Window, w: *mut c_int, h: *mut c_int);
    pub fn SDL_Vulkan_GetDrawableSize(window: *mut SDL_Window, w: *mut c_int, h: *mut c_int);
    pub fn SDL_GL_SetSwapInterval(interval: c_int) -> c_int;
    pub fn SDL_GL_SwapWindow(window: *mut SDL_Window);
    pub fn SDL_GL_GetProcAddress(proc_: *const c_char) -> *mut c_void;

    pub fn SDL_PollEvent(event: *mut SDL_Event) -> c_int;
    pub fn SDL_EventState(type_: u32, state: c_int) -> u8;
    pub fn SDL_SetRelativeMouseMode(enabled: c_int) -> c_int;
    pub fn SDL_GetRelativeMouseState(x: *mut c_int, y: *mut c_int) -> u32;
    pub fn SDL_GetMouseState(x: *mut c_int, y: *mut c_int) -> u32;
    pub fn SDL_GetModState() -> u16;
    pub fn SDL_GetScancodeFromKey(key: i32) -> c_int;
    pub fn SDL_StartTextInput();
    pub fn SDL_StopTextInput();
    pub fn SDL_HasScreenKeyboardSupport() -> c_int;
    pub fn SDL_IsScreenKeyboardShown(window: *mut SDL_Window) -> c_int;
    pub fn SDL_GetClipboardText() -> *mut c_char;
    pub fn SDL_SetClipboardText(text: *const c_char) -> c_int;
    pub fn SDL_OpenURL(url: *const c_char) -> c_int;
    pub fn SDL_ShowSimpleMessageBox(
        flags: u32,
        title: *const c_char,
        message: *const c_char,
        window: *mut SDL_Window,
    ) -> c_int;
}

/// `SDL_GetError()` as a Rust string.
pub fn error() -> String {
    // SAFETY: SDL_GetError always returns a valid NUL-terminated string.
    unsafe { std::ffi::CStr::from_ptr(SDL_GetError()) }
        .to_string_lossy()
        .into_owned()
}
