//! `CMenus::RenderSettingsGraphics` (`menus_settings_graphics.cpp`).

use std::cell::Cell;
use std::rc::Rc;

use renet_graphics::{Corners, VideoMode};
use renet_text::TEXTALIGN_MC;
use renet_text::TEXTALIGN_ML;
use renet_ui::{
    DropDownState, LINEAR_SCROLLBAR_SCALE, LabelProperties, ListBox, SCROLLBAR_OPTION_DELAYUPDATE,
    SCROLLBAR_OPTION_INFINITE, SCROLLBAR_OPTION_NOCLAMPVALUE, UiCtx, UiId, UiRect,
};

use super::Menus;
use crate::component::Ctx;
use crate::localization::{localize, localize_ctx};

/// `MAX_RESOLUTIONS`.
const MAX_RESOLUTIONS: usize = 256;

/// `EBackendType` (`BACKEND_TYPE_COUNT` entries, `AUTO` last).
const BACKEND_TYPE_OPENGL: usize = 0;
const BACKEND_TYPE_VULKAN: usize = 2;
const BACKEND_TYPE_AUTO: usize = 3;
const BACKEND_TYPE_COUNT: usize = 4;
/// `EGraphicsDriverAgeType`.
const GRAPHICS_DRIVER_AGE_TYPE_LEGACY: usize = 0;
const GRAPHICS_DRIVER_AGE_TYPE_DEFAULT: usize = 1;
const GRAPHICS_DRIVER_AGE_TYPE_MODERN: usize = 2;
const GRAPHICS_DRIVER_AGE_TYPE_COUNT: usize = 3;

fn driver_version(age: usize, backend: usize) -> Option<(&'static str, i32, i32, i32)> {
    match backend {
        BACKEND_TYPE_OPENGL if !cfg!(target_os = "android") => match age {
            GRAPHICS_DRIVER_AGE_TYPE_MODERN => Some(("OpenGL", 3, 3, 0)),
            _ => None,
        },
        BACKEND_TYPE_VULKAN => match age {
            GRAPHICS_DRIVER_AGE_TYPE_DEFAULT => Some(("Vulkan", 1, 1, 0)),
            _ => None,
        },
        _ => None,
    }
}

/// `SMenuBackendInfo`.
#[derive(Clone, Copy, Default)]
struct MenuBackendInfo {
    major: i32,
    minor: i32,
    patch: i32,
    backend_name: &'static str,
    found: bool,
}

/// The function statics of `RenderSettingsGraphics`.
pub struct GraphicsState {
    was_init: bool,
    modes: Vec<VideoMode>,
    gfx_fsaa_samples: i32,
    gfx_backend_changed: bool,
    gfx_gpu_changed: bool,
    init_display_all_video_modes: i32,
    modes_reload: Rc<Cell<bool>>,
    list_box: ListBox,
    mode_ids: Vec<UiId>,
    window_mode_drop_down: DropDownState,
    screen_drop_down: DropDownState,
    backend_drop_down: DropDownState,
    gpu_drop_down: DropDownState,
    old_selected_backend: i32,
    old_selected_gpu: i32,
    vsync_id: UiId,
    fsaa_id: UiId,
    high_detail_id: UiId,
    show_fps_id: UiId,
    refresh_rate_id: UiId,
    ui_color_id: UiId,
    ui_color_reset_id: UiId,
}

impl Default for GraphicsState {
    fn default() -> Self {
        GraphicsState {
            was_init: false,
            modes: Vec::new(),
            gfx_fsaa_samples: 0,
            gfx_backend_changed: false,
            gfx_gpu_changed: false,
            init_display_all_video_modes: 0,
            modes_reload: Rc::new(Cell::new(false)),
            list_box: ListBox::new(),
            mode_ids: (0..MAX_RESOLUTIONS).map(|_| UiId::new_unique()).collect(),
            window_mode_drop_down: DropDownState::new(),
            screen_drop_down: DropDownState::new(),
            backend_drop_down: DropDownState::new(),
            gpu_drop_down: DropDownState::new(),
            old_selected_backend: -1,
            old_selected_gpu: -1,
            vsync_id: UiId::new_unique(),
            fsaa_id: UiId::new_unique(),
            high_detail_id: UiId::new_unique(),
            show_fps_id: UiId::new_unique(),
            refresh_rate_id: UiId::new_unique(),
            ui_color_id: UiId::new_unique(),
            ui_color_reset_id: UiId::new_unique(),
        }
    }
}

