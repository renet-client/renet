//! `game/map/render_map.{h,cpp}` (`CRenderMap`): immediate mode map
//! rendering (tile maps, entity overlays, quads), the tune color mapper and
//! the debug clip outline.
//!
//! The envelope evaluation of the same files is in [`crate::envelope`].

use renet_graphics::{ColorRgba, FreeformItem, Graphics, LineItem, QuadItem};
use renet_map::mapitems::*;
use renet_map::math::fx2f;
use renet_protocol::data::SPRITE_SPEEDUP_ARROW;
use renet_text::{DEFAULT_TEXT_COLOR, TextRender};

use crate::color::{hsla_to_rgba, multiply, multiply_f};
use crate::config::RenderConfig;
use crate::interfaces::EnvelopeEval;

/// `pi` (a `float`).
pub(crate) const PI: f32 = std::f32::consts::PI;
/// `normalized_golden_angle`.
const NORMALIZED_GOLDEN_ANGLE: f32 = 137.50776 / 360.0;

/// `LAYERRENDERFLAG_OPAQUE`.
pub const LAYERRENDERFLAG_OPAQUE: i32 = 1;
/// `LAYERRENDERFLAG_TRANSPARENT`.
pub const LAYERRENDERFLAG_TRANSPARENT: i32 = 2;
/// `TILERENDERFLAG_EXTEND`.
pub const TILERENDERFLAG_EXTEND: i32 = 4;
/// `OVERLAYRENDERFLAG_TEXT`.
pub const OVERLAYRENDERFLAG_TEXT: i32 = 1;
/// `OVERLAYRENDERFLAG_EDITOR`.
pub const OVERLAYRENDERFLAG_EDITOR: i32 = 2;

/// `CRenderMap`: the map render methods over the graphics frontend, the
/// text renderer and the client config they read.
pub struct RenderMap<'a> {
    pub graphics: &'a mut Graphics,
    pub text: &'a mut TextRender,
    pub config: &'a RenderConfig,
}

/// `CTuneColorMapper`: gives tune zone numbers colour indices in order of
/// first use, and colours spread by the golden angle.
#[derive(Clone, Debug)]
pub struct TuneColorMapper {
    tune_number_to_color_index: [u8; 255],
    next_tune_number_index: u8,
}

impl Default for TuneColorMapper {
    fn default() -> Self {
        TuneColorMapper {
            tune_number_to_color_index: [0; 255],
            next_tune_number_index: 0,
        }
    }
}

impl TuneColorMapper {
    /// `CTuneColorMapper()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// `TuneNumberToColorIndex`.
    pub fn tune_number_to_color_index(&mut self, tune_number: u8) -> u8 {
        if tune_number == 0 {
            return 0;
        }
        let index = &mut self.tune_number_to_color_index[usize::from(tune_number - 1)];
        if *index == 0 {
            *index = self.next_tune_number_index.wrapping_add(1);
            self.next_tune_number_index = self.next_tune_number_index.wrapping_add(1);
        }
        *index
    }

    /// `TuneColorIndexToColor`.
    pub fn tune_color_index_to_color(&self, tune_color_index: u8) -> ColorRgba {
        if tune_color_index == 0 {
            return ColorRgba::new(1.0, 1.0, 1.0, 1.0);
        }
        let hue = ((i32::from(tune_color_index) - 1) as f32 * NORMALIZED_GOLDEN_ANGLE) % 1.0;
        hsla_to_rgba(hue, 0.75, 0.5, 1.0)
    }

