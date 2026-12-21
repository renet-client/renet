//! Port of `engine/gfx/image_manipulation.{h,cpp}`.
//!
//! The arithmetic (float evaluation order, truncating casts, clamping) is
//! kept exactly; the differential tests in `crates/image-parity` compare the
//! output bytes with the C++.

use crate::color::{hsl_lightness, hsl_to_rgb, round_truncate};
use crate::image::{ImageFormat, ImageInfo};

/// Writes `source` as RGBA into `dest` (`ConvertToRgba(pDest, Image)`).
///
/// Returns `true` if `source` already was RGBA (the data is copied as is) and
/// `false` if it was converted.
///
/// # Panics
/// If `dest` is shorter than `width * height * 4`.
pub fn convert_to_rgba_into(dest: &mut [u8], source: &ImageInfo) -> bool {
    if source.format == ImageFormat::Rgba {
        let size = source.data_size();
        dest[..size].copy_from_slice(&source.data[..size]);
        return true;
    }
    let src_channels = source.pixel_size();
    let pixels = source.width * source.height;
    let src = &source.data[..pixels * src_channels];
    for (d, s) in dest[..pixels * 4]
        .chunks_exact_mut(4)
        .zip(src.chunks_exact(src_channels))
    {
        match source.format {
            ImageFormat::Rgb => {
                d[..3].copy_from_slice(s);
                d[3] = 255;
            }
            ImageFormat::Ra => d.copy_from_slice(&[s[0], s[0], s[0], s[1]]),
            ImageFormat::R => d.copy_from_slice(&[255, 255, 255, s[0]]),
            ImageFormat::Rgba => unreachable!(),
        }
    }
    false
}

/// Returns `source` converted to a new RGBA buffer (`ConvertToRgbaAlloc`),
/// together with `true` if no conversion was needed.
pub fn convert_to_rgba_alloc(source: &ImageInfo) -> (Vec<u8>, bool) {
    let mut dest = vec![0; source.width * source.height * ImageFormat::Rgba.pixel_size()];
    let already_rgba = convert_to_rgba_into(&mut dest, source);
    (dest, already_rgba)
}

/// Replaces the image data with RGBA data unless it already is RGBA
/// (`ConvertToRgba(Image)`). Returns `true` if it already was RGBA.
pub fn convert_to_rgba(image: &mut ImageInfo) -> bool {
    if image.format == ImageFormat::Rgba {
        return true;
    }
    let (data, _) = convert_to_rgba_alloc(image);
    image.data = data;
    image.format = ImageFormat::Rgba;
    false
}

fn grayscale_pixel(data: &mut [u8], pixel_index: usize, step: usize) {
    let p = &mut data[pixel_index * step..pixel_index * step + 3];
    let (r, g, b) = (f32::from(p[0]), f32::from(p[1]), f32::from(p[2]));
    let luma = float_to_byte(0.2126f32 * r + 0.7152f32 * g + 0.0722f32 * b);
    p.fill(luma);
}

/// Replaces the color channels of every pixel by its luma, keeping the
/// format (`ConvertToGrayscale`). `R` and `RA` images are left unchanged.
pub fn convert_to_grayscale(image: &mut ImageInfo) {
    if matches!(image.format, ImageFormat::R | ImageFormat::Ra) {
        return;
    }
    let step = image.pixel_size();
    for pixel_index in 0..image.width * image.height {
        grayscale_pixel(&mut image.data, pixel_index, step);
    }
}

/// [`convert_to_grayscale`] restricted to a rectangle
/// (`ConvertToGrayscaleRect`).
///
/// # Panics
/// If the rectangle reaches past the image data.
pub fn convert_to_grayscale_rect(
    image: &mut ImageInfo,
    start_x: usize,
    start_y: usize,
    width: usize,
    height: usize,
) {
    if matches!(image.format, ImageFormat::R | ImageFormat::Ra) {
        return;
    }
    let step = image.pixel_size();
    for y in start_y..start_y + height {
        for x in start_x..start_x + width {
            grayscale_pixel(&mut image.data, y * image.width + x, step);
        }
    }
}

