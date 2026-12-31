//! [`renet_graphics::Backend`] over an externally created OpenGL context:
//! what `CGraphicsBackend_SDL_GL` and `CCommandProcessor_SDL_GL` do for the
//! OpenGL 3.3 fragment, with the window system part behind [`Window`].
//!
//! Commands run synchronously in [`Backend::run_buffer`]; the original runs
//! them on a render thread (`CGraphicsBackend_Threaded`).

use renet_graphics::backend::error_code;
use renet_graphics::command::{Command, CommandBuffer};
use renet_graphics::{Backend, BackendCaps, BackendInit, Storage, VideoMode};

use crate::processor::{Capabilities, Gl3Processor, InitParams, PresentedImage, RunCommandResult};
use crate::version::{BackendType, glew_version, is_version_supported_glew, parse_version_string};

fn detect_context_version(backend: BackendType, gl_version: &str) -> Option<(i32, i32, i32)> {
    // Reject missing/invalid GL_VERSION (< 1.1) via glew_version, then read the
    // actual context version so Windows OpenGL 3.3..4.4 is not collapsed to 3.0.
    glew_version(backend, gl_version)?;
    Some(parse_version_string(backend, gl_version))
}

/// The `g_Config` values the OpenGL backend reads (besides the GL version,
/// which comes with [`BackendInit`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlConfig {
    /// `gfx_gl_texture_lod_bias`.
    pub gfx_gl_texture_lod_bias: i32,
    /// `gfx_driver_is_blocked` (written back by init).
    pub gfx_driver_is_blocked: i32,
    /// `dbg_gfx`.
    pub dbg_gfx: i32,
}

impl Default for GlConfig {
    fn default() -> Self {
        GlConfig {
            gfx_gl_texture_lod_bias: -500,
            gfx_driver_is_blocked: 0,
            dbg_gfx: 0,
        }
    }
}

/// The window and context the backend draws into (the `SDL_Window` and
/// `SDL_GLContext` side of `CGraphicsBackend_SDL_GL` and
/// `CCommandProcessorFragment_SDL`). Methods without a default are what the
/// command processing needs; the rest answer the frontend's window queries
/// for a single fixed window.
pub trait Window {
    /// `SDL_GL_SwapWindow`.
    fn swap(&mut self);
    /// `SDL_GL_SetSwapInterval(Interval) == 0`.
    fn set_swap_interval(&mut self, interval: i32) -> bool;
    /// `SDL_GL_GetDrawableSize`: the canvas size in pixels.
    fn drawable_size(&self) -> (i32, i32);
    /// `SDL_GetWindowSize`.
    fn window_size(&self) -> (i32, i32) {
        self.drawable_size()
    }
    /// The desktop size reported at init.
    fn desktop_size(&self) -> (i32, i32) {
        self.drawable_size()
    }

