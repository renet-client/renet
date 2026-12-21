//! Port of `game/mapitems.{h,cpp}`: map item layouts, tile/entity ids and the
//! tile helper functions.
//!
//! The item structs are `#[repr(C)]` with the original field order and size,
//! so they can be read straight from datafile item data. The original derives
//! newer item versions from older ones; here every version is a flat struct
//! with the same layout.

use crate::math::{IVec2, IVec4, f2fx, fx2f};
use bytemuck::{Pod, Zeroable};

// layer types
pub const LAYERTYPE_INVALID: i32 = 0;
pub const LAYERTYPE_GAME: i32 = 1; // unused
pub const LAYERTYPE_TILES: i32 = 2;
pub const LAYERTYPE_QUADS: i32 = 3;
pub const LAYERTYPE_FRONT: i32 = 4;
pub const LAYERTYPE_TELE: i32 = 5;
pub const LAYERTYPE_SPEEDUP: i32 = 6;
pub const LAYERTYPE_SWITCH: i32 = 7;
pub const LAYERTYPE_TUNE: i32 = 8;
pub const LAYERTYPE_SOUNDS_DEPRECATED: i32 = 9; // deprecated, compatibility only
pub const LAYERTYPE_SOUNDS: i32 = 10;

pub const MAPITEMTYPE_VERSION: i32 = 0;
pub const MAPITEMTYPE_INFO: i32 = 1;
pub const MAPITEMTYPE_IMAGE: i32 = 2;
pub const MAPITEMTYPE_ENVELOPE: i32 = 3;
pub const MAPITEMTYPE_GROUP: i32 = 4;
pub const MAPITEMTYPE_LAYER: i32 = 5;
pub const MAPITEMTYPE_ENVPOINTS: i32 = 6;
pub const MAPITEMTYPE_SOUND: i32 = 7;

pub const CURVETYPE_STEP: i32 = 0;
pub const CURVETYPE_LINEAR: i32 = 1;
pub const CURVETYPE_SLOW: i32 = 2;
pub const CURVETYPE_FAST: i32 = 3;
pub const CURVETYPE_SMOOTH: i32 = 4;
pub const CURVETYPE_BEZIER: i32 = 5;
pub const NUM_CURVETYPES: i32 = 6;

// game layer entities
pub const ENTITY_NULL: i32 = 0;
pub const ENTITY_SPAWN: i32 = 1;
pub const ENTITY_SPAWN_RED: i32 = 2;
pub const ENTITY_SPAWN_BLUE: i32 = 3;
pub const ENTITY_FLAGSTAND_RED: i32 = 4;
pub const ENTITY_FLAGSTAND_BLUE: i32 = 5;
pub const ENTITY_ARMOR_1: i32 = 6;
pub const ENTITY_HEALTH_1: i32 = 7;
pub const ENTITY_WEAPON_SHOTGUN: i32 = 8;
pub const ENTITY_WEAPON_GRENADE: i32 = 9;
pub const ENTITY_POWERUP_NINJA: i32 = 10;
pub const ENTITY_WEAPON_LASER: i32 = 11;
pub const ENTITY_LASER_FAST_CCW: i32 = 12;
pub const ENTITY_LASER_NORMAL_CCW: i32 = 13;
pub const ENTITY_LASER_SLOW_CCW: i32 = 14;
pub const ENTITY_LASER_STOP: i32 = 15;
pub const ENTITY_LASER_SLOW_CW: i32 = 16;
pub const ENTITY_LASER_NORMAL_CW: i32 = 17;
pub const ENTITY_LASER_FAST_CW: i32 = 18;
pub const ENTITY_LASER_SHORT: i32 = 19;
pub const ENTITY_LASER_MEDIUM: i32 = 20;
pub const ENTITY_LASER_LONG: i32 = 21;
pub const ENTITY_LASER_C_SLOW: i32 = 22;
pub const ENTITY_LASER_C_NORMAL: i32 = 23;
pub const ENTITY_LASER_C_FAST: i32 = 24;
pub const ENTITY_LASER_O_SLOW: i32 = 25;
pub const ENTITY_LASER_O_NORMAL: i32 = 26;
pub const ENTITY_LASER_O_FAST: i32 = 27;
pub const ENTITY_PLASMAE: i32 = 29;
pub const ENTITY_PLASMAF: i32 = 30;
pub const ENTITY_PLASMA: i32 = 31;
pub const ENTITY_PLASMAU: i32 = 32;
pub const ENTITY_CRAZY_SHOTGUN_EX: i32 = 33;
pub const ENTITY_CRAZY_SHOTGUN: i32 = 34;
pub const ENTITY_ARMOR_SHOTGUN: i32 = 35;
pub const ENTITY_ARMOR_GRENADE: i32 = 36;
pub const ENTITY_ARMOR_NINJA: i32 = 37;
pub const ENTITY_ARMOR_LASER: i32 = 38;
pub const ENTITY_DRAGGER_WEAK: i32 = 42;
pub const ENTITY_DRAGGER_NORMAL: i32 = 43;
pub const ENTITY_DRAGGER_STRONG: i32 = 44;
pub const ENTITY_DRAGGER_WEAK_NW: i32 = 45;
pub const ENTITY_DRAGGER_NORMAL_NW: i32 = 46;
pub const ENTITY_DRAGGER_STRONG_NW: i32 = 47;
pub const ENTITY_DOOR: i32 = 49;
pub const ENTITY_OFFSET: i32 = 255 - 16 * 4;

