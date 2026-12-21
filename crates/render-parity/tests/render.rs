//! Differential test of the map renderer: maps (the upstream ones and
//! generated edge cases) are loaded and rendered through the original
//! `CMapRenderer` (with `CTextRender` and `CGraphics_Threaded` with a
//! recording backend, see `cpp/shim.cpp`) and through `renet_render` (with
//! `renet_text` and `renet_graphics` with the same recording backend in Rust).
//! The serialized command buffers (buffer objects, tile layer and quad layer
//! draws, immediate quads, text), the map image texture requests, the load
//! callbacks and every evaluated envelope value must be byte-identical.

use std::path::{Path, PathBuf};

use renet_graphics::TextureHandle;
use renet_map::datafile::{CompressionLevel, DataFileWriter};
use renet_map::layers::Layers;
use renet_map::map::Map;
use renet_map::mapitems::*;
use renet_map::mapitems_ex::MAPITEMTYPE_ENVPOINTS_BEZIER;
use renet_protocol::data::DATA;
use renet_render::render_tools::{SkinMetricVariable, SkinTextures};
use renet_render::*;
use renet_text::TextRender;
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::sync::{Arc, Mutex, OnceLock};

use renet_graphics::backend::BackendCaps;
use renet_graphics::command::{Command, CommandBuffer, PrimitiveType, State};
use renet_graphics::{
    Backend, BackendInit, BufferAttribute, ColorRgba, GfxConfig, Graphics, ScreenRect, Storage,
    Vec2, VideoMode,
};
use renet_image::{ImageFormat, ImageInfo};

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
// op programs (see cpp/shim.cpp)

#[derive(Clone, Debug)]
struct Op {
    op: u32,
    i: Vec<i32>,
    f: Vec<f32>,
}

fn op(op: u32, i: Vec<i32>, f: Vec<f32>) -> Op {
    Op { op, i, f }
}

fn encode(ops: &[Op]) -> Vec<u8> {
    let mut v = Vec::new();
    for o in ops {
        v.extend_from_slice(&o.op.to_le_bytes());
        v.extend_from_slice(&(o.i.len() as u32).to_le_bytes());
        v.extend_from_slice(&(o.f.len() as u32).to_le_bytes());
        v.extend_from_slice(&0u32.to_le_bytes());
        for x in &o.i {
            v.extend_from_slice(&x.to_le_bytes());
        }
        for x in &o.f {
            v.extend_from_slice(&x.to_le_bytes());
        }
    }
    v
}

fn split64(v: i64) -> [i32; 2] {
    [v as u64 as u32 as i32, ((v as u64) >> 32) as u32 as i32]
}

fn join64(i: &[i32]) -> i64 {
    ((i[1] as u32 as u64) << 32 | i[0] as u32 as u64) as i64
}

fn col(f: &[f32]) -> ColorRgba {
    ColorRgba::new(f[0], f[1], f[2], f[3])
}

const TEX_MAP: usize = 0;
const TEX_ENTITIES: usize = 1;
const TEX_ENTITIES_SWITCH: usize = 2;
const TEX_SPEEDUP_ARROW: usize = 3;
const TEX_TUNE_COLORS: usize = 4;
const TEX_OVERLAY_BOTTOM: usize = 5;
const TEX_OVERLAY_TOP: usize = 6;
const TEX_OVERLAY_CENTER: usize = 7;
const TEX_DATA_SPEEDUP_ARROW: usize = 8;
const NUM_TEX_KINDS: usize = 9;

/// The shim's `CFakeMapImages`.
struct FakeImages {
    log: Arc<Mutex<Log>>,
    map: Vec<TextureHandle>,
    kinds: [TextureHandle; NUM_TEX_KINDS],
}

impl FakeImages {
    fn mark(&self, v: u32) {
        self.log.lock().unwrap().u32(v);
    }
}

impl MapImages for FakeImages {
    fn get(&self, index: i32) -> TextureHandle {
        self.map[index as usize]
    }
    fn num(&self) -> i32 {
        self.map.len() as i32
    }
    fn get_entities(&mut self, _: &mut Graphics, ty: MapImageEntityLayerType) -> TextureHandle {
        self.mark(0xE700_0000 | ty as u32);
        self.kinds[if ty == MapImageEntityLayerType::Switch {
            TEX_ENTITIES_SWITCH
        } else {
            TEX_ENTITIES
        }]
    }
    fn get_speedup_arrow(&mut self, _: &mut Graphics) -> TextureHandle {
        self.mark(0xE700_0010);
        self.kinds[TEX_SPEEDUP_ARROW]
    }
    fn get_tune_colors(&mut self, _: &mut Graphics) -> TextureHandle {
        self.mark(0xE700_0011);
        self.kinds[TEX_TUNE_COLORS]
    }
    fn get_overlay_bottom(&mut self, _: &mut Graphics) -> TextureHandle {
        self.mark(0xE700_0012);
        self.kinds[TEX_OVERLAY_BOTTOM]
    }
    fn get_overlay_top(&mut self, _: &mut Graphics) -> TextureHandle {
        self.mark(0xE700_0013);
        self.kinds[TEX_OVERLAY_TOP]
    }
    fn get_overlay_center(&mut self, _: &mut Graphics) -> TextureHandle {
        self.mark(0xE700_0014);
        self.kinds[TEX_OVERLAY_CENTER]
    }
}

fn render_type(v: i32) -> RenderType {
    match v {
        0 => RenderType::Background,
        1 => RenderType::BackgroundForce,
        2 => RenderType::Foreground,
        _ => RenderType::FullDesign,
    }
}

#[derive(Clone, Copy, Debug)]
struct Config {
    caps: BackendCaps,
    canvas: (i32, i32),
    screen: (i32, i32),
    num_images: i32,
    tex_mask: i32,
    init_skip: bool,
}

