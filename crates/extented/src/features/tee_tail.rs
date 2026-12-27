//! Motion trail ("Tee tail") history, ribbon geometry, and visual styles (`re_tee_tail*`).

use std::f32::consts::TAU;

use renet_game::vmath::{Vec2, distance, dot, mix, normalize};
use renet_graphics::{ColorRgba, FreeformItem, Graphics, LineItem};
use renet_protocol::system::MAX_CLIENTS;
use renet_ui::color::{ColorHsla, hsl_to_rgb};

use super::info_panel::unpack_hsla_color;
use super::vector_fx::{
    draw_vector_snowflake, draw_vector_star, emit_rotated_quad, emit_segment_quad, hash01,
    mix_white as mix_to_white_alpha,
};
use crate::config::ExtentedConfig;

pub const TEE_TAIL_COLOR_SOLID: i32 = 0;
pub const TEE_TAIL_COLOR_TEE: i32 = 1;
pub const TEE_TAIL_COLOR_RGB: i32 = 2;
pub const TEE_TAIL_COLOR_SPEED: i32 = 3;

pub const TEE_TAIL_STYLE_SIMPLE: i32 = 0;
pub const TEE_TAIL_STYLE_SPARKLE_PIXELS: i32 = 1;
pub const TEE_TAIL_STYLE_NEON_GLOW: i32 = 2;
pub const TEE_TAIL_STYLE_HELIX: i32 = 3;
pub const TEE_TAIL_STYLE_PLASMA_ORBS: i32 = 4;
pub const TEE_TAIL_STYLE_NEW_YEAR: i32 = 5;
pub const TEE_TAIL_STYLE_CONSTELLATION: i32 = 6;

const HISTORY_LEN: usize = 200;
const SEGMENT_GAP_LIMIT: f32 = 120.0;

#[derive(Clone, Copy, Debug, Default)]
struct HistorySample {
    pos: Vec2,
    tick: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct TrailNode {
    pub pos: Vec2,
    pub unmoved_pos: Vec2,
    pub tick: i32,
    pub col: ColorRgba,
    pub width: f32,
    pub base_width: f32,
    pub taper_scale: f32,
    pub top: Vec2,
    pub bot: Vec2,
    pub flip: bool,
}

/// Input data needed to sample and draw one tee's tail for the current frame.
pub struct TeeTailInput<'a> {
    pub client_id: usize,
    pub active: bool,
    pub use_pred_history: bool,
    pub game_tick: i32,
    pub pred_tick: i32,
    pub intra_tick: f32,
    pub pred_intra_tick: f32,
    pub render_pos: Vec2,
    pub pred_ticks: &'a [i32; HISTORY_LEN],
    pub pred_positions: &'a [Vec2; HISTORY_LEN],
    pub tee_color: ColorRgba,
    pub alpha_mul: f32,
}

/// Ring-buffer position history for tee tails across all clients.
#[derive(Clone, Debug)]
pub struct TeeTailTracker {
    history: Vec<[HistorySample; HISTORY_LEN]>,
    valid: Vec<bool>,
}

impl Default for TeeTailTracker {
    fn default() -> Self {
        let count = MAX_CLIENTS as usize;
        Self {
            history: vec![[HistorySample::default(); HISTORY_LEN]; count],
            valid: vec![false; count],
        }
    }
}

impl TeeTailTracker {
    pub fn reset(&mut self) {
        for slot in 0..self.history.len() {
            self.clear_client(slot);
        }
    }

    pub fn clear_client(&mut self, client_id: usize) {
        if let Some(samples) = self.history.get_mut(client_id) {
            for s in samples.iter_mut() {
                *s = HistorySample::default();
            }
            self.valid[client_id] = false;
        }
    }

    pub fn render_for_client(
        &mut self,
        gfx: &mut Graphics,
        cfg: &ExtentedConfig,
        input: &TeeTailInput<'_>,
    ) {
        if cfg.tee_tail == 0 || input.client_id >= self.history.len() {
            return;
        }
        if !input.active {
            if self.valid[input.client_id] {
                self.clear_client(input.client_id);
            }
            return;
        }
        self.valid[input.client_id] = true;

        let slot = (input.game_tick.rem_euclid(HISTORY_LEN as i32)) as usize;
        self.history[input.client_id][slot] = HistorySample {
            pos: input.render_pos,
            tick: input.game_tick,
        };

        let (start_tick, intra) = if input.use_pred_history {
            (input.pred_tick, input.pred_intra_tick)
        } else {
            (input.game_tick, input.intra_tick)
        };

        let mut nodes = self.build_nodes(cfg, input, start_tick, intra);
        if nodes.len() < 3 {
            return;
        }

        let time_ticks = start_tick as f32 + intra;
        render_nodes_with_style(gfx, cfg, input.client_id, time_ticks, &mut nodes);
    }

