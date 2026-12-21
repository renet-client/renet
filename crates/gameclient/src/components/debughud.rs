//! `CDebugHud` (`components/debughud.cpp`): the debug readouts (net
//! corrections, tuning, the velocity ramp graphs) and the debug mode hint.

use renet_client::{ClientState, Graph};
use renet_console::ColorRGBA;
use renet_game::gamecore::velocity_ramp;
use renet_game::tuning::TuningParams;
use renet_game::vmath::{Vec2, length};
use renet_graphics::{ColorRgba, Graphics};
use renet_text::{DEFAULT_TEXT_COLOR, TextRender};

use crate::component::{Component, Ctx};
use crate::graph_canvas::GfxCanvas;
use crate::localization::localize;

const GRAPH_MAX_VALUES: i64 = 128;

/// `CDebugHud`.
pub struct DebugHud {
    ramp_graph: Graph,
    zoomed_in_graph: Graph,
    speed_turning_point: f32,
    middle_of_zoomed_in_graph: f32,
    old_velramp_start: f32,
    old_velramp_range: f32,
    old_velramp_curvature: f32,
}

impl Default for DebugHud {
    fn default() -> Self {
        Self::new()
    }
}

/// `printf("%.Nf", v)` (glibc spells NaN and infinity in lower case).
fn c_float(v: f32, precision: usize) -> String {
    if v.is_nan() {
        if v.is_sign_negative() {
            "-nan".to_owned()
        } else {
            "nan".to_owned()
        }
    } else if v.is_infinite() {
        if v < 0.0 {
            "-inf".to_owned()
        } else {
            "inf".to_owned()
        }
    } else {
        format!("{:.*}", precision, v as f64)
    }
}

impl DebugHud {
    pub fn new() -> Self {
        DebugHud {
            ramp_graph: Graph::new(GRAPH_MAX_VALUES as usize, 2, false),
            zoomed_in_graph: Graph::new(GRAPH_MAX_VALUES as usize, 2, false),
            // uninitialized in the original; the first comparison against
            // the tuning always differs
            speed_turning_point: 0.0,
            middle_of_zoomed_in_graph: 0.0,
            old_velramp_start: f32::NAN,
            old_velramp_range: f32::NAN,
            old_velramp_curvature: f32::NAN,
        }
    }

    /// `RenderNetCorrections()`.
    fn render_net_corrections(&self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        let cfg = ctx.config();
        let Some(local_id) = ctx.gs.snap.local_character_id else {
            return;
        };
        if cfg.debug == 0 || cfg.dbg_graphs != 0 {
            return;
        }
        let local = &ctx.gs.snap.characters[local_id].cur;

        let height = 300.0;
        let width = height * gfx.screen_aspect();
        gfx.map_screen_to_size(width, height);

        let tick_speed = ctx.client.game_tick_speed() as f32;
        let core = &local.character_core;
        let velspeed = length(Vec2::new(
            core.vel_x as f32 / 256.0,
            core.vel_y as f32 / 256.0,
        )) * tick_speed;
        let velspeed_x = core.vel_x as f32 / 256.0 * tick_speed;
        let velspeed_y = core.vel_y as f32 / 256.0 * tick_speed;
        let tuning = &ctx.gs.tuning[ctx.dummy()];
        let ramp = velocity_ramp(
            velspeed,
            tuning.velramp_start.get(),
            tuning.velramp_range.get(),
            tuning.velramp_curvature.get(),
        );
        let character = ctx.gs.game_world.character(ctx.gs.snap.local_client_id);

        let font_size = 5.0;
        let line_height = font_size + 1.0;

        let mut y = 50.0;
        let mut render_row =
            |text: &mut TextRender, gfx: &mut Graphics, label: &str, value: &str| {
                text.text(gfx, width - 100.0, y, font_size, label, -1.0);
                let w = text.text_width(gfx, font_size, value, None, -1.0, 0);
                text.text(gfx, width - 10.0 - w, y, font_size, value, -1.0);
                y += line_height;
            };

        text.set_text_color(DEFAULT_TEXT_COLOR);

        render_row(
            text,
            gfx,
            "Velspeed:",
            &format!("{} Bps", c_float(velspeed / 32.0, 0)),
        );
        render_row(
            text,
            gfx,
            "Velspeed.x * Ramp:",
            &format!("{} Bps", c_float(velspeed_x / 32.0 * ramp, 0)),
        );
        render_row(
            text,
            gfx,
            "Velspeed.y:",
            &format!("{} Bps", c_float(velspeed_y / 32.0, 0)),
        );
        render_row(text, gfx, "Ramp:", &c_float(ramp, 2));
        render_row(
            text,
            gfx,
            "Checkpoint:",
            &character.map_or(-1, |c| c.tele_checkpoint).to_string(),
        );
        render_row(
            text,
            gfx,
            "Tune zone (pure / override):",
            &format!(
                "{} / {}",
                character.map_or(-1, |c| c.pure_tune_zone()),
                character.map_or(-1, |c| c.overridden_tune_zone())
            ),
        );
        render_row(text, gfx, "Pos.x:", &c_float(core.x as f32 / 32.0, 2));
        render_row(text, gfx, "Pos.y:", &c_float(core.y as f32 / 32.0, 2));
        render_row(text, gfx, "Angle:", &core.angle.to_string());
        render_row(
            text,
            gfx,
            "Netobj corrections",
            &ctx.gs.net_obj_handler.num_obj_corrections().to_string(),
        );
        render_row(text, gfx, " on:", ctx.gs.net_obj_handler.corrected_obj_on());
    }

