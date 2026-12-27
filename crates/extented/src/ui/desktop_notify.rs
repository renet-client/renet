//! `Voting` & `Desktop notifications` settings sections inside the `QoL` subtab.

use renet_graphics::Corners;
use renet_ui::{ButtonContainer, ScrollRegion, UiCtx, UiId, UiRect};

use super::ExtentedUiHost;
use super::widgets::{
    ExtEditBoxState, ExtSliderState, ROW_HEIGHT, SectionBoxHelp, SectionBoxOptions,
    begin_section_box, ext_checkbox, ext_edit_box, ext_slider, next_row,
};
use crate::commands::{
    CMD_AUTO_REPLY_MUTED, CMD_AUTO_REPLY_MUTED_TEXT, CMD_AUTO_REPLY_TABBED,
    CMD_AUTO_REPLY_TABBED_TEXT, CMD_AUTO_VOTE_FAR, CMD_AUTO_VOTE_FAR_TAG, CMD_AUTO_VOTE_FAR_TEXT,
    CMD_AUTO_VOTE_FAR_TIME, CMD_DESKTOP_NOTIFY, CMD_DESKTOP_NOTIFY_ALERT,
    CMD_DESKTOP_NOTIFY_FINISH, CMD_DESKTOP_NOTIFY_FREEZE_ALONE, CMD_DESKTOP_NOTIFY_FRIEND_JOIN,
    CMD_DESKTOP_NOTIFY_HOOKED, CMD_DESKTOP_NOTIFY_MENTION, CMD_DESKTOP_NOTIFY_MOVED,
    CMD_DESKTOP_NOTIFY_VOTE, CMD_KEEP_FAILED_VOTE_REASON, CMD_VOTE_QUEUE,
};
use crate::config::ExtentedConfig;
use crate::features::{
    DEFAULT_AUTO_REPLY_MUTED_TEXT, DEFAULT_AUTO_REPLY_TABBED_TEXT, DEFAULT_AUTO_VOTE_FAR_TEXT,
};

/// Persistent widget IDs for the `Voting` and `Desktop notifications` sections in `QoL`.
pub(super) struct QolExtraUiState {
    pub keep_vote_reason_id: UiId,
    pub vote_queue_id: UiId,
    pub auto_vote_far_id: UiId,
    pub auto_vote_far_time: ExtSliderState,
    pub auto_vote_far_tag_id: UiId,
    pub auto_vote_far_text: ExtEditBoxState,
    pub dn_help_button: ButtonContainer,
    pub dn_enable_id: UiId,
    pub dn_mention_id: UiId,
    pub dn_vote_id: UiId,
    pub dn_alert_id: UiId,
    pub dn_hooked_id: UiId,
    pub dn_moved_id: UiId,
    pub dn_finish_id: UiId,
    pub dn_friend_join_id: UiId,
    pub dn_freeze_alone_id: UiId,
    pub ar_help_button: ButtonContainer,
    pub ar_tabbed_id: UiId,
    pub ar_tabbed_text: ExtEditBoxState,
    pub ar_muted_id: UiId,
    pub ar_muted_text: ExtEditBoxState,
}

impl Default for QolExtraUiState {
    fn default() -> Self {
        let ar_tabbed_text = ExtEditBoxState::default();
        ar_tabbed_text
            .input
            .set_empty_text(Some(DEFAULT_AUTO_REPLY_TABBED_TEXT));
        let ar_muted_text = ExtEditBoxState::default();
        ar_muted_text
            .input
            .set_empty_text(Some(DEFAULT_AUTO_REPLY_MUTED_TEXT));
        let auto_vote_far_text = ExtEditBoxState::default();
        auto_vote_far_text
            .input
            .set_empty_text(Some(DEFAULT_AUTO_VOTE_FAR_TEXT));
        Self {
            keep_vote_reason_id: UiId::new_unique(),
            vote_queue_id: UiId::new_unique(),
            auto_vote_far_id: UiId::new_unique(),
            auto_vote_far_time: ExtSliderState::default(),
            auto_vote_far_tag_id: UiId::new_unique(),
            auto_vote_far_text,
            dn_help_button: ButtonContainer::new(),
            dn_enable_id: UiId::new_unique(),
            dn_mention_id: UiId::new_unique(),
            dn_vote_id: UiId::new_unique(),
            dn_alert_id: UiId::new_unique(),
            dn_hooked_id: UiId::new_unique(),
            dn_moved_id: UiId::new_unique(),
            dn_finish_id: UiId::new_unique(),
            dn_friend_join_id: UiId::new_unique(),
            dn_freeze_alone_id: UiId::new_unique(),
            ar_help_button: ButtonContainer::new(),
            ar_tabbed_id: UiId::new_unique(),
            ar_tabbed_text,
            ar_muted_id: UiId::new_unique(),
            ar_muted_text,
        }
    }
}

