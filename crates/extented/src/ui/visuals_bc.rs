//! Visuals UI blocks for Gradient, 3D Particles, Weapon Lasers, and Motion Blur.
// THX best client

use renet_graphics::ColorRgba;
use renet_ui::{ScrollRegion, UiCtx, UiId, UiRect};

use super::ExtentedUiHost;
use super::widgets::{
    ExtColorPickerState, ExtDropDownState, ExtSliderState, ExtToggleSelectorState, ROW_HEIGHT,
    SectionBoxOptions, ToggleSelectorLayout, begin_section_box, ext_checkbox, ext_color_picker,
    ext_dropdown, ext_slider, ext_toggle_selector, next_row, next_rows,
};
use crate::commands::{
    CMD_LASER_GLOW, CMD_LASER_GLOW_COLOR, CMD_LASER_GLOW_MODE, CMD_LASER_GLOW_POWER,
    CMD_MOTION_BLUR, CMD_MOTION_BLUR_STRENGTH, CMD_NAMEPLATE_GRADIENT,
    CMD_NAMEPLATE_GRADIENT_ANIMATE_SPEED, CMD_NAMEPLATE_GRADIENT_CLAN,
    CMD_NAMEPLATE_GRADIENT_COLOR_COUNT, CMD_NAMEPLATE_GRADIENT_COLOR1,
    CMD_NAMEPLATE_GRADIENT_COLOR2, CMD_NAMEPLATE_GRADIENT_COLOR3, CMD_NAMEPLATE_GRADIENT_COLOR4,
    CMD_NAMEPLATE_GRADIENT_MODE, CMD_NAMEPLATE_GRADIENT_TARGET, CMD_PARTICLES_3D,
    CMD_PARTICLES_3D_ALPHA, CMD_PARTICLES_3D_COLLIDE, CMD_PARTICLES_3D_COLOR,
    CMD_PARTICLES_3D_COLOR_MODE, CMD_PARTICLES_3D_CURSOR_PHYSICS, CMD_PARTICLES_3D_DENSITY,
    CMD_PARTICLES_3D_DEPTH, CMD_PARTICLES_3D_GLOW, CMD_PARTICLES_3D_IN_MENU,
    CMD_PARTICLES_3D_ONLY_ENTITIES, CMD_PARTICLES_3D_PUSH_RADIUS, CMD_PARTICLES_3D_PUSH_STRENGTH,
    CMD_PARTICLES_3D_SIZE_MAX, CMD_PARTICLES_3D_SPEED, CMD_PARTICLES_3D_TARGET,
    CMD_PARTICLES_3D_TYPE, CMD_SHOTGUN_GLOW, CMD_SHOTGUN_GLOW_COLOR, CMD_SHOTGUN_GLOW_MODE,
    CMD_SHOTGUN_GLOW_POWER,
};
use crate::config::ExtentedConfig;
use crate::features::{
    DEFAULT_GRADIENT_COLOR1, DEFAULT_GRADIENT_COLOR2, DEFAULT_GRADIENT_COLOR3,
    DEFAULT_GRADIENT_COLOR4, DEFAULT_LASER_GLOW_COLOR, DEFAULT_PARTICLES_3D_COLOR,
    DEFAULT_SHOTGUN_GLOW_COLOR, GRADIENT_MODE_CUSTOM, PARTICLE_3D_COLOR_CUSTOM, unpack_hsla_color,
};

