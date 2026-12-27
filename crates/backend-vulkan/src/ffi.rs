use std::os::raw::{c_char, c_void};

#[repr(C)]
pub struct VkShimContext {
    _private: [u8; 0],
}

#[repr(C)]
pub struct VkStatePod {
    pub blend_mode: u32,
    pub wrap_mode: u32,
    pub texture: i32,
    pub tl_x: f32,
    pub tl_y: f32,
    pub br_x: f32,
    pub br_y: f32,
    pub clip_enable: u8,
    pub clip_x: i32,
    pub clip_y: i32,
    pub clip_w: i32,
    pub clip_h: i32,
}

#[repr(C)]
pub struct VkBufferAttributePod {
    pub data_type_count: i32,
    pub ty: u32,
    pub normalized: u8,
    pub offset: usize,
    pub func_type: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct VkCapsPod {
    pub use_triangles_as_quad: u8,
    pub tile_buffering: u8,
    pub quad_buffering: u8,
    pub text_buffering: u8,
    pub quad_container_buffering: u8,
    pub uses_2d_texture_arrays: u8,
    pub texture_arrays_support: u8,
    pub context_major: i32,
    pub context_minor: i32,
    pub context_patch: i32,
}

unsafe extern "C" {
    pub fn renet_vk_create() -> *mut VkShimContext;
    pub fn renet_vk_destroy(ctx: *mut VkShimContext);

    pub fn renet_vk_pre_init(
        ctx: *mut VkShimContext,
        window: *mut c_void,
        width: u32,
        height: u32,
        gpu_name: *const c_char,
        dbg_gfx: i32,
        render_threads: i32,
    ) -> i32;

    pub fn renet_vk_init(
        ctx: *mut VkShimContext,
        window: *mut c_void,
        width: u32,
        height: u32,
        texture_lod_bias: i32,
        fsaa_samples: i32,
        dbg_gfx: i32,
        vsync: i32,
        caps_out: *mut VkCapsPod,
        init_error_out: *mut i32,
    ) -> i32;

    pub fn renet_vk_shutdown(ctx: *mut VkShimContext);

    pub fn renet_vk_start_commands(
        ctx: *mut VkShimContext,
        command_count: usize,
        estimated_render_calls: usize,
    );
    pub fn renet_vk_end_commands(ctx: *mut VkShimContext);

    pub fn renet_vk_cmd_texture_create(
        ctx: *mut VkShimContext,
        slot: i32,
        width: usize,
        height: usize,
        flags: i32,
        data: *const u8,
        data_len: usize,
    );
    pub fn renet_vk_cmd_texture_destroy(ctx: *mut VkShimContext, slot: i32);
    pub fn renet_vk_cmd_text_textures_create(
        ctx: *mut VkShimContext,
        slot: i32,
        slot_outline: i32,
        width: usize,
        height: usize,
        text_data: *const u8,
        text_len: usize,
        outline_data: *const u8,
        outline_len: usize,
    );
    pub fn renet_vk_cmd_text_textures_destroy(
        ctx: *mut VkShimContext,
        slot: i32,
        slot_outline: i32,
    );
    pub fn renet_vk_cmd_text_texture_update(
        ctx: *mut VkShimContext,
        slot: i32,
        x: i32,
        y: i32,
        width: usize,
        height: usize,
        data: *const u8,
        data_len: usize,
    );
    pub fn renet_vk_cmd_clear(
        ctx: *mut VkShimContext,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        force_clear: u8,
    );
    pub fn renet_vk_cmd_render(
        ctx: *mut VkShimContext,
        state: *const VkStatePod,
        prim_type: u32,
        prim_count: usize,
        vertices: *const c_void,
    );
    pub fn renet_vk_cmd_render_tex3d(
        ctx: *mut VkShimContext,
        state: *const VkStatePod,
        prim_type: u32,
        prim_count: usize,
        vertices: *const c_void,
    );
    pub fn renet_vk_cmd_create_buffer_object(
        ctx: *mut VkShimContext,
        buffer_index: i32,
        upload_data: *const c_void,
        data_size: usize,
        flags: i32,
    );
    pub fn renet_vk_cmd_recreate_buffer_object(
        ctx: *mut VkShimContext,
        buffer_index: i32,
        upload_data: *const c_void,
        data_size: usize,
        flags: i32,
    );
    pub fn renet_vk_cmd_update_buffer_object(
        ctx: *mut VkShimContext,
        buffer_index: i32,
        offset: usize,
        upload_data: *const c_void,
        data_size: usize,
    );
    pub fn renet_vk_cmd_copy_buffer_object(
        ctx: *mut VkShimContext,
        write_buffer_index: i32,
        read_buffer_index: i32,
        read_offset: usize,
        write_offset: usize,
        copy_size: usize,
    );
    pub fn renet_vk_cmd_delete_buffer_object(ctx: *mut VkShimContext, buffer_index: i32);
    pub fn renet_vk_cmd_create_buffer_container(
        ctx: *mut VkShimContext,
        buffer_container_index: i32,
        stride: i32,
        vert_buffer_binding_index: i32,
        attrs: *const VkBufferAttributePod,
        attr_count: usize,
    );
    pub fn renet_vk_cmd_update_buffer_container(
        ctx: *mut VkShimContext,
        buffer_container_index: i32,
        stride: i32,
        vert_buffer_binding_index: i32,
        attrs: *const VkBufferAttributePod,
        attr_count: usize,
    );
    pub fn renet_vk_cmd_delete_buffer_container(
        ctx: *mut VkShimContext,
        buffer_container_index: i32,
        destroy_all_bo: u8,
    );
    pub fn renet_vk_cmd_indices_required_num_notify(
        ctx: *mut VkShimContext,
        required_indices_num: u32,
    );
    pub fn renet_vk_cmd_render_tile_layer(
        ctx: *mut VkShimContext,
        state: *const VkStatePod,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        indices_offsets: *const usize,
        draw_count: *const u32,
        count_len: usize,
        indices_draw_num: i32,
        buffer_container_index: i32,
    );
    pub fn renet_vk_cmd_render_border_tile(
        ctx: *mut VkShimContext,
        state: *const VkStatePod,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        indices_offset: usize,
        draw_num: u32,
        buffer_container_index: i32,
        offset_x: f32,
        offset_y: f32,
        scale_x: f32,
        scale_y: f32,
    );
    pub fn renet_vk_cmd_render_quad_layer(
        ctx: *mut VkShimContext,
        grouped: u8,
        state: *const VkStatePod,
        buffer_container_index: i32,
        quad_info: *const c_void,
        quad_num: usize,
        quad_offset: i32,
    );
    pub fn renet_vk_cmd_render_text(
        ctx: *mut VkShimContext,
        state: *const VkStatePod,
        buffer_container_index: i32,
        texture_size: i32,
        text_texture_index: i32,
        text_outline_texture_index: i32,
        draw_num: i32,
        text_r: f32,
        text_g: f32,
        text_b: f32,
        text_a: f32,
        outline_r: f32,
        outline_g: f32,
        outline_b: f32,
        outline_a: f32,
    );
    pub fn renet_vk_cmd_render_quad_container(
        ctx: *mut VkShimContext,
        state: *const VkStatePod,
        buffer_container_index: i32,
        draw_num: u32,
        offset: usize,
    );
    pub fn renet_vk_cmd_render_quad_container_ex(
        ctx: *mut VkShimContext,
        state: *const VkStatePod,
        buffer_container_index: i32,
        rotation: f32,
        center_x: f32,
        center_y: f32,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        draw_num: u32,
        offset: usize,
    );
    pub fn renet_vk_cmd_render_quad_container_as_sprite_multiple(
        ctx: *mut VkShimContext,
        state: *const VkStatePod,
        buffer_container_index: i32,
        render_info: *const c_void,
        center_x: f32,
        center_y: f32,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        draw_num: u32,
        draw_count: u32,
        offset: usize,
    );
    pub fn renet_vk_cmd_swap(ctx: *mut VkShimContext);
    pub fn renet_vk_set_motion_blur(enabled: u8, strength: i32);
    pub fn renet_vk_set_color_lut(enabled: u8, version: u64, data: *const u8, len: usize);
    pub fn renet_vk_set_shockwaves(aspect: f32, waves: *const [f32; 4], count: usize);
    pub fn renet_vk_cmd_multisampling(
        ctx: *mut VkShimContext,
        requested_count: u32,
        ret_count: *mut u32,
        ret_ok: *mut u8,
    );
    pub fn renet_vk_cmd_vsync(ctx: *mut VkShimContext, vsync: i32, ret_ok: *mut u8);
    pub fn renet_vk_cmd_read_pixel(
        ctx: *mut VkShimContext,
        x: i32,
        y: i32,
        r: *mut f32,
        g: *mut f32,
        b: *mut f32,
        a: *mut f32,
        swapped: *mut u8,
    );
    pub fn renet_vk_cmd_screenshot(
        ctx: *mut VkShimContext,
        width: *mut usize,
        height: *mut usize,
        format: *mut i32,
        data: *mut *const u8,
        data_len: *mut usize,
        swapped: *mut u8,
    ) -> u8;
    pub fn renet_vk_cmd_update_viewport(
        ctx: *mut VkShimContext,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        drawable_width: i32,
        drawable_height: i32,
        by_resize: u8,
    );
    pub fn renet_vk_cmd_window_create_ntf(ctx: *mut VkShimContext, window_id: u32);
    pub fn renet_vk_cmd_window_destroy_ntf(ctx: *mut VkShimContext, window_id: u32);

    pub fn renet_vk_presented_image(
        ctx: *mut VkShimContext,
        width: *mut u32,
        height: *mut u32,
        format: *mut i32,
        data: *mut *const u8,
        data_len: *mut usize,
    ) -> u8;
    pub fn renet_vk_memory_usage(
        ctx: *const VkShimContext,
        tex: *mut u64,
        buf: *mut u64,
        stream: *mut u64,
        staging: *mut u64,
    );
    pub fn renet_vk_strings(
        ctx: *const VkShimContext,
        vendor: *mut *const c_char,
        version: *mut *const c_char,
        renderer: *mut *const c_char,
        error: *mut *const c_char,
    );
    pub fn renet_vk_fatal_error(ctx: *const VkShimContext) -> *const c_char;
    pub fn renet_vk_warnings_count(ctx: *const VkShimContext) -> usize;
    pub fn renet_vk_warning_at(ctx: *const VkShimContext, index: usize) -> *const c_char;
    pub fn renet_vk_gpus_count(ctx: *const VkShimContext) -> usize;
    pub fn renet_vk_gpu_at(
        ctx: *const VkShimContext,
        index: usize,
        name: *mut *const c_char,
        gpu_type: *mut i32,
    );
    pub fn renet_vk_auto_gpu(
        ctx: *const VkShimContext,
        name: *mut *const c_char,
        gpu_type: *mut i32,
    );
}
