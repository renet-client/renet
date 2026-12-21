//! Differential test of the graphics frontend: random op programs are run
//! through the original `CGraphics_Threaded` (with a recording backend, see
//! `cpp/shim.cpp`) and through `renet_graphics::Graphics` (with the same
//! recording backend in Rust); the serialized command buffers and return
//! values must be byte-identical.

use std::sync::{Arc, Mutex};

use renet_graphics::Storage;
use renet_graphics::backend::BackendCaps;
use renet_graphics::command::{Command, CommandBuffer, PrimitiveType, State};
use renet_graphics::math::IVec2;
use renet_graphics::{
    Backend, BackendInit, BufferAttribute, BufferContainerInfo, ColorRgba, FreeformItem, GfxConfig,
    Graphics, LineItem, QuadItem, QuadRenderInfo, RenderSpriteInfo, TextureHandle, Vec2, VideoMode,
};
use renet_image::{ImageFormat, ImageInfo};

// ---------------------------------------------------------------------------
// log writer (same format as the shim)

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
    fn image(&mut self, img: &ImageInfo) {
        self.u64(img.width as u64);
        self.u64(img.height as u64);
        self.i32(img.format as i32);
        self.blob(&img.data);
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

struct Op {
    op: u32,
    i: Vec<i32>,
    f: Vec<f32>,
    b: Vec<u8>,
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

fn quads(f: &[f32]) -> Vec<QuadItem> {
    f.chunks_exact(4)
        .map(|c| QuadItem::new(c[0], c[1], c[2], c[3]))
        .collect()
}

fn freeforms(f: &[f32]) -> Vec<FreeformItem> {
    f.chunks_exact(8)
        .map(|c| FreeformItem::new(c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]))
        .collect()
}

fn image_format(v: i32) -> ImageFormat {
    match v {
        0 => ImageFormat::Rgb,
        1 => ImageFormat::Rgba,
        2 => ImageFormat::R,
        _ => ImageFormat::Ra,
    }
}

fn make_image(w: i32, h: i32, fmt: i32, data: &[u8]) -> ImageInfo {
    let mut img = ImageInfo::new(w as usize, h as usize, image_format(fmt));
    let n = img.data.len();
    img.data.copy_from_slice(&data[..n]);
    img
}

fn container_info(i: &[i32], bos: &[i32]) -> BufferContainerInfo {
    let n = i[2] as usize;
    BufferContainerInfo {
        stride: i[0],
        vert_buffer_binding_index: if i[1] < 0 { -1 } else { bos[i[1] as usize] },
        attributes: (0..n)
            .map(|k| {
                let a = &i[3 + k * 5..3 + k * 5 + 5];
                BufferAttribute {
                    data_type_count: a[0],
                    ty: a[1] as u32,
                    normalized: a[2] != 0,
                    offset: a[3] as usize,
                    func_type: a[4] as u32,
                }
            })
            .collect(),
    }
}

/// Runs a program through the Rust frontend.
fn run_rust(fake: Fake, cfg: &[i32; 7], ops: &[Op]) -> Vec<u8> {
    let log = Arc::new(Mutex::new(Log::default()));
    let viewport = Arc::new(Mutex::new((0, 0)));
    let config = GfxConfig {
        gfx_quad_as_triangle: cfg[0],
        gfx_screen_width: cfg[1],
        gfx_screen_height: cfg[2],
        gfx_fullscreen: cfg[3],
        gfx_borderless: cfg[4],
        gfx_vsync: cfg[5],
        gfx_fsaa_samples: cfg[6],
        gfx_gl_major: 3,
        gfx_gl_minor: 3,
        gfx_gl_patch: 0,
        gfx_screen: 0,
        gfx_screen_refresh_rate: 0,
        gfx_display_all_video_modes: 0,
        debug: 0,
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
        l.f32(g.screen_hidpi_scale());
    });

    let mut tex: Vec<TextureHandle> = Vec::new();
    let mut qc: Vec<i32> = Vec::new();
    let mut bo: Vec<i32> = Vec::new();
    let mut bc: Vec<i32> = Vec::new();
    let mut text: Vec<(TextureHandle, TextureHandle)> = Vec::new();
    let read_color = Arc::new(Mutex::new(ColorRgba::new(0.0, 0.0, 0.0, 0.0)));
    let mut pending_read = false;

    for op in ops {
        let (i, f, b) = (&op.i[..], &op.f[..], &op.b[..]);
        match op.op {
            1 => g.quads_begin(),
            2 => g.quads_end(),
            3 => g.set_color(col(f)),
            4 => g.set_color4(col(f), col(&f[4..]), col(&f[8..]), col(&f[12..])),
            5 => g.quads_set_subset(f[0], f[1], f[2], f[3]),
            6 => g.quads_set_subset_free(f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7], i[0]),
            7 => g.quads_set_rotation(f[0]),
            8 => g.quads_draw_tl(&quads(f)),
            9 => {
                let mut q = quads(f);
                g.quads_draw(&mut q);
                rec(&mut |l| {
                    l.u32(0xE000_0009);
                    for it in &q {
                        l.f32(it.x);
                        l.f32(it.y);
                    }
                });
            }
            10 => g.quads_draw_freeform(&freeforms(f)),
            11 => g.lines_begin(),
            12 => g.lines_end(),
            13 => {
                let v: Vec<LineItem> = f
                    .chunks_exact(4)
                    .map(|c| LineItem::new(c[0], c[1], c[2], c[3]))
                    .collect();
                g.lines_draw(&v);
            }
            14 => g.set_color2(col(f), col(&f[4..])),
            15 => g.triangles_begin(),
            16 => g.triangles_end(),
            17 => g.quads_tex3d_begin(),
            18 => g.quads_tex3d_end(),
            19 => g.quads_tex3d_draw_tl(&quads(f)),
            20 => g.clip_enable(i[0], i[1], i[2], i[3]),
            21 => g.clip_disable(),
            22 => g.blend_none(),
            23 => g.blend_normal(),
            24 => g.blend_additive(),
            25 => g.wrap_normal(),
            26 => g.wrap_clamp(),
            27 => g.map_screen(renet_graphics::ScreenRect::from_corners(
                Vec2::new(f[0], f[1]),
                Vec2::new(f[2], f[3]),
            )),
            28 => {
                if i[0] < 0 {
                    g.texture_clear()
                } else {
                    g.texture_set(tex[i[0] as usize])
                }
            }
            29 | 30 => {
                let img = make_image(i[0], i[1], i[2], b);
                let name = if i[4] != 0 { Some("tex") } else { None };
                let h = if op.op == 29 {
                    g.load_texture_raw(&img, i[3], name)
                } else {
                    g.load_texture_raw_move(img, i[3], name)
                };
                rec(&mut |l| {
                    l.u32(0xE000_0000 | op.op);
                    l.i32(h.id());
                });
                tex.push(h);
            }
            31 => g.unload_texture(&mut tex[i[0] as usize]),
            32 => g.clear(f[0], f[1], f[2], i[0] != 0),
            33 => g.draw_rect(f[0], f[1], f[2], f[3], col(&f[4..]), i[0], f[8]),
            34 => g.draw_rect4(
                f[0],
                f[1],
                f[2],
                f[3],
                col(&f[4..]),
                col(&f[8..]),
                col(&f[12..]),
                col(&f[16..]),
                i[0],
                f[20],
            ),
            35 => g.draw_circle(f[0], f[1], f[2], i[0]),
            36 => g.quads_text(f[0], f[1], f[2], b),
            37 => g.draw_rect_ext(f[0], f[1], f[2], f[3], f[4], i[0]),
            38 => g.draw_rect_ext4(
                f[0],
                f[1],
                f[2],
                f[3],
                col(&f[4..]),
                col(&f[8..]),
                col(&f[12..]),
                col(&f[16..]),
                f[20],
                i[0],
            ),
            39 => {
                let c = g.create_quad_container(i[0] != 0);
                rec(&mut |l| {
                    l.u32(0xE000_0027);
                    l.i32(c);
                });
                qc.push(c);
            }
            40 => {
                rec(&mut |l| l.u32(0xE000_0028));
                let r = g.quad_container_add_quads(qc[i[0] as usize], &quads(f));
                rec(&mut |l| l.i32(r));
            }
            41 => {
                rec(&mut |l| l.u32(0xE000_0029));
                let r = g.quad_container_add_freeform(qc[i[0] as usize], &freeforms(f));
                rec(&mut |l| l.i32(r));
            }
            42 => g.quad_container_upload(qc[i[0] as usize]),
            43 => g.quad_container_change_automatic_upload(qc[i[0] as usize], i[1] != 0),
            44 => g.quad_container_reset(qc[i[0] as usize]),
            45 => g.delete_quad_container(&mut qc[i[0] as usize]),
            46 => g.render_quad_container(qc[i[0] as usize], i[1], i[2], i[3] != 0),
            47 => g.render_quad_container_ex(qc[i[0] as usize], i[1], i[2], f[0], f[1], f[2], f[3]),
            48 => {
                let v: Vec<RenderSpriteInfo> = f
                    .chunks_exact(4)
                    .map(|c| RenderSpriteInfo {
                        pos: Vec2::new(c[0], c[1]),
                        scale: c[2],
                        rotation: c[3],
                    })
                    .collect();
                g.render_quad_container_as_sprite_multiple(qc[i[0] as usize], i[1], &v);
            }
            49 => {
                let r = if i[1] != 0 {
                    g.create_buffer_object_moved(b.to_vec(), i[0])
                } else {
                    g.create_buffer_object(b, i[0])
                };
                rec(&mut |l| {
                    l.u32(0xE000_0031);
                    l.i32(r);
                });
                bo.push(r);
            }
            50 => {
                if i[2] != 0 {
                    g.recreate_buffer_object_moved(bo[i[0] as usize], b.to_vec(), i[1])
                } else {
                    g.recreate_buffer_object(bo[i[0] as usize], b, i[1])
                }
            }
            51 => g.delete_buffer_object(bo[i[0] as usize]),
            52 => {
                let c = g.create_buffer_container(&container_info(i, &bo));
                rec(&mut |l| {
                    l.u32(0xE000_0034);
                    l.i32(c);
                });
                bc.push(c);
            }
            53 => g.delete_buffer_container(&mut bc[i[0] as usize], i[1] != 0),
            54 => g.update_buffer_container(bc[i[0] as usize], &container_info(&i[1..], &bo)),
            55 => g.indices_num_required_notify(i[0] as u32),
            56 => {
                let n = i[1] as usize;
                let offs: Vec<usize> = i[2..2 + n].iter().map(|&v| v as u32 as usize).collect();
                let cnts: Vec<u32> = i[2 + n..2 + 2 * n].iter().map(|&v| v as u32).collect();
                g.render_tile_layer(i[0], col(f), &offs, &cnts);
            }
            57 => g.render_border_tiles(
                i[0],
                col(f),
                i[1] as u32 as usize,
                Vec2::new(f[4], f[5]),
                Vec2::new(f[6], f[7]),
                i[2] as u32,
            ),
            58 => {
                let v: Vec<QuadRenderInfo> = f
                    .chunks_exact(8)
                    .map(|c| QuadRenderInfo {
                        color: col(c).into(),
                        offsets: Vec2::new(c[4], c[5]),
                        rotation: c[6],
                        padding: c[7],
                    })
                    .collect();
                g.render_quad_layer(i[0], &v, i[1] as usize, i[2], i[3] != 0);
            }
            59 => g.render_text(i[0], i[1], i[2], i[3], i[4], col(f), col(&f[4..])),
            60 => {
                g.swap();
                if pending_read {
                    let c = *read_color.lock().unwrap();
                    rec(&mut |l| {
                        l.u32(0xE000_003C);
                        l.rgba(c);
                    });
                    pending_read = false;
                }
            }
            61 => g.select_sprite(i[0], i[1]),
            62 => g.select_sprite7(i[0], i[1]),
            63 => g.draw_sprite(f[0], f[1], f[2]),
            64 => g.draw_sprite_scaled(f[0], f[1], f[2], f[3]),
            65 => {
                let c = qc[i[0] as usize];
                let r = match i[1] {
                    0 => g.quad_container_add_sprite_at(c, f[0], f[1], f[2]),
                    1 => g.quad_container_add_sprite(c, f[0]),
                    2 => g.quad_container_add_sprite_wh(c, f[0], f[1]),
                    _ => g.quad_container_add_sprite_rect(c, f[0], f[1], f[2], f[3]),
                };
                rec(&mut |l| {
                    l.u32(0xE000_0041);
                    l.i32(r);
                });
            }
            66 => {
                let sz = (i[0] * i[1]) as usize;
                let r = g.load_text_textures(
                    i[0] as usize,
                    i[1] as usize,
                    b[..sz].to_vec(),
                    b[sz..2 * sz].to_vec(),
                );
                let (a, bb) = r.unwrap_or_default();
                rec(&mut |l| {
                    l.u32(0xE000_0042);
                    l.u8(r.is_some() as u8);
                    l.i32(a.id());
                    l.i32(bb.id());
                });
                text.push((a, bb));
            }
            67 => {
                let p = text[i[0] as usize];
                let h = if i[1] != 0 { p.1 } else { p.0 };
                g.update_text_texture(h, i[2], i[3], i[4] as usize, i[5] as usize, b);
            }
            68 => {
                let p = &mut text[i[0] as usize];
                let (mut a, mut bb) = *p;
                g.unload_text_textures(&mut a, &mut bb);
                *p = (a, bb);
            }
            69 => g.change_color_of_quad_vertices(
                i[0] as usize,
                i[1] as u8,
                i[2] as u8,
                i[3] as u8,
                i[4] as u8,
            ),
            70 => g.quads_end_keep_vertices(),
            71 => g.quads_draw_current_vertices(i[0] != 0),
            72 => {
                let c = g.create_rect_quad_container(f[0], f[1], f[2], f[3], f[4], i[0]);
                rec(&mut |l| {
                    l.u32(0xE000_0048);
                    l.i32(c);
                });
                qc.push(c);
            }
            73 => {
                rec(&mut |l| l.u32(0xE000_0049));
                let r = g.set_vsync(i[0] != 0);
                rec(&mut |l| l.u8(r as u8));
            }
            74 => {
                let img = make_image(i[0], i[1], i[2], b);
                let fallback = if i[4] != 0 {
                    Some(make_image(i[0], i[1], i[2], &b[img.data.len()..]))
                } else {
                    None
                };
                let sprite = &renet_protocol::data::DATA.sprites[i[3] as usize];
                let h = g.load_sprite_texture(&img, fallback.as_ref(), sprite);
                let t = g.is_sprite_texture_fully_transparent(&img, sprite);
                rec(&mut |l| {
                    l.u32(0xE000_004A);
                    l.i32(h.id());
                    l.u8(t as u8);
                });
                tex.push(h);
            }
            75 => g.update_viewport(i[0], i[1], i[2], i[3], i[4] != 0),
            76 => {
                *viewport.lock().unwrap() = (i[3], i[4]);
                g.got_resized(i[0], i[1], i[2]);
                rec(&mut |l| {
                    l.u32(0xE000_004C);
                    l.i32(g.screen_width());
                    l.i32(g.screen_height());
                    l.f32(g.screen_hidpi_scale());
                    l.i32(g.window_width());
                });
            }
            77 => g.map_screen_to_interface(f[0], f[1], f[2]),
            78 => {
                let mut img = make_image(i[0], i[1], i[2], b);
                let r = g.check_image_divisibility("ctx", &mut img, i[3], i[4], i[5] != 0);
                rec(&mut |l| {
                    l.u32(0xE000_004E);
                    l.u8(r as u8);
                    l.image(&img);
                });
            }
            79 => {
                let img = ImageInfo {
                    width: i[0] as usize,
                    height: i[1] as usize,
                    format: image_format(i[2]),
                    data: Vec::new(),
                };
                let r = g.is_image_format_rgba("ctx", &img);
                rec(&mut |l| {
                    l.u32(0xE000_004F);
                    l.u8(r as u8);
                });
            }
            80 => {
                let r = g.load_png_data(b, "png");
                rec(&mut |l| {
                    l.u32(0xE000_0050);
                    l.u8(r.is_some() as u8);
                    if let Some(img) = &r {
                        l.image(img);
                    }
                });
            }
            81 => g.warn_pnglite_incompatible_images(i[0] != 0),
            82 => {
                let mut count = 0;
                let r = g.set_multi_sampling(i[0] as u32, &mut count);
                rec(&mut |l| {
                    l.u32(0xE000_0052);
                    l.u8(r as u8);
                    l.u32(count);
                });
            }
            83 => {
                g.read_pixel(IVec2::new(i[0], i[1]), read_color.clone());
                pending_read = true;
            }
            84 => {
                let r = g.screen();
                rec(&mut |l| {
                    l.u32(0xE000_0054);
                    l.f32(r.top_left.x);
                    l.f32(r.top_left.y);
                    l.f32(r.bottom_right.x);
                    l.f32(r.bottom_right.y);
                });
            }
            other => panic!("unknown op {other}"),
        }
    }
    g.swap();
    rec(&mut |l| l.u32(0xD000_0000));
    while let Some(w) = g.current_warning() {
        rec(&mut |l| l.str(&w.msg));
    }
    g.shutdown();
    drop(g);
    Arc::try_unwrap(log).ok().unwrap().into_inner().unwrap().0
}

