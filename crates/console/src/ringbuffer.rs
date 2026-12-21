//! Port of `src/engine/shared/ringbuffer.{h,cpp}` (`CRingBufferBase` /
//! `CStaticRingBuffer`): a fixed-size byte arena of variable-sized items
//! that, with `FLAG_RECYCLE`, evicts the oldest items to make room.
//!
//! Item headers live at byte offsets inside the arena exactly like the C++
//! (`sizeof(CItem)` = 24 on 64-bit), so which items get evicted and when is
//! identical; the payload of each live item is stored next to its header.

use std::collections::HashMap;

/// `sizeof(CItem)` on LP64 (two pointers and two ints).
pub const ITEM_SIZE: usize = 24;
pub const FLAG_RECYCLE: i32 = 1;

#[derive(Clone, Copy, Debug)]
struct Item {
    prev: Option<usize>,
    next: Option<usize>,
    free: bool,
    size: usize,
}

/// Handle to an item (its header offset).
pub type ItemId = usize;

pub struct RingBuffer<T> {
    items: HashMap<usize, Item>,
    /// Headers merged away. Upstream leaves their bytes in the arena, so a
    /// caller still holding such an item (e.g. the console's history cursor)
    /// walks from the stale header; we keep it for the same result.
    stale: HashMap<usize, Item>,
    data: HashMap<usize, T>,
    produce: usize,
    consume: usize,
    first: usize,
    last: usize,
    size: usize,
    flags: i32,
}

impl<T> RingBuffer<T> {
    /// `Init(pMemory, Size, Flags)`.
    pub fn new(size: usize, flags: i32) -> Self {
        let mut rb = RingBuffer {
            items: HashMap::new(),
            stale: HashMap::new(),
            data: HashMap::new(),
            produce: 0,
            consume: 0,
            first: 0,
            last: 0,
            size: size / ITEM_SIZE * ITEM_SIZE,
            flags,
        };
        rb.clear();
        rb
    }

    /// `Clear`.
    pub fn clear(&mut self) {
        self.items.clear();
        self.stale.clear();
        self.data.clear();
        self.items.insert(
            0,
            Item {
                prev: None,
                next: None,
                free: true,
                size: self.size,
            },
        );
        self.first = 0;
        self.last = 0;
        self.produce = 0;
        self.consume = 0;
    }

    fn it(&self, i: usize) -> Item {
        self.items
            .get(&i)
            .or_else(|| self.stale.get(&i))
            .copied()
            .expect("ring buffer item")
    }

    fn it_mut(&mut self, i: usize) -> &mut Item {
        self.items.get_mut(&i).unwrap()
    }

    fn next_block(&self, i: usize) -> usize {
        self.it(i).next.unwrap_or(self.first)
    }

    fn prev_block(&self, i: usize) -> usize {
        self.it(i).prev.unwrap_or(self.last)
    }

    fn merge_back(&mut self, i: usize) -> usize {
        let item = self.it(i);
        let Some(p) = item.prev else { return i };
        if !item.free || !self.it(p).free {
            return i;
        }
        self.it_mut(p).size += item.size;
        self.it_mut(p).next = item.next;
        match item.next {
            Some(n) => self.it_mut(n).prev = Some(p),
            None => self.last = p,
        }
        if i == self.produce {
            self.produce = p;
        }
        if i == self.consume {
            self.consume = p;
        }
        if let Some(old) = self.items.remove(&i) {
            self.stale.insert(i, old);
        }
        p
    }

    /// `Allocate(Size)`: `None` when it can't fit.
    pub fn allocate(&mut self, size: usize, value: T) -> Option<ItemId> {
        self.allocate_with_pop(size, value, |_| {})
    }

    /// `Allocate(Size)` with the `SetPopCallback` callback, called with
    /// each item recycled to make room.
    pub fn allocate_with_pop(
        &mut self,
        size: usize,
        value: T,
        mut on_pop: impl FnMut(&T),
    ) -> Option<ItemId> {
        let wanted = (size + ITEM_SIZE).div_ceil(ITEM_SIZE) * ITEM_SIZE;
        if wanted > self.size {
            return None;
        }
        let block = loop {
            let p = self.it(self.produce);
            let mut block = None;
            if p.free {
                if p.size >= wanted {
                    block = Some(self.produce);
                } else {
                    let f = self.it(self.first);
                    if f.free && f.size >= wanted {
                        block = Some(self.first);
                    }
                }
            }
            if let Some(b) = block {
                break b;
            }
            if self.flags & FLAG_RECYCLE != 0 {
                if !self.it(self.consume).free
                    && let Some(v) = self.data.get(&self.consume)
                {
                    on_pop(v);
                }
                if !self.pop_first() {
                    return None;
                }
            } else {
                return None;
            }
        };
        let b = self.it(block);
        if b.size > wanted + ITEM_SIZE {
            let new = block + wanted;
            let ni = Item {
                prev: Some(block),
                next: b.next,
                free: true,
                size: b.size - wanted,
            };
            if let Some(n) = b.next {
                self.it_mut(n).prev = Some(new);
            }
            self.stale.remove(&new);
            self.items.insert(new, ni);
            self.it_mut(block).next = Some(new);
            self.it_mut(block).size = wanted;
            if ni.next.is_none() {
                self.last = new;
            }
        }
        self.produce = self.next_block(block);
        self.it_mut(block).free = false;
        self.data.insert(block, value);
        Some(block)
    }

    /// `PopFirst`.
    pub fn pop_first(&mut self) -> bool {
        if self.it(self.consume).free {
            return false;
        }
        self.data.remove(&self.consume);
        self.it_mut(self.consume).free = true;
        self.consume = self.merge_back(self.consume);
        self.consume = self.next_block(self.consume);
        while self.it(self.consume).free && self.consume != self.produce {
            self.consume = self.merge_back(self.consume);
            self.consume = self.next_block(self.consume);
        }
        self.merge_back(self.consume);
        true
    }

    /// `Prev`.
    pub fn prev(&self, cur: ItemId) -> Option<ItemId> {
        let mut i = cur;
        loop {
            i = self.prev_block(i);
            if i == self.produce {
                return None;
            }
            if !self.it(i).free {
                return Some(i);
            }
        }
    }

    /// `Next`.
    pub fn next(&self, cur: ItemId) -> Option<ItemId> {
        let mut i = cur;
        loop {
            i = self.next_block(i);
            if i == self.produce {
                return None;
            }
            if !self.it(i).free {
                return Some(i);
            }
        }
    }

    /// `First`.
    pub fn first(&self) -> Option<ItemId> {
        if self.it(self.consume).free {
            None
        } else {
            Some(self.consume)
        }
    }

    /// `Last`.
    pub fn last(&self) -> Option<ItemId> {
        self.prev(self.produce)
    }

    /// The payload of a live item.
    pub fn get(&self, id: ItemId) -> Option<&T> {
        self.data.get(&id)
    }

    pub fn get_mut(&mut self, id: ItemId) -> Option<&mut T> {
        self.data.get_mut(&id)
    }
}
