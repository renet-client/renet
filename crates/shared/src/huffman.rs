//! Port of `huffman.cpp`: the static Huffman coder used for packet payloads.

const EOF_SYMBOL: usize = 256;
const MAX_SYMBOLS: usize = EOF_SYMBOL + 1;
const MAX_NODES: usize = MAX_SYMBOLS * 2 - 1;
const LUTBITS: u32 = 10;
const LUTSIZE: usize = 1 << LUTBITS;
const LUTMASK: u32 = (LUTSIZE - 1) as u32;
const NO_LEAF: u16 = 0xffff;

#[rustfmt::skip]
const FREQ_TABLE: [u32; MAX_SYMBOLS] = [
    1 << 30, 4545, 2657, 431, 1950, 919, 444, 482, 2244, 617, 838, 542, 715, 1814, 304, 240,
    754, 212, 647, 186, 283, 131, 146, 166, 543, 164, 167, 136, 179, 859, 363, 113,
    157, 154, 204, 108, 137, 180, 202, 176, 872, 404, 168, 134, 151, 111, 113, 109,
    120, 126, 129, 100, 41, 20, 16, 22, 18, 18, 17, 19, 16, 37, 13, 21,
    362, 166, 99, 78, 95, 88, 81, 70, 83, 284, 91, 187, 77, 68, 52, 68,
    59, 66, 61, 638, 71, 157, 50, 46, 69, 43, 11, 24, 13, 19, 10, 12,
    12, 20, 14, 9, 20, 20, 10, 10, 15, 15, 12, 12, 7, 19, 15, 14,
    13, 18, 35, 19, 17, 14, 8, 5, 15, 17, 9, 15, 14, 18, 8, 10,
    2173, 134, 157, 68, 188, 60, 170, 60, 194, 62, 175, 71, 148, 67, 167, 78,
    211, 67, 156, 69, 1674, 90, 174, 53, 147, 89, 181, 51, 174, 63, 163, 80,
    167, 94, 128, 122, 223, 153, 218, 77, 200, 110, 190, 73, 174, 69, 145, 66,
    277, 143, 141, 60, 136, 53, 180, 57, 142, 57, 158, 61, 166, 112, 152, 92,
    26, 22, 21, 28, 20, 26, 30, 21, 32, 27, 20, 17, 23, 21, 30, 22,
    22, 21, 27, 25, 17, 27, 23, 18, 39, 26, 15, 21, 12, 18, 18, 27,
    20, 18, 15, 19, 11, 17, 33, 12, 18, 15, 19, 18, 16, 26, 17, 18,
    9, 10, 25, 22, 22, 17, 20, 16, 6, 16, 15, 20, 14, 18, 24, 335,
    1,
];

#[derive(Clone, Copy, Default)]
struct Node {
    bits: u32,
    num_bits: u32,
    leaves: [u16; 2],
    symbol: u8,
}

/// `CHuffman`, initialised with DDNet's fixed frequency table.
pub struct Huffman {
    nodes: Box<[Node; MAX_NODES]>,
    decode_lut: Box<[u16; LUTSIZE]>,
    start_node: usize,
}

impl Default for Huffman {
    fn default() -> Self {
        Self::new()
    }
}

/// Errors are reported as in the source: no detail, just failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HuffmanError;

impl Huffman {
    /// `CHuffman::Init`.
    pub fn new() -> Self {
        let mut h = Huffman {
            nodes: Box::new([Node::default(); MAX_NODES]),
            decode_lut: Box::new([0; LUTSIZE]),
            start_node: 0,
        };
        h.construct_tree(&FREQ_TABLE);
        for i in 0..LUTSIZE {
            let mut bits = i as u32;
            let mut node = h.start_node;
            let mut k = 0;
            while k < LUTBITS {
                node = h.nodes[node].leaves[(bits & 1) as usize] as usize;
                bits >>= 1;
                if h.nodes[node].num_bits != 0 {
                    h.decode_lut[i] = node as u16;
                    break;
                }
                k += 1;
            }
            if k == LUTBITS {
                h.decode_lut[i] = node as u16;
            }
        }
        h
    }

    fn set_bits_recursive(&mut self, node: usize, bits: u32, depth: u32) {
        let leaves = self.nodes[node].leaves;
        if leaves[1] != NO_LEAF {
            self.set_bits_recursive(leaves[1] as usize, bits | (1 << depth), depth + 1);
        }
        if leaves[0] != NO_LEAF {
            self.set_bits_recursive(leaves[0] as usize, bits, depth + 1);
        }
        if self.nodes[node].num_bits != 0 {
            self.nodes[node].bits = bits;
            self.nodes[node].num_bits = depth;
        }
    }