fn run_cpp(fake: Fake, cfg: &[i32; 7], ops: &[Op]) -> Vec<u8> {
    let c = fake.caps;
    let caps = [
        c.use_triangles_as_quad as i32,
        c.tile_buffering as i32,
        c.quad_buffering as i32,
        c.text_buffering as i32,
        c.quad_container_buffering as i32,
        c.uses_2d_texture_arrays as i32,
        c.texture_arrays_support as i32,
        fake.canvas.0,
        fake.canvas.1,
        fake.cutout.0,
        fake.cutout.1,
    ];
    renet_graphics_parity::run_cpp(&caps, cfg, &encode(ops))
}

// ---------------------------------------------------------------------------
// generator

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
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
    fn f(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.next() >> 40) as f32 / (1u64 << 24) as f32 * (hi - lo)
    }
    /// A coordinate, sometimes a special value.
    fn coord(&mut self) -> f32 {
        match self.below(40) {
            0 => 0.0,
            1 => -0.0,
            2 => 1e30,
            3 => -1e-30,
            _ => self.f(-300.0, 1300.0),
        }
    }
    fn color(&mut self) -> f32 {
        match self.below(30) {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => -1.0,
            3 => 1.0,
            4 => 0.0,
            5 => 0.5,
            _ => self.f(-0.1, 1.1),
        }
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    None,
    Quads,
    Tex3D,
    Lines,
    Triangles,
}