    fn video_modes(
        &mut self,
        _max: usize,
        _hidpi_scale: f32,
        _max_w: i32,
        _max_h: i32,
        _screen: i32,
    ) -> Vec<VideoMode> {
        Vec::new()
    }
    fn current_video_mode(
        &mut self,
        _hidpi_scale: f32,
        _max_w: i32,
        _max_h: i32,
        _screen: i32,
    ) -> VideoMode {
        let (canvas_width, canvas_height) = self.drawable_size();
        let (window_width, window_height) = self.window_size();
        VideoMode {
            canvas_width,
            canvas_height,
            window_width,
            window_height,
            refresh_rate: 60,
        }
    }
    fn num_screens(&self) -> i32 {
        1
    }
    fn screen_name(&self, _screen: i32) -> String {
        String::new()
    }
    fn minimize(&mut self) {}
    fn set_window_params(&mut self, _fullscreen_mode: i32, _is_borderless: bool) {}
    fn set_window_screen(
        &mut self,
        _index: i32,
        _move_to_center: bool,
        _desktop_size: &mut (i32, i32),
    ) -> bool {
        false
    }
    fn update_display_mode(&mut self, _index: i32, _desktop_size: &mut (i32, i32)) -> bool {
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
    fn set_window_grab(&mut self, _grab: bool) {}
    fn resize_window(&mut self, _w: i32, _h: i32, _refresh_rate: i32) -> bool {
        false
    }
    fn display_cutout_insets(&mut self) -> (i32, i32) {
        (0, 0)
    }
    fn notify_window(&mut self) {}
    fn is_screen_keyboard_shown(&mut self) -> bool {
        false
    }
}

/// The OpenGL 3.3 backend over a [`glow::Context`] and a [`Window`].
pub struct GlBackend<W: Window> {
    processor: Gl3Processor,
    window: W,
    storage: Box<dyn Storage>,
    config: GlConfig,
    initialized: bool,
    caps: Capabilities,
    vendor: String,
    version: String,
    renderer: String,
    error_string: Option<String>,
}

impl<W: Window> GlBackend<W> {
    /// # Safety
    /// The context `gl` was loaded for must be current on the calling thread
    /// whenever a method of the backend is called, for as long as it lives.
    pub unsafe fn new(
        gl: glow::Context,
        window: W,
        storage: Box<dyn Storage>,
        config: GlConfig,
    ) -> Self {
        GlBackend {
            // SAFETY: the caller upholds the processor's contract.
            processor: unsafe { Gl3Processor::new(gl) },
            window,
            storage,
            config,
            initialized: false,
            caps: Capabilities::default(),
            vendor: String::new(),
            version: String::new(),
            renderer: String::new(),
            error_string: None,
        }
    }

    /// Takes the backend apart (the GL objects must already be shut down).
    pub fn into_parts(self) -> (W, Box<dyn Storage>) {
        (self.window, self.storage)
    }

    pub fn window(&self) -> &W {
        &self.window
    }

    pub fn window_mut(&mut self) -> &mut W {
        &mut self.window
    }

    pub fn processor(&mut self) -> &mut Gl3Processor {
        &mut self.processor
    }

    /// The config values, with `gfx_driver_is_blocked` as init left it.
    pub fn config(&self) -> &GlConfig {
        &self.config
    }

    /// `SBackendCapabilities` as the last init computed them.
    pub fn capabilities(&self) -> &Capabilities {
        &self.caps
    }

    /// `GetReadPresentedImageDataFuncUnsafe()()`.
    pub fn presented_image_data(&mut self) -> Option<PresentedImage> {
        self.processor.presented_image_data()
    }