    fn construct_tree(&mut self, freqs: &[u32; MAX_SYMBOLS]) {
        // (node id, frequency) -- frequency is a C `int` in the source.
        let mut left: Vec<(u16, i32)> = Vec::with_capacity(MAX_SYMBOLS);
        for i in 0..MAX_SYMBOLS {
            self.nodes[i] = Node {
                bits: 0,
                num_bits: 0xFFFF_FFFF,
                leaves: [NO_LEAF; 2],
                symbol: i as u8,
            };
            left.push((i as u16, freqs[i] as i32));
        }
        let mut num_nodes = MAX_SYMBOLS;
        while left.len() > 1 {
            // std::stable_sort by descending frequency
            left.sort_by(|a, b| b.1.cmp(&a.1));
            let n = left.len();
            self.nodes[num_nodes].num_bits = 0;
            self.nodes[num_nodes].leaves = [left[n - 1].0, left[n - 2].0];
            left[n - 2].0 = num_nodes as u16;
            left[n - 2].1 = left[n - 1].1.wrapping_add(left[n - 2].1);
            left.pop();
            num_nodes += 1;
        }
        self.start_node = num_nodes - 1;
        self.set_bits_recursive(self.start_node, 0, 0);
    }

    /// `CHuffman::Compress`. Returns the compressed size.
    pub fn compress(&self, input: &[u8], output: &mut [u8]) -> Result<usize, HuffmanError> {
        let mut dst = 0usize;
        let mut bits: u64 = 0;
        let mut bitcount: u32 = 0;
        let load = |sym: usize, bits: &mut u64, bitcount: &mut u32| {
            *bits |= (self.nodes[sym].bits as u64) << *bitcount;
            *bitcount += self.nodes[sym].num_bits;
        };
        let write = |output: &mut [u8],
                     dst: &mut usize,
                     bits: &mut u64,
                     bitcount: &mut u32|
         -> Result<(), HuffmanError> {
            while *bitcount >= 8 {
                if *dst == output.len() {
                    return Err(HuffmanError);
                }
                output[*dst] = (*bits & 0xff) as u8;
                *dst += 1;
                *bits >>= 8;
                *bitcount -= 8;
            }
            Ok(())
        };
        for &b in input {
            load(b as usize, &mut bits, &mut bitcount);
            write(output, &mut dst, &mut bits, &mut bitcount)?;
        }
        load(EOF_SYMBOL, &mut bits, &mut bitcount);
        write(output, &mut dst, &mut bits, &mut bitcount)?;
        if bitcount != 0 {
            if dst == output.len() {
                return Err(HuffmanError);
            }
            output[dst] = bits as u8;
            dst += 1;
        }
        Ok(dst)
    }

    /// `CHuffman::Decompress`. Returns the decompressed size.
    pub fn decompress(&self, input: &[u8], output: &mut [u8]) -> Result<usize, HuffmanError> {
        let mut src = 0usize;
        let mut dst = 0usize;
        let mut bits: u32 = 0;
        let mut bitcount: u32 = 0;
        loop {
            let mut node: Option<usize> = None;
            if bitcount >= LUTBITS {
                node = Some(self.decode_lut[(bits & LUTMASK) as usize] as usize);
            }
            while bitcount < 24 && src != input.len() {
                bits |= (input[src] as u32) << bitcount;
                src += 1;
                bitcount += 8;
            }
            let mut node =
                node.unwrap_or_else(|| self.decode_lut[(bits & LUTMASK) as usize] as usize);
            if self.nodes[node].num_bits != 0 {
                if bitcount < self.nodes[node].num_bits {
                    return Err(HuffmanError);
                }
                bits >>= self.nodes[node].num_bits;
                bitcount -= self.nodes[node].num_bits;
            } else {
                if bitcount < LUTBITS {
                    return Err(HuffmanError);
                }
                bits >>= LUTBITS;
                bitcount -= LUTBITS;
                loop {
                    node = self.nodes[node].leaves[(bits & 1) as usize] as usize;
                    // Unsigned wrap-around is the source behaviour on truncated input.
                    bitcount = bitcount.wrapping_sub(1);
                    bits >>= 1;
                    if self.nodes[node].num_bits != 0 {
                        break;
                    }
                    if bitcount == 0 {
                        return Err(HuffmanError);
                    }
                }
            }
            if node == EOF_SYMBOL {
                break;
            }
            if dst == output.len() {
                return Err(HuffmanError);
            }
            output[dst] = self.nodes[node].symbol;
            dst += 1;
        }
        Ok(dst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let h = Huffman::new();
        let data: Vec<u8> = (0..2000u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut c = vec![0u8; 4096];
        let n = h.compress(&data, &mut c).unwrap();
        let mut d = vec![0u8; 4096];
        let m = h.decompress(&c[..n], &mut d).unwrap();
        assert_eq!(&d[..m], &data[..]);
    }
}