struct Gen {
    r: Rng,
    ops: Vec<Op>,
    mode: Mode,
    tex: usize,
    qc: Vec<Option<i32>>, // quad count of live containers
    bo: Vec<bool>,        // alive and not attached
    bo_alive: Vec<bool>,
    bc: Vec<Option<Option<usize>>>, // live containers with their attached bo
    text: usize,
    pngs: Vec<Vec<u8>>,
    screen: (i32, i32),
    heavy: bool,
    /// vertices per quad of immediate draws (6 when quads go as triangles)
    quad_verts: usize,
    /// vertices per quad when containers are drawn without buffering
    container_verts: usize,
    container_buffering: bool,
    /// the frontend's pending vertex count (shared by both vertex arrays)
    pending: usize,
}

macro_rules! push {
    ($g:expr, $op:expr, $i:expr, $f:expr, $b:expr) => {{
        let op = $op;
        let i = $i;
        let f = $f;
        let b = $b;
        $g.ops.push(Op { op, i, f, b });
    }};
}

impl Gen {
    fn quad_items(&mut self, max: u64) -> Vec<f32> {
        let n = 1 + self.r.below(max);
        let mut v = Vec::new();
        for _ in 0..n {
            for _ in 0..4 {
                v.push(self.r.coord());
            }
        }
        v
    }

