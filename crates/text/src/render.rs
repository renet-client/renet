//! `CTextRender`: font loading, text layout into text containers, and
//! rendering them (buffered with `RenderText`, or as textured quads).

use std::io::Read;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Instant;

use freetype::Library;
use log::{error, info};
use renet_shared::str::{c_len, utf8_decode};
use renet_graphics::command::{BUFFER_OBJECT_CREATE_FLAGS_ONE_TIME_USE_BIT, graphics_type};
use renet_graphics::{
    BufferAttribute, BufferContainerInfo, ColorRgba, Graphics, QuadItem, Storage, Vec2,
};
use renet_image::ImageInfo;

use crate::cursor::*;
use crate::font_index::{Json, c_string};
use crate::glyph_map::{
    FONT_NAME_SIZE, FONT_TEXTURE_FILL, FONT_TEXTURE_OUTLINE, Glyph, GlyphMap, load_font_collection,
};
use crate::util::{
    c_append, c_str, c_truncate, float_to_int_c, float_to_u8_c, round_to_int, round_truncate,
    std_max, utf8_rewind,
};

/// `IStorage::TYPE_ALL`.
const STORAGE_TYPE_ALL: i32 = -1;
/// `IO_MAX_PATH_LENGTH`.
const IO_MAX_PATH_LENGTH: usize = 512;
/// Size of `STextContainer::m_aDebugText`.
const DEBUG_TEXT_SIZE: usize = 32;
/// The ellipsis character `…`.
const ELLIPSIS: i32 = 0x2026;

const NS_PER_MS: i64 = 1_000_000;

/// The clock the cursor blinks by: nanoseconds of a monotonic clock
/// (`time_get_nanoseconds`).
pub type Clock = Box<dyn Fn() -> i64>;

fn monotonic_nanoseconds() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as i64
}

/// `ITextRender::DefaultTextColor()`.
pub const DEFAULT_TEXT_COLOR: ColorRgba = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
/// `ITextRender::DefaultTextOutlineColor()`.
pub const DEFAULT_TEXT_OUTLINE_COLOR: ColorRgba = ColorRgba::new(0.0, 0.0, 0.0, 0.3);
/// `ITextRender::DefaultTextSelectionColor()`.
pub const DEFAULT_TEXT_SELECTION_COLOR: ColorRgba = ColorRgba::new(1.0, 1.0, 1.0, 0.5);

/// `STextCharQuadVertex`. Coordinates are not normalized, because the
/// texture may grow.
#[derive(Clone, Copy, Debug)]
struct QuadVertex {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    color: [u8; 4],
}

/// `sizeof(STextCharQuadVertex)`.
const QUAD_VERTEX_SIZE: usize = 20;

/// `STextCharQuad`.
type CharQuad = [QuadVertex; 4];

/// The character quads as uploaded to a buffer object (the C++ layout).
fn quad_bytes(quads: &[CharQuad]) -> Vec<u8> {
    let mut out = Vec::with_capacity(quads.len() * 4 * QUAD_VERTEX_SIZE);
    for v in quads.iter().flatten() {
        for f in [v.x, v.y, v.u, v.v] {
            out.extend_from_slice(&f.to_le_bytes());
        }
        out.extend_from_slice(&v.color);
    }
    out
}

/// `STextContainer` (with its `SStringInfo`).
#[derive(Debug)]
struct TextContainer {
    quad_buffer_object_index: i32,
    quad_buffer_container_index: i32,
    selection_quad_container_index: i32,
    character_quads: Vec<CharQuad>,

    // kept to calculate offsets
    aligned_start_x: f32,
    aligned_start_y: f32,
    x: f32,
    y: f32,

    flags: i32,
    line_count: i32,
    glyph_count: i32,
    char_count: i32,
    max_lines: i32,
    line_width: f32,

    render_flags: u32,

    has_cursor: bool,
    force_cursor_rendering: bool,
    has_selection: bool,
    single_time_use: bool,

    bounding_box: TextBoundingBox,
    /// Prefix of the container's text, for error messages.
    debug_text: Vec<u8>,
    container_index: TextContainerIndex,
}

impl Default for TextContainer {
    fn default() -> Self {
        TextContainer {
            quad_buffer_object_index: -1,
            quad_buffer_container_index: -1,
            selection_quad_container_index: -1,
            character_quads: Vec::new(),
            aligned_start_x: 0.0,
            aligned_start_y: 0.0,
            x: 0.0,
            y: 0.0,
            flags: 0,
            line_count: 0,
            glyph_count: 0,
            char_count: 0,
            max_lines: -1,
            line_width: -1.0,
            render_flags: 0,
            has_cursor: false,
            force_cursor_rendering: false,
            has_selection: false,
            single_time_use: false,
            bounding_box: TextBoundingBox::default(),
            debug_text: Vec::new(),
            container_index: TextContainerIndex::default(),
        }
    }
}

/// `SFontLanguageVariant`.
#[derive(Clone, Debug)]
struct FontLanguageVariant {
    language_file: String,
    family_name: String,
}

/// Why the text renderer could not be created.
#[derive(Debug)]
pub struct InitError(freetype::Error);

impl std::fmt::Display for InitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "failed to initialize FreeType: {}", self.0)
    }
}

impl std::error::Error for InitError {}

/// `CTextRender`, the `ITextRender` implementation.
///
/// Every call that can emit graphics commands takes the [`Graphics`] it
/// draws with (the original holds an `IGraphics` pointer).
pub struct TextRender {
    glyph_map: GlyphMap,
    variants: Vec<FontLanguageVariant>,
    render_flags: u32,
    color: ColorRgba,
    outline_color: ColorRgba,
    selection_color: ColorRgba,

    containers: Vec<TextContainer>,
    container_indices: Vec<i32>,
    first_free_container_index: i32,

    default_text_container_info: BufferContainerInfo,

    cursor_render_time: i64,
    clock: Clock,
}

/// Mutable layout position of `AppendTextContainer`.
struct LineState {
    draw_x: f32,
    draw_y: f32,
    last_sel_x: f32,
    last_sel_width: f32,
    line_count: i32,
}

/// The selection bookkeeping of `AppendTextContainer`.
#[derive(Default)]
struct Selection {
    started: bool,
    used_press: bool,
    used_release: bool,
    start_char: i32,
    end_char: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mouse {
    Press,
    Release,
}

/// The values the character hit tests of `AppendTextContainer` read.
struct HitTest {
    aligned_font_size: f32,
    aligned_line_spacing: f32,
    cursor_x: f32,
    pixel_aligned: bool,
    fake_to_screen_y: f32,
}

impl HitTest {
    /// `CheckChar`.
    fn check_char(&self, pos: Vec2, char_x: f32, char_width: f32, char_y: f32) -> bool {
        let mut top = char_y - self.aligned_font_size;
        let mut bottom = char_y + self.aligned_line_spacing;
        if self.pixel_aligned {
            top = round_to_int(top * self.fake_to_screen_y) as f32 / self.fake_to_screen_y;
            bottom = round_to_int(bottom * self.fake_to_screen_y) as f32 / self.fake_to_screen_y;
        }
        (char_x + char_width / 2.0 > pos.x && pos.y >= top && pos.y < bottom)
            || (pos.x >= self.cursor_x && pos.y < top)
    }

    /// `CheckInsideChar`.
    fn check_inside_char(
        &self,
        check_outer: bool,
        pos: Vec2,
        char_x: f32,
        char_width: f32,
        char_y: f32,
    ) -> bool {
        self.check_char(pos, char_x, char_width, char_y)
            || (check_outer && pos.y <= char_y - self.aligned_font_size)
    }

