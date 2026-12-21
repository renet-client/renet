//! The pieces of `base/color.h` the renderer needs, with the original's
//! float evaluation order. Follow-up: move into `renet-base` with the rest of
//! `base/color.h`.

use renet_graphics::ColorRgba;

/// `ColorRGBA::Multiply(const ColorRGBA &)`.
pub fn multiply(a: ColorRgba, b: ColorRgba) -> ColorRgba {
    ColorRgba::new(a.r * b.r, a.g * b.g, a.b * b.b, a.a * b.a)
}

/// `ColorRGBA::Multiply(float)`.
pub fn multiply_f(a: ColorRgba, f: f32) -> ColorRgba {
    ColorRgba::new(a.r * f, a.g * f, a.b * f, a.a * f)
}

/// `WithAlpha`.
pub fn with_alpha(c: ColorRgba, a: f32) -> ColorRgba {
    ColorRgba::new(c.r, c.g, c.b, a)
}

/// `absolute` for floats.
fn absolute(a: f32) -> f32 {
    if a < 0.0 { -a } else { a }
}

/// `round_truncate`.
fn round_truncate(f: f32) -> i32 {
    const IMIN: f32 = i32::MIN as f32;
    if (IMIN..-IMIN).contains(&f) {
        f as i32
    } else {
        i32::MIN
    }
}

/// `color_cast<ColorRGBA>(ColorHSLA(h, s, l, a))`.
pub fn hsla_to_rgba(h: f32, s: f32, l: f32, a: f32) -> ColorRgba {
    let h1 = h * 6.0;
    let c = (1.0 - absolute(2.0 * l - 1.0)) * s;
    // `std::fmod(h1, 2)` takes an `int`, so it and everything after it up to
    // the store into `x` is evaluated in double precision
    let fm = f64::from(h1) % 2.0;
    let abs = if fm - 1.0 < 0.0 {
        -(fm - 1.0)
    } else {
        fm - 1.0
    };
    let x = (f64::from(c) * (1.0 - abs)) as f32;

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
    ColorRgba::new(r + m, g + m, b + m, a)
}

/// `ColorHSLA(unsigned Col, bool Alpha = false)`: unpacks `0xAAHHSSLL`.
pub fn hsla_unpack(col: u32, alpha: bool) -> (f32, f32, f32, f32) {
    let a = if alpha {
        ((col >> 24) & 0xFF) as f32 / 255.0
    } else {
        1.0
    };
    let h = ((col >> 16) & 0xFF) as f32 / 255.0;
    let s = ((col >> 8) & 0xFF) as f32 / 255.0;
    let l = (col & 0xFF) as f32 / 255.0;
    (h, s, l, a)
}
