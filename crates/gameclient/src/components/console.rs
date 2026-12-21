//! `CGameConsole` (`src/game/client/components/console.{h,cpp}`): the local
//! (F1) and remote (F2, rcon) consoles drawn over the game.
//!
//! The command interpreter itself is the separate `renet-console` crate
//! (like a shell); this component is only its terminal: the backlog, the
//! input line with history and tab completion, search, selection and the
//! rcon login prompt.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

use renet_client::input::{FLAG_PRESS, FLAG_TEXT, InputEvent};
use renet_client::{ClientState, logger};
use renet_console::completion::{Completion, CompletionSources, History};
use renet_console::console::{CLIENT_ID_UNSPECIFIED, CMDLINE_LENGTH};
use renet_console::keys::*;
use renet_console::ringbuffer::{FLAG_RECYCLE, ItemId, RingBuffer};
use renet_console::{CFGFLAG_CLIENT, CFGFLAG_SERVER, cstr};
use renet_graphics::{ColorRgba, Corners, Graphics, QuadItem, Vec2 as GVec2};
use renet_text::{
    DEFAULT_TEXT_COLOR, SelectionMode, TEXTALIGN_BL, TextBoundingBox, TextColorSplit, TextCursor,
    TextRender,
};
use renet_ui::{InputPriority, LineInput, MouseSelection, TouchState, UiCtx, UiRect};

use crate::component::{Component, ComponentId, Ctx, GameConsoleApi};
use crate::localization::localize;
use crate::ui_glue::EngineUiInput;

const FONT_SIZE: f32 = 10.0;
const LINE_SPACING: f32 = 1.0;
const STATE_CHANGE_DURATION: f32 = 0.1;

const CONSOLE_CLOSED: i32 = 0;
const CONSOLE_OPENING: i32 = 1;
const CONSOLE_OPEN: i32 = 2;
const CONSOLE_CLOSING: i32 = 3;

pub const CONSOLETYPE_LOCAL: i32 = 0;
pub const CONSOLETYPE_REMOTE: i32 = 1;

/// `sizeof(CBacklogEntry)` on LP64 (float, int, `ColorRGBA`, `size_t`,
/// `char[1]`, padded to 8): each backlog entry takes this plus its text in
/// the 1 MiB ring buffers, so the oldest lines are recycled at the same
/// moment as upstream.
const BACKLOG_ENTRY_SIZE: usize = 40;
const BACKLOG_SIZE: usize = 1024 * 1024;

const SEARCH_HIGHLIGHT_COLOR: ColorRgba = ColorRgba::new(1.0, 0.0, 0.0, 1.0);
const SEARCH_SELECTED_COLOR: ColorRgba = ColorRgba::new(1.0, 1.0, 0.0, 1.0);

/// `CBacklogEntry`.
#[derive(Clone, Debug)]
struct BacklogEntry {
    y_offset: f32,
    line_count: i32,
    print_color: ColorRgba,
    text: String,
}

type Backlog = RingBuffer<BacklogEntry>;

fn new_backlog() -> Backlog {
    RingBuffer::new(BACKLOG_SIZE, FLAG_RECYCLE)
}

/// `CInstance::SSearchMatch`.
#[derive(Clone, Copy, Debug)]
struct SearchMatch {
    pos: i32,
    start_line: i32,
    end_line: i32,
    entry_line: i32,
}

/// What the text measurements need: `TextRender()` with its graphics and
/// `Ui()->Screen()->w`.
struct Measure<'a> {
    gfx: &'a mut Graphics,
    text: &'a mut TextRender,
}

impl Measure<'_> {
    fn screen_w(&self) -> f32 {
        self.gfx.screen_aspect() * 600.0
    }
}

/// `CGameConsole::CInstance`.
struct Instance {
    backlog: Backlog,
    /// `m_BacklogPending` behind `m_BacklogPendingLock`: the logger writes
    /// here from any thread.
    pending: Arc<Mutex<Backlog>>,
    history: History,
    input: LineInput,
    name: &'static str,
    ty: i32,
    backlog_cur_line: i32,
    backlog_last_active_line: i32,
    lines_rendered: i32,

    bounding_box: TextBoundingBox,
    last_input_height: f32,

    mouse_is_press: bool,
    mouse_press: GVec2,
    mouse_release: GVec2,
    cur_sel_start: i32,
    cur_sel_end: i32,
    has_selection: bool,
    new_line_counter: i32,

    completion: Completion,
    completion_render_offset: f32,
    completion_render_offset_change: f32,

    user: String,
    user_got: bool,
    username_req: bool,

    searching: bool,
    current_match_index: i32,
    current_search_string: String,
    search_matches: Vec<SearchMatch>,

    /// Lines the input's clipboard callback wants executed (`ExecuteLine`
    /// needs the game client, so they run right after the input event).
    clipboard_lines: Rc<RefCell<Vec<String>>>,
}

impl Instance {
    fn new(ty: i32) -> Self {
        let (name, flag_mask) = if ty == CONSOLETYPE_LOCAL {
            ("local_console", CFGFLAG_CLIENT)
        } else {
            ("remote_console", CFGFLAG_SERVER)
        };
        let mut inst = Instance {
            backlog: new_backlog(),
            pending: Arc::new(Mutex::new(new_backlog())),
            history: History::new(),
            input: LineInput::with_size(CMDLINE_LENGTH),
            name,
            ty,
            backlog_cur_line: 0,
            backlog_last_active_line: -1,
            lines_rendered: 0,
            bounding_box: TextBoundingBox {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            },
            last_input_height: 0.0,
            mouse_is_press: false,
            mouse_press: GVec2::new(0.0, 0.0),
            mouse_release: GVec2::new(0.0, 0.0),
            cur_sel_start: 0,
            cur_sel_end: 0,
            has_selection: false,
            new_line_counter: 0,
            completion: Completion::new(flag_mask),
            completion_render_offset: 0.0,
            completion_render_offset_change: 0.0,
            user: String::new(),
            user_got: false,
            username_req: false,
            searching: false,
            current_match_index: -1,
            current_search_string: String::new(),
            search_matches: Vec::new(),
            clipboard_lines: Rc::new(RefCell::new(Vec::new())),
        };
        inst.reset();
        inst.set_execute_clipboard_callback();
        inst
    }

    fn set_execute_clipboard_callback(&self) {
        let q = self.clipboard_lines.clone();
        self.input
            .set_clipboard_line_callback(Some(Box::new(move |s: &str| {
                if !s.is_empty() {
                    q.borrow_mut().push(s.to_string());
                }
            })));
    }

    fn pending(&self) -> std::sync::MutexGuard<'_, Backlog> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `ClearBacklog`.
    fn clear_backlog(&mut self) {
        self.pending().clear();
        self.backlog.clear();
        self.backlog_cur_line = 0;
        self.clear_search();
    }

    /// `UpdateBacklogTextAttributes`.
    fn update_backlog_text_attributes(&mut self, m: &mut Measure<'_>) {
        let mut cur = self.backlog.first();
        while let Some(id) = cur {
            self.update_entry_text_attributes(m, id);
            cur = self.backlog.next(id);
        }
    }

    /// Allocates an entry in `backlog` with the pop callback of the
    /// constructor (keeps the new-line counter and search matches in step
    /// with recycled lines).
    fn backlog_allocate(&mut self, entry: BacklogEntry) {
        let size = BACKLOG_ENTRY_SIZE + entry.text.len();
        let new_line_counter = &mut self.new_line_counter;
        let matches = &mut self.search_matches;
        self.backlog.allocate_with_pop(size, entry, |popped| {
            if popped.line_count != -1 {
                *new_line_counter -= popped.line_count;
                for m in matches.iter_mut() {
                    m.start_line += popped.line_count;
                    m.end_line += popped.line_count;
                    m.entry_line += popped.line_count;
                }
            }
        });
    }

    /// `PumpBacklogPending` (`Ui()->MapScreen()` is done by the caller).
    fn pump_backlog_pending(&mut self, m: Option<&mut Measure<'_>>) {
        let entries: Vec<BacklogEntry> = {
            let mut p = self.pending();
            let mut v = Vec::new();
            let mut cur = p.first();
            while let Some(id) = cur {
                if let Some(e) = p.get(id) {
                    v.push(e.clone());
                }
                cur = p.next(id);
            }
            p.clear();
            v
        };
        for e in entries {
            self.backlog_allocate(e);
        }
        if let Some(m) = m {
            let mut cur = self.backlog.first();
            while let Some(id) = cur {
                if self.backlog.get(id).is_some_and(|e| e.line_count == -1) {
                    self.update_entry_text_attributes(m, id);
                    self.new_line_counter += self.backlog.get(id).map_or(0, |e| e.line_count);
                }
                cur = self.backlog.next(id);
            }
        }
    }

