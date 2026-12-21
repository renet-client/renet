//! `CImageLoader::LoadPng` on top of a port of the parts of libpng 1.6.43's
//! sequential reader that the original drives: `png_read_info`,
//! `png_read_update_info` with strip-16 / palette-to-RGB / gray-1-2-4-to-8 /
//! tRNS-to-alpha, and `png_read_image`.
//!
//! Every check that can make libpng fail (`png_error`) is reproduced in the
//! same order, so the same files are accepted and rejected; benign errors and
//! warnings are logged with libpng's wording. zlib itself is the real one
//! (through `flate2`), driven with libpng's buffer sizes and call pattern.

use flate2::{Decompress, FlushDecompress, Status};

use super::window_check::{Match, call_fails, far_matches};
use crate::image::{ImageFormat, ImageInfo};

/// A libpng `png_error`/`png_chunk_error`: the message has been logged and
/// the load fails (the original `longjmp`s out).
pub(crate) struct Fatal;

type R<T> = Result<T, Fatal>;

const fn chunk(name: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*name)
}

const IHDR: u32 = chunk(b"IHDR");
const PLTE: u32 = chunk(b"PLTE");
const IDAT: u32 = chunk(b"IDAT");
const IEND: u32 = chunk(b"IEND");
const BKGD: u32 = chunk(b"bKGD");
const CHRM: u32 = chunk(b"cHRM");
const EXIF: u32 = chunk(b"eXIf");
const GAMA: u32 = chunk(b"gAMA");
const HIST: u32 = chunk(b"hIST");
const OFFS: u32 = chunk(b"oFFs");
const PCAL: u32 = chunk(b"pCAL");
const SCAL: u32 = chunk(b"sCAL");
const PHYS: u32 = chunk(b"pHYs");
const SBIT: u32 = chunk(b"sBIT");
const SRGB: u32 = chunk(b"sRGB");
const ICCP: u32 = chunk(b"iCCP");
const SPLT: u32 = chunk(b"sPLT");
const TEXT: u32 = chunk(b"tEXt");
const TIME: u32 = chunk(b"tIME");
const TRNS: u32 = chunk(b"tRNS");
const ZTXT: u32 = chunk(b"zTXt");
const ITXT: u32 = chunk(b"iTXt");

// png_struct::mode
const HAVE_IHDR: u32 = 0x01;
const HAVE_PLTE: u32 = 0x02;
const HAVE_IDAT: u32 = 0x04;
const AFTER_IDAT: u32 = 0x08;
const HAVE_CHUNK_AFTER_IDAT: u32 = 0x2000;

// png_info::valid
const INFO_TRNS: u32 = 0x0010;
const INFO_BKGD: u32 = 0x0020;
const INFO_HIST: u32 = 0x0040;
const INFO_PHYS: u32 = 0x0080;
const INFO_OFFS: u32 = 0x0100;
const INFO_TIME: u32 = 0x0200;
const INFO_PCAL: u32 = 0x0400;
const INFO_SBIT: u32 = 0x0002;
const INFO_SCAL: u32 = 0x4000;
const INFO_EXIF: u32 = 0x10000;

// png_colorspace::flags
const CS_HAVE_GAMMA: u16 = 0x0001;
const CS_HAVE_ENDPOINTS: u16 = 0x0002;
const CS_HAVE_INTENT: u16 = 0x0004;
const CS_FROM_GAMA: u16 = 0x0008;
const CS_FROM_CHRM: u16 = 0x0010;
const CS_FROM_SRGB: u16 = 0x0020;
const CS_INVALID: u16 = 0x8000;

const COLOR_TYPE_GRAY: u8 = 0;
const COLOR_TYPE_RGB: u8 = 2;
const COLOR_TYPE_PALETTE: u8 = 3;
const COLOR_TYPE_GRAY_ALPHA: u8 = 4;
const COLOR_TYPE_RGB_ALPHA: u8 = 6;
const COLOR_MASK_COLOR: u8 = 2;

const UINT_31_MAX: u32 = 0x7fff_ffff;
const USER_WIDTH_MAX: u32 = 1_000_000;
const USER_HEIGHT_MAX: u32 = 1_000_000;
const USER_CHUNK_MALLOC_MAX: u64 = 8_000_000;
const USER_CHUNK_CACHE_MAX: u32 = 1000;
const IDAT_READ_SIZE: u32 = 8192;
const INFLATE_BUF_SIZE: usize = 1024;
const GAMMA_SRGB_INVERSE: i32 = 45455;
const FP_1: i32 = 100_000;
const GAMMA_THRESHOLD_FIXED: i32 = 5000;

const PASS_START: [usize; 7] = [0, 4, 0, 2, 0, 1, 0];
const PASS_INC: [usize; 7] = [8, 8, 4, 4, 2, 2, 1];
const PASS_YSTART: [usize; 7] = [0, 0, 4, 0, 2, 0, 1];
const PASS_YINC: [usize; 7] = [8, 8, 8, 4, 4, 2, 2];

fn is_ancillary(name: u32) -> bool {
    name & 0x2000_0000 != 0
}

fn is_nonalpha(c: u8) -> bool {
    !(c.is_ascii_uppercase() || c.is_ascii_lowercase())
}

fn rowbytes(pixel_depth: usize, width: usize) -> usize {
    if pixel_depth >= 8 {
        width * (pixel_depth >> 3)
    } else {
        (width * pixel_depth + 7) >> 3
    }
}

fn get_u16(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}

fn get_u32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// `png_get_fixed_point` with a NULL png_ptr: values above 2^31-1 are
/// `PNG_FIXED_ERROR`.
fn get_fixed_point(b: &[u8]) -> Option<i32> {
    i32::try_from(get_u32(b)).ok()
}

/// `png_muldiv`: `a * times / divisor` rounded, via double arithmetic.
fn muldiv(a: i32, times: i32, divisor: i32) -> Option<i32> {
    if divisor == 0 {
        return None;
    }
    if a == 0 || times == 0 {
        return Some(0);
    }
    let r = (f64::from(a) * f64::from(times) / f64::from(divisor) + 0.5).floor();
    (-2147483648.0..=2147483647.0)
        .contains(&r)
        .then_some(r as i32)
}

fn gamma_significant(gamma: i32) -> bool {
    !(FP_1 - GAMMA_THRESHOLD_FIXED..=FP_1 + GAMMA_THRESHOLD_FIXED).contains(&gamma)
}

/// `png_xy`: chromaticities in units of 1/100000.
#[derive(Clone, Copy, Default)]
struct Xy {
    redx: i32,
    redy: i32,
    greenx: i32,
    greeny: i32,
    bluex: i32,
    bluey: i32,
    whitex: i32,
    whitey: i32,
}

const SRGB_XY: Xy = Xy {
    redx: 64000,
    redy: 33000,
    greenx: 30000,
    greeny: 60000,
    bluex: 15000,
    bluey: 6000,
    whitex: 31270,
    whitey: 32900,
};

/// `png_reciprocal`.
fn reciprocal(a: i32) -> i32 {
    let r = (1e10 / f64::from(a) + 0.5).floor();
    if (-2147483648.0..=2147483647.0).contains(&r) {
        r as i32
    } else {
        0
    }
}

/// `png_XYZ_from_xy`: the XYZ end points (red, green, blue each X, Y, Z),
/// or 1 for invalid input, 2 for an arithmetic overflow.
fn xyz_from_xy(xy: &Xy) -> Result<[i32; 9], u8> {
    let in_range = |v: i32, lo: i32, hi: i32| v >= lo && v <= hi;
    if !in_range(xy.redx, 0, FP_1)
        || !in_range(xy.redy, 0, FP_1 - xy.redx)
        || !in_range(xy.greenx, 0, FP_1)
        || !in_range(xy.greeny, 0, FP_1 - xy.greenx)
        || !in_range(xy.bluex, 0, FP_1)
        || !in_range(xy.bluey, 0, FP_1 - xy.bluex)
        || !in_range(xy.whitex, 0, FP_1)
        || !in_range(xy.whitey, 5, FP_1 - xy.whitex)
    {
        return Err(1);
    }
    let md2 = |a: i32, t: i32, d: i32| muldiv(a, t, d).ok_or(2u8);
    let md1 = |a: i32, t: i32, d: i32| muldiv(a, t, d).ok_or(1u8);
    let left = md2(xy.greenx - xy.bluex, xy.redy - xy.bluey, 7)?;
    let right = md2(xy.greeny - xy.bluey, xy.redx - xy.bluex, 7)?;
    let denominator = left.wrapping_sub(right);
    let left = md2(xy.greenx - xy.bluex, xy.whitey - xy.bluey, 7)?;
    let right = md2(xy.greeny - xy.bluey, xy.whitex - xy.bluex, 7)?;
    let red_inverse = match muldiv(xy.whitey, denominator, left.wrapping_sub(right)) {
        Some(v) if v > xy.whitey => v,
        _ => return Err(1),
    };
    let left = md2(xy.redy - xy.bluey, xy.whitex - xy.bluex, 7)?;
    let right = md2(xy.redx - xy.bluex, xy.whitey - xy.bluey, 7)?;
    let green_inverse = match muldiv(xy.whitey, denominator, left.wrapping_sub(right)) {
        Some(v) if v > xy.whitey => v,
        _ => return Err(1),
    };
    let blue_scale = reciprocal(xy.whitey)
        .wrapping_sub(reciprocal(red_inverse))
        .wrapping_sub(reciprocal(green_inverse));
    if blue_scale <= 0 {
        return Err(1);
    }
    Ok([
        md1(xy.redx, FP_1, red_inverse)?,
        md1(xy.redy, FP_1, red_inverse)?,
        md1(FP_1 - xy.redx - xy.redy, FP_1, red_inverse)?,
        md1(xy.greenx, FP_1, green_inverse)?,
        md1(xy.greeny, FP_1, green_inverse)?,
        md1(FP_1 - xy.greenx - xy.greeny, FP_1, green_inverse)?,
        md1(xy.bluex, blue_scale, FP_1)?,
        md1(xy.bluey, blue_scale, FP_1)?,
        md1(FP_1 - xy.bluex - xy.bluey, blue_scale, FP_1)?,
    ])
}