/// Runs a program through the Rust map renderer.
fn run_rust(cfg: Config, map_path: &str, ops: &[Op]) -> Vec<u8> {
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

    let mut t = TextRender::with_clock(&mut g, Box::new(|| 0)).expect("FreeType");
    {
        let storage = FontStorage {
            log: log.clone(),
            index: REAL_INDEX.as_bytes().to_vec(),
        };
        let ok = t.load_fonts(&storage);
        rec(&mut |l| l.u8(ok as u8));
    }

    let mut counter = 0u8;
    let mut load_tex = |g: &mut Graphics| {
        let mut img = ImageInfo::new(1, 1, ImageFormat::Rgba);
        img.data.copy_from_slice(&[counter, 0, 0, 255]);
        counter = counter.wrapping_add(1);
        g.load_texture_raw_move(img, 0, None)
    };
    let mut images = FakeImages {
        log: log.clone(),
        map: Vec::new(),
        kinds: [TextureHandle::default(); NUM_TEX_KINDS],
    };
    for _ in 0..cfg.num_images {
        let h = if cfg.tex_mask & (1 << TEX_MAP) != 0 {
            load_tex(&mut g)
        } else {
            TextureHandle::default()
        };
        images.map.push(h);
    }
    for k in TEX_ENTITIES..NUM_TEX_KINDS {
        images.kinds[k] = if cfg.tex_mask & (1 << k) != 0 {
            load_tex(&mut g)
        } else {
            TextureHandle::default()
        };
    }
    let mut render_config = RenderConfig {
        speedup_arrow_texture: images.kinds[TEX_DATA_SPEEDUP_ARROW],
        ..Default::default()
    };

    let map = Map::load(map_path);
    rec(&mut |l| {
        l.u32(0xE100_0000);
        l.u8(map.is_ok() as u8);
    });
    if let Ok(mut map) = map {
        let layers = Layers::new(&mut map, false, cfg.init_skip);
        let mut env = EnvelopeState::new(&map);
        let mut renderer = MapRenderer::new();
        let mut points = MapEnvelopePointAccess::new(&map);
        let mut mapper = TuneColorMapper::new();
        let mut tools: Option<RenderTools> = None;
        let mut tee_tex: Vec<TextureHandle> = Vec::new();

        for o in ops {
            let (i, f) = (&o.i[..], &o.f[..]);
            rec(&mut |l| l.u32(0xE000_0000 | o.op));
            match o.op {
                1 => {
                    let mut cb =
                        |group_id: i32, num_groups: i32, layer_id: i32, num_layers: i32| {
                            let mut l = log.lock().unwrap();
                            l.u32(0xE200_0000);
                            l.i32(group_id);
                            l.i32(num_groups);
                            l.i32(layer_id);
                            l.i32(num_layers);
                        };
                    let callback: Option<&mut dyn FnMut(i32, i32, i32, i32)> =
                        if i[2] != 0 { Some(&mut cb) } else { None };
                    renderer.load(
                        &mut g,
                        render_type(i[0]),
                        &mut map,
                        &layers,
                        &mut images,
                        callback,
                        i[1] != 0,
                    );
                }
                2 => {
                    let params = RenderLayerParams {
                        render_type: render_type(i[0]),
                        entity_overlay_val: i[1],
                        render_text: i[2] != 0,
                        render_invalid_tiles: i[3] != 0,
                        render_tile_border: i[4] != 0,
                        debug_render_group_clips: i[5] != 0,
                        debug_render_quad_clips: i[6] != 0,
                        debug_render_cluster_clips: i[7] != 0,
                        debug_render_tile_clips: i[8] != 0,
                        center: Vec2::new(f[0], f[1]),
                        zoom: f[2],
                    };
                    render_config.cl_text_entities_size = i[9];
                    render_config.gfx_text_overlay = i[10];
                    render_config.gfx_noclip = i[11];
                    render_config.cl_background_show_tiles_layers = i[12];
                    render_config.gfx_high_detail = i[13];
                    render_config.cl_show_quads = i[14];
                    render_config.time_get = join64(&i[15..]);
                    env.cached_time = join64(&i[17..]);
                    let mut rm = RenderMap {
                        graphics: &mut g,
                        text: &mut t,
                        config: &render_config,
                    };
                    renderer.render(&mut rm, &mut images, &env, &params);
                }
                3 => g.map_screen(ScreenRect::from_corners(
                    Vec2::new(f[0], f[1]),
                    Vec2::new(f[2], f[3]),
                )),
                4 => g.swap(),
                5 => renderer.clear(&mut g),
                6 => {
                    env.cached_time = join64(&i[3..]);
                    let mut result = col(f);
                    env.envelope_eval(i[1], i[0], &mut result, i[2] as usize);
                    rec(&mut |l| l.rgba(result));
                }
                7 => {
                    let extrema = EnvelopeExtrema::new(&map);
                    rec(&mut |l| {
                        for e in -2..i[0] {
                            let x = extrema.get(e);
                            l.u8(x.available as u8);
                            l.u8(x.rotating as u8);
                            l.i32(x.minima[0]);
                            l.i32(x.minima[1]);
                            l.i32(x.maxima[0]);
                            l.i32(x.maxima[1]);
                        }
                    });
                }
                8 => {
                    let mut rm = RenderMap {
                        graphics: &mut g,
                        text: &mut t,
                        config: &render_config,
                    };
                    rm.render_tile(i[0], i[1], i[2] as u8, f[0], col(&f[1..]));
                }
                9 => {
                    let mut rm = RenderMap {
                        graphics: &mut g,
                        text: &mut t,
                        config: &render_config,
                    };
                    rm.render_tile_rectangle(
                        i[0],
                        i[1],
                        i[2],
                        i[3],
                        i[4] as u8,
                        i[5] as u8,
                        f[0],
                        col(&f[1..]),
                    );
                }
                10 => {
                    points.set_points_range(i[0], i[1]);
                    rec(&mut |l| {
                        l.i32(points.start_point());
                        l.i32(points.num_points());
                        l.i32(points.num_points_max());
                    });
                    if points.num_points() > 0 && points.point(0).is_none() {
                        rec(&mut |l| l.u32(0xEEEE_EEEE));
                        continue;
                    }
                    let mut result = col(f);
                    render_eval_envelope(&points, join64(&i[3..]), &mut result, i[2] as usize);
                    rec(&mut |l| l.rgba(result));
                }
                11 => {
                    if i[0] == 0 {
                        mapper.reset();
                    } else {
                        let index = mapper.tune_number_to_color_index(i[1] as u8);
                        let a = mapper.tune_color_index_to_color(index);
                        let b = mapper.tune_color_index_to_color(i[2] as u8);
                        rec(&mut |l| {
                            l.u8(index);
                            l.rgba(a);
                            l.rgba(b);
                        });
                    }
                }
                12 => {
                    let mut rm = RenderMap {
                        graphics: &mut g,
                        text: &mut t,
                        config: &render_config,
                    };
                    rm.render_debug_clip(f[0], f[1], f[2], f[3], col(&f[4..]), f[8], "dbg");
                }
                20 => {
                    tools = Some(RenderTools::init(&mut g));
                    for _ in 0..16 {
                        tee_tex.push(load_tex(&mut g));
                    }
                }
                21 => {
                    let tex = |i: i32| {
                        if i < 0 {
                            TextureHandle::default()
                        } else {
                            tee_tex[i as usize]
                        }
                    };
                    let anim = match i[1] {
                        0 => AnimState::idle(),
                        k => {
                            let mut a = AnimState::default();
                            a.set(&DATA.animations[i[2] as usize], f[0]);
                            if k == 2 {
                                a.add(&DATA.animations[i[3] as usize], f[1], f[2]);
                            }
                            a
                        }
                    };
                    let mut info = TeeRenderInfo::new();
                    info.apply_colors(i[5] != 0, i[6], i[7]);
                    info.got_air_jump = i[8] != 0;
                    info.feet_flipped = i[9] != 0;
                    render_config.cl_dummy = i[10];
                    render_config.cl_fat_skins = i[11];
                    render_config.cl_airjumpindicator = i[12];
                    let skin = |p: &[i32]| SkinTextures {
                        body: tex(p[0]),
                        body_outline: tex(p[1]),
                        feet: tex(p[2]),
                        feet_outline: tex(p[3]),
                        hands: tex(p[4]),
                        hands_outline: tex(p[5]),
                        eyes: std::array::from_fn(|e| tex(p[6 + e])),
                    };
                    info.original_render_skin = skin(&i[13..]);
                    info.colorable_render_skin = skin(&i[25..]);
                    let metric = |p: &[i32]| SkinMetricVariable {
                        width: p[0],
                        height: p[1],
                        offset_x: p[2],
                        offset_y: p[3],
                        max_width: p[4],
                        max_height: p[5],
                    };
                    info.skin_metrics.body = metric(&i[37..]);
                    info.skin_metrics.feet = metric(&i[43..]);
                    for d in 0..2 {
                        let p = &i[49 + d * 21..];
                        let c = &f[9 + d * 28..];
                        let s = &mut info.sixup[d];
                        for k in 0..6 {
                            s.original_textures[k] = tex(p[k]);
                            s.colorable_textures[k] = tex(p[6 + k]);
                            s.use_custom_colors[k] = p[12 + k] != 0;
                            s.colors[k] = col(&c[k * 4..]);
                        }
                        s.hat_texture = tex(p[18]);
                        s.bot_texture = tex(p[19]);
                        s.hat_sprite_index = p[20];
                        s.bot_color = col(&c[24..]);
                    }
                    info.size = f[3];
                    let dir = Vec2::new(f[4], f[5]);
                    let pos = Vec2::new(f[6], f[7]);
                    let tools = tools.as_ref().expect("tools initialized");
                    match i[0] {
                        0 => tools.render_tee(
                            &mut g,
                            &render_config,
                            &anim,
                            &info,
                            i[4],
                            dir,
                            pos,
                            f[8],
                        ),
                        1 => tools.render_idle_tee_at_center(
                            &mut g,
                            &render_config,
                            &info,
                            pos,
                            i[4],
                            dir,
                            f[8],
                        ),
                        _ => {
                            let (bo, bw, bh) =
                                RenderTools::render_tee_body_size(&render_config, &anim, &info);
                            let (fo, fw, fh) = RenderTools::render_tee_feet_size(&anim, &info);
                            let off = RenderTools::render_tee_offset_to_rendered_tee(
                                &render_config,
                                &anim,
                                &info,
                            );
                            rec(&mut |l| {
                                for v in [bo.x, bo.y, bw, bh, fo.x, fo.y, fw, fh, off.x, off.y] {
                                    l.f32(v);
                                }
                                l.u8(info.valid() as u8);
                                l.rgba(info.color_body);
                                l.rgba(info.color_feet);
                            });
                        }
                    }
                }
                22 => {
                    let tools = tools.as_ref().expect("tools initialized");
                    tools.render_cursor(
                        &mut g,
                        tee_tex[i[0] as usize],
                        Vec2::new(f[0], f[1]),
                        f[2],
                    );
                }
                23 => {
                    let tools = tools.as_ref().expect("tools initialized");
                    let color = (i[3] != 0).then(|| col(&f[4..]));
                    tools.render_icon(
                        &mut g,
                        tee_tex[i[2] as usize],
                        i[1],
                        [f[0], f[1], f[2], f[3]],
                        color,
                    );
                }
                24 => {
                    let c = RenderTools::ping_text_color(i[0]);
                    rec(&mut |l| l.rgba(c));
                }
                25 => {
                    let mut a = AnimState::default();
                    a.set(&DATA.animations[i[0] as usize], f[0]);
                    if i[1] >= 0 {
                        a.add(&DATA.animations[i[1] as usize], f[1], f[2]);
                    }
                    rec(&mut |l| {
                        for k in [a.body, a.back_foot, a.front_foot, a.attach] {
                            l.f32(k.time);
                            l.f32(k.x);
                            l.f32(k.y);
                            l.f32(k.angle);
                        }
                    });
                }
                other => panic!("unknown op {other}"),
            }
        }
        renderer.clear(&mut g);
    }
    t.shutdown(&mut g);
    drop(t);
    g.swap();
    rec(&mut |l| l.u32(0xD000_0000));
    g.shutdown();
    drop(g);
    drop(images);
    Arc::try_unwrap(log).ok().unwrap().into_inner().unwrap().0
}

