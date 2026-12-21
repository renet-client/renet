//! `CSnapshotDelta`: creating and applying snapshot deltas.

use std::fmt;

use crate::snapshot::HEADER_SIZE;
use crate::{MAX_ID, MAX_TYPE, Snapshot, SnapshotBuilder, Uuid, UuidResolver};

/// `CSnapshotDelta::MAX_NETOBJSIZES`
const MAX_NETOBJSIZES: usize = 64;
/// `HASHLIST_SIZE`
const HASHLIST_SIZE: usize = 256;
/// `HASHLIST_BUCKET_SIZE`
const HASHLIST_BUCKET_SIZE: usize = 64;
/// Size of the delta header (`CData` without `m_aData`) in ints.
const DELTA_HEADER_INTS: usize = 3;

/// Why [`SnapshotDelta::unpack_delta`] rejected a delta. [`UnpackDeltaError::code`]
/// is the C++ return value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnpackDeltaError {
    /// -101: the deleted keys run past the end.
    DeletedPastEnd,
    /// -102: no room for an updated item's type and id.
    UpdatePastEnd,
    /// -103: no room for an updated item's size.
    SizePastEnd,
    /// -201: negative number of deleted items.
    NegativeDeleted,
    /// -202: item type out of range.
    TypeOutOfRange,
    /// -203: item id out of range.
    IdOutOfRange,
    /// -204: item size out of range.
    SizeOutOfRange,
    /// -205: item data does not fit into the delta.
    DataPastEnd,
    /// -206: size differs from an item already in the new snapshot.
    SizeMismatchNew,
    /// -207: size differs from the item in the old snapshot.
    SizeMismatchOld,
    /// -301: a kept item does not fit into the new snapshot.
    KeepFailed,
    /// -302: an updated item does not fit into the new snapshot.
    UpdateFailed,
}

impl UnpackDeltaError {
    /// The C++ error code.
    pub fn code(self) -> i32 {
        match self {
            Self::DeletedPastEnd => -101,
            Self::UpdatePastEnd => -102,
            Self::SizePastEnd => -103,
            Self::NegativeDeleted => -201,
            Self::TypeOutOfRange => -202,
            Self::IdOutOfRange => -203,
            Self::SizeOutOfRange => -204,
            Self::DataPastEnd => -205,
            Self::SizeMismatchNew => -206,
            Self::SizeMismatchOld => -207,
            Self::KeepFailed => -301,
            Self::UpdateFailed => -302,
        }
    }
}

impl fmt::Display for UnpackDeltaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "delta unpack failed. error={}", self.code())
    }
}

impl std::error::Error for UnpackDeltaError {}

/// Static item sizes and per-type receive statistics (`CSnapshotDelta`).
/// `Clone` is the C++ copy constructor.
#[derive(Clone, Debug)]
pub struct SnapshotDelta {
    /// `m_aItemSizes`, in bytes; 0 = the size is sent with the item.
    item_sizes: [i16; MAX_NETOBJSIZES],
    /// `m_aSnapshotDataRate`, in bits.
    data_rate: Box<[u64]>,
    /// `m_aSnapshotDataUpdates`
    data_updates: Box<[u64]>,
}

impl Default for SnapshotDelta {
    fn default() -> Self {
        Self::new()
    }
}

/// `CItemList[HASHLIST_SIZE]`, filled by `GenerateHash`.
struct HashList {
    buckets: Vec<Vec<(i32, i32)>>,
}

/// `CalcHashId` (djb2 over the key's four bytes, low byte first).
fn calc_hash_id(key: i32) -> usize {
    let mut hash: u32 = 5381;
    for shift in 0..4 {
        hash = (hash << 5)
            .wrapping_add(hash)
            .wrapping_add(((key >> (shift * 8)) & 0xff) as u32);
    }
    hash as usize % HASHLIST_SIZE
}

impl HashList {
    /// `GenerateHash`: keys beyond a full bucket are silently not indexed.
    fn new(snapshot: &Snapshot) -> Self {
        let mut buckets = vec![Vec::new(); HASHLIST_SIZE];
        for i in 0..snapshot.num_items() {
            let key = snapshot.item_key(i);
            let bucket: &mut Vec<(i32, i32)> = &mut buckets[calc_hash_id(key)];
            if bucket.len() < HASHLIST_BUCKET_SIZE {
                bucket.push((key, i));
            }
        }
        HashList { buckets }
    }

    /// `GetItemIndexHashed`
    fn index_of(&self, key: i32) -> i32 {
        self.buckets[calc_hash_id(key)]
            .iter()
            .find(|&&(k, _)| k == key)
            .map_or(-1, |&(_, i)| i)
    }
}

/// Number of bytes `CVariableInt::Pack` uses for `v`.
fn packed_len(v: i32) -> u64 {
    let mut v = if v < 0 { !v } else { v };
    let mut len = 1;
    v >>= 6;
    while v != 0 {
        len += 1;
        v >>= 7;
    }
    len
}

/// Never called: unpacking only builds non-extended items.
struct NoUuids;

