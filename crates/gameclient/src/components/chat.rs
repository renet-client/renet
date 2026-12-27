//! `CChat` (`components/chat.cpp`): the console commands, `AddLine`
//! (filters, trimming, repeat folding, highlight detection, the log line
//! and the sounds), `SendChat`/`SendChatQueued` with the history, the
//! chat input line (`OnInput` with name and command completion) and the
//! drawing of the lines (`OnPrepareLines`/`OnRender`).
//!
//! Without a text renderer (headless) the lines are kept and logged but
//! not drawn.

#[path = "chat_enhanced.rs"]
pub(crate) mod enhanced;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use renet_client::ClientState;
use renet_console::keys::*;
use renet_console::ringbuffer::{FLAG_RECYCLE, ItemId, RingBuffer};
use renet_console::{CFGFLAG_CLIENT, CFGFLAG_STORE, ColorHSLA, ColorRGBA};
use renet_extented::{
    CHAT_SCROLLBAR_LEFT, CHAT_SCROLLBAR_LEFT_SHIFT, CHAT_SCROLLBAR_WIDTH, ChatAccentInput,
    ChatAccentStripeItem, ChatBubbleRect, ChatSessionRecord, chat_accent_bar_width,
    chat_message_accent_color, compute_chat_scrollbar_thumb, find_hovered_bubble,
    group_accent_stripes, strip_chat_prefixes,
};
use renet_graphics::{ColorRgba, Corners, Graphics, Vec2 as GVec2};
use renet_net::time::{time_freq, time_get};
use renet_protocol::game::*;
use renet_protocol::system::MSGFLAG_VITAL;
use renet_text::{
    DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, TEXT_RENDER_FLAG_NO_AUTOMATIC_QUAD_UPLOAD,
    TextContainerIndex, TextCursor, TextRender,
};
use renet_ui::{InputPriority, LineInput, UiRect};

use crate::component::{ChatApi, Component, Ctx, CursorType};
use crate::gameclient::is_other_team;
use crate::localization::localize;
use crate::state::SharedTeeRenderInfo;
use crate::ui_glue::{EngineUiClient, EngineUiInput};

/// `SERVER_MSG`.
pub const SERVER_MSG: i32 = -1;
/// `CLIENT_MSG`.
pub const CLIENT_MSG: i32 = -2;

/// `MAX_LINES`.
pub const MAX_LINES: usize = 64;
/// `MAX_CHAT_LENGTH`.
pub const MAX_CHAT_LENGTH: usize = 256;

const TEAM_WHISPER_SEND: i32 = 2;
const TEAM_WHISPER_RECV: i32 = 3;
const TEAM_FLOCK: i32 = 0;

const CHAT_SERVER: usize = 0;
const CHAT_HIGHLIGHT: usize = 1;
const CHAT_CLIENT: usize = 2;

const MODE_NONE: i32 = 0;
const MODE_ALL: i32 = 1;
const MODE_TEAM: i32 = 2;

const CHAT_FONTSIZE_WIDTH_RATIO: f32 = 2.5;
/// `MESSAGE_TEE_PADDING_RIGHT`.
pub const MESSAGE_TEE_PADDING_RIGHT: f32 = 0.5;

/// `sizeof(CHistoryEntry)` (an int and a char, padded).
const HISTORY_ENTRY_SIZE: usize = 8;

/// `CChat::CLine`.
#[derive(Clone, Default)]
pub struct ChatLine {
    pub initialized: bool,
    pub time: i64,
    pub y_offset: [f32; 2],
    pub client_id: i32,
    pub team_number: i32,
    pub team: bool,
    pub whisper: bool,
    pub name_color: i32,
    pub name: String,
    pub text: String,
    pub friend: bool,
    pub highlighted: bool,
    pub custom_color: Option<u32>,

    text_container_index: TextContainerIndex,
    quad_container_index: i32,

    managed_tee_render_info: Option<SharedTeeRenderInfo>,

    text_y_offset: f32,
    accent_color: ColorRgba,
    bubble_width: f32,
    display_text: String,
    copy_line: String,
    text_x_begin: f32,
    first_line_indent: f32,
    bubble_line_width: f32,
    translation: Option<Rc<RefCell<renet_extented::ChatTranslationState>>>,

    pub times_repeated: i32,
}

impl ChatLine {
    fn new() -> Self {
        ChatLine {
            quad_container_index: -1,
            ..Default::default()
        }
    }

    /// `CLine::Reset`.
    pub(super) fn reset(&mut self, text: Option<&mut TextRender>, gfx: &mut Graphics) {
        if let Some(text) = text {
            text.delete_text_container(gfx, &mut self.text_container_index);
        }
        gfx.delete_quad_container(&mut self.quad_container_index);
        self.initialized = false;
        self.time = 0;
        self.text.clear();
        self.name.clear();
        self.friend = false;
        self.times_repeated = 0;
        self.managed_tee_render_info = None;
        self.bubble_width = 0.0;
        self.display_text.clear();
        self.copy_line.clear();
        self.first_line_indent = 0.0;
        self.translation = None;
    }
}

/// `CChat::CCommand`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Command {
    pub(super) name: String,
    pub(super) params: String,
    pub(super) help_text: String,
}

/// `CChat`.
pub struct Chat {
    input: LineInput,
    lines: Vec<ChatLine>,
    current_line: usize,
    prev_score_board_showed: bool,
    prev_show_chat: bool,

    /// `m_Mode`.
    mode: i32,
    show: bool,
    completion_used: bool,
    completion_chosen: i32,
    completion_buffer: String,
    placeholder_offset: usize,
    placeholder_length: usize,
    /// `m_aPlayerCompletionList` (client id, score).
    player_completion_list: Vec<(i32, i32)>,

    server_commands: Vec<Command>,
    server_commands_need_sorting: bool,

    history_entry: Option<ItemId>,
    /// `m_History`: (team, text).
    history: RingBuffer<(i32, String)>,
    pending_chat_counter: i32,
    last_chat_send: i64,
    last_sound_played: [i64; 3],
    is_input_censored: Rc<Cell<bool>>,
    streamer_mode: Rc<Cell<bool>>,
    current_input_text: String,
    editing_new_line: bool,

    server_supports_command_info: bool,
    enhanced: enhanced::ChatEnhancedState,
}

/// The old name of the chat component, from before it drew anything.
pub type HeadlessChat = Chat;

impl Default for Chat {
    fn default() -> Self {
        Self::new()
    }
}

/// `CChat::LineShouldHighlight(pLine, pName)`.
pub fn line_should_highlight(line: &[u8], name: &[u8]) -> bool {
    let mut base = 0usize;
    let mut hit = renet_engine::strutil::utf8_find_nocase(line, name);
    while let Some(h) = hit {
        let pos = base + h;
        let len = name.len();
        let after = line.get(pos + len).copied().unwrap_or(0);
        if len > 0
            && (pos == 0 || line[pos - 1] == b' ')
            && matches!(after, 0 | b' ' | b'.' | b'!' | b',' | b'?' | b':')
        {
            return true;
        }
        base = pos + 1;
        if base > line.len() {
            break;
        }
        hit = renet_engine::strutil::utf8_find_nocase(&line[base..], name);
    }
    false
}

/// The trimming of `AddLine`: right-trims Unicode whitespace and cuts at
/// `MAX_CHAT_LENGTH - 1` code points.
pub fn trim_chat_line(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut pos = 0;
    let mut length = 0;
    let mut end: Option<usize> = None;
    let mut cut = bytes.len();
    while pos < bytes.len() && bytes[pos] != 0 {
        let old = pos;
        let code = renet_shared::str::utf8_decode(bytes, &mut pos);
        if !renet_shared::str::utf8_isspace(code) {
            end = None;
        } else if end.is_none() {
            end = Some(old);
        }
        length += 1;
        if length >= MAX_CHAT_LENGTH {
            cut = pos;
            break;
        }
    }
    if pos < bytes.len() && bytes[pos] == 0 {
        cut = pos;
    }
    let cut = end.map_or(cut, |e| e.min(cut));
    String::from_utf8_lossy(&bytes[..cut]).into_owned()
}

/// `str_truncate(dst, dst_size, src, truncation_len)` on bytes.
fn str_truncate(src: &str, dst_size: usize, truncation_len: usize) -> String {
    let n = truncation_len.min(dst_size - 1).min(src.len());
    String::from_utf8_lossy(&src.as_bytes()[..n]).into_owned()
}

/// `str_append(dst, src)` into a buffer of `dst_size` bytes.
fn str_append(dst: &mut String, src: &str, dst_size: usize) {
    dst.push_str(src);
    if dst.len() > dst_size - 1 {
        *dst = crate::util::str_copy(dst, dst_size);
    }
}