    /// `Reset`.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// The texture coordinates of tile `index` in a 1024px 16x16 tileset (or the
/// whole layer of a texture array).
fn tile_tex_coords(gfx: &Graphics, index: u8, nudge: f32, frac: f32) -> [f32; 8] {
    const TEX_SIZE: f32 = 1024.0;
    let tx = i32::from(index) % 16;
    let ty = i32::from(index) / 16;
    let px0 = tx * (1024 / 16);
    let py0 = ty * (1024 / 16);
    let px1 = px0 + (1024 / 16) - 1;
    let py1 = py0 + (1024 / 16) - 1;

    let mut c = [
        nudge + px0 as f32 / TEX_SIZE + frac,
        nudge + py0 as f32 / TEX_SIZE + frac,
        nudge + px1 as f32 / TEX_SIZE - frac,
        nudge + py0 as f32 / TEX_SIZE + frac,
        nudge + px1 as f32 / TEX_SIZE - frac,
        nudge + py1 as f32 / TEX_SIZE - frac,
        nudge + px0 as f32 / TEX_SIZE + frac,
        nudge + py1 as f32 / TEX_SIZE - frac,
    ];
    if gfx.has_texture_arrays_support() {
        c = [0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
    }
    c
}

/// The tile quad at (x, y) with the given subset, textured from the array
/// layer `index` when texture arrays are used.
fn draw_tile_quad(gfx: &mut Graphics, c: [f32; 8], index: u8, item: QuadItem) {
    if gfx.has_texture_arrays_support() {
        gfx.quads_set_subset_free(
            c[0],
            c[1],
            c[2],
            c[3],
            c[4],
            c[5],
            c[6],
            c[7],
            i32::from(index),
        );
        gfx.quads_tex3d_draw_tl(&[item]);
    } else {
        gfx.quads_set_subset_free(c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7], -1);
        gfx.quads_draw_tl(&[item]);
    }
}

fn tiles_begin(gfx: &mut Graphics) {
    if gfx.has_texture_arrays_support() {
        gfx.quads_tex3d_begin();
    } else {
        gfx.quads_begin();
    }
}

fn tiles_end(gfx: &mut Graphics) {
    if gfx.has_texture_arrays_support() {
        gfx.quads_tex3d_end();
    } else {
        gfx.quads_end();
    }
}

/// `str_format("%d", ...)`.
fn num(v: i32) -> String {
    v.to_string()
}

impl RenderMap<'_> {
    /// `ForceRenderQuads`: draws the quads immediately with their envelopes.
    pub fn force_render_quads(&mut self, quads: &[Quad], env_eval: &dyn EnvelopeEval, alpha: f32) {
        let gfx = &mut *self.graphics;
        gfx.triangles_begin();
        let conv = 1.0 / 255.0f32;
        for quad in quads {
            let mut color = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
            env_eval.envelope_eval(quad.color_env_offset, quad.color_env, &mut color, 4);

            if color.a <= 0.0 {
                continue;
            }

            let t = &quad.texcoords;
            gfx.quads_set_subset_free(
                fx2f(t[0].x),
                fx2f(t[0].y),
                fx2f(t[1].x),
                fx2f(t[1].y),
                fx2f(t[2].x),
                fx2f(t[2].y),
                fx2f(t[3].x),
                fx2f(t[3].y),
                -1,
            );

            let mut position = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
            env_eval.envelope_eval(quad.pos_env_offset, quad.pos_env, &mut position, 3);
            let (offset_x, offset_y) = (position.r, position.g);
            let rotation = position.b / 180.0 * PI;

            let corner = |i: usize| {
                let c = &quad.colors[i];
                let base = ColorRgba::new(c.r as f32, c.g as f32, c.b as f32, c.a as f32 * alpha);
                multiply_f(multiply(base, color), conv)
            };
            gfx.set_color4(corner(0), corner(1), corner(3), corner(2));

            let mut points = [
                quad.points[0],
                quad.points[1],
                quad.points[2],
                quad.points[3],
            ];
            if rotation != 0.0 {
                rotate_points(&quad.points[4], &mut points, rotation);
            }

            let p = |i: usize| (fx2f(points[i].x) + offset_x, fx2f(points[i].y) + offset_y);
            let (p0, p1, p2, p3) = (p(0), p(1), p(2), p(3));
            gfx.quads_draw_freeform(&[FreeformItem::new(
                p0.0, p0.1, p1.0, p1.1, p2.0, p2.1, p3.0, p3.1,
            )]);
        }
        gfx.triangles_end();
    }