    fn build_nodes(
        &self,
        cfg: &ExtentedConfig,
        input: &TeeTailInput<'_>,
        start_tick: i32,
        intra: f32,
    ) -> Vec<TrailNode> {
        let mut req_len = cfg.tee_tail_length.clamp(5, 200) as usize;
        if !input.use_pred_history {
            req_len += 2;
        }
        let mut nodes = Vec::with_capacity(req_len);
        let mut trail_full = false;

        for i in 0..req_len {
            let pos_tick = start_tick - i as i32;
            let slot = (pos_tick.rem_euclid(HISTORY_LEN as i32)) as usize;
            let pos = if input.use_pred_history {
                if input.pred_ticks[slot] != pos_tick {
                    continue;
                }
                if i + 1 == req_len {
                    trail_full = true;
                }
                input.pred_positions[slot]
            } else {
                let sample = self.history[input.client_id][slot];
                if sample.tick != pos_tick {
                    continue;
                }
                if i + 2 == req_len || i + 3 == req_len {
                    trail_full = true;
                }
                sample.pos
            };
            nodes.push(TrailNode {
                pos,
                unmoved_pos: pos,
                tick: pos_tick,
                col: ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                width: 0.0,
                base_width: 0.0,
                taper_scale: 1.0,
                top: pos,
                bot: pos,
                flip: false,
            });
        }

        let trim = (intra.max(0.0) as usize).min(nodes.len());
        for _ in 0..trim {
            nodes.pop();
        }
        if nodes.len() < 3 {
            return Vec::new();
        }

        nodes[0].pos = input.render_pos;
        if trail_full && nodes.len() >= 2 {
            let last = nodes.len() - 1;
            nodes[last].pos = mix(nodes[last].pos, nodes[last - 1].pos, intra.rem_euclid(1.0));
        }

        colorize_nodes(cfg, input, trim, intra, &mut nodes);
        nodes.dedup_by(|a, b| (a.pos.x - b.pos.x).abs() < 1e-4 && (a.pos.y - b.pos.y).abs() < 1e-4);
        nodes
    }
}

fn colorize_nodes(
    cfg: &ExtentedConfig,
    input: &TeeTailInput<'_>,
    trim: usize,
    intra: f32,
    nodes: &mut [TrailNode],
) {
    let total = nodes.len() - 1 + trim;
    let alpha_base = (cfg.tee_tail_alpha.clamp(1, 100) as f32 / 100.0) * input.alpha_mul;
    let width_base = cfg.tee_tail_width.clamp(0, 20) as f32;
    let solid_col = unpack_hsla_color(cfg.tee_tail_color, 1.0);
    let len_for_hue = cfg.tee_tail_length.max(1) as f32;

    for i in 0..nodes.len() {
        let progress = if i == 0 {
            0.0
        } else if i + 1 == nodes.len() || total <= 1 {
            1.0
        } else {
            ((i as f32 + intra - 1.0) / (total as f32 - 1.0)).clamp(0.0, 1.0)
        };

        let mut col = match cfg.tee_tail_color_mode.clamp(0, 3) {
            TEE_TAIL_COLOR_TEE => input.tee_color,
            TEE_TAIL_COLOR_RGB => {
                let cycle = (1.0 / len_for_hue) * 0.5;
                let hue = (((nodes[i].tick + 6361 * input.client_id as i32) as f32) * cycle)
                    .rem_euclid(1.0);
                hsl_to_rgb(ColorHsla::new(hue, 1.0, 0.5, 1.0))
            }
            TEE_TAIL_COLOR_SPEED => speed_node_color(nodes, i),
            _ => solid_col,
        };

        let fade_scale = if cfg.tee_tail_fade != 0 {
            1.0 - progress
        } else {
            1.0
        };
        let taper_scale = if cfg.tee_tail_taper != 0 {
            1.0 - progress
        } else {
            1.0
        };
        col.a = alpha_base * fade_scale;
        nodes[i].col = col;
        nodes[i].base_width = width_base;
        nodes[i].taper_scale = taper_scale;
        nodes[i].width = width_base * taper_scale;
    }
}

fn speed_node_color(nodes: &[TrailNode], idx: usize) -> ColorRgba {
    let speed = if nodes.len() > 3 {
        let other = if idx < 2 { idx + 2 } else { idx - 2 };
        let dt = (nodes[other].tick - nodes[idx].tick).abs().max(1) as f32;
        distance(nodes[other].unmoved_pos, nodes[idx].unmoved_pos) / dt
    } else {
        0.0
    };
    let packed = 65280u32.wrapping_mul(((speed * speed / 12.5) as u32).saturating_add(1));
    let h = ((packed >> 16) & 0xFF) as f32 / 255.0;
    let s = ((packed >> 8) & 0xFF) as f32 / 255.0;
    let l = ((packed & 0xFF) as f32 / 255.0).max(0.5);
    hsl_to_rgb(ColorHsla::new(h, s, l, 1.0))
}

