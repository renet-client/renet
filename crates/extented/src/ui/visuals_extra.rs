//! Additional visual feature blocks (`Frozen tees`, `Tile outlines`, `RGB colors`, `Tee tail`,
//! `Cursor draw`, and `Player indicators`).

use renet_graphics::{ColorRgba, Corners};
use renet_ui::{
    BUTTONFLAG_LEFT, ButtonContainer, ScrollRegion, UiCtx, UiId, UiRect, font_icon,
};

use super::widgets::{
    ExtColorPickerState, ExtDropDownState, ExtEditBoxState, ExtSliderState, ROW_HEIGHT,
    SectionBoxHelp, SectionBoxOptions, begin_section_box, ext_checkbox, ext_color_picker,
    ext_color_picker_alpha, ext_dropdown, ext_edit_box, ext_slider, next_row,
};
use super::{ExtentedUiHost, ExtentedUiState};
use crate::commands::{
    CMD_BG_DRAW_CLEAR_NAME, CMD_BG_DRAW_COLOR, CMD_BG_DRAW_FADE_TIME, CMD_BG_DRAW_MAX_ITEMS,
    CMD_BG_DRAW_WIDTH, CMD_DETAILED_VOTES_BAR, CMD_DETAILED_VOTES_COUNTS, CMD_FROZEN_TEES,
    CMD_FROZEN_TEES_LAYOUT, CMD_FROZEN_TEES_MAX_ROWS, CMD_FROZEN_TEES_SIZE,
    CMD_FROZEN_TEES_SKINS, CMD_FROZEN_TEES_TEAM_ONLY, CMD_FROZEN_TEES_TEXT, CMD_HAMMER_HIT,
    CMD_HAMMER_HIT_COLOR, CMD_HAMMER_HIT_COLOR_MODE, CMD_HAMMER_HIT_SIZE, CMD_HAMMER_HIT_STYLE,
    CMD_IDENTITY_HIDE, CMD_IDENTITY_HIDE_ALIAS, CMD_IDENTITY_HIDE_DUMMY,
    CMD_IDENTITY_HIDE_EXTRAS, CMD_IDENTITY_HIDE_MESSAGES, CMD_IDENTITY_HIDE_NAME,
    CMD_IDENTITY_HIDE_SKIN, CMD_OUTLINE, CMD_OUTLINE_COLOR_FREEZE, CMD_OUTLINE_COLOR_KILL,
    CMD_OUTLINE_COLOR_SOLID, CMD_OUTLINE_COLOR_TELE, CMD_OUTLINE_COLOR_UNFREEZE,
    CMD_OUTLINE_ENTITIES, CMD_OUTLINE_FREEZE, CMD_OUTLINE_KILL, CMD_OUTLINE_SOLID,
    CMD_OUTLINE_TELE, CMD_OUTLINE_UNFREEZE, CMD_OUTLINE_WIDTH_FREEZE, CMD_OUTLINE_WIDTH_KILL,
    CMD_OUTLINE_WIDTH_SOLID, CMD_OUTLINE_WIDTH_TELE, CMD_OUTLINE_WIDTH_UNFREEZE, CMD_PET_ALPHA,
    CMD_PET_SHOW, CMD_PET_SIZE, CMD_PET_SKIN, CMD_PLAYER_INDICATOR,
    CMD_PLAYER_INDICATOR_ALIVE_COLOR, CMD_PLAYER_INDICATOR_EVENTS,
    CMD_PLAYER_INDICATOR_FREEZE_COLOR, CMD_PLAYER_INDICATOR_FREEZE_ONLY,
    CMD_PLAYER_INDICATOR_HIDE_VISIBLE, CMD_PLAYER_INDICATOR_MAX_DIST, CMD_PLAYER_INDICATOR_OFFSET,
    CMD_PLAYER_INDICATOR_OFFSET_MAX, CMD_PLAYER_INDICATOR_OPACITY, CMD_PLAYER_INDICATOR_RADIUS,
    CMD_PLAYER_INDICATOR_SAVED_COLOR, CMD_PLAYER_INDICATOR_SMOOTH, CMD_PLAYER_INDICATOR_TEAM_ONLY,
    CMD_PLAYER_INDICATOR_TEES, CMD_PLAYER_INDICATOR_TRAIL, CMD_PLAYER_INDICATOR_VAR_DIST,
    CMD_RGB_HOOK, CMD_RGB_MODE, CMD_RGB_OTHERS, CMD_RGB_SPEED, CMD_RGB_TEES, CMD_RGB_WEAPONS,
    CMD_TEE_TAIL, CMD_TEE_TAIL_ALPHA, CMD_TEE_TAIL_COLOR, CMD_TEE_TAIL_COLOR_MODE,
    CMD_TEE_TAIL_FADE, CMD_TEE_TAIL_HELIX_COUNT, CMD_TEE_TAIL_LENGTH, CMD_TEE_TAIL_OTHERS,
    CMD_TEE_TAIL_SPARKLE_DENSITY, CMD_TEE_TAIL_SPARKLE_SIZE, CMD_TEE_TAIL_SPARKLE_SPEED,
    CMD_TEE_TAIL_SPARKLE_SPREAD, CMD_TEE_TAIL_STYLE, CMD_TEE_TAIL_TAPER, CMD_TEE_TAIL_WIDTH,
    ExtCommandSpec,
};
use crate::config::{
    DEFAULT_BG_DRAW_COLOR_PACKED, DEFAULT_HAMMER_HIT_COLOR, DEFAULT_INDICATOR_ALIVE_COLOR,
    DEFAULT_INDICATOR_FREEZE_COLOR, DEFAULT_INDICATOR_SAVED_COLOR, DEFAULT_OUTLINE_COLOR_PACKED,
    ExtentedConfig,
};
use crate::features::{
    DEFAULT_IDENTITY_HIDE_ALIAS, DEFAULT_PET_SKIN, FROZEN_LAYOUT_HORIZONTAL,
    HAMMER_HIT_COLOR_CUSTOM, TEE_TAIL_COLOR_SOLID, TEE_TAIL_STYLE_CONSTELLATION,
    TEE_TAIL_STYLE_HELIX, TEE_TAIL_STYLE_NEW_YEAR, TEE_TAIL_STYLE_SPARKLE_PIXELS,
    unpack_hsla_alpha_color, unpack_hsla_color,
};