    /// `RenderTileRectangle`: a rectangle of `index_in` tiles covering
    /// `[rect_x, rect_x + rect_w) x [rect_y, rect_y + rect_h)` over a background
    /// of `index_out` tiles, on the whole screen.
    #[allow(clippy::too_many_arguments)]
    pub fn render_tile_rectangle(
        &mut self,
        rect_x: i32,
        rect_y: i32,
        rect_w: i32,
        rect_h: i32,
        index_in: u8,
        index_out: u8,
        scale: f32,
        color: ColorRgba,
    ) {
        let gfx = &mut *self.graphics;
        let screen = gfx.screen();

        // the final pixel size of the tiles
        let tile_pixel_size = 1024.0 / 32.0f32;
        let final_tile_size = scale / screen.width() * gfx.screen_width() as f32;
        let final_tileset_scale = final_tile_size / tile_pixel_size;

        tiles_begin(gfx);
        gfx.set_color(color);

        let start_y = (screen.top_left.y / scale) as i32 - 1;
        let start_x = (screen.top_left.x / scale) as i32 - 1;
        let end_y = (screen.bottom_right.y / scale) as i32 + 1;
        let end_x = (screen.bottom_right.x / scale) as i32 + 1;

        // texture shift according to the mipmap level
        let tex_size = 1024.0f32;
        let frac = (1.25 / tex_size) * (1.0 / final_tileset_scale);
        let nudge = (0.5 / tex_size) * (1.0 / final_tileset_scale);

        for y in start_y..end_y {
            for x in start_x..end_x {
                let inside = x >= rect_x
                    && x < rect_x.wrapping_add(rect_w)
                    && y >= rect_y
                    && y < rect_y.wrapping_add(rect_h);
                let index = if inside { index_in } else { index_out };
                if index != 0 {
                    let c = tile_tex_coords(gfx, index, nudge, frac);
                    draw_tile_quad(
                        gfx,
                        c,
                        index,
                        QuadItem::new(x as f32 * scale, y as f32 * scale, scale, scale),
                    );
                }
            }
        }

        tiles_end(gfx);
        gfx.map_screen(screen);
    }

    /// `RenderTile`: one tile at world position (x, y). Like the original it
    /// does not use `color` (the tile is drawn white).
    pub fn render_tile(&mut self, x: i32, y: i32, index: u8, scale: f32, _color: ColorRgba) {
        let gfx = &mut *self.graphics;
        tiles_begin(gfx);

        let screen = gfx.screen();
        let tile_pixel_size = 1024.0 / scale;
        let final_tile_size = scale / screen.width() * gfx.screen_width() as f32;
        let final_tileset_scale = final_tile_size / tile_pixel_size;

        let tex_size = 1024.0f32;
        let frac = (1.25 / tex_size) * (1.0 / final_tileset_scale);
        let nudge = (0.5 / tex_size) * (1.0 / final_tileset_scale);

        let c = tile_tex_coords(gfx, index, nudge, frac);
        draw_tile_quad(
            gfx,
            c,
            index,
            QuadItem::new(x as f32, y as f32, scale, scale),
        );

        tiles_end(gfx);
        gfx.map_screen(screen);
    }

    /// `RenderTilemap`: a design, game or front layer. `render_flags` selects
    /// opaque/transparent tiles and whether the border tiles are extended.
    pub fn render_tilemap(
        &mut self,
        tiles: &[Tile],
        w: i32,
        h: i32,
        scale: f32,
        color: ColorRgba,
        render_flags: i32,
    ) {
        // only game tile layers use TILEFLAG_OPAQUE, physics layers do not and are always rendered
        let ignore_opaque =
            render_flags & (LAYERRENDERFLAG_OPAQUE | LAYERRENDERFLAG_TRANSPARENT) == 0;
        let require_opaque = render_flags & LAYERRENDERFLAG_OPAQUE != 0;
        let fetch = |tile: &Tile| {
            let opaque = i32::from(tile.flags) & TILEFLAG_OPAQUE != 0;
            if !ignore_opaque && opaque != require_opaque {
                (TILE_AIR as u8, 0)
            } else {
                (tile.index, tile.flags)
            }
        };
        let advance = |tile: &Tile, x: &mut i32| *x += i32::from(tile.skip);
        self.render_tilemap_impl(
            tiles,
            w,
            h,
            scale,
            color,
            fetch,
            |_, _, _| {},
            advance,
            render_flags & TILERENDERFLAG_EXTEND != 0,
        );
    }

