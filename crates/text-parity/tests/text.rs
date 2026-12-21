//! Differential test of the text renderer: generated op programs are run
//! through the original `CTextRender` drawing through the original
//! `CGraphics_Threaded` (with a recording backend, see `cpp/shim.cpp`) and
//! through `renet_text::TextRender` drawing through `renet_graphics::Graphics`
//! (with the same recording backend in Rust). The serialized command buffers
//! (glyph atlas uploads included), the font file reads and every return value
//! and cursor must be byte-identical.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

use renet_graphics::backend::BackendCaps;
use renet_graphics::command::{Command, CommandBuffer, PrimitiveType, State};
use renet_graphics::{
    Backend, BackendInit, BufferAttribute, ColorRgba, GfxConfig, Graphics, ScreenRect, Storage,
    Vec2, VideoMode,
};
use renet_image::{ImageFormat, ImageInfo};
use renet_text::*;

// ---------------------------------------------------------------------------
// log writer and recording backend (as crates/graphics-parity/tests/frontend.rs)

#[derive(Default)]
struct Log(Vec<u8>);

impl Log {
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn blob(&mut self, b: &[u8]) {
        self.u64(b.len() as u64);
        self.0.extend_from_slice(b);
    }
    fn str(&mut self, s: &str) {
        self.blob(s.as_bytes());
    }
    fn state(&mut self, s: &State) {
        self.u32(s.blend_mode as u32);
        self.u32(s.wrap_mode as u32);
        self.i32(s.texture);
        self.f32(s.screen_tl.x);
        self.f32(s.screen_tl.y);
        self.f32(s.screen_br.x);
        self.f32(s.screen_br.y);
        self.u8(s.clip_enable as u8);
        self.i32(s.clip_x);
        self.i32(s.clip_y);
        self.i32(s.clip_w);
        self.i32(s.clip_h);
    }
    fn color(&mut self, c: renet_graphics::command::ColorF) {
        self.f32(c.r);
        self.f32(c.g);
        self.f32(c.b);
        self.f32(c.a);
    }
    fn rgba(&mut self, c: ColorRgba) {
        self.f32(c.r);
        self.f32(c.g);
        self.f32(c.b);
        self.f32(c.a);
    }
    fn attrs(&mut self, a: &[BufferAttribute]) {
        self.u64(a.len() as u64);
        for at in a {
            self.i32(at.data_type_count);
            self.u32(at.ty);
            self.u8(at.normalized as u8);
            self.u64(at.offset as u64);
            self.u32(at.func_type);
        }
    }
}

fn prim_verts(t: PrimitiveType, count: usize) -> usize {
    match t {
        PrimitiveType::Lines => count * 2,
        PrimitiveType::Quads => count * 4,
        PrimitiveType::Triangles => count * 3,
    }
}

// ---------------------------------------------------------------------------
// the Rust recording backend

#[derive(Clone, Copy)]
struct Fake {
    caps: BackendCaps,
    canvas: (i32, i32),
    cutout: (i32, i32),
}

struct Recorder {
    log: Arc<Mutex<Log>>,
    fake: Fake,
    viewport: Arc<Mutex<(i32, i32)>>,
}

