//! A port of zlib 1.3's compressor (`deflate.c`, `trees.c`) restricted to
//! what libpng uses for IDAT: a zlib stream at level 6 (`deflate_slow`,
//! configuration `{8, 16, 128, 128}`), memLevel 8, a chosen window size and
//! the `Z_FILTERED` or `Z_DEFAULT_STRATEGY` strategy.
//!
//! The point of the port is byte-identical output: `SavePng` files must be
//! the same bytes the original writes. The structure (window sliding, hash
//! chains, lazy matching, block splitting, Huffman tree construction with the
//! `ct_data` union) follows zlib so the same decisions are made.

const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;
const MIN_LOOKAHEAD: usize = MAX_MATCH + MIN_MATCH + 1;
const WIN_INIT: usize = MAX_MATCH;
const TOO_FAR: usize = 4096;
const NIL: u16 = 0;

const LENGTH_CODES: usize = 29;
const LITERALS: usize = 256;
const L_CODES: usize = LITERALS + 1 + LENGTH_CODES;
const D_CODES: usize = 30;
const BL_CODES: usize = 19;
const HEAP_SIZE: usize = 2 * L_CODES + 1;
const MAX_BITS: usize = 15;
const MAX_BL_BITS: usize = 7;
const END_BLOCK: usize = 256;
const REP_3_6: usize = 16;
const REPZ_3_10: usize = 17;
const REPZ_11_138: usize = 18;
const BUF_SIZE: i32 = 16;

const STORED_BLOCK: u32 = 0;
const STATIC_TREES: u32 = 1;
const DYN_TREES: u32 = 2;

const EXTRA_LBITS: [u8; LENGTH_CODES] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const EXTRA_DBITS: [u8; D_CODES] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const EXTRA_BLBITS: [u8; BL_CODES] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 3, 7];
const BL_ORDER: [usize; BL_CODES] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

// level 6 of configuration_table
const GOOD_MATCH: usize = 8;
const MAX_LAZY: usize = 16;
const NICE_MATCH: usize = 128;
const MAX_CHAIN: usize = 128;

/// zlib's `ct_data`: `fc` is the union of `freq` and `code`, `dl` the union
/// of `dad` and `len`. The aliasing is part of the algorithm.
#[derive(Clone, Copy, Default)]
struct Ct {
    fc: u16,
    dl: u16,
}

/// The tables `tr_static_init` builds.
struct Static {
    ltree: [Ct; L_CODES + 2],
    dtree: [Ct; D_CODES],
    dist_code: [u8; 512],
    length_code: [u8; MAX_MATCH - MIN_MATCH + 1],
    base_length: [u16; LENGTH_CODES],
    base_dist: [u16; D_CODES],
}

fn bi_reverse(mut code: u32, mut len: u32) -> u32 {
    let mut res = 0;
    loop {
        res |= code & 1;
        code >>= 1;
        res <<= 1;
        len -= 1;
        if len == 0 {
            break;
        }
    }
    res >> 1
}

fn gen_codes(tree: &mut [Ct], max_code: usize, bl_count: &[u16; MAX_BITS + 1]) {
    let mut next_code = [0u16; MAX_BITS + 1];
    let mut code = 0u32;
    for bits in 1..=MAX_BITS {
        code = (code + u32::from(bl_count[bits - 1])) << 1;
        next_code[bits] = code as u16;
    }
    for t in tree.iter_mut().take(max_code + 1) {
        let len = t.dl as usize;
        if len == 0 {
            continue;
        }
        t.fc = bi_reverse(u32::from(next_code[len]), len as u32) as u16;
        next_code[len] = next_code[len].wrapping_add(1);
    }
}

impl Static {
    fn new() -> Self {
        let mut s = Static {
            ltree: [Ct::default(); L_CODES + 2],
            dtree: [Ct::default(); D_CODES],
            dist_code: [0; 512],
            length_code: [0; MAX_MATCH - MIN_MATCH + 1],
            base_length: [0; LENGTH_CODES],
            base_dist: [0; D_CODES],
        };
        let mut length = 0usize;
        let mut code = 0;
        while code < LENGTH_CODES - 1 {
            s.base_length[code] = length as u16;
            for _ in 0..1 << EXTRA_LBITS[code] {
                s.length_code[length] = code as u8;
                length += 1;
            }
            code += 1;
        }
        s.length_code[length - 1] = code as u8;
        let mut dist = 0usize;
        code = 0;
        while code < 16 {
            s.base_dist[code] = dist as u16;
            for _ in 0..1 << EXTRA_DBITS[code] {
                s.dist_code[dist] = code as u8;
                dist += 1;
            }
            code += 1;
        }
        dist >>= 7;
        while code < D_CODES {
            s.base_dist[code] = (dist << 7) as u16;
            for _ in 0..1 << (EXTRA_DBITS[code] - 7) {
                s.dist_code[256 + dist] = code as u8;
                dist += 1;
            }
            code += 1;
        }
        let mut bl_count = [0u16; MAX_BITS + 1];
        for (n, t) in s.ltree.iter_mut().enumerate() {
            let len = match n {
                0..=143 => 8,
                144..=255 => 9,
                256..=279 => 7,
                _ => 8,
            };
            t.dl = len;
            bl_count[len as usize] += 1;
        }
        gen_codes(&mut s.ltree, L_CODES + 1, &bl_count);
        for (n, t) in s.dtree.iter_mut().enumerate() {
            t.dl = 5;
            t.fc = bi_reverse(n as u32, 5) as u16;
        }
        s
    }

