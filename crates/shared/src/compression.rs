//! Port of `compression.h/.cpp`: DDNet's variable-length int encoding.
//!
//! Format: `ESDDDDDD EDDDDDDD EDD...` (Extended, Sign, Data).

pub const MAX_BYTES_PACKED: usize = 5;

/// `CVariableInt::Pack`. Returns the number of bytes written, or `None`
/// when `dst` is too small.
pub fn pack(dst: &mut [u8], mut i: i32) -> Option<usize> {
    let mut idx = 0;
    if dst.is_empty() {
        return None;
    }
    dst[0] = 0;
    if i < 0 {
        dst[0] |= 0x40;
        i = !i;
    }
    dst[0] |= (i & 0x3F) as u8;
    i >>= 6;
    while i != 0 {
        if idx + 1 >= dst.len() {
            return None;
        }
        dst[idx] |= 0x80;
        idx += 1;
        dst[idx] = (i & 0x7F) as u8;
        i >>= 7;
    }
    Some(idx + 1)
}

/// `CVariableInt::Unpack`. Returns the value and the number of bytes read.
pub fn unpack(src: &[u8]) -> Option<(i32, usize)> {
    const MASKS: [i32; 4] = [0x7F, 0x7F, 0x7F, 0x0F];
    const SHIFTS: [i32; 4] = [6, 6 + 7, 6 + 7 + 7, 6 + 7 + 7 + 7];
    let first = *src.first()?;
    let sign = ((first >> 6) & 1) as i32;
    let mut value = (first & 0x3F) as i32;
    let mut idx = 0;
    for k in 0..4 {
        if src[idx] & 0x80 == 0 {
            break;
        }
        idx += 1;
        let b = *src.get(idx)? as i32;
        value |= (b & MASKS[k]) << SHIFTS[k];
    }
    value ^= -sign;
    Some((value, idx + 1))
}

/// `CVariableInt::Compress`: packs every int of `src`. `None` if `dst` is too small.
pub fn compress(src: &[i32], dst: &mut [u8]) -> Option<usize> {
    let mut pos = 0;
    for &v in src {
        pos += pack(&mut dst[pos..], v)?;
    }
    Some(pos)
}

/// `CVariableInt::Decompress`: unpacks into `dst`, returns the number of ints.
pub fn decompress(src: &[u8], dst: &mut [i32]) -> Option<usize> {
    let mut pos = 0;
    let mut n = 0;
    while pos < src.len() {
        if n >= dst.len() {
            return None;
        }
        let (v, used) = unpack(&src[pos..])?;
        dst[n] = v;
        pos += used;
        n += 1;
    }
    Some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        for v in [
            0,
            1,
            -1,
            63,
            64,
            -64,
            -65,
            8191,
            i32::MAX,
            i32::MIN,
            123456789,
            -987654321,
        ] {
            let mut b = [0u8; 5];
            let n = pack(&mut b, v).unwrap();
            assert_eq!(unpack(&b[..n]), Some((v, n)), "{v}");
        }
    }
}
