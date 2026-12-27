//! Enhanced chat integration: context menu, spectator-style player picker, and input/feed animations.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use renet_client::input::{FLAG_PRESS, FLAG_RELEASE, InputEvent};
use renet_console::ColorHSLA;
use renet_console::keys::{KEY_ESCAPE, KEY_FIRST, KEY_LAST, KEY_MOUSE_1, KEY_Z};
use renet_engine::http::{HttpLog, HttpRequest, HttpState, Timeout};
use renet_extented::{
    ChatAnimState, ChatBubbleRect, ChatCommandSuggestState, ChatInputAnimState, ChatSlashQuery,
    ChatTranslationState, DyingGlyph, TRANSLATE_PROVIDER_GOOGLE, TRANSLATE_PROVIDER_LIBRE,
    build_google_translate_post, build_libre_translate_post, filter_command_indices,
    find_hovered_bubble, format_chat_command_insertion, map_token_from_layout,
    normalize_provider_lang_code, parse_chat_slash_query, parse_google_translate_response,
    parse_libre_translate_response, resolve_slash_prefix, resolve_translate_target,
};
use renet_game::teams::TEAM_FLOCK;
use renet_game::vmath::Vec2;
use renet_graphics::{ColorRgba, Corners, Graphics, QuadItem, Vec2 as GVec2};
use renet_protocol::game::{EMOTE_NORMAL, GAMEFLAG_FLAGS, TEAM_SPECTATORS};
use renet_text::{
    CursorMode, DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, TEXTALIGN_MC,
    TEXTFLAG_ELLIPSIS_AT_END, TextColorSplit, TextCursor, TextRender,
};
use renet_ui::{
    BUTTONFLAG_LEFT, ButtonContainer, PopupMenu, PopupMenuProperties, PopupResult, UiCtx, UiId,
    UiRect,
};

use crate::component::{Ctx, CursorType};
use crate::gameclient::get_dd_team_color;
use crate::localization::localize;

const PICKER_NO_SELECTION: i32 = -1;
pub(super) const MAX_CMD_SUGGEST_ROWS: usize = 7;

pub(super) enum CommandInputAction {
    NotHandled,
    Consumed,
    Insert(String),
}

pub(super) enum ChatPopupAction {
    Copy(String),
    Translate(Vec<usize>),
    ToggleMute(Vec<i32>),
}

pub(super) struct ChatContextPopup {
    pub id: UiId,
    pub text: String,
    pub translate_label: String,
    pub target_slots: Vec<usize>,
    pub mute_cids: Vec<i32>,
    pub selected_count: usize,
    pub all_muted: bool,
    pub rendered_this_frame: bool,
    pub copy_btn: ButtonContainer,
    pub translate_btn: ButtonContainer,
    pub mute_btn: ButtonContainer,
    pub actions: Vec<ChatPopupAction>,
}

impl Default for ChatContextPopup {
    fn default() -> Self {
        Self {
            id: UiId::new_unique(),
            text: String::new(),
            translate_label: String::new(),
            target_slots: Vec::new(),
            mute_cids: Vec::new(),
            selected_count: 1,
            all_muted: false,
            rendered_this_frame: false,
            copy_btn: ButtonContainer::new(),
            translate_btn: ButtonContainer::new(),
            mute_btn: ButtonContainer::new(),
            actions: Vec::new(),
        }
    }
}

impl PopupMenu for ChatContextPopup {
    fn render(&mut self, ui: &mut UiCtx<'_>, view: UiRect, active: bool) -> PopupResult {
        self.rendered_this_frame = true;
        let has_mute = !self.mute_cids.is_empty();
        let count = if has_mute { 3.0 } else { 2.0 };
        let gap = 2.0;
        let row_h = ((view.h - gap * (count - 1.0)) / count).max(16.0);
        let mut rect = view;
        let mut result = PopupResult::KeepOpen;
        let count_suffix = if self.selected_count > 1 {
            format!(" ({})", self.selected_count)
        } else {
            String::new()
        };
        let copy_label = format!("{}{}", localize("Copy"), count_suffix);
        if render_popup_row(ui, &self.copy_btn, &copy_label, row_h, &mut rect, active) {
            self.actions.push(ChatPopupAction::Copy(self.text.clone()));
            result = PopupResult::CloseCurrent;
        }
        rect = rect.h_split_top(gap).1;
        let translate_label = if self.translate_label.is_empty() {
            format!("{}{}", localize("Translate"), count_suffix)
        } else {
            self.translate_label.clone()
        };
        if render_popup_row(ui, &self.translate_btn, &translate_label, row_h, &mut rect, active) {
            self.actions
                .push(ChatPopupAction::Translate(self.target_slots.clone()));
            result = PopupResult::CloseCurrent;
        }
        if has_mute {
            rect = rect.h_split_top(gap).1;
            let base = if self.all_muted {
                localize("Unmute")
            } else {
                localize("Mute")
            };
            let mute_label = if self.mute_cids.len() > 1 {
                format!("{base} ({})", self.mute_cids.len())
            } else {
                base
            };
            if render_popup_row(ui, &self.mute_btn, &mute_label, row_h, &mut rect, active) {
                self.actions
                    .push(ChatPopupAction::ToggleMute(self.mute_cids.clone()));
                result = PopupResult::CloseCurrent;
            }
        }
        result
    }
}

fn render_popup_row(
    ui: &mut UiCtx<'_>,
    btn: &ButtonContainer,
    label: &str,
    row_h: f32,
    area: &mut UiRect,
    active: bool,
) -> bool {
    let (row, rest) = area.h_split_top(row_h);
    *area = rest;
    let hot = active && ui.hot_item() == Some(btn.id());
    if hot {
        row.draw(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 0.18), Corners::ALL, 4.0);
    }
    ui.label(&row, label, 12.0, TEXTALIGN_MC);
    active && ui.do_button_logic(btn.id(), 0, &row, BUTTONFLAG_LEFT) != 0
}

#[derive(Default)]
pub(crate) struct GlyphPosCache {
    text: String,
    origin_x: f32,
    origin_y: f32,
    font_size: f32,
    line_width: f32,
    positions: Vec<(f32, f32)>,
}

impl GlyphPosCache {
    pub(crate) fn positions_for(
        &mut self,
        gfx: &mut Graphics,
        text: &mut TextRender,
        origin: (f32, f32),
        font_size: f32,
        line_width: f32,
        s: &str,
    ) -> &[(f32, f32)] {
        let same = self.text == s
            && (self.origin_x - origin.0).abs() < 0.01
            && (self.origin_y - origin.1).abs() < 0.01
            && (self.font_size - font_size).abs() < 0.01
            && (self.line_width - line_width).abs() < 0.01;
        if same {
            return &self.positions;
        }
        self.text.clear();
        self.text.push_str(s);
        self.origin_x = origin.0;
        self.origin_y = origin.1;
        self.font_size = font_size;
        self.line_width = line_width;
        self.positions.clear();

        let char_count = s.chars().count();
        for idx in 0..=char_count {
            let pos = measure_caret_at(gfx, text, origin, font_size, line_width, s, idx);
            self.positions.push(pos);
        }
        &self.positions
    }
}

pub(super) fn measure_caret_at(
    gfx: &mut Graphics,
    text: &mut TextRender,
    origin: (f32, f32),
    font_size: f32,
    line_width: f32,
    s: &str,
    char_idx: usize,
) -> (f32, f32) {
    let mut cursor = TextCursor::default();
    cursor.set_position(GVec2::new(origin.0, origin.1));
    cursor.font_size = font_size;
    cursor.flags = 0;
    cursor.line_width = line_width;
    cursor.cursor_mode = CursorMode::Set;
    cursor.cursor_character = char_idx as i32;
    text.text_ex(gfx, &mut cursor, s, None);
    if cursor.cursor_rendered_position.x >= 0.0 {
        (
            cursor.cursor_rendered_position.x,
            cursor.cursor_rendered_position.y,
        )
    } else {
        (cursor.x, cursor.y)
    }
}

#[derive(Default)]
pub(super) struct ChatPlayerPicker {
    pub active: bool,
    pub trigger_key: Option<i32>,
    pub selector_mouse: Vec2,
    pub hovered_client_id: i32,
}

impl ChatPlayerPicker {
    pub fn reset(&mut self) {
        self.active = false;
        self.trigger_key = None;
        self.hovered_client_id = PICKER_NO_SELECTION;
    }

    pub fn handle_cursor_move(&mut self, ctx: &Ctx<'_>, x: f32, y: f32, ty: CursorType) -> bool {
        if !self.active {
            return false;
        }
        let (mut dx, mut dy) = (x, y);
        let ui_ty = match ty {
            CursorType::None => renet_ui::CursorType::None,
            CursorType::Mouse => renet_ui::CursorType::Mouse,
            CursorType::Joystick => renet_ui::CursorType::Joystick,
        };
        ctx.media.ui.borrow().convert_mouse_move(&mut dx, &mut dy, ui_ty);
        self.selector_mouse += Vec2::new(dx, dy);
        true
    }