    /// `CCommandProcessor_SDL_GL::RunBuffer` for one command: the GL
    /// fragment first, then the window fragment, then the general one.
    fn run_command(&mut self, cmd: &Command) {
        if self.processor.run_command(cmd) == RunCommandResult::Handled {
            return;
        }
        match cmd {
            Command::Swap => self.window.swap(),
            Command::VSync { vsync, ret_ok } => {
                *ret_ok.lock().unwrap_or_else(|e| e.into_inner()) =
                    self.window.set_swap_interval(*vsync);
            }
            // CCommandProcessorFragment_SDL ignores these on desktop
            Command::MultiSampling { .. }
            | Command::WindowCreateNtf { .. }
            | Command::WindowDestroyNtf { .. } => {}
            Command::Signal(semaphore) => semaphore.signal(),
            other => panic!("Unknown graphics command {other:?}"),
        }
    }
}

impl<W: Window> Backend for GlBackend<W> {
    /// The OpenGL part of `CGraphicsBackend_SDL_GL::Init`: checks the
    /// requested version against the context, runs `SCommand_Init` and sets
    /// the viewport. Only the GL 3.3 (and 4.x) fragment is available.
    fn init(&mut self, init: &mut BackendInit) -> i32 {
        let backend = BackendType::OpenGl;
        // SAFETY: the context is current (the backend's contract).
        let gl_version =
            unsafe { glow::HasContext::get_parameter_string(self.processor.gl(), glow::VERSION) };
        let Some(glew) = detect_context_version(backend, &gl_version) else {
            log::error!(target: "gfx", "Unable to init glew (glewContextInit): Missing GL version");
            return error_code::GLEW_INIT_FAILED;
        };
        let requested = (init.gl_major, init.gl_minor, init.gl_patch);
        (init.current_width, init.current_height) = self.window.drawable_size();
        (init.width, init.height) = self.window.window_size();
        (init.desktop_width, init.desktop_height) = self.window.desktop_size();

        let version_error = is_version_supported_glew(backend, requested, glew);
        self.window.set_swap_interval(
            if init.flags & renet_graphics::backend::init_flag::VSYNC != 0 {
                1
            } else {
                0
            },
        );
        if version_error != 0 {
            // try the version glew supports
            (init.gl_major, init.gl_minor, init.gl_patch) = glew;
            return error_code::GL_VERSION_FAILED;
        }
        if !(requested.0 == 3 && requested.1 == 3 || requested.0 >= 4) {
            log::error!(target: "gfx", "OpenGL {}.{}.{} is not available, only 3.3 and newer", requested.0, requested.1, requested.2);
            return error_code::GL_VERSION_FAILED;
        }

        // a fresh fragment per init
        self.processor.reset();
        let params = InitParams {
            storage: &*self.storage,
            requested_backend: backend,
            requested_version: requested,
            glew_version: glew,
            texture_lod_bias: self.config.gfx_gl_texture_lod_bias,
            dbg_gfx: self.config.dbg_gfx,
        };
        let outcome = self.processor.init(
            &params,
            &mut self.caps,
            &mut self.config.gfx_driver_is_blocked,
        );
        self.vendor = outcome.vendor;
        self.version = outcome.version;
        self.renderer = outcome.renderer;
        if outcome.init_error != 0 {
            if outcome.init_error != -2 {
                self.processor.shutdown();
            }
            if outcome.init_error == -2 {
                (init.gl_major, init.gl_minor, init.gl_patch) = (
                    self.caps.context_major,
                    self.caps.context_minor,
                    self.caps.context_patch,
                );
            }
            if let Some(err) = outcome.error_string {
                self.error_string = Some(err.to_owned());
            }
            return error_code::GL_VERSION_FAILED;
        }

        let (w, h) = (init.current_width, init.current_height);
        self.run_command(&Command::UpdateViewport {
            x: 0,
            y: 0,
            width: w,
            height: h,
            drawable_width: w,
            drawable_height: h,
            by_resize: true,
        });
        self.initialized = true;
        error_code::NONE
    }

    fn shutdown(&mut self) -> i32 {
        if self.initialized {
            self.processor.shutdown();
            self.initialized = false;
        }
        0
    }

