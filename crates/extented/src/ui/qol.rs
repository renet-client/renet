//! `QoL` subtab inside `Extented` settings.

use renet_graphics::Corners;
use renet_ui::{ButtonContainer, ScrollRegion, UiCtx, UiId, UiRect};

use super::widgets::{
    COLUMN_GAP, ExtDropDownState, ExtEditBoxState, ExtSliderState, ExtToggleSelectorState,
    ROW_HEIGHT, SectionBoxHelp, SectionBoxOptions, ToggleSelectorLayout, begin_section_box,
    ext_checkbox, ext_dropdown, ext_edit_box, ext_slider, ext_toggle_selector, next_row,
};
use super::{ExtentedUiHost, ExtentedUiState};
use crate::commands::{
    CMD_AUTO_SELECT_HAMMER, CMD_BLOCK_CHAT_ALLOW_FROZEN, CMD_BLOCK_CHAT_ALLOW_SOLID_BELOW,
    CMD_BLOCK_CHAT_ALLOW_WALL_HOOK, CMD_BLOCK_CHAT_DISALLOW_ON_PLAYERS, CMD_BLOCK_CHAT_IN_AIR,
    CMD_BLOCK_CHAT_NOTIFY, CMD_BLOCK_PAUSE_ALLOW_FROZEN, CMD_BLOCK_PAUSE_ALLOW_SOLID_BELOW,
    CMD_BLOCK_PAUSE_ALLOW_WALL_HOOK, CMD_BLOCK_PAUSE_DISALLOW_ON_PLAYERS, CMD_BLOCK_PAUSE_IN_AIR,
    CMD_BLOCK_PAUSE_NOTIFY,
    CMD_CHAT_ACCENT_STRIPE, CMD_CHAT_ACTIONS, CMD_CHAT_ANIM_CURSOR,
    CMD_CHAT_ANIM_MESSAGES, CMD_CHAT_ANIM_OPEN, CMD_CHAT_ANIM_TYPING,
    CMD_CHAT_BUBBLE_CUSTOM_OPACITY, CMD_CHAT_BUBBLE_GAP, CMD_CHAT_BUBBLE_OPACITY,
    CMD_CHAT_BUBBLE_ROUNDING, CMD_CHAT_COMMAND_HINTS, CMD_CHAT_DRAFT_RESET_NOTIFY,
    CMD_CHAT_DRAFT_RESET_SECS, CMD_CHAT_DRAFT_SAVED_NOTIFY, CMD_CHAT_DRAFT_SHARE_MODES,
    CMD_CHAT_FIX_LAYOUT, CMD_CHAT_HIDE_IDS, CMD_CHAT_LOG_MUTED, CMD_CHAT_MULTI_SELECT,
    CMD_CHAT_PLAYER_PICKER,
    CMD_CHAT_SAVE_DRAFT, CMD_CHAT_SCROLL, CMD_CHAT_SCROLLBAR_SIDE, CMD_CHAT_SHOW_LAYOUT,
    CMD_CHAT_STRIP_ECHO_DASH, CMD_CHAT_STRIP_SERVER_PREFIX, CMD_CHAT_TEXT_SELECT,
    CMD_CHAT_TRANSLATE_CMD, CMD_CHAT_TRANSLATE_INSTANT, CMD_CHAT_TRANSLATE_LIBRE_KEY,
    CMD_CHAT_TRANSLATE_LIBRE_URL, CMD_CHAT_TRANSLATE_PROVIDER, CMD_CHAT_TRANSLATE_TARGET,
    CMD_CLOSE_CHAT_ON_MOVE, CMD_CLOSE_CHAT_ON_MOVE_ONLY_FROZEN, CMD_CLOSE_MENU_ON_MOVE,
    CMD_CLOSE_MENU_ON_MOVE_ONLY_FROZEN, CMD_FREEZE_KILL, CMD_FREEZE_KILL_ON_GROUND,
    CMD_HIDE_CHAT_STATUS, CMD_HIDE_CHAT_STATUS_COMMANDS_ONLY, CMD_HIDE_JOIN_MOTD,
    CMD_SCOREBOARD_ALWAYS_CURSOR, CMD_SCOREBOARD_SHOW_MUTED, CMD_UNPAUSE_ON_MOVE,
    CMD_UNPAUSE_ON_MOVE_ONLY_FROZEN,
};
use crate::config::ExtentedConfig;
use crate::features::{
    DEFAULT_LIBRE_TRANSLATE_URL, DEFAULT_TRANSLATE_CMD, DEFAULT_TRANSLATE_TARGET,
    TRANSLATE_PROVIDER_LIBRE,
};