    /// Handles `+re_chat_player_picker` press/release and mouse click while chat is open.
    /// Returns `Some(Some(client_id))` to insert, `Some(None)` to cancel/consume without inserting,
    /// or `None` if unrelated to the picker.
    pub fn handle_input(
        &mut self,
        ctx: &mut Ctx<'_>,
        event: &InputEvent,
    ) -> Option<Option<i32>> {
        if ctx.gs.extented.chat_player_picker == 0 {
            return None;
        }
        let press = event.flags & FLAG_PRESS != 0;
        let release = event.flags & FLAG_RELEASE != 0;

        if !self.active {
            if press && is_picker_bind_key(ctx, event.key) {
                self.active = true;
                self.trigger_key = Some(event.key);
                self.selector_mouse = Vec2::new(0.0, 0.0);
                self.hovered_client_id = PICKER_NO_SELECTION;
                return Some(None);
            }
            return None;
        }

        if press && event.key == KEY_ESCAPE {
            self.reset();
            return Some(None);
        }
        if press && event.key == KEY_MOUSE_1 {
            let picked = (self.hovered_client_id >= 0).then_some(self.hovered_client_id);
            self.reset();
            return Some(picked);
        }
        if release && Some(event.key) == self.trigger_key {
            let picked = (self.hovered_client_id >= 0).then_some(self.hovered_client_id);
            self.reset();
            return Some(picked);
        }
        Some(None)
    }

    pub fn render(&mut self, ctx: &mut Ctx<'_>) {
        if !self.active {
            return;
        }
        let height = 400.0 * 3.0;
        let width = {
            let mut gfx = ctx.media.graphics.borrow_mut();
            let aspect = gfx.screen_aspect();
            let w = height * aspect;
            gfx.map_screen_to_size(w, height);
            w
        };

        let players = collect_picker_players(ctx);
        let layout = PickerLayout::for_count(players.len(), width, height);
        let panel_rect = UiRect::new(
            width / 2.0 - layout.obj_width,
            height / 2.0 - 300.0,
            layout.obj_width * 2.0,
            600.0,
        );
        self.selector_mouse.x = self
            .selector_mouse
            .x
            .clamp(-(layout.obj_width - 20.0), layout.obj_width - 20.0);
        self.selector_mouse.y = self.selector_mouse.y.clamp(-280.0, 280.0);

        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.borrow_mut();

        panel_rect.draw(&mut gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.45), Corners::ALL, 20.0);
        text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 0.85));
        text.text(
            &mut gfx,
            width / 2.0 - layout.obj_width + 30.0,
            height / 2.0 - 275.0,
            24.0,
            &localize("Select player to mention"),
            -1.0,
        );

        self.hovered_client_id =
            draw_picker_rows(ctx, &mut gfx, &mut text, &players, &layout, self.selector_mouse);
        text.set_text_color(DEFAULT_TEXT_COLOR);

        if !cfg!(any(target_os = "android", target_os = "ios")) {
            let cursor = ctx
                .gs
                .image_textures
                .get(renet_protocol::data::IMAGE_CURSOR as usize)
                .copied()
                .unwrap_or_default();
            let p = Vec2::new(width / 2.0, height / 2.0) + self.selector_mouse;
            let rt = ctx.media.render_tools.borrow();
            if let Some(rt) = rt.as_ref() {
                rt.render_cursor(&mut gfx, cursor, GVec2::new(p.x, p.y), 48.0);
            }
        }
    }
}

struct PickerLayout {
    width: f32,
    height: f32,
    obj_width: f32,
    font_size: f32,
    line_height: f32,
    tee_scale: f32,
    per_line: usize,
    round_radius: f32,
    box_move: f32,
    box_offset: f32,
    start_y: f32,
}

impl PickerLayout {
    fn for_count(total_players: usize, width: f32, height: f32) -> Self {
        let obj_width = if total_players > 16 { 600.0 } else { 300.0 };
        let (font_size, line_height, tee_scale, per_line, round_radius, box_move, box_offset) =
            if total_players > 96 {
                (15.0, 15.0, 0.3, 32, 5.0, 3.0, 6.0)
            } else if total_players > 64 {
                (16.0, 19.0, 0.45, 24, 6.0, 3.0, 6.0)
            } else if total_players > 32 {
                (18.0, 30.0, 0.7, 16, 10.0, 3.0, 6.0)
            } else {
                (20.0, 60.0, 1.0, 8, 30.0, -10.0, 0.0)
            };
        Self {
            width,
            height,
            obj_width,
            font_size,
            line_height,
            tee_scale,
            per_line,
            round_radius,
            box_move,
            box_offset,
            start_y: -210.0,
        }
    }
}

fn collect_picker_players(ctx: &Ctx<'_>) -> Vec<(i32, i32, i32)> {
    let mut out = Vec::new();
    for info in ctx.gs.snap.info_by_dd_team_name.iter().flatten() {
        let cid = info.client_id;
        let dd_team = if info.team == TEAM_SPECTATORS {
            TEAM_FLOCK
        } else {
            ctx.gs.teams.team(cid)
        };
        out.push((cid, info.team, dd_team));
    }
    out
}

fn draw_picker_rows(
    ctx: &Ctx<'_>,
    gfx: &mut Graphics,
    text: &mut TextRender,
    players: &[(i32, i32, i32)],
    l: &PickerLayout,
    sm: Vec2,
) -> i32 {
    let mut hovered = PICKER_NO_SELECTION;
    let mut x = -(l.obj_width - 35.0);
    let mut y = l.start_y;
    let mut old_dd_team = -1;
    let render_config = crate::components::map_layers::render_config(ctx);
    let friend_color = ColorHSLA::from_packed(ctx.config().cl_message_friend_color, false).to_rgba();
    let friend_rgba = ColorRgba::new(friend_color.x, friend_color.y, friend_color.z, friend_color.a);

    for (idx, &(cid, team, dd_team)) in players.iter().enumerate() {
        if idx > 0 && idx % l.per_line == 0 {
            x += 290.0;
            y = l.start_y;
        }
        let next_dd_team = players.get(idx + 1).map_or(0, |p| p.2);
        if dd_team != TEAM_FLOCK {
            let c = get_dd_team_color(dd_team, 0.5);
            let mut corners = 0;
            if old_dd_team != dd_team {
                corners |= Corners::TL | Corners::TR;
            }
            if next_dd_team != dd_team {
                corners |= Corners::BL | Corners::BR;
            }
            gfx.draw_rect(
                l.width / 2.0 + x - 10.0 + l.box_offset,
                l.height / 2.0 + y + l.box_move,
                270.0 - l.box_offset,
                l.line_height,
                ColorRgba::new(c.x, c.y, c.z, 0.5),
                corners,
                l.round_radius,
            );
        }
        old_dd_team = dd_team;

        let selected = sm.x >= x - 10.0
            && sm.x < x + 260.0
            && sm.y >= y - l.line_height / 6.0
            && sm.y < y + l.line_height * 5.0 / 6.0;
        if selected {
            hovered = cid;
        }

        draw_picker_entry(
            ctx,
            gfx,
            text,
            l,
            &render_config,
            friend_rgba,
            x,
            y,
            cid,
            team == TEAM_SPECTATORS,
            selected,
        );
        y += l.line_height;
    }
    hovered
}