    fn texture_memory_usage(&self) -> u64 {
        self.processor_ref().texture_memory_usage()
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

    fn video_modes(
        &mut self,
        max_modes: usize,
        hidpi_scale: f32,
        max_window_width: i32,
        max_window_height: i32,
        screen: i32,
    ) -> Vec<VideoMode> {
        self.window.video_modes(
            max_modes,
            hidpi_scale,
            max_window_width,
            max_window_height,
            screen,
        )
    }
    fn current_video_mode(
        &mut self,
        hidpi_scale: f32,
        max_window_width: i32,
        max_window_height: i32,
        screen: i32,
    ) -> VideoMode {
        self.window
            .current_video_mode(hidpi_scale, max_window_width, max_window_height, screen)
    }
    fn num_screens(&self) -> i32 {
        self.window.num_screens()
    }
    fn screen_name(&self, screen: i32) -> String {
        self.window.screen_name(screen)
    }
    fn minimize(&mut self) {
        self.window.minimize();
    }
    fn set_window_params(&mut self, fullscreen_mode: i32, is_borderless: bool) {
        self.window
            .set_window_params(fullscreen_mode, is_borderless);
    }
    fn set_window_screen(
        &mut self,
        index: i32,
        move_to_center: bool,
        desktop_size: &mut (i32, i32),
    ) -> bool {
        self.window
            .set_window_screen(index, move_to_center, desktop_size)
    }
    fn update_display_mode(&mut self, index: i32, desktop_size: &mut (i32, i32)) -> bool {
        self.window.update_display_mode(index, desktop_size)
    }
    fn window_screen(&mut self) -> i32 {
        self.window.window_screen()
    }
    fn window_active(&mut self) -> i32 {
        self.window.window_active()
    }
    fn window_open(&mut self) -> i32 {
        self.window.window_open()
    }
    fn set_window_grab(&mut self, grab: bool) {
        self.window.set_window_grab(grab);
    }
    fn resize_window(&mut self, w: i32, h: i32, refresh_rate: i32) -> bool {
        self.window.resize_window(w, h, refresh_rate)
    }
    fn viewport_size(&mut self) -> (i32, i32) {
        self.window.drawable_size()
    }
    fn display_cutout_insets(&mut self) -> (i32, i32) {
        self.window.display_cutout_insets()
    }
    fn notify_window(&mut self) {
        self.window.notify_window();
    }
    fn is_screen_keyboard_shown(&mut self) -> bool {
        self.window.is_screen_keyboard_shown()
    }

    fn window_destroy_ntf(&mut self, window_id: u32) {
        self.run_command(&Command::WindowDestroyNtf { window_id });
    }
    fn window_create_ntf(&mut self, window_id: u32) {
        self.run_command(&Command::WindowCreateNtf { window_id });
    }

    fn run_buffer(&mut self, buffer: &mut CommandBuffer) {
        for cmd in std::mem::take(&mut buffer.commands) {
            self.run_command(&cmd);
        }
    }
    fn is_idle(&self) -> bool {
        true
    }
    fn wait_for_idle(&mut self) {}

    fn caps(&self) -> BackendCaps {
        let c = &self.caps;
        BackendCaps {
            use_triangles_as_quad: c.triangles_as_quads,
            tile_buffering: c.tile_buffering,
            quad_buffering: c.quad_buffering,
            text_buffering: c.text_buffering,
            quad_container_buffering: c.quad_container_buffering,
            uses_2d_texture_arrays: c.textures_2d_array,
            texture_arrays_support: c.textures_2d_array || c.textures_3d,
        }
    }
    fn error_string(&self) -> Option<String> {
        self.error_string.clone()
    }

    fn vendor_string(&self) -> String {
        self.vendor.clone()
    }
    fn version_string(&self) -> String {
        self.version.clone()
    }
    fn renderer_string(&self) -> String {
        self.renderer.clone()
    }
    fn fatal_error(&self) -> String {
        String::new()
    }
    fn take_warnings(&mut self) -> Option<Vec<String>> {
        None
    }
}

impl<W: Window> GlBackend<W> {
    fn processor_ref(&self) -> &Gl3Processor {
        &self.processor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_version_supports_3_3_through_4_4_on_all_platforms() {
        for ver in ["3.3.0 - Build 10.18", "4.0.0", "4.3.0 NVIDIA", "4.4.0", "4.6.0"] {
            let detected = detect_context_version(BackendType::OpenGl, ver).unwrap();
            assert_eq!(
                is_version_supported_glew(BackendType::OpenGl, (3, 3, 0), detected),
                0,
                "failed for {ver}: {detected:?}"
            );
        }
        let low = detect_context_version(BackendType::OpenGl, "3.2.0").unwrap();
        assert_eq!(is_version_supported_glew(BackendType::OpenGl, (3, 3, 0), low), -1);
        assert_eq!(detect_context_version(BackendType::OpenGl, "1.0"), None);
        assert_eq!(detect_context_version(BackendType::OpenGl, "nodot"), None);
    }
}
