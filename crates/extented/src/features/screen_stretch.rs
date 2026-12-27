//! Resolution-preserving aspect ratio stretch presets and scope routing.

use crate::config::ExtentedConfig;

pub const SCREEN_STRETCH_OFF: i32 = 0;
pub const SCREEN_STRETCH_16_9: i32 = 1;
pub const SCREEN_STRETCH_16_10: i32 = 2;
pub const SCREEN_STRETCH_4_3: i32 = 3;
pub const SCREEN_STRETCH_5_4: i32 = 4;
pub const SCREEN_STRETCH_21_9: i32 = 5;
pub const SCREEN_STRETCH_1_1: i32 = 6;
pub const SCREEN_STRETCH_CUSTOM: i32 = 7;

/// Render scope eligible for aspect-ratio stretching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StretchScope {
    Native,
    World,
    Hud,
    Menu,
}

/// Returns the target aspect ratio selected in config, or `None` when disabled.
pub fn target_stretch_aspect(cfg: &ExtentedConfig) -> Option<f32> {
    match cfg.screen_stretch {
        SCREEN_STRETCH_16_9 => Some(16.0 / 9.0),
        SCREEN_STRETCH_16_10 => Some(16.0 / 10.0),
        SCREEN_STRETCH_4_3 => Some(4.0 / 3.0),
        SCREEN_STRETCH_5_4 => Some(5.0 / 4.0),
        SCREEN_STRETCH_21_9 => Some(21.0 / 9.0),
        SCREEN_STRETCH_1_1 => Some(1.0),
        SCREEN_STRETCH_CUSTOM => Some(cfg.screen_stretch_ratio.clamp(50, 300) as f32 / 100.0),
        _ => None,
    }
}

/// Returns the override aspect ratio for a render scope according to user checkboxes.
pub fn stretch_aspect_for_scope(cfg: &ExtentedConfig, scope: StretchScope) -> Option<f32> {
    let target = target_stretch_aspect(cfg)?;
    let apply = match scope {
        StretchScope::Native => false,
        StretchScope::World => cfg.screen_stretch_world != 0,
        StretchScope::Hud => cfg.screen_stretch_hud != 0,
        StretchScope::Menu => cfg.screen_stretch_menus != 0,
    };
    if apply { Some(target) } else { None }
}

/// Compensates horizontal mouse delta so visual crosshair speed tracks screen pixels.
pub fn stretch_mouse_dx(cfg: &ExtentedConfig, dx: f32, raw_aspect: f32) -> f32 {
    let Some(world_aspect) = stretch_aspect_for_scope(cfg, StretchScope::World) else {
        return dx;
    };
    if raw_aspect <= 0.001 {
        return dx;
    }
    dx * (world_aspect / raw_aspect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretch_respects_scope_checkboxes() {
        let mut cfg = ExtentedConfig::default();
        assert_eq!(target_stretch_aspect(&cfg), None);

        cfg.screen_stretch = SCREEN_STRETCH_4_3;
        cfg.screen_stretch_world = 1;
        cfg.screen_stretch_hud = 0;
        cfg.screen_stretch_menus = 0;

        let world = stretch_aspect_for_scope(&cfg, StretchScope::World).unwrap();
        assert!((world - 4.0 / 3.0).abs() < 0.001);
        assert_eq!(stretch_aspect_for_scope(&cfg, StretchScope::Hud), None);
        assert_eq!(stretch_aspect_for_scope(&cfg, StretchScope::Menu), None);

        cfg.screen_stretch_hud = 1;
        assert!(stretch_aspect_for_scope(&cfg, StretchScope::Hud).is_some());
    }

    #[test]
    fn mouse_compensation_scales_by_aspect_ratio() {
        let mut cfg = ExtentedConfig::default();
        cfg.screen_stretch = SCREEN_STRETCH_4_3;
        cfg.screen_stretch_world = 1;
        let scaled = stretch_mouse_dx(&cfg, 100.0, 16.0 / 9.0);
        assert!((scaled - 75.0).abs() < 0.05);
    }
}