#[allow(clippy::too_many_arguments)]
fn draw_picker_entry(
    ctx: &Ctx<'_>,
    gfx: &mut Graphics,
    text: &mut TextRender,
    l: &PickerLayout,
    render_config: &renet_render::RenderConfig,
    friend_rgba: ColorRgba,
    x: f32,
    y: f32,
    cid: i32,
    is_spec: bool,
    selected: bool,
) {
    let alpha = if selected {
        1.0
    } else if is_spec {
        0.35
    } else {
        0.55
    };
    text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, alpha));
    let mut name_cursor = TextCursor::default();
    name_cursor.set_position(GVec2::new(
        l.width / 2.0 + x + 50.0,
        l.height / 2.0 + y + l.box_move + (l.line_height - l.font_size) / 2.0,
    ));
    name_cursor.font_size = l.font_size;
    name_cursor.flags |= TEXTFLAG_ELLIPSIS_AT_END;
    name_cursor.line_width = 180.0;
    let client = &ctx.gs.clients[cid as usize];
    let display_name = crate::gameclient::mask_identity_str(ctx, &client.name);
    text.text_ex(gfx, &mut name_cursor, &display_name, None);

    if let (Some(gi), Some(gd)) = (ctx.gs.snap.game_info_obj, ctx.gs.snap.game_data_obj)
        && gi.game_flags & GAMEFLAG_FLAGS != 0
        && (gd.flag_carrier_red == cid || gd.flag_carrier_blue == cid)
    {
        let tex = if gd.flag_carrier_blue == cid {
            ctx.gs.game_skin.sprite_flag_blue
        } else {
            ctx.gs.game_skin.sprite_flag_red
        };
        gfx.texture_set(tex);
        gfx.quads_begin();
        gfx.quads_set_subset(1.0, 0.0, 0.0, 1.0);
        gfx.quads_draw_tl(&[QuadItem::new(
            l.width / 2.0 + x - l.line_height / 5.0,
            l.height / 2.0 + y - l.line_height / 3.0,
            l.line_height / 2.0,
            l.line_height,
        )]);
        gfx.quads_end();
    }

    let mut tee_info = client.render_info.clone();
    crate::gameclient::apply_identity_hide_tee(ctx, cid, &mut tee_info);
    tee_info.size *= l.tee_scale;
    if let Some(rt) = ctx.media.render_tools.borrow().as_ref() {
        rt.render_idle_tee_at_center(
            gfx,
            render_config,
            &tee_info,
            GVec2::new(
                l.width / 2.0 + x + 20.0,
                l.height / 2.0 + y + l.box_move + l.line_height / 2.0,
            ),
            EMOTE_NORMAL,
            GVec2::new(1.0, 0.0),
            if is_spec { 0.65 } else { 1.0 },
        );
    }

    if client.friend {
        text.set_text_color(friend_rgba);
        text.text(
            gfx,
            l.width / 2.0 + x - tee_info.size / 2.0,
            l.height / 2.0 + y + l.box_move + (l.line_height - l.font_size) / 2.0,
            l.font_size,
            "♥",
            220.0,
        );
    }
}

fn is_picker_bind_key(ctx: &mut Ctx<'_>, key: i32) -> bool {
    is_cmd_bind_key(ctx, key, "re_chat_player_picker")
}

fn has_cmd_bind(ctx: &mut Ctx<'_>, needle: &str) -> bool {
    let binds = ctx.comps.binds().shared.borrow();
    for modifier in renet_console::binds::key_modifier::NONE
        ..renet_console::binds::key_modifier::COMBINATION_COUNT
    {
        for key in KEY_FIRST..KEY_LAST {
            if binds.get(key, modifier).contains(needle) {
                return true;
            }
        }
    }
    false
}

pub(super) fn is_translate_undo_event(ctx: &mut Ctx<'_>, key: i32) -> bool {
    if has_cmd_bind(ctx, "re_chat_translate_undo") {
        return is_cmd_bind_key(ctx, key, "re_chat_translate_undo");
    }
    ctx.client.input.modifier_is_pressed() && key == KEY_Z
}

pub(super) fn is_multi_select_bind_key(ctx: &mut Ctx<'_>, key: i32) -> bool {
    is_cmd_bind_key(ctx, key, "re_chat_multi_select")
}

fn is_cmd_bind_key(ctx: &mut Ctx<'_>, key: i32, needle: &str) -> bool {
    if !(KEY_FIRST..KEY_LAST).contains(&key) {
        return false;
    }
    let mods = renet_console::binds::modifier_mask(|k| ctx.client.input.key_is_pressed(k));
    let mask = mods & !renet_console::binds::modifier_mask_of_key(key);
    let binds = ctx.comps.binds().shared.borrow();
    binds.get(key, mask).contains(needle)
        || binds
            .get(key, renet_console::binds::key_modifier::NONE)
            .contains(needle)
}

/// Complete enhanced chat runtime state stored inside [`super::Chat`].
pub(super) struct ChatEnhancedState {
    pub anim: ChatAnimState,
    pub input_anim: ChatInputAnimState,
    pub glyph_cache: GlyphPosCache,
    pub visible_bubbles: Vec<ChatBubbleRect>,
    pub popup: Rc<RefCell<ChatContextPopup>>,
    pub menu_target_slot: Option<usize>,
    pub picker: ChatPlayerPicker,
    pub text_select: renet_extented::ChatTextSelectionState,
    pub multi_select: renet_extented::ChatMultiSelectState,
    pub mouse_unlocked: bool,
    pub last_mouse_pos: Option<GVec2>,
    pub last_ext_layout: (i32, i32, i32, i32, i32, i32, i32),
    pub cmd_suggest: ChatCommandSuggestState,
    pub cmd_item_rects: Vec<(usize, f32, f32, f32, f32)>,
    pub cmd_popup_rect: Option<(f32, f32, f32, f32)>,
    pub input_clip_rect: Option<(f32, f32, f32, f32)>,
    pub input_scroll_offset: f32,
    pub session: renet_extented::ChatSessionStore,
    pub scroll: renet_extented::ChatScrollState,
    pub older_lines: Vec<super::ChatLine>,
    pub older_loaded_count: usize,
    pub translate_jobs: Vec<TranslateJob>,
    pub input_translate_job: Option<PendingInputTranslateJob>,
    pub translate_undo_input: Option<String>,
    pub drafts: renet_extented::ChatDraftStore,
}

pub(super) struct PendingInputTranslateJob {
    pub req: Arc<HttpRequest>,
    pub provider: i32,
    pub target_lang: String,
    pub original_input: String,
    pub team: i32,
    pub instant: bool,
}

pub(super) enum InputTranslateResult {
    Ready {
        text: String,
        original_input: String,
        team: i32,
        instant: bool,
    },
    Error {
        message: String,
        original_input: String,
        instant: bool,
    },
}

pub(super) struct TranslateJob {
    pub req: Arc<HttpRequest>,
    pub provider: i32,
    pub target_lang: String,
    pub original_text: String,
    pub state: Rc<RefCell<ChatTranslationState>>,
}

impl Default for ChatEnhancedState {
    fn default() -> Self {
        Self {
            anim: ChatAnimState::default(),
            input_anim: ChatInputAnimState::default(),
            glyph_cache: GlyphPosCache::default(),
            visible_bubbles: Vec::new(),
            popup: Rc::new(RefCell::new(ChatContextPopup::default())),
            menu_target_slot: None,
            picker: ChatPlayerPicker::default(),
            text_select: renet_extented::ChatTextSelectionState::default(),
            multi_select: renet_extented::ChatMultiSelectState::default(),
            mouse_unlocked: false,
            last_mouse_pos: None,
            last_ext_layout: (0, 0, 0, 0, 0, 0, 0),
            cmd_suggest: ChatCommandSuggestState::default(),
            cmd_item_rects: Vec::new(),
            cmd_popup_rect: None,
            input_clip_rect: None,
            input_scroll_offset: 0.0,
            session: renet_extented::ChatSessionStore::default(),
            scroll: renet_extented::ChatScrollState::default(),
            older_lines: Vec::new(),
            older_loaded_count: 0,
            translate_jobs: Vec::new(),
            input_translate_job: None,
            translate_undo_input: None,
            drafts: renet_extented::ChatDraftStore::default(),
        }
    }
}

impl ChatEnhancedState {
    pub fn reset(&mut self) {
        self.anim.reset();
        self.input_anim.reset();
        self.glyph_cache = GlyphPosCache::default();
        self.visible_bubbles.clear();
        self.menu_target_slot = None;
        self.picker.reset();
        self.text_select.reset();
        self.multi_select.reset();
        self.mouse_unlocked = false;
        self.cmd_suggest.reset();
        self.cmd_item_rects.clear();
        self.cmd_popup_rect = None;
        self.scroll.reset();
        self.older_loaded_count = 0;
        for job in self.translate_jobs.drain(..) {
            job.req.abort();
        }
        if let Some(job) = self.input_translate_job.take() {
            job.req.abort();
        }
        self.translate_undo_input = None;
        self.drafts.reset();
    }

    pub fn clear_older_lines(&mut self, gfx: &mut Graphics, mut text: Option<&mut TextRender>) {
        for line in &mut self.older_lines {
            line.reset(text.as_deref_mut(), gfx);
        }
        self.older_lines.clear();
        self.older_loaded_count = 0;
    }

    pub fn end_session(
        &mut self,
        storage: Option<&renet_engine::storage::Storage>,
        gfx: &mut Graphics,
        text: Option<&mut TextRender>,
    ) {
        self.clear_older_lines(gfx, text);
        self.session.end_session(storage);
        self.scroll.reset();
    }

    pub fn chat_mouse_pos(&self, ctx: &mut Ctx<'_>) -> Option<(f32, f32)> {
        if !self.mouse_unlocked {
            return None;
        }
        let mut out = None;
        crate::ui_glue::with_ui(ctx, |ui, _| {
            let screen = ui.screen();
            if screen.h > 0.0 {
                let p = ui.mouse_pos();
                let s = 300.0 / screen.h;
                out = Some((p.x * s, p.y * s));
            }
        });
        out
    }