pub(super) struct OutlineKindUiState {
    pub enabled_id: UiId,
    pub width: ExtSliderState,
    pub color: ExtColorPickerState,
}

impl OutlineKindUiState {
    fn new_unique() -> Self {
        Self {
            enabled_id: UiId::new_unique(),
            width: ExtSliderState::default(),
            color: ExtColorPickerState::default(),
        }
    }
}

pub(super) struct VisualsExtraUiState {
    pub frozen_tees_id: UiId,
    pub frozen_tees_layout: ExtDropDownState,
    pub frozen_tees_skins_id: UiId,
    pub frozen_tees_team_only_id: UiId,
    pub frozen_tees_text: ExtDropDownState,
    pub frozen_tees_size: ExtSliderState,
    pub frozen_tees_max_rows: ExtSliderState,
    pub outline_id: UiId,
    pub outline_entities_id: UiId,
    pub outline_kinds: [OutlineKindUiState; 5],
    pub rgb_tees_id: UiId,
    pub rgb_weapons_id: UiId,
    pub rgb_hook_id: UiId,
    pub rgb_others_id: UiId,
    pub rgb_mode: ExtDropDownState,
    pub rgb_speed: ExtSliderState,
    pub tee_tail_id: UiId,
    pub tee_tail_others_id: UiId,
    pub tee_tail_fade_id: UiId,
    pub tee_tail_taper_id: UiId,
    pub tee_tail_color_mode: ExtDropDownState,
    pub tee_tail_style: ExtDropDownState,
    pub tee_tail_sparkle_density: ExtSliderState,
    pub tee_tail_sparkle_size: ExtSliderState,
    pub tee_tail_sparkle_spread: ExtSliderState,
    pub tee_tail_sparkle_speed: ExtSliderState,
    pub tee_tail_helix_count: ExtDropDownState,
    pub tee_tail_color: ExtColorPickerState,
    pub tee_tail_width: ExtSliderState,
    pub tee_tail_length: ExtSliderState,
    pub tee_tail_alpha: ExtSliderState,
    pub bg_draw_help_btn: ButtonContainer,
    pub bg_draw_color: ExtColorPickerState,
    pub bg_draw_width: ExtSliderState,
    pub bg_draw_fade_time: ExtSliderState,
    pub bg_draw_max_items: ExtSliderState,
    pub bg_draw_clear_id: UiId,
    pub player_indicator_id: UiId,
    pub player_indicator_freeze_only_id: UiId,
    pub player_indicator_team_only_id: UiId,
    pub player_indicator_hide_visible_id: UiId,
    pub player_indicator_tees_id: UiId,
    pub player_indicator_smooth_id: UiId,
    pub player_indicator_trail_id: UiId,
    pub player_indicator_events_id: UiId,
    pub player_indicator_radius: ExtSliderState,
    pub player_indicator_opacity: ExtSliderState,
    pub player_indicator_var_dist_id: UiId,
    pub player_indicator_offset: ExtSliderState,
    pub player_indicator_offset_max: ExtSliderState,
    pub player_indicator_max_dist: ExtSliderState,
    pub player_indicator_alive_color: ExtColorPickerState,
    pub player_indicator_freeze_color: ExtColorPickerState,
    pub player_indicator_saved_color: ExtColorPickerState,
    pub hammer_hit_id: UiId,
    pub hammer_hit_style: ExtDropDownState,
    pub hammer_hit_color_mode: ExtDropDownState,
    pub hammer_hit_color: ExtColorPickerState,
    pub hammer_hit_size: ExtSliderState,
    pub detailed_votes_counts_id: UiId,
    pub detailed_votes_bar_id: UiId,
    pub pet_show_id: UiId,
    pub pet_skin: ExtEditBoxState,
    pub pet_size: ExtSliderState,
    pub pet_alpha: ExtSliderState,
    pub identity_hide_id: UiId,
    pub identity_hide_dummy_id: UiId,
    pub identity_hide_name_id: UiId,
    pub identity_hide_alias: ExtEditBoxState,
    pub identity_hide_skin_id: UiId,
    pub identity_hide_messages_id: UiId,
    pub identity_hide_extras_id: UiId,
}