    /// `CheckOutsideChar`.
    fn check_outside_char(
        &self,
        check_outer: bool,
        pos: Vec2,
        char_x: f32,
        char_width: f32,
        char_y: f32,
    ) -> bool {
        self.check_char(pos, char_x, char_width, char_y)
            || (check_outer && pos.y >= char_y + self.aligned_line_spacing)
    }
}

impl Selection {
    fn char_and_used(&mut self, which: Mouse) -> (&mut i32, &mut bool) {
        match which {
            Mouse::Press => (&mut self.start_char, &mut self.used_press),
            Mouse::Release => (&mut self.end_char, &mut self.used_release),
        }
    }

    /// `CheckSelectionStart`.
    #[allow(clippy::too_many_arguments)]
    fn check_start(
        &mut self,
        hit: &HitTest,
        check_outer: bool,
        pos: Vec2,
        which: Mouse,
        glyph_count: i32,
        x: f32,
        w: f32,
        y: f32,
    ) {
        let started = self.started;
        let (sel_char, used) = self.char_and_used(which);
        if !started && !*used && hit.check_inside_char(check_outer, pos, x, w, y) {
            *sel_char = glyph_count;
            *used = true;
            self.started = true;
        }
    }

    /// `CheckSelectionEnd`.
    #[allow(clippy::too_many_arguments)]
    fn check_end(
        &mut self,
        hit: &HitTest,
        check_outer: bool,
        pos: Vec2,
        which: Mouse,
        glyph_count: i32,
        x: f32,
        w: f32,
        y: f32,
    ) {
        let started = self.started;
        let (sel_char, used) = self.char_and_used(which);
        if started && !*used && hit.check_outside_char(check_outer, pos, x, w, y) {
            *sel_char = glyph_count;
            *used = true;
            self.started = false;
        }
    }

    /// The `TEXT_CURSOR_SELECTION_MODE_SET` toggles at `glyph_count`.
    fn set_at(&mut self, cursor: &TextCursor) {
        if cursor.glyph_count == cursor.selection_start {
            self.started = !self.started;
            self.start_char = cursor.glyph_count;
            self.used_press = true;
        }
        if cursor.glyph_count == cursor.selection_end {
            self.started = !self.started;
            self.end_char = cursor.glyph_count;
            self.used_release = true;
        }
    }
}

/// `WordLength`: bytes up to and including the next newline, tab or space,
/// or up to the end of the string.
fn word_length(text: &[u8]) -> i32 {
    let mut pos = 0;
    loop {
        match text.get(pos).copied().unwrap_or(0) {
            0 => return pos as i32,
            b'\n' | b'\t' | b' ' => return pos as i32 + 1,
            _ => {
                utf8_decode(text, &mut pos);
            }
        }
    }
}

/// The advance of a glyph scaled to the font size (`Advance` and
/// `AdvanceEllipsis`).
fn glyph_advance(
    glyph: &Glyph,
    render_flags: u32,
    apply_bearing_x: bool,
    scale: f32,
    font_size: f32,
) -> f32 {
    let advance = if render_flags & TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH != 0 {
        glyph.width
    } else {
        glyph.advance_x
            + if !apply_bearing_x {
                -glyph.offset_x
            } else {
                0.0
            }
    };
    advance * scale * font_size
}

/// `length` as the original's `int Length`: `None` stands for `-1`.
fn c_length(length: Option<usize>) -> i32 {
    length.map_or(-1, |l| l.min(i32::MAX as usize) as i32)
}

impl TextRender {
    /// `CTextRender()` and `Init()`: initializes FreeType and the glyph
    /// atlas (uploading its empty textures). Fonts are loaded by
    /// [`TextRender::load_fonts`].
    pub fn new(gfx: &mut Graphics) -> Result<Self, InitError> {
        Self::with_clock(gfx, Box::new(monotonic_nanoseconds))
    }

    /// [`TextRender::new`] with the clock the text cursor blinks by.
    pub fn with_clock(gfx: &mut Graphics, clock: Clock) -> Result<Self, InitError> {
        let cursor_render_time = clock();
        let library = Library::init().map_err(InitError)?;
        let glyph_map = GlyphMap::new(gfx, library);
        info!(target: "textrender", "Freetype initialized");

        let attribute = |data_type_count, ty, normalized, offset| BufferAttribute {
            data_type_count,
            ty,
            normalized,
            offset,
            func_type: 0,
        };
        let default_text_container_info = BufferContainerInfo {
            stride: QUAD_VERTEX_SIZE as i32,
            vert_buffer_binding_index: -1,
            attributes: vec![
                attribute(2, graphics_type::FLOAT, false, 0),
                attribute(2, graphics_type::FLOAT, false, 8),
                attribute(4, graphics_type::UNSIGNED_BYTE, true, 16),
            ],
        };

        Ok(TextRender {
            glyph_map,
            variants: Vec::new(),
            render_flags: 0,
            color: DEFAULT_TEXT_COLOR,
            outline_color: DEFAULT_TEXT_OUTLINE_COLOR,
            selection_color: DEFAULT_TEXT_SELECTION_COLOR,
            containers: Vec::new(),
            container_indices: Vec::new(),
            first_free_container_index: -1,
            default_text_container_info,
            cursor_render_time,
            clock,
        })
    }

    /// `Shutdown()`: unloads the atlas textures and forgets all containers.
    pub fn shutdown(&mut self, gfx: &mut Graphics) {
        self.containers.clear();
        self.glyph_map.shutdown(gfx);
    }

    // ---- text container slots -------------------------------------------

    /// `GetFreeTextContainerIndex`.
    fn free_text_container_index(&mut self) -> i32 {
        if self.first_free_container_index == -1 {
            let index = self.container_indices.len() as i32;
            self.container_indices.push(index);
            index
        } else {
            let index = self.first_free_container_index;
            std::mem::swap(
                &mut self.first_free_container_index,
                &mut self.container_indices[index as usize],
            );
            index
        }
    }

    /// `FreeTextContainer` (with `FreeTextContainerIndex`).
    fn free_text_container(&mut self, index: &mut TextContainerIndex) {
        let i = index.index as usize;
        self.containers[i] = TextContainer::default();
        self.container_indices[i] = self.first_free_container_index;
        self.first_free_container_index = index.index;
        index.reset();
    }

    /// `GetTextContainer`: the container's slot; remembers the handle.
    fn container_slot(&mut self, index: &TextContainerIndex) -> usize {
        assert!(index.valid(), "Text container index was invalid.");
        let i = index.index as usize;
        while self.containers.len() <= i {
            self.containers.push(TextContainer::default());
        }
        let container = &mut self.containers[i];
        if !Rc::ptr_eq(&container.container_index.use_count, &index.use_count) {
            container.container_index = index.clone();
        }
        i
    }

    // ---- fonts ---------------------------------------------------------

