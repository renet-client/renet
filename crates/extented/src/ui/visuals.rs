//! `Visuals` subtab inside `Extented` settings.

use renet_graphics::{ColorRgba, Corners, Vec2};
use renet_text::{DEFAULT_TEXT_COLOR, TEXTALIGN_ML};
use renet_ui::{BUTTONFLAG_LEFT, LabelProperties, ScrollRegion, UiCtx, UiRect, font_icon};

use super::widgets::{
    COLUMN_GAP, ROW_HEIGHT, SectionBoxOptions, ToggleSelectorLayout, begin_section_box,
    ext_checkbox, ext_color_picker, ext_dropdown, ext_edit_box, ext_slider, ext_toggle_selector,
    next_row, next_rows,
};
use super::{ExtentedUiHost, ExtentedUiState};
use crate::commands::{
    CMD_CUSTOM_FONT, CMD_EMOTE_WHEEL_ANIM_MODE, CMD_EMOTE_WHEEL_ANIM_MS,
    CMD_EMOTE_WHEEL_HOVER_ANIM_MS, CMD_EMOTE_WHEEL_HOVER_SCALE, CMD_FONT_SIZE, CMD_HAMMER_MODE,
    CMD_HUD_LAST_NOTIFY, CMD_HUD_LAST_NOTIFY_BG_ALPHA, CMD_HUD_LAST_NOTIFY_BG_COLOR,
    CMD_HUD_LAST_NOTIFY_IGNORE_DUMMY, CMD_HUD_LAST_NOTIFY_OFFSET_X,
    CMD_HUD_LAST_NOTIFY_OFFSET_Y, CMD_HUD_LAST_NOTIFY_OTHERS,
    CMD_HUD_LAST_NOTIFY_SIZE, CMD_HUD_LAST_NOTIFY_TEAM_ONLY, CMD_HUD_LAST_NOTIFY_TEXT,
    CMD_HUD_LAST_NOTIFY_TEXT_COLOR,
    CMD_HUD_WEAPON_ANIM, CMD_HIDE_MENU_STATUS, CMD_MENTION_BUBBLES,
    CMD_MENTION_BUBBLES_DURATION, CMD_MENTION_BUBBLES_HIDE_IN_FLOATING_CHAT,
    CMD_MENTION_BUBBLES_SIZE, CMD_MENTION_BUBBLES_X, CMD_MENTION_BUBBLES_Y,
    CMD_MENU_ANIM_HOVER, CMD_MENU_ANIM_OTHER, CMD_MENU_ANIM_SETTINGS,
    CMD_MENU_TEE_CURSOR, CMD_MENU_UI_SOUND_BUTTON, CMD_MENU_UI_SOUND_CHECKBOX,
    CMD_MENU_UI_SOUND_CLOSE, CMD_MENU_UI_SOUND_FOCUS, CMD_MENU_UI_SOUND_HOVER,
    CMD_MENU_UI_SOUND_OPEN, CMD_MENU_UI_SOUND_SLIDER, CMD_MENU_UI_SOUND_TAB,
    CMD_MENU_UI_SOUNDS, CMD_NAMEPLATE_COUNTRY, CMD_NAMEPLATE_FINISH_FLAG,
    CMD_NAMEPLATE_MENU_ICON, CMD_NAMEPLATE_PING_CIRCLE, CMD_NAMEPLATE_PING_HIDE_MS,
    CMD_NAMEPLATE_PING_POSITION, CMD_NAMEPLATE_PING_STYLE, CMD_NAMEPLATE_SPEC_DIM,
    CMD_WHITE_FEET, ExtCommandSpec,
};
use crate::config::{ExtentedConfig, UI_SOUND_CHOICE_NAMES};
use crate::features::{
    DEFAULT_INFO_PANEL_TEXT_RGBA, NAMEPLATE_PING_STYLE_NUMBERS, default_last_notify_bg_rgba,
};