fn render_nodes_with_style(
    gfx: &mut Graphics,
    cfg: &ExtentedConfig,
    client_id: usize,
    time_ticks: f32,
    nodes: &mut [TrailNode],
) {
    match cfg.tee_tail_style.clamp(0, 6) {
        TEE_TAIL_STYLE_SPARKLE_PIXELS => {
            draw_sparkle_pixels_trail(gfx, cfg, client_id, time_ticks, nodes);
        }
        TEE_TAIL_STYLE_NEON_GLOW => {
            draw_neon_glow_trail(gfx, cfg, client_id, time_ticks, nodes);
        }
        TEE_TAIL_STYLE_HELIX => {
            draw_helix_trail(gfx, cfg, time_ticks, nodes);
        }
        TEE_TAIL_STYLE_PLASMA_ORBS => {
            draw_plasma_orbs_trail(gfx, cfg, time_ticks, nodes);
        }
        TEE_TAIL_STYLE_NEW_YEAR => {
            draw_new_year_trail(gfx, cfg, client_id, time_ticks, nodes);
        }
        TEE_TAIL_STYLE_CONSTELLATION => {
            draw_constellation_trail(gfx, cfg, client_id, time_ticks, nodes);
        }
        _ => {
            compute_simple_ribbon_edges(nodes);
            draw_simple_trail(gfx, cfg.tee_tail_width == 0, nodes);
        }
    }
}

fn compute_simple_ribbon_edges(nodes: &mut [TrailNode]) {
    let count = nodes.len();
    for i in 0..count {
        let pos = nodes[i].pos;
        let prev_pos = if i == 0 {
            pos - normalize(nodes[i + 1].pos - pos)
        } else {
            nodes[i - 1].pos
        };
        let next_pos = if i + 1 == count {
            pos + normalize(pos - nodes[i - 1].pos)
        } else {
            nodes[i + 1].pos
        };

        let next_dir = normalize(next_pos - pos);
        let prev_dir = normalize(pos - prev_pos);
        let normal = Vec2::new(-prev_dir.y, prev_dir.x);
        let mut tangent = normalize(next_dir + prev_dir);
        if tangent.x == 0.0 && tangent.y == 0.0 {
            tangent = normal;
        }
        let perp = Vec2::new(-tangent.y, tangent.x);
        let w = nodes[i].width;
        let denom = dot(normal, perp);
        let scaled = if denom.abs() > 1e-4 { w / denom } else { w };
        let (top_s, bot_s) = if dot(prev_dir, tangent) > 0.0 {
            ((w * 3.0).min(scaled), scaled)
        } else {
            (scaled, (w * 3.0).min(scaled))
        };

        nodes[i].top = pos + perp * top_s;
        nodes[i].bot = pos - perp * bot_s;
        nodes[i].flip = false;

        if dot(prev_dir, next_dir) < -0.25 {
            let det = prev_dir.x * next_dir.y - prev_dir.y * next_dir.x;
            if det >= 0.0 {
                nodes[i].top = pos + tangent * w;
                nodes[i].bot = pos - tangent * w;
            } else {
                nodes[i].top = pos - tangent * w;
                nodes[i].bot = pos + tangent * w;
            }
            if i > 0 {
                nodes[i].flip = true;
            }
        }
    }
}

/// Computes seamless symmetric vertices without bevel flips so additive passes never double-blend at joints.
fn compute_seamless_edges(
    nodes: &mut [TrailNode],
    width_scale: f32,
    min_width: f32,
    soft_taper_pow: f32,
) {
    let count = nodes.len();
    for i in 0..count {
        let pos = nodes[i].pos;
        let dir = if i == 0 {
            normalize(nodes[i + 1].pos - pos)
        } else if i + 1 == count {
            normalize(pos - nodes[i - 1].pos)
        } else {
            let mut sum = normalize(nodes[i + 1].pos - nodes[i - 1].pos);
            if sum.x == 0.0 && sum.y == 0.0 {
                sum = normalize(nodes[i + 1].pos - pos);
            }
            sum
        };
        let perp = Vec2::new(-dir.y, dir.x);
        let taper = if soft_taper_pow > 0.0 {
            nodes[i].taper_scale.max(0.0).powf(soft_taper_pow)
        } else {
            nodes[i].taper_scale
        };
        let half_w = nodes[i].base_width.max(min_width) * taper * width_scale;
        nodes[i].top = pos + perp * half_w;
        nodes[i].bot = pos - perp * half_w;
        nodes[i].flip = false;
    }
}

fn should_skip_segment(nodes: &[TrailNode], i: usize) -> bool {
    let cur = &nodes[i];
    let next = &nodes[i + 1];
    let dist = distance(cur.unmoved_pos, next.unmoved_pos);
    if i > 0 {
        let prev_dist = distance(nodes[i - 1].unmoved_pos, cur.unmoved_pos);
        if (dist - prev_dist).abs() > SEGMENT_GAP_LIMIT {
            return true;
        }
    }
    if i + 2 < nodes.len() {
        let next_dist = distance(next.unmoved_pos, nodes[i + 2].unmoved_pos);
        if (dist - next_dist).abs() > SEGMENT_GAP_LIMIT {
            return true;
        }
    }
    false
}

