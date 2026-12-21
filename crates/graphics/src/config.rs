//! The `g_Config` variables the graphics frontend reads and writes
//! (`engine/shared/config_variables.h`, Linux x86-64 defaults).

/// Graphics settings (`gfx_*`, plus `debug`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GfxConfig {
    pub gfx_screen: i32,
    pub gfx_screen_width: i32,
    pub gfx_screen_height: i32,
    pub gfx_screen_refresh_rate: i32,
    pub gfx_borderless: i32,
    pub gfx_fullscreen: i32,
    pub gfx_vsync: i32,
    pub gfx_display_all_video_modes: i32,
    pub gfx_fsaa_samples: i32,
    pub gfx_quad_as_triangle: i32,
    pub gfx_gl_major: i32,
    pub gfx_gl_minor: i32,
    pub gfx_gl_patch: i32,
    pub gfx_backend: String,
    pub gfx_gpu_name: String,
    pub gfx_render_thread_count: i32,
    pub gfx_gl_texture_lod_bias: i32,
    pub dbg_gfx: i32,
    pub debug: i32,
}

impl Default for GfxConfig {
    fn default() -> Self {
        GfxConfig {
            gfx_screen: 0,
            gfx_screen_width: 0,
            gfx_screen_height: 0,
            gfx_screen_refresh_rate: 0,
            gfx_borderless: 0,
            gfx_fullscreen: 1,
            gfx_vsync: 0,
            gfx_display_all_video_modes: 0,
            gfx_fsaa_samples: 0,
            gfx_quad_as_triangle: 0,
            gfx_gl_major: 1,
            gfx_gl_minor: 1,
            gfx_gl_patch: 0,
            gfx_backend: "Vulkan".to_owned(),
            gfx_gpu_name: "auto".to_owned(),
            gfx_render_thread_count: 3,
            gfx_gl_texture_lod_bias: -500,
            dbg_gfx: 0,
            debug: 0,
        }
    }
}