// tiles
pub const TILE_AIR: i32 = 0;
pub const TILE_SOLID: i32 = 1;
pub const TILE_DEATH: i32 = 2;
pub const TILE_NOHOOK: i32 = 3;
pub const TILE_NOLASER: i32 = 4;
pub const TILE_THROUGH_CUT: i32 = 5;
pub const TILE_THROUGH: i32 = 6;
pub const TILE_JUMP: i32 = 7;
pub const TILE_FREEZE: i32 = 9;
pub const TILE_TELEINEVIL: i32 = 10;
pub const TILE_UNFREEZE: i32 = 11;
pub const TILE_DFREEZE: i32 = 12;
pub const TILE_DUNFREEZE: i32 = 13;
pub const TILE_TELEINWEAPON: i32 = 14;
pub const TILE_TELEINHOOK: i32 = 15;
pub const TILE_WALLJUMP: i32 = 16;
pub const TILE_EHOOK_ENABLE: i32 = 17;
pub const TILE_EHOOK_DISABLE: i32 = 18;
pub const TILE_HIT_ENABLE: i32 = 19;
pub const TILE_HIT_DISABLE: i32 = 20;
pub const TILE_SOLO_ENABLE: i32 = 21;
pub const TILE_SOLO_DISABLE: i32 = 22;
pub const TILE_SWITCHTIMEDOPEN: i32 = 22;
pub const TILE_SWITCHTIMEDCLOSE: i32 = 23;
pub const TILE_SWITCHOPEN: i32 = 24;
pub const TILE_SWITCHCLOSE: i32 = 25;
pub const TILE_TELEIN: i32 = 26;
pub const TILE_TELEOUT: i32 = 27;
pub const TILE_SPEED_BOOST_OLD: i32 = 28;
pub const TILE_SPEED_BOOST: i32 = 29;
pub const TILE_TELECHECK: i32 = 29;
pub const TILE_TELECHECKOUT: i32 = 30;
pub const TILE_TELECHECKIN: i32 = 31;
pub const TILE_REFILL_JUMPS: i32 = 32;
pub const TILE_START: i32 = 33;
pub const TILE_FINISH: i32 = 34;
pub const TILE_TIME_CHECKPOINT_FIRST: i32 = 35;
pub const TILE_TIME_CHECKPOINT_LAST: i32 = 59;
pub const TILE_STOP: i32 = 60;
pub const TILE_STOPS: i32 = 61;
pub const TILE_STOPA: i32 = 62;
pub const TILE_TELECHECKINEVIL: i32 = 63;
pub const TILE_CP: i32 = 64;
pub const TILE_CP_F: i32 = 65;
pub const TILE_THROUGH_ALL: i32 = 66;
pub const TILE_THROUGH_DIR: i32 = 67;
pub const TILE_TUNE: i32 = 68;
pub const TILE_OLDLASER: i32 = 71;
pub const TILE_NPC: i32 = 72;
pub const TILE_EHOOK: i32 = 73;
pub const TILE_NOHIT: i32 = 74;
pub const TILE_NPH: i32 = 75;
pub const TILE_UNLOCK_TEAM: i32 = 76;
pub const TILE_ADD_TIME: i32 = 79;
pub const TILE_NPC_DISABLE: i32 = 88;
pub const TILE_UNLIMITED_JUMPS_DISABLE: i32 = 89;
pub const TILE_JETPACK_DISABLE: i32 = 90;
pub const TILE_NPH_DISABLE: i32 = 91;
pub const TILE_SUBTRACT_TIME: i32 = 95;
pub const TILE_TELE_GUN_ENABLE: i32 = 96;
pub const TILE_TELE_GUN_DISABLE: i32 = 97;
pub const TILE_ALLOW_TELE_GUN: i32 = 98;
pub const TILE_ALLOW_BLUE_TELE_GUN: i32 = 99;
pub const TILE_NPC_ENABLE: i32 = 104;
pub const TILE_UNLIMITED_JUMPS_ENABLE: i32 = 105;
pub const TILE_JETPACK_ENABLE: i32 = 106;
pub const TILE_NPH_ENABLE: i32 = 107;
pub const TILE_TELE_GRENADE_ENABLE: i32 = 112;
pub const TILE_TELE_GRENADE_DISABLE: i32 = 113;
pub const TILE_TELE_LASER_ENABLE: i32 = 128;
pub const TILE_TELE_LASER_DISABLE: i32 = 129;
pub const TILE_CREDITS_1: i32 = 140;
pub const TILE_CREDITS_2: i32 = 141;
pub const TILE_CREDITS_3: i32 = 142;
pub const TILE_CREDITS_4: i32 = 143;
pub const TILE_LFREEZE: i32 = 144;
pub const TILE_LUNFREEZE: i32 = 145;
pub const TILE_CREDITS_5: i32 = 156;
pub const TILE_CREDITS_6: i32 = 157;
pub const TILE_CREDITS_7: i32 = 158;
pub const TILE_CREDITS_8: i32 = 159;
pub const TILE_ENTITIES_OFF_1: i32 = 190;
pub const TILE_ENTITIES_OFF_2: i32 = 191;