/// `str_escape(&pDst, pSrc, pEnd)` with `avail` bytes left (including the
/// terminator).
fn str_escape(src: &str, avail: usize) -> String {
    let mut out = Vec::new();
    for &c in src.as_bytes() {
        if out.len() + 1 >= avail {
            break;
        }
        if c == b'"' || c == b'\\' {
            if out.len() + 2 < avail {
                out.push(b'\\');
            } else {
                break;
            }
        }
        out.push(c);
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn rgba(c: ColorRGBA) -> ColorRgba {
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

fn hsla(col: u32) -> ColorRgba {
    rgba(ColorHSLA::from_packed(col, false).to_rgba())
}

impl Chat {
    pub fn new() -> Self {
        let is_input_censored = Rc::new(Cell::new(false));
        let streamer_mode = Rc::new(Cell::new(false));
        let input = LineInput::new(MAX_CHAT_LENGTH, MAX_CHAT_LENGTH);
        {
            let censored = is_input_censored.clone();
            input.set_calculate_offset_callback(Some(Box::new(move || censored.get())));
        }
        {
            let censored = is_input_censored.clone();
            let streamer = streamer_mode.clone();
            input.set_display_text_callback(Some(Box::new(move |s: &str, num_chars: usize| {
                censored.set(false);
                if streamer.get()
                    && (s.starts_with("/login ")
                        || s.starts_with("/register ")
                        || s.starts_with("/code ")
                        || s.starts_with("/timeout ")
                        || s.starts_with("/save ")
                        || s.starts_with("/load "))
                {
                    let mut censor = false;
                    let bytes = s.as_bytes();
                    let num_letters = num_chars.min(MAX_CHAT_LENGTH - 1).min(bytes.len());
                    let mut out = Vec::with_capacity(num_letters);
                    for &b in &bytes[..num_letters] {
                        if censor {
                            out.push(b'*');
                        } else {
                            out.push(b);
                        }
                        if b == b' ' {
                            censor = true;
                            censored.set(true);
                        }
                    }
                    return String::from_utf8_lossy(&out).into_owned();
                }
                s.to_owned()
            })));
        }
        Chat {
            input,
            lines: (0..MAX_LINES).map(|_| ChatLine::new()).collect(),
            current_line: 0,
            prev_score_board_showed: false,
            prev_show_chat: false,
            mode: MODE_NONE,
            show: false,
            completion_used: false,
            completion_chosen: -1,
            completion_buffer: String::new(),
            placeholder_offset: 0,
            placeholder_length: 0,
            player_completion_list: Vec::new(),
            server_commands: Vec::new(),
            server_commands_need_sorting: false,
            history_entry: None,
            history: RingBuffer::new(64 * 1024, FLAG_RECYCLE),
            pending_chat_counter: 0,
            last_chat_send: 0,
            last_sound_played: [0; 3],
            is_input_censored,
            streamer_mode,
            current_input_text: String::new(),
            editing_new_line: true,
            server_supports_command_info: false,
            enhanced: enhanced::ChatEnhancedState::default(),
        }
    }

    /// The chat lines, oldest slot first (for tests and the headless log).
    pub fn lines(&self) -> &[ChatLine] {
        &self.lines
    }

    /// `m_Show`.
    pub fn show(&self) -> bool {
        self.show
    }

    /// `m_Mode` (0 none, 1 all, 2 team).
    pub fn mode(&self) -> i32 {
        self.mode
    }

    pub fn font_size(cfg: &renet_console::Config) -> f32 {
        cfg.cl_chat_size as f32 / 10.0
    }
    pub fn message_padding_x(cfg: &renet_console::Config) -> f32 {
        Self::font_size(cfg) * (5.0 / 6.0)
    }
    pub fn message_padding_y(cfg: &renet_console::Config) -> f32 {
        Self::font_size(cfg) * (1.0 / 6.0)
    }
    pub fn message_tee_size(cfg: &renet_console::Config) -> f32 {
        Self::font_size(cfg) * (7.0 / 6.0)
    }
    pub fn message_rounding(cfg: &renet_console::Config) -> f32 {
        Self::font_size(cfg) * (1.0 / 2.0)
    }
    pub fn bubble_rounding(
        cfg: &renet_console::Config,
        ext: &renet_extented::ExtentedConfig,
    ) -> f32 {
        Self::message_rounding(cfg) * (ext.chat_bubble_rounding.clamp(0, 100) as f32 / 100.0)
    }

    fn feed_base_x(ext: &renet_extented::ExtentedConfig) -> f32 {
        if ext.chat_scroll != 0 && ext.chat_scrollbar_side == CHAT_SCROLLBAR_LEFT {
            5.0 + CHAT_SCROLLBAR_LEFT_SHIFT
        } else {
            5.0
        }
    }

    fn chat_box_width(cfg: &renet_console::Config, is_score_board_open: bool, font_size: f32) -> f32 {
        if is_score_board_open {
            85.0f32.max(font_size * 85.0 / 6.0)
        } else {
            cfg.cl_chat_width as f32
        }
    }

    /// `RegisterCommand`.
    fn register_command(&mut self, name: &str, params: &str, help_text: &str) {
        // Don't allow duplicate commands.
        if self.server_commands.iter().any(|c| c.name == name) {
            return;
        }
        self.server_commands.push(Command {
            name: crate::util::str_copy(name, 32),
            params: crate::util::str_copy(params, 96),
            help_text: crate::util::str_copy(help_text, 96),
        });
        self.server_commands_need_sorting = true;
    }

    /// `UnregisterCommand`.
    fn unregister_command(&mut self, name: &str) {
        self.server_commands.retain(|c| c.name != name);
    }

    /// `RebuildChat`.
    pub fn rebuild_chat(&mut self, ctx: &Ctx<'_>) {
        let mut gfx = ctx.media.graphics.borrow_mut();
        let text_rc = ctx.media.text.clone();
        let mut text = text_rc.as_ref().map(|t| t.borrow_mut());
        for line in self
            .lines
            .iter_mut()
            .chain(self.enhanced.older_lines.iter_mut())
        {
            if !line.initialized {
                continue;
            }
            if let Some(text) = text.as_mut() {
                text.delete_text_container(&mut gfx, &mut line.text_container_index);
            }
            gfx.delete_quad_container(&mut line.quad_container_index);
            // recalculate sizes
            line.y_offset = [-1.0; 2];
        }
    }

    /// `ClearLines`.
    fn clear_lines(&mut self, ctx: &Ctx<'_>) {
        let mut gfx = ctx.media.graphics.borrow_mut();
        let text_rc = ctx.media.text.clone();
        let mut text = text_rc.as_ref().map(|t| t.borrow_mut());
        for line in &mut self.lines {
            line.reset(text.as_deref_mut(), &mut gfx);
        }
        self.enhanced
            .end_session(Some(&ctx.client.storage), &mut gfx, text.as_deref_mut());
        self.prev_score_board_showed = false;
        self.prev_show_chat = false;
    }

    /// `Reset`.
    pub fn reset(&mut self, ctx: &mut Ctx<'_>) {
        self.clear_lines(ctx);

        self.show = false;
        self.completion_used = false;
        self.completion_chosen = -1;
        self.completion_buffer.clear();
        self.placeholder_offset = 0;
        self.placeholder_length = 0;
        self.history_entry = None;
        self.pending_chat_counter = 0;
        self.last_chat_send = 0;
        self.current_line = 0;
        self.is_input_censored.set(false);
        self.editing_new_line = true;
        self.server_supports_command_info = false;
        self.server_commands_need_sorting = false;
        self.current_input_text.clear();
        self.disable_mode(ctx);
        self.server_commands.clear();
        self.last_sound_played = [0; 3];
        self.enhanced.reset();
        ctx.gs.floating_chat.reset();
    }

    /// Returns `(chat_open, is_team, displayed_input)` for local floating chat preview.
    pub fn floating_typing_state(&self) -> (bool, bool, String) {
        if self.mode == MODE_NONE {
            return (false, false, String::new());
        }
        let text = if self.enhanced.is_pending_visible_input_translate() {
            localize("Translating...")
        } else {
            self.input.displayed_string()
        };
        (true, self.mode == MODE_TEAM, text)
    }

    pub fn raw_input_string(&self) -> String {
        if self.mode == MODE_NONE {
            String::new()
        } else {
            self.input.displayed_string()
        }
    }

    /// `EnableMode(Team)`.
    pub fn enable_mode(&mut self, ctx: &mut Ctx<'_>, team: i32) {
        if ctx.client.state() == ClientState::DemoPlayback {
            return;
        }

        if self.mode == MODE_NONE {
            let (
                enabled,
                allow_wall_hook,
                allow_solid_below,
                allow_frozen,
                disallow_on_players,
                notify,
            ) = (
                ctx.gs.extented.block_chat_in_air != 0,
                ctx.gs.extented.block_chat_allow_wall_hook != 0,
                ctx.gs.extented.block_chat_allow_solid_below != 0,
                ctx.gs.extented.block_chat_allow_frozen != 0,
                ctx.gs.extented.block_chat_disallow_on_players != 0,
                ctx.gs.extented.block_chat_notify != 0,
            );
            if Self::try_air_block(
                ctx,
                enabled,
                allow_wall_hook,
                allow_solid_below,
                allow_frozen,
                disallow_on_players,
                notify,
                "Cannot open chat while in midair",
                renet_ui::font_icon::COMMENT_SLASH,
                "air_block_chat",
            ) {
                return;
            }
            self.mode = if team != 0 { MODE_TEAM } else { MODE_ALL };

            self.completion_chosen = -1;
            self.completion_used = false;
            self.enhanced.input_anim.clear_caret();
            self.input.activate(
                &mut EngineUiInput(&mut *ctx.client.input),
                InputPriority::Chat,
            );
        }
    }

    /// `DisableMode`.
    pub fn disable_mode(&mut self, ctx: &mut Ctx<'_>) {
        if self.mode != MODE_NONE {
            self.mode = MODE_NONE;
            self.enhanced.picker.reset();
            self.enhanced.text_select.reset();
            self.enhanced.multi_select.reset();
            self.enhanced.scroll.reset();
            self.enhanced.menu_target_slot = None;
            self.enhanced.sync_mouse_cursor(ctx, false);
            self.enhanced.input_anim.clear_caret();
            self.input
                .deactivate(&mut EngineUiInput(&mut *ctx.client.input));
            if let Some(orig) = self.enhanced.cancel_non_instant_input_translate() {
                self.input.set(&orig);
                self.input.set_cursor_offset(orig.len());
            }
        }
    }

    /// `EnsureCoherentFontSize`.
    pub fn ensure_coherent_font_size(cfg: &mut renet_console::Config) {
        // Adjust font size based on width
        if cfg.cl_chat_width as f32 / cfg.cl_chat_size as f32 >= CHAT_FONTSIZE_WIDTH_RATIO {
            return;
        }
        // We want to keep a ration between font size and font width so that we don't have a weird rendering
        cfg.cl_chat_size = (cfg.cl_chat_width as f32 / CHAT_FONTSIZE_WIDTH_RATIO) as i32;
    }

    /// `EnsureCoherentWidth`.
    pub fn ensure_coherent_width(cfg: &mut renet_console::Config) {
        // Adjust width based on font size
        if cfg.cl_chat_width as f32 / cfg.cl_chat_size as f32 >= CHAT_FONTSIZE_WIDTH_RATIO {
            return;
        }
        // We want to keep a ration between font size and font width so that we don't have a weird rendering
        cfg.cl_chat_width = (CHAT_FONTSIZE_WIDTH_RATIO * cfg.cl_chat_size as f32) as i32;
    }

    fn play_gui_sound(ctx: &mut Ctx<'_>, sound: i32) {
        let mut s = ctx.comps.sounds.take().expect("sounds busy");
        s.play(ctx, renet_sound::components::CHN_GUI, sound, 1.0);
        ctx.comps.sounds = Some(s);
    }

    fn print_line(
        line: &ChatLine,
        cfg: &renet_console::Config,
        name_override: Option<&str>,
        text_override: Option<&str>,
    ) {
        let chat_log_color = if line.highlighted {
            hsla(cfg.cl_message_highlight_color)
        } else if line.friend && cfg.cl_message_friend != 0 {
            hsla(cfg.cl_message_friend_color)
        } else if line.team {
            hsla(cfg.cl_message_team_color)
        } else if line.client_id == SERVER_MSG {
            hsla(cfg.cl_message_system_color)
        } else if line.client_id == CLIENT_MSG {
            hsla(cfg.cl_message_client_color)
        } else {
            // regular message
            hsla(cfg.cl_message_color)
        };
        // color_cast<LOG_COLOR>
        let c = |v: f32| (v * 255.0 + 0.5) as u8;
        let log_color = [
            c(chat_log_color.r),
            c(chat_log_color.g),
            c(chat_log_color.b),
        ];
        let from = if line.whisper {
            "chat/whisper"
        } else if line.team {
            "chat/team"
        } else if line.client_id == SERVER_MSG {
            "chat/server"
        } else if line.client_id == CLIENT_MSG {
            "chat/client"
        } else {
            "chat/all"
        };
        let log_name = name_override.unwrap_or(&line.name);
        let log_text = text_override.unwrap_or(&line.text);
        renet_client::logger::log_with_color(
            renet_client::logger::Level::Info,
            from,
            &format!(
                "{}{}{}",
                log_name,
                if line.client_id >= 0 { ": " } else { "" },
                log_text
            ),
            Some(log_color),
        );
    }

    fn print_muted_line(client_name: &str, team: i32, line: &str) {
        let from = if team == TEAM_WHISPER_RECV {
            "chat/whisper"
        } else if team == 1 {
            "chat/team"
        } else {
            "chat/all"
        };
        renet_client::logger::log_with_color(
            renet_client::logger::Level::Info,
            from,
            &format!("[muted] {client_name}: {line}"),
            Some([160, 160, 160]),
        );
    }

    /// `SendChatQueued`.
    fn send_chat_queued(&mut self, ctx: &mut Ctx<'_>, line: &str) {
        let team = if self.mode == MODE_ALL { 0 } else { 1 };
        self.send_chat_queued_team(ctx, team, line);
    }

    fn send_chat_queued_team(&mut self, ctx: &mut Ctx<'_>, team: i32, line: &str) {
        if line.is_empty() {
            return;
        }

        let mut add_entry = false;

        if self.last_chat_send + time_freq() < time_get() {
            self.send_chat(ctx, team, line);
            add_entry = true;
        } else if self.pending_chat_counter < 3 {
            self.pending_chat_counter += 1;
            add_entry = true;
        }

        if add_entry {
            self.history
                .allocate(HISTORY_ENTRY_SIZE + line.len(), (team, line.to_owned()));
        }
    }

    fn maybe_send_auto_reply(
        &mut self,
        ctx: &mut Ctx<'_>,
        client_id: i32,
        team: i32,
        is_muted: bool,
    ) {
        if ctx.client.state() != ClientState::Online
            || client_id < 0
            || team == TEAM_WHISPER_SEND
            || client_id == ctx.gs.local_ids[0]
            || client_id == ctx.gs.local_ids[1]
        {
            return;
        }
        let sender_name = ctx.gs.clients[client_id as usize].name.clone();
        let window_active = ctx.client.graphics.window_active();
        let ext = &ctx.gs.extented;
        let Some((reply_team, reply_line)) = renet_extented::build_auto_reply(
            &sender_name,
            team,
            is_muted,
            window_active,
            ext.auto_reply_muted != 0,
            &ext.auto_reply_muted_text,
            ext.auto_reply_tabbed != 0,
            &ext.auto_reply_tabbed_text,
        ) else {
            return;
        };
        let now_s = time_get() as f64 / time_freq().max(1) as f64;
        if ctx.gs.auto_reply_tracker.try_acquire(now_s, client_id as usize) {
            self.send_chat_queued_team(ctx, reply_team, &reply_line);
        }
    }

    fn try_start_input_translation(&mut self, ctx: &mut Ctx<'_>, line: &str) -> bool {
        let Some(cmd) = renet_extented::parse_translate_input_command(
            line,
            &ctx.gs.extented.chat_translate_cmd,
        ) else {
            return false;
        };
        let original = line.trim();
        let team = if self.mode == MODE_ALL { 0 } else { 1 };
        let instant = ctx.gs.extented.chat_translate_instant != 0;
        if !self
            .enhanced
            .spawn_input_translate_job(ctx, original, cmd.text, cmd.lang, team, instant)
        {
            return false;
        }
        self.enhanced.translate_undo_input = None;
        if instant {
            let share = ctx.gs.extented.chat_draft_share_modes != 0;
            self.enhanced.drafts.clear(team != 0, share);
            self.history_entry = None;
            self.editing_new_line = true;
            self.disable_mode(ctx);
            ctx.cmds
                .push_ctx(|ctx| ctx.for_all(|c, ctx| c.on_release(ctx)));
            self.input.clear();
        } else {
            let pending = localize("Translating...");
            self.input.set(&pending);
            self.input.set_cursor_offset(pending.len());
            self.input.select_nothing();
        }
        true
    }

    fn apply_input_translation_result(
        &mut self,
        ctx: &mut Ctx<'_>,
        res: enhanced::InputTranslateResult,
    ) {
        match res {
            enhanced::InputTranslateResult::Ready {
                text,
                original_input,
                team,
                instant,
            } => {
                if instant {
                    let capped = truncate_utf8_bytes(&text, MAX_CHAT_LENGTH - 1);
                    self.send_chat_queued_team(ctx, team, capped);
                } else if self.mode != MODE_NONE {
                    self.enhanced.translate_undo_input = Some(original_input);
                    self.input.set(&text);
                    let len = self.input.string().len();
                    self.input.set_cursor_offset(len);
                    self.input.select_nothing();
                }
            }
            enhanced::InputTranslateResult::Error {
                message,
                original_input,
                instant,
            } => {
                if !instant && self.mode != MODE_NONE {
                    self.input.set(&original_input);
                    let len = self.input.string().len();
                    self.input.set_cursor_offset(len);
                }
                if !message.is_empty() {
                    self.echo(ctx, &message);
                }
            }
        }
    }

    fn slot_line_mut(&mut self, slot: usize) -> Option<&mut ChatLine> {
        if slot < MAX_LINES {
            let line = &mut self.lines[slot];
            line.initialized.then_some(line)
        } else {
            self.enhanced.older_lines.get_mut(slot - MAX_LINES)
        }
    }

    fn start_translations(&mut self, ctx: &mut Ctx<'_>, slots: &[usize]) {
        if slots.is_empty() {
            return;
        }
        let all_revertable = slots.iter().all(|&slot| {
            self.slot_line_mut(slot)
                .and_then(|l| l.translation.as_ref())
                .is_some_and(|st| {
                    matches!(
                        &*st.borrow(),
                        renet_extented::ChatTranslationState::Ready { .. }
                            | renet_extented::ChatTranslationState::Error(_)
                    )
                })
        });
        if all_revertable {
            for &slot in slots {
                if let Some(line) = self.slot_line_mut(slot) {
                    line.translation = None;
                }
            }
            self.rebuild_chat(ctx);
            return;
        }

        let target_lang = enhanced::resolve_client_translate_target(ctx);
        let strip_srv = ctx.gs.extented.chat_strip_server_prefix != 0;
        let strip_dash = ctx.gs.extented.chat_strip_echo_dash != 0;
        let mut started = false;
        for &slot in slots {
            let clean_text = {
                let Some(line) = self.slot_line_mut(slot) else {
                    continue;
                };
                let (_, clean) =
                    strip_chat_prefixes(line.client_id, strip_srv, strip_dash, &line.name, &line.text);
                clean.to_owned()
            };
            if clean_text.is_empty() {
                continue;
            }
            if let Some(st) = self.enhanced.spawn_translate_job(ctx, &clean_text, &target_lang)
                && let Some(line) = self.slot_line_mut(slot)
            {
                line.translation = Some(st);
                started = true;
            }
        }
        if started {
            self.rebuild_chat(ctx);
        }
    }

    /// Reads older session messages into `enhanced.older_lines` when scrolled past `MAX_LINES`.
    fn sync_older_lines(&mut self, ctx: &mut Ctx<'_>) {
        let total = self.enhanced.session.total_count();
        if ctx.gs.extented.chat_scroll == 0
            || self.mode == MODE_NONE
            || total <= MAX_LINES
            || self.enhanced.older_loaded_count == total
        {
            return;
        }
        let records = self.enhanced.session.load_older_records(MAX_LINES);
        let mut built = Vec::with_capacity(records.len());
        for rec in &records {
            built.push(build_chat_line_from_record(ctx, rec));
        }
        let gfx_rc = ctx.media.graphics.clone();
        let text_rc = ctx.media.text.clone();
        {
            let mut gfx = gfx_rc.borrow_mut();
            let mut text = text_rc.as_ref().map(|t| t.borrow_mut());
            self.enhanced.clear_older_lines(&mut gfx, text.as_deref_mut());
        }
        self.enhanced.older_lines = built;
        self.enhanced.older_loaded_count = total;
    }

    /// `OnPrepareLines(y)`.
    fn on_prepare_lines(
        &mut self,
        ctx: &Ctx<'_>,
        gfx: &mut Graphics,
        text: &mut TextRender,
        mut y: f32,
        scoreboard_active: bool,
    ) {
        let cfg = ctx.config();
        let x = Self::feed_base_x(&ctx.gs.extented);
        let font_size = Self::font_size(cfg);

        // only assume scoreboard when screen ratio is widescreen(something around 16:9)
        let is_score_board_open = scoreboard_active && gfx.screen_aspect() > 1.7;
        let show_large_area =
            self.show || (self.mode != MODE_NONE && cfg.cl_showchat == 1) || cfg.cl_showchat == 2;
        let ext_layout = (
            ctx.gs.extented.chat_strip_server_prefix,
            ctx.gs.extented.chat_strip_echo_dash,
            ctx.gs.extented.chat_hide_ids,
            ctx.gs.extented.chat_accent_stripe,
            ctx.gs.extented.chat_bubble_rounding,
            ctx.gs.extented.chat_scroll,
            ctx.gs.extented.chat_scrollbar_side,
        );
        let ext_changed = ext_layout != self.enhanced.last_ext_layout;
        self.enhanced.last_ext_layout = ext_layout;
        let force_recreate = ext_changed
            || is_score_board_open != self.prev_score_board_showed
            || show_large_area != self.prev_show_chat;
        self.prev_score_board_showed = is_score_board_open;
        self.prev_show_chat = show_large_area;

        let tee_size = Self::message_tee_size(cfg) as i32 as f32;
        let mut real_msg_padding_x = Self::message_padding_x(cfg);
        let mut real_msg_padding_y = Self::message_padding_y(cfg);
        let mut real_msg_padding_tee = tee_size + MESSAGE_TEE_PADDING_RIGHT;

        if cfg.cl_chat_old != 0 {
            real_msg_padding_x = 0.0;
            real_msg_padding_y = 0.0;
            real_msg_padding_tee = 0.0;
        }

        let accent_enabled = ctx.gs.extented.chat_accent_stripe != 0 && cfg.cl_chat_old == 0;
        let accent_shift = if accent_enabled {
            chat_accent_bar_width(real_msg_padding_x)
        } else {
            0.0
        };

        let now = time_get();
        let line_width = Self::chat_box_width(cfg, is_score_board_open, font_size)
            - (real_msg_padding_x * 1.5)
            - real_msg_padding_tee
            - accent_shift;

        let height_limit = if is_score_board_open {
            180.0
        } else if self.prev_show_chat {
            50.0
        } else {
            200.0
        };
        let begin = x;
        let text_begin = begin + real_msg_padding_x / 2.0 + accent_shift;
        let offset_type = if is_score_board_open { 1 } else { 0 };
        let scroll_active = self.mode != MODE_NONE && ctx.gs.extented.chat_scroll != 0;
        let bubble_gap = if cfg.cl_chat_old == 0 {
            ctx.gs.extented.chat_bubble_gap.clamp(0, 6) as f32
        } else {
            0.0
        };
        let y_start = y;
        let viewport_h = (y_start - height_limit).max(1.0);
        if scroll_active {
            y += self.enhanced.scroll.current;
        }
        let mut total_h = 0.0f32;
        let mut total_lines = 0usize;

        let params = LinePrepareParams {
            cfg,
            ext: &ctx.gs.extented,
            font_size,
            line_width,
            begin,
            text_begin,
            real_msg_padding_x,
            real_msg_padding_y,
            real_msg_padding_tee,
            accent_shift,
            offset_type,
            is_score_board_open,
            ext_changed,
            force_recreate,
        };

        for i in 0..MAX_LINES {
            let idx = (self.current_line + MAX_LINES - i) % MAX_LINES;
            let line = &mut self.lines[idx];
            if !line.initialized {
                break;
            }
            if now > line.time + 16 * time_freq() && !self.prev_show_chat && !scroll_active {
                break;
            }
            let h = prepare_single_chat_line(
                ctx,
                gfx,
                text,
                line,
                y,
                !scroll_active || (y >= height_limit - 30.0 && y - line.y_offset[offset_type].max(0.0) <= y_start + 30.0),
                &params,
            );
            y -= h;
            total_h += h + bubble_gap;
            total_lines += 1;
            if scroll_active {
                y -= bubble_gap;
            } else if y < height_limit {
                break;
            }
        }

        if scroll_active {
            for line in self.enhanced.older_lines.iter_mut().rev() {
                let near_viewport = y >= height_limit - 30.0
                    && y - line.y_offset[offset_type].max(0.0) <= y_start + 30.0;
                let h = prepare_single_chat_line(ctx, gfx, text, line, y, near_viewport, &params);
                y -= h + bubble_gap;
                total_h += h + bubble_gap;
                total_lines += 1;
            }
            if total_lines > 0 {
                total_h = (total_h - bubble_gap).max(0.0);
            }
            self.enhanced.scroll.max_scroll = (total_h - viewport_h).max(0.0);
        } else {
            self.enhanced.scroll.max_scroll = 0.0;
        }

        text.set_text_color(DEFAULT_TEXT_COLOR);
    }

    /// The `m_Mode != MODE_NONE` part of `OnRender`: the input line.
    #[allow(clippy::too_many_arguments)]
    fn render_input(
        &mut self,
        ctx: &mut Ctx<'_>,
        render_mode: i32,
        mut x: f32,
        y: f32,
        scaled_font_size: f32,
        width: f32,
        height: f32,
        open_factor: f32,
        dt: f32,
    ) {
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.borrow_mut();
        let (gfx, text) = (&mut *gfx, &mut *text);

        let mut layout_shift = 0.0;
        if ctx.gs.extented.chat_show_layout != 0 {
            let code = ctx.client.input.keyboard_layout_code();
            let badge = if code.is_empty() { "EN" } else { &code };
            layout_shift = render_chat_layout_badge(gfx, text, x, y, scaled_font_size, badge, open_factor);
            x += layout_shift;
        }

        let mut label_color = DEFAULT_TEXT_COLOR;
        label_color.a *= open_factor;
        let mut label_outline = DEFAULT_TEXT_OUTLINE_COLOR;
        label_outline.a *= open_factor;
        text.set_text_color(label_color);
        text.set_text_outline_color(label_outline);

        // render chat input
        let mut input_cursor = TextCursor::default();
        input_cursor.set_position(GVec2::new(x, y));
        input_cursor.font_size = scaled_font_size;
        input_cursor.line_width = (width - 190.0 - layout_shift).max(40.0);

        let label = if render_mode == MODE_ALL {
            localize("All")
        } else if render_mode == MODE_TEAM {
            localize("Team")
        } else {
            localize("Chat")
        };
        text.text_ex(gfx, &mut input_cursor, &label, None);
        text.text_ex(gfx, &mut input_cursor, ": ", None);
        text.set_text_color(DEFAULT_TEXT_COLOR);
        text.set_text_outline_color(DEFAULT_TEXT_OUTLINE_COLOR);

        let message_max_width = input_cursor.line_width - (input_cursor.x - input_cursor.start_x);
        let clipping_rect = UiRect::new(
            input_cursor.x,
            input_cursor.y,
            message_max_width,
            2.25 * input_cursor.font_size,
        );
        let x_scale = gfx.screen_width() as f32 / width;
        let y_scale = gfx.screen_height() as f32 / height;
        gfx.clip_enable(
            (clipping_rect.x * x_scale) as i32,
            (clipping_rect.y * y_scale) as i32,
            (clipping_rect.w * x_scale) as i32,
            (clipping_rect.h * y_scale) as i32,
        );

        self.enhanced.input_clip_rect = Some((
            clipping_rect.x,
            clipping_rect.y,
            clipping_rect.w,
            clipping_rect.h,
        ));
        let mut scroll_offset = self.input.scroll_offset();
        let mut scroll_offset_change = self.input.scroll_offset_change();
        let mut input_sel = self.input.mouse_selection();
        if input_sel.selecting
            && (scroll_offset - self.enhanced.input_scroll_offset).abs() > f32::EPSILON
        {
            input_sel.press_mouse.y -= scroll_offset - self.enhanced.input_scroll_offset;
            self.input.set_mouse_selection(input_sel);
        }
        self.enhanced.input_scroll_offset = scroll_offset;

        let mut ui_input = EngineUiInput(&mut *ctx.client.input);
        if self.mode != MODE_NONE {
            self.input.activate(&mut ui_input, InputPriority::Chat);
        }
        let input_cursor_rect =
            UiRect::new(input_cursor.x, input_cursor.y - scroll_offset, 0.0, 0.0);
        let was_changed = self.input.was_changed();
        let was_cursor_changed = self.input.was_cursor_changed();
        let changed = was_changed || was_cursor_changed;

        let anim_typing = ctx.gs.extented.chat_anim_typing != 0;
        let anim_cursor = ctx.gs.extented.chat_anim_cursor != 0;
        let selecting_input =
            self.input.mouse_selection().selecting || self.input.selection_length() != 0;
        let custom_input_render = (anim_typing
            || anim_cursor
            || (ctx.gs.extented.chat_anim_open != 0 && open_factor < 0.999))
            && !renet_ui::UiInput::has_composition(&ui_input)
            && !selecting_input;

        let (bounding_box, caret_pos_y) = if custom_input_render {
            self.input.mark_rendered();
            let raw = self.input.string().to_owned();
            let display = mask_streamer_input(&raw, self.streamer_mode.get());
            let cursor_bytes = self.input.cursor_offset().min(display.len());
            let caret_chars = display[..cursor_bytes].chars().count();
            let bbox = text.text_bounding_box(
                gfx,
                input_cursor.font_size,
                &display,
                None,
                message_max_width,
                0.0,
                0,
            );
            let (_, ty) = enhanced::render_animated_input_text(
                &mut self.enhanced,
                gfx,
                text,
                &display,
                (input_cursor_rect.x, input_cursor_rect.y),
                input_cursor.font_size,
                message_max_width,
                caret_chars,
                anim_typing,
                anim_cursor,
                open_factor,
                dt,
                changed,
            );
            (bbox, ty)
        } else {
            text.set_text_selection_color(ColorRgba::new(1.0, 1.0, 1.0, 0.28 * open_factor));
            let bbox = self.input.render(
                gfx,
                text,
                &mut ui_input,
                &input_cursor_rect,
                input_cursor.font_size,
                renet_text::TEXTALIGN_TL,
                changed,
                message_max_width,
                0.0,
                &[],
            );
            text.set_text_selection_color(renet_text::DEFAULT_TEXT_SELECTION_COLOR);
            (bbox, self.input.caret_position().y)
        };

        gfx.clip_disable();

        // Scroll up or down to keep the caret inside the clipping rect
        let caret_position_y = caret_pos_y - scroll_offset_change;
        if caret_position_y < clipping_rect.y {
            scroll_offset_change -= clipping_rect.y - caret_position_y;
        } else if caret_position_y + input_cursor.font_size > clipping_rect.y + clipping_rect.h {
            scroll_offset_change +=
                caret_position_y + input_cursor.font_size - (clipping_rect.y + clipping_rect.h);
        }

        {
            let ui_client = EngineUiClient::from_client(ctx.client);
            let mut ui = ctx.media.ui.borrow_mut();
            let mut ui_input = EngineUiInput(&mut *ctx.client.input);
            let uictx = ui.ctx(gfx, text, &mut ui_input, &ui_client);
            uictx.do_smooth_scroll_logic(
                &mut scroll_offset,
                &mut scroll_offset_change,
                clipping_rect.h,
                bounding_box.h,
                false,
                1.0,
            );
        }

        self.input.set_scroll_offset(scroll_offset);
        self.input.set_scroll_offset_change(scroll_offset_change);

        // Autocompletion hint
        let s = self.input.string().to_owned();
        if s.starts_with('/') && s.len() > 1 && !self.server_commands.is_empty() {
            let fix_layout = ctx.gs.extented.chat_fix_layout != 0;
            let runtime_map = ctx.client.input.keyboard_layout_reverse_map();
            let hint_suffix = if ctx.gs.extented.chat_command_hints != 0 {
                self.enhanced
                    .inline_command_suffix(&self.server_commands, &s, fix_layout, runtime_map)
                    .map(str::to_owned)
            } else {
                None
            };
            let rest = hint_suffix.or_else(|| {
                let raw_q = &s[1..];
                let q = renet_extented::resolve_slash_prefix(
                    raw_q,
                    self.server_commands.iter().map(|c| c.name.as_str()),
                    runtime_map,
                    fix_layout,
                );
                self.server_commands.iter().find_map(|command| {
                    renet_engine::strutil::startswith_nocase(command.name.as_bytes(), q.as_bytes())
                        .and_then(|_| command.name.get(q.len()..).map(str::to_owned))
                })
            });
            if let Some(rest) = rest {
                input_cursor.x += text.text_width(
                    gfx,
                    input_cursor.font_size,
                    &s,
                    None,
                    input_cursor.line_width,
                    0,
                );
                input_cursor.y = caret_pos_y;
                text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 0.5 * open_factor));
                text.text_ex(gfx, &mut input_cursor, &rest, None);
                text.set_text_color(DEFAULT_TEXT_COLOR);
            }
        }
    }

    /// `OnInput` while the chat is open.
    fn handle_input(&mut self, ctx: &mut Ctx<'_>, event: &renet_client::input::InputEvent) -> bool {
        use renet_client::input::FLAG_PRESS;
        if self.mode == MODE_NONE {
            return false;
        }
        if let Some(picked) = self.enhanced.picker.handle_input(ctx, event) {
            if let Some(cid) = picked {
                let name = ctx.gs.clients[cid as usize].name.clone();
                if !name.is_empty() {
                    self.insert_player_name_at_cursor(&name);
                }
            }
            return true;
        }

        let press = event.flags & FLAG_PRESS != 0;
        let release = event.flags & renet_client::input::FLAG_RELEASE != 0;
        if ctx.gs.extented.chat_multi_select != 0 {
            if !self.enhanced.multi_select.is_holding()
                && press
                && enhanced::is_multi_select_bind_key(ctx, event.key)
            {
                self.enhanced.multi_select.hold_key = Some(event.key);
                return true;
            }
            if release && Some(event.key) == self.enhanced.multi_select.hold_key {
                self.enhanced.multi_select.hold_key = None;
                self.enhanced.multi_select.drag_target_state = None;
                return true;
            }
        } else {
            self.enhanced.multi_select.reset();
        }

        if press && ctx.gs.extented.chat_command_hints != 0 {
            self.sort_server_commands();
            let input_str = self.input.string().to_owned();
            let mouse_chat = self.enhanced.chat_mouse_pos(ctx);
            let fix_layout = ctx.gs.extented.chat_fix_layout != 0;
            let runtime_map = ctx.client.input.keyboard_layout_reverse_map().to_vec();
            match self.enhanced.handle_command_key(
                &self.server_commands,
                &input_str,
                event.key,
                mouse_chat,
                fix_layout,
                &runtime_map,
            ) {
                enhanced::CommandInputAction::Consumed => return true,
                enhanced::CommandInputAction::Insert(cmd_line) => {
                    self.input.set(&cmd_line);
                    self.input.set_cursor_offset(cmd_line.len());
                    self.completion_chosen = -1;
                    self.completion_used = false;
                    return true;
                }
                enhanced::CommandInputAction::NotHandled => {}
            }
        }

        if self.enhanced.multi_select.is_holding() && event.key == KEY_MOUSE_1 {
            if press {
                if let Some((mx, my)) = self.enhanced.chat_mouse_pos(ctx)
                    && let Some(b) = find_hovered_bubble(&self.enhanced.visible_bubbles, mx, my)
                {
                    let next = !self.enhanced.multi_select.contains(b.slot);
                    self.enhanced.multi_select.set_slot(b.slot, next);
                    self.enhanced.multi_select.drag_target_state = Some(next);
                }
                return true;
            }
            if release {
                self.enhanced.multi_select.drag_target_state = None;
                return true;
            }
        }

        if ctx.gs.extented.chat_scroll != 0
            && !self.enhanced.popup.borrow().rendered_this_frame
            && let Some((mx, my)) = self.enhanced.chat_mouse_pos(ctx)
        {
            if press
                && (event.key == KEY_MOUSE_WHEEL_UP || event.key == KEY_MOUSE_WHEEL_DOWN)
                && !enhanced::inside_opt_rect(self.enhanced.cmd_popup_rect, Some((mx, my)))
                && (enhanced::inside_opt_rect(self.enhanced.scroll.area_rect, Some((mx, my)))
                    || enhanced::inside_opt_rect(
                        self.enhanced.scroll.scrollbar_rect,
                        Some((mx, my)),
                    ))
            {
                let cfg = ctx.config();
                let step = (Self::font_size(cfg)
                    + Self::message_padding_y(cfg)
                    + ctx.gs.extented.chat_bubble_gap.clamp(0, 6) as f32)
                    * 3.0;
                self.enhanced
                    .scroll
                    .wheel_step(step, event.key == KEY_MOUSE_WHEEL_UP);
                return true;
            }
            if event.key == KEY_MOUSE_1 {
                if press {
                    if let Some((tx, ty, tw, th)) = self.enhanced.scroll.thumb_rect
                        && mx >= tx - 1.5
                        && mx <= tx + tw + 1.5
                        && my >= ty
                        && my <= ty + th
                    {
                        self.enhanced.scroll.dragging = true;
                        self.enhanced.scroll.drag_grab_offset = my - ty;
                        return true;
                    }
                    if let Some((rx, ry, rw, rh)) = self.enhanced.scroll.scrollbar_rect
                        && mx >= rx - 1.5
                        && mx <= rx + rw + 1.5
                        && my >= ry
                        && my <= ry + rh
                    {
                        let thumb_h = self.enhanced.scroll.thumb_rect.map_or(0.0, |t| t.3);
                        self.enhanced.scroll.dragging = true;
                        self.enhanced.scroll.drag_grab_offset = thumb_h * 0.5;
                        self.enhanced.scroll.set_from_pointer_y(my);
                        return true;
                    }
                } else if release && self.enhanced.scroll.dragging {
                    self.enhanced.scroll.dragging = false;
                    return true;
                }
            }
        } else if release && self.enhanced.scroll.dragging {
            self.enhanced.scroll.dragging = false;
        }

        if event.key == KEY_MOUSE_1 && !self.enhanced.popup.borrow().rendered_this_frame {
            if press && let Some((mx, my)) = self.enhanced.chat_mouse_pos(ctx) {
                if let Some((ix, iy, iw, ih)) = self.enhanced.input_clip_rect
                    && mx >= ix
                    && mx <= ix + iw
                    && my >= iy
                    && my <= iy + ih
                {
                    self.enhanced.text_select.reset();
                    let mut sel = self.input.mouse_selection();
                    sel.selecting = true;
                    sel.press_mouse = renet_graphics::Vec2::new(mx, my);
                    sel.release_mouse = sel.press_mouse;
                    self.input.set_mouse_selection(sel);
                    return true;
                }
                if self.input.has_selection() {
                    self.input.select_nothing();
                }
            }
            if release && self.input.mouse_selection().selecting {
                let mut sel = self.input.mouse_selection();
                if let Some((mx, my)) = self.enhanced.chat_mouse_pos(ctx) {
                    let ry = if let Some((_, iy, _, ih)) = self.enhanced.input_clip_rect {
                        my.clamp(iy + 1.0, (iy + ih - 1.0).max(iy + 1.0))
                    } else {
                        my
                    };
                    sel.release_mouse = renet_graphics::Vec2::new(mx, ry);
                }
                sel.selecting = false;
                self.input.set_mouse_selection(sel);
                return true;
            }
        }

        if ctx.gs.extented.chat_text_select != 0 && event.key == KEY_MOUSE_1 {
            if press
                && !self.enhanced.popup.borrow().rendered_this_frame
                && let Some((mx, my)) = self.enhanced.chat_mouse_pos(ctx)
            {
                if find_hovered_bubble(&self.enhanced.visible_bubbles, mx, my).is_some() {
                    self.enhanced.text_select.active = true;
                    self.enhanced.text_select.dragging = true;
                    self.enhanced.text_select.press_pos = (mx, my);
                    self.enhanced.text_select.release_pos = (mx, my);
                    return true;
                }
                self.enhanced.text_select.reset();
            }
            if release && self.enhanced.text_select.dragging {
                self.enhanced.text_select.dragging = false;
                if let Some((mx, my)) = self.enhanced.chat_mouse_pos(ctx) {
                    self.enhanced.text_select.release_pos = (mx, my);
                }
                return true;
            }
        }

        if press && event.key == KEY_MOUSE_2 && ctx.gs.extented.chat_actions != 0 {
            self.enhanced.try_open_context_menu(ctx, &self.lines);
            return true;
        }

        if press
            && ctx.gs.extented.chat_text_select != 0
            && ctx.client.input.modifier_is_pressed()
            && event.key == KEY_C
            && self.input.selection_length() == 0
            && !self.enhanced.text_select.selected_text.is_empty()
        {
            ctx.client
                .input
                .set_clipboard_text(&self.enhanced.text_select.selected_text);
            return true;
        }

        if press && enhanced::is_translate_undo_event(ctx, event.key)
            && !self.enhanced.is_pending_visible_input_translate()
            && let Some(orig) = self.enhanced.translate_undo_input.take()
        {
            self.input.set(&orig);
            let len = self.input.string().len();
            self.input.set_cursor_offset(len);
            self.input.select_nothing();
            return true;
        }

        if self.enhanced.is_pending_visible_input_translate() {
            if press && (event.key == KEY_RETURN || event.key == KEY_KP_ENTER) {
                return true;
            }
            if is_chat_edit_or_erase_input(ctx, event)
                && let Some(orig) = self.enhanced.cancel_non_instant_input_translate()
            {
                self.input.set(&orig);
                let len = self.input.string().len();
                self.input.set_cursor_offset(len);
                self.input.select_nothing();
                return true;
            }
            if press && (event.key == KEY_UP || event.key == KEY_DOWN) {
                self.enhanced.cancel_non_instant_input_translate();
            }
        }

        if press && event.key == KEY_ESCAPE {
            self.close_from_move(ctx);
        } else if press && (event.key == KEY_RETURN || event.key == KEY_KP_ENTER) {
            self.sort_server_commands();

            let raw_input = self.input.string().to_owned();
            let s = if ctx.gs.extented.chat_fix_layout != 0 {
                renet_extented::fix_slash_command_layout(
                    &raw_input,
                    self.server_commands.iter().map(|c| c.name.as_str()),
                    ctx.client.input.keyboard_layout_reverse_map(),
                )
                .unwrap_or(raw_input)
            } else {
                raw_input
            };
            if self.try_start_input_translation(ctx, &s) {
                return true;
            }
            let sent_team = self.mode == MODE_TEAM;
            let share = ctx.gs.extented.chat_draft_share_modes != 0;
            self.enhanced.drafts.clear(sent_team, share);
            self.enhanced.translate_undo_input = None;
            self.send_chat_queued(ctx, &s);
            self.history_entry = None;
            self.editing_new_line = true;
            self.disable_mode(ctx);
            ctx.cmds
                .push_ctx(|ctx| ctx.for_all(|c, ctx| c.on_release(ctx)));
            self.input.clear();
            return true;
        }
        if press && event.key == KEY_TAB {
            self.complete(ctx);
        } else {
            // reset name completion process
            if press && event.key != KEY_TAB && event.key != KEY_LSHIFT && event.key != KEY_RSHIFT {
                self.completion_chosen = -1;
                self.completion_used = false;
            }

            let ui_event = renet_ui::InputEvent {
                flags: event.flags,
                key: event.key,
                input_count: event.input_count,
                text: event.text.clone(),
            };
            self.input
                .process_input(&mut EngineUiInput(&mut *ctx.client.input), &ui_event);
        }

        if press && event.key == KEY_UP {
            if self.editing_new_line {
                self.current_input_text = self.input.string().to_owned();
                self.editing_new_line = false;
            }

            if let Some(entry) = self.history_entry {
                if let Some(test) = self.history.prev(entry) {
                    self.history_entry = Some(test);
                }
            } else {
                self.history_entry = self.history.last();
            }

            if let Some(entry) = self.history_entry {
                if let Some((_, t)) = self.history.get(entry) {
                    self.input.set(&t.clone());
                }
            }
        } else if press && event.key == KEY_DOWN {
            if let Some(entry) = self.history_entry {
                self.history_entry = self.history.next(entry);
            }

            if let Some(entry) = self.history_entry {
                if let Some((_, t)) = self.history.get(entry) {
                    self.input.set(&t.clone());
                }
            } else if !self.editing_new_line {
                self.input.set(&self.current_input_text.clone());
                self.editing_new_line = true;
            }
        }

        true
    }

    /// The `KEY_TAB` part of `OnInput`: name and command completion.
    fn complete(&mut self, ctx: &mut Ctx<'_>) {
        let shift_pressed = ctx.client.input.shift_is_pressed();
        let input = self.input.string().to_owned();
        let bytes = input.as_bytes();

        // fill the completion buffer
        if !self.completion_used {
            let cursor_offset = self.input.cursor_offset();
            let mut p = cursor_offset;
            let mut count = 0;
            while count < cursor_offset && bytes[p - 1] != b' ' {
                p -= 1;
                count += 1;
            }
            self.placeholder_offset = p;

            self.placeholder_length = 0;
            while p < bytes.len() && bytes[p] != b' ' {
                p += 1;
                self.placeholder_length += 1;
            }

            self.completion_buffer = str_truncate(
                &input[self.placeholder_offset.min(input.len())..],
                MAX_CHAT_LENGTH,
                self.placeholder_length,
            );
        }

        if !self.completion_used && !self.completion_buffer.starts_with('/') {
            // Create the completion list of player names through which the player can iterate
            self.player_completion_list.clear();
            for info in ctx.gs.snap.info_by_name.iter().flatten() {
                let player_name = &ctx.gs.clients[info.client_id as usize].name;
                if let Some(found) = renet_engine::strutil::utf8_find_nocase(
                    player_name.as_bytes(),
                    self.completion_buffer.as_bytes(),
                ) {
                    // The score for suggesting a player name is determined by the distance of the search input to the beginning of the player name
                    self.player_completion_list
                        .push((info.client_id, found as i32));
                }
            }
            self.player_completion_list.sort_by_key(|p| p.1);
        }

        if self.completion_buffer.starts_with('/') && !self.server_commands.is_empty() {
            let num_commands = self.server_commands.len() as i32;

            if shift_pressed && self.completion_used {
                self.completion_chosen -= 1;
            } else if !shift_pressed {
                self.completion_chosen += 1;
            }
            self.completion_chosen =
                (self.completion_chosen + 2 * num_commands) % (2 * num_commands);

            self.completion_used = true;

            let command_start = renet_extented::resolve_slash_prefix(
                &self.completion_buffer[1..],
                self.server_commands.iter().map(|c| c.name.as_str()),
                ctx.client.input.keyboard_layout_reverse_map(),
                ctx.gs.extented.chat_fix_layout != 0,
            );
            let mut completion_command: Option<usize> = None;
            for i in 0..2 * num_commands {
                let (search_type, index) = if shift_pressed {
                    (
                        ((self.completion_chosen - i + 2 * num_commands) % (2 * num_commands))
                            / num_commands,
                        (self.completion_chosen - i + num_commands).rem_euclid(num_commands),
                    )
                } else {
                    (
                        ((self.completion_chosen + i) % (2 * num_commands)) / num_commands,
                        (self.completion_chosen + i) % num_commands,
                    )
                };

                let command = &self.server_commands[index as usize];

                if renet_engine::strutil::startswith_nocase(
                    command.name.as_bytes(),
                    command_start.as_bytes(),
                )
                .is_some()
                {
                    completion_command = Some(index as usize);
                    self.completion_chosen = index + search_type * num_commands;
                    break;
                }
            }

            // insert the command
            if let Some(ci) = completion_command {
                let command = self.server_commands[ci].clone();
                // add part before the name
                let mut buf = str_truncate(&input, MAX_CHAT_LENGTH, self.placeholder_offset);

                // add the command
                str_append(&mut buf, "/", MAX_CHAT_LENGTH);
                str_append(&mut buf, &command.name, MAX_CHAT_LENGTH);

                // add separator
                let separator = if command.params.is_empty() { "" } else { " " };
                str_append(&mut buf, separator, MAX_CHAT_LENGTH);

                // add part after the name
                let after = input
                    .get(self.placeholder_offset + self.placeholder_length..)
                    .unwrap_or("");
                str_append(&mut buf, after, MAX_CHAT_LENGTH);

                self.placeholder_length = separator.len() + command.name.len() + 1;
                self.input.set(&buf);
                self.input
                    .set_cursor_offset(self.placeholder_offset + self.placeholder_length);
            }
        } else {
            // find next possible name
            let mut completion_string: Option<String> = None;
            let len = self.player_completion_list.len() as i32;
            if len > 0 {
                // We do this in a loop, if a player left the game during the repeated pressing of Tab, they are skipped
                for _ in 0..len {
                    if shift_pressed && self.completion_used {
                        self.completion_chosen -= 1;
                    } else if !shift_pressed {
                        self.completion_chosen += 1;
                    }
                    if self.completion_chosen < 0 {
                        self.completion_chosen += len;
                    }
                    self.completion_chosen %= len;
                    self.completion_used = true;

                    let data = &ctx.gs.clients
                        [self.player_completion_list[self.completion_chosen as usize].0 as usize];
                    if !data.active {
                        continue;
                    }

                    completion_string = Some(data.name.clone());
                    break;
                }
            }

            // insert the name
            if let Some(completion) = completion_string {
                self.apply_completion_name(&input, completion);
            }
        }
    }

    fn sort_server_commands(&mut self) {
        if self.server_commands_need_sorting {
            self.server_commands
                .sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
            self.server_commands_need_sorting = false;
        }
    }

    fn insert_player_name_at_cursor(&mut self, name: &str) {
        let input = self.input.string().to_owned();
        let bytes = input.as_bytes();
        let cursor = self.input.cursor_offset().min(bytes.len());
        let mut p = cursor;
        while p > 0 && bytes[p - 1] != b' ' {
            p -= 1;
        }
        self.placeholder_offset = p;
        let mut end = p;
        while end < bytes.len() && bytes[end] != b' ' {
            end += 1;
        }
        self.placeholder_length = end - p;
        self.apply_completion_name(&input, name.to_owned());
    }

    fn apply_completion_name(&mut self, input: &str, mut completion: String) {
        let mut buf = str_truncate(input, MAX_CHAT_LENGTH, self.placeholder_offset);

        if input.starts_with('/') && (completion.contains(' ') || completion.contains('"')) {
            let mut quoted = String::from("\"");
            quoted.push_str(&str_escape(&completion, 128 - 1));
            str_append(&mut quoted, "\"", 128);
            completion = quoted;
        }

        str_append(&mut buf, &completion, MAX_CHAT_LENGTH);

        let after = input
            .get(self.placeholder_offset + self.placeholder_length..)
            .unwrap_or("");
        let mut separator = "";
        if !after.starts_with(' ') {
            separator = if self.placeholder_offset == 0 {
                ": "
            } else {
                " "
            };
        } else if self.placeholder_offset == 0 {
            separator = ":";
        }
        if !separator.is_empty() {
            str_append(&mut buf, separator, MAX_CHAT_LENGTH);
        }

        str_append(&mut buf, after, MAX_CHAT_LENGTH);

        self.placeholder_length = separator.len() + completion.len();
        self.input.set(&buf);
        self.input
            .set_cursor_offset(self.placeholder_offset + self.placeholder_length);
    }
}

fn mask_streamer_input(s: &str, streamer: bool) -> String {
    if !streamer
        || !(s.starts_with("/login ")
            || s.starts_with("/register ")
            || s.starts_with("/code ")
            || s.starts_with("/timeout ")
            || s.starts_with("/save ")
            || s.starts_with("/load "))
    {
        return s.to_owned();
    }
    let mut censor = false;
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        out.push(if censor { '*' } else { ch });
        if ch == ' ' {
            censor = true;
        }
    }
    out
}