/// `png_xy_from_XYZ`.
fn xy_from_xyz(x: &[i32; 9]) -> Option<Xy> {
    let mut xy = Xy::default();
    let d = x[0].wrapping_add(x[1]).wrapping_add(x[2]);
    xy.redx = muldiv(x[0], FP_1, d)?;
    xy.redy = muldiv(x[1], FP_1, d)?;
    let mut dwhite = d;
    let mut white_x = x[0];
    let mut white_y = x[1];
    let d = x[3].wrapping_add(x[4]).wrapping_add(x[5]);
    xy.greenx = muldiv(x[3], FP_1, d)?;
    xy.greeny = muldiv(x[4], FP_1, d)?;
    dwhite = dwhite.wrapping_add(d);
    white_x = white_x.wrapping_add(x[3]);
    white_y = white_y.wrapping_add(x[4]);
    let d = x[6].wrapping_add(x[7]).wrapping_add(x[8]);
    xy.bluex = muldiv(x[6], FP_1, d)?;
    xy.bluey = muldiv(x[7], FP_1, d)?;
    dwhite = dwhite.wrapping_add(d);
    white_x = white_x.wrapping_add(x[6]);
    white_y = white_y.wrapping_add(x[7]);
    xy.whitex = muldiv(white_x, FP_1, dwhite)?;
    xy.whitey = muldiv(white_y, FP_1, dwhite)?;
    Some(xy)
}

/// `png_colorspace_endpoints_match`.
fn endpoints_match(a: &Xy, b: &Xy, delta: i32) -> bool {
    let close = |v: i32, ideal: i32| !(v < ideal - delta || v > ideal + delta);
    close(a.whitex, b.whitex)
        && close(a.whitey, b.whitey)
        && close(a.redx, b.redx)
        && close(a.redy, b.redy)
        && close(a.greenx, b.greenx)
        && close(a.greeny, b.greeny)
        && close(a.bluex, b.bluex)
        && close(a.bluey, b.bluey)
}

/// `png_colorspace_check_xy`: 0 valid, 1 invalid, 2 overflow.
fn check_xy(xy: &Xy) -> u8 {
    let xyz = match xyz_from_xy(xy) {
        Ok(v) => v,
        Err(e) => return e,
    };
    match xy_from_xyz(&xyz) {
        None => 1,
        Some(test) => u8::from(!endpoints_match(xy, &test, 5)),
    }
}

/// `png_check_fp_number`; returns whether a digit was seen.
fn check_fp_number(s: &[u8], state: &mut u32, i: &mut usize) -> bool {
    const INTEGER: u32 = 0;
    const FRACTION: u32 = 1;
    const EXPONENT: u32 = 2;
    const STATE: u32 = 3;
    const SAW_SIGN: u32 = 4;
    const SAW_DIGIT: u32 = 8;
    const SAW_DOT: u32 = 16;
    const SAW_E: u32 = 32;
    const SAW_ANY: u32 = 60;
    const WAS_VALID: u32 = 64;
    const NEGATIVE: u32 = 128;
    const NONZERO: u32 = 256;
    const STICKY: u32 = 448;
    let set = |st: &mut u32, v: u32| *st = v | (*st & STICKY);
    while *i < s.len() {
        let ty = match s[*i] {
            b'+' => SAW_SIGN,
            b'-' => SAW_SIGN + NEGATIVE,
            b'.' => SAW_DOT,
            b'0' => SAW_DIGIT,
            b'1'..=b'9' => SAW_DIGIT + NONZERO,
            b'E' | b'e' => SAW_E,
            _ => break,
        };
        let st = *state;
        match (st & STATE) + (ty & SAW_ANY) {
            x if x == INTEGER + SAW_SIGN => {
                if st & SAW_ANY != 0 {
                    break;
                }
                *state |= ty;
            }
            x if x == INTEGER + SAW_DOT => {
                if st & SAW_DOT != 0 {
                    break;
                } else if st & SAW_DIGIT != 0 {
                    *state |= ty;
                } else {
                    set(state, FRACTION | ty);
                }
            }
            x if x == INTEGER + SAW_DIGIT => {
                if st & SAW_DOT != 0 {
                    set(state, FRACTION | SAW_DOT);
                }
                *state |= ty | WAS_VALID;
            }
            x if x == INTEGER + SAW_E || x == FRACTION + SAW_E => {
                if st & SAW_DIGIT == 0 {
                    break;
                }
                set(state, EXPONENT);
            }
            x if x == FRACTION + SAW_DIGIT => *state |= ty | WAS_VALID,
            x if x == EXPONENT + SAW_SIGN => {
                if st & SAW_ANY != 0 {
                    break;
                }
                *state |= SAW_SIGN;
            }
            x if x == EXPONENT + SAW_DIGIT => *state |= SAW_DIGIT | WAS_VALID,
            _ => break,
        }
        *i += 1;
    }
    *state & SAW_DIGIT != 0
}

fn fp_is_positive(state: u32) -> bool {
    state & (8 | 128 | 256) == (8 | 256)
}

/// `png_check_fp_string`.
fn check_fp_string(s: &[u8]) -> bool {
    let (mut state, mut i) = (0, 0);
    check_fp_number(s, &mut state, &mut i) && (i == s.len() || s[i] == 0)
}

/// zlib return codes as libpng sees them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Z {
    Ok,
    StreamEnd,
    NeedDict,
    BufError,
    DataError,
    MemError,
    Unexpected,
}

/// One zlib call through flate2, mapped back to zlib's return code and
/// `strm->msg`.
fn inflate_call(
    z: &mut Decompress,
    input: &[u8],
    output: &mut [u8],
    flush: FlushDecompress,
) -> (Z, usize, usize, Option<String>) {
    let (in0, out0) = (z.total_in(), z.total_out());
    let r = z.decompress(input, output, flush);
    let consumed = (z.total_in() - in0) as usize;
    let produced = (z.total_out() - out0) as usize;
    match r {
        Ok(Status::Ok) => (Z::Ok, consumed, produced, None),
        Ok(Status::StreamEnd) => (Z::StreamEnd, consumed, produced, None),
        Ok(Status::BufError) => (Z::BufError, consumed, produced, None),
        Err(e) if e.needs_dictionary().is_some() => (Z::NeedDict, consumed, produced, None),
        Err(e) => (
            Z::DataError,
            consumed,
            produced,
            e.message().map(str::to_owned),
        ),
    }
}

/// `png_zstream_error`: the zlib message, or libpng's text for the code.
fn zstream_msg(ret: Z, msg: Option<String>) -> String {
    msg.unwrap_or_else(|| {
        match ret {
            Z::Ok => "unexpected zlib return code",
            Z::StreamEnd => "unexpected end of LZ stream",
            Z::NeedDict => "missing LZ dictionary",
            Z::DataError => "damaged LZ stream",
            Z::MemError => "insufficient memory",
            Z::BufError => "truncated",
            Z::Unexpected => "unexpected zlib return",
        }
        .to_owned()
    })
}

/// A zlib stream with libpng's `png_zlib_inflate` start check: windowBits 0
/// (window from the header) and "invalid window size (libpng)" for CINFO > 7.
struct ZStream {
    inner: Option<Decompress>,
    start: bool,
    /// `z_stream::msg`: zlib only sets it on errors and libpng's
    /// `png_zstream_error` fills it in, so it can be stale.
    msg: Option<String>,
    /// For a 256-byte window (CINFO 0): the matches zlib may reject.
    far: Option<Vec<Match>>,
    total_out: u64,
}

impl ZStream {
    fn claim() -> Self {
        Self {
            inner: None,
            start: true,
            msg: None,
            far: None,
            total_out: 0,
        }
    }

    /// One `inflate` call. `stream` gives the rest of the compressed stream
    /// as far as it is in the file; it is only needed (and called) for a
    /// CINFO 0 header.
    fn inflate(
        &mut self,
        input: &[u8],
        output: &mut [u8],
        flush: FlushDecompress,
        stream: &dyn Fn() -> Vec<u8>,
    ) -> (Z, usize, usize, Option<String>) {
        if self.start && !input.is_empty() {
            let cinfo = input[0] >> 4;
            if cinfo > 7 {
                return (
                    Z::DataError,
                    0,
                    0,
                    Some("invalid window size (libpng)".to_owned()),
                );
            }
            self.start = false;
            // zlib takes the window size from the header when windowBits is
            // 0; flate2 cannot pass 0, so the header's own size is passed,
            // and for CINFO 0 (below flate2's minimum of 9 bits) the window
            // limit is checked separately.
            self.inner = Some(Decompress::new_with_window_bits(true, (cinfo + 8).max(9)));
            if cinfo == 0 {
                self.far = Some(far_matches(&stream()));
            }
        }
        let Some(z) = &mut self.inner else {
            // Nothing has been read yet: zlib needs input to make progress.
            return (Z::BufError, 0, 0, None);
        };
        let r = inflate_call(z, input, output, flush);
        let start = self.total_out;
        self.total_out += r.2 as u64;
        if matches!(r.0, Z::Ok | Z::StreamEnd)
            && self
                .far
                .as_ref()
                .is_some_and(|far| call_fails(far, start, self.total_out))
        {
            return (
                Z::DataError,
                r.1,
                r.2,
                Some("invalid distance too far back".to_owned()),
            );
        }
        r
    }
}

/// Image data and the `PngliteIncompatible` bits of a successful load.
pub(crate) struct Decoded {
    pub image: ImageInfo,
    pub pnglite_incompatible: i32,
}

