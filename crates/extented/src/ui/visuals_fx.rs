//! Visuals subtab sections for pistol FX, elastic tee, jump shockwave, glow, and screen stretch.

use renet_graphics::ColorRgba;
use renet_ui::{ButtonContainer, ScrollRegion, UiCtx, UiId, UiRect};

use super::widgets::{
    ExtColorPickerState, ExtDropDownState, ExtSliderState, ExtToggleSelectorState, ROW_HEIGHT,
    SectionBoxHelp, SectionBoxOptions, ToggleSelectorLayout, begin_section_box, ext_checkbox,
    ext_color_picker, ext_dropdown, ext_slider, ext_toggle_selector, next_row,
};
use super::ExtentedUiHost;
use crate::commands::{
    CMD_HOOK_GLOW, CMD_HOOK_GLOW_COLOR, CMD_HOOK_GLOW_COLOR_MODE, CMD_HOOK_GLOW_INTENSITY,
    CMD_HOOK_GLOW_RAINBOW_SPEED, CMD_HOOK_GLOW_TARGET, CMD_HOOK_GLOW_THICKNESS, CMD_JUMP_SHOCKWAVE,
    CMD_JUMP_SHOCKWAVE_OTHERS, CMD_JUMP_SHOCKWAVE_RADIUS, CMD_JUMP_SHOCKWAVE_STRENGTH,
    CMD_PISTOL_CASINGS, CMD_PISTOL_RECOIL, CMD_PISTOL_RECOIL_STRENGTH, CMD_PISTOL_SMOKE,
    CMD_SCREEN_STRETCH, CMD_SCREEN_STRETCH_HUD, CMD_SCREEN_STRETCH_MENUS,
    CMD_SCREEN_STRETCH_RATIO, CMD_SCREEN_STRETCH_WORLD, CMD_TEE_ELASTIC,
    CMD_TEE_ELASTIC_STRENGTH,
};
use crate::config::ExtentedConfig;
use crate::features::{SCREEN_STRETCH_CUSTOM, SCREEN_STRETCH_OFF, TEE_TAIL_COLOR_RGB, TEE_TAIL_COLOR_SOLID};

pub(super) struct VisualsFxUiState {
    pub pistol_recoil_id: UiId,
    pub pistol_recoil_strength: ExtSliderState,
    pub pistol_smoke_id: UiId,
    pub pistol_casings_id: UiId,
    pub tee_elastic_id: UiId,
    pub tee_elastic_strength: ExtSliderState,
    pub jump_shockwave_id: UiId,
    pub jump_shockwave_others_id: UiId,
    pub jump_shockwave_radius: ExtSliderState,
    pub jump_shockwave_strength: ExtSliderState,
    pub hook_glow_id: UiId,
    pub hook_glow_target: ExtToggleSelectorState,
    pub hook_glow_color_mode: ExtDropDownState,
    pub hook_glow_color: ExtColorPickerState,
    pub hook_glow_rainbow_speed: ExtSliderState,
    pub hook_glow_thickness: ExtSliderState,
    pub hook_glow_intensity: ExtSliderState,
    pub screen_stretch_help_button: ButtonContainer,
    pub screen_stretch_drop_down: ExtDropDownState,
    pub screen_stretch_ratio: ExtSliderState,
    pub screen_stretch_world_id: UiId,
    pub screen_stretch_hud_id: UiId,
    pub screen_stretch_menus_id: UiId,
}

impl Default for VisualsFxUiState {
    fn default() -> Self {
        Self {
            pistol_recoil_id: UiId::new_unique(),
            pistol_recoil_strength: ExtSliderState::default(),
            pistol_smoke_id: UiId::new_unique(),
            pistol_casings_id: UiId::new_unique(),
            tee_elastic_id: UiId::new_unique(),
            tee_elastic_strength: ExtSliderState::default(),
            jump_shockwave_id: UiId::new_unique(),
            jump_shockwave_others_id: UiId::new_unique(),
            jump_shockwave_radius: ExtSliderState::default(),
            jump_shockwave_strength: ExtSliderState::default(),
            hook_glow_id: UiId::new_unique(),
            hook_glow_target: ExtToggleSelectorState::default(),
            hook_glow_color_mode: ExtDropDownState::default(),
            hook_glow_color: ExtColorPickerState::default(),
            hook_glow_rainbow_speed: ExtSliderState::default(),
            hook_glow_thickness: ExtSliderState::default(),
            hook_glow_intensity: ExtSliderState::default(),
            screen_stretch_help_button: ButtonContainer::new(),
            screen_stretch_drop_down: ExtDropDownState::default(),
            screen_stretch_ratio: ExtSliderState::default(),
            screen_stretch_world_id: UiId::new_unique(),
            screen_stretch_hud_id: UiId::new_unique(),
            screen_stretch_menus_id: UiId::new_unique(),
        }
    }
}

