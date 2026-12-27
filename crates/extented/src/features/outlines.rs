//! Tile outline precomputation and rendering (`re_outline*`).

use renet_graphics::{ColorRgba, Graphics, QuadItem};
use renet_map::collision::Collision;
use renet_map::mapitems::{
    TILE_DEATH, TILE_DFREEZE, TILE_DUNFREEZE, TILE_FREEZE, TILE_LFREEZE, TILE_LUNFREEZE,
    TILE_NOHOOK, TILE_SOLID, TILE_UNFREEZE,
};
use renet_ui::color::{ColorHsla, hsl_to_rgb};

use crate::config::ExtentedConfig;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum OutlineTileKind {
    #[default]
    None = 0,
    Unfreeze = 1,
    Freeze = 2,
    Tele = 3,
    Kill = 4,
    Solid = 5,
}

/// Precomputed tile priority grid for the currently loaded map.
#[derive(Clone, Debug, Default)]
pub struct OutlineMapGrid {
    width: i32,
    height: i32,
    cells: Vec<OutlineTileKind>,
}

impl OutlineMapGrid {
    pub fn clear(&mut self) {
        self.width = 0;
        self.height = 0;
        self.cells.clear();
    }

    pub fn from_collision(collision: &Collision) -> Self {
        let width = collision.width();
        let height = collision.height();
        if width <= 0 || height <= 0 {
            return Self::default();
        }
        let len = (width as usize).saturating_mul(height as usize);
        let mut cells = vec![OutlineTileKind::None; len];

        if let Some(tele) = collision.tele_layer() {
            for (dst, tile) in cells.iter_mut().zip(tele.iter()) {
                if tile.number != 0 && tile.type_ != 0 {
                    *dst = OutlineTileKind::Tele;
                }
            }
        }
        if let Some(game) = collision.game_layer() {
            apply_tile_layer(&mut cells, game);
        }
        if let Some(front) = collision.front_layer() {
            apply_tile_layer(&mut cells, front);
        }

        Self {
            width,
            height,
            cells,
        }
    }