    /// `ClearHistory`.
    #[allow(dead_code)]
    fn clear_history(&mut self) {
        self.history.clear();
    }

    /// `Reset`.
    fn reset(&mut self) {
        self.completion_render_offset = 0.0;
        self.completion_render_offset_change = 0.0;
        self.completion.reset();
    }

    /// `PrintLine`.
    fn print_line(&self, line: &str, color: ColorRgba) {
        push_pending(&self.pending, line, color);
    }

    /// `ExecuteLine`.
    fn execute_line(&mut self, ctx: &mut Ctx<'_>, line: &str) {
        if self.ty == CONSOLETYPE_LOCAL || ctx.client.rcon_authed() {
            self.history.add(line);
            // print out the user's commands before they get run
            let buf = cstr::copy_trunc_str(&format!("> {line}"), CMDLINE_LENGTH + 3);
            self.print_line(&buf, DEFAULT_TEXT_COLOR);
        }

        if self.ty == CONSOLETYPE_LOCAL {
            ctx.client
                .console
                .execute_line(line, CLIENT_ID_UNSPECIFIED, true);
        } else if ctx.client.rcon_authed() {
            ctx.client.rcon(line);
        } else if !self.user_got && self.username_req {
            self.user_got = true;
            self.user = cstr::copy_trunc_str(line, 64);
        } else {
            let dummy = ctx.dummy();
            let user = self.user.clone();
            ctx.client.rcon_auth(&user, line, dummy);
            self.user_got = false;
        }
    }

    fn run_clipboard_lines(&mut self, ctx: &mut Ctx<'_>) {
        let lines: Vec<String> = std::mem::take(&mut *self.clipboard_lines.borrow_mut());
        for l in lines {
            self.execute_line(ctx, &l);
        }
    }

    fn use_temp(&self, ctx: &Ctx<'_>) -> bool {
        self.ty == CONSOLETYPE_REMOTE
            && ctx.client.rcon_authed()
            && ctx.client.use_temp_rcon_commands()
    }

    /// `UpdateCompletionSuggestions`.
    fn update_completion_suggestions(&mut self, ctx: &Ctx<'_>) {
        let use_temp = self.use_temp(ctx);
        let input = self.input.string().to_owned();
        let cursor = self.input.cursor_offset() as i32;
        let cfg = ctx.client.config_manager.borrow();
        let maps = |s: &str| possible_maps(ctx, s);
        let tunings = possible_tunings;
        let sources = CompletionSources {
            config: Some(&cfg),
            maps: &maps,
            tunings: &tunings,
        };
        self.completion
            .update_suggestions(&ctx.client.console, &input, cursor, use_temp, &sources);
    }

    /// `CInstance::OnInput`.
    fn on_input(
        &mut self,
        ctx: &mut Ctx<'_>,
        m: &mut Option<Measure<'_>>,
        event: &InputEvent,
        console_state: i32,
    ) -> bool {
        let mut handled = false;

        // Don't allow input while the console is opening/closing
        if console_state == CONSOLE_OPENING || console_state == CONSOLE_CLOSING {
            return handled;
        }

        let backlog_prev_line = self.backlog_cur_line;
        if event.flags & FLAG_PRESS != 0 {
            let key = event.key;
            if key == KEY_RETURN || key == KEY_KP_ENTER {
                if !self.searching {
                    if !self.input.is_empty()
                        || (self.username_req && !ctx.client.rcon_authed() && !self.user_got)
                    {
                        let s = self.input.string().to_owned();
                        self.execute_line(ctx, &s);
                        self.input.clear();
                        self.history.reset_cursor();
                    }
                } else {
                    let dir = if ctx.client.input.shift_is_pressed() {
                        -1
                    } else {
                        1
                    };
                    self.select_next_search_match(m, dir);
                }
                handled = true;
            } else if key == KEY_UP {
                if self.searching {
                    self.select_next_search_match(m, -1);
                } else if self.ty == CONSOLETYPE_LOCAL || ctx.client.rcon_authed() {
                    if let Some(e) = self.history.up() {
                        self.input.set(&e);
                    }
                }
                handled = true;
            } else if key == KEY_DOWN {
                if self.searching {
                    self.select_next_search_match(m, 1);
                } else if self.ty == CONSOLETYPE_LOCAL || ctx.client.rcon_authed() {
                    match self.history.down() {
                        Some(e) => self.input.set(&e),
                        None => self.input.clear(),
                    }
                }
                handled = true;
            } else if key == KEY_TAB {
                let direction = if ctx.client.input.shift_is_pressed() {
                    -1
                } else {
                    1
                };
                if !self.searching {
                    let use_temp = self.use_temp(ctx);
                    let input = self.input.string().to_owned();
                    let cursor = self.input.cursor_offset() as i32;
                    let can_complete = self.ty == CONSOLETYPE_LOCAL || ctx.client.rcon_authed();
                    let result = {
                        let cfg = ctx.client.config_manager.borrow();
                        let ctx_ref: &Ctx<'_> = ctx;
                        let maps = |s: &str| possible_maps(ctx_ref, s);
                        let tunings = possible_tunings;
                        let sources = CompletionSources {
                            config: Some(&cfg),
                            maps: &maps,
                            tunings: &tunings,
                        };
                        self.completion.tab(
                            &ctx_ref.client.console,
                            direction,
                            &input,
                            cursor,
                            can_complete,
                            use_temp,
                            &sources,
                        )
                    };
                    if self.completion.completion_dirty {
                        // CInstance::Reset() also resets the animation
                        self.completion_render_offset = 0.0;
                        self.completion_render_offset_change = 0.0;
                    }
                    if let Some((line, cur)) = result {
                        self.input.set(&line);
                        self.input.set_cursor_offset(cur.max(0) as usize);
                    }
                } else {
                    // Use Tab / Shift-Tab to cycle through search matches
                    self.select_next_search_match(m, direction);
                }
                handled = true;
            } else if key == KEY_PAGEUP {
                self.backlog_cur_line += self.get_lines_to_scroll(m, -1, self.lines_rendered);
                handled = true;
            } else if key == KEY_PAGEDOWN {
                self.backlog_cur_line -= self.get_lines_to_scroll(m, 1, self.lines_rendered);
                if self.backlog_cur_line < 0 {
                    self.backlog_cur_line = 0;
                }
                handled = true;
            } else if key == KEY_MOUSE_WHEEL_UP {
                self.backlog_cur_line += self.get_lines_to_scroll(m, -1, 1);
                handled = true;
            } else if key == KEY_MOUSE_WHEEL_DOWN {
                self.backlog_cur_line -= 1;
                if self.backlog_cur_line < 0 {
                    self.backlog_cur_line = 0;
                }
                handled = true;
            }
            // in order not to conflict with CLineInput's handling of Home/End only
            // react to it when the input is empty
            else if key == KEY_HOME && self.input.is_empty() {
                self.backlog_cur_line += self.get_lines_to_scroll(m, -1, -1);
                self.backlog_last_active_line = self.backlog_cur_line;
                handled = true;
            } else if key == KEY_END && self.input.is_empty() {
                self.backlog_cur_line = 0;
                handled = true;
            } else if key == KEY_ESCAPE && self.searching {
                self.set_searching(m, false);
                handled = true;
            } else if key == KEY_F && ctx.client.input.modifier_is_pressed() {
                self.set_searching(m, true);
                handled = true;
            }
        }

        if self.backlog_cur_line != backlog_prev_line {
            self.has_selection = false;
        }

        if !handled {
            let ui_event = renet_ui::InputEvent {
                flags: event.flags,
                key: event.key,
                input_count: event.input_count,
                text: event.text.clone(),
            };
            handled = self
                .input
                .process_input(&mut EngineUiInput(&mut *ctx.client.input), &ui_event);
            self.run_clipboard_lines(ctx);
            if handled {
                self.update_search(m);
            }
        }

        if event.flags & (FLAG_PRESS | FLAG_TEXT) != 0 {
            let key_is_tab_or_shift =
                event.key == KEY_TAB || event.key == KEY_LSHIFT || event.key == KEY_RSHIFT;
            let input = self.input.string().to_owned();
            let cursor = self.input.cursor_offset() as i32;
            let use_temp = self.use_temp(ctx);
            self.completion.on_input_changed(
                &ctx.client.console,
                &input,
                cursor,
                key_is_tab_or_shift,
                use_temp,
            );
            if !key_is_tab_or_shift {
                self.completion_render_offset = 0.0;
                self.completion_render_offset_change = 0.0;
            }
        }

        handled
    }

