//! `CGraphicsBackend_SDL_GL` (engine/client/backend_sdl.cpp), the SDL and
//! window half: SDL video init, GL attributes, window and context creation,
//! video modes, window parameters. The GL half is `renet_backend_gl`.
//!
//! Divergence: only the OpenGL 3.3 core fragment exists in ReNet, so a
//! requested GL version below 3.3 (DDNet's Linux default config asks for
//! Vulkan, then OpenGL 1.1/3.0 as fallbacks) creates a 3.3 core context and
//! reports 3.3 back to the frontend. See docs/porting/sdl.md.

use std::ffi::{CStr, CString};
use std::os::raw::c_int;
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};

use renet_backend_gl::{GlBackend, GlConfig, Window};
use renet_backend_vulkan::{VulkanBackend, VulkanConfig};
use renet_graphics::backend::{BackendCaps, BackendInit, GpuList, error_code, init_flag};
use renet_graphics::command::{Command, CommandBuffer};
use renet_graphics::{Backend, Storage, VideoMode};

use crate::ffi::*;

/// The window the backend created, for `CInput` (which reaches it through
/// `Graphics()` in the C++).
pub(crate) static WINDOW: AtomicPtr<SDL_Window> = AtomicPtr::new(ptr::null_mut());

/// The config values `CGraphicsBackend_SDL_GL` reads from `g_Config`
/// directly (not through `Init`'s arguments).
#[derive(Clone, Debug, Default)]
pub struct SdlConfig {
    pub gfx_fullscreen: i32,
    pub gfx_screen: i32,
    pub gl: GlConfig,
}

/// The SDL window + optional GL context, as `renet_backend_gl::Window`.
pub struct SdlWindow {
    window: *mut SDL_Window,
    context: SDL_GLContext,
    is_vulkan: bool,
    desktop: (i32, i32),
    #[cfg_attr(target_os = "android", allow(dead_code))]
    fullscreen_cfg: i32,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    android_mode: Option<(i32, i32, i32)>,
}

impl SdlWindow {
    pub fn raw(&self) -> *mut SDL_Window {
        self.window
    }
}

impl Drop for SdlWindow {
    fn drop(&mut self) {
        // SAFETY: both were created by SDL in `SdlBackend::init` and are only
        // destroyed here.
        unsafe {
            if !self.context.is_null() {
                SDL_GL_DeleteContext(self.context);
            }
            if !self.window.is_null() {
                SDL_DestroyWindow(self.window);
            }
        }
        WINDOW.store(ptr::null_mut(), Ordering::Relaxed);
    }
}

#[cfg_attr(target_os = "android", allow(dead_code))]
fn display_to_video_mode(mode: &SDL_DisplayMode, hidpi: f32, refresh: i32) -> VideoMode {
    VideoMode {
        canvas_width: (mode.w as f32 * hidpi) as i32,
        canvas_height: (mode.h as f32 * hidpi) as i32,
        window_width: mode.w,
        window_height: mode.h,
        refresh_rate: refresh,
    }
}

fn round_even(v: i32) -> i32 {
    v.max(2) & !1
}

/// Builds deduplicated landscape video modes for mobile displays combining
/// native percentage scales and standard 16:9 / 16:10 / 4:3 resolutions across
/// supported hardware refresh rates (prioritizing highest resolution and Hz).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn build_android_video_modes(
    native_w: i32,
    native_h: i32,
    refresh_rates: &[i32],
    max_modes: usize,
    hidpi: f32,
) -> Vec<VideoMode> {
    if max_modes == 0 || native_w <= 0 || native_h <= 0 {
        return Vec::new();
    }
    let max_w = native_w.max(native_h);
    let max_h = native_w.min(native_h);

    let mut rates: Vec<i32> = refresh_rates.iter().copied().filter(|&hz| hz > 0).collect();
    if rates.is_empty() {
        rates.push(60);
    }
    rates.sort_unstable_by(|a, b| b.cmp(a));
    rates.dedup();

    let mut candidates: Vec<(i32, i32)> = Vec::new();
    candidates.push((max_w, max_h));

    for pct in [90, 85, 80, 75, 67, 50] {
        let w = round_even(max_w * pct / 100);
        let h = round_even(max_h * pct / 100);
        if w >= 480 && h >= 360 {
            candidates.push((w, h));
        }
    }

    for pct in [100, 75] {
        let h = if pct == 100 {
            max_h
        } else {
            round_even(max_h * pct / 100)
        };
        if h < 360 {
            continue;
        }
        for (num, den) in [(16, 9), (16, 10), (4, 3)] {
            let w = round_even(h * num / den);
            if w <= max_w && h <= max_h && w >= 480 {
                candidates.push((w, h));
            }
        }
    }

    const STANDARD_PRESETS: [(i32, i32); 17] = [
        (1920, 1200),
        (1920, 1080),
        (1680, 1050),
        (1600, 1200),
        (1600, 900),
        (1440, 1080),
        (1440, 900),
        (1280, 1024),
        (1280, 960),
        (1280, 800),
        (1280, 720),
        (1152, 864),
        (1024, 768),
        (960, 720),
        (960, 540),
        (800, 600),
        (640, 480),
    ];
    for (w, h) in STANDARD_PRESETS {
        if w <= max_w && h <= max_h {
            candidates.push((w, h));
        }
    }

    candidates.sort_unstable_by(|a, b| {
        let area_a = a.0 as i64 * a.1 as i64;
        let area_b = b.0 as i64 * b.1 as i64;
        area_b
            .cmp(&area_a)
            .then_with(|| b.0.cmp(&a.0))
            .then_with(|| b.1.cmp(&a.1))
    });
    candidates.dedup();

    // Keep complete refresh-rate groups for every resolution entry that fits.
    let res_limit = (max_modes / rates.len()).max(1);
    let mut out = Vec::with_capacity((candidates.len() * rates.len()).min(max_modes));
    for (w, h) in candidates.into_iter().take(res_limit) {
        let cw = (w as f32 * hidpi).round().max(1.0) as i32;
        let ch = (h as f32 * hidpi).round().max(1.0) as i32;
        for &hz in &rates {
            if out.len() >= max_modes {
                return out;
            }
            out.push(VideoMode {
                canvas_width: cw,
                canvas_height: ch,
                window_width: w,
                window_height: h,
                refresh_rate: hz,
            });
        }
    }
    out
}