    /// `LoadFonts`: reads `fonts/index.json` and the font files it names,
    /// and selects the default, fallback, icon and language variant faces.
    /// Returns whether everything loaded; what could be loaded is kept.
    pub fn load_fonts(&mut self, storage: &dyn Storage) -> bool {
        let filename = "fonts/index.json";
        let Some(file_data) = read_file(storage, filename) else {
            error!(target: "textrender", "Failed to open/read font index file '{filename}'");
            return false;
        };
        let json = match Json::parse(&file_data) {
            Ok(json) => json,
            Err(e) => {
                error!(target: "textrender", "Failed to parse font index file '{filename}': {e}");
                return false;
            }
        };
        if !matches!(json, Json::Object(_)) {
            error!(target: "textrender", "Font index malformed: root must be an object in file '{filename}'");
            return false;
        }

        let mut success = true;

        // font files
        if let Json::Array(font_files) = json.get("font files") {
            for (font_file_index, font_file) in font_files.iter().enumerate() {
                let Some(file) = font_file.as_c_str() else {
                    error!(
                        target: "textrender",
                        "Font index malformed: 'font files' must be an array of strings (error at index {font_file_index})"
                    );
                    success = false;
                    continue;
                };
                let font_name = c_truncate(format!("fonts/{file}"), IO_MAX_PATH_LENGTH);
                match read_file(storage, &font_name) {
                    Some(data) => {
                        if let Some(faces) = load_font_collection(
                            self.glyph_map.library(),
                            &font_name,
                            Rc::new(data),
                        ) {
                            for face in faces {
                                self.glyph_map.add_face(face);
                            }
                        }
                    }
                    None => {
                        error!(target: "textrender", "Failed to open/read font file '{font_name}'");
                        success = false;
                    }
                }
            }
        } else {
            error!(target: "textrender", "Font index malformed: 'font files' must be an array");
            success = false;
        }

        // default family name
        if let Some(name) = json.get("default").as_c_str() {
            if !self.glyph_map.set_default_face_by_name(name) {
                success = false;
            }
        } else {
            error!(target: "textrender", "Font index malformed: 'default' must be a string");
            success = false;
        }

        // language variant family names
        if let Json::Object(variants) = json.get("language variants") {
            self.variants.reserve(variants.len());
            for (name, family_name) in variants {
                let name = c_string(name);
                let Some(family_name) = family_name.as_c_str() else {
                    error!(
                        target: "textrender",
                        "Font index malformed: 'language variants' entries must have string values (error on entry '{name}')"
                    );
                    success = false;
                    continue;
                };
                self.variants.push(FontLanguageVariant {
                    language_file: c_truncate(format!("languages/{name}.txt"), IO_MAX_PATH_LENGTH),
                    family_name: c_truncate(family_name.to_owned(), FONT_NAME_SIZE),
                });
            }
        } else {
            error!(target: "textrender", "Font index malformed: 'language variants' must be an array");
            success = false;
        }

        // fallback family names
        if let Json::Array(fallbacks) = json.get("fallbacks") {
            for (i, fallback) in fallbacks.iter().enumerate() {
                let Some(name) = fallback.as_c_str() else {
                    error!(
                        target: "textrender",
                        "Font index malformed: 'fallbacks' must be an array of strings (error at index {i})"
                    );
                    success = false;
                    continue;
                };
                if !self.glyph_map.add_fallback_face_by_name(name) {
                    success = false;
                }
            }
        } else {
            error!(target: "textrender", "Font index malformed: 'fallbacks' must be an array");
            success = false;
        }

        // icon family name
        if let Some(name) = json.get("icon").as_c_str() {
            if !self.glyph_map.set_icon_face_by_name(name) {
                success = false;
            }
        } else {
            error!(target: "textrender", "Font index malformed: 'icon' must be a string");
            success = false;
        }

        success
    }

    /// `SetFontPreset`.
    pub fn set_font_preset(&mut self, preset: FontPreset) {
        self.glyph_map.set_font_preset(preset);
    }

    /// `SetFontLanguageVariant`: selects the variant face for a language
    /// file (`languages/<name>.txt` or `.yaml`/`.yml`), or none; a change clears the atlas.
    pub fn set_font_language_variant(&mut self, gfx: &mut Graphics, language_file: &str) {
        fn strip_ext(s: &str) -> &str {
            s.strip_suffix(".txt")
                .or_else(|| s.strip_suffix(".yaml"))
                .or_else(|| s.strip_suffix(".yml"))
                .unwrap_or(s)
        }
        let target = strip_ext(language_file);
        let family_name = self
            .variants
            .iter()
            .find(|v| strip_ext(&v.language_file) == target)
            .map(|v| v.family_name.clone());
        self.glyph_map
            .set_variant_face_by_name(gfx, family_name.as_deref());
    }

    /// `SetRenderFlags`.
    pub fn set_render_flags(&mut self, flags: u32) {
        self.render_flags = flags;
    }

    /// `GetRenderFlags`.
    pub fn render_flags(&self) -> u32 {
        self.render_flags
    }

    // ---- colors ----------------------------------------------------------

    /// `TextColor`: the color new text is laid out in.
    pub fn set_text_color(&mut self, color: ColorRgba) {
        self.color = color;
    }
    /// `TextOutlineColor`.
    pub fn set_text_outline_color(&mut self, color: ColorRgba) {
        self.outline_color = color;
    }
    /// `TextSelectionColor`.
    pub fn set_text_selection_color(&mut self, color: ColorRgba) {
        self.selection_color = color;
    }
    /// `GetTextColor`.
    pub fn text_color(&self) -> ColorRgba {
        self.color
    }
    /// `GetTextOutlineColor`.
    pub fn text_outline_color(&self) -> ColorRgba {
        self.outline_color
    }
    /// `GetTextSelectionColor`.
    pub fn text_selection_color(&self) -> ColorRgba {
        self.selection_color
    }

    // ---- one-shot text ---------------------------------------------------

    /// `Text`: draws `text` at (`x`, `y`).
    pub fn text(
        &mut self,
        gfx: &mut Graphics,
        x: f32,
        y: f32,
        font_size: f32,
        text: &str,
        line_width: f32,
    ) {
        let mut cursor = TextCursor::default();
        cursor.set_position(Vec2::new(x, y));
        cursor.font_size = font_size;
        cursor.line_width = line_width;
        self.text_ex_bytes(gfx, &mut cursor, text.as_bytes(), -1);
    }

    /// `TextWidth`: the width of the longest line of `text`.
    pub fn text_width(
        &mut self,
        gfx: &mut Graphics,
        font_size: f32,
        text: &str,
        length: Option<usize>,
        line_width: f32,
        flags: i32,
    ) -> f32 {
        self.text_size(gfx, font_size, text, length, line_width, flags)
            .width
    }

    /// `TextWidth` with all of its `STextSizeProperties` outputs.
    pub fn text_size(
        &mut self,
        gfx: &mut Graphics,
        font_size: f32,
        text: &str,
        length: Option<usize>,
        line_width: f32,
        flags: i32,
    ) -> TextSize {
        self.text_size_bytes(
            gfx,
            font_size,
            text.as_bytes(),
            c_length(length),
            line_width,
            flags,
        )
    }

    fn text_size_bytes(
        &mut self,
        gfx: &mut Graphics,
        font_size: f32,
        text: &[u8],
        length: i32,
        line_width: f32,
        flags: i32,
    ) -> TextSize {
        let mut cursor = TextCursor {
            font_size,
            flags,
            line_width,
            ..TextCursor::default()
        };
        self.text_ex_bytes(gfx, &mut cursor, text, length);
        TextSize {
            width: cursor.longest_line_width,
            height: cursor.height(),
            aligned_font_size: cursor.aligned_font_size,
            max_character_height_in_line: cursor.max_character_height,
            line_count: cursor.line_count,
        }
    }

    /// `TextBoundingBox`.
    #[allow(clippy::too_many_arguments)]
    pub fn text_bounding_box(
        &mut self,
        gfx: &mut Graphics,
        font_size: f32,
        text: &str,
        length: Option<usize>,
        line_width: f32,
        line_spacing: f32,
        flags: i32,
    ) -> TextBoundingBox {
        let mut cursor = TextCursor {
            font_size,
            flags,
            line_width,
            line_spacing,
            ..TextCursor::default()
        };
        self.text_ex_bytes(gfx, &mut cursor, text.as_bytes(), c_length(length));
        cursor.bounding_box()
    }