impl Backend for Recorder {
    fn init(&mut self, init: &mut BackendInit) -> i32 {
        let mut l = self.log.lock().unwrap();
        l.u32(0xA100_0000);
        l.str(&init.name);
        l.i32(init.screen);
        l.i32(init.width);
        l.i32(init.height);
        l.i32(init.refresh_rate);
        l.i32(init.fsaa_samples);
        l.i32(init.flags);
        init.desktop_width = 1920;
        init.desktop_height = 1080;
        init.current_width = self.fake.canvas.0;
        init.current_height = self.fake.canvas.1;
        *self.viewport.lock().unwrap() = self.fake.canvas;
        0
    }
    fn shutdown(&mut self) -> i32 {
        0
    }
    fn texture_memory_usage(&self) -> u64 {
        0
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
    fn current_video_mode(&mut self, _: f32, _: i32, _: i32, _: i32) -> VideoMode {
        let (w, h) = *self.viewport.lock().unwrap();
        VideoMode {
            canvas_width: w,
            canvas_height: h,
            window_width: w,
            window_height: h,
            refresh_rate: 60,
        }
    }
    fn num_screens(&self) -> i32 {
        1
    }
    fn screen_name(&self, _: i32) -> String {
        "fake".into()
    }
    fn minimize(&mut self) {}
    fn set_window_params(&mut self, _: i32, _: bool) {}
    fn set_window_screen(&mut self, _: i32, _: bool, _: &mut (i32, i32)) -> bool {
        true
    }
    fn update_display_mode(&mut self, _: i32, _: &mut (i32, i32)) -> bool {
        true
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
        true
    }
    fn viewport_size(&mut self) -> (i32, i32) {
        *self.viewport.lock().unwrap()
    }
    fn display_cutout_insets(&mut self) -> (i32, i32) {
        self.fake.cutout
    }
    fn notify_window(&mut self) {}
    fn is_screen_keyboard_shown(&mut self) -> bool {
        false
    }
    fn window_destroy_ntf(&mut self, _: u32) {}
    fn window_create_ntf(&mut self, _: u32) {}
    fn run_buffer(&mut self, buffer: &mut CommandBuffer) {
        let mut l = self.log.lock().unwrap();
        let (cmd_used, data_used) = buffer.used();
        KICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        l.u32(0xB000_0000);
        l.u64(buffer.command_count() as u64);
        l.u64(buffer.render_call_count as u64);
        l.u64(cmd_used as u64);
        l.u64(data_used as u64);
        for cmd in buffer.commands.drain(..) {
            serialize(&mut l, cmd);
        }
    }
    fn is_idle(&self) -> bool {
        true
    }
    fn wait_for_idle(&mut self) {}
    fn caps(&self) -> BackendCaps {
        self.fake.caps
    }
    fn vendor_string(&self) -> String {
        "vendor".into()
    }
    fn version_string(&self) -> String {
        "version".into()
    }
    fn renderer_string(&self) -> String {
        "renderer".into()
    }
    fn fatal_error(&self) -> String {
        String::new()
    }
    fn take_warnings(&mut self) -> Option<Vec<String>> {
        None
    }
}

static COVERAGE: [std::sync::atomic::AtomicU64; 34] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 34];
static KICKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn serialize(l: &mut Log, cmd: Command) {
    use Command as C;
    let id = match &cmd {
        C::Signal(_) => 0,
        C::TextureCreate { .. } => 1,
        C::TextureDestroy { .. } => 2,
        C::TextTexturesCreate { .. } => 3,
        C::TextTexturesDestroy { .. } => 4,
        C::TextTextureUpdate { .. } => 5,
        C::Clear { .. } => 6,
        C::Render { .. } => 7,
        C::RenderTex3D { .. } => 8,
        C::CreateBufferObject { .. } => 9,
        C::RecreateBufferObject { .. } => 10,
        C::UpdateBufferObject { .. } => 11,
        C::CopyBufferObject { .. } => 12,
        C::DeleteBufferObject { .. } => 13,
        C::CreateBufferContainer { .. } => 14,
        C::DeleteBufferContainer { .. } => 15,
        C::UpdateBufferContainer { .. } => 16,
        C::IndicesRequiredNumNotify { .. } => 17,
        C::RenderTileLayer { .. } => 18,
        C::RenderBorderTile { .. } => 19,
        C::RenderQuadLayer { grouped: false, .. } => 20,
        C::RenderQuadLayer { grouped: true, .. } => 21,
        C::RenderText { .. } => 22,
        C::RenderQuadContainer { .. } => 23,
        C::RenderQuadContainerEx { .. } => 24,
        C::RenderQuadContainerAsSpriteMultiple { .. } => 25,
        C::Swap => 26,
        C::MultiSampling { .. } => 27,
        C::VSync { .. } => 28,
        C::TrySwapAndReadPixel { .. } => 29,
        C::TrySwapAndScreenshot { .. } => 30,
        C::UpdateViewport { .. } => 31,
        C::WindowCreateNtf { .. } => 32,
        C::WindowDestroyNtf { .. } => 33,
    };
    COVERAGE[id as usize].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    l.u32(id);
    match cmd {
        C::Signal(_) | C::Swap | C::TrySwapAndScreenshot { .. } => {}
        C::TextureCreate {
            slot,
            width,
            height,
            flags,
            data,
        } => {
            l.i32(slot);
            l.u64(width as u64);
            l.u64(height as u64);
            l.i32(flags);
            l.blob(&data[..width * height * 4]);
        }
        C::TextureDestroy { slot } => l.i32(slot),
        C::TextTexturesCreate {
            slot,
            slot_outline,
            width,
            height,
            text_data,
            text_outline_data,
        } => {
            l.i32(slot);
            l.i32(slot_outline);
            l.u64(width as u64);
            l.u64(height as u64);
            l.blob(&text_data[..width * height]);
            l.blob(&text_outline_data[..width * height]);
        }
        C::TextTexturesDestroy { slot, slot_outline } => {
            l.i32(slot);
            l.i32(slot_outline);
        }
        C::TextTextureUpdate {
            slot,
            x,
            y,
            width,
            height,
            data,
        } => {
            l.i32(slot);
            l.i32(x);
            l.i32(y);
            l.u64(width as u64);
            l.u64(height as u64);
            l.blob(&data[..width * height]);
        }
        C::Clear { color, force_clear } => {
            l.color(color);
            l.u8(force_clear as u8);
        }
        C::Render {
            state,
            prim_type,
            prim_count,
            vertices,
        } => {
            l.state(&state);
            l.u32(prim_type as u32);
            l.u64(prim_count as u64);
            l.blob(bytemuck::cast_slice(
                &vertices[..prim_verts(prim_type, prim_count)],
            ));
        }
        C::RenderTex3D {
            state,
            prim_type,
            prim_count,
            vertices,
        } => {
            l.state(&state);
            l.u32(prim_type as u32);
            l.u64(prim_count as u64);
            l.blob(bytemuck::cast_slice(
                &vertices[..prim_verts(prim_type, prim_count)],
            ));
        }
        C::CreateBufferObject {
            buffer_index,
            upload_data,
            data_size,
            flags,
        }
        | C::RecreateBufferObject {
            buffer_index,
            upload_data,
            data_size,
            flags,
        } => {
            l.i32(buffer_index);
            l.u64(data_size as u64);
            l.i32(flags);
            l.u8(upload_data.is_some() as u8);
            if let Some(d) = upload_data {
                l.blob(&d);
            }
        }
        C::UpdateBufferObject {
            buffer_index,
            offset,
            upload_data,
        } => {
            l.i32(buffer_index);
            l.u64(offset as u64);
            l.blob(&upload_data);
        }
        C::CopyBufferObject {
            write_buffer_index,
            read_buffer_index,
            read_offset,
            write_offset,
            copy_size,
        } => {
            l.i32(write_buffer_index);
            l.i32(read_buffer_index);
            l.u64(read_offset as u64);
            l.u64(write_offset as u64);
            l.u64(copy_size as u64);
        }
        C::DeleteBufferObject { buffer_index } => l.i32(buffer_index),
        C::CreateBufferContainer {
            buffer_container_index,
            stride,
            vert_buffer_binding_index,
            attributes,
        }
        | C::UpdateBufferContainer {
            buffer_container_index,
            stride,
            vert_buffer_binding_index,
            attributes,
        } => {
            l.i32(buffer_container_index);
            l.i32(stride);
            l.i32(vert_buffer_binding_index);
            l.attrs(&attributes);
        }
        C::DeleteBufferContainer {
            buffer_container_index,
            destroy_all_bo,
        } => {
            l.i32(buffer_container_index);
            l.u8(destroy_all_bo as u8);
        }
        C::IndicesRequiredNumNotify {
            required_indices_num,
        } => l.u32(required_indices_num),
        C::RenderTileLayer {
            state,
            color,
            indices_offsets,
            draw_count,
            indices_draw_num,
            buffer_container_index,
        } => {
            l.state(&state);
            l.color(color);
            l.i32(indices_draw_num);
            l.i32(buffer_container_index);
            for (o, c) in indices_offsets.iter().zip(&draw_count) {
                l.u64(*o as u64);
                l.u32(*c);
            }
        }
        C::RenderBorderTile {
            state,
            color,
            indices_offset,
            draw_num,
            buffer_container_index,
            offset,
            scale,
        } => {
            l.state(&state);
            l.color(color);
            l.u64(indices_offset as u64);
            l.u32(draw_num);
            l.i32(buffer_container_index);
            l.f32(offset.x);
            l.f32(offset.y);
            l.f32(scale.x);
            l.f32(scale.y);
        }
        C::RenderQuadLayer {
            state,
            buffer_container_index,
            quad_info,
            quad_num,
            quad_offset,
            ..
        } => {
            l.state(&state);
            l.i32(buffer_container_index);
            l.u64(quad_num as u64);
            l.i32(quad_offset);
            l.blob(bytemuck::cast_slice(&quad_info));
        }
        C::RenderText {
            state,
            buffer_container_index,
            texture_size,
            text_texture_index,
            text_outline_texture_index,
            draw_num,
            text_color,
            text_outline_color,
        } => {
            l.state(&state);
            l.i32(buffer_container_index);
            l.i32(texture_size);
            l.i32(text_texture_index);
            l.i32(text_outline_texture_index);
            l.i32(draw_num);
            l.color(text_color);
            l.color(text_outline_color);
        }
        C::RenderQuadContainer {
            state,
            buffer_container_index,
            draw_num,
            offset,
        } => {
            l.state(&state);
            l.i32(buffer_container_index);
            l.u32(draw_num);
            l.u64(offset as u64);
        }
        C::RenderQuadContainerEx {
            state,
            buffer_container_index,
            rotation,
            center,
            vertex_color,
            draw_num,
            offset,
        } => {
            l.state(&state);
            l.i32(buffer_container_index);
            l.f32(rotation);
            l.f32(center.x);
            l.f32(center.y);
            l.color(vertex_color);
            l.u32(draw_num);
            l.u64(offset as u64);
        }
        C::RenderQuadContainerAsSpriteMultiple {
            state,
            buffer_container_index,
            render_info,
            center,
            vertex_color,
            draw_num,
            draw_count,
            offset,
        } => {
            l.state(&state);
            l.i32(buffer_container_index);
            l.blob(bytemuck::cast_slice(&render_info));
            l.f32(center.x);
            l.f32(center.y);
            l.color(vertex_color);
            l.u32(draw_num);
            l.u32(draw_count);
            l.u64(offset as u64);
        }
        C::MultiSampling {
            requested_multi_sampling_count,
            reply,
        } => {
            l.u32(requested_multi_sampling_count);
            *reply.lock().unwrap() = (requested_multi_sampling_count.min(8), true);
        }
        C::VSync { vsync, ret_ok } => {
            l.i32(vsync);
            *ret_ok.lock().unwrap() = vsync == 1;
        }
        C::TrySwapAndReadPixel {
            position,
            color,
            swapped,
        } => {
            l.i32(position.x);
            l.i32(position.y);
            *color.lock().unwrap() = ColorRgba::new(
                position.x as f32 / 1000.0,
                position.y as f32 / 1000.0,
                0.5,
                1.0,
            );
            *swapped.lock().unwrap() = true;
        }
        C::UpdateViewport {
            x,
            y,
            width,
            height,
            drawable_width,
            drawable_height,
            by_resize,
        } => {
            l.i32(x);
            l.i32(y);
            l.i32(width);
            l.i32(height);
            l.i32(drawable_width);
            l.i32(drawable_height);
            l.u8(by_resize as u8);
        }
        C::WindowCreateNtf { window_id } | C::WindowDestroyNtf { window_id } => l.u32(window_id),
    }
}