// layers
pub const LAYER_GAME: i32 = 0;
pub const LAYER_FRONT: i32 = 1;
pub const LAYER_TELE: i32 = 2;
pub const LAYER_SPEEDUP: i32 = 3;
pub const LAYER_SWITCH: i32 = 4;
pub const LAYER_TUNE: i32 = 5;
pub const NUM_LAYERS: i32 = 6;

// tile flags
pub const TILEFLAG_XFLIP: i32 = 1 << 0;
pub const TILEFLAG_YFLIP: i32 = 1 << 1;
pub const TILEFLAG_OPAQUE: i32 = 1 << 2;
pub const TILEFLAG_ROTATE: i32 = 1 << 3;

// rotation
pub const ROTATION_0: i32 = 0;
pub const ROTATION_90: i32 = TILEFLAG_ROTATE;
pub const ROTATION_180: i32 = TILEFLAG_XFLIP | TILEFLAG_YFLIP;
pub const ROTATION_270: i32 = TILEFLAG_XFLIP | TILEFLAG_YFLIP | TILEFLAG_ROTATE;

pub const LAYERFLAG_DETAIL: i32 = 1;
pub const TILESLAYERFLAG_GAME: i32 = 1 << 0;
pub const TILESLAYERFLAG_TELE: i32 = 1 << 1;
pub const TILESLAYERFLAG_SPEEDUP: i32 = 1 << 2;
pub const TILESLAYERFLAG_FRONT: i32 = 1 << 3;
pub const TILESLAYERFLAG_SWITCH: i32 = 1 << 4;
pub const TILESLAYERFLAG_TUNE: i32 = 1 << 5;

pub const MAX_MAPIMAGES: usize = 64;
pub const MAX_MAPSOUNDS: usize = 64;

/// `CPoint`: 22.10 fixed point position.
pub type Point = IVec2;
/// `CColor`.
pub type Color = IVec4;

/// `CFixedTime`: milliseconds as an `int`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Pod, Zeroable)]
#[repr(transparent)]
pub struct FixedTime(pub i32);

impl FixedTime {
    pub const fn get_internal(self) -> i32 {
        self.0
    }
    /// `AsSeconds`.
    pub fn as_seconds(self) -> f32 {
        self.0 as f32 / 1000.0
    }
    /// `FromSeconds`: `(int)std::round(Seconds * 1000.0f)`.
    pub fn from_seconds(seconds: f32) -> Self {
        FixedTime((seconds * 1000.0).round() as i32)
    }
}

