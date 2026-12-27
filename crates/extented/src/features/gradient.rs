//! Gradient nickname and clan text color-split generation (`re_nameplate_gradient*`).

use std::f32::consts::PI;

use renet_graphics::ColorRgba;
use renet_text::TextColorSplit;
use renet_ui::color::{ColorHsla, hsl_to_rgb};

use super::info_panel::unpack_hsla_color;
use crate::config::ExtentedConfig;

pub const GRADIENT_MODE_SKIN: i32 = 0;
pub const GRADIENT_MODE_CUSTOM: i32 = 1;
pub const GRADIENT_MODE_RAINBOW: i32 = 2;

pub const GRADIENT_TARGET_OWN: i32 = 0;
pub const GRADIENT_TARGET_OTHERS: i32 = 1;
pub const GRADIENT_TARGET_ALL: i32 = 2;

pub const DEFAULT_GRADIENT_COLOR1: u32 = (159 << 16) | (255 << 8) | 153;
pub const DEFAULT_GRADIENT_COLOR2: u32 = (142 << 16) | (255 << 8) | 179;
pub const DEFAULT_GRADIENT_COLOR3: u32 = (106 << 16) | (255 << 8) | 153;
pub const DEFAULT_GRADIENT_COLOR4: u32 = (32 << 16) | (255 << 8) | 153;

/// Returns whether gradient text applies to `client_id` under the configured target scope.
pub fn applies_to_client(
    client_id: i32,
    local_ids: &[i32; 2],
    spec_active: bool,
    spec_id: i32,
    local_client_id: i32,
    is_demo: bool,
    target: i32,
) -> bool {
    if target == GRADIENT_TARGET_ALL || client_id < 0 {
        return true;
    }
    let own = if is_demo {
        let watched = if spec_active { spec_id } else { local_client_id };
        client_id == watched
    } else {
        local_ids.contains(&client_id)
    };
    own == (target == GRADIENT_TARGET_OWN)
}

/// Computes normalized `[0, 1)` animation phase for the current global time and speed percent.
pub fn animate_phase(global_time: f64, speed_pct: i32) -> f32 {
    let speed = speed_pct.clamp(0, 100) as f64 / 100.0;
    ((global_time * speed).rem_euclid(1.0)) as f32
}

/// Samples a saturated rainbow color for a normalized hue in `[0, 1)`.
pub fn sample_rainbow(hue: f32) -> ColorRgba {
    let h = hue.rem_euclid(1.0);
    hsl_to_rgb(ColorHsla::new(h, 1.0, 0.5, 1.0))
}

fn lerp_rgb(a: ColorRgba, b: ColorRgba, t: f32) -> ColorRgba {
    ColorRgba::new(
        a.r + t * (b.r - a.r),
        a.g + t * (b.g - a.g),
        a.b + t * (b.b - a.b),
        1.0,
    )
}

fn sample_color_stops(colors: &[ColorRgba], pos: f32) -> ColorRgba {
    if colors.is_empty() {
        return ColorRgba::new(1.0, 1.0, 1.0, 1.0);
    }
    if colors.len() == 1 {
        return colors[0];
    }
    let wrapped = pos.rem_euclid(1.0);
    let count = colors.len();
    let scaled = wrapped * count as f32;
    let index = (scaled.floor() as usize) % count;
    let local_t = scaled - scaled.floor();
    lerp_rgb(colors[index], colors[(index + 1) % count], local_t)
}

fn collect_custom_colors(cfg: &ExtentedConfig) -> Vec<ColorRgba> {
    let count = cfg.nameplate_gradient_color_count.clamp(2, 4);
    let packed = [
        cfg.nameplate_gradient_color1,
        cfg.nameplate_gradient_color2,
        cfg.nameplate_gradient_color3,
        cfg.nameplate_gradient_color4,
    ];
    packed
        .into_iter()
        .take(count as usize)
        .map(|p| {
            let c = unpack_hsla_color(p, 1.0);
            ColorRgba::new(c.r, c.g, c.b, 1.0)
        })
        .collect()
}

