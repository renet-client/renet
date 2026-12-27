//! Visuals UI sections for Color correction (grading presets, manual, circadian) and CVD compensation.

use renet_text::TEXTALIGN_ML;
use renet_ui::{LabelProperties, ScrollRegion, UiCtx, UiId, UiRect};

use super::ExtentedUiHost;
use super::widgets::{
    ExtDropDownState, ExtSliderState, ROW_HEIGHT, SectionBoxOptions, begin_section_box,
    ext_checkbox, ext_dropdown, ext_slider, next_row,
};
use crate::commands::{
    CMD_COLOR_ADAPTIVE, CMD_COLOR_ADAPTIVE_STRENGTH, CMD_COLOR_BRIGHTNESS, CMD_COLOR_CONTRAST,
    CMD_COLOR_CORRECTION, CMD_COLOR_GAMMA, CMD_COLOR_PRESET, CMD_COLOR_PRESET_STRENGTH,
    CMD_COLOR_SATURATION, CMD_COLOR_TEMPERATURE, CMD_COLOR_TINT, CMD_COLOR_VIBRANCE,
    CMD_CVD_BCM, CMD_CVD_BCM_SEV, CMD_CVD_DEUTERANOMALY, CMD_CVD_DEUTERANOMALY_SEV,
    CMD_CVD_DEUTERANOPIA, CMD_CVD_DEUTERANOPIA_SEV, CMD_CVD_ENABLED, CMD_CVD_PROTANOMALY,
    CMD_CVD_PROTANOMALY_SEV, CMD_CVD_PROTANOPIA, CMD_CVD_PROTANOPIA_SEV, CMD_CVD_ROD_MONO,
    CMD_CVD_ROD_MONO_SEV, CMD_CVD_TRITANOMALY, CMD_CVD_TRITANOMALY_SEV, CMD_CVD_TRITANOPIA,
    CMD_CVD_TRITANOPIA_SEV, CMD_CVD_VERRIEST1, CMD_CVD_VERRIEST1_SEV, CMD_CVD_VERRIEST2,
    CMD_CVD_VERRIEST2_SEV, CMD_CVD_VERRIEST3, CMD_CVD_VERRIEST3_SEV, ExtCommandSpec,
};
use crate::config::ExtentedConfig;
use crate::features::{COLOR_PRESET_MANUAL, COLOR_PRESET_STANDARD};

pub(super) struct VisualsColorUiState {
    pub cc_enable_id: UiId,
    pub cc_preset: ExtDropDownState,
    pub cc_preset_strength: ExtSliderState,
    pub cc_brightness: ExtSliderState,
    pub cc_contrast: ExtSliderState,
    pub cc_saturation: ExtSliderState,
    pub cc_vibrance: ExtSliderState,
    pub cc_temperature: ExtSliderState,
    pub cc_tint: ExtSliderState,
    pub cc_gamma: ExtSliderState,
    pub cc_adaptive_id: UiId,
    pub cc_adaptive_strength: ExtSliderState,
    pub cvd_enable_id: UiId,
    pub cvd_ids: [UiId; 11],
    pub cvd_sevs: [ExtSliderState; 11],
}

impl Default for VisualsColorUiState {
    fn default() -> Self {
        Self {
            cc_enable_id: UiId::new_unique(),
            cc_preset: ExtDropDownState::default(),
            cc_preset_strength: ExtSliderState::default(),
            cc_brightness: ExtSliderState::default(),
            cc_contrast: ExtSliderState::default(),
            cc_saturation: ExtSliderState::default(),
            cc_vibrance: ExtSliderState::default(),
            cc_temperature: ExtSliderState::default(),
            cc_tint: ExtSliderState::default(),
            cc_gamma: ExtSliderState::default(),
            cc_adaptive_id: UiId::new_unique(),
            cc_adaptive_strength: ExtSliderState::default(),
            cvd_enable_id: UiId::new_unique(),
            cvd_ids: std::array::from_fn(|_| UiId::new_unique()),
            cvd_sevs: std::array::from_fn(|_| ExtSliderState::default()),
        }
    }
}

pub(super) fn render_color_correction_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut VisualsColorUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.color_correction != 0;
    let show_strength = enabled && cfg.color_preset != COLOR_PRESET_STANDARD;
    let show_manual = enabled && cfg.color_preset == COLOR_PRESET_MANUAL;
    let show_adaptive_str = enabled && cfg.color_adaptive != 0;
    let rows = if !enabled {
        1
    } else {
        3 + usize::from(show_strength) + 7 * usize::from(show_manual) + usize::from(show_adaptive_str)
    };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Color correction"),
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
        state.cc_enable_id,
        &host.localize("Enable"),
        &mut cfg.color_correction,
        &r_enable,
        ROW_HEIGHT,
        &CMD_COLOR_CORRECTION,
    );
    if !enabled {
        return changed;
    }

    changed |= render_preset_and_manual(ui, &mut area, state, cfg, host, show_strength, show_manual);
    changed |= render_adaptive_section(ui, &mut area, state, cfg, host, show_adaptive_str);
    changed
}