pub(super) fn render_pistol_fx_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut VisualsFxUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let rows = 3 + usize::from(cfg.pistol_recoil != 0);
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Pistol FX"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let r1 = next_row(&mut area);
    let mut changed = ext_checkbox(
        ui,
        host,
        state.pistol_recoil_id,
        &host.localize("Pistol recoil"),
        &mut cfg.pistol_recoil,
        &r1,
        ROW_HEIGHT,
        &CMD_PISTOL_RECOIL,
    );
    if cfg.pistol_recoil != 0 {
        let r = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &state.pistol_recoil_strength,
            &mut cfg.pistol_recoil_strength,
            &r,
            &host.localize("Recoil strength"),
            25,
            250,
            0,
            "%",
            &CMD_PISTOL_RECOIL_STRENGTH,
        );
    }

    let r2 = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.pistol_smoke_id,
        &host.localize("Muzzle smoke"),
        &mut cfg.pistol_smoke,
        &r2,
        ROW_HEIGHT,
        &CMD_PISTOL_SMOKE,
    );
    let r3 = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.pistol_casings_id,
        &host.localize("Shell casings"),
        &mut cfg.pistol_casings,
        &r3,
        ROW_HEIGHT,
        &CMD_PISTOL_CASINGS,
    );
    changed
}

pub(super) fn render_tee_elastic_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut VisualsFxUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.tee_elastic != 0;
    let rows = if enabled { 2 } else { 1 };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Elastic tee on hit"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let r1 = next_row(&mut area);
    let mut changed = ext_checkbox(
        ui,
        host,
        state.tee_elastic_id,
        &host.localize("Enable"),
        &mut cfg.tee_elastic,
        &r1,
        ROW_HEIGHT,
        &CMD_TEE_ELASTIC,
    );
    if !enabled {
        return changed;
    }
    let r2 = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.tee_elastic_strength,
        &mut cfg.tee_elastic_strength,
        &r2,
        &host.localize("Elasticity"),
        20,
        200,
        0,
        "%",
        &CMD_TEE_ELASTIC_STRENGTH,
    );
    changed
}

pub(super) fn render_jump_shockwave_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut VisualsFxUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.jump_shockwave != 0;
    let rows = if enabled { 4 } else { 1 };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Jump shockwave"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let r1 = next_row(&mut area);
    let mut changed = ext_checkbox(
        ui,
        host,
        state.jump_shockwave_id,
        &host.localize("Enable"),
        &mut cfg.jump_shockwave,
        &r1,
        ROW_HEIGHT,
        &CMD_JUMP_SHOCKWAVE,
    );
    if !enabled {
        return changed;
    }
    let r2 = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.jump_shockwave_others_id,
        &host.localize("Other players"),
        &mut cfg.jump_shockwave_others,
        &r2,
        ROW_HEIGHT,
        &CMD_JUMP_SHOCKWAVE_OTHERS,
    );
    let r3 = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.jump_shockwave_radius,
        &mut cfg.jump_shockwave_radius,
        &r3,
        &host.localize("Wave radius (0.1 tiles)"),
        10,
        45,
        0,
        "",
        &CMD_JUMP_SHOCKWAVE_RADIUS,
    );
    let r4 = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.jump_shockwave_strength,
        &mut cfg.jump_shockwave_strength,
        &r4,
        &host.localize("Distortion strength"),
        10,
        200,
        0,
        "%",
        &CMD_JUMP_SHOCKWAVE_STRENGTH,
    );
    changed
}