    /// `RenderTeleOverlay`: the teleporter numbers.
    pub fn render_tele_overlay(
        &mut self,
        tele: &[TeleTile],
        w: i32,
        h: i32,
        scale: f32,
        overlay_render_flags: i32,
        alpha: f32,
    ) {
        if overlay_render_flags & OVERLAYRENDERFLAG_TEXT == 0 {
            return;
        }
        let size = self.config.cl_text_entities_size as f32 / 100.0;
        self.render_overlay(tele, w, h, scale, alpha, |rm, tile, x, y| {
            let index = tile.number;
            if index != 0 && is_tele_tile_number_used_any(i32::from(tile.type_)) {
                rm.fitted_number(i32::from(index), size, scale, x, y);
            }
        });
    }

    /// The auto-resized, centered number of the tele and tune overlays.
    fn fitted_number(&mut self, value: i32, size: f32, scale: f32, x: i32, y: i32) {
        let buf = num(value);
        // auto-resize the text to fit inside the tile
        let scaled_width = self
            .text
            .text_width(self.graphics, size * scale, &buf, None, -1.0, 0);
        let factor = clamp(scale / scaled_width, 0.0, 1.0);
        let local_size = size * factor;
        let to_center_offset = (1.0 - local_size) / 2.0;
        self.text.text(
            self.graphics,
            (x as f32 + 0.5) * scale - (scaled_width * factor) / 2.0,
            (y as f32 + to_center_offset) * scale,
            local_size * scale,
            &buf,
            -1.0,
        );
    }

    /// `RenderSpeedupOverlay`: the speedup arrows and their force, max speed
    /// (and with `OVERLAYRENDERFLAG_EDITOR` angle) numbers.
    pub fn render_speedup_overlay(
        &mut self,
        speedup: &[SpeedupTile],
        w: i32,
        h: i32,
        scale: f32,
        overlay_render_flags: i32,
        alpha: f32,
    ) {
        let size = self.config.cl_text_entities_size as f32 / 100.0;
        let to_center_offset = (1.0 - size) / 2.0;
        let arrow = self.config.speedup_arrow_texture;

        self.render_overlay(speedup, w, h, scale, alpha, |rm, tile, x, y| {
            let force = i32::from(tile.force);
            let max_speed = i32::from(tile.max_speed);
            let type_ = i32::from(tile.type_);
            let angle = i32::from(tile.angle);
            let shown = (force != 0 && type_ == TILE_SPEED_BOOST_OLD)
                || ((force != 0 || max_speed != 0) && type_ == TILE_SPEED_BOOST)
                || (overlay_render_flags & OVERLAYRENDERFLAG_EDITOR != 0
                    && (type_ != 0 || force != 0 || max_speed != 0 || angle != 0));
            if !shown {
                return;
            }
            let (xs, ys) = (x as f32 * scale, y as f32);
            if is_valid_speedup_tile(type_) {
                // the arrow
                let gfx = &mut *rm.graphics;
                gfx.texture_set(arrow);
                gfx.quads_begin();
                gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
                gfx.select_sprite(SPRITE_SPEEDUP_ARROW, 0);
                gfx.quads_set_rotation(f32::from(tile.angle) * (PI / 180.0));
                gfx.draw_sprite(xs + 16.0, y as f32 * scale + 16.0, 35.0);
                gfx.quads_end();

                // force and max speed
                if overlay_render_flags & OVERLAYRENDERFLAG_TEXT != 0 {
                    rm.text.text(
                        rm.graphics,
                        xs,
                        (ys + 0.5 + to_center_offset / 2.0) * scale,
                        size * scale / 2.0,
                        &num(force),
                        -1.0,
                    );
                    if max_speed != 0 {
                        rm.text.text(
                            rm.graphics,
                            xs,
                            (ys + to_center_offset / 2.0) * scale,
                            size * scale / 2.0,
                            &num(max_speed),
                            -1.0,
                        );
                    }
                }
            } else if overlay_render_flags & OVERLAYRENDERFLAG_TEXT != 0 {
                // all three values
                let line_spacing = size * scale / 3.0;
                let base_y = (ys + to_center_offset) * scale;
                rm.text
                    .text(rm.graphics, xs, base_y, line_spacing, &num(force), -1.0);
                rm.text.text(
                    rm.graphics,
                    xs,
                    base_y + line_spacing,
                    line_spacing,
                    &num(max_speed),
                    -1.0,
                );
                rm.text.text(
                    rm.graphics,
                    xs,
                    base_y + 2.0 * line_spacing,
                    line_spacing,
                    &num(angle),
                    -1.0,
                );
            }
        });
    }