/// Persistent widget IDs for `Accidental press protection` section.
pub(super) struct AccidentalPressUiState {
    pub pause_air_id: UiId,
    pub pause_wall_hook_id: UiId,
    pub pause_solid_below_id: UiId,
    pub pause_frozen_id: UiId,
    pub pause_players_id: UiId,
    pub pause_notify_id: UiId,
    pub chat_air_id: UiId,
    pub chat_wall_hook_id: UiId,
    pub chat_solid_below_id: UiId,
    pub chat_frozen_id: UiId,
    pub chat_players_id: UiId,
    pub chat_notify_id: UiId,
}

impl Default for AccidentalPressUiState {
    fn default() -> Self {
        Self {
            pause_air_id: UiId::new_unique(),
            pause_wall_hook_id: UiId::new_unique(),
            pause_solid_below_id: UiId::new_unique(),
            pause_frozen_id: UiId::new_unique(),
            pause_players_id: UiId::new_unique(),
            pause_notify_id: UiId::new_unique(),
            chat_air_id: UiId::new_unique(),
            chat_wall_hook_id: UiId::new_unique(),
            chat_solid_below_id: UiId::new_unique(),
            chat_frozen_id: UiId::new_unique(),
            chat_players_id: UiId::new_unique(),
            chat_notify_id: UiId::new_unique(),
        }
    }
}

/// Persistent widget IDs for the `Enhanced chat` section.
pub(super) struct EnhancedChatUiState {
    pub help_button: ButtonContainer,
    pub strip_prefix_id: UiId,
    pub strip_echo_dash_id: UiId,
    pub hide_ids_id: UiId,
    pub accent_stripe_id: UiId,
    pub bubble_gap: ExtSliderState,
    pub bubble_rounding: ExtSliderState,
    pub bubble_custom_opacity_id: UiId,
    pub bubble_opacity: ExtSliderState,
    pub actions_id: UiId,
    pub text_select_id: UiId,
    pub multi_select_id: UiId,
    pub player_picker_id: UiId,
    pub command_hints_id: UiId,
    pub fix_layout_id: UiId,
    pub show_layout_id: UiId,
    pub save_draft_id: UiId,
    pub draft_share_modes_id: UiId,
    pub draft_reset_secs: ExtSliderState,
    pub draft_saved_notify_id: UiId,
    pub draft_reset_notify_id: UiId,
    pub scroll_id: UiId,
    pub scrollbar_side_toggle: ExtToggleSelectorState,
    pub anim_open_id: UiId,
    pub anim_messages_id: UiId,
    pub anim_typing_id: UiId,
    pub anim_cursor_id: UiId,
}

impl Default for EnhancedChatUiState {
    fn default() -> Self {
        Self {
            help_button: ButtonContainer::new(),
            strip_prefix_id: UiId::new_unique(),
            strip_echo_dash_id: UiId::new_unique(),
            hide_ids_id: UiId::new_unique(),
            accent_stripe_id: UiId::new_unique(),
            bubble_gap: ExtSliderState::default(),
            bubble_rounding: ExtSliderState::default(),
            bubble_custom_opacity_id: UiId::new_unique(),
            bubble_opacity: ExtSliderState::default(),
            actions_id: UiId::new_unique(),
            text_select_id: UiId::new_unique(),
            multi_select_id: UiId::new_unique(),
            player_picker_id: UiId::new_unique(),
            command_hints_id: UiId::new_unique(),
            fix_layout_id: UiId::new_unique(),
            show_layout_id: UiId::new_unique(),
            save_draft_id: UiId::new_unique(),
            draft_share_modes_id: UiId::new_unique(),
            draft_reset_secs: ExtSliderState::default(),
            draft_saved_notify_id: UiId::new_unique(),
            draft_reset_notify_id: UiId::new_unique(),
            scroll_id: UiId::new_unique(),
            scrollbar_side_toggle: ExtToggleSelectorState::default(),
            anim_open_id: UiId::new_unique(),
            anim_messages_id: UiId::new_unique(),
            anim_typing_id: UiId::new_unique(),
            anim_cursor_id: UiId::new_unique(),
        }
    }
}