pub(super) fn render_visuals_tab(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    content: UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let col_width = ((content.w - COLUMN_GAP) / 2.0).max(160.0);
    let (mut left, mut right) = content.v_split_left(col_width);
    right = right.v_split_left(COLUMN_GAP).1;

    let mut changed = false;
    changed |= render_font_box(ui, scroll, &mut left, state, cfg, host);
    changed |= render_tee_hammer_box(ui, scroll, &mut left, state, cfg, host);
    changed |=
        super::visuals_bc::render_weapon_lasers_box(ui, scroll, &mut left, &mut state.visuals_bc, cfg, host);
    changed |=
        super::visuals_fx::render_pistol_fx_box(ui, scroll, &mut left, &mut state.visuals_fx, cfg, host);
    changed |=
        super::visuals_fx::render_tee_elastic_box(ui, scroll, &mut left, &mut state.visuals_fx, cfg, host);
    changed |= super::visuals_fx::render_jump_shockwave_box(
        ui,
        scroll,
        &mut left,
        &mut state.visuals_fx,
        cfg,
        host,
    );
    changed |= super::visuals_extra::render_hammer_hit_box(ui, scroll, &mut left, state, cfg, host);
    changed |= super::jump_height::render_jump_height_box(ui, scroll, &mut left, state, cfg, host);
    changed |=
        super::visuals_extra::render_frozen_tees_box(ui, scroll, &mut left, state, cfg, host);
    changed |= super::visuals_extra::render_rgb_box(ui, scroll, &mut left, state, cfg, host);
    changed |= super::visuals_extra::render_pet_box(ui, scroll, &mut left, state, cfg, host);
    changed |= super::visuals_extra::render_identity_hide_box(ui, scroll, &mut left, state, cfg, host);
    changed |= super::visuals_extra::render_tee_tail_box(ui, scroll, &mut left, state, cfg, host);
    changed |=
        super::visuals_fx::render_hook_glow_box(ui, scroll, &mut right, &mut state.visuals_fx, cfg, host);
    changed |= super::visuals_fx::render_screen_stretch_box(
        ui,
        scroll,
        &mut right,
        &mut state.visuals_fx,
        cfg,
        host,
    );
    changed |= super::camera::render_camera_box(
        ui,
        scroll,
        &mut left,
        &mut state.camera,
        cfg,
        host,
    );
    changed |=
        super::visuals_extra::render_player_indicator_box(ui, scroll, &mut left, state, cfg, host);
    changed |=
        super::visuals_bc::render_motion_blur_box(ui, scroll, &mut left, &mut state.visuals_bc, cfg, host);
    changed |= super::visuals_color::render_color_correction_box(
        ui,
        scroll,
        &mut left,
        &mut state.visuals_color,
        cfg,
        host,
    );
    changed |= super::visuals_color::render_cvd_box(
        ui,
        scroll,
        &mut left,
        &mut state.visuals_color,
        cfg,
        host,
    );
    changed |= render_nameplates_box(ui, scroll, &mut right, state, cfg, host);
    changed |=
        super::visuals_bc::render_gradient_box(ui, scroll, &mut right, &mut state.visuals_bc, cfg, host);
    changed |= render_menu_box(ui, scroll, &mut right, state, cfg, host);
    changed |=
        super::visuals_bc::render_particles_3d_box(ui, scroll, &mut right, &mut state.visuals_bc, cfg, host);
    changed |= super::floating_chat::render_floating_chat_box(
        ui,
        scroll,
        &mut right,
        &mut state.floating_chat,
        cfg,
        host,
    );
    changed |= render_mention_bubbles_box(ui, scroll, &mut right, state, cfg, host);
    changed |= render_hud_box(ui, scroll, &mut right, state, cfg, host);
    changed |= render_emote_wheel_box(ui, scroll, &mut right, state, cfg, host);
    changed |= super::freeze_hook::render_hook_wheel_box(
        ui,
        scroll,
        &mut right,
        &mut state.freeze_hook,
        cfg,
        host,
    );
    changed |= super::freeze_hook::render_freeze_timer_box(
        ui,
        scroll,
        &mut right,
        &mut state.freeze_hook,
        cfg,
        host,
    );
    changed |=
        super::visuals_extra::render_detailed_votes_box(ui, scroll, &mut right, state, cfg, host);
    changed |= super::visuals_extra::render_outlines_box(ui, scroll, &mut right, state, cfg, host);
    changed |=
        super::visuals_extra::render_cursor_draw_box(ui, scroll, &mut right, state, cfg, host);
    changed
}