fn draw_simple_trail(gfx: &mut Graphics, line_mode: bool, nodes: &[TrailNode]) {
    gfx.texture_clear();
    if line_mode {
        gfx.lines_begin();
    } else {
        gfx.quads_begin();
    }
    for i in 0..(nodes.len() - 1) {
        if should_skip_segment(nodes, i) {
            continue;
        }
        let cur = &nodes[i];
        let next = &nodes[i + 1];
        if line_mode {
            gfx.set_color(cur.col);
            gfx.lines_draw(&[LineItem::new(cur.pos.x, cur.pos.y, next.pos.x, next.pos.y)]);
        } else {
            let (top, bot) = if cur.flip {
                (cur.bot, cur.top)
            } else {
                (cur.top, cur.bot)
            };
            gfx.set_color4(next.col, next.col, cur.col, cur.col);
            gfx.quads_draw_freeform(&[FreeformItem::new(
                next.top.x, next.top.y, next.bot.x, next.bot.y, top.x, top.y, bot.x, bot.y,
            )]);
        }
    }
    if line_mode {
        gfx.lines_end();
    } else {
        gfx.quads_end();
    }
}

fn draw_seamless_ribbon_layer(
    gfx: &mut Graphics,
    nodes: &mut [TrailNode],
    width_scale: f32,
    min_width: f32,
    soft_taper_pow: f32,
    alpha_scale: f32,
    white_mix: f32,
) {
    compute_seamless_edges(nodes, width_scale, min_width, soft_taper_pow);
    gfx.quads_begin();
    for i in 0..(nodes.len() - 1) {
        if should_skip_segment(nodes, i) {
            continue;
        }
        let cur = &nodes[i];
        let next = &nodes[i + 1];
        // Avoid self-intersecting bowtie quads on sudden 180-degree reversals.
        let cross = dot(cur.top - cur.pos, next.top - next.pos);
        let (ntop, nbot) = if cross < 0.0 {
            (next.bot, next.top)
        } else {
            (next.top, next.bot)
        };
        let c_cur = mix_to_white_alpha(cur.col, white_mix, alpha_scale);
        let c_next = mix_to_white_alpha(next.col, white_mix, alpha_scale);
        gfx.set_color4(c_next, c_next, c_cur, c_cur);
        gfx.quads_draw_freeform(&[FreeformItem::new(
            ntop.x, ntop.y, nbot.x, nbot.y, cur.top.x, cur.top.y, cur.bot.x, cur.bot.y,
        )]);
    }
    gfx.quads_end();
}

fn draw_sparkle_pixels_trail(
    gfx: &mut Graphics,
    cfg: &ExtentedConfig,
    client_id: usize,
    time_ticks: f32,
    nodes: &mut [TrailNode],
) {
    gfx.texture_clear();
    gfx.blend_additive();
    draw_seamless_ribbon_layer(gfx, nodes, 0.52, 4.5, 0.9, 0.24, 0.1);

    let density = cfg.tee_tail_sparkle_density.clamp(1, 8) as u32;
    let size_mul = cfg.tee_tail_sparkle_size.clamp(50, 250) as f32 / 100.0;
    let spread_mul = cfg.tee_tail_sparkle_spread.clamp(20, 250) as f32 / 100.0;
    let speed_mul = cfg.tee_tail_sparkle_speed.clamp(0, 300) as f32 / 100.0;
    let base_spread = (cfg.tee_tail_width.clamp(0, 20) as f32).max(5.0) * spread_mul;
    let len_f = nodes.len().max(2) as f32;

    gfx.quads_begin();
    for i in 1..(nodes.len() - 1) {
        if should_skip_segment(nodes, i - 1) {
            continue;
        }
        let node = &nodes[i];
        let life = (1.0 - i as f32 / len_f).clamp(0.0, 1.0);
        let age = (time_ticks - node.tick as f32).max(0.0) * speed_mul;
        let taper = if cfg.tee_tail_taper != 0 { life } else { 1.0 };

        for k in 0..density {
            let base_seed = (node.tick as u32)
                .wrapping_mul(73_856_093)
                ^ (client_id as u32).wrapping_mul(19_349_663)
                ^ k.wrapping_mul(83_492_791);
            let h0 = hash01(base_seed ^ 0xA1B2_C3D4);
            let h1 = hash01(base_seed ^ 0x9E37_79B9);
            let h2 = hash01(base_seed ^ 0x517C_C1B7);

            let angle = h0 * TAU;
            let radius = (0.16 + h1 * 0.65) * base_spread * (0.65 + age * 0.045);
            let center = Vec2::new(
                node.pos.x + angle.cos() * radius,
                node.pos.y + angle.sin() * radius - age * 0.18 * h2,
            );
            let twinkle = if speed_mul > 0.0 {
                (0.5 + 0.5 * (time_ticks * 0.34 * speed_mul + h0 * 21.0 + k as f32 * 2.1).sin())
                    .powi(2)
            } else {
                0.75
            };
            let size =
                (1.4 + h2 * 2.3) * (0.45 + (base_spread / spread_mul) * 0.04) * size_mul * (0.35 + 0.65 * taper);
            let rot = h1 * TAU + age * (h2 - 0.5) * 0.25;

            let col = mix_to_white_alpha(node.col, twinkle * 0.72, 0.55 + 0.45 * twinkle);
            gfx.set_color(col);
            emit_rotated_quad(gfx, center, size, size, rot);

            if k == 0 || h2 > 0.65 {
                let star_len = size * (2.2 + 1.3 * twinkle);
                let star_w = (size * 0.34).max(0.9);
                let glint = mix_to_white_alpha(node.col, 0.78, 0.45 + 0.55 * twinkle);
                gfx.set_color(glint);
                emit_rotated_quad(gfx, center, star_len, star_w, rot);
                emit_rotated_quad(gfx, center, star_w, star_len, rot);
            }
        }
    }
    gfx.quads_end();
    gfx.blend_normal();
    gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
}