impl Default for VisualsExtraUiState {
    fn default() -> Self {
        Self {
            frozen_tees_id: UiId::new_unique(),
            frozen_tees_layout: ExtDropDownState::default(),
            frozen_tees_skins_id: UiId::new_unique(),
            frozen_tees_team_only_id: UiId::new_unique(),
            frozen_tees_text: ExtDropDownState::default(),
            frozen_tees_size: ExtSliderState::default(),
            frozen_tees_max_rows: ExtSliderState::default(),
            outline_id: UiId::new_unique(),
            outline_entities_id: UiId::new_unique(),
            outline_kinds: std::array::from_fn(|_| OutlineKindUiState::new_unique()),
            rgb_tees_id: UiId::new_unique(),
            rgb_weapons_id: UiId::new_unique(),
            rgb_hook_id: UiId::new_unique(),
            rgb_others_id: UiId::new_unique(),
            rgb_mode: ExtDropDownState::default(),
            rgb_speed: ExtSliderState::default(),
            tee_tail_id: UiId::new_unique(),
            tee_tail_others_id: UiId::new_unique(),
            tee_tail_fade_id: UiId::new_unique(),
            tee_tail_taper_id: UiId::new_unique(),
            tee_tail_color_mode: ExtDropDownState::default(),
            tee_tail_style: ExtDropDownState::default(),
            tee_tail_sparkle_density: ExtSliderState::default(),
            tee_tail_sparkle_size: ExtSliderState::default(),
            tee_tail_sparkle_spread: ExtSliderState::default(),
            tee_tail_sparkle_speed: ExtSliderState::default(),
            tee_tail_helix_count: ExtDropDownState::default(),
            tee_tail_color: ExtColorPickerState::default(),
            tee_tail_width: ExtSliderState::default(),
            tee_tail_length: ExtSliderState::default(),
            tee_tail_alpha: ExtSliderState::default(),
            bg_draw_help_btn: ButtonContainer::new(),
            bg_draw_color: ExtColorPickerState::default(),
            bg_draw_width: ExtSliderState::default(),
            bg_draw_fade_time: ExtSliderState::default(),
            bg_draw_max_items: ExtSliderState::default(),
            bg_draw_clear_id: UiId::new_unique(),
            player_indicator_id: UiId::new_unique(),
            player_indicator_freeze_only_id: UiId::new_unique(),
            player_indicator_team_only_id: UiId::new_unique(),
            player_indicator_hide_visible_id: UiId::new_unique(),
            player_indicator_tees_id: UiId::new_unique(),
            player_indicator_smooth_id: UiId::new_unique(),
            player_indicator_trail_id: UiId::new_unique(),
            player_indicator_events_id: UiId::new_unique(),
            player_indicator_radius: ExtSliderState::default(),
            player_indicator_opacity: ExtSliderState::default(),
            player_indicator_var_dist_id: UiId::new_unique(),
            player_indicator_offset: ExtSliderState::default(),
            player_indicator_offset_max: ExtSliderState::default(),
            player_indicator_max_dist: ExtSliderState::default(),
            player_indicator_alive_color: ExtColorPickerState::default(),
            player_indicator_freeze_color: ExtColorPickerState::default(),
            player_indicator_saved_color: ExtColorPickerState::default(),
            hammer_hit_id: UiId::new_unique(),
            hammer_hit_style: ExtDropDownState::default(),
            hammer_hit_color_mode: ExtDropDownState::default(),
            hammer_hit_color: ExtColorPickerState::default(),
            hammer_hit_size: ExtSliderState::default(),
            detailed_votes_counts_id: UiId::new_unique(),
            detailed_votes_bar_id: UiId::new_unique(),
            pet_show_id: UiId::new_unique(),
            pet_skin: {
                let s = ExtEditBoxState::default();
                s.input.set_empty_text(Some(DEFAULT_PET_SKIN));
                s
            },
            pet_size: ExtSliderState::default(),
            pet_alpha: ExtSliderState::default(),
            identity_hide_id: UiId::new_unique(),
            identity_hide_dummy_id: UiId::new_unique(),
            identity_hide_name_id: UiId::new_unique(),
            identity_hide_alias: {
                let s = ExtEditBoxState::default();
                s.input.set_empty_text(Some(DEFAULT_IDENTITY_HIDE_ALIAS));
                s
            },
            identity_hide_skin_id: UiId::new_unique(),
            identity_hide_messages_id: UiId::new_unique(),
            identity_hide_extras_id: UiId::new_unique(),
        }
    }
}

pub(super) fn render_frozen_tees_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.frozen_tees != 0;
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Frozen tees"),
        if enabled { 7 } else { 1 },
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let row = next_row(&mut area);
    let mut changed = ext_checkbox(
        ui,
        host,
        state.visuals_extra.frozen_tees_id,
        &host.localize("Enable"),
        &mut cfg.frozen_tees,
        &row,
        ROW_HEIGHT,
        &CMD_FROZEN_TEES,
    );
    if !enabled {
        return changed;
    }

    let layout_opt_strs = [
        host.localize("Horizontal"),
        host.localize("Vertical left"),
        host.localize("Vertical right"),
    ];
    let layout_opts: [&str; 3] = [
        &layout_opt_strs[0],
        &layout_opt_strs[1],
        &layout_opt_strs[2],
    ];
    let text_opt_strs = [
        host.localize("Off"),
        host.localize("Alive / Total"),
        host.localize("Frozen / Total"),
    ];
    let text_opts: [&str; 3] = [&text_opt_strs[0], &text_opt_strs[1], &text_opt_strs[2]];
    let layout_row = next_row(&mut area);
    changed |= dropdown_choice(
        ui,
        host,
        &mut state.visuals_extra.frozen_tees_layout,
        &layout_row,
        &host.localize("Layout"),
        &mut cfg.frozen_tees_layout,
        &layout_opts,
        &CMD_FROZEN_TEES_LAYOUT,
    );

    let skins_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.frozen_tees_skins_id,
        &host.localize("Show skins"),
        &mut cfg.frozen_tees_skins,
        &skins_row,
        ROW_HEIGHT,
        &CMD_FROZEN_TEES_SKINS,
    );

    let team_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.frozen_tees_team_only_id,
        &host.localize("Only in team"),
        &mut cfg.frozen_tees_team_only,
        &team_row,
        ROW_HEIGHT,
        &CMD_FROZEN_TEES_TEAM_ONLY,
    );

    let text_row = next_row(&mut area);
    changed |= dropdown_choice(
        ui,
        host,
        &mut state.visuals_extra.frozen_tees_text,
        &text_row,
        &host.localize("Counter text"),
        &mut cfg.frozen_tees_text,
        &text_opts,
        &CMD_FROZEN_TEES_TEXT,
    );

    let size_row = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.frozen_tees_size,
        &mut cfg.frozen_tees_size,
        &size_row,
        &host.localize("Tee size"),
        8,
        27,
        0,
        "",
        &CMD_FROZEN_TEES_SIZE,
    );

    let rows_label = if cfg.frozen_tees_layout == FROZEN_LAYOUT_HORIZONTAL {
        host.localize("Max rows")
    } else {
        host.localize("Max columns")
    };
    let max_row = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.frozen_tees_max_rows,
        &mut cfg.frozen_tees_max_rows,
        &max_row,
        &rows_label,
        1,
        6,
        0,
        "",
        &CMD_FROZEN_TEES_MAX_ROWS,
    );
    changed
}

struct OutlineKindSpec<'a> {
    label: &'a str,
    toggle_cmd: &'static ExtCommandSpec,
    width_cmd: &'static ExtCommandSpec,
    color_cmd: &'static ExtCommandSpec,
}

