//! Port of `game/layers.{h,cpp}` (`CLayers`): finds the game group/layer and
//! the DDRace physics layers of a loaded map.
//!
//! The original keeps raw pointers into the map's items; this port keeps item
//! indices and reads the items from the [`Map`] passed to each accessor.

use crate::map::Map;
use crate::mapitems::*;

/// `CLayers`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layers {
    groups_start: i32,
    groups_num: i32,
    layers_start: i32,
    layers_num: i32,
    game_group: Option<i32>,
    game_layer: Option<i32>,
    tele_layer: Option<i32>,
    speedup_layer: Option<i32>,
    front_layer: Option<i32>,
    switch_layer: Option<i32>,
    tune_layer: Option<i32>,
}

// int offsets inside the items
const GROUP_VERSION: usize = 0;
const GROUP_OFFSET_X: usize = 1;
const GROUP_PARALLAX_Y: usize = 4;
const GROUP_START_LAYER: usize = 5;
const GROUP_NUM_LAYERS: usize = 6;
const GROUP_USE_CLIPPING: usize = 7;
const GROUP_CLIP_H: usize = 11;
const LAYER_TYPE: usize = 1;
const TILEMAP_FLAGS: usize = 6;

fn set_int(ints: &mut [i32], at: usize, value: i32) {
    // The original writes through the item pointer; past the item region that
    // is out of bounds, which this port ignores.
    if let Some(v) = ints.get_mut(at) {
        *v = value;
    }
}

impl Layers {
    /// `Init`: scans the groups for tile layers and records the game group and
    /// layer and (unless `game_only`) the physics layers; the last one of each
    /// kind wins. Resets the game group's offset, parallax and clipping in the
    /// map item. With `initialize_tilemap_skip`, fills in `m_Skip` of every
    /// non-physics tile layer's data for faster rendering.
    pub fn new(map: &mut Map, game_only: bool, initialize_tilemap_skip: bool) -> Layers {
        let (groups_start, groups_num) = map.get_type(MAPITEMTYPE_GROUP);
        let (layers_start, layers_num) = map.get_type(MAPITEMTYPE_LAYER);
        let mut layers = Layers {
            groups_start,
            groups_num,
            layers_start,
            layers_num,
            ..Layers::default()
        };

        for group_index in 0..groups_num {
            let group_item = groups_start + group_index;
            let (start_layer, num_layers) = {
                let group = map.item_ints_extended_mut(group_item);
                (group[GROUP_START_LAYER], group[GROUP_NUM_LAYERS])
            };
            for layer_index in 0..num_layers {
                let layer_item = layers_start + start_layer + layer_index;
                let layer = map.item_ints_extended_mut(layer_item);
                if layer[LAYER_TYPE] != LAYERTYPE_TILES {
                    continue;
                }
                let flags = layer[TILEMAP_FLAGS];
                if flags & TILESLAYERFLAG_GAME != 0 {
                    layers.game_layer = Some(layer_item);
                    layers.game_group = Some(group_item);

                    // make sure the game group has standard settings
                    let group = map.item_ints_extended_mut(group_item);
                    set_int(group, GROUP_OFFSET_X, 0);
                    set_int(group, GROUP_OFFSET_X + 1, 0);
                    set_int(group, GROUP_PARALLAX_Y - 1, 100);
                    set_int(group, GROUP_PARALLAX_Y, 100);
                    if group[GROUP_VERSION] >= 2 {
                        for at in GROUP_USE_CLIPPING..=GROUP_CLIP_H {
                            set_int(group, at, 0);
                        }
                    }
                } else if !game_only {
                    if flags & TILESLAYERFLAG_TELE != 0 {
                        layers.tele_layer = Some(layer_item);
                    } else if flags & TILESLAYERFLAG_SPEEDUP != 0 {
                        layers.speedup_layer = Some(layer_item);
                    } else if flags & TILESLAYERFLAG_FRONT != 0 {
                        layers.front_layer = Some(layer_item);
                    } else if flags & TILESLAYERFLAG_SWITCH != 0 {
                        layers.switch_layer = Some(layer_item);
                    } else if flags & TILESLAYERFLAG_TUNE != 0 {
                        layers.tune_layer = Some(layer_item);
                    }
                }
            }
        }

        if initialize_tilemap_skip {
            layers.init_tilemap_skip(map);
        }
        layers
    }