    /// `TextEx`: lays out (and, with `TEXTFLAG_RENDER`, draws) `text` with
    /// `cursor`, which is advanced.
    pub fn text_ex(
        &mut self,
        gfx: &mut Graphics,
        cursor: &mut TextCursor,
        text: &str,
        length: Option<usize>,
    ) {
        self.text_ex_bytes(gfx, cursor, text.as_bytes(), c_length(length));
    }

    fn text_ex_bytes(
        &mut self,
        gfx: &mut Graphics,
        cursor: &mut TextCursor,
        text: &[u8],
        length: i32,
    ) {
        let old_render_flags = self.render_flags;
        self.render_flags |= TEXT_RENDER_FLAG_ONE_TIME_USE;
        let mut container = TextContainerIndex::default();
        self.create_text_container_bytes(gfx, &mut container, cursor, text, length);
        self.render_flags = old_render_flags;
        if container.valid() {
            if cursor.flags & TEXTFLAG_RENDER != 0 {
                self.render_text_container(
                    gfx,
                    &container,
                    DEFAULT_TEXT_COLOR,
                    DEFAULT_TEXT_OUTLINE_COLOR,
                );
            }
            self.delete_text_container(gfx, &mut container);
        }
    }

    // ---- text containers -------------------------------------------------

    /// `CreateTextContainer`: lays out `text` into a new container. Returns
    /// `false` (leaving `index` invalid) when a rendered text produced
    /// nothing to draw.
    ///
    /// # Panics
    /// If `index` is valid (it must be deleted or reset first).
    pub fn create_text_container(
        &mut self,
        gfx: &mut Graphics,
        index: &mut TextContainerIndex,
        cursor: &mut TextCursor,
        text: &str,
        length: Option<usize>,
    ) -> bool {
        self.create_text_container_bytes(gfx, index, cursor, text.as_bytes(), c_length(length))
    }

    fn create_text_container_bytes(
        &mut self,
        gfx: &mut Graphics,
        index: &mut TextContainerIndex,
        cursor: &mut TextCursor,
        text: &[u8],
        length: i32,
    ) -> bool {
        assert!(!index.valid(), "Text container index was not cleared.");
        index.reset();
        index.index = self.free_text_container_index();

        let screen = gfx.screen();
        let fake_to_screen = gfx.screen_size() / screen.size();
        let global_render_flags = self.render_flags;
        let slot = self.container_slot(index);
        let container = &mut self.containers[slot];
        container.single_time_use = global_render_flags & TEXT_RENDER_FLAG_ONE_TIME_USE != 0;
        container.aligned_start_x =
            round_to_int(cursor.x * fake_to_screen.x) as f32 / fake_to_screen.x;
        container.aligned_start_y =
            round_to_int(cursor.y * fake_to_screen.y) as f32 / fake_to_screen.y;
        container.x = cursor.x;
        container.y = cursor.y;
        container.flags = cursor.flags;
        container.render_flags = if cursor.line_width <= 0.0 {
            global_render_flags
                | TEXT_RENDER_FLAG_NO_FIRST_CHARACTER_X_BEARING
                | TEXT_RENDER_FLAG_NO_LAST_CHARACTER_ADVANCE
        } else {
            global_render_flags
        };

        self.append_text_container_bytes(gfx, index, cursor, text, length);

        let is_rendered = cursor.flags & TEXTFLAG_RENDER != 0;
        let container = &self.containers[slot];
        if container.character_quads.is_empty()
            && container.selection_quad_container_index == -1
            && is_rendered
        {
            self.free_text_container(index);
            return false;
        }
        if gfx.is_text_buffering_enabled()
            && is_rendered
            && !container.character_quads.is_empty()
            && container.render_flags & TEXT_RENDER_FLAG_NO_AUTOMATIC_QUAD_UPLOAD == 0
        {
            self.upload_text_container(gfx, index);
        }
        let container = &mut self.containers[slot];
        container.line_count = cursor.line_count;
        container.glyph_count = cursor.glyph_count;
        container.char_count = cursor.char_count;
        container.max_lines = cursor.max_lines;
        container.line_width = cursor.line_width;
        true
    }

    /// `AppendTextContainer`: lays out more text into a container,
    /// continuing at the cursor.
    pub fn append_text_container(
        &mut self,
        gfx: &mut Graphics,
        index: &TextContainerIndex,
        cursor: &mut TextCursor,
        text: &str,
        length: Option<usize>,
    ) {
        self.append_text_container_bytes(gfx, index, cursor, text.as_bytes(), c_length(length));
    }

    /// `CreateOrAppendTextContainer`.
    pub fn create_or_append_text_container(
        &mut self,
        gfx: &mut Graphics,
        index: &mut TextContainerIndex,
        cursor: &mut TextCursor,
        text: &str,
        length: Option<usize>,
    ) -> bool {
        if index.valid() {
            self.append_text_container(gfx, index, cursor, text, length);
            true
        } else {
            self.create_text_container(gfx, index, cursor, text, length)
        }
    }

    /// `RecreateTextContainer`: deletes and creates the container.
    pub fn recreate_text_container(
        &mut self,
        gfx: &mut Graphics,
        index: &mut TextContainerIndex,
        cursor: &mut TextCursor,
        text: &str,
        length: Option<usize>,
    ) {
        self.delete_text_container(gfx, index);
        self.create_text_container(gfx, index, cursor, text, length);
    }

    /// `RecreateTextContainerSoft`: replaces the container's text, keeping
    /// its buffers (the quads are re-uploaded by the append).
    pub fn recreate_text_container_soft(
        &mut self,
        gfx: &mut Graphics,
        index: &mut TextContainerIndex,
        cursor: &mut TextCursor,
        text: &str,
        length: Option<usize>,
    ) {
        let slot = self.container_slot(index);
        let container = &mut self.containers[slot];
        container.character_quads.clear();
        container.debug_text.clear();
        self.append_text_container(gfx, index, cursor, text, length);
    }

    /// `DeleteTextContainer`: frees the container and its buffers, and
    /// resets `index`. Does nothing for an invalid index.
    pub fn delete_text_container(&mut self, gfx: &mut Graphics, index: &mut TextContainerIndex) {
        if !index.valid() {
            return;
        }
        let slot = self.container_slot(index);
        let container = &mut self.containers[slot];
        if gfx.is_text_buffering_enabled() {
            gfx.delete_buffer_container(&mut container.quad_buffer_container_index, true);
        }
        gfx.delete_quad_container(&mut container.selection_quad_container_index);
        self.free_text_container(index);
    }

    /// `UploadTextContainer`: uploads the container's quads to a buffer
    /// object (text buffering only).
    pub fn upload_text_container(&mut self, gfx: &mut Graphics, index: &TextContainerIndex) {
        if !gfx.is_text_buffering_enabled() {
            return;
        }
        let slot = self.container_slot(index);
        let container = &mut self.containers[slot];
        let flags = if container.single_time_use {
            BUFFER_OBJECT_CREATE_FLAGS_ONE_TIME_USE_BIT
        } else {
            0
        };
        let buffer_object =
            gfx.create_buffer_object(&quad_bytes(&container.character_quads), flags);
        container.quad_buffer_object_index = buffer_object;
        self.default_text_container_info.vert_buffer_binding_index = buffer_object;
        container.quad_buffer_container_index =
            gfx.create_buffer_container(&self.default_text_container_info);
        gfx.indices_num_required_notify((container.character_quads.len() * 6) as u32);
    }