pub(super) struct VisualsBcUiState {
    pub gradient_nick_id: UiId,
    pub gradient_clan_id: UiId,
    pub gradient_speed: ExtSliderState,
    pub gradient_mode: ExtDropDownState,
    pub gradient_target: ExtDropDownState,
    pub gradient_color_count: ExtDropDownState,
    pub gradient_colors: [ExtColorPickerState; 4],
    pub p3d_enable_id: UiId,
    pub p3d_only_entities_id: UiId,
    pub p3d_in_menu_id: UiId,
    pub p3d_type: ExtDropDownState,
    pub p3d_density: ExtSliderState,
    pub p3d_size: ExtSliderState,
    pub p3d_speed: ExtSliderState,
    pub p3d_depth: ExtSliderState,
    pub p3d_alpha: ExtSliderState,
    pub p3d_target: ExtDropDownState,
    pub p3d_cursor_physics_id: UiId,
    pub p3d_push_radius: ExtSliderState,
    pub p3d_push_strength: ExtSliderState,
    pub p3d_collide_id: UiId,
    pub p3d_color_mode: ExtToggleSelectorState,
    pub p3d_color: ExtColorPickerState,
    pub p3d_glow_id: UiId,
    pub wl_weapon_idx: i32,
    pub wl_weapon_toggle: ExtToggleSelectorState,
    pub wl_enable_id: UiId,
    pub wl_power: ExtSliderState,
    pub wl_color: ExtColorPickerState,
    pub wl_mode: ExtDropDownState,
    pub motion_blur_id: UiId,
    pub motion_blur_strength: ExtSliderState,
}

impl Default for VisualsBcUiState {
    fn default() -> Self {
        Self {
            gradient_nick_id: UiId::new_unique(),
            gradient_clan_id: UiId::new_unique(),
            gradient_speed: ExtSliderState::default(),
            gradient_mode: ExtDropDownState::default(),
            gradient_target: ExtDropDownState::default(),
            gradient_color_count: ExtDropDownState::default(),
            gradient_colors: std::array::from_fn(|_| ExtColorPickerState::default()),
            p3d_enable_id: UiId::new_unique(),
            p3d_only_entities_id: UiId::new_unique(),
            p3d_in_menu_id: UiId::new_unique(),
            p3d_type: ExtDropDownState::default(),
            p3d_density: ExtSliderState::default(),
            p3d_size: ExtSliderState::default(),
            p3d_speed: ExtSliderState::default(),
            p3d_depth: ExtSliderState::default(),
            p3d_alpha: ExtSliderState::default(),
            p3d_target: ExtDropDownState::default(),
            p3d_cursor_physics_id: UiId::new_unique(),
            p3d_push_radius: ExtSliderState::default(),
            p3d_push_strength: ExtSliderState::default(),
            p3d_collide_id: UiId::new_unique(),
            p3d_color_mode: ExtToggleSelectorState::default(),
            p3d_color: ExtColorPickerState::default(),
            p3d_glow_id: UiId::new_unique(),
            wl_weapon_idx: 0,
            wl_weapon_toggle: ExtToggleSelectorState::default(),
            wl_enable_id: UiId::new_unique(),
            wl_power: ExtSliderState::default(),
            wl_color: ExtColorPickerState::default(),
            wl_mode: ExtDropDownState::default(),
            motion_blur_id: UiId::new_unique(),
            motion_blur_strength: ExtSliderState::default(),
        }
    }
}

pub(super) fn render_gradient_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut VisualsBcUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let active = cfg.nameplate_gradient != 0 || cfg.nameplate_gradient_clan != 0;
    let custom_mode = active && cfg.nameplate_gradient_mode == GRADIENT_MODE_CUSTOM;
    let color_count = cfg.nameplate_gradient_color_count.clamp(2, 4) as usize;
    let rows = 2 + if active { 3 } else { 0 } + if custom_mode { 1 + color_count } else { 0 };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Gradient"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let r_nick = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.gradient_nick_id,
        &host.localize("Gradient nicknames"),
        &mut cfg.nameplate_gradient,
        &r_nick,
        ROW_HEIGHT,
        &CMD_NAMEPLATE_GRADIENT,
    );
    let r_clan = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.gradient_clan_id,
        &host.localize("Gradient clans"),
        &mut cfg.nameplate_gradient_clan,
        &r_clan,
        ROW_HEIGHT,
        &CMD_NAMEPLATE_GRADIENT_CLAN,
    );
    if !active {
        return changed;
    }

    changed |= render_gradient_options(ui, &mut area, state, cfg, host, custom_mode, color_count);
    changed
}

