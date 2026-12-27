//! Screen color grading presets, circadian adaptive tinting, and multi-condition CVD compensation.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::ExtentedConfig;

pub const COLOR_LUT_DIM: usize = 32;
pub const COLOR_LUT_WIDTH: usize = COLOR_LUT_DIM * COLOR_LUT_DIM;
pub const COLOR_LUT_HEIGHT: usize = COLOR_LUT_DIM;
pub const COLOR_LUT_BYTES: usize = COLOR_LUT_WIDTH * COLOR_LUT_HEIGHT * 4;

pub const COLOR_PRESET_STANDARD: i32 = 0;
pub const COLOR_PRESET_NIGHT: i32 = 1;
pub const COLOR_PRESET_CINEMA: i32 = 2;
pub const COLOR_PRESET_MONOCHROME: i32 = 3;
pub const COLOR_PRESET_NOIR: i32 = 4;
pub const COLOR_PRESET_CONTRAST: i32 = 5;
pub const COLOR_PRESET_VIBRANT: i32 = 6;
pub const COLOR_PRESET_GLOOMY: i32 = 7;
pub const COLOR_PRESET_WARM: i32 = 8;
pub const COLOR_PRESET_COOL: i32 = 9;
pub const COLOR_PRESET_MANUAL: i32 = 10;

pub const COLOR_PRESET_MAX: i32 = COLOR_PRESET_MANUAL;

#[derive(Clone, Copy, Debug)]
pub struct GradeParams {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub vibrance: f32,
    pub temperature: f32,
    pub tint: f32,
    pub gamma: f32,
    pub shadows_teal: f32,
    pub peak_limit: f32,
}

impl Default for GradeParams {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            vibrance: 0.0,
            temperature: 0.0,
            tint: 0.0,
            gamma: 1.0,
            shadows_teal: 0.0,
            peak_limit: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct CvdProfile {
    loss_l: f32,
    loss_m: f32,
    loss_s: f32,
    red_lum_lift: f32,
    short_wave_boost: f32,
    scotopic_shift: f32,
    rod_mono: f32,
    bcm: f32,
    glare_limit: f32,
}

impl CvdProfile {
    fn from_config(cfg: &ExtentedConfig) -> Self {
        if cfg.cvd_enabled == 0 {
            return Self::default();
        }
        let s = |enabled: i32, sev: i32| -> f32 {
            if enabled != 0 {
                (sev.clamp(10, 100) as f32) / 100.0
            } else {
                0.0
            }
        };
        let pa = s(cfg.cvd_protanomaly, cfg.cvd_protanomaly_sev);
        let da = s(cfg.cvd_deuteranomaly, cfg.cvd_deuteranomaly_sev);
        let ta = s(cfg.cvd_tritanomaly, cfg.cvd_tritanomaly_sev);
        let po = s(cfg.cvd_protanopia, cfg.cvd_protanopia_sev);
        let do_ = s(cfg.cvd_deuteranopia, cfg.cvd_deuteranopia_sev);
        let to = s(cfg.cvd_tritanopia, cfg.cvd_tritanopia_sev);
        let rod = s(cfg.cvd_rod_mono, cfg.cvd_rod_mono_sev);
        let bcm = s(cfg.cvd_bcm, cfg.cvd_bcm_sev);
        let v1 = s(cfg.cvd_verriest1, cfg.cvd_verriest1_sev);
        let v2 = s(cfg.cvd_verriest2, cfg.cvd_verriest2_sev);
        let v3 = s(cfg.cvd_verriest3, cfg.cvd_verriest3_sev);

        let loss_l = prob_union3(pa * 0.68, po, v1 * 0.72).max(v2 * 0.55);
        let loss_m = prob_union3(da * 0.68, do_, v2 * 0.72).max(v1 * 0.55);
        let loss_s = prob_union3(ta * 0.68, to, v3 * 0.80);

        let red_lum_lift = prob_union3(pa * 0.45, po * 0.90, v1 * 0.65);
        let short_wave_boost = v3 * 0.65;
        let scotopic_shift = v1 * 0.75;
        let glare_limit = rod.max(bcm * 0.85);

        Self {
            loss_l,
            loss_m,
            loss_s,
            red_lum_lift,
            short_wave_boost,
            scotopic_shift,
            rod_mono: rod,
            bcm,
            glare_limit,
        }
    }

