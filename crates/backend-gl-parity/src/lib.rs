//! Differential harness for renet-backend-gl: both the original
//! `CCommandProcessorFragment_OpenGL3_3` (compiled from vendor/ddnet, see
//! `cpp/shim.cpp`) and the Rust port draw into their own GLX window on the
//! same X server (Xvfb, Mesa llvmpipe), from the same command stream.
//!
//! Compared per command buffer: the normalized GL call trace of both sides
//! (`cpp/trace.cpp`), the captured framebuffer at every swap (pixel by
//! pixel), the replies of read-pixel/screenshot/vsync commands, the texture
//! memory counter and the log messages.
//!
//! The command stream comes from the Rust frontend (`renet_graphics::Graphics`,
//! whose stream is proven identical to the C++ frontend by
//! renet-graphics-parity): [`TeeBackend`] is the frontend's backend and feeds
//! every buffer to both sides.

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::io::Read;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use renet_backend_gl::{Capabilities, GlBackend, GlConfig, Window};
use renet_graphics::backend::error_code;
use renet_graphics::command::{BlendMode, Command, CommandBuffer, PrimitiveType, State, WrapMode};
use renet_graphics::{Backend, BackendCaps, BackendInit, Storage, VideoMode};

pub mod ffi {
    use std::ffi::{c_char, c_void};
    unsafe extern "C" {
        pub fn cpp_backendgl_open_display(name: *const c_char) -> i32;
        pub fn cpp_backendgl_set_data_dir(dir: *const c_char);
        pub fn cpp_backendgl_window_open(x: i32, y: i32, w: i32, h: i32) -> *mut c_void;
        pub fn cpp_backendgl_window_close(win: *mut c_void);
        pub fn cpp_backendgl_make_current(win: *mut c_void) -> i32;
        pub fn cpp_backendgl_swap(win: *mut c_void);
        pub fn cpp_backendgl_swap_interval(win: *mut c_void, interval: i32) -> i32;
        pub fn cpp_backendgl_capture(win: *mut c_void, out: *mut u8);
        pub fn cpp_backendgl_glew_init(version: *mut i32) -> i32;
        pub fn cpp_backendgl_get_proc(name: *const c_char) -> *const c_void;
        pub fn cpp_backendgl_trace_enable(on: i32);
        pub fn cpp_backendgl_trace_take(out: *mut *mut c_char, size: *mut usize);
        pub fn cpp_backendgl_sources_take(out: *mut *mut c_char, size: *mut usize);
        pub fn cpp_backendgl_fake_strings(
            vendor: *const c_char,
            version: *const c_char,
            renderer: *const c_char,
        );
        pub fn cpp_backendgl_free(p: *mut c_void);
        pub fn cpp_backendgl_log_enable(on: i32);
        pub fn cpp_backendgl_logs_take(out: *mut *mut u8, size: *mut usize);
        pub fn cpp_backendgl_fragment_new(win: *mut c_void);
        pub fn cpp_backendgl_fragment_init(
            input: *const i32,
            output: *mut i32,
            strings: *mut c_char,
        );
        pub fn cpp_backendgl_fragment_shutdown();
        pub fn cpp_backendgl_fragment_delete();
        pub fn cpp_backendgl_fragment_run(
            data: *const u8,
            size: usize,
            reply: *mut *mut u8,
            reply_size: *mut usize,
        );
        pub fn cpp_backendgl_fragment_texture_memory() -> u64;
        pub fn cpp_backendgl_fragment_presented(out: *mut *mut u8, size: *mut usize) -> i32;
        pub fn cpp_backendgl_frames_take(out: *mut *mut u8, size: *mut usize, count: *mut usize);
        pub fn cpp_backendgl_parse_line(
            cfg: *const i32,
            line: *const c_char,
            out: *mut *mut u8,
            size: *mut usize,
        );
        pub fn cpp_backendgl_load_shader(
            cfg: *const i32,
            defines: *const c_char,
            file: *const c_char,
        ) -> i32;
        pub fn cpp_backendgl_blocklist(
            vendor: *const c_char,
            version: *const c_char,
            out: *mut i32,
        ) -> i32;
    }
}

/// Copies a malloc'd buffer from the shim and frees it.
///
/// # Safety
/// `p` must point to `size` readable bytes allocated by the shim's malloc.
unsafe fn take_buffer(p: *mut u8, size: usize) -> Vec<u8> {
    // SAFETY: the caller's contract.
    unsafe {
        let v = if size == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(p, size).to_vec()
        };
        ffi::cpp_backendgl_free(p.cast());
        v
    }
}

/// Calls a shim function that hands out a malloc'd buffer.
pub fn take(f: unsafe extern "C" fn(*mut *mut u8, *mut usize)) -> Vec<u8> {
    let mut p = std::ptr::null_mut();
    let mut n = 0;
    // SAFETY: the shim functions passed here write a malloc'd pointer and
    // its size.
    unsafe {
        f(&mut p, &mut n);
        take_buffer(p, n)
    }
}

fn take_chars(f: unsafe extern "C" fn(*mut *mut c_char, *mut usize)) -> Vec<u8> {
    let mut p = std::ptr::null_mut();
    let mut n = 0;
    // SAFETY: as in `take`.
    unsafe {
        f(&mut p, &mut n);
        take_buffer(p.cast(), n)
    }
}

pub fn data_dir() -> String {
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/ddnet-resources/data").to_owned()
}

/// The X display: `$DISPLAY`, else `:99`, else a new Xvfb on `:117`.
fn ensure_display() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let try_open = |name: &str| {
            let c = CString::new(name).unwrap();
            // SAFETY: a NUL-terminated name; the shim keeps the display.
            unsafe { ffi::cpp_backendgl_open_display(c.as_ptr()) != 0 }
        };
        let env = std::env::var("DISPLAY").ok();
        let mut ok = env.as_deref().is_some_and(try_open) || try_open(":99");
        if !ok {
            let _ = std::process::Command::new("Xvfb")
                .args([":117", "-screen", "0", "1280x1024x24"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
            for _ in 0..50 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if try_open(":117") {
                    ok = true;
                    break;
                }
            }
        }
        assert!(ok, "no X display (start `Xvfb :99 -screen 0 1280x1024x24`)");
        let dir = CString::new(data_dir()).unwrap();
        // SAFETY: a NUL-terminated path, copied by the shim.
        unsafe { ffi::cpp_backendgl_set_data_dir(dir.as_ptr()) };
        install_logger();
    });
}