fn render_gradient_options(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    state: &mut VisualsBcUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
    custom_mode: bool,
    color_count: usize,
) -> bool {
    let mut changed = false;
    let r_speed = next_row(area);
    changed |= ext_slider(
        ui,
        host,
        &state.gradient_speed,
        &mut cfg.nameplate_gradient_animate_speed,
        &r_speed,
        &host.localize("Animate speed"),
        0,
        100,
        0,
        "%",
        &CMD_NAMEPLATE_GRADIENT_ANIMATE_SPEED,
    );

    let r_mode = next_row(area);
    let modes = [
        host.localize("Skin"),
        host.localize("Custom"),
        host.localize("Rainbow"),
    ];
    let mode_refs: Vec<&str> = modes.iter().map(String::as_str).collect();
    let next_mode = ext_dropdown(
        ui,
        host,
        &mut state.gradient_mode,
        &r_mode,
        &host.localize("Mode"),
        cfg.nameplate_gradient_mode.clamp(0, 2),
        &mode_refs,
        &CMD_NAMEPLATE_GRADIENT_MODE,
    );
    if next_mode != cfg.nameplate_gradient_mode {
        cfg.nameplate_gradient_mode = next_mode;
        changed = true;
    }

    let r_target = next_row(area);
    let targets = [
        host.localize("Own"),
        host.localize("Others"),
        host.localize("All"),
    ];
    let target_refs: Vec<&str> = targets.iter().map(String::as_str).collect();
    let next_target = ext_dropdown(
        ui,
        host,
        &mut state.gradient_target,
        &r_target,
        &host.localize("Apply to"),
        cfg.nameplate_gradient_target.clamp(0, 2),
        &target_refs,
        &CMD_NAMEPLATE_GRADIENT_TARGET,
    );
    if next_target != cfg.nameplate_gradient_target {
        cfg.nameplate_gradient_target = next_target;
        changed = true;
    }

    if custom_mode {
        changed |= render_gradient_custom_colors(ui, area, state, cfg, host, color_count);
    }
    changed
}

fn render_gradient_custom_colors(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    state: &mut VisualsBcUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
    color_count: usize,
) -> bool {
    let mut changed = false;
    let r_count = next_row(area);
    let counts = ["2", "3", "4"];
    let next_count = ext_dropdown(
        ui,
        host,
        &mut state.gradient_color_count,
        &r_count,
        &host.localize("Color count"),
        cfg.nameplate_gradient_color_count.clamp(2, 4) - 2,
        &counts,
        &CMD_NAMEPLATE_GRADIENT_COLOR_COUNT,
    ) + 2;
    if next_count != cfg.nameplate_gradient_color_count {
        cfg.nameplate_gradient_color_count = next_count;
        changed = true;
    }

    let labels = ["Color 1", "Color 2", "Color 3", "Color 4"];
    let defaults = [
        DEFAULT_GRADIENT_COLOR1,
        DEFAULT_GRADIENT_COLOR2,
        DEFAULT_GRADIENT_COLOR3,
        DEFAULT_GRADIENT_COLOR4,
    ];
    let cmds = [
        &CMD_NAMEPLATE_GRADIENT_COLOR1,
        &CMD_NAMEPLATE_GRADIENT_COLOR2,
        &CMD_NAMEPLATE_GRADIENT_COLOR3,
        &CMD_NAMEPLATE_GRADIENT_COLOR4,
    ];
    let fields = [
        &mut cfg.nameplate_gradient_color1,
        &mut cfg.nameplate_gradient_color2,
        &mut cfg.nameplate_gradient_color3,
        &mut cfg.nameplate_gradient_color4,
    ];
    for i in 0..color_count {
        let r_col = next_row(area);
        let label = host.localize(labels[i]);
        changed |= ext_color_picker(
            ui,
            host,
            &state.gradient_colors[i],
            &r_col,
            &label,
            fields[i],
            unpack_hsla_color(defaults[i], 1.0),
            cmds[i],
        );
    }
    changed
}