    fn select_next_search_match(&mut self, m: &mut Option<Measure<'_>>, direction: i32) {
        if !self.search_matches.is_empty() {
            self.current_match_index += direction;
            if self.current_match_index >= self.search_matches.len() as i32 {
                self.current_match_index = 0;
            }
            if self.current_match_index < 0 {
                self.current_match_index = self.search_matches.len() as i32 - 1;
            }
            self.has_selection = false;
            // Also scroll to the correct line
            let sm = self.search_matches[self.current_match_index as usize];
            self.scroll_to_center(m, sm.start_line, sm.end_line);
        }
    }

    /// `GetLinesToScroll`.
    fn get_lines_to_scroll(
        &mut self,
        m: &mut Option<Measure<'_>>,
        direction: i32,
        lines_to_scroll: i32,
    ) -> i32 {
        let mut entry = self.backlog.last();
        let mut line = 0;
        let lines_to_skip = if direction == -1 {
            self.backlog_cur_line + self.lines_rendered
        } else {
            self.backlog_cur_line - 1
        };
        while line < lines_to_skip
            && let Some(id) = entry
        {
            line += self.entry_line_count(m, id);
            entry = self.backlog.prev(id);
        }

        let mut amount = (line - lines_to_skip).max(0);
        while let Some(id) = entry {
            if !(lines_to_scroll <= 0 || amount < lines_to_scroll) {
                break;
            }
            amount += self.entry_line_count(m, id);
            entry = if direction == -1 {
                self.backlog.prev(id)
            } else {
                self.backlog.next(id)
            };
        }

        if lines_to_scroll > 0 {
            amount.min(lines_to_scroll)
        } else {
            amount
        }
    }

    /// The `m_LineCount == -1` check plus `UpdateEntryTextAttributes`.
    fn entry_line_count(&mut self, m: &mut Option<Measure<'_>>, id: ItemId) -> i32 {
        if self.backlog.get(id).is_some_and(|e| e.line_count == -1)
            && let Some(m) = m.as_mut()
        {
            self.update_entry_text_attributes(m, id);
        }
        self.backlog.get(id).map_or(0, |e| e.line_count)
    }

    /// `ScrollToCenter`.
    fn scroll_to_center(&mut self, m: &mut Option<Measure<'_>>, start_line: i32, end_line: i32) {
        // This method is used to scroll lines from `StartLine` to `EndLine` to the center of the screen, if possible.

        // Find target line
        let target = 0.max(
            ((start_line - (start_line - end_line).min(self.lines_rendered) / 2) as f32).ceil()
                as i32
                - self.lines_rendered / 2,
        );
        if self.backlog_cur_line == target {
            return;
        }

        // Compute actual amount of lines to scroll to make sure lines fit in viewport and we don't have empty space
        let direction = if self.backlog_cur_line - target < 0 {
            -1
        } else {
            1
        };
        let lines_to_scroll = (target - self.backlog_cur_line).abs();
        let computed = self.get_lines_to_scroll(m, direction, lines_to_scroll);

        if direction == -1 {
            self.backlog_cur_line += computed;
        } else {
            self.backlog_cur_line -= computed;
        }
    }

    /// `UpdateEntryTextAttributes`.
    fn update_entry_text_attributes(&mut self, m: &mut Measure<'_>, id: ItemId) {
        let line_width = m.screen_w() - 10.0;
        let Some(e) = self.backlog.get_mut(id) else {
            return;
        };
        let mut cursor = TextCursor {
            font_size: FONT_SIZE,
            flags: 0,
            line_width,
            max_lines: 10,
            line_spacing: LINE_SPACING,
            ..TextCursor::default()
        };
        m.text.text_ex(m.gfx, &mut cursor, &e.text, None);
        e.y_offset = cursor.height();
        e.line_count = cursor.line_count;
    }

    /// `IsInputHidden`.
    fn is_input_hidden(&self, ctx: &Ctx<'_>) -> bool {
        if self.ty != CONSOLETYPE_REMOTE {
            return false;
        }
        if ctx.client.state() != ClientState::Online || self.searching {
            return false;
        }
        if ctx.client.rcon_authed() {
            return false;
        }
        self.user_got || !self.username_req
    }

    /// `SetSearching`.
    fn set_searching(&mut self, m: &mut Option<Measure<'_>>, searching: bool) {
        self.searching = searching;
        if searching {
            self.input.set_clipboard_line_callback(None); // restore default behavior (replace newlines with spaces)
            self.input.set(&self.current_search_string.clone());
            self.input.select_all();
            self.update_search(m);
        } else {
            self.set_execute_clipboard_callback();
            self.input.clear();
        }
    }

    /// `ClearSearch`.
    fn clear_search(&mut self) {
        self.search_matches.clear();
        self.current_match_index = -1;
        self.input.clear();
        self.current_search_string.clear();
    }

    /// `UpdateSearch`.
    fn update_search(&mut self, m: &mut Option<Measure<'_>>) {
        if !self.searching {
            return;
        }

        let search_text = self.input.string().to_owned();
        let search_changed = crate::util::str_utf8_comp_nocase_num(
            search_text.as_bytes(),
            self.current_search_string.as_bytes(),
            usize::MAX,
        ) != 0;

        let search_length = self.input.len();
        self.current_search_string = search_text.clone();

        self.search_matches.clear();
        if search_text.is_empty() {
            self.current_match_index = -1;
            return;
        }

        if search_changed {
            self.current_match_index = -1;
            self.has_selection = false;
        }

        let Some(mm) = m.as_mut() else { return };
        let line_width = (mm.screen_w() - 10.0) as i32;

        let mut entry = self.backlog.last();
        let mut entry_line = 0;
        let mut line_to_scroll_start = 0;
        let mut line_to_scroll_end = 0;

        while let Some(id) = entry {
            let (text, entry_line_count) = match self.backlog.get(id) {
                Some(e) => (e.text.clone(), e.line_count),
                None => break,
            };
            let bytes = text.as_bytes();
            let mut search_pos =
                renet_engine::strutil::utf8_find_nocase(bytes, search_text.as_bytes());

            // Find all occurrences of the search string and save their positions
            let mut base = 0usize;
            while let Some(found) = search_pos {
                let pos = (base + found) as i32;

                if entry_line_count == 1 {
                    self.search_matches.push(SearchMatch {
                        pos,
                        start_line: entry_line,
                        end_line: entry_line,
                        entry_line,
                    });
                    if entry_line > line_to_scroll_start {
                        line_to_scroll_start = entry_line;
                        line_to_scroll_end = entry_line;
                    }
                } else {
                    // A match can span multiple lines in case of a multiline entry, so we need to know which line the match starts at
                    // and which line it ends at in order to put it in viewport properly

                    // Compute line of end match
                    let line_count = mm
                        .text
                        .text_size(
                            mm.gfx,
                            FONT_SIZE,
                            &text,
                            Some(pos as usize + search_length),
                            line_width as f32,
                            0,
                        )
                        .line_count;
                    let end_line = entry_line_count - line_count;
                    let match_end_line = entry_line + end_line;

                    // Compute line of start of match
                    let mut match_start_line = match_end_line;
                    if line_count > 1 {
                        let line_count2 = mm
                            .text
                            .text_size(
                                mm.gfx,
                                FONT_SIZE,
                                &text,
                                Some(pos as usize),
                                line_width as f32,
                                0,
                            )
                            .line_count;
                        let start_line = entry_line_count - line_count2;
                        match_start_line = entry_line + start_line;
                    }

                    if match_start_line > line_to_scroll_start {
                        line_to_scroll_start = match_start_line;
                        line_to_scroll_end = match_end_line;
                    }

                    self.search_matches.push(SearchMatch {
                        pos,
                        start_line: match_start_line,
                        end_line: match_end_line,
                        entry_line,
                    });
                }

                base = pos as usize + search_length;
                search_pos = if base <= bytes.len() {
                    renet_engine::strutil::utf8_find_nocase(&bytes[base..], search_text.as_bytes())
                } else {
                    None
                };
            }

            entry_line += entry_line_count;
            entry = self.backlog.prev(id);
        }

        if !self.search_matches.is_empty() && search_changed {
            self.current_match_index = 0;
        } else {
            self.current_match_index = self
                .current_match_index
                .clamp(-1, self.search_matches.len() as i32 - 1);
        }

        // Reverse order of lines by sorting so we have matches from top to bottom instead of bottom to top
        self.search_matches.sort_by(|a, b| {
            if a.start_line == b.start_line {
                a.pos.cmp(&b.pos) // Make sure to keep position order
            } else {
                b.start_line.cmp(&a.start_line)
            }
        });

        if !self.search_matches.is_empty() && search_changed {
            self.scroll_to_center(m, line_to_scroll_start, line_to_scroll_end);
        }
    }