// ---- log capture -----------------------------------------------------------

static RUST_LOGS: Mutex<String> = Mutex::new(String::new());
static RUST_LOG_ON: Mutex<bool> = Mutex::new(false);

struct CaptureLogger;

impl log::Log for CaptureLogger {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }
    fn log(&self, record: &log::Record<'_>) {
        // the backend's systems (the C++ side captures only the backend)
        let target = record.target();
        if !*RUST_LOG_ON.lock().unwrap()
            || !(target.starts_with("gfx") || target == "shadercompiler")
        {
            return;
        }
        let level = match record.level() {
            log::Level::Error => "error",
            log::Level::Warn => "warn",
            log::Level::Info => "info",
            log::Level::Debug => "debug",
            log::Level::Trace => "trace",
        };
        let mut logs = RUST_LOGS.lock().unwrap();
        logs.push_str(&format!("{level} {}: {}\n", record.target(), record.args()));
    }
    fn flush(&self) {}
}

fn install_logger() {
    static LOGGER: CaptureLogger = CaptureLogger;
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Trace);
}

/// Turns trace and log capture on or off for both sides.
pub fn capture(on: bool) {
    // SAFETY: plain flags in the shim.
    unsafe {
        ffi::cpp_backendgl_trace_enable(on as i32);
        ffi::cpp_backendgl_log_enable(on as i32);
    }
    *RUST_LOG_ON.lock().unwrap() = on;
}

pub fn take_trace() -> String {
    String::from_utf8_lossy(&take_chars(ffi::cpp_backendgl_trace_take)).into_owned()
}

pub fn take_sources() -> Vec<String> {
    let bytes = take_chars(ffi::cpp_backendgl_sources_take);
    let mut v: Vec<String> = bytes
        .split(|&b| b == 0)
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    v.pop();
    v
}

pub fn take_cpp_logs() -> String {
    String::from_utf8_lossy(&take(ffi::cpp_backendgl_logs_take)).into_owned()
}

pub fn take_rust_logs() -> String {
    std::mem::take(&mut *RUST_LOGS.lock().unwrap())
}

/// `glGetString` answers for vendor, version and renderer on both sides
/// (`None`: the driver's).
pub fn fake_strings(strings: Option<(&str, &str, &str)>) {
    match strings {
        Some((a, b, c)) => {
            let (a, b, c) = (
                CString::new(a).unwrap(),
                CString::new(b).unwrap(),
                CString::new(c).unwrap(),
            );
            // SAFETY: NUL-terminated strings, copied by the shim.
            unsafe { ffi::cpp_backendgl_fake_strings(a.as_ptr(), b.as_ptr(), c.as_ptr()) };
        }
        // SAFETY: null pointers end the override.
        None => unsafe {
            ffi::cpp_backendgl_fake_strings(std::ptr::null(), std::ptr::null(), std::ptr::null())
        },
    }
}

// ---- windows ---------------------------------------------------------------

/// The tests share one X server and the shim's globals.
pub fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// A mapped GLX window with a 3.3 core context.
pub struct GlWindow {
    raw: *mut c_void,
    pub width: i32,
    pub height: i32,
}

impl GlWindow {
    pub fn open(x: i32, y: i32, width: i32, height: i32) -> Self {
        ensure_display();
        // SAFETY: the display is open.
        let raw = unsafe { ffi::cpp_backendgl_window_open(x, y, width, height) };
        assert!(!raw.is_null(), "GLX 3.3 core context");
        GlWindow { raw, width, height }
    }

    pub fn make_current(&self) {
        // SAFETY: a live window.
        assert!(unsafe { ffi::cpp_backendgl_make_current(self.raw) } != 0);
    }

    /// The back buffer, bottom row first.
    pub fn capture(&self) -> Vec<u8> {
        let mut v = vec![0u8; self.width as usize * self.height as usize * 4];
        // SAFETY: `v` holds w*h*4 bytes; the window's context is current.
        unsafe { ffi::cpp_backendgl_capture(self.raw, v.as_mut_ptr()) };
        v
    }

    pub fn raw(&self) -> *mut c_void {
        self.raw
    }
}

impl Drop for GlWindow {
    fn drop(&mut self) {
        // SAFETY: a live window, closed once.
        unsafe { ffi::cpp_backendgl_window_close(self.raw) };
    }
}

/// A glow context for the current window, loading the tracing wrappers.
///
/// # Safety
/// A context must be current.
pub unsafe fn glow_context() -> glow::Context {
    // SAFETY: the caller's; the loader returns valid entry points.
    unsafe {
        glow::Context::from_loader_function_cstr(|name: &CStr| {
            ffi::cpp_backendgl_get_proc(name.as_ptr())
        })
    }
}

/// `glewInit` on the current context (the C++ side's GLEW pointers, swapped
/// for the tracing wrappers): the version `BackendInitGlew` picks.
pub fn glew_init() -> (i32, i32, i32) {
    let mut v = [0i32; 3];
    // SAFETY: a context is current; `v` holds 3 ints.
    assert!(
        unsafe { ffi::cpp_backendgl_glew_init(v.as_mut_ptr()) } != 0,
        "glewInit"
    );
    (v[0], v[1], v[2])
}

// ---- storage ---------------------------------------------------------------

/// `IStorage` over the data directory (as the shim's `CDataStorage`).
pub struct DataStorage;

impl Storage for DataStorage {
    fn open_read(&self, filename: &str, _storage_type: i32) -> Option<Box<dyn Read>> {
        let file = std::fs::File::open(format!("{}/{filename}", data_dir())).ok()?;
        Some(Box::new(file))
    }
    fn open_write(&self, _: &str, _: i32) -> (Option<Box<dyn std::io::Write + Send>>, String) {
        (None, String::new())
    }
}

// ---- command serialization (read by shim.cpp's RunOne) ---------------------

