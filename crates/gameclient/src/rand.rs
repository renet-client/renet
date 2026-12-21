//! `rand()`: glibc's `random()` state, shared by the game client's
//! callers like the original's process-global `rand()`.

use std::cell::RefCell;

use renet_sound::components::CRand;

thread_local! {
    static RAND: RefCell<CRand> = RefCell::new(CRand::new(1));
}

/// `rand()`.
pub fn rand() -> i32 {
    RAND.with(|r| r.borrow_mut().rand())
}

/// `srand(Seed)`.
pub fn srand(seed: u32) {
    RAND.with(|r| *r.borrow_mut() = CRand::new(seed));
}

/// `RAND_MAX` of glibc.
pub const RAND_MAX: i32 = 2147483647;

/// `random_float()` (base/math.h): `rand() / (float)RAND_MAX`.
pub fn random_float() -> f32 {
    rand() as f32 / RAND_MAX as f32
}

/// `random_float(min, max)`.
pub fn random_float_range(min: f32, max: f32) -> f32 {
    min + random_float() * (max - min)
}

/// `random_float(max)`.
pub fn random_float_max(max: f32) -> f32 {
    random_float_range(0.0, max)
}

/// `random_angle()`: `2 * pi * (rand() / nextafter((float)RAND_MAX, FLT_MAX))`.
pub fn random_angle() -> f32 {
    let denom = f32::from_bits((RAND_MAX as f32).to_bits() + 1);
    2.0 * std::f32::consts::PI * (rand() as f32 / denom)
}

/// `random_direction()` (base/vmath.h).
pub fn random_direction() -> renet_game::vmath::Vec2 {
    renet_game::vmath::direction(random_angle())
}
