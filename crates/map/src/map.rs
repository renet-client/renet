//! Port of `engine/shared/map.{h,cpp}` (`CMap`): a datafile that is validated
//! as a map on load, with old tiles layer items upgraded to the latest layout
//! and tile data checked (and unpacked) lazily on first access.

use crate::datafile::{DataFileReader, Item, OpenError, Sha256Digest, fs_file_stem, fs_filename};
use crate::mapitems::*;
use bytemuck::Pod;
use std::collections::BTreeSet;
use std::fmt;
use std::fs::File;

/// `MAX_MAP_LENGTH`.
pub const MAX_MAP_LENGTH: usize = 128;

/// Why `CMap::Load` failed. `Invalid` carries the original's log message.
#[derive(Debug)]
pub enum MapError {
    Open(OpenError),
    Invalid(String),
}

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MapError::Open(e) => write!(f, "{e}"),
            MapError::Invalid(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for MapError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            MapError::Open(e) => Some(e),
            MapError::Invalid(_) => None,
        }
    }
}

impl From<OpenError> for MapError {
    fn from(e: OpenError) -> Self {
        MapError::Open(e)
    }
}

fn invalid(message: String) -> MapError {
    log::error!(target: "map/load", "{message}");
    MapError::Invalid(message)
}

/// `CMap`: a loaded, validated map. Unloading is dropping it.
#[derive(Debug)]
pub struct Map {
    reader: DataFileReader,
}

/// Copies a `T` from the start of `ints`; ints missing at the end read as 0.
pub(crate) fn read_struct<T: Pod>(ints: &[i32]) -> T {
    let mut value = T::zeroed();
    let bytes = bytemuck::bytes_of_mut(&mut value);
    let src: &[u8] = bytemuck::cast_slice(ints);
    let n = bytes.len().min(src.len());
    bytes[..n].copy_from_slice(&src[..n]);
    value
}

const SIZEOF_GROUP_V1: usize = size_of::<MapItemGroupV1>();
const SIZEOF_LAYER: usize = size_of::<MapItemLayer>();
const SIZEOF_TILEMAP_V2: usize = size_of::<MapItemLayerTilemapV2>();
const SIZEOF_TILEMAP_V3: usize = size_of::<MapItemLayerTilemapV3Teeworlds>();
const SIZEOF_TILEMAP: usize = size_of::<MapItemLayerTilemap>();
const TILEMAP_INTS: usize = SIZEOF_TILEMAP / 4;
const PHYSICS_FLAGS: i32 = TILESLAYERFLAG_GAME
    | TILESLAYERFLAG_TELE
    | TILESLAYERFLAG_SPEEDUP
    | TILESLAYERFLAG_FRONT
    | TILESLAYERFLAG_SWITCH
    | TILESLAYERFLAG_TUNE;

fn at_most_one_bit_set(flags: i32) -> bool {
    (flags & flags.wrapping_sub(1)) == 0
}

/// `ExtractTiles`: expands `m_Skip` runs (Teeworlds tiles layer version 4).
fn extract_tiles(dest_size: usize, src: &[Tile]) -> Result<Vec<Tile>, String> {
    let mut dest: Vec<Tile> = Vec::new();
    if dest.try_reserve_exact(dest_size).is_err() {
        return Err(format!("Failed to allocate memory for {dest_size} tiles."));
    }
    let mut src_index = 0;
    while dest.len() < dest_size && src_index < src.len() {
        let s = src[src_index];
        if s.must_be_0 != 0 {
            return Err(format!(
                "Tile layer data contains non-zero padding value {} at index {src_index}.",
                s.must_be_0
            ));
        }
        let mut counter: u32 = 0;
        while counter <= s.skip as u32 && dest.len() < dest_size {
            dest.push(Tile {
                index: s.index,
                flags: s.flags,
                skip: 0,
                must_be_0: 0,
            });
            counter += 1;
        }
        src_index += 1;
    }
    if dest.len() != dest_size {
        return Err(format!(
            "Tile layer data is truncated (got {}, wanted {dest_size}).",
            dest.len()
        ));
    }
    if src_index != src.len() {
        return Err(format!(
            "Too much tile layer data (read {src_index}, total {}).",
            src.len()
        ));
    }
    Ok(dest)
}

