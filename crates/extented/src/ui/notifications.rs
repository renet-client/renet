//! Notification Center settings UI under `Extented -> QoL`.

use renet_ui::{ButtonContainer, ScrollRegion, UiCtx, UiId, UiRect};

use super::ExtentedUiHost;
use super::widgets::{
    ExtColorPickerState, ExtDropDownState, ExtSliderState, ExtToggleSelectorState, ROW_HEIGHT,
    SectionBoxHelp, SectionBoxOptions, ToggleSelectorLayout, begin_section_box, ext_checkbox,
    ext_color_picker, ext_dropdown, ext_slider, ext_toggle_selector, next_row,
};
use crate::commands::{
    CMD_NOTIFY_ACCENT, CMD_NOTIFY_ACCENT_SIDE, CMD_NOTIFY_ANIM, CMD_NOTIFY_BG_ALPHA,
    CMD_NOTIFY_BG_COLOR, CMD_NOTIFY_CENTER, CMD_NOTIFY_DURATION_MS, CMD_NOTIFY_FINISH,
    CMD_NOTIFY_FONT_SIZE, CMD_NOTIFY_FRIEND_DEATH, CMD_NOTIFY_FRIEND_JOIN,
    CMD_NOTIFY_FRIEND_LEAVE, CMD_NOTIFY_GAP,
    CMD_NOTIFY_ICONS, CMD_NOTIFY_KILL, CMD_NOTIFY_LAST_ALIVE,
    CMD_NOTIFY_LAST_ALIVE_IGNORE_DUMMY, CMD_NOTIFY_LAST_ALIVE_OTHERS,
    CMD_NOTIFY_LAST_ALIVE_TEAM_ONLY, CMD_NOTIFY_MAX_VISIBLE, CMD_NOTIFY_OFFSET_Y,
    CMD_NOTIFY_PAUSE_DELAY_MS, CMD_NOTIFY_PAUSE_MOVE, CMD_NOTIFY_PAUSE_PUSHED,
    CMD_NOTIFY_PROGRESS, CMD_NOTIFY_PROGRESS_POS, CMD_NOTIFY_ROUNDING, CMD_NOTIFY_TEXT_ALPHA,
    CMD_NOTIFY_TEXT_COLOR, CMD_NOTIFY_WIDTH,
};
use crate::config::ExtentedConfig;
use crate::features::{DEFAULT_INFO_PANEL_BG_RGBA, DEFAULT_INFO_PANEL_TEXT_RGBA};

/// Persistent widget states for the `Notification center` settings sections.
pub(super) struct NotificationCenterUiState {
    pub help_button: ButtonContainer,
    pub enable_id: UiId,
    pub finish_id: UiId,
    pub kill_id: UiId,
    pub friend_join_id: UiId,
    pub friend_leave_id: UiId,
    pub friend_death_id: UiId,
    pub pause_move_id: UiId,
    pub pause_pushed_id: UiId,
    pub pause_delay_ms: ExtSliderState,
    pub last_alive_id: UiId,
    pub last_alive_others_id: UiId,
    pub last_alive_team_only_id: UiId,
    pub last_alive_ignore_dummy_id: UiId,
    pub icons_id: UiId,
    pub anim_drop_down: ExtDropDownState,
    pub accent_id: UiId,
    pub accent_side_toggle: ExtToggleSelectorState,
    pub progress_id: UiId,
    pub progress_pos_toggle: ExtToggleSelectorState,
    pub duration_ms: ExtSliderState,
    pub max_visible: ExtSliderState,
    pub width: ExtSliderState,
    pub font_size: ExtSliderState,
    pub rounding: ExtSliderState,
    pub offset_y: ExtSliderState,
    pub gap: ExtSliderState,
    pub bg_color: ExtColorPickerState,
    pub bg_alpha: ExtSliderState,
    pub text_color: ExtColorPickerState,
    pub text_alpha: ExtSliderState,
}

