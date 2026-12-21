//! Port of `mapitems/layer.{h,cpp}`, the data parts of `layer_tiles`,
//! `layer_quads`, `layer_sounds` and the physics layers (`layer_game`,
//! `layer_front`, `layer_tele`, `layer_speedup`, `layer_switch`,
//! `layer_tune`).
//!
//! The C++ class hierarchy (`CLayer` → `CLayerTiles` → `CLayerTele`, ...)
//! becomes one [`Layer`] with a [`LayerKind`], and for tile layers a
//! [`TilesSpecial`] for the physics layer subclasses. As in C++,
//! `Duplicate` of a game or front layer slices it to a plain tiles layer
//! that keeps its `m_HasGame`/`m_HasFront` flag.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use renet_map::mapitems::{
    Color, LAYERTYPE_QUADS, LAYERTYPE_SOUNDS, LAYERTYPE_TILES, Quad, SOUNDSHAPE_CIRCLE,
    SoundSource, SpeedupTile, SwitchTile, TeleTile, Tile, TuneTile,
};
use renet_map::math::{IVec2, f2fx, fx2f};

use crate::env::MapHandle;

pub type LayerRef = Rc<RefCell<Layer>>;

/// `i2fx`.
pub fn i2fx(v: i32) -> i32 {
    v.wrapping_mul(1 << 10)
}

/// `str_copy` into a `char[Size]` buffer.
pub fn str_copy_sized(s: &str, size: usize) -> String {
    renet_console::cstr::copy_trunc_str(s, size)
}

/// `STileStateChange`.
#[derive(Clone, Copy, Debug, Default)]
pub struct TileStateChange {
    pub changed: bool,
    pub previous: Tile,
    pub current: Tile,
}

/// `EditorTileStateChangeHistory<T>`: `std::map<int, std::map<int, T>>`
/// keyed by y then x.
pub type TileStateChangeHistory<T> = BTreeMap<i32, BTreeMap<i32, T>>;

/// The data of `STeleTileStateChange::SData` and the other physics state
/// changes (`m_Number`, `m_Type`, ...): the fields each layer records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpecialTileData {
    pub number: i32,
    pub type_: i32,
    pub flags: i32,
    pub delay: i32,
    pub force: i32,
    pub angle: i32,
    pub max_speed: i32,
    pub index: i32,
}

/// `S*TileStateChange` of the physics layers.
#[derive(Clone, Copy, Debug, Default)]
pub struct SpecialTileStateChange {
    pub changed: bool,
    pub previous: SpecialTileData,
    pub current: SpecialTileData,
}

/// `CLayerTele`'s own members.
#[derive(Clone, Debug)]
pub struct LayerTele {
    pub tele_tiles: Vec<TeleTile>,
    pub tele_number: u8,
    pub tele_checkpoint_number: u8,
    pub goto_tele_offset: i32,
    pub goto_tele_last_pos: IVec2,
    pub history: TileStateChangeHistory<SpecialTileStateChange>,
}

/// `CLayerSpeedup`'s own members.
#[derive(Clone, Debug)]
pub struct LayerSpeedup {
    pub speedup_tiles: Vec<SpeedupTile>,
    pub speedup_force: i32,
    pub speedup_max_speed: i32,
    pub speedup_angle: i32,
    pub history: TileStateChangeHistory<SpecialTileStateChange>,
}

/// `CLayerSwitch`'s own members.
#[derive(Clone, Debug)]
pub struct LayerSwitch {
    pub switch_tiles: Vec<SwitchTile>,
    pub switch_number: u8,
    pub switch_delay: u8,
    pub goto_switch_offset: i32,
    pub goto_switch_last_pos: IVec2,
    pub history: TileStateChangeHistory<SpecialTileStateChange>,
}

/// `CLayerTune`'s own members.
#[derive(Clone, Debug)]
pub struct LayerTune {
    pub tune_tiles: Vec<TuneTile>,
    pub tuning_number: u8,
    pub goto_tune_offset: i32,
    pub goto_tune_last_pos: IVec2,
    pub history: TileStateChangeHistory<SpecialTileStateChange>,
}

/// Which `CLayerTiles` subclass a tile layer is.
#[derive(Clone, Debug)]
pub enum TilesSpecial {
    /// `CLayerTiles` (also a sliced copy of a game or front layer).
    None,
    /// `CLayerGame`.
    Game,
    /// `CLayerFront`.
    Front,
    /// `CLayerTele`.
    Tele(LayerTele),
    /// `CLayerSpeedup`.
    Speedup(LayerSpeedup),
    /// `CLayerSwitch`.
    Switch(LayerSwitch),
    /// `CLayerTune`.
    Tune(LayerTune),
}

