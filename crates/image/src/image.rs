//! `CImageInfo` (`engine/image.h`, `engine/gfx/image.cpp`).

use crate::color::{ColorRgba, round_to_int};

/// Pixel layout of image data (`CImageInfo::EImageFormat`).
///
/// The discriminants are the C++ enum values. `FORMAT_UNDEFINED` has no
/// variant: an image without a format is an image that does not exist, so it
/// is represented by the absence of an [`ImageInfo`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum ImageFormat {
    Rgb = 0,
    Rgba = 1,
    R = 2,
    Ra = 3,
}

impl ImageFormat {
    /// Bytes per pixel (`CImageInfo::PixelSize`).
    pub const fn pixel_size(self) -> usize {
        match self {
            Self::Rgb => 3,
            Self::Rgba => 4,
            Self::R => 1,
            Self::Ra => 2,
        }
    }

    /// Readable name (`CImageInfo::FormatName`).
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rgb => "RGB",
            Self::Rgba => "RGBA",
            Self::R => "R",
            Self::Ra => "RA",
        }
    }
}

/// An image in main memory (`CImageInfo`).
///
/// `data` holds `width * height * format.pixel_size()` bytes, rows top to
/// bottom without padding. `Clone` is `DeepCopy`, `==` is `DataEquals`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageInfo {
    pub width: usize,
    pub height: usize,
    pub format: ImageFormat,
    pub data: Vec<u8>,
}

impl ImageInfo {
    /// A zero-filled image (`AllocateFillZero`; `Allocate` leaves the C++
    /// buffer uninitialized, which no caller may observe).
    pub fn new(width: usize, height: usize, format: ImageFormat) -> Self {
        let data = vec![0; width * height * format.pixel_size()];
        Self {
            width,
            height,
            format,
            data,
        }
    }

    /// Bytes per pixel of this image (`PixelSize()`).
    pub fn pixel_size(&self) -> usize {
        self.format.pixel_size()
    }

    /// Name of this image's format (`FormatName()`).
    pub fn format_name(&self) -> &'static str {
        self.format.name()
    }

    /// Expected size of the data (`DataSize()`).
    pub fn data_size(&self) -> usize {
        self.width * self.height * self.pixel_size()
    }

    /// Color of the pixel at `(x, y)` as normalized RGBA (`PixelColor`).
    ///
    /// # Panics
    /// If the pixel is outside the image data (undefined behaviour in C++).
    pub fn pixel_color(&self, x: usize, y: usize) -> ColorRgba {
        let start = (x + self.width * y) * self.pixel_size();
        let d = &self.data;
        match self.format {
            ImageFormat::R => ColorRgba::new(1.0, 1.0, 1.0, f32::from(d[start]) / 255.0),
            ImageFormat::Ra => {
                let v = f32::from(d[start]) / 255.0;
                ColorRgba::new(v, v, v, f32::from(d[start + 1]) / 255.0)
            }
            ImageFormat::Rgb | ImageFormat::Rgba => ColorRgba::new(
                f32::from(d[start]) / 255.0,
                f32::from(d[start + 1]) / 255.0,
                f32::from(d[start + 2]) / 255.0,
                if self.format == ImageFormat::Rgba {
                    f32::from(d[start + 3]) / 255.0
                } else {
                    1.0
                },
            ),
        }
    }

    /// Writes a normalized RGBA color to the pixel at `(x, y)`
    /// (`SetPixelColor`). Each channel is `round_to_int(v * 255)` truncated to
    /// a byte, so out-of-range colors wrap exactly as in the original.
    ///
    /// # Panics
    /// If the pixel is outside the image data.
    pub fn set_pixel_color(&mut self, x: usize, y: usize, color: ColorRgba) {
        let start = (x + self.width * y) * self.pixel_size();
        let byte = |v: f32| round_to_int(v * 255.0) as u8;
        let d = &mut self.data;
        match self.format {
            ImageFormat::R => d[start] = byte(color.a),
            ImageFormat::Ra => {
                d[start] = byte((color.r + color.g + color.b) / 3.0);
                d[start + 1] = byte(color.a);
            }
            ImageFormat::Rgb | ImageFormat::Rgba => {
                d[start] = byte(color.r);
                d[start + 1] = byte(color.g);
                d[start + 2] = byte(color.b);
                if self.format == ImageFormat::Rgba {
                    d[start + 3] = byte(color.a);
                }
            }
        }
    }

    /// Copies a `width` x `height` rectangle at `(src_x, src_y)` of `src` to
    /// `(dest_x, dest_y)` of this image (`CopyRectFrom`). Like the original,
    /// the pixel size of `src` is used for both images.
    ///
    /// # Panics
    /// If a row of the rectangle is outside either image's data.
    #[allow(clippy::too_many_arguments)]
    pub fn copy_rect_from(
        &mut self,
        src: &ImageInfo,
        src_x: usize,
        src_y: usize,
        width: usize,
        height: usize,
        dest_x: usize,
        dest_y: usize,
    ) {
        let pixel_size = src.pixel_size();
        let copy_size = width * pixel_size;
        for y in 0..height {
            let src_offset = ((src_y + y) * src.width + src_x) * pixel_size;
            let dest_offset = ((dest_y + y) * self.width + dest_x) * pixel_size;
            self.data[dest_offset..dest_offset + copy_size]
                .copy_from_slice(&src.data[src_offset..src_offset + copy_size]);
        }
    }
}