const OUTLINE_KIND_SPECS: [OutlineKindSpec<'static>; 5] = [
    OutlineKindSpec {
        label: "Outline solid",
        toggle_cmd: &CMD_OUTLINE_SOLID,
        width_cmd: &CMD_OUTLINE_WIDTH_SOLID,
        color_cmd: &CMD_OUTLINE_COLOR_SOLID,
    },
    OutlineKindSpec {
        label: "Outline freeze",
        toggle_cmd: &CMD_OUTLINE_FREEZE,
        width_cmd: &CMD_OUTLINE_WIDTH_FREEZE,
        color_cmd: &CMD_OUTLINE_COLOR_FREEZE,
    },
    OutlineKindSpec {
        label: "Outline unfreeze",
        toggle_cmd: &CMD_OUTLINE_UNFREEZE,
        width_cmd: &CMD_OUTLINE_WIDTH_UNFREEZE,
        color_cmd: &CMD_OUTLINE_COLOR_UNFREEZE,
    },
    OutlineKindSpec {
        label: "Outline kill",
        toggle_cmd: &CMD_OUTLINE_KILL,
        width_cmd: &CMD_OUTLINE_WIDTH_KILL,
        color_cmd: &CMD_OUTLINE_COLOR_KILL,
    },
    OutlineKindSpec {
        label: "Outline tele",
        toggle_cmd: &CMD_OUTLINE_TELE,
        width_cmd: &CMD_OUTLINE_WIDTH_TELE,
        color_cmd: &CMD_OUTLINE_COLOR_TELE,
    },
];

pub(super) fn render_outlines_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.outline != 0;
    let extra_rows = if enabled {
        1 + [
            cfg.outline_solid != 0,
            cfg.outline_freeze != 0,
            cfg.outline_unfreeze != 0,
            cfg.outline_kill != 0,
            cfg.outline_tele != 0,
        ]
        .into_iter()
        .map(|on| if on { 3 } else { 1 })
        .sum::<usize>()
    } else {
        0
    };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Tile outlines"),
        1 + extra_rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let row = next_row(&mut area);
    let mut changed = ext_checkbox(
        ui,
        host,
        state.visuals_extra.outline_id,
        &host.localize("Enable"),
        &mut cfg.outline,
        &row,
        ROW_HEIGHT,
        &CMD_OUTLINE,
    );
    if !enabled {
        return changed;
    }

    let ent_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.outline_entities_id,
        &host.localize("Only in entities"),
        &mut cfg.outline_entities,
        &ent_row,
        ROW_HEIGHT,
        &CMD_OUTLINE_ENTITIES,
    );

    let default_rgba = unpack_hsla_alpha_color(DEFAULT_OUTLINE_COLOR_PACKED);
    for idx in 0..5 {
        let (toggle, width, color) = outline_fields_mut(cfg, idx);
        let ui_kind = &state.visuals_extra.outline_kinds[idx];
        let spec = &OUTLINE_KIND_SPECS[idx];
        changed |= render_outline_kind_rows(
            ui,
            &mut area,
            ui_kind,
            spec,
            toggle,
            width,
            color,
            default_rgba,
            host,
        );
    }
    changed
}

fn outline_fields_mut(cfg: &mut ExtentedConfig, idx: usize) -> (&mut i32, &mut i32, &mut u32) {
    match idx {
        0 => (
            &mut cfg.outline_solid,
            &mut cfg.outline_width_solid,
            &mut cfg.outline_color_solid,
        ),
        1 => (
            &mut cfg.outline_freeze,
            &mut cfg.outline_width_freeze,
            &mut cfg.outline_color_freeze,
        ),
        2 => (
            &mut cfg.outline_unfreeze,
            &mut cfg.outline_width_unfreeze,
            &mut cfg.outline_color_unfreeze,
        ),
        3 => (
            &mut cfg.outline_kill,
            &mut cfg.outline_width_kill,
            &mut cfg.outline_color_kill,
        ),
        _ => (
            &mut cfg.outline_tele,
            &mut cfg.outline_width_tele,
            &mut cfg.outline_color_tele,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_outline_kind_rows(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    ui_kind: &OutlineKindUiState,
    spec: &OutlineKindSpec<'_>,
    enabled: &mut i32,
    width: &mut i32,
    color: &mut u32,
    default_rgba: ColorRgba,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let toggle_row = next_row(area);
    let mut changed = ext_checkbox(
        ui,
        host,
        ui_kind.enabled_id,
        &host.localize(spec.label),
        enabled,
        &toggle_row,
        ROW_HEIGHT,
        spec.toggle_cmd,
    );
    if *enabled == 0 {
        return changed;
    }

    let width_row = next_row(area);
    changed |= ext_slider(
        ui,
        host,
        &ui_kind.width,
        width,
        &width_row,
        &host.localize("Width"),
        1,
        16,
        0,
        "",
        spec.width_cmd,
    );
    let color_row = next_row(area);
    let color_lbl = host.localize("Color");
    changed |= ext_color_picker_alpha(
        ui,
        host,
        &ui_kind.color,
        &color_row,
        &color_lbl,
        color,
        default_rgba,
        spec.color_cmd,
    );
    changed
}

pub(super) fn render_rgb_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let any_active =
        cfg.rgb_tees != 0 || cfg.rgb_weapons != 0 || cfg.rgb_hook != 0 || cfg.rgb_others != 0;
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("RGB colors"),
        if any_active { 6 } else { 4 },
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let r1 = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.rgb_tees_id,
        &host.localize("Tees"),
        &mut cfg.rgb_tees,
        &r1,
        ROW_HEIGHT,
        &CMD_RGB_TEES,
    );
    let r2 = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.rgb_weapons_id,
        &host.localize("Weapons"),
        &mut cfg.rgb_weapons,
        &r2,
        ROW_HEIGHT,
        &CMD_RGB_WEAPONS,
    );
    let r3 = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.rgb_hook_id,
        &host.localize("Hook"),
        &mut cfg.rgb_hook,
        &r3,
        ROW_HEIGHT,
        &CMD_RGB_HOOK,
    );
    let r4 = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.rgb_others_id,
        &host.localize("Other players"),
        &mut cfg.rgb_others,
        &r4,
        ROW_HEIGHT,
        &CMD_RGB_OTHERS,
    );
    if !any_active {
        return changed;
    }

    let mode_opt_strs = [
        host.localize("Rainbow"),
        host.localize("Pulse"),
        host.localize("Darkness"),
        host.localize("Random"),
    ];
    let mode_opts: [&str; 4] = [
        &mode_opt_strs[0],
        &mode_opt_strs[1],
        &mode_opt_strs[2],
        &mode_opt_strs[3],
    ];
    let r5 = next_row(&mut area);
    changed |= dropdown_choice(
        ui,
        host,
        &mut state.visuals_extra.rgb_mode,
        &r5,
        &host.localize("Mode"),
        &mut cfg.rgb_mode,
        &mode_opts,
        &CMD_RGB_MODE,
    );
    let r6 = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.rgb_speed,
        &mut cfg.rgb_speed,
        &r6,
        &host.localize("Speed"),
        0,
        1000,
        0,
        "%",
        &CMD_RGB_SPEED,
    );
    changed
}