    /// `Dump`.
    fn dump(&mut self, ctx: &mut Ctx<'_>) {
        let timestamp = renet_client::util::str_timestamp();
        let filename = format!("dumps/{}_dump_{}.txt", self.name, timestamp);
        match ctx.client.storage.open_file(
            &filename,
            renet_engine::storage::IOFLAG_WRITE,
            renet_engine::storage::TYPE_SAVE,
        ) {
            Some((mut file, _)) => {
                use std::io::Write;
                self.pump_backlog_pending(None);
                let mut cur = self.backlog.first();
                while let Some(id) = cur {
                    if let Some(e) = self.backlog.get(id) {
                        let _ = file.write_all(e.text.as_bytes());
                        let _ = file.write_all(b"\n");
                    }
                    cur = self.backlog.next(id);
                }
                logger::info(
                    "console",
                    &format!("{} contents were written to '{}'", self.name, filename),
                );
            }
            None => logger::error("console", &format!("Failed to open '{filename}'")),
        }
    }
}

/// `m_BacklogPending.Allocate` + fill (`PrintLine`).
fn push_pending(pending: &Mutex<Backlog>, line: &str, color: ColorRgba) {
    let mut p = pending.lock().unwrap_or_else(|e| e.into_inner());
    p.allocate(
        BACKLOG_ENTRY_SIZE + line.len(),
        BacklogEntry {
            y_offset: -1.0,
            line_count: -1,
            print_color: color,
            text: line.to_string(),
        },
    );
}

/// `PossibleTunings`.
fn possible_tunings(s: &str) -> Vec<String> {
    use renet_game::tuning::TuningParams;
    (0..TuningParams::num())
        .map(TuningParams::name)
        .filter(|n| cstr::find_nocase(n.as_bytes(), s.as_bytes()).is_some())
        .map(str::to_string)
        .collect()
}

/// `CGameConsole::PossibleMaps`.
fn possible_maps(ctx: &Ctx<'_>, s: &str) -> Vec<String> {
    ctx.client
        .maplist_entries()
        .iter()
        .filter(|e| cstr::find_nocase(e.as_bytes(), s.as_bytes()).is_some())
        .cloned()
        .collect()
}

/// `Prompt`.
fn prompt_text(con: &Instance, console_type: i32, ctx: &Ctx<'_>) -> String {
    let p = if con.searching {
        format!("{}: ", localize("Searching"))
    } else if console_type == CONSOLETYPE_REMOTE {
        let state = ctx.client.state();
        if state == ClientState::Loading || state == ClientState::Online {
            if ctx.client.rcon_authed() {
                "rcon> ".to_string()
            } else if con.username_req && !con.user_got {
                format!("{}> ", localize("Enter Username"))
            } else {
                format!("{}> ", localize("Enter Password"))
            }
        } else {
            format!("{}> ", localize("NOT CONNECTED"))
        }
    } else {
        "> ".to_string()
    };
    cstr::copy_trunc_str(&p, 32)
}

/// `ConsoleScaleFunc`: only defined for 0<=t<=1.
fn console_scale_func(t: f32) -> f32 {
    (1.0 - t).acos().sin()
}

/// The open/close animation (`m_ConsoleType`, `m_ConsoleState`,
/// `m_StateChangeStart/End`).
struct ToggleState {
    console_type: i32,
    console_state: i32,
    state_change_start: f32,
    state_change_end: f32,
}

impl ToggleState {
    /// `Toggle(Type)` without its side effects on the line input, the mouse
    /// mode and the other components: returns whether the console started
    /// closing.
    fn toggle(&mut self, ty: i32, now: f32, ui: &mut renet_ui::Ui) -> bool {
        let mut closing = false;
        if self.console_type != ty
            && (self.console_state == CONSOLE_OPEN || self.console_state == CONSOLE_OPENING)
        {
            // don't toggle console, just switch what console to use
        } else {
            if self.console_state == CONSOLE_CLOSED || self.console_state == CONSOLE_OPEN {
                self.state_change_start = now;
                self.state_change_end = self.state_change_start + STATE_CHANGE_DURATION;
            } else {
                let progress = (now - self.state_change_start).min(STATE_CHANGE_DURATION);
                let reversed_progress =
                    (STATE_CHANGE_DURATION - progress).max(STATE_CHANGE_DURATION * 0.01);
                self.state_change_start = now;
                self.state_change_end = self.state_change_start + reversed_progress;
            }

            if self.console_state == CONSOLE_CLOSED || self.console_state == CONSOLE_CLOSING {
                ui.set_enabled(false);
                self.console_state = CONSOLE_OPENING;
            } else {
                ui.set_enabled(true);
                closing = true;
                self.console_state = CONSOLE_CLOSING;
            }
        }
        self.console_type = ty;
        closing
    }
}

/// The engine state `OnRender` reads before lending the input to the UI.
struct FrameInput {
    native_mouse_pos: GVec2,
    native_mouse_pressed: bool,
    window_size: GVec2,
}

/// `CGameConsole`.
pub struct GameConsole {
    inst: [Instance; 2],
    st: ToggleState,
    wants_selection_copy: bool,
    touch_state: TouchState,
    button_press_position: GVec2,
    button_pressed: bool,
    /// `CConsoleLogger::m_Filter`.
    log_filter: Arc<AtomicI32>,
    /// `Toggle` closed the console inside the UI pass: the mouse mode and
    /// `GameClient()->OnRelease()` follow once the input is back.
    pending_release: bool,
}

impl Default for GameConsole {
    fn default() -> Self {
        Self::new()
    }
}

impl GameConsole {
    pub fn new() -> Self {
        GameConsole {
            inst: [
                Instance::new(CONSOLETYPE_LOCAL),
                Instance::new(CONSOLETYPE_REMOTE),
            ],
            st: ToggleState {
                console_type: CONSOLETYPE_LOCAL,
                console_state: CONSOLE_CLOSED,
                state_change_start: 0.0,
                state_change_end: 0.0,
            },
            wants_selection_copy: false,
            touch_state: TouchState::default(),
            button_press_position: GVec2::new(0.0, 0.0),
            button_pressed: false,
            log_filter: Arc::new(AtomicI32::new(renet_console::to_log_level_filter(0))),
            pending_release: false,
        }
    }

    fn console_for_type(&mut self, ty: i32) -> &mut Instance {
        &mut self.inst[if ty == CONSOLETYPE_REMOTE { 1 } else { 0 }]
    }

    fn current_console(&mut self) -> &mut Instance {
        let t = self.st.console_type;
        self.console_for_type(t)
    }