#[derive(Default)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn blob(&mut self, v: &[u8]) {
        self.u64(v.len() as u64);
        self.0.extend_from_slice(v);
    }
    fn color(&mut self, c: &renet_graphics::command::ColorF) {
        for v in [c.r, c.g, c.b, c.a] {
            self.f32(v);
        }
    }
    fn state(&mut self, s: &State) {
        self.u32(match s.blend_mode {
            BlendMode::None => 0,
            BlendMode::Alpha => 1,
            BlendMode::Additive => 2,
        });
        self.u32(match s.wrap_mode {
            WrapMode::Repeat => 0,
            WrapMode::Clamp => 1,
        });
        self.i32(s.texture);
        for v in [s.screen_tl.x, s.screen_tl.y, s.screen_br.x, s.screen_br.y] {
            self.f32(v);
        }
        self.u8(s.clip_enable as u8);
        for v in [s.clip_x, s.clip_y, s.clip_w, s.clip_h] {
            self.i32(v);
        }
    }
}

fn prim(p: PrimitiveType) -> u32 {
    match p {
        PrimitiveType::Lines => 0,
        PrimitiveType::Quads => 1,
        PrimitiveType::Triangles => 2,
    }
}

pub fn serialize(w: &mut Writer, cmd: &Command) {
    match cmd {
        Command::Signal(_) => w.u32(1),
        Command::TextureCreate {
            slot,
            width,
            height,
            flags,
            data,
        } => {
            w.u32(2);
            w.i32(*slot);
            w.u64(*width as u64);
            w.u64(*height as u64);
            w.i32(*flags);
            w.blob(data);
        }
        Command::TextureDestroy { slot } => {
            w.u32(3);
            w.i32(*slot);
        }
        Command::TextTexturesCreate {
            slot,
            slot_outline,
            width,
            height,
            text_data,
            text_outline_data,
        } => {
            w.u32(4);
            w.i32(*slot);
            w.i32(*slot_outline);
            w.u64(*width as u64);
            w.u64(*height as u64);
            w.blob(text_data);
            w.blob(text_outline_data);
        }
        Command::TextTexturesDestroy { slot, slot_outline } => {
            w.u32(5);
            w.i32(*slot);
            w.i32(*slot_outline);
        }
        Command::TextTextureUpdate {
            slot,
            x,
            y,
            width,
            height,
            data,
        } => {
            w.u32(6);
            w.i32(*slot);
            w.i32(*x);
            w.i32(*y);
            w.u64(*width as u64);
            w.u64(*height as u64);
            w.blob(data);
        }
        Command::Clear { color, force_clear } => {
            w.u32(7);
            w.color(color);
            w.u8(*force_clear as u8);
        }
        Command::Render {
            state,
            prim_type,
            prim_count,
            vertices,
        } => {
            w.u32(8);
            w.state(state);
            w.u32(prim(*prim_type));
            w.u64(*prim_count as u64);
            w.blob(bytemuck::cast_slice(vertices));
        }
        Command::RenderTex3D {
            state,
            prim_type,
            prim_count,
            vertices,
        } => {
            w.u32(9);
            w.state(state);
            w.u32(prim(*prim_type));
            w.u64(*prim_count as u64);
            w.blob(bytemuck::cast_slice(vertices));
        }
        Command::CreateBufferObject {
            buffer_index,
            upload_data,
            data_size,
            flags,
        }
        | Command::RecreateBufferObject {
            buffer_index,
            upload_data,
            data_size,
            flags,
        } => {
            w.u32(if matches!(cmd, Command::CreateBufferObject { .. }) {
                10
            } else {
                11
            });
            w.i32(*buffer_index);
            w.u64(*data_size as u64);
            w.i32(*flags);
            w.u8(upload_data.is_some() as u8);
            if let Some(d) = upload_data {
                w.blob(d);
            }
        }
        Command::UpdateBufferObject {
            buffer_index,
            offset,
            upload_data,
        } => {
            w.u32(12);
            w.i32(*buffer_index);
            w.u64(*offset as u64);
            w.blob(upload_data);
        }
        Command::CopyBufferObject {
            write_buffer_index,
            read_buffer_index,
            read_offset,
            write_offset,
            copy_size,
        } => {
            w.u32(13);
            w.i32(*write_buffer_index);
            w.i32(*read_buffer_index);
            w.u64(*read_offset as u64);
            w.u64(*write_offset as u64);
            w.u64(*copy_size as u64);
        }
        Command::DeleteBufferObject { buffer_index } => {
            w.u32(14);
            w.i32(*buffer_index);
        }
        Command::CreateBufferContainer {
            buffer_container_index,
            stride,
            vert_buffer_binding_index,
            attributes,
        }
        | Command::UpdateBufferContainer {
            buffer_container_index,
            stride,
            vert_buffer_binding_index,
            attributes,
        } => {
            w.u32(if matches!(cmd, Command::CreateBufferContainer { .. }) {
                15
            } else {
                16
            });
            w.i32(*buffer_container_index);
            w.i32(*stride);
            w.i32(*vert_buffer_binding_index);
            w.u64(attributes.len() as u64);
            for a in attributes {
                w.i32(a.data_type_count);
                w.u32(a.ty);
                w.u8(a.normalized as u8);
                w.u64(a.offset as u64);
                w.u32(a.func_type);
            }
        }
        Command::DeleteBufferContainer {
            buffer_container_index,
            destroy_all_bo,
        } => {
            w.u32(17);
            w.i32(*buffer_container_index);
            w.u8(*destroy_all_bo as u8);
        }
        Command::IndicesRequiredNumNotify {
            required_indices_num,
        } => {
            w.u32(18);
            w.u32(*required_indices_num);
        }
        Command::RenderTileLayer {
            state,
            color,
            indices_offsets,
            draw_count,
            indices_draw_num,
            buffer_container_index,
        } => {
            w.u32(19);
            w.state(state);
            w.color(color);
            w.i32(*indices_draw_num);
            w.i32(*buffer_container_index);
            let n = indices_offsets.len().min(draw_count.len());
            w.u64(n as u64);
            for i in 0..n {
                w.u64(indices_offsets[i] as u64);
                w.u32(draw_count[i]);
            }
        }
        Command::RenderBorderTile {
            state,
            color,
            indices_offset,
            draw_num,
            buffer_container_index,
            offset,
            scale,
        } => {
            w.u32(20);
            w.state(state);
            w.color(color);
            w.u64(*indices_offset as u64);
            w.u32(*draw_num);
            w.i32(*buffer_container_index);
            for v in [offset.x, offset.y, scale.x, scale.y] {
                w.f32(v);
            }
        }
        Command::RenderQuadLayer {
            grouped,
            state,
            buffer_container_index,
            quad_info,
            quad_num,
            quad_offset,
        } => {
            w.u32(21);
            w.u8(*grouped as u8);
            w.state(state);
            w.i32(*buffer_container_index);
            w.u64(*quad_num as u64);
            w.i32(*quad_offset);
            w.blob(bytemuck::cast_slice(quad_info));
        }
        Command::RenderText {
            state,
            buffer_container_index,
            texture_size,
            text_texture_index,
            text_outline_texture_index,
            draw_num,
            text_color,
            text_outline_color,
        } => {
            w.u32(22);
            w.state(state);
            w.i32(*buffer_container_index);
            w.i32(*texture_size);
            w.i32(*text_texture_index);
            w.i32(*text_outline_texture_index);
            w.i32(*draw_num);
            w.color(text_color);
            w.color(text_outline_color);
        }
        Command::RenderQuadContainer {
            state,
            buffer_container_index,
            draw_num,
            offset,
        } => {
            w.u32(23);
            w.state(state);
            w.i32(*buffer_container_index);
            w.u32(*draw_num);
            w.u64(*offset as u64);
        }
        Command::RenderQuadContainerEx {
            state,
            buffer_container_index,
            rotation,
            center,
            vertex_color,
            draw_num,
            offset,
        } => {
            w.u32(24);
            w.state(state);
            w.i32(*buffer_container_index);
            w.f32(*rotation);
            w.f32(center.x);
            w.f32(center.y);
            w.color(vertex_color);
            w.u32(*draw_num);
            w.u64(*offset as u64);
        }
        Command::RenderQuadContainerAsSpriteMultiple {
            state,
            buffer_container_index,
            render_info,
            center,
            vertex_color,
            draw_num,
            draw_count,
            offset,
        } => {
            w.u32(25);
            w.state(state);
            w.i32(*buffer_container_index);
            w.blob(bytemuck::cast_slice(render_info));
            w.f32(center.x);
            w.f32(center.y);
            w.color(vertex_color);
            w.u32(*draw_num);
            w.u32(*draw_count);
            w.u64(*offset as u64);
        }
        Command::Swap => w.u32(26),
        Command::MultiSampling {
            requested_multi_sampling_count,
            ..
        } => {
            w.u32(27);
            w.u32(*requested_multi_sampling_count);
        }
        Command::VSync { vsync, .. } => {
            w.u32(28);
            w.i32(*vsync);
        }
        Command::TrySwapAndReadPixel { position, .. } => {
            w.u32(29);
            w.i32(position.x);
            w.i32(position.y);
        }
        Command::TrySwapAndScreenshot { .. } => w.u32(30),
        Command::UpdateViewport {
            x,
            y,
            width,
            height,
            drawable_width,
            drawable_height,
            by_resize,
        } => {
            w.u32(31);
            for v in [*x, *y, *width, *height, *drawable_width, *drawable_height] {
                w.i32(v);
            }
            w.u8(*by_resize as u8);
        }
        Command::WindowCreateNtf { window_id } => {
            w.u32(32);
            w.u32(*window_id);
        }
        Command::WindowDestroyNtf { window_id } => {
            w.u32(33);
            w.u32(*window_id);
        }
    }
}

