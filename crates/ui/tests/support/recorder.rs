//! The recording graphics backend, its command serializer and the font
//! storage of the differential tests, copied from
//! crates/render-parity/tests/render.rs (they must serialize exactly like
//! the C++ shim's `CRecordingBackend`, which parity/shim.cpp copies from the
//! render-parity shim).
#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::sync::{Arc, Mutex, OnceLock};

use renet_graphics::backend::BackendCaps;
use renet_graphics::command::{Command, CommandBuffer, PrimitiveType, State};
use renet_graphics::{Backend, BackendInit, BufferAttribute, ColorRgba, Storage, VideoMode};

#[derive(Default)]
pub struct Log(pub Vec<u8>);

impl Log {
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
    pub fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub fn blob(&mut self, b: &[u8]) {
        self.u64(b.len() as u64);
        self.0.extend_from_slice(b);
    }
    pub fn str(&mut self, s: &str) {
        self.blob(s.as_bytes());
    }
    pub fn state(&mut self, s: &State) {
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
    pub fn color(&mut self, c: renet_graphics::command::ColorF) {
        self.f32(c.r);
        self.f32(c.g);
        self.f32(c.b);
        self.f32(c.a);
    }
    pub fn rgba(&mut self, c: ColorRgba) {
        self.f32(c.r);
        self.f32(c.g);
        self.f32(c.b);
        self.f32(c.a);
    }
    pub fn attrs(&mut self, a: &[BufferAttribute]) {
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

pub fn prim_verts(t: PrimitiveType, count: usize) -> usize {
    match t {
        PrimitiveType::Lines => count * 2,
        PrimitiveType::Quads => count * 4,
        PrimitiveType::Triangles => count * 3,
    }
}

// ---------------------------------------------------------------------------
// the Rust recording backend

#[derive(Clone, Copy)]
pub struct Fake {
    pub caps: BackendCaps,
    pub canvas: (i32, i32),
    pub cutout: (i32, i32),
}

pub struct Recorder {
    pub log: Arc<Mutex<Log>>,
    pub fake: Fake,
    pub viewport: Arc<Mutex<(i32, i32)>>,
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

pub static COVERAGE: [std::sync::atomic::AtomicU64; 34] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 34];
pub static KICKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn serialize(l: &mut Log, cmd: Command) {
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

pub const FONT_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/ddnet-resources/data/fonts");
pub const MISSING: &[u8] = b"<missing>";

pub struct Shared(pub Arc<Vec<u8>>);

impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

pub fn font_file(path: &str) -> Option<Arc<Vec<u8>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
    if let Some(data) = cache.get(path) {
        return Some(data.clone());
    }
    let data = Arc::new(std::fs::read(path).ok()?);
    cache.insert(path.to_owned(), data.clone());
    Some(data)
}

pub struct FontStorage {
    pub log: Arc<Mutex<Log>>,
    pub index: Vec<u8>,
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