/// `CLayerTiles`.
#[derive(Clone, Debug)]
pub struct LayerTiles {
    pub has_game: bool,
    pub image: i32,
    pub width: i32,
    pub height: i32,
    pub color: Color,
    pub color_env: i32,
    pub color_env_offset: i32,
    pub tiles: Vec<Tile>,

    // DDRace
    pub fill_game_tile: i32,
    pub live_game_tiles: bool,
    pub automapper_config: i32,
    pub automapper_reference: i32,
    pub seed: i32,
    pub auto_automapper: bool,
    pub has_tele: bool,
    pub has_speedup: bool,
    pub has_front: bool,
    pub has_switch: bool,
    pub has_tune: bool,
    pub filename: String,
    pub known_text_mode_layer: bool,
    pub render_overlays: bool,

    pub tiles_history: TileStateChangeHistory<TileStateChange>,

    pub special: TilesSpecial,
}

/// `CLayerQuads`.
#[derive(Clone, Debug)]
pub struct LayerQuads {
    pub image: i32,
    pub quads: Vec<Quad>,
}

/// `CLayerSounds`.
#[derive(Clone, Debug)]
pub struct LayerSounds {
    pub sound: i32,
    pub sources: Vec<SoundSource>,
}

#[derive(Clone, Debug)]
pub enum LayerKind {
    Tiles(LayerTiles),
    Quads(LayerQuads),
    Sounds(LayerSounds),
}

/// `CLayer`.
pub struct Layer {
    /// `CMapObject::m_pMap`.
    pub map: MapHandle,
    pub type_: i32,
    /// `char m_aName[12]`.
    pub name: String,
    pub flags: i32,
    pub readonly: bool,
    pub visible: bool,
    pub kind: LayerKind,
}

impl LayerTiles {
    pub(crate) fn new(w: i32, h: i32) -> Self {
        LayerTiles {
            has_game: false,
            image: -1,
            width: w,
            height: h,
            color: Color::new(255, 255, 255, 255),
            color_env: -1,
            color_env_offset: 0,
            tiles: vec![Tile::default(); (w.max(0) as usize) * (h.max(0) as usize)],
            fill_game_tile: -1,
            live_game_tiles: false,
            automapper_config: -1,
            automapper_reference: -1,
            seed: 0,
            auto_automapper: false,
            has_tele: false,
            has_speedup: false,
            has_front: false,
            has_switch: false,
            has_tune: false,
            filename: String::new(),
            known_text_mode_layer: false,
            render_overlays: true,
            tiles_history: BTreeMap::new(),
            special: TilesSpecial::None,
        }
    }

    /// `CLayerTiles(const CLayerTiles &)`: the members the copy constructor
    /// copies; the others get their defaults.
    fn copy_base(&self) -> Self {
        LayerTiles {
            has_game: self.has_game,
            image: self.image,
            width: self.width,
            height: self.height,
            color: self.color,
            color_env: self.color_env,
            color_env_offset: self.color_env_offset,
            tiles: self.tiles.clone(),
            fill_game_tile: -1,
            live_game_tiles: false,
            automapper_config: self.automapper_config,
            automapper_reference: self.automapper_reference,
            seed: self.seed,
            auto_automapper: self.auto_automapper,
            has_tele: self.has_tele,
            has_speedup: self.has_speedup,
            has_front: self.has_front,
            has_switch: self.has_switch,
            has_tune: self.has_tune,
            filename: self.filename.clone(),
            known_text_mode_layer: false,
            render_overlays: true,
            tiles_history: BTreeMap::new(),
            special: TilesSpecial::None,
        }
    }

    fn area(&self) -> usize {
        (self.width.max(0) as usize) * (self.height.max(0) as usize)
    }

    /// `CLayerTiles::GetTile` (without the game layer's through-cut lookup,
    /// see [`Layer::get_tile`]).
    pub fn tile(&self, x: i32, y: i32) -> Tile {
        self.tiles[(y * self.width + x) as usize]
    }

    /// `SetTileIgnoreHistory`.
    pub fn set_tile_ignore_history(&mut self, x: i32, y: i32, tile: Tile) {
        let w = self.width;
        self.tiles[(y * w + x) as usize] = tile;
    }

