//! `CUIElement` (cached quad and text containers of a widget) and
//! `CCachedText` (`game/client/ui.{h,cpp}`).

use std::cell::RefCell;
use std::rc::Rc;

use renet_graphics::{ColorRgba, Graphics, Vec2};
use renet_text::{
    DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, TextBoundingBox, TextColorSplit,
    TextContainerIndex, TextCursor, TextRender,
};

use crate::color::with_multiplied_alpha;
use crate::rect::UiRect;

/// `CUIElement::SUIElementRect`.
#[derive(Clone, Debug)]
pub struct UiElementRect {
    pub quad_container: i32,
    pub text_container: TextContainerIndex,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub rounding: f32,
    pub corners: i32,
    pub text: String,
    pub read_cursor_glyph_count: i32,
    pub cursor: TextCursor,
    pub text_color: ColorRgba,
    pub text_outline_color: ColorRgba,
    pub quad_color: ColorRgba,
}

impl Default for UiElementRect {
    fn default() -> Self {
        let unset = ColorRgba::new(-1.0, -1.0, -1.0, -1.0);
        UiElementRect {
            quad_container: -1,
            text_container: TextContainerIndex::default(),
            x: -1.0,
            y: -1.0,
            width: -1.0,
            height: -1.0,
            rounding: -1.0,
            corners: -1,
            text: String::new(),
            read_cursor_glyph_count: -1,
            cursor: TextCursor::default(),
            text_color: unset,
            text_outline_color: unset,
            quad_color: unset,
        }
    }
}

impl UiElementRect {
    /// `Reset` (keeps the text container handle's identity, like
    /// `STextContainerIndex::Reset`).
    pub fn reset(&mut self) {
        let mut text_container = std::mem::take(&mut self.text_container);
        text_container.reset();
        *self = UiElementRect {
            text_container,
            ..UiElementRect::default()
        };
    }

    /// `Draw`: draws `rect` from a cached rounded-rect quad container,
    /// rebuilt when the size or color changes.
    pub fn draw(
        &mut self,
        gfx: &mut Graphics,
        rect: &UiRect,
        color: ColorRgba,
        corners: i32,
        rounding: f32,
    ) {
        let mut needs_recreate = false;
        if self.quad_container == -1
            || self.width != rect.w
            || self.height != rect.h
            || self.quad_color != color
        {
            gfx.delete_quad_container(&mut self.quad_container);
            needs_recreate = true;
        }
        self.x = rect.x;
        self.y = rect.y;
        if needs_recreate {
            self.width = rect.w;
            self.height = rect.h;
            self.quad_color = color;

            gfx.set_color(color);
            self.quad_container =
                gfx.create_rect_quad_container(0.0, 0.0, rect.w, rect.h, rounding, corners);
            gfx.set_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
        }

        gfx.texture_clear();
        gfx.render_quad_container_ex(self.quad_container, 0, -1, self.x, self.y, 1.0, 1.0);
    }
}

pub(crate) struct UiElementData {
    pub(crate) rects: Vec<UiElementRect>,
}

/// `CUIElement`: a widget's cached rects. Cloning shares the element; the
/// [`crate::Ui`] that registered it resets its containers on window resize.
#[derive(Clone)]
pub struct UiElement(pub(crate) Rc<RefCell<UiElementData>>);

impl Default for UiElement {
    fn default() -> Self {
        Self::new()
    }
}

impl UiElement {
    /// An element without rects that no UI knows yet (register it with
    /// [`crate::Ui::add_ui_element`]).
    pub fn new() -> Self {
        UiElement(Rc::new(RefCell::new(UiElementData { rects: Vec::new() })))
    }

    /// `InitRects`.
    ///
    /// # Panics
    /// If the rects were initialized before.
    pub fn init_rects(&self, requested_rect_count: usize) {
        let mut d = self.0.borrow_mut();
        assert!(
            d.rects.is_empty(),
            "UI rects can only be initialized once, create another ui element instead."
        );
        d.rects
            .resize_with(requested_rect_count, UiElementRect::default);
    }

    /// `AreRectsInit`.
    pub fn are_rects_init(&self) -> bool {
        !self.0.borrow().rects.is_empty()
    }

    /// `Rect(Index)`: runs `f` on the rect.
    pub fn with_rect<R>(&self, index: usize, f: impl FnOnce(&mut UiElementRect) -> R) -> R {
        f(&mut self.0.borrow_mut().rects[index])
    }

