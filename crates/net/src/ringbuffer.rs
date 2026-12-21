//! `CStaticRingBuffer<CNetChunkResend, NET_CONN_BUFFERSIZE>` as the resend
//! buffer of a connection uses it (no `FLAG_RECYCLE`).
//!
//! Block headers sit at the same byte offsets as in the C++ arena
//! (`sizeof(CItem)` is 24 on LP64), so allocation succeeds and fails for
//! exactly the same sequences of chunk sizes; each live block stores its
//! value next to the header instead of in raw bytes.

/// `sizeof(CRingBufferBase::CItem)` on LP64.
pub const ITEM_SIZE: usize = 24;

#[derive(Clone, Copy, Debug)]
struct Block {
    prev: Option<usize>,
    next: Option<usize>,
    free: bool,
    /// In units of [`ITEM_SIZE`].
    size: usize,
}

/// Handle to an allocated item (its block index).
pub type ItemId = usize;

#[derive(Clone, Debug)]
pub struct RingBuffer<T> {
    blocks: Vec<Option<Block>>,
    values: Vec<Option<T>>,
    produce: usize,
    consume: usize,
    first: usize,
    last: usize,
    /// In units of [`ITEM_SIZE`].
    size: usize,
}

impl<T> RingBuffer<T> {
    /// `Init(pMemory, Size, 0)`.
    pub fn new(size_bytes: usize) -> Self {
        let size = size_bytes / ITEM_SIZE;
        let mut rb = RingBuffer {
            blocks: vec![None; size],
            values: (0..size).map(|_| None).collect(),
            produce: 0,
            consume: 0,
            first: 0,
            last: 0,
            size,
        };
        rb.clear();
        rb
    }

    /// `Init()` / `Clear()`.
    pub fn clear(&mut self) {
        self.blocks.iter_mut().for_each(|b| *b = None);
        self.values.iter_mut().for_each(|v| *v = None);
        self.blocks[0] = Some(Block {
            prev: None,
            next: None,
            free: true,
            size: self.size,
        });
        self.first = 0;
        self.last = 0;
        self.produce = 0;
        self.consume = 0;
    }

    fn b(&self, i: usize) -> &Block {
        self.blocks[i].as_ref().expect("ring buffer block")
    }

    fn bm(&mut self, i: usize) -> &mut Block {
        self.blocks[i].as_mut().expect("ring buffer block")
    }

    fn next_block(&self, i: usize) -> usize {
        self.b(i).next.unwrap_or(self.first)
    }

    fn merge_back(&mut self, i: usize) -> usize {
        let item = *self.b(i);
        let Some(prev) = item.prev else { return i };
        if !item.free || !self.b(prev).free {
            return i;
        }
        self.bm(prev).size += item.size;
        self.bm(prev).next = item.next;
        if let Some(next) = item.next {
            self.bm(next).prev = Some(prev);
        } else {
            self.last = prev;
        }
        if i == self.produce {
            self.produce = prev;
        }
        if i == self.consume {
            self.consume = prev;
        }
        self.blocks[i] = None;
        prev
    }

    /// `Allocate(Size)` with the item's payload size in bytes; stores `value`.
    pub fn allocate(&mut self, size_bytes: usize, value: T) -> Option<ItemId> {
        let wanted = (size_bytes + ITEM_SIZE).div_ceil(ITEM_SIZE);
        if wanted > self.size {
            return None;
        }
        let produce = *self.b(self.produce);
        let block = if produce.free && produce.size >= wanted {
            self.produce
        } else if produce.free && self.b(self.first).free && self.b(self.first).size >= wanted {
            // wrap around
            self.first
        } else {
            return None;
        };

        // split the block if needed
        if self.b(block).size > wanted + 1 {
            let new = block + wanted;
            let old = *self.b(block);
            self.blocks[new] = Some(Block {
                prev: Some(block),
                next: old.next,
                free: true,
                size: old.size - wanted,
            });
            if let Some(next) = old.next {
                self.bm(next).prev = Some(new);
            }
            let bl = self.bm(block);
            bl.next = Some(new);
            bl.size = wanted;
            if old.next.is_none() {
                self.last = new;
            }
        }
        self.produce = self.next_block(block);
        self.bm(block).free = false;
        self.values[block] = Some(value);
        Some(block)
    }

    /// `PopFirst`: frees the oldest item. Returns `false` if there is none.
    pub fn pop_first(&mut self) -> bool {
        if self.b(self.consume).free {
            return false;
        }
        let c = self.consume;
        self.bm(c).free = true;
        self.values[c] = None;
        self.consume = self.merge_back(c);
        self.consume = self.next_block(self.consume);
        while self.b(self.consume).free && self.consume != self.produce {
            self.consume = self.merge_back(self.consume);
            self.consume = self.next_block(self.consume);
        }
        // caught up with the produce pointer: we might stand on a free block
        self.merge_back(self.consume);
        true
    }

    /// `First`.
    pub fn first(&self) -> Option<ItemId> {
        if self.b(self.consume).free {
            None
        } else {
            Some(self.consume)
        }
    }

    /// `Next`.
    pub fn next(&self, current: ItemId) -> Option<ItemId> {
        let mut i = current;
        loop {
            i = self.next_block(i);
            if i == self.produce {
                return None;
            }
            if !self.b(i).free {
                return Some(i);
            }
        }
    }

    pub fn get(&self, id: ItemId) -> &T {
        self.values[id].as_ref().expect("live ring buffer item")
    }

    pub fn get_mut(&mut self, id: ItemId) -> &mut T {
        self.values[id].as_mut().expect("live ring buffer item")
    }

    /// Items from oldest to newest.
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        std::iter::successors(self.first(), |&i| self.next(i)).map(|i| self.get(i))
    }
}