// ---------------------------------------------------------------------------
// op programs

// ---------------------------------------------------------------------------
// font storage (as the shim's CFontStorage)

const FONT_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/ddnet-resources/data/fonts");
const MISSING: &[u8] = b"<missing>";

struct Shared(Arc<Vec<u8>>);

impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

fn font_file(path: &str) -> Option<Arc<Vec<u8>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
    if let Some(data) = cache.get(path) {
        return Some(data.clone());
    }
    let data = Arc::new(std::fs::read(path).ok()?);
    cache.insert(path.to_owned(), data.clone());
    Some(data)
}

struct FontStorage {
    log: Arc<Mutex<Log>>,
    index: Vec<u8>,
}

impl Storage for FontStorage {
    fn open_read(&self, filename: &str, storage_type: i32) -> Option<Box<dyn Read>> {
        {
            let mut l = self.log.lock().unwrap();
            l.u32(0xF100_0000);
            l.str(filename);
            l.i32(storage_type);
        }
        if filename == "fonts/index.json" {
            if self.index == MISSING {
                return None;
            }
            return Some(Box::new(Cursor::new(self.index.clone())));
        }
        let rest = filename.strip_prefix("fonts/")?;
        let data = font_file(&format!("{FONT_DIR}/{rest}"))?;
        Some(Box::new(Cursor::new(Shared(data))))
    }
    fn open_write(&self, _: &str, _: i32) -> (Option<Box<dyn Write + Send>>, String) {
        (None, String::new())
    }
}

// ---------------------------------------------------------------------------
// op programs

#[derive(Clone, Debug)]
struct Op {
    op: u32,
    i: Vec<i32>,
    f: Vec<f32>,
    b: Vec<u8>,
}

fn op(op: u32, i: Vec<i32>, f: Vec<f32>, b: &[u8]) -> Op {
    Op {
        op,
        i,
        f,
        b: b.to_vec(),
    }
}