pub(super) fn render_voting_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut QolExtraUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let auto_on = cfg.auto_vote_far != 0;
    let rows = 3 + 3 * usize::from(auto_on);
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Voting"),
        rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let reason_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.keep_vote_reason_id,
        &host.localize("Keep failed vote reason"),
        &mut cfg.keep_failed_vote_reason,
        &reason_row,
        ROW_HEIGHT,
        &CMD_KEEP_FAILED_VOTE_REASON,
    );

    let queue_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.vote_queue_id,
        &host.localize("Vote queue"),
        &mut cfg.vote_queue,
        &queue_row,
        ROW_HEIGHT,
        &CMD_VOTE_QUEUE,
    );

    let auto_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.auto_vote_far_id,
        &host.localize("Auto vote F4 when far"),
        &mut cfg.auto_vote_far,
        &auto_row,
        ROW_HEIGHT,
        &CMD_AUTO_VOTE_FAR,
    );
    if !auto_on {
        return changed;
    }

    let time_row = next_row(&mut area).v_split_left(14.0).1;
    changed |= ext_slider(
        ui,
        host,
        &state.auto_vote_far_time,
        &mut cfg.auto_vote_far_time,
        &time_row,
        &host.localize("Minimum race time"),
        1,
        60,
        0,
        " min",
        &CMD_AUTO_VOTE_FAR_TIME,
    );

    let tag_row = next_row(&mut area).v_split_left(14.0).1;
    changed |= ext_checkbox(
        ui,
        host,
        state.auto_vote_far_tag_id,
        &host.localize("Tag vote caller"),
        &mut cfg.auto_vote_far_tag,
        &tag_row,
        ROW_HEIGHT,
        &CMD_AUTO_VOTE_FAR_TAG,
    );

    let text_row = next_row(&mut area).v_split_left(14.0).1;
    changed |= ext_edit_box(
        ui,
        host,
        &state.auto_vote_far_text,
        &text_row,
        &host.localize("Chat message"),
        &mut cfg.auto_vote_far_text,
        Corners::ALL,
        &CMD_AUTO_VOTE_FAR_TEXT,
    );

    changed
}

pub(super) fn render_desktop_notify_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut QolExtraUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let enabled = cfg.desktop_notify != 0;
    let rows = if enabled { 9 } else { 1 };
    let help = host.localize(
        "Sends desktop OS notifications and flashes the window when an enabled event happens while the game window is inactive.",
    );
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Desktop notifications"),
        rows,
        SectionBoxOptions {
            help: Some(SectionBoxHelp {
                button: &state.dn_help_button,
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
        state.dn_enable_id,
        &host.localize("Enable"),
        &mut cfg.desktop_notify,
        &enable_row,
        ROW_HEIGHT,
        &CMD_DESKTOP_NOTIFY,
    );
    if !enabled {
        return changed;
    }

    let items = [
        (
            state.dn_mention_id,
            "Chat mention / highlight",
            &mut cfg.desktop_notify_mention,
            &CMD_DESKTOP_NOTIFY_MENTION,
        ),
        (
            state.dn_vote_id,
            "Vote started (RCON)",
            &mut cfg.desktop_notify_vote,
            &CMD_DESKTOP_NOTIFY_VOTE,
        ),
        (
            state.dn_alert_id,
            "Server & mod alerts",
            &mut cfg.desktop_notify_alert,
            &CMD_DESKTOP_NOTIFY_ALERT,
        ),
        (
            state.dn_hooked_id,
            "Tee hooked",
            &mut cfg.desktop_notify_hooked,
            &CMD_DESKTOP_NOTIFY_HOOKED,
        ),
        (
            state.dn_moved_id,
            "Position changed",
            &mut cfg.desktop_notify_moved,
            &CMD_DESKTOP_NOTIFY_MOVED,
        ),
        (
            state.dn_finish_id,
            "Local finish",
            &mut cfg.desktop_notify_finish,
            &CMD_DESKTOP_NOTIFY_FINISH,
        ),
        (
            state.dn_friend_join_id,
            "Friend joined",
            &mut cfg.desktop_notify_friend_join,
            &CMD_DESKTOP_NOTIFY_FRIEND_JOIN,
        ),
        (
            state.dn_freeze_alone_id,
            "Tee froze alone on screen",
            &mut cfg.desktop_notify_freeze_alone,
            &CMD_DESKTOP_NOTIFY_FREEZE_ALONE,
        ),
    ];
    for (id, label, value, cmd) in items {
        let row = next_row(&mut area);
        changed |= ext_checkbox(ui, host, id, &host.localize(label), value, &row, ROW_HEIGHT, cmd);
    }
    changed
}

pub(super) fn render_auto_reply_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut QolExtraUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let tabbed_on = cfg.auto_reply_tabbed != 0;
    let muted_on = cfg.auto_reply_muted != 0;
    let rows = 2 + usize::from(tabbed_on) + usize::from(muted_on);
    let help = host.localize(
        "Automatically sends a chat reply tagging the sender when a player mentions or whispers you while the game window is minimized or while that player is muted.",
    );
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Auto replies"),
        rows,
        SectionBoxOptions {
            help: Some(SectionBoxHelp {
                button: &state.ar_help_button,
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
    let tabbed_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.ar_tabbed_id,
        &host.localize("Auto-reply when window is minimized"),
        &mut cfg.auto_reply_tabbed,
        &tabbed_row,
        ROW_HEIGHT,
        &CMD_AUTO_REPLY_TABBED,
    );
    if tabbed_on {
        let text_row = next_row(&mut area);
        changed |= ext_edit_box(
            ui,
            host,
            &state.ar_tabbed_text,
            &text_row,
            &host.localize("Text"),
            &mut cfg.auto_reply_tabbed_text,
            Corners::ALL,
            &CMD_AUTO_REPLY_TABBED_TEXT,
        );
    }

    let muted_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.ar_muted_id,
        &host.localize("Auto-reply to muted player"),
        &mut cfg.auto_reply_muted,
        &muted_row,
        ROW_HEIGHT,
        &CMD_AUTO_REPLY_MUTED,
    );
    if muted_on {
        let text_row = next_row(&mut area);
        changed |= ext_edit_box(
            ui,
            host,
            &state.ar_muted_text,
            &text_row,
            &host.localize("Text"),
            &mut cfg.auto_reply_muted_text,
            Corners::ALL,
            &CMD_AUTO_REPLY_MUTED_TEXT,
        );
    }
    changed
}
