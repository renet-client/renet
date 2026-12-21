//! `CSnapshotBuilder`.

use crate::snapshot::{HEADER_SIZE, ITEM_HEADER_SIZE};
use crate::{
    MAX_ID, MAX_ITEMS, MAX_SIZE, MAX_TYPE, OFFSET_UUID, Snapshot, Uuid, UuidResolver,
    obj_six_to_seven, uuid_to_ints,
};

/// `CSnapshotBuilder::MAX_EXTENDED_ITEM_TYPES`
const MAX_EXTENDED_ITEM_TYPES: usize = 64;

/// Builds a [`Snapshot`] item by item (`CSnapshotBuilder`).
///
/// Registered extended item types survive [`SnapshotBuilder::finish`]: every
/// [`SnapshotBuilder::init`] adds their UUID items again, as in the C++.
#[derive(Clone, Debug)]
pub struct SnapshotBuilder {
    /// `m_aData` as ints (`MAX_SIZE` bytes).
    data: Box<[i32]>,
    /// `m_DataSize`, in bytes.
    data_size: i32,
    /// `m_aOffsets`
    offsets: Box<[i32]>,
    /// `m_NumItems`
    num_items: i32,
    /// `m_aExtendedItemTypes`, with the UUID `g_UuidManager.GetUuid` gave for
    /// each when it was registered (the C++ asks again on every `Init`).
    extended_item_types: Vec<(i32, Uuid)>,
    building: bool,
    has_dropped_item: bool,
    sixup: bool,
}

impl Default for SnapshotBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// Used where the C++ cannot reach the UUID manager (non-extended types only).
struct NoUuids;

impl UuidResolver for NoUuids {
    fn get_uuid(&self, id: i32) -> Uuid {
        unreachable!("UUID of type {id} requested for a non-extended item")
    }
    fn lookup_uuid(&self, _uuid: &Uuid) -> i32 {
        unreachable!("UUID lookup for a non-extended item")
    }
}

impl SnapshotBuilder {
    pub fn new() -> Self {
        SnapshotBuilder {
            data: vec![0; MAX_SIZE / 4].into_boxed_slice(),
            data_size: 0,
            offsets: vec![0; MAX_ITEMS].into_boxed_slice(),
            num_items: 0,
            extended_item_types: Vec::new(),
            building: false,
            has_dropped_item: false,
            sixup: false,
        }
    }

    /// `Init(Sixup)`: starts a new snapshot. With `sixup`, item types are
    /// translated to 0.7 (`Obj_SixToSeven`; negative types are taken as negated
    /// 0.7 types).
    pub fn init(&mut self, sixup: bool) {
        assert!(
            !self.building,
            "Snapshot builder is already building snapshot. Call `Finish` for each call to `Init`."
        );
        self.data_size = 0;
        self.num_items = 0;
        self.building = true;
        self.has_dropped_item = false;
        self.sixup = sixup;
        for i in 0..self.extended_item_types.len() {
            self.add_extended_item_type(i);
        }
    }

    /// `Init7(pSnapshot)`: starts building on top of a copy of `snapshot`'s items
    /// (a 0.6 snapshot; used by the 0.7 translation).
    pub fn init7(&mut self, snapshot: &Snapshot) {
        assert!(
            !self.building,
            "Snapshot builder is already building snapshot. Call `Finish` for each call to `Init`."
        );
        self.building = true;
        self.has_dropped_item = false;
        self.sixup = false;
        self.data_size = snapshot.data_size();
        self.num_items = snapshot.num_items();
        let n = self.num_items as usize;
        for (i, o) in self.offsets[..n].iter_mut().enumerate() {
            *o = snapshot.word(2 + i as i64);
        }
        let start = 2 + n as i64;
        for (i, w) in self.data[..(self.data_size as usize).div_ceil(4)]
            .iter_mut()
            .enumerate()
        {
            *w = snapshot.word(start + i as i64);
        }
    }

    /// `GetItem(Index)->Key()`
    pub fn get_item_key(&self, index: i32) -> i32 {
        assert!(0 <= index && index < self.num_items, "invalid item index");
        self.data[self.offsets[index as usize] as usize / 4]
    }

    /// `GetItemSize(Index)`, in bytes.
    pub fn get_item_size(&self, index: i32) -> i32 {
        assert!(0 <= index && index < self.num_items, "invalid item index");
        let start = self.offsets[index as usize];
        let end = if index + 1 < self.num_items {
            self.offsets[index as usize + 1]
        } else {
            self.data_size
        };
        (end - start) - ITEM_HEADER_SIZE as i32
    }

    /// `GetItemData(Index)`
    pub fn get_item_data(&mut self, index: i32) -> &mut [i32] {
        let len = self.get_item_size(index) as usize / 4;
        let start = self.offsets[index as usize] as usize / 4 + 1;
        &mut self.data[start..start + len]
    }

    /// `FindItemIndexByKey(Key)`
    pub fn find_item_index_by_key(&self, key: i32) -> Option<i32> {
        (0..self.num_items).find(|&i| self.get_item_key(i) == key)
    }

    /// Number of items added so far.
    pub fn num_items(&self) -> i32 {
        self.num_items
    }

    /// `FinishIfNoDroppedItems(pSnapData)`: `None` (the C++ -1) if any
    /// [`SnapshotBuilder::new_item`] failed since `init`.
    pub fn finish_if_no_dropped_items(&mut self) -> Option<Snapshot> {
        assert!(
            self.building,
            "Snapshot builder is not building snapshot. Call `FinishIfNoDroppedItems` after `Init`."
        );
        if self.has_dropped_item {
            self.building = false;
            return None;
        }
        Some(self.finish())
    }

