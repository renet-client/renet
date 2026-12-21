//! `CSnapshot` and `CSnapshotItem`.

use crate::{
    MAX_ITEMS, MAX_SIZE, OFFSET_UUID, OFFSET_UUID_TYPE, UUID_INT_SIZE, UuidResolver,
    uuid_from_ints, uuid_to_ints,
};

/// Size of the `CSnapshot` header (`m_DataSize`, `m_NumItems`) in bytes.
pub(crate) const HEADER_SIZE: usize = 8;
/// Size of a `CSnapshotItem` header (`m_TypeAndId`) in bytes.
pub(crate) const ITEM_HEADER_SIZE: usize = 4;

/// One item of a snapshot: its key and its data ints (`CSnapshotItem`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotItem<'a> {
    key: i32,
    data: &'a [i32],
}

impl<'a> SnapshotItem<'a> {
    /// `m_TypeAndId` (`Key()`).
    pub fn key(&self) -> i32 {
        self.key
    }
    /// `InternalType()`: the upper 16 bits of the key (arithmetic shift).
    pub fn internal_type(&self) -> i32 {
        self.key >> 16
    }
    /// `Id()`: the lower 16 bits of the key.
    pub fn id(&self) -> i32 {
        self.key & 0xffff
    }
    /// The item's data; its length is `GetItemSize(Index) / 4`.
    pub fn data(&self) -> &'a [i32] {
        self.data
    }
}

/// A snapshot in the C++ memory layout (`CSnapshot` inside a `CSnapshotBuffer`).
///
/// The content is not required to be valid: like a `CSnapshotBuffer` it can hold
/// any bytes, and [`Snapshot::is_valid`] tells whether it may be used. Accessors
/// on a snapshot that fails `is_valid` may panic where the C++ reads garbage.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Snapshot {
    /// The raw ints; bytes past `size` (to the next int) are zero.
    words: Vec<i32>,
    /// Size in bytes (what the C++ passes around as the snapshot size).
    size: usize,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self::empty()
    }
}

impl Snapshot {
    /// `CSnapshot::EmptySnapshot()`: no items, no data (8 bytes).
    pub fn empty() -> Self {
        Snapshot {
            words: vec![0, 0],
            size: HEADER_SIZE,
        }
    }