impl Component for Chat {
    crate::component_any!();

    fn on_console_init(&mut self, ctx: &mut Ctx<'_>) {
        ctx.register(
            "say",
            "r[message]",
            CFGFLAG_CLIENT,
            "Say in chat",
            |_c, r| {
                let s = r.get_string(0).to_owned();
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    crate::with_slot!(ctx, chat, |c, cx| c.send_chat(cx, 0, &s))
                }))
            },
        );
        ctx.register(
            "say_team",
            "r[message]",
            CFGFLAG_CLIENT,
            "Say in team chat",
            |_c, r| {
                let s = r.get_string(0).to_owned();
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    crate::with_slot!(ctx, chat, |c, cx| c.send_chat(cx, 1, &s))
                }))
            },
        );
        ctx.register(
            "chat",
            "s['team'|'all'] ?r[message]",
            CFGFLAG_CLIENT,
            "Enable chat with all/team mode",
            |c, r| {
                let mode = r.get_string(0).to_owned();
                let msg = r.get_string(1).to_owned();
                let reset = c.config.cl_chat_reset != 0;
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    crate::with_slot!(ctx, chat, |c, cx| {
                        if let Some(chat) = c.as_any_mut().downcast_mut::<Chat>() {
                            let was_closed = !chat.is_active();
                            match mode.as_str() {
                                "all" => chat.enable_mode(cx, 0),
                                "team" => chat.enable_mode(cx, 1),
                                _ => renet_client::logger::error(
                                    "chat",
                                    "expected all or team as mode",
                                ),
                            }
                            if !msg.is_empty() && chat.mode != MODE_NONE {
                                chat.input.set(&msg);
                            } else if cx.gs.extented.chat_save_draft != 0 {
                                if was_closed && chat.mode != MODE_NONE {
                                    let is_team = chat.mode == MODE_TEAM;
                                    let share = cx.gs.extented.chat_draft_share_modes != 0;
                                    let now_s = time_get() as f64 / time_freq().max(1) as f64;
                                    let reset_secs = cx.gs.extented.chat_draft_reset_secs;
                                    let draft = chat
                                        .enhanced
                                        .drafts
                                        .load(is_team, share, now_s, reset_secs)
                                        .to_owned();
                                    chat.input.set(&draft);
                                    chat.input.set_cursor_offset(draft.len());
                                    chat.input.select_nothing();
                                    chat.history_entry = None;
                                    chat.editing_new_line = true;
                                }
                            } else if reset && chat.mode != MODE_NONE {
                                chat.input.set(&msg);
                            }
                        }
                    })
                }))
            },
        );
        ctx.register("+show_chat", "", CFGFLAG_CLIENT, "Show chat", |_c, r| {
            let show = r.get_integer(0) != 0;
            Some(Box::new(move |ctx: &mut Ctx<'_>| {
                if let Some(chat) = ctx.comps.get::<Chat>(crate::component::ComponentId::Chat) {
                    chat.show = show;
                }
            }))
        });
        ctx.register(
            "+re_chat_player_picker",
            "",
            CFGFLAG_CLIENT,
            "Open player mention picker while chat is open",
            |_c, _r| None,
        );
        ctx.register(
            "+re_chat_multi_select",
            "",
            CFGFLAG_CLIENT,
            "Select multiple chat messages while held in open chat",
            |_c, _r| None,
        );
        ctx.register(
            "+re_chat_translate_undo",
            "",
            CFGFLAG_CLIENT,
            "Undo last chat input translation",
            |_c, _r| None,
        );
        ctx.register(
            "re_chat_translate",
            "?s['team'|'all']",
            CFGFLAG_CLIENT,
            "Open chat with the translate command pre-filled",
            |_c, r| {
                let team = i32::from(r.get_string(0) == "team");
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    crate::with_slot!(ctx, chat, |c, cx| {
                        if let Some(chat) = c.as_any_mut().downcast_mut::<Chat>() {
                            chat.enable_mode(cx, team);
                            if chat.mode == MODE_NONE {
                                return;
                            }
                            let cmd = cx.gs.extented.chat_translate_cmd.trim();
                            let prefix = if cmd.is_empty() {
                                renet_extented::DEFAULT_TRANSLATE_CMD
                            } else {
                                cmd
                            };
                            let prefill = format!("{prefix} ");
                            chat.input.set(&prefill);
                            chat.input.set_cursor_offset(prefill.len());
                            chat.input.select_nothing();
                            chat.enhanced.translate_undo_input = None;
                        }
                    })
                }))
            },
        );
        ctx.register(
            "echo",
            "r[message]",
            CFGFLAG_CLIENT | CFGFLAG_STORE,
            "Echo the text in chat window",
            |_c, r| {
                let s = r.get_string(0).to_owned();
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    crate::with_slot!(ctx, chat, |c, cx| c.echo(cx, &s))
                }))
            },
        );
        ctx.register(
            "echo_config",
            "r[config]",
            CFGFLAG_CLIENT | CFGFLAG_STORE,
            "Echo the config value in chat window",
            |_c, r| {
                let name = r.get_string(0).to_owned();
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    let def = ctx.client.config_manager.borrow().find_variable(&name);
                    let line = match def {
                        None => format!("Invalid config variable: {name}"),
                        Some(v) => String::from_utf8_lossy(
                            &v.serialize_human_readable(ctx.client.config(), 2048),
                        )
                        .into_owned(),
                    };
                    let line = crate::util::str_copy(&line, 2048);
                    crate::with_slot!(ctx, chat, |c, cx| c.echo(cx, &line))
                }))
            },
        );
        ctx.register(
            "clear_chat",
            "",
            CFGFLAG_CLIENT | CFGFLAG_STORE,
            "Clear chat messages",
            |_c, _r| {
                Some(Box::new(|ctx: &mut Ctx<'_>| {
                    crate::with_slot!(ctx, chat, |c, cx| {
                        if let Some(chat) = c.as_any_mut().downcast_mut::<Chat>() {
                            chat.clear_lines(cx);
                        }
                    })
                }))
            },
        );
    }

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        self.reset(ctx);
        ctx.chain("cl_chat_old", |_, _| {
            Some(Box::new(|ctx: &mut Ctx<'_>| {
                crate::with_slot!(ctx, chat, |c, cx| {
                    if let Some(chat) = c.as_any_mut().downcast_mut::<Chat>() {
                        chat.rebuild_chat(cx);
                    }
                })
            }))
        });
        ctx.chain("cl_chat_size", |_, _| {
            Some(Box::new(|ctx: &mut Ctx<'_>| {
                Chat::ensure_coherent_width(ctx.client.config_mut());
                crate::with_slot!(ctx, chat, |c, cx| {
                    if let Some(chat) = c.as_any_mut().downcast_mut::<Chat>() {
                        chat.rebuild_chat(cx);
                    }
                })
            }))
        });
        ctx.chain("cl_chat_width", |_, _| {
            Some(Box::new(|ctx: &mut Ctx<'_>| {
                Chat::ensure_coherent_font_size(ctx.client.config_mut());
                crate::with_slot!(ctx, chat, |c, cx| {
                    if let Some(chat) = c.as_any_mut().downcast_mut::<Chat>() {
                        chat.rebuild_chat(cx);
                    }
                })
            }))
        });
    }

    fn on_window_resize(&mut self, ctx: &mut Ctx<'_>) {
        self.rebuild_chat(ctx);
    }

    fn on_release(&mut self, _ctx: &mut Ctx<'_>) {
        self.show = false;
    }

    fn on_state_change(&mut self, ctx: &mut Ctx<'_>, new: ClientState, old: ClientState) {
        if new == ClientState::Offline || new >= ClientState::Quitting {
            let gfx_rc = ctx.media.graphics.clone();
            let text_rc = ctx.media.text.clone();
            let mut gfx = gfx_rc.borrow_mut();
            let mut text = text_rc.as_ref().map(|t| t.borrow_mut());
            self.enhanced
                .end_session(Some(&ctx.client.storage), &mut gfx, text.as_deref_mut());
        } else if old <= ClientState::Connecting {
            self.reset(ctx);
        }
        if new == ClientState::Loading || new == ClientState::Online {
            let addr = ctx.client.connect_address_string().to_owned();
            if !self.enhanced.session.is_active()
                || self.enhanced.session.server_addr() != addr
            {
                self.enhanced.session.begin_session(&ctx.client.storage, &addr);
            }
        }
    }

    fn on_shutdown(&mut self, ctx: &mut Ctx<'_>) {
        let gfx_rc = ctx.media.graphics.clone();
        let text_rc = ctx.media.text.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.as_ref().map(|t| t.borrow_mut());
        self.enhanced
            .end_session(Some(&ctx.client.storage), &mut gfx, text.as_deref_mut());
    }

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        if ctx.gs.suppress_events {
            return;
        }
        match msg {
            NetMsg::SvChat(m) => {
                self.add_line(ctx, m.client_id, m.team, &m.message);
                if ctx.client.state() != ClientState::DemoPlayback && m.client_id == SERVER_MSG {
                    crate::gameclient::chat_store_save(ctx, &m.message);
                }
            }
            NetMsg::SvCommandInfo(m) => {
                if !self.server_supports_command_info {
                    self.server_commands.clear();
                    self.server_supports_command_info = true;
                }
                self.register_command(&m.name, &m.args_format, &m.help_text);
            }
            NetMsg::SvCommandInfoRemove(m) => {
                self.unregister_command(&m.name);
            }
            _ => {}
        }
    }

    fn on_cursor_move(&mut self, ctx: &mut Ctx<'_>, x: f32, y: f32, ty: CursorType) -> bool {
        if self.enhanced.picker.handle_cursor_move(ctx, x, y, ty) {
            return true;
        }
        let need_cursor = ctx.gs.extented.chat_actions != 0
            || ctx.gs.extented.chat_text_select != 0
            || ctx.gs.extented.chat_scroll != 0
            || (ctx.gs.extented.chat_multi_select != 0 && self.enhanced.multi_select.is_holding())
            || self.enhanced.cmd_suggest.visible;
        if self.mode == MODE_NONE || !need_cursor || ctx.comps.menus().is_active() {
            return false;
        }
        let ui_ty = match ty {
            CursorType::None => renet_ui::CursorType::None,
            CursorType::Mouse => renet_ui::CursorType::Mouse,
            CursorType::Joystick => renet_ui::CursorType::Joystick,
        };
        crate::ui_glue::with_ui(ctx, |ui, _| {
            let (mut mx, mut my) = (x, y);
            ui.convert_mouse_move(&mut mx, &mut my, ui_ty);
            ui.on_cursor_move(mx, my);
        });
        if let Some((mx, my)) = self.enhanced.chat_mouse_pos(ctx) {
            if self.enhanced.scroll.dragging {
                self.enhanced.scroll.set_from_pointer_y(my);
            }
            if self.input.mouse_selection().selecting {
                let mut sel = self.input.mouse_selection();
                let ry = if let Some((_, iy, _, ih)) = self.enhanced.input_clip_rect {
                    my.clamp(iy + 1.0, (iy + ih - 1.0).max(iy + 1.0))
                } else {
                    my
                };
                sel.release_mouse = renet_graphics::Vec2::new(mx, ry);
                self.input.set_mouse_selection(sel);
            }
            if self.enhanced.text_select.dragging {
                self.enhanced.text_select.release_pos = (mx, my);
            }
            if let Some(target_state) = self.enhanced.multi_select.drag_target_state
                && let Some(b) = find_hovered_bubble(&self.enhanced.visible_bubbles, mx, my)
            {
                self.enhanced.multi_select.set_slot(b.slot, target_state);
            }
        }
        true
    }

    fn on_input(&mut self, ctx: &mut Ctx<'_>, event: &renet_client::input::InputEvent) -> bool {
        self.handle_input(ctx, event)
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return;
        }

        // send pending chat messages
        if self.pending_chat_counter > 0 && self.last_chat_send + time_freq() < time_get() {
            let mut entry = self.history.last();
            let mut i = self.pending_chat_counter - 1;
            while let Some(e) = entry {
                if i == 0 {
                    if let Some((team, t)) = self.history.get(e).cloned() {
                        self.send_chat(ctx, team, &t);
                    }
                    break;
                }
                i -= 1;
                entry = self.history.prev(e);
            }
            self.pending_chat_counter -= 1;
        }

        if ctx.gs.extented.chat_save_draft != 0 && self.mode == MODE_NONE {
            let now_s = time_get() as f64 / time_freq().max(1) as f64;
            let reset_secs = ctx.gs.extented.chat_draft_reset_secs;
            if let Some(expired_text) = self.enhanced.drafts.prune_expired(now_s, reset_secs)
                && ctx.gs.extented.chat_draft_reset_notify != 0
                && ctx.gs.extented.notify_center != 0
            {
                let ext = ctx.gs.extented.clone();
                ctx.gs.notifications.push(
                    &ext,
                    renet_extented::NotificationRequest {
                        category: renet_extented::NotificationCategory::ChatDraft,
                        title: localize("Draft reset"),
                        body: expired_text,
                        visual: renet_extented::NotificationVisual::Icon(
                            renet_extented::NotificationIcon::Font(renet_ui::font_icon::TRASH),
                        ),
                        accent_override: None,
                        dedup_key: Some("chat_draft_state".to_owned()),
                        duration_ms_override: None,
                    },
                );
            }
        }

        if self.enhanced.poll_translate_jobs() {
            self.rebuild_chat(ctx);
        }
        if let Some(res) = self.enhanced.poll_input_translate_job() {
            self.apply_input_translation_result(ctx, res);
        }
        self.streamer_mode.set(ctx.config().cl_streamer_mode != 0);
        if ctx.media.text.is_none() {
            return;
        }

        let height = 300.0;
        let width = {
            let mut gfx = ctx.media.graphics.borrow_mut();
            let width = height * gfx.screen_aspect();
            gfx.map_screen_to_size(width, height);
            width
        };

        let dt = ctx.client.render_frame_time().clamp(0.0, 0.05);
        let show_large_area = self.show
            || (self.mode != MODE_NONE && ctx.config().cl_showchat == 1)
            || ctx.config().cl_showchat == 2;
        let (render_input_line, open_factor, expand_factor) = self.enhanced.anim.update_open(
            self.mode != MODE_NONE,
            self.mode,
            show_large_area,
            ctx.gs.extented.chat_anim_open != 0,
            dt,
        );

        let font_size = Self::font_size(ctx.config());
        let x = 5.0;
        let mut y = 300.0 - 20.0 * font_size / 6.0;
        let input_y = y;
        let scaled_font_size = font_size * (8.0 / 6.0);
        if render_input_line {
            let input_mode = if self.mode != MODE_NONE {
                self.mode
            } else {
                self.enhanced.anim.last_open_mode
            };
            let slide_y = if ctx.gs.extented.chat_anim_open != 0 {
                y + (1.0 - open_factor) * 4.0
            } else {
                y
            };
            self.render_input(
                ctx,
                input_mode,
                x,
                slide_y,
                scaled_font_size,
                width,
                height,
                open_factor,
                dt,
            );
        } else {
            self.enhanced.input_clip_rect = None;
            let mut sel = self.input.mouse_selection();
            if sel.selecting {
                sel.selecting = false;
                self.input.set_mouse_selection(sel);
            }
        }

        let video = renet_video::is_current();
        if (ctx.config().cl_showchat != 0 && !video)
            || (ctx.config().cl_video_showchat != 0 && video)
        {
            y -= scaled_font_size;

            let scoreboard_active = crate::components::scoreboard::is_active(ctx);
            if ctx.media.text.is_some() {
                let scroll_active = self.mode != MODE_NONE && ctx.gs.extented.chat_scroll != 0;
                if scroll_active {
                    self.enhanced.scroll.tick(dt);
                    self.sync_older_lines(ctx);
                } else {
                    self.enhanced.scroll.scrollbar_rect = None;
                    self.enhanced.scroll.thumb_rect = None;
                    self.enhanced.scroll.area_rect = None;
                }
            }
            if let Some(text_rc) = ctx.media.text.clone() {
                let gfx_rc = ctx.media.graphics.clone();
                {
                    let mut gfx = gfx_rc.borrow_mut();
                    let mut text = text_rc.borrow_mut();
                    self.on_prepare_lines(ctx, &mut gfx, &mut text, y, scoreboard_active);
                }

                self.enhanced.visible_bubbles.clear();
                let mouse_chat = if self.mode != MODE_NONE {
                    self.enhanced.chat_mouse_pos(ctx)
                } else {
                    None
                };
                {
                    let default_tee = if ctx.gs.extented.identity_hide != 0
                        && ctx.gs.extented.identity_hide_skin != 0
                    {
                        ctx.gs.default_tee_render_info.as_ref().and_then(|def| {
                            let mut tri = def.borrow().tee_render_info;
                            tri.custom_colored_skin = true;
                            tri.color_body = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                            tri.color_feet = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                            tri.valid().then_some(tri)
                        })
                    } else {
                        None
                    };
                    let mut gfx = gfx_rc.borrow_mut();
                    let mut text = text_rc.borrow_mut();
                    let (gfx, text) = (&mut *gfx, &mut *text);
                    let cfg = ctx.config();
                    let feed_x = Self::feed_base_x(&ctx.gs.extented);
                    let is_score_board_open = scoreboard_active && gfx.screen_aspect() > 1.7;
                    let now = time_get();
                    let height_limit = if is_score_board_open {
                        180.0
                    } else if ctx.gs.extented.chat_anim_open != 0 {
                        200.0 - 150.0 * expand_factor
                    } else if self.prev_show_chat {
                        50.0
                    } else {
                        200.0
                    };
                    let show_older = self.prev_show_chat
                        || (ctx.gs.extented.chat_anim_open != 0 && expand_factor > 0.02);
                    let offset_type = if is_score_board_open { 1 } else { 0 };
                    let scroll_active = self.mode != MODE_NONE && ctx.gs.extented.chat_scroll != 0;
                    let feed_bottom_y = y;
                    let viewport_h = (feed_bottom_y - height_limit).max(1.0);
                    let effective_scroll = if scroll_active {
                        self.enhanced.scroll.current
                    } else {
                        0.0
                    };
                    if scroll_active {
                        y += effective_scroll;
                    }

                    let mut real_msg_padding_x = Self::message_padding_x(cfg);
                    let mut real_msg_padding_y = Self::message_padding_y(cfg);
                    if cfg.cl_chat_old != 0 {
                        real_msg_padding_x = 0.0;
                        real_msg_padding_y = 0.0;
                    }
                    let bubble_gap = if cfg.cl_chat_old == 0 {
                        ctx.gs.extented.chat_bubble_gap.clamp(0, 6) as f32
                    } else {
                        0.0
                    };
                    let custom_opacity = (ctx.gs.extented.chat_bubble_custom_opacity != 0)
                        .then_some(ctx.gs.extented.chat_bubble_opacity.clamp(0, 100) as f32 / 100.0);
                    let accent_enabled =
                        ctx.gs.extented.chat_accent_stripe != 0 && cfg.cl_chat_old == 0;
                    let accent_shift = if accent_enabled {
                        chat_accent_bar_width(real_msg_padding_x)
                    } else {
                        0.0
                    };
                    let mut accent_stripes = Vec::new();
                    let anim_msgs = ctx.gs.extented.chat_anim_messages != 0;
                    let rounding = Self::bubble_rounding(cfg, &ctx.gs.extented);
                    let render_config = crate::components::map_layers::render_config(ctx);
                    let rt = ctx.media.render_tools.borrow();
                    let clipped = scroll_active
                        && (effective_scroll > 0.01 || self.enhanced.scroll.max_scroll > 0.5);
                    if clipped {
                        let y_scale = gfx.screen_height() as f32 / height;
                        gfx.clip_enable(
                            0,
                            (height_limit * y_scale) as i32,
                            gfx.screen_width(),
                            (viewport_h * y_scale).max(1.0) as i32,
                        );
                    }

                    let mut rc = ChatRenderContext {
                        cfg,
                        ext: &ctx.gs.extented,
                        local_ids: ctx.gs.local_ids,
                        active_dummy: ctx.dummy(),
                        default_tee,
                        render_config: &render_config,
                        rt: rt.as_ref(),
                        now,
                        show_older,
                        scroll_active,
                        effective_scroll,
                        height_limit,
                        feed_bottom_y,
                        expand_factor,
                        offset_type,
                        feed_x,
                        font_size,
                        real_msg_padding_x,
                        real_msg_padding_y,
                        custom_opacity,
                        accent_enabled,
                        accent_shift,
                        anim_msgs,
                        rounding,
                        dt,
                        mouse_chat,
                    };

                    for i in 0..MAX_LINES {
                        let slot = (self.current_line + MAX_LINES - i) % MAX_LINES;
                        let line = &self.lines[slot];
                        if !line.initialized {
                            break;
                        }
                        if now > line.time + 16 * time_freq() && !show_older && !scroll_active {
                            break;
                        }
                        y -= line.y_offset[offset_type];
                        if !scroll_active && y < height_limit {
                            break;
                        }
                        let skip_tail = !render_single_chat_line(
                            &mut self.enhanced,
                            gfx,
                            text,
                            line,
                            slot,
                            y,
                            false,
                            &mut accent_stripes,
                            &rc,
                        );
                        y -= bubble_gap;
                        if skip_tail {
                            break;
                        }
                    }

                    if scroll_active && !self.enhanced.older_lines.is_empty() {
                        let older_lines = std::mem::take(&mut self.enhanced.older_lines);
                        for (idx, line) in older_lines.iter().enumerate().rev() {
                            let h = line.y_offset[offset_type];
                            y -= h;
                            let skip_tail = !render_single_chat_line(
                                &mut self.enhanced,
                                gfx,
                                text,
                                line,
                                MAX_LINES + idx,
                                y,
                                true,
                                &mut accent_stripes,
                                &rc,
                            );
                            y -= bubble_gap;
                            if skip_tail {
                                break;
                            }
                        }
                        self.enhanced.older_lines = older_lines;
                    }

                    let _ = &mut rc;
                    if !accent_stripes.is_empty() {
                        for g in group_accent_stripes(&accent_stripes, bubble_gap + 1.5, rounding) {
                            let radius = (g.w * 0.5).min(g.h * 0.5).min(rounding);
                            gfx.draw_rect(
                                g.x,
                                g.y,
                                g.w,
                                g.h,
                                ColorRgba::new(g.color.r, g.color.g, g.color.b, g.color.a * g.blend),
                                Corners::L,
                                radius,
                            );
                        }
                    }
                    if self.mode != MODE_NONE && ctx.gs.extented.chat_text_select != 0 {
                        enhanced::render_chat_text_selection(
                            &mut self.enhanced,
                            gfx,
                            text,
                            font_size,
                        );
                    } else {
                        self.enhanced.text_select.selected_text.clear();
                    }
                    if clipped {
                        gfx.clip_disable();
                    }

                    if scroll_active {
                        let chat_box_w = Self::chat_box_width(cfg, is_score_board_open, font_size);
                        let sb_x = if ctx.gs.extented.chat_scrollbar_side == CHAT_SCROLLBAR_LEFT {
                            4.0
                        } else {
                            (feed_x + chat_box_w + 2.0).min(width - 4.0)
                        };
                        let total_h = self.enhanced.scroll.max_scroll + viewport_h;
                        let track = (
                            sb_x,
                            height_limit + 1.0,
                            CHAT_SCROLLBAR_WIDTH,
                            (viewport_h - 2.0).max(8.0),
                        );
                        self.enhanced.scroll.area_rect =
                            Some((feed_x, height_limit, chat_box_w + 6.0, viewport_h));
                        let thumb = compute_chat_scrollbar_thumb(
                            track,
                            total_h,
                            viewport_h,
                            self.enhanced.scroll.current,
                        );
                        self.enhanced.scroll.scrollbar_rect = thumb.map(|_| track);
                        self.enhanced.scroll.thumb_rect = thumb;
                        self.enhanced.scroll.hovered =
                            enhanced::inside_opt_rect(self.enhanced.scroll.scrollbar_rect, mouse_chat);
                        enhanced::render_chat_scrollbar(gfx, &self.enhanced, open_factor);
                    }
                }
            }
        }

        if self.mode != MODE_NONE {
            self.sort_server_commands();
            let input_str = self.input.string().to_owned();
            self.enhanced.render_command_hints(
                ctx,
                &self.server_commands,
                &input_str,
                x,
                input_y,
                scaled_font_size,
                width,
                open_factor,
            );
        } else {
            self.enhanced.cmd_suggest.reset();
        }
        self.enhanced.picker.render(ctx);
        let translate_slots = self
            .enhanced
            .handle_popup_and_cursor(ctx, self.mode != MODE_NONE);
        if !translate_slots.is_empty() {
            self.start_translations(ctx, &translate_slots);
        }
    }
}