fn draw_neon_glow_trail(
    gfx: &mut Graphics,
    cfg: &ExtentedConfig,
    client_id: usize,
    time_ticks: f32,
    nodes: &mut [TrailNode],
) {
    gfx.texture_clear();
    gfx.blend_additive();
    // Use proportional taper exponent (0.72 on core) so the inner core fades cleanly to the tip
    // without shrinking prematurely or leaving additive joint seams.
    draw_seamless_ribbon_layer(gfx, nodes, 2.35, 6.0, 1.0, 0.18, 0.05);
    draw_seamless_ribbon_layer(gfx, nodes, 1.0, 5.0, 0.88, 0.62, 0.18);
    draw_seamless_ribbon_layer(gfx, nodes, 0.40, 4.0, 0.72, 0.88, 0.82);

    let w_base = (cfg.tee_tail_width.clamp(0, 20) as f32).max(5.0);
    gfx.quads_begin();
    for i in 1..(nodes.len() - 1) {
        if should_skip_segment(nodes, i - 1) {
            continue;
        }
        let seed = (nodes[i].tick as u32)
            .wrapping_mul(26_544_357)
            ^ (client_id as u32).wrapping_mul(1_597_334_677);
        let h0 = hash01(seed);
        if h0 < 0.75 {
            continue;
        }
        let h1 = hash01(seed ^ 0x1234_5678);
        let side = if h1 < 0.5 { -1.0 } else { 1.0 };
        let offset = (nodes[i].top - nodes[i].pos) * (2.6 * side);
        let spark_pos = nodes[i].pos + offset;
        let pulse = 0.5 + 0.5 * (time_ticks * 0.4 + h0 * 17.0).sin();
        let spark_col = mix_to_white_alpha(nodes[i].col, 0.65, 0.50 + 0.4 * pulse);
        let sz = (1.5 + w_base * 0.12) * (0.6 + 0.5 * pulse);
        gfx.set_color(spark_col);
        emit_rotated_quad(gfx, spark_pos, sz * 1.8, sz * 0.55, h1 * TAU);
    }
    gfx.quads_end();
    gfx.blend_normal();
    gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
}

fn draw_helix_trail(
    gfx: &mut Graphics,
    cfg: &ExtentedConfig,
    time_ticks: f32,
    nodes: &mut [TrailNode],
) {
    let strands = cfg.tee_tail_helix_count.clamp(2, 4) as usize;
    let base_amp = (cfg.tee_tail_width.clamp(0, 20) as f32).max(5.0) * 0.95;
    let strand_w = if strands >= 4 {
        1.55
    } else if strands == 3 {
        1.75
    } else {
        2.0
    };
    let count = nodes.len();

    gfx.texture_clear();
    gfx.blend_additive();
    draw_seamless_ribbon_layer(gfx, nodes, 0.34, 3.0, 1.0, 0.13, 0.25);

    let mut strand = Vec::with_capacity(count);
    for s in 0..strands {
        strand.clear();
        let phase_offset = (s as f32) * (TAU / strands as f32);
        for i in 0..count {
            let dir = if i + 1 < count {
                normalize(nodes[i + 1].pos - nodes[i].pos)
            } else {
                normalize(nodes[i].pos - nodes[i - 1].pos)
            };
            let perp = Vec2::new(-dir.y, dir.x);
            let phase = nodes[i].tick as f32 * 0.48 - time_ticks * 0.08 + phase_offset;
            let amp = (base_amp * nodes[i].taper_scale).max(1.5);
            let depth = 0.68 + 0.32 * phase.cos();
            let mut n = nodes[i];
            n.pos = nodes[i].pos + perp * (phase.sin() * amp);
            n.col.a *= depth;
            n.base_width = (nodes[i].base_width * 0.26).max(strand_w);
            strand.push(n);
        }

        let white_mix = if s == 0 { 0.52 } else { 0.24 };
        draw_seamless_ribbon_layer(gfx, &mut strand, 1.9, 2.2, 0.85, 0.24, 0.08);
        draw_seamless_ribbon_layer(gfx, &mut strand, 0.9, 1.4, 0.85, 0.86, white_mix);
    }

    gfx.blend_normal();
    gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
}