fn render_font_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let (mut box_area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Font"),
        5,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let faces: Vec<String> = ui.text.custom_faces().to_vec();
    let face_refs: Vec<&str> = faces.iter().map(String::as_str).collect();
    let cur_face_idx = faces
        .iter()
        .position(|f| f.eq_ignore_ascii_case(&cfg.custom_font))
        .map(|i| i as i32)
        .unwrap_or(0);

    let font_row = next_row(&mut box_area);
    let (drop_area, folder_btn) = font_row.v_split_right(ROW_HEIGHT);
    let drop_area = drop_area.v_split_right(4.0).0;
    if !face_refs.is_empty() {
        let new_idx = ext_dropdown(
            ui,
            host,
            &mut state.font_drop_down,
            &drop_area,
            &host.localize("Custom font"),
            cur_face_idx,
            &face_refs,
            &CMD_CUSTOM_FONT,
        );
        if new_idx != cur_face_idx
            && let Some(selected) = faces.get(new_idx as usize)
        {
            cfg.custom_font = selected.clone();
            host.on_font_changed(ui, &cfg.custom_font);
            changed = true;
        }
    }
    if ui.do_button_font_icon(
        &state.font_dir_btn,
        font_icon::FOLDER,
        0,
        &folder_btn,
        BUTTONFLAG_LEFT,
        Corners::ALL,
        true,
        None,
    ) != 0
    {
        host.open_fonts_dir();
    }

    let size_row = next_row(&mut box_area);
    if ext_slider(
        ui,
        host,
        &state.font_size,
        &mut cfg.font_size,
        &size_row,
        &host.localize("Font size"),
        70,
        150,
        0,
        "%",
        &CMD_FONT_SIZE,
    ) {
        cfg.font_size = cfg.font_size.clamp(70, 150);
        host.on_font_size_changed(ui, cfg.font_size);
        changed = true;
    }

    let preview_rect = next_rows(&mut box_area, 3);
    render_font_preview(ui, &preview_rect, host);

    changed
}

fn render_font_preview(ui: &mut UiCtx<'_>, rect: &UiRect, host: &dyn ExtentedUiHost) {
    rect.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.30), Corners::ALL, 6.0);
    let inner = rect.margin_xy(Vec2::new(7.0, 4.0));
    let line_h = inner.h / 3.0;
    let (lang_name, lang_sample) = host.active_language_preview();
    let lang_line = format!("{lang_name}: {lang_sample}");
    let lines = [
        "EN: AaBbCcDdEeFfGg 0123456789",
        "!@#$%^&*()_+-=[]{}|;':\",./<>?",
        lang_line.as_str(),
    ];
    let props = LabelProperties {
        max_width: inner.w,
        ellipsis_at_end: true,
        ..LabelProperties::default()
    };

    ui.clip_enable(rect);
    ui.text.set_text_color(ColorRgba::new(0.92, 0.94, 0.98, 1.0));
    for (i, line) in lines.iter().enumerate() {
        let row = UiRect::new(inner.x, inner.y + i as f32 * line_h, inner.w, line_h);
        ui.do_label(&row, line, 11.0, TEXTALIGN_ML, &props);
    }
    ui.text.set_text_color(DEFAULT_TEXT_COLOR);
    ui.clip_disable();
}