    /// A snapshot holding a copy of `bytes` (as received or read from a file).
    /// Nothing is validated; call [`Snapshot::is_valid`] with `bytes.len()`.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let mut words = vec![0i32; bytes.len().div_ceil(4)];
        bytemuck::cast_slice_mut::<i32, u8>(&mut words)[..bytes.len()].copy_from_slice(bytes);
        Snapshot {
            words,
            size: bytes.len(),
        }
    }

    /// A snapshot made of `words` (size `4 * words.len()` bytes).
    pub fn from_words(words: Vec<i32>) -> Self {
        let size = words.len() * 4;
        Snapshot { words, size }
    }

    pub(crate) fn from_parts(words: Vec<i32>, size: usize) -> Self {
        debug_assert!(words.len() * 4 >= size);
        Snapshot { words, size }
    }

    /// The raw bytes (`size()` of them), exactly as the C++ has them in memory.
    pub fn as_bytes(&self) -> &[u8] {
        &bytemuck::cast_slice::<i32, u8>(&self.words)[..self.size]
    }

    /// The raw ints. If `size()` is not a multiple of 4 the last int is
    /// zero-padded.
    pub fn as_words(&self) -> &[i32] {
        &self.words
    }

    /// Size in bytes.
    pub fn size(&self) -> usize {
        self.size
    }

    /// Int at word index `i`, zero past the stored data (the C++ reads whatever
    /// follows in its buffer there).
    pub(crate) fn word(&self, i: i64) -> i32 {
        usize::try_from(i)
            .ok()
            .and_then(|i| self.words.get(i).copied())
            .unwrap_or(0)
    }

    /// Int at byte position `pos` (possibly unaligned), zero-padded like [`Self::word`].
    fn read_i32(&self, pos: i64) -> i32 {
        if pos % 4 == 0 {
            return self.word(pos / 4);
        }
        let bytes = bytemuck::cast_slice::<i32, u8>(&self.words);
        let b = |k: i64| {
            usize::try_from(pos + k)
                .ok()
                .and_then(|p| bytes.get(p).copied())
                .unwrap_or(0)
        };
        i32::from_ne_bytes([b(0), b(1), b(2), b(3)])
    }

    /// `m_DataSize`
    pub fn data_size(&self) -> i32 {
        self.word(0)
    }

    /// `m_NumItems`
    pub fn num_items(&self) -> i32 {
        self.word(1)
    }

    /// `TotalSize()`: header + offsets + data, in bytes.
    pub fn total_size(&self) -> i64 {
        HEADER_SIZE as i64 + 4 * self.num_items() as i64 + self.data_size() as i64
    }

    /// Byte offset of item `index` relative to the data start (`Offsets()[Index]`).
    fn offset(&self, index: i32) -> i32 {
        self.word(2 + index as i64)
    }

    /// Byte position of item `index` from the start of the snapshot.
    fn item_pos(&self, index: i32) -> i64 {
        HEADER_SIZE as i64 + 4 * self.num_items() as i64 + self.offset(index) as i64
    }

    /// Word index of the first data int of item `index`.
    pub(crate) fn item_data_word(&self, index: i32) -> i64 {
        (self.item_pos(index) + ITEM_HEADER_SIZE as i64) / 4
    }

    /// `GetItem(Index)->Key()`
    pub(crate) fn item_key(&self, index: i32) -> i32 {
        self.read_i32(self.item_pos(index))
    }

    /// `GetItem(Index)`
    pub fn get_item(&self, index: i32) -> SnapshotItem<'_> {
        let pos = self.item_pos(index);
        assert!(pos % 4 == 0, "unaligned snapshot item");
        let start = (pos / 4 + 1) as usize;
        let len =
            usize::try_from(self.get_item_size(index)).expect("negative snapshot item size") / 4;
        SnapshotItem {
            key: self.word(pos / 4),
            data: &self.words[start..start + len],
        }
    }

    /// `GetItemSize(Index)`: size of the item's data in bytes.
    pub fn get_item_size(&self, index: i32) -> i32 {
        let end = if index == self.num_items() - 1 {
            self.data_size()
        } else {
            self.offset(index + 1)
        };
        end.wrapping_sub(self.offset(index))
            .wrapping_sub(ITEM_HEADER_SIZE as i32)
    }

    /// `GetItemIndex(Key)`: index of the first item with this key, or -1.
    pub fn get_item_index(&self, key: i32) -> i32 {
        (0..self.num_items())
            .find(|&i| self.item_key(i) == key)
            .unwrap_or(-1)
    }

    /// `InvalidateItem(Index)`: sets the item's key to -1.
    pub fn invalidate_item(&mut self, index: i32) {
        let pos = self.item_pos(index);
        assert!(pos % 4 == 0, "unaligned snapshot item");
        self.words[(pos / 4) as usize] = -1;
    }

    /// `GetItemType(Index)`: the external type of item `index`.
    pub fn get_item_type(&self, index: i32, uuids: &dyn UuidResolver) -> i32 {
        self.get_external_item_type(self.item_key(index) >> 16, uuids)
    }

    /// `GetExternalItemType(InternalType)`: internal types below
    /// [`OFFSET_UUID_TYPE`] are returned as is, extended ones are resolved through
    /// the type-0 item carrying their UUID (-1 if missing, too small or unknown).
    pub fn get_external_item_type(&self, internal_type: i32, uuids: &dyn UuidResolver) -> i32 {
        if internal_type < OFFSET_UUID_TYPE {
            return internal_type;
        }
        let type_item_index = self.get_item_index(internal_type); // NETOBJTYPE_EX
        if type_item_index == -1 || self.get_item_size(type_item_index) < 16 {
            return -1;
        }
        let start = self.item_data_word(type_item_index);
        let ints: [i32; UUID_INT_SIZE] = std::array::from_fn(|i| self.word(start + i as i64));
        uuids.lookup_uuid(&uuid_from_ints(ints))
    }

    /// `FindItem(Type, Id)`: the data of the first item with this external type
    /// and id.
    pub fn find_item(&self, ty: i32, id: i32, uuids: &dyn UuidResolver) -> Option<&[i32]> {
        let mut internal_type = ty;
        if ty >= OFFSET_UUID {
            let type_uuid = uuid_to_ints(&uuids.get_uuid(ty));
            // The C++ compares 16 bytes even when the item is shorter.
            internal_type = (0..self.num_items()).find_map(|i| {
                let key = self.item_key(i);
                if key >> 16 != 0 || (key & 0xffff) < OFFSET_UUID_TYPE {
                    return None;
                }
                let start = self.item_data_word(i);
                (0..UUID_INT_SIZE)
                    .all(|k| self.word(start + k as i64) == type_uuid[k])
                    .then_some(key & 0xffff)
            })?;
        }
        let index = self.get_item_index((internal_type << 16) | id);
        (index >= 0).then(|| self.get_item(index).data())
    }

    /// `Crc()`: wrapping sum of all item data ints.
    pub fn crc(&self) -> u32 {
        let mut crc = 0u32;
        for i in 0..self.num_items() {
            let start = self.item_data_word(i);
            // A negative size would make the C++ loop run off; treat it as empty.
            let n = self.get_item_size(i).max(0) / 4;
            for b in 0..n {
                crc = crc.wrapping_add(self.word(start + b as i64) as u32);
            }
        }
        crc
    }

    /// `IsValid(ActualSize)`: whether the header, the offsets and the item sizes
    /// are consistent with a snapshot of `actual_size` bytes.
    pub fn is_valid(&self, actual_size: usize) -> bool {
        let num_items = self.num_items();
        let data_size = self.data_size();
        if !(HEADER_SIZE..=MAX_SIZE).contains(&actual_size)
            || num_items < 0
            || num_items as usize > MAX_ITEMS
            || data_size < 0
            || actual_size as i64 != self.total_size()
        {
            return false;
        }
        for index in 0..num_items {
            let offset = self.offset(index);
            if offset < 0 || offset > data_size || offset % 4 != 0 {
                return false;
            }
        }
        for index in 0..num_items {
            let item_size = self.get_item_size(index); // the offsets must be validated before using this
            if item_size < 0 || item_size % 4 != 0 {
                return false;
            }
        }
        true
    }
}