    /// Runs `f` with the text measurements (`None` headless).
    fn with_measure<R>(ctx: &Ctx<'_>, f: impl FnOnce(&mut Option<Measure<'_>>) -> R) -> R {
        match ctx.media.text.clone() {
            Some(text_rc) => {
                let mut gfx = ctx.media.graphics.borrow_mut();
                let mut text = text_rc.borrow_mut();
                let mut m = Some(Measure {
                    gfx: &mut gfx,
                    text: &mut text,
                });
                f(&mut m)
            }
            None => f(&mut None),
        }
    }

    /// `Toggle(Type)` from outside the UI pass.
    pub fn toggle(&mut self, ctx: &mut Ctx<'_>, ty: i32) {
        let now = ctx.client.global_time();
        let closing = {
            let mut ui = ctx.media.ui.borrow_mut();
            self.st.toggle(ty, now, &mut ui)
        };
        if closing {
            self.console_for_type(ty)
                .input
                .deactivate(&mut EngineUiInput(&mut *ctx.client.input));
            Self::after_close(ctx);
        }
    }

    /// The part of `Toggle` that closes: `Input()->MouseModeRelative()` and
    /// `GameClient()->OnRelease()`.
    fn after_close(ctx: &mut Ctx<'_>) {
        ctx.client.input.mouse_mode_relative();
        ctx.cmds
            .push_ctx(|ctx| ctx.for_all(|c, ctx| c.on_release(ctx)));
    }

    /// `PrintLine(Type, pLine)`.
    pub fn print_line(&self, ty: i32, line: &str) {
        if ty == CONSOLETYPE_LOCAL {
            self.inst[0].print_line(line, DEFAULT_TEXT_COLOR);
        } else if ty == CONSOLETYPE_REMOTE {
            self.inst[1].print_line(line, DEFAULT_TEXT_COLOR);
        }
    }

    fn with_self(ctx: &mut Ctx<'_>, f: impl FnOnce(&mut GameConsole, &mut Ctx<'_>)) {
        ctx.with_component(ComponentId::GameConsole, |c, ctx| {
            if let Some(gc) = c.as_any_mut().downcast_mut::<GameConsole>() {
                f(gc, ctx);
            }
        });
    }

    /// The `OnRender` part drawn with the UI.
    fn render(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, fi: &FrameInput) {
        let screen = ui.screen();
        let ci = if self.st.console_type == CONSOLETYPE_REMOTE {
            1
        } else {
            0
        };
        let now = ctx.client.global_time();
        let GameConsole {
            inst,
            st,
            wants_selection_copy,
            touch_state,
            button_press_position,
            button_pressed,
            pending_release,
            ..
        } = self;
        let con = &mut inst[ci];

        let max_console_height = screen.h * 3.0 / 5.0;
        let mut progress =
            (now - st.state_change_start) / (st.state_change_end - st.state_change_start);
        if progress >= 1.0 {
            progress = 1.0;
        }

        let console_height_scale = if st.console_state == CONSOLE_OPENING {
            console_scale_func(progress)
        } else if st.console_state == CONSOLE_CLOSING {
            console_scale_func(1.0 - progress)
        } else {
            console_scale_func(1.0)
        };

        let console_height = console_height_scale * max_console_height;

        let shadow_color = ColorRgba::new(0.0, 0.0, 0.0, 0.4);
        let transparent_color = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
        let background_colors = [
            ColorRgba::new(0.2, 0.2, 0.2, 0.9),
            ColorRgba::new(0.4, 0.2, 0.2, 0.9),
        ];
        let border_colors = [
            ColorRgba::new(0.1, 0.1, 0.1, 0.9),
            ColorRgba::new(0.2, 0.1, 0.1, 0.9),
        ];

        ui.map_screen();

        {
            let gfx = &mut *ui.gfx;
            // background
            let noise = ctx
                .gs
                .image_textures
                .get(renet_protocol::data::IMAGE_BACKGROUND_NOISE as usize)
                .copied()
                .unwrap_or_default();
            gfx.texture_set(noise);
            gfx.quads_begin();
            gfx.set_color(background_colors[ci]);
            gfx.quads_set_subset(0.0, 0.0, screen.w / 80.0, console_height / 80.0);
            gfx.quads_draw_tl(&[QuadItem::new(0.0, 0.0, screen.w, console_height)]);
            gfx.quads_end();

            // bottom border
            gfx.texture_clear();
            gfx.quads_begin();
            gfx.set_color(border_colors[ci]);
            gfx.quads_draw_tl(&[QuadItem::new(0.0, console_height, screen.w, 1.0)]);
            gfx.quads_end();

            // bottom shadow
            gfx.texture_clear();
            gfx.quads_begin();
            gfx.set_color4(
                shadow_color,
                shadow_color,
                transparent_color,
                transparent_color,
            );
            gfx.quads_draw_tl(&[QuadItem::new(0.0, console_height + 1.0, screen.w, 10.0)]);
            gfx.quads_end();
        }

        // Get height of 1 line
        let line_height = ui
            .text
            .text_bounding_box(ui.gfx, FONT_SIZE, " ", None, -1.0, LINE_SPACING, 0)
            .h;

        let row_height = FONT_SIZE * 2.0;

        let mut x = 3.0;
        let mut y = console_height - row_height - 18.0;

        let initial_x = x;
        let initial_y = y;

        // render prompt
        let mut prompt_cursor = TextCursor::default();
        prompt_cursor.set_position(GVec2::new(x, y + FONT_SIZE / 2.0));
        prompt_cursor.font_size = FONT_SIZE;

        let prompt = prompt_text(con, st.console_type, ctx);
        ui.text.text_ex(ui.gfx, &mut prompt_cursor, &prompt, None);

        // check if mouse is pressed
        let screen_size = GVec2::new(screen.w, screen.h);
        ui.update_touch_state(touch_state);
        let get_mouse_position = |ts: &TouchState| -> GVec2 {
            if ts.primary_pressed {
                GVec2::new(
                    ts.primary_position.x * screen_size.x,
                    ts.primary_position.y * screen_size.y,
                )
            } else {
                GVec2::new(
                    fi.native_mouse_pos.x / fi.window_size.x * screen_size.x,
                    fi.native_mouse_pos.y / fi.window_size.y * screen_size.y,
                )
            }
        };
        let mut button_released = false;
        if !con.mouse_is_press {
            // Keep the text selection suppressed until the frame after the buttons were released.
            *button_pressed = false;
        }
        if !con.mouse_is_press && (touch_state.primary_pressed || fi.native_mouse_pressed) {
            con.mouse_is_press = true;
            con.mouse_press = get_mouse_position(touch_state);
            *button_press_position = con.mouse_press;
        }
        if con.mouse_is_press && !touch_state.primary_pressed && !fi.native_mouse_pressed {
            con.mouse_is_press = false;
            button_released = *button_pressed;
            if st.console_state == CONSOLE_OPEN
                && con.mouse_press.y > console_height + 1.0
                && con.mouse_release.y > console_height + 1.0
            // for border
                && st.toggle(st.console_type, now, ui.ui)
            {
                con.input.deactivate(ui.input);
                *pending_release = true;
            }
        }
        if con.mouse_is_press {
            con.mouse_release = get_mouse_position(touch_state);
        }
        // The touch fingers are already gone when the buttons are released, so use the last position while pressed.
        let button_mouse_position = if button_released {
            con.mouse_release
        } else {
            get_mouse_position(touch_state)
        };

        // Buttons in the top row of the console, handled before the text selection below.
        // Add another button by splitting one more rect from the button bar.
        let (button_bar, _) = screen.h_split_top(row_height);
        let (button_bar, _) = button_bar.v_split_right(10.0);
        let (button_bar, button) = button_bar.v_split_right(row_height);
        {
            // DoButton
            let pressed_inside = button.inside(*button_press_position);
            let mouse_inside = button.inside(button_mouse_position);
            let active = con.mouse_is_press && pressed_inside;
            if active {
                *button_pressed = true;
            }
            let color_mul = if active {
                ui.ui.button_color_mul_active()
            } else if mouse_inside {
                ui.ui.button_color_mul_hot()
            } else {
                ui.ui.button_color_mul_default()
            };
            ui.draw_button_font_icon(
                renet_ui::font_icon::XMARK,
                &button,
                ColorRgba::new(1.0, 1.0, 1.0, 0.5 * color_mul),
                Corners::B,
                true,
            );
            if st.console_state == CONSOLE_OPEN
                && button_released
                && pressed_inside
                && mouse_inside
                && st.toggle(st.console_type, now, ui.ui)
            {
                con.input.deactivate(ui.input);
                *pending_release = true;
            }
        }

        let mut m = Some(Measure {
            gfx: &mut *ui.gfx,
            text: &mut *ui.text,
        });

        let scaled_line_height = line_height / screen_size.y;
        if touch_state.scroll_amount.y.abs() >= scaled_line_height {
            if touch_state.scroll_amount.y > 0.0 {
                con.backlog_cur_line += con.get_lines_to_scroll(&mut m, -1, 1);
                touch_state.scroll_amount.y -= scaled_line_height;
            } else {
                con.backlog_cur_line -= 1;
                if con.backlog_cur_line < 0 {
                    con.backlog_cur_line = 0;
                }
                touch_state.scroll_amount.y += scaled_line_height;
            }
            con.has_selection = false;
        }
        drop(m);

        x = prompt_cursor.x;

        if st.console_state == CONSOLE_OPEN && !*button_pressed {
            if con.mouse_press.y >= con.bounding_box.y
                && con.mouse_press.y < con.bounding_box.y + con.bounding_box.h
            {
                // Input()->EnsureScreenKeyboardShown() is a no-op on desktop
                let mut sel: MouseSelection = con.input.mouse_selection();
                sel.selecting = con.mouse_is_press;
                sel.press_mouse = con.mouse_press;
                sel.release_mouse = con.mouse_release;
                con.input.set_mouse_selection(sel);
            } else if con.mouse_is_press {
                con.input.select_nothing();
            }
        }

        // render console input (wrap line)
        con.input.set_hidden(con.is_input_hidden(ctx));
        if st.console_state == CONSOLE_OPEN {
            con.input.activate(ui.input, InputPriority::Console); // Ensure that the input is active
        }
        let input_cursor_rect = UiRect::new(x, y + FONT_SIZE * 1.5, 0.0, 0.0);
        let was_changed = con.input.was_changed();
        let was_cursor_changed = con.input.was_cursor_changed();
        let changed = was_changed || was_cursor_changed;
        con.bounding_box = con.input.render(
            ui.gfx,
            ui.text,
            ui.input,
            &input_cursor_rect,
            FONT_SIZE,
            TEXTALIGN_BL,
            changed,
            screen.w - 10.0 - x,
            LINE_SPACING,
            &[],
        );
        if con.last_input_height == 0.0 && con.bounding_box.h != 0.0 {
            con.last_input_height = con.bounding_box.h;
        }
        if con.input.has_selection() {
            con.has_selection = false; // Clear console selection if we have a line input selection
        }

        y -= con.bounding_box.h - FONT_SIZE;

        if con.last_input_height != con.bounding_box.h {
            con.has_selection = false;
            con.mouse_is_press = false;
            con.last_input_height = con.bounding_box.h;
        }

        // render possible commands
        if !con.searching
            && (st.console_type == CONSOLETYPE_LOCAL || ctx.client.rcon_authed())
            && !con.input.is_empty()
        {
            con.update_completion_suggestions(ctx);

            let width = screen.w;
            let mut info = CompletionRenderInfo {
                cursor: TextCursor::default(),
                current_cmd: String::new(),
                wanted_completion: con.completion.completion_chosen,
                offset: con.completion_render_offset,
                width,
                total_width: 0.0,
            };
            let buffer = con.completion.completion_buffer.clone();
            let cursor = con.input.cursor_offset() as i32;
            info.current_cmd = con.completion.get_command(&buffer, cursor);

            info.cursor.set_position(GVec2::new(
                initial_x - info.offset,
                initial_y + row_height + 2.0,
            ));
            info.cursor.font_size = FONT_SIZE;

            let mut offset_change = con.completion_render_offset_change;
            for (i, s) in con.completion.command_suggestions.iter().enumerate() {
                info.render(ui.gfx, ui.text, i as i32, s, &mut offset_change);
            }
            let num_commands = con.completion.command_suggestions.len();
            info.total_width = info.cursor.x + info.offset;
            con.completion_render_offset = info.offset;

            if num_commands == 0 && con.completion.is_command {
                let mut num_arguments = 0;
                if !con.completion.argument_suggestions.is_empty() {
                    info.wanted_completion = con.completion.completion_chosen_argument;
                    info.total_width = 0.0;
                    info.current_cmd = con.completion.completion_buffer_argument.clone();

                    for (i, s) in con.completion.argument_suggestions.iter().enumerate() {
                        info.render(ui.gfx, ui.text, i as i32, s, &mut offset_change);
                    }
                    num_arguments = con.completion.argument_suggestions.len();
                    info.total_width = info.cursor.x + info.offset;
                    con.completion_render_offset = info.offset;
                }

                if num_arguments == 0 && con.completion.is_command {
                    let buf = cstr::copy_trunc_str(
                        &format!("Help: {} ", con.completion.command_help),
                        1024,
                    );
                    ui.text.text_ex(ui.gfx, &mut info.cursor, &buf, None);
                    ui.text
                        .set_text_color(ColorRgba::new(0.75, 0.75, 0.75, 1.0));
                    let buf = cstr::copy_trunc_str(
                        &format!(
                            "Usage: {} {}",
                            con.completion.command_name, con.completion.command_params
                        ),
                        1024,
                    );
                    ui.text.text_ex(ui.gfx, &mut info.cursor, &buf, None);
                }
            }
            con.completion_render_offset_change = offset_change;

            // Reset animation offset in case our chosen completion index changed due to new commands being added/removed
            if con.completion.queue_reset_animation {
                con.completion_render_offset += con.completion_render_offset_change;
                con.completion_render_offset_change = 0.0;
                con.completion.queue_reset_animation = false;
            }
            ui.do_smooth_scroll_logic(
                &mut con.completion_render_offset,
                &mut con.completion_render_offset_change,
                info.width,
                info.total_width,
                false,
                10.0,
            );
        } else if con.searching && !con.input.is_empty() {
            // Render current match and match count
            let mut match_info_cursor = TextCursor::default();
            match_info_cursor.set_position(GVec2::new(initial_x, initial_y + row_height + 2.0));
            match_info_cursor.font_size = FONT_SIZE;
            ui.text.set_text_color(ColorRgba::new(0.8, 0.8, 0.8, 1.0));
            if !con.search_matches.is_empty() {
                let buf = localize("Match %d of %d")
                    .replacen("%d", &(con.current_match_index + 1).to_string(), 1)
                    .replacen("%d", &con.search_matches.len().to_string(), 1);
                let buf = cstr::copy_trunc_str(&buf, 64);
                ui.text.text_ex(ui.gfx, &mut match_info_cursor, &buf, None);
            } else {
                ui.text.text_ex(
                    ui.gfx,
                    &mut match_info_cursor,
                    &localize("No results"),
                    None,
                );
            }
        }

        {
            let mut m = Some(Measure {
                gfx: &mut *ui.gfx,
                text: &mut *ui.text,
            });
            // PumpBacklogPending maps the UI screen first
            let w = screen.w;
            if let Some(mm) = m.as_mut() {
                mm.gfx.map_screen_to_size(w, screen.h);
            }
            con.pump_backlog_pending(m.as_mut());
            if con.new_line_counter != 0 {
                con.update_search(&mut m);

                // keep scroll position when new entries are printed.
                if con.backlog_cur_line != 0 || con.has_selection {
                    con.backlog_cur_line += con.new_line_counter;
                    con.backlog_last_active_line += con.new_line_counter;
                }
                if con.new_line_counter < 0 {
                    con.new_line_counter = 0;
                }
            }
        }

        // render console log (current entry, status, wrap lines)
        let mut entry = con.backlog.last();
        let mut offset_y = 0.0f32;

        let mut selection_string = String::new();

        if con.backlog_last_active_line < 0 {
            con.backlog_last_active_line = con.backlog_cur_line;
        }

        let mut line_num = -1;
        con.lines_rendered = 0;

        let mut skipped_lines = 0;
        let mut first = true;

        let x_scale = ui.gfx.screen_width() as f32 / screen.w;
        let y_scale = ui.gfx.screen_height() as f32 / screen.h;
        let calc_offset_y = line_height * ((y - row_height) / line_height).floor();
        let clip_start_y = (y - calc_offset_y) * y_scale;
        ui.gfx.clip_enable(
            0,
            clip_start_y as i32,
            (screen.w * x_scale) as i32,
            ((y + 2.0) * y_scale - clip_start_y) as i32,
        );

        while let Some(id) = entry {
            {
                let mut m = Some(Measure {
                    gfx: &mut *ui.gfx,
                    text: &mut *ui.text,
                });
                con.entry_line_count(&mut m, id);
            }
            let Some(e) = con.backlog.get(id).cloned() else {
                break;
            };

            line_num += e.line_count;
            if line_num < con.backlog_last_active_line {
                skipped_lines += e.line_count;
                entry = con.backlog.prev(id);
                continue;
            }
            ui.text.set_text_color(e.print_color);

            if first {
                offset_y -= (con.backlog_last_active_line - skipped_lines) as f32 * line_height;
            }

            let local_offset_y = offset_y + e.y_offset / e.line_count as f32;
            offset_y += e.y_offset;

            // Only apply offset if we do not keep scroll position (m_BacklogCurLine == 0)
            if (con.has_selection || con.mouse_is_press)
                && con.new_line_counter > 0
                && con.backlog_cur_line == 0
            {
                con.mouse_press.y -= e.y_offset;
                if !con.mouse_is_press {
                    con.mouse_release.y -= e.y_offset;
                }
            }

            // stop rendering when lines reach the top
            let outside = y - offset_y <= row_height;
            let can_render_one_line = y - local_offset_y > row_height;
            if outside && !can_render_one_line {
                break;
            }

            let lines_not_rendered = e.line_count
                - (((y - local_offset_y) / row_height).floor() as i32).min(e.line_count);
            con.lines_rendered -= lines_not_rendered;

            let mut entry_cursor = TextCursor::default();
            entry_cursor.set_position(GVec2::new(0.0, y - offset_y));
            entry_cursor.font_size = FONT_SIZE;
            entry_cursor.line_width = screen.w - 10.0;
            entry_cursor.max_lines = e.line_count;
            entry_cursor.line_spacing = LINE_SPACING;
            entry_cursor.calculate_selection_mode = if st.console_state == CONSOLE_OPEN
                && !*button_pressed
                && con.mouse_press.y < con.bounding_box.y
                && (con.mouse_is_press
                    || (con.cur_sel_start != con.cur_sel_end)
                    || con.has_selection)
            {
                SelectionMode::Calculate
            } else {
                SelectionMode::None
            };
            entry_cursor.press_mouse = con.mouse_press;
            entry_cursor.release_mouse = con.mouse_release;

            if con.searching && con.current_match_index != -1 {
                let entry_line = line_num + 1 - e.line_count;
                let current = con.search_matches[con.current_match_index as usize];
                let input_len = con.input.len() as i32;
                entry_cursor.color_splits = con
                    .search_matches
                    .iter()
                    .filter(|m| m.entry_line == entry_line)
                    .map(|m| {
                        let is_selected =
                            current.entry_line == m.entry_line && current.pos == m.pos;
                        TextColorSplit {
                            char_index: m.pos,
                            length: input_len,
                            color: if is_selected {
                                SEARCH_SELECTED_COLOR
                            } else {
                                SEARCH_HIGHLIGHT_COLOR
                            },
                        }
                    })
                    .collect();
            }

            ui.text.text_ex(ui.gfx, &mut entry_cursor, &e.text, None);
            entry_cursor.color_splits = Vec::new();

            if entry_cursor.calculate_selection_mode == SelectionMode::Calculate {
                con.cur_sel_start = entry_cursor.selection_start.min(entry_cursor.selection_end);
                con.cur_sel_end = entry_cursor.selection_start.max(entry_cursor.selection_end);
            }
            con.lines_rendered += if first {
                e.line_count - (con.backlog_last_active_line - skipped_lines)
            } else {
                e.line_count
            };

            if con.cur_sel_start != con.cur_sel_end {
                if *wants_selection_copy {
                    let has_new_line = !selection_string.is_empty();
                    let b = e.text.as_bytes();
                    let off_start = renet_ui::util::utf8_offset_chars_to_bytes(
                        b,
                        con.cur_sel_start.max(0) as usize,
                    );
                    let off_end = renet_ui::util::utf8_offset_chars_to_bytes(
                        b,
                        con.cur_sel_end.max(0) as usize,
                    );
                    let mut part =
                        String::from_utf8_lossy(&b[off_start.min(b.len())..off_end.min(b.len())])
                            .into_owned();
                    if has_new_line {
                        part.push('\n');
                    }
                    selection_string.insert_str(0, &part);
                }
                con.has_selection = true;
            }

            if con.new_line_counter > 0 {
                // Decrease by the entry line count since we can have multiline entries
                con.new_line_counter -= e.line_count;
            }

            entry = con.backlog.prev(id);

            // reset color
            ui.text.set_text_color(DEFAULT_TEXT_COLOR);
            first = false;

            if entry.is_none() {
                break;
            }
        }

        // Make sure to reset m_NewLineCounter when we are done drawing
        // This is because otherwise, if many entries are printed at once while console is
        // hidden, m_NewLineCounter will always be > 0 since the console won't be able to render
        // them all, thus wont be able to decrease m_NewLineCounter to 0.
        // This leads to an infinite increase of m_BacklogCurLine and m_BacklogLastActiveLine
        // when we want to keep scroll position.
        con.new_line_counter = 0;

        ui.gfx.clip_disable();

        con.backlog_last_active_line = con.backlog_cur_line;

        if *wants_selection_copy && !selection_string.is_empty() {
            con.has_selection = false;
            con.cur_sel_start = -1;
            con.cur_sel_end = -1;
            ui.input.set_clipboard_text(&selection_string);
            *wants_selection_copy = false;
        }

        ui.text.set_text_color(DEFAULT_TEXT_COLOR);

        // render current lines and status (locked, following)
        let status = if con.backlog_cur_line != 0 {
            localize("Locked")
        } else {
            localize("Following")
        };
        let buf = localize("Lines %d - %d (%s)")
            .replacen("%d", &(con.backlog_cur_line + 1).to_string(), 1)
            .replacen(
                "%d",
                &(con.backlog_cur_line + con.lines_rendered).to_string(),
                1,
            )
            .replacen("%s", &status, 1);
        let buf = cstr::copy_trunc_str(&buf, 128);
        ui.text
            .text(ui.gfx, 10.0, FONT_SIZE / 2.0, FONT_SIZE, &buf, -1.0);

        if st.console_type == CONSOLETYPE_REMOTE
            && (ctx.client.receiving_rcon_commands() || ctx.client.receiving_maplist())
        {
            let percentage = if ctx.client.receiving_rcon_commands() {
                ctx.client.got_rcon_commands_percentage()
            } else {
                ctx.client.got_maplist_percentage()
            };
            let props = renet_ui::ProgressSpinnerProperties {
                progress: percentage,
                ..Default::default()
            };
            ui.render_progress_spinner(
                GVec2::new(screen.w / 4.0 + FONT_SIZE / 2.0, FONT_SIZE),
                FONT_SIZE / 2.0,
                &props,
            );

            let mut loading = if ctx.client.receiving_rcon_commands() {
                localize("Loading commands…")
            } else {
                localize("Loading maps…")
            };
            loading = cstr::copy_trunc_str(&loading, 128);
            if percentage > 0.0 {
                let pct = cstr::copy_trunc_str(&format!(" {}%", (percentage * 100.0) as i32), 8);
                loading = cstr::copy_trunc_str(&format!("{loading}{pct}"), 128);
            }
            ui.text.text(
                ui.gfx,
                screen.w / 4.0 + FONT_SIZE + 2.0,
                FONT_SIZE / 2.0,
                FONT_SIZE,
                &loading,
                -1.0,
            );
        }

        // render version
        let buf = format!(
            "v{} on {} {}",
            renet_protocol::version::GAME_VERSION,
            renet_engine::http::CONF_PLATFORM_STRING,
            renet_engine::http::CONF_ARCH_STRING
        );
        let w = ui.text.text_width(ui.gfx, FONT_SIZE, &buf, None, -1.0, 0);
        ui.text.text(
            ui.gfx,
            button_bar.x + button_bar.w - w - 10.0,
            FONT_SIZE / 2.0,
            FONT_SIZE,
            &buf,
            -1.0,
        );
    }
}

