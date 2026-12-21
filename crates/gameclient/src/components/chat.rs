//! `CChat` (`components/chat.cpp`): the console commands, `AddLine`
//! (filters, trimming, repeat folding, highlight detection, the log line
//! and the sounds), `SendChat`/`SendChatQueued` with the history, the
//! chat input line (`OnInput` with name and command completion) and the
//! drawing of the lines (`OnPrepareLines`/`OnRender`).
//!
//! Without a text renderer (headless) the lines are kept and logged but
//! not drawn.

use std::cell::Cell;
use std::rc::Rc;

use renet_client::ClientState;
use renet_console::keys::*;
use renet_console::ringbuffer::{FLAG_RECYCLE, ItemId, RingBuffer};
use renet_console::{CFGFLAG_CLIENT, CFGFLAG_STORE, ColorHSLA, ColorRGBA};
use renet_graphics::{ColorRgba, Corners, Graphics, Vec2 as GVec2};
use renet_net::time::{time_freq, time_get};
use renet_protocol::game::*;
use renet_protocol::system::MSGFLAG_VITAL;
use renet_text::{
    DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, TEXT_RENDER_FLAG_NO_AUTOMATIC_QUAD_UPLOAD,
    TextContainerIndex, TextCursor, TextRender,
};
use renet_ui::{InputPriority, LineInput, UiRect};

use crate::component::{ChatApi, Component, Ctx};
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
    fn reset(&mut self, text: Option<&mut TextRender>, gfx: &mut Graphics) {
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
    }
}