    /// `RenderTextContainer`: draws the container's text with the colors
    /// multiplied into its own, then its selection and blinking cursor.
    pub fn render_text_container(
        &mut self,
        gfx: &mut Graphics,
        index: &TextContainerIndex,
        text_color: ColorRgba,
        text_outline_color: ColorRgba,
    ) {
        let slot = self.container_slot(index);
        let container = &self.containers[slot];
        let map = &self.glyph_map;

        if !container.character_quads.is_empty() {
            if gfx.is_text_buffering_enabled() {
                gfx.texture_clear();
                gfx.render_text(
                    container.quad_buffer_container_index,
                    container.character_quads.len() as i32,
                    map.texture_dimension() as i32,
                    map.texture(FONT_TEXTURE_FILL).id(),
                    map.texture(FONT_TEXTURE_OUTLINE).id(),
                    text_color,
                    text_outline_color,
                );
            } else {
                let uv_scale = 1.0 / map.texture_dimension() as f32;
                gfx.flush_vertices(false);
                gfx.texture_set(map.texture(FONT_TEXTURE_OUTLINE));
                gfx.quads_begin();
                for quad in &container.character_quads {
                    let c = quad[0].color;
                    gfx.set_color_rgba(
                        c[0] as f32 / 255.0 * text_outline_color.r,
                        c[1] as f32 / 255.0 * text_outline_color.g,
                        c[2] as f32 / 255.0 * text_outline_color.b,
                        c[3] as f32 / 255.0 * text_outline_color.a,
                    );
                    gfx.quads_set_subset(
                        quad[0].u * uv_scale,
                        quad[0].v * uv_scale,
                        quad[2].u * uv_scale,
                        quad[2].v * uv_scale,
                    );
                    let item = QuadItem::new(
                        quad[0].x,
                        quad[0].y,
                        quad[1].x - quad[0].x,
                        quad[2].y - quad[0].y,
                    );
                    gfx.quads_draw_tl(&[item]);
                }
                if text_color.a != 0.0 {
                    gfx.quads_end_keep_vertices();
                    gfx.texture_set(map.texture(FONT_TEXTURE_FILL));
                    for (i, quad) in container.character_quads.iter().enumerate() {
                        let c = quad[0].color;
                        gfx.change_color_of_quad_vertices(
                            i,
                            float_to_u8_c(c[0] as f32 * text_color.r),
                            float_to_u8_c(c[1] as f32 * text_color.g),
                            float_to_u8_c(c[2] as f32 * text_color.b),
                            float_to_u8_c(c[3] as f32 * text_color.a),
                        );
                    }
                    // render non outlined
                    gfx.quads_draw_current_vertices(false);
                } else {
                    gfx.quads_end();
                }
                gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
            }
        }

        if container.selection_quad_container_index != -1 {
            let selection = container.selection_quad_container_index;
            if container.has_selection {
                gfx.texture_clear();
                gfx.set_color(self.selection_color);
                gfx.render_quad_container_ex(
                    selection,
                    if container.has_cursor { 2 } else { 0 },
                    -1,
                    0.0,
                    0.0,
                    1.0,
                    1.0,
                );
                gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
            }

            if container.has_cursor {
                let cur_time = (self.clock)();
                gfx.texture_clear();
                if container.force_cursor_rendering
                    || cur_time - self.cursor_render_time > 500 * NS_PER_MS
                {
                    gfx.set_color(text_outline_color);
                    gfx.render_quad_container_ex(selection, 0, 1, 0.0, 0.0, 1.0, 1.0);
                    gfx.set_color(text_color);
                    gfx.render_quad_container_ex(selection, 1, 1, 0.0, 0.0, 1.0, 1.0);
                }
                if container.force_cursor_rendering {
                    self.cursor_render_time = cur_time - 501 * NS_PER_MS;
                } else if cur_time - self.cursor_render_time > 1000 * NS_PER_MS {
                    self.cursor_render_time = (self.clock)();
                }
                gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
            }
        }
    }

    /// `RenderTextContainer` at an offset: draws the container moved by
    /// (`x`, `y`) (pixel aligned unless `NO_PIXEL_ALIGNMENT`). The
    /// container's bounding box position becomes the applied offset.
    pub fn render_text_container_at(
        &mut self,
        gfx: &mut Graphics,
        index: &TextContainerIndex,
        text_color: ColorRgba,
        text_outline_color: ColorRgba,
        mut x: f32,
        mut y: f32,
    ) {
        let slot = self.container_slot(index);
        let screen = gfx.screen();
        let container = &mut self.containers[slot];
        if container.render_flags & TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT == 0 {
            let fake_to_screen = gfx.screen_size() / screen.size();
            let aligned_x =
                round_to_int((container.x + x) * fake_to_screen.x) as f32 / fake_to_screen.x;
            let aligned_y =
                round_to_int((container.y + y) * fake_to_screen.y) as f32 / fake_to_screen.y;
            x = aligned_x - container.aligned_start_x;
            y = aligned_y - container.aligned_start_y;
        }
        container.bounding_box.x = x;
        container.bounding_box.y = y;

        gfx.map_screen(screen.moved(Vec2::new(-x, -y)));
        self.render_text_container(gfx, index, text_color, text_outline_color);
        gfx.map_screen(screen);
    }

    /// `GetBoundingBoxTextContainer`.
    pub fn bounding_box_text_container(&mut self, index: &TextContainerIndex) -> TextBoundingBox {
        let slot = self.container_slot(index);
        self.containers[slot].bounding_box
    }

    // ---- layout ----------------------------------------------------------