/// Persistent widget states for the `Enhanced chat: Translation` section.
pub(super) struct ChatTranslationUiState {
    pub help_button: ButtonContainer,
    pub provider: ExtToggleSelectorState,
    pub target_lang: ExtDropDownState,
    pub cmd_edit: ExtEditBoxState,
    pub instant_send_id: UiId,
    pub libre_url_edit: ExtEditBoxState,
    pub libre_key_edit: ExtEditBoxState,
}

impl Default for ChatTranslationUiState {
    fn default() -> Self {
        let cmd_edit = ExtEditBoxState::default();
        cmd_edit.input.set_empty_text(Some(DEFAULT_TRANSLATE_CMD));
        let libre_url_edit = ExtEditBoxState::default();
        libre_url_edit
            .input
            .set_empty_text(Some(DEFAULT_LIBRE_TRANSLATE_URL));
        let libre_key_edit = ExtEditBoxState::default();
        libre_key_edit.input.set_empty_text(Some("Optional"));
        Self {
            help_button: ButtonContainer::new(),
            provider: ExtToggleSelectorState::default(),
            target_lang: ExtDropDownState::default(),
            cmd_edit,
            instant_send_id: UiId::new_unique(),
            libre_url_edit,
            libre_key_edit,
        }
    }
}

pub(super) fn render_qol_tab(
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

    let mut changed = render_misc_box(ui, scroll, &mut left, state, cfg, host);
    changed |= render_accidental_press_box(
        ui,
        scroll,
        &mut left,
        &mut state.accidental_press,
        cfg,
        host,
    );
    changed |= super::notifications::render_notification_center_column(
        ui,
        scroll,
        &mut left,
        &mut state.notifications,
        cfg,
        host,
    );
    changed |= render_enhanced_chat_box(ui, scroll, &mut left, state, cfg, host);
    changed |= render_chat_translation_box(ui, scroll, &mut left, state, cfg, host);
    changed |= super::info_panel::render_info_panel_column(
        ui,
        scroll,
        &mut right,
        state,
        cfg,
        host,
    );
    changed |= super::desktop_notify::render_voting_box(
        ui,
        scroll,
        &mut right,
        &mut state.qol_extra,
        cfg,
        host,
    );
    changed |= super::desktop_notify::render_desktop_notify_box(
        ui,
        scroll,
        &mut right,
        &mut state.qol_extra,
        cfg,
        host,
    );
    changed |= super::desktop_notify::render_auto_reply_box(
        ui,
        scroll,
        &mut right,
        &mut state.qol_extra,
        cfg,
        host,
    );
    changed |= super::chat_filter::render_chat_filter_box(
        ui,
        scroll,
        &mut right,
        &mut state.chat_filter,
        cfg,
        host,
    );
    changed
}

