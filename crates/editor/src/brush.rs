//! Port of the brush parts of the layers (`BrushSelecting`, `BrushGrab`,
//! `FillSelection`, `BrushDraw`, `BrushPlace`, `BrushFlipX/Y`,
//! `BrushRotate`) and of `CLayerTiles::SetTile` with the overrides of
//! `CLayerGame`, `CLayerFront`, `CLayerTele`, `CLayerSpeedup`,
//! `CLayerSwitch` and `CLayerTune`.
//!
//! The C++ layers reach the editor (`Editor()->m_BrushDrawDestructive`,
//! the tele numbers, ...) and the map (`Map()->m_pGameLayer`) through
//! back pointers; here these are methods of [`Editor`] that take the
//! layers they work on.

use std::rc::Rc;

use renet_graphics::{ColorRgba, Corners, Vec2};
use renet_map::mapitems::*;
use renet_map::math::{IVec2, f2fx, fx2f};
use renet_ui::{UiCtx, UiRect};

use crate::editor::{Editor, POPEVENT_PREVENTUNUSEDTILES};
use crate::mapitems::layer::{
    Layer, LayerKind, LayerRef, LayerTiles, SpecialTileData, SpecialTileStateChange,
    TileStateChangeHistory, TilesSpecial,
};
use crate::mapitems::layer_group::GroupRef;

/// `CIntRect`.
#[derive(Clone, Copy, Debug, Default)]
pub struct IntRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl LayerTiles {
    /// `Convert`.
    pub fn convert(&self, rect: UiRect) -> IntRect {
        let x = self.convert_x(rect.x);
        let y = self.convert_y(rect.y);
        IntRect {
            x,
            y,
            w: self.convert_x(rect.x + rect.w + 31.0) - x,
            h: self.convert_y(rect.y + rect.h + 31.0) - y,
        }
    }

    /// `Snap`.
    pub fn snap(&self, rect: &mut UiRect) {
        let out = self.convert(*rect);
        rect.x = out.x as f32 * 32.0;
        rect.y = out.y as f32 * 32.0;
        rect.w = out.w as f32 * 32.0;
        rect.h = out.h as f32 * 32.0;
    }

    /// `Clamp`.
    pub fn clamp(&self, r: &mut IntRect) {
        if r.x < 0 {
            r.w += r.x;
            r.x = 0;
        }
        if r.y < 0 {
            r.h += r.y;
            r.y = 0;
        }
        if r.x + r.w > self.width {
            r.w = self.width - r.x;
        }
        if r.y + r.h > self.height {
            r.h = self.height - r.y;
        }
        if r.h < 0 {
            r.h = 0;
        }
        if r.w < 0 {
            r.w = 0;
        }
    }

    /// `BrushFlipXImpl`.
    fn flip_x_impl<T>(&self, tiles: &mut [T]) {
        let w = self.width;
        for y in 0..self.height {
            for x in 0..w / 2 {
                tiles.swap((y * w + x) as usize, ((y + 1) * w - 1 - x) as usize);
            }
        }
    }

    /// `BrushFlipYImpl`.
    fn flip_y_impl<T>(&self, tiles: &mut [T]) {
        let w = self.width;
        for y in 0..self.height / 2 {
            for x in 0..w {
                tiles.swap(
                    (y * w + x) as usize,
                    ((self.height - 1 - y) * w + x) as usize,
                );
            }
        }
    }

    /// `CLayerTiles::BrushFlipX` (the base part).
    fn base_flip_x(&mut self, allow_unused: bool) {
        let mut tiles = std::mem::take(&mut self.tiles);
        self.flip_x_impl(&mut tiles);
        self.tiles = tiles;

        if self.has_tele || self.has_speedup || self.has_tune {
            return;
        }

        let rotate = !(self.has_game || self.has_front || self.has_switch) || allow_unused;
        for t in &mut self.tiles {
            if !rotate && !is_rotatable_tile(t.index as i32) {
                t.flags = 0;
            } else {
                t.flags ^= if t.flags as i32 & TILEFLAG_ROTATE != 0 {
                    TILEFLAG_YFLIP as u8
                } else {
                    TILEFLAG_XFLIP as u8
                };
            }
        }
    }

    /// `CLayerTiles::BrushFlipY` (the base part).
    fn base_flip_y(&mut self, allow_unused: bool) {
        let mut tiles = std::mem::take(&mut self.tiles);
        self.flip_y_impl(&mut tiles);
        self.tiles = tiles;

        if self.has_tele || self.has_speedup || self.has_tune {
            return;
        }

        let rotate = !(self.has_game || self.has_front || self.has_switch) || allow_unused;
        for t in &mut self.tiles {
            if !rotate && !is_rotatable_tile(t.index as i32) {
                t.flags = 0;
            } else {
                t.flags ^= if t.flags as i32 & TILEFLAG_ROTATE != 0 {
                    TILEFLAG_XFLIP as u8
                } else {
                    TILEFLAG_YFLIP as u8
                };
            }
        }
    }

    /// `BrushFlipX` with the overrides of the physics layers.
    pub fn brush_flip_x(&mut self, allow_unused: bool) {
        self.base_flip_x(allow_unused);
        let mut special = std::mem::replace(&mut self.special, TilesSpecial::None);
        match &mut special {
            TilesSpecial::Tele(s) => self.flip_x_impl(&mut s.tele_tiles),
            TilesSpecial::Speedup(s) => {
                self.flip_x_impl(&mut s.speedup_tiles);
                for t in &mut s.speedup_tiles {
                    let n = t.angle as i32;
                    t.angle = ((180 - n % 360 + 360) % 360) as i16;
                }
            }
            TilesSpecial::Switch(s) => self.flip_x_impl(&mut s.switch_tiles),
            TilesSpecial::Tune(s) => self.flip_x_impl(&mut s.tune_tiles),
            _ => {}
        }
        self.special = special;
    }

    /// `BrushFlipY` with the overrides of the physics layers.
    pub fn brush_flip_y(&mut self, allow_unused: bool) {
        self.base_flip_y(allow_unused);
        let mut special = std::mem::replace(&mut self.special, TilesSpecial::None);
        match &mut special {
            TilesSpecial::Tele(s) => self.flip_y_impl(&mut s.tele_tiles),
            TilesSpecial::Speedup(s) => {
                self.flip_y_impl(&mut s.speedup_tiles);
                for t in &mut s.speedup_tiles {
                    let n = t.angle as i32;
                    t.angle = ((360 - n % 360 + 360) % 360) as i16;
                }
            }
            TilesSpecial::Switch(s) => self.flip_y_impl(&mut s.switch_tiles),
            TilesSpecial::Tune(s) => self.flip_y_impl(&mut s.tune_tiles),
            _ => {}
        }
        self.special = special;
    }

    /// The 90° rotation of `src` into a new vector (`x` outer, `y`
    /// descending), applying `f` to each moved element.
    fn rotate_90<T: Copy>(&self, src: &[T], mut f: impl FnMut(&mut T)) -> Vec<T> {
        let mut dst = Vec::with_capacity(src.len());
        for x in 0..self.width {
            for y in (0..self.height).rev() {
                let mut v = src[(y * self.width + x) as usize];
                f(&mut v);
                dst.push(v);
            }
        }
        dst
    }