impl Default for NotificationCenterUiState {
    fn default() -> Self {
        Self {
            help_button: ButtonContainer::new(),
            enable_id: UiId::new_unique(),
            finish_id: UiId::new_unique(),
            kill_id: UiId::new_unique(),
            friend_join_id: UiId::new_unique(),
            friend_leave_id: UiId::new_unique(),
            friend_death_id: UiId::new_unique(),
            pause_move_id: UiId::new_unique(),
            pause_pushed_id: UiId::new_unique(),
            pause_delay_ms: ExtSliderState::default(),
            last_alive_id: UiId::new_unique(),
            last_alive_others_id: UiId::new_unique(),
            last_alive_team_only_id: UiId::new_unique(),
            last_alive_ignore_dummy_id: UiId::new_unique(),
            icons_id: UiId::new_unique(),
            anim_drop_down: ExtDropDownState::default(),
            accent_id: UiId::new_unique(),
            accent_side_toggle: ExtToggleSelectorState::default(),
            progress_id: UiId::new_unique(),
            progress_pos_toggle: ExtToggleSelectorState::default(),
            duration_ms: ExtSliderState::default(),
            max_visible: ExtSliderState::default(),
            width: ExtSliderState::default(),
            font_size: ExtSliderState::default(),
            rounding: ExtSliderState::default(),
            offset_y: ExtSliderState::default(),
            gap: ExtSliderState::default(),
            bg_color: ExtColorPickerState::default(),
            bg_alpha: ExtSliderState::default(),
            text_color: ExtColorPickerState::default(),
            text_alpha: ExtSliderState::default(),
        }
    }
}

pub(super) fn render_notification_center_column(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut NotificationCenterUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let mut changed = render_events_box(ui, scroll, col, state, cfg, host);
    if cfg.notify_center != 0 {
        changed |= render_appearance_box(ui, scroll, col, state, cfg, host);
    }
    changed
}

fn render_events_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut NotificationCenterUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.notify_center != 0;
    let rows = if !enabled {
        1
    } else {
        9 + usize::from(cfg.notify_pause_move != 0) + 3 * usize::from(cfg.notify_last_alive != 0)
    };
    let help = host.localize("Shows animated top-right notifications while connected to a server. Finish and death notifications replace the corresponding default Info Messages in Appearance settings while enabled.");
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Notification center"),
        rows,
        SectionBoxOptions {
            help: Some(SectionBoxHelp {
                button: &state.help_button,
                text: &help,
            }),
            ..SectionBoxOptions::default()
        },
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let enable_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.enable_id,
        &host.localize("Enable"),
        &mut cfg.notify_center,
        &enable_row,
        ROW_HEIGHT,
        &CMD_NOTIFY_CENTER,
    );
    if cfg.notify_center == 0 {
        return changed;
    }

    let event_checks = [
        (
            state.finish_id,
            "Finish messages",
            &mut cfg.notify_finish,
            &CMD_NOTIFY_FINISH,
        ),
        (
            state.kill_id,
            "Death & kill messages",
            &mut cfg.notify_kill,
            &CMD_NOTIFY_KILL,
        ),
        (
            state.friend_join_id,
            "Friend joined server",
            &mut cfg.notify_friend_join,
            &CMD_NOTIFY_FRIEND_JOIN,
        ),
        (
            state.friend_leave_id,
            "Friend left server",
            &mut cfg.notify_friend_leave,
            &CMD_NOTIFY_FRIEND_LEAVE,
        ),
        (
            state.friend_death_id,
            "Friend died",
            &mut cfg.notify_friend_death,
            &CMD_NOTIFY_FRIEND_DEATH,
        ),
        (
            state.pause_move_id,
            "Tee movement while paused",
            &mut cfg.notify_pause_move,
            &CMD_NOTIFY_PAUSE_MOVE,
        ),
    ];
    for (id, label, value, cmd) in event_checks {
        let row = next_row(&mut area);
        changed |= ext_checkbox(
            ui,
            host,
            id,
            &host.localize(label),
            value,
            &row,
            ROW_HEIGHT,
            cmd,
        );
    }

    if cfg.notify_pause_move != 0 {
        let row = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &state.pause_delay_ms,
            &mut cfg.notify_pause_delay_ms,
            &row,
            &host.localize("Pause move threshold"),
            0,
            2000,
            0,
            " ms",
            &CMD_NOTIFY_PAUSE_DELAY_MS,
        );
    }

    let pause_pushed_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.pause_pushed_id,
        &host.localize("Tee moved while paused/spec"),
        &mut cfg.notify_pause_pushed,
        &pause_pushed_row,
        ROW_HEIGHT,
        &CMD_NOTIFY_PAUSE_PUSHED,
    );

    let last_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.last_alive_id,
        &host.localize("Last alive in team"),
        &mut cfg.notify_last_alive,
        &last_row,
        ROW_HEIGHT,
        &CMD_NOTIFY_LAST_ALIVE,
    );

    if cfg.notify_last_alive != 0 {
        let others_row = next_row(&mut area);
        changed |= ext_checkbox(
            ui,
            host,
            state.last_alive_others_id,
            &host.localize("If another player is unfrozen"),
            &mut cfg.notify_last_alive_others,
            &others_row,
            ROW_HEIGHT,
            &CMD_NOTIFY_LAST_ALIVE_OTHERS,
        );

        let team_row = next_row(&mut area);
        changed |= ext_checkbox(
            ui,
            host,
            state.last_alive_team_only_id,
            &host.localize("Only in team"),
            &mut cfg.notify_last_alive_team_only,
            &team_row,
            ROW_HEIGHT,
            &CMD_NOTIFY_LAST_ALIVE_TEAM_ONLY,
        );

        let ignore_dummy_row = next_row(&mut area);
        changed |= ext_checkbox(
            ui,
            host,
            state.last_alive_ignore_dummy_id,
            &host.localize("Ignore dummy"),
            &mut cfg.notify_last_alive_ignore_dummy,
            &ignore_dummy_row,
            ROW_HEIGHT,
            &CMD_NOTIFY_LAST_ALIVE_IGNORE_DUMMY,
        );
    }

    changed
}

