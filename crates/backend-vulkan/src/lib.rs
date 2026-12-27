mod ffi;

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_void};
use std::ptr;

use renet_graphics::backend::{BackendCaps, GpuInfo, GpuList, GpuType};
use renet_graphics::command::{
    BlendMode, BufferAttribute, Command, CommandBuffer, PrimitiveType, State, WrapMode,
};
use renet_graphics::ColorRgba;

mod shaders_embed {
    include!(concat!(env!("OUT_DIR"), "/shaders_embed.rs"));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn renet_vk_lookup_shader(
    filename: *const c_char,
    size_out: *mut usize,
) -> *const u8 {
    if filename.is_null() {
        return ptr::null();
    }
    let name = unsafe { CStr::from_ptr(filename) }.to_string_lossy();
    let normalized = name.replace('\\', "/");
    match shaders_embed::lookup_shader(&normalized) {
        Some(bytes) => {
            unsafe { *size_out = bytes.len() };
            bytes.as_ptr()
        }
        None => {
            unsafe { *size_out = 0 };
            ptr::null()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn renet_vk_log(
    level: i32,
    system: *const c_char,
    message: *const c_char,
) {
    let sys = if system.is_null() {
        "gfx/vulkan"
    } else {
        unsafe { CStr::from_ptr(system) }.to_str().unwrap_or("gfx/vulkan")
    };
    let msg = if message.is_null() {
        ""
    } else {
        unsafe { CStr::from_ptr(message) }.to_str().unwrap_or("")
    };
    match level {
        0 => log::error!(target: sys, "{msg}"),
        1 => log::warn!(target: sys, "{msg}"),
        2 => log::info!(target: sys, "{msg}"),
        3 => log::debug!(target: sys, "{msg}"),
        _ => log::trace!(target: sys, "{msg}"),
    }
}

#[derive(Clone, Debug)]
pub struct VulkanConfig {
    pub gpu_name: String,
    pub texture_lod_bias: i32,
    pub fsaa_samples: i32,
    pub dbg_gfx: i32,
    pub vsync: i32,
    pub render_threads: i32,
}

impl Default for VulkanConfig {
    fn default() -> Self {
        Self {
            gpu_name: "auto".to_owned(),
            texture_lod_bias: -500,
            fsaa_samples: 0,
            dbg_gfx: 0,
            vsync: 0,
            render_threads: 3,
        }
    }
}

pub struct VulkanBackend {
    ctx: *mut ffi::VkShimContext,
    config: VulkanConfig,
    caps: BackendCaps,
    gpus: GpuList,
    warnings_taken: bool,
    initialized: bool,
}

impl Drop for VulkanBackend {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            unsafe { ffi::renet_vk_destroy(self.ctx) };
            self.ctx = ptr::null_mut();
        }
    }
}

fn to_gpu_type(v: i32) -> GpuType {
    match v {
        0 => GpuType::Discrete,
        1 => GpuType::Integrated,
        2 => GpuType::Virtual,
        3 => GpuType::Cpu,
        _ => GpuType::Invalid,
    }
}

fn state_pod(s: &State) -> ffi::VkStatePod {
    ffi::VkStatePod {
        blend_mode: match s.blend_mode {
            BlendMode::None => 0,
            BlendMode::Alpha => 1,
            BlendMode::Additive => 2,
        },
        wrap_mode: match s.wrap_mode {
            WrapMode::Repeat => 0,
            WrapMode::Clamp => 1,
        },
        texture: s.texture,
        tl_x: s.screen_tl.x,
        tl_y: s.screen_tl.y,
        br_x: s.screen_br.x,
        br_y: s.screen_br.y,
        clip_enable: u8::from(s.clip_enable),
        clip_x: s.clip_x,
        clip_y: s.clip_y,
        clip_w: s.clip_w,
        clip_h: s.clip_h,
    }
}

fn prim_code(p: PrimitiveType) -> u32 {
    match p {
        PrimitiveType::Lines => 0,
        PrimitiveType::Quads => 1,
        PrimitiveType::Triangles => 2,
    }
}

fn attrs_pod(attrs: &[BufferAttribute]) -> Vec<ffi::VkBufferAttributePod> {
    attrs
        .iter()
        .map(|a| ffi::VkBufferAttributePod {
            data_type_count: a.data_type_count,
            ty: a.ty,
            normalized: u8::from(a.normalized),
            offset: a.offset,
            func_type: a.func_type,
        })
        .collect()
}

fn cstr_to_string(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

fn estimate_render_calls(cmd: &Command) -> usize {
    match cmd {
        Command::RenderTileLayer { indices_draw_num, .. } => (*indices_draw_num).max(1) as usize,
        Command::Clear { .. }
        | Command::Render { .. }
        | Command::RenderTex3D { .. }
        | Command::RenderBorderTile { .. }
        | Command::RenderQuadLayer { .. }
        | Command::RenderText { .. }
        | Command::RenderQuadContainer { .. }
        | Command::RenderQuadContainerEx { .. }
        | Command::RenderQuadContainerAsSpriteMultiple { .. } => 1,
        _ => 0,
    }
}

impl VulkanBackend {
    pub fn new(config: VulkanConfig) -> Self {
        let ctx = unsafe { ffi::renet_vk_create() };
        Self {
            ctx,
            config,
            caps: BackendCaps::default(),
            gpus: GpuList::default(),
            warnings_taken: false,
            initialized: false,
        }
    }

    pub fn pre_init(&mut self, window: *mut c_void, width: u32, height: u32) -> bool {
        let gpu_c = CString::new(self.config.gpu_name.as_str()).unwrap_or_default();
        let rc = unsafe {
            ffi::renet_vk_pre_init(
                self.ctx,
                window,
                width,
                height,
                gpu_c.as_ptr(),
                self.config.dbg_gfx,
                self.config.render_threads,
            )
        };
        self.refresh_gpu_list();
        rc == 0
    }

    pub fn init(&mut self, window: *mut c_void, width: u32, height: u32) -> Result<BackendCaps, i32> {
        let mut caps_pod = ffi::VkCapsPod::default();
        let mut init_error = 0i32;
        let rc = unsafe {
            ffi::renet_vk_init(
                self.ctx,
                window,
                width,
                height,
                self.config.texture_lod_bias,
                self.config.fsaa_samples,
                self.config.dbg_gfx,
                self.config.vsync,
                &mut caps_pod,
                &mut init_error,
            )
        };
        self.refresh_gpu_list();
        if rc != 0 {
            return Err(init_error);
        }
        self.caps = BackendCaps {
            use_triangles_as_quad: caps_pod.use_triangles_as_quad != 0,
            tile_buffering: caps_pod.tile_buffering != 0,
            quad_buffering: caps_pod.quad_buffering != 0,
            text_buffering: caps_pod.text_buffering != 0,
            quad_container_buffering: caps_pod.quad_container_buffering != 0,
            uses_2d_texture_arrays: caps_pod.uses_2d_texture_arrays != 0,
            texture_arrays_support: caps_pod.texture_arrays_support != 0,
        };
        self.initialized = true;
        Ok(self.caps)
    }

    pub fn shutdown(&mut self) {
        if !self.ctx.is_null() {
            unsafe { ffi::renet_vk_shutdown(self.ctx) };
            self.initialized = false;
        }
    }

    pub fn run_buffer(&mut self, buffer: &mut CommandBuffer) {
        let total = buffer.commands.len();
        if total == 0 {
            return;
        }
        let est: usize = buffer.commands.iter().map(estimate_render_calls).sum();
        unsafe { ffi::renet_vk_start_commands(self.ctx, total, est) };
        let mut active = true;
        for (i, cmd) in buffer.commands.iter().enumerate() {
            if let Command::Signal(sem) = cmd {
                if active {
                    unsafe { ffi::renet_vk_end_commands(self.ctx) };
                    active = false;
                }
                sem.signal();
                let remaining = total - i - 1;
                if remaining > 0 {
                    let rem_est: usize = buffer.commands[i + 1..]
                        .iter()
                        .map(estimate_render_calls)
                        .sum();
                    unsafe { ffi::renet_vk_start_commands(self.ctx, remaining, rem_est) };
                    active = true;
                }
                continue;
            }
            self.run_single(cmd);
        }
        if active {
            unsafe { ffi::renet_vk_end_commands(self.ctx) };
        }
        buffer.commands.clear();
    }

    pub fn run_command(&mut self, cmd: &Command) {
        if let Command::Signal(sem) = cmd {
            sem.signal();
            return;
        }
        let est = estimate_render_calls(cmd);
        unsafe {
            ffi::renet_vk_start_commands(self.ctx, 1, est);
            self.run_single(cmd);
            ffi::renet_vk_end_commands(self.ctx);
        }
    }

    fn run_single(&mut self, cmd: &Command) {
        unsafe {
            match cmd {
                Command::Signal(_) => {}
                Command::TextureCreate { slot, width, height, flags, data } => {
                    ffi::renet_vk_cmd_texture_create(
                        self.ctx,
                        *slot,
                        *width,
                        *height,
                        *flags,
                        data.as_ptr(),
                        data.len(),
                    );
                }
                Command::TextureDestroy { slot } => {
                    ffi::renet_vk_cmd_texture_destroy(self.ctx, *slot);
                }
                Command::TextTexturesCreate {
                    slot,
                    slot_outline,
                    width,
                    height,
                    text_data,
                    text_outline_data,
                } => {
                    ffi::renet_vk_cmd_text_textures_create(
                        self.ctx,
                        *slot,
                        *slot_outline,
                        *width,
                        *height,
                        text_data.as_ptr(),
                        text_data.len(),
                        text_outline_data.as_ptr(),
                        text_outline_data.len(),
                    );
                }
                Command::TextTexturesDestroy { slot, slot_outline } => {
                    ffi::renet_vk_cmd_text_textures_destroy(self.ctx, *slot, *slot_outline);
                }
                Command::TextTextureUpdate { slot, x, y, width, height, data } => {
                    ffi::renet_vk_cmd_text_texture_update(
                        self.ctx,
                        *slot,
                        *x,
                        *y,
                        *width,
                        *height,
                        data.as_ptr(),
                        data.len(),
                    );
                }
                Command::Clear { color, force_clear } => {
                    ffi::renet_vk_cmd_clear(
                        self.ctx,
                        color.r,
                        color.g,
                        color.b,
                        color.a,
                        u8::from(*force_clear),
                    );
                }
                Command::Render { state, prim_type, prim_count, vertices } => {
                    let s = state_pod(state);
                    ffi::renet_vk_cmd_render(
                        self.ctx,
                        &s,
                        prim_code(*prim_type),
                        *prim_count,
                        vertices.as_ptr().cast(),
                    );
                }
                Command::RenderTex3D { state, prim_type, prim_count, vertices } => {
                    let s = state_pod(state);
                    ffi::renet_vk_cmd_render_tex3d(
                        self.ctx,
                        &s,
                        prim_code(*prim_type),
                        *prim_count,
                        vertices.as_ptr().cast(),
                    );
                }
                Command::CreateBufferObject {
                    buffer_index,
                    upload_data,
                    data_size,
                    flags,
                } => {
                    let ptr = upload_data
                        .as_ref()
                        .map_or(ptr::null(), |v| v.as_ptr().cast());
                    ffi::renet_vk_cmd_create_buffer_object(
                        self.ctx,
                        *buffer_index,
                        ptr,
                        *data_size,
                        *flags,
                    );
                }
                Command::RecreateBufferObject {
                    buffer_index,
                    upload_data,
                    data_size,
                    flags,
                } => {
                    let ptr = upload_data
                        .as_ref()
                        .map_or(ptr::null(), |v| v.as_ptr().cast());
                    ffi::renet_vk_cmd_recreate_buffer_object(
                        self.ctx,
                        *buffer_index,
                        ptr,
                        *data_size,
                        *flags,
                    );
                }
                Command::UpdateBufferObject {
                    buffer_index,
                    offset,
                    upload_data,
                } => {
                    ffi::renet_vk_cmd_update_buffer_object(
                        self.ctx,
                        *buffer_index,
                        *offset,
                        upload_data.as_ptr().cast(),
                        upload_data.len(),
                    );
                }
                Command::CopyBufferObject {
                    write_buffer_index,
                    read_buffer_index,
                    read_offset,
                    write_offset,
                    copy_size,
                } => {
                    ffi::renet_vk_cmd_copy_buffer_object(
                        self.ctx,
                        *write_buffer_index,
                        *read_buffer_index,
                        *read_offset,
                        *write_offset,
                        *copy_size,
                    );
                }
                Command::DeleteBufferObject { buffer_index } => {
                    ffi::renet_vk_cmd_delete_buffer_object(self.ctx, *buffer_index);
                }
                Command::CreateBufferContainer {
                    buffer_container_index,
                    stride,
                    vert_buffer_binding_index,
                    attributes,
                } => {
                    let pod = attrs_pod(attributes);
                    ffi::renet_vk_cmd_create_buffer_container(
                        self.ctx,
                        *buffer_container_index,
                        *stride,
                        *vert_buffer_binding_index,
                        pod.as_ptr(),
                        pod.len(),
                    );
                }
                Command::UpdateBufferContainer {
                    buffer_container_index,
                    stride,
                    vert_buffer_binding_index,
                    attributes,
                } => {
                    let pod = attrs_pod(attributes);
                    ffi::renet_vk_cmd_update_buffer_container(
                        self.ctx,
                        *buffer_container_index,
                        *stride,
                        *vert_buffer_binding_index,
                        pod.as_ptr(),
                        pod.len(),
                    );
                }
                Command::DeleteBufferContainer {
                    buffer_container_index,
                    destroy_all_bo,
                } => {
                    ffi::renet_vk_cmd_delete_buffer_container(
                        self.ctx,
                        *buffer_container_index,
                        u8::from(*destroy_all_bo),
                    );
                }
                Command::IndicesRequiredNumNotify { required_indices_num } => {
                    ffi::renet_vk_cmd_indices_required_num_notify(self.ctx, *required_indices_num);
                }
                Command::RenderTileLayer {
                    state,
                    color,
                    indices_offsets,
                    draw_count,
                    indices_draw_num,
                    buffer_container_index,
                } => {
                    let s = state_pod(state);
                    let len = indices_offsets.len().min(draw_count.len());
                    ffi::renet_vk_cmd_render_tile_layer(
                        self.ctx,
                        &s,
                        color.r,
                        color.g,
                        color.b,
                        color.a,
                        indices_offsets.as_ptr(),
                        draw_count.as_ptr(),
                        len,
                        *indices_draw_num,
                        *buffer_container_index,
                    );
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
                    let s = state_pod(state);
                    ffi::renet_vk_cmd_render_border_tile(
                        self.ctx,
                        &s,
                        color.r,
                        color.g,
                        color.b,
                        color.a,
                        *indices_offset,
                        *draw_num,
                        *buffer_container_index,
                        offset.x,
                        offset.y,
                        scale.x,
                        scale.y,
                    );
                }
                Command::RenderQuadLayer {
                    grouped,
                    state,
                    buffer_container_index,
                    quad_info,
                    quad_num,
                    quad_offset,
                } => {
                    let s = state_pod(state);
                    ffi::renet_vk_cmd_render_quad_layer(
                        self.ctx,
                        u8::from(*grouped),
                        &s,
                        *buffer_container_index,
                        quad_info.as_ptr().cast(),
                        *quad_num,
                        *quad_offset,
                    );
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
                    let s = state_pod(state);
                    ffi::renet_vk_cmd_render_text(
                        self.ctx,
                        &s,
                        *buffer_container_index,
                        *texture_size,
                        *text_texture_index,
                        *text_outline_texture_index,
                        *draw_num,
                        text_color.r,
                        text_color.g,
                        text_color.b,
                        text_color.a,
                        text_outline_color.r,
                        text_outline_color.g,
                        text_outline_color.b,
                        text_outline_color.a,
                    );
                }
                Command::RenderQuadContainer {
                    state,
                    buffer_container_index,
                    draw_num,
                    offset,
                } => {
                    let s = state_pod(state);
                    ffi::renet_vk_cmd_render_quad_container(
                        self.ctx,
                        &s,
                        *buffer_container_index,
                        *draw_num,
                        *offset,
                    );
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
                    let s = state_pod(state);
                    ffi::renet_vk_cmd_render_quad_container_ex(
                        self.ctx,
                        &s,
                        *buffer_container_index,
                        *rotation,
                        center.x,
                        center.y,
                        vertex_color.r,
                        vertex_color.g,
                        vertex_color.b,
                        vertex_color.a,
                        *draw_num,
                        *offset,
                    );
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
                    let s = state_pod(state);
                    ffi::renet_vk_cmd_render_quad_container_as_sprite_multiple(
                        self.ctx,
                        &s,
                        *buffer_container_index,
                        render_info.as_ptr().cast(),
                        center.x,
                        center.y,
                        vertex_color.r,
                        vertex_color.g,
                        vertex_color.b,
                        vertex_color.a,
                        *draw_num,
                        *draw_count,
                        *offset,
                    );
                }
                Command::Swap => ffi::renet_vk_cmd_swap(self.ctx),
                Command::MultiSampling {
                    requested_multi_sampling_count,
                    reply,
                } => {
                    let mut count = 0u32;
                    let mut ok = 0u8;
                    ffi::renet_vk_cmd_multisampling(
                        self.ctx,
                        *requested_multi_sampling_count,
                        &mut count,
                        &mut ok,
                    );
                    *reply.lock().unwrap_or_else(|e| e.into_inner()) = (count, ok != 0);
                }
                Command::VSync { vsync, ret_ok } => {
                    let mut ok = 0u8;
                    ffi::renet_vk_cmd_vsync(self.ctx, *vsync, &mut ok);
                    *ret_ok.lock().unwrap_or_else(|e| e.into_inner()) = ok != 0;
                }
                Command::TrySwapAndReadPixel { position, color, swapped } => {
                    let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                    let mut sw = 0u8;
                    ffi::renet_vk_cmd_read_pixel(
                        self.ctx,
                        position.x,
                        position.y,
                        &mut r,
                        &mut g,
                        &mut b,
                        &mut a,
                        &mut sw,
                    );
                    *color.lock().unwrap_or_else(|e| e.into_inner()) = ColorRgba::new(r, g, b, a);
                    *swapped.lock().unwrap_or_else(|e| e.into_inner()) = sw != 0;
                }
                Command::TrySwapAndScreenshot { image, swapped } => {
                    let (mut w, mut h) = (0usize, 0usize);
                    let mut fmt = 0i32;
                    let mut ptr = ptr::null();
                    let mut len = 0usize;
                    let mut sw = 0u8;
                    let has = ffi::renet_vk_cmd_screenshot(
                        self.ctx,
                        &mut w,
                        &mut h,
                        &mut fmt,
                        &mut ptr,
                        &mut len,
                        &mut sw,
                    );
                    *swapped.lock().unwrap_or_else(|e| e.into_inner()) = sw != 0;
                    if has != 0 && !ptr.is_null() {
                        let data = std::slice::from_raw_parts(ptr, len).to_vec();
                        let format = match fmt {
                            0 => renet_image::ImageFormat::Rgb,
                            2 => renet_image::ImageFormat::R,
                            3 => renet_image::ImageFormat::Ra,
                            _ => renet_image::ImageFormat::Rgba,
                        };
                        *image.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(renet_image::ImageInfo { width: w, height: h, format, data });
                    }
                }
                Command::UpdateViewport {
                    x,
                    y,
                    width,
                    height,
                    drawable_width,
                    drawable_height,
                    by_resize,
                } => {
                    ffi::renet_vk_cmd_update_viewport(
                        self.ctx,
                        *x,
                        *y,
                        *width,
                        *height,
                        *drawable_width,
                        *drawable_height,
                        u8::from(*by_resize),
                    );
                }
                Command::WindowCreateNtf { window_id } => {
                    ffi::renet_vk_cmd_window_create_ntf(self.ctx, *window_id);
                }
                Command::WindowDestroyNtf { window_id } => {
                    ffi::renet_vk_cmd_window_destroy_ntf(self.ctx, *window_id);
                }
            }
        }
    }

    pub fn presented_image_data(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        let (mut w, mut h) = (0u32, 0u32);
        let mut fmt = 0i32;
        let mut ptr = ptr::null();
        let mut len = 0usize;
        let ok = unsafe {
            ffi::renet_vk_presented_image(self.ctx, &mut w, &mut h, &mut fmt, &mut ptr, &mut len)
        };
        if ok == 0 || ptr.is_null() {
            return None;
        }
        let data = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
        Some((w, h, data))
    }

    pub fn caps(&self) -> BackendCaps {
        self.caps
    }

    pub fn gpus(&self) -> &GpuList {
        &self.gpus
    }

    pub fn memory_usage(&self) -> (u64, u64, u64, u64) {
        let (mut t, mut b, mut s, mut st) = (0, 0, 0, 0);
        unsafe { ffi::renet_vk_memory_usage(self.ctx, &mut t, &mut b, &mut s, &mut st) };
        (t, b, s, st)
    }

    pub fn vendor_string(&self) -> String {
        let (mut v, mut ver, mut r, mut e) = (ptr::null(), ptr::null(), ptr::null(), ptr::null());
        unsafe { ffi::renet_vk_strings(self.ctx, &mut v, &mut ver, &mut r, &mut e) };
        cstr_to_string(v)
    }

    pub fn version_string(&self) -> String {
        let (mut v, mut ver, mut r, mut e) = (ptr::null(), ptr::null(), ptr::null(), ptr::null());
        unsafe { ffi::renet_vk_strings(self.ctx, &mut v, &mut ver, &mut r, &mut e) };
        cstr_to_string(ver)
    }

    pub fn renderer_string(&self) -> String {
        let (mut v, mut ver, mut r, mut e) = (ptr::null(), ptr::null(), ptr::null(), ptr::null());
        unsafe { ffi::renet_vk_strings(self.ctx, &mut v, &mut ver, &mut r, &mut e) };
        cstr_to_string(r)
    }

    pub fn error_string(&self) -> Option<String> {
        let (mut v, mut ver, mut r, mut e) = (ptr::null(), ptr::null(), ptr::null(), ptr::null());
        unsafe { ffi::renet_vk_strings(self.ctx, &mut v, &mut ver, &mut r, &mut e) };
        if e.is_null() {
            None
        } else {
            Some(cstr_to_string(e))
        }
    }

    pub fn fatal_error(&self) -> String {
        cstr_to_string(unsafe { ffi::renet_vk_fatal_error(self.ctx) })
    }

    pub fn set_motion_blur(&mut self, enabled: bool, strength: i32) {
        unsafe { ffi::renet_vk_set_motion_blur(u8::from(enabled), strength) };
    }

    pub fn set_color_lut(&mut self, enabled: bool, version: u64, lut_rgba: &[u8]) {
        unsafe {
            ffi::renet_vk_set_color_lut(u8::from(enabled), version, lut_rgba.as_ptr(), lut_rgba.len())
        };
    }

    pub fn set_shockwaves(&mut self, aspect: f32, waves: &[[f32; 4]]) {
        unsafe { ffi::renet_vk_set_shockwaves(aspect, waves.as_ptr(), waves.len()) };
    }

    pub fn take_warnings(&mut self) -> Option<Vec<String>> {
        if self.warnings_taken {
            return None;
        }
        let count = unsafe { ffi::renet_vk_warnings_count(self.ctx) };
        if count == 0 {
            return None;
        }
        self.warnings_taken = true;
        let out = (0..count)
            .map(|i| cstr_to_string(unsafe { ffi::renet_vk_warning_at(self.ctx, i) }))
            .collect();
        Some(out)
    }

    fn refresh_gpu_list(&mut self) {
        let count = unsafe { ffi::renet_vk_gpus_count(self.ctx) };
        let mut gpus = Vec::with_capacity(count);
        for i in 0..count {
            let mut name = ptr::null();
            let mut ty = 4;
            unsafe { ffi::renet_vk_gpu_at(self.ctx, i, &mut name, &mut ty) };
            gpus.push(GpuInfo {
                name: cstr_to_string(name),
                gpu_type: to_gpu_type(ty),
            });
        }
        let mut auto_name = ptr::null();
        let mut auto_ty = 4;
        unsafe { ffi::renet_vk_auto_gpu(self.ctx, &mut auto_name, &mut auto_ty) };
        self.gpus = GpuList {
            gpus,
            auto_gpu: GpuInfo {
                name: cstr_to_string(auto_name),
                gpu_type: to_gpu_type(auto_ty),
            },
        };
    }
}

#[cfg(test)]
mod tests {
    use super::shaders_embed::lookup_shader;

    #[test]
    fn embedded_spirv_shaders_present_and_valid() {
        let required = [
            "shader/vulkan/prim.vert.spv",
            "shader/vulkan/prim.frag.spv",
            "shader/vulkan/color_lut.frag.spv",
            "shader/vulkan/prim_textured.vert.spv",
            "shader/vulkan/prim_textured.frag.spv",
            "shader/vulkan/prim3d.vert.spv",
            "shader/vulkan/prim3d.frag.spv",
            "shader/vulkan/prim3d_textured.vert.spv",
            "shader/vulkan/prim3d_textured.frag.spv",
            "shader/vulkan/text.vert.spv",
            "shader/vulkan/text.frag.spv",
            "shader/vulkan/primex.vert.spv",
            "shader/vulkan/primex.frag.spv",
            "shader/vulkan/primex_rotationless.vert.spv",
            "shader/vulkan/primex_rotationless.frag.spv",
            "shader/vulkan/primex_tex.vert.spv",
            "shader/vulkan/primex_tex.frag.spv",
            "shader/vulkan/primex_tex_rotationless.vert.spv",
            "shader/vulkan/primex_tex_rotationless.frag.spv",
            "shader/vulkan/spritemulti.vert.spv",
            "shader/vulkan/spritemulti.frag.spv",
            "shader/vulkan/spritemulti_push.vert.spv",
            "shader/vulkan/spritemulti_push.frag.spv",
            "shader/vulkan/tile.vert.spv",
            "shader/vulkan/tile.frag.spv",
            "shader/vulkan/tile_textured.vert.spv",
            "shader/vulkan/tile_textured.frag.spv",
            "shader/vulkan/tile_border.vert.spv",
            "shader/vulkan/tile_border.frag.spv",
            "shader/vulkan/tile_border_textured.vert.spv",
            "shader/vulkan/tile_border_textured.frag.spv",
            "shader/vulkan/quad.vert.spv",
            "shader/vulkan/quad.frag.spv",
            "shader/vulkan/quad_grouped.vert.spv",
            "shader/vulkan/quad_grouped.frag.spv",
            "shader/vulkan/quad_textured.vert.spv",
            "shader/vulkan/quad_textured.frag.spv",
            "shader/vulkan/quad_grouped_textured.vert.spv",
            "shader/vulkan/quad_grouped_textured.frag.spv",
        ];
        for path in required {
            let bytes = lookup_shader(path).unwrap_or_else(|| panic!("missing {path}"));
            assert!(bytes.len() >= 20, "{path} too small");
            let magic = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
            assert_eq!(magic, 0x0723_0203, "invalid SPIR-V magic in {path}");
        }
    }
}