/// `CChat::CCommand`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Command {
    name: String,
    params: String,
    help_text: String,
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
        for line in &mut self.lines {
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
    }

    /// `EnableMode(Team)`.
    pub fn enable_mode(&mut self, ctx: &mut Ctx<'_>, team: i32) {
        if ctx.client.state() == ClientState::DemoPlayback {
            return;
        }

        if self.mode == MODE_NONE {
            self.mode = if team != 0 { MODE_TEAM } else { MODE_ALL };

            self.completion_chosen = -1;
            self.completion_used = false;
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
            self.input
                .deactivate(&mut EngineUiInput(&mut *ctx.client.input));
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

    fn print_line(line: &ChatLine, cfg: &renet_console::Config) {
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
        renet_client::logger::log_with_color(
            renet_client::logger::Level::Info,
            from,
            &format!(
                "{}{}{}",
                line.name,
                if line.client_id >= 0 { ": " } else { "" },
                line.text
            ),
            Some(log_color),
        );
    }

    /// `SendChatQueued`.
    fn send_chat_queued(&mut self, ctx: &mut Ctx<'_>, line: &str) {
        if line.is_empty() {
            return;
        }

        let mut add_entry = false;

        if self.last_chat_send + time_freq() < time_get() {
            let team = if self.mode == MODE_ALL { 0 } else { 1 };
            self.send_chat(ctx, team, line);
            add_entry = true;
        } else if self.pending_chat_counter < 3 {
            self.pending_chat_counter += 1;
            add_entry = true;
        }

        if add_entry {
            let team = if self.mode == MODE_ALL { 0 } else { 1 };
            self.history
                .allocate(HISTORY_ENTRY_SIZE + line.len(), (team, line.to_owned()));
        }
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
        let x = 5.0;
        let font_size = Self::font_size(cfg);

        // only assume scoreboard when screen ratio is widescreen(something around 16:9)
        let is_score_board_open = scoreboard_active && gfx.screen_aspect() > 1.7;
        let show_large_area =
            self.show || (self.mode != MODE_NONE && cfg.cl_showchat == 1) || cfg.cl_showchat == 2;
        let force_recreate = is_score_board_open != self.prev_score_board_showed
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

        let now = time_get();
        let line_width = (if is_score_board_open {
            85.0f32.max(font_size * 85.0 / 6.0)
        } else {
            cfg.cl_chat_width as f32
        }) - (real_msg_padding_x * 1.5)
            - real_msg_padding_tee;

        let height_limit = if is_score_board_open {
            180.0
        } else if self.prev_show_chat {
            50.0
        } else {
            200.0
        };
        let begin = x;
        let text_begin = begin + real_msg_padding_x / 2.0;
        let offset_type = if is_score_board_open { 1 } else { 0 };

        for i in 0..MAX_LINES {
            let idx = (self.current_line + MAX_LINES - i) % MAX_LINES;
            let line = &mut self.lines[idx];
            if !line.initialized {
                break;
            }
            if now > line.time + 16 * time_freq() && !self.prev_show_chat {
                break;
            }

            if line.text_container_index.valid() && !force_recreate {
                continue;
            }

            text.delete_text_container(gfx, &mut line.text_container_index);
            gfx.delete_quad_container(&mut line.quad_container_index);

            let mut client_id = String::new();
            if cfg.cl_show_ids != 0 && line.client_id >= 0 && !line.name.is_empty() {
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
            if cfg.cl_streamer_mode != 0 && line.client_id == SERVER_MSG {
                if line
                    .text
                    .starts_with("Team save in progress. You'll be able to load with '/load ")
                    && line.text.ends_with('\'')
                {
                    line_text =
                        "Team save in progress. You'll be able to load with '/load *** *** ***'";
                } else if line
                    .text
                    .starts_with("Team save in progress. You'll be able to load with '/load")
                    && line.text.ends_with("if it fails")
                {
                    line_text = "Team save in progress. You'll be able to load with '/load *** *** ***' if save is successful or with '/load *** *** ***' if it fails";
                } else if line.text.starts_with("Team successfully saved by ")
                    && line.text.ends_with(" to continue")
                {
                    line_text =
                        "Team successfully saved by ***. Use '/load *** *** ***' to continue";
                }
            }
            let line_text = line_text.to_owned();
            let from_player = line.client_id >= 0 && !line.name.is_empty();

            // get the y offset (calculate it if we haven't done that yet)
            if line.y_offset[offset_type] < 0.0 {
                let mut measure_cursor = TextCursor::default();
                measure_cursor.set_position(GVec2::new(text_begin, 0.0));
                measure_cursor.font_size = font_size;
                measure_cursor.flags = 0;
                measure_cursor.line_width = line_width;

                if from_player {
                    measure_cursor.x += real_msg_padding_tee;

                    if line.friend && cfg.cl_message_friend != 0 {
                        text.text_ex(gfx, &mut measure_cursor, "♥ ", None);
                    }
                }

                text.text_ex(gfx, &mut measure_cursor, &client_id, None);
                text.text_ex(gfx, &mut measure_cursor, &line.name, None);
                if line.times_repeated > 0 {
                    text.text_ex(gfx, &mut measure_cursor, &count, None);
                }

                if from_player {
                    text.text_ex(gfx, &mut measure_cursor, ": ", None);
                }

                let mut append_cursor = measure_cursor.clone();
                append_cursor.longest_line_width = 0.0;
                if !is_score_board_open && cfg.cl_chat_old == 0 {
                    append_cursor.start_x = measure_cursor.x;
                    append_cursor.line_width -= measure_cursor.longest_line_width;
                }

                text.text_ex(gfx, &mut append_cursor, &line_text, None);

                line.y_offset[offset_type] = append_cursor.height() + real_msg_padding_y;
            }

            y -= line.y_offset[offset_type];

            // cut off if msgs waste too much space
            if y < height_limit {
                break;
            }

            // the position the text was created
            line.text_y_offset = y + real_msg_padding_y / 2.0;

            let cur_render_flags = text.render_flags();
            text.set_render_flags(cur_render_flags | TEXT_RENDER_FLAG_NO_AUTOMATIC_QUAD_UPLOAD);

            // reset the cursor
            let mut line_cursor = TextCursor::default();
            line_cursor.set_position(GVec2::new(text_begin, line.text_y_offset));
            line_cursor.font_size = font_size;
            line_cursor.line_width = line_width;

            // Message is from valid player
            if from_player {
                line_cursor.x += real_msg_padding_tee;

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

            // render name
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
                &line.name.clone(),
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
                // regular message
                hsla(cfg.cl_message_color)
            };
            text.set_text_color(color);

            let mut append_cursor = line_cursor.clone();
            append_cursor.longest_line_width = 0.0;
            if !is_score_board_open && cfg.cl_chat_old == 0 {
                append_cursor.start_x = line_cursor.x;
                append_cursor.line_width -= line_cursor.longest_line_width;
            }

            text.create_or_append_text_container(
                gfx,
                &mut line.text_container_index,
                &mut append_cursor,
                &line_text,
                None,
            );

            if cfg.cl_chat_old == 0 && (!line.text.is_empty() || !line.name.is_empty()) {
                let mut full_width = real_msg_padding_x * 1.5;
                if !is_score_board_open && cfg.cl_chat_old == 0 {
                    full_width += line_cursor.longest_line_width + append_cursor.longest_line_width;
                } else {
                    full_width += line_cursor
                        .longest_line_width
                        .max(append_cursor.longest_line_width);
                }
                gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
                line.quad_container_index = gfx.create_rect_quad_container(
                    begin,
                    y,
                    full_width,
                    line.y_offset[offset_type],
                    Self::message_rounding(cfg),
                    Corners::ALL,
                );
            }

            text.set_render_flags(cur_render_flags);
            if line.text_container_index.valid() {
                text.upload_text_container(gfx, &line.text_container_index);
            }
        }

        text.set_text_color(DEFAULT_TEXT_COLOR);
    }

    /// The `m_Mode != MODE_NONE` part of `OnRender`: the input line.
    fn render_input(
        &mut self,
        ctx: &mut Ctx<'_>,
        x: f32,
        y: f32,
        scaled_font_size: f32,
        width: f32,
        height: f32,
    ) {
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.borrow_mut();
        let (gfx, text) = (&mut *gfx, &mut *text);

        // render chat input
        let mut input_cursor = TextCursor::default();
        input_cursor.set_position(GVec2::new(x, y));
        input_cursor.font_size = scaled_font_size;
        input_cursor.line_width = width - 190.0;

        let label = if self.mode == MODE_ALL {
            localize("All")
        } else if self.mode == MODE_TEAM {
            localize("Team")
        } else {
            localize("Chat")
        };
        text.text_ex(gfx, &mut input_cursor, &label, None);
        text.text_ex(gfx, &mut input_cursor, ": ", None);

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

        let mut scroll_offset = self.input.scroll_offset();
        let mut scroll_offset_change = self.input.scroll_offset_change();

        let mut ui_input = EngineUiInput(&mut *ctx.client.input);
        self.input.activate(&mut ui_input, InputPriority::Chat); // Ensure that the input is active
        let input_cursor_rect =
            UiRect::new(input_cursor.x, input_cursor.y - scroll_offset, 0.0, 0.0);
        let was_changed = self.input.was_changed();
        let was_cursor_changed = self.input.was_cursor_changed();
        let changed = was_changed || was_cursor_changed;
        let bounding_box = self.input.render(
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

        gfx.clip_disable();

        // Scroll up or down to keep the caret inside the clipping rect
        let caret_position_y = self.input.caret_position().y - scroll_offset_change;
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
            for command in &self.server_commands {
                if renet_engine::strutil::startswith_nocase(
                    command.name.as_bytes(),
                    &s.as_bytes()[1..],
                )
                .is_some()
                {
                    input_cursor.x += text.text_width(
                        gfx,
                        input_cursor.font_size,
                        &s,
                        None,
                        input_cursor.line_width,
                        0,
                    );
                    input_cursor.y = self.input.caret_position().y;
                    text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 0.5));
                    let rest = command.name.get(s.len() - 1..).unwrap_or("");
                    text.text_ex(gfx, &mut input_cursor, rest, None);
                    text.set_text_color(DEFAULT_TEXT_COLOR);
                    break;
                }
            }
        }
    }

    /// `OnInput` while the chat is open.
    fn handle_input(&mut self, ctx: &mut Ctx<'_>, event: &renet_client::input::InputEvent) -> bool {
        use renet_client::input::FLAG_PRESS;
        if self.mode == MODE_NONE {
            return false;
        }
        let press = event.flags & FLAG_PRESS != 0;

        if press && event.key == KEY_ESCAPE {
            self.disable_mode(ctx);
            ctx.cmds
                .push_ctx(|ctx| ctx.for_all(|c, ctx| c.on_release(ctx)));
            if ctx.config().cl_chat_reset != 0 {
                self.input.clear();
                self.history_entry = None;
                self.editing_new_line = true;
            }
        } else if press && (event.key == KEY_RETURN || event.key == KEY_KP_ENTER) {
            if self.server_commands_need_sorting {
                self.server_commands
                    .sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
                self.server_commands_need_sorting = false;
            }

            let s = self.input.string().to_owned();
            self.send_chat_queued(ctx, &s);
            self.history_entry = None;
            self.editing_new_line = true;
            self.disable_mode(ctx);
            ctx.cmds
                .push_ctx(|ctx| ctx.for_all(|c, ctx| c.on_release(ctx)));
            self.input.clear();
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

            let command_start = self.completion_buffer[1..].to_owned();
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
            if let Some(mut completion) = completion_string {
                // add part before the name
                let mut buf = str_truncate(&input, MAX_CHAT_LENGTH, self.placeholder_offset);

                // quote the name
                if input.starts_with('/') && (completion.contains(' ') || completion.contains('"'))
                {
                    // escape the name
                    let mut quoted = String::from("\"");
                    quoted.push_str(&str_escape(&completion, 128 - 1));
                    str_append(&mut quoted, "\"", 128);
                    completion = quoted;
                }

                // add the name
                str_append(&mut buf, &completion, MAX_CHAT_LENGTH);

                // add separator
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

                // add part after the name
                str_append(&mut buf, after, MAX_CHAT_LENGTH);

                self.placeholder_length = separator.len() + completion.len();
                self.input.set(&buf);
                self.input
                    .set_cursor_offset(self.placeholder_offset + self.placeholder_length);
            }
        }
    }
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
                            match mode.as_str() {
                                "all" => chat.enable_mode(cx, 0),
                                "team" => chat.enable_mode(cx, 1),
                                _ => renet_client::logger::error(
                                    "chat",
                                    "expected all or team as mode",
                                ),
                            }
                            if !msg.is_empty() || reset {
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

    fn on_state_change(&mut self, ctx: &mut Ctx<'_>, _new: ClientState, old: ClientState) {
        if old <= ClientState::Connecting {
            self.reset(ctx);
        }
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

        let font_size = Self::font_size(ctx.config());
        let x = 5.0;
        let mut y = 300.0 - 20.0 * font_size / 6.0;
        let scaled_font_size = font_size * (8.0 / 6.0);
        if self.mode != MODE_NONE {
            self.render_input(ctx, x, y, scaled_font_size, width, height);
        }

        let video = renet_video::is_current();
        if !((ctx.config().cl_showchat != 0 && !video)
            || (ctx.config().cl_video_showchat != 0 && video))
        {
            return;
        }

        y -= scaled_font_size;

        let scoreboard_active = crate::components::scoreboard::is_active(ctx);
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.borrow_mut();
        let (gfx, text) = (&mut *gfx, &mut *text);

        self.on_prepare_lines(ctx, gfx, text, y, scoreboard_active);

        let cfg = ctx.config();
        // only assume scoreboard when screen ratio is widescreen(something around 16:9)
        let is_score_board_open = scoreboard_active && gfx.screen_aspect() > 1.7;

        let now = time_get();
        let height_limit = if is_score_board_open {
            180.0
        } else if self.prev_show_chat {
            50.0
        } else {
            200.0
        };
        let offset_type = if is_score_board_open { 1 } else { 0 };

        let mut real_msg_padding_x = Self::message_padding_x(cfg);
        let mut real_msg_padding_y = Self::message_padding_y(cfg);

        if cfg.cl_chat_old != 0 {
            real_msg_padding_x = 0.0;
            real_msg_padding_y = 0.0;
        }

        let render_config = crate::components::map_layers::render_config(ctx);
        let rt = ctx.media.render_tools.borrow();

        for i in 0..MAX_LINES {
            let line = &self.lines[(self.current_line + MAX_LINES - i) % MAX_LINES];
            if !line.initialized {
                break;
            }
            if now > line.time + 16 * time_freq() && !self.prev_show_chat {
                break;
            }

            y -= line.y_offset[offset_type];

            // cut off if msgs waste too much space
            if y < height_limit {
                break;
            }

            let blend = if now > line.time + 14 * time_freq() && !self.prev_show_chat {
                1.0 - (now - line.time - 14 * time_freq()) as f32 / (2.0 * time_freq() as f32)
            } else {
                1.0
            };

            // Draw backgrounds for messages in one batch
            if cfg.cl_chat_old == 0 {
                gfx.texture_clear();
                if line.quad_container_index != -1 {
                    let c = ColorHSLA::from_packed(cfg.cl_chat_background_color, true).to_rgba();
                    gfx.set_color(ColorRgba::new(c.x, c.y, c.z, c.a * blend));
                    gfx.render_quad_container_ex(
                        line.quad_container_index,
                        0,
                        -1,
                        0.0,
                        (y + real_msg_padding_y / 2.0) - line.text_y_offset,
                        1.0,
                        1.0,
                    );
                }
            }

            if line.text_container_index.valid() {
                if cfg.cl_chat_old == 0 {
                    if let (Some(info), Some(rt)) = (&line.managed_tee_render_info, rt.as_ref()) {
                        let mut tee_render_info = info.borrow().tee_render_info.clone();
                        let tee_size = Self::message_tee_size(cfg) as i32 as f32;
                        tee_render_info.size = tee_size;

                        let row_height = font_size + real_msg_padding_y;
                        let offset_tee_y = tee_size / 2.0;
                        let full_height_minus_tee = row_height - tee_size;

                        rt.render_idle_tee_at_center(
                            gfx,
                            &render_config,
                            &tee_render_info,
                            GVec2::new(
                                x + (real_msg_padding_x + tee_size) / 2.0,
                                y + offset_tee_y + full_height_minus_tee / 2.0,
                            ),
                            EMOTE_NORMAL,
                            GVec2::new(1.0, 0.1),
                            blend,
                        );
                    }
                }

                let mut text_color = DEFAULT_TEXT_COLOR;
                text_color.a *= blend;
                let mut text_outline_color = DEFAULT_TEXT_OUTLINE_COLOR;
                text_outline_color.a *= blend;
                text.render_text_container_at(
                    gfx,
                    &line.text_container_index,
                    text_color,
                    text_outline_color,
                    0.0,
                    (y + real_msg_padding_y / 2.0) - line.text_y_offset,
                );
            }
        }
    }
}

impl ChatApi for Chat {
    fn add_line(&mut self, ctx: &mut Ctx<'_>, client_id: i32, team: i32, line: &str) {
        let cfg = ctx.client.config();
        if line.is_empty() || (client_id == SERVER_MSG && cfg.cl_show_chat_system == 0) {
            return;
        }
        if client_id >= 0 {
            let local = ctx.gs.snap.local_client_id;
            let c = &ctx.gs.clients[client_id as usize];
            if c.name.is_empty() // unknown client
                || c.chat_ignore
                || (local != client_id && cfg.cl_show_chat_friends != 0 && !c.friend)
                || (local != client_id
                    && cfg.cl_show_chat_team_members_only != 0
                    && is_other_team(ctx.gs, client_id)
                    && ctx.gs.teams.team(local) != TEAM_FLOCK)
                || (local != client_id && c.foe)
            {
                return;
            }
        }

        // trim right and set maximum length to 256 utf8-characters
        let line = trim_chat_line(line);
        if line.is_empty() {
            return;
        }

        let mut highlighted = false;

        // Custom color for new line
        let custom_color = (client_id == CLIENT_MSG).then_some(cfg.cl_message_client_color);
        let now = time_get();

        let gfx_rc = ctx.media.graphics.clone();
        let text_rc = ctx.media.text.clone();

        // Team Number:
        // 0 = global; 1 = team; 2 = sending whisper; 3 = receiving whisper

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

                Self::print_line(prev, ctx.config());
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
                            line.as_bytes(),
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
                    line.as_bytes(),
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
                    cur.name.push_str(&author.name);
                }
                cur.name_color = TEAM_BLUE;
                cur.highlighted = false;
                highlighted = false;
            } else if team == TEAM_WHISPER_RECV {
                cur.name = "←".to_owned();
                if author.active {
                    cur.name.push(' ');
                    cur.name.push_str(&author.name);
                }
                cur.name_color = TEAM_RED;
                cur.highlighted = true;
                highlighted = true;
            } else {
                cur.name = author.name.clone();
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

        Self::print_line(&cur, ctx.config());
        let is_team = cur.team;
        self.lines[self.current_line] = cur;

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
}