    /// `RenderSwitchOverlay`: switch numbers and delays.
    pub fn render_switch_overlay(
        &mut self,
        switch: &[SwitchTile],
        w: i32,
        h: i32,
        scale: f32,
        overlay_render_flags: i32,
        alpha: f32,
    ) {
        if overlay_render_flags & OVERLAYRENDERFLAG_TEXT == 0 {
            return;
        }
        let size = self.config.cl_text_entities_size as f32 / 100.0;
        let to_center_offset = (1.0 - size) / 2.0;
        self.render_overlay(switch, w, h, scale, alpha, |rm, tile, x, y| {
            let type_ = i32::from(tile.type_);
            if tile.number != 0 && is_switch_tile_number_used(type_) {
                rm.text.text(
                    rm.graphics,
                    x as f32 * scale,
                    (y as f32 + to_center_offset / 2.0) * scale,
                    size * scale / 2.0,
                    &num(i32::from(tile.number)),
                    -1.0,
                );
            }
            if tile.delay != 0 && is_switch_tile_delay_used(type_) {
                rm.text.text(
                    rm.graphics,
                    x as f32 * scale,
                    (y as f32 + 0.5 + to_center_offset / 2.0) * scale,
                    size * scale / 2.0,
                    &num(i32::from(tile.delay)),
                    -1.0,
                );
            }
        });
    }

    /// `RenderTuneOverlay`: tune zone numbers.
    pub fn render_tune_overlay(
        &mut self,
        tune: &[TuneTile],
        w: i32,
        h: i32,
        scale: f32,
        overlay_render_flags: i32,
        alpha: f32,
    ) {
        if overlay_render_flags & OVERLAYRENDERFLAG_TEXT == 0 {
            return;
        }
        let size = self.config.cl_text_entities_size as f32 / 200.0;
        self.render_overlay(tune, w, h, scale, alpha, |rm, tile, x, y| {
            if tile.number != 0 {
                rm.fitted_number(i32::from(tile.number), size, scale, x, y);
            }
        });
    }

    /// `RenderTelemap`.
    pub fn render_telemap(
        &mut self,
        tele: &[TeleTile],
        w: i32,
        h: i32,
        scale: f32,
        color: ColorRgba,
        extend_tiles: bool,
    ) {
        self.render_tilemap_impl(
            tele,
            w,
            h,
            scale,
            color,
            |t| (t.type_, 0),
            |_, _, _| {},
            |_, _| {},
            extend_tiles,
        );
    }

    /// `RenderSwitchmap`.
    pub fn render_switchmap(
        &mut self,
        switch: &[SwitchTile],
        w: i32,
        h: i32,
        scale: f32,
        color: ColorRgba,
        extend_tiles: bool,
    ) {
        let fetch = |t: &SwitchTile| {
            // TILE_SWITCHTIMEDOPEN has no own graphic in the switch entities
            // image, it reuses the one at index 8
            let index = if i32::from(t.type_) == TILE_SWITCHTIMEDOPEN {
                8
            } else {
                t.type_
            };
            (index, t.flags)
        };
        self.render_tilemap_impl(
            switch,
            w,
            h,
            scale,
            color,
            fetch,
            |_, _, _| {},
            |_, _| {},
            extend_tiles,
        );
    }