impl std::ops::Add for FixedTime {
    type Output = FixedTime;
    fn add(self, o: FixedTime) -> FixedTime {
        FixedTime(self.0.wrapping_add(o.0))
    }
}
impl std::ops::Sub for FixedTime {
    type Output = FixedTime;
    fn sub(self, o: FixedTime) -> FixedTime {
        FixedTime(self.0.wrapping_sub(o.0))
    }
}
impl std::ops::AddAssign for FixedTime {
    fn add_assign(&mut self, o: FixedTime) {
        self.0 = self.0.wrapping_add(o.0);
    }
}
impl std::ops::SubAssign for FixedTime {
    fn sub_assign(&mut self, o: FixedTime) {
        self.0 = self.0.wrapping_sub(o.0);
    }
}

/// `CQuad`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct Quad {
    pub points: [Point; 5],
    pub colors: [Color; 4],
    pub texcoords: [Point; 4],
    pub pos_env: i32,
    pub pos_env_offset: i32,
    pub color_env: i32,
    pub color_env_offset: i32,
}

/// `CTile`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct Tile {
    pub index: u8,
    pub flags: u8,
    pub skip: u8,
    pub must_be_0: u8,
}

/// `CMapItemInfo`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemInfo {
    pub version: i32,
    pub author: i32,
    pub map_version: i32,
    pub credits: i32,
    pub license: i32,
}

/// `CMapItemInfoSettings`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemInfoSettings {
    pub version: i32,
    pub author: i32,
    pub map_version: i32,
    pub credits: i32,
    pub license: i32,
    pub settings: i32,
}

/// `CMapItemImage_v1`, also `CMapItemImage`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemImageV1 {
    pub version: i32,
    pub width: i32,
    pub height: i32,
    pub external: i32,
    pub image_name: i32,
    pub image_data: i32,
}
/// `CMapItemImage`.
pub type MapItemImage = MapItemImageV1;

/// `CMapItemImage_v2`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemImageV2 {
    pub version: i32,
    pub width: i32,
    pub height: i32,
    pub external: i32,
    pub image_name: i32,
    pub image_data: i32,
    pub must_be_1: i32,
}

/// `CMapItemGroup_v1`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemGroupV1 {
    pub version: i32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub parallax_x: i32,
    pub parallax_y: i32,
    pub start_layer: i32,
    pub num_layers: i32,
}

/// `CMapItemGroup`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemGroup {
    pub version: i32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub parallax_x: i32,
    pub parallax_y: i32,
    pub start_layer: i32,
    pub num_layers: i32,
    pub use_clipping: i32,
    pub clip_x: i32,
    pub clip_y: i32,
    pub clip_w: i32,
    pub clip_h: i32,
    pub name: [i32; 3],
}

/// `CMapItemLayer`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemLayer {
    pub version: i32,
    pub type_: i32,
    pub flags: i32,
}

/// `CMapItemLayerTilemap_v2`: Teeworlds version 2 tiles layer, earliest supported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemLayerTilemapV2 {
    pub layer: MapItemLayer,
    pub version: i32,
    pub width: i32,
    pub height: i32,
    pub flags: i32,
    pub color: Color,
    pub color_env: i32,
    pub color_env_offset: i32,
    pub image: i32,
    pub data: i32,
}

/// `CMapItemLayerTilemap_v2Legacy`: DDRace's physics data indices appended to
/// version 2 items (possibly only a prefix of them).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemLayerTilemapV2Legacy {
    pub layer: MapItemLayer,
    pub version: i32,
    pub width: i32,
    pub height: i32,
    pub flags: i32,
    pub color: Color,
    pub color_env: i32,
    pub color_env_offset: i32,
    pub image: i32,
    pub data: i32,
    pub tele: i32,
    pub speedup: i32,
    pub front: i32,
    pub switch: i32,
    pub tune: i32,
}

/// `CMapItemLayerTilemap_v3Teeworlds`: version 2 plus the layer name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemLayerTilemapV3Teeworlds {
    pub layer: MapItemLayer,
    pub version: i32,
    pub width: i32,
    pub height: i32,
    pub flags: i32,
    pub color: Color,
    pub color_env: i32,
    pub color_env_offset: i32,
    pub image: i32,
    pub data: i32,
    pub name: [i32; 3],
}

