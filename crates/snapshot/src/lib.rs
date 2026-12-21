//! Port of DDNet `src/engine/shared/snapshot.{h,cpp}` (and `CSnapshotBuilder::Init7`
//! from `src/engine/shared/sixup_translate_snapshot.cpp`).
//!
//! The byte layout is the C++ one: a snapshot is `[data_size, num_items,
//! offsets[num_items], items...]` in native-endian `i32`s, every item is
//! `[type_and_id, data...]`, and a delta is `[num_deleted, num_updated, 0,
//! deleted_keys..., (type, id, [size,] data...)...]`. [`Snapshot`] keeps that
//! raw int array and exposes it through [`Snapshot::as_words`] and
//! [`Snapshot::as_bytes`].
//!
//! Extended (UUID) item types need the UUID manager; this crate takes it as a
//! [`UuidResolver`] instead of reaching for the C++ global `g_UuidManager`.

mod builder;
mod delta;
mod snapshot;
mod storage;

pub use builder::SnapshotBuilder;
pub use delta::{SnapshotDelta, UnpackDeltaError};
pub use snapshot::{Snapshot, SnapshotItem};
pub use storage::{SnapshotHolder, SnapshotStorage};

/// `CSnapshot::OFFSET_UUID_TYPE`: internal item types from here up are
/// extended item types whose UUID is stored in a type-0 item.
pub const OFFSET_UUID_TYPE: i32 = 0x4000;
/// `CSnapshot::MAX_TYPE`
pub const MAX_TYPE: i32 = 0x7fff;
/// `CSnapshot::MAX_ID`
pub const MAX_ID: i32 = 0xffff;
/// `CSnapshot::MAX_ITEMS`
pub const MAX_ITEMS: usize = 1024;
/// `CSnapshot::MAX_PARTS`
pub const MAX_PARTS: usize = 64;
/// `CSnapshot::MAX_SIZE`, in bytes (size of a `CSnapshotBuffer`).
pub const MAX_SIZE: usize = MAX_PARTS * 1024;
/// Size of a `CSnapshotDeltaBuffer` in bytes ("a delta always fits into twice
/// the snapshot size").
pub const MAX_DELTA_SIZE: usize = 2 * MAX_SIZE;

/// Copied from `src/engine/shared/uuid_manager.h` (`OFFSET_UUID`): external
/// type ids from here up are UUID-registered types.
pub const OFFSET_UUID: i32 = 1 << 16;
/// Copied from `src/engine/shared/uuid_manager.h` (`UUID_UNKNOWN`).
pub const UUID_UNKNOWN: i32 = -1;
/// Copied from `src/engine/shared/uuid_manager.h` (`UUID_INT_SIZE`).
pub const UUID_INT_SIZE: usize = 4;
/// Copied from `src/engine/shared/protocol.h` (`MAX_SNAPSHOT_PACKSIZE`): payload
/// bytes of one snapshot part. Not used by the snapshot code itself; the client
/// reassembles parts with it.
pub const MAX_SNAPSHOT_PACKSIZE: usize = 900;

/// A UUID as its 16 raw bytes (`CUuid::m_aData`).
pub type Uuid = [u8; 16];

/// The two `CUuidManager` lookups the snapshot code uses.
pub trait UuidResolver {
    /// `CUuidManager::GetUuid`: the UUID of a registered type id (`>= OFFSET_UUID`).
    fn get_uuid(&self, id: i32) -> Uuid;
    /// `CUuidManager::LookupUuid`: the type id registered for `uuid`, or
    /// [`UUID_UNKNOWN`].
    fn lookup_uuid(&self, uuid: &Uuid) -> i32;
}

/// `UuidToInts`: the UUID as four big-endian 32-bit ints.
pub fn uuid_to_ints(uuid: &Uuid) -> [i32; UUID_INT_SIZE] {
    std::array::from_fn(|i| {
        i32::from_be_bytes([
            uuid[i * 4],
            uuid[i * 4 + 1],
            uuid[i * 4 + 2],
            uuid[i * 4 + 3],
        ])
    })
}

/// `UuidFromInts`: inverse of [`uuid_to_ints`].
pub fn uuid_from_ints(ints: [i32; UUID_INT_SIZE]) -> Uuid {
    let mut uuid = [0; 16];
    for (chunk, v) in uuid.chunks_exact_mut(4).zip(ints) {
        chunk.copy_from_slice(&v.to_be_bytes());
    }
    uuid
}

/// Copied from the generated `src/generated/protocolglue.h` /
/// `protocolglue_generated.cpp` (`gs_Obj_SixToSeven`, from
/// `datasrc/crosscompile.py` at the pinned commit): 0.6 object type → 0.7.
const OBJ_SIX_TO_SEVEN: [i32; 21] = [
    0, 1, 2, 3, 4, 5, -1, 6, 9, 10, 11, -1, 12, 16, 17, 18, 19, 20, -1, 21, -1,
];

/// `Obj_SixToSeven`
fn obj_six_to_seven(a: i32) -> i32 {
    usize::try_from(a)
        .ok()
        .and_then(|a| OBJ_SIX_TO_SEVEN.get(a).copied())
        .unwrap_or(-1)
}
