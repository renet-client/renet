//! Port of DDNet's client text rendering: `engine/textrender.h` and
//! `engine/client/text.cpp`.
//!
//! [`TextRender`] (`CTextRender`) loads the fonts named by
//! `fonts/index.json`, rasterizes glyphs with FreeType into a growing glyph
//! atlas (a fill and an outline texture), lays text out with a
//! [`TextCursor`] (line breaking, stop/ellipsis at the line end, color
//! splits, selection and cursor) into text containers, and renders them
//! through [`renet_graphics::Graphics`]: with the backend's text buffering
//! as one `RenderText` command, otherwise as textured quads.
//!
//! See `docs/porting/text.md`.

mod atlas;
mod cursor;
mod font_index;
mod glyph_map;
mod render;
mod util;

pub use cursor::*;
pub use render::{
    Clock, DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, DEFAULT_TEXT_SELECTION_COLOR, InitError,
    TextRender,
};
