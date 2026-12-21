//! The headless build: the graphics backend of DDNet's `HEADLESS_CLIENT`
//! (`CGraphicsBackend_SDL_GL` with `CCommandProcessorFragment_Null`: an
//! 800x600 "context" without a window, commands are dropped) and the
//! adapters that let the engine client and the game client share one
//! graphics frontend and one sound device.

use std::cell::RefCell;
use std::rc::Rc;

use renet_client::{EngineGraphics, EngineSound};
use renet_graphics::backend::{BackendCaps, BackendInit};
use renet_graphics::command::CommandBuffer;
use renet_graphics::{Backend, Graphics, VideoMode};

/// The headless backend.
#[derive(Debug, Default)]
pub struct NullBackend;

impl Backend for NullBackend {
    fn init(&mut self, init: &mut BackendInit) -> i32 {
        init.gl_major = 0;
        init.gl_minor = 0;
        init.gl_patch = 0;
        init.screen = 0;
        init.width = 800;
        init.desktop_width = 800;
        init.current_width = 800;
        init.height = 600;
        init.desktop_height = 600;
        init.current_height = 600;
        init.refresh_rate = 60;
        init.fsaa_samples = 0;
        renet_client::logger::info("gfx", "Created headless context");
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
        VideoMode {
            canvas_width: 800,
            canvas_height: 600,
            window_width: 800,
            window_height: 600,
            refresh_rate: 60,
        }
    }
    fn num_screens(&self) -> i32 {
        1
    }
    fn screen_name(&self, _screen: i32) -> String {
        "headless".to_owned()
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
        0
    }
    fn window_open(&mut self) -> i32 {
        0
    }
    fn set_window_grab(&mut self, _grab: bool) {}
    fn resize_window(&mut self, _: i32, _: i32, _: i32) -> bool {
        false
    }
    fn viewport_size(&mut self) -> (i32, i32) {
        (800, 600)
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
        buffer.commands.clear();
    }
    fn is_idle(&self) -> bool {
        true
    }
    fn wait_for_idle(&mut self) {}
    fn caps(&self) -> BackendCaps {
        BackendCaps::default()
    }
    fn vendor_string(&self) -> String {
        String::new()
    }
    fn version_string(&self) -> String {
        String::new()
    }
    fn renderer_string(&self) -> String {
        String::new()
    }
    fn fatal_error(&self) -> String {
        String::new()
    }
    fn take_warnings(&mut self) -> Option<Vec<String>> {
        None
    }
}

/// The graphics frontend as the engine's `IEngineGraphics`, with the text
/// renderer for the debug graphs once the game client has made it.
pub struct SharedGraphics {
    pub graphics: Rc<RefCell<Graphics>>,
    pub text: Rc<RefCell<Option<Rc<RefCell<renet_text::TextRender>>>>>,
    /// `m_DebugFont` (`LoadDebugFont`, loaded on first use).
    debug_font: Option<renet_graphics::TextureHandle>,
    batch: Box<renet_graphics::LineItemBatch>,
    /// The frontend's `gfx_*` values at the last [`EngineGraphics::sync_config`].
    synced: Option<renet_graphics::GfxConfig>,
}

impl SharedGraphics {
    pub fn new(
        graphics: Rc<RefCell<Graphics>>,
        text: Rc<RefCell<Option<Rc<RefCell<renet_text::TextRender>>>>>,
    ) -> Self {
        SharedGraphics {
            graphics,
            text,
            debug_font: None,
            batch: Box::default(),
            synced: None,
        }
    }
}

fn rgba(c: renet_console::ColorRGBA) -> renet_graphics::ColorRgba {
    renet_graphics::ColorRgba::new(c.x, c.y, c.z, c.a)
}

fn line(l: [f32; 4]) -> renet_graphics::LineItem {
    renet_graphics::LineItem {
        x0: l[0],
        y0: l[1],
        x1: l[2],
        y1: l[3],
    }
}