impl ChatApi for Chat {
    fn add_line(&mut self, ctx: &mut Ctx<'_>, client_id: i32, team: i32, line: &str) {
        if client_id == SERVER_MSG && !line.is_empty() {
            let trimmed = trim_chat_line(line);
            ctx.gs
                .vote_ext
                .on_server_message(&trimmed, ctx.gs.extented.keep_failed_vote_reason != 0);
        }
        let cfg = ctx.client.config();
        if line.is_empty() || (client_id == SERVER_MSG && cfg.cl_show_chat_system == 0) {
            return;
        }
        let raw_line = trim_chat_line(line);
        if raw_line.is_empty() {
            return;
        }
        let should_filter_msg = ctx.gs.extented.chat_filter != 0
            && (client_id >= 0
                || (client_id == SERVER_MSG && ctx.gs.extented.chat_filter_server != 0));
        let line = if should_filter_msg {
            ctx.gs.chat_filter.filter_text(
                &raw_line,
                ctx.gs.extented.chat_filter_char,
                ctx.gs.extented.chat_filter_whole_words != 0,
            )
        } else {
            raw_line.clone()
        };

        if client_id >= 0 {
            if ctx.gs.extented.identity_hide != 0
                && ctx.gs.extented.identity_hide_messages != 0
                && team != TEAM_WHISPER_RECV
                && crate::gameclient::is_identity_hidden_client(ctx, client_id)
            {
                return;
            }
            let local = ctx.gs.snap.local_client_id;
            let is_muted = ctx.gs.clients[client_id as usize].chat_ignore;
            let name_empty = ctx.gs.clients[client_id as usize].name.is_empty();
            if name_empty {
                return;
            }
            if is_muted {
                if ctx.gs.extented.chat_log_muted != 0 && team != TEAM_WHISPER_SEND {
                    let raw_name = &ctx.gs.clients[client_id as usize].name;
                    let console_filter = ctx.gs.extented.chat_filter != 0
                        && ctx.gs.extented.chat_filter_console != 0;
                    let log_name = if console_filter && ctx.gs.extented.chat_filter_names != 0 {
                        ctx.gs.chat_filter.filter_text(
                            raw_name,
                            ctx.gs.extented.chat_filter_char,
                            ctx.gs.extented.chat_filter_whole_words != 0,
                        )
                    } else {
                        raw_name.clone()
                    };
                    let log_line = if console_filter { &line } else { &raw_line };
                    Self::print_muted_line(&log_name, team, log_line);
                }
                let tagged_local = team == TEAM_WHISPER_RECV
                    || (team != TEAM_WHISPER_SEND
                        && ctx.gs.local_ids.iter().any(|&local_id| {
                            local_id >= 0
                                && line_should_highlight(
                                    raw_line.as_bytes(),
                                    ctx.gs.clients[local_id as usize].name.as_bytes(),
                                )
                        }));
                if tagged_local {
                    self.maybe_send_auto_reply(ctx, client_id, team, true);
                }
                return;
            }
            let c = &ctx.gs.clients[client_id as usize];
            if (local != client_id && cfg.cl_show_chat_friends != 0 && !c.friend)
                || (local != client_id
                    && cfg.cl_show_chat_team_members_only != 0
                    && is_other_team(ctx.gs, client_id)
                    && ctx.gs.teams.team(local) != TEAM_FLOCK)
                || (local != client_id && c.foe)
            {
                return;
            }
        }

        let mut highlighted = false;

        // Custom color for new line
        let custom_color = (client_id == CLIENT_MSG).then_some(cfg.cl_message_client_color);
        let now = time_get();

        let gfx_rc = ctx.media.graphics.clone();
        let text_rc = ctx.media.text.clone();

        // Team Number:
        // 0 = global; 1 = team; 2 = sending whisper; 3 = receiving whisper

        let console_filter =
            ctx.gs.extented.chat_filter != 0 && ctx.gs.extented.chat_filter_console != 0;
        let console_text = (!console_filter && should_filter_msg).then_some(raw_line.as_str());
        let console_name_buf;
        let console_name = if !console_filter
            && ctx.gs.extented.chat_filter != 0
            && ctx.gs.extented.chat_filter_names != 0
            && client_id >= 0
        {
            let author = &ctx.gs.clients[client_id as usize];
            console_name_buf = match team {
                TEAM_WHISPER_SEND if author.active => format!("→ {}", author.name),
                TEAM_WHISPER_RECV if author.active => format!("← {}", author.name),
                _ => author.name.clone(),
            };
            Some(console_name_buf.as_str())
        } else {
            None
        };

        // If it's a client message, m_aText will have ": " prepended so we have to work around it.
        {
            let prev = &mut self.lines[self.current_line];
            if prev.initialized
                && prev.team_number == team
                && prev.client_id == client_id
                && prev.text == line
                && prev.custom_color == custom_color
            {
                prev.times_repeated += 1;
                let mut gfx = gfx_rc.borrow_mut();
                if let Some(text) = &text_rc {
                    text.borrow_mut()
                        .delete_text_container(&mut gfx, &mut prev.text_container_index);
                }
                gfx.delete_quad_container(&mut prev.quad_container_index);
                prev.time = now;
                prev.y_offset = [-1.0; 2];
                if ctx.client.state() != ClientState::DemoPlayback
                    && self.enhanced.session.is_active()
                {
                    self.enhanced
                        .session
                        .bump_repeat(&ctx.client.storage, prev.times_repeated, now);
                }

                Self::print_line(prev, ctx.config(), console_name, console_text);
                if ctx.gs.extented.floating_chat != 0
                    && client_id >= 0
                    && team != TEAM_WHISPER_SEND
                {
                    ctx.gs.floating_chat.bump_repeat(
                        client_id as usize,
                        &line,
                        prev.times_repeated + 1,
                        ctx.gs.extented.floating_chat_duration,
                    );
                }
                return;
            }
        }

        self.current_line = (self.current_line + 1) % MAX_LINES;

        {
            let mut gfx = gfx_rc.borrow_mut();
            let mut text = text_rc.as_ref().map(|t| t.borrow_mut());
            self.lines[self.current_line].reset(text.as_deref_mut(), &mut gfx);
        }
        let mut cur = std::mem::take(&mut self.lines[self.current_line]);
        cur.initialized = true;
        cur.time = now;
        cur.y_offset = [-1.0; 2];
        cur.client_id = client_id;
        cur.team_number = team;
        cur.team = team == 1;
        cur.whisper = team >= 2;
        cur.name_color = -2;
        cur.custom_color = custom_color;

        // check for highlighted name
        if ctx.client.state() != ClientState::DemoPlayback {
            if client_id >= 0
                && client_id != ctx.gs.local_ids[0]
                && client_id != ctx.gs.local_ids[1]
            {
                for local_id in ctx.gs.local_ids {
                    highlighted |= local_id >= 0
                        && line_should_highlight(
                            raw_line.as_bytes(),
                            ctx.gs.clients[local_id as usize].name.as_bytes(),
                        );
                }
            }
        } else {
            // on demo playback use local id from snap directly,
            // since m_aLocalIds isn't valid there
            let local = ctx.gs.snap.local_client_id;
            highlighted |= local >= 0
                && line_should_highlight(
                    raw_line.as_bytes(),
                    ctx.gs.clients[local as usize].name.as_bytes(),
                );
        }
        cur.highlighted = highlighted;
        cur.text = line;

        if client_id == SERVER_MSG {
            cur.name = "*** ".to_owned();
        } else if client_id == CLIENT_MSG {
            cur.name = "— ".to_owned();
        } else {
            let team_play = crate::gameclient::is_team_play(ctx.gs);
            let author = &ctx.gs.clients[client_id as usize];
            let display_author_name = if ctx.gs.extented.chat_filter != 0
                && ctx.gs.extented.chat_filter_names != 0
            {
                ctx.gs.chat_filter.filter_text(
                    &author.name,
                    ctx.gs.extented.chat_filter_char,
                    ctx.gs.extented.chat_filter_whole_words != 0,
                )
            } else {
                author.name.clone()
            };
            if author.active {
                if author.team == TEAM_SPECTATORS {
                    cur.name_color = TEAM_SPECTATORS;
                }
                if team_play {
                    if author.team == TEAM_RED {
                        cur.name_color = TEAM_RED;
                    } else if author.team == TEAM_BLUE {
                        cur.name_color = TEAM_BLUE;
                    }
                }
            }
            if team == TEAM_WHISPER_SEND {
                cur.name = "→".to_owned();
                if author.active {
                    cur.name.push(' ');
                    cur.name.push_str(&display_author_name);
                }
                cur.name_color = TEAM_BLUE;
                cur.highlighted = false;
                highlighted = false;
            } else if team == TEAM_WHISPER_RECV {
                cur.name = "←".to_owned();
                if author.active {
                    cur.name.push(' ');
                    cur.name.push_str(&display_author_name);
                }
                cur.name_color = TEAM_RED;
                cur.highlighted = true;
                highlighted = true;
            } else {
                cur.name = display_author_name;
            }
            if author.active {
                cur.friend = author.friend;
                let tee = author.render_info.clone();
                let desc = crate::skins_glue::to_skin_descriptor(ctx.gs, client_id as usize);
                cur.managed_tee_render_info = Some(
                    crate::skins_glue::create_managed_tee_render_info(ctx, tee, desc, None),
                );
            }
        }

        Self::print_line(&cur, ctx.config(), console_name, console_text);
        let is_team = cur.team;
        if ctx.client.state() != ClientState::DemoPlayback {
            let addr = ctx.client.connect_address_string().to_owned();
            if !self.enhanced.session.is_active()
                || self.enhanced.session.server_addr() != addr
            {
                self.enhanced.session.begin_session(&ctx.client.storage, &addr);
            }
            let (skin_name, use_custom_color, color_body, color_feet) = if client_id >= 0 {
                let author = &ctx.gs.clients[client_id as usize];
                if author.active {
                    (
                        author.skin_name.clone(),
                        author.use_custom_color != 0,
                        author.color_body as u32,
                        author.color_feet as u32,
                    )
                } else {
                    (String::new(), false, 0, 0)
                }
            } else {
                (String::new(), false, 0, 0)
            };
            self.enhanced.session.push_record(
                &ctx.client.storage,
                &ChatSessionRecord {
                    client_id: cur.client_id,
                    team_number: cur.team_number,
                    name_color: cur.name_color,
                    friend: cur.friend,
                    highlighted: cur.highlighted,
                    custom_color: cur.custom_color,
                    times_repeated: cur.times_repeated,
                    time: cur.time,
                    skin_name,
                    use_custom_color,
                    color_body,
                    color_feet,
                    name: cur.name.clone(),
                    text: cur.text.clone(),
                },
            );
        }
        if self.mode != MODE_NONE && ctx.gs.extented.chat_scroll != 0 {
            let cfg = ctx.client.config();
            let gap = if cfg.cl_chat_old == 0 {
                ctx.gs.extented.chat_bubble_gap.clamp(0, 6) as f32
            } else {
                0.0
            };
            self.enhanced
                .scroll
                .on_new_line(Self::font_size(cfg) + Self::message_padding_y(cfg) + gap);
        }
        let desktop_notify_msg = (highlighted
            && ctx.client.state() != ClientState::DemoPlayback
            && ctx.gs.extented.desktop_notify != 0
            && ctx.gs.extented.desktop_notify_mention != 0)
            .then(|| format!("{}: {}", cur.name, cur.text));
        self.lines[self.current_line] = cur;

        if ctx.gs.extented.mention_bubbles != 0
            && highlighted
            && client_id >= 0
            && team != TEAM_WHISPER_SEND
            && !is_mention_visible_in_floating_chat(ctx, client_id)
        {
            let author_name = if ctx.gs.extented.chat_filter != 0
                && ctx.gs.extented.chat_filter_names != 0
            {
                ctx.gs.chat_filter.filter_text(
                    &ctx.gs.clients[client_id as usize].name,
                    ctx.gs.extented.chat_filter_char,
                    ctx.gs.extented.chat_filter_whole_words != 0,
                )
            } else {
                ctx.gs.clients[client_id as usize].name.clone()
            };
            let author_name = crate::gameclient::mask_identity_str(ctx, &author_name);
            let now_s = now as f64 / time_freq().max(1) as f64;
            let line_ref = &self.lines[self.current_line];
            let masked_mention_text = crate::gameclient::mask_identity_str(ctx, &line_ref.text);
            ctx.gs.mention_bubbles.push(
                author_name,
                &masked_mention_text,
                client_id,
                line_ref.team,
                team == TEAM_WHISPER_RECV,
                now_s,
            );
        }

        if ctx.gs.extented.floating_chat != 0
            && client_id >= 0
            && team != TEAM_WHISPER_SEND
        {
            let cfg = ctx.client.config();
            let line_ref = &self.lines[self.current_line];
            let msg_color = if line_ref.highlighted {
                hsla(cfg.cl_message_highlight_color)
            } else if line_ref.team {
                hsla(cfg.cl_message_team_color)
            } else {
                hsla(cfg.cl_message_color)
            };
            let masked_fc_text = crate::gameclient::mask_identity_str(ctx, &line_ref.text);
            ctx.gs.floating_chat.push_message(
                client_id as usize,
                masked_fc_text,
                msg_color,
                ctx.gs.extented.floating_chat_duration,
                ctx.gs.extented.floating_chat_max_count,
                ctx.gs.extented.floating_chat_anim,
            );
        }

        // play sound
        let cfg = ctx.client.config();
        let (snd_server, snd_highlight, snd_team, snd_chat) = (
            cfg.snd_servermessage != 0,
            cfg.snd_highlight != 0,
            cfg.snd_team_chat != 0,
            cfg.snd_chat != 0,
        );
        if client_id == SERVER_MSG {
            if now - self.last_sound_played[CHAT_SERVER] >= time_freq() * 3 / 10 && snd_server {
                Self::play_gui_sound(ctx, SOUND_CHAT_SERVER);
                self.last_sound_played[CHAT_SERVER] = now;
            }
        } else if client_id == CLIENT_MSG {
            // No sound yet
        } else if highlighted && ctx.client.state() != ClientState::DemoPlayback {
            if let Some(msg) = desktop_notify_msg {
                ctx.client.notify(&localize("Chat"), &msg);
            }
            if team != TEAM_WHISPER_SEND {
                self.maybe_send_auto_reply(ctx, client_id, team, false);
            }
            if now - self.last_sound_played[CHAT_HIGHLIGHT] >= time_freq() * 3 / 10 && snd_highlight
            {
                Self::play_gui_sound(ctx, SOUND_CHAT_HIGHLIGHT);
                self.last_sound_played[CHAT_HIGHLIGHT] = now;
            }
        } else if team != TEAM_WHISPER_SEND
            && now - self.last_sound_played[CHAT_CLIENT] >= time_freq() * 3 / 10
            && (if is_team { snd_team } else { snd_chat })
            && (!renet_video::is_current() || cfg.cl_video_showchat != 0)
        {
            Self::play_gui_sound(ctx, SOUND_CHAT_CLIENT);
            self.last_sound_played[CHAT_CLIENT] = now;
        }
    }