/// `CCompletionOptionRenderInfo` with `PossibleCommandsRenderCallback`.
struct CompletionRenderInfo {
    cursor: TextCursor,
    current_cmd: String,
    wanted_completion: i32,
    offset: f32,
    width: f32,
    total_width: f32,
}

impl CompletionRenderInfo {
    fn render(
        &mut self,
        gfx: &mut Graphics,
        text: &mut TextRender,
        index: i32,
        s: &str,
        offset_change: &mut f32,
    ) {
        let text_color = if index == self.wanted_completion {
            let text_width = text.text_width(gfx, self.cursor.font_size, s, None, -1.0, 0);
            let rect = UiRect::new(
                self.cursor.x - 2.0,
                self.cursor.y - 2.0,
                text_width + 4.0,
                self.cursor.font_size + 4.0,
            );
            rect.draw(gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.85), Corners::ALL, 2.0);

            // scroll when out of sight
            let move_left = rect.x - *offset_change < 0.0;
            let move_right = rect.x + rect.w - *offset_change > self.width;
            if move_left && !move_right {
                *offset_change -= -rect.x + self.width / 4.0;
            } else if !move_left && move_right {
                *offset_change += rect.x + rect.w - self.width + self.width / 4.0;
            }
            ColorRgba::new(1.0, 1.0, 1.0, 1.0)
        } else {
            ColorRgba::new(0.75, 0.75, 0.75, 1.0)
        };