fn draw_plasma_orbs_trail(
    gfx: &mut Graphics,
    cfg: &ExtentedConfig,
    time_ticks: f32,
    nodes: &mut [TrailNode],
) {
    gfx.texture_clear();
    gfx.blend_additive();
    draw_seamless_ribbon_layer(gfx, nodes, 0.42, 4.0, 0.9, 0.16, 0.15);

    let step = if nodes.len() > 45 { 2 } else { 1 };
    let min_w = (cfg.tee_tail_width.clamp(0, 20) as f32).max(5.0) * 0.4;
    gfx.quads_begin();
    let mut i = 1usize;
    while i < nodes.len() - 1 {
        if should_skip_segment(nodes, i - 1) {
            i += step;
            continue;
        }
        let node = &nodes[i];
        let pulse = 0.82 + 0.24 * (time_ticks * 0.22 + node.tick as f32 * 0.65).sin();
        let radius = node.width.max(min_w * node.taper_scale) * 0.78 * pulse;

        gfx.set_color(mix_to_white_alpha(node.col, 0.0, 0.18));
        gfx.draw_circle(node.pos.x, node.pos.y, radius * 1.9, 14);

        gfx.set_color(mix_to_white_alpha(node.col, 0.22, 0.56));
        gfx.draw_circle(node.pos.x, node.pos.y, radius, 14);

        gfx.set_color(mix_to_white_alpha(node.col, 0.82, 0.86));
        gfx.draw_circle(node.pos.x, node.pos.y, radius * 0.42, 10);

        i += step;
    }
    gfx.quads_end();
    gfx.blend_normal();
    gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
}

struct ConstellationStar {
    node_idx: usize,
    pos: Vec2,
    col: ColorRgba,
    age: f32,
    radius: f32,
    rot: f32,
    alpha_mul: f32,
}

fn draw_new_year_trail(
    gfx: &mut Graphics,
    cfg: &ExtentedConfig,
    client_id: usize,
    time_ticks: f32,
    nodes: &mut [TrailNode],
) {
    gfx.texture_clear();
    gfx.blend_additive();
    draw_seamless_ribbon_layer(gfx, nodes, 0.36, 3.0, 0.9, 0.10, 0.60);

    let density = cfg.tee_tail_sparkle_density.clamp(1, 8) as usize;
    let size_mul = cfg.tee_tail_sparkle_size.clamp(50, 250) as f32 / 100.0;
    let spread_mul = cfg.tee_tail_sparkle_spread.clamp(20, 250) as f32 / 100.0;
    let speed_mul = cfg.tee_tail_sparkle_speed.clamp(0, 300) as f32 / 100.0;
    let spread = (cfg.tee_tail_width.clamp(0, 20) as f32).max(6.0) * 1.15 * spread_mul;
    let len_f = nodes.len().max(2) as f32;
    let flake_per_node = (density + 1) / 3;
    let stride = if density <= 2 { 2usize } else { 1usize };

    gfx.quads_begin();
    let mut i = 1usize;
    while i < nodes.len() - 1 {
        if should_skip_segment(nodes, i - 1) {
            i += stride;
            continue;
        }
        let node = &nodes[i];
        let life = (1.0 - i as f32 / len_f).clamp(0.0, 1.0);
        let age = (time_ticks - node.tick as f32).max(0.0);
        let taper = if cfg.tee_tail_taper != 0 { life } else { 1.0 };

        for k in 0..flake_per_node {
            let seed = (node.tick as u32)
                .wrapping_mul(73_856_093)
                ^ (client_id as u32).wrapping_mul(19_349_663)
                ^ (k as u32).wrapping_mul(83_492_791);
            let h0 = hash01(seed ^ 0xA1B2_C3D4);
            let h1 = hash01(seed ^ 0x9E37_79B9);
            let h2 = hash01(seed ^ 0x517C_C1B7);
            let ang = h0 * TAU;
            let rad = (0.15 + h1 * 0.78) * spread * (0.65 + age * 0.025);
            let sway = (time_ticks * 0.12 * speed_mul + h2 * TAU).sin() * 2.5;
            let center = Vec2::new(
                node.pos.x + ang.cos() * rad + sway,
                node.pos.y + ang.sin() * rad + age * (0.18 + 0.15 * h2),
            );
            let appear = (age / 3.0).clamp(0.0, 1.0);
            let radius = (4.2 + h2 * 4.8) * size_mul * (0.35 + 0.65 * taper) * appear;
            let rot = h1 * TAU + age * (h0 - 0.5) * 0.14 * (0.5 + speed_mul);
            let twinkle = 0.72 + 0.28 * (time_ticks * 0.25 * speed_mul + h0 * 17.0).sin();
            let stroke = (radius * 0.16).clamp(0.9, 2.0);
            let glow = mix_to_white_alpha(node.col, 0.55, 0.28 * twinkle * appear);
            let core = mix_to_white_alpha(node.col, 0.88, 0.88 * twinkle * appear);
            draw_vector_snowflake(gfx, center, radius, rot, stroke, glow, core);
        }
        i += stride;
    }
    gfx.quads_end();
    gfx.blend_normal();
    gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
}