/// Resolves startup `(width, height, refresh_rate)` on Android, defaulting
/// unset values to native display bounds and the highest supported hardware rate.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn resolve_android_startup_mode(
    native_w: i32,
    native_h: i32,
    refresh_rates: &[i32],
    req_w: i32,
    req_h: i32,
    req_hz: i32,
) -> (i32, i32, i32) {
    let max_w = native_w.max(native_h).max(1);
    let max_h = native_w.min(native_h).max(1);
    let mut rates: Vec<i32> = refresh_rates.iter().copied().filter(|&hz| hz > 0).collect();
    if rates.is_empty() {
        rates.push(60);
    }
    rates.sort_unstable_by(|a, b| b.cmp(a));
    rates.dedup();
    let max_hz = rates[0];

    let valid_size = req_w >= 480 && req_h >= 360 && req_w <= max_w && req_h <= max_h;
    let (w, h) = if valid_size {
        (round_even(req_w), round_even(req_h))
    } else {
        (max_w, max_h)
    };

    let hz = if req_hz <= 0 {
        max_hz
    } else if rates.contains(&req_hz) {
        req_hz
    } else {
        rates
            .iter()
            .copied()
            .min_by_key(|&r| ((r - req_hz).abs(), -r))
            .unwrap_or(max_hz)
    };
    (w, h, hz)
}

/// `GetVideoModes`.
#[cfg_attr(target_os = "android", allow(dead_code))]
fn video_modes_impl(
    window: *mut SDL_Window,
    fullscreen_cfg: i32,
    max_modes: usize,
    hidpi: f32,
    max_w: i32,
    max_h: i32,
    screen: i32,
) -> Vec<VideoMode> {
    // SAFETY: plain SDL queries; `window` is null or a live window.
    unsafe {
        let mut desktop = SDL_DisplayMode::default();
        let available = SDL_GetNumDisplayModes(screen);
        let flags = if window.is_null() {
            0
        } else {
            SDL_GetWindowFlags(window)
        };
        let is_fullscreen_desktop = !window.is_null()
            && ((flags & SDL_WINDOW_FULLSCREEN_DESKTOP) == SDL_WINDOW_FULLSCREEN_DESKTOP
                || fullscreen_cfg == 3);
        let collect_fullscreen =
            window.is_null() || ((flags & SDL_WINDOW_FULLSCREEN) != 0 && !is_fullscreen_desktop);
        if SDL_GetDesktopDisplayMode(screen, &mut desktop) < 0 {
            log::error!(target: "gfx", "Unable to get desktop display mode of screen {screen}: {}", error());
        }
        let mut modes = Vec::new();
        for i in 0..available {
            if modes.len() >= 256 {
                break;
            }
            let mut m = SDL_DisplayMode::default();
            if SDL_GetDisplayMode(screen, i, &mut m) < 0 {
                log::error!(target: "gfx", "Unable to get display mode {i} of screen {screen}: {}", error());
                continue;
            }
            modes.push(m);
        }
        let mut out: Vec<VideoMode> = Vec::new();
        for m in &modes {
            if m.w > max_w || m.h > max_h {
                continue;
            }
            if out.len() < max_modes {
                let dup = out.last().is_some_and(|l| {
                    l.window_width == m.w
                        && l.window_height == m.h
                        && (l.refresh_rate == m.refresh_rate
                            || (m.refresh_rate != desktop.refresh_rate && !collect_fullscreen))
                });
                if !dup {
                    let refresh = if !collect_fullscreen {
                        desktop.refresh_rate
                    } else {
                        m.refresh_rate
                    };
                    out.push(display_to_video_mode(m, hidpi, refresh));
                }
            }
            if is_fullscreen_desktop || out.len() >= max_modes {
                break;
            }
        }
        out
    }
}