    fn send_chat(&mut self, ctx: &mut Ctx<'_>, team: i32, line: &str) {
        // don't send empty messages
        if renet_engine::strutil::utf8_skip_whitespaces(line.as_bytes()) >= line.len() {
            return;
        }
        if let Some(cmd_kind) = renet_extented::parse_pause_or_spec_chat_command(line) {
            let (
                enabled,
                allow_wall_hook,
                allow_solid_below,
                allow_frozen,
                disallow_on_players,
                notify,
            ) = (
                ctx.gs.extented.block_pause_in_air != 0,
                ctx.gs.extented.block_pause_allow_wall_hook != 0,
                ctx.gs.extented.block_pause_allow_solid_below != 0,
                ctx.gs.extented.block_pause_allow_frozen != 0,
                ctx.gs.extented.block_pause_disallow_on_players != 0,
                ctx.gs.extented.block_pause_notify != 0,
            );
            let (body, glyph, dedup_key) = match cmd_kind {
                renet_extented::AirPauseCommandKind::Pause => (
                    "Cannot pause while in midair",
                    renet_ui::font_icon::PAUSE,
                    "air_block_pause",
                ),
                renet_extented::AirPauseCommandKind::Spec => (
                    "Cannot spectate while in midair",
                    renet_ui::font_icon::EYE_SLASH,
                    "air_block_spec",
                ),
            };
            if Self::try_air_block(
                ctx,
                enabled,
                allow_wall_hook,
                allow_solid_below,
                allow_frozen,
                disallow_on_players,
                notify,
                body,
                glyph,
                dedup_key,
            ) {
                return;
            }
        }
        self.last_chat_send = time_get();
        if ctx.client.is_sixup() {
            let msg = renet_protocol::game7::NetMsgClSay {
                mode: if team == 1 {
                    renet_protocol::game7::CHAT_TEAM
                } else {
                    renet_protocol::game7::CHAT_ALL
                },
                target: -1,
                message: line.to_owned(),
            };
            ctx.client.send_pack_msg_active(&msg, MSGFLAG_VITAL, true);
            return;
        }
        let msg = NetMsgClSay {
            team,
            message: line.to_owned(),
        };
        ctx.client.send_pack_msg_active(&msg, MSGFLAG_VITAL, false);
    }