    pub fn handle_command_key(
        &mut self,
        commands: &[super::Command],
        input_str: &str,
        key: i32,
        mouse_chat: Option<(f32, f32)>,
        fix_layout: bool,
        runtime_map: &[(char, char)],
    ) -> CommandInputAction {
        let Some(ChatSlashQuery::Prefix(q)) = parse_chat_slash_query(input_str) else {
            return CommandInputAction::NotHandled;
        };
        let resolved_q = resolve_slash_prefix(
            q,
            commands.iter().map(|c| c.name.as_str()),
            runtime_map,
            fix_layout,
        );
        let matches =
            filter_command_indices(&resolved_q, commands.iter().map(|c| c.name.as_str()));
        self.cmd_suggest.sync(&resolved_q, matches.len(), MAX_CMD_SUGGEST_ROWS);
        if matches.is_empty() {
            return CommandInputAction::NotHandled;
        }

        match key {
            renet_console::keys::KEY_DOWN => {
                self.cmd_suggest.step(1, matches.len(), MAX_CMD_SUGGEST_ROWS);
                CommandInputAction::Consumed
            }
            renet_console::keys::KEY_UP => {
                self.cmd_suggest.step(-1, matches.len(), MAX_CMD_SUGGEST_ROWS);
                CommandInputAction::Consumed
            }
            renet_console::keys::KEY_MOUSE_WHEEL_UP => {
                if inside_opt_rect(self.cmd_popup_rect, mouse_chat) {
                    self.cmd_suggest.scroll_by(-1, matches.len(), MAX_CMD_SUGGEST_ROWS);
                    return CommandInputAction::Consumed;
                }
                CommandInputAction::NotHandled
            }
            renet_console::keys::KEY_MOUSE_WHEEL_DOWN => {
                if inside_opt_rect(self.cmd_popup_rect, mouse_chat) {
                    self.cmd_suggest.scroll_by(1, matches.len(), MAX_CMD_SUGGEST_ROWS);
                    return CommandInputAction::Consumed;
                }
                CommandInputAction::NotHandled
            }
            renet_console::keys::KEY_TAB => {
                let cmd = &commands[matches[self.cmd_suggest.selected]];
                CommandInputAction::Insert(format_chat_command_insertion(
                    &cmd.name,
                    !cmd.params.is_empty(),
                ))
            }
            renet_console::keys::KEY_RETURN | renet_console::keys::KEY_KP_ENTER
                if self.cmd_suggest.keyboard_chosen =>
            {
                let cmd = &commands[matches[self.cmd_suggest.selected]];
                self.cmd_suggest.keyboard_chosen = false;
                CommandInputAction::Insert(format_chat_command_insertion(
                    &cmd.name,
                    !cmd.params.is_empty(),
                ))
            }
            KEY_MOUSE_1 => {
                let Some((mx, my)) = mouse_chat else {
                    return CommandInputAction::NotHandled;
                };
                if let Some(&(cmd_idx, ..)) = self
                    .cmd_item_rects
                    .iter()
                    .find(|&&(_, x, y, w, h)| mx >= x && mx <= x + w && my >= y && my <= y + h)
                {
                    let cmd = &commands[cmd_idx];
                    return CommandInputAction::Insert(format_chat_command_insertion(
                        &cmd.name,
                        !cmd.params.is_empty(),
                    ));
                }
                CommandInputAction::NotHandled
            }
            _ => CommandInputAction::NotHandled,
        }
    }