    /// `BrushRotate` with the overrides of the physics layers.
    pub fn brush_rotate(&mut self, amount: f32, allow_unused: bool) {
        // 0=0°, 1=90°, 2=180°, 3=270°
        let mut rotation =
            ((360.0 * amount / (std::f32::consts::PI * 2.0)).round() as i32 / 90) % 4;
        if rotation < 0 {
            rotation += 4;
        }

        if rotation == 1 || rotation == 3 {
            // 90° rotation
            let rotate_flags = |t: &mut Tile| {
                if t.flags as i32 & TILEFLAG_ROTATE != 0 {
                    t.flags ^= (TILEFLAG_YFLIP | TILEFLAG_XFLIP) as u8;
                }
                t.flags ^= TILEFLAG_ROTATE as u8;
            };
            let mut special = std::mem::replace(&mut self.special, TilesSpecial::None);
            let tiles = match &mut special {
                TilesSpecial::Tele(s) => {
                    s.tele_tiles = self.rotate_90(&s.tele_tiles, |_| {});
                    self.rotate_90(&self.tiles, |_| {})
                }
                TilesSpecial::Speedup(s) => {
                    // 1 and 3 are both adjusted by 90, because for 3 the brush is also flipped
                    let adjust = 90;
                    s.speedup_tiles = self.rotate_90(&s.speedup_tiles, |t| {
                        t.angle = ((t.angle as i32 + adjust % 360 + 360) % 360) as i16;
                    });
                    self.rotate_90(&self.tiles, |_| {})
                }
                TilesSpecial::Switch(s) => {
                    s.switch_tiles = self.rotate_90(&s.switch_tiles, |_| {});
                    self.rotate_90(&self.tiles, |t| {
                        if is_rotatable_tile(t.index as i32) {
                            rotate_flags(t);
                        }
                    })
                }
                TilesSpecial::Tune(s) => {
                    s.tune_tiles = self.rotate_90(&s.tune_tiles, |_| {});
                    self.rotate_90(&self.tiles, |_| {})
                }
                _ => {
                    let rotate = !(self.has_game || self.has_front) || allow_unused;
                    self.rotate_90(&self.tiles, |t| {
                        if !rotate && !is_rotatable_tile(t.index as i32) {
                            t.flags = 0;
                        } else {
                            rotate_flags(t);
                        }
                    })
                }
            };
            self.special = special;
            self.tiles = tiles;
            std::mem::swap(&mut self.width, &mut self.height);
        }

        if rotation == 2 || rotation == 3 {
            self.brush_flip_x(allow_unused);
            self.brush_flip_y(allow_unused);
        }
    }

    /// `IsEmpty` (the plain tiles, without the game layer's through-cut
    /// lookup, which only `CLayerGame::IsEmpty` adds).
    pub fn is_empty_tiles(&self) -> bool {
        self.tiles.iter().all(|t| t.index == 0)
    }
}

impl Layer {
    /// `BrushFlipX`.
    pub fn brush_flip_x(&mut self, allow_unused: bool) {
        match &mut self.kind {
            LayerKind::Tiles(t) => t.brush_flip_x(allow_unused),
            LayerKind::Quads(q) => {
                // calculate bounding box
                let mut left = i32::MAX;
                let mut right = i32::MIN;
                for quad in &q.quads {
                    for p in &quad.points[..4] {
                        left = left.min(p.x);
                        right = right.max(p.x);
                    }
                }
                // flip box
                for quad in &mut q.quads {
                    for p in &mut quad.points {
                        p.x = right - (p.x - left);
                    }
                }
                self.map.on_modify();
            }
            LayerKind::Sounds(_) => {}
        }
    }

    /// `BrushFlipY`.
    pub fn brush_flip_y(&mut self, allow_unused: bool) {
        match &mut self.kind {
            LayerKind::Tiles(t) => t.brush_flip_y(allow_unused),
            LayerKind::Quads(q) => {
                let mut top = i32::MAX;
                let mut bottom = i32::MIN;
                for quad in &q.quads {
                    for p in &quad.points[..4] {
                        top = top.min(p.y);
                        bottom = bottom.max(p.y);
                    }
                }
                for quad in &mut q.quads {
                    for p in &mut quad.points {
                        p.y = bottom - (p.y - top);
                    }
                }
                self.map.on_modify();
            }
            LayerKind::Sounds(_) => {}
        }
    }

    /// `BrushRotate`.
    pub fn brush_rotate(&mut self, amount: f32, allow_unused: bool) {
        match &mut self.kind {
            LayerKind::Tiles(t) => t.brush_rotate(amount, allow_unused),
            LayerKind::Quads(q) => {
                let (w, h) = q.get_size();
                let center = IVec2 {
                    x: f2fx(w / 2.0),
                    y: f2fx(h / 2.0),
                };
                for quad in &mut q.quads {
                    rotate_points(&center, &mut quad.points, amount);
                }
            }
            LayerKind::Sounds(_) => {}
        }
    }
}

/// `RecordStateChange` of the physics layers.
pub(crate) fn record_special(
    history: &mut TileStateChangeHistory<SpecialTileStateChange>,
    x: i32,
    y: i32,
    previous: SpecialTileData,
    current: SpecialTileData,
) {
    let change = history.entry(y).or_default().entry(x).or_default();
    if change.changed {
        change.current = current;
    } else {
        *change = SpecialTileStateChange {
            changed: true,
            previous,
            current,
        };
    }
}

pub(crate) fn tele_data(t: &TeleTile, tile: &Tile) -> SpecialTileData {
    SpecialTileData {
        number: t.number as i32,
        type_: t.type_ as i32,
        index: tile.index as i32,
        ..Default::default()
    }
}

fn speedup_data(t: &SpeedupTile, tile: &Tile) -> SpecialTileData {
    SpecialTileData {
        force: t.force as i32,
        angle: t.angle as i32,
        max_speed: t.max_speed as i32,
        type_: t.type_ as i32,
        index: tile.index as i32,
        ..Default::default()
    }
}

fn switch_data(t: &SwitchTile, tile: &Tile) -> SpecialTileData {
    SpecialTileData {
        number: t.number as i32,
        type_: t.type_ as i32,
        flags: t.flags as i32,
        delay: t.delay as i32,
        index: tile.index as i32,
        ..Default::default()
    }
}

fn tune_data(t: &TuneTile, tile: &Tile) -> SpecialTileData {
    SpecialTileData {
        number: t.number as i32,
        type_: t.type_ as i32,
        index: tile.index as i32,
        ..Default::default()
    }
}

/// A tile with only an index (`CTile{Index}`).
fn tile_of(index: i32) -> Tile {
    Tile {
        index: index as u8,
        ..Tile::default()
    }
}

impl Editor {
    /// `CLayer::IsEmpty` with the game layer's override.
    fn layer_is_empty(layer: &Layer) -> bool {
        match &layer.kind {
            LayerKind::Tiles(t) => {
                if let TilesSpecial::Game = t.special {
                    for y in 0..t.height {
                        for x in 0..t.width {
                            if layer.get_tile(x, y).index != 0 {
                                return false;
                            }
                        }
                    }
                    true
                } else {
                    t.is_empty_tiles()
                }
            }
            LayerKind::Quads(q) => q.quads.is_empty(),
            LayerKind::Sounds(s) => s.sources.is_empty(),
        }
    }

    /// `ShowPreventUnusedTilesWarning`.
    pub(crate) fn show_prevent_unused_tiles_warning(&mut self) {
        if !self.prevent_unused_tiles_was_warned {
            self.popup_event_type = POPEVENT_PREVENTUNUSEDTILES;
            self.popup_event_activated = true;
            self.prevent_unused_tiles_was_warned = true;
        }
    }

