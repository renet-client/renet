//! The plain data types of `engine/textrender.h`: flags, the text cursor,
//! bounding boxes, color splits and text container handles.

use std::rc::Rc;

use renet_graphics::Vec2;
use renet_image::ColorRgba;

// `TEXTFLAG_*`: layout flags of a [`TextCursor`].
pub const TEXTFLAG_RENDER: i32 = 1 << 0;
pub const TEXTFLAG_DISALLOW_NEWLINE: i32 = 1 << 1;
pub const TEXTFLAG_STOP_AT_END: i32 = 1 << 2;
pub const TEXTFLAG_ELLIPSIS_AT_END: i32 = 1 << 3;

// `ETextAlignment`: used by the UI to place text; the text renderer itself
// always lays out top-left.
pub const TEXTALIGN_LEFT: i32 = 0;
pub const TEXTALIGN_CENTER: i32 = 1 << 1;
pub const TEXTALIGN_RIGHT: i32 = 1 << 2;
pub const TEXTALIGN_TOP: i32 = 0;
pub const TEXTALIGN_MIDDLE: i32 = 1 << 3;
pub const TEXTALIGN_BOTTOM: i32 = 1 << 4;
pub const TEXTALIGN_TL: i32 = TEXTALIGN_TOP | TEXTALIGN_LEFT;
pub const TEXTALIGN_TC: i32 = TEXTALIGN_TOP | TEXTALIGN_CENTER;
pub const TEXTALIGN_TR: i32 = TEXTALIGN_TOP | TEXTALIGN_RIGHT;
pub const TEXTALIGN_ML: i32 = TEXTALIGN_MIDDLE | TEXTALIGN_LEFT;
pub const TEXTALIGN_MC: i32 = TEXTALIGN_MIDDLE | TEXTALIGN_CENTER;
pub const TEXTALIGN_MR: i32 = TEXTALIGN_MIDDLE | TEXTALIGN_RIGHT;
pub const TEXTALIGN_BL: i32 = TEXTALIGN_BOTTOM | TEXTALIGN_LEFT;
pub const TEXTALIGN_BC: i32 = TEXTALIGN_BOTTOM | TEXTALIGN_CENTER;
pub const TEXTALIGN_BR: i32 = TEXTALIGN_BOTTOM | TEXTALIGN_RIGHT;
pub const TEXTALIGN_MASK_HORIZONTAL: i32 = TEXTALIGN_LEFT | TEXTALIGN_CENTER | TEXTALIGN_RIGHT;
pub const TEXTALIGN_MASK_VERTICAL: i32 = TEXTALIGN_TOP | TEXTALIGN_MIDDLE | TEXTALIGN_BOTTOM;

// `ETextRenderFlags`: global render flags (`SetRenderFlags`).
pub const TEXT_RENDER_FLAG_NO_X_BEARING: u32 = 1 << 0;
pub const TEXT_RENDER_FLAG_NO_Y_BEARING: u32 = 1 << 1;
pub const TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH: u32 = 1 << 2;
pub const TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT: u32 = 1 << 3;
pub const TEXT_RENDER_FLAG_KERNING: u32 = 1 << 4;
pub const TEXT_RENDER_FLAG_NO_OVERSIZE: u32 = 1 << 5;
pub const TEXT_RENDER_FLAG_NO_FIRST_CHARACTER_X_BEARING: u32 = 1 << 6;
pub const TEXT_RENDER_FLAG_NO_LAST_CHARACTER_ADVANCE: u32 = 1 << 7;
pub const TEXT_RENDER_FLAG_NO_AUTOMATIC_QUAD_UPLOAD: u32 = 1 << 8;
/// Text is only rendered once and then discarded (a hint for buffer creation).
pub const TEXT_RENDER_FLAG_ONE_TIME_USE: u32 = 1 << 9;

/// `EFontPreset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontPreset {
    DefaultFont,
    IconFont,
}

/// `ETextCursorSelectionMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectionMode {
    /// Ignore any kind of selection.
    #[default]
    None,
    /// Calculate the selection from the mouse press and release positions.
    Calculate,
    /// Set the selection from `selection_start`/`selection_end` (decoded
    /// character offsets).
    Set,
}

/// `ETextCursorCursorMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorMode {
    /// Ignore any kind of cursor.
    #[default]
    None,
    /// Calculate the cursor from the mouse release position.
    Calculate,
    /// Set the cursor at `cursor_character` (a decoded character offset).
    Set,
}

/// `STextBoundingBox`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextBoundingBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl TextBoundingBox {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn size(&self) -> Vec2 {
        Vec2::new(self.w, self.h)
    }
    pub fn move_by(&mut self, offset: Vec2) {
        self.x += offset.x;
        self.y += offset.y;
    }
}

/// `STextColorSplit`: text from byte `char_index` on, for `length` bytes
/// (`-1`: to the end), is drawn in `color`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextColorSplit {
    pub char_index: i32,
    pub length: i32,
    pub color: ColorRgba,
}

