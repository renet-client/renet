//! `CFreezeBars` (game/client/components/freezebars.cpp): the bar under a
//! frozen tee that shows how long the freeze lasts.

use renet_client::ClientState;
use renet_graphics::{Graphics, QuadItem, Vec2 as GVec2};

use crate::component::{Component, Ctx};
use crate::gameclient::is_other_team;

const MAX_CLIENTS: i32 = renet_protocol::system::MAX_CLIENTS;

/// `CFreezeBars`.
#[derive(Default)]
pub struct FreezeBars;

impl FreezeBars {
    pub fn new() -> Self {
        FreezeBars
    }

    fn render_freeze_bar(&self, ctx: &Ctx<'_>, client_id: i32) {
        let freeze_bar_width = 64.0;
        let freeze_bar_half_width = 32.0;
        let freeze_bar_height = 16.0;
        let cfg = ctx.config();
        let ci = client_id as usize;

        // pCharacter contains the predicted character for local players or the last snap for players who are spectated
        let ch = &ctx.gs.clients[ci].predicted;
        let snap = &ctx.gs.snap.characters[ci];

        if ch.freeze_end <= 0
            || ch.freeze_start == 0
            || ch.freeze_end <= ch.freeze_start
            || !snap.has_extended_display_info
            || (ch.is_in_freeze && cfg.cl_freezebars_alpha_inside_freeze == 0)
        {
            return;
        }

        // only show the freeze bar once the server confirmed the freeze, so mispredicted freezes are not shown
        if snap.extended_data.freeze_end <= 0 {
            return;
        }

        // the freeze ticks of predicted characters are in predicted time, so compare them against the tick they were predicted to
        let dummy = ctx.dummy();
        let mut tick = ctx.client.game_tick(dummy);
        if ctx.gs.clients[ci].is_predicted_local {
            tick = ctx.client.pred_game_tick(dummy);
        } else if ctx.gs.clients[ci].is_predicted {
            tick = ctx.client.get_prediction_tick();
        }

        let max = ch.freeze_end as i64 - ch.freeze_start as i64;
        let freeze_progress =
            (max - (tick as i64 - ch.freeze_start as i64)).clamp(0, max) as f32 / max as f32;
        if freeze_progress <= 0.0 {
            return;
        }

        let mut position = ctx.gs.clients[ci].render_pos;
        position.x -= freeze_bar_half_width;
        position.y += 32.0;

        let mut alpha = if is_other_team(ctx.gs, client_id) {
            cfg.cl_show_others_alpha as f32 / 100.0
        } else {
            1.0
        };
        if ch.is_in_freeze {
            alpha *= cfg.cl_freezebars_alpha_inside_freeze as f32 / 100.0;
        }

        let mut gfx = ctx.media.graphics.borrow_mut();
        render_freeze_bar_pos(
            &mut gfx,
            ctx.gs,
            position.x,
            position.y,
            freeze_bar_width,
            freeze_bar_height,
            freeze_progress,
            alpha,
        );
    }

    fn is_player_info_available(ctx: &Ctx<'_>, client_id: i32) -> bool {
        let i = client_id as usize;
        ctx.gs.snap.characters[i].active
            && ctx.gs.snap.prev_player_infos[i].is_some()
            && ctx.gs.snap.player_infos[i].is_some()
    }
}