fn build_multi_color_splits(
    text: &str,
    sample: impl Fn(f32) -> ColorRgba,
) -> Vec<TextColorSplit> {
    let count = text.chars().count();
    if count == 0 {
        return Vec::new();
    }
    let mut splits = Vec::with_capacity(count);
    for (idx, (byte_offset, ch)) in text.char_indices().enumerate() {
        let t = if count == 1 {
            0.5
        } else {
            idx as f32 / (count - 1) as f32
        };
        splits.push(TextColorSplit::new(
            byte_offset as i32,
            ch.len_utf8() as i32,
            sample(t),
        ));
    }
    splits
}

/// Builds per-character animated gradient splits between two explicit endpoints.
pub fn build_animated_color_splits(
    text: &str,
    color1: ColorRgba,
    color2: ColorRgba,
    phase: f32,
) -> Vec<TextColorSplit> {
    build_multi_color_splits(text, |t| {
        let wave = 0.5 + 0.5 * (2.0 * PI * (t - phase)).cos();
        lerp_rgb(color1, color2, wave)
    })
}

/// Builds per-character animated gradient splits according to the active gradient mode.
pub fn build_animated_text_splits(
    text: &str,
    skin_body: ColorRgba,
    skin_feet: ColorRgba,
    cfg: &ExtentedConfig,
    phase: f32,
) -> Vec<TextColorSplit> {
    match cfg.nameplate_gradient_mode.clamp(0, 2) {
        GRADIENT_MODE_CUSTOM => {
            let colors = collect_custom_colors(cfg);
            build_multi_color_splits(text, |t| sample_color_stops(&colors, t - phase))
        }
        GRADIENT_MODE_RAINBOW => {
            build_multi_color_splits(text, |t| sample_rainbow(t * 0.75 + phase))
        }
        _ => build_animated_color_splits(text, skin_body, skin_feet, phase),
    }
}

/// Returns whether phase advanced far enough to refresh animated gradient splits.
pub fn phase_changed_enough(last_phase: f32, phase: f32, speed_pct: i32) -> bool {
    if last_phase < 0.0 {
        return true;
    }
    if speed_pct == 0 {
        return false;
    }
    let mut diff = (phase - last_phase).abs();
    if diff > 0.5 {
        diff = 1.0 - diff;
    }
    diff >= 0.015
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_utf8_splits_across_all_modes() {
        let mut cfg = ExtentedConfig::default();
        let body = ColorRgba::new(1.0, 0.0, 0.0, 1.0);
        let feet = ColorRgba::new(0.0, 0.0, 1.0, 1.0);

        let splits = build_animated_text_splits("Hi!", body, feet, &cfg, 0.0);
        assert_eq!(splits.len(), 3);
        assert_eq!(splits[0].char_index, 0);
        assert_eq!(splits[2].char_index, 2);

        cfg.nameplate_gradient_mode = GRADIENT_MODE_CUSTOM;
        cfg.nameplate_gradient_color_count = 3;
        let utf8 = build_animated_text_splits("Привет", body, feet, &cfg, 0.25);
        assert_eq!(utf8.len(), 6);
        assert_eq!(utf8[0].length, 2);

        cfg.nameplate_gradient_mode = GRADIENT_MODE_RAINBOW;
        let rainbow = build_animated_text_splits("A", body, feet, &cfg, 0.5);
        assert_eq!(rainbow.len(), 1);
    }

    #[test]
    fn applies_to_respects_own_others_all_and_demo() {
        let locals = [2, 5];
        assert!(applies_to_client(2, &locals, false, -1, 2, false, GRADIENT_TARGET_OWN));
        assert!(applies_to_client(5, &locals, false, -1, 2, false, GRADIENT_TARGET_OWN));
        assert!(!applies_to_client(3, &locals, false, -1, 2, false, GRADIENT_TARGET_OWN));
        assert!(applies_to_client(3, &locals, false, -1, 2, false, GRADIENT_TARGET_OTHERS));
        assert!(applies_to_client(4, &locals, true, 4, 2, true, GRADIENT_TARGET_OWN));
        assert!(applies_to_client(9, &locals, false, -1, 2, false, GRADIENT_TARGET_ALL));
    }
}