    pub fn inline_command_suffix<'a>(
        &self,
        commands: &'a [super::Command],
        input_str: &str,
        fix_layout: bool,
        runtime_map: &[(char, char)],
    ) -> Option<&'a str> {
        let Some(ChatSlashQuery::Prefix(q)) = parse_chat_slash_query(input_str) else {
            return None;
        };
        if q.is_empty() {
            return None;
        }
        let resolved_q = resolve_slash_prefix(
            q,
            commands.iter().map(|c| c.name.as_str()),
            runtime_map,
            fix_layout,
        );
        let matches =
            filter_command_indices(&resolved_q, commands.iter().map(|c| c.name.as_str()));
        let idx = *matches.get(self.cmd_suggest.selected)?;
        commands[idx].name.get(resolved_q.len()..).filter(|_| {
            renet_engine::strutil::startswith_nocase(
                commands[idx].name.as_bytes(),
                resolved_q.as_bytes(),
            )
            .is_some()
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_command_hints(
        &mut self,
        ctx: &mut Ctx<'_>,
        commands: &[super::Command],
        input_str: &str,
        x_start: f32,
        input_y: f32,
        font_size: f32,
        width: f32,
        open_factor: f32,
    ) {
        self.cmd_item_rects.clear();
        self.cmd_popup_rect = None;
        if ctx.gs.extented.chat_command_hints == 0 || open_factor <= 0.02 || self.picker.active {
            self.cmd_suggest.visible = false;
            return;
        }
        let Some(query) = parse_chat_slash_query(input_str) else {
            self.cmd_suggest.visible = false;
            return;
        };
        let fix_layout = ctx.gs.extented.chat_fix_layout != 0;
        let runtime_map = ctx.client.input.keyboard_layout_reverse_map().to_vec();
        let mouse_chat = self.chat_mouse_pos(ctx);
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.borrow_mut();
        gfx.map_screen_to_size(width, 300.0);

        let anchor_x = (x_start + font_size * 3.0).min(width - 140.0).max(5.0);
        let popup_w = 210.0f32.min(width - anchor_x - 8.0).max(120.0);
        match query {
            ChatSlashQuery::Prefix(q) => {
                let resolved_q = resolve_slash_prefix(
                    q,
                    commands.iter().map(|c| c.name.as_str()),
                    &runtime_map,
                    fix_layout,
                );
                let matches =
                    filter_command_indices(&resolved_q, commands.iter().map(|c| c.name.as_str()));
                self.cmd_suggest.sync(&resolved_q, matches.len(), MAX_CMD_SUGGEST_ROWS);
                if matches.is_empty() {
                    return;
                }
                draw_prefix_popup(
                    self,
                    &mut gfx,
                    &mut text,
                    commands,
                    &matches,
                    anchor_x,
                    input_y - 2.5,
                    popup_w,
                    font_size,
                    open_factor,
                    mouse_chat,
                );
            }
            ChatSlashQuery::Args { name } => {
                self.cmd_suggest.visible = false;
                self.cmd_suggest.keyboard_chosen = false;
                let resolved_name = if fix_layout
                    && !commands.iter().any(|c| c.name.eq_ignore_ascii_case(name))
                {
                    map_token_from_layout(name, &runtime_map)
                } else {
                    name.to_owned()
                };
                if let Some(cmd) = commands
                    .iter()
                    .find(|c| c.name.eq_ignore_ascii_case(&resolved_name))
                    && (!cmd.params.is_empty() || !cmd.help_text.is_empty())
                {
                    draw_args_hint_pill(
                        &mut gfx,
                        &mut text,
                        cmd,
                        anchor_x,
                        input_y - 2.5,
                        popup_w,
                        font_size,
                        open_factor,
                    );
                }
            }
        }
        text.set_text_color(DEFAULT_TEXT_COLOR);
    }

    pub fn sync_mouse_cursor(&mut self, ctx: &mut Ctx<'_>, should_unlock: bool) {
        if should_unlock == self.mouse_unlocked {
            return;
        }
        self.mouse_unlocked = should_unlock;
        crate::ui_glue::with_ui(ctx, |ui, _| {
            if !should_unlock {
                ui.close_popup_menus();
                if let Some(prev) = self.last_mouse_pos {
                    let cur = ui.mouse_pos();
                    set_ui_mouse_pos(ui, prev);
                    self.last_mouse_pos = Some(cur);
                }
            } else {
                let old = ui.mouse_pos();
                let target = self.last_mouse_pos.unwrap_or_else(|| ui.screen().center());
                set_ui_mouse_pos(ui, target);
                self.last_mouse_pos = Some(old);
            }
        });
    }

    pub fn try_open_context_menu(&mut self, ctx: &mut Ctx<'_>, lines: &[super::ChatLine]) -> bool {
        let Some((mx, my)) = self.chat_mouse_pos(ctx) else {
            return false;
        };
        let mut mouse_ui = None;
        crate::ui_glue::with_ui(ctx, |ui, _| mouse_ui = Some(ui.mouse_pos()));
        let Some(ui_pos) = mouse_ui else {
            return false;
        };

        let hovered = find_hovered_bubble(&self.visible_bubbles, mx, my).cloned();
        let use_multi = !self.multi_select.selected_slots.is_empty()
            && (self.multi_select.is_holding()
                || hovered
                    .as_ref()
                    .is_some_and(|b| self.multi_select.contains(b.slot)));

        let (text, target_slots, mute_cids, selected_count, target_slot) = if use_multi {
            let (combined, cids) = renet_extented::build_multi_select_payload(
                &self.multi_select.selected_slots,
                &self.visible_bubbles,
            );
            if combined.is_empty() {
                crate::ui_glue::with_ui(ctx, |ui, _| ui.close_popup_menus());
                return false;
            }
            let slots: Vec<usize> = self
                .visible_bubbles
                .iter()
                .filter(|b| self.multi_select.contains(b.slot))
                .map(|b| b.slot)
                .collect();
            (
                combined,
                slots,
                cids,
                self.multi_select.selected_slots.len(),
                None,
            )
        } else if let Some(b) = hovered {
            let cids = if b.client_id >= 0 {
                vec![b.client_id]
            } else {
                Vec::new()
            };
            (b.text, vec![b.slot], cids, 1, Some(b.slot))
        } else {
            crate::ui_glue::with_ui(ctx, |ui, _| ui.close_popup_menus());
            self.menu_target_slot = None;
            return false;
        };

        let mut all_revertable = !target_slots.is_empty();
        let mut detected_lang: Option<String> = None;
        let mut mixed_or_empty = false;
        for &slot in &target_slots {
            let line = if slot < super::MAX_LINES {
                lines.get(slot).filter(|l| l.initialized)
            } else {
                self.older_lines.get(slot - super::MAX_LINES)
            };
            let st = line
                .and_then(|l| l.translation.as_ref())
                .map(|rc| rc.borrow().clone());
            match st {
                Some(ChatTranslationState::Ready { language, .. }) => {
                    let short = renet_extented::format_iso_lang_short(&language);
                    if short.is_empty() {
                        mixed_or_empty = true;
                    } else if let Some(prev) = &detected_lang {
                        if prev != &short {
                            mixed_or_empty = true;
                        }
                    } else {
                        detected_lang = Some(short);
                    }
                }
                Some(ChatTranslationState::Error(_)) => {
                    mixed_or_empty = true;
                }
                _ => {
                    all_revertable = false;
                    break;
                }
            }
        }
        let count_suffix = if selected_count > 1 {
            format!(" ({selected_count})")
        } else {
            String::new()
        };
        let translate_label = if all_revertable {
            let base = if !mixed_or_empty
                && let Some(lang) = detected_lang
            {
                localize("Revert %s").replacen("%s", &lang, 1)
            } else {
                localize("Revert err")
            };
            format!("{base}{count_suffix}")
        } else {
            format!("{}{}", localize("Translate"), count_suffix)
        };

        let all_muted = !mute_cids.is_empty()
            && mute_cids
                .iter()
                .all(|&cid| ctx.gs.clients[cid as usize].chat_ignore);
        let has_mute = !mute_cids.is_empty();
        {
            let mut popup = self.popup.borrow_mut();
            popup.text = text;
            popup.translate_label = translate_label.clone();
            popup.target_slots = target_slots;
            popup.mute_cids = mute_cids;
            popup.selected_count = selected_count;
            popup.all_muted = all_muted;
            popup.rendered_this_frame = true;
            popup.actions.clear();
        }
        self.menu_target_slot = target_slot;
        let popup_id = self.popup.borrow().id;
        let popup_h = if has_mute { 74.0 } else { 52.0 };
        let popup_w = if let Some(text_rc) = ctx.media.text.clone() {
            let mut text_r = text_rc.borrow_mut();
            let mut gfx = ctx.media.graphics.borrow_mut();
            text_r.set_font_preset(renet_text::FontPreset::DefaultFont);
            let w = text_r.text_width(&mut gfx, 12.0, &translate_label, None, -1.0, 0);
            148.0f32.max(w + 26.0)
        } else {
            148.0
        };
        let popup_rc = self.popup.clone();
        crate::ui_glue::with_ui(ctx, |ui, _| {
            ui.do_popup_menu(
                popup_id,
                ui_pos.x,
                ui_pos.y,
                popup_w,
                popup_h,
                popup_rc,
                PopupMenuProperties::default(),
            );
        });
        true
    }

    pub fn handle_popup_and_cursor(&mut self, ctx: &mut Ctx<'_>, chat_active: bool) -> Vec<usize> {
        let mut translate_slots = Vec::new();
        if !chat_active || ctx.comps.menus().is_active() || self.picker.active {
            return translate_slots;
        }
        let need_cursor = ctx.gs.extented.chat_actions != 0
            || ctx.gs.extented.chat_text_select != 0
            || ctx.gs.extented.chat_scroll != 0
            || (ctx.gs.extented.chat_multi_select != 0 && self.multi_select.is_holding())
            || self.cmd_suggest.visible;
        if !need_cursor {
            self.sync_mouse_cursor(ctx, false);
            return translate_slots;
        }
        self.sync_mouse_cursor(ctx, true);

        let all_muted = {
            let popup = self.popup.borrow();
            !popup.mute_cids.is_empty()
                && popup
                    .mute_cids
                    .iter()
                    .all(|&cid| ctx.gs.clients[cid as usize].chat_ignore)
        };
        {
            let mut popup = self.popup.borrow_mut();
            popup.all_muted = all_muted;
            popup.rendered_this_frame = false;
        }

        let chat_actions = ctx.gs.extented.chat_actions != 0;
        let mut cursor_draw: Option<(GVec2, UiRect)> = None;
        crate::ui_glue::with_ui(ctx, |ui, _| {
            ui.start_check();
            ui.map_screen();
            ui.update();
            if chat_actions {
                ui.render_popup_menus();
            }
            cursor_draw = Some((ui.mouse_pos(), ui.screen()));
            ui.finish_check();
        });

        if !self.popup.borrow().rendered_this_frame {
            self.menu_target_slot = None;
        }

        if !cfg!(any(target_os = "android", target_os = "ios"))
            && let Some((p, screen)) = cursor_draw
        {
            let cursor = ctx
                .gs
                .image_textures
                .get(renet_protocol::data::IMAGE_CURSOR as usize)
                .copied()
                .unwrap_or_default();
            let mut gfx = ctx.media.graphics.borrow_mut();
            gfx.map_screen_to_size(screen.w, screen.h);
            if let Some(rt) = ctx.media.render_tools.borrow().as_ref() {
                rt.render_cursor(&mut gfx, cursor, GVec2::new(p.x, p.y), 24.0);
            }
        }

        let actions = std::mem::take(&mut self.popup.borrow_mut().actions);
        for action in actions {
            match action {
                ChatPopupAction::Copy(text) => {
                    ctx.client.input.set_clipboard_text(&text);
                }
                ChatPopupAction::Translate(slots) => {
                    translate_slots.extend(slots);
                }
                ChatPopupAction::ToggleMute(cids) => {
                    let next_mute = !cids
                        .iter()
                        .all(|&cid| ctx.gs.clients[cid as usize].chat_ignore);
                    for cid in cids {
                        if cid >= 0 {
                            ctx.gs.clients[cid as usize].chat_ignore = next_mute;
                        }
                    }
                }
            }
        }
        translate_slots
    }

    pub fn spawn_translate_job(
        &mut self,
        ctx: &Ctx<'_>,
        text: &str,
        target_lang: &str,
    ) -> Option<Rc<RefCell<ChatTranslationState>>> {
        if text.is_empty() || self.translate_jobs.len() >= 16 {
            return None;
        }
        let (req, provider) = build_and_run_translate_request(ctx, text, target_lang)?;
        let provider_name = provider_display_name(provider);
        let status = format!("{provider_name} {} {target_lang}...", localize("translating to"));
        let state = Rc::new(RefCell::new(ChatTranslationState::Pending { status }));
        self.translate_jobs.push(TranslateJob {
            req,
            provider,
            target_lang: target_lang.to_owned(),
            original_text: text.to_owned(),
            state: state.clone(),
        });
        Some(state)
    }

    pub fn spawn_input_translate_job(
        &mut self,
        ctx: &Ctx<'_>,
        original_input: &str,
        text: &str,
        raw_lang: &str,
        team: i32,
        instant: bool,
    ) -> bool {
        let provider = ctx.gs.extented.chat_translate_provider;
        let target_lang = normalize_provider_lang_code(raw_lang, provider);
        let Some((req, provider)) = build_and_run_translate_request(ctx, text, &target_lang) else {
            return false;
        };
        if let Some(prev) = self.input_translate_job.take() {
            prev.req.abort();
        }
        self.input_translate_job = Some(PendingInputTranslateJob {
            req,
            provider,
            target_lang,
            original_input: original_input.to_owned(),
            team,
            instant,
        });
        true
    }

    pub fn is_pending_visible_input_translate(&self) -> bool {
        self.input_translate_job.as_ref().is_some_and(|j| !j.instant)
    }

    pub fn cancel_non_instant_input_translate(&mut self) -> Option<String> {
        if self.is_pending_visible_input_translate()
            && let Some(job) = self.input_translate_job.take()
        {
            job.req.abort();
            return Some(job.original_input);
        }
        None
    }

    pub fn poll_input_translate_job(&mut self) -> Option<InputTranslateResult> {
        if !self
            .input_translate_job
            .as_ref()
            .is_some_and(|j| j.req.done())
        {
            return None;
        }
        let job = self.input_translate_job.take()?;
        let res = match decode_translate_response(
            &job.req,
            job.provider,
            &job.target_lang,
            "",
            true,
        ) {
            Ok((text, _)) => InputTranslateResult::Ready {
                text,
                original_input: job.original_input,
                team: job.team,
                instant: job.instant,
            },
            Err(message) => InputTranslateResult::Error {
                message,
                original_input: job.original_input,
                instant: job.instant,
            },
        };
        Some(res)
    }

    /// Polls finished HTTP translation requests and returns `true` if any line needs rebuild.
    pub fn poll_translate_jobs(&mut self) -> bool {
        let mut changed = false;
        self.translate_jobs.retain(|job| {
            if !job.req.done() {
                return true;
            }
            changed = true;
            let next_state = match decode_translate_response(
                &job.req,
                job.provider,
                &job.target_lang,
                &job.original_text,
                false,
            ) {
                Ok((text, language)) => ChatTranslationState::Ready { text, language },
                Err(err) => ChatTranslationState::Error(err),
            };
            *job.state.borrow_mut() = next_state;
            false
        });
        changed
    }
}

fn provider_display_name(provider: i32) -> &'static str {
    if provider == TRANSLATE_PROVIDER_LIBRE {
        "LibreTranslate"
    } else {
        "Google"
    }
}