fn render_tee_hammer_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let rows = 2 + super::freeze_hook::tee_hammer_extra_rows(cfg);
    let (mut box_area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Tee & Hammer"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let hammer_labels = [
        host.localize("Normal"),
        host.localize("Rotate with cursor"),
        host.localize("Rotate with cursor like gun"),
    ];
    let hammer_refs: Vec<&str> = hammer_labels.iter().map(String::as_str).collect();
    let hammer_row = next_row(&mut box_area);
    let cur = cfg.hammer_mode.clamp(0, 2);
    let next = ext_dropdown(
        ui,
        host,
        &mut state.hammer_drop_down,
        &hammer_row,
        &host.localize("Hammer mode"),
        cur,
        &hammer_refs,
        &CMD_HAMMER_MODE,
    );
    if next != cur {
        cfg.hammer_mode = next.clamp(0, 2);
        changed = true;
    }

    let feet_row = next_row(&mut box_area);
    if ext_checkbox(
        ui,
        host,
        state.white_feet_id,
        &host.localize("White feet"),
        &mut cfg.white_feet,
        &feet_row,
        ROW_HEIGHT,
        &CMD_WHITE_FEET,
    ) {
        changed = true;
    }

    changed |= super::freeze_hook::render_tee_frozen_controls(
        ui,
        &mut box_area,
        &mut state.freeze_hook,
        cfg,
        host,
    );

    changed
}