    fn floats(&mut self, n: usize) -> Vec<f32> {
        (0..n).map(|_| self.r.coord()).collect()
    }

    fn colors(&mut self, n: usize) -> Vec<f32> {
        (0..n).map(|_| self.r.color()).collect()
    }

    fn rotation(&mut self) -> f32 {
        if self.r.chance(40) {
            0.0
        } else {
            self.r.f(-7.0, 7.0)
        }
    }

    fn begin(&mut self) {
        match self.r.below(5) {
            0 | 1 => {
                push!(self, 1, vec![], vec![], vec![]);
                self.mode = Mode::Quads;
            }
            2 => {
                push!(self, 17, vec![], vec![], vec![]);
                self.mode = Mode::Tex3D;
            }
            3 => {
                push!(self, 11, vec![], vec![], vec![]);
                self.mode = Mode::Lines;
            }
            _ => {
                push!(self, 15, vec![], vec![], vec![]);
                self.mode = Mode::Triangles;
            }
        }
    }

    fn end(&mut self) {
        match self.mode {
            Mode::Quads => {
                if self.r.chance(15) {
                    push!(self, 70, vec![], vec![], vec![]);
                } else {
                    push!(self, 2, vec![], vec![], vec![]);
                    self.pending = 0;
                }
            }
            Mode::Tex3D => push!(self, 18, vec![], vec![], vec![]),
            Mode::Lines => push!(self, 12, vec![], vec![], vec![]),
            Mode::Triangles => push!(self, 16, vec![], vec![], vec![]),
            Mode::None => {}
        }
        if self.mode != Mode::Quads {
            self.pending = 0;
        }
        self.mode = Mode::None;
    }

    /// Vertex counts of the `AddVertices` calls the op makes.
    fn subcalls(&self, op: &Op) -> Vec<usize> {
        let q = self.quad_verts;
        let ff = if self.mode == Mode::Triangles { 6 } else { q };
        let (f, i, b) = (&op.f, &op.i, &op.b);
        match op.op {
            8 | 9 | 19 => vec![f.len() / 4 * q],
            10 => vec![f.len() / 8 * ff],
            13 => vec![f.len() / 4 * 2],
            35 => {
                let seg = i[0].max(0) as usize;
                let items = seg.div_ceil(2);
                let mut v: Vec<usize> = vec![32 * ff; items / 32];
                if items % 32 != 0 {
                    v.push(items % 32 * ff);
                }
                v
            }
            36 => b.iter().filter(|&&c| c != b'\n').map(|_| q).collect(),
            37 => {
                let pop = (i[0] as u32 & 15).count_ones() as usize;
                vec![4 * pop * ff, (5 + 4 - pop) * q]
            }
            38 => {
                if i[0] == 0 || f[20] == 0.0 {
                    vec![q]
                } else {
                    let pop = (i[0] as u32 & 15).count_ones() as usize;
                    let mut v = vec![ff; 4 * pop];
                    v.extend(vec![q; 5 + 4 - pop]);
                    v
                }
            }
            63 | 64 => vec![q],
            _ => vec![],
        }
    }

    /// Checks the op just pushed against the frontend's fixed vertex array:
    /// the original writes past it when a call adds more vertices than are
    /// left (undefined behaviour), so such an op is replaced by an end.
    fn commit_draw(&mut self) {
        let op = self.ops.last().unwrap();
        let calls = self.subcalls(op);
        let mut pending = self.pending;
        for c in calls {
            if pending + c > 32 * 1024 {
                self.ops.pop();
                if self.mode == Mode::Quads {
                    push!(self, 2, vec![], vec![], vec![]);
                    self.mode = Mode::None;
                    self.pending = 0;
                } else {
                    self.end();
                }
                return;
            }
            pending += c;
            if pending + c >= 32 * 1024 {
                pending = 0;
            }
        }
        self.pending = pending;
    }