fn render_misc_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let rows = 10
        + usize::from(cfg.hide_chat_status != 0)
        + usize::from(cfg.unpause_on_move != 0)
        + usize::from(cfg.close_chat_on_move != 0)
        + usize::from(cfg.close_menu_on_move != 0)
        + usize::from(cfg.freeze_kill != 0);
    let (mut box_area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Misc"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;

    let motd_row = next_row(&mut box_area);
    if ext_checkbox(
        ui,
        host,
        state.hide_join_motd_id,
        &host.localize("Hide join info"),
        &mut cfg.hide_join_motd,
        &motd_row,
        ROW_HEIGHT,
        &CMD_HIDE_JOIN_MOTD,
    ) {
        changed = true;
    }

    let cursor_row = next_row(&mut box_area);
    if ext_checkbox(
        ui,
        host,
        state.scoreboard_always_cursor_id,
        &host.localize("Always show cursor in TAB"),
        &mut cfg.scoreboard_always_cursor,
        &cursor_row,
        ROW_HEIGHT,
        &CMD_SCOREBOARD_ALWAYS_CURSOR,
    ) {
        changed = true;
    }

    let hammer_row = next_row(&mut box_area);
    if ext_checkbox(
        ui,
        host,
        state.auto_select_hammer_id,
        &host.localize("Select hammer on connect"),
        &mut cfg.auto_select_hammer,
        &hammer_row,
        ROW_HEIGHT,
        &CMD_AUTO_SELECT_HAMMER,
    ) {
        changed = true;
    }

    let hide_chat_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.hide_chat_status_id,
        &host.localize("Hide my chatting status"),
        &mut cfg.hide_chat_status,
        &hide_chat_row,
        ROW_HEIGHT,
        &CMD_HIDE_CHAT_STATUS,
    );
    if cfg.hide_chat_status != 0 {
        let sub_row = next_row(&mut box_area).v_split_left(14.0).1;
        changed |= ext_checkbox(
            ui,
            host,
            state.hide_chat_status_commands_only_id,
            &host.localize("Only when typing /c or /w"),
            &mut cfg.hide_chat_status_commands_only,
            &sub_row,
            ROW_HEIGHT,
            &CMD_HIDE_CHAT_STATUS_COMMANDS_ONLY,
        );
    }

    let unpause_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.unpause_on_move_id,
        &host.localize("Unpause/unspec on position change"),
        &mut cfg.unpause_on_move,
        &unpause_row,
        ROW_HEIGHT,
        &CMD_UNPAUSE_ON_MOVE,
    );
    if cfg.unpause_on_move != 0 {
        let sub_row = next_row(&mut box_area).v_split_left(14.0).1;
        changed |= ext_checkbox(
            ui,
            host,
            state.unpause_on_move_only_frozen_id,
            &host.localize("Only if player is frozen"),
            &mut cfg.unpause_on_move_only_frozen,
            &sub_row,
            ROW_HEIGHT,
            &CMD_UNPAUSE_ON_MOVE_ONLY_FROZEN,
        );
    }

    let close_chat_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.close_chat_on_move_id,
        &host.localize("Close chat on position change"),
        &mut cfg.close_chat_on_move,
        &close_chat_row,
        ROW_HEIGHT,
        &CMD_CLOSE_CHAT_ON_MOVE,
    );
    if cfg.close_chat_on_move != 0 {
        let sub_row = next_row(&mut box_area).v_split_left(14.0).1;
        changed |= ext_checkbox(
            ui,
            host,
            state.close_chat_on_move_only_frozen_id,
            &host.localize("Only if player is frozen"),
            &mut cfg.close_chat_on_move_only_frozen,
            &sub_row,
            ROW_HEIGHT,
            &CMD_CLOSE_CHAT_ON_MOVE_ONLY_FROZEN,
        );
    }

    let close_menu_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.close_menu_on_move_id,
        &host.localize("Close pause menu on position change"),
        &mut cfg.close_menu_on_move,
        &close_menu_row,
        ROW_HEIGHT,
        &CMD_CLOSE_MENU_ON_MOVE,
    );
    if cfg.close_menu_on_move != 0 {
        let sub_row = next_row(&mut box_area).v_split_left(14.0).1;
        changed |= ext_checkbox(
            ui,
            host,
            state.close_menu_on_move_only_frozen_id,
            &host.localize("Only if player is frozen"),
            &mut cfg.close_menu_on_move_only_frozen,
            &sub_row,
            ROW_HEIGHT,
            &CMD_CLOSE_MENU_ON_MOVE_ONLY_FROZEN,
        );
    }

    let show_muted_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.scoreboard_show_muted_id,
        &host.localize("Show muted icon in TAB"),
        &mut cfg.scoreboard_show_muted,
        &show_muted_row,
        ROW_HEIGHT,
        &CMD_SCOREBOARD_SHOW_MUTED,
    );

    let log_muted_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.chat_log_muted_id,
        &host.localize("Log muted player messages in console"),
        &mut cfg.chat_log_muted,
        &log_muted_row,
        ROW_HEIGHT,
        &CMD_CHAT_LOG_MUTED,
    );

    let freeze_kill_row = next_row(&mut box_area);
    changed |= ext_checkbox(
        ui,
        host,
        state.freeze_kill_id,
        &host.localize("Death on touching freeze"),
        &mut cfg.freeze_kill,
        &freeze_kill_row,
        ROW_HEIGHT,
        &CMD_FREEZE_KILL,
    );
    if cfg.freeze_kill != 0 {
        let sub_row = next_row(&mut box_area).v_split_left(14.0).1;
        changed |= ext_checkbox(
            ui,
            host,
            state.freeze_kill_on_ground_id,
            &host.localize("If tee has fallen"),
            &mut cfg.freeze_kill_on_ground,
            &sub_row,
            ROW_HEIGHT,
            &CMD_FREEZE_KILL_ON_GROUND,
        );
    }

    changed
}