    /// `AppendTextContainer`'s layout: line breaking, glyph quads,
    /// selection and cursor.
    fn append_text_container_bytes(
        &mut self,
        gfx: &mut Graphics,
        index: &TextContainerIndex,
        cursor: &mut TextCursor,
        text: &[u8],
        length: i32,
    ) {
        let slot = self.container_slot(index);
        c_append(&mut self.containers[slot].debug_text, text, DEBUG_TEXT_SIZE);

        let screen = gfx.screen();
        let fake_to_screen = gfx.screen_size() / screen.size();
        let cursor_x = round_to_int(cursor.x * fake_to_screen.x) as f32 / fake_to_screen.x;
        let cursor_y = round_to_int(cursor.y * fake_to_screen.y) as f32 / fake_to_screen.y;
        let actual_size = round_truncate(cursor.font_size * fake_to_screen.y);
        cursor.aligned_font_size = actual_size as f32 / fake_to_screen.y;
        cursor.aligned_line_spacing =
            round_truncate(cursor.line_spacing * fake_to_screen.y) as f32 / fake_to_screen.y;

        let text_length = c_len(text) as i32;
        let length = if length < 0 {
            text_length
        } else {
            length.min(text_length)
        };
        let end = length as usize;

        let render_flags = self.containers[slot].render_flags;
        let pixel_aligned = render_flags & TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT == 0;
        let (draw_x, draw_y) = if pixel_aligned {
            (cursor_x, cursor_y)
        } else {
            (cursor.x, cursor.y)
        };
        let mut line = LineState {
            draw_x,
            draw_y,
            last_sel_x: draw_x,
            last_sel_width: 0.0,
            line_count: cursor.line_count,
        };

        let is_rendered = cursor.flags & TEXTFLAG_RENDER != 0;

        let cursor_inner_width = (screen.width() / gfx.screen_width() as f32) * 2.0;
        let cursor_outer_width = cursor_inner_width * 2.0;
        let cursor_outer_inner_diff = (cursor_outer_width - cursor_inner_width) / 2.0;

        let mut selection_quads: Vec<QuadItem> = Vec::new();
        let mut selection_quad_line = -1;
        let mut sel = Selection {
            start_char: -1,
            end_char: -1,
            ..Selection::default()
        };

        let hit = HitTest {
            aligned_font_size: cursor.aligned_font_size,
            aligned_line_spacing: cursor.aligned_line_spacing,
            cursor_x: cursor.x,
            pixel_aligned,
            fake_to_screen_y: fake_to_screen.y,
        };

        // `StartNewLine`: whether a line was started
        let start_new_line = |line: &mut LineState, cursor: &TextCursor| {
            if cursor.max_lines > 0 && line.line_count >= cursor.max_lines {
                return false;
            }
            line.draw_x = cursor.start_x;
            line.draw_y += cursor.aligned_font_size + cursor.aligned_line_spacing;
            if pixel_aligned {
                line.draw_x =
                    round_to_int(line.draw_x * fake_to_screen.x) as f32 / fake_to_screen.x; // realign
                line.draw_y =
                    round_to_int(line.draw_y * fake_to_screen.y) as f32 / fake_to_screen.y;
            }
            line.last_sel_x = line.draw_x;
            line.last_sel_width = 0.0;
            line.line_count += 1;
            true
        };

        if cursor.calculate_selection_mode != SelectionMode::None
            || cursor.cursor_mode != CursorMode::None
        {
            if is_rendered {
                gfx.quad_container_reset(self.containers[slot].selection_quad_container_index);
            }
            // in calculate mode, also calculate the cursor
            if cursor.cursor_mode == CursorMode::Calculate {
                cursor.cursor_character = -1;
            }
        }

        let mut cursor_quads = [QuadItem::default(); 2];
        let mut has_cursor = false;

        let mut last_glyph: Option<Glyph> = None;
        let mut got_new_line_last = false;
        let mut color_option = 0usize;

        let mut quads = std::mem::take(&mut self.containers[slot].character_quads);

        // Positions are byte offsets into `text`. The original moves its
        // pointers to a "…" literal once the ellipsis is placed; that is the
        // `*_at_ellipsis` state.
        let mut current = 0usize;
        let mut current_at_ellipsis = false;
        let mut prev_batch_end: Option<usize> = None;
        let mut ellipsis_glyph: Option<Glyph> = None;
        // Only text that does not fit as a whole is ellipsized; the ellipsis
        // glyph and the width of the whole text are determined once needed.
        let mut ellipsis_glyph_resolved = false;
        let mut ellipsis_fit_resolved = false;

        while current < end && !current_at_ellipsis {
            let mut new_line = false;
            let mut batch_end = end;
            if cursor.line_width > 0.0
                && cursor.flags & TEXTFLAG_STOP_AT_END == 0
                && cursor.flags & TEXTFLAG_ELLIPSIS_AT_END == 0
            {
                let rest = &text[current..];
                let mut word_len = word_length(rest).min((end - current) as i32);
                let mut compare = cursor.clone();
                compare.calculate_selection_mode = SelectionMode::None;
                compare.cursor_mode = CursorMode::None;
                compare.x = line.draw_x;
                compare.y = line.draw_y;
                compare.flags &= !TEXTFLAG_RENDER;
                compare.flags |= TEXTFLAG_DISALLOW_NEWLINE;
                compare.line_width = -1.0;
                self.text_ex_bytes(gfx, &mut compare, rest, word_len);

                if compare.x - line.draw_x > cursor.line_width {
                    // the word can't be fitted in one line, cut it
                    let mut cutter = cursor.clone();
                    cutter.calculate_selection_mode = SelectionMode::None;
                    cutter.cursor_mode = CursorMode::None;
                    cutter.glyph_count = 0;
                    cutter.char_count = 0;
                    cutter.x = line.draw_x;
                    cutter.y = line.draw_y;
                    cutter.flags &= !TEXTFLAG_RENDER;
                    cutter.flags |= TEXTFLAG_STOP_AT_END | TEXTFLAG_DISALLOW_NEWLINE;
                    self.text_ex_bytes(gfx, &mut cutter, rest, word_len);
                    // rewind once to skip the last character that did not fit
                    word_len = utf8_rewind(rest, cutter.char_count);
                    new_line = true;
                    // if we can't place 3 chars of the word on this line, take the next
                    if cutter.glyph_count <= 3 && !got_new_line_last {
                        word_len = 0;
                    }
                } else if compare.x - cursor.start_x > cursor.line_width && !got_new_line_last {
                    new_line = true;
                    word_len = 0;
                }
                batch_end = current + word_len as usize;
            }

            let mut tmp = current;
            let mut tmp_at_ellipsis = false;
            let mut next_character = utf8_decode(text, &mut tmp);

            while current < batch_end && !current_at_ellipsis {
                let prev_char_count = cursor.char_count;
                // Moving onto the "…" literal subtracts unrelated pointers in
                // the original (UB, an address-dependent count); it counts
                // nothing here.
                if !tmp_at_ellipsis {
                    cursor.char_count = cursor.char_count.wrapping_add((tmp - current) as i32);
                }
                current = tmp;
                current_at_ellipsis = tmp_at_ellipsis;
                let mut character = next_character;
                next_character = if tmp_at_ellipsis {
                    ELLIPSIS
                } else {
                    utf8_decode(text, &mut tmp)
                };

                if character == '\n' as i32 {
                    if cursor.flags & TEXTFLAG_DISALLOW_NEWLINE == 0 {
                        if start_new_line(&mut line, cursor) {
                            // count the newline as a decoded character, so that
                            // glyph_count stays in sync with selection offsets
                            cursor.glyph_count += 1;
                            last_glyph = None;
                            continue;
                        }
                        current = end;
                        current_at_ellipsis = false;
                        cursor.truncated = true;
                        break;
                    }
                    character = ' ' as i32;
                }

                if let Some(glyph) = self.glyph_map.get_glyph(gfx, character, actual_size) {
                    let afs = cursor.aligned_font_size;
                    let scale = 1.0 / glyph.font_size as f32;

                    let apply_bearing_x = !((render_flags & TEXT_RENDER_FLAG_NO_X_BEARING != 0)
                        || (cursor.glyph_count == 0
                            && render_flags & TEXT_RENDER_FLAG_NO_FIRST_CHARACTER_X_BEARING != 0));
                    let advance = glyph_advance(&glyph, render_flags, apply_bearing_x, scale, afs);

                    let out_line_real_diff = (glyph.width - glyph.char_width) * scale * afs;

                    let mut char_kerning = 0.0;
                    if render_flags & TEXT_RENDER_FLAG_KERNING != 0 {
                        char_kerning = self.glyph_map.kerning(last_glyph.as_ref(), Some(&glyph)).x
                            * scale
                            * afs;
                    }
                    last_glyph = Some(glyph);

                    if cursor.flags & TEXTFLAG_ELLIPSIS_AT_END != 0
                        && cursor.line_width > 0.0
                        && current < batch_end
                        && !current_at_ellipsis
                    {
                        if !ellipsis_glyph_resolved {
                            ellipsis_glyph_resolved = true;
                            ellipsis_glyph = self.glyph_map.get_glyph(gfx, ELLIPSIS, actual_size);
                            if ellipsis_glyph.is_none() {
                                // no ellipsis char in font, just stop at end instead
                                cursor.flags &= !TEXTFLAG_ELLIPSIS_AT_END;
                                cursor.flags |= TEXTFLAG_STOP_AT_END;
                            }
                        }
                        if let Some(ellipsis) = ellipsis_glyph {
                            let advance_ellipsis =
                                glyph_advance(&ellipsis, render_flags, apply_bearing_x, scale, afs);
                            let mut char_kerning_ellipsis = 0.0;
                            if render_flags & TEXT_RENDER_FLAG_KERNING != 0 {
                                char_kerning_ellipsis =
                                    self.glyph_map.kerning(Some(&glyph), Some(&ellipsis)).x
                                        * scale
                                        * afs;
                            }
                            if line.draw_x
                                + char_kerning
                                + advance
                                + char_kerning_ellipsis
                                + advance_ellipsis
                                - cursor.start_x
                                > cursor.line_width
                            {
                                if !ellipsis_fit_resolved {
                                    ellipsis_fit_resolved = true;
                                    if cursor.line_width
                                        >= self
                                            .text_size_bytes(
                                                gfx,
                                                cursor.font_size,
                                                text,
                                                -1,
                                                -1.0,
                                                0,
                                            )
                                            .width
                                    {
                                        ellipsis_glyph = None;
                                    }
                                }
                                if ellipsis_glyph.is_some() {
                                    // we hit the end, only render ellipsis and finish
                                    tmp_at_ellipsis = true;
                                    next_character = ELLIPSIS;
                                    cursor.truncated = true;
                                    continue;
                                }
                            }
                        }
                    }

                    if cursor.line_width > 0.0
                        && cursor.flags & TEXTFLAG_STOP_AT_END != 0
                        && (line.draw_x + char_kerning) + advance - cursor.start_x
                            > cursor.line_width
                    {
                        // we hit the end of the line, no more to render or count
                        current = end;
                        current_at_ellipsis = false;
                        cursor.truncated = true;
                        break;
                    }

                    let bearing_x = (if !apply_bearing_x {
                        0.0
                    } else {
                        glyph.offset_x
                    }) * scale
                        * afs;
                    let mut char_width = glyph.width * scale * afs;

                    let mut bearing_y = if render_flags & TEXT_RENDER_FLAG_NO_Y_BEARING != 0 {
                        0.0
                    } else {
                        glyph.offset_y * scale * afs
                    };
                    let mut char_height = glyph.height * scale * afs;

                    if render_flags & TEXT_RENDER_FLAG_NO_OVERSIZE != 0
                        && char_height + bearing_y > afs
                    {
                        bearing_y = 0.0;
                        let scale_char = (char_height + bearing_y) / afs;
                        char_height = afs;
                        char_width /= scale_char;
                    }

                    let tmp_y = line.draw_y + afs;
                    let char_x = (line.draw_x + char_kerning) + bearing_x;
                    let char_y = tmp_y - bearing_y;

                    // color splits
                    let mut color = self.color;
                    if color_option < cursor.color_splits.len() {
                        let split = cursor.color_splits[color_option];
                        if prev_char_count >= split.char_index
                            && (split.length == -1
                                || prev_char_count < split.char_index.wrapping_add(split.length))
                        {
                            color = split.color;
                        }
                        if split.length != -1
                            && prev_char_count
                                >= split.char_index.wrapping_add(split.length).wrapping_sub(1)
                        {
                            color_option += 1;
                            if color_option < cursor.color_splits.len() {
                                // the original assigns the next split through a
                                // reference to the current list entry
                                cursor.color_splits[color_option - 1] =
                                    cursor.color_splits[color_option];
                                let split = cursor.color_splits[color_option - 1];
                                if prev_char_count >= split.char_index {
                                    color = split.color;
                                }
                            }
                        }
                    }

                    // don't add text that isn't drawn, the color overwrite is used for that
                    if color.a != 0.0 && is_rendered {
                        let rgba = [
                            float_to_u8_c(color.r * 255.0),
                            float_to_u8_c(color.g * 255.0),
                            float_to_u8_c(color.b * 255.0),
                            float_to_u8_c(color.a * 255.0),
                        ];
                        let vertex = |x, y, u, v| QuadVertex {
                            x,
                            y,
                            u,
                            v,
                            color: rgba,
                        };
                        let uv = glyph.uvs;
                        quads.push([
                            vertex(char_x, char_y, uv[0], uv[3]),
                            vertex(char_x + char_width, char_y, uv[2], uv[3]),
                            vertex(char_x + char_width, char_y - char_height, uv[2], uv[1]),
                            vertex(char_x, char_y - char_height, uv[0], uv[1]),
                        ]);
                    }

                    // the full width from the last selection point to the end of this character
                    let sel_width = (char_x
                        + std_max(advance, char_width - out_line_real_diff / 2.0))
                        - (line.last_sel_x + line.last_sel_width);
                    let sel_x = line.last_sel_x + line.last_sel_width;

                    if cursor.cursor_mode == CursorMode::Calculate
                        && cursor.cursor_character == -1
                        && hit.check_inside_char(
                            cursor.glyph_count == 0,
                            cursor.release_mouse,
                            char_x,
                            char_width,
                            tmp_y,
                        )
                    {
                        cursor.cursor_character = cursor.glyph_count;
                    }

                    if cursor.calculate_selection_mode == SelectionMode::Calculate {
                        // selection starts when the mouse is at least on the right half of the character
                        let first = cursor.glyph_count == 0;
                        let gc = cursor.glyph_count;
                        sel.check_start(
                            &hit,
                            first,
                            cursor.press_mouse,
                            Mouse::Press,
                            gc,
                            char_x,
                            char_width,
                            tmp_y,
                        );
                        sel.check_start(
                            &hit,
                            first,
                            cursor.release_mouse,
                            Mouse::Release,
                            gc,
                            char_x,
                            char_width,
                            tmp_y,
                        );
                        sel.check_end(
                            &hit,
                            false,
                            cursor.release_mouse,
                            Mouse::Release,
                            gc,
                            char_x,
                            char_width,
                            tmp_y,
                        );
                        sel.check_end(
                            &hit,
                            false,
                            cursor.press_mouse,
                            Mouse::Press,
                            gc,
                            char_x,
                            char_width,
                            tmp_y,
                        );
                    }
                    if cursor.calculate_selection_mode == SelectionMode::Set {
                        sel.set_at(cursor);
                    }

                    if cursor.cursor_mode != CursorMode::None
                        && cursor.glyph_count == cursor.cursor_character
                    {
                        has_cursor = true;
                        cursor_quads[0] = QuadItem::new(
                            sel_x - cursor_outer_inner_diff,
                            line.draw_y,
                            cursor_outer_width,
                            afs,
                        );
                        cursor_quads[1] = QuadItem::new(
                            sel_x,
                            line.draw_y + cursor_outer_inner_diff,
                            cursor_inner_width,
                            afs - cursor_outer_inner_diff * 2.0,
                        );
                        cursor.cursor_rendered_position = Vec2::new(sel_x, line.draw_y);
                    }

                    cursor.max_character_height =
                        std_max(cursor.max_character_height, char_height + bearing_y);

                    if next_character == 0
                        && render_flags & TEXT_RENDER_FLAG_NO_LAST_CHARACTER_ADVANCE != 0
                        && character != ' ' as i32
                    {
                        line.draw_x += bearing_x + char_kerning + char_width;
                    } else {
                        line.draw_x += advance + char_kerning;
                    }

                    cursor.glyph_count += 1;

                    if sel.started && is_rendered {
                        match selection_quads.last_mut() {
                            Some(last) if selection_quad_line == line.line_count => {
                                last.width += sel_width
                            }
                            _ => {
                                let selection_height = afs + cursor.aligned_line_spacing;
                                let selection_y = line.draw_y
                                    + (1.0 - cursor.selection_height_factor) * selection_height;
                                let scaled_selection_height =
                                    cursor.selection_height_factor * selection_height;
                                selection_quads.push(QuadItem::new(
                                    sel_x,
                                    selection_y,
                                    sel_width,
                                    scaled_selection_height,
                                ));
                                selection_quad_line = line.line_count;
                            }
                        }
                    }

                    line.last_sel_x = sel_x;
                    line.last_sel_width = sel_width;
                }

                cursor.longest_line_width =
                    std_max(cursor.longest_line_width, line.draw_x - cursor.start_x);
            }

            if new_line {
                if prev_batch_end == Some(batch_end) {
                    break;
                }
                prev_batch_end = Some(batch_end);
                if !start_new_line(&mut line, cursor) {
                    break;
                }
                got_new_line_last = true;
            } else {
                got_new_line_last = false;
            }
        }

        let container = &mut self.containers[slot];
        container.character_quads = quads;

        // set up the buffers
        if !container.character_quads.is_empty()
            && is_rendered
            && gfx.is_text_buffering_enabled()
            && container.quad_buffer_object_index != -1
            && container.render_flags & TEXT_RENDER_FLAG_NO_AUTOMATIC_QUAD_UPLOAD == 0
        {
            let flags = if container.single_time_use {
                BUFFER_OBJECT_CREATE_FLAGS_ONE_TIME_USE_BIT
            } else {
                0
            };
            gfx.recreate_buffer_object(
                container.quad_buffer_object_index,
                &quad_bytes(&container.character_quads),
                flags,
            );
            gfx.indices_num_required_notify((container.character_quads.len() * 6) as u32);
        }

        let end_y = line.draw_y + cursor.aligned_font_size;
        if cursor.calculate_selection_mode == SelectionMode::Calculate {
            cursor.selection_start = -1;
            cursor.selection_end = -1;
            if sel.started {
                let gc = cursor.glyph_count;
                sel.check_end(
                    &hit,
                    true,
                    cursor.release_mouse,
                    Mouse::Release,
                    gc,
                    f32::MAX,
                    0.0,
                    end_y,
                );
                sel.check_end(
                    &hit,
                    true,
                    cursor.press_mouse,
                    Mouse::Press,
                    gc,
                    f32::MAX,
                    0.0,
                    end_y,
                );
            }
        } else if cursor.calculate_selection_mode == SelectionMode::Set {
            sel.set_at(cursor);
        }

        if cursor.cursor_mode != CursorMode::None {
            if cursor.cursor_mode == CursorMode::Calculate
                && cursor.cursor_character == -1
                && hit.check_outside_char(true, cursor.release_mouse, f32::MAX, 0.0, end_y)
            {
                cursor.cursor_character = cursor.glyph_count;
            }
            if cursor.glyph_count == cursor.cursor_character {
                has_cursor = true;
                let x = line.last_sel_x + line.last_sel_width;
                cursor_quads[0] = QuadItem::new(
                    x - cursor_outer_inner_diff,
                    line.draw_y,
                    cursor_outer_width,
                    cursor.aligned_font_size,
                );
                cursor_quads[1] = QuadItem::new(
                    x,
                    line.draw_y + cursor_outer_inner_diff,
                    cursor_inner_width,
                    cursor.aligned_font_size - cursor_outer_inner_diff * 2.0,
                );
                cursor.cursor_rendered_position = Vec2::new(x, line.draw_y);
            }
        }

        let has_selection = !selection_quads.is_empty() && sel.used_press && sel.used_release;
        if (has_selection || has_cursor) && is_rendered {
            gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
            if container.selection_quad_container_index == -1 {
                container.selection_quad_container_index = gfx.create_quad_container(false);
            }
            let selection = container.selection_quad_container_index;
            if has_cursor {
                gfx.quad_container_add_quads(selection, &cursor_quads);
            }
            if has_selection {
                gfx.quad_container_add_quads(selection, &selection_quads);
            }
            gfx.quad_container_upload(selection);

            container.has_cursor = has_cursor;
            container.has_selection = has_selection;
            container.force_cursor_rendering = cursor.force_cursor_rendering;

            if has_selection {
                cursor.selection_start = sel.start_char;
                cursor.selection_end = sel.end_char;
            } else {
                cursor.selection_start = -1;
                cursor.selection_end = -1;
            }
        }

        // even if no text is drawn the cursor position is adjusted
        cursor.x = line.draw_x;
        cursor.y = line.draw_y;
        cursor.line_count = line.line_count;

        container.bounding_box = cursor.bounding_box();
    }