    fn in_draw(&mut self) {
        let max_items = if self.heavy { 200 } else { 12 };
        match self.mode {
            Mode::Quads => match self.r.below(16) {
                0 => {
                    let c = self.colors(4);
                    push!(self, 3, vec![], c, vec![]);
                }
                1 => {
                    let c = self.colors(16);
                    push!(self, 4, vec![], c, vec![]);
                }
                2 => {
                    let f = self.floats(4);
                    push!(self, 5, vec![], f, vec![]);
                }
                3 => {
                    let rot = self.rotation();
                    push!(self, 7, vec![], vec![rot], vec![]);
                }
                4 | 5 | 6 => {
                    let f = self.quad_items(max_items);
                    push!(self, 8, vec![], f, vec![]);
                }
                7 => {
                    let f = self.quad_items(8);
                    push!(self, 9, vec![], f, vec![]);
                }
                8 => {
                    let n = 1 + self.r.below(10) as usize;
                    let f = self.floats(8 * n);
                    push!(self, 10, vec![], f, vec![]);
                }
                9 => {
                    let mut f = self.floats(5);
                    f[4] = self.r.f(0.0, 30.0);
                    let corners = self.r.range(0, 15);
                    push!(self, 37, vec![corners], f, vec![]);
                }
                10 => {
                    let mut f = self.floats(4);
                    f.extend(self.colors(16));
                    f.push(if self.r.chance(20) {
                        0.0
                    } else {
                        self.r.f(0.0, 30.0)
                    });
                    let corners = self.r.range(0, 15);
                    push!(self, 38, vec![corners], f, vec![]);
                }
                11 => {
                    let mut f = self.floats(2);
                    f.push(self.r.f(0.0, 200.0));
                    let seg = [4, 8, 16, 24, 64, 65, 3, 1][self.r.below(8) as usize];
                    push!(self, 35, vec![seg], f, vec![]);
                }
                12 => {
                    let mut f = self.floats(2);
                    f.push(self.r.f(1.0, 40.0));
                    let n = 1 + self.r.below(20) as usize;
                    let mut b = self.r.bytes(n);
                    for c in &mut b {
                        if *c == 0 {
                            *c = b'\n';
                        }
                    }
                    push!(self, 36, vec![], f, b);
                }
                13 => {
                    let id = self.r.range(0, 143);
                    let fl = self.r.range(0, 3);
                    push!(
                        self,
                        if self.r.chance(80) { 61 } else { 62 },
                        vec![id, fl],
                        vec![],
                        vec![]
                    );
                    if self.r.chance(70) {
                        let f = self.floats(3);
                        push!(self, 63, vec![], f, vec![]);
                    } else {
                        let f = self.floats(4);
                        push!(self, 64, vec![], f, vec![]);
                    }
                }
                14 => {
                    let off = self.r.range(0, 40);
                    let c = self.r.bytes(4);
                    push!(
                        self,
                        69,
                        vec![off, c[0] as i32, c[1] as i32, c[2] as i32, c[3] as i32],
                        vec![],
                        vec![]
                    );
                }
                _ => {
                    let mut f = self.floats(8);
                    for v in f.iter_mut() {
                        *v = *v / 1000.0;
                    }
                    let idx = self.r.range(-2, 300);
                    push!(self, 6, vec![idx], f, vec![]);
                }
            },
            Mode::Tex3D => match self.r.below(5) {
                0 => {
                    let c = self.colors(4);
                    push!(self, 3, vec![], c, vec![]);
                }
                1 => {
                    let mut f = self.floats(8);
                    for v in f.iter_mut() {
                        *v = *v / 1000.0;
                    }
                    let idx = self.r.range(0, 255);
                    push!(self, 6, vec![idx], f, vec![]);
                }
                2 => {
                    let rot = self.rotation();
                    push!(self, 7, vec![], vec![rot], vec![]);
                }
                _ => {
                    let f = self.quad_items(max_items);
                    push!(self, 19, vec![], f, vec![]);
                }
            },
            Mode::Lines => match self.r.below(4) {
                0 => {
                    let c = self.colors(8);
                    push!(self, 14, vec![], c, vec![]);
                }
                1 => {
                    let c = self.colors(4);
                    push!(self, 3, vec![], c, vec![]);
                }
                _ => {
                    let f = self.quad_items(max_items);
                    push!(self, 13, vec![], f, vec![]);
                }
            },
            Mode::Triangles => match self.r.below(4) {
                0 => {
                    let c = self.colors(16);
                    push!(self, 4, vec![], c, vec![]);
                }
                1 => {
                    let mut f = self.floats(2);
                    f.push(self.r.f(0.0, 100.0));
                    let seg = self.r.range(1, 70);
                    push!(self, 35, vec![seg], f, vec![]);
                }
                _ => {
                    let n = 1 + self.r.below(max_items) as usize;
                    let f = self.floats(8 * n);
                    push!(self, 10, vec![], f, vec![]);
                }
            },
            Mode::None => unreachable!(),
        }
        self.commit_draw();
    }

    fn live_qc(&mut self) -> Option<(usize, i32)> {
        let live: Vec<usize> = (0..self.qc.len())
            .filter(|&k| self.qc[k].is_some())
            .collect();
        if live.is_empty() {
            return None;
        }
        let k = live[self.r.below(live.len() as u64) as usize];
        Some((k, self.qc[k].unwrap()))
    }

    fn image_bytes(&mut self, w: i32, h: i32, fmt: i32, transparent: bool) -> Vec<u8> {
        let ps = [3, 4, 1, 2][fmt as usize];
        let mut b = self.r.bytes((w * h * ps) as usize);
        if transparent {
            for px in b.chunks_mut(ps as usize) {
                *px.last_mut().unwrap() = 0;
            }
        }
        b
    }