    pub fn rect_count(&self) -> usize {
        self.0.borrow().rects.len()
    }
}

/// `CCachedText`: text whose container is kept across frames and only
/// rebuilt when the text or layout changes. Release it with
/// [`CachedText::reset`] before the text renderer drops its containers.
#[derive(Debug)]
pub struct CachedText {
    text_container: TextContainerIndex,
    text: String,
    font_size: f32,
    line_width: f32,
    cursor_flags: i32,
    has_color_splits: bool,
    bounding_box: TextBoundingBox,
    max_character_height: f32,
    aligned_font_size: f32,
}

impl Default for CachedText {
    fn default() -> Self {
        CachedText {
            text_container: TextContainerIndex::default(),
            text: String::new(),
            font_size: -1.0,
            line_width: -1.0,
            cursor_flags: 0,
            has_color_splits: false,
            bounding_box: TextBoundingBox {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            },
            max_character_height: 0.0,
            aligned_font_size: 0.0,
        }
    }
}

impl CachedText {
    pub fn new() -> Self {
        Self::default()
    }

    /// `Update`.
    pub fn update(
        &mut self,
        gfx: &mut Graphics,
        text_render: &mut TextRender,
        text: &str,
        font_size: f32,
        line_width: f32,
        cursor_flags: i32,
    ) {
        self.update_with_splits(
            gfx,
            text_render,
            text,
            font_size,
            line_width,
            cursor_flags,
            &[],
            false,
        );
    }

    /// Updates cached text with optional per-character color splits.
    #[allow(clippy::too_many_arguments)]
    pub fn update_with_splits(
        &mut self,
        gfx: &mut Graphics,
        text_render: &mut TextRender,
        text: &str,
        font_size: f32,
        line_width: f32,
        cursor_flags: i32,
        color_splits: &[TextColorSplit],
        force_refresh: bool,
    ) {
        let want_splits = !color_splits.is_empty();
        if !force_refresh
            && self.font_size == font_size
            && self.line_width == line_width
            && self.cursor_flags == cursor_flags
            && self.text == text
            && self.has_color_splits == want_splits
        {
            return;
        }

        let reuse = self.text_container.valid()
            && self.line_width == line_width
            && self.cursor_flags == cursor_flags;

        self.text = text.to_owned();
        self.font_size = font_size;
        self.line_width = line_width;
        self.cursor_flags = cursor_flags;
        self.has_color_splits = want_splits;

        let mut cursor = TextCursor {
            font_size,
            line_width,
            flags: cursor_flags,
            color_splits: color_splits.to_vec(),
            ..TextCursor::default()
        };

        let old_color = text_render.text_color();
        text_render.set_text_color(DEFAULT_TEXT_COLOR);
        if reuse {
            text_render.recreate_text_container_soft(
                gfx,
                &mut self.text_container,
                &mut cursor,
                &self.text,
                None,
            );
        } else {
            text_render.recreate_text_container(
                gfx,
                &mut self.text_container,
                &mut cursor,
                &self.text,
                None,
            );
        }
        text_render.set_text_color(old_color);

        self.bounding_box = cursor.bounding_box();
        self.max_character_height = cursor.max_character_height;
        self.aligned_font_size = cursor.aligned_font_size;
    }

    /// `Render`.
    pub fn render(
        &self,
        gfx: &mut Graphics,
        text_render: &mut TextRender,
        pos: Vec2,
        color: ColorRgba,
    ) {
        if !self.text_container.valid() {
            return;
        }
        text_render.render_text_container_at(
            gfx,
            &self.text_container,
            color,
            with_multiplied_alpha(DEFAULT_TEXT_OUTLINE_COLOR, color.a),
            pos.x,
            pos.y,
        );
    }

    /// `Reset`.
    pub fn reset(&mut self, gfx: &mut Graphics, text_render: &mut TextRender) {
        text_render.delete_text_container(gfx, &mut self.text_container);
        self.text.clear();
        self.font_size = -1.0;
        self.line_width = -1.0;
        self.cursor_flags = 0;
        self.has_color_splits = false;
        self.bounding_box = TextBoundingBox {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
        self.max_character_height = 0.0;
    }

    pub fn width(&self) -> f32 {
        self.bounding_box.w
    }
    pub fn max_character_height(&self) -> f32 {
        self.max_character_height
    }
    pub fn aligned_font_size(&self) -> f32 {
        self.aligned_font_size
    }
}
