//! `CScoreboard` (`components/scoreboard.cpp`): the scoreboard with its
//! title bar, player rows, spectators, goals, mouse hint, recording
//! notification and the player and map-title popups.

use std::cell::RefCell;
use std::rc::Rc;

use renet_client::ClientState;
use renet_client::input::{FLAG_PRESS, InputEvent};
use renet_console::keys::KEY_ESCAPE;
use renet_console::{CFGFLAG_CLIENT, ColorHSLA};
use renet_game::teams::TEAM_FLOCK;
use renet_graphics::{ColorRgba, Corners, QuadItem, TextureHandle, Vec2 as GVec2};
use renet_protocol::game::*;
use renet_protocol::game7;
use renet_text::{
    DEFAULT_TEXT_COLOR, DEFAULT_TEXT_SELECTION_COLOR, FontPreset, TEXTALIGN_MC, TEXTALIGN_ML,
    TEXTALIGN_MR, TEXTFLAG_ELLIPSIS_AT_END, TEXTFLAG_RENDER, TextCursor,
};
use renet_ui::{
    BUTTONFLAG_LEFT, BUTTONFLAG_RIGHT, ButtonContainer, CachedText, LabelProperties, PopupMenu,
    PopupMenuProperties, PopupResult, Tooltip, UiCtx, UiId, UiRect,
};

use crate::component::{ActiveApi, Component, Ctx, CursorType};
use crate::gameclient::{
    ClientIdFormat, format_client_id, get_dd_team_color, is_team_play, max_team_size,
};
use crate::localization::{localize, localize_ctx};
use crate::util::{TimeFormat, str_time};

const MAX_CLIENTS: usize = renet_protocol::system::MAX_CLIENTS as usize;

// Horizontal spacing of the scoreboard contents, both to its edges and between columns
const MARGIN: f32 = 10.0;
const ROUNDING: f32 = 7.5;
const BACKGROUND_COLOR: ColorRgba = ColorRgba::new(0.0, 0.0, 0.0, 0.5);

const POPUP_WIDTH: f32 = 110.0;

const TEAM_RED_TITLE_COLOR: ColorRgba = ColorRgba::new(0.975, 0.17, 0.17, 1.0);
const TEAM_BLUE_TITLE_COLOR: ColorRgba = ColorRgba::new(0.17, 0.46, 0.975, 1.0);

const TIME_WIDTH_TEXT: &str = "00:00:00";

/// `protocol7::FinishTime::NOT_FINISHED`.
const FINISH_TIME7_NOT_FINISHED: i32 = -1;

mod font_icon {
    pub const BAN: &str = "\u{F05E}";
    pub const COMMENT: &str = "\u{F075}";
    pub const COMMENT_SLASH: &str = "\u{F4B3}";
    pub const HEART: &str = "\u{F004}";
    pub const HEART_CRACK: &str = "\u{F7A9}";
}

fn with_alpha(c: ColorRgba, a: f32) -> ColorRgba {
    ColorRgba::new(c.r, c.g, c.b, a)
}

