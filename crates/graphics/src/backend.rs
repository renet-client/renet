//! `IGraphicsBackend`: what the frontend needs from a backend (the window
//! and the GPU API behind it).

use crate::command::CommandBuffer;
use crate::graphics::VideoMode;

/// `IGraphicsBackend::INITFLAG_*`.
pub mod init_flag {
    pub const FULLSCREEN: i32 = 1 << 0;
    pub const VSYNC: i32 = 1 << 1;
    pub const RESIZABLE: i32 = 1 << 2;
    pub const BORDERLESS: i32 = 1 << 3;
    pub const DESKTOP_FULLSCREEN: i32 = 1 << 4;
}

/// `EGraphicsBackendErrorCodes`.
pub mod error_code {
    pub const NONE: i32 = 0;
    pub const GL_CONTEXT_FAILED: i32 = 1;
    pub const GL_VERSION_FAILED: i32 = 2;
    pub const GLEW_INIT_FAILED: i32 = 3;
    pub const SDL_INIT_FAILED: i32 = 4;
    pub const SDL_SCREEN_REQUEST_FAILED: i32 = 5;
    pub const SDL_SCREEN_INFO_REQUEST_FAILED: i32 = 6;
    pub const SDL_SCREEN_RESOLUTION_REQUEST_FAILED: i32 = 7;
    pub const SDL_WINDOW_CREATE_FAILED: i32 = 8;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GpuType {
    Discrete = 0,
    Integrated = 1,
    Virtual = 2,
    Cpu = 3,
    #[default]
    Invalid = 4,
}

/// `STWGraphicGpu::STWGraphicGpuItem`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GpuInfo {
    pub name: String,
    pub gpu_type: GpuType,
}

/// `STWGraphicGpu` / `TTwGraphicsGpuList`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GpuList {
    pub gpus: Vec<GpuInfo>,
    pub auto_gpu: GpuInfo,
}

/// The in/out parameters of `IGraphicsBackend::Init`. The `gfx_*` fields are
/// the config values, which the backend may change (for example to the
/// resolution or GL version it actually got).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackendInit {
    pub name: String,
    pub screen: i32,
    pub width: i32,
    pub height: i32,
    pub refresh_rate: i32,
    pub fsaa_samples: i32,
    pub flags: i32,
    pub gl_major: i32,
    pub gl_minor: i32,
    pub gl_patch: i32,
    pub backend_name: String,
    pub gpu_name: String,
    pub render_thread_count: i32,
    pub texture_lod_bias: i32,
    pub dbg_gfx: i32,
    /// Out: desktop size.
    pub desktop_width: i32,
    pub desktop_height: i32,
    /// Out: canvas (drawable) size.
    pub current_width: i32,
    pub current_height: i32,
}

/// What the backend can do, queried once after a successful init.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BackendCaps {
    pub use_triangles_as_quad: bool,
    pub tile_buffering: bool,
    pub quad_buffering: bool,
    pub text_buffering: bool,
    pub quad_container_buffering: bool,
    pub uses_2d_texture_arrays: bool,
    pub texture_arrays_support: bool,
}

/// A graphics backend (`IGraphicsBackend`). All methods are called from the
/// thread that owns the frontend.
pub trait Backend {
    /// `Init`; returns an `error_code`.
    fn init(&mut self, init: &mut BackendInit) -> i32;
    fn shutdown(&mut self) -> i32;

    fn texture_memory_usage(&self) -> u64;
    fn buffer_memory_usage(&self) -> u64;
    fn streamed_memory_usage(&self) -> u64;
    fn staging_memory_usage(&self) -> u64;

    #[allow(clippy::too_many_arguments)]
    fn video_modes(
        &mut self,
        max_modes: usize,
        hidpi_scale: f32,
        max_window_width: i32,
        max_window_height: i32,
        screen: i32,
    ) -> Vec<VideoMode>;
    fn current_video_mode(
        &mut self,
        hidpi_scale: f32,
        max_window_width: i32,
        max_window_height: i32,
        screen: i32,
    ) -> VideoMode;

    fn num_screens(&self) -> i32;
    fn screen_name(&self, screen: i32) -> String;

    fn minimize(&mut self);
    fn set_window_params(&mut self, fullscreen_mode: i32, is_borderless: bool);
    /// `SetWindowScreen`; updates `desktop_size` on success.
    fn set_window_screen(
        &mut self,
        index: i32,
        move_to_center: bool,
        desktop_size: &mut (i32, i32),
    ) -> bool;
    fn update_display_mode(&mut self, index: i32, desktop_size: &mut (i32, i32)) -> bool;
    fn window_screen(&mut self) -> i32;
    fn window_active(&mut self) -> i32;
    fn window_open(&mut self) -> i32;
    fn set_window_grab(&mut self, grab: bool);
    /// `ResizeWindow`: true if the video mode changed.
    fn resize_window(&mut self, w: i32, h: i32, refresh_rate: i32) -> bool;
    fn viewport_size(&mut self) -> (i32, i32);
    /// `GetDisplayCutoutInsets`: (left, right), zero except on iOS.
    fn display_cutout_insets(&mut self) -> (i32, i32);
    fn notify_window(&mut self);
    fn notify_desktop(&mut self, _title: &str, _message: &str) {}
    fn set_motion_blur(&mut self, _enabled: bool, _strength: i32) {}
    fn set_color_lut(&mut self, _enabled: bool, _version: u64, _lut_rgba: &[u8]) {}
    fn set_shockwaves(&mut self, _aspect: f32, _waves: &[[f32; 4]]) {}
    fn is_screen_keyboard_shown(&mut self) -> bool;

    fn window_destroy_ntf(&mut self, window_id: u32);
    fn window_create_ntf(&mut self, window_id: u32);

    /// `RunBuffer`: process (or queue) the commands. The backend takes the
    /// commands out; the frontend resets the buffer afterwards.
    fn run_buffer(&mut self, buffer: &mut CommandBuffer);
    fn is_idle(&self) -> bool;
    fn wait_for_idle(&mut self);

    fn is_config_modern_api(&self) -> bool {
        false
    }
    /// Valid after a successful `init`.
    fn caps(&self) -> BackendCaps;
    /// `GetErrorString`: an error to show as a warning, if any.
    fn error_string(&self) -> Option<String> {
        None
    }

    fn vendor_string(&self) -> String;
    fn version_string(&self) -> String;
    fn renderer_string(&self) -> String;
    fn fatal_error(&self) -> String;
    fn gpus(&self) -> GpuList {
        GpuList::default()
    }
    /// `GetWarning`: pending backend warnings.
    fn take_warnings(&mut self) -> Option<Vec<String>>;
    /// `GetReadPresentedImageDataFuncUnsafe()()`: the presented canvas as
    /// RGBA, top row first, for the video recorder.
    fn read_presented_image_data(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
}