/// The replies the Rust side gave, in the shim's format.
enum ReplyRef {
    VSync(Arc<Mutex<bool>>),
    ReadPixel(Arc<Mutex<renet_image::ColorRgba>>, Arc<Mutex<bool>>),
    Screenshot(Arc<Mutex<Option<renet_image::ImageInfo>>>, Arc<Mutex<bool>>),
}

fn reply_ref(cmd: &Command) -> Option<ReplyRef> {
    match cmd {
        Command::VSync { ret_ok, .. } => Some(ReplyRef::VSync(ret_ok.clone())),
        Command::TrySwapAndReadPixel { color, swapped, .. } => {
            Some(ReplyRef::ReadPixel(color.clone(), swapped.clone()))
        }
        Command::TrySwapAndScreenshot { image, swapped } => {
            Some(ReplyRef::Screenshot(image.clone(), swapped.clone()))
        }
        _ => None,
    }
}

fn write_reply(w: &mut Writer, r: &ReplyRef) {
    match r {
        ReplyRef::VSync(ok) => {
            w.u32(28);
            w.u8(*ok.lock().unwrap() as u8);
        }
        ReplyRef::ReadPixel(color, swapped) => {
            let c = *color.lock().unwrap();
            w.u32(29);
            for v in [c.r, c.g, c.b, c.a] {
                w.f32(v);
            }
            w.u8(*swapped.lock().unwrap() as u8);
        }
        ReplyRef::Screenshot(image, swapped) => {
            w.u32(30);
            let image = image.lock().unwrap();
            match image.as_ref() {
                Some(img) => {
                    w.u64(img.width as u64);
                    w.u64(img.height as u64);
                    w.i32(img.format as i32);
                    w.blob(&img.data);
                }
                None => {
                    w.u64(0);
                    w.u64(0);
                    w.i32(-1);
                    w.blob(&[]);
                }
            }
            w.u8(*swapped.lock().unwrap() as u8);
        }
    }
}

// ---- comparison report -----------------------------------------------------

/// What was compared and what differed.
#[derive(Debug, Default)]
pub struct Report {
    pub buffers: usize,
    pub commands: usize,
    pub trace_lines: usize,
    pub trace_mismatches: usize,
    pub frames: usize,
    pub frames_identical: usize,
    /// Frames with at least 16 distinct colors (not a blank clear).
    pub frames_with_content: usize,
    pub pixels: u64,
    pub pixels_differing: u64,
    pub replies: usize,
    pub reply_mismatches: usize,
    pub log_lines: usize,
    pub log_mismatches: usize,
    pub memory_checks: usize,
    pub memory_mismatches: usize,
    pub shader_sources: usize,
    pub shader_source_mismatches: usize,
    pub presented_checks: usize,
    pub presented_mismatches: usize,
    pub first_problems: Vec<String>,
}