pub(super) fn render_particles_3d_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut VisualsBcUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.particles_3d != 0;
    let custom_col = enabled && cfg.particles_3d_color_mode == PARTICLE_3D_COLOR_CUSTOM;
    let rows = if enabled {
        16 + usize::from(custom_col)
    } else {
        1
    };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("3D Particles"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let r_enable = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.p3d_enable_id,
        &host.localize("Enable"),
        &mut cfg.particles_3d,
        &r_enable,
        ROW_HEIGHT,
        &CMD_PARTICLES_3D,
    );
    if !enabled {
        return changed;
    }

    changed |= render_particles_3d_visibility_and_shape(ui, &mut area, state, cfg, host);
    changed |= render_particles_3d_physics_and_color(ui, &mut area, state, cfg, host, custom_col);
    changed
}

fn render_particles_3d_visibility_and_shape(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    state: &mut VisualsBcUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let mut changed = false;
    let r_ent = next_row(area);
    changed |= ext_checkbox(
        ui,
        host,
        state.p3d_only_entities_id,
        &host.localize("Only when entities are shown"),
        &mut cfg.particles_3d_only_entities,
        &r_ent,
        ROW_HEIGHT,
        &CMD_PARTICLES_3D_ONLY_ENTITIES,
    );
    let r_menu = next_row(area);
    changed |= ext_checkbox(
        ui,
        host,
        state.p3d_in_menu_id,
        &host.localize("Show in menu"),
        &mut cfg.particles_3d_in_menu,
        &r_menu,
        ROW_HEIGHT,
        &CMD_PARTICLES_3D_IN_MENU,
    );

    let r_type = next_row(area);
    let types = [
        host.localize("Cube"),
        host.localize("Heart"),
        host.localize("Snowflake"),
        host.localize("Mixed"),
    ];
    let type_refs: Vec<&str> = types.iter().map(String::as_str).collect();
    let next_type = ext_dropdown(
        ui,
        host,
        &mut state.p3d_type,
        &r_type,
        &host.localize("Particle type"),
        cfg.particles_3d_type.clamp(0, 3),
        &type_refs,
        &CMD_PARTICLES_3D_TYPE,
    );
    if next_type != cfg.particles_3d_type {
        cfg.particles_3d_type = next_type;
        changed = true;
    }

    let r_density = next_row(area);
    changed |= ext_slider(
        ui,
        host,
        &state.p3d_density,
        &mut cfg.particles_3d_density,
        &r_density,
        &host.localize("Density"),
        1,
        600,
        0,
        "",
        &CMD_PARTICLES_3D_DENSITY,
    );

    let r_size = next_row(area);
    changed |= ext_slider(
        ui,
        host,
        &state.p3d_size,
        &mut cfg.particles_3d_size_max,
        &r_size,
        &host.localize("Size"),
        2,
        200,
        0,
        "",
        &CMD_PARTICLES_3D_SIZE_MAX,
    );
    changed
}