/// `CMapItemLayerTilemap`: the latest tiles layer item. After `Map::load`
/// every tiles layer item has this layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemLayerTilemap {
    pub layer: MapItemLayer,
    pub version: i32,
    pub width: i32,
    pub height: i32,
    pub flags: i32,
    pub color: Color,
    pub color_env: i32,
    pub color_env_offset: i32,
    pub image: i32,
    pub data: i32,
    pub name: [i32; 3],
    pub tele: i32,
    pub speedup: i32,
    pub front: i32,
    pub switch: i32,
    pub tune: i32,
}

const _: () = assert!(size_of::<MapItemLayerTilemapV2>() == 60);
const _: () = assert!(size_of::<MapItemLayerTilemapV2Legacy>() == 80);
const _: () = assert!(size_of::<MapItemLayerTilemapV3Teeworlds>() == 72);
const _: () = assert!(size_of::<MapItemLayerTilemap>() == 92);

/// `CMapItemLayerQuads`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemLayerQuads {
    pub layer: MapItemLayer,
    pub version: i32,
    pub num_quads: i32,
    pub data: i32,
    pub image: i32,
    pub name: [i32; 3],
}

/// `CMapItemVersion`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemVersion {
    pub version: i32,
}

/// `CEnvPoint::MAX_CHANNELS`.
pub const ENVPOINT_MAX_CHANNELS: usize = 4;

/// `CEnvPoint`: basic envelope point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct EnvPoint {
    pub time: FixedTime,
    /// `CURVETYPE_*`; unknown values behave like `CURVETYPE_LINEAR`.
    pub curvetype: i32,
    /// 1-4 channels (22.10 fixed point).
    pub values: [i32; ENVPOINT_MAX_CHANNELS],
}

impl EnvPoint {
    /// `ColorValue`: the four channels as RGBA floats.
    pub fn color_value(&self) -> [f32; 4] {
        self.values.map(fx2f)
    }
    /// `SetColorValue`.
    pub fn set_color_value(&mut self, rgba: [f32; 4]) {
        self.values = rgba.map(f2fx);
    }
}

/// `CEnvPointBezier`: bezier tangents, stored in a separate UUID item in DDNet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct EnvPointBezier {
    pub in_tangent_delta_x: [FixedTime; ENVPOINT_MAX_CHANNELS],
    pub in_tangent_delta_y: [i32; ENVPOINT_MAX_CHANNELS],
    pub out_tangent_delta_x: [FixedTime; ENVPOINT_MAX_CHANNELS],
    pub out_tangent_delta_y: [i32; ENVPOINT_MAX_CHANNELS],
}

/// `CEnvPointBezier_upstream`: upstream Teeworlds' point layout when any
/// envelope has version >= 3.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct EnvPointBezierUpstream {
    pub point: EnvPoint,
    pub bezier: EnvPointBezier,
}

/// `CEnvPoint_runtime`.
pub type EnvPointRuntime = EnvPointBezierUpstream;

/// `CMapItemEnvelope_v1::VERSION_TEEWORLDS_BEZIER`.
pub const ENVELOPE_VERSION_TEEWORLDS_BEZIER: i32 = 3;

/// `CMapItemEnvelope_v1`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemEnvelopeV1 {
    pub version: i32,
    pub channels: i32,
    pub start_point: i32,
    pub num_points: i32,
    pub name: [i32; 8],
}

/// `CMapItemEnvelope_v2`, also `CMapItemEnvelope`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemEnvelope {
    pub version: i32,
    pub channels: i32,
    pub start_point: i32,
    pub num_points: i32,
    pub name: [i32; 8],
    pub synchronized: i32,
}
/// `CMapItemEnvelope_v2`.
pub type MapItemEnvelopeV2 = MapItemEnvelope;

pub const SOUNDSHAPE_RECTANGLE: i32 = 0;
pub const SOUNDSHAPE_CIRCLE: i32 = 1;
pub const SOUNDSHAPE_NUM_SHAPES: i32 = 2;

/// `CSoundShape`: `type_` selects which view of the union `data` holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct SoundShape {
    pub type_: i32,
    /// Rectangle: width and height (22.10). Circle: radius in `data[0]`.
    pub data: [i32; 2],
}

impl SoundShape {
    /// `m_Rectangle`: `(width, height)` in 22.10 fixed point.
    pub fn rectangle(&self) -> (i32, i32) {
        (self.data[0], self.data[1])
    }
    /// `m_Circle.m_Radius`.
    pub fn circle_radius(&self) -> i32 {
        self.data[0]
    }
}