impl TextColorSplit {
    pub fn new(char_index: i32, length: i32, color: ColorRgba) -> Self {
        TextColorSplit {
            char_index,
            length,
            color,
        }
    }
}

/// `CTextCursor`: where and how text is laid out, and what the layout
/// produced.
#[derive(Clone, Debug, PartialEq)]
pub struct TextCursor {
    pub flags: i32,
    pub line_count: i32,
    pub glyph_count: i32,
    /// Bytes of the text consumed.
    pub char_count: i32,
    pub max_lines: i32,

    pub start_x: f32,
    pub start_y: f32,
    pub line_width: f32,
    pub x: f32,
    pub y: f32,
    pub max_character_height: f32,
    pub longest_line_width: f32,

    pub font_size: f32,
    pub aligned_font_size: f32,
    pub line_spacing: f32,
    pub aligned_line_spacing: f32,

    pub calculate_selection_mode: SelectionMode,
    pub selection_height_factor: f32,

    /// Respected when the selection mode is [`SelectionMode::Calculate`].
    pub press_mouse: Vec2,
    /// Respected when the selection or cursor mode is `Calculate`.
    pub release_mouse: Vec2,

    /// Decoded character offsets; `selection_start` can be bigger than
    /// `selection_end`, depending on how the mouse was dragged.
    pub selection_start: i32,
    pub selection_end: i32,

    pub cursor_mode: CursorMode,
    pub force_cursor_rendering: bool,
    /// Decoded character offset.
    pub cursor_character: i32,
    pub cursor_rendered_position: Vec2,

    /// Whether the text was truncated by `TEXTFLAG_STOP_AT_END` or
    /// `TEXTFLAG_ELLIPSIS_AT_END`.
    pub truncated: bool,

    /// Color splits for multicolored text. Layout writes to this list: when
    /// a split ends and another follows, the ended entry is overwritten with
    /// the next one (the original assigns through a reference).
    pub color_splits: Vec<TextColorSplit>,
}

impl Default for TextCursor {
    fn default() -> Self {
        TextCursor {
            flags: TEXTFLAG_RENDER,
            line_count: 1,
            glyph_count: 0,
            char_count: 0,
            max_lines: 0,
            start_x: 0.0,
            start_y: 0.0,
            line_width: -1.0,
            x: 0.0,
            y: 0.0,
            max_character_height: 0.0,
            longest_line_width: 0.0,
            font_size: 0.0,
            aligned_font_size: 0.0,
            line_spacing: 0.0,
            aligned_line_spacing: 0.0,
            calculate_selection_mode: SelectionMode::None,
            selection_height_factor: 1.0,
            press_mouse: Vec2::new(0.0, 0.0),
            release_mouse: Vec2::new(0.0, 0.0),
            selection_start: 0,
            selection_end: 0,
            cursor_mode: CursorMode::None,
            force_cursor_rendering: false,
            cursor_character: -1,
            cursor_rendered_position: Vec2::new(-1.0, -1.0),
            truncated: false,
            color_splits: Vec::new(),
        }
    }
}

impl TextCursor {
    /// `Height()`.
    pub fn height(&self) -> f32 {
        self.line_count as f32 * (self.aligned_font_size + self.aligned_line_spacing)
    }

    /// `BoundingBox()`.
    pub fn bounding_box(&self) -> TextBoundingBox {
        TextBoundingBox {
            x: self.start_x,
            y: self.start_y,
            w: self.longest_line_width,
            h: self.height(),
        }
    }

    /// `SetPosition()`: sets both the start and the current position.
    pub fn set_position(&mut self, position: Vec2) {
        self.start_x = position.x;
        self.start_y = position.y;
        self.x = position.x;
        self.y = position.y;
    }
}

/// `STextContainerIndex`: a handle to a text container.
///
/// Every handle created with `default()` carries its own use counter; the
/// renderer keeps a clone of the handle it last saw for a container, so
/// [`crate::TextRender::on_pre_window_resize`] can detect a container whose
/// handle was dropped or overwritten without deleting it.
#[derive(Clone, Debug)]
pub struct TextContainerIndex {
    pub(crate) index: i32,
    pub(crate) use_count: Rc<()>,
}

impl Default for TextContainerIndex {
    fn default() -> Self {
        TextContainerIndex {
            index: -1,
            use_count: Rc::new(()),
        }
    }
}

impl TextContainerIndex {
    /// `Valid()`.
    pub fn valid(&self) -> bool {
        self.index >= 0
    }

    /// `Reset()`: invalidates the handle (keeps its use counter).
    pub fn reset(&mut self) {
        self.index = -1;
    }
}

/// What `TextWidth` reports through its `STextSizeProperties` out-pointers,
/// together with the width it returns.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextSize {
    /// The return value: the longest line's width.
    pub width: f32,
    pub height: f32,
    pub aligned_font_size: f32,
    pub max_character_height_in_line: f32,
    pub line_count: i32,
}