    /// `RecordStateChange`.
    pub fn record_state_change(&mut self, x: i32, y: i32, previous: Tile, tile: Tile) {
        let change = self
            .tiles_history
            .entry(y)
            .or_default()
            .entry(x)
            .or_default();
        if change.changed {
            change.current = tile;
        } else {
            *change = TileStateChange {
                changed: true,
                previous,
                current: tile,
            };
        }
    }

    /// `ClearHistory`.
    pub fn clear_history(&mut self) {
        self.tiles_history.clear();
        match &mut self.special {
            TilesSpecial::Tele(t) => t.history.clear(),
            TilesSpecial::Speedup(t) => t.history.clear(),
            TilesSpecial::Switch(t) => t.history.clear(),
            TilesSpecial::Tune(t) => t.history.clear(),
            _ => {}
        }
    }

    /// `MakePalette`.
    pub fn make_palette(&mut self) {
        for y in 0..self.height {
            for x in 0..self.width {
                self.tiles[(y * self.width + x) as usize].index = (y * 16 + x) as u8;
            }
        }
    }

    /// `ConvertX`.
    pub fn convert_x(&self, x: f32) -> i32 {
        (x / 32.0) as i32
    }

    /// `ConvertY`.
    pub fn convert_y(&self, y: f32) -> i32 {
        (y / 32.0) as i32
    }

    pub fn is_physics(&self) -> bool {
        self.has_game
            || self.has_front
            || self.has_tele
            || self.has_speedup
            || self.has_tune
            || self.has_switch
    }
}

impl LayerQuads {
    /// `CLayerQuads::NewQuad`. The caller calls `OnModify`.
    pub fn new_quad(&mut self, x: i32, y: i32, width: i32, height: i32) -> &mut Quad {
        self.quads.push(Quad::default());
        let quad = self.quads.last_mut().unwrap();

        quad.pos_env = -1;
        quad.color_env = -1;
        quad.pos_env_offset = 0;
        quad.color_env_offset = 0;

        let width = width / 2;
        let height = height / 2;
        quad.points[0] = IVec2::new(i2fx(x - width), i2fx(y - height));
        quad.points[1] = IVec2::new(i2fx(x + width), i2fx(y - height));
        quad.points[2] = IVec2::new(i2fx(x - width), i2fx(y + height));
        quad.points[3] = IVec2::new(i2fx(x + width), i2fx(y + height));

        quad.points[4] = IVec2::new(i2fx(x), i2fx(y)); // pivot

        quad.texcoords[0] = IVec2::new(i2fx(0), i2fx(0));
        quad.texcoords[1] = IVec2::new(i2fx(1), i2fx(0));
        quad.texcoords[2] = IVec2::new(i2fx(0), i2fx(1));
        quad.texcoords[3] = IVec2::new(i2fx(1), i2fx(1));

        quad.colors = [Color::new(255, 255, 255, 255); 4];
        quad
    }

    /// `CLayerQuads::GetSize`.
    pub fn get_size(&self) -> (f32, f32) {
        let (mut w, mut h) = (0.0f32, 0.0f32);
        for quad in &self.quads {
            for point in &quad.points {
                w = w.max(fx2f(point.x));
                h = h.max(fx2f(point.y));
            }
        }
        (w, h)
    }

    /// `CLayerQuads::SwapQuads`.
    pub fn swap_quads(&mut self, index0: i32, index1: i32) -> i32 {
        let n = self.quads.len() as i32;
        if index0 < 0 || index0 >= n {
            return index0;
        }
        if index1 < 0 || index1 >= n {
            return index0;
        }
        if index0 == index1 {
            return index0;
        }
        self.quads.swap(index0 as usize, index1 as usize);
        index1
    }
}

impl LayerSounds {
    /// `CLayerSounds::NewSource`. The caller calls `OnModify`.
    pub fn new_source(&mut self, x: i32, y: i32) -> &mut SoundSource {
        self.sources.push(SoundSource::default());
        let source = self.sources.last_mut().unwrap();

        source.position.x = f2fx(x as f32);
        source.position.y = f2fx(y as f32);

        source.looped = 1;
        source.pan = 1;
        source.time_delay = 0;

        source.pos_env = -1;
        source.pos_env_offset = 0;
        source.sound_env = -1;
        source.sound_env_offset = 0;

        source.falloff = 80;

        source.shape.type_ = SOUNDSHAPE_CIRCLE;
        source.shape.data = [1500, 0];
        source
    }
}