fn hsl(packed: u32) -> ColorRgba {
    let c = ColorHSLA::from_packed(packed, false).to_rgba();
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

/// `CRenderTools::GetPingTextColor`.
pub fn get_ping_text_color(latency: i32) -> ColorRgba {
    let c = ColorHSLA::new(
        (300.0 - latency.clamp(0, 300) as f32) / 1000.0,
        1.0,
        0.5,
        1.0,
    )
    .to_rgba();
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

/// `CScoreboardRenderState`.
#[derive(Default)]
struct RenderState {
    team_start_x: f32,
    team_start_y: f32,
    current_dd_team_size: i32,
}

/// What a press in the player popup does; applied after the popups render.
enum PopupAction {
    ToggleFriend,
    ToggleMute,
    ToggleEmoticonMute,
    Spectate,
}

/// `CScoreboardPopupContext`, with the client data it shows copied in
/// each frame.
struct ScoreboardPopup {
    id: UiId,
    friend_action: ButtonContainer,
    mute_action: ButtonContainer,
    emoticon_action: ButtonContainer,
    spectate_button: ButtonContainer,

    client_id: i32,
    is_local: bool,
    is_spectating: bool,

    client_active: bool,
    name: String,
    friend: bool,
    chat_ignore: bool,
    emoticon_ignore: bool,
    /// The local player is spectating this client.
    spectating_this: bool,

    actions: Vec<PopupAction>,
}

impl ScoreboardPopup {
    fn new() -> Self {
        ScoreboardPopup {
            id: UiId::new_unique(),
            friend_action: ButtonContainer::new(),
            mute_action: ButtonContainer::new(),
            emoticon_action: ButtonContainer::new(),
            spectate_button: ButtonContainer::new(),
            client_id: 0,
            is_local: false,
            is_spectating: false,
            client_active: false,
            name: String::new(),
            friend: false,
            chat_ignore: false,
            emoticon_ignore: false,
            spectating_this: false,
            actions: Vec::new(),
        }
    }
}

impl PopupMenu for ScoreboardPopup {
    /// `CScoreboardPopupContext::Render`.
    fn render(&mut self, ui: &mut UiCtx<'_>, view: UiRect, _active: bool) -> PopupResult {
        if !self.client_active {
            return PopupResult::CloseCurrent;
        }

        const MARGIN: f32 = 5.0;
        const ITEM_SPACING: f32 = 2.0;
        const FONT_SIZE: f32 = 12.0;
        const BUTTON_SIZE: f32 = 17.5;

        let view = view.margin(MARGIN);

        let (label, mut view) = view.h_split_top(FONT_SIZE);
        ui.label(&label, &self.name, FONT_SIZE, TEXTALIGN_ML);

        if !self.is_local {
            const ACTIONS_NUM: f32 = 3.0;
            const ACTION_SIZE: f32 = 25.0;
            let action_spacing = (view.w - (ACTIONS_NUM * ACTION_SIZE)) / 2.0;
            let action_corners = Corners::ALL;

            let (_, v) = view.h_split_top(ITEM_SPACING * 2.0);
            let (container, v) = v.h_split_top(ACTION_SIZE);
            view = v;

            let (action, container) = container.v_split_left(ACTION_SIZE);

            let mul = ui.button_color_mul(self.friend_action.id());
            let friend_action_color = if self.friend {
                ColorRgba::new(0.95, 0.3, 0.3, 0.85 * mul)
            } else {
                ColorRgba::new(1.0, 1.0, 1.0, 0.5 * mul)
            };
            let friend_action_icon =
                if ui.hot_item() == Some(self.friend_action.id()) && self.friend {
                    font_icon::HEART_CRACK
                } else {
                    font_icon::HEART
                };
            if ui.do_button_font_icon(
                &self.friend_action,
                friend_action_icon,
                self.friend as i32,
                &action,
                BUTTONFLAG_LEFT,
                action_corners,
                true,
                Some(friend_action_color),
            ) != 0
            {
                self.actions.push(PopupAction::ToggleFriend);
            }
            let tip = if self.friend {
                localize("Remove friend")
            } else {
                localize("Add friend")
            };
            ui.do_tooltip(self.friend_action.id(), &action, &tip, -1.0);

            let (_, container) = container.v_split_left(action_spacing);
            let (action, container) = container.v_split_left(ACTION_SIZE);

            if ui.do_button_font_icon(
                &self.mute_action,
                font_icon::BAN,
                self.chat_ignore as i32,
                &action,
                BUTTONFLAG_LEFT,
                action_corners,
                true,
                None,
            ) != 0
            {
                self.actions.push(PopupAction::ToggleMute);
            }
            let tip = if self.chat_ignore {
                localize("Unmute")
            } else {
                localize("Mute")
            };
            ui.do_tooltip(self.mute_action.id(), &action, &tip, -1.0);

            let (_, container) = container.v_split_left(action_spacing);
            let (action, _) = container.v_split_left(ACTION_SIZE);

            let emoticon_action_icon = if self.emoticon_ignore {
                font_icon::COMMENT_SLASH
            } else {
                font_icon::COMMENT
            };
            if ui.do_button_font_icon(
                &self.emoticon_action,
                emoticon_action_icon,
                self.emoticon_ignore as i32,
                &action,
                BUTTONFLAG_LEFT,
                action_corners,
                true,
                None,
            ) != 0
            {
                self.actions.push(PopupAction::ToggleEmoticonMute);
            }
            let tip = if self.emoticon_ignore {
                localize("Unmute emoticons")
            } else {
                localize("Mute emoticons")
            };
            ui.do_tooltip(self.emoticon_action.id(), &action, &tip, -1.0);
        }

        let (_, v) = view.h_split_top(ITEM_SPACING * 2.0);
        let (container, _) = v.h_split_top(BUTTON_SIZE);

        let mul = ui.button_color_mul(self.spectate_button.id());
        let spectate_button_color = ColorRgba::new(
            1.0,
            1.0,
            1.0,
            (if self.spectating_this { 0.25 } else { 0.5 }) * mul,
        );
        if !self.is_spectating
            && ui.do_button_popup_menu(
                &self.spectate_button,
                &localize("Spectate"),
                &container,
                FONT_SIZE,
                TEXTALIGN_MC,
                0.0,
                false,
                true,
                Some(spectate_button_color),
            ) != 0
        {
            self.actions.push(PopupAction::Spectate);
        }

        PopupResult::KeepOpen
    }
}

/// `CMapTitlePopupContext`.
struct MapTitlePopup {
    id: UiId,
    font_size: f32,
    description: String,
}

impl PopupMenu for MapTitlePopup {
    /// `CMapTitlePopupContext::Render`.
    fn render(&mut self, ui: &mut UiCtx<'_>, view: UiRect, _active: bool) -> PopupResult {
        ui.text.text(
            ui.gfx,
            view.x,
            view.y,
            self.font_size,
            &self.description,
            view.w,
        );
        PopupResult::KeepOpen
    }
}

/// `CPlayerElement`.
#[derive(Default)]
struct PlayerElement {
    player_button_id: ButtonContainer,
    time_tooltip_id: ButtonContainer,
    spectator_second_line_button_id: ButtonContainer,
    time_tooltip: String,

    score: CachedText,
    score_millis: CachedText,
    name: CachedText,
    ready_mark: CachedText,
    clan: CachedText,
    ping: CachedText,
    last_name_gradient_phase: f32,
    last_clan_gradient_phase: f32,
    last_gradient_sig: (i32, i32, [u32; 4], [u8; 8]),
}

/// `CScoreboard`.
pub struct Scoreboard {
    active: bool,
    was_active: bool,
    dead_tee_texture: TextureHandle,
    last_mouse_pos: Option<GVec2>,
    mouse_unlocked: bool,

    popup: Rc<RefCell<ScoreboardPopup>>,
    map_title_popup: Rc<RefCell<MapTitlePopup>>,
    map_title_button_id: ButtonContainer,

    players: Vec<PlayerElement>,

    title_score: CachedText,
    title_score_millis: CachedText,
    headline_score: CachedText,
    headline_name: CachedText,
    headline_clan: CachedText,
    headline_ping: CachedText,
}

impl Default for Scoreboard {
    fn default() -> Self {
        Self::new()
    }
}

/// `IsActive()`: `active` is the scoreboard's own `m_Active` (its slot is
/// taken while its own hooks run).
fn is_active_state(active: bool, ctx: &Ctx<'_>) -> bool {
    // if statboard is active don't show scoreboard
    if ctx.comps.statboard.as_ref().is_some_and(|s| s.is_active()) {
        return false;
    }

    if active {
        return true;
    }

    let game_info_obj = ctx.gs.snap.game_info_obj;
    if ctx.gs.snap.local_info.is_some() && !ctx.gs.snap.spec_info.active {
        // we are not a spectator, check if we are dead and the game isn't paused
        if ctx.gs.snap.local_character_id.is_none()
            && ctx.config().cl_scoreboard_on_death != 0
            && !game_info_obj.is_some_and(|g| g.game_state_flags & GAMESTATEFLAG_PAUSED != 0)
        {
            return true;
        }
    }

    // if the game is over
    game_info_obj.is_some_and(|g| g.game_state_flags & GAMESTATEFLAG_GAMEOVER != 0)
}

/// `GameClient()->m_Scoreboard.IsActive()`.
pub fn is_active(ctx: &mut Ctx<'_>) -> bool {
    let active = ctx.comps.scoreboard().active;
    is_active_state(active, ctx)
}

impl Scoreboard {
    pub fn new() -> Self {
        Scoreboard {
            active: false,
            was_active: false,
            dead_tee_texture: TextureHandle::default(),
            last_mouse_pos: None,
            mouse_unlocked: false,
            popup: Rc::new(RefCell::new(ScoreboardPopup::new())),
            map_title_popup: Rc::new(RefCell::new(MapTitlePopup {
                id: UiId::new_unique(),
                font_size: 12.0,
                description: String::new(),
            })),
            map_title_button_id: ButtonContainer::new(),
            players: (0..MAX_CLIENTS).map(|_| PlayerElement::default()).collect(),
            title_score: CachedText::new(),
            title_score_millis: CachedText::new(),
            headline_score: CachedText::new(),
            headline_name: CachedText::new(),
            headline_clan: CachedText::new(),
            headline_ping: CachedText::new(),
        }
    }

    /// The scoreboard's own `m_Active` (the console command state).
    pub fn active_flag(&self) -> bool {
        self.active
    }

    /// `SetUiMousePos(Pos)`.
    fn set_ui_mouse_pos(ui: &mut UiCtx<'_>, pos: GVec2) {
        let window_size = (ui.gfx.window_width() as f32, ui.gfx.window_height() as f32);
        let screen = ui.screen();
        let updated = ui.updated_mouse_pos();
        let px = pos.x / screen.w * window_size.0;
        let py = pos.y / screen.h * window_size.1;
        ui.on_cursor_move(px - updated.x, py - updated.y);
    }

    /// `LockMouse()`.
    fn lock_mouse(&mut self, ui: &mut UiCtx<'_>) {
        ui.close_popup_menus();
        self.mouse_unlocked = false;
        Self::set_ui_mouse_pos(ui, self.last_mouse_pos.expect("last mouse position"));
        self.last_mouse_pos = Some(ui.mouse_pos());
    }

    fn lock_mouse_ctx(&mut self, ctx: &mut Ctx<'_>) {
        crate::ui_glue::with_ui(ctx, |ui, _| self.lock_mouse(ui));
    }

    /// `ResetTexts()`.
    fn reset_texts(&mut self, ctx: &mut Ctx<'_>) {
        let Some(text) = ctx.media.text.clone() else {
            return;
        };
        let mut gfx = ctx.media.graphics.borrow_mut();
        let mut text = text.borrow_mut();
        for p in &mut self.players {
            p.score.reset(&mut gfx, &mut text);
            p.score_millis.reset(&mut gfx, &mut text);
            p.name.reset(&mut gfx, &mut text);
            p.ready_mark.reset(&mut gfx, &mut text);
            p.clan.reset(&mut gfx, &mut text);
            p.ping.reset(&mut gfx, &mut text);
            p.last_name_gradient_phase = -1.0;
            p.last_clan_gradient_phase = -1.0;
        }
        self.title_score.reset(&mut gfx, &mut text);
        self.title_score_millis.reset(&mut gfx, &mut text);
        self.headline_score.reset(&mut gfx, &mut text);
        self.headline_name.reset(&mut gfx, &mut text);
        self.headline_clan.reset(&mut gfx, &mut text);
        self.headline_ping.reset(&mut gfx, &mut text);
    }

    #[cfg(test)]
    pub(crate) fn is_mouse_unlocked(&self) -> bool {
        self.mouse_unlocked
    }

    #[cfg(test)]
    pub(crate) fn force_auto_unlock_for_test(&mut self, ctx: &mut Ctx<'_>) {
        self.sync_always_cursor(ctx);
    }

    fn sync_always_cursor(&mut self, ctx: &mut Ctx<'_>) {
        if !self.was_active {
            self.was_active = true;
            if ctx.gs.extented.scoreboard_always_cursor != 0
                && !self.mouse_unlocked
                && !ctx.comps.menus().is_active()
                && !ctx.comps.chat().is_active()
                && ctx.client.state() != ClientState::DemoPlayback
            {
                self.toggle_scoreboard_cursor(ctx);
            }
        }
    }

    /// `ConToggleScoreboardCursor`.
    fn toggle_scoreboard_cursor(&mut self, ctx: &mut Ctx<'_>) {
        if !is_active_state(self.active, ctx)
            || ctx.comps.menus().is_active()
            || ctx.comps.chat().is_active()
            || ctx.client.state() == ClientState::DemoPlayback
        {
            return;
        }

        self.mouse_unlocked = !self.mouse_unlocked;

        crate::ui_glue::with_ui(ctx, |ui, _| {
            if !self.mouse_unlocked {
                ui.close_popup_menus();
            }

            let old_mouse_pos = ui.mouse_pos();

            match self.last_mouse_pos {
                None => {
                    let c = ui.screen().center();
                    Self::set_ui_mouse_pos(ui, c);
                }
                Some(p) => Self::set_ui_mouse_pos(ui, p),
            }

            // save pos, so moving the mouse in esc menu doesn't change the position
            self.last_mouse_pos = Some(old_mouse_pos);
        });
    }

    /// `GetTeamName(Team)`.
    fn get_team_name(ctx: &Ctx<'_>, team: i32) -> Option<String> {
        assert!(team == TEAM_RED || team == TEAM_BLUE, "Team invalid");

        let mut clan_players = 0;
        let mut clan_name: Option<&str> = None;
        for info in ctx.gs.snap.info_by_score.iter().flatten() {
            if info.team != team {
                continue;
            }
            let clan = ctx.gs.clients[info.client_id as usize].clan.as_str();
            match clan_name {
                None => {
                    clan_name = Some(clan);
                    clan_players += 1;
                }
                Some(c) => {
                    if clan == c {
                        clan_players += 1;
                    } else {
                        return None;
                    }
                }
            }
        }

        match clan_name {
            Some(c) if clan_players > 1 && !c.is_empty() => Some(c.to_owned()),
            _ => None,
        }
    }

    /// `RenderTitle`.
    fn render_title(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        title_label: UiRect,
        team: i32,
        title: &str,
        title_font_size: f32,
    ) {
        let is_map_title = !is_team_play(ctx.gs);
        if is_map_title && self.mouse_unlocked && !ctx.gs.map_description.is_empty() {
            let id = self.map_title_button_id.id();
            let button_result =
                ui.do_button_logic(id, 0, &title_label, BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT);
            if button_result != 0 {
                let mut popup = self.map_title_popup.borrow_mut();
                popup.font_size = 12.0;
                popup.description = ctx.gs.map_description.clone();
                let max_width = 300.0;
                let margin = 5.0;
                let text_width = (ui.text.text_width(
                    ui.gfx,
                    popup.font_size,
                    &popup.description,
                    None,
                    -1.0,
                    0,
                ) + 0.5)
                    .ceil()
                    .min(max_width);
                let text_height = ui
                    .text
                    .text_size(
                        ui.gfx,
                        popup.font_size,
                        &popup.description,
                        None,
                        text_width,
                        0,
                    )
                    .height;
                let popup_id = popup.id;
                drop(popup);

                let (mx, my) = (ui.mouse_x(), ui.mouse_y());
                ui.do_popup_menu(
                    popup_id,
                    mx,
                    my,
                    text_width + margin * 2.0,
                    text_height + margin * 2.0,
                    self.map_title_popup.clone(),
                    PopupMenuProperties::default(),
                );
            }
            if ui.hot_item() == Some(id) {
                title_label.draw(
                    ui.gfx,
                    ColorRgba::new(0.7, 0.7, 0.7, 0.3),
                    Corners::ALL,
                    5.0,
                );
            }
        }

        let props = LabelProperties {
            max_width: title_label.w,
            ellipsis_at_end: true,
            ..Default::default()
        };
        ui.do_label(
            &title_label,
            title,
            title_font_size,
            if team == TEAM_RED {
                TEXTALIGN_ML
            } else {
                TEXTALIGN_MR
            },
            &props,
        );
    }

    /// `RenderTitleScore`.
    fn render_title_score(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        score_label: UiRect,
        team: i32,
        title_font_size: f32,
    ) {
        // map best
        let mut score = String::new();
        let game_info_obj = ctx.gs.snap.game_info_obj;
        let time_score = ctx.gs.game_info.time_score;
        let race7 = ctx.client.is_sixup()
            && game_info_obj.is_some_and(|g| g.game_flags & game7::GAMEFLAG_RACE != 0);
        if ctx.gs.received_ddnet_player_finish_times || time_score || race7 {
            if ctx.gs.map_best_time_seconds != renet_protocol::system::finish_time::UNSET {
                ui.render_time(
                    score_label,
                    title_font_size,
                    ctx.gs.map_best_time_seconds,
                    ctx.gs.map_best_time_seconds
                        == renet_protocol::system::finish_time::NOT_FINISHED_MILLIS,
                    ctx.gs.map_best_time_millis,
                    ctx.gs.received_ddnet_player_finish_times_millis,
                    &mut self.title_score,
                    &mut self.title_score_millis,
                    DEFAULT_TEXT_COLOR,
                );
                return;
            }
        } else if is_team_play(ctx.gs) {
            // normal score
            if let Some(gd) = ctx.gs.snap.game_data_obj {
                score = (if team == TEAM_RED {
                    gd.teamscore_red
                } else {
                    gd.teamscore_blue
                })
                .to_string();
            }
        } else {
            let spec = &ctx.gs.snap.spec_info;
            if spec.active
                && spec.spectator_id != SPEC_FREEVIEW
                && ctx.gs.snap.player_infos[spec.spectator_id as usize].is_some()
            {
                score = ctx.gs.snap.player_infos[spec.spectator_id as usize]
                    .unwrap()
                    .score
                    .to_string();
            } else if let Some(local) = ctx.gs.snap.local_info {
                score = local.score.to_string();
            }
        }

        let score_text_width = if !score.is_empty() {
            ui.text
                .text_width(ui.gfx, title_font_size, &score, None, -1.0, 0)
        } else {
            0.0
        };
        if score_text_width != 0.0 {
            ui.label(
                &score_label,
                &score,
                title_font_size,
                if team == TEAM_RED {
                    TEXTALIGN_MR
                } else {
                    TEXTALIGN_ML
                },
            );
        }
    }

    /// `RenderTitleBar`.
    fn render_title_bar(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        title_bar: UiRect,
        team: i32,
        title: &str,
    ) {
        assert!(team == TEAM_RED || team == TEAM_BLUE, "Team invalid");

        let title_font_size = 20.0;
        let score_text_width =
            ui.text
                .text_width(ui.gfx, title_font_size, TIME_WIDTH_TEXT, None, -1.0, 0);
        let title_text_width = ui
            .text
            .text_width(ui.gfx, title_font_size, title, None, -1.0, 0);

        let title_bar = title_bar.v_margin(MARGIN);
        let (title_label, score_label);
        if team == TEAM_RED {
            let (tl, sl) = title_bar.v_split_right(score_text_width);
            let (tl, _) = tl.v_split_right(5.0);
            let w = (title_text_width + 2.0).min(tl.w);
            let (tl, _) = tl.v_split_left(w);
            title_label = tl;
            score_label = sl;
        } else {
            let (sl, tl) = title_bar.v_split_left(score_text_width);
            let (_, tl) = tl.v_split_left(5.0);
            let w = (title_text_width + 2.0).min(tl.w);
            let (_, tl) = tl.v_split_right(w);
            title_label = tl;
            score_label = sl;
        }

        self.render_title(ui, ctx, title_label, team, title, title_font_size);
        self.render_title_score(ui, ctx, score_label, team, title_font_size);
    }

    /// `RenderGoals`.
    fn render_goals(ui: &mut UiCtx<'_>, ctx: &Ctx<'_>, goals: UiRect) {
        goals.draw(ui.gfx, BACKGROUND_COLOR, Corners::ALL, ROUNDING);
        let goals = goals.v_margin(5.0);

        let font_size = 10.0;
        let gi = ctx.gs.snap.game_info_obj.expect("game info");

        if gi.score_limit != 0 {
            let s = format!("{}: {}", localize("Score limit"), gi.score_limit);
            ui.label(&goals, &s, font_size, TEXTALIGN_ML);
        }

        if gi.time_limit != 0 {
            let s = localize("Time limit: %d min").replacen("%d", &gi.time_limit.to_string(), 1);
            ui.label(&goals, &s, font_size, TEXTALIGN_MC);
        }

        if gi.round_num != 0 && gi.round_current != 0 {
            let s = localize("Round %d/%d")
                .replacen("%d", &gi.round_current.to_string(), 1)
                .replacen("%d", &gi.round_num.to_string(), 1);
            ui.label(&goals, &s, font_size, TEXTALIGN_MR);
        }
    }

    /// The id, clan and name of a spectator, advanced through `cursor`
    /// (`RenderEntryText` in `RenderSpectators`).
    fn render_spectator_entry_text(
        ui: &mut UiCtx<'_>,
        ctx: &Ctx<'_>,
        cursor: &mut TextCursor,
        client_id: i32,
    ) {
        let cfg = ctx.config();
        let client_data = &ctx.gs.clients[client_id as usize];
        if cfg.cl_show_ids != 0 {
            let id = format_client_id(
                ctx.gs.snap.highest_client_id,
                client_id,
                ClientIdFormat::NoIndent,
            );
            ui.text.text_ex(ui.gfx, cursor, &id, None);
        }

        {
            let clan = client_data.clan.as_str();
            if !clan.is_empty() {
                let local = ctx.gs.local_ids[ctx.dummy()];
                if local >= 0 && clan == ctx.gs.clients[local as usize].clan {
                    ui.text.set_text_color(hsl(cfg.cl_same_clan_color as u32));
                } else {
                    ui.text.set_text_color(ColorRgba::new(0.7, 0.7, 0.7, 1.0));
                }

                ui.text.text_ex(ui.gfx, cursor, clan, None);
                ui.text.text_ex(ui.gfx, cursor, " ", None);

                ui.text.set_text_color(DEFAULT_TEXT_COLOR);
            }
        }

        if client_data.auth_level != 0 {
            ui.text
                .set_text_color(hsl(cfg.cl_authed_player_color as u32));
        }

        ui.text.text_ex(ui.gfx, cursor, &client_data.name, None);
        ui.text.set_text_color(DEFAULT_TEXT_COLOR);
    }

    /// Opens the player popup for `client_id` at the mouse.
    fn open_player_popup(
        &self,
        ui: &mut UiCtx<'_>,
        ctx: &Ctx<'_>,
        client_id: i32,
        is_spectating: bool,
        local_height: f32,
        other_height: f32,
    ) {
        let mut popup = self.popup.borrow_mut();
        popup.client_id = client_id;
        popup.is_local = ctx.gs.local_ids[0] == client_id
            || (ctx.client.dummy_connected() && ctx.gs.local_ids[1] == client_id);
        popup.is_spectating = is_spectating;
        let height = if popup.is_local {
            local_height
        } else {
            other_height
        };
        let id = popup.id;
        drop(popup);
        let (mx, my) = (ui.mouse_x(), ui.mouse_y());
        ui.do_popup_menu(
            id,
            mx,
            my,
            POPUP_WIDTH,
            height,
            self.popup.clone(),
            PopupMenuProperties::default(),
        );
    }

    fn popup_open_for(&self, ui: &UiCtx<'_>, client_id: i32) -> bool {
        let popup = self.popup.borrow();
        ui.is_popup_open_id(popup.id) && popup.client_id == client_id
    }

    /// `RenderSpectators`.
    fn render_spectators(&mut self, ui: &mut UiCtx<'_>, ctx: &Ctx<'_>, spectators: UiRect) {
        spectators.draw(ui.gfx, BACKGROUND_COLOR, Corners::ALL, ROUNDING);
        const SPECTATOR_CUT: f32 = 5.0;
        let spectators = spectators.margin(SPECTATOR_CUT);

        let mut cursor = TextCursor::default();
        cursor.set_position(GVec2::new(spectators.x, spectators.y));
        cursor.font_size = 11.0;
        cursor.line_width = spectators.w;
        cursor.max_lines = (spectators.h / cursor.font_size) as i32;

        let infos = ctx.gs.snap.info_by_name;
        let mut remaining_spectators = infos
            .iter()
            .flatten()
            .filter(|i| i.team == TEAM_SPECTATORS)
            .count() as i32;

        ui.text
            .text_ex(ui.gfx, &mut cursor, &localize("Spectators"), None);

        if remaining_spectators > 0 {
            ui.text.text_ex(ui.gfx, &mut cursor, ": ", None);
        }

        let mut comma_needed = false;
        for info in infos.iter().flatten() {
            if info.team != TEAM_SPECTATORS {
                continue;
            }

            if comma_needed {
                ui.text.text_ex(ui.gfx, &mut cursor, ", ", None);
            }

            if cursor.line_count == cursor.max_lines && remaining_spectators >= 2 {
                // This is less expensive than checking with a separate invisible
                // text cursor though we waste some space at the end of the line.
                let s = localize_ctx("%d others…", "Spectators").replacen(
                    "%d",
                    &remaining_spectators.to_string(),
                    1,
                );
                ui.text.text_ex(ui.gfx, &mut cursor, &s, None);
                break;
            }

            let margin = 1.0;
            let mut spectator_rect = UiRect::new(cursor.x - margin, cursor.y, 0.0, 0.0);
            let mut spectator_rect_line_break = UiRect::new(0.0, 0.0, 0.0, 0.0);

            if self.mouse_unlocked {
                // measure the entry's extent without rendering, so the highlight can be drawn behind the text
                let mut measure_cursor = cursor.clone();
                measure_cursor.flags &= !TEXTFLAG_RENDER;
                Self::render_spectator_entry_text(ui, ctx, &mut measure_cursor, info.client_id);

                let mut line_break_detected = false;
                spectator_rect.h = cursor.font_size;

                // detect line breaks
                if measure_cursor.y != spectator_rect.y {
                    line_break_detected = true;
                    spectator_rect_line_break.x = spectators.x - SPECTATOR_CUT;
                    spectator_rect_line_break.y = measure_cursor.y;
                    spectator_rect_line_break.h = cursor.font_size;
                    spectator_rect_line_break.w =
                        measure_cursor.x - spectators.x + SPECTATOR_CUT + 2.0 * margin;

                    spectator_rect.w =
                        spectators.x + spectators.w + SPECTATOR_CUT - spectator_rect.x;
                } else {
                    spectator_rect.w = measure_cursor.x - spectator_rect.x + 2.0 * margin;
                }

                let player = &self.players[info.client_id as usize];
                let mut button_result = ui.do_button_logic(
                    player.player_button_id.id(),
                    0,
                    &spectator_rect,
                    BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT,
                );

                if line_break_detected && button_result == 0 {
                    button_result = ui.do_button_logic(
                        player.spectator_second_line_button_id.id(),
                        0,
                        &spectator_rect_line_break,
                        BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT,
                    );
                }
                if button_result != 0 {
                    self.open_player_popup(ui, ctx, info.client_id, true, 30.0, 60.0);
                }

                let player = &self.players[info.client_id as usize];
                if ui.hot_item() == Some(player.player_button_id.id())
                    || ui.hot_item() == Some(player.spectator_second_line_button_id.id())
                    || self.popup_open_for(ui, info.client_id)
                {
                    // draw the highlight behind the text
                    if !line_break_detected {
                        spectator_rect.draw(
                            ui.gfx,
                            DEFAULT_TEXT_SELECTION_COLOR,
                            Corners::ALL,
                            2.5,
                        );
                    } else {
                        spectator_rect.draw(ui.gfx, DEFAULT_TEXT_SELECTION_COLOR, Corners::L, 2.5);
                        spectator_rect_line_break.draw(
                            ui.gfx,
                            DEFAULT_TEXT_SELECTION_COLOR,
                            Corners::R,
                            2.5,
                        );
                    }
                }
            }

            // render the entry's text on top of the highlight
            Self::render_spectator_entry_text(ui, ctx, &mut cursor, info.client_id);

            comma_needed = true;
            remaining_spectators -= 1;
        }
    }

    /// `RenderScoreboard`.
    #[allow(clippy::too_many_arguments)]
    fn render_scoreboard(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        scoreboard: UiRect,
        team: i32,
        count_start: i32,
        count_end: i32,
        state: &mut RenderState,
        num_players_for_size: i32,
    ) {
        assert!(team == TEAM_RED || team == TEAM_BLUE, "Team invalid");

        let game_info_obj = ctx.gs.snap.game_info_obj;
        let game_data_obj = ctx.gs.snap.game_data_obj;
        let time_score = ctx.gs.game_info.time_score;
        let millisecond_score = ctx.gs.received_ddnet_player_finish_times;
        let true_milliseconds = ctx.gs.received_ddnet_player_finish_times_millis;
        let num_players = if num_players_for_size >= 0 {
            num_players_for_size
        } else {
            count_end - count_start
        };
        let low_scoreboard_width = scoreboard.w < 350.0;

        let race7 = ctx.client.is_sixup()
            && game_info_obj.is_some_and(|g| g.game_flags & game7::GAMEFLAG_RACE != 0);

        let use_time = race7 || time_score || millisecond_score;

        // calculate measurements
        let (line_height, tee_size_mod, spacing, round_radius, font_size) = if num_players <= 8 {
            (30.0, 0.5, 8.0, 5.0, 12.0)
        } else if num_players <= 12 {
            (25.0, 0.45, 2.5, 5.0, 12.0)
        } else if num_players <= 16 {
            (20.0, 0.4, 0.0, 2.5, 12.0)
        } else if num_players <= 24 {
            (13.5, 0.3, 0.0, 2.5, 10.0)
        } else if num_players <= 32 {
            (10.0, 0.2, 0.0, 2.5, 8.0)
        } else if low_scoreboard_width && num_players <= 48 {
            (7.5, 0.125, 0.0, 1.0, 7.0)
        } else {
            (5.0, 0.1, 0.0, 1.0, 5.0)
        };

        let score_offset = scoreboard.x + MARGIN;
        let score_length = ui.text.text_width(
            ui.gfx,
            font_size,
            if use_time { TIME_WIDTH_TEXT } else { "99999" },
            None,
            -1.0,
            0,
        );
        let tee_offset = score_offset + score_length + MARGIN;
        let tee_length = 60.0 * tee_size_mod;
        let name_offset = tee_offset + tee_length;
        let country_flag_size = tee_size_mod * 5.0;
        let country_length = (line_height - spacing - country_flag_size) * 2.0;
        const PING_LENGTH: f32 = 27.5;
        let ping_offset = scoreboard.x + scoreboard.w - PING_LENGTH - MARGIN;
        let country_offset = ping_offset - country_length;

        let mut name_length = (if low_scoreboard_width { 90.0 } else { 150.0 }) - tee_length;
        let min_middle_gap = 5.0; // 2.5 before and after clan
        let available_middle = country_offset - name_offset;
        if name_length + min_middle_gap > available_middle {
            let shrinkable = available_middle - min_middle_gap;
            name_length = (shrinkable * 0.7f32).max(0.0);
        }

        let clan_offset = name_offset + name_length + 2.5;
        let clan_length = (country_offset - clan_offset - 2.5f32).max(0.0);

        // render headlines
        const HEADLINE_FONTSIZE: f32 = 11.0;
        let (headline, mut scoreboard) = scoreboard.h_split_top(HEADLINE_FONTSIZE * 2.0);
        let headline_y = headline.y + headline.h / 2.0 - HEADLINE_FONTSIZE / 2.0;
        let headline_color = DEFAULT_TEXT_COLOR;
        let score_title = if use_time {
            localize("Time")
        } else {
            localize("Score")
        };
        self.headline_score.update(
            ui.gfx,
            ui.text,
            &score_title,
            HEADLINE_FONTSIZE,
            -1.0,
            TEXTFLAG_RENDER,
        );
        self.headline_name.update(
            ui.gfx,
            ui.text,
            &localize("Name"),
            HEADLINE_FONTSIZE,
            -1.0,
            TEXTFLAG_RENDER,
        );
        self.headline_clan.update(
            ui.gfx,
            ui.text,
            &localize("Clan"),
            HEADLINE_FONTSIZE,
            -1.0,
            TEXTFLAG_RENDER,
        );
        self.headline_ping.update(
            ui.gfx,
            ui.text,
            &localize("Ping"),
            HEADLINE_FONTSIZE,
            -1.0,
            TEXTFLAG_RENDER,
        );
        let v = |x: f32, y: f32| GVec2::new(x, y);
        self.headline_score.render(
            ui.gfx,
            ui.text,
            v(
                score_offset + score_length - self.headline_score.width(),
                headline_y,
            ),
            headline_color,
        );
        self.headline_name
            .render(ui.gfx, ui.text, v(name_offset, headline_y), headline_color);
        self.headline_clan.render(
            ui.gfx,
            ui.text,
            v(
                clan_offset + (clan_length - self.headline_clan.width()) / 2.0,
                headline_y,
            ),
            headline_color,
        );
        self.headline_ping.render(
            ui.gfx,
            ui.text,
            v(
                ping_offset + PING_LENGTH - self.headline_ping.width(),
                headline_y,
            ),
            headline_color,
        );

        // render player entries
        let mut count_rendered = 0;
        let mut prev_dd_team = -1;

        let max_team_size = max_team_size(ctx);
        let cfg_show_ids = ctx.config().cl_show_ids != 0;
        let cfg_authed_color = ctx.config().cl_authed_player_color as u32;
        let cfg_same_clan_color = ctx.config().cl_same_clan_color as u32;
        let cfg_enable_ping_color = ctx.config().cl_enable_ping_color != 0;
        let render_config = crate::components::map_layers::render_config(ctx);
        let infos = ctx.gs.snap.info_by_dd_team_score;

        'outer: for render_dead in 0..2 {
            for i in 0..MAX_CLIENTS {
                // make sure that we render the correct team
                let Some(info) = infos[i] else {
                    continue;
                };
                if info.team != team {
                    continue;
                }
                let cid = info.client_id as usize;
                let is_dead = ctx.gs.translation_context.clients[cid].player_flags7
                    & game7::PLAYERFLAG_DEAD
                    != 0;
                if render_dead == 0 && is_dead {
                    continue;
                }
                if render_dead != 0 && !is_dead {
                    continue;
                }
                let before = count_rendered;
                count_rendered += 1;
                if before < count_start {
                    continue;
                }

                let dd_team = ctx.gs.teams.team(info.client_id);
                let mut next_dd_team = 0;

                let mut text_color = DEFAULT_TEXT_COLOR;
                text_color.a = if render_dead != 0 { 0.5 } else { 1.0 };
                ui.text.set_text_color(text_color);

                for info_next in infos.iter().skip(i + 1).flatten() {
                    if info_next.team != team {
                        continue;
                    }
                    next_dd_team = ctx.gs.teams.team(info_next.client_id);
                    break;
                }

                if prev_dd_team == -1 {
                    for info_prev in infos[..i].iter().rev().flatten() {
                        if info_prev.team != team {
                            continue;
                        }
                        prev_dd_team = ctx.gs.teams.team(info_prev.client_id);
                        break;
                    }
                }

                let (row_and_spacing, rest) = scoreboard.h_split_top(line_height + spacing);
                scoreboard = rest;
                let (row, _) = row_and_spacing.h_split_top(line_height);
                let text_y = row.y + (row.h - font_size) / 2.0;

                // team background
                if dd_team != TEAM_FLOCK {
                    let c = get_dd_team_color(dd_team, 0.5);
                    let color = ColorRgba::new(c.x, c.y, c.z, 0.5);
                    let mut team_rect_corners = 0;
                    if prev_dd_team != dd_team {
                        team_rect_corners |= Corners::T;
                        state.team_start_x = row.x;
                        state.team_start_y = row.y;
                    }
                    if next_dd_team != dd_team {
                        team_rect_corners |= Corners::B;
                    }
                    row_and_spacing.draw(ui.gfx, color, team_rect_corners, round_radius);

                    state.current_dd_team_size += 1;

                    if next_dd_team != dd_team {
                        let team_font_size = font_size / 1.5;
                        let team_super = ctx.gs.teams.team_super();

                        if num_players > 8 {
                            let s = if dd_team == team_super {
                                localize("Super")
                            } else if state.current_dd_team_size <= 1 {
                                dd_team.to_string()
                            } else {
                                localize_ctx("%d\n(%d/%d)", "Team and size")
                                    .replacen("%d", &dd_team.to_string(), 1)
                                    .replacen("%d", &state.current_dd_team_size.to_string(), 1)
                                    .replacen("%d", &max_team_size.to_string(), 1)
                            };
                            ui.text.text(
                                ui.gfx,
                                state.team_start_x,
                                (state.team_start_y + row.h / 2.0 - team_font_size)
                                    .max(state.team_start_y + 1.5), /* padding top */
                                team_font_size,
                                &s,
                                -1.0,
                            );
                        } else {
                            let s = if dd_team == team_super {
                                localize("Super")
                            } else if state.current_dd_team_size > 1 {
                                localize("Team %d (%d/%d)")
                                    .replacen("%d", &dd_team.to_string(), 1)
                                    .replacen("%d", &state.current_dd_team_size.to_string(), 1)
                                    .replacen("%d", &max_team_size.to_string(), 1)
                            } else {
                                localize("Team %d").replacen("%d", &dd_team.to_string(), 1)
                            };
                            let w = ui
                                .text
                                .text_width(ui.gfx, team_font_size, &s, None, -1.0, 0);
                            ui.text.text(
                                ui.gfx,
                                row.x + row.w / 2.0 - w / 2.0 + 5.0,
                                row.y + row.h,
                                team_font_size,
                                &s,
                                -1.0,
                            );
                        }

                        state.current_dd_team_size = 0;
                    }
                }
                prev_dd_team = dd_team;

                // background so it's easy to find the local player or the followed one in spectator mode
                let spec = &ctx.gs.snap.spec_info;
                if (!spec.active && info.local != 0)
                    || (spec.spectator_id == SPEC_FREEVIEW && info.local != 0)
                    || (spec.active && info.client_id == spec.spectator_id)
                {
                    row.draw(
                        ui.gfx,
                        ColorRgba::new(1.0, 1.0, 1.0, 0.25),
                        Corners::ALL,
                        round_radius,
                    );
                }

                if self.mouse_unlocked {
                    let button_result = ui.do_button_logic(
                        self.players[cid].player_button_id.id(),
                        0,
                        &row,
                        BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT,
                    );
                    if button_result != 0 {
                        self.open_player_popup(ui, ctx, info.client_id, false, 58.5, 87.5);
                    }

                    let player = &self.players[cid];
                    if ui.hot_item() == Some(player.player_button_id.id())
                        || ui.hot_item() == Some(player.time_tooltip_id.id())
                        || self.popup_open_for(ui, info.client_id)
                    {
                        row.draw(
                            ui.gfx,
                            ColorRgba::new(0.7, 0.7, 0.7, 0.7),
                            Corners::ALL,
                            round_radius,
                        );
                    }
                }

                // score
                let score_position = UiRect::new(score_offset, row.y, score_length, row.h);

                let mouse_unlocked = self.mouse_unlocked;
                let do_millisecond_tooltip =
                    |ui: &mut UiCtx<'_>,
                     player: &mut PlayerElement,
                     rect: &UiRect,
                     time_in_millis: i64,
                     width_hint: f32| {
                        if mouse_unlocked && rect.inside(ui.mouse_pos()) {
                            ui.set_hot_item(Some(player.time_tooltip_id.id()));
                            player.time_tooltip =
                                str_time(time_in_millis / 10, TimeFormat::HoursCentisecs);
                            ui.do_tooltip_ex(Tooltip {
                                id: player.time_tooltip_id.id(),
                                rect: *rect,
                                text: player.time_tooltip.clone(),
                                width_hint: width_hint * 1.5,
                                font_size,
                                truncated: true,
                                on_screen: false,
                            });
                        }
                    };
                const SECONDS_PER_HOUR: i32 = 60 * 60;

                let client_data = &ctx.gs.clients[cid];
                let player = &mut self.players[cid];
                if race7 {
                    ui.render_time(
                        score_position,
                        font_size,
                        info.score / 1000,
                        info.score == FINISH_TIME7_NOT_FINISHED,
                        info.score % 1000,
                        true,
                        &mut player.score,
                        &mut player.score_millis,
                        text_color,
                    );
                    if info.score / 1000 >= SECONDS_PER_HOUR {
                        let w = player.score.width();
                        let millis = ((info.score as f32 / 1000.0) as f64 * 1000.0).round() as i64;
                        do_millisecond_tooltip(ui, player, &score_position, millis, w);
                    }
                } else if millisecond_score {
                    ui.render_time(
                        score_position,
                        font_size,
                        client_data.finish_time_seconds,
                        client_data.finish_time_seconds
                            == renet_protocol::system::finish_time::NOT_FINISHED_MILLIS,
                        client_data.finish_time_millis,
                        true_milliseconds,
                        &mut player.score,
                        &mut player.score_millis,
                        text_color,
                    );
                    if client_data.finish_time_seconds >= SECONDS_PER_HOUR {
                        let w = player.score.width();
                        let millis = client_data.finish_time_seconds as i64 * 1000
                            + client_data.finish_time_millis as i64;
                        do_millisecond_tooltip(ui, player, &score_position, millis, w);
                    }
                } else if time_score {
                    ui.render_time(
                        score_position,
                        font_size,
                        info.score,
                        info.score == renet_protocol::system::finish_time::NOT_FINISHED_TIMESCORE,
                        -1,
                        false,
                        &mut player.score,
                        &mut player.score_millis,
                        text_color,
                    );
                } else {
                    let s = info.score.clamp(-999, 99999).to_string();
                    player
                        .score
                        .update(ui.gfx, ui.text, &s, font_size, -1.0, TEXTFLAG_RENDER);
                    player.score.render(
                        ui.gfx,
                        ui.text,
                        v(score_offset + score_length - player.score.width(), text_y),
                        text_color,
                    );
                }

                // CTF flag
                if let (Some(gi), Some(gd)) = (game_info_obj, game_data_obj) {
                    if gi.game_flags & GAMEFLAG_FLAGS != 0
                        && (gd.flag_carrier_red == info.client_id
                            || gd.flag_carrier_blue == info.client_id)
                    {
                        ui.gfx
                            .texture_set(if gd.flag_carrier_blue == info.client_id {
                                ctx.gs.game_skin.sprite_flag_blue
                            } else {
                                ctx.gs.game_skin.sprite_flag_red
                            });
                        ui.gfx.quads_begin();
                        ui.gfx.quads_set_subset(1.0, 0.0, 0.0, 1.0);
                        ui.gfx.quads_draw_tl(&[QuadItem::new(
                            tee_offset,
                            row.y - 2.5 - spacing / 2.0,
                            row.h / 2.0,
                            row.h,
                        )]);
                        ui.gfx.quads_end();
                    }
                }

                // skin
                if render_dead != 0 {
                    ui.gfx.texture_set(self.dead_tee_texture);
                    ui.gfx.quads_begin();
                    if is_team_play(ctx.gs) {
                        ui.gfx
                            .set_color(crate::components::skins7::Skins7::get_team_color(
                                true,
                                0,
                                client_data.team,
                                game7::SKINPART_BODY,
                            ));
                    }
                    let size = client_data.render_info.size * tee_size_mod;
                    ui.gfx
                        .quads_draw_tl(&[QuadItem::new(tee_offset, row.y, size, size)]);
                    ui.gfx.quads_end();
                } else {
                    let mut tee_info = client_data.render_info.clone();
                    crate::gameclient::apply_identity_hide_tee(ctx, info.client_id, &mut tee_info);
                    tee_info.size *= tee_size_mod;
                    {
                        let rt = ctx.media.render_tools.borrow();
                        let rt = rt.as_ref().expect("render tools not initialized");
                        rt.render_idle_tee_at_center(
                            ui.gfx,
                            &render_config,
                            &tee_info,
                            GVec2::new(tee_offset + tee_length / 2.0, row.y + row.h / 2.0),
                            EMOTE_NORMAL,
                            GVec2::new(1.0, 0.0),
                            1.0,
                        );
                    }

                    if self.mouse_unlocked {
                        let skin_rect = UiRect::new(tee_offset, row.y, tee_length, row.h);
                        let id = self.players[cid].player_button_id.id();
                        let tip_skin = if ctx.gs.extented.identity_hide != 0
                            && ctx.gs.extented.identity_hide_skin != 0
                            && crate::gameclient::is_identity_hidden_client(ctx, info.client_id)
                        {
                            "default"
                        } else {
                            &client_data.skin_name
                        };
                        ui.do_tooltip(id, &skin_rect, tip_skin, -1.0);
                    }
                }

                let hide_client = crate::gameclient::is_identity_hidden_client(ctx, info.client_id);
                let hide_extras = hide_client && ctx.gs.extented.identity_hide_extras != 0;
                let masked_client_name =
                    crate::gameclient::mask_identity_str(ctx, &client_data.name);

                let player = &mut self.players[cid];
                let prev_sig = player.last_gradient_sig;

                // name
                {
                    let id_prefix = if cfg_show_ids {
                        format_client_id(
                            ctx.gs.snap.highest_client_id,
                            info.client_id,
                            ClientIdFormat::IndentAuto,
                        )
                    } else {
                        String::new()
                    };
                    let name = if cfg_show_ids {
                        format!("{id_prefix}{masked_client_name}")
                    } else {
                        masked_client_name.clone()
                    };
                    let show_muted =
                        ctx.gs.extented.scoreboard_show_muted != 0 && client_data.chat_ignore;
                    let muted_icon_size = font_size * 0.9;
                    let (muted_icon_w, eff_name_len) = if show_muted {
                        ui.text.set_font_preset(FontPreset::IconFont);
                        let icon_w = ui.text.text_width(
                            ui.gfx,
                            muted_icon_size,
                            font_icon::COMMENT_SLASH,
                            None,
                            -1.0,
                            0,
                        );
                        ui.text.set_font_preset(FontPreset::DefaultFont);
                        (icon_w, (name_length - icon_w - 2.5).max(0.0))
                    } else {
                        (0.0, name_length)
                    };
                    let (skin_body, skin_feet) =
                        crate::gameclient::client_skin_gradient_colors(ctx.gs, cid);
                    let grad_sig = crate::gameclient::gradient_sig(
                        &ctx.gs.extented,
                        skin_body,
                        skin_feet,
                    );
                    let name_grad = crate::gameclient::gradient_splits_for_client(
                        ctx,
                        info.client_id,
                        &masked_client_name,
                        false,
                    );
                    let (name_splits, name_force) = if let Some((mut splits, phase)) = name_grad {
                        if !id_prefix.is_empty() {
                            let shift = id_prefix.len() as i32;
                            for sp in &mut splits {
                                sp.char_index += shift;
                            }
                            splits.insert(
                                0,
                                renet_text::TextColorSplit::new(0, shift, text_color),
                            );
                        }
                        let force = prev_sig != grad_sig
                            || renet_extented::phase_changed_enough(
                                player.last_name_gradient_phase,
                                phase,
                                ctx.gs.extented.nameplate_gradient_animate_speed,
                            );
                        player.last_name_gradient_phase = phase;
                        (splits, force)
                    } else {
                        player.last_name_gradient_phase = -1.0;
                        (Vec::new(), false)
                    };
                    player.name.update_with_splits(
                        ui.gfx,
                        ui.text,
                        &name,
                        font_size,
                        eff_name_len,
                        TEXTFLAG_RENDER | TEXTFLAG_ELLIPSIS_AT_END,
                        &name_splits,
                        name_force,
                    );

                    let mut name_color = if !name_splits.is_empty() {
                        ColorRgba::new(1.0, 1.0, 1.0, text_color.a)
                    } else {
                        text_color
                    };
                    if name_splits.is_empty() && client_data.auth_level != 0 {
                        name_color = hsl(cfg_authed_color);
                    }
                    player
                        .name
                        .render(ui.gfx, ui.text, v(name_offset, text_y), name_color);

                    let mut extra_x = name_offset + player.name.width();
                    if show_muted {
                        ui.text.set_font_preset(FontPreset::IconFont);
                        ui.text
                            .set_text_color(ColorRgba::new(1.0, 0.25, 0.25, text_color.a));
                        ui.text.text(
                            ui.gfx,
                            extra_x + 2.5,
                            text_y + (font_size - muted_icon_size) * 0.5,
                            muted_icon_size,
                            font_icon::COMMENT_SLASH,
                            -1.0,
                        );
                        ui.text.set_text_color(DEFAULT_TEXT_COLOR);
                        ui.text.set_font_preset(FontPreset::DefaultFont);
                        extra_x += 2.5 + muted_icon_w;
                    }

                    // ready / watching
                    if ctx.client.is_sixup()
                        && ctx.gs.translation_context.clients[cid].player_flags7
                            & game7::PLAYERFLAG_READY
                            != 0
                    {
                        player.ready_mark.update(
                            ui.gfx,
                            ui.text,
                            "✓",
                            font_size,
                            -1.0,
                            TEXTFLAG_RENDER,
                        );
                        player.ready_mark.render(
                            ui.gfx,
                            ui.text,
                            v(extra_x, text_y),
                            ColorRgba::new(0.1, 1.0, 0.1, text_color.a),
                        );
                    }
                }

                // clan
                if !hide_extras {
                    let mut clan_color = text_color;
                    let local = ctx.gs.local_ids[ctx.dummy()];
                    if local >= 0 && client_data.clan == ctx.gs.clients[local as usize].clan {
                        clan_color = hsl(cfg_same_clan_color);
                    }
                    let (skin_body, skin_feet) =
                        crate::gameclient::client_skin_gradient_colors(ctx.gs, cid);
                    let grad_sig = crate::gameclient::gradient_sig(
                        &ctx.gs.extented,
                        skin_body,
                        skin_feet,
                    );
                    let clan_grad = crate::gameclient::gradient_splits_for_client(
                        ctx,
                        info.client_id,
                        &client_data.clan,
                        true,
                    );
                    let (clan_splits, clan_force) = if let Some((splits, phase)) = clan_grad {
                        let force = prev_sig != grad_sig
                            || renet_extented::phase_changed_enough(
                                player.last_clan_gradient_phase,
                                phase,
                                ctx.gs.extented.nameplate_gradient_animate_speed,
                            );
                        player.last_clan_gradient_phase = phase;
                        clan_color = ColorRgba::new(1.0, 1.0, 1.0, text_color.a);
                        (splits, force)
                    } else {
                        player.last_clan_gradient_phase = -1.0;
                        (Vec::new(), false)
                    };
                    player.last_gradient_sig = grad_sig;
                    player.clan.update_with_splits(
                        ui.gfx,
                        ui.text,
                        &client_data.clan,
                        font_size,
                        clan_length,
                        TEXTFLAG_RENDER | TEXTFLAG_ELLIPSIS_AT_END,
                        &clan_splits,
                        clan_force,
                    );
                    player.clan.render(
                        ui.gfx,
                        ui.text,
                        v(
                            clan_offset
                                + (clan_length - player.clan.width().min(clan_length)) / 2.0,
                            text_y,
                        ),
                        clan_color,
                    );
                }

                // country flag
                if !hide_extras {
                    ctx.comps.country_flags().render(
                        ui.gfx,
                        client_data.country,
                        ColorRgba::new(1.0, 1.0, 1.0, 0.5),
                        country_offset,
                        row.y + (spacing + country_flag_size) / 2.0,
                        country_length,
                        row.h - spacing - country_flag_size,
                    );
                }

                // ping
                let ping_color = if cfg_enable_ping_color {
                    get_ping_text_color(info.latency)
                } else {
                    DEFAULT_TEXT_COLOR
                };
                let s = info.latency.clamp(0, 999).to_string();
                let player = &mut self.players[cid];
                player
                    .ping
                    .update(ui.gfx, ui.text, &s, font_size, -1.0, TEXTFLAG_RENDER);
                player.ping.render(
                    ui.gfx,
                    ui.text,
                    v(ping_offset + PING_LENGTH - player.ping.width(), text_y),
                    ping_color,
                );
                ui.text.set_text_color(DEFAULT_TEXT_COLOR);

                if count_rendered == count_end {
                    break 'outer;
                }
            }
        }
    }

    /// `RenderMouseHint`.
    fn render_mouse_hint(
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        mouse_hint: UiRect,
        mouse_unlocked: bool,
    ) {
        const FONT_SIZE: f32 = 11.0;
        const PILL_PADDING_X: f32 = 8.0;
        const PILL_PADDING_Y: f32 = 5.0;
        const TEXT_KEYCAP_GAP: f32 = 5.0;
        const KEYCAP_PADDING_X: f32 = 4.0;
        const KEYCAP_PADDING_Y: f32 = 2.0;
        const KEYCAP_RADIUS: f32 = 3.5;

        let key = ctx
            .comps
            .binds()
            .shared
            .borrow()
            .get_key("toggle_scoreboard_cursor", 64);

        let hint = if key.is_empty() {
            localize("not bound")
        } else if mouse_unlocked {
            localize("Hide cursor")
        } else {
            localize("Show cursor")
        };

        let has_keycap = !key.is_empty();
        let chip_text = if has_keycap {
            key.as_str()
        } else {
            "toggle_scoreboard_cursor"
        };
        let text_width = ui.text.text_width(ui.gfx, FONT_SIZE, &hint, None, -1.0, 0);
        let chip_width = ui
            .text
            .text_width(ui.gfx, FONT_SIZE, chip_text, None, -1.0, 0)
            + 2.0 * KEYCAP_PADDING_X;
        let content_width = chip_width + TEXT_KEYCAP_GAP + text_width;
        let pill_height = FONT_SIZE + 2.0 * PILL_PADDING_Y;
        let pill_width = (content_width + 2.0 * PILL_PADDING_X).min(mouse_hint.w);

        // content-sized pill, top center in the available space
        let pill = UiRect::new(
            mouse_hint.x + (mouse_hint.w - pill_width) / 2.0,
            mouse_hint.y,
            pill_width,
            pill_height,
        );
        pill.draw(ui.gfx, BACKGROUND_COLOR, Corners::ALL, ROUNDING);

        let mut content = pill;
        content.x += (pill.w - content_width) / 2.0;
        content.w = content_width;

        let (label, chip);
        if has_keycap {
            // key behind the text: "Show cursor [key]"
            let (l, c) = content.v_split_left(text_width);
            let (_, c) = c.v_split_left(TEXT_KEYCAP_GAP);
            let (ch, _) = c.v_split_left(chip_width);
            label = l;
            chip = ch;
        } else {
            // bind name in front of the text: "[bind name] not bound"
            let (ch, c) = content.v_split_left(chip_width);
            let (_, c) = c.v_split_left(TEXT_KEYCAP_GAP);
            chip = ch;
            label = c;
        }

        // floating chip, vertically centered in the pill
        let chip = chip.h_margin((chip.h - (FONT_SIZE + 2.0 * KEYCAP_PADDING_Y)) / 2.0);
        chip.draw(
            ui.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.15),
            Corners::ALL,
            KEYCAP_RADIUS,
        );

        ui.label(&label, &hint, FONT_SIZE, TEXTALIGN_ML);
        ui.label(&chip, chip_text, FONT_SIZE, TEXTALIGN_MC);
    }

    /// `RenderRecordingNotification`.
    fn render_recording_notification(ui: &mut UiCtx<'_>, ctx: &Ctx<'_>, x: f32) {
        use renet_client::client::{
            RECORDER_AUTO, RECORDER_MANUAL, RECORDER_RACE, RECORDER_REPLAYS,
        };
        let mut buf = String::new();

        let mut append_recorder_info = |recorder: usize, name: &str| {
            let r = ctx.client.demo_recorder(recorder);
            if r.is_recording() {
                let time = str_time(r.length() as i64 * 100, TimeFormat::Hours);
                buf.push_str(name);
                buf.push(' ');
                buf.push_str(&time);
                buf.push_str("  ");
            }
        };

        append_recorder_info(RECORDER_MANUAL, &localize("Manual"));
        append_recorder_info(RECORDER_RACE, &localize("Race"));
        append_recorder_info(RECORDER_AUTO, &localize("Auto"));
        append_recorder_info(RECORDER_REPLAYS, &localize("Replay"));

        if buf.is_empty() {
            return;
        }

        const FONT_SIZE: f32 = 10.0;
        const CIRCLE_SIZE: f32 = 10.0;
        const GAP: f32 = 5.0;

        let w = ui.text.text_width(ui.gfx, FONT_SIZE, &buf, None, -1.0, 0) + 30.0;
        let rect = UiRect::new(x, 0.0, w, 25.0);
        rect.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.4),
            Corners::B,
            ROUNDING,
        );
        let (_, rect) = rect.v_split_left(CIRCLE_SIZE);
        let (rect, _) = rect.v_split_right(GAP);

        let (circle, rect) = rect.v_split_left(CIRCLE_SIZE);
        let circle = circle.h_margin((circle.h - circle.w) / 2.0);
        circle.draw(
            ui.gfx,
            ColorRgba::new(1.0, 0.0, 0.0, 1.0),
            Corners::ALL,
            circle.h / 2.0,
        );

        let (_, rect) = rect.v_split_left(GAP);
        ui.label(&rect, &buf, FONT_SIZE, TEXTALIGN_ML);
    }

    /// Copies the client data the player popup shows.
    fn update_popup_data(&self, ctx: &Ctx<'_>) {
        let mut popup = self.popup.borrow_mut();
        let id = popup.client_id;
        if !(0..MAX_CLIENTS as i32).contains(&id) {
            return;
        }
        let c = &ctx.gs.clients[id as usize];
        popup.client_active = c.active;
        popup.name = c.name.clone();
        popup.friend = c.friend;
        popup.chat_ignore = c.chat_ignore;
        popup.emoticon_ignore = c.emoticon_ignore;
        let spec = &ctx.gs.snap.spec_info;
        popup.spectating_this = spec.active && spec.spectator_id == id;
    }

    /// Applies what was pressed in the player popup this frame.
    fn apply_popup_actions(&self, ctx: &mut Ctx<'_>) {
        let (actions, client_id) = {
            let mut popup = self.popup.borrow_mut();
            (std::mem::take(&mut popup.actions), popup.client_id)
        };
        for action in actions {
            let cid = client_id as usize;
            match action {
                PopupAction::ToggleFriend => {
                    let name = crate::gameclient::mask_identity_str(ctx, &ctx.gs.clients[cid].name);
                    let clan = ctx.gs.clients[cid].clan.clone();
                    let ignore_clan = ctx.config().cl_friends_ignore_clan != 0;
                    let friends = ctx.client.friends.clone();
                    if ctx.gs.clients[cid].friend {
                        friends
                            .borrow_mut()
                            .remove_friend(&name, &clan, ignore_clan);
                    } else {
                        friends.borrow_mut().add_friend(&name, &clan, ignore_clan);
                    }
                }
                PopupAction::ToggleMute => {
                    ctx.gs.clients[cid].chat_ignore ^= true;
                }
                PopupAction::ToggleEmoticonMute => {
                    ctx.gs.clients[cid].emoticon_ignore ^= true;
                }
                PopupAction::Spectate => {
                    let spec = ctx.gs.snap.spec_info;
                    let is_spectating = spec.active && spec.spectator_id == client_id;
                    if is_spectating {
                        crate::components::spectator::spectate(ctx, SPEC_FREEVIEW);
                        ctx.client.console.execute_line(
                            "say /spec",
                            renet_console::console::CLIENT_ID_UNSPECIFIED,
                            true,
                        );
                        ctx.run_pending();
                    } else if spec.active {
                        crate::components::spectator::spectate(ctx, client_id);
                    } else {
                        // escape the name
                        let prefix = "say /spec \"";
                        let buf_size = 2 * renet_protocol::system::MAX_NAME_LENGTH as usize + 32;
                        let escaped = renet_console::cstr::escape(
                            ctx.gs.clients[cid].name.as_bytes(),
                            buf_size - prefix.len(),
                        );
                        let mut command = prefix.to_owned();
                        command.push_str(&String::from_utf8_lossy(&escaped));
                        command.push('"');
                        ctx.client.console.execute_line(
                            &command,
                            renet_console::console::CLIENT_ID_UNSPECIFIED,
                            true,
                        );
                        ctx.run_pending();
                    }
                }
            }
        }
    }

    fn render(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>) {
        let menus_or_chat = ctx.comps.menus().is_active() || ctx.comps.chat().is_active();
        if !menus_or_chat {
            ui.start_check();
            ui.update();
        }

        const TITLE_HEIGHT: f32 = 30.0;
        const SCOREBOARD_SMALL_WIDTH: f32 = 375.0 + 10.0;
        const SCOREBOARD_SPACING: f32 = 5.0;

        let screen = ui.screen();
        ui.map_screen();

        let game_info_obj = ctx.gs.snap.game_info_obj;
        let teams = is_team_play(ctx.gs);
        let team_size = ctx.gs.snap.team_size;
        let num_players = if teams {
            team_size[TEAM_RED as usize].max(team_size[TEAM_BLUE as usize])
        } else {
            team_size[TEAM_RED as usize]
        };

        let scoreboard_width = if !teams && num_players <= 16 {
            SCOREBOARD_SMALL_WIDTH
        } else {
            750.0
        };

        let scoreboard = UiRect::new(
            (screen.w - scoreboard_width) / 2.0,
            75.0,
            scoreboard_width,
            355.0 + TITLE_HEIGHT,
        );
        let mut render_state = RenderState::default();

        if teams {
            let red_team_name = Self::get_team_name(ctx, TEAM_RED);
            let blue_team_name = Self::get_team_name(ctx, TEAM_BLUE);

            // Game over title
            let game_data_obj = ctx.gs.snap.game_data_obj;
            if let (Some(gi), Some(gd)) = (game_info_obj, game_data_obj) {
                if gi.game_state_flags & GAMESTATEFLAG_GAMEOVER != 0 {
                    let title = if gd.teamscore_red > gd.teamscore_blue {
                        ui.text.set_text_color(TEAM_RED_TITLE_COLOR);
                        match &red_team_name {
                            None => localize("Red team wins!"),
                            Some(n) => localize("%s wins!").replacen("%s", n, 1),
                        }
                    } else if gd.teamscore_blue > gd.teamscore_red {
                        ui.text.set_text_color(TEAM_BLUE_TITLE_COLOR);
                        match &blue_team_name {
                            None => localize("Blue team wins!"),
                            Some(n) => localize("%s wins!").replacen("%s", n, 1),
                        }
                    } else {
                        ui.text
                            .set_text_color(ColorRgba::new(0.91, 0.78, 0.33, 1.0));
                        localize("Draw!")
                    };

                    let title_font_size = 36.0;
                    let game_over_title = UiRect::new(
                        scoreboard.x,
                        scoreboard.y - title_font_size - 6.0,
                        scoreboard.w,
                        title_font_size,
                    );
                    ui.label(&game_over_title, &title, title_font_size, TEXTALIGN_MC);
                    ui.text.set_text_color(DEFAULT_TEXT_COLOR);
                }
            }

            let (red_scoreboard, blue_scoreboard) = scoreboard.v_split_mid(ROUNDING);
            let (red_title, red_scoreboard) = red_scoreboard.h_split_top(TITLE_HEIGHT);
            let (blue_title, blue_scoreboard) = blue_scoreboard.h_split_top(TITLE_HEIGHT);

            red_title.draw(
                ui.gfx,
                with_alpha(TEAM_RED_TITLE_COLOR, 0.5),
                Corners::T,
                ROUNDING,
            );
            blue_title.draw(
                ui.gfx,
                with_alpha(TEAM_BLUE_TITLE_COLOR, 0.5),
                Corners::T,
                ROUNDING,
            );
            red_scoreboard.draw(ui.gfx, BACKGROUND_COLOR, Corners::B, ROUNDING);
            blue_scoreboard.draw(ui.gfx, BACKGROUND_COLOR, Corners::B, ROUNDING);

            let red_title_text = red_team_name.unwrap_or_else(|| localize("Red team"));
            let blue_title_text = blue_team_name.unwrap_or_else(|| localize("Blue team"));
            self.render_title_bar(ui, ctx, red_title, TEAM_RED, &red_title_text);
            self.render_title_bar(ui, ctx, blue_title, TEAM_BLUE, &blue_title_text);

            let mut render_team_scoreboard =
                |this: &mut Self,
                 ui: &mut UiCtx<'_>,
                 ctx: &mut Ctx<'_>,
                 team_scoreboard: UiRect,
                 team: i32,
                 team_size: i32| {
                    if team_size <= 64 {
                        this.render_scoreboard(
                            ui,
                            ctx,
                            team_scoreboard,
                            team,
                            0,
                            team_size,
                            &mut render_state,
                            -1,
                        );
                    } else {
                        let first_column_size = 64;
                        let (left_column, right_column) = team_scoreboard.v_split_mid(2.5);

                        this.render_scoreboard(
                            ui,
                            ctx,
                            left_column,
                            team,
                            0,
                            first_column_size,
                            &mut render_state,
                            first_column_size,
                        );
                        this.render_scoreboard(
                            ui,
                            ctx,
                            right_column,
                            team,
                            first_column_size,
                            team_size,
                            &mut render_state,
                            first_column_size,
                        );
                    }
                };

            render_team_scoreboard(
                self,
                ui,
                ctx,
                red_scoreboard,
                TEAM_RED,
                team_size[TEAM_RED as usize],
            );
            render_team_scoreboard(
                self,
                ui,
                ctx,
                blue_scoreboard,
                TEAM_BLUE,
                team_size[TEAM_BLUE as usize],
            );
        } else {
            scoreboard.draw(ui.gfx, BACKGROUND_COLOR, Corners::ALL, ROUNDING);

            let title = if game_info_obj
                .is_some_and(|g| g.game_state_flags & GAMESTATEFLAG_GAMEOVER != 0)
            {
                localize("Game over")
            } else {
                ctx.client.map().base_name().to_owned()
            };

            let (title_rect, scoreboard) = scoreboard.h_split_top(TITLE_HEIGHT);
            self.render_title_bar(ui, ctx, title_rect, TEAM_GAME, &title);

            if num_players <= 16 {
                self.render_scoreboard(
                    ui,
                    ctx,
                    scoreboard,
                    TEAM_GAME,
                    0,
                    num_players,
                    &mut render_state,
                    -1,
                );
            } else if num_players <= 64 {
                let players_per_side = if num_players <= 24 {
                    12
                } else if num_players <= 32 {
                    16
                } else if num_players <= 48 {
                    24
                } else {
                    32
                };

                let (left_scoreboard, right_scoreboard) = scoreboard.v_split_mid(0.0);
                self.render_scoreboard(
                    ui,
                    ctx,
                    left_scoreboard,
                    TEAM_GAME,
                    0,
                    players_per_side,
                    &mut render_state,
                    -1,
                );
                self.render_scoreboard(
                    ui,
                    ctx,
                    right_scoreboard,
                    TEAM_GAME,
                    players_per_side,
                    2 * players_per_side,
                    &mut render_state,
                    -1,
                );
            } else {
                const NUM_COLUMNS: i32 = 3;
                let players_per_column = (128.0f32 / NUM_COLUMNS as f32).ceil() as i32;
                let mut remaining_scoreboard = scoreboard;
                for i in 0..NUM_COLUMNS {
                    let (column, rest) =
                        remaining_scoreboard.v_split_left(scoreboard.w / NUM_COLUMNS as f32);
                    remaining_scoreboard = rest;
                    self.render_scoreboard(
                        ui,
                        ctx,
                        column,
                        TEAM_GAME,
                        i * players_per_column,
                        (i + 1) * players_per_column,
                        &mut render_state,
                        -1,
                    );
                }
            }
        }

        let mut spectators = UiRect::new(
            (screen.w - SCOREBOARD_SMALL_WIDTH) / 2.0,
            scoreboard.y + scoreboard.h + SCOREBOARD_SPACING,
            SCOREBOARD_SMALL_WIDTH,
            100.0,
        );
        if let Some(gi) = game_info_obj {
            if gi.score_limit != 0
                || gi.time_limit != 0
                || (gi.round_num != 0 && gi.round_current != 0)
            {
                let (goals, rest) = spectators.h_split_top(25.0);
                let (_, rest) = rest.h_split_top(SCOREBOARD_SPACING);
                spectators = rest;
                Self::render_goals(ui, ctx, goals);
            }
        }
        self.render_spectators(ui, ctx, spectators);

        if !self.mouse_unlocked || ctx.gs.extented.scoreboard_always_cursor != 0 {
            const MOUSE_HINT_SIZE: f32 = 26.0;
            let mouse_hint = UiRect::new(
                spectators.x,
                spectators.y + spectators.h + SCOREBOARD_SPACING,
                SCOREBOARD_SMALL_WIDTH,
                MOUSE_HINT_SIZE,
            );
            Self::render_mouse_hint(ui, ctx, mouse_hint, self.mouse_unlocked);
        }

        Self::render_recording_notification(ui, ctx, (screen.w / 7.0) * 4.0 + 10.0);

        if !menus_or_chat {
            self.update_popup_data(ctx);
            ui.render_popup_menus();

            if self.mouse_unlocked && !cfg!(any(target_os = "android", target_os = "ios")) {
                let cursor = ctx
                    .gs
                    .image_textures
                    .get(renet_protocol::data::IMAGE_CURSOR as usize)
                    .copied()
                    .unwrap_or_default();
                let p = ui.mouse_pos();
                let rt = ctx.media.render_tools.borrow();
                let rt = rt.as_ref().expect("render tools not initialized");
                rt.render_cursor(ui.gfx, cursor, GVec2::new(p.x, p.y), 24.0);
            }

            ui.finish_check();
        }
    }
}