fn build_and_run_translate_request(
    ctx: &Ctx<'_>,
    text: &str,
    target_lang: &str,
) -> Option<(Arc<HttpRequest>, i32)> {
    let http = ctx.client.http()?.clone();
    if text.is_empty() {
        return None;
    }
    let provider = ctx.gs.extented.chat_translate_provider;
    let mut req = if provider == TRANSLATE_PROVIDER_LIBRE {
        let (url, json_body) = build_libre_translate_post(
            &ctx.gs.extented.chat_translate_libre_url,
            &ctx.gs.extented.chat_translate_libre_key,
            text,
            target_lang,
        );
        let mut r = HttpRequest::new(&url);
        r.set_post_json(&json_body);
        r
    } else {
        let (url, form_body) = build_google_translate_post(text, target_lang);
        let mut r = HttpRequest::new(url);
        r.header_string("Content-Type", "application/x-www-form-urlencoded");
        r.set_post(&form_body);
        r
    };
    req.write_to_memory();
    req.set_fail_on_error_status(false);
    req.set_log_progress(HttpLog::Failure);
    req.set_timeout(Timeout::new(10_000, 0, 500, 10));
    let req = Arc::new(req);
    http.run(req.clone());
    Some((req, provider))
}

fn decode_translate_response(
    req: &HttpRequest,
    provider: i32,
    target_lang: &str,
    original_text: &str,
    allow_same_text: bool,
) -> Result<(String, String), String> {
    let provider_name = provider_display_name(provider);
    match req.state() {
        HttpState::Aborted => Err(format!("{provider_name} -> {target_lang}: Aborted")),
        HttpState::Done => {
            if provider == TRANSLATE_PROVIDER_GOOGLE && req.status_code() != 200 {
                return Err(format!(
                    "{provider_name} -> {target_lang} failed: HTTP {}",
                    req.status_code()
                ));
            }
            let bytes = req.result();
            let parsed = if provider == TRANSLATE_PROVIDER_LIBRE {
                parse_libre_translate_response(&bytes)
            } else {
                parse_google_translate_response(&bytes)
            };
            let res = parsed
                .map_err(|e| format!("{provider_name} -> {target_lang} failed: {e}"))?;
            if !allow_same_text && res.text.eq_ignore_ascii_case(original_text) {
                return Err(String::new());
            }
            Ok((res.text, res.language))
        }
        _ => Err(format!(
            "{provider_name} -> {target_lang} failed: Network error"
        )),
    }
}

pub(super) fn resolve_client_translate_target(ctx: &Ctx<'_>) -> String {
    let lang_file = crate::localization::normalize_language_filename(&ctx.config().cl_languagefile);
    let client_codes = crate::localization::with_localization(|db| {
        db.languages()
            .iter()
            .find(|l| l.filename == lang_file)
            .map(|l| l.language_codes.clone())
            .unwrap_or_default()
    });
    resolve_translate_target(
        &ctx.gs.extented.chat_translate_target,
        &client_codes,
        ctx.gs.extented.chat_translate_provider,
    )
}

fn set_ui_mouse_pos(ui: &mut UiCtx<'_>, pos: GVec2) {
    let window_size = (ui.gfx.window_width() as f32, ui.gfx.window_height() as f32);
    let screen = ui.screen();
    let updated = ui.updated_mouse_pos();
    let px = pos.x / screen.w * window_size.0;
    let py = pos.y / screen.h * window_size.1;
    ui.on_cursor_move(px - updated.x, py - updated.y);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_animated_input_text(
    st: &mut ChatEnhancedState,
    gfx: &mut Graphics,
    text: &mut TextRender,
    display_text: &str,
    origin: (f32, f32),
    font_size: f32,
    line_width: f32,
    caret_char_idx: usize,
    animate_typing: bool,
    animate_cursor: bool,
    open_factor: f32,
    dt: f32,
    input_changed: bool,
) -> (f32, f32) {
    let positions = st
        .glyph_cache
        .positions_for(gfx, text, origin, font_size, line_width, display_text);
    st.input_anim
        .sync_text(display_text, positions, font_size, animate_typing);
    let target_caret = *positions
        .last()
        .filter(|_| caret_char_idx >= positions.len().saturating_sub(1))
        .unwrap_or_else(|| &positions[caret_char_idx.min(positions.len().saturating_sub(1))]);
    st.input_anim.tick(
        dt,
        target_caret,
        animate_typing,
        animate_cursor,
        input_changed,
    );

    if animate_typing {
        let white = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
        render_colored_animated_chars(
            &st.input_anim,
            gfx,
            text,
            display_text,
            positions,
            origin,
            (0.0, 0.0),
            font_size,
            line_width,
            white,
            0.3,
            open_factor,
        );
        render_colored_erase_particles(
            st.input_anim.dying_glyphs(),
            gfx,
            (0.0, 0.0),
            white,
            open_factor,
        );
    } else {
        text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, open_factor));
        text.set_text_outline_color(ColorRgba::new(0.0, 0.0, 0.0, 0.3 * open_factor));
        let mut cur = TextCursor::default();
        cur.set_position(GVec2::new(origin.0, origin.1));
        cur.font_size = font_size;
        cur.line_width = line_width;
        text.text_ex(gfx, &mut cur, display_text, None);
    }

    text.set_text_color(DEFAULT_TEXT_COLOR);
    text.set_text_outline_color(DEFAULT_TEXT_OUTLINE_COLOR);

    let (cx, cy) = st.input_anim.caret_pos();
    let caret_a = if animate_cursor {
        st.input_anim.caret_alpha() * open_factor
    } else {
        open_factor
    };
    if caret_a > 0.01 {
        let bar_w = (font_size * 0.10).clamp(0.65, 1.4);
        gfx.texture_clear();
        gfx.draw_rect(
            cx - 0.25,
            cy + 0.5,
            bar_w + 0.5,
            font_size - 1.0,
            ColorRgba::new(0.0, 0.0, 0.0, 0.55 * caret_a),
            Corners::ALL,
            0.3,
        );
        gfx.draw_rect(
            cx,
            cy + 0.75,
            bar_w,
            font_size - 1.5,
            ColorRgba::new(1.0, 1.0, 1.0, caret_a),
            Corners::ALL,
            0.25,
        );
    }
    target_caret
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_colored_animated_chars(
    anim: &ChatInputAnimState,
    gfx: &mut Graphics,
    text: &mut TextRender,
    display_text: &str,
    positions: &[(f32, f32)],
    origin: (f32, f32),
    draw_offset: (f32, f32),
    font_size: f32,
    line_width: f32,
    base_color: ColorRgba,
    outline_factor: f32,
    alpha_scale: f32,
) {
    let mut color_splits = Vec::new();
    let mut run_start: Option<usize> = None;
    for (idx, (byte_idx, ch)) in display_text.char_indices().enumerate() {
        let settled = anim.char_transform(idx).2 >= 0.999;
        match (settled, run_start) {
            (false, None) => run_start = Some(byte_idx),
            (true, Some(start)) => {
                color_splits.push(TextColorSplit::new(
                    start as i32,
                    (byte_idx - start) as i32,
                    ColorRgba::new(0.0, 0.0, 0.0, 0.0),
                ));
                run_start = None;
            }
            _ => {}
        }
        let _ = ch;
    }
    if let Some(start) = run_start {
        color_splits.push(TextColorSplit::new(
            start as i32,
            (display_text.len() - start) as i32,
            ColorRgba::new(0.0, 0.0, 0.0, 0.0),
        ));
    }

    let settled_a = (base_color.a * alpha_scale).clamp(0.0, 1.0);
    text.set_text_color(ColorRgba::new(
        base_color.r,
        base_color.g,
        base_color.b,
        settled_a,
    ));
    text.set_text_outline_color(ColorRgba::new(0.0, 0.0, 0.0, outline_factor * settled_a));
    let mut cur = TextCursor::default();
    cur.set_position(GVec2::new(
        origin.0 + draw_offset.0,
        origin.1 + draw_offset.1,
    ));
    cur.font_size = font_size;
    cur.line_width = line_width;
    cur.color_splits = color_splits;
    text.text_ex(gfx, &mut cur, display_text, None);

    let mut ch_buf = [0u8; 4];
    for (idx, ch) in display_text.chars().enumerate() {
        let (y_off, scale, alpha) = anim.char_transform(idx);
        if alpha >= 0.999 {
            continue;
        }
        let a = (alpha * base_color.a * alpha_scale).clamp(0.0, 1.0);
        if a <= 0.01 {
            continue;
        }
        let Some(&(gx, gy)) = positions.get(idx) else {
            continue;
        };
        let s = ch.encode_utf8(&mut ch_buf);
        text.set_text_color(ColorRgba::new(base_color.r, base_color.g, base_color.b, a));
        text.set_text_outline_color(ColorRgba::new(0.0, 0.0, 0.0, outline_factor * a));
        text.text(
            gfx,
            gx + draw_offset.0,
            gy + draw_offset.1 + y_off,
            font_size * scale,
            s,
            -1.0,
        );
    }
}