impl Layer {
    fn with_kind(map: &MapHandle, type_: i32, name: &str, kind: LayerKind) -> Self {
        Layer {
            map: map.clone(),
            type_,
            name: str_copy_sized(name, 12),
            flags: 0,
            readonly: false,
            visible: true,
            kind,
        }
    }

    pub fn into_ref(self) -> LayerRef {
        Rc::new(RefCell::new(self))
    }

    /// `CLayerTiles(pMap, w, h)`.
    pub fn new_tiles(map: &MapHandle, w: i32, h: i32) -> Self {
        Self::with_kind(
            map,
            LAYERTYPE_TILES,
            "",
            LayerKind::Tiles(LayerTiles::new(w, h)),
        )
    }

    fn new_special(
        map: &MapHandle,
        w: i32,
        h: i32,
        name: &str,
        f: impl FnOnce(&mut LayerTiles),
    ) -> Self {
        let mut tiles = LayerTiles::new(w, h);
        f(&mut tiles);
        Self::with_kind(map, LAYERTYPE_TILES, name, LayerKind::Tiles(tiles))
    }

    /// `CLayerGame(pMap, w, h)`.
    pub fn new_game(map: &MapHandle, w: i32, h: i32) -> Self {
        Self::new_special(map, w, h, "Game", |t| {
            t.has_game = true;
            t.special = TilesSpecial::Game;
        })
    }

    /// `CLayerFront(pMap, w, h)`.
    pub fn new_front(map: &MapHandle, w: i32, h: i32) -> Self {
        Self::new_special(map, w, h, "Front", |t| {
            t.has_front = true;
            t.special = TilesSpecial::Front;
        })
    }

    /// `CLayerTele(pMap, w, h)`.
    pub fn new_tele(map: &MapHandle, w: i32, h: i32) -> Self {
        Self::new_special(map, w, h, "Tele", |t| {
            t.has_tele = true;
            t.special = TilesSpecial::Tele(LayerTele {
                tele_tiles: vec![TeleTile::default(); t.area()],
                tele_number: 0,
                tele_checkpoint_number: 0,
                goto_tele_offset: 0,
                goto_tele_last_pos: IVec2::new(-1, -1),
                history: BTreeMap::new(),
            });
        })
    }

    /// `CLayerSpeedup(pMap, w, h)`.
    pub fn new_speedup(map: &MapHandle, w: i32, h: i32) -> Self {
        Self::new_special(map, w, h, "Speedup", |t| {
            t.has_speedup = true;
            t.special = TilesSpecial::Speedup(LayerSpeedup {
                speedup_tiles: vec![SpeedupTile::default(); t.area()],
                speedup_force: 0,
                speedup_max_speed: 0,
                speedup_angle: 0,
                history: BTreeMap::new(),
            });
        })
    }

    /// `CLayerSwitch(pMap, w, h)`.
    pub fn new_switch(map: &MapHandle, w: i32, h: i32) -> Self {
        Self::new_special(map, w, h, "Switch", |t| {
            t.has_switch = true;
            t.special = TilesSpecial::Switch(LayerSwitch {
                switch_tiles: vec![SwitchTile::default(); t.area()],
                switch_number: 0,
                switch_delay: 0,
                goto_switch_offset: 0,
                goto_switch_last_pos: IVec2::new(-1, -1),
                history: BTreeMap::new(),
            });
        })
    }

    /// `CLayerTune(pMap, w, h)`.
    pub fn new_tune(map: &MapHandle, w: i32, h: i32) -> Self {
        Self::new_special(map, w, h, "Tune", |t| {
            t.has_tune = true;
            t.special = TilesSpecial::Tune(LayerTune {
                tune_tiles: vec![TuneTile::default(); t.area()],
                tuning_number: 0,
                goto_tune_offset: 0,
                goto_tune_last_pos: IVec2::new(-1, -1),
                history: BTreeMap::new(),
            });
        })
    }

    /// `CLayerQuads(pMap)`.
    pub fn new_quads(map: &MapHandle) -> Self {
        Self::with_kind(
            map,
            LAYERTYPE_QUADS,
            "",
            LayerKind::Quads(LayerQuads {
                image: -1,
                quads: Vec::new(),
            }),
        )
    }

    /// `CLayerSounds(pMap)`.
    pub fn new_sounds(map: &MapHandle) -> Self {
        Self::with_kind(
            map,
            LAYERTYPE_SOUNDS,
            "",
            LayerKind::Sounds(LayerSounds {
                sound: -1,
                sources: Vec::new(),
            }),
        )
    }

