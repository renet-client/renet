//! `CSnapshotStorage`: received snapshots, ordered by tick.

use std::collections::VecDeque;

use crate::{MAX_SIZE, Snapshot};

/// One stored snapshot (`CSnapshotStorage::CHolder`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotHolder {
    /// `m_Tick`
    pub tick: i32,
    /// `m_Tagtime`
    pub tagtime: i64,
    /// `m_pSnap`; its size is `m_SnapSize`.
    pub snap: Snapshot,
    /// `m_pAltSnap`, `None` where the C++ has a null pointer (`m_AltSnapSize == 0`).
    pub alt_snap: Option<Snapshot>,
}

impl SnapshotHolder {
    /// `m_SnapSize`
    pub fn snap_size(&self) -> usize {
        self.snap.size()
    }

    /// `m_AltSnapSize`
    pub fn alt_snap_size(&self) -> usize {
        self.alt_snap.as_ref().map_or(0, Snapshot::size)
    }
}

/// Snapshots in strictly increasing tick order (`CSnapshotStorage`). The C++
/// doubly linked list is a deque here; walk it with [`SnapshotStorage::iter`],
/// [`SnapshotStorage::first`], [`SnapshotStorage::last`] and
/// [`SnapshotStorage::next_after`] instead of `m_pFirst`/`m_pNext`/`m_pPrev`.
#[derive(Clone, Debug, Default)]
pub struct SnapshotStorage {
    holders: VecDeque<SnapshotHolder>,
}

impl SnapshotStorage {
    pub fn new() -> Self {
        Self::default()
    }

    /// `Init()`: forgets everything (the C++ leaks here; there is nothing to leak).
    pub fn init(&mut self) {
        self.holders.clear();
    }

    /// `PurgeAll()`
    pub fn purge_all(&mut self) {
        self.holders.clear();
    }

    /// `PurgeUntil(Tick)`: removes every snapshot older than `tick`.
    pub fn purge_until(&mut self, tick: i32) {
        while self.holders.front().is_some_and(|h| h.tick < tick) {
            self.holders.pop_front();
        }
    }

    /// `Add(Tick, Tagtime, ...)`: appends a snapshot; `tick` must be greater
    /// than the last stored one. An empty alt snapshot is stored as none, as in
    /// the C++ (`AltDataSize == 0`).
    pub fn add(&mut self, tick: i32, tagtime: i64, snap: Snapshot, alt_snap: Option<Snapshot>) {
        assert!(snap.size() <= MAX_SIZE, "Snapshot data size invalid");
        let alt_snap = alt_snap.filter(|a| a.size() != 0);
        assert!(
            alt_snap.as_ref().is_none_or(|a| a.size() <= MAX_SIZE),
            "Alt snapshot data size invalid"
        );
        if let Some(last) = self.holders.back() {
            assert!(
                last.tick < tick,
                "snapshots inserted into CSnapshotStorage with non-increasing tick {} >= {}",
                last.tick,
                tick
            );
        }
        self.holders.push_back(SnapshotHolder {
            tick,
            tagtime,
            snap,
            alt_snap,
        });
    }

    /// `Get(Tick, ...)`: the snapshot stored for `tick` (the C++ returns its
    /// size, or -1 when there is none). Searches backwards from the newest.
    pub fn get(&self, tick: i32) -> Option<&SnapshotHolder> {
        for holder in self.holders.iter().rev() {
            if holder.tick == tick {
                return Some(holder);
            }
            if holder.tick < tick {
                return None; // all remaining snapshots are even older
            }
        }
        None
    }

    /// Mutable [`SnapshotStorage::get`] (the C++ hands out mutable holder pointers).
    pub fn get_mut(&mut self, tick: i32) -> Option<&mut SnapshotHolder> {
        let index = self
            .holders
            .iter()
            .rposition(|h| h.tick <= tick)
            .filter(|&i| self.holders[i].tick == tick)?;
        Some(&mut self.holders[index])
    }

    /// `m_pFirst`
    pub fn first(&self) -> Option<&SnapshotHolder> {
        self.holders.front()
    }

    /// `m_pLast`
    pub fn last(&self) -> Option<&SnapshotHolder> {
        self.holders.back()
    }

    /// `pHolder->m_pNext` for the holder of `tick`.
    pub fn next_after(&self, tick: i32) -> Option<&SnapshotHolder> {
        let index = self.holders.iter().position(|h| h.tick == tick)?;
        self.holders.get(index + 1)
    }

    /// Oldest to newest.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &SnapshotHolder> + ExactSizeIterator {
        self.holders.iter()
    }

    pub fn len(&self) -> usize {
        self.holders.len()
    }

    pub fn is_empty(&self) -> bool {
        self.holders.is_empty()
    }
}