fn render_hud_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let last_enabled = cfg.hud_last_notify != 0;
    let rows = if last_enabled { 12 } else { 2 };
    let (mut box_area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("HUD"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let anim_labels = [
        host.localize("Off"),
        host.localize("Reduced"),
        host.localize("Full"),
    ];
    let anim_refs: Vec<&str> = anim_labels.iter().map(String::as_str).collect();
    let row = next_row(&mut box_area);
    let cur = cfg.hud_weapon_anim.clamp(0, 2);
    let next = ext_dropdown(
        ui,
        host,
        &mut state.hud_weapon_anim_drop_down,
        &row,
        &host.localize("Weapon bar switch animation"),
        cur,
        &anim_refs,
        &CMD_HUD_WEAPON_ANIM,
    );
    if next != cur {
        cfg.hud_weapon_anim = next.clamp(0, 2);
        changed = true;
    }

    let last_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.hud_last_notify_id,
        &host.localize("Notify when last alive"),
        &mut cfg.hud_last_notify,
        &last_row,
        ROW_HEIGHT,
        &CMD_HUD_LAST_NOTIFY,
    );
    if cfg.hud_last_notify == 0 {
        return changed;
    }

    let others_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.hud_last_notify_others_id,
        &host.localize("If another player is unfrozen"),
        &mut cfg.hud_last_notify_others,
        &others_row,
        ROW_HEIGHT,
        &CMD_HUD_LAST_NOTIFY_OTHERS,
    );

    let team_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.hud_last_notify_team_only_id,
        &host.localize("Only in team"),
        &mut cfg.hud_last_notify_team_only,
        &team_row,
        ROW_HEIGHT,
        &CMD_HUD_LAST_NOTIFY_TEAM_ONLY,
    );

    let ignore_dummy_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.hud_last_notify_ignore_dummy_id,
        &host.localize("Ignore dummy"),
        &mut cfg.hud_last_notify_ignore_dummy,
        &ignore_dummy_row,
        ROW_HEIGHT,
        &CMD_HUD_LAST_NOTIFY_IGNORE_DUMMY,
    );

    let text_row = next_row(&mut box_area);
    changed |= ext_edit_box(
        ui,
        host,
        &state.hud_last_notify_text,
        &text_row,
        &host.localize("Text"),
        &mut cfg.hud_last_notify_text,
        Corners::ALL,
        &CMD_HUD_LAST_NOTIFY_TEXT,
    );

    let size_row = next_row(&mut box_area);
    changed |= ext_slider(
        ui,
        host,
        &state.hud_last_notify_size,
        &mut cfg.hud_last_notify_size,
        &size_row,
        &host.localize("Font size"),
        5,
        24,
        0,
        "",
        &CMD_HUD_LAST_NOTIFY_SIZE,
    );

    let text_color_row = next_row(&mut box_area);
    let text_color_lbl = host.localize("Text color");
    changed |= ext_color_picker(
        ui,
        host,
        &state.hud_last_notify_text_color,
        &text_color_row,
        &text_color_lbl,
        &mut cfg.hud_last_notify_text_color,
        DEFAULT_INFO_PANEL_TEXT_RGBA,
        &CMD_HUD_LAST_NOTIFY_TEXT_COLOR,
    );

    let bg_color_row = next_row(&mut box_area);
    let bg_color_lbl = host.localize("Background color");
    changed |= ext_color_picker(
        ui,
        host,
        &state.hud_last_notify_bg_color,
        &bg_color_row,
        &bg_color_lbl,
        &mut cfg.hud_last_notify_bg_color,
        default_last_notify_bg_rgba(),
        &CMD_HUD_LAST_NOTIFY_BG_COLOR,
    );

    let bg_alpha_row = next_row(&mut box_area);
    changed |= ext_slider(
        ui,
        host,
        &state.hud_last_notify_bg_alpha,
        &mut cfg.hud_last_notify_bg_alpha,
        &bg_alpha_row,
        &host.localize("Background opacity"),
        0,
        100,
        0,
        "%",
        &CMD_HUD_LAST_NOTIFY_BG_ALPHA,
    );

    let offset_x_row = next_row(&mut box_area);
    changed |= ext_slider(
        ui,
        host,
        &state.hud_last_notify_offset_x,
        &mut cfg.hud_last_notify_offset_x,
        &offset_x_row,
        &host.localize("Horizontal offset"),
        -250,
        250,
        0,
        "",
        &CMD_HUD_LAST_NOTIFY_OFFSET_X,
    );

    let offset_y_row = next_row(&mut box_area);
    changed |= ext_slider(
        ui,
        host,
        &state.hud_last_notify_offset_y,
        &mut cfg.hud_last_notify_offset_y,
        &offset_y_row,
        &host.localize("Vertical offset"),
        -50,
        250,
        0,
        "",
        &CMD_HUD_LAST_NOTIFY_OFFSET_Y,
    );

    changed
}