impl renet_client::GraphCanvas for SharedGraphics {
    fn texture_clear(&mut self) {
        self.graphics.borrow_mut().texture_clear();
    }
    fn quads_begin(&mut self) {
        self.graphics.borrow_mut().quads_begin();
    }
    fn quads_end(&mut self) {
        self.graphics.borrow_mut().quads_end();
    }
    fn set_color(&mut self, color: renet_console::ColorRGBA) {
        self.graphics.borrow_mut().set_color(rgba(color));
    }
    fn set_color2(&mut self, top: renet_console::ColorRGBA, bottom: renet_console::ColorRGBA) {
        self.graphics
            .borrow_mut()
            .set_color2(rgba(top), rgba(bottom));
    }
    fn quads_draw_tl(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.graphics
            .borrow_mut()
            .quads_draw_tl(&[renet_graphics::QuadItem::new(x, y, w, h)]);
    }
    fn lines_begin(&mut self) {
        self.graphics.borrow_mut().lines_begin();
    }
    fn lines_end(&mut self) {
        self.graphics.borrow_mut().lines_end();
    }
    fn lines_draw(&mut self, lines: &[[f32; 4]]) {
        let items: Vec<_> = lines.iter().copied().map(line).collect();
        self.graphics.borrow_mut().lines_draw(&items);
    }
    fn lines_batch_begin(&mut self) {
        self.graphics
            .borrow_mut()
            .lines_batch_begin(&mut self.batch);
    }
    fn lines_batch_end(&mut self) {
        self.graphics.borrow_mut().lines_batch_end(&mut self.batch);
    }
    fn lines_batch_draw(&mut self, l: [f32; 4]) {
        self.graphics
            .borrow_mut()
            .lines_batch_draw(&mut self.batch, &[line(l)]);
    }
    fn text(&mut self, x: f32, y: f32, size: f32, text: &str) {
        if let Some(t) = self.text.borrow().as_ref() {
            t.borrow_mut()
                .text(&mut self.graphics.borrow_mut(), x, y, size, text, -1.0);
        }
    }
    fn text_width(&mut self, size: f32, text: &str) -> f32 {
        match self.text.borrow().as_ref() {
            Some(t) => t.borrow_mut().text_width(
                &mut self.graphics.borrow_mut(),
                size,
                text,
                None,
                -1.0,
                0,
            ),
            None => 0.0,
        }
    }
}

macro_rules! gfx_config_fields {
    ($m:ident) => {
        $m!(gfx_screen);
        $m!(gfx_screen_width);
        $m!(gfx_screen_height);
        $m!(gfx_screen_refresh_rate);
        $m!(gfx_borderless);
        $m!(gfx_fullscreen);
        $m!(gfx_vsync);
        $m!(gfx_display_all_video_modes);
        $m!(gfx_fsaa_samples);
        $m!(gfx_quad_as_triangle);
        $m!(gfx_gl_major);
        $m!(gfx_gl_minor);
        $m!(gfx_gl_patch);
        $m!(gfx_render_thread_count);
        $m!(gfx_gl_texture_lod_bias);
        $m!(dbg_gfx);
        $m!(debug);
    };
}