    /// `RenderTuning()`.
    fn render_tuning(&mut self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        const DBG_TUNING_OFF: i32 = 0;
        const DBG_TUNING_SHOW_CHANGED: i32 = 1;
        const DBG_TUNING_SHOW_ALL: i32 = 2;

        let dbg_tuning = ctx.config().dbg_tuning;
        if dbg_tuning == DBG_TUNING_OFF {
            return;
        }

        let character = ctx.gs.game_world.character(ctx.gs.snap.local_client_id);

        let global_tuning = &ctx.gs.tuning_list[0];
        let zone_tuning = match character {
            Some(c) if ctx.gs.game_world.world_config.use_tune_zones => {
                Some(&ctx.gs.tuning_list[c.overridden_tune_zone() as usize])
            }
            _ => None,
        };
        let active_tuning = zone_tuning.unwrap_or(global_tuning);

        let height = 300.0;
        let width = height * gfx.screen_aspect();
        gfx.map_screen_to_size(width, height);

        let font_size = 5.0;

        let start_y = 50.0;
        let mut y = start_y;
        let mut start_x = 30.0;
        let mut render_row = |text: &mut TextRender,
                              gfx: &mut Graphics,
                              col1: &str,
                              col2: &str,
                              col3: &str,
                              y: &mut f32| {
            let mut x = start_x;
            let w = text.text_width(gfx, font_size, col1, None, -1.0, 0);
            text.text(gfx, x - w, *y, font_size, col1, -1.0);

            x += 30.0;
            let w = text.text_width(gfx, font_size, col2, None, -1.0, 0);
            text.text(gfx, x - w, *y, font_size, col2, -1.0);

            x += 10.0;
            text.text(gfx, x, *y, font_size, col3, -1.0);

            *y += font_size + 1.0;

            if *y >= height - 80.0 {
                *y = start_y;
                start_x += 130.0;
            }
        };

        let defaults = TuningParams::default();
        for i in 0..TuningParams::num() {
            let current_global = global_tuning.get(i).unwrap_or(0.0);
            let current_zone = zone_tuning.map_or(0.0, |z| z.get(i).unwrap_or(0.0));
            let standard = defaults.get(i).unwrap_or(0.0);

            if dbg_tuning == DBG_TUNING_SHOW_CHANGED
                && standard == current_global
                && (zone_tuning.is_none() || standard == current_zone)
            {
                continue; // skip unchanged params
            }

            if y == start_y {
                text.set_text_color(DEFAULT_TEXT_COLOR);
                render_row(text, gfx, "Standard", "Current", "Tuning", &mut y);
            }

            let text_color = if dbg_tuning == DBG_TUNING_SHOW_ALL
                && standard == current_global
                && (zone_tuning.is_none() || standard == current_zone)
            {
                ColorRgba::new(0.75, 0.75, 0.75, 1.0) // grey: value unchanged globally and in current zone
            } else if standard == current_global
                && zone_tuning.is_some()
                && standard != current_zone
            {
                ColorRgba::new(0.6, 0.6, 1.0, 1.0) // blue: value changed only in current zone
            } else if standard != current_global
                && zone_tuning.is_some()
                && standard == current_zone
            {
                ColorRgba::new(0.4, 1.0, 0.4, 1.0) // green: value changed globally but reset to default by tune zone
            } else {
                ColorRgba::new(1.0, 0.5, 0.5, 1.0) // red: value changed globally
            };
            text.set_text_color(text_color);

            let standard_s = c_float(standard, 2);
            let current_s = c_float(
                if zone_tuning.is_none() {
                    current_global
                } else {
                    current_zone
                },
                2,
            );
            render_row(
                text,
                gfx,
                &standard_s,
                &current_s,
                TuningParams::name(i),
                &mut y,
            );
        }

        text.set_text_color(DEFAULT_TEXT_COLOR);
        if dbg_tuning == DBG_TUNING_SHOW_CHANGED {
            return;
        }

        // Render Velspeed.X * Ramp Graphs
        let (sw, sh) = (gfx.screen_width() as f32, gfx.screen_height() as f32);
        gfx.map_screen_to_size(sw, sh);
        // Make sure graph positions and sizes are aligned with pixels to avoid lines overlapping graph edges
        let graph_spacing = (sw / 100.0).round();
        let graph_w = (sw / 4.0).round();
        let graph_h = (sh / 6.0).round();
        let graph_x = graph_w;
        let graph_y = sh - graph_h - graph_spacing;

        const STEP_SIZE_RAMP_GRAPH: i32 = 270;
        const STEP_SIZE_ZOOMED_IN_GRAPH: i32 = 14;
        let (start, range, curvature) = (
            active_tuning.velramp_start.get(),
            active_tuning.velramp_range.get(),
            active_tuning.velramp_curvature.get(),
        );
        if self.old_velramp_start != start
            || self.old_velramp_range != range
            || self.old_velramp_curvature != curvature
        {
            self.old_velramp_start = start;
            self.old_velramp_range = range;
            self.old_velramp_curvature = curvature;

            // the graphs use the dummy's own tuning, not the active one
            let t = &ctx.gs.tuning[ctx.dummy()];
            let (t_start, t_range, t_curvature) = (
                t.velramp_start.get(),
                t.velramp_range.get(),
                t.velramp_curvature.get(),
            );

            self.ramp_graph.init(0.0, 0.0);
            self.speed_turning_point = 0.0;
            let mut previous_ramped_speed = 1.0f32;
            for i in 0..GRAPH_MAX_VALUES {
                // This is a calculation of the speed values per second on the X axis, from 270 to 34560 in steps of 270
                let speed = ((i + 1) * STEP_SIZE_RAMP_GRAPH as i64) as f32;
                let ramp = velocity_ramp(speed, t_start, t_range, t_curvature);
                let ramped_speed = speed * ramp;
                if ramped_speed >= previous_ramped_speed {
                    self.ramp_graph.insert_at(
                        i,
                        ramped_speed / 32.0,
                        ColorRGBA::new(0.0, 1.0, 0.0, 0.75),
                    );
                    self.speed_turning_point = speed;
                } else {
                    self.ramp_graph.insert_at(
                        i,
                        ramped_speed / 32.0,
                        ColorRGBA::new(1.0, 0.0, 0.0, 0.75),
                    );
                }
                previous_ramped_speed = ramped_speed;
            }
            self.ramp_graph.scale(GRAPH_MAX_VALUES - 1);

            self.zoomed_in_graph.init(0.0, 0.0);
            previous_ramped_speed = 1.0;
            self.middle_of_zoomed_in_graph = self.speed_turning_point;
            for i in 0..GRAPH_MAX_VALUES {
                // This is a calculation of the speed values per second on the X axis, from (MiddleOfZoomedInGraph - 64 * StepSize) to (MiddleOfZoomedInGraph + 64 * StepSize)
                let speed = self.middle_of_zoomed_in_graph
                    - (64 * STEP_SIZE_ZOOMED_IN_GRAPH) as f32
                    + (i * STEP_SIZE_ZOOMED_IN_GRAPH as i64) as f32;
                let ramp = velocity_ramp(speed, t_start, t_range, t_curvature);
                let ramped_speed = speed * ramp;
                if ramped_speed >= previous_ramped_speed {
                    self.zoomed_in_graph.insert_at(
                        i,
                        ramped_speed / 32.0,
                        ColorRGBA::new(0.0, 1.0, 0.0, 0.75),
                    );
                    self.speed_turning_point = speed;
                } else {
                    self.zoomed_in_graph.insert_at(
                        i,
                        ramped_speed / 32.0,
                        ColorRGBA::new(1.0, 0.0, 0.0, 0.75),
                    );
                }
                if i == 0 {
                    self.zoomed_in_graph.set_min(ramped_speed / 32.0);
                }
                previous_ramped_speed = ramped_speed;
            }
            self.zoomed_in_graph.scale(GRAPH_MAX_VALUES - 1);
        }

        let graph_font_size = 12.0;
        let desc = format!(
            "Velspeed.X * Ramp in Bps (Velspeed {} to {})",
            STEP_SIZE_RAMP_GRAPH / 32,
            128 * STEP_SIZE_RAMP_GRAPH / 32
        );
        {
            let mut canvas = GfxCanvas::new(gfx, text);
            self.ramp_graph
                .render(&mut canvas, graph_x, graph_y, graph_w, graph_h, &desc);
        }
        let s = format!(
            "Max Velspeed before it ramps off:  {} Bps",
            c_float(self.speed_turning_point / 32.0, 2)
        );
        text.text(
            gfx,
            graph_x + 2.0,
            graph_y + graph_h - graph_font_size - 2.0,
            graph_font_size,
            &s,
            -1.0,
        );
        let desc = format!(
            "Zoomed in on turning point (Velspeed {} to {})",
            (self.middle_of_zoomed_in_graph as i32 - 64 * STEP_SIZE_ZOOMED_IN_GRAPH) / 32,
            (self.middle_of_zoomed_in_graph as i32 + 64 * STEP_SIZE_ZOOMED_IN_GRAPH) / 32
        );
        let mut canvas = GfxCanvas::new(gfx, text);
        self.zoomed_in_graph.render(
            &mut canvas,
            graph_x + graph_w + graph_spacing,
            graph_y,
            graph_w,
            graph_h,
            &desc,
        );
    }

    /// `RenderHint()`.
    fn render_hint(ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        if ctx.config().debug == 0 {
            return;
        }

        let height = 300.0;
        let width = height * gfx.screen_aspect();
        gfx.map_screen_to_size(width, height);

        let font_size = 5.0;
        let spacing = 5.0;

        text.set_text_color(DEFAULT_TEXT_COLOR);
        text.text(
            gfx,
            spacing,
            height - font_size - spacing,
            font_size,
            &localize("Debug mode enabled. Press Ctrl+Shift+D to disable debug mode."),
            -1.0,
        );
    }
}

impl Component for DebugHud {
    crate::component_any!();

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let state = ctx.client.state();
        if state != ClientState::Online && state != ClientState::DemoPlayback {
            return;
        }
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.borrow_mut();

        self.render_tuning(ctx, &mut gfx, &mut text);
        self.render_net_corrections(ctx, &mut gfx, &mut text);
        Self::render_hint(ctx, &mut gfx, &mut text);
    }
}