/// `EnsureTileLayerProperties`.
fn ensure_tile_layer_properties(
    group_index: i32,
    layer_index: i32,
    tm: &mut MapItemLayerTilemap,
) -> Result<(), MapError> {
    if tm.width < 2 {
        return Err(invalid(format!(
            "Tile layer {layer_index} in group {group_index} has invalid width {}.",
            tm.width
        )));
    }
    if tm.height < 2 {
        return Err(invalid(format!(
            "Tile layer {layer_index} in group {group_index} has invalid height {}.",
            tm.height
        )));
    }

    let ensure_valid_name = |tm: &mut MapItemLayerTilemap,
                             expected: Option<&str>|
     -> Result<(), MapError> {
        match ints_to_str(&tm.name) {
            None => Err(invalid(format!(
                "Tile layer {layer_index} in group {group_index} has invalid name."
            ))),
            Some(current) => {
                if let Some(expected) = expected
                    && current != expected.as_bytes()
                {
                    log::debug!(
                        target: "map/load",
                        "Physics tile layer {layer_index} in group {group_index} has unexpected name '{}'. Resetting to '{expected}'.",
                        String::from_utf8_lossy(&current)
                    );
                    str_to_ints(&mut tm.name, expected.as_bytes());
                }
                Ok(())
            }
        }
    };
    let ensure_physics_defaults = |tm: &mut MapItemLayerTilemap| {
        let default_color = Color::new(255, 255, 255, 255);
        if tm.color != default_color {
            log::debug!(target: "map/load", "Physics tile layer {layer_index} in group {group_index} has unexpected color. Resetting to default.");
            tm.color = default_color;
        }
        if tm.layer.flags & LAYERFLAG_DETAIL != 0 {
            log::debug!(target: "map/load", "Physics tile layer {layer_index} in group {group_index} has detail flag set. Resetting to non-detail.");
            tm.layer.flags &= !LAYERFLAG_DETAIL;
        }
    };

    let physics_name = [
        (TILESLAYERFLAG_GAME, "Game"),
        (TILESLAYERFLAG_TELE, "Tele"),
        (TILESLAYERFLAG_SPEEDUP, "Speedup"),
        (TILESLAYERFLAG_FRONT, "Front"),
        (TILESLAYERFLAG_SWITCH, "Switch"),
        (TILESLAYERFLAG_TUNE, "Tune"),
    ]
    .into_iter()
    .find(|(flag, _)| tm.flags & flag != 0)
    .map(|(_, name)| name);
    if let Some(name) = physics_name {
        ensure_valid_name(tm, Some(name))?;
        ensure_physics_defaults(tm);
    } else {
        ensure_valid_name(tm, None)?;
        let c = tm.color;
        if ![c.r, c.g, c.b, c.a].iter().all(|v| (0..=255).contains(v)) {
            return Err(invalid(format!(
                "Tile layer {layer_index} in group {group_index} has invalid color ({}, {}, {}, {}).",
                c.r, c.g, c.b, c.a
            )));
        }
    }

    let flags = tm.flags;
    for (flag, index, name) in [
        (TILESLAYERFLAG_TELE, &mut tm.tele, "tele"),
        (TILESLAYERFLAG_SPEEDUP, &mut tm.speedup, "speedup"),
        (TILESLAYERFLAG_FRONT, &mut tm.front, "front"),
        (TILESLAYERFLAG_SWITCH, &mut tm.switch, "switch"),
        (TILESLAYERFLAG_TUNE, &mut tm.tune, "tune"),
    ] {
        if flags & flag == 0 && *index != -1 {
            log::debug!(target: "map/load", "Tile layer {layer_index} in group {group_index} has unused {name} data index {}. Resetting to -1.", *index);
            *index = -1;
        }
    }
    Ok(())
}

impl Map {
    /// `Load(pStorage, pPath, StorageType)`: loads from the file system, naming
    /// the map after its file name without extension.
    pub fn load(path: &str) -> Result<Map, MapError> {
        let full_name = fs_file_stem(fs_filename(path)).to_owned();
        let file = File::open(path).map_err(OpenError::Io)?;
        Self::load_file(&full_name, path, file)
    }

    /// `Load(pFullName, pStorage, pPath, StorageType)` with a file the storage opened.
    pub fn load_file(full_name: &str, path: &str, file: File) -> Result<Map, MapError> {
        let reader = DataFileReader::open_file(full_name, path, file)?;
        Self::from_reader(reader)
    }