/// `CSoundSource`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct SoundSource {
    pub position: Point,
    pub looped: i32,
    /// 0 - no panning, 1 - panning
    pub pan: i32,
    /// in seconds
    pub time_delay: i32,
    /// [0,255]: 0 - no falloff, 255 - full
    pub falloff: i32,
    pub pos_env: i32,
    pub pos_env_offset: i32,
    pub sound_env: i32,
    pub sound_env_offset: i32,
    pub shape: SoundShape,
}

/// `CMapItemLayerSounds`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemLayerSounds {
    pub layer: MapItemLayer,
    pub version: i32,
    pub num_sources: i32,
    pub data: i32,
    pub sound: i32,
    pub name: [i32; 3],
}

/// `CMapItemSound`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemSound {
    pub version: i32,
    pub external: i32,
    pub sound_name: i32,
    pub sound_data: i32,
    /// Deprecated, may be wrong: use the data size instead. Still written for compatibility.
    pub sound_data_size: i32,
}

/// `CTeleTile`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct TeleTile {
    pub number: u8,
    pub type_: u8,
}

/// `CSpeedupTile`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct SpeedupTile {
    pub force: u8,
    pub max_speed: u8,
    pub type_: u8,
    pub must_be_0: u8,
    pub angle: i16,
}

/// `CSwitchTile`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct SwitchTile {
    pub number: u8,
    pub type_: u8,
    pub flags: u8,
    pub delay: u8,
}

/// `CDoorTile`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct DoorTile {
    pub index: u8,
    pub flags: u8,
    pub number: u8,
}

/// `CTuneTile`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct TuneTile {
    pub number: u8,
    pub type_: u8,
}

/// `IsValidGameTile`.
pub fn is_valid_game_tile(index: i32) -> bool {
    index == TILE_AIR
        || (TILE_SOLID..=TILE_THROUGH).contains(&index)
        || index == TILE_FREEZE
        || (TILE_UNFREEZE..=TILE_DUNFREEZE).contains(&index)
        || (TILE_LFREEZE..=TILE_LUNFREEZE).contains(&index)
        || (TILE_WALLJUMP..=TILE_SOLO_DISABLE).contains(&index)
        || (TILE_REFILL_JUMPS..=TILE_STOPA).contains(&index)
        || (TILE_CP..=TILE_THROUGH_DIR).contains(&index)
        || (TILE_OLDLASER..=TILE_UNLOCK_TEAM).contains(&index)
        || (TILE_NPC_DISABLE..=TILE_NPH_DISABLE).contains(&index)
        || (TILE_TELE_GUN_ENABLE..=TILE_TELE_GUN_DISABLE).contains(&index)
        || (TILE_TELE_GRENADE_ENABLE..=TILE_TELE_GRENADE_DISABLE).contains(&index)
        || (TILE_TELE_LASER_ENABLE..=TILE_TELE_LASER_DISABLE).contains(&index)
        || (TILE_NPC_ENABLE..=TILE_NPH_ENABLE).contains(&index)
        || (TILE_ENTITIES_OFF_1..=TILE_ENTITIES_OFF_2).contains(&index)
        || is_valid_entity(index)
}

/// `IsValidFrontTile`.
pub fn is_valid_front_tile(index: i32) -> bool {
    index == TILE_AIR
        || index == TILE_DEATH
        || (TILE_NOLASER..=TILE_THROUGH).contains(&index)
        || index == TILE_FREEZE
        || (TILE_UNFREEZE..=TILE_DUNFREEZE).contains(&index)
        || (TILE_LFREEZE..=TILE_LUNFREEZE).contains(&index)
        || (TILE_WALLJUMP..=TILE_SOLO_DISABLE).contains(&index)
        || (TILE_REFILL_JUMPS..=TILE_STOPA).contains(&index)
        || (TILE_CP..=TILE_THROUGH_DIR).contains(&index)
        || (TILE_OLDLASER..=TILE_UNLOCK_TEAM).contains(&index)
        || (TILE_NPC_DISABLE..=TILE_NPH_DISABLE).contains(&index)
        || (TILE_TELE_GUN_ENABLE..=TILE_ALLOW_BLUE_TELE_GUN).contains(&index)
        || (TILE_TELE_GRENADE_ENABLE..=TILE_TELE_GRENADE_DISABLE).contains(&index)
        || (TILE_TELE_LASER_ENABLE..=TILE_TELE_LASER_DISABLE).contains(&index)
        || (TILE_NPC_ENABLE..=TILE_NPH_ENABLE).contains(&index)
        || (TILE_ENTITIES_OFF_1..=TILE_ENTITIES_OFF_2).contains(&index)
        || is_valid_entity(index)
}