impl UuidResolver for NoUuids {
    fn get_uuid(&self, id: i32) -> Uuid {
        unreachable!("UUID of type {id} requested while unpacking a delta")
    }
    fn lookup_uuid(&self, _uuid: &Uuid) -> i32 {
        unreachable!("UUID lookup while unpacking a delta")
    }
}

impl SnapshotDelta {
    /// The empty delta (`EmptyDelta()`, 12 bytes: nothing deleted, nothing updated).
    pub const EMPTY_DELTA: [i32; DELTA_HEADER_INTS] = [0; DELTA_HEADER_INTS];

    pub fn new() -> Self {
        SnapshotDelta {
            item_sizes: [0; MAX_NETOBJSIZES],
            data_rate: vec![0; MAX_TYPE as usize + 1].into_boxed_slice(),
            data_updates: vec![0; MAX_TYPE as usize + 1].into_boxed_slice(),
        }
    }

    /// `GetDataRate(Index)`: bits received for item type `index` (internal type).
    pub fn get_data_rate(&self, index: usize) -> u64 {
        self.data_rate[index]
    }

    /// `GetDataUpdates(Index)`: updates received for item type `index`.
    pub fn get_data_updates(&self, index: usize) -> u64 {
        self.data_updates[index]
    }

    /// `SetStaticsize(ItemType, Size)`: items of this type are sent without their
    /// size, which is `size` bytes (0 switches back to sending the size).
    pub fn set_staticsize(&mut self, item_type: i32, size: usize) {
        assert!(
            item_type >= 0 && (item_type as usize) < MAX_NETOBJSIZES,
            "ItemType invalid"
        );
        assert!(size <= i16::MAX as usize, "Size invalid");
        self.item_sizes[item_type as usize] = size as i16;
    }