    pub fn tiles(&self) -> Option<&LayerTiles> {
        match &self.kind {
            LayerKind::Tiles(t) => Some(t),
            _ => None,
        }
    }

    pub fn tiles_mut(&mut self) -> Option<&mut LayerTiles> {
        match &mut self.kind {
            LayerKind::Tiles(t) => Some(t),
            _ => None,
        }
    }

    pub fn quads(&self) -> Option<&LayerQuads> {
        match &self.kind {
            LayerKind::Quads(q) => Some(q),
            _ => None,
        }
    }

    pub fn quads_mut(&mut self) -> Option<&mut LayerQuads> {
        match &mut self.kind {
            LayerKind::Quads(q) => Some(q),
            _ => None,
        }
    }

    pub fn sounds(&self) -> Option<&LayerSounds> {
        match &self.kind {
            LayerKind::Sounds(s) => Some(s),
            _ => None,
        }
    }

    pub fn sounds_mut(&mut self) -> Option<&mut LayerSounds> {
        match &mut self.kind {
            LayerKind::Sounds(s) => Some(s),
            _ => None,
        }
    }

    /// `CLayer(const CLayer &)`: name and flags copied, readonly cleared,
    /// visible set.
    fn copy_header(&self, kind: LayerKind) -> Layer {
        Layer {
            map: self.map.clone(),
            type_: self.type_,
            name: self.name.clone(),
            flags: self.flags,
            readonly: false,
            visible: true,
            kind,
        }
    }

    /// `Duplicate`.
    pub fn duplicate(&self) -> Layer {
        match &self.kind {
            LayerKind::Tiles(t) => {
                let mut copy = t.copy_base();
                let mut name = None;
                copy.special = match &t.special {
                    // `CLayerGame`/`CLayerFront` don't override `Duplicate`:
                    // the copy is a plain `CLayerTiles`
                    TilesSpecial::None | TilesSpecial::Game | TilesSpecial::Front => {
                        TilesSpecial::None
                    }
                    TilesSpecial::Tele(s) => {
                        name = Some("Tele copy");
                        copy.has_tele = true;
                        TilesSpecial::Tele(LayerTele {
                            tele_tiles: s.tele_tiles.clone(),
                            tele_number: s.tele_number,
                            tele_checkpoint_number: s.tele_checkpoint_number,
                            goto_tele_offset: s.goto_tele_offset,
                            goto_tele_last_pos: s.goto_tele_last_pos,
                            history: BTreeMap::new(),
                        })
                    }
                    TilesSpecial::Speedup(s) => {
                        name = Some("Speedup copy");
                        copy.has_speedup = true;
                        TilesSpecial::Speedup(LayerSpeedup {
                            speedup_tiles: s.speedup_tiles.clone(),
                            speedup_force: s.speedup_force,
                            speedup_max_speed: s.speedup_max_speed,
                            speedup_angle: s.speedup_angle,
                            history: BTreeMap::new(),
                        })
                    }
                    TilesSpecial::Switch(s) => {
                        name = Some("Switch copy");
                        copy.has_switch = true;
                        TilesSpecial::Switch(LayerSwitch {
                            switch_tiles: s.switch_tiles.clone(),
                            switch_number: s.switch_number,
                            switch_delay: s.switch_delay,
                            goto_switch_offset: s.goto_switch_offset,
                            goto_switch_last_pos: s.goto_switch_last_pos,
                            history: BTreeMap::new(),
                        })
                    }
                    TilesSpecial::Tune(s) => {
                        name = Some("Tune copy");
                        copy.has_tune = true;
                        TilesSpecial::Tune(LayerTune {
                            tune_tiles: s.tune_tiles.clone(),
                            tuning_number: s.tuning_number,
                            goto_tune_offset: s.goto_tune_offset,
                            goto_tune_last_pos: s.goto_tune_last_pos,
                            history: BTreeMap::new(),
                        })
                    }
                };
                let mut layer = self.copy_header(LayerKind::Tiles(copy));
                if let Some(name) = name {
                    layer.name = name.to_string();
                }
                layer
            }
            LayerKind::Quads(q) => self.copy_header(LayerKind::Quads(q.clone())),
            LayerKind::Sounds(s) => self.copy_header(LayerKind::Sounds(s.clone())),
        }
    }