fn run_cpp(cfg: Config, map_path: &str, ops: &[Op]) -> Vec<u8> {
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
    let cpp_cfg = [
        cfg.screen.0,
        cfg.screen.1,
        cfg.num_images,
        cfg.tex_mask,
        cfg.init_skip as i32,
    ];
    renet_render_parity::run_cpp(&caps, &cpp_cfg, FONT_DIR, map_path, &encode(ops))
}

// ---------------------------------------------------------------------------
// corpus

/// `Rng::pick` over values that may themselves draw from the generator.
macro_rules! pick {
    ($r:expr, [$($e:expr),* $(,)?]) => {{
        let v = [$($e),*];
        $r.pick(&v)
    }};
}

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
        lo + self.below((hi as i64 - lo as i64 + 1) as u64) as i32
    }
    fn float(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.below(1_000_001) as f32 / 1_000_000.0) * (hi - lo)
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize]
    }
}

const REAL_INDEX: &str = include_str!("../../../build/ddnet-resources/data/fonts/index.json");

fn vendor() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/ddnet-resources")
}

fn upstream_maps() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in ["data/maps", "data/maps7", "data/themes"] {
        let Ok(entries) = std::fs::read_dir(vendor().join(dir)) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "map") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// What the program generator needs to know of a map.
struct MapInfo {
    width: i32,
    height: i32,
    num_envelopes: i32,
    num_points_max: i32,
    num_images: i32,
}

fn map_info(path: &str) -> Option<MapInfo> {
    let mut map = Map::load(path).ok()?;
    let layers = Layers::new(&mut map, false, false);
    let (w, h) = layers
        .game_layer(&map)
        .map_or((50, 50), |l| (l.width, l.height));
    let points = MapEnvelopePointAccess::new(&map);
    Some(MapInfo {
        width: w,
        height: h,
        num_envelopes: points.envelopes().len() as i32,
        num_points_max: points.num_points_max(),
        num_images: map.get_type(MAPITEMTYPE_IMAGE).1,
    })
}