fn render_particles_3d_physics_and_color(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    state: &mut VisualsBcUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
    custom_col: bool,
) -> bool {
    let mut changed = false;
    let sliders = [
        (&state.p3d_speed, &mut cfg.particles_3d_speed, "Speed", 1, 500, "", &CMD_PARTICLES_3D_SPEED),
        (&state.p3d_depth, &mut cfg.particles_3d_depth, "Depth", 10, 1000, "", &CMD_PARTICLES_3D_DEPTH),
        (&state.p3d_alpha, &mut cfg.particles_3d_alpha, "Opacity", 1, 100, "%", &CMD_PARTICLES_3D_ALPHA),
    ];
    for (slider, field, label, min, max, unit, cmd) in sliders {
        let r = next_row(area);
        changed |= ext_slider(ui, host, slider, field, &r, &host.localize(label), min, max, 0, unit, cmd);
    }

    let r_target = next_row(area);
    let targets = [
        host.localize("Tee"),
        host.localize("Cursor"),
        host.localize("Tee & Cursor"),
        host.localize("Off"),
    ];
    let target_refs: Vec<&str> = targets.iter().map(String::as_str).collect();
    let next_target = ext_dropdown(
        ui,
        host,
        &mut state.p3d_target,
        &r_target,
        &host.localize("In-game reaction"),
        cfg.particles_3d_target.clamp(0, 3),
        &target_refs,
        &CMD_PARTICLES_3D_TARGET,
    );
    if next_target != cfg.particles_3d_target {
        cfg.particles_3d_target = next_target;
        changed = true;
    }

    let r_cursor_physics = next_row(area);
    changed |= ext_checkbox(
        ui,
        host,
        state.p3d_cursor_physics_id,
        &host.localize("Cursor physics"),
        &mut cfg.particles_3d_cursor_physics,
        &r_cursor_physics,
        ROW_HEIGHT,
        &CMD_PARTICLES_3D_CURSOR_PHYSICS,
    );

    let push_sliders = [
        (
            &state.p3d_push_radius,
            &mut cfg.particles_3d_push_radius,
            "Push radius",
            0,
            1000,
            "",
            &CMD_PARTICLES_3D_PUSH_RADIUS,
        ),
        (
            &state.p3d_push_strength,
            &mut cfg.particles_3d_push_strength,
            "Push strength",
            0,
            2000,
            "",
            &CMD_PARTICLES_3D_PUSH_STRENGTH,
        ),
    ];
    for (slider, field, label, min, max, unit, cmd) in push_sliders {
        let r = next_row(area);
        changed |= ext_slider(ui, host, slider, field, &r, &host.localize(label), min, max, 0, unit, cmd);
    }

    let r_collide = next_row(area);
    changed |= ext_checkbox(
        ui,
        host,
        state.p3d_collide_id,
        &host.localize("Particles collide"),
        &mut cfg.particles_3d_collide,
        &r_collide,
        ROW_HEIGHT,
        &CMD_PARTICLES_3D_COLLIDE,
    );

    let r_cmode = next_row(area);
    let cmode_custom = host.localize("Custom");
    let cmode_random = host.localize("Random");
    changed |= ext_toggle_selector(
        ui,
        host,
        &mut state.p3d_color_mode,
        &r_cmode,
        &host.localize("Color mode"),
        &mut cfg.particles_3d_color_mode,
        [&cmode_custom, &cmode_random],
        ToggleSelectorLayout::Horizontal,
        &CMD_PARTICLES_3D_COLOR_MODE,
    );

    if custom_col {
        let r_col = next_row(area);
        let label = host.localize("Color");
        changed |= ext_color_picker(
            ui,
            host,
            &state.p3d_color,
            &r_col,
            &label,
            &mut cfg.particles_3d_color,
            unpack_hsla_color(DEFAULT_PARTICLES_3D_COLOR, 1.0),
            &CMD_PARTICLES_3D_COLOR,
        );
    }

    let r_glow = next_row(area);
    changed |= ext_checkbox(
        ui,
        host,
        state.p3d_glow_id,
        &host.localize("Glow"),
        &mut cfg.particles_3d_glow,
        &r_glow,
        ROW_HEIGHT,
        &CMD_PARTICLES_3D_GLOW,
    );
    changed
}