/// `IsValidTeleTile`.
pub fn is_valid_tele_tile(index: i32) -> bool {
    matches!(
        index,
        TILE_TELEINEVIL
            | TILE_TELEINWEAPON
            | TILE_TELEINHOOK
            | TILE_TELEIN
            | TILE_TELEOUT
            | TILE_TELECHECK
            | TILE_TELECHECKOUT
            | TILE_TELECHECKIN
            | TILE_TELECHECKINEVIL
    )
}

/// `IsTeleTileCheckpoint` (assumes a valid tele tile index).
pub fn is_tele_tile_checkpoint(index: i32) -> bool {
    index == TILE_TELECHECK || index == TILE_TELECHECKOUT
}

/// `IsTeleTileNumberUsed` (assumes a valid tele tile index).
pub fn is_tele_tile_number_used(index: i32, checkpoint: bool) -> bool {
    if checkpoint {
        return is_tele_tile_checkpoint(index);
    }
    !is_tele_tile_checkpoint(index) && index != TILE_TELECHECKIN && index != TILE_TELECHECKINEVIL
}

/// `IsTeleTileNumberUsedAny` (does not check for checkpoint only).
pub fn is_tele_tile_number_used_any(index: i32) -> bool {
    index != TILE_TELECHECKIN && index != TILE_TELECHECKINEVIL
}

/// `IsValidSpeedupTile`.
pub fn is_valid_speedup_tile(index: i32) -> bool {
    index == TILE_SPEED_BOOST_OLD || index == TILE_SPEED_BOOST
}

/// `IsValidSwitchTile`.
pub fn is_valid_switch_tile(index: i32) -> bool {
    matches!(
        index,
        TILE_JUMP
            | TILE_FREEZE
            | TILE_DFREEZE
            | TILE_DUNFREEZE
            | TILE_LFREEZE
            | TILE_LUNFREEZE
            | TILE_HIT_ENABLE
            | TILE_HIT_DISABLE
            | TILE_ADD_TIME
            | TILE_SUBTRACT_TIME
            | TILE_ALLOW_TELE_GUN
            | TILE_ALLOW_BLUE_TELE_GUN
    ) || (TILE_SWITCHTIMEDOPEN..=TILE_SWITCHCLOSE).contains(&index)
        || (is_valid_entity(index) && index >= ENTITY_OFFSET + ENTITY_ARMOR_1)
}

/// `IsSwitchTileFlagsUsed` (assumes a valid switch tile index).
pub fn is_switch_tile_flags_used(index: i32) -> bool {
    index != TILE_FREEZE && index != TILE_DFREEZE && index != TILE_DUNFREEZE
}

/// `IsSwitchTileNumberUsed` (assumes a valid switch tile index).
pub fn is_switch_tile_number_used(index: i32) -> bool {
    index != TILE_JUMP
        && index != TILE_HIT_ENABLE
        && index != TILE_HIT_DISABLE
        && index != TILE_ALLOW_TELE_GUN
        && index != TILE_ALLOW_BLUE_TELE_GUN
}

/// `IsSwitchTileDelayUsed` (assumes a valid switch tile index).
pub fn is_switch_tile_delay_used(index: i32) -> bool {
    index != TILE_DFREEZE && index != TILE_DUNFREEZE
}

/// `IsValidTuneTile`.
pub fn is_valid_tune_tile(index: i32) -> bool {
    index == TILE_TUNE
}

/// `IsValidEntity`.
pub fn is_valid_entity(index: i32) -> bool {
    let index = index.wrapping_sub(ENTITY_OFFSET);
    (ENTITY_SPAWN..=ENTITY_LASER_O_FAST).contains(&index)
        || (ENTITY_PLASMAE..=ENTITY_ARMOR_LASER).contains(&index)
        || (ENTITY_DRAGGER_WEAK..=ENTITY_DRAGGER_STRONG_NW).contains(&index)
        || index == ENTITY_DOOR
}