impl Report {
    fn problem(&mut self, what: String) {
        if self.first_problems.len() < 8 {
            self.first_problems.push(what);
        }
    }

    pub fn is_clean(&self) -> bool {
        self.trace_mismatches == 0
            && self.frames == self.frames_identical
            && self.pixels_differing == 0
            && self.reply_mismatches == 0
            && self.log_mismatches == 0
            && self.memory_mismatches == 0
            && self.shader_source_mismatches == 0
            && self.presented_mismatches == 0
    }

    pub fn add(&mut self, o: &Report) {
        self.buffers += o.buffers;
        self.commands += o.commands;
        self.trace_lines += o.trace_lines;
        self.trace_mismatches += o.trace_mismatches;
        self.frames += o.frames;
        self.frames_identical += o.frames_identical;
        self.frames_with_content += o.frames_with_content;
        self.pixels += o.pixels;
        self.pixels_differing += o.pixels_differing;
        self.replies += o.replies;
        self.reply_mismatches += o.reply_mismatches;
        self.log_lines += o.log_lines;
        self.log_mismatches += o.log_mismatches;
        self.memory_checks += o.memory_checks;
        self.memory_mismatches += o.memory_mismatches;
        self.shader_sources += o.shader_sources;
        self.shader_source_mismatches += o.shader_source_mismatches;
        self.presented_checks += o.presented_checks;
        self.presented_mismatches += o.presented_mismatches;
        for p in &o.first_problems {
            if self.first_problems.len() < 8 {
                self.first_problems.push(p.clone());
            }
        }
    }

    pub fn summary(&self) -> String {
        format!(
            "buffers {} commands {} | trace lines {} mismatching {} | frames identical {}/{} (with content {}) pixels differing {}/{} | replies {} mismatching {} | log lines {} mismatching {} | memory {} mismatching {} | shader sources {} mismatching {} | presented {} mismatching {}",
            self.buffers,
            self.commands,
            self.trace_lines,
            self.trace_mismatches,
            self.frames_identical,
            self.frames,
            self.frames_with_content,
            self.pixels_differing,
            self.pixels,
            self.replies,
            self.reply_mismatches,
            self.log_lines,
            self.log_mismatches,
            self.memory_checks,
            self.memory_mismatches,
            self.shader_sources,
            self.shader_source_mismatches,
            self.presented_checks,
            self.presented_mismatches,
        )
    }

    /// Compares two traces line by line.
    pub fn compare_text(
        &mut self,
        what: &str,
        cpp: &str,
        rust: &str,
        lines: impl Fn(&mut Self) -> &mut usize,
        bad: impl Fn(&mut Self) -> &mut usize,
    ) {
        let (a, b): (Vec<&str>, Vec<&str>) = (cpp.lines().collect(), rust.lines().collect());
        *lines(self) += a.len().max(b.len());
        if a != b {
            let i = a
                .iter()
                .zip(&b)
                .position(|(x, y)| x != y)
                .unwrap_or(a.len().min(b.len()));
            let n = a.len().max(b.len()) - a.iter().zip(&b).filter(|(x, y)| x == y).count();
            *bad(self) += n;
            let ctx = |v: &[&str]| v[i.saturating_sub(3)..(i + 3).min(v.len())].join("\n    ");
            self.problem(format!(
                "{what} differs at line {i} ({} vs {} lines):\n  C++:\n    {}\n  Rust:\n    {}",
                a.len(),
                b.len(),
                ctx(&a),
                ctx(&b)
            ));
        }
    }

    pub fn compare_frames(&mut self, cpp: &[Vec<u8>], rust: &[Vec<u8>]) {
        self.frames += cpp.len().max(rust.len());
        if cpp.len() != rust.len() {
            self.problem(format!("frame count {} vs {}", cpp.len(), rust.len()));
        }
        for (a, b) in cpp.iter().zip(rust) {
            let pixels = (a.len() / 4) as u64;
            self.pixels += pixels;
            let differing = a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count() as u64;
            self.pixels_differing += differing;
            let mut colors: Vec<&[u8]> = a.chunks(4).collect();
            colors.sort_unstable();
            colors.dedup();
            if colors.len() >= 16 {
                self.frames_with_content += 1;
            }
            if differing == 0 && a.len() == b.len() {
                self.frames_identical += 1;
            } else {
                self.problem(format!(
                    "frame {} differs in {differing} pixels",
                    self.frames
                ));
            }
        }
    }
}

/// Splits concatenated frames.
fn split_frames(data: Vec<u8>, count: usize) -> Vec<Vec<u8>> {
    if count == 0 {
        return Vec::new();
    }
    let size = data.len() / count;
    data.chunks(size).map(<[u8]>::to_vec).collect()
}

fn take_cpp_frames() -> Vec<Vec<u8>> {
    let mut p = std::ptr::null_mut();
    let (mut n, mut count) = (0, 0);
    // SAFETY: the shim writes a malloc'd buffer, its size and the count.
    let data = unsafe {
        ffi::cpp_backendgl_frames_take(&mut p, &mut n, &mut count);
        take_buffer(p, n)
    };
    split_frames(data, count)
}

// ---- the Rust side's window ------------------------------------------------

/// [`Window`] over a [`GlWindow`]: every swap captures the back buffer.
pub struct TestWindow {
    win: Rc<GlWindow>,
    frames: Rc<RefCell<Vec<Vec<u8>>>>,
}

impl Window for TestWindow {
    fn swap(&mut self) {
        self.frames.borrow_mut().push(self.win.capture());
        // SAFETY: a live window, its context current.
        unsafe { ffi::cpp_backendgl_swap(self.win.raw()) };
    }
    fn set_swap_interval(&mut self, interval: i32) -> bool {
        // SAFETY: a live window.
        unsafe { ffi::cpp_backendgl_swap_interval(self.win.raw(), interval) == 0 }
    }
    fn drawable_size(&self) -> (i32, i32) {
        (self.win.width, self.win.height)
    }
}