fn encode(ops: &[Op]) -> Vec<u8> {
    let mut out = Vec::new();
    for op in ops {
        for v in [
            op.op,
            op.i.len() as u32,
            op.f.len() as u32,
            op.b.len() as u32,
        ] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in &op.i {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in &op.f {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&op.b);
    }
    out
}

fn col(f: &[f32]) -> ColorRgba {
    ColorRgba::new(f[0], f[1], f[2], f[3])
}

fn opt_len(l: i32) -> Option<usize> {
    if l < 0 { None } else { Some(l as usize) }
}

const CURSOR_INTS: usize = 13;
const CURSOR_FLOATS: usize = 14;

/// The shim's `ReadCursor`.
fn read_cursor(i: &[i32], f: &[f32]) -> (TextCursor, i32) {
    let mut c = TextCursor {
        flags: i[0],
        line_count: i[1],
        glyph_count: i[2],
        char_count: i[3],
        max_lines: i[4],
        calculate_selection_mode: match i[5] {
            0 => SelectionMode::None,
            1 => SelectionMode::Calculate,
            _ => SelectionMode::Set,
        },
        selection_start: i[6],
        selection_end: i[7],
        cursor_mode: match i[8] {
            0 => CursorMode::None,
            1 => CursorMode::Calculate,
            _ => CursorMode::Set,
        },
        force_cursor_rendering: i[9] != 0,
        cursor_character: i[10],
        start_x: f[0],
        start_y: f[1],
        line_width: f[2],
        x: f[3],
        y: f[4],
        font_size: f[5],
        line_spacing: f[6],
        selection_height_factor: f[7],
        press_mouse: Vec2::new(f[8], f[9]),
        release_mouse: Vec2::new(f[10], f[11]),
        max_character_height: f[12],
        longest_line_width: f[13],
        ..TextCursor::default()
    };
    for s in 0..i[12] as usize {
        c.color_splits.push(TextColorSplit::new(
            i[CURSOR_INTS + s * 2],
            i[CURSOR_INTS + s * 2 + 1],
            col(&f[CURSOR_FLOATS + s * 4..]),
        ));
    }
    (c, i[11])
}

fn log_cursor(l: &mut Log, c: &TextCursor) {
    l.u32(0xE100_0000);
    l.i32(c.flags);
    l.i32(c.line_count);
    l.i32(c.glyph_count);
    // after an ellipsis the original's char count is address dependent (UB)
    l.i32(if c.truncated && c.flags & TEXTFLAG_ELLIPSIS_AT_END != 0 {
        -12345
    } else {
        c.char_count
    });
    l.i32(c.max_lines);
    for v in [
        c.start_x,
        c.start_y,
        c.line_width,
        c.x,
        c.y,
        c.max_character_height,
        c.longest_line_width,
        c.font_size,
        c.aligned_font_size,
        c.line_spacing,
        c.aligned_line_spacing,
    ] {
        l.f32(v);
    }
    l.i32(c.selection_start);
    l.i32(c.selection_end);
    l.i32(c.cursor_character);
    l.f32(c.cursor_rendered_position.x);
    l.f32(c.cursor_rendered_position.y);
    l.u8(c.truncated as u8);
    l.u64(c.color_splits.len() as u64);
    for s in &c.color_splits {
        l.i32(s.char_index);
        l.i32(s.length);
        l.rgba(s.color);
    }
}

fn log_box(l: &mut Log, b: TextBoundingBox) {
    l.f32(b.x);
    l.f32(b.y);
    l.f32(b.w);
    l.f32(b.h);
}

fn image_format(v: i32) -> ImageFormat {
    match v {
        0 => ImageFormat::Rgb,
        1 => ImageFormat::Rgba,
        2 => ImageFormat::R,
        _ => ImageFormat::Ra,
    }
}

#[derive(Clone, Copy)]
struct Config {
    caps: BackendCaps,
    canvas: (i32, i32),
    screen: (i32, i32),
}

/// Runs a program through the Rust text renderer and graphics frontend.
fn run_rust(cfg: Config, clock: i64, ops: &[Op]) -> Vec<u8> {
    let log = Arc::new(Mutex::new(Log::default()));
    let viewport = Arc::new(Mutex::new((0, 0)));
    let config = GfxConfig {
        gfx_quad_as_triangle: 0,
        gfx_screen_width: cfg.screen.0,
        gfx_screen_height: cfg.screen.1,
        gfx_fullscreen: 0,
        gfx_borderless: 0,
        gfx_vsync: 0,
        gfx_fsaa_samples: 0,
        gfx_gl_major: 3,
        gfx_gl_minor: 3,
        gfx_gl_patch: 0,
        gfx_screen: 0,
        gfx_screen_refresh_rate: 0,
        gfx_display_all_video_modes: 0,
        debug: 0,
    };
    let fake = Fake {
        caps: cfg.caps,
        canvas: cfg.canvas,
        cutout: (0, 0),
    };
    let backend = Recorder {
        log: log.clone(),
        fake,
        viewport: viewport.clone(),
    };
    let mut g = Graphics::new(config, Box::new(backend), None::<Box<dyn Storage>>);
    let rec = |f: &mut dyn FnMut(&mut Log)| f(&mut log.lock().unwrap());
    rec(&mut |l| l.u32(0xC000_0000));
    let r = g.init();
    rec(&mut |l| {
        l.i32(r);
        l.i32(g.screen_width());
        l.i32(g.screen_height());
    });

    let now = Rc::new(Cell::new(clock));
    let clock_now = now.clone();
    let mut t =
        TextRender::with_clock(&mut g, Box::new(move || clock_now.get())).expect("FreeType");
    let mut slots: Vec<TextContainerIndex> =
        (0..8).map(|_| TextContainerIndex::default()).collect();

    for op in ops {
        let (i, f) = (&op.i[..], &op.f[..]);
        let text = std::str::from_utf8(&op.b).expect("programs hold UTF-8 text");
        rec(&mut |l| l.u32(0xE000_0000 | op.op));
        match op.op {
            1 => {
                let storage = FontStorage {
                    log: log.clone(),
                    index: op.b.clone(),
                };
                let ok = t.load_fonts(&storage);
                rec(&mut |l| l.u8(ok as u8));
            }
            2 => t.set_render_flags(i[0] as u32),
            3 => t.set_font_preset(if i[0] == 0 {
                FontPreset::DefaultFont
            } else {
                FontPreset::IconFont
            }),
            4 => t.set_font_language_variant(&mut g, text),
            5 => t.set_text_color(col(f)),
            6 => t.set_text_outline_color(col(f)),
            7 => t.set_text_selection_color(col(f)),
            8 => g.map_screen(ScreenRect::from_corners(
                Vec2::new(f[0], f[1]),
                Vec2::new(f[2], f[3]),
            )),
            9 => t.text(&mut g, f[0], f[1], f[2], text, f[3]),
            10 => {
                let s = t.text_size(&mut g, f[0], text, opt_len(i[0]), f[1], i[1]);
                rec(&mut |l| {
                    l.f32(s.width);
                    l.f32(s.height);
                    l.f32(s.aligned_font_size);
                    l.f32(s.max_character_height_in_line);
                    l.i32(s.line_count);
                });
            }
            11 => {
                let b = t.text_bounding_box(&mut g, f[0], text, opt_len(i[0]), f[1], f[2], i[1]);
                rec(&mut |l| log_box(l, b));
            }
            12 => {
                let (mut c, len) = read_cursor(i, f);
                t.text_ex(&mut g, &mut c, text, opt_len(len));
                rec(&mut |l| log_cursor(l, &c));
            }
            13..=17 => {
                let slot = &mut slots[i[0] as usize];
                let (mut c, len) = read_cursor(&i[1..], f);
                let len = opt_len(len);
                match op.op {
                    13 => {
                        if slot.valid() {
                            rec(&mut |l| l.u32(0xEEEE_EEEE));
                            continue;
                        }
                        let ok = t.create_text_container(&mut g, slot, &mut c, text, len);
                        rec(&mut |l| l.u8(ok as u8));
                    }
                    14 | 17 => {
                        if !slot.valid() {
                            rec(&mut |l| l.u32(0xEEEE_EEEE));
                            continue;
                        }
                        if op.op == 14 {
                            t.append_text_container(&mut g, slot, &mut c, text, len);
                        } else {
                            t.recreate_text_container_soft(&mut g, slot, &mut c, text, len);
                        }
                    }
                    15 => {
                        let ok = t.create_or_append_text_container(&mut g, slot, &mut c, text, len);
                        rec(&mut |l| l.u8(ok as u8));
                    }
                    _ => t.recreate_text_container(&mut g, slot, &mut c, text, len),
                }
                let valid = slot.valid();
                rec(&mut |l| {
                    l.u8(valid as u8);
                    log_cursor(l, &c);
                });
            }
            18 => t.delete_text_container(&mut g, &mut slots[i[0] as usize]),
            19..=22 => {
                let slot = &slots[i[0] as usize];
                if !slot.valid() {
                    rec(&mut |l| l.u32(0xEEEE_EEEE));
                    continue;
                }
                match op.op {
                    19 => t.upload_text_container(&mut g, slot),
                    20 => t.render_text_container(&mut g, slot, col(f), col(&f[4..])),
                    21 => {
                        t.render_text_container_at(&mut g, slot, col(f), col(&f[4..]), f[8], f[9])
                    }
                    _ => {}
                }
                let b = t.bounding_box_text_container(slot);
                rec(&mut |l| log_box(l, b));
            }
            23 => {
                let v = t.adjust_font_size(text, i[0] as usize, i[1], i[2]);
                rec(&mut |l| l.i32(v));
            }
            24 => {
                let v = t.glyph_offset_x(i[0], i[1] as u8);
                rec(&mut |l| l.f32(v));
            }
            25 => {
                let v = t.calculate_text_width(text, i[0] as usize, i[1], i[2]);
                rec(&mut |l| l.i32(v));
            }
            26 => {
                let mut img = ImageInfo::new(i[0] as usize, i[1] as usize, image_format(i[2]));
                t.upload_entity_layer_text(
                    &mut img,
                    i[3],
                    i[4],
                    text,
                    i[5] as usize,
                    f[0],
                    f[1],
                    i[6],
                );
                rec(&mut |l| l.blob(&img.data));
            }
            27 => now.set(((i[1] as u32 as u64) << 32 | i[0] as u32 as u64) as i64),
            28 => g.swap(),
            29 => rec(&mut |l| {
                l.rgba(t.text_color());
                l.rgba(t.text_outline_color());
                l.rgba(t.text_selection_color());
                l.u32(t.render_flags());
            }),
            other => panic!("unknown op {other}"),
        }
    }
    for slot in &mut slots {
        t.delete_text_container(&mut g, slot);
    }
    t.on_pre_window_resize();
    t.on_window_resize();
    t.shutdown(&mut g);
    drop(t);
    g.swap();
    rec(&mut |l| l.u32(0xD000_0000));
    g.shutdown();
    drop(g);
    Arc::try_unwrap(log).ok().unwrap().into_inner().unwrap().0
}

fn run_cpp(cfg: Config, clock: i64, ops: &[Op]) -> Vec<u8> {
    let c = cfg.caps;
    let caps = [
        c.use_triangles_as_quad as i32,
        c.tile_buffering as i32,
        c.quad_buffering as i32,
        c.text_buffering as i32,
        c.quad_container_buffering as i32,
        c.uses_2d_texture_arrays as i32,
        c.texture_arrays_support as i32,
        cfg.canvas.0,
        cfg.canvas.1,
    ];
    renet_text_parity::run_cpp(
        &caps,
        &[cfg.screen.0, cfg.screen.1],
        FONT_DIR,
        clock,
        &encode(ops),
    )
}

// ---------------------------------------------------------------------------
// corpus

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, p: u64) -> bool {
        self.below(100) < p
    }
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo + 1) as u64) as i32
    }
    fn float(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.below(1_000_001) as f32 / 1_000_000.0) * (hi - lo)
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len() as u64) as usize]
    }
}