    fn init_tilemap_skip(&self, map: &mut Map) {
        for group_index in 0..self.groups_num {
            let group: MapItemGroupV1 = map.item_as(self.groups_start + group_index);
            for layer_index in 0..group.num_layers {
                let layer_item = self.layers_start + group.start_layer + layer_index;
                let layer: MapItemLayer = map.item_as(layer_item);
                if layer.type_ != LAYERTYPE_TILES {
                    continue;
                }
                let tilemap: MapItemLayerTilemap = map.item_as(layer_item);
                // Physics layers except the game layer store their tiles in their own data
                // index, so their m_Data is neither used nor validated when the map is loaded.
                if tilemap.flags
                    & (TILESLAYERFLAG_TELE
                        | TILESLAYERFLAG_SPEEDUP
                        | TILESLAYERFLAG_FRONT
                        | TILESLAYERFLAG_SWITCH
                        | TILESLAYERFLAG_TUNE)
                    != 0
                {
                    continue;
                }
                let Some(tiles) = map.data_mut(tilemap.data) else {
                    continue;
                };
                let whole = tiles.len() / 4 * 4;
                let tiles: &mut [Tile] = bytemuck::cast_slice_mut(&mut tiles[..whole]);
                let width = tilemap.width;
                for y in 0..tilemap.height {
                    let mut x = 1;
                    while x < width {
                        let mut skipped_x = 1;
                        while x + skipped_x < width && skipped_x < 255 {
                            if tiles[(y * width + x + skipped_x) as usize].index != 0 {
                                break;
                            }
                            skipped_x += 1;
                        }
                        tiles[(y * width + x) as usize].skip = (skipped_x - 1) as u8;
                        x += skipped_x;
                    }
                }
            }
        }
    }

    /// `NumGroups`.
    pub fn num_groups(&self) -> i32 {
        self.groups_num
    }
    /// `NumLayers`.
    pub fn num_layers(&self) -> i32 {
        self.layers_num
    }
    /// Item index of group `index` (what `GetGroup` points at).
    pub fn group_item_index(&self, index: i32) -> i32 {
        self.groups_start + index
    }
    /// Item index of layer `index` (what `GetLayer` points at).
    pub fn layer_item_index(&self, index: i32) -> i32 {
        self.layers_start + index
    }
    /// `GetGroup`.
    pub fn group(&self, map: &Map, index: i32) -> MapItemGroup {
        map.item_as(self.group_item_index(index))
    }
    /// `GetLayer`.
    pub fn layer(&self, map: &Map, index: i32) -> MapItemLayer {
        map.item_as(self.layer_item_index(index))
    }
    /// Item index of `GameGroup()`.
    pub fn game_group_index(&self) -> Option<i32> {
        self.game_group
    }
    /// Item index of `GameLayer()`.
    pub fn game_layer_index(&self) -> Option<i32> {
        self.game_layer
    }
    /// Item index of `TeleLayer()`.
    pub fn tele_layer_index(&self) -> Option<i32> {
        self.tele_layer
    }
    /// Item index of `SpeedupLayer()`.
    pub fn speedup_layer_index(&self) -> Option<i32> {
        self.speedup_layer
    }
    /// Item index of `FrontLayer()`.
    pub fn front_layer_index(&self) -> Option<i32> {
        self.front_layer
    }
    /// Item index of `SwitchLayer()`.
    pub fn switch_layer_index(&self) -> Option<i32> {
        self.switch_layer
    }
    /// Item index of `TuneLayer()`.
    pub fn tune_layer_index(&self) -> Option<i32> {
        self.tune_layer
    }
    /// `GameGroup()`.
    pub fn game_group(&self, map: &Map) -> Option<MapItemGroup> {
        self.game_group.map(|i| map.item_as(i))
    }
    /// `GameLayer()`.
    pub fn game_layer(&self, map: &Map) -> Option<MapItemLayerTilemap> {
        self.game_layer.map(|i| map.item_as(i))
    }
    /// `TeleLayer()`.
    pub fn tele_layer(&self, map: &Map) -> Option<MapItemLayerTilemap> {
        self.tele_layer.map(|i| map.item_as(i))
    }
    /// `SpeedupLayer()`.
    pub fn speedup_layer(&self, map: &Map) -> Option<MapItemLayerTilemap> {
        self.speedup_layer.map(|i| map.item_as(i))
    }
    /// `FrontLayer()`.
    pub fn front_layer(&self, map: &Map) -> Option<MapItemLayerTilemap> {
        self.front_layer.map(|i| map.item_as(i))
    }
    /// `SwitchLayer()`.
    pub fn switch_layer(&self, map: &Map) -> Option<MapItemLayerTilemap> {
        self.switch_layer.map(|i| map.item_as(i))
    }
    /// `TuneLayer()`.
    pub fn tune_layer(&self, map: &Map) -> Option<MapItemLayerTilemap> {
        self.tune_layer.map(|i| map.item_as(i))
    }
}
