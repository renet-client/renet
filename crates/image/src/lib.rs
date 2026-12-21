//! Port of DDNet's image layer:
//!
//! - [`ImageInfo`] and [`ImageFormat`]: `CImageInfo` from `engine/image.h`
//!   (`engine/gfx/image.cpp`),
//! - [`manipulation`](crate::manipulation): `engine/gfx/image_manipulation.{h,cpp}`,
//! - [`png`](crate::png): `CImageLoader` from `engine/gfx/image_loader.{h,cpp}`,
//!   including the libpng 1.6 behaviour the original relies on (accepted and
//!   rejected files, warnings, the exact bytes written by `SavePng`).
//!
//! See `docs/porting/image.md` for the item correspondence and the parity
//! evidence.

mod color;
mod image;
pub mod manipulation;
pub mod png;

pub use color::ColorRgba;
pub use image::{ImageFormat, ImageInfo};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_roundtrip_all_formats() {
        for format in [
            ImageFormat::Rgb,
            ImageFormat::Rgba,
            ImageFormat::R,
            ImageFormat::Ra,
        ] {
            let mut img = ImageInfo::new(7, 5, format);
            for (i, b) in img.data.iter_mut().enumerate() {
                *b = (i * 37 % 251) as u8;
            }
            let png = png::save_png(&img);
            assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
            let loaded = png::load_png(&png, "test").unwrap();
            assert_eq!(loaded.image, img);
            assert_eq!(loaded.pnglite_incompatible, 0);
        }
    }

    #[test]
    fn rejects_garbage() {
        assert!(png::load_png(b"not a png", "test").is_err());
        assert!(png::load_png(b"\x89PNG\r\n\x1a\n", "test").is_err());
    }

    #[test]
    fn pixel_access() {
        let mut img = ImageInfo::new(2, 2, ImageFormat::Ra);
        img.set_pixel_color(1, 1, ColorRgba::new(1.0, 0.5, 0.0, 0.25));
        assert_eq!(&img.data[6..8], &[128, 64]);
        let c = img.pixel_color(1, 1);
        assert_eq!((c.r, c.a), (128.0 / 255.0, 64.0 / 255.0));
        assert_eq!(manipulation::highest_bit(1000), 512);
        assert_eq!(manipulation::highest_bit(0), 0);
    }
}