fn particle_hash(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9);
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE35);
    x ^= x >> 16;
    (x & 0xFFFF) as f32 / 65535.0
}

pub(crate) fn render_colored_erase_particles(
    dying: &[DyingGlyph],
    gfx: &mut Graphics,
    draw_offset: (f32, f32),
    base_color: ColorRgba,
    alpha_scale: f32,
) {
    if dying.is_empty() {
        return;
    }
    gfx.texture_clear();
    for g in dying {
        let p = g.progress.clamp(0.0, 1.0);
        let inv = 1.0 - p;
        let base_alpha = (inv * inv * base_color.a * alpha_scale).clamp(0.0, 1.0);
        if base_alpha <= 0.01 {
            continue;
        }
        let ease = 1.0 - inv * inv * inv;
        let base_seed = (g.ch as u32).wrapping_mul(131)
            ^ ((g.x * 10.0) as u32).wrapping_mul(17)
            ^ ((g.y * 10.0) as u32);
        for i in 0..12u32 {
            let s = base_seed.wrapping_add(i.wrapping_mul(37));
            let h0 = particle_hash(s);
            let h1 = particle_hash(s ^ 0xA5A5_5A5A);
            let h2 = particle_hash(s ^ 0x3C6E_F372);
            let h3 = particle_hash(s ^ 0x6A09_E667);
            let h4 = particle_hash(s ^ 0xBB67_AE85);

            let px = draw_offset.0
                + g.x
                + g.font_size * (0.08 + 0.14 * h0)
                + ease * g.font_size * (0.55 + 1.55 * h2);
            let py = draw_offset.1
                + g.y
                + g.font_size * (0.18 + 0.64 * h1)
                + ease * g.font_size * ((h3 - 0.5) * 0.95 - 0.10);
            let sz = (g.font_size * (0.075 + 0.055 * h4) * (0.35 + 0.65 * inv)).max(0.25);
            gfx.draw_rect(
                px - sz * 0.5,
                py - sz * 0.5,
                sz,
                sz,
                ColorRgba::new(
                    base_color.r,
                    base_color.g,
                    base_color.b,
                    (0.65 + 0.35 * h0) * base_alpha,
                ),
                Corners::ALL,
                sz * 0.5,
            );
        }
    }
}

pub(super) fn inside_opt_rect(rect: Option<(f32, f32, f32, f32)>, mouse: Option<(f32, f32)>) -> bool {
    let (Some((x, y, w, h)), Some((mx, my))) = (rect, mouse) else {
        return false;
    };
    mx >= x && mx <= x + w && my >= y && my <= y + h
}