/// `RenderFreezeBarPos`.
#[allow(clippy::too_many_arguments)]
fn render_freeze_bar_pos(
    gfx: &mut Graphics,
    gs: &crate::state::GameState,
    mut x: f32,
    y: f32,
    width: f32,
    height: f32,
    progress: f32,
    alpha: f32,
) {
    let progress = progress.clamp(0.0, 1.0);
    let hud = &gs.hud_skin;

    // what percentage of the end pieces is used for the progress indicator and how much is the rest
    // half of the ends are used for the progress display
    let rest_pct = 0.5f32;
    let prog_pct = 0.5f32;

    let end_width = height; // to keep the correct scale - the height of the sprite is as long as the width
    let bar_height = height;
    let whole_bar_width = width;
    let middle_bar_width = whole_bar_width - (end_width * 2.0);
    let end_progress_width = end_width * prog_pct;
    let end_rest_width = end_width * rest_pct;
    let progress_bar_width = whole_bar_width - (end_progress_width * 2.0);
    let end_progress_proportion = end_progress_width / progress_bar_width;
    let middle_progress_proportion = middle_bar_width / progress_bar_width;

    // beginning piece
    let mut beginning_piece_progress = 1.0;
    if progress <= end_progress_proportion {
        beginning_piece_progress = progress / end_progress_proportion;
    }

    let draw = |gfx: &mut Graphics, tex, s: [f32; 8], q: QuadItem| {
        gfx.texture_set(tex);
        gfx.quads_begin();
        gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
        gfx.quads_set_subset_free(s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7], -1);
        gfx.quads_draw_tl(&[q]);
        gfx.quads_end();
    };

    // full
    gfx.wrap_clamp();
    // Subset: top_l, top_m, btm_m, btm_l
    let m = rest_pct + prog_pct * beginning_piece_progress;
    draw(
        gfx,
        hud.sprite_hud_freeze_bar_full_left,
        [0.0, 0.0, m, 0.0, m, 1.0, 0.0, 1.0],
        QuadItem::new(
            x,
            y,
            end_rest_width + end_progress_width * beginning_piece_progress,
            bar_height,
        ),
    );

    // empty
    if beginning_piece_progress < 1.0 {
        // Subset: top_m, top_l, btm_l, btm_m | it is mirrored on the horizontal axe and rotated 180 degrees
        let m = prog_pct - prog_pct * beginning_piece_progress;
        draw(
            gfx,
            hud.sprite_hud_freeze_bar_empty_right,
            [m, 0.0, 0.0, 0.0, 0.0, 1.0, m, 1.0],
            QuadItem::new(
                x + end_rest_width + end_progress_width * beginning_piece_progress,
                y,
                end_progress_width * (1.0 - beginning_piece_progress),
                bar_height,
            ),
        );
    }

    // middle piece
    x += end_width;

    let mut middle_piece_progress = 1.0;
    if progress <= end_progress_proportion + middle_progress_proportion {
        if progress <= end_progress_proportion {
            middle_piece_progress = 0.0;
        } else {
            middle_piece_progress =
                (progress - end_progress_proportion) / middle_progress_proportion;
        }
    }

    let full_middle_bar_width = middle_bar_width * middle_piece_progress;
    let empty_middle_bar_width = middle_bar_width - full_middle_bar_width;

    // full freeze bar
    // select the middle portion of the sprite so we don't get edge bleeding
    let s = if full_middle_bar_width <= end_width {
        // prevent pixel puree, select only a small slice
        // Subset: top_l, top_m, btm_m, btm_l
        let m = full_middle_bar_width / end_width;
        [0.0, 0.0, m, 0.0, m, 1.0, 0.0, 1.0]
    } else {
        // Subset: top_l, top_r, btm_r, btm_l
        [0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]
    };
    draw(
        gfx,
        hud.sprite_hud_freeze_bar_full,
        s,
        QuadItem::new(x, y, full_middle_bar_width, bar_height),
    );

    // empty freeze bar
    // select the middle portion of the sprite so we don't get edge bleeding
    let s = if empty_middle_bar_width <= end_width {
        // prevent pixel puree, select only a small slice
        // Subset: top_m, top_l, btm_l, btm_m | it is mirrored on the horizontal axe and rotated 180 degrees
        let m = empty_middle_bar_width / end_width;
        [m, 0.0, 0.0, 0.0, 0.0, 1.0, m, 1.0]
    } else {
        // Subset: top_r, top_l, btm_l, btm_r | it is mirrored on the horizontal axe and rotated 180 degrees
        [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0]
    };
    draw(
        gfx,
        hud.sprite_hud_freeze_bar_empty,
        s,
        QuadItem::new(
            x + full_middle_bar_width,
            y,
            empty_middle_bar_width,
            bar_height,
        ),
    );

    // end piece
    x += middle_bar_width;
    let mut ending_piece_progress = 1.0;
    if progress <= 1.0 {
        if progress <= (end_progress_proportion + middle_progress_proportion) {
            ending_piece_progress = 0.0;
        } else {
            ending_piece_progress =
                (progress - end_progress_proportion - middle_progress_proportion)
                    / end_progress_proportion;
        }
    }
    if ending_piece_progress > 0.0 {
        // full
        // Subset: top_r, top_m, btm_m, btm_r | it is mirrored on the horizontal axe and rotated 180 degrees
        let m = 1.0 - prog_pct * ending_piece_progress;
        draw(
            gfx,
            hud.sprite_hud_freeze_bar_full_left,
            [1.0, 0.0, m, 0.0, m, 1.0, 1.0, 1.0],
            QuadItem::new(x, y, end_progress_width * ending_piece_progress, bar_height),
        );
    }
    // empty
    // Subset: top_m, top_r, btm_r, btm_m
    let m = prog_pct - prog_pct * (1.0 - ending_piece_progress);
    draw(
        gfx,
        hud.sprite_hud_freeze_bar_empty_right,
        [m, 0.0, 1.0, 0.0, 1.0, 1.0, m, 1.0],
        QuadItem::new(
            x + end_progress_width * ending_piece_progress,
            y,
            end_progress_width * (1.0 - ending_piece_progress) + end_rest_width,
            bar_height,
        ),
    );

    gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
    gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
    gfx.wrap_normal();
}

impl Component for FreezeBars {
    crate::component_any!();

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return;
        }
        if ctx.config().cl_show_freeze_bars == 0 {
            return;
        }
        // get screen edges to avoid rendering offscreen
        let mut screen_rect = ctx.media.graphics.borrow().screen();
        // expand the edges to prevent popping in/out onscreen
        //
        // it is assumed that the tee with the freeze bar fit into a 240x240 box centered on the tee
        // this may need to be changed or calculated differently in the future
        let border_buffer = 120.0;
        screen_rect.expand(border_buffer, border_buffer);

        let local_client_id = ctx.gs.snap.local_client_id;

        // render everyone else's freeze bar, then our own
        for client_id in 0..MAX_CLIENTS {
            if client_id == local_client_id || !Self::is_player_info_available(ctx, client_id) {
                continue;
            }
            //don't render if the tee is offscreen
            let p = ctx.gs.clients[client_id as usize].render_pos;
            if !screen_rect.inside(GVec2::new(p.x, p.y)) {
                continue;
            }
            self.render_freeze_bar(ctx, client_id);
        }
        if local_client_id != -1 && Self::is_player_info_available(ctx, local_client_id) {
            self.render_freeze_bar(ctx, local_client_id);
        }
    }
}
