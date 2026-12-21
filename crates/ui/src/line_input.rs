//! `CLineInput` (`game/client/lineinput.{h,cpp}`): a single-line text
//! input with a byte buffer, UTF-8 aware cursor and selection, clipboard,
//! IME composition and hidden (password) text.
//!
//! The original keeps the active input in a static pointer that the UI,
//! chat and console reach into (event processing, deactivation, candidate
//! rendering). Here a [`LineInput`] is a shared handle
//! (`Rc<RefCell<..>>`), and the active input is a thread-local weak handle;
//! a dropped input is simply no longer active.

use std::cell::{Ref, RefCell};
use std::rc::{Rc, Weak};

use renet_shared::str::{sanitize_cc, utf8_decode, utf8_isspace};
use renet_graphics::{Graphics, QuadItem, Vec2};
use renet_text::{
    CursorMode, DEFAULT_TEXT_COLOR, DEFAULT_TEXT_SELECTION_COLOR, SelectionMode, TextBoundingBox,
    TextColorSplit, TextCursor, TextRender,
};

use crate::id::UiId;
use crate::input::{FLAG_PRESS, FLAG_TEXT, InputEvent, UiInput, keys};
use crate::rect::UiRect;
use crate::ui::calc_aligned_cursor_pos;
use crate::util::{
    c_len, c_str, maxf, strtod, strtoll, utf8_forward, utf8_offset_bytes_to_chars,
    utf8_offset_chars_to_bytes, utf8_rewind, utf8_stats, vmul,
};
use renet_graphics::ColorRgba;

/// `EInputPriority`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum InputPriority {
    #[default]
    None = 0,
    Ui,
    Chat,
    Console,
}

/// `CLineInput::SMouseSelection`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MouseSelection {
    pub selecting: bool,
    pub press_mouse: Vec2,
    pub release_mouse: Vec2,
    pub offset: Vec2,
}

/// `FClipboardLineCallback`.
pub type ClipboardLineCallback = Box<dyn FnMut(&str)>;
/// `FDisplayTextCallback`: `(current text, number of characters)` → the text
/// to display.
pub type DisplayTextCallback = Box<dyn Fn(&str, usize) -> String>;
/// `FCalculateOffsetCallback`.
pub type CalculateOffsetCallback = Box<dyn Fn() -> bool>;

struct ActiveInput {
    input: Option<Weak<RefCell<Data>>>,
    priority: InputPriority,
    composition_window_position: Vec2,
    composition_line_height: f32,
}

thread_local! {
    static ACTIVE: RefCell<ActiveInput> = const {
        RefCell::new(ActiveInput {
            input: None,
            priority: InputPriority::None,
            composition_window_position: Vec2::new(0.0, 0.0),
            composition_line_height: 0.0,
        })
    };
}

pub(crate) struct Data {
    id: UiId,
    clear_button_id: UiId,
    /// `m_pStr` with `m_MaxSize` bytes.
    buf: Vec<u8>,
    max_size: usize,
    max_chars: usize,
    len: usize,
    num_chars: usize,

    cursor_pos: usize,
    selection_start: usize,
    selection_end: usize,

    scroll_offset: f32,
    scroll_offset_change: f32,
    caret_position: Vec2,
    mouse_selection: MouseSelection,
    last_composition_cursor_pos: usize,

    hidden: bool,
    stars_buffer: String,
    empty_text: Option<String>,
    clipboard_line_callback: Option<ClipboardLineCallback>,
    display_text_callback: Option<DisplayTextCallback>,
    calculate_offset_callback: Option<CalculateOffsetCallback>,
    was_changed: bool,
    was_cursor_changed: bool,
    was_rendered: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Forward,
    Rewind,
}

/// `str_copy(Dst, Src, DstSize)` into `dst` (`dst.len()` is the size).
fn str_copy(dst: &mut [u8], src: &[u8]) {
    let src = &src[..c_len(src)];
    let n = src.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&src[..n]);
    if n < dst.len() {
        dst[n] = 0;
    }
    // str_utf8_fix_truncation
    if n > 0 {
        let last = utf8_rewind(dst, n);
        let mut p = last;
        if utf8_decode(dst, &mut p) == -1 {
            dst[last] = 0;
        }
    }
}

impl Data {
    fn new(max_size: usize, max_chars: usize) -> Self {
        Data {
            id: UiId::new_unique(),
            clear_button_id: UiId::new_unique(),
            buf: vec![0; max_size.max(1)],
            max_size,
            max_chars,
            len: 0,
            num_chars: 0,
            cursor_pos: 0,
            selection_start: 0,
            selection_end: 0,
            scroll_offset: 0.0,
            scroll_offset_change: 0.0,
            caret_position: Vec2::new(0.0, 0.0),
            mouse_selection: MouseSelection::default(),
            last_composition_cursor_pos: 0,
            hidden: false,
            stars_buffer: String::new(),
            empty_text: None,
            clipboard_line_callback: None,
            display_text_callback: None,
            calculate_offset_callback: None,
            was_changed: false,
            was_cursor_changed: false,
            was_rendered: false,
        }
    }

    fn clear(&mut self) {
        self.buf.fill(0);
        self.update_str_data();
    }