    /// `FlagModified`.
    pub(crate) fn flag_modified(&mut self, layer: &LayerRef, x: i32, y: i32, w: i32, h: i32) {
        let run = {
            let l = layer.borrow();
            l.map.on_modify();
            let t = l.tiles().unwrap();
            t.seed != 0 && t.automapper_config != -1 && t.auto_automapper && t.image >= 0
        };
        if run {
            self.automapper_proceed_localized(layer, x, y, w, h);
        }
    }

    /// `CLayerTiles::SetTile` (without the game and front overrides).
    pub(crate) fn tiles_base_set_tile(&mut self, layer: &LayerRef, x: i32, y: i32, tile: Tile) {
        let (fill_game_tile, live, w, h) = {
            let mut l = layer.borrow_mut();
            let t = l.tiles_mut().unwrap();
            let current = t.tile(x, y);
            t.set_tile_ignore_history(x, y, tile);
            t.record_state_change(x, y, current, tile);
            (t.fill_game_tile, t.live_game_tiles, t.width, t.height)
        };

        if fill_game_tile != -1 && live {
            let map = self.map();
            let mut target = map.game_layer().unwrap();
            if fill_game_tile == TILE_TELECHECKIN || fill_game_tile == TILE_TELECHECKINEVIL {
                if map.tele_layer().is_none() {
                    let tele = Layer::new_tele(&self.map().shared, w, h).into_ref();
                    self.map_mut().make_tele_layer(tele.clone());
                    let game_group = self.map().game_group.clone().unwrap();
                    game_group.borrow_mut().add_layer(tele);
                    {
                        let m = self.map();
                        let gg = m.game_group.clone().unwrap();
                        let game_group_index =
                            m.groups.iter().position(|g| Rc::ptr_eq(g, &gg)).unwrap() as i32;
                        let layer_index = gg.borrow().layers.len() as i32 - 1;
                        let action = crate::history::ActionAddLayer::new(
                            m,
                            game_group_index,
                            layer_index,
                            false,
                        );
                        self.record_action(crate::history::HistoryType::Editor, Box::new(action));
                    }
                }
                target = self.map().tele_layer().unwrap();
            }

            let has_tile = tile.index != 0;
            self.tiles_set_tile(
                &target,
                x,
                y,
                tile_of(if has_tile { fill_game_tile } else { TILE_AIR }),
            );
        }
    }

    /// `SetTile` with the overrides of `CLayerGame` and `CLayerFront`.
    pub(crate) fn tiles_set_tile(&mut self, layer: &LayerRef, x: i32, y: i32, tile: Tile) {
        let kind = match layer.borrow().tiles().unwrap().special {
            TilesSpecial::Game => 1,
            TilesSpecial::Front => 2,
            _ => 0,
        };
        let index = tile.index as i32;
        match kind {
            1 => {
                // `CLayerGame::SetTile`
                let ddnet = self.select_entities_image == "DDNet";
                if index == TILE_THROUGH_CUT && ddnet {
                    if self.map().front_layer().is_none() {
                        let (w, h) = {
                            let l = layer.borrow();
                            let t = l.tiles().unwrap();
                            (t.width, t.height)
                        };
                        let front = Layer::new_front(&self.map().shared, w, h).into_ref();
                        self.map_mut().make_front_layer(front.clone());
                        let game_group = self.map().game_group.clone().unwrap();
                        game_group.borrow_mut().add_layer(front);
                        {
                            let m = self.map();
                            let gg = m.game_group.clone().unwrap();
                            let game_group_index =
                                m.groups.iter().position(|g| Rc::ptr_eq(g, &gg)).unwrap() as i32;
                            let layer_index = gg.borrow().layers.len() as i32 - 1;
                            let action = crate::history::ActionAddLayer::new(
                                m,
                                game_group_index,
                                layer_index,
                                false,
                            );
                            self.record_action(
                                crate::history::HistoryType::Editor,
                                Box::new(action),
                            );
                        }
                    }
                    self.tiles_base_set_tile(layer, x, y, tile_of(TILE_NOHOOK));
                    let front = self.map().front_layer().unwrap();
                    self.tiles_base_set_tile(&front, x, y, tile_of(TILE_THROUGH_CUT));
                } else {
                    if ddnet
                        && let Some(front) = self.map().front_layer()
                        && front.borrow().get_tile(x, y).index as i32 == TILE_THROUGH_CUT
                    {
                        self.tiles_base_set_tile(&front, x, y, tile_of(TILE_AIR));
                    }
                    if self.is_allow_place_unused_tiles() || is_valid_game_tile(index) {
                        self.tiles_base_set_tile(layer, x, y, tile);
                    } else {
                        self.tiles_base_set_tile(layer, x, y, tile_of(TILE_AIR));
                        self.show_prevent_unused_tiles_warning();
                    }
                }
            }
            2 => {
                // `CLayerFront::SetTile`
                let game = self.map().game_layer().unwrap();
                if index == TILE_THROUGH_CUT {
                    self.tiles_base_set_tile(&game, x, y, tile_of(TILE_NOHOOK));
                } else if index == TILE_AIR
                    && layer.borrow().tiles().unwrap().tile(x, y).index as i32 == TILE_THROUGH_CUT
                {
                    self.tiles_base_set_tile(&game, x, y, tile_of(TILE_AIR));
                }
                if self.is_allow_place_unused_tiles() || is_valid_front_tile(index) {
                    self.tiles_base_set_tile(layer, x, y, tile);
                } else {
                    self.tiles_base_set_tile(layer, x, y, tile_of(TILE_AIR));
                    self.show_prevent_unused_tiles_warning();
                }
            }
            _ => self.tiles_base_set_tile(layer, x, y, tile),
        }
    }