// ---- both sides ------------------------------------------------------------

/// The two windows and backends, the frontend's backend being [`TeeBackend`].
pub struct Pair {
    pub cpp_win: Rc<GlWindow>,
    pub rust_win: Rc<GlWindow>,
    pub rust: GlBackend<TestWindow>,
    rust_frames: Rc<RefCell<Vec<Vec<u8>>>>,
    pub glew: (i32, i32, i32),
    pub report: Report,
    pub gl_config: GlConfig,
    cpp_caps: Capabilities,
    cpp_strings: (String, String, String),
    cpp_initialized: bool,
}

/// `str_copy` out of a fixed 256-byte buffer.
fn c_string(b: &[c_char]) -> String {
    let bytes: Vec<u8> = b
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn caps_to_ints(c: &Capabilities) -> [i32; 14] {
    [
        c.tile_buffering as i32,
        c.quad_buffering as i32,
        c.text_buffering as i32,
        c.quad_container_buffering as i32,
        c.mip_mapping as i32,
        c.npot_textures as i32,
        c.textures_3d as i32,
        c.textures_2d_array as i32,
        c.textures_2d_array_as_extension as i32,
        c.shader_support as i32,
        c.triangles_as_quads as i32,
        c.context_major,
        c.context_minor,
        c.context_patch,
    ]
}

pub fn caps_from_ints(v: &[i32]) -> Capabilities {
    Capabilities {
        tile_buffering: v[0] != 0,
        quad_buffering: v[1] != 0,
        text_buffering: v[2] != 0,
        quad_container_buffering: v[3] != 0,
        mip_mapping: v[4] != 0,
        npot_textures: v[5] != 0,
        textures_3d: v[6] != 0,
        textures_2d_array: v[7] != 0,
        textures_2d_array_as_extension: v[8] != 0,
        shader_support: v[9] != 0,
        triangles_as_quads: v[10] != 0,
        context_major: v[11],
        context_minor: v[12],
        context_patch: v[13],
    }
}

/// The C++ `SCommand_Init` result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CppInit {
    pub init_error: i32,
    pub driver_is_blocked: i32,
    pub caps: Capabilities,
    pub error_string: Option<String>,
    pub strings: (String, String, String),
}

/// Runs `SCommand_Init` on the current C++ fragment.
#[allow(clippy::too_many_arguments)]
pub fn cpp_fragment_init(
    gles: bool,
    requested: (i32, i32, i32),
    glew: (i32, i32, i32),
    config: &GlConfig,
    size: (i32, i32),
    caps: &Capabilities,
) -> CppInit {
    let mut input = vec![
        gles as i32,
        requested.0,
        requested.1,
        requested.2,
        glew.0,
        glew.1,
        glew.2,
        config.gfx_gl_texture_lod_bias,
        config.gfx_driver_is_blocked,
        config.dbg_gfx,
        size.0,
        size.1,
    ];
    input.extend_from_slice(&caps_to_ints(caps));
    let mut out = [0i32; 17];
    let mut strings = [0 as c_char; 1024];
    // SAFETY: the buffers have the sizes the shim documents.
    unsafe {
        ffi::cpp_backendgl_fragment_init(input.as_ptr(), out.as_mut_ptr(), strings.as_mut_ptr())
    };
    CppInit {
        init_error: out[0],
        driver_is_blocked: out[1],
        caps: caps_from_ints(&out[2..16]),
        error_string: (out[16] != 0).then(|| c_string(&strings[768..])),
        strings: (
            c_string(&strings[..256]),
            c_string(&strings[256..512]),
            c_string(&strings[512..768]),
        ),
    }
}

/// Runs serialized commands on the C++ fragment and returns its replies.
pub fn cpp_run(data: &[u8]) -> Vec<u8> {
    let mut p = std::ptr::null_mut();
    let mut n = 0;
    // SAFETY: `data` is readable; the shim returns a malloc'd reply.
    unsafe {
        ffi::cpp_backendgl_fragment_run(data.as_ptr(), data.len(), &mut p, &mut n);
        take_buffer(p, n)
    }
}

impl Pair {
    /// Two windows of `width`×`height` side by side and a Rust backend.
    pub fn new(width: i32, height: i32, gl_config: GlConfig) -> Self {
        let cpp_win = Rc::new(GlWindow::open(0, 0, width, height));
        let rust_win = Rc::new(GlWindow::open(width + 16, 0, width, height));
        cpp_win.make_current();
        let glew = glew_init();
        rust_win.make_current();
        // SAFETY: the Rust window's context is current.
        let gl = unsafe { glow_context() };
        let rust_frames = Rc::new(RefCell::new(Vec::new()));
        let window = TestWindow {
            win: rust_win.clone(),
            frames: rust_frames.clone(),
        };
        // SAFETY: the Rust window's context is made current before every
        // call into the backend (`Pair::rust`).
        let rust = unsafe { GlBackend::new(gl, window, Box::new(DataStorage), gl_config.clone()) };
        // SAFETY: a live window.
        unsafe { ffi::cpp_backendgl_fragment_new(cpp_win.raw()) };
        Pair {
            cpp_win,
            rust_win,
            rust,
            rust_frames,
            glew,
            report: Report::default(),
            gl_config,
            cpp_caps: Capabilities::default(),
            cpp_strings: Default::default(),
            cpp_initialized: false,
        }
    }

