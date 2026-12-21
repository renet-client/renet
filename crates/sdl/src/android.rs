//! JNI and storage helpers for Android (`android/android_main.cpp`).

use std::ffi::{CStr, CString};
use std::os::raw::c_char;

unsafe extern "C" {
    fn renet_android_init() -> *const c_char;
    fn renet_android_restart_app();
    fn renet_android_start_server(pp_arguments: *const *const c_char, num_arguments: usize) -> bool;
    fn renet_android_execute_server_command(p_command: *const c_char);
    fn renet_android_is_server_running() -> bool;
}

/// Initializes Android external storage and unpacks APK assets into `data/`.
pub fn init_android() -> Result<(), String> {
    // SAFETY: called on SDLActivity's main native thread.
    let err = unsafe { renet_android_init() };
    if err.is_null() {
        return Ok(());
    }
    // SAFETY: InitAndroid returns static NUL-terminated error strings.
    let msg = unsafe { CStr::from_ptr(err) }
        .to_string_lossy()
        .into_owned();
    Err(msg)
}

/// Requests `ClientActivity` to restart the app in a fresh task.
pub fn restart_android_app() {
    // SAFETY: delegates to SDL_AndroidSendMessage.
    unsafe { renet_android_restart_app() };
}

/// Starts `ServerService` on Android with the given server console arguments.
pub fn start_android_server(arguments: &[&str]) -> bool {
    let c_args: Vec<CString> = arguments
        .iter()
        .filter_map(|s| CString::new(*s).ok())
        .collect();
    let ptrs: Vec<*const c_char> = c_args.iter().map(|s| s.as_ptr()).collect();
    // SAFETY: pointers stay valid for the duration of StartAndroidServer.
    unsafe { renet_android_start_server(ptrs.as_ptr(), ptrs.len()) }
}

/// Queues a console command on the running Android `ServerService`.
pub fn execute_android_server_command(command: &str) {
    if let Ok(c_cmd) = CString::new(command) {
        // SAFETY: valid NUL-terminated UTF-8 string.
        unsafe { renet_android_execute_server_command(c_cmd.as_ptr()) };
    }
}

/// Returns whether the Android `ServerService` is currently connected.
pub fn is_android_server_running() -> bool {
    // SAFETY: pure JNI query on main thread.
    unsafe { renet_android_is_server_running() }
}
