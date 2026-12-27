//! Nameplate ping indicator formatting and signal-bar calculation.

pub const NAMEPLATE_PING_POS_LEFT: i32 = 0;
pub const NAMEPLATE_PING_POS_RIGHT: i32 = 1;

pub const NAMEPLATE_PING_STYLE_CIRCLE: i32 = 0;
pub const NAMEPLATE_PING_STYLE_NUMBERS: i32 = 1;
pub const NAMEPLATE_PING_STYLE_SIGNAL: i32 = 2;

pub const NAMEPLATE_PING_SIGNAL_BARS: usize = 4;

const SPEC_DIM_MAX_CLIENTS: usize = 64;
const SPEC_DIM_HOVER_RADIUS: f32 = 96.0;
const SPEC_DIM_HYSTERESIS: f32 = 14.0;
const SPEC_DIM_RECT_PAD: f32 = 6.0;
const SPEC_DIM_TARGET_ALPHA: f32 = 0.18;
const SPEC_DIM_SMOOTH_RATE: f32 = 14.0;

/// Screen/world bounds and tee anchor of a rendered nameplate for overlap detection.
#[derive(Clone, Copy, Debug)]
pub struct NameplateBounds {
    pub client_id: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub anchor_x: f32,
    pub anchor_y: f32,
}

/// Output of [`SpecNameplateDimState::solve`].
#[derive(Clone, Copy, Debug)]
pub struct SpecNameplateDimResult {
    pub focused_client: Option<usize>,
    pub alphas: [f32; SPEC_DIM_MAX_CLIENTS],
}

/// Smoothly dims overlapping nameplates when hovering close to a player while spectating.
#[derive(Clone, Debug)]
pub struct SpecNameplateDimState {
    focused_client: Option<usize>,
    alphas: [f32; SPEC_DIM_MAX_CLIENTS],
}

impl Default for SpecNameplateDimState {
    fn default() -> Self {
        Self {
            focused_client: None,
            alphas: [1.0; SPEC_DIM_MAX_CLIENTS],
        }
    }
}

impl SpecNameplateDimState {
    pub fn reset(&mut self) {
        self.focused_client = None;
        self.alphas = [1.0; SPEC_DIM_MAX_CLIENTS];
    }

    /// Computes per-client nameplate alpha multipliers and which nameplate should draw on top.
    pub fn solve(
        &mut self,
        dt_s: f32,
        enabled: bool,
        spec_active: bool,
        cursor_x: f32,
        cursor_y: f32,
        plates: &[NameplateBounds],
    ) -> SpecNameplateDimResult {
        let dt = dt_s.clamp(0.0, 0.25);
        if !enabled || !spec_active || plates.is_empty() {
            self.focused_client = None;
            return self.step_toward_targets(dt, None, &[]);
        }

        let focused = self.pick_focused(cursor_x, cursor_y, plates);
        self.focused_client = focused;
        self.step_toward_targets(dt, focused, plates)
    }

    fn pick_focused(
        &self,
        cursor_x: f32,
        cursor_y: f32,
        plates: &[NameplateBounds],
    ) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for p in plates {
            let d_tee = ((p.anchor_x - cursor_x).powi(2) + (p.anchor_y - cursor_y).powi(2)).sqrt();
            let d_box = dist_to_rect(cursor_x, cursor_y, p.x, p.y, p.w, p.h);
            let mut dist = d_tee.min(d_box);
            if dist > SPEC_DIM_HOVER_RADIUS {
                continue;
            }
            if self.focused_client == Some(p.client_id) {
                dist -= SPEC_DIM_HYSTERESIS;
            }
            if best.is_none_or(|(_, best_d)| dist < best_d) {
                best = Some((p.client_id, dist));
            }
        }
        best.map(|(cid, _)| cid)
    }

    fn step_toward_targets(
        &mut self,
        dt: f32,
        focused: Option<usize>,
        plates: &[NameplateBounds],
    ) -> SpecNameplateDimResult {
        let mut targets = [1.0f32; SPEC_DIM_MAX_CLIENTS];
        if let Some(focus_id) = focused
            && let Some(focus_plate) = plates.iter().find(|p| p.client_id == focus_id)
        {
            for p in plates {
                if p.client_id == focus_id || p.client_id >= SPEC_DIM_MAX_CLIENTS {
                    continue;
                }
                if rects_overlap(focus_plate, p, SPEC_DIM_RECT_PAD) {
                    targets[p.client_id] = SPEC_DIM_TARGET_ALPHA;
                }
            }
        }

        let t = (SPEC_DIM_SMOOTH_RATE * dt).min(1.0);
        for i in 0..SPEC_DIM_MAX_CLIENTS {
            self.alphas[i] += (targets[i] - self.alphas[i]) * t;
        }
        SpecNameplateDimResult {
            focused_client: focused,
            alphas: self.alphas,
        }
    }
}