#[allow(clippy::too_many_arguments)]
fn render_air_block_group(
    ui: &mut UiCtx<'_>,
    host: &mut dyn ExtentedUiHost,
    area: &mut UiRect,
    notify_center_enabled: bool,
    ids: [UiId; 6],
    main_label: &str,
    enabled_val: &mut i32,
    main_cmd: &'static crate::commands::ExtCommandSpec,
    wall_hook_val: &mut i32,
    wall_hook_cmd: &'static crate::commands::ExtCommandSpec,
    solid_below_val: &mut i32,
    solid_below_cmd: &'static crate::commands::ExtCommandSpec,
    frozen_val: &mut i32,
    frozen_cmd: &'static crate::commands::ExtCommandSpec,
    disallow_players_val: &mut i32,
    disallow_players_cmd: &'static crate::commands::ExtCommandSpec,
    notify_val: &mut i32,
    notify_cmd: &'static crate::commands::ExtCommandSpec,
) -> bool {
    let main_row = next_row(area);
    let mut changed = ext_checkbox(
        ui,
        host,
        ids[0],
        main_label,
        enabled_val,
        &main_row,
        ROW_HEIGHT,
        main_cmd,
    );
    if *enabled_val == 0 {
        return changed;
    }

    let hook_row = next_row(area).v_split_left(14.0).1;
    changed |= ext_checkbox(
        ui,
        host,
        ids[1],
        &host.localize("Allow when hooked to wall"),
        wall_hook_val,
        &hook_row,
        ROW_HEIGHT,
        wall_hook_cmd,
    );

    let solid_row = next_row(area).v_split_left(14.0).1;
    changed |= ext_checkbox(
        ui,
        host,
        ids[2],
        &host.localize("Allow when solid surface below"),
        solid_below_val,
        &solid_row,
        ROW_HEIGHT,
        solid_below_cmd,
    );

    let frozen_row = next_row(area).v_split_left(14.0).1;
    changed |= ext_checkbox(
        ui,
        host,
        ids[3],
        &host.localize("Allow when frozen"),
        frozen_val,
        &frozen_row,
        ROW_HEIGHT,
        frozen_cmd,
    );

    let players_row = next_row(area).v_split_left(14.0).1;
    changed |= ext_checkbox(
        ui,
        host,
        ids[4],
        &host.localize("Disallow on players"),
        disallow_players_val,
        &players_row,
        ROW_HEIGHT,
        disallow_players_cmd,
    );

    if notify_center_enabled {
        let notify_row = next_row(area).v_split_left(14.0).1;
        changed |= ext_checkbox(
            ui,
            host,
            ids[5],
            &host.localize("Notify in notification center"),
            notify_val,
            &notify_row,
            ROW_HEIGHT,
            notify_cmd,
        );
    }

    changed
}

fn render_accidental_press_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut AccidentalPressUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let notify_on = cfg.notify_center != 0;
    let pause_sub = if cfg.block_pause_in_air != 0 {
        4 + usize::from(notify_on)
    } else {
        0
    };
    let chat_sub = if cfg.block_chat_in_air != 0 {
        4 + usize::from(notify_on)
    } else {
        0
    };
    let (mut box_area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Accidental press protection"),
        2 + pause_sub + chat_sub,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let pause_ids = [
        state.pause_air_id,
        state.pause_wall_hook_id,
        state.pause_solid_below_id,
        state.pause_frozen_id,
        state.pause_players_id,
        state.pause_notify_id,
    ];
    let pause_label = host.localize("Block pause in midair");
    let mut changed = render_air_block_group(
        ui,
        host,
        &mut box_area,
        notify_on,
        pause_ids,
        &pause_label,
        &mut cfg.block_pause_in_air,
        &CMD_BLOCK_PAUSE_IN_AIR,
        &mut cfg.block_pause_allow_wall_hook,
        &CMD_BLOCK_PAUSE_ALLOW_WALL_HOOK,
        &mut cfg.block_pause_allow_solid_below,
        &CMD_BLOCK_PAUSE_ALLOW_SOLID_BELOW,
        &mut cfg.block_pause_allow_frozen,
        &CMD_BLOCK_PAUSE_ALLOW_FROZEN,
        &mut cfg.block_pause_disallow_on_players,
        &CMD_BLOCK_PAUSE_DISALLOW_ON_PLAYERS,
        &mut cfg.block_pause_notify,
        &CMD_BLOCK_PAUSE_NOTIFY,
    );

    let chat_ids = [
        state.chat_air_id,
        state.chat_wall_hook_id,
        state.chat_solid_below_id,
        state.chat_frozen_id,
        state.chat_players_id,
        state.chat_notify_id,
    ];
    let chat_label = host.localize("Block chat in midair");
    changed |= render_air_block_group(
        ui,
        host,
        &mut box_area,
        notify_on,
        chat_ids,
        &chat_label,
        &mut cfg.block_chat_in_air,
        &CMD_BLOCK_CHAT_IN_AIR,
        &mut cfg.block_chat_allow_wall_hook,
        &CMD_BLOCK_CHAT_ALLOW_WALL_HOOK,
        &mut cfg.block_chat_allow_solid_below,
        &CMD_BLOCK_CHAT_ALLOW_SOLID_BELOW,
        &mut cfg.block_chat_allow_frozen,
        &CMD_BLOCK_CHAT_ALLOW_FROZEN,
        &mut cfg.block_chat_disallow_on_players,
        &CMD_BLOCK_CHAT_DISALLOW_ON_PLAYERS,
        &mut cfg.block_chat_notify,
        &CMD_BLOCK_CHAT_NOTIFY,
    );

    changed
}