const REAL_INDEX: &str = include_str!("../../../build/ddnet-resources/data/fonts/index.json");

/// Font indices for `LoadFonts`' error paths.
const BAD_INDICES: &[&str] = &[
    "<missing>",
    "",
    "{",
    "[1, 2]",
    "{\"font files\": \"DejaVuSans.ttf\"}",
    "{\"font files\": [\"DejaVuSans.ttf\", 5, \"nope.ttf\"], \"default\": \"Nope\", \"language variants\": [], \"fallbacks\": {}, \"icon\": 3}",
    "{\"font files\": [\"DejaVuSans.ttf\"], \"default\": \"DejaVu Sans Book\", \"language variants\": {\"x\": 1, \"german\": \"DejaVu Sans\"}, \"fallbacks\": [\"DejaVu Sans\", \"DejaVu Sans\", 2, \"Missing\"], \"icon\": \"Missing Icon\"}",
    "{\"font files\": [\"SourceHanSans.ttc\", \"Font_Awesome_6_Free-Solid-900.otf\"], \"default\": \"Source Han Sans K Regular\", \"language variants\": {\"japanese\": \"Source Han Sans\", \"japanese\": \"Source Han Sans TC\"}, \"fallbacks\": [], \"icon\": \"Font Awesome 6 Free\", \"default\": \"Ignored\"}",
    "{\"font files\": [], \"default\": \"DejaVu Sans\", \"language variants\": {}, \"fallbacks\": [], \"icon\": \"\"}",
    "{\"font files\": [\"index.json\", \"DejaVuSans.ttf\"], \"default\": \"\", \"language variants\": {}, \"fallbacks\": [\"Font Awesome 6 Free Solid\"], \"icon\": \"Font Awesome 6 Free\"}",
    "{\"font files\": [\"DejaVuSans.ttf\"], \"default\": \"DejaVu Sans\", \"language variants\": {}, \"fallbacks\": [], \"icon\": \"DejaVu Sans\"} trailing",
    "{\"font files\": [\"DejaVuSans.ttf\"], \"default\": \"bad \\ud800 surrogate\", \"language variants\": {}, \"fallbacks\": [], \"icon\": \"x\"}",
];

