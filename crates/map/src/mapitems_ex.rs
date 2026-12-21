//! Port of `game/mapitems_ex.{h,cpp}` and `mapitems_ex_types.h`: map item
//! types identified by UUID.

use crate::uuid::{GLOBAL_UUID_MANAGER, MAPITEM_TYPE_NAMES, OFFSET_UUID};
use bytemuck::{Pod, Zeroable};

/// `OFFSET_MAPITEMTYPE_UUID`: after the 20 extended net messages, 21
/// teehistorian chunks and 43 extended game objects/messages registered before
/// the map item types.
pub const OFFSET_MAPITEMTYPE_UUID: i32 = OFFSET_UUID + 84;
/// `MAPITEMTYPE_TEST` ("mapitemtype-test@ddnet.tw").
pub const MAPITEMTYPE_TEST: i32 = OFFSET_MAPITEMTYPE_UUID;
/// `MAPITEMTYPE_AUTOMAPPER_CONFIG` ("mapitemtype-automapper-config@ddnet.tw").
pub const MAPITEMTYPE_AUTOMAPPER_CONFIG: i32 = OFFSET_MAPITEMTYPE_UUID + 1;
/// `MAPITEMTYPE_ENVPOINTS_BEZIER` ("mapitemtype-envpoints-bezier@ddnet.tw").
pub const MAPITEMTYPE_ENVPOINTS_BEZIER: i32 = OFFSET_MAPITEMTYPE_UUID + 2;
/// `END_MAPITEMTYPES_UUID`.
pub const END_MAPITEMTYPES_UUID: i32 = OFFSET_MAPITEMTYPE_UUID + MAPITEM_TYPE_NAMES.len() as i32;

/// `CMapItemTest`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemTest {
    pub version: i32,
    pub fields: [i32; 2],
    pub field3: i32,
    pub field4: i32,
}

/// `CMapItemAutomapperConfig::FLAG_AUTOMATIC`.
pub const AUTOMAPPER_CONFIG_FLAG_AUTOMATIC: i32 = 1;

/// `CMapItemAutomapperConfig`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct MapItemAutomapperConfig {
    pub version: i32,
    pub group_id: i32,
    pub layer_id: i32,
    pub automapper_config: i32,
    pub automapper_seed: i32,
    pub flags: i32,
}

/// Checks that the registry assigned the ids above (the original derives them
/// from the same registration order at compile time).
pub fn mapitem_type_ids_consistent() -> bool {
    MAPITEM_TYPE_NAMES
        .iter()
        .enumerate()
        .all(|(i, name)| GLOBAL_UUID_MANAGER.get_name(OFFSET_MAPITEMTYPE_UUID + i as i32) == *name)
}
