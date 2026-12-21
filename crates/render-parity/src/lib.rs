//! FFI to the original C++ map rendering (see `cpp/shim.cpp`).

use std::ffi::{CString, c_char};

unsafe extern "C" {
    #[allow(clippy::too_many_arguments)]
    fn cpp_render_run(
        caps: *const i32,
        cfg: *const i32,
        font_dir: *const c_char,
        map_path: *const c_char,
        program: *const u8,
        size: usize,
        out: *mut *mut u8,
        out_size: *mut usize,
    );
    fn cpp_render_free(p: *mut u8);
}

/// Runs an encoded op program against the map at `map_path` through the
/// original `CMapRenderer` (drawing through `CGraphics_Threaded` with the
/// recording backend and `CTextRender`) and returns its log.
///
/// `caps`: the 7 backend capability flags, then canvas width and height.
/// `cfg`: screen width and height, number of map images, texture kind mask,
/// `CLayers` tilemap skip initialization.
pub fn run_cpp(
    caps: &[i32; 9],
    cfg: &[i32; 5],
    font_dir: &str,
    map_path: &str,
    program: &[u8],
) -> Vec<u8> {
    // the shim keeps its log and backend knobs in globals
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let font_dir = CString::new(font_dir).expect("font directory without NUL");
    let map_path = CString::new(map_path).expect("map path without NUL");
    let mut out = std::ptr::null_mut();
    let mut size = 0;
    // SAFETY: the shim reads exactly the documented array lengths, the two
    // NUL terminated strings and the program bytes, and returns a malloc'd
    // buffer of `size` bytes that is copied before it is freed with the
    // shim's own free.
    unsafe {
        cpp_render_run(
            caps.as_ptr(),
            cfg.as_ptr(),
            font_dir.as_ptr(),
            map_path.as_ptr(),
            program.as_ptr(),
            program.len(),
            &mut out,
            &mut size,
        );
        let v = std::slice::from_raw_parts(out, size).to_vec();
        cpp_render_free(out);
        v
    }
}