/// `IsRotatableTile`.
pub fn is_rotatable_tile(index: i32) -> bool {
    let entity = index.wrapping_sub(ENTITY_OFFSET);
    matches!(
        index,
        TILE_STOP
            | TILE_STOPS
            | TILE_CP
            | TILE_CP_F
            | TILE_THROUGH_DIR
            | TILE_ENTITIES_OFF_1
            | TILE_ENTITIES_OFF_2
    ) || entity == ENTITY_CRAZY_SHOTGUN_EX
        || entity == ENTITY_CRAZY_SHOTGUN
        || (ENTITY_ARMOR_1..=ENTITY_WEAPON_LASER).contains(&entity)
        || (ENTITY_ARMOR_SHOTGUN..=ENTITY_ARMOR_LASER).contains(&entity)
}

/// `IsCreditsTile`.
pub fn is_credits_tile(tile_index: i32) -> bool {
    matches!(
        tile_index,
        TILE_CREDITS_1
            | TILE_CREDITS_2
            | TILE_CREDITS_3
            | TILE_CREDITS_4
            | TILE_CREDITS_5
            | TILE_CREDITS_6
            | TILE_CREDITS_7
            | TILE_CREDITS_8
    )
}

/// `PackColor`: RGBA bytes into one `int`, red in the top byte.
pub fn pack_color(color: &Color) -> i32 {
    let mut packed: i32 = 0;
    packed |= (color.r & 0xFF) << 24;
    packed |= (color.g & 0xFF) << 16;
    packed |= (color.b & 0xFF) << 8;
    packed |= color.a & 0xFF;
    packed
}

/// `UnpackColor`.
pub fn unpack_color(packed: i32) -> Color {
    Color::new(
        (packed >> 24) & 0xFF,
        (packed >> 16) & 0xFF,
        (packed >> 8) & 0xFF,
        packed & 0xFF,
    )
}

/// `RotatePoints`: rotates points around `center` by `rotation` radians,
/// truncating to int.
pub fn rotate_points(center: &IVec2, points: &mut [IVec2], rotation: f32) {
    let cos = rotation.cos();
    let sin = rotation.sin();
    for point in points {
        let offset = IVec2::new(
            point.x.wrapping_sub(center.x),
            point.y.wrapping_sub(center.y),
        );
        point.x = (offset.x as f32 * cos - offset.y as f32 * sin + center.x as f32) as i32;
        point.y = (offset.x as f32 * sin + offset.y as f32 * cos + center.y as f32) as i32;
    }
}

/// `StrToInts` (from `game/gamecore.cpp`): packs a string into ints the way
/// map item names are stored. Panics if the string does not fit.
pub fn str_to_ints(ints: &mut [i32], s: &[u8]) {
    assert!(!ints.is_empty(), "StrToInts: NumInts invalid");
    let len = s.iter().position(|&b| b == 0).unwrap_or(s.len());
    let str_size = len + 1;
    assert!(str_size <= ints.len() * 4, "StrToInts: string truncated");
    for (i, out) in ints.iter_mut().enumerate() {
        let mut buf = [0i32; 4];
        for (c, b) in buf.iter_mut().enumerate() {
            let at = i * 4 + c;
            if at < len {
                // `char` is signed
                *b = s[at] as i8 as i32;
            }
        }
        *out = ((buf[0] + 128) << 24)
            | ((buf[1] + 128) << 16)
            | ((buf[2] + 128) << 8)
            | (buf[3] + 128);
    }
    // Last byte is always zero and unused in this format
    *ints.last_mut().unwrap() &= 0xFFFFFF00u32 as i32;
}

/// `IntsToStr` (from `game/gamecore.cpp`): unpacks a map item name. Returns the
/// bytes up to the first NUL, or `None` (the original returns false and an
/// empty string) if they are not valid UTF-8.
pub fn ints_to_str(ints: &[i32]) -> Option<Vec<u8>> {
    assert!(!ints.is_empty(), "IntsToStr: NumInts invalid");
    let mut buf: Vec<u8> = Vec::with_capacity(ints.len() * 4);
    for &v in ints {
        buf.push((((v >> 24) & 0xff) - 128) as u8);
        buf.push((((v >> 16) & 0xff) - 128) as u8);
        buf.push((((v >> 8) & 0xff) - 128) as u8);
        buf.push(((v & 0xff) - 128) as u8);
    }
    // Ensure null-termination
    *buf.last_mut().unwrap() = 0;
    let len = buf.iter().position(|&b| b == 0).unwrap();
    buf.truncate(len);
    if renet_shared::str::utf8_check(&buf) {
        Some(buf)
    } else {
        None
    }
}