pub(super) fn render_chat_scrollbar(
    gfx: &mut Graphics,
    st: &ChatEnhancedState,
    open_factor: f32,
) {
    let (Some((rx, ry, rw, rh)), Some((tx, ty, tw, th))) =
        (st.scroll.scrollbar_rect, st.scroll.thumb_rect)
    else {
        return;
    };
    if open_factor <= 0.02 {
        return;
    }
    gfx.texture_clear();
    gfx.draw_rect(
        rx,
        ry,
        rw,
        rh,
        ColorRgba::new(0.0, 0.0, 0.0, 0.28 * open_factor),
        Corners::ALL,
        rw * 0.5,
    );
    let thumb_alpha = if st.scroll.dragging {
        0.85
    } else if st.scroll.hovered {
        0.65
    } else {
        0.42
    };
    gfx.draw_rect(
        tx,
        ty,
        tw,
        th,
        ColorRgba::new(1.0, 1.0, 1.0, thumb_alpha * open_factor),
        Corners::ALL,
        tw * 0.5,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_prefix_popup(
    st: &mut ChatEnhancedState,
    gfx: &mut Graphics,
    text: &mut TextRender,
    commands: &[super::Command],
    matches: &[usize],
    x: f32,
    bottom_y: f32,
    w: f32,
    font_size: f32,
    alpha: f32,
    mouse_chat: Option<(f32, f32)>,
) {
    let item_font = (font_size * 0.85).clamp(5.5, 9.5);
    let row_h = (item_font * 1.45).max(8.5);
    let vis_count = matches.len().min(MAX_CMD_SUGGEST_ROWS);
    let sel_cmd = &commands[matches[st.cmd_suggest.selected]];
    let footer_h = if sel_cmd.help_text.is_empty() { 0.0 } else { row_h + 1.5 };
    let pad = 2.5;
    let total_h = pad * 2.0 + vis_count as f32 * row_h + footer_h;
    let y = (bottom_y - total_h).max(4.0);

    st.cmd_popup_rect = Some((x, y, w, total_h));
    gfx.texture_clear();
    gfx.draw_rect(
        x,
        y,
        w,
        total_h,
        ColorRgba::new(0.06, 0.08, 0.12, 0.86 * alpha),
        Corners::ALL,
        4.0,
    );

    let mut hovered_match: Option<usize> = None;
    for vis_i in 0..vis_count {
        let m_idx = st.cmd_suggest.scroll + vis_i;
        let cmd_idx = matches[m_idx];
        let rx = x + pad;
        let ry = y + pad + vis_i as f32 * row_h;
        let rw = w - pad * 2.0;
        st.cmd_item_rects.push((cmd_idx, rx, ry, rw, row_h));
        if let Some((mx, my)) = mouse_chat
            && mx >= rx
            && mx <= rx + rw
            && my >= ry
            && my <= ry + row_h
        {
            hovered_match = Some(m_idx);
        }
    }
    st.cmd_suggest.update_hover(hovered_match);

    for vis_i in 0..vis_count {
        let m_idx = st.cmd_suggest.scroll + vis_i;
        let cmd = &commands[matches[m_idx]];
        let rx = x + pad;
        let ry = y + pad + vis_i as f32 * row_h;
        let rw = w - pad * 2.0;
        let is_sel = m_idx == st.cmd_suggest.selected;
        draw_popup_command_row(gfx, text, cmd, rx, ry, rw, row_h, item_font, alpha, is_sel);
    }

    let sel_cmd = &commands[matches[st.cmd_suggest.selected]];
    if footer_h > 0.0 {
        let fy = y + pad + vis_count as f32 * row_h + 1.5;
        gfx.texture_clear();
        gfx.draw_rect(
            x + pad + 1.0,
            fy - 0.8,
            w - (pad + 1.0) * 2.0,
            0.5,
            ColorRgba::new(1.0, 1.0, 1.0, 0.14 * alpha),
            Corners::NONE,
            0.0,
        );
        let help_font = (item_font * 0.88).max(5.0);
        text.set_text_color(ColorRgba::new(0.80, 0.86, 0.96, 0.85 * alpha));
        let mut hc = TextCursor::default();
        hc.set_position(GVec2::new(x + pad + 2.0, fy + (row_h - help_font) * 0.45));
        hc.font_size = help_font;
        hc.flags |= TEXTFLAG_ELLIPSIS_AT_END;
        hc.line_width = w - pad * 2.0 - 4.0;
        text.text_ex(gfx, &mut hc, &sel_cmd.help_text, None);
    }
    if matches.len() > vis_count {
        let count_str = format!("{}/{}", st.cmd_suggest.selected + 1, matches.len());
        let cf = (item_font * 0.78).max(4.5);
        let cw = text.text_width(gfx, cf, &count_str, None, -1.0, 0);
        text.set_text_color(ColorRgba::new(0.75, 0.80, 0.88, 0.65 * alpha));
        text.text(gfx, x + w - cw - pad - 2.0, y + 1.2, cf, &count_str, -1.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_popup_command_row(
    gfx: &mut Graphics,
    text: &mut TextRender,
    cmd: &super::Command,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
    font: f32,
    alpha: f32,
    selected: bool,
) {
    if selected {
        gfx.texture_clear();
        gfx.draw_rect(
            rx,
            ry,
            rw,
            rh,
            ColorRgba::new(0.32, 0.56, 0.95, 0.34 * alpha),
            Corners::ALL,
            2.5,
        );
    }
    let mut cur = TextCursor::default();
    cur.set_position(GVec2::new(rx + 2.5, ry + (rh - font) * 0.42));
    cur.font_size = font;
    cur.flags |= TEXTFLAG_ELLIPSIS_AT_END;
    cur.line_width = rw - 5.0;
    text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, if selected { 1.0 } else { 0.85 } * alpha));
    let label = format!("/{}", cmd.name);
    text.text_ex(gfx, &mut cur, &label, None);

    if !cmd.params.is_empty() && !cur.truncated {
        cur.start_x = cur.x;
        let rem = (rx + rw - 2.5) - cur.x;
        if rem > 10.0 {
            cur.line_width = rem;
            text.set_text_color(ColorRgba::new(0.72, 0.82, 0.95, 0.72 * alpha));
            text.text_ex(gfx, &mut cur, " ", None);
            text.text_ex(gfx, &mut cur, &cmd.params, None);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_args_hint_pill(
    gfx: &mut Graphics,
    text: &mut TextRender,
    cmd: &super::Command,
    x: f32,
    bottom_y: f32,
    w: f32,
    font_size: f32,
    alpha: f32,
) {
    let font = (font_size * 0.84).clamp(5.5, 9.0);
    let row_h = (font * 1.45).max(8.5);
    let has_help = !cmd.help_text.is_empty();
    let pad = 2.5;
    let total_h = pad * 2.0 + if has_help { row_h * 2.0 } else { row_h };
    let y = (bottom_y - total_h).max(4.0);
    gfx.texture_clear();
    gfx.draw_rect(
        x,
        y,
        w,
        total_h,
        ColorRgba::new(0.06, 0.08, 0.12, 0.84 * alpha),
        Corners::ALL,
        3.5,
    );
    draw_popup_command_row(
        gfx,
        text,
        cmd,
        x + pad,
        y + pad,
        w - pad * 2.0,
        row_h,
        font,
        alpha,
        false,
    );
    if has_help {
        let hf = (font * 0.88).max(5.0);
        text.set_text_color(ColorRgba::new(0.80, 0.86, 0.96, 0.85 * alpha));
        let mut hc = TextCursor::default();
        hc.set_position(GVec2::new(x + pad + 2.5, y + pad + row_h + (row_h - hf) * 0.42));
        hc.font_size = hf;
        hc.flags |= TEXTFLAG_ELLIPSIS_AT_END;
        hc.line_width = w - pad * 2.0 - 5.0;
        text.text_ex(gfx, &mut hc, &cmd.help_text, None);
    }
}

struct CharBox {
    ch: char,
    x: f32,
    y: f32,
    w: f32,
}

fn measure_bubble_chars(
    gfx: &mut Graphics,
    text: &mut TextRender,
    b: &ChatBubbleRect,
    font_size: f32,
) -> Vec<CharBox> {
    let prefix_len = b.copy_line.len().saturating_sub(b.text.len());
    let prefix = b.copy_line.get(..prefix_len).unwrap_or("");
    let body = b.copy_line.get(prefix_len..).unwrap_or("");
    let mut out = Vec::new();
    append_measured_segment(gfx, text, (b.text_x, b.text_y), font_size, b.line_width, prefix, &mut out);
    let body_origin = (b.text_x + b.first_line_indent, b.text_y);
    let body_width = (b.line_width - b.first_line_indent).max(font_size * 2.0);
    append_measured_segment(gfx, text, body_origin, font_size, body_width, body, &mut out);
    out
}

fn append_measured_segment(
    gfx: &mut Graphics,
    text: &mut TextRender,
    origin: (f32, f32),
    font_size: f32,
    line_width: f32,
    s: &str,
    out: &mut Vec<CharBox>,
) {
    let chars: Vec<char> = s.chars().collect();
    if chars.is_empty() {
        return;
    }
    let mut positions = Vec::with_capacity(chars.len() + 1);
    for idx in 0..=chars.len() {
        positions.push(measure_caret_at(gfx, text, origin, font_size, line_width, s, idx));
    }
    for (idx, &ch) in chars.iter().enumerate() {
        let (x0, y0) = positions[idx];
        let (x1, y1) = positions[idx + 1];
        let w = if (y1 - y0).abs() < font_size * 0.5 && x1 > x0 {
            x1 - x0
        } else {
            font_size * 0.52
        };
        out.push(CharBox { ch, x: x0, y: y0, w });
    }
}

fn pick_char_offset(chars: &[CharBox], pt: (f32, f32), font_size: f32) -> usize {
    if chars.is_empty() {
        return 0;
    }
    let row_h = font_size * 1.15;
    let mut best = chars.len();
    for (i, c) in chars.iter().enumerate() {
        if pt.1 < c.y {
            return i;
        }
        if pt.1 <= c.y + row_h && pt.0 <= c.x + c.w * 0.5 {
            return i;
        }
        if pt.1 <= c.y + row_h {
            best = i + 1;
        }
    }
    best
}

fn draw_char_selection_boxes(gfx: &mut Graphics, chars: &[CharBox], start: usize, end: usize, h: f32) {
    if start >= end {
        return;
    }
    let color = ColorRgba::new(1.0, 1.0, 1.0, 0.28);
    gfx.texture_clear();
    let mut i = start;
    while i < end {
        let row_y = chars[i].y;
        let x0 = chars[i].x;
        let mut x1 = x0 + chars[i].w;
        i += 1;
        while i < end && (chars[i].y - row_y).abs() < 0.5 {
            x1 = chars[i].x + chars[i].w;
            i += 1;
        }
        gfx.draw_rect(x0, row_y, (x1 - x0).max(1.0), h, color, Corners::ALL, 1.2);
    }
}

/// Computes, updates, and draws chat text selection highlights across visible bubbles.
pub(super) fn render_chat_text_selection(
    st: &mut ChatEnhancedState,
    gfx: &mut Graphics,
    text: &mut TextRender,
    font_size: f32,
) {
    st.text_select.selected_text.clear();
    if !st.text_select.active || st.visible_bubbles.is_empty() {
        return;
    }
    let (top_pt, bot_pt) =
        renet_extented::order_selection_points(st.text_select.press_pos, st.text_select.release_pos);
    let mut sorted: Vec<&ChatBubbleRect> = st.visible_bubbles.iter().collect();
    sorted.sort_by(|a, b| a.y.total_cmp(&b.y));

    let in_span: Vec<&ChatBubbleRect> = sorted
        .into_iter()
        .filter(|b| b.y + b.h >= top_pt.1 && b.y <= bot_pt.1)
        .collect();
    if in_span.is_empty() {
        return;
    }

    let last_idx = in_span.len() - 1;
    let mut collected = String::new();
    for (i, b) in in_span.iter().enumerate() {
        let chars = measure_bubble_chars(gfx, text, b, font_size);
        if chars.is_empty() {
            continue;
        }
        let s = if i == 0 {
            pick_char_offset(&chars, top_pt, font_size)
        } else {
            0
        };
        let e = if i == last_idx {
            pick_char_offset(&chars, bot_pt, font_size)
        } else {
            chars.len()
        };
        if s >= e {
            continue;
        }
        draw_char_selection_boxes(gfx, &chars, s, e, font_size * 1.15);
        if !collected.is_empty() {
            collected.push('\n');
        }
        collected.extend(chars[s..e].iter().map(|c| c.ch));
    }
    st.text_select.selected_text = collected;
}