    /// `BrushSelecting`.
    pub(crate) fn brush_selecting(&self, ui: &mut UiCtx<'_>, layer: &LayerRef, mut rect: UiRect) {
        let l = layer.borrow();
        match &l.kind {
            LayerKind::Tiles(t) => {
                t.snap(&mut rect);
                rect.draw(
                    ui.gfx,
                    ColorRgba::new(1.0, 1.0, 1.0, 0.4),
                    Corners::NONE,
                    0.0,
                );
                let text = format!("{}⨯{}", t.convert_x(rect.w), t.convert_y(rect.h));
                let size = if self.show_picker {
                    15.0
                } else {
                    self.map().ed.map_view.world_zoom * 15.0
                };
                ui.text
                    .text(ui.gfx, rect.x + 3.0, rect.y + 3.0, size, &text, -1.0);
            }
            LayerKind::Quads(_) | LayerKind::Sounds(_) => {
                rect.draw_outline(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 1.0));
            }
        }
    }

    /// `InitGrabbedLayer`.
    fn init_grabbed_layer(&self, grabbed: &mut LayerTiles, this: &LayerTiles) {
        grabbed.image = this.image;
        grabbed.has_game = this.has_game;
        grabbed.has_front = this.has_front;
        grabbed.has_tele = this.has_tele;
        grabbed.has_speedup = this.has_speedup;
        grabbed.has_switch = this.has_switch;
        grabbed.has_tune = this.has_tune;
        if self.brush_color_enabled {
            grabbed.color = this.color;
            grabbed.color.a = 255;
        }
    }

    /// `BrushGrab`: returns whether something was grabbed.
    pub(crate) fn brush_grab(&mut self, layer: &LayerRef, brush: &GroupRef, rect: UiRect) -> i32 {
        let brush_map = brush.borrow().map.clone();
        let tools_filename = self.tools_map.filename.clone();
        let l = layer.borrow();
        match &l.kind {
            LayerKind::Tiles(this) => {
                let mut r = this.convert(rect);
                this.clamp(&mut r);
                if r.w == 0 || r.h == 0 {
                    return 0;
                }

                let mut grabbed = if this.has_tele {
                    Layer::new_tele(&brush_map, r.w, r.h)
                } else if this.has_speedup {
                    Layer::new_speedup(&brush_map, r.w, r.h)
                } else if this.has_switch {
                    Layer::new_switch(&brush_map, r.w, r.h)
                } else if this.has_tune {
                    Layer::new_tune(&brush_map, r.w, r.h)
                } else if this.has_game {
                    Layer::new_game(&brush_map, r.w, r.h)
                } else if this.has_front {
                    Layer::new_front(&brush_map, r.w, r.h)
                } else {
                    Layer::new_tiles(&brush_map, r.w, r.h)
                };
                {
                    let g = grabbed.tiles_mut().unwrap();
                    self.init_grabbed_layer(g, this);
                }

                let show_picker = self.show_picker;
                let gw = r.w;
                for y in 0..r.h {
                    for x in 0..r.w {
                        let tile = l.get_tile(r.x + x, r.y + y);
                        let g = grabbed.tiles_mut().unwrap();
                        let gi = (y * gw + x) as usize;
                        let si = ((r.y + y) * this.width + (r.x + x)) as usize;
                        // copy the tiles
                        g.tiles[gi] = tile;
                        match (&mut g.special, &this.special) {
                            (TilesSpecial::Tele(gs), TilesSpecial::Tele(ts)) => {
                                // copy the tele data
                                if !show_picker {
                                    gs.tele_tiles[gi] = ts.tele_tiles[si];
                                    let tgt = gs.tele_tiles[gi].type_ as i32;
                                    if is_valid_tele_tile(tgt) {
                                        if is_tele_tile_number_used(tgt, false) {
                                            self.tele_number = gs.tele_tiles[gi].number;
                                        } else if is_tele_tile_number_used(tgt, true) {
                                            self.tele_checkpoint_number = gs.tele_tiles[gi].number;
                                        }
                                    }
                                } else {
                                    let index = tile.index as i32;
                                    if is_valid_tele_tile(index)
                                        && is_tele_tile_number_used_any(index)
                                    {
                                        gs.tele_tiles[gi].type_ = tile.index;
                                        gs.tele_tiles[gi].number = if is_tele_tile_checkpoint(index)
                                        {
                                            self.tele_checkpoint_number
                                        } else {
                                            self.tele_number
                                        };
                                    }
                                }
                            }
                            (TilesSpecial::Speedup(gs), TilesSpecial::Speedup(ts)) => {
                                if !show_picker {
                                    gs.speedup_tiles[gi] = ts.speedup_tiles[si];
                                    let t = gs.speedup_tiles[gi];
                                    if is_valid_speedup_tile(t.type_ as i32) {
                                        self.speedup_angle = t.angle;
                                        self.speedup_force = t.force;
                                        self.speedup_max_speed = t.max_speed;
                                    }
                                } else if is_valid_speedup_tile(tile.index as i32) {
                                    let t = &mut gs.speedup_tiles[gi];
                                    t.type_ = tile.index;
                                    t.angle = self.speedup_angle;
                                    t.force = self.speedup_force;
                                    t.max_speed = self.speedup_max_speed;
                                }
                            }
                            (TilesSpecial::Switch(gs), TilesSpecial::Switch(ts)) => {
                                if !show_picker {
                                    gs.switch_tiles[gi] = ts.switch_tiles[si];
                                    let t = gs.switch_tiles[gi];
                                    if is_valid_switch_tile(t.type_ as i32) {
                                        self.switch_number = t.number;
                                        self.switch_delay = t.delay;
                                    }
                                } else if is_valid_switch_tile(tile.index as i32) {
                                    let t = &mut gs.switch_tiles[gi];
                                    t.type_ = tile.index;
                                    t.number = self.switch_number;
                                    t.delay = self.switch_delay;
                                    t.flags = tile.flags;
                                }
                            }
                            (TilesSpecial::Tune(gs), TilesSpecial::Tune(ts)) => {
                                if !show_picker {
                                    gs.tune_tiles[gi] = ts.tune_tiles[si];
                                    let t = gs.tune_tiles[gi];
                                    if is_valid_tune_tile(t.type_ as i32) {
                                        self.tuning_number = t.number;
                                    }
                                } else if is_valid_tune_tile(tile.index as i32) {
                                    let t = &mut gs.tune_tiles[gi];
                                    t.type_ = tile.index;
                                    t.number = self.tuning_number;
                                }
                            }
                            // the tileset picker of a physics layer is a
                            // plain tile layer with `m_Has*` set
                            (TilesSpecial::Tele(gs), _) if show_picker => {
                                let index = tile.index as i32;
                                if is_valid_tele_tile(index) && is_tele_tile_number_used_any(index)
                                {
                                    gs.tele_tiles[gi].type_ = tile.index;
                                    gs.tele_tiles[gi].number = if is_tele_tile_checkpoint(index) {
                                        self.tele_checkpoint_number
                                    } else {
                                        self.tele_number
                                    };
                                }
                            }
                            (TilesSpecial::Speedup(gs), _) if show_picker => {
                                if is_valid_speedup_tile(tile.index as i32) {
                                    let t = &mut gs.speedup_tiles[gi];
                                    t.type_ = tile.index;
                                    t.angle = self.speedup_angle;
                                    t.force = self.speedup_force;
                                    t.max_speed = self.speedup_max_speed;
                                }
                            }
                            (TilesSpecial::Switch(gs), _) if show_picker => {
                                if is_valid_switch_tile(tile.index as i32) {
                                    let t = &mut gs.switch_tiles[gi];
                                    t.type_ = tile.index;
                                    t.number = self.switch_number;
                                    t.delay = self.switch_delay;
                                    t.flags = tile.flags;
                                }
                            }
                            (TilesSpecial::Tune(gs), _) if show_picker => {
                                if is_valid_tune_tile(tile.index as i32) {
                                    let t = &mut gs.tune_tiles[gi];
                                    t.type_ = tile.index;
                                    t.number = self.tuning_number;
                                }
                            }
                            _ => {}
                        }
                    }
                }

                {
                    let g = grabbed.tiles_mut().unwrap();
                    match &mut g.special {
                        TilesSpecial::Tele(s) => {
                            s.tele_number = self.tele_number;
                            s.tele_checkpoint_number = self.tele_checkpoint_number;
                        }
                        TilesSpecial::Speedup(s) => {
                            s.speedup_force = self.speedup_force as i32;
                            s.speedup_max_speed = self.speedup_max_speed as i32;
                            s.speedup_angle = self.speedup_angle as i32;
                        }
                        TilesSpecial::Switch(s) => {
                            s.switch_number = self.switch_number;
                            s.switch_delay = self.switch_delay;
                        }
                        TilesSpecial::Tune(s) => s.tuning_number = self.tuning_number,
                        _ => {}
                    }
                    g.filename = tools_filename;
                }
                drop(l);
                brush.borrow_mut().add_layer(grabbed.into_ref());
                1
            }
            LayerKind::Quads(this) => {
                // create new layers
                let mut grabbed = Layer::new_quads(&brush_map);
                let mut quads = Vec::new();
                for quad in &this.quads {
                    let px = fx2f(quad.points[4].x);
                    let py = fx2f(quad.points[4].y);
                    if px > rect.x && px < rect.x + rect.w && py > rect.y && py < rect.y + rect.h {
                        let mut q = *quad;
                        for p in &mut q.points {
                            p.x -= f2fx(rect.x);
                            p.y -= f2fx(rect.y);
                        }
                        quads.push(q);
                    }
                }
                {
                    let g = grabbed.quads_mut().unwrap();
                    g.image = this.image;
                    g.quads = quads;
                }
                let empty = grabbed.quads().unwrap().quads.is_empty();
                drop(l);
                brush.borrow_mut().add_layer(grabbed.into_ref());
                (!empty) as i32
            }
            LayerKind::Sounds(this) => {
                // create new layer
                let mut grabbed = Layer::new_sounds(&brush_map);
                let mut sources = Vec::new();
                for source in &this.sources {
                    let sx = fx2f(source.position.x);
                    let sy = fx2f(source.position.y);
                    if sx > rect.x && sx < rect.x + rect.w && sy > rect.y && sy < rect.y + rect.h {
                        let mut s = *source;
                        s.position.x -= f2fx(rect.x);
                        s.position.y -= f2fx(rect.y);
                        sources.push(s);
                    }
                }
                {
                    let g = grabbed.sounds_mut().unwrap();
                    g.sound = this.sound;
                    g.sources = sources;
                }
                let empty = grabbed.sounds().unwrap().sources.is_empty();
                drop(l);
                brush.borrow_mut().add_layer(grabbed.into_ref());
                (!empty) as i32
            }
        }
    }

    /// `HasTile` with the through-cut lookup of `FillSelection` and
    /// `BrushDraw`.
    fn has_tile_through_cut(&self, layer: &Layer, fx: i32, fy: i32, through_cut: bool) -> bool {
        let mut has_tile = layer.get_tile(fx, fy).index != 0;
        if through_cut {
            let t = layer.tiles().unwrap();
            if t.has_game
                && let Some(front) = self.map().front_layer()
            {
                has_tile = has_tile || front.borrow().get_tile(fx, fy).index != 0;
            } else if t.has_front {
                let game = self.map().game_layer().unwrap();
                has_tile = has_tile || game.borrow().get_tile(fx, fy).index != 0;
            }
        }
        has_tile
    }

    /// `FillSelection`.
    pub(crate) fn fill_selection(
        &mut self,
        layer: &LayerRef,
        empty: bool,
        brush: Option<&LayerRef>,
        mut rect: UiRect,
    ) {
        {
            let l = layer.borrow();
            if l.readonly
                || l.type_ != LAYERTYPE_TILES
                || (!empty && brush.is_none_or(|b| b.borrow().type_ != LAYERTYPE_TILES))
            {
                return;
            }
            l.tiles().unwrap().snap(&mut rect);
        }

        let (sx, sy, w, h, special) = {
            let l = layer.borrow();
            let t = l.tiles().unwrap();
            let special = match t.special {
                TilesSpecial::Tele(_) => 1,
                TilesSpecial::Speedup(_) => 2,
                TilesSpecial::Switch(_) => 3,
                TilesSpecial::Tune(_) => 4,
                _ => 0,
            };
            (
                t.convert_x(rect.x),
                t.convert_y(rect.y),
                t.convert_x(rect.w),
                t.convert_y(rect.h),
                special,
            )
        };

        // `pLt`: the brush layer (a copy, so the target can be borrowed)
        let lt = brush.map(|b| {
            let b = b.borrow();
            (b.tiles().unwrap().clone(), Self::layer_is_empty(&b))
        });
        let brush_empty = lt.as_ref().is_none_or(|(_, e)| *e);
        let destructive = self.brush_draw_destructive || empty || brush_empty;
        let allow_unused = self.is_allow_place_unused_tiles();
        let (lw, lh) = lt
            .as_ref()
            .map(|(t, _)| (t.width, t.height))
            .unwrap_or((1, 1));
        let (tw, th) = {
            let l = layer.borrow();
            let t = l.tiles().unwrap();
            (t.width, t.height)
        };

        for y in 0..h {
            for x in 0..w {
                let fx = x + sx;
                let fy = y + sy;
                if fx < 0 || fx >= tw || fy < 0 || fy >= th {
                    continue;
                }

                if special == 0 {
                    // `CLayerTiles::FillSelection`
                    let through_cut = !empty
                        && lt.as_ref().unwrap().0.tile(x % lw, y % lh).index as i32
                            == TILE_THROUGH_CUT;
                    let has_tile = self.has_tile_through_cut(&layer.borrow(), fx, fy, through_cut);
                    if !destructive && has_tile {
                        continue;
                    }
                    let tile = if empty {
                        tile_of(TILE_AIR)
                    } else {
                        let lt = &lt.as_ref().unwrap().0;
                        lt.tiles[((y * lw + x % lw) % (lw * lh)) as usize]
                    };
                    self.tiles_set_tile(layer, fx, fy, tile);
                    continue;
                }

                if !destructive && layer.borrow().get_tile(fx, fy).index != 0 {
                    continue;
                }

                let src = if empty {
                    0
                } else {
                    ((y * lw + x % lw) % (lw * lh)) as usize
                };
                let tgt = (fy * tw + fx) as usize;
                let src_tile = lt.as_ref().map(|(t, _)| t.tiles[src]).unwrap_or_default();
                let src_valid = |f: fn(i32) -> bool| f(src_tile.index as i32);
                let mut warn = false;
                {
                    let mut l = layer.borrow_mut();
                    let t = l.tiles_mut().unwrap();
                    let mut sp = std::mem::replace(&mut t.special, TilesSpecial::None);
                    match &mut sp {
                        TilesSpecial::Tele(s) => {
                            let previous = tele_data(&s.tele_tiles[tgt], &t.tiles[tgt]);
                            if empty || (!allow_unused && !src_valid(is_valid_tele_tile)) {
                                t.tiles[tgt].index = 0;
                                s.tele_tiles[tgt].type_ = 0;
                                s.tele_tiles[tgt].number = 0;
                                warn = !empty;
                            } else {
                                let (blt, _) = lt.as_ref().unwrap();
                                t.tiles[tgt] = src_tile;
                                if blt.has_tele && t.tiles[tgt].index > 0 {
                                    let bs = match &blt.special {
                                        TilesSpecial::Tele(bs) => Some(bs),
                                        _ => None,
                                    };
                                    let src_number =
                                        bs.map(|b| b.tele_tiles[src].number).unwrap_or(0);
                                    let (b_num, b_cp) = bs
                                        .map(|b| (b.tele_number, b.tele_checkpoint_number))
                                        .unwrap_or((0, 0));
                                    s.tele_tiles[tgt].type_ = t.tiles[tgt].index;
                                    let idx = t.tiles[tgt].index as i32;
                                    let is_checkpoint = is_tele_tile_checkpoint(idx);
                                    s.tele_tiles[tgt].number = if !is_checkpoint
                                        && !is_tele_tile_number_used(idx, false)
                                    {
                                        // Tele tile number is unused. Set a known value which is not 0,
                                        // as tiles with number 0 would be ignored by previous versions.
                                        255
                                    } else if !is_checkpoint
                                        && ((src_number == 0 && self.tele_number != 0)
                                            || self.tele_number != b_num)
                                    {
                                        self.tele_number
                                    } else if is_checkpoint
                                        && ((src_number == 0 && self.tele_checkpoint_number != 0)
                                            || self.tele_checkpoint_number != b_cp)
                                    {
                                        self.tele_checkpoint_number
                                    } else {
                                        src_number
                                    };
                                } else {
                                    t.tiles[tgt].index = 0;
                                    s.tele_tiles[tgt].type_ = 0;
                                    s.tele_tiles[tgt].number = 0;
                                }
                            }
                            let current = tele_data(&s.tele_tiles[tgt], &t.tiles[tgt]);
                            record_special(&mut s.history, fx, fy, previous, current);
                        }
                        TilesSpecial::Speedup(s) => {
                            let previous = speedup_data(&s.speedup_tiles[tgt], &t.tiles[tgt]);
                            // no speed up tile chosen: reset
                            if empty || (!allow_unused && !src_valid(is_valid_speedup_tile)) {
                                t.tiles[tgt].index = 0;
                                let st = &mut s.speedup_tiles[tgt];
                                st.force = 0;
                                st.angle = 0;
                                st.max_speed = 0;
                                st.type_ = 0;
                                warn = !empty;
                            } else {
                                let (blt, _) = lt.as_ref().unwrap();
                                t.tiles[tgt] = src_tile;
                                if blt.has_speedup && t.tiles[tgt].index > 0 {
                                    let bs = match &blt.special {
                                        TilesSpecial::Speedup(bs) => Some(bs),
                                        _ => None,
                                    };
                                    let bsrc = bs.map(|b| b.speedup_tiles[src]).unwrap_or_default();
                                    let (bf, ba, bm) = bs
                                        .map(|b| {
                                            (b.speedup_force, b.speedup_angle, b.speedup_max_speed)
                                        })
                                        .unwrap_or((0, 0, 0));
                                    let st = &mut s.speedup_tiles[tgt];
                                    st.type_ = t.tiles[tgt].index;
                                    st.force = if (bsrc.force == 0 && self.speedup_force != 0)
                                        || self.speedup_force as i32 != bf
                                    {
                                        self.speedup_force
                                    } else {
                                        bsrc.force
                                    };
                                    st.angle = if (bsrc.angle == 0 && self.speedup_angle != 0)
                                        || self.speedup_angle as i32 != ba
                                    {
                                        self.speedup_angle
                                    } else {
                                        bsrc.angle
                                    };
                                    st.max_speed = if (bsrc.max_speed == 0
                                        && self.speedup_max_speed != 0)
                                        || self.speedup_max_speed as i32 != bm
                                    {
                                        self.speedup_max_speed
                                    } else {
                                        bsrc.max_speed
                                    };
                                } else {
                                    t.tiles[tgt].index = 0;
                                    let st = &mut s.speedup_tiles[tgt];
                                    st.force = 0;
                                    st.angle = 0;
                                    st.max_speed = 0;
                                    st.type_ = 0;
                                }
                            }
                            let current = speedup_data(&s.speedup_tiles[tgt], &t.tiles[tgt]);
                            record_special(&mut s.history, fx, fy, previous, current);
                        }
                        TilesSpecial::Switch(s) => {
                            let previous = switch_data(&s.switch_tiles[tgt], &t.tiles[tgt]);
                            if empty || (!allow_unused && !src_valid(is_valid_switch_tile)) {
                                t.tiles[tgt].index = 0;
                                let st = &mut s.switch_tiles[tgt];
                                st.type_ = 0;
                                st.number = 0;
                                st.delay = 0;
                                warn = !empty;
                            } else {
                                let (blt, _) = lt.as_ref().unwrap();
                                t.tiles[tgt] = src_tile;
                                s.switch_tiles[tgt].type_ = t.tiles[tgt].index;
                                if blt.has_switch && t.tiles[tgt].index > 0 {
                                    let bs = match &blt.special {
                                        TilesSpecial::Switch(bs) => Some(bs),
                                        _ => None,
                                    };
                                    let bsrc = bs.map(|b| b.switch_tiles[src]).unwrap_or_default();
                                    let (bn, bd) = bs
                                        .map(|b| (b.switch_number, b.switch_delay))
                                        .unwrap_or((0, 0));
                                    let st = &mut s.switch_tiles[tgt];
                                    let ty = st.type_ as i32;
                                    st.number = if !is_switch_tile_number_used(ty) {
                                        0
                                    } else if bsrc.number == 0 || self.switch_number != bn {
                                        self.switch_number
                                    } else {
                                        bsrc.number
                                    };
                                    st.delay = if !is_switch_tile_delay_used(ty) {
                                        0
                                    } else if bsrc.delay == 0 || self.switch_delay != bd {
                                        self.switch_delay
                                    } else {
                                        bsrc.delay
                                    };
                                    st.flags = if !is_switch_tile_flags_used(ty) {
                                        0
                                    } else {
                                        bsrc.flags
                                    };
                                } else {
                                    t.tiles[tgt].index = 0;
                                    let st = &mut s.switch_tiles[tgt];
                                    st.type_ = 0;
                                    st.number = 0;
                                    st.delay = 0;
                                }
                            }
                            let current = switch_data(&s.switch_tiles[tgt], &t.tiles[tgt]);
                            record_special(&mut s.history, fx, fy, previous, current);
                        }
                        TilesSpecial::Tune(s) => {
                            let previous = tune_data(&s.tune_tiles[tgt], &t.tiles[tgt]);
                            if empty || (!allow_unused && !src_valid(is_valid_tune_tile)) {
                                t.tiles[tgt].index = 0;
                                s.tune_tiles[tgt].type_ = 0;
                                s.tune_tiles[tgt].number = 0;
                                warn = !empty;
                            } else {
                                let (blt, _) = lt.as_ref().unwrap();
                                t.tiles[tgt] = src_tile;
                                if blt.has_tune && t.tiles[tgt].index > 0 {
                                    let bs = match &blt.special {
                                        TilesSpecial::Tune(bs) => Some(bs),
                                        _ => None,
                                    };
                                    let bn = bs.map(|b| b.tune_tiles[src].number).unwrap_or(0);
                                    let btn = bs.map(|b| b.tuning_number).unwrap_or(0);
                                    s.tune_tiles[tgt].type_ = t.tiles[tgt].index;
                                    s.tune_tiles[tgt].number = if (bn == 0
                                        && self.tuning_number != 0)
                                        || self.tuning_number != btn
                                    {
                                        self.tuning_number
                                    } else {
                                        bn
                                    };
                                } else {
                                    t.tiles[tgt].index = 0;
                                    s.tune_tiles[tgt].type_ = 0;
                                    s.tune_tiles[tgt].number = 0;
                                }
                            }
                            let current = tune_data(&s.tune_tiles[tgt], &t.tiles[tgt]);
                            record_special(&mut s.history, fx, fy, previous, current);
                        }
                        _ => unreachable!(),
                    }
                    t.special = sp;
                }
                if warn {
                    self.show_prevent_unused_tiles_warning();
                }
            }
        }
        self.flag_modified(layer, sx, sy, w, h);
    }

    /// `BrushDraw`.
    pub(crate) fn brush_draw(&mut self, layer: &LayerRef, brush: &LayerRef, world: Vec2) {
        if layer.borrow().readonly {
            return;
        }
        match layer.borrow().type_ {
            LAYERTYPE_TILES => {}
            LAYERTYPE_QUADS | LAYERTYPE_SOUNDS => {
                // `CLayer::BrushDraw` does nothing for quads and sounds
                return;
            }
            _ => return,
        }

        let (bt, brush_empty) = {
            let b = brush.borrow();
            (b.tiles().unwrap().clone(), Self::layer_is_empty(&b))
        };
        let (sx, sy, tw, th, special) = {
            let l = layer.borrow();
            let t = l.tiles().unwrap();
            let special = match t.special {
                TilesSpecial::Tele(_) => 1,
                TilesSpecial::Speedup(_) => 2,
                TilesSpecial::Switch(_) => 3,
                TilesSpecial::Tune(_) => 4,
                _ => 0,
            };
            (
                t.convert_x(world.x),
                t.convert_y(world.y),
                t.width,
                t.height,
                special,
            )
        };

        if bt.filename != self.tools_map.filename {
            match &bt.special {
                TilesSpecial::Tele(s) if special == 1 => self.tele_number = s.tele_number,
                TilesSpecial::Speedup(s) if special == 2 => {
                    self.speedup_angle = s.speedup_angle as i16;
                    self.speedup_force = s.speedup_force as u8;
                    self.speedup_max_speed = s.speedup_max_speed as u8;
                }
                TilesSpecial::Switch(s) if special == 3 => {
                    self.switch_number = s.switch_number;
                    self.switch_delay = s.switch_delay;
                }
                TilesSpecial::Tune(s) if special == 4 => self.tuning_number = s.tuning_number,
                _ => {}
            }
        }

        let destructive = self.brush_draw_destructive || brush_empty;
        let allow_unused = self.is_allow_place_unused_tiles();

        for y in 0..bt.height {
            for x in 0..bt.width {
                let fx = x + sx;
                let fy = y + sy;
                if fx < 0 || fx >= tw || fy < 0 || fy >= th {
                    continue;
                }

                if special == 0 {
                    // `CLayerTiles::BrushDraw`
                    let through_cut = bt.tile(x, y).index as i32 == TILE_THROUGH_CUT;
                    let has_tile = self.has_tile_through_cut(&layer.borrow(), fx, fy, through_cut);
                    if !destructive && has_tile {
                        continue;
                    }
                    self.tiles_set_tile(layer, fx, fy, bt.tile(x, y));
                    continue;
                }

                if !destructive && layer.borrow().get_tile(fx, fy).index != 0 {
                    continue;
                }

                let src = (y * bt.width + x) as usize;
                let tgt = (fy * tw + fx) as usize;
                let src_tile = bt.tiles[src];
                let src_index = src_tile.index as i32;
                let mut warn = false;
                {
                    let mut l = layer.borrow_mut();
                    let t = l.tiles_mut().unwrap();
                    let mut sp = std::mem::replace(&mut t.special, TilesSpecial::None);
                    match &mut sp {
                        TilesSpecial::Tele(s) => {
                            let previous = tele_data(&s.tele_tiles[tgt], &t.tiles[tgt]);
                            let bs = match &bt.special {
                                TilesSpecial::Tele(bs) => Some(bs),
                                _ => None,
                            };
                            let mut skip = false;
                            if (allow_unused || is_valid_tele_tile(src_index))
                                && src_index != TILE_AIR
                            {
                                let is_checkpoint = is_tele_tile_checkpoint(src_index);
                                let src_number = bs.map(|b| b.tele_tiles[src].number).unwrap_or(0);
                                if !is_checkpoint && !is_tele_tile_number_used(src_index, false) {
                                    // Tele tile number is unused. Set a known value which is not 0,
                                    // as tiles with number 0 would be ignored by previous versions.
                                    s.tele_tiles[tgt].number = 255;
                                } else if src_number != 0 {
                                    s.tele_tiles[tgt].number = src_number;
                                } else if (!is_checkpoint && self.tele_number == 0)
                                    || (is_checkpoint && self.tele_checkpoint_number == 0)
                                {
                                    s.tele_tiles[tgt].number = 0;
                                    s.tele_tiles[tgt].type_ = 0;
                                    t.tiles[tgt].index = 0;
                                    skip = true;
                                } else {
                                    s.tele_tiles[tgt].number = if is_checkpoint {
                                        self.tele_checkpoint_number
                                    } else {
                                        self.tele_number
                                    };
                                }
                                if !skip {
                                    s.tele_tiles[tgt].type_ = src_tile.index;
                                    t.tiles[tgt].index = src_tile.index;
                                }
                            } else {
                                s.tele_tiles[tgt].number = 0;
                                s.tele_tiles[tgt].type_ = 0;
                                t.tiles[tgt].index = 0;
                                warn = src_index != TILE_AIR;
                            }
                            let current = tele_data(&s.tele_tiles[tgt], &t.tiles[tgt]);
                            record_special(&mut s.history, fx, fy, previous, current);
                        }
                        TilesSpecial::Speedup(s) => {
                            let previous = speedup_data(&s.speedup_tiles[tgt], &t.tiles[tgt]);
                            let bs = match &bt.special {
                                TilesSpecial::Speedup(bs) => Some(bs),
                                _ => None,
                            };
                            let (bf, ba, bm) = bs
                                .map(|b| (b.speedup_force, b.speedup_angle, b.speedup_max_speed))
                                .unwrap_or((0, 0, 0));
                            let bsrc = bs.map(|b| b.speedup_tiles[src]).unwrap_or_default();
                            let st = &mut s.speedup_tiles[tgt];
                            if (allow_unused || is_valid_speedup_tile(src_index))
                                && src_index != TILE_AIR
                            {
                                if self.speedup_angle as i32 != ba
                                    || self.speedup_force as i32 != bf
                                    || self.speedup_max_speed as i32 != bm
                                {
                                    st.force = self.speedup_force;
                                    st.max_speed = self.speedup_max_speed;
                                    st.angle = self.speedup_angle;
                                    st.type_ = src_tile.index;
                                    t.tiles[tgt].index = src_tile.index;
                                } else if bsrc.force != 0 {
                                    st.force = bsrc.force;
                                    st.angle = bsrc.angle;
                                    st.max_speed = bsrc.max_speed;
                                    st.type_ = src_tile.index;
                                    t.tiles[tgt].index = src_tile.index;
                                } else if self.speedup_force != 0 {
                                    st.force = self.speedup_force;
                                    st.max_speed = self.speedup_max_speed;
                                    st.angle = self.speedup_angle;
                                    st.type_ = src_tile.index;
                                    t.tiles[tgt].index = src_tile.index;
                                } else {
                                    st.force = 0;
                                    st.max_speed = 0;
                                    st.angle = 0;
                                    st.type_ = 0;
                                    t.tiles[tgt].index = 0;
                                }
                            } else {
                                st.force = 0;
                                st.max_speed = 0;
                                st.angle = 0;
                                st.type_ = 0;
                                t.tiles[tgt].index = 0;
                                warn = src_index != TILE_AIR;
                            }
                            let current = speedup_data(&s.speedup_tiles[tgt], &t.tiles[tgt]);
                            record_special(&mut s.history, fx, fy, previous, current);
                        }
                        TilesSpecial::Switch(s) => {
                            let previous = switch_data(&s.switch_tiles[tgt], &t.tiles[tgt]);
                            let bs = match &bt.special {
                                TilesSpecial::Switch(bs) => Some(bs),
                                _ => None,
                            };
                            let (bn, bd) = bs
                                .map(|b| (b.switch_number, b.switch_delay))
                                .unwrap_or((0, 0));
                            let bsrc = bs.map(|b| b.switch_tiles[src]).unwrap_or_default();
                            let st = &mut s.switch_tiles[tgt];
                            if (allow_unused || is_valid_switch_tile(src_index))
                                && src_index != TILE_AIR
                            {
                                if self.switch_number != bn || self.switch_delay != bd {
                                    st.number = self.switch_number;
                                    st.delay = self.switch_delay;
                                } else if bsrc.number != 0 {
                                    st.number = bsrc.number;
                                    st.delay = bsrc.delay;
                                } else {
                                    st.number = self.switch_number;
                                    st.delay = self.switch_delay;
                                }
                                st.type_ = src_tile.index;
                                st.flags = src_tile.flags;
                                t.tiles[tgt].index = src_tile.index;
                                t.tiles[tgt].flags = src_tile.flags;
                                if !is_switch_tile_flags_used(src_index) {
                                    st.flags = 0;
                                }
                                if !is_switch_tile_number_used(src_index) {
                                    st.number = 0;
                                }
                                if !is_switch_tile_delay_used(src_index) {
                                    st.delay = 0;
                                }
                            } else {
                                st.number = 0;
                                st.type_ = 0;
                                st.flags = 0;
                                st.delay = 0;
                                t.tiles[tgt].index = 0;
                                warn = src_index != TILE_AIR;
                            }
                            let current = switch_data(&s.switch_tiles[tgt], &t.tiles[tgt]);
                            record_special(&mut s.history, fx, fy, previous, current);
                        }
                        TilesSpecial::Tune(s) => {
                            let previous = tune_data(&s.tune_tiles[tgt], &t.tiles[tgt]);
                            let bs = match &bt.special {
                                TilesSpecial::Tune(bs) => Some(bs),
                                _ => None,
                            };
                            let btn = bs.map(|b| b.tuning_number).unwrap_or(0);
                            let bn = bs.map(|b| b.tune_tiles[src].number).unwrap_or(0);
                            let mut skip = false;
                            if (allow_unused || is_valid_tune_tile(src_index))
                                && src_index != TILE_AIR
                            {
                                if self.tuning_number != btn {
                                    s.tune_tiles[tgt].number = self.tuning_number;
                                } else if bn != 0 {
                                    s.tune_tiles[tgt].number = bn;
                                } else if self.tuning_number == 0 {
                                    s.tune_tiles[tgt].number = 0;
                                    s.tune_tiles[tgt].type_ = 0;
                                    t.tiles[tgt].index = 0;
                                    skip = true;
                                } else {
                                    s.tune_tiles[tgt].number = self.tuning_number;
                                }
                                if !skip {
                                    s.tune_tiles[tgt].type_ = src_tile.index;
                                    t.tiles[tgt].index = src_tile.index;
                                }
                            } else {
                                s.tune_tiles[tgt].number = 0;
                                s.tune_tiles[tgt].type_ = 0;
                                t.tiles[tgt].index = 0;
                                warn = src_index != TILE_AIR;
                            }
                            let current = tune_data(&s.tune_tiles[tgt], &t.tiles[tgt]);
                            record_special(&mut s.history, fx, fy, previous, current);
                        }
                        _ => unreachable!(),
                    }
                    t.special = sp;
                }
                if warn {
                    self.show_prevent_unused_tiles_warning();
                }
            }
        }
        self.flag_modified(layer, sx, sy, bt.width, bt.height);
    }

    /// `BrushPlace` of quads and sounds layers.
    pub(crate) fn brush_place(&mut self, layer: &LayerRef, brush: &LayerRef, world: Vec2) {
        enum Placed {
            Quads(Vec<Quad>),
            Sounds(Vec<SoundSource>),
        }
        let b = brush.borrow();
        let mut l = layer.borrow_mut();
        let readonly = l.readonly;
        let map = l.map.clone();
        let placed = match (&mut l.kind, &b.kind) {
            (LayerKind::Quads(q), LayerKind::Quads(bq)) => {
                if readonly {
                    return;
                }
                let mut added = Vec::with_capacity(bq.quads.len());
                for quad in &bq.quads {
                    let mut n = *quad;
                    for p in &mut n.points {
                        p.x += f2fx(world.x);
                        p.y += f2fx(world.y);
                    }
                    added.push(n);
                }
                q.quads.extend_from_slice(&added);
                Placed::Quads(added)
            }
            (LayerKind::Sounds(s), LayerKind::Sounds(bs)) => {
                let mut added = Vec::with_capacity(bs.sources.len());
                for source in &bs.sources {
                    let mut n = *source;
                    n.position.x += f2fx(world.x);
                    n.position.y += f2fx(world.y);
                    added.push(n);
                }
                s.sources.extend_from_slice(&added);
                Placed::Sounds(added)
            }
            _ => return,
        };
        drop(l);
        drop(b);
        let (group, layer_index) = {
            let m = self.map();
            (m.selected_group, m.selected_layers[0])
        };
        let action: crate::history::ActionBox = match placed {
            Placed::Quads(added) => Box::new(crate::history::ActionQuadPlace::new(
                self.map(),
                group,
                layer_index,
                added,
            )),
            Placed::Sounds(added) => Box::new(crate::history::ActionSoundPlace::new(
                self.map(),
                group,
                layer_index,
                added,
            )),
        };
        self.record_action(crate::history::HistoryType::Editor, action);
        map.on_modify();
    }

    /// `CLayerTiles::ShowInfo`.
    pub(crate) fn tiles_show_info(&self, ui: &mut UiCtx<'_>, layer: &Layer) {
        let t = layer.tiles().unwrap();
        let gfx = &mut *ui.gfx;
        let screen = gfx.screen();
        let font = self.debug_font_texture(gfx);
        gfx.texture_set(font);
        gfx.quads_begin();

        let start_y = 0.max((screen.top_left.y / 32.0) as i32 - 1);
        let start_x = 0.max((screen.top_left.x / 32.0) as i32 - 1);
        let end_y = ((screen.bottom_right.y / 32.0) as i32 + 1).min(t.height);
        let end_x = ((screen.bottom_right.x / 32.0) as i32 + 1).min(t.width);

        for y in start_y..end_y {
            let mut x = start_x;
            while x < end_x {
                let tile = t.tiles[(x + y * t.width) as usize];
                if tile.index != 0 {
                    let text = if self.show_tile_info == crate::editor::ShowTile::Hexadecimal {
                        format!("{:02X}", tile.index)
                    } else {
                        format!("{}", tile.index)
                    };
                    gfx.quads_text(x as f32 * 32.0, y as f32 * 32.0, 16.0, text.as_bytes());

                    let flags: String = [
                        if tile.flags as i32 & TILEFLAG_XFLIP != 0 {
                            'X'
                        } else {
                            ' '
                        },
                        if tile.flags as i32 & TILEFLAG_YFLIP != 0 {
                            'Y'
                        } else {
                            ' '
                        },
                        if tile.flags as i32 & TILEFLAG_ROTATE != 0 {
                            'R'
                        } else {
                            ' '
                        },
                    ]
                    .iter()
                    .collect();
                    gfx.quads_text(
                        x as f32 * 32.0,
                        y as f32 * 32.0 + 16.0,
                        16.0,
                        flags.as_bytes(),
                    );
                }
                x += tile.skip as i32;
                x += 1;
            }
        }

        gfx.quads_end();
        gfx.map_screen(screen);
    }
}

/// `Rc::ptr_eq` for optional layers.
pub(crate) fn same_layer(a: &Option<LayerRef>, b: &LayerRef) -> bool {
    a.as_ref().is_some_and(|a| Rc::ptr_eq(a, b))
}