fn render_nameplates_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let ping_enabled = cfg.nameplate_ping_circle != 0;
    let ping_numbers = ping_enabled && cfg.nameplate_ping_style == NAMEPLATE_PING_STYLE_NUMBERS;
    let rows = 6 + 2 * usize::from(ping_enabled) + usize::from(ping_numbers);
    let (mut box_area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Nameplates"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let ping_row = next_row(&mut box_area);
    if ext_checkbox(
        ui,
        host,
        state.ping_circle_id,
        &host.localize("Show ping circle next to name"),
        &mut cfg.nameplate_ping_circle,
        &ping_row,
        ROW_HEIGHT,
        &CMD_NAMEPLATE_PING_CIRCLE,
    ) {
        changed = true;
    }

    if ping_enabled {
        let pos_left = host.localize("Left");
        let pos_right = host.localize("Right");
        let pos_row = next_row(&mut box_area);
        let pos_lbl = host.localize("Position");
        changed |= ext_toggle_selector(
            ui,
            host,
            &mut state.ping_position_toggle,
            &pos_row,
            &pos_lbl,
            &mut cfg.nameplate_ping_position,
            [&pos_left, &pos_right],
            ToggleSelectorLayout::Horizontal,
            &CMD_NAMEPLATE_PING_POSITION,
        );

        let style_labels = [
            host.localize("Circle"),
            host.localize("Numbers"),
            host.localize("Signal"),
        ];
        let style_refs: Vec<&str> = style_labels.iter().map(String::as_str).collect();
        let style_row = next_row(&mut box_area);
        let cur_style = cfg.nameplate_ping_style.clamp(0, 2);
        let next_style = ext_dropdown(
            ui,
            host,
            &mut state.ping_style_drop_down,
            &style_row,
            &host.localize("Style"),
            cur_style,
            &style_refs,
            &CMD_NAMEPLATE_PING_STYLE,
        );
        if next_style != cur_style {
            cfg.nameplate_ping_style = next_style.clamp(0, 2);
            changed = true;
        }

        if cfg.nameplate_ping_style == NAMEPLATE_PING_STYLE_NUMBERS {
            let hide_ms_row = next_row(&mut box_area);
            changed |= ext_checkbox(
                ui,
                host,
                state.ping_hide_ms_id,
                &host.localize("Hide \"ms\" suffix"),
                &mut cfg.nameplate_ping_hide_ms,
                &hide_ms_row,
                ROW_HEIGHT,
                &CMD_NAMEPLATE_PING_HIDE_MS,
            );
        }
    }

    let country_row = next_row(&mut box_area);
    if ext_checkbox(
        ui,
        host,
        state.country_flag_id,
        &host.localize("Show country flag next to name"),
        &mut cfg.nameplate_country,
        &country_row,
        ROW_HEIGHT,
        &CMD_NAMEPLATE_COUNTRY,
    ) {
        changed = true;
    }

    let menu_icon_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.nameplate_menu_icon_id,
        &host.localize("Show \"in menu\" status icon"),
        &mut cfg.nameplate_menu_icon,
        &menu_icon_row,
        ROW_HEIGHT,
        &CMD_NAMEPLATE_MENU_ICON,
    );

    let hide_menu_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.hide_menu_status_id,
        &host.localize("Hide my \"in menu\" status"),
        &mut cfg.hide_menu_status,
        &hide_menu_row,
        ROW_HEIGHT,
        &CMD_HIDE_MENU_STATUS,
    );

    let finish_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.nameplate_finish_flag_id,
        &host.localize("Show map finish status"),
        &mut cfg.nameplate_finish_flag,
        &finish_row,
        ROW_HEIGHT,
        &CMD_NAMEPLATE_FINISH_FLAG,
    );

    let spec_dim_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.nameplate_spec_dim_id,
        &host.localize("Dim overlapping names in spec"),
        &mut cfg.nameplate_spec_dim,
        &spec_dim_row,
        ROW_HEIGHT,
        &CMD_NAMEPLATE_SPEC_DIM,
    );

    changed
}

