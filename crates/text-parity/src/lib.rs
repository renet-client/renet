//! FFI to the original C++ text renderer (see `cpp/shim.cpp`).

use std::ffi::CString;

unsafe extern "C" {
    #[allow(clippy::too_many_arguments)]
    fn cpp_text_run(
        caps: *const i32,
        cfg: *const i32,
        font_dir: *const std::ffi::c_char,
        clock: i64,
        program: *const u8,
        size: usize,
        out: *mut *mut u8,
        out_size: *mut usize,
    );
    fn cpp_text_free(p: *mut u8);
}

/// Runs an encoded op program through the original `CTextRender` (drawing
/// through `CGraphics_Threaded` with the recording backend) and returns its
/// log.
///
/// `caps`: the 7 backend capability flags, then canvas width and height.
/// `cfg`: screen width and height. `font_dir`: where `fonts/<file>` is read
/// from. `clock`: the initial `time_get_nanoseconds` value.
pub fn run_cpp(
    caps: &[i32; 9],
    cfg: &[i32; 2],
    font_dir: &str,
    clock: i64,
    program: &[u8],
) -> Vec<u8> {
    // the shim keeps its log and backend knobs in globals
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let font_dir = CString::new(font_dir).expect("font directory without NUL");
    let mut out = std::ptr::null_mut();
    let mut size = 0;
    // SAFETY: the shim reads exactly the documented array lengths, the NUL
    // terminated directory and the program bytes, and returns a malloc'd
    // buffer of `size` bytes that is copied before it is freed with the
    // shim's own free.
    unsafe {
        cpp_text_run(
            caps.as_ptr(),
            cfg.as_ptr(),
            font_dir.as_ptr(),
            clock,
            program.as_ptr(),
            program.len(),
            &mut out,
            &mut size,
        );
        let v = std::slice::from_raw_parts(out, size).to_vec();
        cpp_text_free(out);
        v
    }
}