const LANGUAGE_FILES: &[&str] = &[
    "languages/japanese.txt",
    "languages/korean.txt",
    "languages/simplified_chinese.txt",
    "languages/traditional_chinese.txt",
    "languages/german.txt",
    "languages/x.txt",
    "",
];

const WORDS: &[&str] = &[
    "hello",
    "DDNet",
    "The quick brown fox jumps over the lazy dog",
    "nameless tee",
    "1234567890",
    "a",
    "",
    " ",
    "  spaced  out  ",
    "tab\tseparated",
    "WWWWWWWW",
    "iiiiiiii",
    "AVAWAYToTaTe",
    "Привет, мир!",
    "съешь же ещё этих мягких французских булок",
    "Ελληνικά",
    "日本語のテキストです",
    "中文字符测试",
    "繁體中文測試",
    "한국어 텍스트",
    "\u{f00c}\u{f023}\u{f2bd}\u{f0e0}",
    "\u{f007} player",
    "😀🎮",
    "e\u{301}a\u{308}o\u{302}\u{303}",
    "line1\nline2\n\nline4",
    "\n",
    "trailing\n",
    "Supercalifragilisticexpialidocious",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "…",
    "□ \u{25a1}",
    "\u{1}\u{7f}ctrl",
    "\u{fffd}\u{10ffff}",
    "mixed: abc Привет 日本 \u{f00c} 😀",
    "x\0hidden",
    "nbsp\u{a0}here",
    "verylongwordwithoutanyspacesthatmustbecutsomewhereinthemiddle",
    // character codes that are DejaVu glyph indices with kerning (the
    // original queries kerning with character codes)
    "$7$9$Y)D.X%<*7$W",
    "cost: $9 (Y) .R %m",
];

const SEPARATORS: &[&str] = &[" ", " ", "\n", "", "\t", "  "];

const FONT_SIZES: &[f32] = &[
    3.0, 5.5, 6.0, 8.0, 10.0, 12.3, 14.0, 17.9, 18.0, 20.0, 24.5, 32.0, 48.0, 49.0, 64.0, 100.0,
    128.0, 140.0,
];

fn random_text(r: &mut Rng) -> String {
    let n = r.range(1, 5);
    let mut s = String::new();
    for k in 0..n {
        if k > 0 {
            s.push_str(r.pick(SEPARATORS));
        }
        s.push_str(r.pick(WORDS));
    }
    s
}

fn random_color(r: &mut Rng) -> [f32; 4] {
    match r.below(10) {
        0 => [1.0, 1.0, 1.0, 0.0],
        1 => [
            r.float(0.0, 1.5),
            r.float(-0.2, 1.0),
            r.float(0.0, 2.0),
            r.float(0.0, 1.2),
        ],
        2 => [1.0, 1.0, 1.0, 1.0],
        _ => [
            r.float(0.0, 1.0),
            r.float(0.0, 1.0),
            r.float(0.0, 1.0),
            r.float(0.1, 1.0),
        ],
    }
}

fn random_length(r: &mut Rng, text: &str) -> i32 {
    if r.chance(70) {
        -1
    } else {
        r.range(0, text.len() as i32 + 3)
    }
}

fn random_render_flags(r: &mut Rng) -> i32 {
    match r.below(6) {
        0 => 0,
        1 | 2 => TEXT_RENDER_FLAG_KERNING as i32,
        _ => {
            let mut f = 0;
            for bit in 0..10 {
                if r.chance(20) {
                    f |= 1 << bit;
                }
            }
            f
        }
    }
}

/// A random cursor op (`ops` 12 to 17): ints and floats as the shim's
/// `ReadCursor` expects.
fn cursor_op(r: &mut Rng, code: u32, slot: Option<i32>, text: &str, screen: (f32, f32)) -> Op {
    let mut flags = 0;
    if r.chance(80) {
        flags |= TEXTFLAG_RENDER;
    }
    if r.chance(15) {
        flags |= TEXTFLAG_DISALLOW_NEWLINE;
    }
    if r.chance(15) {
        flags |= TEXTFLAG_STOP_AT_END;
    }
    if r.chance(20) {
        flags |= TEXTFLAG_ELLIPSIS_AT_END;
    }
    // Appending in selection or cursor mode resets the container's quad
    // container; rendering a cursor left from before then fails the graphics
    // frontend's quad range assertion (in the original too), so appends
    // (14, 15, 17) never use these modes.
    let append = matches!(code, 14 | 15 | 17);
    let sel_mode = if append || r.chance(70) {
        0
    } else {
        r.range(1, 2)
    };
    let cursor_mode = if append || r.chance(70) {
        0
    } else {
        r.range(1, 2)
    };
    let splits = if r.chance(70) { 0 } else { r.range(1, 4) };
    let mut i = vec![
        flags,
        if r.chance(85) { 1 } else { r.range(0, 3) },
        if r.chance(85) { 0 } else { r.range(0, 5) },
        if r.chance(85) { 0 } else { r.range(0, 10) },
        if r.chance(80) { 0 } else { r.range(1, 3) },
        sel_mode,
        r.range(-1, 20),
        r.range(-1, 20),
        cursor_mode,
        r.chance(50) as i32,
        r.range(-1, 20),
        random_length(r, text),
        splits,
    ];
    let start_x = r.float(-20.0, screen.0);
    let start_y = r.float(-20.0, screen.1);
    let line_width = match r.below(10) {
        0..=3 => -1.0,
        4 => 0.0,
        _ => r.float(3.0, 500.0),
    };
    let (x, y) = if r.chance(80) {
        (start_x, start_y)
    } else {
        (r.float(-20.0, screen.0), r.float(-20.0, screen.1))
    };
    let mut f = vec![
        start_x,
        start_y,
        line_width,
        x,
        y,
        if r.chance(80) {
            *r.pick(FONT_SIZES)
        } else {
            r.float(1.0, 150.0)
        },
        if r.chance(70) {
            0.0
        } else {
            r.float(-2.0, 10.0)
        },
        if r.chance(70) { 1.0 } else { r.float(0.3, 1.0) },
        start_x + r.float(-10.0, 300.0),
        start_y + r.float(-30.0, 80.0),
        start_x + r.float(-10.0, 300.0),
        start_y + r.float(-30.0, 80.0),
        0.0,
        0.0,
    ];
    for _ in 0..splits {
        i.push(r.range(0, 20));
        i.push(if r.chance(30) { -1 } else { r.range(0, 10) });
        f.extend(random_color(r));
    }
    if let Some(slot) = slot {
        i.insert(0, slot);
    }
    op(code, i, f, text.as_bytes())
}