/// Recolors a rectangle: every pixel keeps its HSL lightness and gets the
/// given hue and saturation (`ColorizeWithHueRect`).
///
/// # Panics
/// Where the original asserts: `hue` or `sat` outside `0.0..=1.0`, a format
/// other than RGB/RGBA, or a rectangle outside the image.
#[allow(clippy::too_many_arguments)]
pub fn colorize_with_hue_rect(
    image: &mut ImageInfo,
    hue: f32,
    sat: f32,
    start_x: usize,
    start_y: usize,
    width: usize,
    height: usize,
) {
    assert!((0.0..=1.0).contains(&hue), "Invalid hue");
    assert!((0.0..=1.0).contains(&sat), "Invalid saturation");
    assert!(
        matches!(image.format, ImageFormat::Rgb | ImageFormat::Rgba),
        "Invalid image format"
    );
    assert!(
        start_x + width <= image.width && start_y + height <= image.height,
        "Image rect is out of range"
    );

    let step = image.pixel_size();
    for y in start_y..start_y + height {
        for x in start_x..start_x + width {
            let i = (y * image.width + x) * step;
            let p = &mut image.data[i..i + 3];
            let l = hsl_lightness(
                f32::from(p[0]) / 255.0,
                f32::from(p[1]) / 255.0,
                f32::from(p[2]) / 255.0,
            );
            let (r, g, b) = hsl_to_rgb(hue, sat, l);
            p[0] = float_to_byte(r * 255.0);
            p[1] = float_to_byte(g * 255.0);
            p[2] = float_to_byte(b * 255.0);
        }
    }
}

const DILATE_BPP: usize = 4; // RGBA assumed
const DILATE_ALPHA_THRESHOLD: u8 = 10;

fn dilate(w: usize, h: usize, src: &[u8], dest: &mut [u8]) {
    // up, left, right, down
    const DIRS: [(isize, isize); 4] = [(0, -1), (-1, 0), (1, 0), (0, 1)];
    let (wi, hi) = (w as isize, h as isize);
    let mut m = 0;
    for y in 0..hi {
        for x in 0..wi {
            dest[m..m + DILATE_BPP].copy_from_slice(&src[m..m + DILATE_BPP]);
            if src[m + DILATE_BPP - 1] <= DILATE_ALPHA_THRESHOLD {
                // The original sums and counts opaque neighbours but stops at
                // the first one, so this takes the first opaque neighbour.
                let neighbour = DIRS.iter().find_map(|&(dx, dy)| {
                    let cx = (x + dx).clamp(0, wi - 1) as usize;
                    let cy = (y + dy).clamp(0, hi - 1) as usize;
                    let i = cy * w * DILATE_BPP + cx * DILATE_BPP;
                    (src[i + DILATE_BPP - 1] > DILATE_ALPHA_THRESHOLD).then_some(i)
                });
                if let Some(i) = neighbour {
                    dest[m..m + DILATE_BPP - 1].copy_from_slice(&src[i..i + DILATE_BPP - 1]);
                    dest[m + DILATE_BPP - 1] = 255;
                }
            }
            m += DILATE_BPP;
        }
    }
}

/// Dilates a whole RGBA buffer of `w` x `h` pixels (`DilateImage(pBuff, w, h)`).
pub fn dilate_image_buffer(image: &mut [u8], w: usize, h: usize) {
    dilate_image_sub(image, w, h, 0, 0, w, h);
}

/// Dilates an RGBA image (`DilateImage(Image)`).
///
/// # Panics
/// If the image is not RGBA (an assertion in the original).
pub fn dilate_image(image: &mut ImageInfo) {
    assert!(
        image.format == ImageFormat::Rgba,
        "Dilate requires RGBA format"
    );
    let (w, h) = (image.width, image.height);
    dilate_image_buffer(&mut image.data, w, h);
}

/// Dilates the `sub_width` x `sub_height` rectangle at `(x, y)` of an RGBA
/// buffer `w` pixels wide (`DilateImageSub`): transparent pixels take the
/// color of an opaque neighbour, repeated 11 times; afterwards only fully
/// transparent pixels (alpha 0) get the new color, alpha is kept.
pub fn dilate_image_sub(
    image: &mut [u8],
    w: usize,
    _h: usize,
    x: usize,
    y: usize,
    sub_width: usize,
    sub_height: usize,
) {
    let row = sub_width * DILATE_BPP;
    let size = row * sub_height;
    let mut original = vec![0; size];
    for (yy, dst) in original
        .chunks_exact_mut(row.max(1))
        .take(sub_height)
        .enumerate()
    {
        let src = (y + yy) * w * DILATE_BPP + x * DILATE_BPP;
        dst[..row].copy_from_slice(&image[src..src + row]);
    }

    let mut buf0 = vec![0; size];
    let mut buf1 = vec![0; size];
    dilate(sub_width, sub_height, &original, &mut buf0);
    for _ in 0..5 {
        dilate(sub_width, sub_height, &buf0, &mut buf1);
        dilate(sub_width, sub_height, &buf1, &mut buf0);
    }

    // CopyColorValues
    for (o, d) in original
        .chunks_exact_mut(DILATE_BPP)
        .zip(buf0.chunks_exact(DILATE_BPP))
    {
        if o[DILATE_BPP - 1] == 0 {
            o[..DILATE_BPP - 1].copy_from_slice(&d[..DILATE_BPP - 1]);
        }
    }

    for (yy, src) in original
        .chunks_exact(row.max(1))
        .take(sub_height)
        .enumerate()
    {
        let dst = (y + yy) * w * DILATE_BPP + x * DILATE_BPP;
        image[dst..dst + row].copy_from_slice(&src[..row]);
    }
}

