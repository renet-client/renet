//! `CTuneParam` / `CTuningParams` (`game/gamecore.h`, `game/gamecore.cpp`)
//! and the parameter table `game/tuning.h`.
//!
//! Every parameter is stored as `int` fixed point (`value * 100`), exactly
//! like the network representation; reading converts back with `/ 100.0f`.

use renet_protocol::game::{
    WEAPON_GRENADE, WEAPON_GUN, WEAPON_HAMMER, WEAPON_LASER, WEAPON_NINJA, WEAPON_SHOTGUN,
};
use renet_protocol::system::SERVER_TICK_SPEED;

/// `CTuneParam`: one tuning value in 100ths.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TuneParam(i32);

impl TuneParam {
    /// The raw fixed-point value (`CTuneParam::Get`).
    pub fn raw(self) -> i32 {
        self.0
    }
    /// A parameter from its raw fixed-point value.
    pub fn from_raw(v: i32) -> TuneParam {
        TuneParam(v)
    }
    /// `operator float`: `m_Value / 100.0f`.
    pub fn get(self) -> f32 {
        self.0 as f32 / 100.0
    }
    /// `operator=(float)`: `v * 100.0f`, truncated; out-of-range and NaN become `INT_MIN`.
    pub fn set(&mut self, v: f32) {
        let fixed = v * 100.0;
        self.0 = if fixed >= i32::MIN as f32 && fixed < i32::MAX as f32 {
            fixed as i32
        } else {
            i32::MIN
        };
    }
    /// `operator float` used in a boolean context (`m_PlayerHooking && ...`).
    pub fn as_bool(self) -> bool {
        self.get() != 0.0
    }
}

macro_rules! tuning_params {
    ($( $field:ident, $script:literal, $value:expr, $desc:literal; )*) => {
        /// `CTuningParams`: all tuning values in `tuning.h` order (the network array).
        #[repr(C)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
        pub struct TuningParams {
            $(
                #[doc = concat!("`", $script, "`: ", $desc)]
                pub $field: TuneParam,
            )*
        }

        /// `CTuningParams::ms_apNames`.
        pub const TUNING_NAMES: &[&str] = &[$($script),*];

        impl Default for TuningParams {
            /// `CTuningParams()`: every parameter assigned its `tuning.h` default.
            fn default() -> Self {
                let mut t = TuningParams::zeroed();
                $( t.$field.set($value as f32); )*
                t
            }
        }
    };
}

use bytemuck::Zeroable;

tuning_params! {
    ground_control_speed, "ground_control_speed", 10.0f32, "Max speed the tee can get on ground";
    ground_control_accel, "ground_control_accel", 100.0f32 / SERVER_TICK_SPEED as f32, "Acceleration speed on the ground";
    ground_friction, "ground_friction", 0.5f32, "Friction on the ground";
    ground_jump_impulse, "ground_jump_impulse", 13.2f32, "Impulse when jumping on ground";
    air_jump_impulse, "air_jump_impulse", 12.0f32, "Impulse when jumping in air";
    air_control_speed, "air_control_speed", 250.0f32 / SERVER_TICK_SPEED as f32, "Max speed the tee can get in the air";
    air_control_accel, "air_control_accel", 1.5f32, "Acceleration speed in air";
    air_friction, "air_friction", 0.95f32, "Friction in the air";
    hook_length, "hook_length", 380.0f32, "Length of the hook";
    hook_fire_speed, "hook_fire_speed", 80.0f32, "How fast the hook is fired";
    hook_drag_accel, "hook_drag_accel", 3.0f32, "Acceleration when hook is stuck";
    hook_drag_speed, "hook_drag_speed", 15.0f32, "Drag speed of the hook";
    gravity, "gravity", 0.5f32, "Gravity of the teeworld";
    velramp_start, "velramp_start", 550, "Velocity ramp start";
    velramp_range, "velramp_range", 2000, "Velocity ramp range";
    velramp_curvature, "velramp_curvature", 1.4f32, "Velocity ramp curvature";
    gun_curvature, "gun_curvature", 1.25f32, "Gun curvature";
    gun_speed, "gun_speed", 2200.0f32, "Gun speed";
    gun_lifetime, "gun_lifetime", 2.0f32, "Gun lifetime";
    shotgun_curvature, "shotgun_curvature", 1.25f32, "Shotgun curvature";
    shotgun_speed, "shotgun_speed", 2750.0f32, "Shotgun speed";
    shotgun_speeddiff, "shotgun_speeddiff", 0.8f32, "(UNUSED) Speed difference between shotgun bullets";
    shotgun_lifetime, "shotgun_lifetime", 0.20f32, "(UNUSED) Shotgun lifetime";
    grenade_curvature, "grenade_curvature", 7.0f32, "Grenade curvature";
    grenade_speed, "grenade_speed", 1000.0f32, "Grenade speed";
    grenade_lifetime, "grenade_lifetime", 2.0f32, "Grenade lifetime";
    laser_reach, "laser_reach", 800.0f32, "How long the laser can reach";
    laser_bounce_delay, "laser_bounce_delay", 150, "When bouncing, stop the laser this long";
    laser_bounce_num, "laser_bounce_num", 1000, "How many times the laser can bounce";
    laser_bounce_cost, "laser_bounce_cost", 0, "Remove this much from reach when laser is bouncing";
    laser_damage, "laser_damage", 5, "(UNUSED) Laser damage";
    player_collision, "player_collision", 1, "Enable player collisions";
    player_hooking, "player_hooking", 1, "Enable player vs player hooking";
    jetpack_strength, "jetpack_strength", 400.0f32, "Jetpack pistol strength";
    shotgun_strength, "shotgun_strength", 10.0f32, "Shotgun pull strength";
    explosion_strength, "explosion_strength", 6.0f32, "Explosion strength (grenade for example)";
    hammer_strength, "hammer_strength", 1.0f32, "Hammer strength";
    hook_duration, "hook_duration", 1.25f32, "Hook duration";
    hammer_fire_delay, "hammer_fire_delay", 125, "Delay of hammering (when hitting nothing)";
    gun_fire_delay, "gun_fire_delay", 125, "Delay of firing gun";
    shotgun_fire_delay, "shotgun_fire_delay", 500, "Delay of firing shotgun";
    grenade_fire_delay, "grenade_fire_delay", 500, "Delay of firing grenade";
    laser_fire_delay, "laser_fire_delay", 800, "Delay of firing laser laser";
    ninja_fire_delay, "ninja_fire_delay", 800, "Delay of firing ninja";
    hammer_hit_fire_delay, "hammer_hit_fire_delay", 320, "Delay of hammering (when hitting another tee)";
    ground_elasticity_x, "ground_elasticity_x", 0, "Wall elasticity";
    ground_elasticity_y, "ground_elasticity_y", 0, "Ground/ceiling elasticity";
}