    // ---- glyph helpers for other users ------------------------------------

    /// `UploadEntityLayerText`: draws the first `length` bytes of `text`
    /// into `image` at (`x`, `y`), clipped to `tex_sub_width` x
    /// `tex_sub_height` (the entities overlay numbers).
    #[allow(clippy::too_many_arguments)]
    pub fn upload_entity_layer_text(
        &self,
        image: &mut ImageInfo,
        tex_sub_width: i32,
        tex_sub_height: i32,
        text: &str,
        length: usize,
        x: f32,
        y: f32,
        font_size: i32,
    ) {
        self.glyph_map.upload_entity_layer_text(
            image,
            tex_sub_width,
            tex_sub_height,
            text.as_bytes(),
            length,
            x,
            y,
            font_size,
        );
    }

    /// `AdjustFontSize`: the font size at which `text` fits `max_width`
    /// (capped at `max_size` when it is positive).
    pub fn adjust_font_size(
        &self,
        text: &str,
        text_length: usize,
        max_size: i32,
        max_width: i32,
    ) -> i32 {
        let width_of_text = self.calculate_text_width(text, text_length, 0, 100);
        let mut font_size = float_to_int_c(100.0 / (width_of_text as f32 / max_width as f32));
        if max_size > 0 && font_size > max_size {
            font_size = max_size;
        }
        font_size
    }