    fn is_active(&self) -> bool {
        self.mode != MODE_NONE
    }

    fn close_from_move(&mut self, ctx: &mut Ctx<'_>) {
        if self.mode == MODE_NONE {
            return;
        }
        let closed_mode = self.mode;
        self.disable_mode(ctx);
        ctx.cmds
            .push_ctx(|ctx| ctx.for_all(|c, ctx| c.on_release(ctx)));
        if ctx.gs.extented.chat_save_draft != 0 {
            let is_team = closed_mode == MODE_TEAM;
            let share = ctx.gs.extented.chat_draft_share_modes != 0;
            let draft = self.input.string().to_owned();
            let now_s = time_get() as f64 / time_freq().max(1) as f64;
            let has_text = !draft.trim().is_empty();
            self.enhanced
                .drafts
                .save(is_team, share, draft.clone(), now_s);
            if has_text
                && ctx.gs.extented.chat_draft_saved_notify != 0
                && ctx.gs.extented.notify_center != 0
            {
                let ext = ctx.gs.extented.clone();
                ctx.gs.notifications.push(
                    &ext,
                    renet_extented::NotificationRequest {
                        category: renet_extented::NotificationCategory::ChatDraft,
                        title: localize("Draft saved"),
                        body: draft,
                        visual: renet_extented::NotificationVisual::Icon(
                            renet_extented::NotificationIcon::Font(
                                renet_ui::font_icon::PEN_TO_SQUARE,
                            ),
                        ),
                        accent_override: None,
                        dedup_key: Some("chat_draft_state".to_owned()),
                        duration_ms_override: None,
                    },
                );
            }
            self.history_entry = None;
            self.editing_new_line = true;
        } else if ctx.config().cl_chat_reset != 0 {
            self.input.clear();
            self.enhanced.translate_undo_input = None;
            self.history_entry = None;
            self.editing_new_line = true;
        }
    }
}