fn random_time(r: &mut Rng) -> i64 {
    match r.below(6) {
        0 => 0,
        1 => r.below(10_000_000_000) as i64,
        2 => r.below(1_000_000_000_000) as i64,
        3 => -(r.below(5_000_000_000) as i64),
        4 => (r.below(100_000) as i64) * 1_000_000,
        _ => r.next() as i64 >> r.below(40),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_op(r: &mut Rng, info: &MapInfo, render_type: i32) -> Op {
    let (w, h) = (info.width as f32 * 32.0, info.height as f32 * 32.0);
    let (cx, cy) = match r.below(10) {
        0 => (
            r.float(-300.0 * 32.0, w + 300.0 * 32.0),
            r.float(-300.0 * 32.0, h + 300.0 * 32.0),
        ),
        1 => (r.float(-9000.0, -6000.0), r.float(-9000.0, h + 9000.0)),
        2 => (r.float(-200.0, 200.0), r.float(-200.0, 200.0)),
        3 => (w + r.float(-100.0, 7000.0), h + r.float(-100.0, 7000.0)),
        _ => (r.float(-500.0, w + 500.0), r.float(-500.0, h + 500.0)),
    };
    let zoom = match r.below(8) {
        0 => r.float(0.2, 0.6),
        1 => r.float(3.0, 12.0),
        2 => r.float(15.0, 40.0),
        3 => 1.0,
        _ => r.float(0.6, 2.5),
    };
    let render_type = if r.chance(85) {
        render_type
    } else {
        r.below(4) as i32
    };
    let overlay = pick!(r, [0, 0, 0, 30, 50, 100, 100, 70]);
    let t = split64(random_time(r));
    let c = split64(random_time(r));
    let mut i = vec![
        render_type,
        overlay,
        r.chance(70) as i32,
        r.chance(30) as i32,
        r.chance(80) as i32,
        r.chance(10) as i32,
        r.chance(10) as i32,
        r.chance(10) as i32,
        r.chance(10) as i32,
        pick!(r, [100, 100, 20, 55, 80]),
        pick!(r, [10, 10, 1, 3, 40, 100]),
        r.chance(15) as i32,
        r.chance(40) as i32,
        r.chance(85) as i32,
        r.chance(85) as i32,
    ];
    i.extend(t);
    i.extend(c);
    op(2, i, vec![cx, cy, zoom])
}

fn map_screen_op(r: &mut Rng, info: &MapInfo) -> Op {
    let x = r.float(-1000.0, info.width as f32 * 32.0);
    let y = r.float(-1000.0, info.height as f32 * 32.0);
    let w = r.float(100.0, 3000.0);
    let h = r.float(100.0, 2000.0);
    op(3, vec![], vec![x, y, x + w, y + h])
}

fn random_color(r: &mut Rng) -> Vec<f32> {
    vec![
        r.float(0.0, 1.0),
        r.float(0.0, 1.0),
        r.float(0.0, 1.0),
        r.float(-0.2, 1.0),
    ]
}

/// A program for one map: loads of `render_type` with renders, plus the
/// stand-alone render map, envelope and tune colour functions.
fn generate(r: &mut Rng, info: &MapInfo, render_type: i32, renders: usize) -> Vec<Op> {
    let mut ops = Vec::new();
    let buffering = r.chance(85) as i32;
    ops.push(op(
        1,
        vec![render_type, buffering, r.chance(50) as i32],
        vec![],
    ));
    for n in 0..renders {
        if r.chance(30) {
            ops.push(map_screen_op(r, info));
        }
        ops.push(render_op(r, info, render_type));
        if r.chance(25) || n + 1 == renders {
            ops.push(op(4, vec![], vec![]));
        }
        if r.chance(3) {
            ops.push(op(5, vec![], vec![]));
            ops.push(op(
                1,
                vec![r.below(4) as i32, r.chance(70) as i32, r.chance(50) as i32],
                vec![],
            ));
        }
    }
    // envelopes
    for _ in 0..(8 + info.num_envelopes.min(40) * 3) {
        let index = r.range(-2, info.num_envelopes + 1);
        let mut i = vec![index, r.range(-5000, 5000), r.range(0, 5)];
        i.extend(split64(random_time(r)));
        ops.push(op(6, i, random_color(r)));
    }
    ops.push(op(7, vec![info.num_envelopes + 2], vec![]));
    for _ in 0..12 {
        let max = info.num_points_max;
        let mut i = vec![r.range(-2, max + 2), r.range(-2, max + 2), r.range(0, 4)];
        i.extend(split64(random_time(r)));
        ops.push(op(10, i, random_color(r)));
    }
    // render map helpers
    for _ in 0..3 {
        ops.push(map_screen_op(r, info));
        let mut f = vec![pick!(r, [32.0, 16.0, 64.0, 7.5])];
        f.extend(random_color(r));
        ops.push(op(
            8,
            vec![r.range(-100, 3000), r.range(-100, 3000), r.range(0, 255)],
            f.clone(),
        ));
        let rect = vec![
            r.range(-60, 30),
            r.range(-60, 30),
            r.range(0, 80),
            r.range(0, 80),
            r.range(0, 3),
            r.range(0, 255),
        ];
        ops.push(op(9, rect, f));
        let mut f = vec![
            r.float(-100.0, 1000.0),
            r.float(-100.0, 1000.0),
            r.float(0.0, 500.0),
            r.float(0.0, 500.0),
        ];
        f.extend(random_color(r));
        f.push(r.float(0.2, 5.0));
        ops.push(op(12, vec![], f));
        ops.push(op(4, vec![], vec![]));
    }
    // tune colours
    for k in 0..40 {
        if k % 13 == 0 {
            ops.push(op(11, vec![0, 0, 0], vec![]));
        }
        ops.push(op(11, vec![1, r.range(0, 255), r.range(0, 255)], vec![]));
    }
    ops
}

fn caps(tile: bool, quad: bool, arrays: bool, triangles: bool) -> BackendCaps {
    BackendCaps {
        use_triangles_as_quad: triangles,
        tile_buffering: tile,
        quad_buffering: quad,
        text_buffering: tile,
        quad_container_buffering: quad,
        uses_2d_texture_arrays: false,
        texture_arrays_support: arrays,
    }
}

fn configs() -> Vec<BackendCaps> {
    vec![
        caps(true, true, true, false),
        caps(true, true, false, false),
        caps(false, false, false, false),
        caps(false, false, true, true),
        caps(true, false, true, false),
    ]
}

fn first_diff(a: &[u8], b: &[u8]) -> usize {
    a.iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()))
}

/// Runs a program on both sides; returns the number of differing runs (0/1)
/// and the log size.
fn compare(name: &str, cfg: Config, path: &str, ops: &[Op]) -> (usize, usize) {
    let rust = run_rust(cfg, path, ops);
    let cpp = run_cpp(cfg, path, ops);
    if rust != cpp {
        let at = first_diff(&rust, &cpp);
        eprintln!(
            "{name}: logs differ at byte {at} (rust {} bytes, cpp {} bytes)\n  rust: {:02x?}\n  cpp:  {:02x?}",
            rust.len(),
            cpp.len(),
            &rust[at.saturating_sub(16)..(at + 48).min(rust.len())],
            &cpp[at.saturating_sub(16)..(at + 48).min(cpp.len())]
        );
        return (1, rust.len());
    }
    (0, rust.len())
}

#[derive(Default)]
struct Tally {
    runs: usize,
    failed: usize,
    bytes: usize,
    ops: usize,
}

impl Tally {
    fn add(&mut self, (failed, bytes): (usize, usize), ops: usize) {
        self.runs += 1;
        self.failed += failed;
        self.bytes += bytes;
        self.ops += ops;
    }
}

fn run_maps(name: &str, paths: &[PathBuf], seed: u64, renders: usize, types: &[i32]) -> Tally {
    let mut tally = Tally::default();
    for (mi, path) in paths.iter().enumerate() {
        let path = path.to_str().unwrap();
        let Some(info) = map_info(path) else {
            // both sides must reject it
            let cfg = Config {
                caps: configs()[0],
                canvas: (1280, 720),
                screen: (1280, 720),
                num_images: 0,
                tex_mask: 0x1FF,
                init_skip: true,
            };
            tally.add(
                compare(&format!("{name} {path} (unloadable)"), cfg, path, &[]),
                0,
            );
            continue;
        };
        for (ci, caps) in configs().into_iter().enumerate() {
            for &rt in types {
                let mut r = Rng::new(seed ^ ((mi as u64) << 20) ^ ((ci as u64) << 8) ^ rt as u64);
                let tex_mask = if r.chance(70) {
                    0x1FF
                } else {
                    r.below(0x200) as i32
                };
                let canvas = pick!(r, [(1280, 720), (1920, 1080), (800, 600), (2560, 1080)]);
                let cfg = Config {
                    caps,
                    canvas,
                    screen: canvas,
                    num_images: if r.chance(80) {
                        info.num_images
                    } else {
                        r.range(0, 3)
                    },
                    tex_mask,
                    init_skip: r.chance(80),
                };
                let ops = generate(&mut r, &info, rt, renders);
                let label = format!("{name} {path} caps#{ci} type {rt}");
                tally.add(compare(&label, cfg, path, &ops), ops.len());
            }
        }
    }
    let coverage: Vec<u64> = COVERAGE
        .iter()
        .map(|c| c.load(std::sync::atomic::Ordering::Relaxed))
        .collect();
    eprintln!("{name}: command coverage (by command id): {coverage:?}");
    eprintln!(
        "{name}: {} runs, {} ops, {} log bytes compared, {} runs differ",
        tally.runs, tally.ops, tally.bytes, tally.failed
    );
    tally
}