    fn outside(&mut self) {
        match self.r.below(48) {
            0 | 1 | 2 | 3 | 4 | 5 => self.begin(),
            6 => {
                let v = vec![
                    self.r.range(-50, 900),
                    self.r.range(-50, 700),
                    self.r.range(-100, 900),
                    self.r.range(-100, 700),
                ];
                push!(self, 20, v, vec![], vec![]);
            }
            7 => push!(self, 21, vec![], vec![], vec![]),
            8 => {
                let op = 22 + self.r.below(5) as u32;
                push!(self, op, vec![], vec![], vec![]);
            }
            9 => {
                let f = self.floats(4);
                push!(self, 27, vec![], f, vec![]);
            }
            10 => {
                let t = if self.tex == 0 || self.r.chance(20) {
                    -1
                } else {
                    self.r.below(self.tex as u64) as i32
                };
                push!(self, 28, vec![t], vec![], vec![]);
            }
            11 | 12 => {
                let (w, h) = (self.r.range(0, 40), self.r.range(0, 40));
                let fmt = self.r.range(0, 3);
                let flags = self.r.range(0, 7);
                let b = self.image_bytes(w, h, fmt, false);
                let named = self.r.range(0, 1);
                let op = if self.r.chance(50) { 29 } else { 30 };
                push!(self, op, vec![w, h, fmt, flags, named], vec![], b);
                self.tex += 1;
            }
            13 => {
                if self.tex > 0 {
                    let t = self.r.below(self.tex as u64) as i32;
                    push!(self, 31, vec![t], vec![], vec![]);
                }
            }
            14 => {
                let c = self.colors(3);
                let force = self.r.range(0, 1);
                push!(self, 32, vec![force], c, vec![]);
            }
            15 => {
                let mut f = self.floats(4);
                f.extend(self.colors(4));
                f.push(if self.r.chance(20) {
                    0.0
                } else {
                    self.r.f(0.0, 30.0)
                });
                let corners = self.r.range(0, 15);
                push!(self, 33, vec![corners], f, vec![]);
            }
            16 => {
                let mut f = self.floats(4);
                f.extend(self.colors(16));
                f.push(if self.r.chance(20) {
                    0.0
                } else {
                    self.r.f(0.0, 30.0)
                });
                let corners = self.r.range(0, 15);
                push!(self, 34, vec![corners], f, vec![]);
            }
            17 => {
                let auto = self.r.range(0, 1);
                push!(self, 39, vec![auto], vec![], vec![]);
                self.qc.push(Some(0));
            }
            18 | 19 => {
                if let Some((k, n)) = self.live_qc() {
                    let f = self.quad_items(if self.heavy { 100 } else { 10 });
                    let add = (f.len() / 4) as i32;
                    let rot = self.rotation();
                    push!(self, 7, vec![], vec![rot], vec![]);
                    if self.r.chance(30) {
                        let c = self.colors(4);
                        push!(self, 3, vec![], c, vec![]);
                    }
                    push!(self, 40, vec![k as i32], f, vec![]);
                    self.qc[k] = Some(n + add);
                }
            }
            20 => {
                if let Some((k, n)) = self.live_qc() {
                    let m = 1 + self.r.below(6) as usize;
                    let f = self.floats(8 * m);
                    push!(self, 41, vec![k as i32], f, vec![]);
                    self.qc[k] = Some(n + m as i32);
                }
            }
            21 => {
                if let Some((k, _)) = self.live_qc() {
                    push!(self, 42, vec![k as i32], vec![], vec![]);
                }
            }
            22 => {
                if let Some((k, _)) = self.live_qc() {
                    let a = self.r.range(0, 1);
                    push!(self, 43, vec![k as i32, a], vec![], vec![]);
                }
            }
            23 => {
                if let Some((k, _)) = self.live_qc() {
                    if self.r.chance(50) {
                        push!(self, 44, vec![k as i32], vec![], vec![]);
                        self.qc[k] = Some(0);
                    } else {
                        push!(self, 45, vec![k as i32], vec![], vec![]);
                        self.qc[k] = None;
                    }
                }
            }
            24 | 25 | 26 => {
                if let Some((k, n)) = self.live_qc() {
                    if n > 0
                        && (self.container_buffering
                            || self.pending + n as usize * self.container_verts <= 32 * 1024)
                    {
                        let off = self.r.range(0, n - 1);
                        let num = match self.r.below(4) {
                            0 => -1,
                            1 => 0,
                            _ => self.r.range(1, n - off),
                        };
                        match self.r.below(3) {
                            0 => {
                                let w = self.r.range(0, 1);
                                push!(self, 46, vec![k as i32, off, num, w], vec![], vec![]);
                            }
                            1 => {
                                let rot = self.rotation();
                                push!(self, 7, vec![], vec![rot], vec![]);
                                let mut f = self.floats(2);
                                f.push(self.r.f(-2.0, 3.0));
                                f.push(self.r.f(-2.0, 3.0));
                                push!(self, 47, vec![k as i32, off, num], f, vec![]);
                            }
                            _ => {
                                let m = self.r.below(if self.heavy { 600 } else { 6 }) as usize;
                                let mut f = Vec::new();
                                for _ in 0..m {
                                    f.push(self.r.coord());
                                    f.push(self.r.coord());
                                    f.push(self.r.f(0.1, 3.0));
                                    f.push(self.rotation());
                                }
                                push!(self, 48, vec![k as i32, off], f, vec![]);
                            }
                        }
                        // drawn without buffering, the container quads go through
                        // the vertex array, which is flushed (kept vertices included)
                        if !self.container_buffering {
                            let last = self.ops.last().unwrap();
                            let draws = match last.op {
                                48 => !last.f.is_empty(),
                                _ => last.i[2] != 0,
                            };
                            if draws {
                                self.pending = 0;
                            }
                        }
                    }
                }
            }
            27 => {
                let size = match self.r.below(10) {
                    0 => 0,
                    1 if self.heavy => 3 * 1024 * 1024 + 17,
                    _ => self.r.below(5000) as usize,
                };
                let flags = if size <= 1 << 20 {
                    self.r.range(0, 1)
                } else {
                    0
                };
                let moved = self.r.range(0, 1);
                let b = self.r.bytes(size);
                push!(self, 49, vec![flags, moved], vec![], b);
                self.bo.push(true);
                self.bo_alive.push(true);
            }
            28 => {
                let live: Vec<usize> = (0..self.bo.len()).filter(|&k| self.bo_alive[k]).collect();
                if !live.is_empty() {
                    let k = live[self.r.below(live.len() as u64) as usize];
                    let size = if self.heavy && self.r.chance(20) {
                        2 * 1024 * 1024 + 5
                    } else {
                        self.r.below(3000) as usize
                    };
                    let b = self.r.bytes(size);
                    let moved = self.r.range(0, 1);
                    push!(self, 50, vec![k as i32, 0, moved], vec![], b);
                }
            }
            29 => {
                let free: Vec<usize> = (0..self.bo.len()).filter(|&k| self.bo[k]).collect();
                if !free.is_empty() {
                    let k = free[self.r.below(free.len() as u64) as usize];
                    push!(self, 51, vec![k as i32], vec![], vec![]);
                    self.bo[k] = false;
                    self.bo_alive[k] = false;
                }
            }
            30 => {
                let free: Vec<usize> = (0..self.bo.len()).filter(|&k| self.bo[k]).collect();
                let attach = if !free.is_empty() && self.r.chance(80) {
                    Some(free[self.r.below(free.len() as u64) as usize])
                } else {
                    None
                };
                let mut i = vec![self.r.range(0, 64), attach.map_or(-1, |k| k as i32)];
                let n = self.r.range(0, 4);
                i.push(n);
                for _ in 0..n {
                    i.extend([
                        self.r.range(1, 4),
                        0x1400 + self.r.range(0, 6),
                        self.r.range(0, 1),
                        self.r.range(0, 40),
                        self.r.range(0, 2),
                    ]);
                }
                push!(self, 52, i, vec![], vec![]);
                if let Some(k) = attach {
                    self.bo[k] = false;
                }
                self.bc.push(Some(attach));
            }
            31 => {
                let live: Vec<usize> = (0..self.bc.len())
                    .filter(|&k| self.bc[k].is_some())
                    .collect();
                if !live.is_empty() {
                    let k = live[self.r.below(live.len() as u64) as usize];
                    let destroy = self.r.range(0, 1);
                    push!(self, 53, vec![k as i32, destroy], vec![], vec![]);
                    if let Some(Some(b)) = self.bc[k] {
                        if destroy != 0 {
                            self.bo_alive[b] = false;
                        } else {
                            self.bo[b] = true;
                        }
                    }
                    self.bc[k] = None;
                }
            }
            32 => {
                let live: Vec<usize> = (0..self.bc.len())
                    .filter(|&k| self.bc[k].is_some())
                    .collect();
                let free: Vec<usize> = (0..self.bo.len()).filter(|&k| self.bo[k]).collect();
                if !live.is_empty() && !free.is_empty() {
                    let k = live[self.r.below(live.len() as u64) as usize];
                    let nb = free[self.r.below(free.len() as u64) as usize];
                    let mut i = vec![k as i32, self.r.range(0, 64), nb as i32, 1];
                    i.extend([2, 0x1406, 0, 0, 0]);
                    push!(self, 54, i, vec![], vec![]);
                    if let Some(Some(old)) = self.bc[k] {
                        self.bo[old] = true;
                    }
                    self.bo[nb] = false;
                    self.bc[k] = Some(Some(nb));
                }
            }
            33 => {
                let n = self.r.range(0, 100000);
                push!(self, 55, vec![n], vec![], vec![]);
            }
            34 => {
                let n = self.r.range(0, if self.heavy { 30000 } else { 20 });
                let mut i = vec![self.r.range(-1, 20), n];
                for _ in 0..2 * n {
                    i.push(self.r.next() as i32 & 0x7fffffff);
                }
                let c = self.colors(4);
                push!(self, 56, i, c, vec![]);
            }
            35 => {
                let i = vec![
                    self.r.range(-1, 20),
                    self.r.next() as i32 & 0xfffff,
                    self.r.range(0, 100),
                ];
                let mut f = self.colors(4);
                f.extend(self.floats(4));
                push!(self, 57, i, f, vec![]);
            }
            36 => {
                let n = self.r.range(0, if self.heavy { 1000 } else { 30 });
                let grouped = self.r.range(0, 1);
                let mut f = Vec::new();
                for _ in 0..n.max(1) {
                    f.extend(self.colors(4));
                    f.extend(self.floats(4));
                }
                push!(
                    self,
                    58,
                    vec![self.r.range(-1, 20), n, self.r.range(0, 100), grouped],
                    f,
                    vec![]
                );
            }
            37 => {
                let i = vec![
                    self.r.range(-1, 20),
                    self.r.range(0, 1000),
                    1024,
                    self.r.range(0, 20),
                    self.r.range(0, 20),
                ];
                let c = self.colors(8);
                push!(self, 59, i, c, vec![]);
            }
            38 | 39 => push!(self, 60, vec![], vec![], vec![]),
            40 => {
                if let Some((k, n)) = self.live_qc() {
                    let variant = self.r.range(0, 3);
                    let f = self.floats(4);
                    push!(self, 65, vec![k as i32, variant], f, vec![]);
                    self.qc[k] = Some(n + 1);
                }
            }
            41 => {
                let (w, h) = (self.r.range(0, 32), self.r.range(0, 32));
                let b = self.r.bytes((2 * w * h) as usize);
                push!(self, 66, vec![w, h], vec![], b);
                self.text += 1;
            }
            42 => {
                if self.text > 0 {
                    let k = self.r.below(self.text as u64) as i32;
                    if self.r.chance(70) {
                        let (w, h) = (self.r.range(0, 16), self.r.range(0, 16));
                        let b = self.r.bytes((w * h) as usize);
                        push!(
                            self,
                            67,
                            vec![
                                k,
                                self.r.range(0, 1),
                                self.r.range(0, 16),
                                self.r.range(0, 16),
                                w,
                                h
                            ],
                            vec![],
                            b
                        );
                    } else {
                        push!(self, 68, vec![k], vec![], vec![]);
                    }
                }
            }
            43 => {
                let mut f = self.floats(4);
                f.push(if self.r.chance(20) {
                    0.0
                } else {
                    self.r.f(0.0, 20.0)
                });
                let c = self.r.range(0, 15);
                let n = if c == 0 || f[4] == 0.0 {
                    1
                } else {
                    5 + 4 * (c as u32).count_ones() as i32 + (4 - (c as u32).count_ones() as i32)
                };
                push!(self, 72, vec![c], f, vec![]);
                self.qc.push(Some(n));
            }
            44 => {
                let s = self.r.range(0, 1);
                push!(self, 73, vec![s], vec![], vec![]);
            }
            45 => {
                let id = self.r.range(0, 143) as usize;
                let set = renet_protocol::data::DATA.sprites[id].set;
                let g = self.r.range(1, 3);
                let (w, h) = (set.gridx * g, set.gridy * g);
                let fmt = self.r.range(0, 3);
                let transparent = self.r.chance(40);
                let fallback = self.r.range(0, 1);
                let mut b = self.image_bytes(w, h, fmt, transparent);
                if fallback != 0 {
                    let fb = self.image_bytes(w, h, fmt, false);
                    b.extend(fb);
                }
                push!(self, 74, vec![w, h, fmt, id as i32, fallback], vec![], b);
                self.tex += 1;
            }
            46 => {
                let w = self.r.range(100, 1600);
                let h = self.r.range(100, 1600);
                let (cw, ch) = (self.r.range(100, 2000), self.r.range(100, 2000));
                self.screen = (cw, ch);
                push!(
                    self,
                    76,
                    vec![w, h, [-1, 0, 60, 144][self.r.below(4) as usize], cw, ch],
                    vec![],
                    vec![]
                );
            }
            47 => match self.r.below(8) {
                0 => {
                    let mut f = self.floats(2);
                    f.push(self.r.f(0.2, 3.0));
                    push!(self, 77, vec![], f, vec![]);
                }
                1 => {
                    let (w, h) = (self.r.range(0, 70), self.r.range(0, 70));
                    let fmt = self.r.range(0, 3);
                    let b = self.image_bytes(w, h, fmt, false);
                    let (dx, dy) = (
                        [1, 2, 16, 3][self.r.below(4) as usize],
                        [1, 4, 16, 5][self.r.below(4) as usize],
                    );
                    push!(
                        self,
                        78,
                        vec![w, h, fmt, dx, dy, self.r.range(0, 1)],
                        vec![],
                        b
                    );
                }
                2 => {
                    let v = vec![self.r.range(0, 10), self.r.range(0, 10), self.r.range(0, 3)];
                    push!(self, 79, v, vec![], vec![]);
                }
                3 => {
                    if !self.pngs.is_empty() {
                        let mut b =
                            self.pngs[self.r.below(self.pngs.len() as u64) as usize].clone();
                        if self.r.chance(30) && !b.is_empty() {
                            let cut = self.r.below(b.len() as u64) as usize;
                            if self.r.chance(50) {
                                b.truncate(cut);
                            } else {
                                b[cut] ^= 1 << self.r.below(8);
                            }
                        }
                        push!(self, 81, vec![self.r.range(0, 1)], vec![], vec![]);
                        push!(self, 80, vec![], vec![], b);
                    }
                }
                4 => {
                    let n = self.r.range(0, 16);
                    push!(self, 82, vec![n], vec![], vec![]);
                }
                5 => {
                    let (cw, ch) = self.screen;
                    let sw = cw - 60;
                    let sh = ch.min(4 * sw / 5);
                    if sw > 0 && sh > 0 {
                        let v = vec![
                            self.r.range(0, sw.min(400) - 1),
                            self.r.range(0, sh.min(300) - 1),
                        ];
                        push!(self, 83, v, vec![], vec![]);
                    }
                }
                6 => push!(self, 84, vec![], vec![], vec![]),
                _ => {
                    let v = vec![
                        self.r.range(0, 100),
                        self.r.range(0, 100),
                        self.r.range(0, 1000),
                        self.r.range(0, 1000),
                        self.r.range(0, 1),
                    ];
                    push!(self, 75, v, vec![], vec![]);
                }
            },
            _ => {
                let keep = self.r.range(0, 1);
                push!(self, 71, vec![keep], vec![], vec![]);
                if keep == 0 {
                    self.pending = 0;
                }
            }
        }
    }