fn gcd(a: i32, b: i32) -> i32 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Upstream the frontend and the menus share `g_Config`; here the frontend
/// keeps a copy, so the menus hand it the current values before a call
/// that reads them and take back what it wrote.
fn push_gfx_config(ctx: &Ctx<'_>, g: &mut renet_graphics::GfxConfig) {
    let c = ctx.config();
    g.gfx_screen = c.gfx_screen;
    g.gfx_screen_width = c.gfx_screen_width;
    g.gfx_screen_height = c.gfx_screen_height;
    g.gfx_screen_refresh_rate = c.gfx_screen_refresh_rate;
    g.gfx_borderless = c.gfx_borderless;
    g.gfx_fullscreen = c.gfx_fullscreen;
    g.gfx_vsync = c.gfx_vsync;
    g.gfx_fsaa_samples = c.gfx_fsaa_samples;
}

fn pull_gfx_config(ctx: &mut Ctx<'_>, g: &renet_graphics::GfxConfig) {
    let c = ctx.client.config_mut();
    c.gfx_screen = g.gfx_screen;
    c.gfx_screen_width = g.gfx_screen_width;
    c.gfx_screen_height = g.gfx_screen_height;
    c.gfx_screen_refresh_rate = g.gfx_screen_refresh_rate;
    c.gfx_borderless = g.gfx_borderless;
    c.gfx_fullscreen = g.gfx_fullscreen;
    c.gfx_vsync = g.gfx_vsync;
}

impl Menus {
    /// `RenderSettingsGraphics`.
    pub(super) fn render_settings_graphics(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        let mut st = std::mem::take(&mut self.settings.graphics);
        self.render_settings_graphics_impl(ui, ctx, main_view, &mut st);
        self.settings.graphics = st;
    }