    /// Validates and upgrades an open datafile as a map.
    pub fn from_reader(mut df: DataFileReader) -> Result<Map, MapError> {
        Self::validate_map_version(&df)?;

        let (groups_start, groups_num) = df.get_type(MAPITEMTYPE_GROUP);
        let (layers_start, layers_num) = df.get_type(MAPITEMTYPE_LAYER);

        // Replace map items of old versions with the latest layout and make sure
        // there is a game layer.
        let mut game_layer: Option<i32> = None;
        let mut used_layer_item_indices = BTreeSet::new();
        for group_index in 0..groups_num {
            let group_item_size = df.item_size(groups_start + group_index) as usize;
            if group_item_size < SIZEOF_GROUP_V1 {
                return Err(invalid(format!(
                    "Group {group_index} is truncated (size {group_item_size})."
                )));
            }
            let group: MapItemGroupV1 = read_struct(df.item(groups_start + group_index).data);
            if group.start_layer < 0
                || group.num_layers < 0
                || group.start_layer as i64 + group.num_layers as i64 > layers_num as i64
            {
                return Err(invalid(format!(
                    "Group {group_index} uses invalid layers {} to {} (the map contains {layers_num} layers).",
                    group.start_layer,
                    group
                        .start_layer
                        .wrapping_add(group.num_layers)
                        .wrapping_sub(1)
                )));
            }
            for layer_index in 0..group.num_layers {
                let layer_item_index = layers_start + group.start_layer + layer_index;
                if !used_layer_item_indices.insert(layer_item_index) {
                    return Err(invalid(format!(
                        "Layer {layer_index} in group {group_index} is also being used by another group."
                    )));
                }
                let layer_item_size = df.item_size(layer_item_index) as usize;
                if layer_item_size < SIZEOF_LAYER {
                    return Err(invalid(format!(
                        "Layer {layer_index} in group {group_index} is truncated (size {layer_item_size})."
                    )));
                }
                let layer = df.item_data_mut(layer_item_index);
                if layer[0] != 0 {
                    log::debug!(target: "map/load", "Layer {layer_index} in group {group_index} has unused version set to {}. Resetting to 0.", layer[0]);
                    layer[0] = 0;
                }
                if layer[1] == LAYERTYPE_TILES {
                    Self::upgrade_and_validate_tiles_layer_item(
                        &mut df,
                        group_index,
                        layer_index,
                        layer_item_index,
                        layer_item_size,
                    )?;
                    // The item may have been replaced.
                    let tm: MapItemLayerTilemap = read_struct(df.item(layer_item_index).data);
                    if tm.flags & TILESLAYERFLAG_GAME != 0 {
                        game_layer = Some(layer_item_index);
                    }
                }
            }
        }
        let Some(game_layer) = game_layer else {
            return Err(invalid("Game layer is missing.".to_owned()));
        };
        let game_tilemap: MapItemLayerTilemap = read_struct(df.item(game_layer).data);

        // Lazily validate data and replace compressed tile layers with uncompressed ones.
        let mut used_data_indices = BTreeSet::new();
        for group_index in 0..groups_num {
            let group: MapItemGroupV1 = read_struct(df.item(groups_start + group_index).data);
            for layer_index in 0..group.num_layers {
                let layer_item_index = layers_start + group.start_layer + layer_index;
                if df.item(layer_item_index).data[1] == LAYERTYPE_TILES {
                    let tm: MapItemLayerTilemap = read_struct(df.item(layer_item_index).data);
                    Self::validate_and_unpack_tiles_layer_data(
                        &mut df,
                        group_index,
                        layer_index,
                        &tm,
                        &game_tilemap,
                        &mut used_data_indices,
                    )?;
                }
            }
        }

        // Load and implicitly validate the game layer tile data now; other data stays lazy.
        if df.data(game_tilemap.data).is_none() {
            return Err(invalid("Game layer data is invalid.".to_owned()));
        }
        Ok(Map { reader: df })
    }

    /// `ValidateMapVersion`.
    fn validate_map_version(df: &DataFileReader) -> Result<(), MapError> {
        let (version_item_index, version_item_num) = df.get_type(MAPITEMTYPE_VERSION);
        if version_item_num == 0 {
            return Err(invalid("Map version item is missing.".to_owned()));
        }
        if version_item_num > 1 {
            return Err(invalid(format!(
                "Map has multiple map version items ({version_item_num})."
            )));
        }
        let size = df.item_size(version_item_index) as usize;
        if size < size_of::<MapItemVersion>() {
            return Err(invalid(format!(
                "Map version item is truncated (size {size})."
            )));
        }
        let version = df.item(version_item_index).data[0];
        if version != 1 {
            return Err(invalid(format!("Map version {version} is not supported.")));
        }
        Ok(())
    }