pub(super) fn render_weapon_lasers_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut VisualsBcUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let rows = 9;
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Weapon Lasers"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let r_weapon = next_row(&mut area);
    let laser_lbl = host.localize("Laser");
    let shotgun_lbl = host.localize("Shotgun");
    let weapon_cmd = if state.wl_weapon_idx == 0 {
        &CMD_LASER_GLOW
    } else {
        &CMD_SHOTGUN_GLOW
    };
    let _ = ext_toggle_selector(
        ui,
        host,
        &mut state.wl_weapon_toggle,
        &r_weapon,
        &host.localize("Weapon"),
        &mut state.wl_weapon_idx,
        [&laser_lbl, &shotgun_lbl],
        ToggleSelectorLayout::Horizontal,
        weapon_cmd,
    );

    let is_shotgun = state.wl_weapon_idx != 0;
    let (enabled, power, mode, color, default_col, cmd_en, cmd_pow, cmd_mode, cmd_col) = if is_shotgun {
        (
            &mut cfg.shotgun_glow,
            &mut cfg.shotgun_glow_power,
            &mut cfg.shotgun_glow_mode,
            &mut cfg.shotgun_glow_color,
            DEFAULT_SHOTGUN_GLOW_COLOR,
            &CMD_SHOTGUN_GLOW,
            &CMD_SHOTGUN_GLOW_POWER,
            &CMD_SHOTGUN_GLOW_MODE,
            &CMD_SHOTGUN_GLOW_COLOR,
        )
    } else {
        (
            &mut cfg.laser_glow,
            &mut cfg.laser_glow_power,
            &mut cfg.laser_glow_mode,
            &mut cfg.laser_glow_color,
            DEFAULT_LASER_GLOW_COLOR,
            &CMD_LASER_GLOW,
            &CMD_LASER_GLOW_POWER,
            &CMD_LASER_GLOW_MODE,
            &CMD_LASER_GLOW_COLOR,
        )
    };

    let r_enable = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.wl_enable_id,
        &host.localize("Enable"),
        enabled,
        &r_enable,
        ROW_HEIGHT,
        cmd_en,
    );

    let r_power = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.wl_power,
        power,
        &r_power,
        &host.localize("Power"),
        0,
        100,
        0,
        "%",
        cmd_pow,
    );

    let r_color = next_row(&mut area);
    let color_label = host.localize("Color");
    changed |= ext_color_picker(
        ui,
        host,
        &state.wl_color,
        &r_color,
        &color_label,
        color,
        unpack_hsla_color(default_col, 1.0),
        cmd_col,
    );

    let r_mode = next_row(&mut area);
    let modes = [
        host.localize("Classic"),
        host.localize("Prism"),
        host.localize("Pulse"),
        host.localize("Crystal"),
    ];
    let mode_refs: Vec<&str> = modes.iter().map(String::as_str).collect();
    let next_mode = ext_dropdown(
        ui,
        host,
        &mut state.wl_mode,
        &r_mode,
        &host.localize("Mode"),
        (*mode).clamp(0, 3),
        &mode_refs,
        cmd_mode,
    );
    if next_mode != *mode {
        *mode = next_mode;
        changed = true;
    }

    let preview_rect = next_rows(&mut area, 4);
    preview_rect.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.25), renet_graphics::Corners::ALL, 5.0);
    let clip = preview_rect;
    ui.clip_enable(&clip);
    host.render_weapon_laser_preview(ui, &preview_rect, cfg, is_shotgun);
    ui.clip_disable();
    changed
}

pub(super) fn render_motion_blur_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut VisualsBcUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.motion_blur != 0;
    let rows = if enabled { 2 } else { 1 };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Motion Blur"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let r_enable = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.motion_blur_id,
        &host.localize("Enable motion blur"),
        &mut cfg.motion_blur,
        &r_enable,
        ROW_HEIGHT,
        &CMD_MOTION_BLUR,
    );
    if !enabled {
        return changed;
    }

    let r_strength = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.motion_blur_strength,
        &mut cfg.motion_blur_strength,
        &r_strength,
        &host.localize("Blend strength"),
        0,
        95,
        0,
        "%",
        &CMD_MOTION_BLUR_STRENGTH,
    );
    changed
}
