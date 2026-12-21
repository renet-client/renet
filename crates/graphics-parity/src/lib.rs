//! FFI to the original C++ graphics frontend (see `cpp/shim.cpp`).

unsafe extern "C" {
    fn cpp_graphics_run(
        caps: *const i32,
        cfg: *const i32,
        program: *const u8,
        size: usize,
        out: *mut *mut u8,
        out_size: *mut usize,
    );
    fn cpp_graphics_free(p: *mut u8);
}

/// Runs an encoded op program through the original `CGraphics_Threaded`
/// with the recording backend and returns its log.
///
/// `caps`: the 7 backend capability flags, canvas width/height, cutout
/// left/right. `cfg`: quad_as_triangle, screen width/height, fullscreen,
/// borderless, vsync, fsaa samples.
pub fn run_cpp(caps: &[i32; 11], cfg: &[i32; 7], program: &[u8]) -> Vec<u8> {
    // the shim keeps its log and backend knobs in globals
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = std::ptr::null_mut();
    let mut size = 0;
    // SAFETY: the shim reads exactly the documented array lengths and the
    // program bytes, and returns a malloc'd buffer of `size` bytes that is
    // copied before it is freed with the shim's own free.
    unsafe {
        cpp_graphics_run(
            caps.as_ptr(),
            cfg.as_ptr(),
            program.as_ptr(),
            program.len(),
            &mut out,
            &mut size,
        );
        let v = std::slice::from_raw_parts(out, size).to_vec();
        cpp_graphics_free(out);
        v
    }
}