pub(super) fn render_hook_glow_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut VisualsFxUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.hook_glow != 0;
    let show_solid = enabled && cfg.hook_glow_color_mode == TEE_TAIL_COLOR_SOLID;
    let show_rgb = enabled && cfg.hook_glow_color_mode == TEE_TAIL_COLOR_RGB;
    let rows = if !enabled {
        1
    } else {
        5 + usize::from(show_solid || show_rgb)
    };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Hook glow"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let r1 = next_row(&mut area);
    let mut changed = ext_checkbox(
        ui,
        host,
        state.hook_glow_id,
        &host.localize("Enable"),
        &mut cfg.hook_glow,
        &r1,
        ROW_HEIGHT,
        &CMD_HOOK_GLOW,
    );
    if !enabled {
        return changed;
    }

    let r2 = next_row(&mut area);
    let target_own = host.localize("Own");
    let target_all = host.localize("All");
    changed |= ext_toggle_selector(
        ui,
        host,
        &mut state.hook_glow_target,
        &r2,
        &host.localize("Show for"),
        &mut cfg.hook_glow_target,
        [target_own.as_str(), target_all.as_str()],
        ToggleSelectorLayout::default(),
        &CMD_HOOK_GLOW_TARGET,
    );

    let r3 = next_row(&mut area);
    let modes = [
        host.localize("Solid"),
        host.localize("Tee color"),
        host.localize("RGB"),
        host.localize("Speed"),
    ];
    let mode_refs: Vec<&str> = modes.iter().map(String::as_str).collect();
    let new_mode = ext_dropdown(
        ui,
        host,
        &mut state.hook_glow_color_mode,
        &r3,
        &host.localize("Color mode"),
        cfg.hook_glow_color_mode,
        &mode_refs,
        &CMD_HOOK_GLOW_COLOR_MODE,
    );
    if new_mode != cfg.hook_glow_color_mode {
        cfg.hook_glow_color_mode = new_mode;
        changed = true;
    }

    if show_solid {
        let r_col = next_row(&mut area);
        let glow_col_label = host.localize("Glow color");
        changed |= ext_color_picker(
            ui,
            host,
            &state.hook_glow_color,
            &r_col,
            &glow_col_label,
            &mut cfg.hook_glow_color,
            ColorRgba::new(0.4, 0.95, 0.85, 1.0),
            &CMD_HOOK_GLOW_COLOR,
        );
    } else if show_rgb {
        let r_rgb = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &state.hook_glow_rainbow_speed,
            &mut cfg.hook_glow_rainbow_speed,
            &r_rgb,
            &host.localize("RGB speed"),
            10,
            200,
            0,
            "%",
            &CMD_HOOK_GLOW_RAINBOW_SPEED,
        );
    }

    let r4 = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.hook_glow_thickness,
        &mut cfg.hook_glow_thickness,
        &r4,
        &host.localize("Thickness"),
        2,
        18,
        0,
        "",
        &CMD_HOOK_GLOW_THICKNESS,
    );
    let r5 = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.hook_glow_intensity,
        &mut cfg.hook_glow_intensity,
        &r5,
        &host.localize("Glow intensity"),
        10,
        200,
        0,
        "%",
        &CMD_HOOK_GLOW_INTENSITY,
    );
    changed
}

pub(super) fn render_screen_stretch_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut VisualsFxUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let active = cfg.screen_stretch != SCREEN_STRETCH_OFF;
    let show_custom = cfg.screen_stretch == SCREEN_STRETCH_CUSTOM;
    let rows = if !active {
        1
    } else {
        4 + usize::from(show_custom)
    };
    let help_text = host.localize("Stretches the image without lowering render resolution, keeping picture sharpness and detail intact (unlike stretching via a lower screen resolution).");
    let options = SectionBoxOptions {
        red: false,
        help: Some(SectionBoxHelp {
            button: &state.screen_stretch_help_button,
            text: &help_text,
        }),
    };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Screen stretch"),
        rows,
        options,
        host,
    );
    if clipped {
        return false;
    }

    let r1 = next_row(&mut area);
    let presets = [
        host.localize("Off"),
        "16:9".to_owned(),
        "16:10".to_owned(),
        "4:3".to_owned(),
        "5:4".to_owned(),
        "21:9".to_owned(),
        "1:1".to_owned(),
        host.localize("Custom"),
    ];
    let preset_refs: Vec<&str> = presets.iter().map(String::as_str).collect();
    let new_preset = ext_dropdown(
        ui,
        host,
        &mut state.screen_stretch_drop_down,
        &r1,
        &host.localize("Aspect ratio"),
        cfg.screen_stretch,
        &preset_refs,
        &CMD_SCREEN_STRETCH,
    );
    let mut changed = false;
    if new_preset != cfg.screen_stretch {
        cfg.screen_stretch = new_preset;
        changed = true;
    }
    if !active {
        return changed;
    }

    if show_custom {
        let r_ratio = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &state.screen_stretch_ratio,
            &mut cfg.screen_stretch_ratio,
            &r_ratio,
            &host.localize("Custom ratio"),
            50,
            300,
            0,
            "%",
            &CMD_SCREEN_STRETCH_RATIO,
        );
    }
    let r2 = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.screen_stretch_world_id,
        &host.localize("Apply to world"),
        &mut cfg.screen_stretch_world,
        &r2,
        ROW_HEIGHT,
        &CMD_SCREEN_STRETCH_WORLD,
    );
    let r3 = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.screen_stretch_hud_id,
        &host.localize("Apply to HUD"),
        &mut cfg.screen_stretch_hud,
        &r3,
        ROW_HEIGHT,
        &CMD_SCREEN_STRETCH_HUD,
    );
    let r4 = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.screen_stretch_menus_id,
        &host.localize("Apply to menus"),
        &mut cfg.screen_stretch_menus,
        &r4,
        ROW_HEIGHT,
        &CMD_SCREEN_STRETCH_MENUS,
    );
    changed
}