#[test]
fn upstream_maps_match_cpp() {
    let mut maps = upstream_maps();
    if let Ok(filter) = std::env::var("RENDER_MAP_FILTER") {
        maps.retain(|p| p.to_str().unwrap().contains(&filter));
        assert!(!maps.is_empty());
        let t = run_maps("upstream (filtered)", &maps, 1, 14, &[0, 1, 2, 3]);
        assert_eq!(t.failed, 0, "{} of {} runs differ", t.failed, t.runs);
        return;
    }
    assert!(maps.len() >= 30, "upstream maps found: {}", maps.len());
    let t = run_maps("upstream", &maps, 1, 14, &[0, 1, 2, 3]);
    assert_eq!(t.failed, 0, "{} of {} runs differ", t.failed, t.runs);
}

// ---------------------------------------------------------------------------
// generated maps

/// Writes a generated map: a game group with every physics layer and
/// decoration groups with tile layers (all flags, colours, envelopes, images),
/// quad layers (clusters past the batch limit, envelopes, offsets that only
/// compare equal as floats, colours outside 0..=255, short data), skipped
/// layer kinds, and envelopes of every curve type in both point layouts.
fn gen_map(r: &mut Rng, path: &Path) {
    let mut w = DataFileWriter::create(path.to_str().unwrap()).unwrap();
    w.add_item(MAPITEMTYPE_VERSION, 0, &[1], None);

    let gw = r.range(2, 90);
    let gh = r.range(2, 70);
    let upstream_bezier = r.chance(25);
    let num_envelopes = if r.chance(15) { 0 } else { r.range(1, 10) };

    let name = |s: &str| {
        let mut n = [0i32; 3];
        str_to_ints(&mut n, s.as_bytes());
        n
    };
    let mut layer_items: Vec<Vec<i32>> = Vec::new();
    let mut groups: Vec<Vec<i32>> = Vec::new();
    fn add_data(w: &mut DataFileWriter, d: &[u8]) -> i32 {
        w.add_data(
            if d.is_empty() { &[0] } else { d },
            CompressionLevel::Default,
        )
    }
    let env_index = |r: &mut Rng| -> i32 {
        if r.chance(40) {
            -1
        } else {
            r.range(-2, num_envelopes + 1)
        }
    };
    let env_offset = |r: &mut Rng| -> i32 {
        match r.below(6) {
            0 => 16_777_216 + r.range(0, 2),
            1 => r.range(-100_000, 100_000),
            _ => pick!(r, [0, 0, 500, -500]),
        }
    };

    #[allow(clippy::too_many_arguments)]
    fn tile_layer(
        flags_layer: i32,
        w: i32,
        h: i32,
        tm_flags: i32,
        color: [i32; 4],
        color_env: i32,
        color_env_offset: i32,
        image: i32,
        data: i32,
        name: [i32; 3],
        phys: [i32; 5],
    ) -> Vec<i32> {
        let mut v = vec![0, LAYERTYPE_TILES, flags_layer, 3, w, h, tm_flags];
        v.extend(color);
        v.extend([color_env, color_env_offset, image, data]);
        v.extend(name);
        v.extend(phys);
        v
    }

    let flags8 = |r: &mut Rng| -> u8 {
        if r.chance(70) {
            pick!(r, [0u8, 8, 3, 11, 2, 10, 1, 9])
        } else {
            r.below(16) as u8
        }
    };

    // background groups
    let bg_groups = r.range(0, 3);
    let make_design_group = |r: &mut Rng,
                             w: &mut DataFileWriter,
                             layer_items: &mut Vec<Vec<i32>>,
                             groups: &mut Vec<Vec<i32>>| {
        let start = layer_items.len() as i32;
        let n = r.range(0, 4);
        for _ in 0..n {
            match r.below(10) {
                0..=4 => {
                    let lw = pick!(r, [r.range(2, 40), r.range(2, 300), gw]);
                    let lh = pick!(r, [r.range(2, 40), r.range(2, 120), gh]);
                    let mut d = Vec::with_capacity((lw * lh * 4) as usize);
                    let density = r.below(100);
                    for _ in 0..lw * lh {
                        let index = if r.below(100) < density {
                            r.range(1, 255) as u8
                        } else {
                            0
                        };
                        d.extend([index, flags8(r), 0, 0]);
                    }
                    let di = add_data(w, &d);
                    let color = if r.chance(50) {
                        [255, 255, 255, 255]
                    } else {
                        [
                            r.range(0, 255),
                            r.range(0, 255),
                            r.range(0, 255),
                            pick!(r, [255, 254, 128, 0, r.range(0, 255)]),
                        ]
                    };
                    let item = tile_layer(
                        if r.chance(20) { LAYERFLAG_DETAIL } else { 0 },
                        lw,
                        lh,
                        0,
                        color,
                        env_index(r),
                        env_offset(r),
                        r.range(-1, 4),
                        di,
                        name("deco"),
                        [-1; 5],
                    );
                    layer_items.push(item);
                }
                5..=7 => {
                    // quads
                    let num = match r.below(6) {
                        0 => 0,
                        1 => r.range(257, 700),
                        2 => r.range(250, 270),
                        _ => r.range(1, 40),
                    };
                    let shared = (env_index(r), env_offset(r), env_index(r), env_offset(r));
                    let all_shared = r.chance(50);
                    let mut d: Vec<i32> = Vec::new();
                    let stored = if r.chance(10) { num.max(1) - 1 } else { num };
                    for _ in 0..stored {
                        let (cx, cy) = (r.range(-200_000, 2_000_000), r.range(-200_000, 1_500_000));
                        let size = r.range(1000, 200_000);
                        let pts = [
                            (cx - size, cy - size),
                            (cx + size, cy - size + r.range(-5000, 5000)),
                            (cx - size, cy + size),
                            (cx + size + r.range(-5000, 5000), cy + size),
                            (cx, cy),
                        ];
                        for (x, y) in pts {
                            d.extend([x, y]);
                        }
                        for _ in 0..4 {
                            if r.chance(10) {
                                d.extend([
                                    r.range(-50, 400),
                                    r.range(-50, 400),
                                    r.range(-50, 400),
                                    r.range(-50, 400),
                                ]);
                            } else {
                                d.extend([
                                    r.range(0, 255),
                                    r.range(0, 255),
                                    r.range(0, 255),
                                    pick!(r, [255, 0, r.range(0, 255)]),
                                ]);
                            }
                        }
                        for _ in 0..4 {
                            d.extend([r.range(-2048, 4096), r.range(-2048, 4096)]);
                        }
                        let grouped = all_shared || r.chance(30);
                        let (pe, peo, ce, ceo) = if grouped {
                            shared
                        } else {
                            (env_index(r), env_offset(r), env_index(r), env_offset(r))
                        };
                        d.extend([pe, peo, ce, ceo]);
                    }
                    let bytes: Vec<u8> = d.iter().flat_map(|v| v.to_le_bytes()).collect();
                    let di = add_data(w, &bytes);
                    let mut item = vec![
                        0,
                        LAYERTYPE_QUADS,
                        if r.chance(15) { LAYERFLAG_DETAIL } else { 0 },
                        2,
                        num,
                        di,
                        r.range(-1, 4),
                    ];
                    item.extend(name("quads"));
                    layer_items.push(item);
                }
                8 => {
                    // sound layer: not rendered
                    let di = add_data(w, &[0; 4]);
                    let mut item = vec![0, LAYERTYPE_SOUNDS, 0, 2, 0, di, -1];
                    item.extend(name("sound"));
                    layer_items.push(item);
                }
                _ => {
                    // an unknown layer kind
                    layer_items.push(vec![0, pick!(r, [0, 7, 99]), 0, 1, 0, 0, 0]);
                }
            }
        }
        let version = pick!(r, [3, 3, 2, 1]);
        let parallax = |r: &mut Rng| {
            if r.chance(60) {
                100
            } else {
                pick!(r, [0, 50, 150, 200, -50, r.range(0, 300)])
            }
        };
        let mut group = vec![
            version,
            if r.chance(50) {
                0
            } else {
                r.range(-2000, 2000)
            },
            if r.chance(50) {
                0
            } else {
                r.range(-2000, 2000)
            },
            parallax(r),
            parallax(r),
            start,
            layer_items.len() as i32 - start,
            r.chance(30) as i32,
            r.range(-500, 2000),
            r.range(-500, 2000),
            r.range(0, 3000),
            r.range(0, 2000),
        ];
        group.extend(name("grp"));
        groups.push(group);
    };
    for _ in 0..bg_groups {
        make_design_group(r, &mut w, &mut layer_items, &mut groups);
    }

    // the game group
    let start = layer_items.len() as i32;
    let physics = [
        TILESLAYERFLAG_GAME,
        TILESLAYERFLAG_FRONT,
        TILESLAYERFLAG_TELE,
        TILESLAYERFLAG_SPEEDUP,
        TILESLAYERFLAG_SWITCH,
        TILESLAYERFLAG_TUNE,
    ];
    let mut order: Vec<i32> = physics.to_vec();
    if r.chance(30) {
        order.swap(0, r.below(6) as usize);
    }
    for flags in order {
        if flags != TILESLAYERFLAG_GAME && r.chance(15) {
            continue;
        }
        let (lw, lh) = if flags != TILESLAYERFLAG_GAME && r.chance(15) {
            (gw + r.range(0, 3), gh + r.range(0, 2))
        } else {
            (gw, gh)
        };
        let mut d: Vec<u8> = Vec::new();
        let tune_numbers = r.range(1, 255);
        for _ in 0..lw * lh {
            match flags {
                f if f == TILESLAYERFLAG_TELE => {
                    let ty = if r.chance(50) {
                        0
                    } else {
                        pick!(
                            r,
                            [
                                10u8,
                                14,
                                15,
                                26,
                                27,
                                29,
                                30,
                                31,
                                63,
                                26,
                                27,
                                r.below(256) as u8
                            ]
                        )
                    };
                    d.extend([
                        if r.chance(15) {
                            0
                        } else {
                            r.range(0, 255) as u8
                        },
                        ty,
                    ]);
                }
                f if f == TILESLAYERFLAG_SPEEDUP => {
                    let force = if r.chance(40) { 0 } else { r.below(256) as u8 };
                    let angle = pick!(
                        r,
                        [
                            0i16,
                            90,
                            180,
                            270,
                            359,
                            360,
                            -90,
                            45,
                            1000,
                            -1000,
                            r.range(-32768, 32767) as i16
                        ]
                    );
                    let ty = if r.chance(40) {
                        0
                    } else {
                        pick!(r, [28u8, 29, 1, r.below(256) as u8])
                    };
                    d.extend([
                        force,
                        if r.chance(50) { 0 } else { r.below(256) as u8 },
                        ty,
                        0,
                    ]);
                    d.extend(angle.to_le_bytes());
                }
                f if f == TILESLAYERFLAG_SWITCH => {
                    let ty = if r.chance(50) {
                        0
                    } else {
                        pick!(
                            r,
                            [
                                7u8,
                                9,
                                12,
                                13,
                                19,
                                20,
                                22,
                                23,
                                24,
                                25,
                                79,
                                95,
                                98,
                                99,
                                144,
                                145,
                                200,
                                100,
                                106,
                                107,
                                108,
                                r.below(256) as u8
                            ]
                        )
                    };
                    d.extend([
                        r.below(256) as u8,
                        ty,
                        flags8(r),
                        if r.chance(50) { 0 } else { r.below(256) as u8 },
                    ]);
                }
                f if f == TILESLAYERFLAG_TUNE => {
                    d.extend([
                        if r.chance(50) {
                            0
                        } else {
                            r.range(1, tune_numbers) as u8
                        },
                        if r.chance(50) {
                            0
                        } else {
                            pick!(r, [68u8, 1, 200])
                        },
                    ]);
                }
                _ => {
                    let index = if r.chance(55) {
                        0
                    } else {
                        pick!(
                            r,
                            [
                                1u8,
                                2,
                                3,
                                4,
                                5,
                                6,
                                9,
                                60,
                                61,
                                64,
                                66,
                                67,
                                144,
                                r.below(256) as u8
                            ]
                        )
                    };
                    d.extend([index, flags8(r), 0, 0]);
                }
            }
        }
        let di = add_data(&mut w, &d);
        let mut phys = [-1i32; 5];
        let main = if flags == TILESLAYERFLAG_GAME || flags == TILESLAYERFLAG_FRONT {
            if flags == TILESLAYERFLAG_FRONT {
                phys[2] = di;
                -1
            } else {
                di
            }
        } else {
            let slot = [
                TILESLAYERFLAG_TELE,
                TILESLAYERFLAG_SPEEDUP,
                TILESLAYERFLAG_FRONT,
                TILESLAYERFLAG_SWITCH,
                TILESLAYERFLAG_TUNE,
            ]
            .iter()
            .position(|f| *f == flags)
            .unwrap();
            phys[slot] = di;
            -1
        };
        let layer_name = match flags {
            f if f == TILESLAYERFLAG_GAME => "Game",
            f if f == TILESLAYERFLAG_FRONT => "Front",
            f if f == TILESLAYERFLAG_TELE => "Tele",
            f if f == TILESLAYERFLAG_SPEEDUP => "Speedup",
            f if f == TILESLAYERFLAG_SWITCH => "Switch",
            _ => "Tune",
        };
        layer_items.push(tile_layer(
            0,
            lw,
            lh,
            flags,
            [255; 4],
            -1,
            0,
            r.range(-1, 3),
            main,
            name(layer_name),
            phys,
        ));
        // a design layer inside the game group
        if r.chance(20) {
            let mut d = Vec::new();
            for _ in 0..gw * gh {
                d.extend([
                    if r.chance(30) {
                        r.range(1, 255) as u8
                    } else {
                        0
                    },
                    flags8(r),
                    0,
                    0,
                ]);
            }
            let di = add_data(&mut w, &d);
            layer_items.push(tile_layer(
                0,
                gw,
                gh,
                0,
                [200, 100, 50, 255],
                env_index(r),
                0,
                r.range(-1, 4),
                di,
                name("x"),
                [-1; 5],
            ));
        }
    }
    let mut group = vec![
        3,
        0,
        0,
        100,
        100,
        start,
        layer_items.len() as i32 - start,
        0,
        0,
        0,
        0,
        0,
    ];
    group.extend(name("Game"));
    groups.push(group);

    for _ in 0..r.range(0, 2) {
        make_design_group(r, &mut w, &mut layer_items, &mut groups);
    }

    for (i, g) in groups.iter().enumerate() {
        w.add_item(MAPITEMTYPE_GROUP, i as i32, g, None);
    }
    for (i, l) in layer_items.iter().enumerate() {
        w.add_item(MAPITEMTYPE_LAYER, i as i32, l, None);
    }

    // envelopes and points
    let mut points: Vec<[i32; 6]> = Vec::new();
    let mut beziers: Vec<[i32; 16]> = Vec::new();
    for e in 0..num_envelopes {
        let channels = pick!(r, [3, 4, 3, 4, 1, 2, 0, 5]);
        let n = pick!(r, [0, 1, 2, 3, 5, 8, r.range(2, 20)]);
        let start_point = points.len() as i32;
        let mut t = if r.chance(10) { -r.range(0, 1000) } else { 0 };
        for _ in 0..n {
            let curve = pick!(r, [0, 1, 2, 3, 4, 5, 5, 6, -1]);
            let mut values = [0i32; 4];
            for v in &mut values {
                *v = match r.below(5) {
                    0 => 0,
                    1 => r.range(0, 1024),
                    2 => r.range(-300_000, 300_000),
                    _ => r.range(-20_000, 20_000),
                };
            }
            points.push([t, curve, values[0], values[1], values[2], values[3]]);
            let mut b = [0i32; 16];
            for v in &mut b {
                *v = if r.chance(30) {
                    0
                } else {
                    r.range(-3000, 3000)
                };
            }
            beziers.push(b);
            t += match r.below(8) {
                0 => 0,
                1 => -r.range(1, 300),
                2 => r.range(1, 10),
                _ => r.range(50, 3000),
            };
        }
        let (sp, np) = match r.below(12) {
            0 => (start_point, n + r.range(1, 5)),
            1 => (start_point - r.range(1, 3), n),
            2 => (-r.range(1, 3), n),
            _ => (start_point, n),
        };
        let version = if upstream_bezier && r.chance(50) {
            3
        } else {
            pick!(r, [1, 2])
        };
        let mut item = vec![version, channels, sp, np];
        item.extend([0; 8]);
        item.push(r.chance(50) as i32);
        w.add_item(MAPITEMTYPE_ENVELOPE, e, &item, None);
    }
    let any_v3 = upstream_bezier; // decided above; a v3 envelope may still be absent
    if !points.is_empty() && !r.chance(5) {
        let mut d: Vec<i32> = Vec::new();
        for (p, b) in points.iter().zip(&beziers) {
            d.extend(p);
            if any_v3 {
                d.extend(b);
            }
        }
        w.add_item(MAPITEMTYPE_ENVPOINTS, 0, &d, None);
        if !any_v3 && r.chance(60) {
            let mut d: Vec<i32> = Vec::new();
            let count = if r.chance(15) {
                beziers.len() - 1
            } else {
                beziers.len()
            };
            for b in &beziers[..count] {
                d.extend(b);
            }
            if !d.is_empty() {
                w.add_item(MAPITEMTYPE_ENVPOINTS_BEZIER, 0, &d, None);
            }
        }
    }
    w.finish().unwrap();
}