    /// `UpgradeAndValidateTilesLayerItem`.
    fn upgrade_and_validate_tiles_layer_item(
        df: &mut DataFileReader,
        group_index: i32,
        layer_index: i32,
        layer_item_index: i32,
        layer_item_size: usize,
    ) -> Result<(), MapError> {
        if layer_item_size < SIZEOF_TILEMAP_V2 {
            return Err(invalid(format!(
                "Tile layer {layer_index} in group {group_index} is truncated (size {layer_item_size})."
            )));
        }
        let item: Vec<i32> = df.item(layer_item_index).data.to_vec();
        let base: MapItemLayerTilemapV2 = read_struct(&item);
        if !(2..=4).contains(&base.version) {
            return Err(invalid(format!(
                "Tile layer {layer_index} in group {group_index} has unsupported version {}.",
                base.version
            )));
        }
        if !at_most_one_bit_set(base.flags & PHYSICS_FLAGS) {
            return Err(invalid(format!(
                "Tile layer {layer_index} in group {group_index} has invalid combination of flags {}. At most one physics tile layer flag can be set.",
                base.flags
            )));
        }

        // Old maps contain only some prefix of the physics data indices without a
        // version bump, so each index is checked against the item size on its own.
        let unpack = |first_int: usize, out: &mut MapItemLayerTilemap| -> Result<(), MapError> {
            let targets: [(i32, &mut i32, &str); 5] = [
                (TILESLAYERFLAG_TELE, &mut out.tele, "Tele"),
                (TILESLAYERFLAG_SPEEDUP, &mut out.speedup, "Speedup"),
                (TILESLAYERFLAG_FRONT, &mut out.front, "Front"),
                (TILESLAYERFLAG_SWITCH, &mut out.switch, "Switch"),
                (TILESLAYERFLAG_TUNE, &mut out.tune, "Tune"),
            ];
            for (k, (flag, target, name)) in targets.into_iter().enumerate() {
                let int = first_int + k;
                if layer_item_size < int * 4 + 4 {
                    if base.flags & flag != 0 {
                        return Err(invalid(format!(
                            "{name} layer {layer_index} in group {group_index} is truncated (version {}, size {layer_item_size}).",
                            base.version
                        )));
                    }
                    *target = -1;
                } else {
                    *target = item[int];
                }
            }
            Ok(())
        };

        if base.version == 2 {
            let mut tm: MapItemLayerTilemap = read_struct(&item[..SIZEOF_TILEMAP_V2 / 4]);
            // Version 2 items have no name; physics layer names are fixed below.
            str_to_ints(&mut tm.name, b"");
            unpack(SIZEOF_TILEMAP_V2 / 4, &mut tm)?;
            ensure_tile_layer_properties(group_index, layer_index, &mut tm)?;
            df.override_item_data(
                layer_item_index,
                bytemuck::cast_slice(bytemuck::bytes_of(&tm)),
            );
        } else if layer_item_size < SIZEOF_TILEMAP_V3 {
            // Only the DDRace physics indices may be truncated in version 3 and 4
            // items; the layer name must be complete.
            return Err(invalid(format!(
                "Tile layer {layer_index} in group {group_index} is truncated (version {}, size {layer_item_size}).",
                base.version
            )));
        } else if layer_item_size < SIZEOF_TILEMAP {
            let mut tm: MapItemLayerTilemap = read_struct(&item[..SIZEOF_TILEMAP_V3 / 4]);
            unpack(SIZEOF_TILEMAP_V3 / 4, &mut tm)?;
            ensure_tile_layer_properties(group_index, layer_index, &mut tm)?;
            df.override_item_data(
                layer_item_index,
                bytemuck::cast_slice(bytemuck::bytes_of(&tm)),
            );
        } else {
            // latest version, the whole item is available: fix it in place
            let data = &mut df.item_data_mut(layer_item_index)[..TILEMAP_INTS];
            let mut tm: MapItemLayerTilemap = read_struct(data);
            ensure_tile_layer_properties(group_index, layer_index, &mut tm)?;
            data.copy_from_slice(bytemuck::cast_slice(bytemuck::bytes_of(&tm)));
        }
        Ok(())
    }