    fn set(&mut self, s: &[u8]) {
        let size = self.max_size;
        str_copy(&mut self.buf[..size], s);
        self.update_str_data();
        self.set_cursor_offset(self.len);
    }

    fn set_range(&mut self, s: &[u8], mut begin: usize, mut end: usize) {
        if begin > end {
            std::mem::swap(&mut begin, &mut end);
        }
        begin = begin.min(self.len);
        end = end.min(self.len);

        let (removed_size, removed_count) =
            utf8_stats(&self.buf[begin..], end - begin + 1, self.max_chars);
        let (added_size, added_count) = utf8_stats(
            s,
            (self.max_size - self.len).wrapping_add(removed_size),
            (self.max_chars.wrapping_sub(self.num_chars)).wrapping_add(removed_count),
        );

        if removed_size != 0 || added_size != 0 {
            let len = self.len;
            if added_size < removed_size {
                if added_size != 0 {
                    self.buf[begin..begin + added_size].copy_from_slice(&s[..added_size]);
                }
                self.buf
                    .copy_within(begin + removed_size..len, begin + added_size);
            } else if added_size > removed_size {
                self.buf
                    .copy_within(end..len, end + added_size - removed_size);
            }
            if added_size >= removed_size {
                self.buf[begin..begin + added_size].copy_from_slice(&s[..added_size]);
            }
            self.cursor_pos = end - removed_size + added_size;
            self.len = self.len + added_size - removed_size;
            self.num_chars = self.num_chars + added_count - removed_count;
            self.was_changed = true;
            self.was_cursor_changed = true;
            self.buf[self.len] = 0;
            self.selection_start = self.cursor_pos;
            self.selection_end = self.cursor_pos;
        }
    }

    fn update_str_data(&mut self) {
        let (len, num_chars) = utf8_stats(&self.buf, self.max_size, self.max_chars);
        self.len = len;
        self.num_chars = num_chars;
        if self.cursor_pos > self.len {
            self.set_cursor_offset(self.cursor_pos);
        }
        if self.selection_start > self.len || self.selection_end > self.len {
            self.set_selection(self.selection_start, self.selection_end);
        }
    }

    fn displayed_string(&mut self) -> String {
        if let Some(cb) = &self.display_text_callback {
            return cb(c_str(&self.buf), self.num_chars);
        }
        if !self.hidden {
            return c_str(&self.buf).to_owned();
        }
        // std::string::resize keeps the existing characters
        let n = self.num_chars;
        if self.stars_buffer.len() > n {
            self.stars_buffer.truncate(n);
        } else {
            while self.stars_buffer.len() < n {
                self.stars_buffer.push('*');
            }
        }
        self.stars_buffer.clone()
    }

    fn move_cursor(
        direction: Direction,
        move_word: bool,
        s: &[u8],
        max_size: usize,
        cursor: &mut usize,
    ) {
        let peek = |c: usize| {
            if direction == Direction::Forward {
                c
            } else {
                utf8_rewind(s, c)
            }
        };
        let is_space = |pos: usize| {
            let mut p = pos;
            utf8_isspace(utf8_decode(s, &mut p))
        };
        let mut any_space = is_space(peek(*cursor));
        let mut any_word = !any_space;
        loop {
            *cursor = if direction == Direction::Forward {
                utf8_forward(s, *cursor)
            } else {
                utf8_rewind(s, *cursor)
            };
            if !move_word || *cursor == 0 || *cursor >= max_size {
                break;
            }
            let current_space = is_space(peek(*cursor));
            let current_word = !current_space;
            // Forward: stop at a non-space after at least one space; rewind:
            // stop at a space after at least one non-space.
            if (direction == Direction::Forward && any_space && !current_space)
                || (direction == Direction::Rewind && any_word && !current_word)
            {
                break;
            }
            any_space |= current_space;
            any_word |= current_word;
        }
    }

    fn set_cursor_offset(&mut self, offset: usize) {
        let o = offset.min(self.len);
        self.selection_start = o;
        self.selection_end = o;
        self.last_composition_cursor_pos = o;
        self.cursor_pos = o;
        self.was_cursor_changed = true;
    }

    fn set_selection(&mut self, mut start: usize, mut end: usize) {
        assert!(
            self.cursor_pos == start || self.cursor_pos == end,
            "Selection and cursor offset got desynchronized"
        );
        if start > end {
            std::mem::swap(&mut start, &mut end);
        }
        self.selection_start = start.min(self.len);
        self.selection_end = end.min(self.len);
        self.was_cursor_changed = true;
    }

    fn offset_mode(&self) -> bool {
        self.hidden
            || self
                .calculate_offset_callback
                .as_ref()
                .is_some_and(|cb| cb())
    }

    fn offset_from_actual_to_display(&self, actual: usize) -> usize {
        if self.offset_mode() {
            utf8_offset_bytes_to_chars(&self.buf, actual)
        } else {
            actual
        }
    }

    fn offset_from_display_to_actual(&self, display: usize) -> usize {
        if self.offset_mode() {
            utf8_offset_chars_to_bytes(&self.buf, display)
        } else {
            display
        }
    }