struct Reader<'a> {
    ctx: &'a str,
    data: &'a [u8],
    pos: usize,
    read_error: bool,

    chunk_name: u32,
    crc: crc32fast::Hasher,
    mode: u32,
    valid: u32,
    colorspace: u16,
    gamma: i32,
    rendering_intent: u8,
    end_points: Xy,
    chunk_cache_max: u32,

    width: u32,
    height: u32,
    bit_depth: u8,
    color_type: u8,
    interlaced: u8,
    compression_type: u8,
    filter_type: u8,
    channels: u8,

    palette: [[u8; 3]; 256],
    num_palette: u16,
    trans_alpha: [u8; 256],
    num_trans: u16,
    trans_gray: u16,
    trans_rgb: [u16; 3],

    idat_size: u32,
    zstream: ZStream,
    zin: &'a [u8],
    zstream_ended: bool,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8], ctx: &'a str) -> Self {
        Self {
            ctx,
            data,
            pos: 0,
            read_error: false,
            chunk_name: 0,
            crc: crc32fast::Hasher::new(),
            mode: 0,
            valid: 0,
            colorspace: 0,
            gamma: 0,
            rendering_intent: 0,
            end_points: Xy::default(),
            chunk_cache_max: USER_CHUNK_CACHE_MAX,
            width: 0,
            height: 0,
            bit_depth: 0,
            color_type: 0,
            interlaced: 0,
            compression_type: 0,
            filter_type: 0,
            channels: 0,
            palette: [[0; 3]; 256],
            num_palette: 0,
            trans_alpha: [0; 256],
            num_trans: 0,
            trans_gray: 0,
            trans_rgb: [0; 3],
            idat_size: 0,
            zstream: ZStream::claim(),
            zin: &[],
            zstream_ended: false,
        }
    }

    // --- messages (PngWarningCallback / PngErrorCallback) ---

    fn warning(&self, msg: &str) {
        log::warn!(target: "png", "warning for file \"{}\": {}", self.ctx, msg);
    }

    fn error(&self, msg: &str) -> Fatal {
        log::error!(target: "png", "error for file \"{}\": {}", self.ctx, msg);
        Fatal
    }

    /// `png_format_buffer`: the chunk name (non-letters as `[XX]`) and the
    /// message, cut at 195 characters.
    fn chunk_message(&self, msg: &str) -> String {
        let mut out = String::new();
        for c in self.chunk_name.to_be_bytes() {
            if is_nonalpha(c) {
                out.push_str(&format!("[{c:02X}]"));
            } else {
                out.push(char::from(c));
            }
        }
        out.push_str(": ");
        out.extend(msg.chars().take(195));
        out
    }

    fn chunk_warning(&self, msg: &str) {
        self.warning(&self.chunk_message(msg));
    }

    fn chunk_error(&self, msg: &str) -> Fatal {
        self.error(&self.chunk_message(msg))
    }

    /// `png_chunk_benign_error`; benign errors are warnings when reading.
    fn chunk_benign_error(&self, msg: &str) {
        self.chunk_warning(msg);
    }

    /// `png_benign_error`.
    fn benign_error(&self, msg: &str) {
        if self.chunk_name != 0 {
            self.chunk_warning(msg)
        } else {
            self.warning(msg)
        }
    }

    // --- I/O (CByteBufferReader + PngReadDataCallback) ---

    fn read_data(&mut self, n: usize) -> R<&'a [u8]> {
        if !self.read_error && n <= self.data.len() - self.pos {
            let d = &self.data[self.pos..self.pos + n];
            self.pos += n;
            Ok(d)
        } else {
            self.read_error = true;
            Err(self.error("Could not read all bytes, file was too small"))
        }
    }

    fn crc_read(&mut self, n: usize) -> R<&'a [u8]> {
        let d = self.read_data(n)?;
        self.crc.update(d);
        Ok(d)
    }

    /// `png_crc_finish`: skips `skip` bytes and checks the CRC. Returns
    /// `true` on a (warned about) ancillary CRC error.
    fn crc_finish(&mut self, mut skip: u32) -> R<bool> {
        while skip > 0 {
            let len = skip.min(INFLATE_BUF_SIZE as u32);
            skip -= len;
            self.crc_read(len as usize)?;
        }
        let stored = get_u32(self.read_data(4)?);
        let computed = std::mem::take(&mut self.crc).finalize();
        if stored != computed {
            if is_ancillary(self.chunk_name) {
                self.chunk_warning("CRC error");
            } else {
                return Err(self.chunk_error("CRC error"));
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn get_uint_31(&self, b: &[u8]) -> R<u32> {
        let v = get_u32(b);
        if v > UINT_31_MAX {
            Err(self.error("PNG unsigned integer out of range"))
        } else {
            Ok(v)
        }
    }

    /// `png_read_chunk_header` with `png_check_chunk_name` and
    /// `png_check_chunk_length`.
    fn read_chunk_header(&mut self) -> R<u32> {
        let buf = self.read_data(8)?;
        let length = self.get_uint_31(&buf[0..4])?;
        self.chunk_name = get_u32(&buf[4..8]);
        self.crc = crc32fast::Hasher::new();
        self.crc.update(&buf[4..8]);
        if self.chunk_name.to_be_bytes().into_iter().any(is_nonalpha) {
            return Err(self.chunk_error("invalid chunk type"));
        }
        let mut limit = USER_CHUNK_MALLOC_MAX;
        if self.chunk_name == IDAT {
            let row_factor = u64::from(self.width)
                * u64::from(self.channels)
                * if self.bit_depth > 8 { 2 } else { 1 }
                + 1
                + if self.interlaced != 0 { 6 } else { 0 };
            let mut idat_limit = if u64::from(self.height) > u64::from(u32::MAX) / row_factor {
                u64::from(UINT_31_MAX)
            } else {
                u64::from(self.height) * row_factor
            };
            let row_factor = row_factor.min(32566);
            idat_limit += 6 + 5 * (idat_limit / row_factor + 1);
            idat_limit = idat_limit.min(u64::from(UINT_31_MAX));
            limit = limit.max(idat_limit);
        }
        if u64::from(length) > limit {
            self.benign_error("chunk data is too large");
        }
        Ok(length)
    }

    // --- png_read_info ---

    fn read_info(&mut self) -> R<()> {
        loop {
            let length = self.read_chunk_header()?;
            let name = self.chunk_name;
            if name == IDAT {
                if self.mode & HAVE_IHDR == 0 {
                    return Err(self.chunk_error("Missing IHDR before IDAT"));
                } else if self.color_type == COLOR_TYPE_PALETTE && self.mode & HAVE_PLTE == 0 {
                    return Err(self.chunk_error("Missing PLTE before IDAT"));
                } else if self.mode & AFTER_IDAT != 0 {
                    self.chunk_benign_error("Too many IDATs found");
                }
                self.mode |= HAVE_IDAT;
            } else if self.mode & HAVE_IDAT != 0 {
                self.mode |= HAVE_CHUNK_AFTER_IDAT | AFTER_IDAT;
            }
            match name {
                IHDR => self.handle_ihdr(length)?,
                IEND => self.handle_iend(length)?,
                PLTE => self.handle_plte(length)?,
                IDAT => {
                    self.idat_size = length;
                    return Ok(());
                }
                BKGD => self.handle_bkgd(length)?,
                CHRM => self.handle_chrm(length)?,
                EXIF => self.handle_exif(length)?,
                GAMA => self.handle_gama(length)?,
                HIST => self.handle_hist(length)?,
                OFFS => self.handle_offs(length)?,
                PCAL => self.handle_pcal(length)?,
                SCAL => self.handle_scal(length)?,
                PHYS => self.handle_phys(length)?,
                SBIT => self.handle_sbit(length)?,
                SRGB => self.handle_srgb(length)?,
                ICCP => self.handle_iccp(length)?,
                SPLT => self.handle_splt(length)?,
                TEXT => self.handle_text(length)?,
                TIME => self.handle_time(length)?,
                TRNS => self.handle_trns(length)?,
                ZTXT => self.handle_ztxt(length)?,
                ITXT => self.handle_itxt(length)?,
                _ => self.handle_unknown(length)?,
            }
        }
    }

    fn require_ihdr(&self) -> R<()> {
        if self.mode & HAVE_IHDR == 0 {
            Err(self.chunk_error("missing IHDR"))
        } else {
            Ok(())
        }
    }

    /// Skips the chunk and reports a benign error (the common "invalid",
    /// "out of place" and "duplicate" pattern).
    fn skip_benign(&mut self, length: u32, msg: &str) -> R<()> {
        self.crc_finish(length)?;
        self.chunk_benign_error(msg);
        Ok(())
    }

    /// The `user_chunk_cache_max` countdown of tEXt/zTXt/iTXt; returns
    /// whether the chunk was skipped.
    fn chunk_cache_exhausted(&mut self, length: u32, msg: Option<&str>) -> R<bool> {
        if self.chunk_cache_max != 0 {
            if self.chunk_cache_max == 1 {
                self.crc_finish(length)?;
                return Ok(true);
            }
            self.chunk_cache_max -= 1;
            if self.chunk_cache_max == 1 {
                match msg {
                    // sPLT warns before skipping
                    Some(m) => {
                        self.warning(m);
                        self.crc_finish(length)?;
                    }
                    None => self.skip_benign(length, "no space in chunk cache")?,
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn handle_ihdr(&mut self, length: u32) -> R<()> {
        if self.mode & HAVE_IHDR != 0 {
            return Err(self.chunk_error("out of place"));
        }
        if length != 13 {
            return Err(self.chunk_error("invalid"));
        }
        self.mode |= HAVE_IHDR;
        let buf = self.crc_read(13)?;
        self.crc_finish(0)?;
        let width = self.get_uint_31(&buf[0..4])?;
        let height = self.get_uint_31(&buf[4..8])?;
        self.width = width;
        self.height = height;
        self.bit_depth = buf[8];
        self.color_type = buf[9];
        self.compression_type = buf[10];
        self.filter_type = buf[11];
        self.interlaced = buf[12];
        self.channels = match self.color_type {
            COLOR_TYPE_RGB => 3,
            COLOR_TYPE_GRAY_ALPHA => 2,
            COLOR_TYPE_RGB_ALPHA => 4,
            _ => 1,
        };
        self.check_ihdr()
    }

    /// `png_check_IHDR` (the signature was consumed by the caller, so libpng
    /// does not consider it read and the MNG filter checks reduce to one).
    fn check_ihdr(&self) -> R<()> {
        let mut error = false;
        let mut fail = |msg: &str| {
            self.warning(msg);
            error = true;
        };
        if self.width == 0 {
            fail("Image width is zero in IHDR");
        }
        if self.width > USER_WIDTH_MAX {
            fail("Image width exceeds user limit in IHDR");
        }
        if self.height == 0 {
            fail("Image height is zero in IHDR");
        }
        if self.height > USER_HEIGHT_MAX {
            fail("Image height exceeds user limit in IHDR");
        }
        let bd = self.bit_depth;
        let ct = self.color_type;
        if !matches!(bd, 1 | 2 | 4 | 8 | 16) {
            fail("Invalid bit depth in IHDR");
        }
        if ct == 1 || ct == 5 || ct > 6 {
            fail("Invalid color type in IHDR");
        }
        if (ct == COLOR_TYPE_PALETTE && bd > 8)
            || (matches!(
                ct,
                COLOR_TYPE_RGB | COLOR_TYPE_GRAY_ALPHA | COLOR_TYPE_RGB_ALPHA
            ) && bd < 8)
        {
            fail("Invalid color type/bit depth combination in IHDR");
        }
        if self.interlaced >= 2 {
            fail("Unknown interlace method in IHDR");
        }
        if self.compression_type != 0 {
            fail("Unknown compression method in IHDR");
        }
        if self.filter_type != 0 {
            fail("Unknown filter method in IHDR");
        }
        if error {
            Err(self.error("Invalid IHDR data"))
        } else {
            Ok(())
        }
    }

    fn handle_iend(&mut self, length: u32) -> R<()> {
        if self.mode & HAVE_IHDR == 0 || self.mode & HAVE_IDAT == 0 {
            return Err(self.chunk_error("out of place"));
        }
        // png_read_info stops at the first IDAT, so this is unreachable.
        self.crc_finish(length)?;
        if length != 0 {
            self.chunk_benign_error("invalid");
        }
        Ok(())
    }

    fn handle_plte(&mut self, length: u32) -> R<()> {
        self.require_ihdr()?;
        if self.mode & HAVE_PLTE != 0 {
            return Err(self.chunk_error("duplicate"));
        } else if self.mode & HAVE_IDAT != 0 {
            return self.skip_benign(length, "out of place");
        }
        self.mode |= HAVE_PLTE;
        if self.color_type & COLOR_MASK_COLOR == 0 {
            return self.skip_benign(length, "ignored in grayscale PNG");
        }
        if length > 3 * 256 || !length.is_multiple_of(3) {
            self.crc_finish(length)?;
            if self.color_type != COLOR_TYPE_PALETTE {
                self.chunk_benign_error("invalid");
                return Ok(());
            }
            return Err(self.chunk_error("invalid"));
        }
        let max = if self.color_type == COLOR_TYPE_PALETTE {
            1usize << self.bit_depth
        } else {
            256
        };
        let num = (length as usize / 3).min(max);
        let entries = self.crc_read(num * 3)?;
        self.crc_finish(length - num as u32 * 3)?;
        // png_set_PLTE
        if num == 0 {
            return Err(self.error("Invalid palette"));
        }
        self.palette = [[0; 3]; 256];
        for (p, e) in self.palette.iter_mut().zip(entries.chunks_exact(3)) {
            p.copy_from_slice(e);
        }
        self.num_palette = num as u16;
        if self.num_trans > 0 || self.valid & INFO_TRNS != 0 {
            self.num_trans = 0;
            self.chunk_benign_error("tRNS must be after");
        }
        if self.valid & INFO_HIST != 0 {
            self.chunk_benign_error("hIST must be after");
        }
        if self.valid & INFO_BKGD != 0 {
            self.chunk_benign_error("bKGD must be after");
        }
        Ok(())
    }

    fn handle_trns(&mut self, length: u32) -> R<()> {
        self.require_ihdr()?;
        if self.mode & HAVE_IDAT != 0 {
            return self.skip_benign(length, "out of place");
        } else if self.valid & INFO_TRNS != 0 {
            return self.skip_benign(length, "duplicate");
        }
        let mut alpha: &[u8] = &[];
        match self.color_type {
            COLOR_TYPE_GRAY => {
                if length != 2 {
                    return self.skip_benign(length, "invalid");
                }
                let buf = self.crc_read(2)?;
                self.num_trans = 1;
                self.trans_gray = get_u16(buf);
            }
            COLOR_TYPE_RGB => {
                if length != 6 {
                    return self.skip_benign(length, "invalid");
                }
                let buf = self.crc_read(6)?;
                self.num_trans = 1;
                self.trans_rgb = [get_u16(&buf[0..]), get_u16(&buf[2..]), get_u16(&buf[4..])];
            }
            COLOR_TYPE_PALETTE => {
                if self.mode & HAVE_PLTE == 0 {
                    return self.skip_benign(length, "out of place");
                }
                if length > u32::from(self.num_palette) || length > 256 || length == 0 {
                    return self.skip_benign(length, "invalid");
                }
                alpha = self.crc_read(length as usize)?;
                self.num_trans = length as u16;
            }
            _ => return self.skip_benign(length, "invalid with alpha channel"),
        }
        if self.crc_finish(0)? {
            self.num_trans = 0;
            return Ok(());
        }
        // png_set_tRNS
        if self.color_type == COLOR_TYPE_PALETTE {
            self.trans_alpha = [0; 256];
            self.trans_alpha[..alpha.len()].copy_from_slice(alpha);
        }
        if self.bit_depth < 16 {
            let max = (1u16 << self.bit_depth) - 1;
            if (self.color_type == COLOR_TYPE_GRAY && self.trans_gray > max)
                || (self.color_type == COLOR_TYPE_RGB && self.trans_rgb.iter().any(|&c| c > max))
            {
                self.warning("tRNS chunk has out-of-range samples for bit_depth");
            }
        }
        self.valid |= INFO_TRNS;
        Ok(())
    }

    fn handle_bkgd(&mut self, length: u32) -> R<()> {
        self.require_ihdr()?;
        if self.mode & HAVE_IDAT != 0
            || (self.color_type == COLOR_TYPE_PALETTE && self.mode & HAVE_PLTE == 0)
        {
            return self.skip_benign(length, "out of place");
        } else if self.valid & INFO_BKGD != 0 {
            return self.skip_benign(length, "duplicate");
        }
        let truelen = if self.color_type == COLOR_TYPE_PALETTE {
            1
        } else if self.color_type & COLOR_MASK_COLOR != 0 {
            6
        } else {
            2
        };
        if length != truelen {
            return self.skip_benign(length, "invalid");
        }
        let buf = self.crc_read(truelen as usize)?;
        if self.crc_finish(0)? {
            return Ok(());
        }
        if self.color_type == COLOR_TYPE_PALETTE {
            if self.num_palette != 0 && u16::from(buf[0]) >= self.num_palette {
                self.chunk_benign_error("invalid index");
                return Ok(());
            }
        } else if self.color_type & COLOR_MASK_COLOR == 0 {
            if self.bit_depth <= 8 && (buf[0] != 0 || u32::from(buf[1]) >= 1 << self.bit_depth) {
                self.chunk_benign_error("invalid gray level");
                return Ok(());
            }
        } else if self.bit_depth <= 8 && (buf[0] != 0 || buf[2] != 0 || buf[4] != 0) {
            self.chunk_benign_error("invalid color");
            return Ok(());
        }
        self.valid |= INFO_BKGD;
        Ok(())
    }

    fn handle_gama(&mut self, length: u32) -> R<()> {
        self.require_ihdr()?;
        if self.mode & (HAVE_IDAT | HAVE_PLTE) != 0 {
            return self.skip_benign(length, "out of place");
        }
        if length != 4 {
            return self.skip_benign(length, "invalid");
        }
        let buf = self.crc_read(4)?;
        if self.crc_finish(0)? {
            return Ok(());
        }
        // png_colorspace_set_gamma; PNG_FIXED_ERROR (-1) is out of range.
        let gamma = get_fixed_point(buf).unwrap_or(-1);
        let errmsg = if !(16..=625_000_000).contains(&gamma) {
            "gamma value out of range"
        } else if self.colorspace & CS_FROM_GAMA != 0 {
            "duplicate"
        } else if self.colorspace & CS_INVALID != 0 {
            return Ok(());
        } else {
            if self.check_gamma(gamma, 1) {
                self.gamma = gamma;
                self.colorspace |= CS_HAVE_GAMMA | CS_FROM_GAMA;
            }
            return Ok(());
        };
        self.colorspace |= CS_INVALID;
        self.chunk_benign_error(errmsg);
        Ok(())
    }

    /// `png_colorspace_check_gamma`.
    fn check_gamma(&self, gamma: i32, from: i32) -> bool {
        if self.colorspace & CS_HAVE_GAMMA != 0
            && muldiv(self.gamma, FP_1, gamma).is_none_or(gamma_significant)
        {
            if self.colorspace & CS_FROM_SRGB != 0 || from == 2 {
                self.chunk_benign_error("gamma value does not match sRGB");
                return from == 2;
            }
            self.chunk_warning("gamma value does not match libpng estimate");
            return from == 1;
        }
        true
    }

    fn handle_sbit(&mut self, length: u32) -> R<()> {
        self.require_ihdr()?;
        if self.mode & (HAVE_IDAT | HAVE_PLTE) != 0 {
            return self.skip_benign(length, "out of place");
        }
        if self.valid & INFO_SBIT != 0 {
            return self.skip_benign(length, "duplicate");
        }
        let (truelen, sample_depth) = if self.color_type == COLOR_TYPE_PALETTE {
            (3, 8)
        } else {
            (u32::from(self.channels), self.bit_depth)
        };
        if length != truelen || length > 4 {
            // reported before the skip, unlike the other handlers
            self.chunk_benign_error("invalid");
            self.crc_finish(length)?;
            return Ok(());
        }
        let buf = self.crc_read(truelen as usize)?;
        if self.crc_finish(0)? {
            return Ok(());
        }
        if buf.iter().any(|&b| b == 0 || b > sample_depth) {
            self.chunk_benign_error("invalid");
            return Ok(());
        }
        self.valid |= INFO_SBIT;
        Ok(())
    }

    fn handle_chrm(&mut self, length: u32) -> R<()> {
        self.require_ihdr()?;
        if self.mode & (HAVE_IDAT | HAVE_PLTE) != 0 {
            return self.skip_benign(length, "out of place");
        }
        if length != 32 {
            return self.skip_benign(length, "invalid");
        }
        let buf = self.crc_read(32)?;
        if self.crc_finish(0)? {
            return Ok(());
        }
        if buf.chunks_exact(4).any(|v| get_fixed_point(v).is_none()) {
            self.chunk_benign_error("invalid values");
            return Ok(());
        }
        if self.colorspace & CS_INVALID != 0 {
            return Ok(());
        }
        if self.colorspace & CS_FROM_CHRM != 0 {
            self.colorspace |= CS_INVALID;
            self.chunk_benign_error("duplicate");
            return Ok(());
        }
        self.colorspace |= CS_FROM_CHRM;
        let v = |i: usize| get_fixed_point(&buf[i * 4..]).unwrap_or(-1);
        let xy = Xy {
            whitex: v(0),
            whitey: v(1),
            redx: v(2),
            redy: v(3),
            greenx: v(4),
            greeny: v(5),
            bluex: v(6),
            bluey: v(7),
        };
        // png_colorspace_set_chromaticities(preferred = 1)
        match check_xy(&xy) {
            0 => {
                if self.colorspace & CS_HAVE_ENDPOINTS != 0
                    && !endpoints_match(&xy, &self.end_points, 100)
                {
                    self.colorspace |= CS_INVALID;
                    self.benign_error("inconsistent chromaticities");
                    return Ok(());
                }
                self.end_points = xy;
                self.colorspace |= CS_HAVE_ENDPOINTS;
            }
            1 => {
                self.colorspace |= CS_INVALID;
                self.benign_error("invalid chromaticities");
            }
            _ => {
                self.colorspace |= CS_INVALID;
                return Err(self.error("internal error checking chromaticities"));
            }
        }
        Ok(())
    }

    fn handle_srgb(&mut self, length: u32) -> R<()> {
        self.require_ihdr()?;
        if self.mode & (HAVE_IDAT | HAVE_PLTE) != 0 {
            return self.skip_benign(length, "out of place");
        }
        if length != 1 {
            return self.skip_benign(length, "invalid");
        }
        let intent = self.crc_read(1)?[0];
        if self.crc_finish(0)? {
            return Ok(());
        }
        if self.colorspace & CS_INVALID != 0 {
            return Ok(());
        }
        if self.colorspace & CS_HAVE_INTENT != 0 {
            self.colorspace |= CS_INVALID;
            self.chunk_benign_error("too many profiles");
            return Ok(());
        }
        self.set_srgb(u32::from(intent));
        Ok(())
    }

    fn handle_iccp(&mut self, length: u32) -> R<()> {
        self.require_ihdr()?;
        if self.mode & (HAVE_IDAT | HAVE_PLTE) != 0 {
            return self.skip_benign(length, "out of place");
        }
        if length < 14 {
            return self.skip_benign(length, "too short");
        }
        if self.colorspace & CS_INVALID != 0 {
            self.crc_finish(length)?;
            return Ok(());
        }
        let mut length = length;
        let errmsg: Option<String> = 'err: {
            if self.colorspace & CS_HAVE_INTENT != 0 {
                break 'err Some("too many profiles".to_owned());
            }
            let read_length = length.min(81);
            let keyword = self.crc_read(read_length as usize)?;
            length -= read_length;
            if length < 11 {
                return self.skip_benign(length, "too short");
            }
            let keyword_length = keyword
                .iter()
                .take(80)
                .position(|&b| b == 0)
                .unwrap_or(keyword.len().min(80));
            if !(1..=79).contains(&keyword_length) {
                break 'err Some("bad keyword".to_owned());
            }
            if !(keyword_length + 1 < read_length as usize && keyword[keyword_length + 1] == 0) {
                break 'err Some("bad compression method".to_owned());
            }
            let name = String::from_utf8_lossy(&keyword[..keyword_length]).into_owned();
            let mut z = ZStream::claim();
            let mut input = &keyword[keyword_length + 2..];
            let mut header = [0u8; 132];
            let (ret, size, msg) =
                self.inflate_read(&mut z, &mut input, &mut length, &mut header, false)?;
            if size != 0 {
                break 'err Some(zstream_msg(ret, msg));
            }
            let profile_length = get_u32(&header);
            // png_icc_check_length
            if profile_length < 132 {
                self.profile_error(&name, profile_length, "too short", true);
                break 'err None;
            }
            if u64::from(profile_length) > USER_CHUNK_MALLOC_MAX {
                self.profile_error(&name, profile_length, "exceeds application limits", true);
                break 'err None;
            }
            if !self.icc_check_header(&name, profile_length, &header) {
                break 'err None;
            }
            let tag_count = get_u32(&header[128..]) as usize;
            let mut profile = vec![0u8; profile_length as usize];
            profile[..132].copy_from_slice(&header);
            let (ret, size, msg) = self.inflate_read(
                &mut z,
                &mut input,
                &mut length,
                &mut profile[132..132 + 12 * tag_count],
                false,
            )?;
            if size != 0 {
                break 'err Some(zstream_msg(ret, msg));
            }
            if !self.icc_check_tag_table(&name, profile_length, &profile) {
                break 'err None;
            }
            let (ret, size, msg) = self.inflate_read(
                &mut z,
                &mut input,
                &mut length,
                &mut profile[132 + 12 * tag_count..],
                true,
            )?;
            if size != 0 {
                break 'err Some(zstream_msg(ret, msg));
            }
            if length > 0 {
                self.chunk_warning("extra compressed data");
            }
            self.crc_finish(length)?;
            self.icc_set_srgb(&profile);
            return Ok(());
        };
        self.crc_finish(length)?;
        self.colorspace |= CS_INVALID;
        if let Some(m) = errmsg {
            self.chunk_benign_error(&m);
        }
        Ok(())
    }

    /// `png_icc_profile_error`; `invalidate` is a non-NULL colorspace.
    fn profile_error(&mut self, name: &str, value: u32, reason: &str, invalidate: bool) -> bool {
        if invalidate {
            self.colorspace |= CS_INVALID;
        }
        let sig_char = |c: u32| {
            c == 32 || (48..=57).contains(&c) || (65..=90).contains(&c) || (97..=122).contains(&c)
        };
        let value_text = if value
            .to_be_bytes()
            .into_iter()
            .all(|b| sig_char(u32::from(b)))
        {
            let tag: String = value
                .to_be_bytes()
                .into_iter()
                .map(|b| {
                    if (32..=126).contains(&b) {
                        char::from(b)
                    } else {
                        '?'
                    }
                })
                .collect();
            format!("'{tag}'")
        } else {
            format!("{value:X}h")
        };
        let name: String = name.chars().take(79).collect();
        self.chunk_benign_error(&format!("profile '{name}': {value_text}: {reason}"));
        false
    }

    /// `png_icc_check_header`.
    fn icc_check_header(&mut self, name: &str, profile_length: u32, profile: &[u8]) -> bool {
        const D50_NCIEXYZ: [u8; 12] = [
            0x00, 0x00, 0xf6, 0xd6, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0xd3, 0x2d,
        ];
        let temp = get_u32(profile);
        if temp != profile_length {
            return self.profile_error(name, temp, "length does not match profile", true);
        }
        if profile[8] > 3 && profile_length & 3 != 0 {
            return self.profile_error(name, profile_length, "invalid length", true);
        }
        let temp = get_u32(&profile[128..]);
        if temp > 357_913_930 || u64::from(profile_length) < 132 + 12 * u64::from(temp) {
            return self.profile_error(name, temp, "tag count too large", true);
        }
        let temp = get_u32(&profile[64..]);
        if temp >= 0xffff {
            return self.profile_error(name, temp, "invalid rendering intent", true);
        }
        if temp >= 4 {
            self.profile_error(name, temp, "intent outside defined range", false);
        }
        let temp = get_u32(&profile[36..]);
        if temp != 0x6163_7370 {
            return self.profile_error(name, temp, "invalid signature", true);
        }
        if profile[68..80] != D50_NCIEXYZ {
            self.profile_error(name, 0, "PCS illuminant is not D50", false);
        }
        let temp = get_u32(&profile[16..]);
        match temp {
            0x5247_4220 if self.color_type & COLOR_MASK_COLOR == 0 => {
                return self.profile_error(
                    name,
                    temp,
                    "RGB color space not permitted on grayscale PNG",
                    true,
                );
            }
            0x4752_4159 if self.color_type & COLOR_MASK_COLOR != 0 => {
                return self.profile_error(
                    name,
                    temp,
                    "Gray color space not permitted on RGB PNG",
                    true,
                );
            }
            0x5247_4220 | 0x4752_4159 => {}
            _ => return self.profile_error(name, temp, "invalid ICC profile color space", true),
        }
        let temp = get_u32(&profile[12..]);
        match temp {
            0x7363_6e72 | 0x6d6e_7472 | 0x7072_7472 | 0x7370_6163 => {}
            0x6162_7374 => {
                return self.profile_error(
                    name,
                    temp,
                    "invalid embedded Abstract ICC profile",
                    true,
                );
            }
            0x6c69_6e6b => {
                return self.profile_error(
                    name,
                    temp,
                    "unexpected DeviceLink ICC profile class",
                    true,
                );
            }
            0x6e6d_636c => {
                self.profile_error(name, temp, "unexpected NamedColor ICC profile class", false);
            }
            _ => {
                self.profile_error(name, temp, "unrecognized ICC profile class", false);
            }
        }
        let temp = get_u32(&profile[20..]);
        if temp != 0x5859_5a20 && temp != 0x4c61_6220 {
            return self.profile_error(name, temp, "unexpected ICC PCS encoding", true);
        }
        true
    }

    /// `png_icc_check_tag_table`.
    fn icc_check_tag_table(&mut self, name: &str, profile_length: u32, profile: &[u8]) -> bool {
        let tag_count = get_u32(&profile[128..]) as usize;
        for tag in profile[132..132 + 12 * tag_count].chunks_exact(12) {
            let (id, start, len) = (get_u32(tag), get_u32(&tag[4..]), get_u32(&tag[8..]));
            if start > profile_length || len > profile_length - start {
                return self.profile_error(name, id, "ICC profile tag outside profile", true);
            }
            if start & 3 != 0 {
                self.profile_error(name, id, "ICC profile tag start not a multiple of 4", false);
            }
        }
        true
    }

    /// `png_icc_set_sRGB` / `png_compare_ICC_profile_with_sRGB`.
    fn icc_set_srgb(&mut self, profile: &[u8]) {
        // adler, crc, length, md5, intent, is_broken
        #[rustfmt::skip]
        const CHECKS: [(u32, u32, u32, [u32; 4], u32, bool); 7] = [
            (0x0a3fd9f6, 0x3b8772b9, 3048, [0x29f83dde, 0xaff255ae, 0x7842fae4, 0xca83390d], 0, false),
            (0x4909e5e1, 0x427ebb21, 3052, [0xc95bd637, 0xe95d8a3b, 0x0df38f99, 0xc1320389], 1, false),
            (0xfd2144a1, 0x306fd8ae, 60988, [0xfc663378, 0x37e2886b, 0xfd72e983, 0x8228f1b8], 0, false),
            (0x209c35d2, 0xbbef7812, 60960, [0x34562abf, 0x994ccd06, 0x6d2c5721, 0xd0d68c5d], 0, false),
            (0xa054d762, 0x5d5129ce, 3024, [0, 0, 0, 0], 1, false),
            (0xf784f3fb, 0x182ea552, 3144, [0, 0, 0, 0], 0, true),
            (0x0398f3fc, 0xf29e526d, 3144, [0, 0, 0, 0], 1, true),
        ];
        let md5 = [
            get_u32(&profile[84..]),
            get_u32(&profile[88..]),
            get_u32(&profile[92..]),
            get_u32(&profile[96..]),
        ];
        let length = get_u32(profile);
        let intent = get_u32(&profile[64..]);
        let mut matched = false;
        for &(adler, crc, len, sum, want_intent, broken) in &CHECKS {
            if md5 != sum {
                continue;
            }
            if length == len && intent == want_intent {
                if adler32(&profile[..length as usize]) == adler
                    && crc32fast::hash(&profile[..length as usize]) == crc
                {
                    if broken {
                        self.chunk_benign_error("known incorrect sRGB profile");
                    } else if sum == [0; 4] {
                        self.chunk_warning("out-of-date sRGB profile with no signature");
                    }
                    matched = true;
                    break;
                }
                self.chunk_warning("Not recognizing known sRGB profile that has been edited");
                break;
            }
        }
        if matched {
            self.set_srgb(intent);
        }
    }

    /// `png_colorspace_set_sRGB`.
    fn set_srgb(&mut self, intent: u32) {
        if self.colorspace & CS_INVALID != 0 {
            return;
        }
        if intent >= 4 {
            self.profile_error("sRGB", intent, "invalid sRGB rendering intent", true);
            return;
        }
        if self.colorspace & CS_HAVE_INTENT != 0 && u32::from(self.rendering_intent) != intent {
            self.profile_error("sRGB", intent, "inconsistent rendering intents", true);
            return;
        }
        if self.colorspace & CS_FROM_SRGB != 0 {
            self.benign_error("duplicate sRGB information ignored");
            return;
        }
        if self.colorspace & CS_HAVE_ENDPOINTS != 0
            && !endpoints_match(&SRGB_XY, &self.end_points, 100)
        {
            self.chunk_benign_error("cHRM chunk does not match sRGB");
        }
        self.check_gamma(GAMMA_SRGB_INVERSE, 2);
        self.end_points = SRGB_XY;
        self.rendering_intent = intent as u8;
        self.gamma = GAMMA_SRGB_INVERSE;
        self.colorspace |= CS_HAVE_INTENT | CS_HAVE_ENDPOINTS | CS_HAVE_GAMMA | CS_FROM_SRGB;
    }

    /// `png_inflate_read`: inflates into `out`, reading more of the chunk
    /// in 1024-byte pieces as needed. Returns the zlib code, the bytes of
    /// `out` left unfilled and zlib's message.
    fn inflate_read(
        &mut self,
        z: &mut ZStream,
        input: &mut &'a [u8],
        chunk_bytes: &mut u32,
        out: &mut [u8],
        finish: bool,
    ) -> R<(Z, usize, Option<String>)> {
        let mut filled = 0;
        loop {
            if input.is_empty() {
                let n = (*chunk_bytes).min(INFLATE_BUF_SIZE as u32);
                *chunk_bytes -= n;
                *input = if n > 0 {
                    self.crc_read(n as usize)?
                } else {
                    &[]
                };
            }
            let flush = if *chunk_bytes > 0 {
                FlushDecompress::None
            } else if finish {
                FlushDecompress::Finish
            } else {
                FlushDecompress::Sync
            };
            let (data, pos, rest) = (self.data, self.pos, *chunk_bytes as usize);
            let current = *input;
            let stream = move || {
                let mut v = current.to_vec();
                v.extend_from_slice(&data[pos..(pos + rest).min(data.len())]);
                v
            };
            let (ret, consumed, produced, msg) =
                z.inflate(input, &mut out[filled..], flush, &stream);
            *input = &input[consumed..];
            filled += produced;
            if msg.is_some() {
                z.msg = msg;
            }
            if !(ret == Z::Ok && filled < out.len()) {
                // png_zstream_error
                if z.msg.is_none() {
                    z.msg = Some(zstream_msg(ret, None));
                }
                return Ok((ret, out.len() - filled, z.msg.clone()));
            }
        }
    }

    fn handle_splt(&mut self, length: u32) -> R<()> {
        if self.chunk_cache_exhausted(length, Some("No space in chunk cache for sPLT"))? {
            return Ok(());
        }
        self.require_ihdr()?;
        if self.mode & HAVE_IDAT != 0 {
            return self.skip_benign(length, "out of place");
        }
        let buffer = self.crc_read(length as usize)?;
        if self.crc_finish(0)? {
            return Ok(());
        }
        let name_end = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
        let entry_start = name_end + 1;
        if length < 2 || entry_start > length as usize - 2 {
            self.warning("malformed sPLT chunk");
            return Ok(());
        }
        let depth = buffer[entry_start];
        let entry_size = if depth == 8 { 6 } else { 10 };
        let data_length = length as usize - (entry_start + 1);
        if !data_length.is_multiple_of(entry_size) {
            self.warning("sPLT chunk has bad length");
            return Ok(());
        }
        if data_length == 0 {
            // png_malloc_warn(0) fails
            self.warning("Out of memory");
            self.warning("sPLT chunk requires too much memory");
        }
        Ok(())
    }

    fn handle_text(&mut self, length: u32) -> R<()> {
        if self.chunk_cache_exhausted(length, None)? {
            return Ok(());
        }
        self.require_ihdr()?;
        if self.mode & HAVE_IDAT != 0 {
            self.mode |= AFTER_IDAT;
        }
        self.crc_read(length as usize)?;
        self.crc_finish(0)?;
        Ok(())
    }

    fn handle_ztxt(&mut self, length: u32) -> R<()> {
        if self.chunk_cache_exhausted(length, None)? {
            return Ok(());
        }
        self.require_ihdr()?;
        if self.mode & HAVE_IDAT != 0 {
            self.mode |= AFTER_IDAT;
        }
        let buffer = self.crc_read(length as usize)?;
        if self.crc_finish(0)? {
            return Ok(());
        }
        let keyword_length = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
        let errmsg = if !(1..=79).contains(&keyword_length) {
            Some("bad keyword".to_owned())
        } else if keyword_length + 3 > buffer.len() {
            Some("truncated".to_owned())
        } else if buffer[keyword_length + 1] != 0 {
            Some("unknown compression type".to_owned())
        } else {
            self.decompress_chunk(&buffer[keyword_length + 2..], keyword_length + 2)
        };
        if let Some(m) = errmsg {
            self.chunk_benign_error(&m);
        }
        Ok(())
    }

    fn handle_itxt(&mut self, length: u32) -> R<()> {
        if self.chunk_cache_exhausted(length, None)? {
            return Ok(());
        }
        self.require_ihdr()?;
        if self.mode & HAVE_IDAT != 0 {
            self.mode |= AFTER_IDAT;
        }
        let buffer = self.crc_read(length as usize)?;
        if self.crc_finish(0)? {
            return Ok(());
        }
        let len = buffer.len();
        let skip_str = |mut i: usize| {
            while i < len && buffer[i] != 0 {
                i += 1;
            }
            i
        };
        let mut prefix = skip_str(0);
        let errmsg = if !(1..=79).contains(&prefix) {
            Some("bad keyword".to_owned())
        } else if prefix + 5 > len {
            Some("truncated".to_owned())
        } else if buffer[prefix + 1] == 0 || (buffer[prefix + 1] == 1 && buffer[prefix + 2] == 0) {
            let compressed = buffer[prefix + 1] != 0;
            prefix += 3;
            prefix = skip_str(prefix) + 1; // language tag
            prefix = skip_str(prefix) + 1; // translated keyword
            if !compressed && prefix <= len {
                None
            } else if compressed && prefix < len {
                self.decompress_chunk(&buffer[prefix..], prefix)
            } else {
                Some("truncated".to_owned())
            }
        } else {
            Some("bad compression info".to_owned())
        };
        if let Some(m) = errmsg {
            self.chunk_benign_error(&m);
        }
        Ok(())
    }

    /// `png_decompress_chunk` (terminate = 1): two passes over the compressed
    /// text, the first measuring, the second filling. Returns the error
    /// message, `None` on `Z_STREAM_END`.
    fn decompress_chunk(&self, lz: &[u8], prefix_size: usize) -> Option<String> {
        let Some(limit) = (USER_CHUNK_MALLOC_MAX as usize).checked_sub(prefix_size + 1) else {
            return Some(zstream_msg(Z::MemError, None));
        };
        // pass 1: output discarded, counted up to `limit`
        let mut z = ZStream::claim();
        let (ret, consumed, produced, msg) = png_inflate(&mut z, lz, None, limit);
        if ret != Z::StreamEnd {
            let ret = if ret == Z::Ok { Z::Unexpected } else { ret };
            return Some(zstream_msg(ret, msg));
        }
        let _ = consumed;
        // pass 2 with an exact-size buffer
        let mut z = ZStream::claim();
        let mut text = vec![0u8; produced];
        let (ret2, consumed2, produced2, msg2) = png_inflate(&mut z, lz, Some(&mut text), produced);
        let ret2 = match ret2 {
            Z::StreamEnd if produced2 != produced => Z::Unexpected,
            Z::Ok => Z::Unexpected,
            r => r,
        };
        if ret2 == Z::StreamEnd {
            if consumed2 != lz.len() {
                self.chunk_benign_error("extra compressed data");
            }
            return None;
        }
        Some(zstream_msg(ret2, msg2))
    }

    fn handle_time(&mut self, length: u32) -> R<()> {
        self.require_ihdr()?;
        if self.valid & INFO_TIME != 0 {
            return self.skip_benign(length, "duplicate");
        }
        if self.mode & HAVE_IDAT != 0 {
            self.mode |= AFTER_IDAT;
        }
        if length != 7 {
            return self.skip_benign(length, "invalid");
        }
        let b = self.crc_read(7)?;
        if self.crc_finish(0)? {
            return Ok(());
        }
        let (month, day, hour, minute, second) = (b[2], b[3], b[4], b[5], b[6]);
        if month == 0
            || month > 12
            || day == 0
            || day > 31
            || hour > 23
            || minute > 59
            || second > 60
        {
            self.warning("Ignoring invalid time value");
            return Ok(());
        }
        self.valid |= INFO_TIME;
        Ok(())
    }

    fn handle_exif(&mut self, length: u32) -> R<()> {
        self.require_ihdr()?;
        if length < 2 {
            return self.skip_benign(length, "too short");
        } else if self.valid & INFO_EXIF != 0 {
            return self.skip_benign(length, "duplicate");
        }
        let order = self.crc_read(2)?;
        if (order[1] != b'M' && order[1] != b'I') || order[0] != order[1] {
            return self.skip_benign(length - 2, "incorrect byte-order specifier");
        }
        self.crc_read(length as usize - 2)?;
        if !self.crc_finish(0)? {
            self.valid |= INFO_EXIF;
        }
        Ok(())
    }

    fn handle_hist(&mut self, length: u32) -> R<()> {
        self.require_ihdr()?;
        if self.mode & HAVE_IDAT != 0 || self.mode & HAVE_PLTE == 0 {
            return self.skip_benign(length, "out of place");
        } else if self.valid & INFO_HIST != 0 {
            return self.skip_benign(length, "duplicate");
        }
        let num = length / 2;
        if length != num * 2 || num != u32::from(self.num_palette) || num > 256 {
            return self.skip_benign(length, "invalid");
        }
        self.crc_read(length as usize)?;
        if self.crc_finish(0)? {
            return Ok(());
        }
        if self.num_palette == 0 {
            self.warning("Invalid palette size, hIST allocation skipped");
            return Ok(());
        }
        self.valid |= INFO_HIST;
        Ok(())
    }

    fn handle_fixed9(&mut self, length: u32, flag: u32) -> R<()> {
        self.require_ihdr()?;
        if self.mode & HAVE_IDAT != 0 {
            return self.skip_benign(length, "out of place");
        } else if self.valid & flag != 0 {
            return self.skip_benign(length, "duplicate");
        }
        if length != 9 {
            return self.skip_benign(length, "invalid");
        }
        self.crc_read(9)?;
        if !self.crc_finish(0)? {
            self.valid |= flag;
        }
        Ok(())
    }

    fn handle_phys(&mut self, length: u32) -> R<()> {
        self.handle_fixed9(length, INFO_PHYS)
    }

    fn handle_offs(&mut self, length: u32) -> R<()> {
        self.handle_fixed9(length, INFO_OFFS)
    }

    fn handle_pcal(&mut self, length: u32) -> R<()> {
        self.require_ihdr()?;
        if self.mode & HAVE_IDAT != 0 {
            return self.skip_benign(length, "out of place");
        } else if self.valid & INFO_PCAL != 0 {
            return self.skip_benign(length, "duplicate");
        }
        let buffer = self.crc_read(length as usize)?;
        if self.crc_finish(0)? {
            return Ok(());
        }
        // the buffer is NUL terminated at `length`
        let len = buffer.len();
        let at = |i: usize| if i < len { buffer[i] } else { 0 };
        let mut buf = buffer.iter().position(|&b| b == 0).unwrap_or(len);
        if len - buf.min(len) <= 12 || buf >= len {
            self.chunk_benign_error("invalid");
            return Ok(());
        }
        let ty = at(buf + 9);
        let nparams = at(buf + 10);
        if (ty == 0 && nparams != 2)
            || (ty == 1 && nparams != 3)
            || (ty == 2 && nparams != 3)
            || (ty == 3 && nparams != 4)
        {
            self.chunk_benign_error("invalid parameter count");
            return Ok(());
        } else if ty >= 4 {
            self.chunk_benign_error("unrecognized equation type");
        }
        buf += 11;
        while at(buf) != 0 {
            buf += 1;
        }
        let mut params = Vec::new();
        for _ in 0..nparams {
            buf += 1;
            let start = buf;
            while buf <= len && at(buf) != 0 {
                buf += 1;
            }
            if buf > len {
                self.chunk_benign_error("invalid data");
                return Ok(());
            }
            params.push(&buffer[start.min(len)..buf.min(len)]);
        }
        if nparams == 0 {
            // png_malloc_warn(0) fails before the parameters are parsed
            self.warning("Out of memory");
            self.chunk_benign_error("out of memory");
            return Ok(());
        }
        // png_set_pCAL
        if ty > 3 {
            self.chunk_benign_error("Invalid pCAL equation type");
            return Ok(());
        }
        if params.iter().any(|p| !check_fp_string(p)) {
            self.chunk_benign_error("Invalid format for pCAL parameter");
            return Ok(());
        }
        self.valid |= INFO_PCAL;
        Ok(())
    }

    fn handle_scal(&mut self, length: u32) -> R<()> {
        self.require_ihdr()?;
        if self.mode & HAVE_IDAT != 0 {
            return self.skip_benign(length, "out of place");
        } else if self.valid & INFO_SCAL != 0 {
            return self.skip_benign(length, "duplicate");
        } else if length < 4 {
            return self.skip_benign(length, "invalid");
        }
        let buffer = self.crc_read(length as usize)?;
        if self.crc_finish(0)? {
            return Ok(());
        }
        if buffer[0] != 1 && buffer[0] != 2 {
            self.chunk_benign_error("invalid unit");
            return Ok(());
        }
        let len = buffer.len();
        let (mut i, mut state) = (1, 0);
        if !check_fp_number(buffer, &mut state, &mut i) || i >= len || {
            let b = buffer[i];
            i += 1;
            b != 0
        } {
            self.chunk_benign_error("bad width format");
        } else if !fp_is_positive(state) {
            self.chunk_benign_error("non-positive width");
        } else {
            let mut state = 0;
            if !check_fp_number(buffer, &mut state, &mut i) || i != len {
                self.chunk_benign_error("bad height format");
            } else if !fp_is_positive(state) {
                self.chunk_benign_error("non-positive height");
            } else {
                self.valid |= INFO_SCAL;
            }
        }
        Ok(())
    }

    fn handle_unknown(&mut self, length: u32) -> R<()> {
        self.crc_finish(length)?;
        if !is_ancillary(self.chunk_name) {
            return Err(self.chunk_error("unhandled critical chunk"));
        }
        Ok(())
    }

    // --- png_read_IDAT_data / png_read_finish_IDAT ---

    /// Fills `output` with inflated IDAT data, or with `None` consumes the
    /// rest of the stream (the "checking" mode after the last row).
    fn read_idat_data(&mut self, mut output: Option<&mut [u8]>) -> R<()> {
        let mut avail_out = output.as_ref().map_or(0, |o| o.len());
        let mut filled = 0;
        let mut tmpbuf = [0u8; INFLATE_BUF_SIZE];
        loop {
            if self.zin.is_empty() {
                while self.idat_size == 0 {
                    self.crc_finish(0)?;
                    self.idat_size = self.read_chunk_header()?;
                    if self.chunk_name != IDAT {
                        return Err(self.error("Not enough image data"));
                    }
                }
                let avail_in = IDAT_READ_SIZE.min(self.idat_size);
                self.zin = self.crc_read(avail_in as usize)?;
                self.idat_size -= avail_in;
            }
            let input = self.zin;
            let (data, pos, idat_size) = (self.data, self.pos, self.idat_size);
            let stream = move || idat_stream(data, pos, idat_size, input);
            let (ret, consumed, produced, msg) = match output.as_deref_mut() {
                Some(out) => {
                    let r = self.zstream.inflate(
                        input,
                        &mut out[filled..filled + avail_out],
                        FlushDecompress::None,
                        &stream,
                    );
                    filled += r.2;
                    avail_out -= r.2;
                    r
                }
                None => {
                    let r =
                        self.zstream
                            .inflate(input, &mut tmpbuf, FlushDecompress::None, &stream);
                    avail_out += r.2;
                    r
                }
            };
            let _ = produced;
            self.zin = &input[consumed..];
            if ret == Z::StreamEnd {
                self.mode |= AFTER_IDAT;
                self.zstream_ended = true;
                if !self.zin.is_empty() || self.idat_size > 0 {
                    self.chunk_benign_error("Extra compressed data");
                }
                break;
            }
            if ret != Z::Ok {
                let m = zstream_msg(ret, msg);
                if output.is_some() {
                    return Err(self.chunk_error(&m));
                }
                self.chunk_benign_error(&m);
                return Ok(());
            }
            if avail_out == 0 {
                break;
            }
        }
        if avail_out > 0 {
            if output.is_some() {
                return Err(self.error("Not enough image data"));
            }
            self.chunk_benign_error("Too much image data");
        }
        Ok(())
    }

    fn read_finish_idat(&mut self) -> R<()> {
        if !self.zstream_ended {
            self.read_idat_data(None)?;
            self.mode |= AFTER_IDAT;
            self.zstream_ended = true;
        }
        self.zin = &[];
        self.crc_finish(self.idat_size)?;
        Ok(())
    }

    // --- rows ---

    fn pixel_depth(&self) -> usize {
        usize::from(self.bit_depth) * usize::from(self.channels)
    }

    /// Reads one (filtered) row of `rowbytes` bytes and unfilters it in place
    /// against `prev` (`png_read_row` without the transformations).
    fn read_raw_row(&mut self, row: &mut [u8], prev: &[u8]) -> R<()> {
        // row[0] is the filter byte
        self.read_idat_data(Some(row))?;
        let filter = row[0];
        if filter > 0 {
            if filter >= 5 {
                return Err(self.error("bad adaptive filter value"));
            }
            unfilter(
                filter,
                (self.pixel_depth() + 7) >> 3,
                &mut row[1..],
                &prev[1..],
            );
        }
        Ok(())
    }

    fn out_channels(&self) -> usize {
        let trns = self.num_trans != 0;
        match self.color_type {
            COLOR_TYPE_PALETTE | COLOR_TYPE_RGB => 3 + usize::from(trns),
            COLOR_TYPE_GRAY => 1 + usize::from(trns),
            COLOR_TYPE_GRAY_ALPHA => 2,
            _ => 4,
        }
    }

    /// The read transformations the loader requests (palette and gray
    /// expansion, tRNS to alpha, strip 16 to 8) applied to `n` raw pixels.
    fn transform_row(&self, raw: &[u8], n: usize, out: &mut [u8]) {
        let bd = usize::from(self.bit_depth);
        let sample = |i: usize| -> u32 {
            match bd {
                1 | 2 | 4 => {
                    let per_byte = 8 / bd;
                    let shift = 8 - bd * (i % per_byte + 1);
                    u32::from(raw[i / per_byte] >> shift) & ((1 << bd) - 1)
                }
                8 => u32::from(raw[i]),
                _ => u32::from(get_u16(&raw[i * 2..])),
            }
        };
        let trns = self.num_trans != 0;
        match self.color_type {
            COLOR_TYPE_PALETTE => {
                let oc = 3 + usize::from(trns);
                for (i, o) in out.chunks_exact_mut(oc).take(n).enumerate() {
                    let idx = sample(i) as usize;
                    o[..3].copy_from_slice(&self.palette[idx]);
                    if trns {
                        o[3] = if idx >= usize::from(self.num_trans) {
                            255
                        } else {
                            self.trans_alpha[idx]
                        };
                    }
                }
            }
            COLOR_TYPE_GRAY => {
                let (scale, mask) = match bd {
                    1 => (0xff, 0x01),
                    2 => (0x55, 0x03),
                    4 => (0x11, 0x0f),
                    _ => (1, 0xffff),
                };
                let oc = 1 + usize::from(trns);
                for (i, o) in out.chunks_exact_mut(oc).take(n).enumerate() {
                    let s = sample(i);
                    if bd == 16 {
                        o[0] = (s >> 8) as u8;
                        if trns {
                            o[1] = if s == u32::from(self.trans_gray) {
                                0
                            } else {
                                255
                            };
                        }
                    } else {
                        let v = s * scale;
                        o[0] = v as u8;
                        if trns {
                            let key = ((u32::from(self.trans_gray) & mask) * scale) & 0xff;
                            o[1] = if v == key { 0 } else { 255 };
                        }
                    }
                }
            }
            COLOR_TYPE_RGB => {
                let oc = 3 + usize::from(trns);
                let step = if bd == 16 { 6 } else { 3 };
                for (p, o) in raw.chunks_exact(step).zip(out.chunks_exact_mut(oc)).take(n) {
                    if bd == 16 {
                        let c = [get_u16(&p[0..]), get_u16(&p[2..]), get_u16(&p[4..])];
                        for k in 0..3 {
                            o[k] = (c[k] >> 8) as u8;
                        }
                        if trns {
                            o[3] = if c == self.trans_rgb { 0 } else { 255 };
                        }
                    } else {
                        o[..3].copy_from_slice(p);
                        if trns {
                            let key = self.trans_rgb.map(|c| (c & 0xff) as u8);
                            o[3] = if p == key { 0 } else { 255 };
                        }
                    }
                }
            }
            _ => {
                // gray+alpha and RGBA: only strip 16
                let oc = usize::from(self.channels);
                if bd == 16 {
                    for (o, s) in out[..n * oc].iter_mut().zip(raw.chunks_exact(2)) {
                        *o = s[0];
                    }
                } else {
                    out[..n * oc].copy_from_slice(&raw[..n * oc]);
                }
            }
        }
    }

    // --- CImageLoader::LoadPng after the signature check ---

    fn decode(&mut self) -> R<Decoded> {
        self.read_info()?;

        let incompatible = self.pnglite_incompatibility();
        let (width, height) = (self.width as usize, self.height as usize);
        if width == 0 || height == 0 {
            log::error!(target: "png", "image has width ({width}) or height ({height}) of 0.");
            return Err(Fatal);
        }

        // png_read_update_info: the zstream is claimed for IDAT here.
        self.zstream = ZStream::claim();
        let out_channels = self.out_channels();
        let format = match out_channels {
            1 => ImageFormat::R,
            2 => ImageFormat::Ra,
            3 => ImageFormat::Rgb,
            _ => ImageFormat::Rgba,
        };
        let out_row = width * out_channels;
        let mut data = Vec::new();
        if data.try_reserve_exact(out_row * height).is_err() {
            return Err(self.error("Out of memory"));
        }

        // png_read_image
        let pixel_depth = self.pixel_depth();
        if self.interlaced == 0 {
            let row_len = rowbytes(pixel_depth, width) + 1;
            let mut row = vec![0u8; row_len];
            let mut prev = vec![0u8; row_len];
            let mut out = vec![0u8; out_row];
            for _ in 0..height {
                self.read_raw_row(&mut row, &prev)?;
                std::mem::swap(&mut row, &mut prev);
                self.transform_row(&prev[1..], width, &mut out);
                data.extend_from_slice(&out);
            }
        } else {
            self.warning("Interlace handling should be turned on when using png_read_image");
            data.resize(out_row * height, 0);
            for pass in 0..7 {
                let iwidth = (width + PASS_INC[pass] - 1 - PASS_START[pass]) / PASS_INC[pass];
                if iwidth == 0 {
                    continue;
                }
                let row_len = rowbytes(pixel_depth, iwidth) + 1;
                let mut row = vec![0u8; row_len];
                let mut prev = vec![0u8; row_len];
                let mut out = vec![0u8; iwidth * out_channels];
                for y in (PASS_YSTART[pass]..height).step_by(PASS_YINC[pass]) {
                    self.read_raw_row(&mut row, &prev)?;
                    std::mem::swap(&mut row, &mut prev);
                    self.transform_row(&prev[1..], iwidth, &mut out);
                    for (i, px) in out.chunks_exact(out_channels).enumerate() {
                        let x = PASS_START[pass] + i * PASS_INC[pass];
                        let d = (y * width + x) * out_channels;
                        data[d..d + out_channels].copy_from_slice(px);
                    }
                }
            }
        }
        self.read_finish_idat()?;

        Ok(Decoded {
            image: ImageInfo {
                width,
                height,
                format,
                data,
            },
            pnglite_incompatible: incompatible,
        })
    }

    fn pnglite_incompatibility(&self) -> i32 {
        let mut result = 0;
        if !matches!(
            self.color_type,
            COLOR_TYPE_GRAY | COLOR_TYPE_RGB | COLOR_TYPE_RGB_ALPHA | COLOR_TYPE_GRAY_ALPHA
        ) {
            log::debug!(target: "png", "color type {} unsupported by pnglite", self.color_type);
            result |= super::PNGLITE_COLOR_TYPE;
        }
        if !matches!(self.bit_depth, 8 | 16) {
            log::debug!(target: "png", "bit depth {} unsupported by pnglite", self.bit_depth);
            result |= super::PNGLITE_BIT_DEPTH;
        }
        if self.interlaced != 0 {
            log::debug!(target: "png", "interlace type {} unsupported by pnglite", self.interlaced);
            result |= super::PNGLITE_INTERLACE_TYPE;
        }
        if self.compression_type != 0 {
            log::debug!(target: "png", "non-default compression type unsupported by pnglite");
            result |= super::PNGLITE_COMPRESSION_TYPE;
        }
        if self.filter_type != 0 {
            log::debug!(target: "png", "non-default filter type unsupported by pnglite");
            result |= super::PNGLITE_FILTER_TYPE;
        }
        result
    }
}

/// `png_inflate` with `finish` set, input given at once: inflates `input`
/// into `output` (or a discarded 1024-byte buffer) up to `limit` bytes.
/// Returns the code, the input consumed, the output produced and zlib's
/// message.
fn png_inflate(
    z: &mut ZStream,
    input: &[u8],
    mut output: Option<&mut [u8]>,
    limit: usize,
) -> (Z, usize, usize, Option<String>) {
    let mut local = [0u8; INFLATE_BUF_SIZE];
    let (mut consumed, mut produced) = (0, 0);
    loop {
        let remaining = limit - produced;
        let avail = match output {
            None => remaining.min(INFLATE_BUF_SIZE),
            Some(_) => remaining,
        };
        let flush = if remaining - avail > 0 {
            FlushDecompress::None
        } else {
            FlushDecompress::Finish
        };
        let out: &mut [u8] = match output.as_deref_mut() {
            Some(o) => &mut o[produced..produced + avail],
            None => &mut local[..avail],
        };
        let (ret, c, p, msg) = z.inflate(&input[consumed..], out, flush, &|| input.to_vec());
        consumed += c;
        produced += p;
        if ret != Z::Ok {
            return (ret, consumed, produced, msg);
        }
    }
}

/// The compressed IDAT stream from the current position on: the unconsumed
/// input, the rest of the current chunk and the IDAT chunks that follow it.
fn idat_stream(data: &[u8], pos: usize, idat_size: u32, input: &[u8]) -> Vec<u8> {
    let mut v = input.to_vec();
    let end = (pos + idat_size as usize).min(data.len());
    v.extend_from_slice(&data[pos..end]);
    let mut p = end + 4;
    while p + 8 <= data.len() && &data[p + 4..p + 8] == b"IDAT" {
        let len = get_u32(&data[p..]) as usize;
        let start = p + 8;
        v.extend_from_slice(&data[start..(start + len).min(data.len())]);
        p = start + len + 4;
    }
    v
}

/// zlib's `adler32` of `data`.
fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += u32::from(x);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// `png_read_filter_row` for filter types 1..=4.
fn unfilter(filter: u8, bpp: usize, row: &mut [u8], prev: &[u8]) {
    let n = row.len();
    match filter {
        1 => {
            for i in bpp..n {
                row[i] = row[i].wrapping_add(row[i - bpp]);
            }
        }
        2 => {
            for i in 0..n {
                row[i] = row[i].wrapping_add(prev[i]);
            }
        }
        3 => {
            for i in 0..n {
                let left = if i >= bpp { u16::from(row[i - bpp]) } else { 0 };
                row[i] = row[i].wrapping_add(((left + u16::from(prev[i])) / 2) as u8);
            }
        }
        _ => {
            for i in 0..n {
                let a = if i >= bpp { i32::from(row[i - bpp]) } else { 0 };
                let b = i32::from(prev[i]);
                let c = if i >= bpp {
                    i32::from(prev[i - bpp])
                } else {
                    0
                };
                let p = b - c;
                let pc = a - c;
                let pa = p.abs();
                let pb = pc.abs();
                let pc = (p + pc).abs();
                let pred = if pa <= pb && pa <= pc {
                    a
                } else if pb <= pc {
                    b
                } else {
                    c
                };
                row[i] = row[i].wrapping_add(pred as u8);
            }
        }
    }
}

/// `CImageLoader::LoadPng(CByteBufferReader &, ...)`.
pub(crate) fn load(data: &[u8], context_name: &str) -> Option<Decoded> {
    const SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    if data.len() < 8 || data[..8] != SIGNATURE {
        log::error!(target: "png", "file is not a valid PNG file (signature mismatch).");
        return None;
    }
    let mut reader = Reader::new(data, context_name);
    reader.pos = 8;
    reader.decode().ok()
}