        match cstr::find_nocase(s.as_bytes(), self.current_cmd.as_bytes()) {
            Some(match_start) => {
                let cmd_len = self.current_cmd.len();
                text.set_text_color(text_color);
                text.text_ex(gfx, &mut self.cursor, s, Some(match_start));
                text.set_text_color(ColorRgba::new(1.0, 0.75, 0.0, 1.0));
                text.text_ex(gfx, &mut self.cursor, &s[match_start..], Some(cmd_len));
                text.set_text_color(text_color);
                let rest = (match_start + cmd_len).min(s.len());
                text.text_ex(gfx, &mut self.cursor, &s[rest..], None);
            }
            None => {
                text.set_text_color(text_color);
                text.text_ex(gfx, &mut self.cursor, s, None);
            }
        }

        self.cursor.x += 7.0;
        self.total_width = self.cursor.x + self.offset;
    }
}

impl Component for GameConsole {
    crate::component_any!();

    fn on_state_change(&mut self, _ctx: &mut Ctx<'_>, new: ClientState, old: ClientState) {
        if old as i32 <= ClientState::Online as i32 && new == ClientState::Offline {
            let r = &mut self.inst[1];
            r.user_got = false;
            r.user.clear();
            r.input.clear();
            r.username_req = false;
        }
    }