impl TuningParams {
    /// `Num()`: the number of parameters.
    pub const fn num() -> i32 {
        (size_of::<TuningParams>() / size_of::<i32>()) as i32
    }
    /// `NetworkArray()`.
    pub fn network_array(&self) -> &[i32] {
        bytemuck::cast_slice(bytemuck::bytes_of(self))
    }
    /// `NetworkArray()` (mutable).
    pub fn network_array_mut(&mut self) -> &mut [i32] {
        bytemuck::cast_slice_mut(bytemuck::bytes_of_mut(self))
    }
    fn params(&self) -> &[TuneParam] {
        bytemuck::cast_slice(bytemuck::bytes_of(self))
    }
    fn params_mut(&mut self) -> &mut [TuneParam] {
        bytemuck::cast_slice_mut(bytemuck::bytes_of_mut(self))
    }
    /// `Set(int Index, float Value)`.
    pub fn set(&mut self, index: i32, value: f32) -> bool {
        if index < 0 || index >= Self::num() {
            return false;
        }
        self.params_mut()[index as usize].set(value);
        true
    }
    /// `Get(int Index, float *pValue)`.
    pub fn get(&self, index: i32) -> Option<f32> {
        if index < 0 || index >= Self::num() {
            return None;
        }
        Some(self.params()[index as usize].get())
    }
    fn find(name: &[u8]) -> Option<i32> {
        TUNING_NAMES
            .iter()
            .position(|n| n.as_bytes().eq_ignore_ascii_case(name))
            .map(|i| i as i32)
    }
    /// `Set(const char *pName, float Value)` (ASCII case-insensitive like `strcasecmp`).
    pub fn set_by_name(&mut self, name: &str, value: f32) -> bool {
        match Self::find(name.as_bytes()) {
            Some(i) => self.set(i, value),
            None => false,
        }
    }
    /// `Get(const char *pName, float *pValue)`.
    pub fn get_by_name(&self, name: &str) -> Option<f32> {
        Self::find(name.as_bytes()).and_then(|i| self.get(i))
    }
    /// `Name(int Index)`. Panics outside `0..num()` (out of bounds in the original).
    pub fn name(index: i32) -> &'static str {
        TUNING_NAMES[index as usize]
    }
    /// `GetWeaponFireDelay`: the fire delay in seconds. Panics for an invalid
    /// weapon (`dbg_assert_failed` in the original).
    pub fn weapon_fire_delay(&self, weapon: i32) -> f32 {
        let delay = match weapon {
            WEAPON_HAMMER => self.hammer_fire_delay,
            WEAPON_GUN => self.gun_fire_delay,
            WEAPON_SHOTGUN => self.shotgun_fire_delay,
            WEAPON_GRENADE => self.grenade_fire_delay,
            WEAPON_LASER => self.laser_fire_delay,
            WEAPON_NINJA => self.ninja_fire_delay,
            _ => panic!("invalid weapon"),
        };
        delay.get() / 1000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_names() {
        let t = TuningParams::default();
        assert_eq!(TuningParams::num(), 47);
        assert_eq!(TUNING_NAMES.len(), 47);
        assert_eq!(t.ground_control_accel.raw(), 200);
        assert_eq!(t.velramp_start.raw(), 55000);
        assert_eq!(t.gravity.get(), 0.5);
        let mut t2 = t;
        assert!(t2.set_by_name("GRAVITY", 1.0));
        assert_eq!(t2.gravity.raw(), 100);
        assert!(!t2.set_by_name("nope", 1.0));
        let mut p = TuneParam::default();
        p.set(f32::NAN);
        assert_eq!(p.raw(), i32::MIN);
        p.set(3e7);
        assert_eq!(p.raw(), i32::MIN);
    }
}
