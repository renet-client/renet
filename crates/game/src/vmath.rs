//! `base/vmath.h` helpers not in `renet_map::math`, with the original `float` order.

pub use renet_map::math::*;

/// `normalize`: `v * (1.0f / length(v))`, zero vector for zero length.
pub fn normalize(v: Vec2) -> Vec2 {
    let divisor = length(v);
    if divisor == 0.0 {
        return Vec2::new(0.0, 0.0);
    }
    let l = 1.0 / divisor;
    Vec2::new(v.x * l, v.y * l)
}

/// `normalize_pre_length`.
pub fn normalize_pre_length(v: Vec2, len: f32) -> Vec2 {
    if len == 0.0 {
        return Vec2::default();
    }
    Vec2::new(v.x / len, v.y / len)
}

/// `angle`.
pub fn angle(a: Vec2) -> f32 {
    if a.x == 0.0 && a.y == 0.0 {
        return 0.0;
    } else if a.x == 0.0 {
        return if a.y < 0.0 { -PI / 2.0 } else { PI / 2.0 };
    }
    let mut result = (a.y / a.x).atan();
    if a.x < 0.0 {
        result += PI;
    }
    result
}

/// `closest_point_on_line`: `None` for a degenerate line (the original returns false).
pub fn closest_point_on_line(a: Vec2, b: Vec2, target: Vec2) -> Option<Vec2> {
    let ab = b - a;
    let sq = dot(ab, ab);
    if sq > 0.0 {
        let ap = target - a;
        let t = dot(ap, ab) / sq;
        Some(a + ab * clamp_f32(t, 0.0, 1.0))
    } else {
        None
    }
}

/// `mix` for floats.
pub fn mix_f32(a: f32, b: f32, amount: f32) -> f32 {
    a + (b - a) * amount
}

/// `absolute` for ints.
pub fn absolute_i32(a: i32) -> i32 {
    if a < 0 { a.wrapping_neg() } else { a }
}