    fn render_settings_graphics_impl(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
        st: &mut GraphicsState,
    ) {
        let mut check_settings = false;

        if !st.was_init {
            st.was_init = true;
            st.modes = ui.gfx.video_modes(MAX_RESOLUTIONS, ctx.config().gfx_screen);
            st.gfx_fsaa_samples = ctx.config().gfx_fsaa_samples;
            st.init_display_all_video_modes = ctx.config().gfx_display_all_video_modes;

            let reload = st.modes_reload.clone();
            ui.gfx
                .add_window_prop_change_listener(Box::new(move || reload.set(true)));
        }

        if st.modes_reload.get()
            || ctx.config().gfx_display_all_video_modes != st.init_display_all_video_modes
        {
            ui.gfx.config.gfx_display_all_video_modes = ctx.config().gfx_display_all_video_modes;
            st.modes = ui.gfx.video_modes(MAX_RESOLUTIONS, ctx.config().gfx_screen);
            st.modes_reload.set(false);
            st.init_display_all_video_modes = ctx.config().gfx_display_all_video_modes;
        }

        let (main_view, mode_list) = main_view.v_split_left(350.0);
        let (mode_label, mode_list) = mode_list.h_split_top(24.0);
        let (mut main_view, _) = main_view.v_split_left(340.0);

        // display mode list
        const ROW_HEIGHT_RES_LIST: f32 = 22.0;
        const FONT_SIZE_RES_LIST_HEADER: f32 = 12.0;
        const FONT_SIZE_RES_LIST: f32 = 10.0;

        {
            let c = ctx.config();
            let g = gcd(c.gfx_screen_width, c.gfx_screen_height).max(1);
            let scale = ui.gfx.screen_hidpi_scale();
            let buf = format!(
                "{}: {}x{} @{}hz ({}:{})",
                localize("Current"),
                (c.gfx_screen_width as f32 * scale) as i32,
                (c.gfx_screen_height as f32 * scale) as i32,
                c.gfx_screen_refresh_rate,
                c.gfx_screen_width / g,
                c.gfx_screen_height / g
            );
            ui.do_label(
                &mode_label,
                &buf,
                FONT_SIZE_RES_LIST_HEADER,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
        }

        let mut old_selected = -1;
        let popup_open = ui.ui.is_popup_open();
        st.list_box.set_active(!popup_open);
        st.list_box.do_start(
            ui,
            ROW_HEIGHT_RES_LIST,
            st.modes.len() as i32,
            1,
            3,
            old_selected,
            Some(&mode_list),
            true,
            Corners::ALL,
            false,
        );

        for (i, mode) in st.modes.iter().enumerate() {
            let c = ctx.config();
            if c.gfx_screen_width == mode.window_width
                && c.gfx_screen_height == mode.window_height
                && c.gfx_screen_refresh_rate == mode.refresh_rate
            {
                old_selected = i as i32;
            }

            let item = st
                .list_box
                .do_next_item(ui, st.mode_ids[i], old_selected == i as i32, 5.0);
            if !item.visible {
                continue;
            }

            let g = gcd(mode.window_width, mode.window_height).max(1);
            let buf = format!(
                " {}x{} @{}hz ({}:{})",
                mode.canvas_width,
                mode.canvas_height,
                mode.refresh_rate,
                mode.window_width / g,
                mode.window_height / g
            );
            ui.do_label(
                &item.rect,
                &buf,
                FONT_SIZE_RES_LIST,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
        }

        let new_selected = st.list_box.do_end(ui);
        if old_selected != new_selected && new_selected >= 0 {
            let mode = st.modes[new_selected as usize];
            let c = ctx.client.config_mut();
            c.gfx_screen_width = mode.window_width;
            c.gfx_screen_height = mode.window_height;
            c.gfx_screen_refresh_rate = mode.refresh_rate;
            push_gfx_config(ctx, &mut ui.gfx.config);
            ui.gfx.resize_to_screen();
            let g = ui.gfx.config.clone();
            pull_gfx_config(ctx, &g);
        }

        // switches
        if !cfg!(target_os = "android") {
            let (window_mode_drop_down, rest) = main_view.h_split_top(20.0);
            main_view = rest;

            let window_modes = [
                localize("Windowed"),
                localize("Windowed borderless"),
                localize("Windowed fullscreen"),
                localize("Desktop fullscreen"),
                localize("Fullscreen"),
            ];
            let window_mode_strs: Vec<&str> = window_modes.iter().map(String::as_str).collect();

            let c = ctx.config();
            let old_window_mode = if c.gfx_fullscreen != 0 {
                if c.gfx_fullscreen == 1 {
                    4
                } else if c.gfx_fullscreen == 2 {
                    3
                } else {
                    2
                }
            } else if c.gfx_borderless != 0 {
                1
            } else {
                0
            };

            let new_window_mode = ui.do_drop_down(
                &window_mode_drop_down,
                old_window_mode,
                &window_mode_strs,
                &mut st.window_mode_drop_down,
            );
            if old_window_mode != new_window_mode {
                let (fullscreen, borderless) = match new_window_mode {
                    0 => (0, false),
                    1 => (0, true),
                    2 => (3, false),
                    3 => (2, false),
                    _ => (1, false),
                };
                push_gfx_config(ctx, &mut ui.gfx.config);
                ui.gfx.set_window_params(fullscreen, borderless);
                let g = ui.gfx.config.clone();
                pull_gfx_config(ctx, &g);
            }
        }

        let num_screens = ui.gfx.num_screens();
        if num_screens > 1 {
            let rest = main_view.h_split_top(2.0).1;
            let (screen_drop_down, rest) = rest.h_split_top(20.0);
            main_view = rest;

            let screen_names: Vec<String> = (0..num_screens)
                .map(|i| format!("{} {}: {}", localize("Screen"), i, ui.gfx.screen_name(i)))
                .collect();
            let screen_strs: Vec<&str> = screen_names.iter().map(String::as_str).collect();

            let cur = ctx.config().gfx_screen;
            let new_screen = ui.do_drop_down(
                &screen_drop_down,
                cur,
                &screen_strs,
                &mut st.screen_drop_down,
            );
            if new_screen != cur {
                push_gfx_config(ctx, &mut ui.gfx.config);
                ui.gfx.switch_window_screen(new_screen, true);
                let g = ui.gfx.config.clone();
                pull_gfx_config(ctx, &g);
            }
        }

        main_view = main_view.h_split_top(2.0).1;
        let (button, rest) = main_view.h_split_top(20.0);
        main_view = rest;
        let buf = format!("{} ({})", localize("V-Sync"), localize("may cause delay"));
        let vsync = ctx.config().gfx_vsync;
        if self.do_button_checkbox(ui, st.vsync_id, &buf, vsync != 0, &button) != 0 {
            push_gfx_config(ctx, &mut ui.gfx.config);
            ui.gfx.set_vsync(vsync == 0);
            let g = ui.gfx.config.clone();
            pull_gfx_config(ctx, &g);
        }

        let mut multi_sampling_changed = false;
        let (button, rest) = main_view.h_split_top(20.0);
        main_view = rest;
        let buf = format!(
            "{} ({})",
            localize("FSAA samples"),
            localize("may cause delay")
        );
        let fsaa = ctx.config().gfx_fsaa_samples;
        let mouse_button = self.do_button_checkbox_number(ui, st.fsaa_id, &buf, fsaa, &button);
        let cur_fsaa = if fsaa == 0 { 1 } else { fsaa };
        let log2 = |v: i32| (v as f64).log2() as i32;
        if mouse_button == 1 {
            // inc
            let mut v = 2f64.powi(log2(cur_fsaa) + 1) as i32;
            if v > 64 {
                v = 0;
            }
            ctx.client.config_mut().gfx_fsaa_samples = v;
            multi_sampling_changed = true;
        } else if mouse_button == 2 {
            // dec
            let v = if cur_fsaa == 1 {
                64
            } else if cur_fsaa == 2 {
                0
            } else {
                2f64.powi(log2(cur_fsaa) - 1) as i32
            };
            ctx.client.config_mut().gfx_fsaa_samples = v;
            multi_sampling_changed = true;
        }

        let mut multi_sampling_count_backend = 0u32;
        if multi_sampling_changed {
            let requested = ctx.config().gfx_fsaa_samples;
            if ui
                .gfx
                .set_multi_sampling(requested as u32, &mut multi_sampling_count_backend)
            {
                // try again with 0 if mouse click was increasing multi sampling
                // else just accept the current value as is
                if requested as u32 > multi_sampling_count_backend && mouse_button == 1 {
                    ui.gfx
                        .set_multi_sampling(0, &mut multi_sampling_count_backend);
                }
                ctx.client.config_mut().gfx_fsaa_samples = multi_sampling_count_backend as i32;
            } else {
                check_settings = true;
            }
            ui.gfx.config.gfx_fsaa_samples = ctx.config().gfx_fsaa_samples;
        }

        let (button, rest) = main_view.h_split_top(20.0);
        main_view = rest;
        let checked = ctx.config().gfx_high_detail != 0;
        if self.do_button_checkbox(
            ui,
            st.high_detail_id,
            &localize("High Detail"),
            checked,
            &button,
        ) != 0
        {
            ctx.client.config_mut().gfx_high_detail ^= 1;
        }
        ui.do_tooltip(
            st.high_detail_id,
            &button,
            &localize("Allows maps to render with more detail"),
            -1.0,
        );

        let (button, rest) = main_view.h_split_top(20.0);
        main_view = rest;
        let checked = ctx.config().cl_showfps != 0;
        if self.do_button_checkbox(ui, st.show_fps_id, &localize("Show FPS"), checked, &button) != 0
        {
            ctx.client.config_mut().cl_showfps ^= 1;
        }
        ui.do_tooltip(
            st.show_fps_id,
            &button,
            &localize("Renders your frame rate in the top right"),
            -1.0,
        );

        let (button, rest) = main_view.h_split_top(20.0);
        main_view = rest;
        let suffix = format!(" {}", localize_ctx("Hz", "Hertz"));
        let mut v = ctx.config().gfx_refresh_rate;
        if ui.do_scrollbar_option(
            st.refresh_rate_id,
            &mut v,
            &button,
            &localize("Refresh Rate"),
            10,
            1000,
            &LINEAR_SCROLLBAR_SCALE,
            SCROLLBAR_OPTION_INFINITE
                | SCROLLBAR_OPTION_NOCLAMPVALUE
                | SCROLLBAR_OPTION_DELAYUPDATE,
            &suffix,
        ) {
            ctx.client.config_mut().gfx_refresh_rate = v;
        }

        main_view = main_view.h_split_top(2.0).1;
        let mut ui_color = ctx.config().ui_color;
        let default_ui_color = {
            let c = renet_console::ColorHSLA::from_packed(0xE4A0_46AF, true);
            renet_ui::color::hsl_to_rgb(renet_ui::color::ColorHsla::new(c.x, c.y, c.z, c.a))
        };
        self.do_line_color_picker(
            ui,
            st.ui_color_reset_id,
            25.0,
            13.0,
            2.0,
            &mut main_view,
            &localize("UI Color"),
            &mut ui_color,
            st.ui_color_id,
            default_ui_color,
            false,
            None,
            true,
        );
        if ui_color != ctx.config().ui_color {
            ctx.client.config_mut().ui_color = ui_color;
        }

        // Backend list
        let mut supported =
            [[MenuBackendInfo::default(); GRAPHICS_DRIVER_AGE_TYPE_COUNT]; BACKEND_TYPE_COUNT];
        let mut found_backend_count = 0u32;
        for (i, infos) in supported.iter_mut().enumerate() {
            if i == BACKEND_TYPE_AUTO {
                continue;
            }
            for (n, info) in infos.iter_mut().enumerate() {
                if let Some((name, major, minor, patch)) = driver_version(n, i) {
                    info.backend_name = name;
                    info.major = major;
                    info.minor = minor;
                    info.patch = patch;
                    // don't count blocked opengl drivers
                    if i != BACKEND_TYPE_OPENGL
                        || n == GRAPHICS_DRIVER_AGE_TYPE_LEGACY
                        || ctx.config().gfx_driver_is_blocked == 0
                    {
                        info.found = true;
                        found_backend_count += 1;
                    }
                }
            }
        }

        if found_backend_count > 1 {
            main_view = main_view.h_split_top(10.0).1;
            let (text, rest) = main_view.h_split_top(20.0);
            let rest = rest.h_split_top(2.0).1;
            let (backend_drop_down, rest) = rest.h_split_top(20.0);
            main_view = rest;
            ui.do_label(
                &text,
                &localize("Renderer"),
                16.0,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );

            let mut backend_count = found_backend_count as usize + 1;
            let mut names: Vec<String> = vec![String::new(); backend_count];
            let mut infos: Vec<MenuBackendInfo> = vec![MenuBackendInfo::default(); backend_count];

            let defaults = renet_console::Config::default();
            let is_info_default = |info: &MenuBackendInfo| {
                info.backend_name
                    .eq_ignore_ascii_case(&defaults.gfx_backend)
                    && info.major == defaults.gfx_gl_major
                    && info.minor == defaults.gfx_gl_minor
                    && info.patch == defaults.gfx_gl_patch
            };

            let c = ctx.config();
            let mut old_selected_backend = -1;
            let mut cur_counter = 0usize;
            for infos_i in supported.iter() {
                for info in infos_i.iter() {
                    if info.found {
                        let is_default = is_info_default(info);
                        names[cur_counter] = format!(
                            "{} ({}.{}.{}){}{}",
                            info.backend_name,
                            info.major,
                            info.minor,
                            info.patch,
                            if is_default { " - " } else { "" },
                            if is_default {
                                localize("default")
                            } else {
                                String::new()
                            }
                        );
                        if info.backend_name.eq_ignore_ascii_case(&c.gfx_backend)
                            && c.gfx_gl_major == info.major
                            && c.gfx_gl_minor == info.minor
                            && c.gfx_gl_patch == info.patch
                        {
                            old_selected_backend = cur_counter as i32;
                        }
                        infos[cur_counter] = *info;
                        cur_counter += 1;
                    }
                }
            }

            if old_selected_backend != -1 {
                // no custom selected
                backend_count -= 1;
            } else {
                // custom selected one
                names[cur_counter] = format!(
                    "{} ({} {}.{}.{})",
                    localize("custom"),
                    c.gfx_backend,
                    c.gfx_gl_major,
                    c.gfx_gl_minor,
                    c.gfx_gl_patch
                );
                old_selected_backend = cur_counter as i32;
                infos[cur_counter] = MenuBackendInfo {
                    backend_name: "custom",
                    major: c.gfx_gl_major,
                    minor: c.gfx_gl_minor,
                    patch: c.gfx_gl_patch,
                    found: false,
                };
            }

            if st.old_selected_backend == -1 {
                st.old_selected_backend = old_selected_backend;
            }

            let strs: Vec<&str> = names[..backend_count].iter().map(String::as_str).collect();
            let new_backend = ui.do_drop_down(
                &backend_drop_down,
                old_selected_backend,
                &strs,
                &mut st.backend_drop_down,
            );
            if old_selected_backend != new_backend {
                let info = infos[new_backend as usize];
                let c = ctx.client.config_mut();
                c.gfx_backend = info.backend_name.to_owned();
                c.gfx_gl_major = info.major;
                c.gfx_gl_minor = info.minor;
                c.gfx_gl_patch = info.patch;

                check_settings = true;
                st.gfx_backend_changed = st.old_selected_backend != new_backend;
            }
        }

        let gpu_list = ui.gfx.gpus();
        if gpu_list.gpus.len() > 1 {
            main_view = main_view.h_split_top(10.0).1;
            let (text, rest) = main_view.h_split_top(20.0);
            let rest = rest.h_split_top(2.0).1;
            let (gpu_drop_down, rest) = rest.h_split_top(20.0);
            let _ = rest;
            ui.do_label(
                &text,
                &localize("Graphics card"),
                16.0,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );

            let gpu_count = gpu_list.gpus.len() + 1;
            let mut names: Vec<String> = Vec::with_capacity(gpu_count);
            let mut old_selected_gpu = -1;
            let cur_gpu = ctx.config().gfx_gpu_name.as_str();
            for i in 0..gpu_count {
                if i == 0 {
                    names.push(format!("{} ({})", localize("auto"), gpu_list.auto_gpu.name));
                    if cur_gpu == "auto" {
                        old_selected_gpu = 0;
                    }
                } else {
                    let gpu_name = &gpu_list.gpus[i - 1].name;
                    names.push(gpu_name.clone());
                    if cur_gpu == gpu_name {
                        old_selected_gpu = i as i32;
                    }
                }
            }

            if st.old_selected_gpu == -1 {
                st.old_selected_gpu = old_selected_gpu;
            }

            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let new_gpu = ui.do_drop_down(
                &gpu_drop_down,
                old_selected_gpu,
                &strs,
                &mut st.gpu_drop_down,
            );
            if old_selected_gpu != new_gpu {
                ctx.client.config_mut().gfx_gpu_name = if new_gpu == 0 {
                    "auto".to_owned()
                } else {
                    gpu_list.gpus[new_gpu as usize - 1].name.clone()
                };
                check_settings = true;
                st.gfx_gpu_changed = st.old_selected_gpu != new_gpu;
            }
        }

        // check if the new settings require a restart
        if check_settings {
            self.need_restart_graphics = !(st.gfx_fsaa_samples == ctx.config().gfx_fsaa_samples
                && !st.gfx_backend_changed
                && !st.gfx_gpu_changed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_expected_backends_are_offered() {
        let mut offered = Vec::new();
        for backend in 0..BACKEND_TYPE_COUNT {
            if backend == BACKEND_TYPE_AUTO {
                continue;
            }
            for age in 0..GRAPHICS_DRIVER_AGE_TYPE_COUNT {
                if let Some(v) = driver_version(age, backend) {
                    offered.push(v);
                }
            }
        }
        if cfg!(target_os = "android") {
            assert_eq!(offered, vec![("Vulkan", 1, 1, 0)]);
        } else {
            assert_eq!(offered, vec![("OpenGL", 3, 3, 0), ("Vulkan", 1, 1, 0)]);
        }
    }
}