    /// `RenderTunemap`: tune tiles coloured by zone number.
    #[allow(clippy::too_many_arguments)]
    pub fn render_tunemap(
        &mut self,
        tune: &[TuneTile],
        w: i32,
        h: i32,
        scale: f32,
        color: ColorRgba,
        extend_tiles: bool,
        mut tune_color_mapper: Option<&mut TuneColorMapper>,
    ) {
        let set_color =
            |gfx: &mut Graphics, tile: &TuneTile, layer_color: ColorRgba| match tune_color_mapper
                .as_deref_mut()
            {
                Some(mapper) if tile.number != 0 => {
                    let color_index = mapper.tune_number_to_color_index(tile.number);
                    gfx.set_color(multiply(
                        mapper.tune_color_index_to_color(color_index),
                        layer_color,
                    ));
                }
                _ => gfx.set_color(layer_color),
            };
        self.render_tilemap_impl(
            tune,
            w,
            h,
            scale,
            color,
            |t| (t.type_, 0),
            set_color,
            |_, _| {},
            extend_tiles,
        );
    }

    /// `RenderTilemapImpl`.
    #[allow(clippy::too_many_arguments)]
    fn render_tilemap_impl<T>(
        &mut self,
        tiles: &[T],
        w: i32,
        h: i32,
        scale: f32,
        color: ColorRgba,
        fetch_tile: impl Fn(&T) -> (u8, u8),
        mut set_tile_color: impl FnMut(&mut Graphics, &T, ColorRgba),
        advance_x: impl Fn(&T, &mut i32),
        extend_tiles: bool,
    ) {
        let gfx = &mut *self.graphics;
        let screen = gfx.screen();

        let tile_pixel_size = 1024.0 / 32.0f32;
        let final_tile_size = scale / screen.width() * gfx.screen_width() as f32;
        let final_tileset_scale = final_tile_size / tile_pixel_size;

        tiles_begin(gfx);
        gfx.set_color(color);

        let mut start_y = (screen.top_left.y / scale) as i32 - 1;
        let mut start_x = (screen.top_left.x / scale) as i32 - 1;
        let mut end_y = (screen.bottom_right.y / scale) as i32 + 1;
        let mut end_x = (screen.bottom_right.x / scale) as i32 + 1;
        if !extend_tiles {
            start_y = start_y.max(0);
            start_x = start_x.max(0);
            end_y = end_y.min(h);
            end_x = end_x.min(w);
        }

        let tex_size = 1024.0f32;
        let frac = (1.25 / tex_size) * (1.0 / final_tileset_scale);
        let nudge = (0.5 / tex_size) * (1.0 / final_tileset_scale);

        for y in start_y..end_y {
            let mut x = start_x;
            while x < end_x {
                let mut mx = x;
                let mut my = y;
                if extend_tiles {
                    if mx < 0 {
                        mx = 0;
                    }
                    if mx >= w {
                        mx = w - 1;
                    }
                    if my < 0 {
                        my = 0;
                    }
                    if my >= h {
                        my = h - 1;
                    }
                }
                let tile = &tiles[(mx + my * w) as usize];

                let (index, flags) = fetch_tile(tile);
                if index != 0 {
                    set_tile_color(gfx, tile, color);

                    let [
                        mut x0,
                        mut y0,
                        mut x1,
                        mut y1,
                        mut x2,
                        mut y2,
                        mut x3,
                        mut y3,
                    ] = tile_tex_coords(gfx, index, nudge, frac);
                    let flags = i32::from(flags);
                    if flags & TILEFLAG_XFLIP != 0 {
                        x0 = x2;
                        x1 = x3;
                        x2 = x3;
                        x3 = x0;
                    }
                    if flags & TILEFLAG_YFLIP != 0 {
                        y0 = y3;
                        y2 = y1;
                        y3 = y1;
                        y1 = y0;
                    }
                    if flags & TILEFLAG_ROTATE != 0 {
                        let tmp = x0;
                        x0 = x3;
                        x3 = x2;
                        x2 = x1;
                        x1 = tmp;
                        let tmp = y0;
                        y0 = y3;
                        y3 = y2;
                        y2 = y1;
                        y1 = tmp;
                    }
                    draw_tile_quad(
                        gfx,
                        [x0, y0, x1, y1, x2, y2, x3, y3],
                        index,
                        QuadItem::new(x as f32 * scale, y as f32 * scale, scale, scale),
                    );
                }
                advance_x(tile, &mut x);
                x += 1;
            }
        }

        tiles_end(gfx);
        gfx.map_screen(screen);
    }