fn render_preset_and_manual(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    state: &mut VisualsColorUiState,
    cfg: &mut ExtentedConfig,
    host: &dyn ExtentedUiHost,
    show_strength: bool,
    show_manual: bool,
) -> bool {
    let mut changed = false;
    let preset_names = [
        host.localize("Standard"),
        host.localize("Night"),
        host.localize("Cinema"),
        host.localize("Monochrome"),
        host.localize("Noir"),
        host.localize("High Contrast"),
        host.localize("Vibrant"),
        host.localize("Gloomy"),
        host.localize("Warm"),
        host.localize("Cool"),
        host.localize("Manual"),
    ];
    let preset_refs: Vec<&str> = preset_names.iter().map(String::as_str).collect();
    let r_preset = next_row(area);
    let next_preset = ext_dropdown(
        ui,
        host,
        &mut state.cc_preset,
        &r_preset,
        &host.localize("Preset"),
        cfg.color_preset.clamp(0, 10),
        &preset_refs,
        &CMD_COLOR_PRESET,
    );
    if next_preset != cfg.color_preset {
        cfg.color_preset = next_preset;
        changed = true;
    }

    if show_strength {
        let r_str = next_row(area);
        changed |= ext_slider(
            ui,
            host,
            &state.cc_preset_strength,
            &mut cfg.color_preset_strength,
            &r_str,
            &host.localize("Intensity"),
            0,
            100,
            0,
            "%",
            &CMD_COLOR_PRESET_STRENGTH,
        );
    }

    if show_manual {
        let manual_sliders = [
            (&state.cc_brightness, &mut cfg.color_brightness, "Brightness", -50, 50, "%", &CMD_COLOR_BRIGHTNESS),
            (&state.cc_contrast, &mut cfg.color_contrast, "Contrast", 50, 200, "%", &CMD_COLOR_CONTRAST),
            (&state.cc_saturation, &mut cfg.color_saturation, "Saturation", 0, 200, "%", &CMD_COLOR_SATURATION),
            (&state.cc_vibrance, &mut cfg.color_vibrance, "Vibrance", -100, 100, "%", &CMD_COLOR_VIBRANCE),
            (&state.cc_temperature, &mut cfg.color_temperature, "Temperature", -100, 100, "", &CMD_COLOR_TEMPERATURE),
            (&state.cc_tint, &mut cfg.color_tint, "Tint", -100, 100, "", &CMD_COLOR_TINT),
            (&state.cc_gamma, &mut cfg.color_gamma, "Gamma", 50, 200, "%", &CMD_COLOR_GAMMA),
        ];
        for (slider, field, label, min, max, unit, cmd) in manual_sliders {
            let r = next_row(area);
            changed |= ext_slider(ui, host, slider, field, &r, &host.localize(label), min, max, 0, unit, cmd);
        }
    }
    changed
}

fn render_adaptive_section(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    state: &mut VisualsColorUiState,
    cfg: &mut ExtentedConfig,
    host: &dyn ExtentedUiHost,
    show_adaptive_str: bool,
) -> bool {
    let mut changed = false;
    let r_adap = next_row(area);
    changed |= ext_checkbox(
        ui,
        host,
        state.cc_adaptive_id,
        &host.localize("Adaptive time-of-day colors"),
        &mut cfg.color_adaptive,
        &r_adap,
        ROW_HEIGHT,
        &CMD_COLOR_ADAPTIVE,
    );
    if show_adaptive_str {
        let r_astr = next_row(area);
        changed |= ext_slider(
            ui,
            host,
            &state.cc_adaptive_strength,
            &mut cfg.color_adaptive_strength,
            &r_astr,
            &host.localize("Adaptive strength"),
            0,
            100,
            0,
            "%",
            &CMD_COLOR_ADAPTIVE_STRENGTH,
        );
    }
    changed
}