fn render_enhanced_chat_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let help = host.localize("Enhanced chat improves server/echo messages, separates bubbles with custom opacity and left color bars, adds RMB bubble actions, mouse text selection (Ctrl+C), multi-select and player mention key binds, /command suggestions, and smooth animations.");
    let rows = 20
        + usize::from(cfg.chat_bubble_custom_opacity != 0)
        + 4 * usize::from(cfg.chat_save_draft != 0)
        + usize::from(cfg.chat_scroll != 0);
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Enhanced chat"),
        rows,
        SectionBoxOptions {
            help: Some(SectionBoxHelp {
                button: &state.enhanced_chat.help_button,
                text: &help,
            }),
            ..SectionBoxOptions::default()
        },
        host,
    );
    if clipped {
        return false;
    }

    let st = &mut state.enhanced_chat;
    let top_checks = [
        (
            st.strip_prefix_id,
            "Remove *** prefix from server messages",
            &mut cfg.chat_strip_server_prefix,
            &CMD_CHAT_STRIP_SERVER_PREFIX,
        ),
        (
            st.strip_echo_dash_id,
            "Remove — prefix from echo messages",
            &mut cfg.chat_strip_echo_dash,
            &CMD_CHAT_STRIP_ECHO_DASH,
        ),
        (
            st.hide_ids_id,
            "Hide client IDs in chat",
            &mut cfg.chat_hide_ids,
            &CMD_CHAT_HIDE_IDS,
        ),
        (
            st.accent_stripe_id,
            "Message-type colored bar on left",
            &mut cfg.chat_accent_stripe,
            &CMD_CHAT_ACCENT_STRIPE,
        ),
    ];

    let mut changed = false;
    for (id, label, val, cmd) in top_checks {
        let row = next_row(&mut area);
        changed |= ext_checkbox(ui, host, id, &host.localize(label), val, &row, ROW_HEIGHT, cmd);
    }

    let gap_row = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &st.bubble_gap,
        &mut cfg.chat_bubble_gap,
        &gap_row,
        &host.localize("Gap between bubbles"),
        0,
        6,
        0,
        "px",
        &CMD_CHAT_BUBBLE_GAP,
    );

    let rounding_row = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &st.bubble_rounding,
        &mut cfg.chat_bubble_rounding,
        &rounding_row,
        &host.localize("Bubble rounding"),
        0,
        100,
        0,
        "%",
        &CMD_CHAT_BUBBLE_ROUNDING,
    );

    let custom_op_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        st.bubble_custom_opacity_id,
        &host.localize("Custom bubble opacity"),
        &mut cfg.chat_bubble_custom_opacity,
        &custom_op_row,
        ROW_HEIGHT,
        &CMD_CHAT_BUBBLE_CUSTOM_OPACITY,
    );
    if cfg.chat_bubble_custom_opacity != 0 {
        let op_row = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &st.bubble_opacity,
            &mut cfg.chat_bubble_opacity,
            &op_row,
            &host.localize("Bubble opacity"),
            0,
            100,
            0,
            "%",
            &CMD_CHAT_BUBBLE_OPACITY,
        );
    }

    let bottom_checks = [
        (
            st.actions_id,
            "Right-click message actions",
            &mut cfg.chat_actions,
            &CMD_CHAT_ACTIONS,
        ),
        (
            st.text_select_id,
            "Select chat text (Ctrl+C)",
            &mut cfg.chat_text_select,
            &CMD_CHAT_TEXT_SELECT,
        ),
        (
            st.multi_select_id,
            "Multi-select messages (key bind)",
            &mut cfg.chat_multi_select,
            &CMD_CHAT_MULTI_SELECT,
        ),
        (
            st.player_picker_id,
            "Player mention picker (key bind)",
            &mut cfg.chat_player_picker,
            &CMD_CHAT_PLAYER_PICKER,
        ),
        (
            st.command_hints_id,
            "Command suggestions on /",
            &mut cfg.chat_command_hints,
            &CMD_CHAT_COMMAND_HINTS,
        ),
        (
            st.fix_layout_id,
            "Fix wrong layout in /commands",
            &mut cfg.chat_fix_layout,
            &CMD_CHAT_FIX_LAYOUT,
        ),
        (
            st.show_layout_id,
            "Show active keyboard layout",
            &mut cfg.chat_show_layout,
            &CMD_CHAT_SHOW_LAYOUT,
        ),
    ];

    for (id, label, val, cmd) in bottom_checks {
        let row = next_row(&mut area);
        changed |= ext_checkbox(ui, host, id, &host.localize(label), val, &row, ROW_HEIGHT, cmd);
    }

    let save_draft_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        st.save_draft_id,
        &host.localize("Save chat draft"),
        &mut cfg.chat_save_draft,
        &save_draft_row,
        ROW_HEIGHT,
        &CMD_CHAT_SAVE_DRAFT,
    );
    if cfg.chat_save_draft != 0 {
        let share_row = next_row(&mut area).v_split_left(14.0).1;
        changed |= ext_checkbox(
            ui,
            host,
            st.draft_share_modes_id,
            &host.localize("Share between all and team chat"),
            &mut cfg.chat_draft_share_modes,
            &share_row,
            ROW_HEIGHT,
            &CMD_CHAT_DRAFT_SHARE_MODES,
        );

        let reset_row = next_row(&mut area).v_split_left(14.0).1;
        let reset_suffix = if cfg.chat_draft_reset_secs > 0 {
            " s"
        } else {
            " s (off)"
        };
        changed |= ext_slider(
            ui,
            host,
            &st.draft_reset_secs,
            &mut cfg.chat_draft_reset_secs,
            &reset_row,
            &host.localize("Reset draft after"),
            0,
            3600,
            0,
            reset_suffix,
            &CMD_CHAT_DRAFT_RESET_SECS,
        );

        let saved_notify_row = next_row(&mut area).v_split_left(14.0).1;
        changed |= ext_checkbox(
            ui,
            host,
            st.draft_saved_notify_id,
            &host.localize("Notify when draft saved"),
            &mut cfg.chat_draft_saved_notify,
            &saved_notify_row,
            ROW_HEIGHT,
            &CMD_CHAT_DRAFT_SAVED_NOTIFY,
        );

        let reset_notify_row = next_row(&mut area).v_split_left(14.0).1;
        changed |= ext_checkbox(
            ui,
            host,
            st.draft_reset_notify_id,
            &host.localize("Notify when draft reset"),
            &mut cfg.chat_draft_reset_notify,
            &reset_notify_row,
            ROW_HEIGHT,
            &CMD_CHAT_DRAFT_RESET_NOTIFY,
        );
    }

    let scroll_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        st.scroll_id,
        &host.localize("Chat scroll"),
        &mut cfg.chat_scroll,
        &scroll_row,
        ROW_HEIGHT,
        &CMD_CHAT_SCROLL,
    );
    if cfg.chat_scroll != 0 {
        let side_left = host.localize("Left");
        let side_right = host.localize("Right");
        let side_lbl = host.localize("Scrollbar position");
        let side_row = next_row(&mut area);
        changed |= ext_toggle_selector(
            ui,
            host,
            &mut st.scrollbar_side_toggle,
            &side_row,
            &side_lbl,
            &mut cfg.chat_scrollbar_side,
            [&side_left, &side_right],
            ToggleSelectorLayout::Horizontal,
            &CMD_CHAT_SCROLLBAR_SIDE,
        );
    }

    let anim_checks = [
        (
            st.anim_open_id,
            "Animate chat open and close",
            &mut cfg.chat_anim_open,
            &CMD_CHAT_ANIM_OPEN,
        ),
        (
            st.anim_messages_id,
            "Animate chat feed messages",
            &mut cfg.chat_anim_messages,
            &CMD_CHAT_ANIM_MESSAGES,
        ),
        (
            st.anim_typing_id,
            "Animate typing and erasing text",
            &mut cfg.chat_anim_typing,
            &CMD_CHAT_ANIM_TYPING,
        ),
        (
            st.anim_cursor_id,
            "Smooth input cursor",
            &mut cfg.chat_anim_cursor,
            &CMD_CHAT_ANIM_CURSOR,
        ),
    ];

    for (id, label, val, cmd) in anim_checks {
        let row = next_row(&mut area);
        changed |= ext_checkbox(ui, host, id, &host.localize(label), val, &row, ROW_HEIGHT, cmd);
    }
    changed
}