    /// `ValidateAndUnpackTilesLayerData`: checks the data index and size, and
    /// installs the processor that validates/unpacks the tiles on first load.
    fn validate_and_unpack_tiles_layer_data(
        df: &mut DataFileReader,
        group_index: i32,
        layer_index: i32,
        tm: &MapItemLayerTilemap,
        game_layer: &MapItemLayerTilemap,
        used_data_indices: &mut BTreeSet<i32>,
    ) -> Result<(), MapError> {
        let (tile_size, data_index, layer_type) = if tm.flags & TILESLAYERFLAG_GAME != 0 {
            (size_of::<Tile>(), tm.data, LAYERTYPE_GAME)
        } else if tm.flags & TILESLAYERFLAG_TELE != 0 {
            (size_of::<TeleTile>(), tm.tele, LAYERTYPE_TELE)
        } else if tm.flags & TILESLAYERFLAG_SPEEDUP != 0 {
            (size_of::<SpeedupTile>(), tm.speedup, LAYERTYPE_SPEEDUP)
        } else if tm.flags & TILESLAYERFLAG_FRONT != 0 {
            (size_of::<Tile>(), tm.front, LAYERTYPE_FRONT)
        } else if tm.flags & TILESLAYERFLAG_SWITCH != 0 {
            (size_of::<SwitchTile>(), tm.switch, LAYERTYPE_SWITCH)
        } else if tm.flags & TILESLAYERFLAG_TUNE != 0 {
            (size_of::<TuneTile>(), tm.tune, LAYERTYPE_TUNE)
        } else {
            (size_of::<Tile>(), tm.data, LAYERTYPE_TILES)
        };

        if data_index < 0 || data_index >= df.num_data() {
            return Err(invalid(format!(
                "Tile data index {data_index} of layer {layer_index} in group {group_index} is invalid."
            )));
        }
        if !used_data_indices.insert(data_index) {
            return Err(invalid(format!(
                "Tile data index {data_index} of layer {layer_index} in group {group_index} is not unique."
            )));
        }

        // size_t arithmetic on a 64-bit host
        let tilemap_count = (tm.width as i64 as u64).wrapping_mul(tm.height as i64 as u64);
        let tilemap_size = tilemap_count.wrapping_mul(tile_size as u64);
        if (tilemap_count as i32) / tm.width != tm.height
            || tilemap_size / tile_size as u64 != tilemap_count
        {
            return Err(invalid(format!(
                "Tile layer {layer_index} in group {group_index} is too big ({} * {} * {tile_size} causes an integer overflow).",
                tm.width, tm.height
            )));
        }

        // The collision uses the size of the game layer for the data of all
        // physics layers, so they must have at least as many tiles.
        let game_count =
            (game_layer.width as i64 as u64).wrapping_mul(game_layer.height as i64 as u64);
        if layer_type != LAYERTYPE_TILES
            && layer_type != LAYERTYPE_GAME
            && tilemap_count < game_count
        {
            return Err(invalid(format!(
                "Physics layer {layer_index} in group {group_index} is smaller than the game layer ({} * {} < {} * {}).",
                tm.width, tm.height, game_layer.width, game_layer.height
            )));
        }

        let version = tm.version;
        let tilemap_count = tilemap_count as usize;
        df.add_data_processor(
            data_index,
            Box::new(move |data: Vec<u8>| -> Option<Vec<u8>> {
                let fail = |message: String| {
                    log::error!(target: "map/load", "{message}");
                    None
                };
                let saved_tiles = data.len() / tile_size;
                if version >= 4 {
                    // Upstream Teeworlds tilemaps of this version are packed with
                    // CTile::m_Skip runs.
                    if layer_type != LAYERTYPE_TILES && layer_type != LAYERTYPE_GAME {
                        return fail(format!(
                            "Layer {layer_index} in group {group_index} uses tileskip but this is only supported for tiles and game layers."
                        ));
                    }
                    let src: Vec<Tile> = bytemuck::pod_collect_to_vec(&data[..saved_tiles * tile_size]);
                    return match extract_tiles(tilemap_count, &src) {
                        Ok(tiles) => Some(bytemuck::cast_slice(&tiles).to_vec()),
                        Err(message) => {
                            log::error!(target: "map/load", "{message}");
                            fail(format!("Failed to extract tiles of layer {layer_index} in group {group_index}."))
                        }
                    };
                }
                if saved_tiles < tilemap_count {
                    return fail(format!(
                        "Tile data of layer {layer_index} in group {group_index} is truncated (got {saved_tiles}, wanted {tilemap_count})."
                    ));
                }
                if layer_type == LAYERTYPE_TILES || layer_type == LAYERTYPE_GAME || layer_type == LAYERTYPE_FRONT {
                    for tile_index in 0..tilemap_count {
                        let skip = data[tile_index * 4 + 2];
                        if skip != 0 {
                            return fail(format!(
                                "Tile data of layer {layer_index} in group {group_index} contains non-zero skip value {skip} at index {tile_index} but version {version} does not use tileskip."
                            ));
                        }
                        let must_be_0 = data[tile_index * 4 + 3];
                        if must_be_0 != 0 {
                            return fail(format!(
                                "Tile data of layer {layer_index} in group {group_index} contains non-zero padding value {must_be_0} at index {tile_index}."
                            ));
                        }
                    }
                } else if layer_type == LAYERTYPE_SPEEDUP {
                    for tile_index in 0..tilemap_count {
                        let must_be_0 = data[tile_index * size_of::<SpeedupTile>() + 3];
                        if must_be_0 != 0 {
                            return fail(format!(
                                "Speedup tile data of layer {layer_index} in group {group_index} contains non-zero padding value {must_be_0} at index {tile_index}."
                            ));
                        }
                    }
                }
                Some(data)
            }),
        );
        Ok(())
    }