fn render_menu_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let sounds_enabled = cfg.menu_ui_sounds != 0;
    let rows = if sounds_enabled { 13 } else { 5 };
    let (mut box_area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Menu"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }
    let mut changed = false;
    let row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.menu_tee_cursor_id,
        &host.localize("Use main tee skin as cursor"),
        &mut cfg.menu_tee_cursor,
        &row,
        ROW_HEIGHT,
        &CMD_MENU_TEE_CURSOR,
    );

    let hover_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.menu_anim_hover_id,
        &host.localize("Hover animation"),
        &mut cfg.menu_anim_hover,
        &hover_row,
        ROW_HEIGHT,
        &CMD_MENU_ANIM_HOVER,
    );

    let settings_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.menu_anim_settings_id,
        &host.localize("Settings animation"),
        &mut cfg.menu_anim_settings,
        &settings_row,
        ROW_HEIGHT,
        &CMD_MENU_ANIM_SETTINGS,
    );

    let other_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.menu_anim_other_id,
        &host.localize("Other animations"),
        &mut cfg.menu_anim_other,
        &other_row,
        ROW_HEIGHT,
        &CMD_MENU_ANIM_OTHER,
    );

    let sounds_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.menu_ui_sounds_id,
        &host.localize("UI sounds"),
        &mut cfg.menu_ui_sounds,
        &sounds_row,
        ROW_HEIGHT,
        &CMD_MENU_UI_SOUNDS,
    );

    if sounds_enabled {
        let no_sound_label = host.localize(UI_SOUND_CHOICE_NAMES[0]);
        let options: [&str; 10] = [
            no_sound_label.as_str(),
            UI_SOUND_CHOICE_NAMES[1],
            UI_SOUND_CHOICE_NAMES[2],
            UI_SOUND_CHOICE_NAMES[3],
            UI_SOUND_CHOICE_NAMES[4],
            UI_SOUND_CHOICE_NAMES[5],
            UI_SOUND_CHOICE_NAMES[6],
            UI_SOUND_CHOICE_NAMES[7],
            UI_SOUND_CHOICE_NAMES[8],
            UI_SOUND_CHOICE_NAMES[9],
        ];
        const UI_SOUND_ROWS: [(&str, &ExtCommandSpec); 8] = [
            ("Hover", &CMD_MENU_UI_SOUND_HOVER),
            ("Button", &CMD_MENU_UI_SOUND_BUTTON),
            ("Checkbox", &CMD_MENU_UI_SOUND_CHECKBOX),
            ("Slider", &CMD_MENU_UI_SOUND_SLIDER),
            ("Menu open", &CMD_MENU_UI_SOUND_OPEN),
            ("Menu close", &CMD_MENU_UI_SOUND_CLOSE),
            ("Text input", &CMD_MENU_UI_SOUND_FOCUS),
            ("Tab", &CMD_MENU_UI_SOUND_TAB),
        ];
        for (idx, (label_key, cmd)) in UI_SOUND_ROWS.iter().enumerate() {
            let row_rect = next_row(&mut box_area);
            let field = menu_ui_sound_slot_mut(cfg, idx);
            let current = (*field).clamp(0, (UI_SOUND_CHOICE_NAMES.len() - 1) as i32);
            let next = ext_dropdown(
                ui,
                host,
                &mut state.menu_ui_sound_dropdowns[idx],
                &row_rect,
                &host.localize(label_key),
                current,
                &options,
                *cmd,
            );
            if next != current {
                *field = next;
                ui.ui.preview_sound_clip(next);
                changed = true;
            }
        }
    }

    changed
}

fn menu_ui_sound_slot_mut(cfg: &mut ExtentedConfig, idx: usize) -> &mut i32 {
    match idx {
        0 => &mut cfg.menu_ui_sound_hover,
        1 => &mut cfg.menu_ui_sound_button,
        2 => &mut cfg.menu_ui_sound_checkbox,
        3 => &mut cfg.menu_ui_sound_slider,
        4 => &mut cfg.menu_ui_sound_open,
        5 => &mut cfg.menu_ui_sound_close,
        6 => &mut cfg.menu_ui_sound_focus,
        _ => &mut cfg.menu_ui_sound_tab,
    }
}

