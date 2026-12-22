//! JNI and storage helpers for Android (`android/android_main.cpp`).

use std::ffi::{CStr, CString};
use std::os::raw::c_char;

unsafe extern "C" {
    fn renet_android_init() -> *const c_char;
    fn renet_android_restart_app();
    fn renet_android_start_server(pp_arguments: *const *const c_char, num_arguments: usize) -> bool;
    fn renet_android_execute_server_command(p_command: *const c_char);
    fn renet_android_is_server_running() -> bool;
    fn renet_android_import_assets(p_asset_dir: *const c_char, is_audio: bool);
    fn renet_android_export_asset(
        p_source_path: *const c_char,
        p_display_name: *const c_char,
        is_dir: bool,
    );
    fn renet_android_poll_import_status(
        p_importing: *mut bool,
        p_finished: *mut bool,
        p_permille: *mut i32,
        p_label: *mut c_char,
        label_cap: i32,
        p_error: *mut c_char,
        error_cap: i32,
    );
    fn renet_android_display_size(p_width: *mut i32, p_height: *mut i32);
    fn renet_android_supported_refresh_rates(p_out: *mut i32, cap: i32) -> i32;
    fn renet_android_current_refresh_rate() -> i32;
    fn renet_android_apply_display_mode(width: i32, height: i32, refresh_rate: i32) -> bool;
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

/// Snapshot of an in-progress or just-completed Android asset import.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportStatus {
    pub importing: bool,
    pub finished: bool,
    pub permille: i32,
    pub label: String,
    pub error: String,
}

/// Opens the Android document picker to import custom assets into `asset_dir`.
pub fn import_assets(asset_dir: &str, is_audio: bool) {
    if let Ok(c_dir) = CString::new(asset_dir) {
        // SAFETY: valid NUL-terminated UTF-8 string.
        unsafe { renet_android_import_assets(c_dir.as_ptr(), is_audio) };
    }
}

/// Opens the Android share sheet for a file or directory asset.
pub fn export_asset(source_path: &str, display_name: &str, is_dir: bool) {
    if let (Ok(c_src), Ok(c_name)) = (CString::new(source_path), CString::new(display_name)) {
        // SAFETY: valid NUL-terminated UTF-8 strings.
        unsafe { renet_android_export_asset(c_src.as_ptr(), c_name.as_ptr(), is_dir) };
    }
}

/// Polls Android asset import progress and consumes completion/error flags.
pub fn poll_import_status() -> ImportStatus {
    let mut importing = false;
    let mut finished = false;
    let mut permille = 0i32;
    let mut label_buf = [0u8; 256];
    let mut error_buf = [0u8; 512];
    // SAFETY: pointers and buffer lengths match the C++ signature.
    unsafe {
        renet_android_poll_import_status(
            &mut importing,
            &mut finished,
            &mut permille,
            label_buf.as_mut_ptr() as *mut c_char,
            label_buf.len() as i32,
            error_buf.as_mut_ptr() as *mut c_char,
            error_buf.len() as i32,
        );
    }
    let from_buf = |buf: &[u8]| {
        let len = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        String::from_utf8_lossy(&buf[..len]).into_owned()
    };
    ImportStatus {
        importing,
        finished,
        permille: permille.clamp(0, 1000),
        label: from_buf(&label_buf),
        error: from_buf(&error_buf),
    }
}

/// Returns the native landscape display size `(width, height)` in pixels.
pub fn display_size() -> (i32, i32) {
    let (mut w, mut h) = (0i32, 0i32);
    // SAFETY: valid pointers written by JNI shim on main thread.
    unsafe { renet_android_display_size(&mut w, &mut h) };
    (w, h)
}

/// Returns unique hardware refresh rates supported by the active Android display, descending.
pub fn supported_refresh_rates() -> Vec<i32> {
    let mut buf = [0i32; 32];
    // SAFETY: writes at most `buf.len()` i32 elements.
    let count = unsafe { renet_android_supported_refresh_rates(buf.as_mut_ptr(), buf.len() as i32) };
    let n = (count.max(0) as usize).min(buf.len());
    let mut rates: Vec<i32> = buf[..n].iter().copied().filter(|&hz| hz > 0).collect();
    if rates.is_empty() {
        rates.push(60);
    }
    rates
}

/// Returns the active or requested Android display refresh rate in Hz.
pub fn current_refresh_rate() -> i32 {
    // SAFETY: pure JNI query.
    let hz = unsafe { renet_android_current_refresh_rate() };
    if hz > 0 { hz } else { 60 }
}

/// Applies Android surface backing resolution and desired hardware refresh rate.
pub fn apply_display_mode(width: i32, height: i32, refresh_rate: i32) -> bool {
    // SAFETY: JNI call to `ClientActivity.applyDisplayMode`.
    unsafe { renet_android_apply_display_mode(width, height, refresh_rate) }
}