impl ActiveApi for Scoreboard {
    /// Only `m_Active`; the full `IsActive()` needs the game state, see
    /// [`is_active`].
    fn is_active(&self) -> bool {
        self.active
    }
}

impl Component for Scoreboard {
    crate::component_any!();

    fn on_console_init(&mut self, ctx: &mut Ctx<'_>) {
        ctx.register(
            "+scoreboard",
            "",
            CFGFLAG_CLIENT,
            "Show scoreboard",
            |_c, r| {
                let on = r.get_integer(0) != 0;
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    ctx.with_component(crate::component::ComponentId::Spectator, |c, ctx| {
                        c.on_release(ctx)
                    });
                    ctx.with_component(crate::component::ComponentId::Emoticon, |c, ctx| {
                        c.on_release(ctx)
                    });
                    ctx.with_component(crate::component::ComponentId::Scoreboard, |c, ctx| {
                        let this = c
                            .as_any_mut()
                            .downcast_mut::<Scoreboard>()
                            .expect("scoreboard");
                        this.active = on;
                        if !is_active_state(this.active, ctx) && this.mouse_unlocked {
                            this.lock_mouse_ctx(ctx);
                        }
                    });
                }))
            },
        );
        ctx.register(
            "toggle_scoreboard_cursor",
            "",
            CFGFLAG_CLIENT,
            "Toggle scoreboard cursor",
            |_c, _r| {
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    ctx.with_component(crate::component::ComponentId::Scoreboard, |c, ctx| {
                        let this = c
                            .as_any_mut()
                            .downcast_mut::<Scoreboard>()
                            .expect("scoreboard");
                        this.toggle_scoreboard_cursor(ctx);
                    });
                }))
            },
        );
    }

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        self.dead_tee_texture = ctx.media.graphics.borrow_mut().load_texture(
            "deadtee.png",
            renet_engine::storage::TYPE_ALL,
            0,
        );
    }

    fn on_reset(&mut self, _ctx: &mut Ctx<'_>) {
        self.active = false;
        self.was_active = false;
        self.mouse_unlocked = false;
        self.last_mouse_pos = None;
    }

    fn on_shutdown(&mut self, ctx: &mut Ctx<'_>) {
        self.reset_texts(ctx);
    }

    fn on_window_resize(&mut self, ctx: &mut Ctx<'_>) {
        self.reset_texts(ctx);
    }

    fn on_release(&mut self, ctx: &mut Ctx<'_>) {
        self.active = false;

        if self.mouse_unlocked {
            self.lock_mouse_ctx(ctx);
        }
    }

    fn on_cursor_move(&mut self, ctx: &mut Ctx<'_>, x: f32, y: f32, ty: CursorType) -> bool {
        if !is_active_state(self.active, ctx) || !self.mouse_unlocked {
            return false;
        }

        let ty = match ty {
            CursorType::None => renet_ui::CursorType::None,
            CursorType::Mouse => renet_ui::CursorType::Mouse,
            CursorType::Joystick => renet_ui::CursorType::Joystick,
        };
        crate::ui_glue::with_ui(ctx, |ui, _| {
            let (mut x, mut y) = (x, y);
            ui.convert_mouse_move(&mut x, &mut y, ty);
            ui.on_cursor_move(x, y);
        });
        true
    }

    fn on_input(&mut self, ctx: &mut Ctx<'_>, event: &InputEvent) -> bool {
        if self.mouse_unlocked && event.key == KEY_ESCAPE && event.flags & FLAG_PRESS != 0 {
            self.lock_mouse_ctx(ctx);
            return true;
        }

        if is_active_state(self.active, ctx) && self.mouse_unlocked {
            if (renet_console::keys::KEY_FIRST..renet_console::keys::KEY_LAST).contains(&event.key)
            {
                let mods = renet_console::binds::modifier_mask(|k| {
                    ctx.client.input.key_is_pressed(k)
                });
                let mask = mods & !renet_console::binds::modifier_mask_of_key(event.key);
                let binds = ctx.comps.binds().shared.borrow();
                let is_cursor_toggle = binds.get(event.key, mask).contains("toggle_scoreboard_cursor")
                    || binds
                        .get(event.key, renet_console::binds::key_modifier::NONE)
                        .contains("toggle_scoreboard_cursor");
                if is_cursor_toggle {
                    return false;
                }
            }
            return true;
        }

        false
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let state = ctx.client.state();
        if state != ClientState::Online && state != ClientState::DemoPlayback {
            return;
        }

        if !is_active_state(self.active, ctx) {
            // lock mouse if scoreboard was opened by being dead or game pause
            if self.mouse_unlocked {
                self.lock_mouse_ctx(ctx);
            }
            self.was_active = false;
            return;
        }

        self.sync_always_cursor(ctx);

        // if the score board is active, then we should clear the motd message as well
        // (done before the UI takes the graphics; the original clears it
        // after `Ui()->Update()`, which draws nothing)
        if ctx.comps.motd().is_active() {
            ctx.with_component(crate::component::ComponentId::Motd, |c, ctx| {
                c.as_any_mut()
                    .downcast_mut::<crate::components::motd::Motd>()
                    .expect("motd")
                    .clear(ctx);
            });
        }

        crate::ui_glue::with_ui(ctx, |ui, ctx| self.render(ui, ctx));
        self.apply_popup_actions(ctx);
    }
}