fn collect_constellation_stars(
    cfg: &ExtentedConfig,
    client_id: usize,
    time_ticks: f32,
    nodes: &[TrailNode],
) -> Vec<ConstellationStar> {
    let density = cfg.tee_tail_sparkle_density.clamp(1, 8);
    let size_mul = cfg.tee_tail_sparkle_size.clamp(50, 250) as f32 / 100.0;
    let spread_mul = cfg.tee_tail_sparkle_spread.clamp(20, 250) as f32 / 100.0;
    let speed_mul = cfg.tee_tail_sparkle_speed.clamp(0, 300) as f32 / 100.0;
    let spread = (cfg.tee_tail_width.clamp(0, 20) as f32).max(6.0) * 1.4 * spread_mul;
    let tick_stride = (5 - (density / 2).min(3)).max(2);
    let len_f = nodes.len().max(2) as f32;

    let mut stars: Vec<ConstellationStar> = Vec::with_capacity(nodes.len() / 2 + 1);
    for (i, node) in nodes.iter().enumerate().skip(1).take(nodes.len().saturating_sub(2)) {
        if should_skip_segment(nodes, i - 1) || node.tick.rem_euclid(tick_stride) != 0 {
            continue;
        }
        let seed = (node.tick as u32)
            .wrapping_mul(73_856_093)
            ^ (client_id as u32).wrapping_mul(19_349_663);
        let h0 = hash01(seed ^ 0xA1B2_C3D4);
        let h1 = hash01(seed ^ 0x9E37_79B9);
        let h2 = hash01(seed ^ 0x517C_C1B7);
        let ang = h0 * TAU;
        let offset = Vec2::new(ang.cos(), ang.sin()) * ((0.20 + h1 * 0.80) * spread);
        let pos = node.pos + offset;
        if let Some(prev) = stars.last()
            && distance(prev.pos, pos) < 16.0
        {
            continue;
        }

        let life = (1.0 - i as f32 / len_f).clamp(0.0, 1.0);
        let taper = if cfg.tee_tail_taper != 0 { life } else { 1.0 };
        let age = (time_ticks - node.tick as f32).max(0.0);
        let appear = (age / 4.5).clamp(0.0, 1.0);
        let pop = if appear < 1.0 {
            appear * (1.28 - 0.28 * appear)
        } else {
            1.0
        };
        let twinkle = if speed_mul > 0.0 {
            0.72 + 0.28 * (time_ticks * 0.22 * speed_mul + h0 * TAU).sin()
        } else {
            0.85
        };
        let radius = (4.0 + h2 * 4.5) * size_mul * (0.4 + 0.6 * taper) * pop;
        stars.push(ConstellationStar {
            node_idx: i,
            pos,
            col: node.col,
            age,
            radius,
            rot: h1 * TAU + age * 0.04 * speed_mul,
            alpha_mul: appear * twinkle,
        });
    }
    stars
}

fn has_segment_break(nodes: &[TrailNode], from_idx: usize, to_idx: usize) -> bool {
    let lo = from_idx.min(to_idx);
    let hi = from_idx.max(to_idx);
    (lo..hi).any(|idx| should_skip_segment(nodes, idx))
}