impl Window for SdlWindow {
    fn swap(&mut self) {
        if !self.is_vulkan {
            // SAFETY: live window.
            unsafe { SDL_GL_SwapWindow(self.window) }
        }
    }
    fn set_swap_interval(&mut self, interval: i32) -> bool {
        if self.is_vulkan {
            return false;
        }
        // SAFETY: plain SDL call with the context current.
        unsafe { SDL_GL_SetSwapInterval(interval) == 0 }
    }
    fn drawable_size(&self) -> (i32, i32) {
        let (mut w, mut h) = (0, 0);
        // SAFETY: live window.
        unsafe {
            if self.is_vulkan {
                SDL_Vulkan_GetDrawableSize(self.window, &mut w, &mut h);
            } else {
                SDL_GL_GetDrawableSize(self.window, &mut w, &mut h);
            }
        }
        (w, h)
    }
    fn window_size(&self) -> (i32, i32) {
        let (mut w, mut h) = (0, 0);
        // SAFETY: live window.
        unsafe { SDL_GetWindowSize(self.window, &mut w, &mut h) };
        (w, h)
    }
    fn desktop_size(&self) -> (i32, i32) {
        self.desktop
    }
    fn video_modes(
        &mut self,
        max: usize,
        hidpi: f32,
        max_w: i32,
        max_h: i32,
        screen: i32,
    ) -> Vec<VideoMode> {
        #[cfg(target_os = "android")]
        {
            let _ = (max_w, max_h, screen);
            let rates = crate::android::supported_refresh_rates();
            return build_android_video_modes(
                self.desktop.0,
                self.desktop.1,
                &rates,
                max,
                hidpi,
            );
        }
        #[cfg(not(target_os = "android"))]
        video_modes_impl(
            self.window,
            self.fullscreen_cfg,
            max,
            hidpi,
            max_w,
            max_h,
            screen,
        )
    }
    fn current_video_mode(
        &mut self,
        hidpi: f32,
        _max_w: i32,
        _max_h: i32,
        screen: i32,
    ) -> VideoMode {
        #[cfg(target_os = "android")]
        {
            let _ = screen;
            let (mut dw, mut dh) = self.drawable_size();
            if dw <= 0 || dh <= 0 {
                let fallback = self.android_mode.map_or(self.desktop, |m| (m.0, m.1));
                dw = fallback.0;
                dh = fallback.1;
            }
            let hz = self
                .android_mode
                .map(|m| m.2)
                .filter(|&r| r > 0)
                .unwrap_or_else(crate::android::current_refresh_rate);
            let safe_hidpi = hidpi.max(0.01);
            return VideoMode {
                canvas_width: dw,
                canvas_height: dh,
                window_width: (dw as f32 / safe_hidpi).round() as i32,
                window_height: (dh as f32 / safe_hidpi).round() as i32,
                refresh_rate: hz,
            };
        }
        #[cfg(not(target_os = "android"))]
        {
            let mut dp = SDL_DisplayMode::default();
            // SAFETY: plain SDL queries on a live window.
            unsafe {
                if (SDL_GetWindowFlags(self.window) & SDL_WINDOW_FULLSCREEN_DESKTOP)
                    == SDL_WINDOW_FULLSCREEN
                {
                    if SDL_GetCurrentDisplayMode(screen, &mut dp) != 0 {
                        log::error!(target: "gfx", "Unable to get current display mode of screen {screen}: {}", error());
                    }
                } else if SDL_GetDesktopDisplayMode(screen, &mut dp) < 0 {
                    log::error!(target: "gfx", "Unable to get desktop display mode of screen {screen}: {}", error());
                } else {
                    let (w, h) = self.drawable_size();
                    dp.w = (w as f32 / hidpi) as i32;
                    dp.h = (h as f32 / hidpi) as i32;
                }
            }
            display_to_video_mode(&dp, hidpi, dp.refresh_rate)
        }
    }
    fn num_screens(&self) -> i32 {
        // SAFETY: plain SDL query.
        unsafe { SDL_GetNumVideoDisplays() }
    }
    fn screen_name(&self, screen: i32) -> String {
        // SAFETY: SDL returns null or a valid string.
        unsafe {
            let p = SDL_GetDisplayName(screen);
            if p.is_null() {
                "unknown/error".to_owned()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }
    fn minimize(&mut self) {
        // SAFETY: live window.
        unsafe { SDL_MinimizeWindow(self.window) }
    }
    fn set_window_params(&mut self, fullscreen_mode: i32, is_borderless: bool) {
        #[cfg(target_os = "android")]
        {
            let _ = (fullscreen_mode, is_borderless);
            return;
        }
        #[cfg(not(target_os = "android"))]
        {
            // SAFETY: live window.
            unsafe {
            if fullscreen_mode > 0 {
                let desktop_fs =
                    fullscreen_mode == 2 || (cfg!(not(windows)) && fullscreen_mode == 3);
                if fullscreen_mode == 1 {
                    let flag = if cfg!(target_os = "macos") {
                        SDL_WINDOW_FULLSCREEN_DESKTOP
                    } else {
                        SDL_WINDOW_FULLSCREEN
                    };
                    SDL_SetWindowFullscreen(self.window, flag);
                    SDL_SetWindowResizable(self.window, 0);
                } else if desktop_fs {
                    SDL_SetWindowFullscreen(self.window, SDL_WINDOW_FULLSCREEN_DESKTOP);
                    SDL_SetWindowResizable(self.window, 0);
                } else {
                    SDL_SetWindowFullscreen(self.window, 0);
                    SDL_SetWindowBordered(self.window, 1);
                    SDL_SetWindowResizable(self.window, 0);
                    let mut dp = SDL_DisplayMode::default();
                    let screen = 0;
                    if SDL_GetDesktopDisplayMode(screen, &mut dp) < 0 {
                        log::error!(target: "gfx", "Unable to get desktop display mode of screen {screen}: {}", error());
                    } else {
                        self.resize_window(dp.w, dp.h, dp.refresh_rate);
                        SDL_SetWindowPosition(
                            self.window,
                            SDL_WINDOWPOS_CENTERED_DISPLAY(screen),
                            SDL_WINDOWPOS_CENTERED_DISPLAY(screen),
                        );
                    }
                }
            } else {
                SDL_SetWindowFullscreen(self.window, 0);
                SDL_SetWindowBordered(self.window, (!is_borderless) as c_int);
                SDL_SetWindowResizable(self.window, 1);
            }
        }
        }
    }
    fn set_window_screen(
        &mut self,
        index: i32,
        move_to_center: bool,
        desktop_size: &mut (i32, i32),
    ) -> bool {
        let n = self.num_screens();
        if index < 0 || index >= n {
            log::error!(target: "gfx", "Invalid screen number: {index} (min: 0, max: {n})");
            return false;
        }
        let mut r = SDL_Rect::default();
        // SAFETY: plain SDL calls on a live window.
        unsafe {
            if SDL_GetDisplayBounds(index, &mut r) != 0 {
                log::error!(target: "gfx", "Unable to get bounds of screen {index}: {}", error());
                return false;
            }
            let pos = if move_to_center {
                SDL_WINDOWPOS_CENTERED_DISPLAY(index)
            } else {
                SDL_WINDOWPOS_UNDEFINED_DISPLAY(index)
            };
            SDL_SetWindowPosition(self.window, pos, pos);
        }
        self.update_display_mode(index, desktop_size)
    }
    fn update_display_mode(&mut self, index: i32, desktop_size: &mut (i32, i32)) -> bool {
        let mut dm = SDL_DisplayMode::default();
        // SAFETY: plain SDL query.
        if unsafe { SDL_GetDesktopDisplayMode(index, &mut dm) } < 0 {
            log::error!(target: "gfx", "Unable to get desktop display mode of screen {index}: {}", error());
            return false;
        }
        *desktop_size = (dm.w, dm.h);
        true
    }
    fn window_screen(&mut self) -> i32 {
        // SAFETY: live window.
        unsafe { SDL_GetWindowDisplayIndex(self.window) }
    }
    fn window_active(&mut self) -> i32 {
        // SAFETY: live window.
        (unsafe { SDL_GetWindowFlags(self.window) } & SDL_WINDOW_INPUT_FOCUS != 0) as i32
    }
    fn window_open(&mut self) -> i32 {
        // SAFETY: live window.
        (unsafe { SDL_GetWindowFlags(self.window) } & SDL_WINDOW_SHOWN != 0) as i32
    }
    fn set_window_grab(&mut self, grab: bool) {
        // SAFETY: live window.
        unsafe { SDL_SetWindowGrab(self.window, grab as c_int) }
    }
    fn resize_window(&mut self, w: i32, h: i32, refresh_rate: i32) -> bool {
        #[cfg(target_os = "android")]
        {
            let target_w = round_even(w.max(480));
            let target_h = round_even(h.max(360));
            let hz = if refresh_rate > 0 {
                refresh_rate
            } else {
                self.android_mode
                    .map(|m| m.2)
                    .filter(|&r| r > 0)
                    .unwrap_or_else(crate::android::current_refresh_rate)
            };
            crate::android::apply_display_mode(target_w, target_h, hz);
            self.android_mode = Some((target_w, target_h, hz));
            return true;
        }
        #[cfg(not(target_os = "android"))]
        {
            // SAFETY: plain SDL calls on a live window.
            unsafe {
                let flags = SDL_GetWindowFlags(self.window);
                if (flags & SDL_WINDOW_FULLSCREEN_DESKTOP) == SDL_WINDOW_FULLSCREEN_DESKTOP {
                    return false;
                }
                if flags & SDL_WINDOW_FULLSCREEN != 0 {
                    let set = SDL_DisplayMode {
                        format: 0,
                        w,
                        h,
                        refresh_rate,
                        driverdata: ptr::null_mut(),
                    };
                    let mut closest = SDL_DisplayMode::default();
                    SDL_SetWindowDisplayMode(
                        self.window,
                        SDL_GetClosestDisplayMode(0, &set, &mut closest),
                    );
                    return true;
                }
                SDL_SetWindowSize(self.window, w, h);
                if SDL_GetWindowFlags(self.window) & SDL_WINDOW_MAXIMIZED != 0 {
                    SDL_RestoreWindow(self.window);
                }
            }
            false
        }
    }
    fn notify_window(&mut self) {
        // SAFETY: live window. SDL_FLASH_UNTIL_FOCUSED = 2.
        unsafe { SDL_FlashWindow(self.window, 2) };
    }
}

enum ActiveBackend {
    Gl(GlBackend<SdlWindow>),
    Vulkan {
        // drop order: vk destroys VkDevice/VkSurfaceKHR before window destroys SDL_Window
        vk: VulkanBackend,
        window: SdlWindow,
    },
}

impl ActiveBackend {
    fn window(&self) -> &SdlWindow {
        match self {
            Self::Gl(b) => b.window(),
            Self::Vulkan { window, .. } => window,
        }
    }
    fn window_mut(&mut self) -> &mut SdlWindow {
        match self {
            Self::Gl(b) => b.window_mut(),
            Self::Vulkan { window, .. } => window,
        }
    }
}

fn want_vulkan_backend(init: &BackendInit) -> bool {
    if cfg!(target_os = "android") {
        return true;
    }
    if let Ok(env) = std::env::var("DDNET_DRIVER") {
        if env.eq_ignore_ascii_case("Vulkan") {
            return true;
        }
        if env.eq_ignore_ascii_case("OpenGL") {
            return false;
        }
    }
    init.backend_name.eq_ignore_ascii_case("Vulkan")
}

/// The SDL + OpenGL 3.3 / Vulkan backend the frontend (`renet_graphics::Graphics`) runs on.
pub struct SdlBackend {
    config: SdlConfig,
    storage: Option<Box<dyn Storage>>,
    active: Option<ActiveBackend>,
    pending_warnings: Option<Vec<String>>,
}

impl SdlBackend {
    pub fn new(config: SdlConfig, storage: Box<dyn Storage>) -> Self {
        SdlBackend {
            config,
            storage: Some(storage),
            active: None,
            pending_warnings: None,
        }
    }

    fn log_version() {
        let mut linked = SDL_version::default();
        // SAFETY: plain SDL query.
        unsafe { SDL_GetVersion(&mut linked) };
        log::info!(target: "sdl", "SDL version {}.{}.{} (compiled = {}.{}.{})", linked.major, linked.minor, linked.patch, linked.major, linked.minor, linked.patch);
        if cfg!(target_os = "linux") && linked.major == 2 && linked.minor >= 30 {
            // SAFETY: static NUL-terminated strings.
            unsafe { SDL_SetHint(c"SDL_VIDEODRIVER".as_ptr(), c"x11,wayland".as_ptr()) };
        }
    }

    /// The window/context half of `Init`; returns the window or an error code.
    fn create_window(&mut self, init: &mut BackendInit, is_vulkan: bool) -> Result<SdlWindow, i32> {
        Self::log_version();
        // SAFETY: SDL calls in the order the C++ makes them; every pointer
        // passed is valid for the call.
        unsafe {
            if SDL_WasInit(SDL_INIT_VIDEO) == 0 && SDL_InitSubSystem(SDL_INIT_VIDEO) < 0 {
                log::error!(target: "gfx", "Unable to initialize SDL video: {}", error());
                return Err(error_code::SDL_INIT_FAILED);
            }
            if !is_vulkan {
                // ClampDriverVersion (OpenGL), then the ReNet 3.3 floor
                if init.gl_major == 3 {
                    init.gl_minor = init.gl_minor.clamp(0, 3);
                    if init.gl_minor < 3 {
                        init.gl_minor = 0;
                    }
                    init.gl_patch = 0;
                }
                if init.gl_major < 3 || (init.gl_major == 3 && init.gl_minor < 3) {
                    init.gl_major = 3;
                    init.gl_minor = 3;
                    init.gl_patch = 0;
                }
                SDL_GL_SetAttribute(SDL_GL_CONTEXT_MAJOR_VERSION, init.gl_major);
                SDL_GL_SetAttribute(SDL_GL_CONTEXT_MINOR_VERSION, init.gl_minor);
                log::info!(target: "gfx", "Created OpenGL {}.{} context", init.gl_major, init.gl_minor);
                SDL_GL_SetAttribute(SDL_GL_CONTEXT_PROFILE_MASK, SDL_GL_CONTEXT_PROFILE_CORE);
            }
            init.fsaa_samples = init.fsaa_samples.clamp(0, 8);

            let num_screens = SDL_GetNumVideoDisplays();
            if num_screens > 0 {
                init.screen = init.screen.clamp(0, num_screens - 1);
                let mut r = SDL_Rect::default();
                if SDL_GetDisplayBounds(init.screen, &mut r) != 0 {
                    log::error!(target: "gfx", "Unable to get display bounds of screen {}: {}", init.screen, error());
                    return Err(error_code::SDL_SCREEN_INFO_REQUEST_FAILED);
                }
            } else {
                log::error!(target: "gfx", "Unable to get number of screens: {}", error());
                return Err(error_code::SDL_SCREEN_REQUEST_FAILED);
            }

            let mut dm = SDL_DisplayMode::default();
            if SDL_GetDesktopDisplayMode(init.screen, &mut dm) != 0 {
                log::error!(target: "gfx", "Unable to get desktop display mode of screen {}: {}", init.screen, error());
                return Err(error_code::SDL_SCREEN_RESOLUTION_REQUEST_FAILED);
            }
            #[cfg(target_os = "android")]
            let android_mode = {
                let (mut aw, mut ah) = crate::android::display_size();
                if aw <= 0 || ah <= 0 {
                    aw = dm.w.max(dm.h);
                    ah = dm.w.min(dm.h);
                }
                let rates = crate::android::supported_refresh_rates();
                init.desktop_width = aw;
                init.desktop_height = ah;
                let (target_w, target_h, target_hz) = resolve_android_startup_mode(
                    aw,
                    ah,
                    &rates,
                    init.width,
                    init.height,
                    init.refresh_rate,
                );
                init.width = target_w;
                init.height = target_h;
                init.refresh_rate = target_hz;
                crate::android::apply_display_mode(target_w, target_h, target_hz);
                Some((target_w, target_h, target_hz))
            };
            #[cfg(not(target_os = "android"))]
            let android_mode: Option<(i32, i32, i32)> = {
                let desktop_changed = init.desktop_width == 0
                    || init.desktop_height == 0
                    || init.desktop_width != dm.w
                    || init.desktop_height != dm.h;
                init.desktop_width = dm.w;
                init.desktop_height = dm.h;

                let modes = video_modes_impl(
                    ptr::null_mut(),
                    self.config.gfx_fullscreen,
                    256,
                    1.0,
                    dm.w,
                    dm.h,
                    init.screen,
                );
                let found = modes.iter().position(|m| {
                    init.width == m.window_width
                        && init.height == m.window_height
                        && (init.refresh_rate == m.refresh_rate || init.refresh_rate == 0)
                });
                let supported = found.is_some();

                let check_fullscreen =
                    (init.flags & init_flag::FULLSCREEN) != 0 || self.config.gfx_fullscreen == 3;
                if (check_fullscreen && !supported)
                    || init.width == 0
                    || init.height == 0
                    || (desktop_changed
                        && (!supported || !check_fullscreen)
                        && (init.width > init.desktop_width || init.height > init.desktop_height))
                {
                    init.width = init.desktop_width;
                    init.height = init.desktop_height;
                    init.refresh_rate = dm.refresh_rate;
                }
                if init.refresh_rate == 0 {
                    init.refresh_rate = match found {
                        Some(i) => modes[i].refresh_rate,
                        None => dm.refresh_rate,
                    };
                }
                None
            };

            let mut flags = SDL_WINDOW_INPUT_GRABBED
                | SDL_WINDOW_INPUT_FOCUS
                | SDL_WINDOW_MOUSE_FOCUS
                | SDL_WINDOW_ALLOW_HIGHDPI
                | if is_vulkan {
                    SDL_WINDOW_VULKAN
                } else {
                    SDL_WINDOW_OPENGL
                };
            if init.flags & init_flag::RESIZABLE != 0 {
                flags |= SDL_WINDOW_RESIZABLE;
            }
            if init.flags & init_flag::BORDERLESS != 0 {
                flags |= SDL_WINDOW_BORDERLESS;
            }
            if init.flags & init_flag::FULLSCREEN != 0 {
                flags |= SDL_WINDOW_FULLSCREEN;
            } else if init.flags & init_flag::DESKTOP_FULLSCREEN != 0 {
                flags |= SDL_WINDOW_FULLSCREEN_DESKTOP;
            }

            if !is_vulkan {
                SDL_GL_SetAttribute(SDL_GL_DOUBLEBUFFER, 1);
                if init.fsaa_samples != 0 {
                    SDL_GL_SetAttribute(SDL_GL_MULTISAMPLEBUFFERS, 1);
                    SDL_GL_SetAttribute(SDL_GL_MULTISAMPLESAMPLES, init.fsaa_samples);
                } else {
                    SDL_GL_SetAttribute(SDL_GL_MULTISAMPLEBUFFERS, 0);
                    SDL_GL_SetAttribute(SDL_GL_MULTISAMPLESAMPLES, 0);
                }
            }

            let title = CString::new(init.name.replace('\0', "")).unwrap();
            let pos = SDL_WINDOWPOS_CENTERED_DISPLAY(init.screen);
            let window = SDL_CreateWindow(title.as_ptr(), pos, pos, init.width, init.height, flags);
            if window.is_null() {
                log::error!(target: "gfx", "Unable to create window: {}", error());
                return Err(error_code::SDL_WINDOW_CREATE_FAILED);
            }
            let context = if is_vulkan {
                ptr::null_mut()
            } else {
                let ctx = SDL_GL_CreateContext(window);
                if ctx.is_null() {
                    log::error!(target: "gfx", "Unable to create graphics context: {}", error());
                    SDL_DestroyWindow(window);
                    return Err(error_code::GL_CONTEXT_FAILED);
                }
                ctx
            };
            WINDOW.store(window, Ordering::Relaxed);
            Ok(SdlWindow {
                window,
                context,
                is_vulkan,
                desktop: (init.desktop_width, init.desktop_height),
                fullscreen_cfg: self.config.gfx_fullscreen,
                android_mode,
            })
        }
    }

    fn init_vulkan(&mut self, init: &mut BackendInit) -> Result<ActiveBackend, i32> {
        let window = self.create_window(init, true)?;
        (init.current_width, init.current_height) = window.drawable_size();
        (init.width, init.height) = window.window_size();
        (init.desktop_width, init.desktop_height) = window.desktop_size();

        let cfg = VulkanConfig {
            gpu_name: init.gpu_name.clone(),
            texture_lod_bias: init.texture_lod_bias,
            fsaa_samples: init.fsaa_samples,
            dbg_gfx: init.dbg_gfx,
            vsync: i32::from(init.flags & init_flag::VSYNC != 0),
            render_threads: init.render_thread_count,
        };
        let mut vk = VulkanBackend::new(cfg);
        let pre_ok = vk.pre_init(
            window.raw(),
            init.current_width.max(0) as u32,
            init.current_height.max(0) as u32,
        );
        if !pre_ok {
            self.pending_warnings = vk.take_warnings();
            return Err(error_code::GL_CONTEXT_FAILED);
        }
        if let Err(_err_code) = vk.init(
            window.raw(),
            init.current_width.max(0) as u32,
            init.current_height.max(0) as u32,
        ) {
            self.pending_warnings = vk.take_warnings();
            return Err(error_code::GL_CONTEXT_FAILED);
        }
        vk.run_command(&Command::UpdateViewport {
            x: 0,
            y: 0,
            width: init.current_width,
            height: init.current_height,
            drawable_width: init.current_width,
            drawable_height: init.current_height,
            by_resize: true,
        });

        init.backend_name = "Vulkan".to_owned();
        init.gl_major = 1;
        init.gl_minor = 1;
        init.gl_patch = 0;
        Ok(ActiveBackend::Vulkan { vk, window })
    }

    fn init_opengl(&mut self, init: &mut BackendInit) -> i32 {
        init.backend_name = "OpenGL".to_owned();
        let window = match self.create_window(init, false) {
            Ok(w) => w,
            Err(code) => return code,
        };
        // SAFETY: the context was just made current by SDL_GL_CreateContext
        // on this thread and stays current; it lives as long as `window`,
        // which the backend owns.
        let gl = unsafe {
            glow::Context::from_loader_function_cstr(|s| {
                SDL_GL_GetProcAddress(s.as_ptr()) as *const _
            })
        };
        let storage = match self.storage.take() {
            Some(s) => s,
            None => return error_code::GL_CONTEXT_FAILED,
        };
        let mut gl_cfg = self.config.gl.clone();
        gl_cfg.gfx_gl_texture_lod_bias = init.texture_lod_bias;
        gl_cfg.dbg_gfx = init.dbg_gfx;
        // SAFETY: see above.
        let mut backend = unsafe { GlBackend::new(gl, window, storage, gl_cfg) };
        let code = backend.init(init);
        if code != 0 {
            let (_, storage) = backend.into_parts();
            self.storage = Some(storage);
            return code;
        }
        self.active = Some(ActiveBackend::Gl(backend));
        0
    }
}

impl Backend for SdlBackend {
    fn init(&mut self, init: &mut BackendInit) -> i32 {
        self.active = None;
        self.pending_warnings = None;
        if want_vulkan_backend(init) {
            match self.init_vulkan(init) {
                Ok(active) => {
                    self.active = Some(active);
                    return 0;
                }
                Err(_) => {
                    log::warn!(target: "gfx", "Vulkan initialization failed, falling back to OpenGL 3.3");
                    init.gl_major = 3;
                    init.gl_minor = 3;
                    init.gl_patch = 0;
                }
            }
        }
        self.init_opengl(init)
    }
    fn shutdown(&mut self) -> i32 {
        crate::desktop_notify::shutdown();
        match self.active.take() {
            Some(ActiveBackend::Gl(mut b)) => {
                let r = b.shutdown();
                let (_, storage) = b.into_parts();
                self.storage = Some(storage);
                r
            }
            Some(ActiveBackend::Vulkan { mut vk, window }) => {
                vk.shutdown();
                drop(vk);
                drop(window);
                0
            }
            None => 0,
        }
    }
    fn texture_memory_usage(&self) -> u64 {
        match &self.active {
            Some(ActiveBackend::Gl(b)) => b.texture_memory_usage(),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.memory_usage().0,
            None => 0,
        }
    }
    fn buffer_memory_usage(&self) -> u64 {
        match &self.active {
            Some(ActiveBackend::Gl(b)) => b.buffer_memory_usage(),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.memory_usage().1,
            None => 0,
        }
    }
    fn streamed_memory_usage(&self) -> u64 {
        match &self.active {
            Some(ActiveBackend::Gl(b)) => b.streamed_memory_usage(),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.memory_usage().2,
            None => 0,
        }
    }
    fn staging_memory_usage(&self) -> u64 {
        match &self.active {
            Some(ActiveBackend::Gl(b)) => b.staging_memory_usage(),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.memory_usage().3,
            None => 0,
        }
    }
    fn video_modes(
        &mut self,
        max: usize,
        hidpi: f32,
        w: i32,
        h: i32,
        screen: i32,
    ) -> Vec<VideoMode> {
        match &mut self.active {
            Some(a) => a.window_mut().video_modes(max, hidpi, w, h, screen),
            None => {
                #[cfg(target_os = "android")]
                {
                    let _ = screen;
                    let (aw, ah) = if w > 0 && h > 0 {
                        (w, h)
                    } else {
                        crate::android::display_size()
                    };
                    let rates = crate::android::supported_refresh_rates();
                    return build_android_video_modes(aw, ah, &rates, max, hidpi);
                }
                #[cfg(not(target_os = "android"))]
                video_modes_impl(
                    ptr::null_mut(),
                    self.config.gfx_fullscreen,
                    max,
                    hidpi,
                    w,
                    h,
                    screen,
                )
            }
        }
    }
    fn current_video_mode(&mut self, hidpi: f32, w: i32, h: i32, screen: i32) -> VideoMode {
        match &mut self.active {
            Some(a) => a.window_mut().current_video_mode(hidpi, w, h, screen),
            None => VideoMode {
                canvas_width: 0,
                canvas_height: 0,
                window_width: 0,
                window_height: 0,
                refresh_rate: 0,
            },
        }
    }
    fn num_screens(&self) -> i32 {
        // SAFETY: plain SDL query.
        unsafe { SDL_GetNumVideoDisplays() }
    }
    fn screen_name(&self, screen: i32) -> String {
        self.active
            .as_ref()
            .map_or_else(|| "unknown/error".to_owned(), |a| a.window().screen_name(screen))
    }
    fn minimize(&mut self) {
        if let Some(a) = &mut self.active {
            a.window_mut().minimize();
        }
    }
    fn set_window_params(&mut self, fullscreen_mode: i32, borderless: bool) {
        if let Some(a) = &mut self.active {
            a.window_mut().set_window_params(fullscreen_mode, borderless);
        }
    }
    fn set_window_screen(&mut self, index: i32, center: bool, desktop: &mut (i32, i32)) -> bool {
        self.active
            .as_mut()
            .is_some_and(|a| a.window_mut().set_window_screen(index, center, desktop))
    }
    fn update_display_mode(&mut self, index: i32, desktop: &mut (i32, i32)) -> bool {
        self.active
            .as_mut()
            .is_some_and(|a| a.window_mut().update_display_mode(index, desktop))
    }
    fn window_screen(&mut self) -> i32 {
        self.active.as_mut().map_or(0, |a| a.window_mut().window_screen())
    }
    fn window_active(&mut self) -> i32 {
        self.active.as_mut().map_or(0, |a| a.window_mut().window_active())
    }
    fn window_open(&mut self) -> i32 {
        self.active.as_mut().map_or(0, |a| a.window_mut().window_open())
    }
    fn set_window_grab(&mut self, grab: bool) {
        if let Some(a) = &mut self.active {
            a.window_mut().set_window_grab(grab);
        }
    }
    fn resize_window(&mut self, w: i32, h: i32, rr: i32) -> bool {
        self.active
            .as_mut()
            .is_some_and(|a| a.window_mut().resize_window(w, h, rr))
    }
    fn viewport_size(&mut self) -> (i32, i32) {
        self.active
            .as_mut()
            .map_or((0, 0), |a| a.window_mut().drawable_size())
    }
    fn display_cutout_insets(&mut self) -> (i32, i32) {
        (0, 0)
    }
    fn notify_window(&mut self) {
        if let Some(a) = &mut self.active {
            a.window_mut().notify_window();
        }
    }
    fn notify_desktop(&mut self, title: &str, message: &str) {
        let w = WINDOW.load(Ordering::Relaxed);
        crate::desktop_notify::send(w, title, message);
    }
    fn set_motion_blur(&mut self, enabled: bool, strength: i32) {
        match &mut self.active {
            Some(ActiveBackend::Gl(b)) => b.set_motion_blur(enabled, strength),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.set_motion_blur(enabled, strength),
            None => {}
        }
    }
    fn set_color_lut(&mut self, enabled: bool, version: u64, lut_rgba: &[u8]) {
        match &mut self.active {
            Some(ActiveBackend::Gl(b)) => b.set_color_lut(enabled, version, lut_rgba),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.set_color_lut(enabled, version, lut_rgba),
            None => {}
        }
    }
    fn set_shockwaves(&mut self, aspect: f32, waves: &[[f32; 4]]) {
        match &mut self.active {
            Some(ActiveBackend::Gl(b)) => b.set_shockwaves(aspect, waves),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.set_shockwaves(aspect, waves),
            None => {}
        }
    }
    fn is_screen_keyboard_shown(&mut self) -> bool {
        let w = WINDOW.load(Ordering::Relaxed);
        // SAFETY: `w` is null or a live SDL_Window created on this thread.
        !w.is_null() && unsafe { SDL_IsScreenKeyboardShown(w) != 0 }
    }
    fn window_destroy_ntf(&mut self, id: u32) {
        match &mut self.active {
            Some(ActiveBackend::Gl(b)) => b.window_destroy_ntf(id),
            Some(ActiveBackend::Vulkan { vk, .. }) => {
                vk.run_command(&Command::WindowDestroyNtf { window_id: id });
            }
            None => {}
        }
    }
    fn window_create_ntf(&mut self, id: u32) {
        match &mut self.active {
            Some(ActiveBackend::Gl(b)) => b.window_create_ntf(id),
            Some(ActiveBackend::Vulkan { vk, .. }) => {
                vk.run_command(&Command::WindowCreateNtf { window_id: id });
            }
            None => {}
        }
    }
    fn run_buffer(&mut self, buffer: &mut CommandBuffer) {
        match &mut self.active {
            Some(ActiveBackend::Gl(b)) => b.run_buffer(buffer),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.run_buffer(buffer),
            None => buffer.commands.clear(),
        }
    }
    fn read_presented_image_data(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        match &mut self.active {
            Some(ActiveBackend::Gl(b)) => {
                let img = b.presented_image_data()?;
                Some((img.width, img.height, img.data))
            }
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.presented_image_data(),
            None => None,
        }
    }
    fn is_idle(&self) -> bool {
        match &self.active {
            Some(ActiveBackend::Gl(b)) => b.is_idle(),
            _ => true,
        }
    }
    fn wait_for_idle(&mut self) {
        if let Some(ActiveBackend::Gl(b)) = &mut self.active {
            b.wait_for_idle();
        }
    }
    fn is_config_modern_api(&self) -> bool {
        true
    }
    fn caps(&self) -> BackendCaps {
        match &self.active {
            Some(ActiveBackend::Gl(b)) => b.caps(),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.caps(),
            None => BackendCaps::default(),
        }
    }
    fn gpus(&self) -> GpuList {
        match &self.active {
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.gpus().clone(),
            _ => GpuList::default(),
        }
    }
    fn error_string(&self) -> Option<String> {
        match &self.active {
            Some(ActiveBackend::Gl(b)) => b.error_string(),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.error_string(),
            None => None,
        }
    }
    fn vendor_string(&self) -> String {
        match &self.active {
            Some(ActiveBackend::Gl(b)) => b.vendor_string(),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.vendor_string(),
            None => String::new(),
        }
    }
    fn version_string(&self) -> String {
        match &self.active {
            Some(ActiveBackend::Gl(b)) => b.version_string(),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.version_string(),
            None => String::new(),
        }
    }
    fn renderer_string(&self) -> String {
        match &self.active {
            Some(ActiveBackend::Gl(b)) => b.renderer_string(),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.renderer_string(),
            None => String::new(),
        }
    }
    fn fatal_error(&self) -> String {
        match &self.active {
            Some(ActiveBackend::Gl(b)) => b.fatal_error(),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.fatal_error(),
            None => String::new(),
        }
    }
    fn take_warnings(&mut self) -> Option<Vec<String>> {
        if let Some(w) = self.pending_warnings.take() {
            return Some(w);
        }
        match &mut self.active {
            Some(ActiveBackend::Gl(b)) => b.take_warnings(),
            Some(ActiveBackend::Vulkan { vk, .. }) => vk.take_warnings(),
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_modes_include_scales_standard_aspects_and_high_hz_first() {
        let modes = build_android_video_modes(2400, 1080, &[60, 120, 90], 256, 1.0);
        assert_eq!(modes[0].window_width, 2400);
        assert_eq!(modes[0].window_height, 1080);
        assert_eq!(modes[0].refresh_rate, 120);
        assert_eq!(modes[1].refresh_rate, 90);
        assert_eq!(modes[2].refresh_rate, 60);

        // Percentage scale (75% of 2400x1080) and standard 4:3 / 16:9 presets present.
        assert!(modes.iter().any(|m| m.window_width == 1800 && m.window_height == 810));
        assert!(modes.iter().any(|m| m.window_width == 1440 && m.window_height == 1080));
        assert!(modes.iter().any(|m| m.window_width == 1920 && m.window_height == 1080));
        assert!(modes.iter().any(|m| m.window_width == 1280 && m.window_height == 960));
        assert!(modes.iter().any(|m| m.window_width == 1024 && m.window_height == 768));
    }

    #[test]
    fn android_startup_mode_prioritizes_highest_refresh_rate() {
        assert_eq!(
            resolve_android_startup_mode(2400, 1080, &[60, 144, 120], 0, 0, 0),
            (2400, 1080, 144)
        );
        assert_eq!(
            resolve_android_startup_mode(2400, 1080, &[60, 120], 1440, 1080, 90),
            (1440, 1080, 120)
        );
        assert_eq!(
            resolve_android_startup_mode(2400, 1080, &[60, 120], 1280, 960, 60),
            (1280, 960, 60)
        );
    }
}
