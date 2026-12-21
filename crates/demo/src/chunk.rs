//! Chunk compression shared by demos and ghosts: varint packing
//! (`CVariableInt::Compress`) followed by `CNetBase::Compress` (Huffman).

use std::sync::LazyLock;

use renet_shared::compression;
use renet_shared::huffman::Huffman;

/*
    Tickmarker
        7   = Always set
        6   = Keyframe flag
        0-5 = Delta tick

    Normal
        7   = Not set
        5-6 = Type
        0-4 = Size
*/
pub(crate) const CHUNKTYPEFLAG_TICKMARKER: u8 = 0x80;
pub(crate) const CHUNKTICKFLAG_KEYFRAME: u8 = 0x40;
pub(crate) const CHUNKTICKFLAG_TICK_COMPRESSED: u8 = 0x20;
pub(crate) const CHUNKMASK_TICK: u8 = 0x1f;
pub(crate) const CHUNKMASK_TICK_LEGACY: u8 = 0x3f;
pub(crate) const CHUNKMASK_TYPE: u8 = 0x60;
pub(crate) const CHUNKMASK_SIZE: u8 = 0x1f;

pub(crate) const CHUNKTYPE_SNAPSHOT: i32 = 1;
pub(crate) const CHUNKTYPE_MESSAGE: i32 = 2;
pub(crate) const CHUNKTYPE_DELTA: i32 = 3;

/// `CNetBase::ms_Huffman`
pub(crate) static HUFFMAN: LazyLock<Huffman> = LazyLock::new(Huffman::new);

/// Native-endian ints of `bytes` (whose length is a multiple of 4).
pub(crate) fn words(bytes: &[u8]) -> Vec<i32> {
    bytes
        .chunks_exact(4)
        .map(|c| i32::from_ne_bytes(c.try_into().unwrap()))
        .collect()
}

/// Which step of [`compress`] / [`decompress`] failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CodecError {
    /// `CNetBase::Compress` / `Decompress` returned -1.
    Huffman,
    /// `CVariableInt::Compress` / `Decompress` returned -1.
    Varint,
}

/// `CVariableInt::Compress(src, size, tmp, tmp_size)` then
/// `CNetBase::Compress(tmp, n, out, out_size)`.
pub(crate) fn compress(
    src: &[i32],
    tmp_size: usize,
    out_size: usize,
) -> Result<Vec<u8>, CodecError> {
    let mut tmp = vec![0u8; tmp_size];
    let n = compression::compress(src, &mut tmp).ok_or(CodecError::Varint)?;
    let mut out = vec![0u8; out_size];
    let n = HUFFMAN
        .compress(&tmp[..n], &mut out)
        .map_err(|_| CodecError::Huffman)?;
    out.truncate(n);
    Ok(out)
}

/// `CNetBase::Decompress(src, n, tmp, tmp_size)` then
/// `CVariableInt::Decompress(tmp, m, out, out_ints * 4)`: the unpacked ints.
pub(crate) fn decompress(
    src: &[u8],
    tmp_size: usize,
    out_ints: usize,
) -> Result<Vec<i32>, CodecError> {
    let mut tmp = vec![0u8; tmp_size];
    let n = HUFFMAN
        .decompress(src, &mut tmp)
        .map_err(|_| CodecError::Huffman)?;
    let mut out = vec![0i32; out_ints];
    let m = compression::decompress(&tmp[..n], &mut out).ok_or(CodecError::Varint)?;
    out.truncate(m);
    Ok(out)
}

/// The bytes of native-endian ints.
pub(crate) fn int_bytes(ints: &[i32]) -> Vec<u8> {
    ints.iter().flat_map(|i| i.to_ne_bytes()).collect()
}