#[test]
fn generated_maps_match_cpp() {
    let dir = std::env::temp_dir().join(format!("renet-render-parity-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let count: usize = std::env::var("RENDER_GENERATED_MAPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(120);
    let mut paths = Vec::new();
    for i in 0..count {
        let path = dir.join(format!("gen{i}.map"));
        gen_map(&mut Rng::new(1000 + i as u64), &path);
        paths.push(path);
    }
    let t = run_maps("generated", &paths, 7, 10, &[0, 1, 2, 3]);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(t.failed, 0, "{} of {} runs differ", t.failed, t.runs);
}

// ---------------------------------------------------------------------------
// render tools

/// A time inside every multi-frame sequence of the animation (so the
/// original's `Add` never reads its uninitialized temporary).
fn covered_time(r: &mut Rng, anim: usize) -> Option<f32> {
    let a = &DATA.animations[anim];
    let mut lo = f32::MIN;
    let mut hi = f32::MAX;
    for s in [&a.body, &a.back_foot, &a.front_foot, &a.attach] {
        if s.frames.len() >= 2 {
            lo = lo.max(s.frames[0].time);
            hi = hi.min(s.frames[s.frames.len() - 1].time);
        }
    }
    if lo > hi {
        return None;
    }
    if lo == f32::MIN {
        return Some(r.float(-1.0, 2.0));
    }
    Some(lo + (hi - lo) * r.float(0.0, 1.0))
}

fn tee_op(r: &mut Rng) -> Op {
    let num_anims = DATA.animations.len();
    let mode = pick!(r, [0, 0, 0, 1, 2]);
    let (kind, a, b) = (
        pick!(r, [0, 1, 2]),
        r.below(num_anims as u64) as i32,
        r.below(num_anims as u64) as i32,
    );
    let ta = covered_time(r, a as usize).unwrap_or(0.0);
    let (kind, tb) = match covered_time(r, b as usize) {
        Some(t) => (kind, t),
        None => (kind.min(1), 0.0),
    };
    let tex = |r: &mut Rng| if r.chance(20) { -1 } else { r.range(0, 15) };
    let mut i = vec![
        mode,
        kind,
        a,
        b,
        r.range(0, 6),
        r.chance(50) as i32,
        r.next() as u32 as i32 & 0xFFFFFF,
        r.next() as u32 as i32 & 0xFFFFFF,
        r.chance(70) as i32,
        r.chance(50) as i32,
        r.range(0, 1),
        r.chance(30) as i32,
        r.chance(70) as i32,
    ];
    for _ in 0..24 {
        i.push(tex(r));
    }
    for _ in 0..2 {
        let size = |r: &mut Rng| pick!(r, [i32::MIN, 0, r.range(1, 256)]);
        let off = |r: &mut Rng| pick!(r, [i32::MAX, 0, r.range(0, 128)]);
        i.extend([
            size(r),
            size(r),
            off(r),
            off(r),
            r.range(1, 256),
            r.range(1, 256),
        ]);
    }
    for _ in 0..2 {
        let seven = r.chance(40);
        for _ in 0..12 {
            i.push(if seven { tex(r) } else { -1 });
        }
        for _ in 0..6 {
            i.push(r.chance(50) as i32);
        }
        i.extend([
            if r.chance(30) { tex(r) } else { -1 },
            if r.chance(30) { tex(r) } else { -1 },
            r.range(-1, 4),
        ]);
    }
    let mut f = vec![
        ta,
        tb,
        r.float(0.0, 1.0),
        pick!(r, [64.0, 32.0, 100.0, r.float(1.0, 200.0)]),
    ];
    let a = r.float(-3.14, 3.14);
    f.extend([
        a.cos(),
        a.sin(),
        r.float(-500.0, 1500.0),
        r.float(-500.0, 1000.0),
        pick!(r, [1.0, 0.5, 0.0, r.float(0.0, 1.0)]),
    ]);
    for _ in 0..2 {
        for _ in 0..7 {
            f.extend(random_color(r));
        }
    }
    op(21, i, f)
}

fn tools_program(r: &mut Rng) -> Vec<Op> {
    let mut ops = vec![
        op(3, vec![], vec![0.0, 0.0, 1280.0, 720.0]),
        op(20, vec![], vec![]),
    ];
    for n in 0..300 {
        ops.push(tee_op(r));
        if n % 25 == 0 {
            ops.push(op(
                22,
                vec![r.range(0, 15)],
                vec![
                    r.float(0.0, 1000.0),
                    r.float(0.0, 700.0),
                    r.float(1.0, 64.0),
                ],
            ));
            let mut f = vec![
                r.float(0.0, 1000.0),
                r.float(0.0, 700.0),
                r.float(1.0, 64.0),
                r.float(1.0, 64.0),
            ];
            f.extend(random_color(r));
            let image = r.below(renet_protocol::data::DATA.images.len() as u64) as i32;
            let sprite = r.below(renet_protocol::data::DATA.sprites.len() as u64) as i32;
            ops.push(op(
                23,
                vec![image, sprite, r.range(0, 15), r.chance(50) as i32],
                f,
            ));
            ops.push(op(4, vec![], vec![]));
        }
    }
    for latency in [-5, 0, 1, 50, 150, 299, 300, 301, 1000, i32::MIN, i32::MAX] {
        ops.push(op(24, vec![latency], vec![]));
    }
    for _ in 0..100 {
        let a = r.below(DATA.animations.len() as u64) as usize;
        let b = r.below(DATA.animations.len() as u64) as usize;
        let ta = r.float(-0.5, 1.5);
        match covered_time(r, b) {
            Some(tb) if r.chance(70) => ops.push(op(
                25,
                vec![a as i32, b as i32],
                vec![ta, tb, r.float(0.0, 1.0)],
            )),
            _ => ops.push(op(25, vec![a as i32, -1], vec![ta, 0.0, 0.0])),
        }
    }
    ops
}

#[test]
fn render_tools_match_cpp() {
    let path = vendor().join("data/maps/dm1.map");
    let path = path.to_str().unwrap();
    let mut tally = Tally::default();
    for (ci, caps) in configs().into_iter().enumerate() {
        for seed in 0..4u64 {
            let mut r = Rng::new(500 + seed * 10 + ci as u64);
            let cfg = Config {
                caps,
                canvas: (1280, 720),
                screen: (1280, 720),
                num_images: 0,
                tex_mask: 0x1FF,
                init_skip: true,
            };
            let ops = tools_program(&mut r);
            tally.add(
                compare(&format!("tools caps#{ci} seed {seed}"), cfg, path, &ops),
                ops.len(),
            );
        }
    }
    eprintln!(
        "tools: {} runs, {} ops, {} log bytes compared, {} runs differ",
        tally.runs, tally.ops, tally.bytes, tally.failed
    );
    assert_eq!(
        tally.failed, 0,
        "{} of {} runs differ",
        tally.failed, tally.runs
    );
}

// ---------------------------------------------------------------------------
// envelopes

/// A small map whose envelopes are long curves of every type (mostly bezier),
/// in the DDNet layout (separate bezier item) or the upstream layout.
fn gen_envelope_map(r: &mut Rng, path: &Path, upstream: bool) -> (i32, i32) {
    let mut w = DataFileWriter::create(path.to_str().unwrap()).unwrap();
    w.add_item(MAPITEMTYPE_VERSION, 0, &[1], None);
    let di = w.add_data(&[0u8; 16], CompressionLevel::Default);
    let mut name = [0i32; 3];
    str_to_ints(&mut name, b"Game");
    let mut layer = vec![
        0,
        LAYERTYPE_TILES,
        0,
        3,
        2,
        2,
        TILESLAYERFLAG_GAME,
        255,
        255,
        255,
        255,
        -1,
        0,
        -1,
        di,
    ];
    layer.extend(name);
    layer.extend([-1; 5]);
    w.add_item(
        MAPITEMTYPE_GROUP,
        0,
        &[3, 0, 0, 100, 100, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
        None,
    );
    w.add_item(MAPITEMTYPE_LAYER, 0, &layer, None);

    let mut points: Vec<i32> = Vec::new();
    let mut beziers: Vec<i32> = Vec::new();
    let num_envelopes = r.range(1, 4);
    let mut total = 0;
    let mut max_time = 0;
    for e in 0..num_envelopes {
        let n = r.range(2, 40);
        let mut t = 0;
        for _ in 0..n {
            let curve = if r.chance(75) {
                CURVETYPE_BEZIER
            } else {
                r.range(0, 6)
            };
            points.extend([t, curve]);
            for _ in 0..4 {
                points.push(r.range(-50_000, 50_000));
            }
            let mut b = [0i32; 16];
            for (k, v) in b.iter_mut().enumerate() {
                // x tangents (times), then y tangents (values)
                *v = if k < 4 || (8..12).contains(&k) {
                    match r.below(4) {
                        0 => 0,
                        1 => r.range(-5000, 5000),
                        _ => r.range(-800, 800),
                    }
                } else {
                    r.range(-60_000, 60_000)
                };
            }
            if upstream {
                points.extend(b);
            } else {
                beziers.extend(b);
            }
            t += pick!(r, [1, 7, 100, 250, 1000]) * r.range(1, 4);
        }
        max_time = max_time.max(t);
        let mut item = vec![
            if upstream { 3 } else { 2 },
            pick!(r, [1, 2, 3, 4]),
            total,
            n,
        ];
        item.extend([0; 8]);
        item.push(0);
        w.add_item(MAPITEMTYPE_ENVELOPE, e, &item, None);
        total += n;
    }
    w.add_item(MAPITEMTYPE_ENVPOINTS, 0, &points, None);
    if !upstream {
        w.add_item(MAPITEMTYPE_ENVPOINTS_BEZIER, 0, &beziers, None);
    }
    w.finish().unwrap();
    (num_envelopes, max_time)
}

#[test]
fn envelopes_match_cpp() {
    let dir = std::env::temp_dir().join(format!("renet-render-env-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut tally = Tally::default();
    let mut evaluations = 0;
    for i in 0..60u64 {
        let mut r = Rng::new(9000 + i);
        let path = dir.join(format!("env{i}.map"));
        let (num_envelopes, max_time) = gen_envelope_map(&mut r, &path, i % 3 == 0);
        let mut ops = Vec::new();
        for _ in 0..2000 {
            let ms = r.range(-10, max_time + 10) as i64;
            let time = ms * 1_000_000 + r.range(0, 999_999) as i64;
            let mut iv = vec![r.range(0, num_envelopes - 1), 0, 4];
            iv.extend(split64(time));
            ops.push(op(6, iv, vec![0.5, 0.5, 0.5, 0.5]));
        }
        ops.push(op(7, vec![num_envelopes + 1], vec![]));
        evaluations += 2000;
        let cfg = Config {
            caps: configs()[0],
            canvas: (1280, 720),
            screen: (1280, 720),
            num_images: 0,
            tex_mask: 0,
            init_skip: true,
        };
        let p = path.to_str().unwrap();
        tally.add(compare(&format!("envelopes {p}"), cfg, p, &ops), ops.len());
    }
    let _ = std::fs::remove_dir_all(&dir);
    eprintln!(
        "envelopes: {} maps, {evaluations} evaluations, {} runs differ",
        tally.runs, tally.failed
    );
    assert_eq!(
        tally.failed, 0,
        "{} of {} runs differ",
        tally.failed, tally.runs
    );
}