    /// Compares what both sides traced and logged since the last check.
    fn compare_captures(&mut self, what: &str, cpp_trace: &str, cpp_logs: &str) {
        if let Ok(path) = std::env::var("BACKENDGL_PARITY_DUMP") {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                let _ = writeln!(f, "== {what}\n{cpp_trace}{cpp_logs}");
            }
        }
        let rust_trace = take_trace();
        let rust_logs = take_rust_logs();
        self.report.compare_text(
            &format!("{what} trace"),
            cpp_trace,
            &rust_trace,
            |r| &mut r.trace_lines,
            |r| &mut r.trace_mismatches,
        );
        self.report.compare_text(
            &format!("{what} log"),
            cpp_logs,
            &rust_logs,
            |r| &mut r.log_lines,
            |r| &mut r.log_mismatches,
        );
    }

    fn compare_sources(&mut self, cpp: Vec<String>, rust: Vec<String>) {
        self.report.shader_sources += cpp.len().max(rust.len());
        if cpp != rust {
            let n =
                cpp.len().max(rust.len()) - cpp.iter().zip(&rust).filter(|(a, b)| a == b).count();
            self.report.shader_source_mismatches += n;
            self.report.problem(format!(
                "{n} shader sources differ ({} vs {})",
                cpp.len(),
                rust.len()
            ));
        }
    }

    /// `CGraphicsBackend_SDL_GL::Init`'s GL part on both sides.
    pub fn init(&mut self, init: &mut BackendInit) -> i32 {
        // C++: SCommand_Init, then the viewport
        self.cpp_win.make_current();
        let _ = take_trace();
        let _ = take_sources();
        let _ = take_cpp_logs();
        capture(true);
        let size = (self.cpp_win.width, self.cpp_win.height);
        let requested = (init.gl_major, init.gl_minor, init.gl_patch);
        let mut cpp_caps = self.cpp_caps;
        // SAFETY: a live window.
        unsafe {
            ffi::cpp_backendgl_swap_interval(
                self.cpp_win.raw(),
                (init.flags & renet_graphics::backend::init_flag::VSYNC != 0) as i32,
            )
        };
        let cpp = cpp_fragment_init(
            false,
            requested,
            self.glew,
            &self.gl_config,
            size,
            &cpp_caps,
        );
        cpp_caps = cpp.caps;
        if cpp.init_error == 0 {
            let mut w = Writer::default();
            serialize(
                &mut w,
                &Command::UpdateViewport {
                    x: 0,
                    y: 0,
                    width: size.0,
                    height: size.1,
                    drawable_width: size.0,
                    drawable_height: size.1,
                    by_resize: true,
                },
            );
            cpp_run(&w.0);
            self.cpp_initialized = true;
        }
        capture(false);
        let cpp_trace = take_trace();
        let cpp_sources = take_sources();
        let cpp_logs = take_cpp_logs();

        // Rust
        self.rust_win.make_current();
        capture(true);
        let r = self.rust.init(init);
        capture(false);
        let rust_sources = take_sources();
        self.compare_captures("init", &cpp_trace, &cpp_logs);
        self.compare_sources(cpp_sources, rust_sources);

        let rust_caps = *self.rust.capabilities();
        if rust_caps != cpp_caps || (cpp.init_error == 0) != (r == error_code::NONE) {
            self.report
                .problem(format!("init: C++ {cpp:?} vs Rust {r} {rust_caps:?}"));
            self.report.reply_mismatches += 1;
        }
        let rust_strings = (
            self.rust.vendor_string(),
            self.rust.version_string(),
            self.rust.renderer_string(),
        );
        if rust_strings != cpp.strings
            || self.rust.config().gfx_driver_is_blocked != cpp.driver_is_blocked
        {
            self.report.problem(format!(
                "init strings: {:?} vs {rust_strings:?}",
                cpp.strings
            ));
            self.report.reply_mismatches += 1;
        }
        self.report.replies += 2;
        self.cpp_caps = cpp_caps;
        self.cpp_strings = cpp.strings;
        r
    }

    /// One command buffer on both sides.
    pub fn run_buffer(&mut self, buffer: &mut CommandBuffer) {
        self.report.buffers += 1;
        self.report.commands += buffer.commands.len();
        let mut w = Writer::default();
        let mut replies = Vec::new();
        for cmd in &buffer.commands {
            serialize(&mut w, cmd);
            replies.extend(reply_ref(cmd));
        }

        self.cpp_win.make_current();
        capture(true);
        let cpp_reply = cpp_run(&w.0);
        capture(false);
        let cpp_trace = take_trace();
        let cpp_logs = take_cpp_logs();
        let cpp_frames = take_cpp_frames();
        // SAFETY: plain read of an atomic in the shim.
        let cpp_memory = unsafe { ffi::cpp_backendgl_fragment_texture_memory() };

        self.rust_win.make_current();
        capture(true);
        self.rust.run_buffer(buffer);
        capture(false);
        self.compare_captures("buffer", &cpp_trace, &cpp_logs);
        let rust_frames = std::mem::take(&mut *self.rust_frames.borrow_mut());
        self.report.compare_frames(&cpp_frames, &rust_frames);

        let mut rw = Writer::default();
        for r in &replies {
            write_reply(&mut rw, r);
        }
        self.report.replies += replies.len();
        if rw.0 != cpp_reply {
            self.report.reply_mismatches += 1;
            self.report.problem("replies differ".into());
        }
        self.report.memory_checks += 1;
        if self.rust.texture_memory_usage() != cpp_memory {
            self.report.memory_mismatches += 1;
            self.report.problem(format!(
                "texture memory {cpp_memory} vs {}",
                self.rust.texture_memory_usage()
            ));
        }
    }

    /// Compares `GetPresentedImageData` of both sides.
    pub fn compare_presented(&mut self) {
        self.cpp_win.make_current();
        capture(true);
        let mut p = std::ptr::null_mut();
        let mut n = 0;
        // SAFETY: the shim returns a malloc'd buffer (or nothing, -1).
        let cpp = unsafe {
            if ffi::cpp_backendgl_fragment_presented(&mut p, &mut n) == 0 {
                take_buffer(p, n)
            } else {
                Vec::new()
            }
        };
        capture(false);
        let cpp_trace = take_trace();
        let cpp_logs = take_cpp_logs();
        self.rust_win.make_current();
        capture(true);
        let rust = self.rust.presented_image_data();
        capture(false);
        self.compare_captures("presented", &cpp_trace, &cpp_logs);
        let mut w = Writer::default();
        match rust {
            Some(img) => {
                w.u8(1);
                w.u32(img.width);
                w.u32(img.height);
                w.i32(img.format as i32);
                w.blob(&img.data);
            }
            None => {
                w.u8(0);
                w.u32(0);
                w.u32(0);
                w.i32(-1);
                w.blob(&[]);
            }
        }
        self.report.presented_checks += 1;
        if w.0 != cpp {
            self.report.presented_mismatches += 1;
            self.report.problem("presented image differs".into());
        }
    }

    pub fn shutdown(&mut self) {
        self.cpp_win.make_current();
        capture(true);
        if self.cpp_initialized {
            // SAFETY: the fragment exists.
            unsafe { ffi::cpp_backendgl_fragment_shutdown() };
            self.cpp_initialized = false;
        }
        capture(false);
        let cpp_trace = take_trace();
        let cpp_logs = take_cpp_logs();
        self.rust_win.make_current();
        capture(true);
        self.rust.shutdown();
        capture(false);
        self.compare_captures("shutdown", &cpp_trace, &cpp_logs);
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        // SAFETY: deletes the shim's fragment (no GL calls).
        unsafe { ffi::cpp_backendgl_fragment_delete() };
        // SAFETY: releases the current context.
        unsafe { ffi::cpp_backendgl_make_current(std::ptr::null_mut()) };
    }
}