fn render_chat_translation_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let is_libre = cfg.chat_translate_provider == TRANSLATE_PROVIDER_LIBRE;
    let rows = 4 + if is_libre { 2 } else { 0 };
    let help = host.localize("Use ISO 639-1 two-letter language codes after the command (for example: !t ru Привет, !t en Hello, !t de Hallo), or regional tags like zh-CN, zh-TW, pt-BR. Enable Instant send to post immediately, or edit the result and undo with Ctrl+Z (or the bind in Controls).");
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Enhanced chat: Translation"),
        rows,
        SectionBoxOptions {
            help: Some(SectionBoxHelp {
                button: &state.chat_translation.help_button,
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
    let st = &mut state.chat_translation;

    let prov_lbl = host.localize("Provider");
    let prov_row = next_row(&mut area);
    changed |= ext_toggle_selector(
        ui,
        host,
        &mut st.provider,
        &prov_row,
        &prov_lbl,
        &mut cfg.chat_translate_provider,
        ["Google", "LibreTranslate"],
        ToggleSelectorLayout::Horizontal,
        &CMD_CHAT_TRANSLATE_PROVIDER,
    );

    let mut lang_labels = vec![host.localize("As in client")];
    let mut lang_codes = vec![DEFAULT_TRANSLATE_TARGET.to_owned()];
    for opt in host.translation_languages() {
        if !opt.code.is_empty() {
            lang_labels.push(opt.label);
            lang_codes.push(opt.code);
        }
    }
    let lang_refs: Vec<&str> = lang_labels.iter().map(String::as_str).collect();
    let cur_lang_idx = lang_codes
        .iter()
        .position(|c| c.eq_ignore_ascii_case(&cfg.chat_translate_target))
        .unwrap_or(0) as i32;
    let lang_row = next_row(&mut area);
    let next_lang_idx = ext_dropdown(
        ui,
        host,
        &mut st.target_lang,
        &lang_row,
        &host.localize("Your language"),
        cur_lang_idx,
        &lang_refs,
        &CMD_CHAT_TRANSLATE_TARGET,
    );
    if next_lang_idx != cur_lang_idx
        && let Some(code) = lang_codes.get(next_lang_idx as usize)
    {
        cfg.chat_translate_target = code.clone();
        changed = true;
    }

    let cmd_row = next_row(&mut area);
    changed |= ext_edit_box(
        ui,
        host,
        &st.cmd_edit,
        &cmd_row,
        &host.localize("Translate command"),
        &mut cfg.chat_translate_cmd,
        Corners::ALL,
        &CMD_CHAT_TRANSLATE_CMD,
    );

    let instant_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        st.instant_send_id,
        &host.localize("Instant send"),
        &mut cfg.chat_translate_instant,
        &instant_row,
        ROW_HEIGHT,
        &CMD_CHAT_TRANSLATE_INSTANT,
    );

    if is_libre {
        let url_row = next_row(&mut area);
        changed |= ext_edit_box(
            ui,
            host,
            &st.libre_url_edit,
            &url_row,
            &host.localize("LibreTranslate URL"),
            &mut cfg.chat_translate_libre_url,
            Corners::ALL,
            &CMD_CHAT_TRANSLATE_LIBRE_URL,
        );
        let key_row = next_row(&mut area);
        let key_opt = host.localize("Optional");
        st.libre_key_edit.input.set_empty_text(Some(&key_opt));
        changed |= ext_edit_box(
            ui,
            host,
            &st.libre_key_edit,
            &key_row,
            &host.localize("LibreTranslate API key"),
            &mut cfg.chat_translate_libre_key,
            Corners::ALL,
            &CMD_CHAT_TRANSLATE_LIBRE_KEY,
        );
    }

    changed
}