    pub fn dimensions(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    pub fn get(&self, x: i32, y: i32) -> OutlineTileKind {
        if self.width <= 0 || self.height <= 0 {
            return OutlineTileKind::None;
        }
        let cx = x.clamp(0, self.width - 1) as usize;
        let cy = y.clamp(0, self.height - 1) as usize;
        self.cells[cy * self.width as usize + cx]
    }
}

fn classify_tile(index: u8) -> OutlineTileKind {
    match index as i32 {
        TILE_SOLID | TILE_NOHOOK => OutlineTileKind::Solid,
        TILE_FREEZE | TILE_DFREEZE | TILE_LFREEZE => OutlineTileKind::Freeze,
        TILE_UNFREEZE | TILE_DUNFREEZE | TILE_LUNFREEZE => OutlineTileKind::Unfreeze,
        TILE_DEATH => OutlineTileKind::Kill,
        _ => OutlineTileKind::None,
    }
}

fn apply_tile_layer(cells: &mut [OutlineTileKind], layer: &[renet_map::mapitems::Tile]) {
    for (dst, tile) in cells.iter_mut().zip(layer.iter()) {
        let kind = classify_tile(tile.index);
        if kind != OutlineTileKind::None {
            *dst = kind;
        }
    }
}

pub fn unpack_hsla_alpha_color(packed: u32) -> ColorRgba {
    let a = ((packed >> 24) & 0xFF) as f32 / 255.0;
    let h = ((packed >> 16) & 0xFF) as f32 / 255.0;
    let s = ((packed >> 8) & 0xFF) as f32 / 255.0;
    let l = (packed & 0xFF) as f32 / 255.0;
    hsl_to_rgb(ColorHsla::new(h, s, l, a))
}

/// Renders tile outlines over the visible world screen area.
pub fn render_tile_outlines(
    gfx: &mut Graphics,
    grid: &OutlineMapGrid,
    cfg: &ExtentedConfig,
    overlay_entities: bool,
) {
    if grid.width <= 0 || grid.height <= 0 || cfg.outline == 0 {
        return;
    }
    if cfg.outline_entities != 0 && !overlay_entities {
        return;
    }

    let scale = 32.0f32;
    let screen = gfx.screen();
    let mut start_x = (screen.top_left.x / scale) as i32 - 1;
    let mut start_y = (screen.top_left.y / scale) as i32 - 1;
    let mut end_x = (screen.bottom_right.x / scale) as i32 + 1;
    let mut end_y = (screen.bottom_right.y / scale) as i32 + 1;

    let max_scale = 12.0;
    let max_tiles_x = (screen.width() / max_scale) as i32;
    let max_tiles_y = (screen.height() / max_scale) as i32;
    if end_x - start_x > max_tiles_x {
        let edge = (end_x - start_x) - max_tiles_x;
        start_x += edge / 2;
        end_x -= edge / 2;
    }
    if end_y - start_y > max_tiles_y {
        let edge = (end_y - start_y) - max_tiles_y;
        start_y += edge / 2;
        end_y -= edge / 2;
    }

    gfx.texture_clear();
    gfx.quads_begin();

    let mut quads = [QuadItem::new(0.0, 0.0, 0.0, 0.0); 8];
    for y in start_y..end_y {
        for x in start_x..end_x {
            let kind = grid.get(x, y);
            let Some((width, color)) = outline_style_for(kind, cfg) else {
                continue;
            };
            let n = [
                grid.get(x - 1, y - 1) >= kind,
                grid.get(x, y - 1) >= kind,
                grid.get(x + 1, y - 1) >= kind,
                grid.get(x - 1, y) >= kind,
                grid.get(x + 1, y) >= kind,
                grid.get(x - 1, y + 1) >= kind,
                grid.get(x, y + 1) >= kind,
                grid.get(x + 1, y + 1) >= kind,
            ];
            let count = build_tile_outline_quads(x as f32 * scale, y as f32 * scale, scale, width, n, &mut quads);
            if count > 0 {
                gfx.set_color(color);
                gfx.quads_draw_tl(&quads[..count]);
            }
        }
    }

    gfx.quads_end();
}

fn outline_style_for(kind: OutlineTileKind, cfg: &ExtentedConfig) -> Option<(f32, ColorRgba)> {
    let (enabled, width, packed) = match kind {
        OutlineTileKind::None => return None,
        OutlineTileKind::Solid => (cfg.outline_solid, cfg.outline_width_solid, cfg.outline_color_solid),
        OutlineTileKind::Freeze => (cfg.outline_freeze, cfg.outline_width_freeze, cfg.outline_color_freeze),
        OutlineTileKind::Unfreeze => (cfg.outline_unfreeze, cfg.outline_width_unfreeze, cfg.outline_color_unfreeze),
        OutlineTileKind::Kill => (cfg.outline_kill, cfg.outline_width_kill, cfg.outline_color_kill),
        OutlineTileKind::Tele => (cfg.outline_tele, cfg.outline_width_tele, cfg.outline_color_tele),
    };
    if enabled == 0 || width <= 0 {
        return None;
    }
    Some((width as f32, unpack_hsla_alpha_color(packed)))
}

fn build_tile_outline_quads(
    tx: f32,
    ty: f32,
    scale: f32,
    w: f32,
    n: [bool; 8],
    out: &mut [QuadItem; 8],
) -> usize {
    let mut count = 0;
    let mut push = |x: f32, y: f32, qw: f32, qh: f32| {
        out[count] = QuadItem::new(x, y, qw, qh);
        count += 1;
    };

    // outer corners where diagonal neighbor is open
    if !n[0] && n[1] && n[3] {
        push(tx, ty, w, w);
    }
    if !n[2] && n[1] && n[4] {
        push(tx + scale - w, ty, w, w);
    }
    if !n[5] && n[3] && n[6] {
        push(tx, ty + scale - w, w, w);
    }
    if !n[7] && n[6] && n[4] {
        push(tx + scale - w, ty + scale - w, w, w);
    }

    if !n[1] {
        push(tx, ty, scale, w);
    }
    if !n[6] {
        push(tx, ty + scale - w, scale, w);
    }
    if !n[3] {
        push_vertical_edge(tx, ty, scale, w, n[1], n[6], &mut push);
    }
    if !n[4] {
        push_vertical_edge(tx + scale - w, ty, scale, w, n[1], n[6], &mut push);
    }
    count
}

fn push_vertical_edge(
    x: f32,
    ty: f32,
    scale: f32,
    w: f32,
    has_top: bool,
    has_bottom: bool,
    push: &mut impl FnMut(f32, f32, f32, f32),
) {
    match (has_top, has_bottom) {
        (true, true) => push(x, ty, w, scale),
        (false, true) => push(x, ty + w, w, scale - w),
        (true, false) => push(x, ty, w, scale - w),
        (false, false) => push(x, ty + w, w, scale - w * 2.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_quads_cover_isolated_tile_edges() {
        let mut quads = [QuadItem::new(0.0, 0.0, 0.0, 0.0); 8];
        let count = build_tile_outline_quads(0.0, 0.0, 32.0, 2.0, [false; 8], &mut quads);
        assert_eq!(count, 4);
    }

    #[test]
    fn outline_quads_emit_corner_pixels_only_for_inner_corner() {
        let mut quads = [QuadItem::new(0.0, 0.0, 0.0, 0.0); 8];
        let mut neighbors = [true; 8];
        neighbors[0] = false;
        let count = build_tile_outline_quads(32.0, 64.0, 32.0, 2.0, neighbors, &mut quads);
        assert_eq!(count, 1);
    }
}