    fn selection_length(&self) -> usize {
        self.selection_end - self.selection_start
    }

    fn on_deactivate(&mut self, input: &mut dyn UiInput) {
        input.stop_text_input();
        self.mouse_selection.selecting = false;
    }
}

/// `CLineInput` (with its own buffer, like `CLineInputBuffered`). Cloning
/// the handle shares the input.
#[derive(Clone)]
pub struct LineInput(Rc<RefCell<Data>>);

impl std::fmt::Debug for LineInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let d = self.0.borrow();
        f.debug_struct("LineInput")
            .field("text", &c_str(&d.buf))
            .field("cursor", &d.cursor_pos)
            .field("selection", &(d.selection_start, d.selection_end))
            .finish()
    }
}

impl PartialEq for LineInput {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl LineInput {
    /// `CLineInputBuffered<MaxSize, MaxChars>`: a buffer of `max_size` bytes
    /// (including the NUL) holding at most `max_chars` code points.
    pub fn new(max_size: usize, max_chars: usize) -> Self {
        LineInput(Rc::new(RefCell::new(Data::new(max_size, max_chars))))
    }

    /// `CLineInputBuffered<MaxSize>`.
    pub fn with_size(max_size: usize) -> Self {
        Self::new(max_size, max_size)
    }

    fn d(&self) -> std::cell::RefMut<'_, Data> {
        self.0.borrow_mut()
    }

    /// The id the UI uses for this input (its address upstream).
    pub fn id(&self) -> UiId {
        self.0.borrow().id
    }

    /// `GetClearButtonId`.
    pub fn clear_button_id(&self) -> UiId {
        self.0.borrow().clear_button_id
    }

    /// `Clear`.
    pub fn clear(&self) {
        self.d().clear();
    }

    /// `Set`.
    pub fn set(&self, s: &str) {
        self.d().set(s.as_bytes());
    }

    /// `SetRange`.
    pub fn set_range(&self, s: &str, begin: usize, end: usize) {
        self.d().set_range(s.as_bytes(), begin, end);
    }

    /// `Insert`.
    pub fn insert(&self, s: &str, begin: usize) {
        self.d().set_range(s.as_bytes(), begin, begin);
    }

    /// `Append`.
    pub fn append(&self, s: &str) {
        let mut d = self.d();
        let len = d.len;
        d.set_range(s.as_bytes(), len, len);
    }

