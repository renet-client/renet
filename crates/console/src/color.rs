//! The parts of `src/base/color.{h,cpp}` and `src/base/math.h` that console
//! colour arguments and colour config variables use. All arithmetic is `f32`
//! in the same order as the C++.

use crate::cstr;

/// `round_truncate`.
pub fn round_truncate(f: f32) -> i32 {
    f as i32
}

/// `round_to_int`.
pub fn round_to_int(f: f32) -> i32 {
    if f > 0.0 {
        round_truncate(f + 0.5)
    } else {
        round_truncate(f - 0.5)
    }
}

macro_rules! color4 {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Default)]
        pub struct $name {
            pub x: f32,
            pub y: f32,
            pub z: f32,
            pub a: f32,
        }

        impl $name {
            pub const fn new(x: f32, y: f32, z: f32, a: f32) -> Self {
                Self { x, y, z, a }
            }

            pub const fn rgb(x: f32, y: f32, z: f32) -> Self {
                Self { x, y, z, a: 1.0 }
            }

            /// `color4_base(unsigned col, bool alpha)`.
            pub fn from_packed(col: u32, alpha: bool) -> Self {
                Self {
                    a: if alpha {
                        ((col >> 24) & 0xFF) as f32 / 255.0
                    } else {
                        1.0
                    },
                    x: ((col >> 16) & 0xFF) as f32 / 255.0,
                    y: ((col >> 8) & 0xFF) as f32 / 255.0,
                    z: (col & 0xFF) as f32 / 255.0,
                }
            }

            /// `color4_base::Pack`.
            pub fn pack(&self, alpha: bool) -> u32 {
                (if alpha {
                    (round_to_int(self.a * 255.0) as u32) << 24
                } else {
                    0
                })
                .wrapping_add((round_to_int(self.x * 255.0) as u32) << 16)
                .wrapping_add((round_to_int(self.y * 255.0) as u32) << 8)
                .wrapping_add(round_to_int(self.z * 255.0) as u32)
            }

            /// `color4_base::PackAlphaLast`.
            pub fn pack_alpha_last(&self, alpha: bool) -> u32 {
                if alpha {
                    return ((round_to_int(self.x * 255.0) as u32) << 24)
                        .wrapping_add((round_to_int(self.y * 255.0) as u32) << 16)
                        .wrapping_add((round_to_int(self.z * 255.0) as u32) << 8)
                        .wrapping_add(round_to_int(self.a * 255.0) as u32);
                }
                ((round_to_int(self.x * 255.0) as u32) << 16)
                    .wrapping_add((round_to_int(self.y * 255.0) as u32) << 8)
                    .wrapping_add(round_to_int(self.z * 255.0) as u32)
            }
        }
    };
}

color4!(ColorHSLA);
color4!(ColorRGBA);

impl ColorHSLA {
    pub const DARKEST_LGT: f32 = 0.5;
    pub const DARKEST_LGT7: f32 = 61.0 / 255.0;

    pub fn h(&self) -> f32 {
        self.x
    }
    pub fn s(&self) -> f32 {
        self.y
    }
    pub fn l(&self) -> f32 {
        self.z
    }

    /// `UnclampLighting`.
    pub fn unclamp_lighting(&self, darkest: f32) -> Self {
        let mut c = *self;
        c.z = darkest + c.z * (1.0 - darkest);
        c
    }

    /// `Pack(float Darkest, bool Alpha)`.
    pub fn pack_lighting(&self, darkest: f32, alpha: bool) -> u32 {
        let mut c = *self;
        c.z = (self.z - darkest) / (1.0 - darkest);
        // f32::clamp keeps NaN like std::clamp does
        c.z = c.z.clamp(0.0, 1.0);
        c.pack(alpha)
    }

    /// `color_cast<ColorRGBA>(ColorHSLA)`.
    pub fn to_rgba(&self) -> ColorRGBA {
        let h1 = self.x * 6.0;
        let c = (1.0 - (2.0 * self.z - 1.0).abs()) * self.y;
        // std::fmod(float, int) promotes to double, so the rest is double too
        let x = (c as f64 * (1.0 - ((h1 % 2.0) as f64 - 1.0).abs())) as f32;
        let (mut r, mut g, mut b) = (0.0f32, 0.0f32, 0.0f32);
        match round_truncate(h1) {
            0 => {
                r = c;
                g = x;
            }
            1 => {
                r = x;
                g = c;
            }
            2 => {
                g = c;
                b = x;
            }
            3 => {
                g = x;
                b = c;
            }
            4 => {
                r = x;
                b = c;
            }
            5 | 6 => {
                r = c;
                b = x;
            }
            _ => {}
        }
        let m = self.z - (c / 2.0);
        ColorRGBA::new(r + m, g + m, b + m, self.a)
    }
}