fn cubic_hermite(a: f32, b: f32, c: f32, d: f32, t: f32) -> f32 {
    let qa = -a / 2.0 + (3.0 * b) / 2.0 - (3.0 * c) / 2.0 + d / 2.0;
    let qb = a - (5.0 * b) / 2.0 + 2.0 * c - d / 2.0;
    let qc = -a / 2.0 + c / 2.0;
    let qd = b;
    (qa * t * t * t) + (qb * t * t) + (qc * t) + qd
}

/// `(int)f` as x86 evaluates it: NaN (from a 1-pixel wide or high target)
/// and out-of-range values give `INT_MIN`.
fn truncate_to_int(f: f32) -> i64 {
    i64::from(round_truncate(f))
}

/// `(uint8_t)f` as x86 evaluates it (truncate to `int`, keep the low byte).
fn float_to_byte(f: f32) -> u8 {
    round_truncate(f) as u8
}

fn sample_bicubic(src: &[u8], u: f32, v: f32, w: u32, h: u32, bpp: usize, sample: &mut [u8]) {
    let fx = (u * w as f32) - 0.5;
    let rounded_x = truncate_to_int(fx);
    let fraction_x = fx - fx.floor();

    let fy = (v * h as f32) - 0.5;
    let rounded_y = truncate_to_int(fy);
    let fraction_y = fy - fy.floor();

    // `(int)x + i - 1` wraps in the original when `(int)x` is INT_MIN.
    let wrap = |v: i64| i64::from(v as i32);
    let mut samples = [[[0u8; 4]; 4]; 4];
    for (yy, row) in (0i64..).zip(0..4) {
        for xx in 0..4i64 {
            let px = wrap(rounded_x + xx - 1).clamp(0, i64::from(w) - 1) as usize;
            let py = wrap(rounded_y + yy - 1).clamp(0, i64::from(h) - 1) as usize;
            let i = px * bpp + w as usize * bpp * py;
            samples[xx as usize][row][..bpp].copy_from_slice(&src[i..i + bpp]);
        }
    }

    for (i, out) in sample.iter_mut().enumerate().take(bpp) {
        let mut rows = [0.0f32; 4];
        for (y, r) in rows.iter_mut().enumerate() {
            *r = cubic_hermite(
                f32::from(samples[0][y][i]),
                f32::from(samples[1][y][i]),
                f32::from(samples[2][y][i]),
                f32::from(samples[3][y][i]),
                fraction_x,
            );
        }
        let value = cubic_hermite(rows[0], rows[1], rows[2], rows[3], fraction_y);
        // `std::clamp` passes NaN through; `(uint8_t)NaN` is 0 on x86 and in Rust.
        *out = float_to_byte(value.clamp(0.0, 255.0));
    }
}

/// Resizes `bpp`-bytes-per-pixel data with bicubic (Catmull-Rom) sampling
/// (`ResizeImage(pData, Width, Height, NewWidth, NewHeight, BPP)`).
///
/// A target width or height of 1 yields zero bytes in that direction, as in
/// the original (`0 / 0` sample coordinates).
///
/// # Panics
/// If `data` is too short, `width` or `height` is 0 while the target is not
/// empty, or `bpp` is above 4.
pub fn resize_image_data(
    data: &[u8],
    width: usize,
    height: usize,
    new_width: usize,
    new_height: usize,
    bpp: usize,
) -> Vec<u8> {
    let (sw, sh) = (width as u32, height as u32);
    let (w, h) = (new_width as u32, new_height as u32);
    let mut out = vec![0; new_width * new_height * bpp];
    let mut sample = [0u8; 4];
    for y in 0..h {
        let v = y as f32 / h.wrapping_sub(1) as f32;
        for x in 0..w {
            let u = x as f32 / w.wrapping_sub(1) as f32;
            sample_bicubic(data, u, v, sw, sh, bpp, &mut sample);
            let i = x as usize * bpp + (w as usize * bpp) * y as usize;
            out[i..i + bpp].copy_from_slice(&sample[..bpp]);
        }
    }
    out
}

/// Replaces the image data by a resized copy (`ResizeImage(Image, W, H)`).
pub fn resize_image(image: &mut ImageInfo, new_width: usize, new_height: usize) {
    image.data = resize_image_data(
        &image.data,
        image.width,
        image.height,
        new_width,
        new_height,
        image.pixel_size(),
    );
    image.width = new_width;
    image.height = new_height;
}

/// The highest power of two not above `of_var`, 0 for 0 (`HighestBit`).
pub fn highest_bit(of_var: u32) -> u32 {
    if of_var == 0 { 0 } else { 1 << of_var.ilog2() }
}