    fn on_console_init(&mut self, ctx: &mut Ctx<'_>) {
        fn reg(ctx: &mut Ctx<'_>, name: &str, help: &str, f: fn(&mut GameConsole, &mut Ctx<'_>)) {
            ctx.register(name, "", CFGFLAG_CLIENT, help, move |_c, _r| {
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    GameConsole::with_self(ctx, f)
                }))
            });
        }
        reg(
            ctx,
            "toggle_local_console",
            "Toggle local console",
            |gc, ctx| gc.toggle(ctx, CONSOLETYPE_LOCAL),
        );
        reg(
            ctx,
            "toggle_remote_console",
            "Toggle remote console",
            |gc, ctx| gc.toggle(ctx, CONSOLETYPE_REMOTE),
        );
        reg(
            ctx,
            "clear_local_console",
            "Clear local console",
            |gc, _| gc.inst[0].clear_backlog(),
        );
        reg(
            ctx,
            "clear_remote_console",
            "Clear remote console",
            |gc, _| gc.inst[1].clear_backlog(),
        );
        reg(
            ctx,
            "dump_local_console",
            "Write local console contents to a text file",
            |gc, ctx| gc.inst[0].dump(ctx),
        );
        reg(
            ctx,
            "dump_remote_console",
            "Write remote console contents to a text file",
            |gc, ctx| gc.inst[1].dump(ctx),
        );

        reg(
            ctx,
            "console_page_up",
            "Previous page in console",
            |gc, ctx| {
                let con = gc.current_console();
                Self::with_measure(ctx, |m| {
                    con.backlog_cur_line += con.get_lines_to_scroll(m, -1, con.lines_rendered);
                });
                con.has_selection = false;
            },
        );
        reg(
            ctx,
            "console_page_down",
            "Next page in console",
            |gc, ctx| {
                let con = gc.current_console();
                Self::with_measure(ctx, |m| {
                    con.backlog_cur_line -= con.get_lines_to_scroll(m, 1, con.lines_rendered);
                });
                con.has_selection = false;
                if con.backlog_cur_line < 0 {
                    con.backlog_cur_line = 0;
                }
            },
        );
        reg(
            ctx,
            "console_page_top",
            "Last page in console",
            |gc, ctx| {
                let con = gc.current_console();
                Self::with_measure(ctx, |m| {
                    con.backlog_cur_line += con.get_lines_to_scroll(m, -1, -1);
                });
                con.has_selection = false;
            },
        );
        reg(
            ctx,
            "console_page_bottom",
            "First page in console",
            |gc, _| {
                let con = gc.current_console();
                con.backlog_cur_line = 0;
                con.has_selection = false;
            },
        );

        let filter = self.log_filter.clone();
        ctx.chain("console_output_level", move |_c, r| {
            if r.num_arguments() == 0 {
                return None;
            }
            let filter = filter.clone();
            Some(Box::new(move |ctx: &mut Ctx<'_>| {
                filter.store(
                    renet_console::to_log_level_filter(ctx.config().console_output_level),
                    Ordering::Relaxed,
                );
            }))
        });
    }

    fn on_init(&mut self, _ctx: &mut Ctx<'_>) {
        // Engine()->SetAdditionalLogger(m_pConsoleLogger)
        let pending = self.inst[0].pending.clone();
        let filter = self.log_filter.clone();
        logger::set_hook(Some(Box::new(move |msg: &logger::HookMessage<'_>| {
            if msg.level as i32 > filter.load(Ordering::Relaxed) {
                return;
            }
            let color = match msg.color {
                Some([r, g, b]) => {
                    ColorRgba::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
                }
                None => ColorRgba::new(1.0, 1.0, 1.0, 1.0), // CONSOLE_DEFAULT_COLOR
            };
            push_pending(&pending, msg.line, color);
        })));
    }

    fn on_shutdown(&mut self, _ctx: &mut Ctx<'_>) {
        // CConsoleLogger::OnConsoleDeletion
        logger::set_hook(None);
    }

    fn on_window_resize(&mut self, ctx: &mut Ctx<'_>) {
        Self::with_measure(ctx, |m| {
            if let Some(m) = m.as_mut() {
                for i in 0..2 {
                    self.inst[i].update_backlog_text_attributes(m);
                    self.inst[i].has_selection = false;
                }
            }
        });
    }

    fn on_reset(&mut self, _ctx: &mut Ctx<'_>) {
        self.inst[1].reset();
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let now = ctx.client.global_time();
        let progress = (now - self.st.state_change_start)
            / (self.st.state_change_end - self.st.state_change_start);
        // dbg_assert(Progress >= 0.0f): 0/0 on the very first frames (the
        // clock still at 0) is NaN, which upstream never sees
        debug_assert!(
            progress.is_nan() || progress >= 0.0,
            "Invalid Progress: {progress}"
        );
        if progress >= 1.0 {
            if self.st.console_state == CONSOLE_CLOSING {
                self.st.console_state = CONSOLE_CLOSED;
                self.current_console().backlog_last_active_line = -1;
            } else if self.st.console_state == CONSOLE_OPENING {
                self.st.console_state = CONSOLE_OPEN;
                let mut ui_input = EngineUiInput(&mut *ctx.client.input);
                let t = self.st.console_type;
                self.console_for_type(t)
                    .input
                    .activate(&mut ui_input, InputPriority::Console);
            }
        }

        if self.st.console_state == CONSOLE_OPEN && ctx.config().cl_editor != 0 {
            self.toggle(ctx, CONSOLETYPE_LOCAL);
        }

        if self.st.console_state == CONSOLE_CLOSED {
            return;
        }

        if self.st.console_state == CONSOLE_OPEN {
            ctx.client.input.mouse_mode_absolute();
        }

        let (mx, my) = ctx.client.input.native_mouse_pos();
        let fi = {
            let gfx = ctx.media.graphics.borrow();
            FrameInput {
                native_mouse_pos: GVec2::new(mx, my),
                native_mouse_pressed: ctx.client.input.native_mouse_pressed(1),
                window_size: GVec2::new(gfx.window_width() as f32, gfx.window_height() as f32),
            }
        };
        crate::ui_glue::with_ui(ctx, |ui, ctx| self.render(ui, ctx, &fi));
        if std::mem::take(&mut self.pending_release) {
            Self::after_close(ctx);
        }
    }

    fn on_input(&mut self, ctx: &mut Ctx<'_>, event: &InputEvent) -> bool {
        // accept input when opening, but not at first frame to discard the input that caused the console to open
        if self.st.console_state != CONSOLE_OPEN
            && (self.st.console_state != CONSOLE_OPENING
                || self.st.state_change_start == ctx.client.global_time())
        {
            return false;
        }
        if (KEY_F1..=KEY_F12).contains(&event.key) || (KEY_F13..=KEY_F24).contains(&event.key) {
            return false;
        }

        if event.key == KEY_ESCAPE
            && event.flags & FLAG_PRESS != 0
            && !self.current_console().searching
        {
            let t = self.st.console_type;
            self.toggle(ctx, t);
        } else {
            let state = self.st.console_state;
            let ci = if self.st.console_type == CONSOLETYPE_REMOTE {
                1
            } else {
                0
            };
            let handled = {
                let con = &mut self.inst[ci];
                // the line input reads the engine input, so the measurements
                // borrow only the graphics and the text renderer
                match ctx.media.text.clone() {
                    Some(text_rc) => {
                        let gfx_rc = ctx.media.graphics.clone();
                        let mut gfx = gfx_rc.borrow_mut();
                        let mut text = text_rc.borrow_mut();
                        let mut m = Some(Measure {
                            gfx: &mut gfx,
                            text: &mut text,
                        });
                        con.on_input(ctx, &mut m, event, state)
                    }
                    None => con.on_input(ctx, &mut None, event, state),
                }
            };
            if !handled
                && ctx.client.input.modifier_is_pressed()
                && event.flags & FLAG_PRESS != 0
                && event.key == KEY_C
            {
                self.wants_selection_copy = true;
            }
        }

        true
    }
}

impl GameConsoleApi for GameConsole {
    fn toggle_console(&mut self, ctx: &mut Ctx<'_>, ty: i32) {
        self.toggle(ctx, ty);
    }

    fn force_update_remote_completion_suggestions(&mut self, ctx: &mut Ctx<'_>) {
        self.inst[1].completion.completion_dirty = true;
        self.inst[1].update_completion_suggestions(ctx);
    }

    fn require_username(&mut self, _ctx: &mut Ctx<'_>, username_req: bool) {
        let r = &mut self.inst[1];
        r.username_req = username_req;
        if username_req {
            r.user.clear();
            r.user_got = false;
        }
    }

    fn print_remote_line(&mut self, _ctx: &mut Ctx<'_>, line: &str) {
        self.print_line(CONSOLETYPE_REMOTE, line);
    }

    fn is_active(&self) -> bool {
        self.st.console_state != CONSOLE_CLOSED
    }
}