fn dist_to_rect(px: f32, py: f32, rx: f32, ry: f32, rw: f32, rh: f32) -> f32 {
    let dx = if px < rx {
        rx - px
    } else if px > rx + rw {
        px - (rx + rw)
    } else {
        0.0
    };
    let dy = if py < ry {
        ry - py
    } else if py > ry + rh {
        py - (ry + rh)
    } else {
        0.0
    };
    (dx * dx + dy * dy).sqrt()
}

fn rects_overlap(a: &NameplateBounds, b: &NameplateBounds, pad: f32) -> bool {
    a.x - pad < b.x + b.w
        && a.x + a.w + pad > b.x
        && a.y - pad < b.y + b.h
        && a.y + a.h + pad > b.y
}

/// Formats latency for the numeric nameplate ping style (`{ping}ms` or `{ping}`).
pub fn format_nameplate_ping_ms(ping: i32, hide_ms: bool) -> String {
    let val = ping.max(0);
    if hide_ms {
        val.to_string()
    } else {
        format!("{val}ms")
    }
}

/// Maps latency in milliseconds to active signal bars (`0..=4`).
pub fn nameplate_ping_signal_bars(ping: i32) -> usize {
    if ping < 0 {
        0
    } else if ping <= 50 {
        4
    } else if ping <= 100 {
        3
    } else if ping <= 180 {
        2
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ping_ms_formats_non_negative_with_optional_suffix() {
        assert_eq!(format_nameplate_ping_ms(0, false), "0ms");
        assert_eq!(format_nameplate_ping_ms(42, false), "42ms");
        assert_eq!(format_nameplate_ping_ms(-5, false), "0ms");
        assert_eq!(format_nameplate_ping_ms(0, true), "0");
        assert_eq!(format_nameplate_ping_ms(42, true), "42");
        assert_eq!(format_nameplate_ping_ms(-5, true), "0");
    }

    #[test]
    fn signal_bars_map_latency_thresholds() {
        assert_eq!(nameplate_ping_signal_bars(-1), 0);
        assert_eq!(nameplate_ping_signal_bars(0), 4);
        assert_eq!(nameplate_ping_signal_bars(50), 4);
        assert_eq!(nameplate_ping_signal_bars(51), 3);
        assert_eq!(nameplate_ping_signal_bars(100), 3);
        assert_eq!(nameplate_ping_signal_bars(101), 2);
        assert_eq!(nameplate_ping_signal_bars(180), 2);
        assert_eq!(nameplate_ping_signal_bars(181), 1);
    }

    #[test]
    fn spec_dim_only_dims_overlapping_plates_near_hovered_tee() {
        let mut state = SpecNameplateDimState::default();
        let plates = [
            NameplateBounds {
                client_id: 0,
                x: 90.0,
                y: 60.0,
                w: 50.0,
                h: 20.0,
                anchor_x: 115.0,
                anchor_y: 110.0,
            },
            NameplateBounds {
                client_id: 1,
                x: 100.0,
                y: 64.0,
                w: 55.0,
                h: 20.0,
                anchor_x: 127.0,
                anchor_y: 115.0,
            },
            NameplateBounds {
                client_id: 2,
                x: 400.0,
                y: 60.0,
                w: 50.0,
                h: 20.0,
                anchor_x: 425.0,
                anchor_y: 110.0,
            },
        ];
        let mut res = state.solve(0.1, true, true, 114.0, 110.0, &plates);
        for _ in 0..10 {
            res = state.solve(0.1, true, true, 114.0, 110.0, &plates);
        }
        assert_eq!(res.focused_client, Some(0));
        assert!((res.alphas[0] - 1.0).abs() < 0.01);
        assert!(res.alphas[1] < 0.25);
        assert!((res.alphas[2] - 1.0).abs() < 0.01);
    }
}