pub(super) fn render_tee_tail_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.tee_tail != 0;
    let show_color = enabled && cfg.tee_tail_color_mode == TEE_TAIL_COLOR_SOLID;
    let style_rows = if !enabled {
        0
    } else if matches!(
        cfg.tee_tail_style,
        TEE_TAIL_STYLE_SPARKLE_PIXELS | TEE_TAIL_STYLE_NEW_YEAR | TEE_TAIL_STYLE_CONSTELLATION
    ) {
        4
    } else if cfg.tee_tail_style == TEE_TAIL_STYLE_HELIX {
        1
    } else {
        0
    };
    let num_rows = if !enabled {
        1
    } else {
        9 + usize::from(show_color) + style_rows
    };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Tee tail"),
        num_rows,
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
        state.visuals_extra.tee_tail_id,
        &host.localize("Enable"),
        &mut cfg.tee_tail,
        &r1,
        ROW_HEIGHT,
        &CMD_TEE_TAIL,
    );
    if !enabled {
        return changed;
    }

    changed |= render_tee_tail_toggles(ui, &mut area, state, cfg, host);
    changed |= render_tee_tail_appearance(ui, &mut area, state, cfg, show_color, host);
    changed
}

fn render_tee_tail_toggles(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    state: &ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let mut changed = false;
    let r2 = next_row(area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.tee_tail_others_id,
        &host.localize("Other players"),
        &mut cfg.tee_tail_others,
        &r2,
        ROW_HEIGHT,
        &CMD_TEE_TAIL_OTHERS,
    );
    let r3 = next_row(area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.tee_tail_fade_id,
        &host.localize("Fade"),
        &mut cfg.tee_tail_fade,
        &r3,
        ROW_HEIGHT,
        &CMD_TEE_TAIL_FADE,
    );
    let r4 = next_row(area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.tee_tail_taper_id,
        &host.localize("Taper"),
        &mut cfg.tee_tail_taper,
        &r4,
        ROW_HEIGHT,
        &CMD_TEE_TAIL_TAPER,
    );
    changed
}

fn render_tee_tail_appearance(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    show_color: bool,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let style_opt_strs = [
        host.localize("Simple"),
        host.localize("Sparkle pixels"),
        host.localize("Neon glow"),
        host.localize("Helix"),
        host.localize("Plasma orbs"),
        host.localize("New Year"),
        host.localize("Constellation"),
    ];
    let style_opts: [&str; 7] = [
        &style_opt_strs[0],
        &style_opt_strs[1],
        &style_opt_strs[2],
        &style_opt_strs[3],
        &style_opt_strs[4],
        &style_opt_strs[5],
        &style_opt_strs[6],
    ];
    let r_style = next_row(area);
    let mut changed = dropdown_choice(
        ui,
        host,
        &mut state.visuals_extra.tee_tail_style,
        &r_style,
        &host.localize("Style"),
        &mut cfg.tee_tail_style,
        &style_opts,
        &CMD_TEE_TAIL_STYLE,
    );
    changed |= render_tee_tail_style_options(ui, area, state, cfg, host);

    let mode_opt_strs = [
        host.localize("Solid"),
        host.localize("Tee color"),
        host.localize("RGB"),
        host.localize("Speed"),
    ];
    let mode_opts: [&str; 4] = [
        &mode_opt_strs[0],
        &mode_opt_strs[1],
        &mode_opt_strs[2],
        &mode_opt_strs[3],
    ];
    let r5 = next_row(area);
    changed |= dropdown_choice(
        ui,
        host,
        &mut state.visuals_extra.tee_tail_color_mode,
        &r5,
        &host.localize("Color mode"),
        &mut cfg.tee_tail_color_mode,
        &mode_opts,
        &CMD_TEE_TAIL_COLOR_MODE,
    );
    if show_color {
        let rc = next_row(area);
        let color_lbl = host.localize("Color");
        changed |= ext_color_picker(
            ui,
            host,
            &state.visuals_extra.tee_tail_color,
            &rc,
            &color_lbl,
            &mut cfg.tee_tail_color,
            unpack_hsla_color(255, 1.0),
            &CMD_TEE_TAIL_COLOR,
        );
    }
    let rw = next_row(area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.tee_tail_width,
        &mut cfg.tee_tail_width,
        &rw,
        &host.localize("Width"),
        0,
        20,
        0,
        "",
        &CMD_TEE_TAIL_WIDTH,
    );
    let rl = next_row(area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.tee_tail_length,
        &mut cfg.tee_tail_length,
        &rl,
        &host.localize("Length"),
        5,
        200,
        0,
        "",
        &CMD_TEE_TAIL_LENGTH,
    );
    let ra = next_row(area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.tee_tail_alpha,
        &mut cfg.tee_tail_alpha,
        &ra,
        &host.localize("Opacity"),
        1,
        100,
        0,
        "%",
        &CMD_TEE_TAIL_ALPHA,
    );
    changed
}