    /// `RenderOverlay`: calls `render_tile` for every tile on screen, unless
    /// the screen shows too many tiles for text to be readable.
    fn render_overlay<T>(
        &mut self,
        tiles: &[T],
        w: i32,
        h: i32,
        scale: f32,
        alpha: f32,
        mut render_tile: impl FnMut(&mut Self, &T, i32, i32),
    ) {
        let screen = self.graphics.screen();

        let mut start_y = (screen.top_left.y / scale) as i32 - 1;
        let mut start_x = (screen.top_left.x / scale) as i32 - 1;
        let mut end_y = (screen.bottom_right.y / scale) as i32 + 1;
        let mut end_x = (screen.bottom_right.x / scale) as i32 + 1;
        let overlay = self.config.gfx_text_overlay;
        if end_x.wrapping_sub(start_x) > self.graphics.screen_width() / overlay
            || end_y.wrapping_sub(start_y) > self.graphics.screen_height() / overlay
        {
            return; // useless to render text at this distance
        }

        start_y = start_y.max(0);
        start_x = start_x.max(0);
        end_y = end_y.min(h);
        end_x = end_x.min(w);

        self.text
            .set_text_color(ColorRgba::new(1.0, 1.0, 1.0, alpha));
        for y in start_y..end_y {
            for x in start_x..end_x {
                render_tile(self, &tiles[(x + y * w) as usize], x, y);
            }
        }
        self.text.set_text_color(DEFAULT_TEXT_COLOR);
        self.graphics.map_screen(screen);
    }

    /// `RenderDebugClip`: the outline of a clip rectangle with a label.
    #[allow(clippy::too_many_arguments)]
    pub fn render_debug_clip(
        &mut self,
        clip_x: f32,
        clip_y: f32,
        clip_w: f32,
        clip_h: f32,
        color: ColorRgba,
        zoom: f32,
        label: &str,
    ) {
        let gfx = &mut *self.graphics;
        gfx.texture_clear();
        gfx.lines_begin();
        gfx.set_color(color);
        gfx.lines_draw(&[
            LineItem::new(clip_x, clip_y, clip_x, clip_y + clip_h),
            LineItem::new(clip_x + clip_w, clip_y, clip_x + clip_w, clip_y + clip_h),
            LineItem::new(clip_x, clip_y, clip_x + clip_w, clip_y),
            LineItem::new(clip_x, clip_y + clip_h, clip_x + clip_w, clip_y + clip_h),
        ]);
        gfx.lines_end();

        self.text.set_text_color(color);
        // clamp the zoom so that the text is not clipped
        let size = min_f(12.0 * zoom, 20.0);
        self.text
            .text(self.graphics, clip_x, clip_y, size, label, clip_w);
        self.text.set_text_color(DEFAULT_TEXT_COLOR);
    }
}

/// `std::clamp` for floats.
fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    renet_map::math::clamp_f32(v, lo, hi)
}

/// `std::min` for floats (`b < a ? b : a`).
pub(crate) fn min_f(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

/// `std::max` for floats (`a < b ? b : a`).
pub(crate) fn max_f(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tune_color_indices_follow_first_use() {
        let mut m = TuneColorMapper::new();
        assert_eq!(m.tune_number_to_color_index(0), 0);
        assert_eq!(m.tune_number_to_color_index(7), 1);
        assert_eq!(m.tune_number_to_color_index(3), 2);
        assert_eq!(m.tune_number_to_color_index(7), 1);
        assert_eq!(
            m.tune_color_index_to_color(0),
            ColorRgba::new(1.0, 1.0, 1.0, 1.0)
        );
        m.reset();
        assert_eq!(m.tune_number_to_color_index(3), 1);
    }
}