/// The frontend's backend: every call goes to both sides through [`Pair`].
pub struct TeeBackend(pub Rc<RefCell<Pair>>);

impl Backend for TeeBackend {
    fn init(&mut self, init: &mut BackendInit) -> i32 {
        self.0.borrow_mut().init(init)
    }
    fn shutdown(&mut self) -> i32 {
        self.0.borrow_mut().shutdown();
        0
    }
    fn texture_memory_usage(&self) -> u64 {
        self.0.borrow().rust.texture_memory_usage()
    }
    fn buffer_memory_usage(&self) -> u64 {
        0
    }
    fn streamed_memory_usage(&self) -> u64 {
        0
    }
    fn staging_memory_usage(&self) -> u64 {
        0
    }
    fn video_modes(&mut self, _: usize, _: f32, _: i32, _: i32, _: i32) -> Vec<VideoMode> {
        Vec::new()
    }
    fn current_video_mode(&mut self, h: f32, mw: i32, mh: i32, s: i32) -> VideoMode {
        self.0.borrow_mut().rust.current_video_mode(h, mw, mh, s)
    }
    fn num_screens(&self) -> i32 {
        1
    }
    fn screen_name(&self, _: i32) -> String {
        String::new()
    }
    fn minimize(&mut self) {}
    fn set_window_params(&mut self, _: i32, _: bool) {}
    fn set_window_screen(&mut self, _: i32, _: bool, _: &mut (i32, i32)) -> bool {
        false
    }
    fn update_display_mode(&mut self, _: i32, _: &mut (i32, i32)) -> bool {
        false
    }
    fn window_screen(&mut self) -> i32 {
        0
    }
    fn window_active(&mut self) -> i32 {
        1
    }
    fn window_open(&mut self) -> i32 {
        1
    }
    fn set_window_grab(&mut self, _: bool) {}
    fn resize_window(&mut self, _: i32, _: i32, _: i32) -> bool {
        false
    }
    fn viewport_size(&mut self) -> (i32, i32) {
        self.0.borrow_mut().rust.viewport_size()
    }
    fn display_cutout_insets(&mut self) -> (i32, i32) {
        (0, 0)
    }
    fn notify_window(&mut self) {}
    fn is_screen_keyboard_shown(&mut self) -> bool {
        false
    }
    fn window_destroy_ntf(&mut self, _: u32) {}
    fn window_create_ntf(&mut self, _: u32) {}
    fn run_buffer(&mut self, buffer: &mut CommandBuffer) {
        self.0.borrow_mut().run_buffer(buffer);
    }
    fn is_idle(&self) -> bool {
        true
    }
    fn wait_for_idle(&mut self) {}
    fn caps(&self) -> BackendCaps {
        self.0.borrow().rust.caps()
    }
    fn vendor_string(&self) -> String {
        self.0.borrow().rust.vendor_string()
    }
    fn version_string(&self) -> String {
        self.0.borrow().rust.version_string()
    }
    fn renderer_string(&self) -> String {
        self.0.borrow().rust.renderer_string()
    }
    fn fatal_error(&self) -> String {
        String::new()
    }
    fn take_warnings(&mut self) -> Option<Vec<String>> {
        None
    }
}

/// CGLSLCompiler::ParseLine of the original: cfg = major, minor, patch,
/// gles, lod bias ×1000, has texture array, replace type, fragment.
pub fn cpp_parse_line(cfg: &[i32; 8], line: &str) -> Vec<u8> {
    let c = CString::new(line).unwrap();
    let mut p = std::ptr::null_mut();
    let mut n = 0;
    // SAFETY: `cfg` holds 8 ints, `c` is NUL-terminated.
    unsafe {
        ffi::cpp_backendgl_parse_line(cfg.as_ptr(), c.as_ptr(), &mut p, &mut n);
        take_buffer(p, n)
    }
}

/// CGLSL::LoadShader of the original; the source it passed to GL, if any.
pub fn cpp_load_shader(cfg: &[i32; 8], defines: &[(&str, &str)], file: &str) -> Option<String> {
    let defines: String = defines.iter().map(|(n, v)| format!("{n}={v}\n")).collect();
    let (d, f) = (CString::new(defines).unwrap(), CString::new(file).unwrap());
    let _ = take_sources();
    capture(true);
    // SAFETY: `cfg` holds 8 ints; the strings are NUL-terminated.
    unsafe { ffi::cpp_backendgl_load_shader(cfg.as_ptr(), d.as_ptr(), f.as_ptr()) };
    capture(false);
    let _ = take_trace();
    let _ = take_cpp_logs();
    take_sources().pop()
}

/// ParseBlocklistDriverVersions of the original.
pub fn cpp_blocklist(vendor: &str, version: &str) -> Option<(i32, i32, i32, bool)> {
    let (a, b) = (
        CString::new(vendor).unwrap(),
        CString::new(version).unwrap(),
    );
    let mut out = [0i32; 4];
    // SAFETY: NUL-terminated strings; `out` holds 4 ints.
    let r = unsafe { ffi::cpp_backendgl_blocklist(a.as_ptr(), b.as_ptr(), out.as_mut_ptr()) };
    (r == 0).then_some((out[0], out[1], out[2], out[3] != 0))
}
