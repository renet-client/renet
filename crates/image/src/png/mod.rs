//! `CImageLoader` (`engine/gfx/image_loader.{h,cpp}`): PNG loading and saving
//! with the behaviour of the original's libpng 1.6 usage.

mod deflate;
mod read;
mod window_check;
mod write;

use std::io::{Read, Write};

use crate::image::{ImageFormat, ImageInfo};

/// `PngliteIncompatible` bit: color type other than gray, RGB, gray+alpha, RGBA.
pub const PNGLITE_COLOR_TYPE: i32 = 1 << 0;
/// `PngliteIncompatible` bit: bit depth other than 8 or 16.
pub const PNGLITE_BIT_DEPTH: i32 = 1 << 1;
/// `PngliteIncompatible` bit: interlaced image.
pub const PNGLITE_INTERLACE_TYPE: i32 = 1 << 2;
/// `PngliteIncompatible` bit: non-default compression type (never set: libpng rejects those).
pub const PNGLITE_COMPRESSION_TYPE: i32 = 1 << 3;
/// `PngliteIncompatible` bit: non-default filter type (never set: libpng rejects those).
pub const PNGLITE_FILTER_TYPE: i32 = 1 << 4;

/// A successfully loaded PNG.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedPng {
    pub image: ImageInfo,
    /// The `PNGLITE_*` bits describing why the old pnglite loader could not
    /// have read this file (0 if it could).
    pub pnglite_incompatible: i32,
}

/// Why a PNG could not be loaded or saved. The reasons themselves have been
/// logged (target `png`) exactly like the original does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PngError;

impl std::fmt::Display for PngError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PNG could not be processed (see log)")
    }
}

impl std::error::Error for PngError {}

/// Decodes a PNG from memory (`LoadPng(CByteBufferReader &, pContextName, ...)`).
///
/// 16-bit samples are reduced to their high byte, palettes and gray images
/// of less than 8 bits are expanded, tRNS becomes an alpha channel, Adam7 is
/// deinterlaced. The result is `R`, `RA`, `RGB` or `RGBA`.
/// `context_name` only appears in log messages.
pub fn load_png(data: &[u8], context_name: &str) -> Result<LoadedPng, PngError> {
    read::load(data, context_name)
        .map(|d| LoadedPng {
            image: d.image,
            pnglite_incompatible: d.pnglite_incompatible,
        })
        .ok_or(PngError)
}

/// Loads a PNG file that the caller opened (`LoadPng(IOHANDLE, pFilename, ...)`);
/// `None` stands for a file that could not be opened. Unlike [`load_png`],
/// only RGB and RGBA images are accepted.
pub fn load_png_file(file: Option<impl Read>, filename: &str) -> Result<LoadedPng, PngError> {
    let Some(mut file) = file else {
        log::error!(target: "png", "failed to open file for reading. filename='{filename}'");
        return Err(PngError);
    };
    // io_read_all refuses files larger than 1 GiB
    const MAX_FILE_SIZE: u64 = 1024 * 1024 * 1024;
    let mut data = Vec::new();
    let read = (&mut file).take(MAX_FILE_SIZE + 1).read_to_end(&mut data);
    if read.is_err() || data.len() as u64 > MAX_FILE_SIZE {
        log::error!(target: "png", "failed to read file. filename='{filename}'");
        return Err(PngError);
    }
    let Ok(loaded) = load_png(&data, filename) else {
        log::error!(target: "png", "failed to load image from file. filename='{filename}'");
        return Err(PngError);
    };
    if !matches!(loaded.image.format, ImageFormat::Rgb | ImageFormat::Rgba) {
        log::error!(target: "png", "image has unsupported format. filename='{filename}' format='{}'", loaded.image.format_name());
        return Err(PngError);
    }
    Ok(loaded)
}

/// Encodes an image as PNG (`SavePng(CByteBufferWriter &, Image)`).
///
/// The bytes are those libpng 1.6.43 with zlib 1.3 writes for the original:
/// adaptive row filters, deflate level 6 with `Z_FILTERED`, 8192-byte IDAT
/// chunks, no ancillary chunks.
///
/// # Panics
/// For images libpng refuses (width or height 0 or above 1000000), which
/// abort the original.
pub fn save_png(image: &ImageInfo) -> Vec<u8> {
    write::save(image)
}

/// Writes an image as PNG to a file the caller opened
/// (`SavePng(IOHANDLE, pFilename, Image)`); `None` stands for a file that
/// could not be opened.
pub fn save_png_file(
    file: Option<impl Write>,
    filename: &str,
    image: &ImageInfo,
) -> Result<(), PngError> {
    let Some(mut file) = file else {
        log::error!(target: "png", "failed to open file for writing. filename='{filename}'");
        return Err(PngError);
    };
    let data = save_png(image);
    if file.write_all(&data).is_err() {
        log::error!(target: "png", "failed to write PNG data to file. filename='{filename}'");
        return Err(PngError);
    }
    Ok(())
}