    /// `GetString`: the buffer's C string (cut before the first invalid
    /// UTF-8 sequence, see [`Self::as_bytes`]).
    pub fn string(&self) -> Ref<'_, str> {
        Ref::map(self.0.borrow(), |d| c_str(&d.buf))
    }

    /// `GetString` as bytes: the buffer up to its NUL. Unlike
    /// [`Self::string`] this keeps invalid UTF-8, which byte offsets that cut
    /// a character (`SetRange`, `Insert`) can produce.
    pub fn as_bytes(&self) -> Ref<'_, [u8]> {
        Ref::map(self.0.borrow(), |d| &d.buf[..c_len(&d.buf)])
    }

    /// The whole buffer (`m_MaxSize` bytes), for code that edits it directly
    /// like the original's bound buffers; derived data is refreshed on the
    /// next render or input.
    pub fn with_buffer_mut<R>(&self, f: impl FnOnce(&mut [u8]) -> R) -> R {
        let mut d = self.d();
        let size = d.max_size;
        f(&mut d.buf[..size])
    }

    /// `GetDisplayedString`.
    pub fn displayed_string(&self) -> String {
        self.d().displayed_string()
    }

    pub fn max_size(&self) -> usize {
        self.0.borrow().max_size
    }
    pub fn max_chars(&self) -> usize {
        self.0.borrow().max_chars
    }
    /// `GetLength`.
    pub fn len(&self) -> usize {
        self.0.borrow().len
    }
    /// `GetNumChars`.
    pub fn num_chars(&self) -> usize {
        self.0.borrow().num_chars
    }
    /// `IsEmpty`.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `GetCursorOffset`.
    pub fn cursor_offset(&self) -> usize {
        self.0.borrow().cursor_pos
    }
    /// `SetCursorOffset`.
    pub fn set_cursor_offset(&self, offset: usize) {
        self.d().set_cursor_offset(offset);
    }
    /// `GetSelectionStart`.
    pub fn selection_start(&self) -> usize {
        self.0.borrow().selection_start
    }
    /// `GetSelectionEnd`.
    pub fn selection_end(&self) -> usize {
        self.0.borrow().selection_end
    }
    /// `GetSelectionLength`.
    pub fn selection_length(&self) -> usize {
        self.0.borrow().selection_length()
    }
    /// `HasSelection`.
    pub fn has_selection(&self) -> bool {
        self.selection_length() > 0
    }
    /// `SetSelection`.
    ///
    /// # Panics
    /// When neither end is the cursor offset (the original's assertion).
    pub fn set_selection(&self, start: usize, end: usize) {
        self.d().set_selection(start, end);
    }
    /// `SelectNothing`.
    pub fn select_nothing(&self) {
        let c = self.cursor_offset();
        self.set_selection(c, c);
    }
    /// `SelectAll`.
    pub fn select_all(&self) {
        let mut d = self.d();
        let len = d.len;
        d.set_cursor_offset(len);
        d.set_selection(0, len);
    }

    /// `OffsetFromActualToDisplay`.
    pub fn offset_from_actual_to_display(&self, actual: usize) -> usize {
        self.0.borrow().offset_from_actual_to_display(actual)
    }
    /// `OffsetFromDisplayToActual`.
    pub fn offset_from_display_to_actual(&self, display: usize) -> usize {
        self.0.borrow().offset_from_display_to_actual(display)
    }

    pub fn scroll_offset(&self) -> f32 {
        self.0.borrow().scroll_offset
    }
    pub fn set_scroll_offset(&self, v: f32) {
        self.d().scroll_offset = v;
    }
    pub fn scroll_offset_change(&self) -> f32 {
        self.0.borrow().scroll_offset_change
    }
    pub fn set_scroll_offset_change(&self, v: f32) {
        self.d().scroll_offset_change = v;
    }
    /// `GetCaretPosition` (only updated while the input is active).
    pub fn caret_position(&self) -> Vec2 {
        self.0.borrow().caret_position
    }

    pub fn is_hidden(&self) -> bool {
        self.0.borrow().hidden
    }
    pub fn set_hidden(&self, hidden: bool) {
        self.d().hidden = hidden;
    }
    pub fn empty_text(&self) -> Option<String> {
        self.0.borrow().empty_text.clone()
    }
    pub fn set_empty_text(&self, text: Option<&str>) {
        self.d().empty_text = text.map(str::to_owned);
    }
    pub fn set_clipboard_line_callback(&self, cb: Option<ClipboardLineCallback>) {
        self.d().clipboard_line_callback = cb;
    }
    pub fn set_display_text_callback(&self, cb: Option<DisplayTextCallback>) {
        self.d().display_text_callback = cb;
    }
    pub fn set_calculate_offset_callback(&self, cb: Option<CalculateOffsetCallback>) {
        self.d().calculate_offset_callback = cb;
    }

    /// Returns whether the input changed without clearing the flag.
    pub fn is_changed(&self) -> bool {
        self.0.borrow().was_changed
    }

    /// `WasChanged` (reading resets the flag).
    pub fn was_changed(&self) -> bool {
        std::mem::take(&mut self.d().was_changed)
    }
    /// `WasCursorChanged` (reading resets the flag).
    pub fn was_cursor_changed(&self) -> bool {
        std::mem::take(&mut self.d().was_cursor_changed)
    }

    /// `GetMouseSelection`.
    pub fn mouse_selection(&self) -> MouseSelection {
        self.0.borrow().mouse_selection
    }
    pub fn set_mouse_selection(&self, s: MouseSelection) {
        self.d().mouse_selection = s;
    }

    /// `GetActiveInput`.
    pub fn active_input() -> Option<LineInput> {
        ACTIVE.with(|a| {
            a.borrow()
                .input
                .as_ref()
                .and_then(Weak::upgrade)
                .map(LineInput)
        })
    }

    /// `IsActive`.
    pub fn is_active(&self) -> bool {
        ACTIVE.with(|a| {
            a.borrow()
                .input
                .as_ref()
                .is_some_and(|w| std::ptr::eq(w.as_ptr(), Rc::as_ptr(&self.0)))
        })
    }

    /// `Activate`.
    pub fn activate(&self, input: &mut dyn UiInput, priority: InputPriority) {
        if self.is_active() {
            return;
        }
        let (current, current_priority) = ACTIVE.with(|a| {
            let a = a.borrow();
            (a.input.as_ref().and_then(Weak::upgrade), a.priority)
        });
        if current_priority != InputPriority::None && priority < current_priority {
            return; // do not replace a higher priority input
        }
        if let Some(current) = current {
            current.borrow_mut().on_deactivate(input);
        }
        ACTIVE.with(|a| {
            let mut a = a.borrow_mut();
            a.input = Some(Rc::downgrade(&self.0));
            a.priority = priority;
        });
        // OnActivate
        input.start_text_input();
    }

    /// `Deactivate`.
    pub fn deactivate(&self, input: &mut dyn UiInput) {
        if !self.is_active() {
            return;
        }
        self.d().on_deactivate(input);
        ACTIVE.with(|a| {
            let mut a = a.borrow_mut();
            a.input = None;
            a.priority = InputPriority::None;
        });
    }

    /// `ProcessInput`: returns whether the event was handled.
    pub fn process_input(&self, input: &mut dyn UiInput, event: &InputEvent) -> bool {
        let mut d = self.d();
        // update derived attributes to handle external changes to the buffer
        d.update_str_data();

        let old_cursor_pos = d.cursor_pos;
        let selecting = input.shift_is_pressed();
        let selection_length = d.selection_length();
        let mut key_handled = false;

        if event.flags & FLAG_TEXT != 0 {
            let (s, e) = (d.selection_start, d.selection_end);
            d.set_range(event.text.as_bytes(), s, e);
            key_handled = true;
        }

        if event.flags & FLAG_PRESS != 0 {
            let mod_pressed = input.modifier_is_pressed();
            let alt_pressed = input.alt_is_pressed();
            #[cfg(target_os = "macos")]
            let move_word = alt_pressed && !mod_pressed;
            #[cfg(not(target_os = "macos"))]
            let move_word = mod_pressed && !alt_pressed;
            let key = event.key;

            if key == keys::KEY_BACKSPACE {
                if selection_length != 0 {
                    let (s, e) = (d.selection_start, d.selection_end);
                    d.set_range(b"", s, e);
                } else {
                    if d.cursor_pos > 0 {
                        let mut new_cursor_pos = d.cursor_pos;
                        let len = d.len;
                        Data::move_cursor(
                            Direction::Rewind,
                            move_word,
                            &d.buf,
                            len,
                            &mut new_cursor_pos,
                        );
                        let c = d.cursor_pos;
                        d.set_range(b"", new_cursor_pos, c);
                    }
                    d.selection_start = d.cursor_pos;
                    d.selection_end = d.cursor_pos;
                }
                key_handled = true;
            } else if key == keys::KEY_DELETE {
                if selection_length != 0 {
                    let (s, e) = (d.selection_start, d.selection_end);
                    d.set_range(b"", s, e);
                } else {
                    if d.cursor_pos < d.len {
                        let mut end_cursor_pos = d.cursor_pos;
                        let len = d.len;
                        Data::move_cursor(
                            Direction::Forward,
                            move_word,
                            &d.buf,
                            len,
                            &mut end_cursor_pos,
                        );
                        let c = d.cursor_pos;
                        d.set_range(b"", c, end_cursor_pos);
                    }
                    d.selection_start = d.cursor_pos;
                    d.selection_end = d.cursor_pos;
                }
                key_handled = true;
            } else if key == keys::KEY_LEFT {
                if selection_length != 0 && !selecting {
                    d.cursor_pos = d.selection_start;
                } else if d.cursor_pos > 0 {
                    let mut c = d.cursor_pos;
                    let len = d.len;
                    Data::move_cursor(Direction::Rewind, move_word, &d.buf, len, &mut c);
                    d.cursor_pos = c;
                    if selecting {
                        if d.selection_start == old_cursor_pos {
                            d.selection_start = d.cursor_pos;
                        } else if d.selection_end == old_cursor_pos {
                            d.selection_end = d.cursor_pos;
                        }
                        if d.selection_start > d.selection_end {
                            let s = d.selection_start;
                            d.selection_start = d.selection_end;
                            d.selection_end = s;
                        }
                    }
                }
                if !selecting {
                    d.selection_start = d.cursor_pos;
                    d.selection_end = d.cursor_pos;
                }
                key_handled = true;
            } else if key == keys::KEY_RIGHT {
                if selection_length != 0 && !selecting {
                    d.cursor_pos = d.selection_end;
                } else if d.cursor_pos < d.len {
                    let mut c = d.cursor_pos;
                    let len = d.len;
                    Data::move_cursor(Direction::Forward, move_word, &d.buf, len, &mut c);
                    d.cursor_pos = c;
                    if selecting {
                        if d.selection_end == old_cursor_pos {
                            d.selection_end = d.cursor_pos;
                        } else if d.selection_start == old_cursor_pos {
                            d.selection_start = d.cursor_pos;
                        }
                        if d.selection_start > d.selection_end {
                            let s = d.selection_start;
                            d.selection_start = d.selection_end;
                            d.selection_end = s;
                        }
                    }
                }
                if !selecting {
                    d.selection_start = d.cursor_pos;
                    d.selection_end = d.cursor_pos;
                }
                key_handled = true;
            } else if key == keys::KEY_HOME {
                if selecting {
                    if selection_length != 0 && d.cursor_pos == d.selection_end {
                        d.selection_end = d.selection_start;
                    }
                } else {
                    d.selection_end = 0;
                }
                d.cursor_pos = 0;
                d.selection_start = 0;
                key_handled = true;
            } else if key == keys::KEY_END {
                if selecting {
                    if selection_length != 0 && d.cursor_pos == d.selection_start {
                        d.selection_start = d.selection_end;
                    }
                } else {
                    d.selection_start = d.len;
                }
                d.cursor_pos = d.len;
                d.selection_end = d.len;
                key_handled = true;
            } else if mod_pressed && !alt_pressed && key == keys::KEY_V {
                let clipboard = input.clipboard_text();
                if !clipboard.is_empty() {
                    let sanitized = |line: &[u8]| {
                        let mut v = line.to_vec();
                        sanitize_cc(&mut v);
                        v
                    };
                    if d.clipboard_line_callback.is_some() {
                        // Split clipboard text into multiple lines. Send all complete lines to
                        // callback. The lineinput is set to the last clipboard line.
                        let bytes = clipboard.as_bytes();
                        let mut first_line = true;
                        let mut begin = 0;
                        for i in 0..bytes.len() {
                            if bytes[i] == b'\n' {
                                let mut end = i;
                                if end > 0 && bytes[end - 1] == b'\r' {
                                    end -= 1;
                                }
                                let line = sanitized(&bytes[begin..end]);
                                if first_line {
                                    let (s, e) = (d.selection_start, d.selection_end);
                                    d.set_range(&line, s, e);
                                    first_line = false;
                                } else {
                                    d.set(&line);
                                }
                                begin = i + 1;
                                let current = c_str(&d.buf).to_owned();
                                let mut cb = d.clipboard_line_callback.take();
                                drop(d);
                                if let Some(cb) = cb.as_mut() {
                                    cb(&current);
                                }
                                d = self.d();
                                if d.clipboard_line_callback.is_none() {
                                    d.clipboard_line_callback = cb;
                                }
                            }
                        }
                        let line = sanitized(&bytes[begin..]);
                        if first_line {
                            let (s, e) = (d.selection_start, d.selection_end);
                            d.set_range(&line, s, e);
                        } else {
                            d.set(&line);
                        }
                    } else {
                        let text = sanitized(clipboard.as_bytes());
                        let (s, e) = (d.selection_start, d.selection_end);
                        d.set_range(&text, s, e);
                    }
                }
                key_handled = true;
            } else if mod_pressed
                && !alt_pressed
                && (key == keys::KEY_C || key == keys::KEY_X)
                && selection_length != 0
            {
                let start = d.selection_start;
                let selection = d.buf[start..start + selection_length].to_vec();
                input.set_clipboard_text(c_str(&selection));
                if key == keys::KEY_X {
                    let (s, e) = (d.selection_start, d.selection_end);
                    d.set_range(b"", s, e);
                }
                key_handled = true;
            } else if mod_pressed && !alt_pressed && key == keys::KEY_A {
                d.selection_start = 0;
                let len = d.len;
                d.cursor_pos = len;
                d.selection_end = len;
                key_handled = true;
            }
        }

        d.was_cursor_changed |= old_cursor_pos != d.cursor_pos;
        d.was_cursor_changed |= selection_length != d.selection_length();
        key_handled
    }

    /// `Render`: draws the text (with cursor, selection and composition when
    /// active) aligned in `rect`, and returns its bounding box.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        gfx: &mut Graphics,
        text: &mut TextRender,
        input: &mut dyn UiInput,
        rect: &UiRect,
        font_size: f32,
        align: i32,
        changed: bool,
        line_width: f32,
        line_spacing: f32,
        color_splits: &[TextColorSplit],
    ) -> TextBoundingBox {
        let is_active = self.is_active();
        let mut d = self.d();
        d.update_str_data();
        d.was_rendered = true;

        let mut display = d.displayed_string();
        let has_composition = input.has_composition();

        if display.is_empty() && !has_composition && d.empty_text.is_some() {
            display = d.empty_text.clone().unwrap_or_default();
            d.mouse_selection.selecting = false;
            text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 0.75));
        }

        let mut cursor = TextCursor::default();
        if is_active {
            let cursor_offset = d.cursor_pos;
            let display_cursor_offset = d.offset_from_actual_to_display(cursor_offset);
            let composition_start =
                (cursor_offset as i64 + input.composition_cursor() as i64) as usize;
            let display_composition_start = d.offset_from_actual_to_display(composition_start);
            let caret_offset = if has_composition {
                display_composition_start
            } else {
                display_cursor_offset
            };

            if has_composition {
                let bytes = display.as_bytes();
                let cut = display_cursor_offset.min(bytes.len());
                let mut v = bytes[..cut].to_vec();
                v.extend_from_slice(input.composition().as_bytes());
                v.extend_from_slice(&bytes[cut..]);
                display = String::from_utf8_lossy(&v).into_owned();
            }
            let display_bytes = display.as_bytes();

            let bounding_box =
                text.text_bounding_box(gfx, font_size, &display, None, line_width, line_spacing, 0);
            let cursor_pos = calc_aligned_cursor_pos(rect, bounding_box.size(), align, None);

            cursor.set_position(cursor_pos);
            cursor.font_size = font_size;
            cursor.line_width = line_width;
            cursor.force_cursor_rendering = changed;
            cursor.line_spacing = line_spacing;
            cursor.press_mouse.x = d.mouse_selection.press_mouse.x;
            cursor.release_mouse.x = d.mouse_selection.release_mouse.x;
            cursor.color_splits = color_splits.to_vec();
            if line_width < 0.0 {
                cursor.press_mouse.y = cursor_pos.y + bounding_box.h / 2.0;
                cursor.release_mouse.y = cursor_pos.y + bounding_box.h / 2.0;
            } else {
                cursor.press_mouse.y = d.mouse_selection.press_mouse.y;
                cursor.release_mouse.y = d.mouse_selection.release_mouse.y;
            }

            if has_composition {
                cursor.force_cursor_rendering |= d.last_composition_cursor_pos != caret_offset;
                d.last_composition_cursor_pos = caret_offset;
                let display_composition_end =
                    (display_cursor_offset as i64 + input.composition_length() as i64) as usize;
                cursor.cursor_mode = CursorMode::Set;
                cursor.cursor_character =
                    utf8_offset_bytes_to_chars(display_bytes, caret_offset) as i32;
                cursor.calculate_selection_mode = SelectionMode::Set;
                cursor.selection_height_factor = 0.1;
                cursor.selection_start =
                    utf8_offset_bytes_to_chars(display_bytes, display_cursor_offset) as i32;
                cursor.selection_end =
                    utf8_offset_bytes_to_chars(display_bytes, display_composition_end) as i32;
                text.set_text_selection_color(ColorRgba::new(1.0, 1.0, 1.0, 0.8));
                text.text_ex(gfx, &mut cursor, &display, None);
                text.set_text_selection_color(DEFAULT_TEXT_SELECTION_COLOR);
            } else if d.selection_length() != 0 {
                let start = d.offset_from_actual_to_display(d.selection_start);
                let end = d.offset_from_actual_to_display(d.selection_end);
                let selecting = d.mouse_selection.selecting;
                cursor.cursor_mode = if selecting {
                    CursorMode::Calculate
                } else {
                    CursorMode::Set
                };
                cursor.cursor_character =
                    utf8_offset_bytes_to_chars(display_bytes, caret_offset) as i32;
                cursor.calculate_selection_mode = if selecting {
                    SelectionMode::Calculate
                } else {
                    SelectionMode::Set
                };
                cursor.selection_start = utf8_offset_bytes_to_chars(display_bytes, start) as i32;
                cursor.selection_end = utf8_offset_bytes_to_chars(display_bytes, end) as i32;
                text.text_ex(gfx, &mut cursor, &display, None);
            } else {
                let selecting = d.mouse_selection.selecting;
                cursor.cursor_mode = if selecting {
                    CursorMode::Calculate
                } else {
                    CursorMode::Set
                };
                cursor.cursor_character =
                    utf8_offset_bytes_to_chars(display_bytes, caret_offset) as i32;
                cursor.calculate_selection_mode = if selecting {
                    SelectionMode::Calculate
                } else {
                    SelectionMode::None
                };
                text.text_ex(gfx, &mut cursor, &display, None);
            }

            if cursor.cursor_mode == CursorMode::Calculate && cursor.cursor_character >= 0 {
                let new_cursor_offset =
                    utf8_offset_chars_to_bytes(display_bytes, cursor.cursor_character as usize);
                let actual = d.offset_from_display_to_actual(new_cursor_offset);
                d.set_cursor_offset(actual);
            }
            if cursor.calculate_selection_mode == SelectionMode::Calculate
                && cursor.selection_start >= 0
                && cursor.selection_end >= 0
            {
                let new_start =
                    utf8_offset_chars_to_bytes(display_bytes, cursor.selection_start as usize);
                let new_end =
                    utf8_offset_chars_to_bytes(display_bytes, cursor.selection_end as usize);
                let (s, e) = (
                    d.offset_from_display_to_actual(new_start),
                    d.offset_from_display_to_actual(new_end),
                );
                d.set_selection(s, e);
            }

            d.caret_position = cursor.cursor_rendered_position;

            let mut caret_cursor = TextCursor::default();
            caret_cursor.set_position(cursor_pos);
            caret_cursor.font_size = font_size;
            caret_cursor.flags = 0;
            caret_cursor.line_width = line_width;
            caret_cursor.line_spacing = line_spacing;
            caret_cursor.cursor_mode = CursorMode::Set;
            caret_cursor.cursor_character =
                utf8_offset_bytes_to_chars(display_bytes, display_cursor_offset) as i32;
            text.text_ex(gfx, &mut caret_cursor, &display, None);
            drop(d);
            set_composition_window_position(
                gfx,
                input,
                caret_cursor.cursor_rendered_position
                    + Vec2::new(0.0, caret_cursor.aligned_font_size / 2.0),
                caret_cursor.aligned_font_size,
            );
        } else {
            let bounding_box =
                text.text_bounding_box(gfx, font_size, &display, None, line_width, line_spacing, 0);
            cursor.set_position(calc_aligned_cursor_pos(
                rect,
                bounding_box.size(),
                align,
                None,
            ));
            cursor.font_size = font_size;
            cursor.line_width = line_width;
            cursor.line_spacing = line_spacing;
            cursor.color_splits = color_splits.to_vec();
            text.text_ex(gfx, &mut cursor, &display, None);
        }

        text.set_text_color(DEFAULT_TEXT_COLOR);
        cursor.bounding_box()
    }

    /// `RenderCandidates`: deactivates the active input if it was not
    /// rendered since the last call, and draws the IME candidate list.
    pub fn render_candidates(gfx: &mut Graphics, text: &mut TextRender, input: &mut dyn UiInput) {
        if let Some(active) = Self::active_input() {
            let rendered = std::mem::take(&mut active.d().was_rendered);
            if !rendered {
                active.deactivate(input);
                return;
            }
        }

        if !input.has_composition() || input.candidate_count() == 0 {
            return;
        }

        let font_size = 7.0;
        let padding = 1.0;
        let margin = 4.0;
        let height = 300.0;
        let width = height * gfx.screen_aspect();
        let screen_size = gfx.screen_size();

        gfx.map_screen_to_size(width, height);

        let mut longest = 0.0f32;
        for i in 0..input.candidate_count() {
            let w = text.text_width(gfx, font_size, input.candidate(i), None, -1.0, 0);
            longest = maxf(longest, w);
        }

        let num_offset = 8.0;
        let rect_width = longest + margin + num_offset + 2.0 * padding;
        let rect_height = input.candidate_count() as f32 * (font_size + 2.0 * padding) + margin;

        let (window_pos, line_height) = ACTIVE.with(|a| {
            let a = a.borrow();
            (a.composition_window_position, a.composition_line_height)
        });
        let mut position = vmul(window_pos / screen_size, Vec2::new(width, height));
        position.y += margin;

        if position.x + rect_width + margin > width {
            position.x -= position.x + rect_width + margin - width;
        }
        if position.y + rect_height + margin > height {
            position.y -= rect_height + line_height / screen_size.y * height + 2.0 * margin;
        }

        gfx.texture_clear();
        gfx.quads_begin();
        gfx.set_color(ColorRgba::new(0.0, 0.0, 0.0, 0.8));
        gfx.quads_draw_tl(&[QuadItem::new(
            position.x + 0.75,
            position.y + 0.75,
            rect_width,
            rect_height,
        )]);
        gfx.set_color(ColorRgba::new(0.15, 0.15, 0.15, 1.0));
        gfx.quads_draw_tl(&[QuadItem::new(
            position.x,
            position.y,
            rect_width,
            rect_height,
        )]);
        gfx.set_color(ColorRgba::new(0.1, 0.4, 0.8, 1.0));
        gfx.quads_draw_tl(&[QuadItem::new(
            position.x + margin / 4.0,
            position.y
                + margin / 2.0
                + input.candidate_selected_index() as f32 * (font_size + 2.0 * padding),
            rect_width - margin / 2.0,
            font_size + 2.0 * padding,
        )]);
        gfx.quads_end();

        for i in 0..input.candidate_count() {
            let label = format!("{}.", (i + 1) % 10);
            let pos_x = position.x + margin / 2.0 + padding;
            let pos_y =
                position.y + margin / 2.0 + i as f32 * (font_size + 2.0 * padding) + padding;
            text.set_text_color(ColorRgba::new(0.6, 0.6, 0.6, 1.0));
            text.text(gfx, pos_x, pos_y, font_size, &label, -1.0);
            text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
            let candidate = input.candidate(i).to_owned();
            text.text(gfx, pos_x + num_offset, pos_y, font_size, &candidate, -1.0);
        }
    }
}