fn render_tee_tail_style_options(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &dyn ExtentedUiHost,
) -> bool {
    let mut changed = false;
    if matches!(
        cfg.tee_tail_style,
        TEE_TAIL_STYLE_SPARKLE_PIXELS | TEE_TAIL_STYLE_NEW_YEAR | TEE_TAIL_STYLE_CONSTELLATION
    ) {
        let r1 = next_row(area);
        changed |= ext_slider(
            ui,
            host,
            &state.visuals_extra.tee_tail_sparkle_density,
            &mut cfg.tee_tail_sparkle_density,
            &r1,
            &host.localize("Density"),
            1,
            8,
            0,
            "",
            &CMD_TEE_TAIL_SPARKLE_DENSITY,
        );
        let r2 = next_row(area);
        changed |= ext_slider(
            ui,
            host,
            &state.visuals_extra.tee_tail_sparkle_size,
            &mut cfg.tee_tail_sparkle_size,
            &r2,
            &host.localize("Particle size"),
            50,
            250,
            0,
            "%",
            &CMD_TEE_TAIL_SPARKLE_SIZE,
        );
        let r3 = next_row(area);
        changed |= ext_slider(
            ui,
            host,
            &state.visuals_extra.tee_tail_sparkle_spread,
            &mut cfg.tee_tail_sparkle_spread,
            &r3,
            &host.localize("Spread"),
            20,
            250,
            0,
            "%",
            &CMD_TEE_TAIL_SPARKLE_SPREAD,
        );
        let r4 = next_row(area);
        changed |= ext_slider(
            ui,
            host,
            &state.visuals_extra.tee_tail_sparkle_speed,
            &mut cfg.tee_tail_sparkle_speed,
            &r4,
            &host.localize("Twinkle speed"),
            0,
            300,
            0,
            "%",
            &CMD_TEE_TAIL_SPARKLE_SPEED,
        );
    } else if cfg.tee_tail_style == TEE_TAIL_STYLE_HELIX {
        let row = next_row(area);
        let cur = cfg.tee_tail_helix_count.clamp(2, 4) - 2;
        let next = ext_dropdown(
            ui,
            host,
            &mut state.visuals_extra.tee_tail_helix_count,
            &row,
            &host.localize("Strands"),
            cur,
            &["2", "3", "4"],
            &CMD_TEE_TAIL_HELIX_COUNT,
        );
        if next != cur {
            cfg.tee_tail_helix_count = (next + 2).clamp(2, 4);
            changed = true;
        }
    }
    changed
}

pub(super) fn render_cursor_draw_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let help_msg = host.localize(
        "Binds for drawing, erasing, and clearing are configured in Controls -> ReNet Extented.",
    );
    let options = SectionBoxOptions {
        red: false,
        help: Some(SectionBoxHelp {
            button: &state.visuals_extra.bg_draw_help_btn,
            text: &help_msg,
        }),
    };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Cursor draw"),
        5,
        options,
        host,
    );
    if clipped {
        return false;
    }

    let r1 = next_row(&mut area);
    let color_lbl = host.localize("Color");
    let mut changed = ext_color_picker(
        ui,
        host,
        &state.visuals_extra.bg_draw_color,
        &r1,
        &color_lbl,
        &mut cfg.bg_draw_color,
        unpack_hsla_color(DEFAULT_BG_DRAW_COLOR_PACKED, 1.0),
        &CMD_BG_DRAW_COLOR,
    );
    let r2 = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.bg_draw_width,
        &mut cfg.bg_draw_width,
        &r2,
        &host.localize("Width"),
        1,
        50,
        0,
        "",
        &CMD_BG_DRAW_WIDTH,
    );
    let r3 = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.bg_draw_fade_time,
        &mut cfg.bg_draw_fade_time,
        &r3,
        &host.localize("Fade time"),
        0,
        600,
        0,
        "s",
        &CMD_BG_DRAW_FADE_TIME,
    );
    let r4 = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.bg_draw_max_items,
        &mut cfg.bg_draw_max_items,
        &r4,
        &host.localize("Max items"),
        0,
        2048,
        0,
        "",
        &CMD_BG_DRAW_MAX_ITEMS,
    );

    let r5 = next_row(&mut area);
    let (_, clear_btn) = r5.v_split_right(110.0);
    if host.tab_button(
        ui,
        state.visuals_extra.bg_draw_clear_id,
        &host.localize("Clear"),
        false,
        &clear_btn,
        Corners::ALL,
    ) {
        host.clear_cursor_draw();
    }
    let clear_tip = format!("{}: {}", host.localize("Command"), CMD_BG_DRAW_CLEAR_NAME);
    ui.do_tooltip(state.visuals_extra.bg_draw_clear_id, &clear_btn, &clear_tip, -1.0);
    let _ = (BUTTONFLAG_LEFT, font_icon::FOLDER);
    changed
}

pub(super) fn render_player_indicator_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.player_indicator != 0;
    let extra_rows = if !enabled {
        0
    } else {
        8 + 1
            + 2
            + if cfg.player_indicator_var_dist != 0 {
                3
            } else {
                1
            }
            + 3
    };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Player indicators"),
        1 + extra_rows,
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
        state.visuals_extra.player_indicator_id,
        &host.localize("Enable"),
        &mut cfg.player_indicator,
        &r1,
        ROW_HEIGHT,
        &CMD_PLAYER_INDICATOR,
    );
    if !enabled {
        return changed;
    }

    changed |= render_player_indicator_toggles(ui, &mut area, state, cfg, host);
    changed |= render_player_indicator_geometry(ui, &mut area, state, cfg, host);
    changed |= render_player_indicator_colors(ui, &mut area, state, cfg, host);
    changed
}

