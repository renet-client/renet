//! `CImageLoader::SavePng`: the PNG libpng 1.6.43 writes for an 8-bit,
//! non-interlaced image with default settings (adaptive filtering, zlib
//! level 6 with `Z_FILTERED`, a window reduced to the image size, 8192-byte
//! IDAT chunks, the CMF header optimisation).

use super::deflate::{Deflater, Flush};
use crate::image::{ImageFormat, ImageInfo};

const FILTER_NONE: u32 = 0x08;
const FILTER_SUB: u32 = 0x10;
const FILTER_UP: u32 = 0x20;
const FILTER_AVG: u32 = 0x40;
const FILTER_PAETH: u32 = 0x80;
const ALL_FILTERS: u32 = FILTER_NONE | FILTER_SUB | FILTER_UP | FILTER_AVG | FILTER_PAETH;
const ZBUF_SIZE: usize = 8192;
const USER_WIDTH_MAX: usize = 1_000_000;
const USER_HEIGHT_MAX: usize = 1_000_000;

fn write_chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(name);
    out.extend_from_slice(data);
    let mut crc = crc32fast::Hasher::new();
    crc.update(name);
    crc.update(data);
    out.extend_from_slice(&crc.finalize().to_be_bytes());
}

fn cost(v: u8) -> usize {
    if v < 128 {
        usize::from(v)
    } else {
        256 - usize::from(v)
    }
}

/// `png_write_find_filter`: the filtered row (filter byte first) with the
/// smallest sum of absolute values, ties going to the earlier filter.
fn find_filter(filters: u32, bpp: usize, row: &[u8], prev: &[u8], out: &mut Vec<u8>) {
    let n = row.len();
    let mut best: Option<(u8, Vec<u8>)> = None;
    let mut mins = usize::MAX - 256;
    if filters & FILTER_NONE != 0 && filters != FILTER_NONE {
        mins = row.iter().map(|&v| cost(v)).sum();
    }
    type Filter<'a> = &'a dyn Fn(usize) -> u8;
    let candidates: [(u32, u8, Filter); 4] = [
        (FILTER_SUB, 1, &|i| {
            if i < bpp {
                row[i]
            } else {
                row[i].wrapping_sub(row[i - bpp])
            }
        }),
        (FILTER_UP, 2, &|i| row[i].wrapping_sub(prev[i])),
        (FILTER_AVG, 3, &|i| {
            let left = if i < bpp { 0 } else { u16::from(row[i - bpp]) };
            row[i].wrapping_sub(((u16::from(prev[i]) + left) / 2) as u8)
        }),
        (FILTER_PAETH, 4, &|i| {
            if i < bpp {
                return row[i].wrapping_sub(prev[i]);
            }
            let (a, b, c) = (
                i32::from(row[i - bpp]),
                i32::from(prev[i]),
                i32::from(prev[i - bpp]),
            );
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
            row[i].wrapping_sub(pred as u8)
        }),
    ];
    for (flag, value, f) in candidates {
        if filters == flag {
            best = Some((value, (0..n).map(f).collect()));
        } else if filters & flag != 0 {
            // the running sum stops once it exceeds the best so far, which
            // never changes the choice
            let filtered: Vec<u8> = (0..n).map(f).collect();
            let sum: usize = filtered.iter().map(|&v| cost(v)).sum();
            if sum < mins {
                mins = sum;
                best = Some((value, filtered));
            }
        }
    }
    match best {
        Some((value, filtered)) => {
            out.push(value);
            out.extend_from_slice(&filtered);
        }
        None => {
            out.push(0);
            out.extend_from_slice(row);
        }
    }
}

/// `optimize_cmf`: lowers CINFO in the zlib header to fit small images.
fn optimize_cmf(data: &mut [u8], data_size: u64) {
    if data_size > 16384 {
        return;
    }
    let mut z_cmf = u32::from(data[0]);
    if z_cmf & 0x0f == 8 && z_cmf & 0xf0 <= 0x70 {
        let mut z_cinfo = z_cmf >> 4;
        let mut half_z_window_size = 1u64 << (z_cinfo + 7);
        if data_size <= half_z_window_size {
            loop {
                half_z_window_size >>= 1;
                z_cinfo -= 1;
                if !(z_cinfo > 0 && data_size <= half_z_window_size) {
                    break;
                }
            }
            z_cmf = (z_cmf & 0x0f) | (z_cinfo << 4);
            data[0] = z_cmf as u8;
            let mut tmp = u32::from(data[1]) & 0xe0;
            tmp += 0x1f - ((z_cmf << 8) + tmp) % 0x1f;
            data[1] = tmp as u8;
        }
    }
}

/// The PNG bytes `SavePng` produces for `image`.
///
/// # Panics
/// Where libpng's error handler aborts the original: a width or height of 0
/// or above 1000000, or image data shorter than `data_size()`.
pub(crate) fn save(image: &ImageInfo) -> Vec<u8> {
    let (width, height) = (image.width, image.height);
    assert!(
        width > 0 && width <= USER_WIDTH_MAX,
        "Invalid image width in IHDR"
    );
    assert!(
        height > 0 && height <= USER_HEIGHT_MAX,
        "Invalid image height in IHDR"
    );
    let color_type = match image.format {
        ImageFormat::R => 0,
        ImageFormat::Ra => 4,
        ImageFormat::Rgb => 2,
        ImageFormat::Rgba => 6,
    };
    let bpp = image.pixel_size();
    let rowbytes = width * bpp;

    let mut out = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&(width as u32).to_be_bytes());
    ihdr[4..8].copy_from_slice(&(height as u32).to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = color_type;
    write_chunk(&mut out, b"IHDR", &ihdr);

    // png_write_start_row
    let mut filters = ALL_FILTERS;
    if height == 1 {
        filters &= !(FILTER_UP | FILTER_AVG | FILTER_PAETH);
    }
    if width == 1 {
        filters &= !(FILTER_SUB | FILTER_AVG | FILTER_PAETH);
    }

    // png_image_size and png_deflate_claim
    let data_size: u64 = if rowbytes < 32768 && height < 32768 {
        (rowbytes as u64 + 1) * height as u64
    } else {
        0xffff_ffff
    };
    let mut window_bits = 15;
    if data_size <= 16384 {
        let mut half_window_size = 1u64 << (window_bits - 1);
        while data_size + 262 <= half_window_size {
            half_window_size >>= 1;
            window_bits -= 1;
        }
    }
    let mut z = Deflater::new(window_bits, filters != FILTER_NONE);

    let zero_row = vec![0u8; rowbytes];
    let mut filtered = Vec::with_capacity(rowbytes + 1);
    for y in 0..height {
        let row = &image.data[y * rowbytes..(y + 1) * rowbytes];
        let prev = if y == 0 {
            &zero_row[..]
        } else {
            &image.data[(y - 1) * rowbytes..y * rowbytes]
        };
        filtered.clear();
        find_filter(filters, bpp, row, prev, &mut filtered);
        z.deflate(&filtered, Flush::None);
    }
    z.deflate(&[], Flush::Finish);

    let mut idat = std::mem::take(&mut z.out);
    optimize_cmf(&mut idat, data_size);
    for chunk in idat.chunks(ZBUF_SIZE) {
        write_chunk(&mut out, b"IDAT", chunk);
    }
    write_chunk(&mut out, b"IEND", &[]);
    out
}