fn map_screen_op(r: &mut Rng, cfg: &Config) -> Op {
    let (w, h) = (cfg.screen.0 as f32, cfg.screen.1 as f32);
    let rect = match r.below(5) {
        0 => [0.0, 0.0, w, h],
        1 => [0.0, 0.0, 800.0, 600.0],
        2 => [0.0, 0.0, w / 1.7, h / 1.7],
        3 => [
            -r.float(0.0, 300.0),
            -r.float(0.0, 300.0),
            r.float(100.0, 2000.0),
            r.float(100.0, 1500.0),
        ],
        _ => [
            r.float(-50.0, 50.0),
            r.float(-50.0, 50.0),
            1000.0 + r.float(0.0, 0.9),
            700.0 + r.float(0.0, 0.9),
        ],
    };
    op(8, vec![], rect.to_vec(), b"")
}

/// A program: fonts first, then random ops.
fn generate(seed: u64, cfg: &Config, len: usize, clock: i64) -> Vec<Op> {
    let mut r = Rng::new(seed);
    let mut clock = clock;
    let mut ops = Vec::new();
    let index = if r.chance(92) {
        REAL_INDEX
    } else {
        *r.pick(BAD_INDICES)
    };
    ops.push(op(1, vec![], vec![], index.as_bytes()));
    if r.chance(10) {
        // loading twice adds the faces again
        ops.push(op(1, vec![], vec![], REAL_INDEX.as_bytes()));
    }
    ops.push(map_screen_op(&mut r, cfg));
    let screen = (cfg.screen.0 as f32, cfg.screen.1 as f32);
    let colors = |r: &mut Rng| {
        let mut f = random_color(r).to_vec();
        f.extend(random_color(r));
        f
    };
    for _ in 0..len {
        let text = random_text(&mut r);
        let slot = r.range(0, 7);
        let o = match r.below(100) {
            0..=3 => op(2, vec![random_render_flags(&mut r)], vec![], b""),
            4 => op(3, vec![r.range(0, 1)], vec![], b""),
            5 => op(4, vec![], vec![], r.pick(LANGUAGE_FILES).as_bytes()),
            6..=7 => op(5, vec![], random_color(&mut r).to_vec(), b""),
            8 => op(6, vec![], random_color(&mut r).to_vec(), b""),
            9 => op(7, vec![], random_color(&mut r).to_vec(), b""),
            10..=11 => map_screen_op(&mut r, cfg),
            12..=16 => {
                let lw = if r.chance(50) {
                    -1.0
                } else {
                    r.float(5.0, 400.0)
                };
                op(
                    9,
                    vec![],
                    vec![
                        r.float(0.0, screen.0),
                        r.float(0.0, screen.1),
                        *r.pick(FONT_SIZES),
                        lw,
                    ],
                    text.as_bytes(),
                )
            }
            17..=24 => {
                let lw = if r.chance(50) {
                    -1.0
                } else {
                    r.float(5.0, 400.0)
                };
                let flags = r.range(0, 15);
                let len = random_length(&mut r, &text);
                op(
                    10,
                    vec![len, flags],
                    vec![*r.pick(FONT_SIZES), lw],
                    text.as_bytes(),
                )
            }
            25..=28 => {
                let lw = if r.chance(50) {
                    -1.0
                } else {
                    r.float(5.0, 400.0)
                };
                let flags = r.range(0, 15);
                let len = random_length(&mut r, &text);
                op(
                    11,
                    vec![len, flags],
                    vec![*r.pick(FONT_SIZES), lw, r.float(0.0, 8.0)],
                    text.as_bytes(),
                )
            }
            29..=43 => cursor_op(&mut r, 12, None, &text, screen),
            44..=53 => cursor_op(&mut r, 13, Some(slot), &text, screen),
            54..=59 => cursor_op(&mut r, 14, Some(slot), &text, screen),
            60..=62 => cursor_op(&mut r, 15, Some(slot), &text, screen),
            63..=64 => cursor_op(&mut r, 16, Some(slot), &text, screen),
            65..=66 => cursor_op(&mut r, 17, Some(slot), &text, screen),
            67..=69 => op(18, vec![slot], vec![], b""),
            70 => op(19, vec![slot], vec![], b""),
            71..=77 => op(20, vec![slot], colors(&mut r), b""),
            78..=82 => {
                let mut f = colors(&mut r);
                f.extend([r.float(-100.0, 300.0), r.float(-100.0, 300.0)]);
                op(21, vec![slot], f, b"")
            }
            83 => op(22, vec![slot], vec![], b""),
            84 => op(
                23,
                vec![text.len() as i32, r.range(-5, 60), r.range(0, 400)],
                vec![],
                text.as_bytes(),
            ),
            85 => op(24, vec![r.range(1, 120), r.range(32, 126)], vec![], b""),
            86 => op(
                25,
                vec![text.len() as i32, r.range(0, 40), r.range(0, 120)],
                vec![],
                text.as_bytes(),
            ),
            87 => {
                let digits = format!("{}", r.below(256));
                // the sub-rectangle stays inside the image (the original
                // writes out of bounds otherwise)
                let (w, h) = (r.range(16, 96), r.range(16, 96));
                let (x, y) = (r.range(0, w / 2), r.range(0, h / 2));
                op(
                    26,
                    vec![
                        w,
                        h,
                        r.range(0, 3),
                        r.range(1, w - x),
                        r.range(1, h - y),
                        digits.len() as i32,
                        r.range(-1, 64),
                    ],
                    vec![x as f32, y as f32],
                    digits.as_bytes(),
                )
            }
            88..=91 => {
                // mostly small steps, to hit both sides of the 500 ms blink
                // and 1 s reset thresholds
                clock = if r.chance(80) {
                    clock + r.range(0, 1500) as i64 * 1_000_000 + r.range(-2, 2) as i64
                } else {
                    r.below(4_000_000_000) as i64 + 1_000_000_000
                };
                op(27, vec![clock as i32, (clock >> 32) as i32], vec![], b"")
            }
            92..=94 => op(28, vec![], vec![], b""),
            _ => op(29, vec![], vec![], b""),
        };
        ops.push(o);
    }
    ops
}