    /// `TypeName`.
    pub fn type_name(&self) -> &'static str {
        match &self.kind {
            LayerKind::Tiles(t) => match t.special {
                TilesSpecial::None => "tiles",
                TilesSpecial::Game => "game",
                TilesSpecial::Front => "front",
                TilesSpecial::Tele(_) => "tele",
                TilesSpecial::Speedup(_) => "speedup",
                TilesSpecial::Switch(_) => "switch",
                TilesSpecial::Tune(_) => "tune",
            },
            LayerKind::Quads(_) => "quads",
            LayerKind::Sounds(_) => "sounds",
        }
    }

    /// `GetSize`.
    pub fn get_size(&self) -> (f32, f32) {
        match &self.kind {
            LayerKind::Tiles(t) => (t.width as f32 * 32.0, t.height as f32 * 32.0),
            LayerKind::Quads(q) => q.get_size(),
            LayerKind::Sounds(_) => (0.0, 0.0),
        }
    }

    /// `GetTile`: the game layer reports through-cut tiles of the front layer.
    pub fn get_tile(&self, x: i32, y: i32) -> Tile {
        let t = self.tiles().expect("tile layer");
        if let TilesSpecial::Game = t.special
            && let Some(front) = self.map.front_layer.borrow().as_ref()
            && let Some(ft) = front.borrow().tiles()
            && ft.tile(x, y).index as i32 == renet_map::mapitems::TILE_THROUGH_CUT
        {
            return Tile {
                index: renet_map::mapitems::TILE_THROUGH_CUT as u8,
                ..Tile::default()
            };
        }
        t.tile(x, y)
    }

    /// `IsEntitiesLayer`: whether this is one of the map's physics layers.
    pub fn is_entities_layer(&self) -> bool {
        let me = self as *const Layer;
        let is = |slot: &RefCell<Option<LayerRef>>| {
            slot.borrow()
                .as_ref()
                .is_some_and(|l| std::ptr::eq(l.as_ptr() as *const Layer, me))
        };
        let m = &self.map;
        is(&m.game_layer)
            || is(&m.tele_layer)
            || is(&m.speedup_layer)
            || is(&m.front_layer)
            || is(&m.switch_layer)
            || is(&m.tune_layer)
    }

    /// `IsEnvelopeUsed`.
    pub fn is_envelope_used(&self, envelope_index: i32) -> bool {
        match &self.kind {
            LayerKind::Tiles(t) => t.color_env == envelope_index,
            LayerKind::Quads(q) => q
                .quads
                .iter()
                .any(|quad| quad.pos_env == envelope_index || quad.color_env == envelope_index),
            LayerKind::Sounds(s) => s
                .sources
                .iter()
                .any(|src| src.pos_env == envelope_index || src.sound_env == envelope_index),
        }
    }

    /// `IsImageUsed`.
    pub fn is_image_used(&self, image_index: i32) -> bool {
        match &self.kind {
            LayerKind::Tiles(t) => t.image == image_index,
            LayerKind::Quads(q) => q.image == image_index,
            LayerKind::Sounds(_) => false,
        }
    }

    /// `IsSoundUsed`.
    pub fn is_sound_used(&self, sound_index: i32) -> bool {
        match &self.kind {
            LayerKind::Sounds(s) => s.sound == sound_index,
            _ => false,
        }
    }

    /// `ModifyImageIndex`.
    pub fn modify_image_index(&mut self, f: &mut dyn FnMut(&mut i32)) {
        match &mut self.kind {
            LayerKind::Tiles(t) => f(&mut t.image),
            LayerKind::Quads(q) => f(&mut q.image),
            LayerKind::Sounds(_) => {}
        }
    }

    /// `ModifyEnvelopeIndex`.
    pub fn modify_envelope_index(&mut self, f: &mut dyn FnMut(&mut i32)) {
        match &mut self.kind {
            LayerKind::Tiles(t) => f(&mut t.color_env),
            LayerKind::Quads(q) => {
                for quad in &mut q.quads {
                    f(&mut quad.pos_env);
                    f(&mut quad.color_env);
                }
            }
            LayerKind::Sounds(s) => {
                for src in &mut s.sources {
                    f(&mut src.sound_env);
                    f(&mut src.pos_env);
                }
            }
        }
    }

    /// `ModifySoundIndex`.
    pub fn modify_sound_index(&mut self, f: &mut dyn FnMut(&mut i32)) {
        if let LayerKind::Sounds(s) = &mut self.kind {
            f(&mut s.sound);
        }
    }

    /// `OnAttach`.
    pub fn on_attach(&mut self, map: &MapHandle) {
        self.map = map.clone();
    }
}
