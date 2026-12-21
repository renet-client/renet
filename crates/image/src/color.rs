//! The slice of `base/color.h` and `base/math.h` the image code depends on.

/// Normalized RGBA color (`ColorRGBA` in `base/color.h`); components are
/// nominally in `0.0..=1.0`.
///
/// Lives here until `renet-base` gains its port of `base/color.h`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColorRgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl ColorRgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }
}

/// `round_truncate`: NaN and floats outside the `int` range give `INT_MIN`.
pub(crate) fn round_truncate(f: f32) -> i32 {
    const IMIN: f32 = i32::MIN as f32;
    if (IMIN..-IMIN).contains(&f) {
        f as i32
    } else {
        i32::MIN
    }
}

/// `round_to_int`: rounds half away from zero.
pub(crate) fn round_to_int(f: f32) -> i32 {
    if f > 0.0 {
        round_truncate(f + 0.5)
    } else {
        round_truncate(f - 0.5)
    }
}

/// The lightness of `color_cast<ColorHSLA>(ColorRGBA)`; hue and saturation
/// are not needed by any caller of this crate.
pub(crate) fn hsl_lightness(r: f32, g: f32, b: f32) -> f32 {
    let min = r.min(g).min(b);
    let max = r.max(g).max(b);
    0.5 * (max + min)
}

/// `color_cast<ColorRGBA>(ColorHSLA)` (alpha omitted).
pub(crate) fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let h1 = h * 6.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    // `std::fmod(h1, 2)` has an `int` argument, so the C++ evaluates this
    // whole product in double precision before storing it in a float.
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
    let m = l - c / 2.0;
    (r + m, g + m, b + m)
}