fn render_appearance_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut NotificationCenterUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let rows = 15 + usize::from(cfg.notify_accent != 0) + usize::from(cfg.notify_progress != 0);
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Notification center: Appearance"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;

    let icons_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.icons_id,
        &host.localize("Show icons"),
        &mut cfg.notify_icons,
        &icons_row,
        ROW_HEIGHT,
        &CMD_NOTIFY_ICONS,
    );

    let anim_options = [
        host.localize("Slide & fade"),
        host.localize("Fade"),
        host.localize("Pop & slide"),
        host.localize("Off"),
    ];
    let anim_refs: Vec<&str> = anim_options.iter().map(String::as_str).collect();
    let anim_row = next_row(&mut area);
    let cur_anim = cfg.notify_anim.clamp(0, 3);
    let next_anim = ext_dropdown(
        ui,
        host,
        &mut state.anim_drop_down,
        &anim_row,
        &host.localize("Animation"),
        cur_anim,
        &anim_refs,
        &CMD_NOTIFY_ANIM,
    );
    if next_anim != cur_anim {
        cfg.notify_anim = next_anim.clamp(0, 3);
        changed = true;
    }

    let accent_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.accent_id,
        &host.localize("Accent bar"),
        &mut cfg.notify_accent,
        &accent_row,
        ROW_HEIGHT,
        &CMD_NOTIFY_ACCENT,
    );
    if cfg.notify_accent != 0 {
        let side_row = next_row(&mut area).v_split_left(14.0).1;
        let left_lbl = host.localize("Left");
        let right_lbl = host.localize("Right");
        let pos_lbl = host.localize("Accent bar position");
        changed |= ext_toggle_selector(
            ui,
            host,
            &mut state.accent_side_toggle,
            &side_row,
            &pos_lbl,
            &mut cfg.notify_accent_side,
            [&left_lbl, &right_lbl],
            ToggleSelectorLayout::Horizontal,
            &CMD_NOTIFY_ACCENT_SIDE,
        );
    }

    let progress_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.progress_id,
        &host.localize("Progress bar"),
        &mut cfg.notify_progress,
        &progress_row,
        ROW_HEIGHT,
        &CMD_NOTIFY_PROGRESS,
    );
    if cfg.notify_progress != 0 {
        let pos_row = next_row(&mut area).v_split_left(14.0).1;
        let top_lbl = host.localize("Top");
        let bottom_lbl = host.localize("Bottom");
        let pos_lbl = host.localize("Progress bar position");
        changed |= ext_toggle_selector(
            ui,
            host,
            &mut state.progress_pos_toggle,
            &pos_row,
            &pos_lbl,
            &mut cfg.notify_progress_pos,
            [&top_lbl, &bottom_lbl],
            ToggleSelectorLayout::Horizontal,
            &CMD_NOTIFY_PROGRESS_POS,
        );
    }

    let dur_row = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.duration_ms,
        &mut cfg.notify_duration_ms,
        &dur_row,
        &host.localize("Duration"),
        1500,
        10000,
        0,
        " ms",
        &CMD_NOTIFY_DURATION_MS,
    );

    let max_row = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.max_visible,
        &mut cfg.notify_max_visible,
        &max_row,
        &host.localize("Max visible"),
        1,
        8,
        0,
        "",
        &CMD_NOTIFY_MAX_VISIBLE,
    );

    let width_row = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.width,
        &mut cfg.notify_width,
        &width_row,
        &host.localize("Width"),
        80,
        180,
        0,
        "",
        &CMD_NOTIFY_WIDTH,
    );

    let font_row = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.font_size,
        &mut cfg.notify_font_size,
        &font_row,
        &host.localize("Font size"),
        45,
        100,
        0,
        "",
        &CMD_NOTIFY_FONT_SIZE,
    );

    let round_row = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.rounding,
        &mut cfg.notify_rounding,
        &round_row,
        &host.localize("Corner rounding"),
        0,
        12,
        0,
        "",
        &CMD_NOTIFY_ROUNDING,
    );

    let offset_row = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.offset_y,
        &mut cfg.notify_offset_y,
        &offset_row,
        &host.localize("Vertical offset"),
        -20,
        120,
        0,
        "",
        &CMD_NOTIFY_OFFSET_Y,
    );

    let gap_row = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.gap,
        &mut cfg.notify_gap,
        &gap_row,
        &host.localize("Gap"),
        0,
        10,
        0,
        "",
        &CMD_NOTIFY_GAP,
    );

    let bg_color_row = next_row(&mut area);
    let bg_lbl = host.localize("Background color");
    changed |= ext_color_picker(
        ui,
        host,
        &state.bg_color,
        &bg_color_row,
        &bg_lbl,
        &mut cfg.notify_bg_color,
        DEFAULT_INFO_PANEL_BG_RGBA,
        &CMD_NOTIFY_BG_COLOR,
    );

    let bg_alpha_row = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.bg_alpha,
        &mut cfg.notify_bg_alpha,
        &bg_alpha_row,
        &host.localize("Background opacity"),
        0,
        100,
        0,
        "%",
        &CMD_NOTIFY_BG_ALPHA,
    );

    let text_color_row = next_row(&mut area);
    let text_lbl = host.localize("Text color");
    changed |= ext_color_picker(
        ui,
        host,
        &state.text_color,
        &text_color_row,
        &text_lbl,
        &mut cfg.notify_text_color,
        DEFAULT_INFO_PANEL_TEXT_RGBA,
        &CMD_NOTIFY_TEXT_COLOR,
    );

    let text_alpha_row = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &state.text_alpha,
        &mut cfg.notify_text_alpha,
        &text_alpha_row,
        &host.localize("Text opacity"),
        0,
        100,
        0,
        "%",
        &CMD_NOTIFY_TEXT_ALPHA,
    );

    changed
}