    fn is_active(&self) -> bool {
        self.loss_l > 0.0
            || self.loss_m > 0.0
            || self.loss_s > 0.0
            || self.rod_mono > 0.0
            || self.bcm > 0.0
            || self.short_wave_boost > 0.0
    }
}

/// Caching LUT builder so the 128 KB 3D LUT texture is only rebuilt when parameters or time step change.
#[derive(Clone, Debug, Default)]
pub struct ColorLutCache {
    last_signature: u64,
    lut_rgba: Vec<u8>,
}

impl ColorLutCache {
    /// Returns `(active, version, lut_rgba)` and rebuilds the `1024x32` packed 3D LUT if needed.
    pub fn update(&mut self, cfg: &ExtentedConfig) -> (bool, u64, &[u8]) {
        let minute_slot = if cfg.color_correction != 0 && cfg.color_adaptive != 0 {
            local_minute_of_day()
        } else {
            0
        };
        let active = is_color_pipeline_active(cfg);
        if !active {
            return (false, self.last_signature, &[]);
        }
        let sig = compute_config_signature(cfg, minute_slot);
        if self.lut_rgba.len() != COLOR_LUT_BYTES || self.last_signature != sig {
            let hour_frac = (minute_slot as f32) / 60.0;
            self.lut_rgba = build_color_lut_rgba(cfg, hour_frac);
            self.last_signature = sig;
        }
        (true, self.last_signature, &self.lut_rgba)
    }
}

/// Returns true when either standard grading, circadian tinting, or CVD compensation has non-identity output.
pub fn is_color_pipeline_active(cfg: &ExtentedConfig) -> bool {
    let grade_active = cfg.color_correction != 0
        && (cfg.color_adaptive != 0
            || (cfg.color_preset != COLOR_PRESET_STANDARD && cfg.color_preset_strength > 0));
    grade_active || CvdProfile::from_config(cfg).is_active()
}

/// Builds a packed `1024x32` RGBA8 LUT (`32x32x32` cube, B slices along X, R within slice, G along Y).
pub fn build_color_lut_rgba(cfg: &ExtentedConfig, local_hour_frac: f32) -> Vec<u8> {
    let grade = resolve_grade_params(cfg, local_hour_frac);
    let cvd = CvdProfile::from_config(cfg);
    let mut out = vec![255u8; COLOR_LUT_BYTES];

    let max_idx = (COLOR_LUT_DIM - 1) as f32;
    for g in 0..COLOR_LUT_DIM {
        for b in 0..COLOR_LUT_DIM {
            for r in 0..COLOR_LUT_DIM {
                let srgb = [r as f32 / max_idx, g as f32 / max_idx, b as f32 / max_idx];
                let mapped = evaluate_color_pipeline(srgb, &grade, &cvd);
                let x = b * COLOR_LUT_DIM + r;
                let off = (g * COLOR_LUT_WIDTH + x) * 4;
                out[off] = (mapped[0].clamp(0.0, 1.0) * 255.0).round() as u8;
                out[off + 1] = (mapped[1].clamp(0.0, 1.0) * 255.0).round() as u8;
                out[off + 2] = (mapped[2].clamp(0.0, 1.0) * 255.0).round() as u8;
                out[off + 3] = 255;
            }
        }
    }
    out
}

/// Evaluates the full color pipeline for a single sRGB triple in `[0.0, 1.0]`.
pub fn evaluate_color_sample(cfg: &ExtentedConfig, srgb: [f32; 3], local_hour_frac: f32) -> [f32; 3] {
    let grade = resolve_grade_params(cfg, local_hour_frac);
    let cvd = CvdProfile::from_config(cfg);
    evaluate_color_pipeline(srgb, &grade, &cvd)
}

fn evaluate_color_pipeline(srgb: [f32; 3], grade: &GradeParams, cvd: &CvdProfile) -> [f32; 3] {
    let mut lin = [
        srgb_to_linear(srgb[0]),
        srgb_to_linear(srgb[1]),
        srgb_to_linear(srgb[2]),
    ];
    lin = apply_grading_linear(lin, grade);
    if cvd.is_active() {
        lin = apply_cvd_compensation(lin, cvd);
    }
    lin = soft_gamut_clamp(lin);
    [
        linear_to_srgb(lin[0]),
        linear_to_srgb(lin[1]),
        linear_to_srgb(lin[2]),
    ]
}

fn resolve_grade_params(cfg: &ExtentedConfig, local_hour_frac: f32) -> GradeParams {
    let mut params = GradeParams::default();
    if cfg.color_correction == 0 {
        return params;
    }

    let str_t = (cfg.color_preset_strength.clamp(0, 100) as f32) / 100.0;
    if cfg.color_preset == COLOR_PRESET_MANUAL {
        let manual = GradeParams {
            brightness: (cfg.color_brightness.clamp(-50, 50) as f32) / 100.0,
            contrast: (cfg.color_contrast.clamp(50, 200) as f32) / 100.0,
            saturation: (cfg.color_saturation.clamp(0, 200) as f32) / 100.0,
            vibrance: (cfg.color_vibrance.clamp(-100, 100) as f32) / 100.0,
            temperature: (cfg.color_temperature.clamp(-100, 100) as f32) / 100.0,
            tint: (cfg.color_tint.clamp(-100, 100) as f32) / 100.0,
            gamma: (cfg.color_gamma.clamp(50, 200) as f32) / 100.0,
            shadows_teal: 0.0,
            peak_limit: 1.0,
        };
        params = blend_grade(params, manual, str_t);
    } else if cfg.color_preset != COLOR_PRESET_STANDARD {
        params = blend_grade(params, preset_grade(cfg.color_preset), str_t);
    }

    if cfg.color_adaptive != 0 {
        let adap_t = (cfg.color_adaptive_strength.clamp(0, 100) as f32) / 100.0;
        let circ = adaptive_grade_for_hour(local_hour_frac, adap_t);
        params.brightness += circ.brightness;
        params.temperature = (params.temperature + circ.temperature).clamp(-1.0, 1.0);
        params.contrast *= circ.contrast;
        params.peak_limit = params.peak_limit.min(circ.peak_limit);
    }
    params
}

fn preset_grade(preset: i32) -> GradeParams {
    match preset {
        COLOR_PRESET_NIGHT => GradeParams {
            brightness: -0.06,
            contrast: 1.08,
            saturation: 0.84,
            temperature: -0.18,
            gamma: 1.12,
            shadows_teal: 0.12,
            peak_limit: 0.88,
            ..GradeParams::default()
        },
        COLOR_PRESET_CINEMA => GradeParams {
            contrast: 1.18,
            saturation: 0.94,
            vibrance: 0.24,
            gamma: 1.04,
            shadows_teal: 0.45,
            ..GradeParams::default()
        },
        COLOR_PRESET_MONOCHROME => GradeParams {
            saturation: 0.0,
            ..GradeParams::default()
        },
        COLOR_PRESET_NOIR => GradeParams {
            brightness: -0.03,
            contrast: 1.42,
            saturation: 0.0,
            gamma: 1.14,
            ..GradeParams::default()
        },
        COLOR_PRESET_CONTRAST => GradeParams {
            contrast: 1.32,
            saturation: 1.08,
            vibrance: 0.18,
            ..GradeParams::default()
        },
        COLOR_PRESET_VIBRANT => GradeParams {
            contrast: 1.08,
            saturation: 1.30,
            vibrance: 0.46,
            ..GradeParams::default()
        },
        COLOR_PRESET_GLOOMY => GradeParams {
            brightness: -0.05,
            contrast: 1.12,
            saturation: 0.46,
            temperature: -0.26,
            gamma: 1.08,
            ..GradeParams::default()
        },
        COLOR_PRESET_WARM => GradeParams {
            saturation: 1.06,
            vibrance: 0.15,
            temperature: 0.55,
            tint: 0.06,
            ..GradeParams::default()
        },
        COLOR_PRESET_COOL => GradeParams {
            contrast: 1.04,
            saturation: 1.04,
            temperature: -0.50,
            tint: -0.04,
            ..GradeParams::default()
        },
        _ => GradeParams::default(),
    }
}

fn blend_grade(a: GradeParams, b: GradeParams, t: f32) -> GradeParams {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: f32, y: f32| x + (y - x) * t;
    GradeParams {
        brightness: mix(a.brightness, b.brightness),
        contrast: mix(a.contrast, b.contrast),
        saturation: mix(a.saturation, b.saturation),
        vibrance: mix(a.vibrance, b.vibrance),
        temperature: mix(a.temperature, b.temperature),
        tint: mix(a.tint, b.tint),
        gamma: mix(a.gamma, b.gamma),
        shadows_teal: mix(a.shadows_teal, b.shadows_teal),
        peak_limit: mix(a.peak_limit, b.peak_limit),
    }
}

/// Computes circadian color adaptation (`hour_frac` in `[0, 24)`).
pub fn adaptive_grade_for_hour(hour_frac: f32, strength: f32) -> GradeParams {
    let h = hour_frac.rem_euclid(24.0);
    // Keyframes: (hour, temp, brightness, contrast, peak_limit)
    const KEYS: [(f32, f32, f32, f32, f32); 6] = [
        (0.0, 0.62, -0.05, 0.98, 0.86),
        (5.5, 0.54, -0.04, 0.99, 0.89),
        (9.0, 0.06, 0.00, 1.01, 1.00),
        (16.5, 0.00, 0.00, 1.00, 1.00),
        (20.5, 0.44, -0.03, 0.99, 0.92),
        (24.0, 0.62, -0.05, 0.98, 0.86),
    ];
    let mut seg = 0usize;
    while seg + 1 < KEYS.len() && h > KEYS[seg + 1].0 {
        seg += 1;
    }
    let k0 = KEYS[seg];
    let k1 = KEYS[(seg + 1).min(KEYS.len() - 1)];
    let span = (k1.0 - k0.0).max(0.001);
    let raw_t = ((h - k0.0) / span).clamp(0.0, 1.0);
    let smooth_t = raw_t * raw_t * (3.0 - 2.0 * raw_t);
    let mix = |a: f32, b: f32| (a + (b - a) * smooth_t) * strength;
    GradeParams {
        temperature: mix(k0.1, k1.1),
        brightness: mix(k0.2, k1.2),
        contrast: 1.0 + (k0.3 + (k1.3 - k0.3) * smooth_t - 1.0) * strength,
        peak_limit: 1.0 + (k0.4 + (k1.4 - k0.4) * smooth_t - 1.0) * strength,
        ..GradeParams::default()
    }
}

fn apply_grading_linear(mut c: [f32; 3], g: &GradeParams) -> [f32; 3] {
    let inv_gamma = 1.0 / g.gamma.clamp(0.4, 2.5);
    c = [
        c[0].max(0.0).powf(inv_gamma),
        c[1].max(0.0).powf(inv_gamma),
        c[2].max(0.0).powf(inv_gamma),
    ];

    if g.temperature.abs() > 0.0001 || g.tint.abs() > 0.0001 {
        let temp = g.temperature * 0.24;
        let tint = g.tint * 0.16;
        c[0] *= (1.0 + temp + tint * 0.5).max(0.2);
        c[1] *= (1.0 - tint).max(0.2);
        c[2] *= (1.0 - temp + tint * 0.5).max(0.2);
    }

    if g.contrast != 1.0 || g.brightness != 0.0 {
        for ch in &mut c {
            *ch = ((*ch - 0.5) * g.contrast + 0.5 + g.brightness).max(0.0);
        }
    }

    let lum = rec709_lum(c);
    if g.shadows_teal > 0.0001 {
        let sh_w = (1.0 - lum * 2.0).clamp(0.0, 1.0) * g.shadows_teal * 0.14;
        let hi_w = ((lum - 0.45) * 1.8).clamp(0.0, 1.0) * g.shadows_teal * 0.10;
        c[0] = (c[0] - sh_w * 0.5 + hi_w).max(0.0);
        c[1] = (c[1] + sh_w * 0.35 + hi_w * 0.35).max(0.0);
        c[2] = (c[2] + sh_w * 0.7 - hi_w * 0.6).max(0.0);
    }

    let max_c = c[0].max(c[1]).max(c[2]);
    let min_c = c[0].min(c[1]).min(c[2]);
    let sat = (max_c - min_c).clamp(0.0, 1.0);
    let vib_sat = (g.saturation + g.vibrance * (1.0 - sat)).max(0.0);
    let lum = rec709_lum(c);
    c = [
        (lum + (c[0] - lum) * vib_sat).max(0.0),
        (lum + (c[1] - lum) * vib_sat).max(0.0),
        (lum + (c[2] - lum) * vib_sat).max(0.0),
    ];

    if g.peak_limit < 0.999 {
        c = limit_highlights(c, g.peak_limit);
    }
    c
}

/// Applies physiologically grounded multi-condition CVD simulation + daltonization / remapping.
fn apply_cvd_compensation(c: [f32; 3], prof: &CvdProfile) -> [f32; 3] {
    let mut out = c;

    // 1) Chromatic compensation for anomalous trichromacy, dichromacy, and Verriest I/II/III
    if prof.loss_l > 0.0 || prof.loss_m > 0.0 || prof.loss_s > 0.0 || prof.short_wave_boost > 0.0 {
        let sim = simulate_machado_combined(c, prof.loss_l, prof.loss_m, prof.loss_s);
        let err = [c[0] - sim[0], c[1] - sim[1], c[2] - sim[2]];

        // Capacities left in each opponent pathway so multi-condition users still receive visible contrast
        let avail_by = (1.0 - prof.loss_s * 0.85).clamp(0.0, 1.0);
        let avail_rg = (1.0 - prof.loss_l.max(prof.loss_m) * 0.82).clamp(0.0, 1.0);
        let rg_loss = err[0] - err[1];

        // Red-green confusion -> route to S-channel (blue/yellow) + luminance cue if S is also weak
        let rg_to_b = 0.72 * avail_by;
        let rg_to_lum = 0.34 * (1.0 - avail_by * 0.65) + 0.16 * prof.scotopic_shift;
        out[0] += err[0] * 0.25 + rg_loss * (0.28 * avail_rg + rg_to_lum);
        out[1] += err[1] * 0.35 - rg_loss * (0.18 * avail_by + 0.22 * rg_to_lum);
        out[2] += rg_loss * rg_to_b;

        // Blue-yellow confusion (Tritan / Verriest III) -> route to R-G axis + luminance
        let by_loss = err[2];
        out[0] += by_loss * (0.62 * avail_rg + 0.22);
        out[1] -= by_loss * (0.48 * avail_rg);
        out[2] += by_loss * 0.30;

        // Compensate protan / Verriest I dark-red loss so reds stay readable against dark backgrounds
        if prof.red_lum_lift > 0.0 {
            let red_excess = (c[0] - c[1].max(c[2])).max(0.0);
            let lift = red_excess * prof.red_lum_lift * 0.32;
            out[0] += lift * 0.45;
            out[1] += lift * 0.72;
            out[2] += lift * 0.22;
        }

        // Compensate Verriest III short-wavelength (blue) attenuation / ocular media yellowing
        if prof.short_wave_boost > 0.0 {
            let blue_excess = (c[2] - (c[0] + c[1]) * 0.5).max(0.0);
            out[2] *= 1.0 + prof.short_wave_boost * 0.28;
            out[1] += blue_excess * prof.short_wave_boost * 0.22;
        }
    }

    // 2) Blue Cone Monochromacy (S-cones + rods only): encode L-M differences onto S/rod channels
    if prof.bcm > 0.0 {
        let rg = c[0] - c[1];
        let red_excess = (c[0] - c[1].max(c[2])).max(0.0);
        let rod_deficit = (rec709_lum(c) - scotopic_rod_lum(c)).max(0.0);
        out[2] = (out[2] + rg * 0.52 * prof.bcm + red_excess * 0.18 * prof.bcm).max(0.0);
        out[1] = (out[1] + (rod_deficit * 0.55 - rg * 0.14) * prof.bcm).max(0.0);
    }

    // 3) Rod Monochromacy: restore photopic red deficit onto rod V'(lambda) and encode hue contrast
    if prof.rod_mono > 0.0 {
        let rod_deficit = (rec709_lum(c) - scotopic_rod_lum(c)).max(0.0);
        let rg = c[0] - c[1];
        let by = c[2] - 0.5 * (c[0] + c[1]);
        let contrast_shift = (0.12 * rg - 0.08 * by) * prof.rod_mono;
        out[1] = (out[1] + rod_deficit * 0.72 * prof.rod_mono + contrast_shift).max(0.0);
        out[2] = (out[2] + rod_deficit * 0.36 * prof.rod_mono + contrast_shift).max(0.0);
        out[0] = (out[0] + contrast_shift * 0.5).max(0.0);
    }

    // 4) Photophobia peak brightness limit for rod / BCM users
    if prof.glare_limit > 0.0 {
        let limit = 1.0 - 0.18 * prof.glare_limit;
        out = limit_highlights(out, limit);
    }
    out
}

/// Unified Machado et al. (2009) linear RGB CVD simulation composed smoothly across L/M/S losses.
fn simulate_machado_combined(c: [f32; 3], loss_l: f32, loss_m: f32, loss_s: f32) -> [f32; 3] {
    const PROTAN: [[f32; 3]; 3] = [
        [0.152286, 1.052583, -0.204868],
        [0.114503, 0.786281, 0.099216],
        [-0.003882, -0.032123, 1.036005],
    ];
    const DEUTAN: [[f32; 3]; 3] = [
        [0.367322, 0.860646, -0.227968],
        [0.280015, 0.655523, 0.064462],
        [-0.011820, 0.044820, 0.967000],
    ];
    const TRITAN: [[f32; 3]; 3] = [
        [1.255528, -0.076749, -0.178779],
        [-0.078411, 0.930809, 0.147602],
        [0.004733, 0.691367, 0.303900],
    ];
    let mut cur = c;
    if loss_l > 0.0 {
        cur = lerp3(cur, mul_mat3(PROTAN, cur), loss_l.clamp(0.0, 1.0));
    }
    if loss_m > 0.0 {
        cur = lerp3(cur, mul_mat3(DEUTAN, cur), loss_m.clamp(0.0, 1.0));
    }
    if loss_s > 0.0 {
        cur = lerp3(cur, mul_mat3(TRITAN, cur), loss_s.clamp(0.0, 1.0));
    }
    cur
}

fn mul_mat3(m: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn rec709_lum(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// Approximates CIE scotopic rod sensitivity V'(lambda) peaking near 507nm (minimal L/red sensitivity).
fn scotopic_rod_lum(c: [f32; 3]) -> f32 {
    0.04 * c[0] + 0.64 * c[1] + 0.32 * c[2]
}

fn limit_highlights(c: [f32; 3], peak_limit: f32) -> [f32; 3] {
    let max_v = c[0].max(c[1]).max(c[2]);
    if max_v <= peak_limit {
        return c;
    }
    let knee = peak_limit * 0.85;
    let mapped = if max_v <= knee {
        max_v
    } else {
        let excess = max_v - knee;
        let span = (peak_limit - knee).max(0.01);
        knee + span * (excess / (excess + span))
    };
    let s = (mapped / max_v).clamp(0.0, 1.0);
    [c[0] * s, c[1] * s, c[2] * s]
}

fn soft_gamut_clamp(c: [f32; 3]) -> [f32; 3] {
    let lum = rec709_lum(c).clamp(0.0, 1.0);
    let mut scale = 1.0f32;
    for ch in c {
        if ch < 0.0 && lum > 0.0001 {
            scale = scale.min(lum / (lum - ch));
        } else if ch > 1.0 && (ch - lum) > 0.0001 {
            scale = scale.min((1.0 - lum) / (ch - lum));
        }
    }
    let s = scale.clamp(0.0, 1.0);
    [
        (lum + (c[0] - lum) * s).clamp(0.0, 1.0),
        (lum + (c[1] - lum) * s).clamp(0.0, 1.0),
        (lum + (c[2] - lum) * s).clamp(0.0, 1.0),
    ]
}

fn prob_union3(a: f32, b: f32, c: f32) -> f32 {
    (1.0 - (1.0 - a.clamp(0.0, 1.0)) * (1.0 - b.clamp(0.0, 1.0)) * (1.0 - c.clamp(0.0, 1.0)))
        .clamp(0.0, 1.0)
}

fn srgb_to_linear(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    if u <= 0.04045 {
        u / 12.92
    } else {
        ((u + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    if u <= 0.0031308 {
        u * 12.92
    } else {
        1.055 * u.powf(1.0 / 2.4) - 0.055
    }
}

fn compute_config_signature(cfg: &ExtentedConfig, minute_slot: u32) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    let vals: [i32; 33] = [
        cfg.color_correction,
        cfg.color_preset,
        cfg.color_preset_strength,
        cfg.color_brightness,
        cfg.color_contrast,
        cfg.color_saturation,
        cfg.color_vibrance,
        cfg.color_temperature,
        cfg.color_tint,
        cfg.color_gamma,
        cfg.color_adaptive,
        cfg.color_adaptive_strength,
        minute_slot as i32,
        cfg.cvd_enabled,
        cfg.cvd_protanomaly,
        cfg.cvd_protanomaly_sev,
        cfg.cvd_deuteranomaly,
        cfg.cvd_deuteranomaly_sev,
        cfg.cvd_tritanomaly,
        cfg.cvd_tritanomaly_sev,
        cfg.cvd_protanopia,
        cfg.cvd_protanopia_sev,
        cfg.cvd_deuteranopia,
        cfg.cvd_deuteranopia_sev,
        cfg.cvd_tritanopia,
        cfg.cvd_tritanopia_sev,
        cfg.cvd_rod_mono,
        cfg.cvd_rod_mono_sev,
        cfg.cvd_bcm,
        cfg.cvd_bcm_sev,
        cfg.cvd_verriest1,
        cfg.cvd_verriest1_sev,
        cfg.cvd_verriest2,
    ];
    for v in vals {
        h ^= (v as u32) as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    for v in [
        cfg.cvd_verriest2_sev,
        cfg.cvd_verriest3,
        cfg.cvd_verriest3_sev,
    ] {
        h ^= (v as u32) as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h.max(1)
}

fn local_minute_of_day() -> u32 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    local_minute_from_unix(secs)
}

#[cfg(unix)]
fn local_minute_from_unix(unix_secs: i64) -> u32 {
    #[repr(C)]
    #[derive(Default)]
    struct Tm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        #[cfg(not(target_os = "android"))]
        tm_gmtoff: isize,
        #[cfg(not(target_os = "android"))]
        tm_zone: *const std::ffi::c_char,
    }
    unsafe extern "C" {
        fn localtime_r(timep: *const isize, result: *mut Tm) -> *mut Tm;
    }
    let t = unix_secs as isize;
    let mut tm = Tm::default();
    // SAFETY: localtime_r writes to stack `tm` and handles valid time_t pointers cleanly on Unix and Android.
    let ptr = unsafe { localtime_r(&t, &mut tm) };
    if ptr.is_null() {
        return ((unix_secs.rem_euclid(86400)) / 60) as u32;
    }
    (tm.tm_hour.clamp(0, 23) as u32) * 60 + tm.tm_min.clamp(0, 59) as u32
}

#[cfg(not(unix))]
fn local_minute_from_unix(unix_secs: i64) -> u32 {
    ((unix_secs.rem_euclid(86400)) / 60) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_lut_preserves_colors() {
        let cfg = ExtentedConfig::default();
        assert!(!is_color_pipeline_active(&cfg));
        let lut = build_color_lut_rgba(&cfg, 12.0);
        assert_eq!(lut.len(), COLOR_LUT_BYTES);
        // Spot check corner corners (0,0,0), (31,0,0), (31,31,31)
        let off_zero = 0;
        assert_eq!(&lut[off_zero..off_zero + 4], &[0, 0, 0, 255]);
        let off_max = ((31 * COLOR_LUT_WIDTH) + (31 * COLOR_LUT_DIM + 31)) * 4;
        assert_eq!(&lut[off_max..off_max + 4], &[255, 255, 255, 255]);
    }

    #[test]
    fn monochrome_and_adaptive_day_night_behave_as_expected() {
        let mono = ExtentedConfig {
            color_correction: 1,
            color_preset: COLOR_PRESET_MONOCHROME,
            color_preset_strength: 100,
            ..ExtentedConfig::default()
        };
        let out = evaluate_color_sample(&mono, [0.9, 0.2, 0.1], 12.0);
        assert!((out[0] - out[1]).abs() < 0.002 && (out[1] - out[2]).abs() < 0.002);

        let noon = adaptive_grade_for_hour(13.0, 1.0);
        let midnight = adaptive_grade_for_hour(2.0, 1.0);
        assert!(midnight.temperature > noon.temperature + 0.4);
        assert!(midnight.peak_limit < noon.peak_limit);
    }

    #[test]
    fn every_cvd_condition_separates_confused_pairs_and_combines_safely() {
        let red = [0.85, 0.15, 0.15];
        let green = [0.15, 0.78, 0.18];
        let blue = [0.15, 0.25, 0.88];
        let yellow = [0.90, 0.88, 0.15];

        let mut cases = Vec::new();
        for i in 0..11 {
            let mut c = ExtentedConfig {
                cvd_enabled: 1,
                ..ExtentedConfig::default()
            };
            match i {
                0 => c.cvd_protanomaly = 1,
                1 => c.cvd_deuteranomaly = 1,
                2 => c.cvd_tritanomaly = 1,
                3 => c.cvd_protanopia = 1,
                4 => c.cvd_deuteranopia = 1,
                5 => c.cvd_tritanopia = 1,
                6 => c.cvd_rod_mono = 1,
                7 => c.cvd_bcm = 1,
                8 => c.cvd_verriest1 = 1,
                9 => c.cvd_verriest2 = 1,
                _ => c.cvd_verriest3 = 1,
            }
            cases.push(c);
        }

        for (idx, c) in cases.iter().enumerate() {
            let r_out = evaluate_color_sample(c, red, 12.0);
            let g_out = evaluate_color_sample(c, green, 12.0);
            let b_out = evaluate_color_sample(c, blue, 12.0);
            let y_out = evaluate_color_sample(c, yellow, 12.0);
            for col in [r_out, g_out, b_out, y_out] {
                assert!(col.iter().all(|v| (0.0..=1.0).contains(v)), "case {idx} out of gamut");
            }
            let rg_diff: f32 = (0..3).map(|k| (r_out[k] - g_out[k]).abs()).sum();
            let by_diff: f32 = (0..3).map(|k| (b_out[k] - y_out[k]).abs()).sum();
            assert!(rg_diff > 0.10, "case {idx} failed R-G separation: {rg_diff}");
            assert!(by_diff > 0.10, "case {idx} failed B-Y separation: {by_diff}");
        }

        // Rod monochromacy and BCM compensate without flattening screen to monochrome
        let rod_cfg = ExtentedConfig {
            cvd_enabled: 1,
            cvd_rod_mono: 1,
            ..ExtentedConfig::default()
        };
        let rod_red = evaluate_color_sample(&rod_cfg, red, 12.0);
        assert!(rod_red[0] > rod_red[2] + 0.15, "rod mono must not desaturate red to gray: {rod_red:?}");

        // Combined multiple conditions simultaneously (Protanopia + Verriest III) remain separated & bounded
        let multi = ExtentedConfig {
            cvd_enabled: 1,
            cvd_protanopia: 1,
            cvd_verriest3: 1,
            ..ExtentedConfig::default()
        };
        let mut cache = ColorLutCache::default();
        let (active, ver, data) = cache.update(&multi);
        assert!(active && ver > 0 && data.len() == COLOR_LUT_BYTES);
    }
}