fn render_emote_wheel_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let hover_enabled = cfg.emote_wheel_hover_scale != 0;
    let (mut box_area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Emote wheel"),
        if hover_enabled { 4 } else { 3 },
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let speed_row = next_row(&mut box_area);
    let suffix = if cfg.emote_wheel_anim_ms > 0 {
        " ms"
    } else {
        " ms (off)"
    };
    if ext_slider(
        ui,
        host,
        &state.emote_wheel_anim,
        &mut cfg.emote_wheel_anim_ms,
        &speed_row,
        &host.localize("Animation speed"),
        0,
        1000,
        0,
        suffix,
        &CMD_EMOTE_WHEEL_ANIM_MS,
    ) {
        changed = true;
    }

    let anim_std = host.localize("Standard");
    let anim_seq = host.localize("One by one");
    let anim_row = next_row(&mut box_area);
    let anim_lbl = host.localize("Animation");
    changed |= ext_toggle_selector(
        ui,
        host,
        &mut state.emote_wheel_anim_mode_toggle,
        &anim_row,
        &anim_lbl,
        &mut cfg.emote_wheel_anim_mode,
        [&anim_std, &anim_seq],
        ToggleSelectorLayout::Horizontal,
        &CMD_EMOTE_WHEEL_ANIM_MODE,
    );

    let hover_row = next_row(&mut box_area);
    if ext_checkbox(
        ui,
        host,
        state.emote_wheel_hover_scale_id,
        &host.localize("Enlarge on hover"),
        &mut cfg.emote_wheel_hover_scale,
        &hover_row,
        ROW_HEIGHT,
        &CMD_EMOTE_WHEEL_HOVER_SCALE,
    ) {
        changed = true;
    }

    if hover_enabled {
        let hover_speed_row = next_row(&mut box_area);
        let hover_suffix = if cfg.emote_wheel_hover_anim_ms > 0 {
            " ms"
        } else {
            " ms (off)"
        };
        if ext_slider(
            ui,
            host,
            &state.emote_wheel_hover_anim,
            &mut cfg.emote_wheel_hover_anim_ms,
            &hover_speed_row,
            &host.localize("Hover animation speed"),
            0,
            1000,
            0,
            hover_suffix,
            &CMD_EMOTE_WHEEL_HOVER_ANIM_MS,
        ) {
            changed = true;
        }
    }

    changed
}

fn render_mention_bubbles_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.mention_bubbles != 0;
    let rows = if enabled { 6 } else { 1 };
    let (mut box_area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Mention bubbles"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let enable_row = next_row(&mut box_area);
    let mut changed = ext_checkbox(
        ui,
        host,
        state.mention_bubbles_id,
        &host.localize("Show mention bubbles"),
        &mut cfg.mention_bubbles,
        &enable_row,
        ROW_HEIGHT,
        &CMD_MENTION_BUBBLES,
    );
    if cfg.mention_bubbles == 0 {
        return changed;
    }

    let hide_floating_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.mention_bubbles_hide_in_floating_id,
        &host.localize("Disable when visible in floating chat"),
        &mut cfg.mention_bubbles_hide_in_floating_chat,
        &hide_floating_row,
        ROW_HEIGHT,
        &CMD_MENTION_BUBBLES_HIDE_IN_FLOATING_CHAT,
    );

    let size_row = next_row(&mut box_area);
    changed |= ext_slider(
        ui,
        host,
        &state.mention_bubbles_size,
        &mut cfg.mention_bubbles_size,
        &size_row,
        &host.localize("Bubble font size"),
        6,
        30,
        0,
        "",
        &CMD_MENTION_BUBBLES_SIZE,
    );

    let x_row = next_row(&mut box_area);
    changed |= ext_slider(
        ui,
        host,
        &state.mention_bubbles_x,
        &mut cfg.mention_bubbles_x,
        &x_row,
        &host.localize("Bubble horizontal position"),
        0,
        100,
        0,
        "%",
        &CMD_MENTION_BUBBLES_X,
    );

    let y_row = next_row(&mut box_area);
    changed |= ext_slider(
        ui,
        host,
        &state.mention_bubbles_y,
        &mut cfg.mention_bubbles_y,
        &y_row,
        &host.localize("Bubble vertical position"),
        0,
        100,
        0,
        "%",
        &CMD_MENTION_BUBBLES_Y,
    );

    let dur_row = next_row(&mut box_area);
    changed |= ext_slider(
        ui,
        host,
        &state.mention_bubbles_duration,
        &mut cfg.mention_bubbles_duration,
        &dur_row,
        &host.localize("Bubble disappear time"),
        1,
        15,
        0,
        "s",
        &CMD_MENTION_BUBBLES_DURATION,
    );

    changed
}