fn draw_constellation_trail(
    gfx: &mut Graphics,
    cfg: &ExtentedConfig,
    client_id: usize,
    time_ticks: f32,
    nodes: &mut [TrailNode],
) {
    let stars = collect_constellation_stars(cfg, client_id, time_ticks, nodes);
    if stars.is_empty() {
        return;
    }
    let spread_mul = cfg.tee_tail_sparkle_spread.clamp(20, 250) as f32 / 100.0;
    let speed_mul = cfg.tee_tail_sparkle_speed.clamp(0, 300) as f32 / 100.0;
    let max_link_dist = (125.0 * spread_mul).clamp(55.0, 260.0);
    let line_w = (cfg.tee_tail_width.clamp(0, 20) as f32 * 0.14).clamp(1.0, 2.6);

    gfx.texture_clear();
    gfx.blend_additive();
    gfx.quads_begin();

    for i in 0..stars.len() {
        let a = &stars[i];
        for k in 1..=3usize {
            let Some(b) = stars.get(i + k) else {
                break;
            };
            let dist = distance(a.pos, b.pos);
            if dist > max_link_dist || has_segment_break(nodes, a.node_idx, b.node_idx) {
                continue;
            }
            let dist_fade = 1.0 - (dist / max_link_dist).powi(2);
            let prog = (a.age.min(b.age) / 5.5).clamp(0.0, 1.0);
            let draw_t = 1.0 - (1.0 - prog).powi(2);
            let end_pos = mix(b.pos, a.pos, draw_t);
            let shimmer = 0.68 + 0.32 * (time_ticks * 0.24 * speed_mul - i as f32 * 0.7).sin();
            let alpha = dist_fade * shimmer * a.alpha_mul.min(b.alpha_mul);
            let mid_col = ColorRgba::new(
                (a.col.r + b.col.r) * 0.5,
                (a.col.g + b.col.g) * 0.5,
                (a.col.b + b.col.b) * 0.5,
                (a.col.a + b.col.a) * 0.5,
            );
            let glow_col = mix_to_white_alpha(mid_col, 0.40, 0.22 * alpha);
            let core_col = mix_to_white_alpha(mid_col, 0.80, 0.68 * alpha);
            emit_segment_quad(gfx, b.pos, end_pos, line_w * 2.1, glow_col);
            emit_segment_quad(gfx, b.pos, end_pos, line_w, core_col);
        }
    }

    for s in &stars {
        draw_vector_star(
            gfx,
            s.pos,
            s.radius,
            s.rot,
            mix_to_white_alpha(s.col, 0.45, 0.30 * s.alpha_mul),
            mix_to_white_alpha(s.col, 0.85, 0.92 * s.alpha_mul),
        );
    }

    gfx.quads_end();
    gfx.blend_normal();
    gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_builds_smoothed_nodes_when_predicted() {
        let tracker = TeeTailTracker::default();
        let mut pred_ticks = [-1; HISTORY_LEN];
        let mut pred_positions = [Vec2::new(0.0, 0.0); HISTORY_LEN];
        for tick in 10..=16 {
            let slot = (tick as usize) % HISTORY_LEN;
            pred_ticks[slot] = tick;
            pred_positions[slot] = Vec2::new(tick as f32 * 10.0, 50.0);
        }

        let cfg = ExtentedConfig {
            tee_tail: 1,
            tee_tail_length: 5,
            ..ExtentedConfig::default()
        };
        let input = TeeTailInput {
            client_id: 0,
            active: true,
            use_pred_history: true,
            game_tick: 16,
            pred_tick: 16,
            intra_tick: 0.25,
            pred_intra_tick: 0.25,
            render_pos: Vec2::new(162.5, 50.0),
            pred_ticks: &pred_ticks,
            pred_positions: &pred_positions,
            tee_color: ColorRgba::new(1.0, 0.0, 0.0, 1.0),
            alpha_mul: 1.0,
        };
        let mut nodes = tracker.build_nodes(&cfg, &input, 16, 0.25);
        assert_eq!(nodes.len(), 5);
        compute_simple_ribbon_edges(&mut nodes);
        assert!((nodes[0].top.y - nodes[0].bot.y).abs() > 0.0);

        compute_seamless_edges(&mut nodes, 0.4, 4.0, 0.72);
        assert!(nodes[0].top.y != nodes[0].bot.y);
        assert!(nodes[4].taper_scale < nodes[0].taper_scale);
    }

    #[test]
    fn remote_trail_follows_visual_render_pos_instead_of_ahead_pred_ring() {
        let mut tracker = TeeTailTracker::default();
        let mut pred_ticks = [-1; HISTORY_LEN];
        let mut pred_positions = [Vec2::new(0.0, 0.0); HISTORY_LEN];
        for tick in 10..=14 {
            let slot = tick as usize;
            pred_ticks[slot] = tick;
            // raw predicted buffer jumps far ahead of visual render_pos
            pred_positions[slot] = Vec2::new(tick as f32 * 10.0 + 120.0, 50.0);
        }

        let cfg = ExtentedConfig {
            tee_tail: 1,
            tee_tail_length: 5,
            ..ExtentedConfig::default()
        };
        for tick in 10..=14 {
            let visual_x = tick as f32 * 10.0;
            let slot = tick as usize;
            tracker.history[1][slot] = HistorySample {
                pos: Vec2::new(visual_x, 50.0),
                tick,
            };
        }
        let input = TeeTailInput {
            client_id: 1,
            active: true,
            use_pred_history: false,
            game_tick: 14,
            pred_tick: 16,
            intra_tick: 0.25,
            pred_intra_tick: 0.25,
            render_pos: Vec2::new(142.5, 50.0),
            pred_ticks: &pred_ticks,
            pred_positions: &pred_positions,
            tee_color: ColorRgba::new(0.0, 1.0, 0.0, 1.0),
            alpha_mul: 1.0,
        };
        let nodes = tracker.build_nodes(&cfg, &input, 14, 0.25);
        assert!(nodes.len() >= 3);
        assert!((nodes[0].pos.x - 142.5).abs() < 1e-4);
        assert!(nodes.iter().all(|n| n.pos.x <= 142.5 + 1e-4));
    }

    #[test]
    fn hash01_is_deterministic_and_within_unit_interval() {
        for seed in [0u32, 1, 42, 999_999, u32::MAX] {
            let a = hash01(seed);
            let b = hash01(seed);
            assert_eq!(a, b);
            assert!((0.0..=1.0).contains(&a));
        }
        assert_ne!(hash01(10), hash01(11));
    }

    #[test]
    fn constellation_collects_spaced_stars_and_respects_breaks() {
        let mut nodes = Vec::new();
        for i in 0..20i32 {
            let gap = if i >= 12 { 300.0 } else { 0.0 };
            nodes.push(TrailNode {
                pos: Vec2::new(i as f32 * 18.0 + gap, (i as f32 * 0.5).sin() * 8.0),
                unmoved_pos: Vec2::new(i as f32 * 18.0 + gap, 0.0),
                tick: 100 - i,
                col: ColorRgba::new(0.4, 0.8, 1.0, 1.0),
                width: 8.0,
                base_width: 8.0,
                taper_scale: 1.0,
                top: Vec2::default(),
                bot: Vec2::default(),
                flip: false,
            });
        }
        let cfg = ExtentedConfig {
            tee_tail: 1,
            tee_tail_style: TEE_TAIL_STYLE_CONSTELLATION,
            tee_tail_sparkle_density: 6,
            ..ExtentedConfig::default()
        };
        let stars = collect_constellation_stars(&cfg, 0, 101.0, &nodes);
        assert!(stars.len() >= 3);
        assert!(has_segment_break(&nodes, 0, 15));
        assert!(!has_segment_break(&nodes, 1, 8));
    }
}
