//! The parts of `base/math.h` and `base/vmath.h` that the map and collision
//! code needs, with the exact `float` evaluation order of the C++.
//!
//! Follow-up: these belong in `renet-base` once it grows a math module; they
//! live here so the collision port does not wait for it.

use std::ops::{Add, AddAssign, Div, Mul, MulAssign, Neg, Sub, SubAssign};

/// `pi` (a `float` constant in the original).
pub const PI: f32 = std::f32::consts::PI;

/// `fxpscale`: 22.10 fixed point.
pub const FXP_SCALE: i32 = 1 << 10;

/// `round_truncate`: NaN and floats outside the `int` range become `i32::MIN`.
pub fn round_truncate(f: f32) -> i32 {
    const IMIN: f32 = i32::MIN as f32;
    if (IMIN..-IMIN).contains(&f) {
        f as i32
    } else {
        i32::MIN
    }
}

/// `round_to_int`: rounds half away from zero via `f ± 0.5f`.
pub fn round_to_int(f: f32) -> i32 {
    if f > 0.0 {
        round_truncate(f + 0.5)
    } else {
        round_truncate(f - 0.5)
    }
}

/// `f2fx`: float to 22.10 fixed point.
pub fn f2fx(v: f32) -> i32 {
    round_to_int(v * FXP_SCALE as f32)
}

/// `fx2f`: 22.10 fixed point to float.
pub fn fx2f(v: i32) -> f32 {
    v as f32 / FXP_SCALE as f32
}

/// `absolute`.
pub fn absolute(a: f32) -> f32 {
    if a < 0.0 { -a } else { a }
}

/// `std::clamp` for floats: `v < lo ? lo : (hi < v ? hi : v)` (NaN passes through).
pub fn clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

/// `std::clamp` for ints with the same comparison order as libstdc++.
pub fn clamp_i32(v: i32, lo: i32, hi: i32) -> i32 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

/// `vec2` (`vector2_base<float>`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Vec2 { x, y }
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x + o.x, self.y + o.y)
    }
}
impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x - o.x, self.y - o.y)
    }
}
impl Neg for Vec2 {
    type Output = Vec2;
    fn neg(self) -> Vec2 {
        Vec2::new(-self.x, -self.y)
    }
}
impl Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, rhs: f32) -> Vec2 {
        Vec2::new(self.x * rhs, self.y * rhs)
    }
}
impl Mul for Vec2 {
    type Output = Vec2;
    fn mul(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x * o.x, self.y * o.y)
    }
}
impl Div<f32> for Vec2 {
    type Output = Vec2;
    fn div(self, rhs: f32) -> Vec2 {
        Vec2::new(self.x / rhs, self.y / rhs)
    }
}
impl AddAssign for Vec2 {
    fn add_assign(&mut self, o: Vec2) {
        self.x += o.x;
        self.y += o.y;
    }
}
impl SubAssign for Vec2 {
    fn sub_assign(&mut self, o: Vec2) {
        self.x -= o.x;
        self.y -= o.y;
    }
}
impl MulAssign<f32> for Vec2 {
    fn mul_assign(&mut self, rhs: f32) {
        self.x *= rhs;
        self.y *= rhs;
    }
}

/// `dot`.
pub fn dot(a: Vec2, b: Vec2) -> f32 {
    a.x * b.x + a.y * b.y
}

/// `length` (`std::sqrt(dot(a, a))`).
pub fn length(a: Vec2) -> f32 {
    dot(a, a).sqrt()
}

/// `distance`.
pub fn distance(a: Vec2, b: Vec2) -> f32 {
    length(a - b)
}

/// `mix` for vectors: `a + (b - a) * amount`.
pub fn mix(a: Vec2, b: Vec2, amount: f32) -> Vec2 {
    a + (b - a) * amount
}

/// `direction`: `(cos(angle), sin(angle))`.
pub fn direction(angle: f32) -> Vec2 {
    Vec2::new(angle.cos(), angle.sin())
}

/// `ivec2` (`vector2_base<int>`), also `CPoint` (22.10 fixed point).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct IVec2 {
    pub x: i32,
    pub y: i32,
}

impl IVec2 {
    pub const fn new(x: i32, y: i32) -> Self {
        IVec2 { x, y }
    }
}

/// `ivec4` with its colour aliases, `CColor` in map items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct IVec4 {
    pub r: i32,
    pub g: i32,
    pub b: i32,
    pub a: i32,
}

impl IVec4 {
    pub const fn new(r: i32, g: i32, b: i32, a: i32) -> Self {
        IVec4 { r, g, b, a }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_to_int_matches_reference_cases() {
        assert_eq!(round_to_int(0.5), 1);
        assert_eq!(round_to_int(-0.5), -1);
        assert_eq!(round_to_int(f32::NAN), i32::MIN);
        assert_eq!(round_to_int(3e9), i32::MIN);
        assert_eq!(round_to_int(-3e9), i32::MIN);
    }
}