fn render_player_indicator_toggles(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    state: &ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let mut changed = false;
    let items: [(UiId, &str, &ExtCommandSpec, usize); 8] = [
        (
            state.visuals_extra.player_indicator_freeze_only_id,
            "Freeze only",
            &CMD_PLAYER_INDICATOR_FREEZE_ONLY,
            0,
        ),
        (
            state.visuals_extra.player_indicator_team_only_id,
            "Only in team",
            &CMD_PLAYER_INDICATOR_TEAM_ONLY,
            1,
        ),
        (
            state.visuals_extra.player_indicator_hide_visible_id,
            "Hide visible on screen",
            &CMD_PLAYER_INDICATOR_HIDE_VISIBLE,
            2,
        ),
        (
            state.visuals_extra.player_indicator_tees_id,
            "Show mini tees",
            &CMD_PLAYER_INDICATOR_TEES,
            3,
        ),
        (
            state.visuals_extra.player_indicator_var_dist_id,
            "Variable distance",
            &CMD_PLAYER_INDICATOR_VAR_DIST,
            4,
        ),
        (
            state.visuals_extra.player_indicator_smooth_id,
            "Smooth animations",
            &CMD_PLAYER_INDICATOR_SMOOTH,
            5,
        ),
        (
            state.visuals_extra.player_indicator_trail_id,
            "Indicator trail",
            &CMD_PLAYER_INDICATOR_TRAIL,
            6,
        ),
        (
            state.visuals_extra.player_indicator_events_id,
            "Event reactions",
            &CMD_PLAYER_INDICATOR_EVENTS,
            7,
        ),
    ];
    for (id, label, cmd, slot) in items {
        let row = next_row(area);
        let val = match slot {
            0 => &mut cfg.player_indicator_freeze_only,
            1 => &mut cfg.player_indicator_team_only,
            2 => &mut cfg.player_indicator_hide_visible,
            3 => &mut cfg.player_indicator_tees,
            4 => &mut cfg.player_indicator_var_dist,
            5 => &mut cfg.player_indicator_smooth,
            6 => &mut cfg.player_indicator_trail,
            _ => &mut cfg.player_indicator_events,
        };
        changed |= ext_checkbox(ui, host, id, &host.localize(label), val, &row, ROW_HEIGHT, cmd);
    }
    changed
}

fn render_player_indicator_geometry(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    state: &ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let mut changed = false;
    let row = next_row(area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.player_indicator_radius,
        &mut cfg.player_indicator_radius,
        &row,
        &host.localize("Indicator size"),
        1,
        16,
        0,
        "",
        &CMD_PLAYER_INDICATOR_RADIUS,
    );
    let op_row = next_row(area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.player_indicator_opacity,
        &mut cfg.player_indicator_opacity,
        &op_row,
        &host.localize("Opacity"),
        0,
        100,
        0,
        "%",
        &CMD_PLAYER_INDICATOR_OPACITY,
    );
    let offset_lbl = if cfg.player_indicator_var_dist != 0 {
        host.localize("Min offset")
    } else {
        host.localize("Offset")
    };
    let off_row = next_row(area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.player_indicator_offset,
        &mut cfg.player_indicator_offset,
        &off_row,
        &offset_lbl,
        16,
        200,
        0,
        "",
        &CMD_PLAYER_INDICATOR_OFFSET,
    );
    if cfg.player_indicator_var_dist != 0 {
        let max_row = next_row(area);
        changed |= ext_slider(
            ui,
            host,
            &state.visuals_extra.player_indicator_offset_max,
            &mut cfg.player_indicator_offset_max,
            &max_row,
            &host.localize("Max offset"),
            16,
            200,
            0,
            "",
            &CMD_PLAYER_INDICATOR_OFFSET_MAX,
        );
        let dist_row = next_row(area);
        changed |= ext_slider(
            ui,
            host,
            &state.visuals_extra.player_indicator_max_dist,
            &mut cfg.player_indicator_max_dist,
            &dist_row,
            &host.localize("Max distance"),
            500,
            7000,
            0,
            "",
            &CMD_PLAYER_INDICATOR_MAX_DIST,
        );
    }
    changed
}

fn render_player_indicator_colors(
    ui: &mut UiCtx<'_>,
    area: &mut UiRect,
    state: &ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let mut changed = false;
    let alive_lbl = host.localize("Alive color");
    let r1 = next_row(area);
    changed |= ext_color_picker(
        ui,
        host,
        &state.visuals_extra.player_indicator_alive_color,
        &r1,
        &alive_lbl,
        &mut cfg.player_indicator_alive_color,
        unpack_hsla_color(DEFAULT_INDICATOR_ALIVE_COLOR, 1.0),
        &CMD_PLAYER_INDICATOR_ALIVE_COLOR,
    );
    let freeze_lbl = host.localize("Freeze color");
    let r2 = next_row(area);
    changed |= ext_color_picker(
        ui,
        host,
        &state.visuals_extra.player_indicator_freeze_color,
        &r2,
        &freeze_lbl,
        &mut cfg.player_indicator_freeze_color,
        unpack_hsla_color(DEFAULT_INDICATOR_FREEZE_COLOR, 1.0),
        &CMD_PLAYER_INDICATOR_FREEZE_COLOR,
    );
    let saved_lbl = host.localize("Saving color");
    let r3 = next_row(area);
    changed |= ext_color_picker(
        ui,
        host,
        &state.visuals_extra.player_indicator_saved_color,
        &r3,
        &saved_lbl,
        &mut cfg.player_indicator_saved_color,
        unpack_hsla_color(DEFAULT_INDICATOR_SAVED_COLOR, 1.0),
        &CMD_PLAYER_INDICATOR_SAVED_COLOR,
    );
    changed
}

pub(super) fn render_hammer_hit_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.hammer_hit != 0;
    let show_custom_color = enabled && cfg.hammer_hit_color_mode == HAMMER_HIT_COLOR_CUSTOM;
    let rows = if !enabled {
        1
    } else if show_custom_color {
        5
    } else {
        4
    };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Hammer hit"),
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
        state.visuals_extra.hammer_hit_id,
        &host.localize("Enable"),
        &mut cfg.hammer_hit,
        &r1,
        ROW_HEIGHT,
        &CMD_HAMMER_HIT,
    );
    if !enabled {
        return changed;
    }

    let style_strs = [
        host.localize("Shockwave Nova"),
        host.localize("Magic Circle"),
        host.localize("Particle Burst"),
        host.localize("Blackhole Implosion"),
        host.localize("Directional Slash"),
        host.localize("New Year"),
    ];
    let style_opts: [&str; 6] = [
        &style_strs[0],
        &style_strs[1],
        &style_strs[2],
        &style_strs[3],
        &style_strs[4],
        &style_strs[5],
    ];
    let r2 = next_row(&mut area);
    changed |= dropdown_choice(
        ui,
        host,
        &mut state.visuals_extra.hammer_hit_style,
        &r2,
        &host.localize("Style"),
        &mut cfg.hammer_hit_style,
        &style_opts,
        &CMD_HAMMER_HIT_STYLE,
    );

    let color_mode_strs = [
        host.localize("Tee color"),
        host.localize("Victim color"),
        host.localize("Custom color"),
    ];
    let color_mode_opts: [&str; 3] = [
        &color_mode_strs[0],
        &color_mode_strs[1],
        &color_mode_strs[2],
    ];
    let r_cm = next_row(&mut area);
    changed |= dropdown_choice(
        ui,
        host,
        &mut state.visuals_extra.hammer_hit_color_mode,
        &r_cm,
        &host.localize("Color mode"),
        &mut cfg.hammer_hit_color_mode,
        &color_mode_opts,
        &CMD_HAMMER_HIT_COLOR_MODE,
    );

    if show_custom_color {
        let color_lbl = host.localize("Color");
        let r3 = next_row(&mut area);
        changed |= ext_color_picker(
            ui,
            host,
            &state.visuals_extra.hammer_hit_color,
            &r3,
            &color_lbl,
            &mut cfg.hammer_hit_color,
            unpack_hsla_color(DEFAULT_HAMMER_HIT_COLOR, 1.0),
            &CMD_HAMMER_HIT_COLOR,
        );
    }

    let r4 = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.hammer_hit_size,
        &mut cfg.hammer_hit_size,
        &r4,
        &host.localize("Effect size"),
        50,
        200,
        0,
        "%",
        &CMD_HAMMER_HIT_SIZE,
    );
    changed
}

