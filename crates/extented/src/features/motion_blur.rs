//! Motion blur frame-blending persistence parameters (`re_motion_blur*`).

pub const DEFAULT_MOTION_BLUR_STRENGTH: i32 = 10;
pub const MAX_MOTION_BLUR_STRENGTH: i32 = 95;

/// Returns `true` when motion blur is active and strength is positive.
pub fn motion_blur_enabled(enabled: i32, strength: i32) -> bool {
    enabled != 0 && strength.clamp(0, MAX_MOTION_BLUR_STRENGTH) > 0
}

/// Converts a 60 Hz reference persistence alpha to match `frame_time` seconds.
pub fn motion_blur_persistence(ref_alpha_60: f32, frame_time: f32) -> f32 {
    let ref_clamped = ref_alpha_60.clamp(0.0, 0.999);
    if ref_clamped <= 0.0 {
        return 0.0;
    }
    let dt = frame_time.clamp(0.001, 0.1);
    ref_clamped.powf(dt * 60.0)
}

/// Computes OpenGL single-pass blend alpha for `strength` (`0..=95`) and `frame_time` seconds.
pub fn gl_motion_blur_alpha(strength: i32, frame_time: f32) -> f32 {
    let t = strength.clamp(0, MAX_MOTION_BLUR_STRENGTH) as f32 / MAX_MOTION_BLUR_STRENGTH as f32;
    let ref_alpha_60 = t * t * 0.58;
    motion_blur_persistence(ref_alpha_60, frame_time)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_persistence_scale_with_frametime() {
        assert_eq!(DEFAULT_MOTION_BLUR_STRENGTH, 10);
        assert!(!motion_blur_enabled(0, 10));
        assert!(!motion_blur_enabled(1, 0));
        assert!(motion_blur_enabled(1, DEFAULT_MOTION_BLUR_STRENGTH));

        let a60 = gl_motion_blur_alpha(50, 1.0 / 60.0);
        let a120 = gl_motion_blur_alpha(50, 1.0 / 120.0);
        assert!(a60 > 0.0 && a60 < 1.0);
        assert!((a120 * a120 - a60).abs() < 1e-4);
    }
}