fn is_mention_visible_in_floating_chat(ctx: &mut Ctx<'_>, client_id: i32) -> bool {
    let cid = client_id as usize;
    let Some(info) = ctx.gs.snap.player_infos.get(cid).copied().flatten() else {
        return false;
    };
    let is_local = info.local != 0;
    let active_char = ctx.gs.snap.characters.get(cid).is_some_and(|c| c.active);
    let (pos, base_alpha) = if active_char {
        (ctx.gs.clients[cid].render_pos, 1.0)
    } else if ctx
        .gs
        .clients
        .get(cid)
        .is_some_and(|c| c.spec_char_present)
    {
        (ctx.gs.clients[cid].spec_char, 0.4)
    } else {
        return false;
    };
    let cfg = ctx.client.config();
    let other_team = crate::gameclient::is_other_team(ctx.gs, client_id);
    let bubble_alpha = base_alpha
        * if other_team {
            cfg.cl_show_others_alpha as f32 / 100.0
        } else {
            1.0
        };
    let nameplate_offset = cfg.cl_nameplates_offset as f32;
    let ext = &ctx.gs.extented;
    let bubble_anchor = [
        pos.x,
        pos.y - nameplate_offset - 28.0 - ext.floating_chat_offset_y.clamp(0, 60) as f32,
    ];
    let cam = ctx.comps.camera();
    let (cam_center, cam_zoom) = (cam.center, cam.zoom);
    let aspect = ctx.media.graphics.borrow().screen_aspect();
    let (view_w, view_h) = renet_graphics::screen::calc_screen_params(aspect, cam_zoom);
    let vp_min = [cam_center.x - view_w * 0.5, cam_center.y - view_h * 0.5];
    let vp_max = [cam_center.x + view_w * 0.5, cam_center.y + view_h * 0.5];
    renet_extented::should_suppress_mention_for_floating_chat(
        ext.mention_bubbles_hide_in_floating_chat != 0,
        ext.floating_chat != 0,
        ext.floating_chat_self != 0,
        is_local,
        true,
        bubble_alpha,
        bubble_anchor,
        vp_min,
        vp_max,
    )
}

fn local_air_block_state(
    ctx: &mut Ctx<'_>,
    check_solid_below: bool,
) -> Option<(bool, bool, bool, bool, bool)> {
    if ctx.client.state() != ClientState::Online {
        return None;
    }
    let local_id = ctx.gs.snap.local_client_id;
    let idx = usize::try_from(local_id).ok()?;
    if !ctx.gs.snap.characters.get(idx).is_some_and(|c| c.active) {
        return None;
    }
    if ctx.gs.clients.get(idx).is_some_and(|c| c.paused || c.spec) {
        return None;
    }

    let is_predicting = crate::gameclient::predict(ctx);
    let frozen = {
        let c = &ctx.gs.clients[idx];
        let ch = &ctx.gs.snap.characters[idx];
        if is_predicting {
            c.predicted.freeze_end != 0 || c.deep_frozen
        } else {
            c.freeze_end != 0
                || c.deep_frozen
                || (ch.has_extended_data && ch.extended_data.freeze_end != 0)
        }
    };

    let dummy = ctx.dummy();
    let gc = crate::prediction::game_config(ctx.client.config());
    let gs = &mut *ctx.gs;
    let (eid, hooked_wall, pos) = if let (Some(eid), Some(chr)) = (
        gs.predicted_world.character_by_id(local_id),
        gs.predicted_world.character(local_id),
    ) {
        let hw = chr.core.hook_state == renet_game::gamecore::HOOK_GRABBED
            && chr.core.hooked_player() < 0;
        (Some(eid), hw, chr.core.pos)
    } else {
        let core = &gs.snap.characters[idx].cur.character_core;
        let hw =
            core.hook_state == renet_game::gamecore::HOOK_GRABBED && core.hooked_player < 0;
        (
            None,
            hw,
            renet_game::vmath::Vec2::new(core.x as f32, core.y as f32),
        )
    };
    let grounded = if let Some(eid) = eid {
        let wctx = renet_game::prediction::WorldCtx {
            collision: &mut gs.collision,
            tuning: &gs.tuning_list[..],
            config: &gc,
        };
        gs.predicted_world.chr_is_grounded(&wctx, eid)
    } else {
        gs.collision.is_on_ground(pos, 28.0)
    };
    let on_players = if grounded {
        false
    } else if let Some(me_chr) = gs.predicted_world.character(local_id) {
        let me_super = me_chr.core.super_;
        let me_solo = me_chr.core.solo;
        let me_cd = me_chr.core.collision_disabled;
        let pcol = me_chr.core.tuning.player_collision.as_bool();
        let others: Vec<renet_game::vmath::Vec2> = (0..renet_protocol::system::MAX_CLIENTS as i32)
            .filter(|&cid| cid != local_id)
            .filter_map(|cid| {
                if !gs.teams.can_collide(local_id, cid) {
                    return None;
                }
                if let Some(o) = gs.predicted_world.character(cid) {
                    if !(me_super || o.core.super_) && (me_solo || o.core.solo) {
                        return None;
                    }
                    let can_collide = (me_super || o.core.super_)
                        || (!me_cd && !o.core.collision_disabled && pcol);
                    can_collide.then_some(o.core.pos)
                } else {
                    let sc = gs.snap.characters.get(cid as usize)?;
                    if !sc.active {
                        return None;
                    }
                    let c = &gs.clients[cid as usize];
                    if !(me_super || c.super_) && (me_solo || c.solo) {
                        return None;
                    }
                    let can_collide = (me_super || c.super_)
                        || (!me_cd && !c.collision_disabled && pcol);
                    can_collide.then_some(renet_game::vmath::Vec2::new(
                        sc.cur.character_core.x as f32,
                        sc.cur.character_core.y as f32,
                    ))
                }
            })
            .collect();
        renet_extented::is_standing_on_players(pos, &others)
    } else {
        let pcol = gs.tuning[dummy].player_collision.as_bool();
        let me_c = &gs.clients[idx];
        let others: Vec<renet_game::vmath::Vec2> = (0..renet_protocol::system::MAX_CLIENTS as i32)
            .filter(|&cid| cid != local_id)
            .filter_map(|cid| {
                if !gs.teams.can_collide(local_id, cid) {
                    return None;
                }
                let sc = gs.snap.characters.get(cid as usize)?;
                if !sc.active {
                    return None;
                }
                let oc = &gs.clients[cid as usize];
                if !(me_c.super_ || oc.super_) && (me_c.solo || oc.solo) {
                    return None;
                }
                let can_collide = (me_c.super_ || oc.super_)
                    || (!me_c.collision_disabled && !oc.collision_disabled && pcol);
                can_collide.then_some(renet_game::vmath::Vec2::new(
                    sc.cur.character_core.x as f32,
                    sc.cur.character_core.y as f32,
                ))
            })
            .collect();
        renet_extented::is_standing_on_players(pos, &others)
    };
    let solid_below = check_solid_below
        && !grounded
        && renet_extented::has_solid_surface_below(&gs.collision, pos);
    Some((grounded, hooked_wall, solid_below, frozen, on_players))
}

impl Chat {
    #[allow(clippy::too_many_arguments)]
    fn try_air_block(
        ctx: &mut Ctx<'_>,
        enabled: bool,
        allow_wall_hook: bool,
        allow_solid_below: bool,
        allow_frozen: bool,
        disallow_on_players: bool,
        notify: bool,
        body: &str,
        glyph: &'static str,
        dedup_key: &str,
    ) -> bool {
        if !enabled {
            return false;
        }
        let Some((grounded, hooked_wall, solid_below, frozen, on_players)) =
            local_air_block_state(ctx, allow_solid_below)
        else {
            return false;
        };
        if !renet_extented::should_block_midair_action(
            enabled,
            allow_wall_hook,
            allow_solid_below,
            allow_frozen,
            disallow_on_players,
            grounded,
            hooked_wall,
            solid_below,
            frozen,
            on_players,
        ) {
            return false;
        }
        if notify && ctx.gs.extented.notify_center != 0 {
            let ext = ctx.gs.extented.clone();
            ctx.gs.notifications.push(
                &ext,
                renet_extented::NotificationRequest {
                    category: renet_extented::NotificationCategory::PauseMove,
                    title: localize("Blocked in midair"),
                    body: localize(body),
                    visual: renet_extented::NotificationVisual::Icon(
                        renet_extented::NotificationIcon::Font(glyph),
                    ),
                    accent_override: None,
                    dedup_key: Some(dedup_key.to_owned()),
                    duration_ms_override: None,
                },
            );
        }
        true
    }
}

struct LinePrepareParams<'a> {
    cfg: &'a renet_console::Config,
    ext: &'a renet_extented::ExtentedConfig,
    font_size: f32,
    line_width: f32,
    begin: f32,
    text_begin: f32,
    real_msg_padding_x: f32,
    real_msg_padding_y: f32,
    real_msg_padding_tee: f32,
    accent_shift: f32,
    offset_type: usize,
    is_score_board_open: bool,
    ext_changed: bool,
    force_recreate: bool,
}

struct ChatRenderContext<'a> {
    cfg: &'a renet_console::Config,
    ext: &'a renet_extented::ExtentedConfig,
    local_ids: [i32; 2],
    active_dummy: usize,
    default_tee: Option<renet_render::render_tools::TeeRenderInfo>,
    render_config: &'a renet_render::RenderConfig,
    rt: Option<&'a renet_render::render_tools::RenderTools>,
    now: i64,
    show_older: bool,
    scroll_active: bool,
    effective_scroll: f32,
    height_limit: f32,
    feed_bottom_y: f32,
    expand_factor: f32,
    offset_type: usize,
    feed_x: f32,
    font_size: f32,
    real_msg_padding_x: f32,
    real_msg_padding_y: f32,
    custom_opacity: Option<f32>,
    accent_enabled: bool,
    accent_shift: f32,
    anim_msgs: bool,
    rounding: f32,
    dt: f32,
    mouse_chat: Option<(f32, f32)>,
}

fn build_chat_line_from_record(ctx: &mut Ctx<'_>, rec: &ChatSessionRecord) -> ChatLine {
    let mut line = ChatLine::new();
    line.initialized = true;
    line.time = rec.time;
    line.y_offset = [-1.0; 2];
    line.client_id = rec.client_id;
    line.team_number = rec.team_number;
    line.team = rec.team_number == 1;
    line.whisper = rec.team_number >= 2;
    line.name_color = rec.name_color;
    line.friend = rec.friend;
    line.highlighted = rec.highlighted;
    line.custom_color = rec.custom_color;
    line.times_repeated = rec.times_repeated;
    line.name = rec.name.clone();
    line.text = rec.text.clone();
    if rec.client_id >= 0 && !rec.skin_name.is_empty() {
        let cid = rec.client_id as usize;
        let author = &ctx.gs.clients[cid];
        if author.active && author.name == rec.name {
            let tee = author.render_info.clone();
            let desc = crate::skins_glue::to_skin_descriptor(ctx.gs, cid);
            line.managed_tee_render_info = Some(
                crate::skins_glue::create_managed_tee_render_info(ctx, tee, desc, None),
            );
        } else {
            let mut tee = renet_render::render_tools::TeeRenderInfo::default();
            tee.custom_colored_skin = rec.use_custom_color;
            tee.color_body = hsla(rec.color_body);
            tee.color_feet = hsla(rec.color_feet);
            let mut desc = renet_render::render_tools::SkinDescriptor::new();
            desc.flags |= renet_render::render_tools::SkinDescriptor::FLAG_SIX;
            desc.skin_name = rec.skin_name.clone();
            line.managed_tee_render_info = Some(
                crate::skins_glue::create_managed_tee_render_info(ctx, tee, desc, None),
            );
        }
    }
    line
}