impl ColorRGBA {
    /// `color_cast<ColorHSLA>(ColorRGBA)`.
    pub fn to_hsla(&self) -> ColorHSLA {
        let min = min3(self.x, self.y, self.z);
        let max = max3(self.x, self.y, self.z);
        let c = max - min;
        let h = rgb_to_hue(self.x, self.y, self.z);
        let l = 0.5 * (max + min);
        let s = if max != 0.0 && min != 1.0 {
            c / (1.0 - (2.0 * l - 1.0).abs())
        } else {
            0.0
        };
        ColorHSLA::new(h, s, l, self.a)
    }
}

// std::min/max with initializer lists use `<` and keep the first on ties.
fn min3(a: f32, b: f32, c: f32) -> f32 {
    let mut m = a;
    if b < m {
        m = b;
    }
    if c < m {
        m = c;
    }
    m
}

fn max3(a: f32, b: f32, c: f32) -> f32 {
    let mut m = a;
    if m < b {
        m = b;
    }
    if m < c {
        m = c;
    }
    m
}

/// `RgbToHue`.
fn rgb_to_hue(r: f32, g: f32, b: f32) -> f32 {
    let h_min = min3(r, g, b);
    let h_max = max3(r, g, b);
    let mut hue = 0.0f32;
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

/// `color_parse<ColorRGBA>`: 3, 4, 6 or 8 hex digits.
pub fn color_parse_rgba(s: &[u8]) -> Option<ColorRGBA> {
    let s = cstr::c_bytes(s);
    if !cstr::is_all_num_hex(s) {
        return None;
    }
    let num = cstr::strtoul(s, 16) as u32;
    let f = |v: u32| v as f32 / 255.0;
    match s.len() {
        3 => Some(ColorRGBA::new(
            f(((num >> 8) & 0x0F) + ((num >> 4) & 0xF0)),
            f(((num >> 4) & 0x0F) + (num & 0xF0)),
            f((num & 0x0F) + ((num << 4) & 0xF0)),
            1.0,
        )),
        4 => Some(ColorRGBA::new(
            f(((num >> 12) & 0x0F) + ((num >> 8) & 0xF0)),
            f(((num >> 8) & 0x0F) + ((num >> 4) & 0xF0)),
            f(((num >> 4) & 0x0F) + (num & 0xF0)),
            f((num & 0x0F) + ((num << 4) & 0xF0)),
        )),
        6 => Some(ColorRGBA::new(
            f((num >> 16) & 0xFF),
            f((num >> 8) & 0xFF),
            f(num & 0xFF),
            1.0,
        )),
        8 => Some(ColorRGBA::new(
            f((num >> 24) & 0xFF),
            f((num >> 16) & 0xFF),
            f((num >> 8) & 0xFF),
            f(num & 0xFF),
        )),
        _ => None,
    }
}

/// `CConsole::ColorParse`.
pub fn console_color_parse(s: &[u8], darkest_lighting: f32) -> Option<ColorHSLA> {
    let s = cstr::c_bytes(s);
    let signed = !s.is_empty() && (s[0] == b'-' || s[0] == b'+') && cstr::is_all_num(&s[1..]);
    if cstr::is_all_num(s) || signed {
        let value = cstr::strtoul(s, 10);
        if value
            == if cfg!(windows) {
                u32::MAX as u64
            } else {
                u64::MAX
            }
        {
            return None;
        }
        return Some(ColorHSLA::from_packed(value as u32, true).unclamp_lighting(darkest_lighting));
    }
    if s.first() == Some(&b'$') {
        return color_parse_rgba(&s[1..]).map(|c| c.to_hsla());
    }
    let named: [(&[u8], ColorHSLA); 9] = [
        (b"red", ColorHSLA::rgb(0.0 / 6.0, 1.0, 0.5)),
        (b"yellow", ColorHSLA::rgb(1.0 / 6.0, 1.0, 0.5)),
        (b"green", ColorHSLA::rgb(2.0 / 6.0, 1.0, 0.5)),
        (b"cyan", ColorHSLA::rgb(3.0 / 6.0, 1.0, 0.5)),
        (b"blue", ColorHSLA::rgb(4.0 / 6.0, 1.0, 0.5)),
        (b"magenta", ColorHSLA::rgb(5.0 / 6.0, 1.0, 0.5)),
        (b"white", ColorHSLA::rgb(0.0, 0.0, 1.0)),
        (b"gray", ColorHSLA::rgb(0.0, 0.0, 0.5)),
        (b"black", ColorHSLA::rgb(0.0, 0.0, 0.0)),
    ];
    named
        .iter()
        .find(|(n, _)| cstr::comp_nocase(s, n).is_eq())
        .map(|(_, c)| *c)
}