    fn generate(
        seed: u64,
        len: usize,
        heavy: bool,
        fake: &Fake,
        cfg: &[i32; 7],
        pngs: Vec<Vec<u8>>,
    ) -> Vec<Op> {
        let screen = fake.canvas;
        let mut g = Gen {
            r: Rng::new(seed),
            ops: Vec::new(),
            mode: Mode::None,
            tex: 0,
            qc: Vec::new(),
            bo: Vec::new(),
            bo_alive: Vec::new(),
            bc: Vec::new(),
            text: 0,
            pngs,
            screen,
            heavy,
            quad_verts: if cfg[0] != 0 && !fake.caps.use_triangles_as_quad {
                6
            } else {
                4
            },
            container_verts: if cfg[0] != 0 { 6 } else { 4 },
            container_buffering: fake.caps.quad_container_buffering,
            pending: 0,
        };
        while g.ops.len() < len {
            if g.mode == Mode::None {
                g.outside();
            } else if g.r.chance(if heavy { 2 } else { 12 }) {
                g.end();
            } else {
                g.in_draw();
            }
        }
        g.end();
        g.ops
    }
}

// ---------------------------------------------------------------------------

fn configs() -> Vec<(Fake, [i32; 7])> {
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
    let vk = BackendCaps {
        use_triangles_as_quad: true,
        uses_2d_texture_arrays: true,
        ..full
    };
    let mixed = BackendCaps {
        quad_container_buffering: true,
        text_buffering: false,
        uses_2d_texture_arrays: false,
        ..none
    };
    vec![
        (
            Fake {
                caps: full,
                canvas: (1280, 720),
                cutout: (0, 0),
            },
            [0, 1280, 720, 0, 0, 0, 0],
        ),
        (
            Fake {
                caps: none,
                canvas: (800, 600),
                cutout: (0, 0),
            },
            [0, 800, 600, 1, 0, 1, 4],
        ),
        (
            Fake {
                caps: none,
                canvas: (800, 600),
                cutout: (0, 0),
            },
            [1, 800, 600, 2, 1, 0, 8],
        ),
        (
            Fake {
                caps: vk,
                canvas: (2560, 1440),
                cutout: (0, 0),
            },
            [1, 1280, 720, 0, 1, 1, 0],
        ),
        (
            Fake {
                caps: full,
                canvas: (1000, 1600),
                cutout: (40, 20),
            },
            [1, 1000, 1600, 3, 0, 0, 0],
        ),
        (
            Fake {
                caps: mixed,
                canvas: (1920, 1080),
                cutout: (0, 0),
            },
            [0, 1920, 1080, 0, 0, 0, 0],
        ),
    ]
}