    fn d_code(&self, dist: usize) -> usize {
        usize::from(if dist < 256 {
            self.dist_code[dist]
        } else {
            self.dist_code[256 + (dist >> 7)]
        })
    }
}

/// `smaller` from trees.c.
fn smaller(tree: &[Ct], depth: &[u8], n: usize, m: usize) -> bool {
    tree[n].fc < tree[m].fc || (tree[n].fc == tree[m].fc && depth[n] <= depth[m])
}

fn pqdownheap(tree: &[Ct], heap: &mut [usize], heap_len: usize, depth: &[u8], mut k: usize) {
    let v = heap[k];
    let mut j = k << 1;
    while j <= heap_len {
        if j < heap_len && smaller(tree, depth, heap[j + 1], heap[j]) {
            j += 1;
        }
        if smaller(tree, depth, v, heap[j]) {
            break;
        }
        heap[k] = heap[j];
        k = j;
        j <<= 1;
    }
    heap[k] = v;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flush {
    None,
    Finish,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockState {
    NeedMore,
    FinishDone,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Init,
    Busy,
    Finish,
}

/// Which tree a `TreeDesc` describes (`static_tree_desc`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum TreeKind {
    Lit,
    Dist,
    Bl,
}

pub(crate) struct Deflater {
    st: Static,
    filtered: bool,
    status: Status,
    adler_a: u32,
    adler_b: u32,
    pub(crate) out: Vec<u8>,

    w_bits: usize,
    w_size: usize,
    w_mask: usize,
    window: Vec<u8>,
    window_size: usize,
    prev: Vec<u16>,
    head: Vec<u16>,
    ins_h: usize,
    hash_mask: usize,
    hash_shift: usize,

    block_start: isize,
    match_length: usize,
    prev_match: usize,
    match_available: bool,
    strstart: usize,
    match_start: usize,
    lookahead: usize,
    prev_length: usize,
    insert: usize,
    high_water: usize,

    dyn_ltree: [Ct; HEAP_SIZE],
    dyn_dtree: [Ct; 2 * D_CODES + 1],
    bl_tree: [Ct; 2 * BL_CODES + 1],
    l_max_code: usize,
    d_max_code: usize,
    bl_max_code: usize,
    bl_count: [u16; MAX_BITS + 1],
    heap: [usize; HEAP_SIZE],
    heap_len: usize,
    heap_max: usize,
    depth: [u8; HEAP_SIZE],
    sym_buf: Vec<u8>,
    sym_next: usize,
    sym_end: usize,
    opt_len: u64,
    static_len: u64,
    bi_buf: u16,
    bi_valid: i32,
}

impl Deflater {
    /// `deflateInit2(level 6, Z_DEFLATED, window_bits, 8, strategy)` where the
    /// strategy is `Z_FILTERED` if `filtered`, else `Z_DEFAULT_STRATEGY`.
    pub(crate) fn new(window_bits: usize, filtered: bool) -> Self {
        let w_bits = if window_bits == 8 { 9 } else { window_bits };
        let w_size = 1 << w_bits;
        let hash_bits: usize = 8 + 7;
        let lit_bufsize = 1 << (8 + 6);
        Deflater {
            st: Static::new(),
            filtered,
            status: Status::Init,
            adler_a: 1,
            adler_b: 0,
            out: Vec::new(),
            w_bits,
            w_size,
            w_mask: w_size - 1,
            window: vec![0; 2 * w_size],
            window_size: 2 * w_size,
            prev: vec![0; w_size],
            head: vec![NIL; 1 << hash_bits],
            ins_h: 0,
            hash_mask: (1 << hash_bits) - 1,
            hash_shift: hash_bits.div_ceil(MIN_MATCH),
            block_start: 0,
            match_length: MIN_MATCH - 1,
            prev_match: 0,
            match_available: false,
            strstart: 0,
            match_start: 0,
            lookahead: 0,
            prev_length: MIN_MATCH - 1,
            insert: 0,
            high_water: 0,
            dyn_ltree: [Ct { fc: 0, dl: 0 }; HEAP_SIZE],
            dyn_dtree: [Ct::default(); 2 * D_CODES + 1],
            bl_tree: [Ct::default(); 2 * BL_CODES + 1],
            l_max_code: 0,
            d_max_code: 0,
            bl_max_code: 0,
            bl_count: [0; MAX_BITS + 1],
            heap: [0; HEAP_SIZE],
            heap_len: 0,
            heap_max: 0,
            depth: [0; HEAP_SIZE],
            sym_buf: vec![0; lit_bufsize * 3],
            sym_next: 0,
            sym_end: (lit_bufsize - 1) * 3,
            opt_len: 0,
            static_len: 0,
            bi_buf: 0,
            bi_valid: 0,
        }
        .with_init_block()
    }

    fn with_init_block(mut self) -> Self {
        self.init_block();
        self
    }

    fn max_dist(&self) -> usize {
        self.w_size - MIN_LOOKAHEAD
    }

    // --- deflate() ---

    /// One `deflate()` call with unlimited output space: consumes all of
    /// `input` (`Z_NO_FLUSH`) or also finishes the stream (`Z_FINISH`).
    pub(crate) fn deflate(&mut self, mut input: &[u8], flush: Flush) {
        if self.status == Status::Init {
            let level_flags = 2; // level 6
            let mut header = (8 + ((self.w_bits as u32 - 8) << 4)) << 8;
            header |= level_flags << 6;
            header += 31 - (header % 31);
            self.put_short_msb(header);
            self.adler_a = 1;
            self.adler_b = 0;
            self.status = Status::Busy;
            self.flush_pending();
        }
        if !input.is_empty()
            || self.lookahead != 0
            || (flush != Flush::None && self.status != Status::Finish)
        {
            let bstate = self.deflate_slow(&mut input, flush);
            if bstate == BlockState::FinishDone {
                self.status = Status::Finish;
            }
            if bstate == BlockState::NeedMore {
                return;
            }
        }
        if flush != Flush::Finish {
            return;
        }
        let adler = (self.adler_b << 16) | self.adler_a;
        self.put_short_msb(adler >> 16);
        self.put_short_msb(adler & 0xffff);
        self.flush_pending();
    }

    fn put_byte(&mut self, b: u8) {
        self.out.push(b);
    }

    fn put_short(&mut self, w: u16) {
        self.out.extend_from_slice(&w.to_le_bytes());
    }

    fn put_short_msb(&mut self, b: u32) {
        self.put_byte((b >> 8) as u8);
        self.put_byte(b as u8);
    }

    /// `flush_pending`: with unlimited output only the bit flush remains.
    fn flush_pending(&mut self) {
        self.bi_flush();
    }

    fn update_hash(&self, h: usize, c: u8) -> usize {
        ((h << self.hash_shift) ^ usize::from(c)) & self.hash_mask
    }

    /// `INSERT_STRING`: returns the previous head of the hash chain.
    fn insert_string(&mut self, s: usize) -> usize {
        self.ins_h = self.update_hash(self.ins_h, self.window[s + MIN_MATCH - 1]);
        let head = self.head[self.ins_h];
        self.prev[s & self.w_mask] = head;
        self.head[self.ins_h] = s as u16;
        usize::from(head)
    }

    fn slide_hash(&mut self) {
        let wsize = self.w_size;
        for h in self.head.iter_mut().chain(self.prev.iter_mut()) {
            let m = usize::from(*h);
            *h = if m >= wsize { (m - wsize) as u16 } else { NIL };
        }
    }

    fn read_buf(&mut self, input: &mut &[u8], at: usize, size: usize) -> usize {
        let len = input.len().min(size);
        if len == 0 {
            return 0;
        }
        let (taken, rest) = input.split_at(len);
        self.window[at..at + len].copy_from_slice(taken);
        for chunk in taken.chunks(5552) {
            for &x in chunk {
                self.adler_a += u32::from(x);
                self.adler_b += self.adler_a;
            }
            self.adler_a %= 65521;
            self.adler_b %= 65521;
        }
        *input = rest;
        len
    }

    fn fill_window(&mut self, input: &mut &[u8]) {
        let wsize = self.w_size;
        loop {
            let mut more = self.window_size - self.lookahead - self.strstart;
            if self.strstart >= wsize + self.max_dist() {
                self.window.copy_within(wsize..wsize + wsize - more, 0);
                self.match_start = self.match_start.wrapping_sub(wsize);
                self.strstart -= wsize;
                self.block_start -= wsize as isize;
                if self.insert > self.strstart {
                    self.insert = self.strstart;
                }
                self.slide_hash();
                more += wsize;
            }
            if input.is_empty() {
                break;
            }
            let n = self.read_buf(input, self.strstart + self.lookahead, more);
            self.lookahead += n;

            if self.lookahead + self.insert >= MIN_MATCH {
                let mut s = self.strstart - self.insert;
                self.ins_h = usize::from(self.window[s]);
                self.ins_h = self.update_hash(self.ins_h, self.window[s + 1]);
                while self.insert != 0 {
                    self.ins_h = self.update_hash(self.ins_h, self.window[s + MIN_MATCH - 1]);
                    self.prev[s & self.w_mask] = self.head[self.ins_h];
                    self.head[self.ins_h] = s as u16;
                    s += 1;
                    self.insert -= 1;
                    if self.lookahead + self.insert < MIN_MATCH {
                        break;
                    }
                }
            }
            if !(self.lookahead < MIN_LOOKAHEAD && !input.is_empty()) {
                break;
            }
        }

        if self.high_water < self.window_size {
            let curr = self.strstart + self.lookahead;
            if self.high_water < curr {
                let init = (self.window_size - curr).min(WIN_INIT);
                self.window[curr..curr + init].fill(0);
                self.high_water = curr + init;
            } else if self.high_water < curr + WIN_INIT {
                let init =
                    (curr + WIN_INIT - self.high_water).min(self.window_size - self.high_water);
                self.window[self.high_water..self.high_water + init].fill(0);
                self.high_water += init;
            }
        }
    }

    fn longest_match(&mut self, mut cur_match: usize) -> usize {
        let mut chain_length = MAX_CHAIN;
        let scan = self.strstart;
        let mut best_len = self.prev_length;
        let mut nice_match = NICE_MATCH;
        let limit = if self.strstart > self.max_dist() {
            self.strstart - self.max_dist()
        } else {
            usize::from(NIL)
        };
        let strend = scan + MAX_MATCH;
        let w = &self.window;
        let mut scan_end1 = w[scan + best_len - 1];
        let mut scan_end = w[scan + best_len];

        if self.prev_length >= GOOD_MATCH {
            chain_length >>= 2;
        }
        if nice_match > self.lookahead {
            nice_match = self.lookahead;
        }

        loop {
            let m = cur_match;
            if !(w[m + best_len] != scan_end
                || w[m + best_len - 1] != scan_end1
                || w[m] != w[scan]
                || w[m + 1] != w[scan + 1])
            {
                // scan[2] == match[2] is implied by the hash
                let mut s = scan + 2;
                let mut mm = m + 2;
                loop {
                    let mut same = true;
                    for _ in 0..8 {
                        s += 1;
                        mm += 1;
                        if w[s] != w[mm] {
                            same = false;
                            break;
                        }
                    }
                    if !same || s >= strend {
                        break;
                    }
                }
                let len = MAX_MATCH - (strend - s);
                if len > best_len {
                    self.match_start = cur_match;
                    best_len = len;
                    if len >= nice_match {
                        break;
                    }
                    scan_end1 = w[scan + best_len - 1];
                    scan_end = w[scan + best_len];
                }
            }
            cur_match = usize::from(self.prev[cur_match & self.w_mask]);
            if cur_match <= limit {
                break;
            }
            chain_length -= 1;
            if chain_length == 0 {
                break;
            }
        }
        best_len.min(self.lookahead)
    }

    fn tally_lit(&mut self, c: u8) -> bool {
        self.sym_buf[self.sym_next] = 0;
        self.sym_buf[self.sym_next + 1] = 0;
        self.sym_buf[self.sym_next + 2] = c;
        self.sym_next += 3;
        self.dyn_ltree[usize::from(c)].fc += 1;
        self.sym_next == self.sym_end
    }

    fn tally_dist(&mut self, dist: usize, len: usize) -> bool {
        self.sym_buf[self.sym_next] = dist as u8;
        self.sym_buf[self.sym_next + 1] = (dist >> 8) as u8;
        self.sym_buf[self.sym_next + 2] = len as u8;
        self.sym_next += 3;
        let d = dist - 1;
        self.dyn_ltree[usize::from(self.st.length_code[len]) + LITERALS + 1].fc += 1;
        self.dyn_dtree[self.st.d_code(d)].fc += 1;
        self.sym_next == self.sym_end
    }

    fn flush_block_only(&mut self, last: bool) {
        let stored_len = (self.strstart as isize - self.block_start) as usize;
        let buf = (self.block_start >= 0).then_some(self.block_start as usize);
        self.tr_flush_block(buf, stored_len, last);
        self.block_start = self.strstart as isize;
        self.flush_pending();
    }

    fn deflate_slow(&mut self, input: &mut &[u8], flush: Flush) -> BlockState {
        loop {
            if self.lookahead < MIN_LOOKAHEAD {
                self.fill_window(input);
                if self.lookahead < MIN_LOOKAHEAD && flush == Flush::None {
                    return BlockState::NeedMore;
                }
                if self.lookahead == 0 {
                    break;
                }
            }

            let mut hash_head = usize::from(NIL);
            if self.lookahead >= MIN_MATCH {
                hash_head = self.insert_string(self.strstart);
            }

            self.prev_length = self.match_length;
            self.prev_match = self.match_start;
            self.match_length = MIN_MATCH - 1;

            if hash_head != usize::from(NIL)
                && self.prev_length < MAX_LAZY
                && self.strstart - hash_head <= self.max_dist()
            {
                self.match_length = self.longest_match(hash_head);
                if self.match_length <= 5
                    && (self.filtered
                        || (self.match_length == MIN_MATCH
                            && self.strstart - self.match_start > TOO_FAR))
                {
                    self.match_length = MIN_MATCH - 1;
                }
            }

            if self.prev_length >= MIN_MATCH && self.match_length <= self.prev_length {
                let max_insert = self.strstart + self.lookahead - MIN_MATCH;
                let bflush = self.tally_dist(
                    self.strstart - 1 - self.prev_match,
                    self.prev_length - MIN_MATCH,
                );
                self.lookahead -= self.prev_length - 1;
                self.prev_length -= 2;
                loop {
                    self.strstart += 1;
                    if self.strstart <= max_insert {
                        self.insert_string(self.strstart);
                    }
                    self.prev_length -= 1;
                    if self.prev_length == 0 {
                        break;
                    }
                }
                self.match_available = false;
                self.match_length = MIN_MATCH - 1;
                self.strstart += 1;
                if bflush {
                    self.flush_block_only(false);
                }
            } else if self.match_available {
                let c = self.window[self.strstart - 1];
                if self.tally_lit(c) {
                    self.flush_block_only(false);
                }
                self.strstart += 1;
                self.lookahead -= 1;
            } else {
                self.match_available = true;
                self.strstart += 1;
                self.lookahead -= 1;
            }
        }
        if self.match_available {
            let c = self.window[self.strstart - 1];
            self.tally_lit(c);
            self.match_available = false;
        }
        self.insert = self.strstart.min(MIN_MATCH - 1);
        // only reached with Z_FINISH here
        self.flush_block_only(true);
        BlockState::FinishDone
    }

    // --- trees.c ---

    fn init_block(&mut self) {
        for t in &mut self.dyn_ltree[..L_CODES] {
            t.fc = 0;
        }
        for t in &mut self.dyn_dtree[..D_CODES] {
            t.fc = 0;
        }
        for t in &mut self.bl_tree[..BL_CODES] {
            t.fc = 0;
        }
        self.dyn_ltree[END_BLOCK].fc = 1;
        self.opt_len = 0;
        self.static_len = 0;
        self.sym_next = 0;
    }

    fn send_bits(&mut self, value: u32, length: i32) {
        // `(ush)value << bi_valid` is evaluated in int and truncated
        let value = value & 0xffff;
        if self.bi_valid > BUF_SIZE - length {
            self.bi_buf |= (value << self.bi_valid) as u16;
            let b = self.bi_buf;
            self.put_short(b);
            self.bi_buf = (value >> (BUF_SIZE - self.bi_valid)) as u16;
            self.bi_valid += length - BUF_SIZE;
        } else {
            self.bi_buf |= (value << self.bi_valid) as u16;
            self.bi_valid += length;
        }
    }

    fn bi_flush(&mut self) {
        if self.bi_valid == 16 {
            let b = self.bi_buf;
            self.put_short(b);
            self.bi_buf = 0;
            self.bi_valid = 0;
        } else if self.bi_valid >= 8 {
            self.put_byte(self.bi_buf as u8);
            self.bi_buf >>= 8;
            self.bi_valid -= 8;
        }
    }

    fn bi_windup(&mut self) {
        if self.bi_valid > 8 {
            let b = self.bi_buf;
            self.put_short(b);
        } else if self.bi_valid > 0 {
            self.put_byte(self.bi_buf as u8);
        }
        self.bi_buf = 0;
        self.bi_valid = 0;
    }

    fn tree(&mut self, kind: TreeKind) -> &mut [Ct] {
        match kind {
            TreeKind::Lit => &mut self.dyn_ltree,
            TreeKind::Dist => &mut self.dyn_dtree,
            TreeKind::Bl => &mut self.bl_tree,
        }
    }

    fn pqdownheap(&mut self, kind: TreeKind, k: usize) {
        let tree: &[Ct] = match kind {
            TreeKind::Lit => &self.dyn_ltree,
            TreeKind::Dist => &self.dyn_dtree,
            TreeKind::Bl => &self.bl_tree,
        };
        pqdownheap(tree, &mut self.heap, self.heap_len, &self.depth, k);
    }

    fn gen_bitlen(&mut self, kind: TreeKind) {
        let (max_code, extra, base, max_length): (usize, &[u8], usize, usize) = match kind {
            TreeKind::Lit => (self.l_max_code, &EXTRA_LBITS, LITERALS + 1, MAX_BITS),
            TreeKind::Dist => (self.d_max_code, &EXTRA_DBITS, 0, MAX_BITS),
            TreeKind::Bl => (self.bl_max_code, &EXTRA_BLBITS, 0, MAX_BL_BITS),
        };
        let stree: Option<Vec<Ct>> = match kind {
            TreeKind::Lit => Some(self.st.ltree.to_vec()),
            TreeKind::Dist => Some(self.st.dtree.to_vec()),
            TreeKind::Bl => None,
        };
        self.bl_count = [0; MAX_BITS + 1];
        let heap = self.heap;
        let heap_max = self.heap_max;
        let mut overflow = 0i32;
        let mut opt_len = self.opt_len;
        let mut static_len = self.static_len;
        let mut bl_count = self.bl_count;
        {
            let tree = self.tree(kind);
            tree[heap[heap_max]].dl = 0;
            for &n in &heap[heap_max + 1..HEAP_SIZE] {
                let mut bits = usize::from(tree[usize::from(tree[n].dl)].dl) + 1;
                if bits > max_length {
                    bits = max_length;
                    overflow += 1;
                }
                tree[n].dl = bits as u16;
                if n > max_code {
                    continue;
                }
                bl_count[bits] += 1;
                let xbits = if n >= base {
                    usize::from(extra[n - base])
                } else {
                    0
                };
                let f = u64::from(tree[n].fc);
                opt_len += f * (bits + xbits) as u64;
                if let Some(st) = &stree {
                    static_len += f * (usize::from(st[n].dl) + xbits) as u64;
                }
            }
        }
        if overflow != 0 {
            loop {
                let mut bits = max_length - 1;
                while bl_count[bits] == 0 {
                    bits -= 1;
                }
                bl_count[bits] -= 1;
                bl_count[bits + 1] += 2;
                bl_count[max_length] -= 1;
                overflow -= 2;
                if overflow <= 0 {
                    break;
                }
            }
            let mut h = HEAP_SIZE;
            let tree = self.tree(kind);
            for bits in (1..=max_length).rev() {
                let mut n = bl_count[bits];
                while n != 0 {
                    h -= 1;
                    let m = heap[h];
                    if m > max_code {
                        continue;
                    }
                    if usize::from(tree[m].dl) != bits {
                        opt_len = opt_len.wrapping_add(
                            (bits as u64)
                                .wrapping_sub(u64::from(tree[m].dl))
                                .wrapping_mul(u64::from(tree[m].fc)),
                        );
                        tree[m].dl = bits as u16;
                    }
                    n -= 1;
                }
            }
        }
        self.bl_count = bl_count;
        self.opt_len = opt_len;
        self.static_len = static_len;
    }

    fn build_tree(&mut self, kind: TreeKind) {
        let elems = match kind {
            TreeKind::Lit => L_CODES,
            TreeKind::Dist => D_CODES,
            TreeKind::Bl => BL_CODES,
        };
        let has_stree = kind != TreeKind::Bl;
        let mut max_code: isize = -1;
        self.heap_len = 0;
        self.heap_max = HEAP_SIZE;
        for n in 0..elems {
            if self.tree(kind)[n].fc != 0 {
                self.heap_len += 1;
                self.heap[self.heap_len] = n;
                max_code = n as isize;
                self.depth[n] = 0;
            } else {
                self.tree(kind)[n].dl = 0;
            }
        }
        while self.heap_len < 2 {
            let node = if max_code < 2 {
                max_code += 1;
                max_code as usize
            } else {
                0
            };
            self.heap_len += 1;
            self.heap[self.heap_len] = node;
            self.tree(kind)[node].fc = 1;
            self.depth[node] = 0;
            self.opt_len = self.opt_len.wrapping_sub(1);
            if has_stree {
                let l = if kind == TreeKind::Lit {
                    self.st.ltree[node].dl
                } else {
                    self.st.dtree[node].dl
                };
                self.static_len = self.static_len.wrapping_sub(u64::from(l));
            }
        }
        let max_code = max_code as usize;
        match kind {
            TreeKind::Lit => self.l_max_code = max_code,
            TreeKind::Dist => self.d_max_code = max_code,
            TreeKind::Bl => self.bl_max_code = max_code,
        }
        for n in (1..=self.heap_len / 2).rev() {
            self.pqdownheap(kind, n);
        }
        let mut node = elems;
        loop {
            // pqremove
            let n = self.heap[1];
            self.heap[1] = self.heap[self.heap_len];
            self.heap_len -= 1;
            self.pqdownheap(kind, 1);
            let m = self.heap[1];
            self.heap_max -= 1;
            self.heap[self.heap_max] = n;
            self.heap_max -= 1;
            self.heap[self.heap_max] = m;
            let depth = self.depth[n].max(self.depth[m]) + 1;
            let tree = self.tree(kind);
            tree[node].fc = tree[n].fc.wrapping_add(tree[m].fc);
            tree[n].dl = node as u16;
            tree[m].dl = node as u16;
            self.depth[node] = depth;
            self.heap[1] = node;
            node += 1;
            self.pqdownheap(kind, 1);
            if self.heap_len < 2 {
                break;
            }
        }
        self.heap_max -= 1;
        self.heap[self.heap_max] = self.heap[1];
        self.gen_bitlen(kind);
        let bl_count = self.bl_count;
        gen_codes(self.tree(kind), max_code, &bl_count);
    }

    fn scan_tree(&mut self, kind: TreeKind, max_code: usize) {
        let tree = match kind {
            TreeKind::Lit => &mut self.dyn_ltree[..],
            _ => &mut self.dyn_dtree[..],
        };
        let mut prevlen: i32 = -1;
        let mut nextlen = i32::from(tree[0].dl);
        let mut count = 0;
        let (mut max_count, mut min_count) = (7, 4);
        if nextlen == 0 {
            max_count = 138;
            min_count = 3;
        }
        tree[max_code + 1].dl = 0xffff;
        for n in 0..=max_code {
            let curlen = nextlen;
            nextlen = i32::from(tree[n + 1].dl);
            count += 1;
            if count < max_count && curlen == nextlen {
                continue;
            } else if count < min_count {
                self.bl_tree[curlen as usize].fc += count as u16;
            } else if curlen != 0 {
                if curlen != prevlen {
                    self.bl_tree[curlen as usize].fc += 1;
                }
                self.bl_tree[REP_3_6].fc += 1;
            } else if count <= 10 {
                self.bl_tree[REPZ_3_10].fc += 1;
            } else {
                self.bl_tree[REPZ_11_138].fc += 1;
            }
            count = 0;
            prevlen = curlen;
            if nextlen == 0 {
                max_count = 138;
                min_count = 3;
            } else if curlen == nextlen {
                max_count = 6;
                min_count = 3;
            } else {
                max_count = 7;
                min_count = 4;
            }
        }
    }

    fn send_code(&mut self, c: usize, kind: Option<TreeKind>) {
        let t = match kind {
            Some(TreeKind::Lit) => self.dyn_ltree[c],
            Some(TreeKind::Dist) => self.dyn_dtree[c],
            Some(TreeKind::Bl) => self.bl_tree[c],
            None => unreachable!(),
        };
        self.send_bits(u32::from(t.fc), i32::from(t.dl));
    }

    fn send_tree(&mut self, kind: TreeKind, max_code: usize) {
        let lens: Vec<i32> = self.tree(kind)[..=max_code + 1]
            .iter()
            .map(|t| i32::from(t.dl))
            .collect();
        let mut prevlen: i32 = -1;
        let mut nextlen = lens[0];
        let mut count = 0;
        let (mut max_count, mut min_count) = (7, 4);
        if nextlen == 0 {
            max_count = 138;
            min_count = 3;
        }
        for n in 0..=max_code {
            let curlen = nextlen;
            nextlen = lens[n + 1];
            count += 1;
            if count < max_count && curlen == nextlen {
                continue;
            } else if count < min_count {
                loop {
                    self.send_code(curlen as usize, Some(TreeKind::Bl));
                    count -= 1;
                    if count == 0 {
                        break;
                    }
                }
            } else if curlen != 0 {
                if curlen != prevlen {
                    self.send_code(curlen as usize, Some(TreeKind::Bl));
                    count -= 1;
                }
                self.send_code(REP_3_6, Some(TreeKind::Bl));
                self.send_bits((count - 3) as u32, 2);
            } else if count <= 10 {
                self.send_code(REPZ_3_10, Some(TreeKind::Bl));
                self.send_bits((count - 3) as u32, 3);
            } else {
                self.send_code(REPZ_11_138, Some(TreeKind::Bl));
                self.send_bits((count - 11) as u32, 7);
            }
            count = 0;
            prevlen = curlen;
            if nextlen == 0 {
                max_count = 138;
                min_count = 3;
            } else if curlen == nextlen {
                max_count = 6;
                min_count = 3;
            } else {
                max_count = 7;
                min_count = 4;
            }
        }
    }

    fn build_bl_tree(&mut self) -> usize {
        self.scan_tree(TreeKind::Lit, self.l_max_code);
        self.scan_tree(TreeKind::Dist, self.d_max_code);
        self.build_tree(TreeKind::Bl);
        let mut max_blindex = BL_CODES - 1;
        while max_blindex >= 3 {
            if self.bl_tree[BL_ORDER[max_blindex]].dl != 0 {
                break;
            }
            max_blindex -= 1;
        }
        self.opt_len = self
            .opt_len
            .wrapping_add(3 * (max_blindex as u64 + 1) + 5 + 5 + 4);
        max_blindex
    }

    fn send_all_trees(&mut self, lcodes: usize, dcodes: usize, blcodes: usize) {
        self.send_bits(lcodes as u32 - 257, 5);
        self.send_bits(dcodes as u32 - 1, 5);
        self.send_bits(blcodes as u32 - 4, 4);
        for &o in &BL_ORDER[..blcodes] {
            let l = self.bl_tree[o].dl;
            self.send_bits(u32::from(l), 3);
        }
        self.send_tree(TreeKind::Lit, lcodes - 1);
        self.send_tree(TreeKind::Dist, dcodes - 1);
    }

    fn compress_block(&mut self, dynamic: bool) {
        let (lt, dt) = if dynamic {
            (self.dyn_ltree.to_vec(), self.dyn_dtree.to_vec())
        } else {
            (self.st.ltree.to_vec(), self.st.dtree.to_vec())
        };
        let mut sx = 0;
        while sx < self.sym_next {
            let mut dist = usize::from(self.sym_buf[sx]) | (usize::from(self.sym_buf[sx + 1]) << 8);
            let mut lc = usize::from(self.sym_buf[sx + 2]);
            sx += 3;
            if dist == 0 {
                self.send_bits(u32::from(lt[lc].fc), i32::from(lt[lc].dl));
            } else {
                let code = usize::from(self.st.length_code[lc]);
                let c = code + LITERALS + 1;
                self.send_bits(u32::from(lt[c].fc), i32::from(lt[c].dl));
                let extra = EXTRA_LBITS[code];
                if extra != 0 {
                    lc -= usize::from(self.st.base_length[code]);
                    self.send_bits(lc as u32, i32::from(extra));
                }
                dist -= 1;
                let code = self.st.d_code(dist);
                self.send_bits(u32::from(dt[code].fc), i32::from(dt[code].dl));
                let extra = EXTRA_DBITS[code];
                if extra != 0 {
                    dist -= usize::from(self.st.base_dist[code]);
                    self.send_bits(dist as u32, i32::from(extra));
                }
            }
        }
        self.send_bits(u32::from(lt[END_BLOCK].fc), i32::from(lt[END_BLOCK].dl));
    }

    fn tr_stored_block(&mut self, buf: usize, stored_len: usize, last: bool) {
        self.send_bits((STORED_BLOCK << 1) + u32::from(last), 3);
        self.bi_windup();
        self.put_short(stored_len as u16);
        self.put_short(!(stored_len as u16));
        let data = self.window[buf..buf + stored_len].to_vec();
        self.out.extend_from_slice(&data);
    }

    fn tr_flush_block(&mut self, buf: Option<usize>, stored_len: usize, last: bool) {
        self.build_tree(TreeKind::Lit);
        self.build_tree(TreeKind::Dist);
        let max_blindex = self.build_bl_tree();
        let mut opt_lenb = (self.opt_len.wrapping_add(3 + 7)) >> 3;
        let static_lenb = (self.static_len.wrapping_add(3 + 7)) >> 3;
        if static_lenb <= opt_lenb {
            opt_lenb = static_lenb;
        }
        match buf {
            Some(b) if stored_len as u64 + 4 <= opt_lenb => {
                self.tr_stored_block(b, stored_len, last)
            }
            _ if static_lenb == opt_lenb => {
                self.send_bits((STATIC_TREES << 1) + u32::from(last), 3);
                self.compress_block(false);
            }
            _ => {
                self.send_bits((DYN_TREES << 1) + u32::from(last), 3);
                self.send_all_trees(self.l_max_code + 1, self.d_max_code + 1, max_blindex + 1);
                self.compress_block(true);
            }
        }
        self.init_block();
        if last {
            self.bi_windup();
        }
    }
}