pub(super) fn render_cvd_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut VisualsColorUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.cvd_enabled != 0;
    let active_sevs = usize::from(cfg.cvd_protanomaly != 0)
        + usize::from(cfg.cvd_deuteranomaly != 0)
        + usize::from(cfg.cvd_tritanomaly != 0)
        + usize::from(cfg.cvd_protanopia != 0)
        + usize::from(cfg.cvd_deuteranopia != 0)
        + usize::from(cfg.cvd_tritanopia != 0)
        + usize::from(cfg.cvd_rod_mono != 0)
        + usize::from(cfg.cvd_bcm != 0)
        + usize::from(cfg.cvd_verriest1 != 0)
        + usize::from(cfg.cvd_verriest2 != 0)
        + usize::from(cfg.cvd_verriest3 != 0);
    // 1 enable + 4 group headers + 11 condition checkboxes + active severity sliders
    let rows = if enabled { 1 + 4 + 11 + active_sevs } else { 1 };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Color correction: Color blindness"),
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
        state.cvd_enable_id,
        &host.localize("Enable"),
        &mut cfg.cvd_enabled,
        &r_enable,
        ROW_HEIGHT,
        &CMD_CVD_ENABLED,
    );
    if !enabled {
        return changed;
    }

    let mut entries = [
        (0, "Anomalous trichromacy", "Protanomaly", &mut cfg.cvd_protanomaly, &mut cfg.cvd_protanomaly_sev, &CMD_CVD_PROTANOMALY, &CMD_CVD_PROTANOMALY_SEV, true),
        (1, "", "Deuteranomaly", &mut cfg.cvd_deuteranomaly, &mut cfg.cvd_deuteranomaly_sev, &CMD_CVD_DEUTERANOMALY, &CMD_CVD_DEUTERANOMALY_SEV, false),
        (2, "", "Tritanomaly", &mut cfg.cvd_tritanomaly, &mut cfg.cvd_tritanomaly_sev, &CMD_CVD_TRITANOMALY, &CMD_CVD_TRITANOMALY_SEV, false),
        (3, "Dichromacy", "Protanopia", &mut cfg.cvd_protanopia, &mut cfg.cvd_protanopia_sev, &CMD_CVD_PROTANOPIA, &CMD_CVD_PROTANOPIA_SEV, true),
        (4, "", "Deuteranopia", &mut cfg.cvd_deuteranopia, &mut cfg.cvd_deuteranopia_sev, &CMD_CVD_DEUTERANOPIA, &CMD_CVD_DEUTERANOPIA_SEV, false),
        (5, "", "Tritanopia", &mut cfg.cvd_tritanopia, &mut cfg.cvd_tritanopia_sev, &CMD_CVD_TRITANOPIA, &CMD_CVD_TRITANOPIA_SEV, false),
        (6, "Monochromacy", "Rod monochromacy", &mut cfg.cvd_rod_mono, &mut cfg.cvd_rod_mono_sev, &CMD_CVD_ROD_MONO, &CMD_CVD_ROD_MONO_SEV, true),
        (7, "", "Blue cone monochromacy", &mut cfg.cvd_bcm, &mut cfg.cvd_bcm_sev, &CMD_CVD_BCM, &CMD_CVD_BCM_SEV, false),
        (8, "Acquired deficiencies", "Verriest I", &mut cfg.cvd_verriest1, &mut cfg.cvd_verriest1_sev, &CMD_CVD_VERRIEST1, &CMD_CVD_VERRIEST1_SEV, true),
        (9, "", "Verriest II", &mut cfg.cvd_verriest2, &mut cfg.cvd_verriest2_sev, &CMD_CVD_VERRIEST2, &CMD_CVD_VERRIEST2_SEV, false),
        (10, "", "Verriest III", &mut cfg.cvd_verriest3, &mut cfg.cvd_verriest3_sev, &CMD_CVD_VERRIEST3, &CMD_CVD_VERRIEST3_SEV, false),
    ];

    for (idx, group_hdr, label, flag, sev, cmd_flag, cmd_sev, has_hdr) in &mut entries {
        if *has_hdr {
            draw_cvd_subheading(ui, next_row(&mut area), &host.localize(group_hdr));
        }
        changed |= render_cvd_entry(
            ui,
            &mut area,
            state.cvd_ids[*idx],
            &state.cvd_sevs[*idx],
            &host.localize(label),
            flag,
            sev,
            cmd_flag,
            cmd_sev,
            host,
        );
    }
    changed
}

fn draw_cvd_subheading(ui: &mut UiCtx<'_>, rect: UiRect, title: &str) {
    ui.do_label(&rect, title, 12.5, TEXTALIGN_ML, &LabelProperties::default());
}

#[allow(clippy::too_many_arguments)]
fn render_cvd_entry(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    check_id: UiId,
    sev_slider: &ExtSliderState,
    label: &str,
    flag: &mut i32,
    sev: &mut i32,
    cmd_flag: &'static ExtCommandSpec,
    cmd_sev: &'static ExtCommandSpec,
    host: &dyn ExtentedUiHost,
) -> bool {
    let r_chk = next_row(area);
    let mut changed = ext_checkbox(ui, host, check_id, label, flag, &r_chk, ROW_HEIGHT, cmd_flag);
    if *flag != 0 {
        let r_sev = next_row(area);
        let (_, r_indent) = r_sev.v_split_left(14.0);
        changed |= ext_slider(
            ui,
            host,
            sev_slider,
            sev,
            &r_indent,
            &host.localize("Degree"),
            10,
            100,
            0,
            "%",
            cmd_sev,
        );
    }
    changed
}