pub(super) fn render_detailed_votes_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Detailed votes"),
        2,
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
        state.visuals_extra.detailed_votes_counts_id,
        &host.localize("Voter count"),
        &mut cfg.detailed_votes_counts,
        &r1,
        ROW_HEIGHT,
        &CMD_DETAILED_VOTES_COUNTS,
    );

    let r2 = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.detailed_votes_bar_id,
        &host.localize("Enhanced vote bar"),
        &mut cfg.detailed_votes_bar,
        &r2,
        ROW_HEIGHT,
        &CMD_DETAILED_VOTES_BAR,
    );
    changed
}

pub(super) fn render_pet_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.pet_show != 0;
    let rows = if enabled { 4 } else { 1 };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Pet"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let r_show = next_row(&mut area);
    let mut changed = ext_checkbox(
        ui,
        host,
        state.visuals_extra.pet_show_id,
        &host.localize("Show the pet"),
        &mut cfg.pet_show,
        &r_show,
        ROW_HEIGHT,
        &CMD_PET_SHOW,
    );
    if !enabled {
        return changed;
    }

    let r_skin = next_row(&mut area);
    changed |= ext_edit_box(
        ui,
        host,
        &state.visuals_extra.pet_skin,
        &r_skin,
        &host.localize("Pet skin"),
        &mut cfg.pet_skin,
        Corners::ALL,
        &CMD_PET_SKIN,
    );

    let r_size = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.pet_size,
        &mut cfg.pet_size,
        &r_size,
        &host.localize("Pet size"),
        10,
        500,
        0,
        "%",
        &CMD_PET_SIZE,
    );

    let r_alpha = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.visuals_extra.pet_alpha,
        &mut cfg.pet_alpha,
        &r_alpha,
        &host.localize("Pet opacity"),
        10,
        100,
        0,
        "%",
        &CMD_PET_ALPHA,
    );

    changed
}

pub(super) fn render_identity_hide_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.identity_hide != 0;
    let name_on = cfg.identity_hide_name != 0;
    let rows = if enabled {
        6 + usize::from(name_on)
    } else {
        1
    };
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Identity hide"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let r_en = next_row(&mut area);
    let mut changed = ext_checkbox(
        ui,
        host,
        state.visuals_extra.identity_hide_id,
        &host.localize("Enable"),
        &mut cfg.identity_hide,
        &r_en,
        ROW_HEIGHT,
        &CMD_IDENTITY_HIDE,
    );
    if !enabled {
        return changed;
    }

    let r_dummy = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.identity_hide_dummy_id,
        &host.localize("Apply to dummy"),
        &mut cfg.identity_hide_dummy,
        &r_dummy,
        ROW_HEIGHT,
        &CMD_IDENTITY_HIDE_DUMMY,
    );

    let r_name = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.identity_hide_name_id,
        &host.localize("Hide nickname everywhere"),
        &mut cfg.identity_hide_name,
        &r_name,
        ROW_HEIGHT,
        &CMD_IDENTITY_HIDE_NAME,
    );
    if name_on {
        let r_alias = next_row(&mut area).v_split_left(14.0).1;
        changed |= ext_edit_box(
            ui,
            host,
            &state.visuals_extra.identity_hide_alias,
            &r_alias,
            &host.localize("Replacement alias"),
            &mut cfg.identity_hide_alias,
            Corners::ALL,
            &CMD_IDENTITY_HIDE_ALIAS,
        );
    }

    let r_skin = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.identity_hide_skin_id,
        &host.localize("Decolorize & default tee"),
        &mut cfg.identity_hide_skin,
        &r_skin,
        ROW_HEIGHT,
        &CMD_IDENTITY_HIDE_SKIN,
    );

    let r_msgs = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.identity_hide_messages_id,
        &host.localize("Hide own messages"),
        &mut cfg.identity_hide_messages,
        &r_msgs,
        ROW_HEIGHT,
        &CMD_IDENTITY_HIDE_MESSAGES,
    );

    let r_extras = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.visuals_extra.identity_hide_extras_id,
        &host.localize("Hide clan, flag & eyes"),
        &mut cfg.identity_hide_extras,
        &r_extras,
        ROW_HEIGHT,
        &CMD_IDENTITY_HIDE_EXTRAS,
    );

    changed
}

#[allow(clippy::too_many_arguments)]
fn dropdown_choice(
    ui: &mut UiCtx<'_>,
    host: &dyn ExtentedUiHost,
    state: &mut ExtDropDownState,
    rect: &UiRect,
    label: &str,
    value: &mut i32,
    options: &[&str],
    cmd: &'static ExtCommandSpec,
) -> bool {
    let selected = ext_dropdown(ui, host, state, rect, label, *value, options, cmd);
    if selected != *value {
        *value = selected;
        true
    } else {
        false
    }
}