/// `SetCompositionWindowPosition`.
fn set_composition_window_position(
    gfx: &Graphics,
    input: &mut dyn UiInput,
    anchor: Vec2,
    line_height: f32,
) {
    let screen_scale = gfx.screen_size() / gfx.screen().size();
    let pos = vmul(anchor, screen_scale);
    let h = line_height * screen_scale.y;
    ACTIVE.with(|a| {
        let mut a = a.borrow_mut();
        a.composition_window_position = pos;
        a.composition_line_height = h;
    });
    input.set_composition_window_position(pos.x, pos.y, h);
}

/// `CLineInputNumber`: a 32-byte line input for numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct LineInputNumber(pub LineInput);

impl Default for LineInputNumber {
    fn default() -> Self {
        LineInputNumber(LineInput::with_size(32))
    }
}

impl std::ops::Deref for LineInputNumber {
    type Target = LineInput;
    fn deref(&self) -> &LineInput {
        &self.0
    }
}

impl LineInputNumber {
    pub fn new() -> Self {
        Self::default()
    }

    /// `str_format` into a buffer of `buf_size` bytes, then `Set` if the
    /// text differs (`Set` copies at most 31 bytes).
    fn set_if_different(&self, s: &str, buf_size: usize) {
        let s = crate::util::truncate_c(s, buf_size);
        if *self.0.string() != *s {
            self.0.set(s);
        }
    }

