//! [`renet_client::GraphCanvas`] over the graphics frontend and the text
//! renderer: where `CGraph::Render` draws.

use renet_client::GraphCanvas;
use renet_console::ColorRGBA;
use renet_graphics::{ColorRgba, Graphics, LineItem, LineItemBatch, QuadItem};
use renet_text::TextRender;

fn rgba(c: ColorRGBA) -> ColorRgba {
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

/// `pGraphics` and `pTextRender` of `CGraph::Render`.
pub struct GfxCanvas<'a> {
    pub gfx: &'a mut Graphics,
    pub text: &'a mut TextRender,
    batch: Box<LineItemBatch>,
}

impl<'a> GfxCanvas<'a> {
    pub fn new(gfx: &'a mut Graphics, text: &'a mut TextRender) -> Self {
        GfxCanvas {
            gfx,
            text,
            batch: Box::default(),
        }
    }
}

impl GraphCanvas for GfxCanvas<'_> {
    fn texture_clear(&mut self) {
        self.gfx.texture_clear();
    }
    fn quads_begin(&mut self) {
        self.gfx.quads_begin();
    }
    fn quads_end(&mut self) {
        self.gfx.quads_end();
    }
    fn set_color(&mut self, color: ColorRGBA) {
        self.gfx.set_color(rgba(color));
    }
    fn set_color2(&mut self, top: ColorRGBA, bottom: ColorRGBA) {
        self.gfx.set_color2(rgba(top), rgba(bottom));
    }
    fn quads_draw_tl(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.gfx.quads_draw_tl(&[QuadItem::new(x, y, w, h)]);
    }
    fn lines_begin(&mut self) {
        self.gfx.lines_begin();
    }
    fn lines_end(&mut self) {
        self.gfx.lines_end();
    }
    fn lines_draw(&mut self, lines: &[[f32; 4]]) {
        let items: Vec<LineItem> = lines
            .iter()
            .map(|l| LineItem {
                x0: l[0],
                y0: l[1],
                x1: l[2],
                y1: l[3],
            })
            .collect();
        self.gfx.lines_draw(&items);
    }
    fn lines_batch_begin(&mut self) {
        self.gfx.lines_batch_begin(&mut self.batch);
    }
    fn lines_batch_end(&mut self) {
        self.gfx.lines_batch_end(&mut self.batch);
    }
    fn lines_batch_draw(&mut self, line: [f32; 4]) {
        self.gfx.lines_batch_draw(
            &mut self.batch,
            &[LineItem {
                x0: line[0],
                y0: line[1],
                x1: line[2],
                y1: line[3],
            }],
        );
    }
    fn text(&mut self, x: f32, y: f32, size: f32, text: &str) {
        self.text.text(self.gfx, x, y, size, text, -1.0);
    }
    fn text_width(&mut self, size: f32, text: &str) -> f32 {
        self.text.text_width(self.gfx, size, text, None, -1.0, 0)
    }
}