    /// The underlying datafile.
    pub fn reader(&self) -> &DataFileReader {
        &self.reader
    }

    /// `GetDataSize`.
    pub fn data_size(&self, index: i32) -> i32 {
        self.reader.data_size(index)
    }
    /// `GetData` (and `GetDataSwapped`: data is little-endian on all supported hosts).
    pub fn data(&mut self, index: i32) -> Option<&[u8]> {
        self.reader.data(index)
    }
    /// `GetData` for in-place modification, like the original's raw pointer.
    pub fn data_mut(&mut self, index: i32) -> Option<&mut [u8]> {
        self.reader.data_mut(index)
    }
    /// `GetDataString`.
    pub fn data_string(&mut self, index: i32) -> Option<&str> {
        self.reader.data_string(index)
    }
    /// `UnloadData`.
    pub fn unload_data(&mut self, index: i32) {
        self.reader.unload_data(index)
    }
    /// `NumData`.
    pub fn num_data(&self) -> i32 {
        self.reader.num_data()
    }
    /// `GetItemSize`.
    pub fn item_size(&self, index: i32) -> i32 {
        self.reader.item_size(index)
    }
    /// `GetItem`.
    pub fn item(&self, index: i32) -> Item<'_> {
        self.reader.item(index)
    }
    /// `GetItem` read as a `T`. Like the original's cast of the item pointer,
    /// fields past the end of a short item come from the bytes that follow it
    /// in the item region (zero past the region's end).
    pub fn item_as<T: Pod>(&self, index: i32) -> T {
        read_struct(self.reader.item_ints_extended(index))
    }
    /// The item's ints from its start to the end of the item region, for in-place edits.
    pub fn item_ints_extended_mut(&mut self, index: i32) -> &mut [i32] {
        self.reader.item_ints_extended_mut(index)
    }
    /// `GetType`: `(start, num)`.
    pub fn get_type(&self, type_: i32) -> (i32, i32) {
        self.reader.get_type(type_)
    }
    /// `FindItemIndex`.
    pub fn find_item_index(&self, type_: i32, id: i32) -> i32 {
        self.reader.find_item_index(type_, id)
    }
    /// `FindItem`.
    pub fn find_item(&self, type_: i32, id: i32) -> Option<&[i32]> {
        self.reader.find_item(type_, id)
    }
    /// `NumItems`.
    pub fn num_items(&self) -> i32 {
        self.reader.num_items()
    }
    /// `File`.
    pub fn file(&self) -> &File {
        self.reader.file()
    }
    /// `FullName`, e.g. `subfolder1/subfolder2/my_map`.
    pub fn full_name(&self) -> &str {
        self.reader.full_name()
    }
    /// `BaseName`, e.g. `my_map`.
    pub fn base_name(&self) -> &str {
        self.reader.base_name()
    }
    /// `Path`, e.g. `maps/subfolder1/subfolder2/my_map.map`.
    pub fn path(&self) -> &str {
        self.reader.path()
    }
    /// `Sha256`.
    pub fn sha256(&self) -> Sha256Digest {
        self.reader.sha256()
    }
    /// `Crc`.
    pub fn crc(&self) -> u32 {
        self.reader.crc()
    }
    /// `Size`.
    pub fn size(&self) -> i32 {
        self.reader.size()
    }
}