    /// `Finish(pBuffer)`: the snapshot; its `size()` is the C++ return value.
    pub fn finish(&mut self) -> Snapshot {
        assert!(
            self.building,
            "Snapshot builder is not building snapshot. Call `Finish` after `Init`."
        );
        self.building = false;
        assert!(self.num_items as usize <= MAX_ITEMS, "Too many snap items");
        let n = self.num_items as usize;
        let total_size = HEADER_SIZE + 4 * n + self.data_size as usize;
        assert!(total_size <= MAX_SIZE, "Snapshot too large");
        let mut words = Vec::with_capacity(total_size / 4);
        words.push(self.data_size);
        words.push(self.num_items);
        words.extend_from_slice(&self.offsets[..n]);
        words.extend_from_slice(&self.data[..self.data_size as usize / 4]);
        Snapshot::from_parts(words, total_size)
    }

    /// `GetTypeFromIndex(Index)`
    fn get_type_from_index(index: usize) -> i32 {
        MAX_TYPE - index as i32
    }

    /// `AddExtendedItemType(Index)`: adds the type-0 item holding the UUID of
    /// extended type `index`.
    fn add_extended_item_type(&mut self, index: usize) -> bool {
        assert!(
            self.building,
            "Snapshot builder is not building snapshot. Call `AddExtendedItemType` between `Init` and `Finish`."
        );
        assert!(
            index < self.extended_item_types.len(),
            "Index out of range: {index}"
        );
        let uuid = uuid_to_ints(&self.extended_item_types[index].1);
        // NETOBJTYPE_EX
        match self.new_item_raw(0, Self::get_type_from_index(index), 16, &NoUuids) {
            Some(item) => {
                item.copy_from_slice(&uuid);
                true
            }
            None => false,
        }
    }

    /// `GetExtendedItemTypeIndex(TypeId)`: registers `type_id` if needed; -1 if
    /// its UUID item does not fit.
    fn get_extended_item_type_index(&mut self, type_id: i32, uuids: &dyn UuidResolver) -> i32 {
        if let Some(i) = self
            .extended_item_types
            .iter()
            .position(|&(t, _)| t == type_id)
        {
            return i as i32;
        }
        assert!(
            self.extended_item_types.len() < MAX_EXTENDED_ITEM_TYPES,
            "too many extended item types"
        );
        let index = self.extended_item_types.len();
        self.extended_item_types
            .push((type_id, uuids.get_uuid(type_id)));
        if self.add_extended_item_type(index) {
            return index as i32;
        }
        self.extended_item_types.pop();
        -1
    }

    /// `NewItem(Type, Id, pData, Size)`: adds an item with a copy of `data`
    /// (`Size` = `4 * data.len()`). Once one item was dropped, every further
    /// call fails.
    pub fn new_item(&mut self, ty: i32, id: i32, data: &[i32], uuids: &dyn UuidResolver) -> bool {
        assert!(
            self.building,
            "Snapshot builder is not building snapshot. Call `NewItem` between `Init` and `Finish`."
        );
        if self.has_dropped_item {
            return false;
        }
        match self.new_item_raw(ty, id, (data.len() * 4) as i32, uuids) {
            Some(item) => {
                item.copy_from_slice(data);
                true
            }
            None => {
                self.has_dropped_item = true;
                false
            }
        }
    }

    /// `NewItemRaw(Type, Id, Size)`: adds a zeroed item of `size` bytes and
    /// returns its data, or `None` if it does not fit. Types `>= OFFSET_UUID`
    /// are extended types and registered on first use.
    ///
    /// Quirk kept: in sixup mode an item whose type has no 0.7 equivalent is not
    /// added, yet the call succeeds and returns scratch space.
    pub fn new_item_raw(
        &mut self,
        mut ty: i32,
        id: i32,
        size: i32,
        uuids: &dyn UuidResolver,
    ) -> Option<&mut [i32]> {
        assert!(
            self.building,
            "Snapshot builder is not building snapshot. Call `NewItemRaw` between `Init` and `Finish`."
        );
        let extended = ty >= OFFSET_UUID;
        assert!(
            (0..=MAX_TYPE).contains(&ty)
                || extended
                || (self.sixup && (-MAX_TYPE..0).contains(&ty)),
            "Invalid snap item Type: {ty}"
        );
        assert!((0..=MAX_ID).contains(&id), "Invalid snap item Id: {id}");
        assert!(
            size >= 0
                && size as usize <= MAX_SIZE - HEADER_SIZE - ITEM_HEADER_SIZE - 4
                && size % 4 == 0,
            "Invalid snap item Size: {size}"
        );

        // resolve extended types first for capacity checks below
        if extended {
            let index = self.get_extended_item_type_index(ty, uuids);
            if index == -1 {
                return None;
            }
            ty = Self::get_type_from_index(index as usize);
        }

        if self.num_items as usize >= MAX_ITEMS {
            return None;
        }
        let offset_size = (self.num_items as usize + 1) * 4;
        let item_size = ITEM_HEADER_SIZE + size as usize;
        if HEADER_SIZE + offset_size + self.data_size as usize + item_size > MAX_SIZE {
            return None;
        }

        let obj = self.data_size as usize / 4;
        let len = size as usize / 4;
        if self.sixup && !extended {
            ty = if ty >= 0 { obj_six_to_seven(ty) } else { -ty };
            if ty < 0 {
                // The C++ returns the uncommitted item header position.
                return Some(&mut self.data[obj..obj + len]);
            }
        } else if ty < 0 {
            return None;
        }

        self.data[obj] = (ty << 16) | id;
        self.offsets[self.num_items as usize] = self.data_size;
        self.data_size += item_size as i32;
        self.num_items += 1;
        let item = &mut self.data[obj + 1..obj + 1 + len];
        item.fill(0);
        Some(item)
    }
}