    /// `EmptyDelta()`
    pub fn empty_delta(&self) -> &'static [i32] {
        &Self::EMPTY_DELTA
    }

    /// Static size of `ty` in bytes, 0 if none. The C++ reads out of bounds for
    /// negative types; they are treated as having no static size here.
    fn static_size(&self, ty: i32) -> i32 {
        usize::try_from(ty)
            .ok()
            .and_then(|t| self.item_sizes.get(t))
            .map_or(0, |&s| s as i32)
    }

    /// `DiffItem`: `out = current - past` (wrapping); true if any int differs.
    pub fn diff_item(past: &[i32], current: &[i32], out: &mut [i32]) -> bool {
        let mut needed = 0;
        for ((o, &c), &p) in out.iter_mut().zip(current).zip(past) {
            *o = (c as u32).wrapping_sub(p as u32) as i32;
            needed |= *o;
        }
        needed != 0
    }

    /// `CreateDelta(pFrom, pTo, pDstData)`: the delta from `from` to `to` as
    /// ints. Empty when nothing changed (the C++ returns 0 then).
    ///
    /// Quirk kept: an item that changed size is diffed against as many ints of
    /// the old snapshot as the new item has, reading past the old item (zero
    /// past the end of the old snapshot, where the C++ reads its buffer).
    pub fn create_delta(&self, from: &Snapshot, to: &Snapshot) -> Vec<i32> {
        let mut out = vec![0i32; DELTA_HEADER_INTS];
        let (mut num_deleted, mut num_updated) = (0, 0);

        // pack deleted stuff
        let hash_to = HashList::new(to);
        for i in 0..from.num_items() {
            let key = from.item_key(i);
            if hash_to.index_of(key) == -1 {
                num_deleted += 1;
                out.push(key);
            }
        }

        let hash_from = HashList::new(from);
        let past_indices: Vec<i32> = (0..to.num_items())
            .map(|i| hash_from.index_of(to.item_key(i)))
            .collect();

        let mut diff = Vec::new();
        for (i, &past_index) in (0..to.num_items()).zip(&past_indices) {
            let item_ints = (to.get_item_size(i) / 4) as usize;
            let cur_key = to.item_key(i);
            let (cur_type, cur_id) = (cur_key >> 16, cur_key & 0xffff);
            let cur_start = to.item_data_word(i);
            let include_size =
                cur_type >= MAX_NETOBJSIZES as i32 || self.static_size(cur_type) == 0;
            let current: Vec<i32> = (0..item_ints)
                .map(|b| to.word(cur_start + b as i64))
                .collect();

            if past_index != -1 {
                let past_start = from.item_data_word(past_index);
                let past: Vec<i32> = (0..item_ints)
                    .map(|b| from.word(past_start + b as i64))
                    .collect();
                diff.resize(item_ints, 0);
                if Self::diff_item(&past, &current, &mut diff) {
                    out.push(cur_type);
                    out.push(cur_id);
                    if include_size {
                        out.push(item_ints as i32);
                    }
                    out.extend_from_slice(&diff);
                    num_updated += 1;
                }
            } else {
                out.push(cur_type);
                out.push(cur_id);
                if include_size {
                    out.push(item_ints as i32);
                }
                out.extend_from_slice(&current);
                num_updated += 1;
            }
        }

        if num_deleted == 0 && num_updated == 0 {
            return Vec::new();
        }
        out[0] = num_deleted;
        out[1] = num_updated;
        out
    }

    /// `UnpackDelta(pFrom, pTo, pSrcData, DataSize)` with `DataSize = 4 * delta.len()`.
    ///
    /// Header ints missing from a delta shorter than 3 ints are read as zero (the
    /// C++ reads whatever follows in its buffer). The statistics are updated for
    /// every item applied before an error, as in the C++.
    pub fn unpack_delta(
        &mut self,
        from: &Snapshot,
        delta: &[i32],
    ) -> Result<Snapshot, UnpackDeltaError> {
        self.unpack(from, delta, delta.len() as i64 * 4)
    }

    /// [`SnapshotDelta::unpack_delta`] on raw bytes, `DataSize = delta.len()`
    /// (which need not be a multiple of 4).
    pub fn unpack_delta_bytes(
        &mut self,
        from: &Snapshot,
        delta: &[u8],
    ) -> Result<Snapshot, UnpackDeltaError> {
        let mut words = vec![0i32; delta.len().div_ceil(4)];
        bytemuck::cast_slice_mut::<i32, u8>(&mut words)[..delta.len()].copy_from_slice(delta);
        self.unpack(from, &words, delta.len() as i64)
    }

    fn unpack(
        &mut self,
        from: &Snapshot,
        src: &[i32],
        data_size: i64,
    ) -> Result<Snapshot, UnpackDeltaError> {
        use UnpackDeltaError as E;
        let rd = |i: usize| src.get(i).copied().unwrap_or(0);
        let num_deleted = rd(0);
        let num_updated = rd(1);
        // Byte position (relative to the delta start) of the read cursor `pData`.
        let mut pos = DELTA_HEADER_INTS;

        let mut builder = SnapshotBuilder::new();
        builder.init(false);

        // unpack deleted stuff
        if num_deleted < 0 {
            return Err(E::NegativeDeleted);
        }
        // `pEnd - pData` on int pointers: the byte distance divided by 4, rounded
        // down (the compilers shift arithmetically).
        if num_deleted as i64 > (data_size - (pos * 4) as i64) >> 2 {
            return Err(E::DeletedPastEnd);
        }
        let deleted = &src[pos..pos + num_deleted as usize];
        pos += num_deleted as usize;

        // copy all non deleted stuff
        for i in 0..from.num_items() {
            let item = from.get_item(i);
            if !deleted.contains(&item.key())
                && !builder.new_item(item.internal_type(), item.id(), item.data(), &NoUuids)
            {
                return Err(E::KeepFailed);
            }
        }

        // unpack updated stuff
        let fits = |pos: usize, bytes: i64| (pos * 4) as i64 + bytes <= data_size;
        for _ in 0..num_updated {
            if !fits(pos, 8) {
                return Err(E::UpdatePastEnd);
            }
            let ty = src[pos];
            pos += 1;
            if !(0..=MAX_TYPE).contains(&ty) {
                return Err(E::TypeOutOfRange);
            }
            let id = src[pos];
            pos += 1;
            if !(0..=MAX_ID).contains(&id) {
                return Err(E::IdOutOfRange);
            }

            let static_size = self.static_size(ty);
            let item_size = if (ty as usize) < MAX_NETOBJSIZES && static_size != 0 {
                static_size
            } else {
                if !fits(pos, 4) {
                    return Err(E::SizePastEnd);
                }
                let ints = src[pos];
                if ints < 0 || ints as usize > i32::MAX as usize / 4 {
                    return Err(E::SizeOutOfRange);
                }
                pos += 1;
                ints * 4
            };
            if item_size < 0 || data_size - ((pos * 4) as i64) < item_size as i64 {
                return Err(E::DataPastEnd);
            }

            let key = (ty << 16) | id;
            let n = item_size as usize / 4;
            let payload = &src[pos..pos + n];

            // create the item if needed
            let new_data = match builder.find_item_index_by_key(key) {
                Some(index) => {
                    if item_size != builder.get_item_size(index) {
                        return Err(E::SizeMismatchNew);
                    }
                    builder.get_item_data(index)
                }
                None => builder
                    .new_item_raw(ty, id, item_size, &NoUuids)
                    .ok_or(E::UpdateFailed)?,
            };

            let from_index = from.get_item_index(key);
            if from_index != -1 {
                if from.get_item_size(from_index) != item_size {
                    return Err(E::SizeMismatchOld);
                }
                // we got an update so we need to apply the diff (`UndiffItem`)
                let rate = &mut self.data_rate[ty as usize];
                for ((out, &past), &d) in new_data
                    .iter_mut()
                    .zip(from.get_item(from_index).data())
                    .zip(payload)
                {
                    *out = (past as u32).wrapping_add(d as u32) as i32;
                    *rate += if d == 0 { 1 } else { packed_len(d) * 8 };
                }
            } else {
                // no previous, just copy the data
                new_data.copy_from_slice(payload);
                self.data_rate[ty as usize] += item_size as u64 * 8;
            }
            self.data_updates[ty as usize] += 1;
            pos += n;
        }

        // finish up
        let snap = builder.finish();
        debug_assert!(snap.size() >= HEADER_SIZE);
        Ok(snap)
    }
}