    /// `GetGlyphOffsetX`: the default face's x bearing of an ASCII
    /// character at `font_size` (`-1` without a default face or on error).
    pub fn glyph_offset_x(&self, font_size: i32, text_character: u8) -> f32 {
        self.glyph_map.glyph_offset_x(font_size, text_character)
    }

    /// `CalculateTextWidth`: the default face's glyph widths (plus one
    /// pixel each) of the first `text_length` bytes, at a pixel size.
    pub fn calculate_text_width(
        &self,
        text: &str,
        text_length: usize,
        font_width: i32,
        font_height: i32,
    ) -> i32 {
        self.glyph_map
            .calculate_text_width(text.as_bytes(), text_length, font_width, font_height)
    }

    // ---- window resize checks ----------------------------------------------

    /// `OnPreWindowResize`.
    ///
    /// # Panics
    /// If a live container's handle was dropped or overwritten (the
    /// container can never be deleted).
    pub fn on_pre_window_resize(&self) {
        for container in &self.containers {
            if container.container_index.valid()
                && Rc::strong_count(&container.container_index.use_count) <= 1
            {
                error!(
                    target: "textrender",
                    "Found non empty text container with index {} with {} quads '{}'",
                    container.quad_buffer_container_index,
                    container.character_quads.len(),
                    String::from_utf8_lossy(c_str(&container.debug_text))
                );
                panic!(
                    "Text container was forgotten by the implementation (the index was overwritten)."
                );
            }
        }
    }

    /// `OnWindowResize`.
    ///
    /// # Panics
    /// If a container still holds a buffer.
    pub fn on_window_resize(&self) {
        let mut has_non_empty_text_container = false;
        for container in &self.containers {
            if container.quad_buffer_container_index != -1 {
                error!(
                    target: "textrender",
                    "Found non empty text container with index {} with {} quads '{}'",
                    container.quad_buffer_container_index,
                    container.character_quads.len(),
                    String::from_utf8_lossy(c_str(&container.debug_text))
                );
                error!(
                    target: "textrender",
                    "The text container index was in use by {} ",
                    Rc::strong_count(&container.container_index.use_count)
                );
                has_non_empty_text_container = true;
            }
        }
        assert!(
            !has_non_empty_text_container,
            "text container was not empty"
        );
    }
}

/// `IStorage::ReadFile(..., TYPE_ALL, ...)`.
fn read_file(storage: &dyn Storage, filename: &str) -> Option<Vec<u8>> {
    let mut file = storage.open_read(filename, STORAGE_TYPE_ALL)?;
    let mut data = Vec::new();
    file.read_to_end(&mut data).ok()?;
    Some(data)
}