/// Many distinct large glyphs: the atlas grows (1024 -> 2048 -> 4096).
fn atlas_growth_program(seed: u64) -> Vec<Op> {
    let mut r = Rng::new(seed);
    let mut ops = vec![
        op(1, vec![], vec![], REAL_INDEX.as_bytes()),
        op(8, vec![], vec![0.0, 0.0, 1280.0, 720.0], b""),
    ];
    let mut chr = 0x4E00 + r.below(2000) as u32;
    for k in 0..30 {
        let mut s = String::new();
        for _ in 0..20 {
            s.push(char::from_u32(chr).unwrap());
            chr += 1 + r.below(3) as u32;
        }
        if k % 7 == 3 {
            s.push_str(" \u{f00c}\u{f023} Привет");
        }
        let size = if k % 5 == 0 { 64.0 } else { 120.0 };
        ops.push(op(
            9,
            vec![],
            vec![10.0, 10.0 + k as f32, size, -1.0],
            s.as_bytes(),
        ));
        if k % 10 == 9 {
            ops.push(op(28, vec![], vec![], b""));
        }
    }
    ops.push(op(4, vec![], vec![], b"languages/japanese.txt"));
    ops.push(op(
        9,
        vec![],
        vec![0.0, 0.0, 30.0, -1.0],
        "日本語".as_bytes(),
    ));
    ops
}

fn configs() -> Vec<Config> {
    let full = BackendCaps {
        use_triangles_as_quad: false,
        tile_buffering: true,
        quad_buffering: true,
        text_buffering: true,
        quad_container_buffering: true,
        uses_2d_texture_arrays: true,
        texture_arrays_support: true,
    };
    let none = BackendCaps::default();
    let mixed = BackendCaps {
        quad_container_buffering: true,
        ..none
    };
    let text_only = BackendCaps {
        text_buffering: true,
        ..none
    };
    vec![
        Config {
            caps: full,
            canvas: (1280, 720),
            screen: (1280, 720),
        },
        Config {
            caps: none,
            canvas: (800, 600),
            screen: (800, 600),
        },
        Config {
            caps: mixed,
            canvas: (1920, 1080),
            screen: (1920, 1080),
        },
        Config {
            caps: text_only,
            canvas: (1366, 768),
            screen: (1366, 768),
        },
    ]
}

fn first_diff(a: &[u8], b: &[u8]) -> usize {
    a.iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()))
}

/// Runs both and panics with context at the first difference.
fn compare(name: &str, cfg: Config, clock: i64, ops: &[Op]) -> usize {
    let rust = run_rust(cfg, clock, ops);
    let cpp = run_cpp(cfg, clock, ops);
    if rust != cpp {
        let d = first_diff(&rust, &cpp);
        // the op whose marker precedes the difference
        let marker = (0..d.saturating_sub(3)).rev().find(|&k| {
            let v = u32::from_le_bytes([rust[k], rust[k + 1], rust[k + 2], rust[k + 3]]);
            v & 0xFFFF_FF00 == 0xE000_0000
        });
        panic!(
            "{name}: logs differ at byte {d} (rust {} bytes, cpp {} bytes), last op marker at {marker:?}\nrust: {:02x?}\ncpp:  {:02x?}",
            rust.len(),
            cpp.len(),
            &rust[d.saturating_sub(16)..(d + 48).min(rust.len())],
            &cpp[d.saturating_sub(16)..(d + 48).min(cpp.len())]
        );
    }
    rust.len()
}

fn check_random(seed_base: u64, programs: u64, len: usize) {
    let mut compared = 0;
    let mut ops_total = 0;
    let mut bytes = 0;
    for (ci, cfg) in configs().into_iter().enumerate() {
        for p in 0..programs {
            let seed = seed_base + ci as u64 * 10_000 + p;
            let clock = 5_000_000_000 + seed as i64 * 7919;
            let ops = generate(seed, &cfg, len, clock);
            bytes += compare(&format!("config {ci} seed {seed}"), cfg, clock, &ops);
            compared += 1;
            ops_total += ops.len();
        }
    }
    eprintln!(
        "text parity: {compared}/{compared} programs identical ({ops_total} ops, {bytes} log bytes each side)"
    );
    let cov: Vec<u64> = COVERAGE
        .iter()
        .map(|c| c.load(std::sync::atomic::Ordering::Relaxed))
        .collect();
    eprintln!(
        "commands seen per id (cumulative): {cov:?}, buffer kicks: {}",
        KICKS.load(std::sync::atomic::Ordering::Relaxed)
    );
}

#[test]
fn text_matches_cpp_random() {
    check_random(1, 40, 60);
}

#[test]
fn text_matches_cpp_long_programs() {
    check_random(900_000, 4, 400);
}

#[test]
fn text_matches_cpp_atlas_growth() {
    let mut n = 0;
    for (ci, cfg) in configs().into_iter().enumerate().take(2) {
        let bytes = compare(
            &format!("atlas growth config {ci}"),
            cfg,
            1,
            &atlas_growth_program(ci as u64),
        );
        n += 1;
        eprintln!("atlas growth config {ci}: identical ({bytes} log bytes)");
    }
    eprintln!("atlas growth: {n}/{n} programs identical");
}

#[test]
fn text_matches_cpp_font_index_errors() {
    let cfg = configs()[0];
    let mut n = 0;
    for (k, index) in BAD_INDICES.iter().enumerate() {
        let mut r = Rng::new(77 + k as u64);
        let mut ops = vec![op(1, vec![], vec![], index.as_bytes())];
        for _ in 0..6 {
            let text = random_text(&mut r);
            ops.push(cursor_op(&mut r, 12, None, &text, (800.0, 600.0)));
            ops.push(op(24, vec![12, r.range(32, 126)], vec![], b""));
            ops.push(op(
                25,
                vec![text.len() as i32, 0, 30],
                vec![],
                text.as_bytes(),
            ));
            ops.push(op(
                23,
                vec![text.len() as i32, 40, 200],
                vec![],
                text.as_bytes(),
            ));
        }
        ops.push(op(4, vec![], vec![], b"languages/german.txt"));
        ops.push(op(3, vec![1], vec![], b""));
        ops.push(op(
            9,
            vec![],
            vec![5.0, 5.0, 20.0, -1.0],
            "\u{f00c} icon □".as_bytes(),
        ));
        compare(&format!("font index {k}"), cfg, 1, &ops);
        n += 1;
    }
    eprintln!("font index error paths: {n}/{n} programs identical");
}
