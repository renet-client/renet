//! The SDL2 platform layer of ReNet: window + OpenGL context creation
//! ([`SdlBackend`], the SDL half of `CGraphicsBackend_SDL_GL`) and input
//! ([`SdlInput`], the SDL half of `CInput`).

#[cfg(target_os = "android")]
pub mod android;
pub mod backend;
pub mod ffi;
pub mod input;

pub use backend::{SdlBackend, SdlConfig, SdlWindow};
pub use input::SdlInput;

use std::ffi::CString;

/// Sets an SDL hint safely from Rust strings.
pub fn set_hint(name: &str, value: &str) -> bool {
    let Ok(c_name) = CString::new(name) else {
        return false;
    };
    let Ok(c_val) = CString::new(value) else {
        return false;
    };
    // SAFETY: valid NUL-terminated hint name and value.
    unsafe { ffi::SDL_SetHint(c_name.as_ptr(), c_val.as_ptr()) != 0 }
}

/// Opens a URL using SDL's platform handler (`SDL_OpenURL`).
pub fn open_url(url: &str) -> bool {
    let Ok(c_url) = CString::new(url) else {
        return false;
    };
    // SAFETY: valid NUL-terminated URL string.
    unsafe { ffi::SDL_OpenURL(c_url.as_ptr()) == 0 }
}

/// Shows a simple native error message box using SDL without requiring a window.
pub fn show_error_message_box(title: &str, message: &str) {
    let c_title = CString::new(title.replace('\0', "")).unwrap_or_default();
    let c_msg = CString::new(message.replace('\0', "")).unwrap_or_default();
    let window = backend::WINDOW.load(std::sync::atomic::Ordering::Relaxed);
    // SAFETY: valid NUL-terminated strings; window is null or live.
    unsafe {
        ffi::SDL_ShowSimpleMessageBox(
            ffi::SDL_MESSAGEBOX_ERROR,
            c_title.as_ptr(),
            c_msg.as_ptr(),
            window,
        );
    }
}