impl EngineGraphics for SharedGraphics {
    fn sync_config(&mut self, config: &mut renet_console::Config) {
        let mut graphics = self.graphics.borrow_mut();
        let g = &mut graphics.config;
        let snap = self.synced.get_or_insert_with(|| {
            let mut c = renet_graphics::GfxConfig::default();
            macro_rules! init {
                ($f:ident) => {
                    c.$f = config.$f;
                };
            }
            gfx_config_fields!(init);
            c.gfx_backend = config.gfx_backend.clone();
            c.gfx_gpu_name = config.gfx_gpu_name.clone();
            c
        });
        // a value the frontend changed wins, otherwise g_Config's
        macro_rules! merge {
            ($f:ident) => {
                if g.$f != snap.$f {
                    config.$f = g.$f;
                } else if config.$f != g.$f {
                    g.$f = config.$f;
                }
            };
        }
        gfx_config_fields!(merge);
        if g.gfx_backend != snap.gfx_backend {
            config.gfx_backend = g.gfx_backend.clone();
        } else if config.gfx_backend != g.gfx_backend {
            g.gfx_backend = config.gfx_backend.clone();
        }
        if g.gfx_gpu_name != snap.gfx_gpu_name {
            config.gfx_gpu_name = g.gfx_gpu_name.clone();
        } else if config.gfx_gpu_name != g.gfx_gpu_name {
            g.gfx_gpu_name = config.gfx_gpu_name.clone();
        }
        *snap = g.clone();
    }
    fn minimize(&mut self) {
        self.graphics.borrow_mut().minimize();
    }
    fn take_screenshot(&mut self, filename: Option<&str>) {
        self.graphics.borrow_mut().take_screenshot(filename);
    }
    fn set_window_params(&mut self, fullscreen: i32, borderless: bool) {
        self.graphics
            .borrow_mut()
            .set_window_params(fullscreen, borderless);
    }
    fn switch_window_screen(&mut self, index: i32, move_to_center: bool) {
        self.graphics
            .borrow_mut()
            .switch_window_screen(index, move_to_center);
    }
    fn set_vsync(&mut self, state: bool) {
        self.graphics.borrow_mut().set_vsync(state);
    }
    fn resize_to_screen(&mut self) {
        self.graphics.borrow_mut().resize_to_screen();
    }
    fn notify_window(&mut self) {
        self.graphics.borrow_mut().notify_window();
    }
    fn init(&mut self) -> i32 {
        let mut g = self.graphics.borrow_mut();
        // `IVideo::Current()->NextVideoFrameThread()` after each buffer
        g.set_after_run_buffer(Some(Box::new(|backend| {
            if renet_video::is_current() {
                renet_video::with_current(|v| {
                    v.next_video_frame_thread(|| backend.read_presented_image_data())
                });
            }
        })));
        g.init()
    }
    fn wait_for_idle(&mut self) {
        self.graphics.borrow_mut().wait_for_idle();
    }
    fn shutdown(&mut self) {
        self.graphics.borrow_mut().shutdown();
    }
    fn clear(&mut self, r: f32, g: f32, b: f32) {
        self.graphics.borrow_mut().clear(r, g, b, false);
    }
    fn swap(&mut self) {
        self.graphics.borrow_mut().swap();
    }
    fn window_open(&self) -> bool {
        self.graphics.borrow_mut().window_open() != 0
    }
    fn window_active(&self) -> bool {
        self.graphics.borrow_mut().window_active() != 0
    }
    fn is_idle(&self) -> bool {
        self.graphics.borrow().is_idle()
    }
    fn screen_width(&self) -> i32 {
        self.graphics.borrow().screen_width()
    }
    fn screen_height(&self) -> i32 {
        self.graphics.borrow().screen_height()
    }
    fn map_screen_to_size(&mut self, w: f32, h: f32) {
        self.graphics.borrow_mut().map_screen_to_size(w, h);
    }
    fn texture_set_debug_font(&mut self) {
        let mut g = self.graphics.borrow_mut();
        let font = *self.debug_font.get_or_insert_with(|| {
            g.load_texture("debug_font.png", renet_engine::storage::TYPE_ALL, 0)
        });
        g.texture_set(font);
    }
    fn quads_text(&mut self, x: f32, y: f32, size: f32, text: &str) {
        self.graphics
            .borrow_mut()
            .quads_text(x, y, size, text.as_bytes());
    }
    fn texture_memory_usage(&self) -> u64 {
        self.graphics.borrow().texture_memory_usage()
    }
    fn buffer_memory_usage(&self) -> u64 {
        self.graphics.borrow().buffer_memory_usage()
    }
    fn streamed_memory_usage(&self) -> u64 {
        self.graphics.borrow().streamed_memory_usage()
    }
    fn staging_memory_usage(&self) -> u64 {
        self.graphics.borrow().staging_memory_usage()
    }
}

/// The sound device as the engine's `IEngineSound`.
pub struct SharedSound {
    pub sound: Rc<RefCell<renet_sound::Sound>>,
    /// Whether this is a real device (`CSound`); `false` is
    /// `HEADLESS_CLIENT`, which has no sound device.
    pub device: bool,
}

/// The `g_Config` values `CSound` reads.
pub fn sound_config(c: &renet_console::Config) -> renet_sound::SoundConfig {
    renet_sound::SoundConfig {
        snd_enable: c.snd_enable != 0,
        snd_rate: c.snd_rate,
        snd_buffer_size: c.snd_buffer_size,
        snd_volume: c.snd_volume,
        snd_nonactive_mute: c.snd_nonactive_mute != 0,
        debug: c.debug != 0,
        cl_video_snd_enable: c.cl_video_sound_enable != 0,
    }
}

impl EngineSound for SharedSound {
    fn init(&mut self, config: &renet_console::Config, window_active: bool) -> i32 {
        if !self.device {
            // HEADLESS_CLIENT has no sound device
            return 0;
        }
        self.sound
            .borrow_mut()
            .init(&sound_config(config), window_active)
    }
    fn update(&mut self, config: &renet_console::Config, window_active: bool) {
        if self.device {
            self.sound
                .borrow_mut()
                .update(&sound_config(config), window_active);
        }
    }
    fn shutdown(&mut self) {
        self.sound.borrow_mut().shutdown();
    }
    fn is_sound_enabled(&self) -> bool {
        self.device && self.sound.borrow().is_sound_enabled()
    }
    fn mixing_rate(&self) -> i32 {
        self.sound.borrow().mixing_rate()
    }
    fn pause_audio_device(&mut self) {
        if self.device {
            self.sound.borrow_mut().pause_audio_device();
        }
    }
    fn unpause_audio_device(&mut self) {
        if self.device {
            self.sound.borrow_mut().unpause_audio_device();
        }
    }
    fn mix(&mut self, out: &mut [i16], frames: u32) {
        self.sound.borrow().mix(out, frames);
    }
    fn set_video_capture(&mut self, active: bool) {
        self.sound.borrow().set_video_capture(active);
    }
}
