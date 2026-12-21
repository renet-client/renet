//! zlib's "invalid distance too far back" check for streams whose header
//! declares a 256-byte window (CINFO 0).
//!
//! libpng inflates IDAT with `windowBits = 0`, so zlib uses the header's
//! window size. flate2 cannot ask for less than 512 bytes, so for CINFO 0
//! the matches that reach further than 256 bytes are found here and checked
//! the way zlib checks them: per `inflate` call, a match starting at output
//! position `q` with distance `d` fails if `d > (q - call_start) +
//! min(call_start, 256)` (bytes written in this call plus the window).

/// A back reference: output position, length, distance.
#[derive(Clone, Copy)]
pub(super) struct Match {
    pub pos: u64,
    pub len: u32,
    pub dist: u32,
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
    nbits: u32,
}

impl Bits<'_> {
    fn bits(&mut self, n: u32) -> Option<u32> {
        while self.nbits < n {
            let b = *self.data.get(self.pos)?;
            self.pos += 1;
            self.bit |= u32::from(b) << self.nbits;
            self.nbits += 8;
        }
        let v = self.bit & ((1u32 << n) - 1);
        self.bit = if n == 32 { 0 } else { self.bit >> n };
        self.nbits -= n;
        Some(v)
    }

    fn decode(&mut self, h: &Huffman) -> Option<usize> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= self.bits(1)? as i32;
            let count = i32::from(h.count[len]);
            if code - count < first {
                return h
                    .symbol
                    .get((index + (code - first)) as usize)
                    .map(|&s| usize::from(s));
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        None
    }
}

struct Huffman {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Self {
        let mut count = [0u16; 16];
        for &l in lengths {
            count[usize::from(l)] += 1;
        }
        let mut offs = [0u16; 16];
        for len in 1..15 {
            offs[len + 1] = offs[len] + count[len];
        }
        let mut symbol = vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbol[usize::from(offs[usize::from(l)])] = s as u16;
                offs[usize::from(l)] += 1;
            }
        }
        count[0] = 0;
        Huffman { count, symbol }
    }
}

const LBASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEXT: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DBASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DEXT: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// The matches of a zlib stream that reach more than 256 bytes back, in
/// output order, as far as the stream can be parsed (errors are zlib's to
/// report).
pub(super) fn far_matches(zlib: &[u8]) -> Vec<Match> {
    let mut out = Vec::new();
    let _ = parse(zlib, &mut out);
    out
}

fn parse(zlib: &[u8], out: &mut Vec<Match>) -> Option<()> {
    let mut b = Bits {
        data: zlib.get(2..)?,
        pos: 0,
        bit: 0,
        nbits: 0,
    };
    let mut pos: u64 = 0;
    loop {
        let last = b.bits(1)?;
        match b.bits(2)? {
            0 => {
                b.bit = 0;
                b.nbits = 0;
                let len = b.bits(16)?;
                b.bits(16)?;
                b.pos = b.pos.checked_add(len as usize)?;
                pos += u64::from(len);
            }
            ty @ (1 | 2) => {
                let (lit, dist) = if ty == 1 {
                    let mut l = [0u8; 288];
                    l[..144].fill(8);
                    l[144..256].fill(9);
                    l[256..280].fill(7);
                    l[280..].fill(8);
                    (Huffman::new(&l), Huffman::new(&[5; 30]))
                } else {
                    let nlen = b.bits(5)? as usize + 257;
                    let ndist = b.bits(5)? as usize + 1;
                    let ncode = b.bits(4)? as usize + 4;
                    const ORDER: [usize; 19] = [
                        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                    ];
                    let mut cl = [0u8; 19];
                    for &o in &ORDER[..ncode] {
                        cl[o] = b.bits(3)? as u8;
                    }
                    let lencode = Huffman::new(&cl);
                    let mut lengths = vec![0u8; nlen + ndist];
                    let mut i = 0;
                    while i < nlen + ndist {
                        let sym = b.decode(&lencode)?;
                        if sym < 16 {
                            lengths[i] = sym as u8;
                            i += 1;
                            continue;
                        }
                        let (v, rep) = match sym {
                            16 => (*lengths.get(i.checked_sub(1)?)?, 3 + b.bits(2)?),
                            17 => (0, 3 + b.bits(3)?),
                            _ => (0, 11 + b.bits(7)?),
                        };
                        for _ in 0..rep {
                            *lengths.get_mut(i)? = v;
                            i += 1;
                        }
                    }
                    (
                        Huffman::new(&lengths[..nlen]),
                        Huffman::new(&lengths[nlen..]),
                    )
                };
                loop {
                    let sym = b.decode(&lit)?;
                    if sym < 256 {
                        pos += 1;
                    } else if sym == 256 {
                        break;
                    } else {
                        let s = sym.checked_sub(257).filter(|&s| s < 29)?;
                        let len = u32::from(LBASE[s]) + b.bits(u32::from(LEXT[s]))?;
                        let ds = b.decode(&dist).filter(|&d| d < 30)?;
                        let d = u32::from(DBASE[ds]) + b.bits(u32::from(DEXT[ds]))?;
                        if d > 256 {
                            out.push(Match { pos, len, dist: d });
                        }
                        pos += u64::from(len);
                    }
                }
            }
            _ => return None,
        }
        if last == 1 {
            return Some(());
        }
    }
}

/// Whether zlib with a 256-byte window rejects a call that produced output
/// `[start, end)`, given the stream's far matches.
pub(super) fn call_fails(matches: &[Match], start: u64, end: u64) -> bool {
    let window = start.min(256);
    matches
        .iter()
        .filter(|m| m.pos < end && m.pos + u64::from(m.len) > start)
        .any(|m| {
            let q = m.pos.max(start);
            u64::from(m.dist) > (q - start) + window
        })
}
