//! The parts of `base/color.h` the UI uses: HSV/HSL/RGB conversions
//! (`color_cast`), packing and the RGBA helpers, with the original's float
//! evaluation order.

use renet_graphics::ColorRgba;

use crate::util::{absolute, round_to_int, round_truncate};

/// `ColorHSLA` (`h`, `s`, `l`, `a`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColorHsla {
    pub h: f32,
    pub s: f32,
    pub l: f32,
    pub a: f32,
}

/// `ColorHSVA` (`h`, `s`, `v`, `a`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColorHsva {
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub a: f32,
}

impl ColorHsla {
    pub const fn new(h: f32, s: f32, l: f32, a: f32) -> Self {
        Self { h, s, l, a }
    }
    /// `Pack(bool Alpha)`: `0xAAHHSSLL`.
    pub fn pack(&self, alpha: bool) -> u32 {
        pack4(self.h, self.s, self.l, self.a, alpha)
    }
}

impl ColorHsva {
    pub const fn new(h: f32, s: f32, v: f32, a: f32) -> Self {
        Self { h, s, v, a }
    }
}

fn pack4(x: f32, y: f32, z: f32, a: f32, alpha: bool) -> u32 {
    let a = if alpha {
        (round_to_int(a * 255.0) as u32) << 24
    } else {
        0
    };
    a.wrapping_add((round_to_int(x * 255.0) as u32) << 16)
        .wrapping_add((round_to_int(y * 255.0) as u32) << 8)
        .wrapping_add(round_to_int(z * 255.0) as u32)
}

/// `ColorRGBA::PackAlphaLast`.
pub fn pack_alpha_last(c: ColorRgba, alpha: bool) -> u32 {
    let x = round_to_int(c.r * 255.0) as u32;
    let y = round_to_int(c.g * 255.0) as u32;
    let z = round_to_int(c.b * 255.0) as u32;
    if alpha {
        (x << 24)
            .wrapping_add(y << 16)
            .wrapping_add(z << 8)
            .wrapping_add(round_to_int(c.a * 255.0) as u32)
    } else {
        (x << 16).wrapping_add(y << 8).wrapping_add(z)
    }
}

/// `ColorRGBA::UnpackAlphaLast<ColorRGBA>`.
pub fn unpack_alpha_last(color: u32, alpha: bool) -> ColorRgba {
    if alpha {
        ColorRgba::new(
            ((color >> 24) & 0xFF) as f32 / 255.0,
            ((color >> 16) & 0xFF) as f32 / 255.0,
            ((color >> 8) & 0xFF) as f32 / 255.0,
            (color & 0xFF) as f32 / 255.0,
        )
    } else {
        ColorRgba::new(
            ((color >> 16) & 0xFF) as f32 / 255.0,
            ((color >> 8) & 0xFF) as f32 / 255.0,
            (color & 0xFF) as f32 / 255.0,
            1.0,
        )
    }
}

/// `ColorRGBA::Multiply(const ColorRGBA &)`.
pub fn multiply(a: ColorRgba, b: ColorRgba) -> ColorRgba {
    ColorRgba::new(a.r * b.r, a.g * b.g, a.b * b.b, a.a * b.a)
}

/// `WithMultipliedAlpha`.
pub fn with_multiplied_alpha(c: ColorRgba, alpha: f32) -> ColorRgba {
    ColorRgba::new(c.r, c.g, c.b, c.a * alpha)
}

// std::min/max with initializer lists keep the first of equal elements.
fn min3(a: f32, b: f32, c: f32) -> f32 {
    let m = if b < a { b } else { a };
    if c < m { c } else { m }
}
fn max3(a: f32, b: f32, c: f32) -> f32 {
    let m = if a < b { b } else { a };
    if m < c { c } else { m }
}

/// `RgbToHue`.
fn rgb_to_hue(r: f32, g: f32, b: f32) -> f32 {
    let h_min = min3(r, g, b);
    let h_max = max3(r, g, b);
    let mut hue = 0.0;
    if h_max != h_min {
        let c = h_max - h_min;
        if h_max == r {
            hue = (g - b) / c + if g < b { 6.0 } else { 0.0 };
        } else if h_max == g {
            hue = (b - r) / c + 2.0;
        } else {
            hue = (r - g) / c + 4.0;
        }
    }
    hue / 6.0
}

/// `color_cast<ColorHSLA>(ColorRGBA)`.
pub fn rgb_to_hsl(rgb: ColorRgba) -> ColorHsla {
    let min = min3(rgb.r, rgb.g, rgb.b);
    let max = max3(rgb.r, rgb.g, rgb.b);
    let c = max - min;
    let h = rgb_to_hue(rgb.r, rgb.g, rgb.b);
    let l = 0.5 * (max + min);
    let s = if max != 0.0 && min != 1.0 {
        c / (1.0 - absolute(2.0 * l - 1.0))
    } else {
        0.0
    };
    ColorHsla::new(h, s, l, rgb.a)
}

/// `color_cast<ColorRGBA>(ColorHSLA)`.
pub fn hsl_to_rgb(hsl: ColorHsla) -> ColorRgba {
    let h1 = hsl.h * 6.0;
    let c = (1.0 - absolute(2.0 * hsl.l - 1.0)) * hsl.s;
    // `std::fmod(h1, 2)` has an `int` argument: the whole product is
    // evaluated in double precision.
    let x = (f64::from(c) * (1.0 - ((f64::from(h1) % 2.0) - 1.0).abs())) as f32;
    let (r, g, b) = match round_truncate(h1) {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        5 | 6 => (c, 0.0, x),
        _ => (0.0, 0.0, 0.0),
    };
    let m = hsl.l - (c / 2.0);
    ColorRgba::new(r + m, g + m, b + m, hsl.a)
}

/// `color_cast<ColorHSLA>(ColorHSVA)`.
pub fn hsv_to_hsl(hsv: ColorHsva) -> ColorHsla {
    let l = hsv.v * (1.0 - hsv.s * 0.5);
    let m = if (1.0 - l) < l { 1.0 - l } else { l };
    let s = if l == 0.0 || l == 1.0 {
        0.0
    } else {
        (hsv.v - l) / m
    };
    ColorHsla::new(hsv.h, s, l, hsv.a)
}

/// `color_cast<ColorHSVA>(ColorHSLA)`.
pub fn hsl_to_hsv(hsl: ColorHsla) -> ColorHsva {
    let m = if (1.0 - hsl.l) < hsl.l {
        1.0 - hsl.l
    } else {
        hsl.l
    };
    let v = hsl.l + hsl.s * m;
    ColorHsva::new(
        hsl.h,
        if v == 0.0 {
            0.0
        } else {
            2.0 - (2.0 * hsl.l / v)
        },
        v,
        hsl.a,
    )
}

/// `color_cast<ColorRGBA>(ColorHSVA)`.
pub fn hsv_to_rgb(hsv: ColorHsva) -> ColorRgba {
    hsl_to_rgb(hsv_to_hsl(hsv))
}

/// `color_cast<ColorHSVA>(ColorRGBA)`.
pub fn rgb_to_hsv(rgb: ColorRgba) -> ColorHsva {
    hsl_to_hsv(rgb_to_hsl(rgb))
}