fn pngs() -> Vec<Vec<u8>> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/ddnet-resources/data");
    let mut v = Vec::new();
    for name in [
        "arrow.png",
        "gui_cursor.png",
        "race_flag.png",
        "strong_weak.png",
        "deadtee.png",
        "debug_font.png",
    ] {
        if let Ok(b) = std::fs::read(format!("{root}/{name}")) {
            v.push(b);
        }
    }
    v
}

fn first_diff(a: &[u8], b: &[u8]) -> usize {
    a.iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()))
}

fn check(seed_base: u64, programs: u64, len: usize, heavy: bool) {
    let pngs = pngs();
    let mut compared = 0;
    let mut bytes = 0usize;
    for (ci, (fake, cfg)) in configs().into_iter().enumerate() {
        for p in 0..programs {
            let seed = seed_base + ci as u64 * 1000 + p;
            let ops = Gen::generate(seed, len, heavy, &fake, &cfg, pngs.clone());
            let rust = run_rust(fake, &cfg, &ops);
            let cpp = run_cpp(fake, &cfg, &ops);
            if rust != cpp {
                let d = first_diff(&rust, &cpp);
                panic!(
                    "config {ci} seed {seed}: logs differ at byte {d} (rust {} bytes, cpp {} bytes)\nrust: {:02x?}\ncpp:  {:02x?}",
                    rust.len(),
                    cpp.len(),
                    &rust[d.saturating_sub(16)..(d + 48).min(rust.len())],
                    &cpp[d.saturating_sub(16)..(d + 48).min(cpp.len())]
                );
            }
            compared += 1;
            bytes += rust.len();
        }
    }
    eprintln!("frontend parity: {compared}/{compared} programs identical ({bytes} log bytes)");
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
fn frontend_matches_cpp_light() {
    check(1, 60, 400, false);
}

#[test]
fn frontend_matches_cpp_heavy() {
    check(500_000, 6, 1500, true);
}