    /// `SetInteger` (base 10 or 16).
    ///
    /// # Panics
    /// For any other base, like the original's assertion.
    pub fn set_integer(&self, number: i32, base: i32, hex_prefix: i32) {
        let s = match base {
            10 => format!("{number}"),
            16 => format!("{:0w$X}", number as u32, w = hex_prefix.max(0) as usize),
            _ => panic!("Base {base} unsupported"),
        };
        self.set_if_different(&s, 32);
    }

    /// `GetInteger` (`strtol` truncated to `int`).
    pub fn integer(&self, base: i32) -> i32 {
        strtoll(self.0.string().as_bytes(), base as u32) as i32
    }

    /// `SetInteger64`.
    ///
    /// # Panics
    /// For a base other than 10 or 16.
    pub fn set_integer64(&self, number: i64, base: i32, hex_prefix: i32) {
        let s = match base {
            10 => format!("{number}"),
            16 => format!("{:0w$X}", number as u64, w = hex_prefix.max(0) as usize),
            _ => panic!("Base {base} unsupported"),
        };
        self.set_if_different(&s, 64);
    }

    /// `GetInteger64`.
    pub fn integer64(&self, base: i32) -> i64 {
        strtoll(self.0.string().as_bytes(), base as u32)
    }

    /// `SetFloat` (`%.3f`).
    pub fn set_float(&self, number: f32) {
        self.set_if_different(&format!("{:.3}", number as f64), 32);
    }

    /// `GetFloat`.
    pub fn float(&self) -> f32 {
        strtod(self.0.string().as_bytes()) as f32
    }
}