fn prepare_single_chat_line(
    ctx: &Ctx<'_>,
    gfx: &mut Graphics,
    text: &mut TextRender,
    line: &mut ChatLine,
    y_bottom: f32,
    build_visuals: bool,
    p: &LinePrepareParams<'_>,
) -> f32 {
    if p.ext_changed {
        line.y_offset = [-1.0; 2];
    }

    let need_measure = line.y_offset[p.offset_type] < 0.0;
    let need_visuals = build_visuals && (!line.text_container_index.valid() || p.force_recreate);
    if !need_measure && !need_visuals {
        return line.y_offset[p.offset_type];
    }

    let cfg = p.cfg;
    let mut client_id = String::new();
    if cfg.cl_show_ids != 0
        && p.ext.chat_hide_ids == 0
        && line.client_id >= 0
        && !line.name.is_empty()
    {
        client_id = crate::gameclient::format_client_id(
            ctx.gs.snap.highest_client_id,
            line.client_id,
            crate::gameclient::ClientIdFormat::IndentAuto,
        );
    }

    let count = if line.client_id < 0 {
        format!("[{}] ", line.times_repeated + 1)
    } else {
        format!(" [{}]", line.times_repeated + 1)
    };

    let mut line_text: &str = &line.text;
    let mut streamer_redacted = false;
    if cfg.cl_streamer_mode != 0 && line.client_id == SERVER_MSG {
        if line
            .text
            .starts_with("Team save in progress. You'll be able to load with '/load ")
            && line.text.ends_with('\'')
        {
            line_text = "Team save in progress. You'll be able to load with '/load *** *** ***'";
            streamer_redacted = true;
        } else if line
            .text
            .starts_with("Team save in progress. You'll be able to load with '/load")
            && line.text.ends_with("if it fails")
        {
            line_text = "Team save in progress. You'll be able to load with '/load *** *** ***' if save is successful or with '/load *** *** ***' if it fails";
            streamer_redacted = true;
        } else if line.text.starts_with("Team successfully saved by ")
            && line.text.ends_with(" to continue")
        {
            line_text = "Team successfully saved by ***. Use '/load *** *** ***' to continue";
            streamer_redacted = true;
        }
    }
    let (clean_name, clean_text) = strip_chat_prefixes(
        line.client_id,
        p.ext.chat_strip_server_prefix != 0,
        p.ext.chat_strip_echo_dash != 0,
        &line.name,
        line_text,
    );
    let display_name = crate::gameclient::mask_identity_str(ctx, clean_name);
    let line_text = crate::gameclient::mask_identity_str(ctx, clean_text);
    let body_mode = resolve_line_body_mode(line, &line_text, streamer_redacted);
    let top_copy_text = match &body_mode {
        LineBodyMode::Translated { text: tr, .. } => tr.as_str(),
        _ => line_text.as_str(),
    };
    line.display_text = top_copy_text.to_owned();
    let from_player = line.client_id >= 0 && !display_name.is_empty();
    let heart = if from_player && line.friend && cfg.cl_message_friend != 0 {
        "♥ "
    } else {
        ""
    };
    let repeat_str = if line.times_repeated > 0 {
        count.as_str()
    } else {
        ""
    };
    let sep = if from_player { ": " } else { "" };
    line.copy_line = format!("{heart}{client_id}{display_name}{repeat_str}{sep}{top_copy_text}");
    line.text_x_begin = p.text_begin + if from_player { p.real_msg_padding_tee } else { 0.0 };
    line.bubble_line_width = p.line_width;
    line.accent_color = chat_message_accent_color(&ChatAccentInput {
        client_id: line.client_id,
        custom_color: line.custom_color,
        highlighted: line.highlighted,
        team: line.team,
        cl_message_system_color: cfg.cl_message_system_color,
        cl_message_client_color: cfg.cl_message_client_color,
        cl_message_highlight_color: cfg.cl_message_highlight_color,
        cl_message_team_color: cfg.cl_message_team_color,
        cl_message_color: cfg.cl_message_color,
    });

    if need_measure {
        let mut measure_cursor = TextCursor::default();
        measure_cursor.set_position(GVec2::new(p.text_begin, 0.0));
        measure_cursor.font_size = p.font_size;
        measure_cursor.flags = 0;
        measure_cursor.line_width = p.line_width;

        if from_player {
            measure_cursor.x += p.real_msg_padding_tee;
            if line.friend && cfg.cl_message_friend != 0 {
                text.text_ex(gfx, &mut measure_cursor, "♥ ", None);
            }
        }
        text.text_ex(gfx, &mut measure_cursor, &client_id, None);
        text.text_ex(gfx, &mut measure_cursor, &display_name, None);
        if line.times_repeated > 0 {
            text.text_ex(gfx, &mut measure_cursor, &count, None);
        }
        if from_player {
            text.text_ex(gfx, &mut measure_cursor, ": ", None);
        }

        let mut append_cursor = measure_cursor.clone();
        append_cursor.longest_line_width = 0.0;
        if !p.is_score_board_open && cfg.cl_chat_old == 0 {
            append_cursor.start_x = measure_cursor.x;
            append_cursor.line_width -= measure_cursor.longest_line_width;
        }
        emit_chat_body(
            gfx,
            text,
            None,
            &mut append_cursor,
            &line_text,
            &body_mode,
            DEFAULT_TEXT_COLOR,
        );
        line.y_offset[p.offset_type] = chat_cursor_height(&append_cursor) + p.real_msg_padding_y;
    }

    let line_h = line.y_offset[p.offset_type];
    if !need_visuals {
        return line_h;
    }

    text.delete_text_container(gfx, &mut line.text_container_index);
    gfx.delete_quad_container(&mut line.quad_container_index);

    let y = y_bottom - line_h;
    line.text_y_offset = y + p.real_msg_padding_y / 2.0;

    let cur_render_flags = text.render_flags();
    text.set_render_flags(cur_render_flags | TEXT_RENDER_FLAG_NO_AUTOMATIC_QUAD_UPLOAD);

    let mut line_cursor = TextCursor::default();
    line_cursor.set_position(GVec2::new(p.text_begin, line.text_y_offset));
    line_cursor.font_size = p.font_size;
    line_cursor.line_width = p.line_width;

    if from_player {
        line_cursor.x += p.real_msg_padding_tee;
        if line.friend && cfg.cl_message_friend != 0 {
            let mut c = hsla(cfg.cl_message_friend_color);
            c.a = 1.0;
            text.set_text_color(c);
            text.create_or_append_text_container(
                gfx,
                &mut line.text_container_index,
                &mut line_cursor,
                "♥ ",
                None,
            );
        }
    }

    let name_color = if let Some(c) = line.custom_color {
        hsla(c)
    } else if line.client_id == SERVER_MSG {
        hsla(cfg.cl_message_system_color)
    } else if line.client_id == CLIENT_MSG {
        hsla(cfg.cl_message_client_color)
    } else if line.team {
        rgba(crate::gameclient::calculate_name_color(
            ColorHSLA::from_packed(cfg.cl_message_team_color, false),
        ))
    } else if line.name_color == TEAM_RED {
        ColorRgba::new(1.0, 0.5, 0.5, 1.0)
    } else if line.name_color == TEAM_BLUE {
        ColorRgba::new(0.7, 0.7, 1.0, 1.0)
    } else if line.name_color == TEAM_SPECTATORS {
        ColorRgba::new(0.75, 0.5, 0.75, 1.0)
    } else if line.client_id >= 0
        && cfg.cl_chat_teamcolors != 0
        && ctx.gs.teams.team(line.client_id) != 0
    {
        rgba(crate::gameclient::get_dd_team_color(
            ctx.gs.teams.team(line.client_id),
            0.75,
        ))
    } else {
        ColorRgba::new(0.8, 0.8, 0.8, 1.0)
    };

    text.set_text_color(name_color);
    text.create_or_append_text_container(
        gfx,
        &mut line.text_container_index,
        &mut line_cursor,
        &client_id,
        None,
    );
    text.create_or_append_text_container(
        gfx,
        &mut line.text_container_index,
        &mut line_cursor,
        &display_name,
        None,
    );

    if line.times_repeated > 0 {
        text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 0.3));
        text.create_or_append_text_container(
            gfx,
            &mut line.text_container_index,
            &mut line_cursor,
            &count,
            None,
        );
    }

    if from_player {
        text.set_text_color(name_color);
        text.create_or_append_text_container(
            gfx,
            &mut line.text_container_index,
            &mut line_cursor,
            ": ",
            None,
        );
    }

    let color = if let Some(c) = line.custom_color {
        hsla(c)
    } else if line.client_id == SERVER_MSG {
        hsla(cfg.cl_message_system_color)
    } else if line.client_id == CLIENT_MSG {
        hsla(cfg.cl_message_client_color)
    } else if line.highlighted {
        hsla(cfg.cl_message_highlight_color)
    } else if line.team {
        hsla(cfg.cl_message_team_color)
    } else {
        hsla(cfg.cl_message_color)
    };
    text.set_text_color(color);

    let mut append_cursor = line_cursor.clone();
    append_cursor.longest_line_width = 0.0;
    if !p.is_score_board_open && cfg.cl_chat_old == 0 {
        append_cursor.start_x = line_cursor.x;
        append_cursor.line_width -= line_cursor.longest_line_width;
        line.first_line_indent = line_cursor.longest_line_width;
    } else {
        line.first_line_indent = 0.0;
    }

    emit_chat_body(
        gfx,
        text,
        Some(&mut line.text_container_index),
        &mut append_cursor,
        &line_text,
        &body_mode,
        color,
    );

    if cfg.cl_chat_old == 0 && (!line_text.is_empty() || !display_name.is_empty()) {
        let mut full_width = p.real_msg_padding_x * 1.5 + p.accent_shift;
        if !p.is_score_board_open {
            full_width += line_cursor.longest_line_width + append_cursor.longest_line_width;
        } else {
            full_width += line_cursor
                .longest_line_width
                .max(append_cursor.longest_line_width);
        }
        line.bubble_width = full_width;
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        line.quad_container_index = gfx.create_rect_quad_container(
            p.begin,
            y,
            full_width,
            line_h,
            Chat::bubble_rounding(cfg, p.ext),
            Corners::ALL,
        );
    } else {
        line.bubble_width = 0.0;
    }

    text.set_render_flags(cur_render_flags);
    if line.text_container_index.valid() {
        text.upload_text_container(gfx, &line.text_container_index);
    }
    line_h
}

/// Renders a single chat bubble/text row and returns `false` when scrolled above the viewport top.
#[allow(clippy::too_many_arguments)]
fn render_single_chat_line(
    enh: &mut enhanced::ChatEnhancedState,
    gfx: &mut Graphics,
    text: &mut TextRender,
    line: &ChatLine,
    slot: usize,
    y: f32,
    is_older: bool,
    accent_stripes: &mut Vec<ChatAccentStripeItem>,
    rc: &ChatRenderContext<'_>,
) -> bool {
    if rc.ext.identity_hide != 0
        && rc.ext.identity_hide_messages != 0
        && line.team_number != TEAM_WHISPER_RECV
        && renet_extented::is_identity_hidden_client(
            rc.ext,
            line.client_id,
            rc.local_ids,
            rc.active_dummy,
        )
    {
        return true;
    }
    let bubble_h = line.y_offset[rc.offset_type];
    let mut blend = if !rc.scroll_active && rc.now > line.time + 14 * time_freq() && rc.show_older {
        rc.expand_factor
    } else if !rc.scroll_active && rc.now > line.time + 14 * time_freq() {
        (1.0 - (rc.now - line.time - 14 * time_freq()) as f32 / (2.0 * time_freq() as f32))
            .clamp(0.0, 1.0)
    } else {
        1.0
    };
    if !rc.scroll_active && rc.show_older && rc.now > line.time + 14 * time_freq() {
        blend = blend.max(rc.expand_factor);
    }

    let (draw_y, enter_alpha, x_slide) = if is_older || rc.effective_scroll > 0.5 {
        (y, 1.0, 0.0)
    } else {
        enh.anim.update_line(slot, line.time, y, rc.anim_msgs, rc.dt)
    };
    if rc.scroll_active && draw_y >= rc.feed_bottom_y + 1.0 {
        return true;
    }
    if rc.scroll_active && draw_y + bubble_h <= rc.height_limit {
        return false;
    }

    let eff_blend = (blend * enter_alpha).clamp(0.0, 1.0);
    if eff_blend <= 0.01 {
        return true;
    }

    if rc.cfg.cl_chat_old == 0 {
        let bubble_x = rc.feed_x + x_slide;
        gfx.texture_clear();
        if line.quad_container_index != -1 {
            let c = ColorHSLA::from_packed(rc.cfg.cl_chat_background_color, true).to_rgba();
            let base_alpha = rc.custom_opacity.unwrap_or(c.a);
            gfx.set_color(ColorRgba::new(c.x, c.y, c.z, base_alpha * eff_blend));
            gfx.render_quad_container_ex(
                line.quad_container_index,
                0,
                -1,
                x_slide,
                (draw_y + rc.real_msg_padding_y / 2.0) - line.text_y_offset,
                1.0,
                1.0,
            );
        }
        if line.bubble_width > 0.0 {
            let menu_open = enh.menu_target_slot.is_some() || enh.popup.borrow().rendered_this_frame;
            let in_feed = draw_y + bubble_h > rc.height_limit && draw_y < rc.feed_bottom_y;
            let is_hovered = !menu_open
                && in_feed
                && rc.mouse_chat.is_some_and(|(mx, my)| {
                    mx >= bubble_x
                        && mx <= bubble_x + line.bubble_width
                        && my >= draw_y
                        && my <= draw_y + bubble_h
                        && my >= rc.height_limit
                        && my <= rc.feed_bottom_y
                });
            let is_menu_target = enh.menu_target_slot == Some(slot);
            let is_multi = enh.multi_select.contains(slot);
            if is_multi {
                gfx.draw_rect(
                    bubble_x,
                    draw_y,
                    line.bubble_width,
                    bubble_h,
                    ColorRgba::new(1.0, 1.0, 1.0, 0.22 * eff_blend),
                    Corners::ALL,
                    rc.rounding,
                );
            } else if is_menu_target
                || (is_hovered && (rc.ext.chat_actions != 0 || enh.multi_select.is_holding()))
            {
                let hl_a = if is_menu_target { 0.18 } else { 0.08 };
                gfx.draw_rect(
                    bubble_x,
                    draw_y,
                    line.bubble_width,
                    bubble_h,
                    ColorRgba::new(1.0, 1.0, 1.0, hl_a * eff_blend),
                    Corners::ALL,
                    rc.rounding,
                );
            }
            if rc.accent_enabled {
                accent_stripes.push(ChatAccentStripeItem {
                    x: rc.feed_x + x_slide,
                    y: draw_y,
                    w: rc.accent_shift,
                    h: bubble_h.max(2.0),
                    color: line.accent_color,
                    blend: eff_blend,
                });
            }
            enh.visible_bubbles.push(ChatBubbleRect {
                slot,
                client_id: line.client_id,
                sender_name: line.name.clone(),
                text: line.display_text.clone(),
                copy_line: line.copy_line.clone(),
                x: bubble_x,
                y: draw_y,
                w: line.bubble_width,
                h: bubble_h,
                text_x: line.text_x_begin + x_slide,
                text_y: draw_y + rc.real_msg_padding_y / 2.0,
                line_width: line.bubble_line_width,
                first_line_indent: line.first_line_indent,
            });
        }
    }

    if line.text_container_index.valid() {
        if rc.cfg.cl_chat_old == 0
            && let (Some(info), Some(rt)) = (&line.managed_tee_render_info, rc.rt)
        {
            let mut tee_render_info = if let Some(def) = &rc.default_tee
                && renet_extented::is_identity_hidden_client(
                    rc.ext,
                    line.client_id,
                    rc.local_ids,
                    rc.active_dummy,
                )
            {
                *def
            } else {
                info.borrow().tee_render_info.clone()
            };
            let tee_size = Chat::message_tee_size(rc.cfg) as i32 as f32;
            tee_render_info.size = tee_size;
            let row_height = rc.font_size + rc.real_msg_padding_y;
            let offset_tee_y = tee_size / 2.0;
            let full_height_minus_tee = row_height - tee_size;
            rt.render_idle_tee_at_center(
                gfx,
                rc.render_config,
                &tee_render_info,
                GVec2::new(
                    rc.feed_x + x_slide + rc.accent_shift + (rc.real_msg_padding_x + tee_size) / 2.0,
                    draw_y + offset_tee_y + full_height_minus_tee / 2.0,
                ),
                EMOTE_NORMAL,
                GVec2::new(1.0, 0.1),
                eff_blend,
            );
        }

        let mut text_color = DEFAULT_TEXT_COLOR;
        text_color.a *= eff_blend;
        let mut text_outline_color = DEFAULT_TEXT_OUTLINE_COLOR;
        text_outline_color.a *= eff_blend;
        text.render_text_container_at(
            gfx,
            &line.text_container_index,
            text_color,
            text_outline_color,
            x_slide,
            (draw_y + rc.real_msg_padding_y / 2.0) - line.text_y_offset,
        );
    }
    true
}

enum LineBodyMode {
    Plain,
    Translated { text: String, lang: String },
    SubError(String),
}

fn resolve_line_body_mode(
    line: &ChatLine,
    original: &str,
    streamer_redacted: bool,
) -> LineBodyMode {
    let Some(st_rc) = &line.translation else {
        return LineBodyMode::Plain;
    };
    let st = st_rc.borrow();
    if streamer_redacted {
        return LineBodyMode::SubError(localize("Translated text hidden due to streamer mode"));
    }
    match &*st {
        renet_extented::ChatTranslationState::Pending { status } => LineBodyMode::Translated {
            text: status.clone(),
            lang: String::new(),
        },
        renet_extented::ChatTranslationState::Ready { text, language } => {
            if text.is_empty() || text.eq_ignore_ascii_case(original) {
                LineBodyMode::Plain
            } else {
                LineBodyMode::Translated {
                    text: text.clone(),
                    lang: language.clone(),
                }
            }
        }
        renet_extented::ChatTranslationState::Error(err) => {
            if err.is_empty() {
                LineBodyMode::Plain
            } else {
                LineBodyMode::SubError(err.clone())
            }
        }
    }
}

fn emit_body_chunk(
    gfx: &mut Graphics,
    text: &mut TextRender,
    container: &mut Option<&mut TextContainerIndex>,
    cursor: &mut TextCursor,
    s: &str,
) {
    if let Some(idx) = container.as_deref_mut() {
        text.create_or_append_text_container(gfx, idx, cursor, s, None);
    } else {
        text.text_ex(gfx, cursor, s, None);
    }
}

fn render_chat_layout_badge(
    gfx: &mut Graphics,
    text: &mut TextRender,
    x: f32,
    y: f32,
    font_size: f32,
    code: &str,
    open_factor: f32,
) -> f32 {
    let badge_fs = font_size * 0.85;
    let text_w = text.text_width(gfx, badge_fs, code, None, -1.0, 0);
    let badge_w = (text_w + 4.5).max(badge_fs * 1.9);
    let badge_h = font_size * 1.12;
    let badge_y = y + (font_size - badge_h) * 0.5 + 0.4;
    gfx.draw_rect(
        x,
        badge_y,
        badge_w,
        badge_h,
        ColorRgba::new(0.10, 0.12, 0.16, 0.72 * open_factor),
        Corners::ALL,
        1.8,
    );
    text.set_text_color(ColorRgba::new(0.95, 0.97, 1.0, 0.92 * open_factor));
    text.set_text_outline_color(ColorRgba::new(0.0, 0.0, 0.0, 0.45 * open_factor));
    let tx = x + (badge_w - text_w) * 0.5;
    let ty = badge_y + (badge_h - badge_fs) * 0.5 - 0.3;
    text.text(gfx, tx, ty, badge_fs, code, -1.0);
    badge_w + 3.5
}

fn is_chat_edit_or_erase_input(ctx: &Ctx<'_>, event: &renet_client::input::InputEvent) -> bool {
    let modifier = ctx.client.input.modifier_is_pressed();
    if !event.text.is_empty() && !modifier {
        return true;
    }
    if event.flags & renet_client::input::FLAG_PRESS == 0 {
        return false;
    }
    matches!(event.key, KEY_BACKSPACE | KEY_DELETE)
        || (modifier && matches!(event.key, KEY_V | KEY_X))
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn chat_cursor_height(cursor: &TextCursor) -> f32 {
    // sum per-line y advances rather than line_count * final aligned_font_size so mixed font sizes stay inside the bubble
    (cursor.y - cursor.start_y) + cursor.aligned_font_size + cursor.aligned_line_spacing
}

fn emit_chat_body(
    gfx: &mut Graphics,
    text: &mut TextRender,
    mut container: Option<&mut TextContainerIndex>,
    cursor: &mut TextCursor,
    original: &str,
    mode: &LineBodyMode,
    color: ColorRgba,
) {
    match mode {
        LineBodyMode::Plain => {
            emit_body_chunk(gfx, text, &mut container, cursor, original);
        }
        LineBodyMode::Translated { text: tr, lang } => {
            emit_body_chunk(gfx, text, &mut container, cursor, tr);
            if !lang.is_empty() {
                if container.is_some() {
                    text.set_text_color(ColorRgba::new(
                        color.r * 0.8,
                        color.g * 0.8,
                        color.b * 0.8,
                        color.a,
                    ));
                }
                emit_body_chunk(gfx, text, &mut container, cursor, " [");
                emit_body_chunk(gfx, text, &mut container, cursor, lang);
                emit_body_chunk(gfx, text, &mut container, cursor, "]");
            }
            if container.is_some() {
                text.set_text_color(ColorRgba::new(
                    color.r * 0.7,
                    color.g * 0.7,
                    color.b * 0.7,
                    color.a,
                ));
            }
            emit_body_chunk(gfx, text, &mut container, cursor, "\n");
            cursor.font_size *= 0.8;
            emit_body_chunk(gfx, text, &mut container, cursor, original);
            cursor.font_size /= 0.8;
            if container.is_some() {
                text.set_text_color(color);
            }
        }
        LineBodyMode::SubError(err) => {
            emit_body_chunk(gfx, text, &mut container, cursor, original);
            if container.is_some() {
                text.set_text_color(ColorRgba::new(0.7, 0.6, 0.6, color.a));
            }
            emit_body_chunk(gfx, text, &mut container, cursor, "\n");
            cursor.font_size *= 0.8;
            emit_body_chunk(gfx, text, &mut container, cursor, err);
            cursor.font_size /= 0.8;
            if container.is_some() {
                text.set_text_color(color);
            }
        }
    }
}
