//! `CPlayers` (game/client/components/players.cpp): the tees, their hooks,
//! weapons, hands, the hook collision line and the emotes above them.
//!
//! `CFlow::Add` is not called: the flow field is never initialized in the
//! original (`CFlow::Init` has no caller), so `Add` returns at once there.

use renet_client::ClientState;
use renet_console::ColorHSLA;
use renet_game::gamecore::HOOK_GRABBED;
use renet_game::vmath::{
    Vec2, absolute, angle, clamp_f32, direction, distance, dot, length, mix, mix_f32, normalize,
    round_to_int,
};
use renet_graphics::{
    ColorRgba, FreeformItem, Graphics, LineItem, RenderSpriteInfo, ScreenRect, Vec2 as GVec2,
};
use renet_map::mapitems::{TILE_NOHOOK, TILE_TELEINHOOK};
use renet_protocol::data::*;
use renet_protocol::game::{
    EMOTE_BLINK, NUM_EMOTICONS, NUM_WEAPONS, NetObjCharacter, PLAYERFLAG_AIM, PLAYERFLAG_CHATTING,
    SPEC_FREEVIEW, WEAPON_GRENADE, WEAPON_GUN, WEAPON_HAMMER, WEAPON_NINJA, WEAPON_SHOTGUN,
};
use renet_protocol::game7::{SKINPART_BODY, SKINPART_FEET, SKINPART_HANDS};
use renet_render::render_tools::{
    AnimState, RenderTools, SkinDescriptor, TEE_EFFECT_FROZEN, TEE_EFFECT_SPARKLE, TEE_NO_WEAPON,
    TeeRenderInfo,
};

use crate::component::{Component, Ctx};
use crate::gameclient::{PredictEnv, intersect_character, is_other_team, is_team_play};
use crate::state::SharedTeeRenderInfo;

const PI: f32 = std::f32::consts::PI;
const MAX_CLIENTS: usize = renet_protocol::system::MAX_CLIENTS as usize;
const PHYSICAL_SIZE: f32 = renet_game::gamecore::PHYSICAL_SIZE;

fn gv(v: Vec2) -> GVec2 {
    GVec2::new(v.x, v.y)
}

fn hsl(col: u32, alpha: bool) -> ColorRgba {
    let c = ColorHSLA::from_packed(col, alpha).to_rgba();
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

fn with_alpha(c: ColorRgba, a: f32) -> ColorRgba {
    ColorRgba::new(c.r, c.g, c.b, a)
}

fn tee_glow_color(ri: &TeeRenderInfo, dummy: usize) -> ColorRgba {
    let idx = dummy.min(ri.sixup.len() - 1);
    if ri.sixup[idx].part_texture(SKINPART_BODY).is_valid() {
        ri.sixup[idx].colors[SKINPART_BODY as usize]
    } else {
        ri.color_body
    }
}

fn with_multiplied_alpha(c: ColorRgba, a: f32) -> ColorRgba {
    ColorRgba::new(c.r, c.g, c.b, c.a * a)
}

fn color_invert(c: ColorRgba) -> ColorRgba {
    ColorRgba::new(1.0 - c.r, 1.0 - c.g, 1.0 - c.b, 1.0 - c.a)
}

fn length_squared(v: Vec2) -> f32 {
    v.x * v.x + v.y * v.y
}

/// `intersect_line_circle` (base/vmath.h).
fn intersect_line_circle(
    line_start: Vec2,
    line_end: Vec2,
    circle_center: Vec2,
    radius: f32,
    out: &mut [Vec2; 2],
) -> i32 {
    let delta = line_end - line_start;
    let offset = line_start - circle_center;
    let a = length_squared(delta);
    let b = 2.0 * dot(offset, delta);
    let c = dot(offset, offset) - radius * radius;
    let mut discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 || a == 0.0 {
        0
    } else if discriminant == 0.0 {
        let time = -b / (2.0 * a);
        out[0] = line_start + delta * time;
        1
    } else {
        discriminant = discriminant.sqrt();
        let time1 = (-b - discriminant) / (2.0 * a);
        let time2 = (-b + discriminant) / (2.0 * a);
        out[0] = line_start + delta * time1;
        out[1] = line_start + delta * time2;
        2
    }
}

fn calculate_hand_angle(dir: Vec2, angle_offset: f32) -> f32 {
    let a = angle(dir);
    if dir.x < 0.0 {
        a - angle_offset
    } else {
        a + angle_offset
    }
}

fn calculate_hand_position(center_pos: Vec2, dir: Vec2, post_rot_offset: Vec2) -> Vec2 {
    let mut dir_y = Vec2::new(-dir.y, dir.x);
    if dir.x < 0.0 {
        dir_y = Vec2::new(-dir_y.x, -dir_y.y);
    }
    center_pos + dir + dir * post_rot_offset.x + dir_y * post_rot_offset.y
}

fn line_item(a: Vec2, b: Vec2) -> LineItem {
    LineItem::new(a.x, a.y, b.x, b.y)
}

fn char_pos(c: &NetObjCharacter) -> Vec2 {
    Vec2::new(c.character_core.x as f32, c.character_core.y as f32)
}

/// `CPlayers`.
#[derive(Default)]
pub struct Players {
    weapon_emote_quad_container_index: i32,
    weapon_sprite_muzzle_quad_container_index: [i32; NUM_WEAPONS as usize],
    ninja_tee_render_info: Option<SharedTeeRenderInfo>,
    spectator_tee_render_info: Option<SharedTeeRenderInfo>,
    /// `RenderPlayer`'s `static s_LastGameTickTime` / `s_LastPredIntraTick`
    /// (initialized on the first call).
    last_game_tick_time: Option<f32>,
    last_pred_intra_tick: Option<f32>,
    /// The `static s_LastIteX` of the ninja and the gun/shotgun muzzles.
    last_ite_x_ninja: Option<i32>,
    last_ite_x_gun: Option<i32>,
}

impl Players {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ninja_tee_render_info(&self) -> Option<&SharedTeeRenderInfo> {
        self.ninja_tee_render_info.as_ref()
    }

    pub fn spectator_tee_render_info(&self) -> Option<&SharedTeeRenderInfo> {
        self.spectator_tee_render_info.as_ref()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_hand(
        &self,
        ctx: &Ctx<'_>,
        gfx: &mut Graphics,
        info: &TeeRenderInfo,
        center_pos: Vec2,
        dir: Vec2,
        angle_offset: f32,
        post_rot_offset: Vec2,
        alpha: f32,
    ) {
        let hand_pos = calculate_hand_position(center_pos, dir, post_rot_offset);
        let hand_angle = calculate_hand_angle(dir, angle_offset);
        let dummy = ctx.dummy();
        if info.sixup[dummy].part_texture(SKINPART_HANDS).is_valid() {
            self.render_hand7(gfx, dummy, info, hand_pos, hand_angle, alpha);
        } else {
            self.render_hand6(gfx, info, hand_pos, hand_angle, alpha);
        }
    }

    fn render_hand7(
        &self,
        gfx: &mut Graphics,
        dummy: usize,
        info: &TeeRenderInfo,
        hand_pos: Vec2,
        hand_angle: f32,
        alpha: f32,
    ) {
        use renet_graphics::QuadItem;
        use renet_protocol::data7;
        // in-game hand size is 15 when tee size is 64
        let base_size = 15.0 * (info.size / 64.0);
        let mut quad_outline = [QuadItem::new(
            hand_pos.x,
            hand_pos.y,
            2.0 * base_size,
            2.0 * base_size,
        )];
        let mut quad_hand = quad_outline;
        gfx.texture_set(info.sixup[dummy].part_texture(SKINPART_HANDS));
        gfx.quads_begin();
        gfx.set_color(with_alpha(
            info.sixup[dummy].colors[SKINPART_HANDS as usize],
            alpha,
        ));
        gfx.quads_set_rotation(hand_angle);
        gfx.select_sprite7(data7::SPRITE_TEE_HAND_OUTLINE, 0);
        gfx.quads_draw(&mut quad_outline);
        gfx.select_sprite7(data7::SPRITE_TEE_HAND, 0);
        gfx.quads_draw(&mut quad_hand);
        gfx.quads_end();
    }

    fn render_hand6(
        &self,
        gfx: &mut Graphics,
        info: &TeeRenderInfo,
        hand_pos: Vec2,
        hand_angle: f32,
        alpha: f32,
    ) {
        let textures = if info.custom_colored_skin {
            &info.colorable_render_skin
        } else {
            &info.original_render_skin
        };
        gfx.set_color(with_alpha(info.color_body, alpha));
        gfx.quads_set_rotation(hand_angle);
        gfx.texture_set(textures.hands_outline);
        gfx.render_quad_container_as_sprite(
            self.weapon_emote_quad_container_index,
            NUM_WEAPONS * 2,
            hand_pos.x,
            hand_pos.y,
            1.0,
            1.0,
        );
        gfx.texture_set(textures.hands);
        gfx.render_quad_container_as_sprite(
            self.weapon_emote_quad_container_index,
            NUM_WEAPONS * 2 + 1,
            hand_pos.x,
            hand_pos.y,
            1.0,
            1.0,
        );
    }

    /// `GetPlayerTargetAngle`.
    pub fn get_player_target_angle(
        &self,
        ctx: &mut Ctx<'_>,
        prev_char: &NetObjCharacter,
        player_char: &NetObjCharacter,
        client_id: i32,
        mut intra: f32,
    ) -> f32 {
        let dummy = ctx.dummy();
        let env = PredictEnv::from_client(ctx.client);
        let cfg = ctx.config();
        let predict_dummy = env.predict_dummy(ctx.gs);
        if predict_dummy && ctx.gs.local_ids[1 - dummy] == client_id {
            let input = if cfg.cl_dummy_hammer != 0 {
                ctx.gs.hammer_input
            } else {
                ctx.gs.dummy_input
            };
            return angle(Vec2::new(input.target_x as f32, input.target_y as f32));
        }

        // with dummy copy, use the same angle as local player
        if (ctx.gs.snap.local_client_id == client_id
            || (predict_dummy
                && cfg.cl_dummy_copy_moves != 0
                && ctx.gs.local_ids[1 - dummy] == client_id))
            && !ctx.gs.snap.spec_info.active
            && ctx.client.state() != ClientState::DemoPlayback
        {
            // calculate what would be sent to the server from our current input
            let mouse = ctx.comps.controls().mouse_pos[dummy];
            let mut dir = normalize(Vec2::new(mouse.x as i32 as f32, mouse.y as i32 as f32));
            // fix direction if mouse is exactly in the center
            if dir == Vec2::new(0.0, 0.0) {
                dir = Vec2::new(1.0, 0.0);
            }
            return angle(dir);
        }

        // using unpredicted angle when rendering other players in-game
        if client_id >= 0 {
            intra = ctx.client.intra_game_tick(dummy);
        }

        if client_id >= 0 && ctx.gs.snap.characters[client_id as usize].has_extended_display_info {
            let ch = &ctx.gs.snap.characters[client_id as usize];
            let ext = &ch.extended_data;
            if let Some(prev_ext) = &ch.prev_extended_data {
                let mx = mix_f32(prev_ext.target_x as f32, ext.target_x as f32, intra);
                let my = mix_f32(prev_ext.target_y as f32, ext.target_y as f32, intra);
                angle(Vec2::new(mx, my))
            } else {
                angle(Vec2::new(ext.target_x as f32, ext.target_y as f32))
            }
        } else {
            let pa = player_char.character_core.angle;
            let qa = prev_char.character_core.angle;
            // If the player moves their weapon through top, then change
            // the end angle by 2*Pi, so that the mix function will use the
            // short path and not the long one.
            if pa as f32 > 256.0 * PI && qa < 0 {
                mix_f32(qa as f32, pa as f32 - 256.0 * 2.0 * PI, intra) / 256.0
            } else if pa < 0 && qa as f32 > 256.0 * PI {
                mix_f32(qa as f32, pa as f32 + 256.0 * 2.0 * PI, intra) / 256.0
            } else {
                mix_f32(qa as f32, pa as f32, intra) / 256.0
            }
        }
    }

    /// `RenderHookCollLine`.
    fn render_hook_coll_line(
        &self,
        ctx: &mut Ctx<'_>,
        screen_rect: &ScreenRect,
        prev_char: &NetObjCharacter,
        player_char: &NetObjCharacter,
        client_id: i32,
    ) {
        let prev = *prev_char;
        let player = *player_char;
        assert!(
            (0..MAX_CLIENTS as i32).contains(&client_id),
            "invalid client id ({client_id})"
        );
        if !ctx.gs.game_info.allow_hook_coll {
            return;
        }
        let dummy = ctx.dummy();
        let cfg = ctx.config().clone();
        let local = ctx.gs.snap.local_client_id == client_id;
        if renet_video::is_current() && cfg.cl_video_show_hook_coll_other == 0 && !local {
            return;
        }
        let env = PredictEnv::from_client(ctx.client);
        let predict_dummy = env.predict_dummy(ctx.gs);
        let demo = ctx.client.state() == ClientState::DemoPlayback;

        let mut aim = player.player_flags & PLAYERFLAG_AIM != 0;
        if !ctx.client.server_cap_any_player_flag() {
            for i in 0..2 {
                if client_id == ctx.gs.local_ids[i] {
                    aim = ctx.comps.controls().show_hook_coll[i] != 0;
                    break;
                }
            }
        }

        if predict_dummy && cfg.cl_dummy_copy_moves != 0 && ctx.gs.local_ids[1 - dummy] == client_id
        {
            aim = false; // don't use unpredicted with copy moves
        }

        let coll_setting = if local {
            cfg.cl_show_hook_coll_own
        } else {
            cfg.cl_show_hook_coll_other
        };
        let always_render_hook_coll = coll_setting == 2;
        let mut render_hook_coll_player = aim && coll_setting > 0;
        let show_hook_coll = ctx.comps.controls().show_hook_coll[dummy] != 0;
        if local && !demo {
            render_hook_coll_player = show_hook_coll && cfg.cl_show_hook_coll_own > 0;
        }
        if predict_dummy
            && cfg.cl_dummy_copy_moves != 0
            && ctx.gs.local_ids[1 - dummy] == client_id
            && show_hook_coll
            && !demo
        {
            render_hook_coll_player = cfg.cl_show_hook_coll_other > 0;
        }

        if !always_render_hook_coll && !render_hook_coll_player {
            return;
        }

        let cd = &ctx.gs.clients[client_id as usize];
        let intra = if cd.is_predicted {
            ctx.client.pred_intra_game_tick(dummy)
        } else {
            ctx.client.intra_game_tick(dummy)
        };
        let ang = self.get_player_target_angle(ctx, &prev, &player, client_id, intra);

        let position = ctx.gs.clients[client_id as usize].render_pos;
        let dir = direction(ang);

        // When the other player isn't predicted, we don't know their tunes.
        // Use our own tunes instead. This is wrong, but a good heuristic.
        let (hook_length, hook_fire_speed) = {
            let cd = &ctx.gs.clients[client_id as usize];
            let core = if cd.is_predicted {
                &cd.predicted
            } else {
                &ctx.gs.clients[ctx.gs.local_ids[dummy] as usize].predicted
            };
            (
                core.tuning.hook_length.get(),
                core.tuning.hook_fire_speed.get(),
            )
        };

        let collision = &ctx.gs.collision;
        // Check, if the player is outside the screen-rect
        // If the map contains hook teleports, we are out of luck since we don't know if it will enter the screen at any point.
        if !collision.has_hook_tele_ins() {
            let max_hook_reach = hook_length + hook_fire_speed;
            if position.x < screen_rect.top_left.x - if dir.x >= 0.0 { max_hook_reach } else { 0.0 }
                || position.x
                    > screen_rect.bottom_right.x + if dir.x <= 0.0 { max_hook_reach } else { 0.0 }
                || position.y
                    < screen_rect.top_left.y - if dir.y >= 0.0 { max_hook_reach } else { 0.0 }
                || position.y
                    > screen_rect.bottom_right.y + if dir.y <= 0.0 { max_hook_reach } else { 0.0 }
            {
                return;
            }
        }

        let hook_start_distance = PHYSICAL_SIZE * 1.5;

        // janky physics
        if hook_length < hook_start_distance || hook_fire_speed <= 0.0 {
            return;
        }

        let mut quantized_direction = dir;
        let start_offset = dir * hook_start_distance;
        let mut base_pos = position;
        let mut line_start_pos = base_pos + start_offset;
        let mut segment_start_pos = line_start_pos;

        let mut hook_coll_color = hsl(cfg.cl_hook_coll_color_no_coll, false);
        let mut line_segments: Vec<LineItem> = Vec::new();

        let max_hook_ticks = 5 * ctx.client.game_tick_speed(); // calculating above 5 seconds is very expensive and unlikely to happen
        let intra_game_tick = ctx.client.intra_game_tick(dummy);

        let add_hook_player_segment = |segs: &mut Vec<LineItem>,
                                       color: &mut ColorRgba,
                                       start_pos: Vec2,
                                       end_pos: Vec2,
                                       hookable_player_position: Vec2,
                                       hit_pos: Vec2| {
            *color = hsl(cfg.cl_hook_coll_color_tee_coll, false);
            // stop hookline at player circle so it looks better
            let mut inter = [Vec2::default(); 2];
            let n = intersect_line_circle(
                start_pos,
                end_pos,
                hookable_player_position,
                PHYSICAL_SIZE * 1.45 / 2.0,
                &mut inter,
            );
            if n == 2 {
                if distance(position, inter[0]) < distance(position, inter[1]) {
                    segs.push(line_item(start_pos, inter[0]));
                } else {
                    segs.push(line_item(start_pos, inter[1]));
                }
            } else if n == 1 {
                segs.push(line_item(start_pos, inter[0]));
            } else {
                segs.push(line_item(start_pos, hit_pos));
            }
        };

        let quantize = |q: &mut Vec2| {
            q.x = round_to_int(q.x * 256.0) as f32 / 256.0;
            q.y = round_to_int(q.y * 256.0) as f32 / 256.0;
        };

        // simulate the hook into the future
        let mut hook_tick = 0;
        let mut hook_entered_telehook = false;
        let mut hook_tip_line_segment: Option<LineItem> = None;
        while hook_tick < max_hook_ticks {
            let mut segment_end_pos = segment_start_pos + quantized_direction * hook_fire_speed;

            // check if a hook would enter retracting state in this tick
            if distance(base_pos, segment_end_pos) > hook_length {
                // check if the retracting hook hits a player
                if !hook_entered_telehook {
                    let mut retracting_hook_end_pos =
                        base_pos + normalize(segment_end_pos - base_pos) * hook_length;
                    // you can't hook a player, if the hook is behind solids, however you miss the solids as well
                    let (inter, _tele) = collision.intersect_line_tele_hook(
                        segment_start_pos,
                        retracting_hook_end_pos,
                        true,
                    );
                    let hit = inter.tile;
                    let hit_pos = inter.collision;

                    if let Some((_, closest, player_pos)) = intersect_character(
                        ctx.gs,
                        intra_game_tick,
                        segment_start_pos,
                        hit_pos,
                        client_id,
                    ) {
                        retracting_hook_end_pos = closest;
                        add_hook_player_segment(
                            &mut line_segments,
                            &mut hook_coll_color,
                            line_start_pos,
                            segment_end_pos,
                            player_pos,
                            retracting_hook_end_pos,
                        );
                        break;
                    }

                    // Retracting hooks don't go through hook teleporters
                    if hit != 0 && hit != TILE_TELEINHOOK {
                        // The hook misses the player, but also misses the solid
                        line_segments.push(line_item(line_start_pos, segment_start_pos));
                        // The player hook misses due to a solid
                        hook_tip_line_segment = Some(line_item(segment_start_pos, hit_pos));
                        break;
                    }

                    // we are missing the player, the solid hookline stopped already, but we want this extra line segment
                    // the player-hooking-hook is only longer, if we didn't go through a tele hook
                    hook_tip_line_segment =
                        Some(line_item(segment_start_pos, retracting_hook_end_pos));
                }

                // the line is too long here, and the hook retracts, use old position
                line_segments.push(line_item(line_start_pos, segment_start_pos));
                break;
            }

            // check for map collisions
            let (inter, tele) =
                collision.intersect_line_tele_hook(segment_start_pos, segment_end_pos, true);
            let hit = inter.tile;
            let hit_pos = inter.collision;
            let tele = tele.unwrap_or(0);

            // check if we intersect a player
            if let Some((_, closest, player_pos)) = intersect_character(
                ctx.gs,
                intra_game_tick,
                segment_start_pos,
                hit_pos,
                client_id,
            ) {
                segment_end_pos = closest;
                add_hook_player_segment(
                    &mut line_segments,
                    &mut hook_coll_color,
                    line_start_pos,
                    hit_pos,
                    player_pos,
                    segment_end_pos,
                );
                break;
            }

            // we hit nothing, continue calculating segments
            if hit == 0 {
                segment_start_pos = segment_end_pos;
                segment_start_pos.x = round_to_int(segment_start_pos.x) as f32;
                segment_start_pos.y = round_to_int(segment_start_pos.y) as f32;

                // direction is always the same after the first tick quantization
                if hook_tick == 0 {
                    quantize(&mut quantized_direction);
                }
                hook_tick += 1;
                continue;
            }

            // we hit a solid / hook stopper
            if hit != TILE_TELEINHOOK {
                if hit != TILE_NOHOOK {
                    hook_coll_color = hsl(cfg.cl_hook_coll_color_hookable_coll, false);
                }
                line_segments.push(line_item(line_start_pos, hit_pos));
                break;
            }

            // we are hitting TILE_TELEINHOOK
            line_segments.push(line_item(line_start_pos, hit_pos));
            hook_entered_telehook = true;

            // check tele outs
            let tele_outs = collision.tele_outs(tele - 1);
            if tele_outs.is_empty() {
                // the hook gets stuck, this is a feature or a bug
                hook_coll_color = hsl(cfg.cl_hook_coll_color_hookable_coll, false);
                break;
            } else if tele_outs.len() > 1 {
                // we don't know which teleout the hook takes, just invert the color
                hook_coll_color = color_invert(hsl(cfg.cl_hook_coll_color_tee_coll, false));
                break;
            }

            // go through one teleout, update positions and continue
            base_pos = tele_outs[0];
            line_start_pos = base_pos; // make the line start in the teleporter to prevent a gap
            segment_start_pos = base_pos + dir * hook_start_distance;
            segment_start_pos.x = round_to_int(segment_start_pos.x) as f32;
            segment_start_pos.y = round_to_int(segment_start_pos.y) as f32;

            // direction is always the same after the first tick quantization
            if hook_tick == 0 {
                quantize(&mut quantized_direction);
            }
            hook_tick += 1;
        }

        // The hook line is too expensive to calculate and didn't hit anything before, just set a straight line
        if hook_tick >= max_hook_ticks && line_segments.is_empty() {
            // we simply don't know if we hit anything or not
            hook_coll_color = color_invert(hsl(cfg.cl_hook_coll_color_tee_coll, false));
            line_segments.push(line_item(
                line_start_pos,
                base_pos + quantized_direction * hook_length,
            ));
        }

        // add a line from the player to the start position to prevent a visual gap
        line_segments.push(line_item(position, position + start_offset));

        if always_render_hook_coll && render_hook_coll_player {
            // invert the hook coll colors when using cl_show_hook_coll_always and +showhookcoll is pressed
            hook_coll_color = color_invert(hook_coll_color);
        }

        // Render hook coll line
        let hook_coll_size = if local {
            cfg.cl_hook_coll_size
        } else {
            cfg.cl_hook_coll_size_other
        };

        let mut alpha = if is_other_team(ctx.gs, client_id) {
            cfg.cl_show_others_alpha as f32 / 100.0
        } else {
            1.0
        };
        alpha *= cfg.cl_hook_coll_alpha as f32 / 100.0;
        if alpha <= 0.0 {
            return;
        }
        let hook_coll_tip_color = hsl(cfg.cl_hook_coll_tip_color, true);
        let zoom = ctx.comps.camera().zoom;

        let mut gfx = ctx.media.graphics.borrow_mut();
        gfx.texture_clear();
        if hook_coll_size > 0 {
            let mut quads: Vec<FreeformItem> = Vec::with_capacity(line_segments.len());
            let line_width = 0.5 + (hook_coll_size - 1) as f32 * 0.25;
            let perp_to_angle = normalize(Vec2::new(dir.y, -dir.x)) * zoom;
            let convert = |quads: &mut Vec<FreeformItem>, seg: &LineItem| {
                let init = Vec2::new(seg.x0, seg.y0);
                let finish = Vec2::new(seg.x1, seg.y1);
                let p0 = finish + perp_to_angle * -line_width;
                let p1 = finish + perp_to_angle * line_width;
                let p2 = init + perp_to_angle * -line_width;
                let p3 = init + perp_to_angle * line_width;
                quads.push(FreeformItem::new(
                    p0.x, p0.y, p1.x, p1.y, p2.x, p2.y, p3.x, p3.y,
                ));
            };
            for seg in &line_segments {
                convert(&mut quads, seg);
            }
            line_segments.clear();

            gfx.quads_begin();
            gfx.set_color(with_alpha(hook_coll_color, alpha));
            gfx.quads_draw_freeform(&quads);
            if let Some(tip) = hook_tip_line_segment
                && hook_coll_tip_color.a > 0.0
            {
                quads.clear();
                convert(&mut quads, &tip);
                gfx.set_color(with_multiplied_alpha(hook_coll_tip_color, alpha));
                gfx.quads_draw_freeform(&quads);
            }
            gfx.quads_end();
        } else {
            gfx.lines_begin();
            gfx.set_color(with_alpha(hook_coll_color, alpha));
            gfx.lines_draw(&line_segments);
            if let Some(tip) = hook_tip_line_segment
                && hook_coll_tip_color.a > 0.0
            {
                gfx.set_color(with_multiplied_alpha(hook_coll_tip_color, alpha));
                gfx.lines_draw(&[tip]);
            }
            gfx.lines_end();
        }
    }

    /// `RenderHook`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_hook(
        &self,
        ctx: &mut Ctx<'_>,
        screen_rect: &ScreenRect,
        prev_char: &NetObjCharacter,
        player_char: &NetObjCharacter,
        render_info: &TeeRenderInfo,
        client_id: i32,
        mut intra: f32,
    ) {
        let fast_hook = if client_id >= 0 {
            crate::prediction::get_fast_input_hook_pos(ctx, client_id)
        } else {
            None
        };
        if let Some(sample) = fast_hook {
            if !sample.active {
                return;
            }
        } else if player_char.character_core.hook_state <= 0 {
            return;
        }
        let prev = *prev_char;
        let player = *player_char;
        let mut render_info = *render_info;
        let hooked = fast_hook.map_or(player_char.character_core.hooked_player, |s| s.hooked_player);

        // don't render hooks to not active character cores
        if hooked != -1 && !ctx.gs.snap.characters[hooked as usize].active {
            return;
        }
        let dummy = ctx.dummy();
        let cfg = ctx.config().clone();

        if client_id >= 0 {
            intra = if ctx.gs.clients[client_id as usize].is_predicted {
                ctx.client.pred_intra_game_tick(dummy)
            } else {
                ctx.client.intra_game_tick(dummy)
            };
        }

        let other_team = is_other_team(ctx.gs, client_id);
        let mut alpha = if other_team || client_id < 0 {
            cfg.cl_show_others_alpha as f32 / 100.0
        } else {
            1.0
        };
        if client_id == -2 {
            // ghost
            alpha = cfg.cl_race_ghost_alpha as f32 / 100.0;
        }

        render_info.size = 64.0;

        let position = if (0..MAX_CLIENTS as i32).contains(&client_id) {
            ctx.gs.clients[client_id as usize].render_pos
        } else {
            mix(char_pos(&prev), char_pos(&player), intra)
        };

        let mut gfx = ctx.media.graphics.borrow_mut();
        // draw hook
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        if client_id < 0 {
            gfx.set_color_rgba(1.0, 1.0, 1.0, 0.5);
        }

        let pos = position;
        let hook_pos = if (0..MAX_CLIENTS as i32).contains(&hooked) {
            ctx.gs.clients[hooked as usize].render_pos
        } else if let Some(sample) = fast_hook {
            sample.hook_pos
        } else {
            mix(
                Vec2::new(
                    prev.character_core.hook_x as f32,
                    prev.character_core.hook_y as f32,
                ),
                Vec2::new(
                    player.character_core.hook_x as f32,
                    player.character_core.hook_y as f32,
                ),
                intra,
            )
        };

        if (pos.x < screen_rect.top_left.x && hook_pos.x < screen_rect.top_left.x)
            || (pos.x > screen_rect.bottom_right.x && hook_pos.x > screen_rect.bottom_right.x)
            || (pos.y < screen_rect.top_left.y && hook_pos.y < screen_rect.top_left.y)
            || (pos.y > screen_rect.bottom_right.y && hook_pos.y > screen_rect.bottom_right.y)
        {
            return;
        }

        let d = distance(pos, hook_pos);
        let dir = normalize(pos - hook_pos);

        let hook_glow_color = if renet_extented::should_render_hook_glow(
            &ctx.gs.extented,
            client_id,
            ctx.gs.local_ids,
            ctx.gs.snap.spec_info.active,
            ctx.gs.snap.spec_info.spectator_id,
        ) {
            let col = renet_extented::resolve_hook_glow_color(
                &ctx.gs.extented,
                tee_glow_color(&render_info, ctx.config().cl_dummy as usize),
                d * 0.05,
                ctx.client.global_time() as f64,
            );
            renet_extented::render_hook_glow_chain(
                &mut gfx,
                pos,
                hook_pos,
                col,
                ctx.gs.extented.hook_glow_thickness as f32,
                ctx.gs.extented.hook_glow_intensity as f32 / 100.0,
                alpha,
            );
            Some(col)
        } else {
            None
        };

        gfx.texture_set(ctx.gs.game_skin.sprite_hook_head);
        gfx.quads_set_rotation(angle(dir) + PI);
        // render head
        let mut quad_offset = NUM_WEAPONS * 2 + 2;
        if let Some(glow_col) = hook_glow_color {
            let glow_int = alpha * (ctx.gs.extented.hook_glow_intensity as f32 / 100.0);
            let head_pad = 1.0 + (ctx.gs.extented.hook_glow_thickness as f32 * 0.045);
            gfx.blend_additive();
            for (scale_mul, a_mul) in [(head_pad + 0.14, 0.32), (head_pad, 0.46)] {
                gfx.set_color_rgba(
                    glow_col.r,
                    glow_col.g,
                    glow_col.b,
                    (glow_int * a_mul).min(0.95),
                );
                gfx.render_quad_container_as_sprite(
                    self.weapon_emote_quad_container_index,
                    quad_offset,
                    hook_pos.x,
                    hook_pos.y,
                    scale_mul,
                    scale_mul,
                );
            }
            gfx.blend_normal();
        }
        set_rgb_tint_color(ctx, &mut gfx, client_id, ctx.gs.extented.rgb_hook != 0, alpha);
        gfx.render_quad_container_as_sprite(
            self.weapon_emote_quad_container_index,
            quad_offset,
            hook_pos.x,
            hook_pos.y,
            1.0,
            1.0,
        );

        // render chain
        quad_offset += 1;
        let mut chain: Vec<RenderSpriteInfo> = Vec::new();
        let mut f = 24.0f32;
        while f < d && chain.len() < 1024 {
            let p = hook_pos + dir * f;
            chain.push(RenderSpriteInfo {
                pos: GVec2::new(p.x, p.y),
                scale: 1.0,
                rotation: angle(dir) + PI,
            });
            f += 24.0;
        }
        gfx.texture_set(ctx.gs.game_skin.sprite_hook_chain);
        gfx.render_quad_container_as_sprite_multiple(
            self.weapon_emote_quad_container_index,
            quad_offset,
            &chain,
        );

        gfx.quads_set_rotation(0.0);
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);

        self.render_hand(
            ctx,
            &mut gfx,
            &render_info,
            position,
            normalize(hook_pos - pos),
            -PI / 2.0,
            Vec2::new(20.0, 0.0),
            alpha,
        );
    }

    /// `RenderPlayer`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_player(
        &mut self,
        ctx: &mut Ctx<'_>,
        screen_rect: &ScreenRect,
        prev_char: &NetObjCharacter,
        player_char: &NetObjCharacter,
        render_info: &TeeRenderInfo,
        client_id: i32,
        mut intra: f32,
    ) {
        let prev = *prev_char;
        let mut player = *player_char;
        let pc = player.character_core;
        let is_hard_frozen = if (0..MAX_CLIENTS as i32).contains(&client_id) {
            let ci = client_id as usize;
            if client_id == ctx.gs.local_ids[0] || client_id == ctx.gs.local_ids[1] {
                ctx.gs.clients[ci].predicted.freeze_end != 0
            } else {
                let c = &ctx.gs.clients[ci];
                let ch = &ctx.gs.snap.characters[ci];
                c.freeze_end != 0 || (ch.has_extended_data && ch.extended_data.freeze_end != 0)
            }
        } else {
            false
        };
        if is_hard_frozen
            && ctx.gs.extented.frozen_keep_skin != 0
            && ctx.gs.extented.frozen_show_weapon != 0
        {
            let (wanted_weapon, _fire) = self.client_frozen_fire_and_wanted(ctx, client_id);
            let c = &ctx.gs.clients[client_id as usize];
            player.weapon = renet_extented::resolve_frozen_selected_weapon(
                wanted_weapon,
                c.predicted.active_weapon,
                c.last_unfrozen_weapon,
            );
        }

        let position = if (0..MAX_CLIENTS as i32).contains(&client_id) {
            ctx.gs.clients[client_id as usize].render_pos
        } else {
            mix(char_pos(&prev), char_pos(&player), intra)
        };

        if !screen_rect.inside(gv(position)) {
            return;
        }

        let mut render_info = *render_info;
        let dummy = ctx.dummy();
        let cfg = ctx.config().clone();

        let paused = crate::gameclient::is_world_paused(ctx.gs)
            || crate::gameclient::is_demo_playback_paused(ctx);
        let local = ctx.gs.snap.local_client_id == client_id;
        let other_team = is_other_team(ctx.gs, client_id);
        let mut alpha = if other_team || client_id < 0 {
            cfg.cl_show_others_alpha as f32 / 100.0
        } else {
            1.0
        };
        if client_id == -2 {
            // ghost
            alpha = cfg.cl_race_ghost_alpha as f32 / 100.0;
        }
        // TODO: snd_game_volume_others
        let volume = 1.0f32;

        // set size
        render_info.size = 64.0;

        if client_id >= 0 {
            intra = if ctx.gs.clients[client_id as usize].is_predicted {
                ctx.client.pred_intra_game_tick(dummy)
            } else {
                ctx.client.intra_game_tick(dummy)
            };
        }

        let client = &*ctx.client;
        let last_game_tick_time = *self
            .last_game_tick_time
            .get_or_insert_with(|| client.game_tick_time(dummy));
        let last_pred_intra_tick = *self
            .last_pred_intra_tick
            .get_or_insert_with(|| client.pred_intra_game_tick(dummy));
        let (last_game_tick_time, last_pred_intra_tick) = if !paused {
            let a = client.game_tick_time(dummy);
            let b = client.pred_intra_game_tick(dummy);
            self.last_game_tick_time = Some(a);
            self.last_pred_intra_tick = Some(b);
            (a, b)
        } else {
            (last_game_tick_time, last_pred_intra_tick)
        };

        let tick_speed = client.game_tick_speed();
        let mut predict_local_weapons = false;
        let mut attack_time = (client.prev_game_tick(dummy) - player.attack_tick) as f32
            / tick_speed as f32
            + client.game_tick_time(dummy);
        let mut last_attack_time = (client.prev_game_tick(dummy) - player.attack_tick) as f32
            / tick_speed as f32
            + last_game_tick_time;
        let env = PredictEnv::from_client(client);
        if client_id >= 0
            && ctx.gs.clients[client_id as usize].is_predicted_local
            && env.anti_ping_gunfire(ctx.gs)
        {
            predict_local_weapons = true;
            attack_time = (client.pred_intra_game_tick(dummy)
                + (client.pred_game_tick(dummy) - 1 - player.attack_tick) as f32)
                / tick_speed as f32;
            last_attack_time = (last_pred_intra_tick
                + (client.pred_game_tick(dummy) - 1 - player.attack_tick) as f32)
                / tick_speed as f32;
        }
        let attack_ticks_passed = attack_time * tick_speed as f32;

        let ang = self.get_player_target_angle(ctx, &prev, &player, client_id, intra);

        let dir = direction(ang);
        let vel = mix(
            Vec2::new(
                prev.character_core.vel_x as f32 / 256.0,
                prev.character_core.vel_y as f32 / 256.0,
            ),
            Vec2::new(pc.vel_x as f32 / 256.0, pc.vel_y as f32 / 256.0),
            intra,
        );

        // GameClient()->m_Flow.Add(Position, Vel * 100.0f, 10.0f): no-op, see the module docs

        render_info.got_air_jump = pc.jumped & 2 == 0;
        render_info.feet_flipped = false;

        let stationary = pc.vel_x <= 1 && pc.vel_x >= -1;
        let in_air = !ctx
            .gs
            .collision
            .check_point(pc.x as f32, (pc.y + 16) as f32);
        let running = pc.vel_x >= 5000 || pc.vel_x <= -5000;
        let want_other_dir =
            (pc.direction == -1 && vel.x > 0.0) || (pc.direction == 1 && vel.x < 0.0);
        let inactive = client_id >= 0
            && (ctx.gs.clients[client_id as usize].afk
                || ctx.gs.clients[client_id as usize].paused);

        // evaluate animation
        let mut walk_time = (position.x % 100.0) / 100.0;
        let mut run_time = (position.x % 200.0) / 200.0;

        // Don't do a moon walk outside the left border
        if walk_time < 0.0 {
            walk_time += 1.0;
        }
        if run_time < 0.0 {
            run_time += 1.0;
        }

        let anims = DATA.animations;
        let mut state = AnimState::default();
        state.set(&anims[ANIM_BASE as usize], 0.0);

        if in_air {
            state.add(&anims[ANIM_INAIR as usize], 0.0, 1.0); // TODO: some sort of time here
        } else if stationary {
            if inactive {
                let a = if dir.x < 0.0 {
                    ANIM_SIT_LEFT
                } else {
                    ANIM_SIT_RIGHT
                };
                state.add(&anims[a as usize], 0.0, 1.0); // TODO: some sort of time here
                render_info.feet_flipped = true;
            } else {
                state.add(&anims[ANIM_IDLE as usize], 0.0, 1.0); // TODO: some sort of time here
            }
        } else if !want_other_dir {
            if running {
                let a = if pc.vel_x < 0 {
                    ANIM_RUN_LEFT
                } else {
                    ANIM_RUN_RIGHT
                };
                state.add(&anims[a as usize], run_time, 1.0);
            } else {
                state.add(&anims[ANIM_WALK as usize], walk_time, 1.0);
            }
        }

        let hammer_animation_time_scale = 5.0f32;
        if player.weapon == WEAPON_HAMMER {
            state.add(
                &anims[ANIM_HAMMER_SWING as usize],
                clamp_f32(last_attack_time * hammer_animation_time_scale, 0.0, 1.0),
                1.0,
            );
        }
        if player.weapon == WEAPON_NINJA {
            state.add(
                &anims[ANIM_NINJA_SWING as usize],
                clamp_f32(last_attack_time * 2.0, 0.0, 1.0),
                1.0,
            );
        }

        // do skidding
        if !in_air && want_other_dir && length(vel * 50.0) > 500.0 {
            crate::with_slot!(ctx, effects, |e, cx| e.skid_trail(
                cx,
                position,
                vel,
                pc.direction,
                alpha,
                volume
            ));
        }

        // draw gun
        if player.weapon >= 0 && render_info.tee_render_flags & TEE_NO_WEAPON == 0 {
            let weapons = DATA.weapons.id;
            {
                let mut gfx = ctx.media.graphics.borrow_mut();
                set_rgb_tint_color(
                    ctx,
                    &mut gfx,
                    client_id,
                    ctx.gs.extented.rgb_weapons != 0,
                    alpha,
                );
            }

            // normal weapons
            let current_weapon = player.weapon.clamp(0, NUM_WEAPONS - 1);
            let w = &weapons[current_weapon as usize];
            ctx.media
                .graphics
                .borrow_mut()
                .texture_set(ctx.gs.game_skin.sprite_weapons[current_weapon as usize]);
            let mut quad_offset = current_weapon * 2 + if dir.x < 0.0 { 1 } else { 0 };

            let mut weapon_position;
            let is_sit = inactive && !in_air && stationary;

            if player.weapon == WEAPON_HAMMER {
                let gun = &weapons[WEAPON_GUN as usize];
                let pose = renet_extented::compute_hammer_pose(renet_extented::HammerPoseInput {
                    mode: ctx.gs.extented.hammer_mode,
                    pos_x: position.x,
                    pos_y: position.y,
                    dir_x: dir.x,
                    dir_y: dir.y,
                    aim_angle: ang,
                    attach_x: state.attach.x,
                    attach_y: state.attach.y,
                    attach_angle: state.attach.angle,
                    offset_x: w.offsetx,
                    offset_y: w.offsety,
                    gun_offset_x: gun.offsetx,
                    gun_offset_y: gun.offsety,
                    is_sit,
                    inactive,
                    last_attack_time,
                    attack_ticks_passed,
                });
                weapon_position = Vec2::new(pose.x, pose.y);
                {
                    let mut gfx = ctx.media.graphics.borrow_mut();
                    gfx.quads_set_rotation(pose.rotation);
                    gfx.render_quad_container_as_sprite(
                        self.weapon_emote_quad_container_index,
                        quad_offset,
                        weapon_position.x,
                        weapon_position.y,
                        1.0,
                        1.0,
                    );
                }
                if pose.draw_hand {
                    let mut gfx = ctx.media.graphics.borrow_mut();
                    gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
                    gfx.quads_set_rotation(0.0);
                    self.render_hand(
                        ctx,
                        &mut gfx,
                        &render_info,
                        Vec2::new(pose.hand_x, pose.hand_y),
                        dir,
                        -3.0 * PI / 4.0,
                        Vec2::new(-15.0, 4.0),
                        alpha,
                    );
                }
            } else if player.weapon == WEAPON_NINJA {
                weapon_position = position;
                weapon_position.y += w.offsety;
                if is_sit {
                    weapon_position.y += 3.0;
                }

                if dir.x < 0.0 {
                    ctx.media
                        .graphics
                        .borrow_mut()
                        .quads_set_rotation(-PI / 2.0 - state.attach.angle * PI * 2.0);
                    weapon_position.x -= w.offsetx;
                    let p = weapon_position + Vec2::new(32.0, 0.0);
                    crate::with_slot!(ctx, effects, |e, cx| e.powerup_shine(
                        cx,
                        p,
                        Vec2::new(32.0, 12.0),
                        alpha
                    ));
                } else {
                    ctx.media
                        .graphics
                        .borrow_mut()
                        .quads_set_rotation(-PI / 2.0 + state.attach.angle * PI * 2.0);
                    let p = weapon_position - Vec2::new(32.0, 0.0);
                    crate::with_slot!(ctx, effects, |e, cx| e.powerup_shine(
                        cx,
                        p,
                        Vec2::new(32.0, 12.0),
                        alpha
                    ));
                }
                ctx.media
                    .graphics
                    .borrow_mut()
                    .render_quad_container_as_sprite(
                        self.weapon_emote_quad_container_index,
                        quad_offset,
                        weapon_position.x,
                        weapon_position.y,
                        1.0,
                        1.0,
                    );

                // HADOKEN
                let num_muzzles = w.sprite_muzzles.len() as i32;
                if attack_time <= 1.0 / 6.0 && num_muzzles != 0 {
                    let mut ite_x = crate::rand::rand() % num_muzzles;
                    let last = *self.last_ite_x_ninja.get_or_insert(ite_x);
                    if paused {
                        ite_x = last;
                    } else {
                        self.last_ite_x_ninja = Some(ite_x);
                    }
                    // m_aSpriteMuzzles[IteX] is never null in the content data
                    let mut hadoken_direction = if predict_local_weapons || client_id < 0 {
                        char_pos(player_char) - char_pos(prev_char)
                    } else {
                        let ch = &ctx.gs.snap.characters[client_id as usize];
                        char_pos(&ch.cur) - char_pos(&ch.prev)
                    };
                    let mut hadoken_angle = 0.0;
                    if absolute(hadoken_direction.x) > 0.0001
                        || absolute(hadoken_direction.y) > 0.0001
                    {
                        hadoken_direction = normalize(hadoken_direction);
                        hadoken_angle = angle(hadoken_direction);
                    } else {
                        hadoken_direction = Vec2::new(1.0, 0.0);
                    }
                    let mut gfx = ctx.media.graphics.borrow_mut();
                    gfx.quads_set_rotation(hadoken_angle);
                    quad_offset = ite_x * 2;
                    weapon_position = position;
                    let offset_x = w.muzzleoffsetx;
                    weapon_position = weapon_position - hadoken_direction * offset_x;
                    gfx.texture_set(
                        ctx.gs.game_skin.sprite_weapons_muzzles[current_weapon as usize]
                            [ite_x as usize],
                    );
                    gfx.render_quad_container_as_sprite(
                        self.weapon_sprite_muzzle_quad_container_index[current_weapon as usize],
                        quad_offset,
                        weapon_position.x,
                        weapon_position.y,
                        1.0,
                        1.0,
                    );
                }
            } else {
                let mut gfx = ctx.media.graphics.borrow_mut();
                let mut recoil = 0.0;
                let a = attack_ticks_passed / 5.0;
                if a < 1.0 {
                    recoil = (a * PI).sin();
                }
                let mut weapon_ang = state.attach.angle * PI * 2.0 + ang;
                let (kick_back, lift, pitch_kick, override_recoil) = if player.weapon == WEAPON_GUN {
                    renet_extented::pistol_visual_recoil(&ctx.gs.extented, attack_ticks_passed)
                } else {
                    (0.0, 0.0, 0.0, false)
                };
                if pitch_kick > 0.0 {
                    weapon_ang += if dir.x < 0.0 { pitch_kick } else { -pitch_kick };
                }
                let total_back = if override_recoil {
                    kick_back
                } else {
                    recoil * 10.0
                };
                let up_vec = if dir.x < 0.0 {
                    Vec2::new(-dir.y, dir.x)
                } else {
                    Vec2::new(dir.y, -dir.x)
                };
                weapon_position = position + dir * w.offsetx - dir * total_back + up_vec * lift;
                weapon_position.y += w.offsety;
                if is_sit {
                    weapon_position.y += 3.0;
                }
                if player.weapon == WEAPON_GUN && cfg.cl_old_gun_position != 0 {
                    weapon_position.y -= 8.0;
                }
                gfx.quads_set_rotation(weapon_ang);
                gfx.render_quad_container_as_sprite(
                    self.weapon_emote_quad_container_index,
                    quad_offset,
                    weapon_position.x,
                    weapon_position.y,
                    1.0,
                    1.0,
                );
            }

            if client_id >= 0 {
                let mut offset_y = -w.muzzleoffsety;
                if dir.x < 0.0 {
                    offset_y = -offset_y;
                }
                let dir_y = Vec2::new(-dir.y, dir.x);
                let fx_muzzle = weapon_position + dir * w.muzzleoffsetx + dir_y * offset_y;
                ctx.gs.pistol_fx.observe_pistol_shot(
                    client_id as usize,
                    player.weapon,
                    player.attack_tick,
                    attack_ticks_passed,
                    fx_muzzle,
                    weapon_position,
                    dir,
                    alpha,
                    &ctx.gs.extented,
                );
            }

            if player.weapon == WEAPON_GUN || player.weapon == WEAPON_SHOTGUN {
                // check if we're firing stuff
                let num_muzzles = w.sprite_muzzles.len() as i32;
                if num_muzzles != 0 {
                    let mut alpha_muzzle = 0.0;
                    if attack_ticks_passed < w.muzzleduration + 3.0 {
                        let t = attack_ticks_passed / w.muzzleduration;
                        alpha_muzzle = mix_f32(2.0, 0.0, clamp_f32(t, 0.0, 1.0));
                    }

                    let mut ite_x = crate::rand::rand() % num_muzzles;
                    let last = *self.last_ite_x_gun.get_or_insert(ite_x);
                    if paused {
                        ite_x = last;
                    } else {
                        self.last_ite_x_gun = Some(ite_x);
                    }
                    if alpha_muzzle > 0.0 {
                        let mut offset_y = -w.muzzleoffsety;
                        quad_offset = ite_x * 2 + if dir.x < 0.0 { 1 } else { 0 };
                        if dir.x < 0.0 {
                            offset_y = -offset_y;
                        }
                        let dir_y = Vec2::new(-dir.y, dir.x);
                        let muzzle_pos = weapon_position + dir * w.muzzleoffsetx + dir_y * offset_y;
                        let mut gfx = ctx.media.graphics.borrow_mut();
                        gfx.texture_set(
                            ctx.gs.game_skin.sprite_weapons_muzzles[current_weapon as usize]
                                [ite_x as usize],
                        );
                        gfx.render_quad_container_as_sprite(
                            self.weapon_sprite_muzzle_quad_container_index[current_weapon as usize],
                            quad_offset,
                            muzzle_pos.x,
                            muzzle_pos.y,
                            1.0,
                            1.0,
                        );
                    }
                }
            }
            let mut gfx = ctx.media.graphics.borrow_mut();
            gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
            gfx.quads_set_rotation(0.0);

            match player.weapon {
                WEAPON_GUN => self.render_hand(
                    ctx,
                    &mut gfx,
                    &render_info,
                    weapon_position,
                    dir,
                    -3.0 * PI / 4.0,
                    Vec2::new(-15.0, 4.0),
                    alpha,
                ),
                WEAPON_SHOTGUN => self.render_hand(
                    ctx,
                    &mut gfx,
                    &render_info,
                    weapon_position,
                    dir,
                    -PI / 2.0,
                    Vec2::new(-5.0, 4.0),
                    alpha,
                ),
                WEAPON_GRENADE => self.render_hand(
                    ctx,
                    &mut gfx,
                    &render_info,
                    weapon_position,
                    dir,
                    -PI / 2.0,
                    Vec2::new(-4.0, 7.0),
                    alpha,
                ),
                _ => {}
            }
        } else if client_id >= 0 {
            ctx.gs.pistol_fx.observe_pistol_shot(
                client_id as usize,
                -1,
                player.attack_tick,
                attack_ticks_passed,
                position,
                position,
                dir,
                alpha,
                &ctx.gs.extented,
            );
        }

        let tee_emote = if ctx.gs.extented.identity_hide != 0
            && ctx.gs.extented.identity_hide_extras != 0
            && crate::gameclient::is_identity_hidden_client(ctx, client_id)
        {
            renet_protocol::game::EMOTE_NORMAL
        } else {
            player.emote
        };

        let config = crate::components::map_layers::render_config(ctx);
        {
            let rt = ctx.media.render_tools.borrow();
            let rt = rt.as_ref().expect("render tools not initialized");
            let mut gfx = ctx.media.graphics.borrow_mut();
            // render the "shadow" tee
            if cfg.cl_unpredicted_shadow == 3
                || (local && cfg.cl_unpredicted_shadow == 1)
                || (!local && cfg.cl_unpredicted_shadow == 2)
            {
                let mut shadow_position = position;
                if client_id >= 0 {
                    let ch = &ctx.gs.snap.characters[client_id as usize];
                    shadow_position = mix(
                        char_pos(&ch.prev),
                        char_pos(&ch.cur),
                        ctx.client.intra_game_tick(dummy),
                    );
                }
                rt.render_tee(
                    &mut gfx,
                    &config,
                    &state,
                    &render_info,
                    tee_emote,
                    gv(dir),
                    gv(shadow_position),
                    cfg.cl_unpredicted_shadow_alpha as f32 / 100.0,
                ); // render ghost
            }

            rt.render_tee(
                &mut gfx,
                &config,
                &state,
                &render_info,
                tee_emote,
                gv(dir),
                gv(position),
                alpha,
            );
        }

        let (tee_anim_scale, _tee_base_size) =
            RenderTools::render_tee_anim_scale_and_base_size(&render_info);
        let body_pos = position + Vec2::new(state.body.x, state.body.y) * tee_anim_scale;
        if render_info.tee_render_flags & TEE_EFFECT_FROZEN != 0 {
            crate::with_slot!(ctx, effects, |e, cx| e.freezing_flakes(
                cx,
                body_pos,
                Vec2::new(32.0, 32.0),
                alpha
            ));
        }

        let show_frozen_hammer = ctx.gs.extented.frozen_hammer_icon != 0
            && is_hard_frozen
            && !(ctx.gs.extented.frozen_keep_skin != 0
                && ctx.gs.extented.frozen_show_weapon != 0
                && player.weapon == WEAPON_HAMMER);
        if show_frozen_hammer && (0..MAX_CLIENTS as i32).contains(&client_id) {
            self.render_frozen_hammer_icon(ctx, client_id, body_pos, dir, alpha);
        }
        if render_info.tee_render_flags & TEE_EFFECT_SPARKLE != 0 {
            crate::with_slot!(ctx, effects, |e, cx| e.sparkle_trail(cx, body_pos, alpha));
        }

        if client_id < 0 {
            return;
        }

        let cd = &ctx.gs.clients[client_id as usize];
        let mut gfx = ctx.media.graphics.borrow_mut();
        let quad_offset_to_emoticon = NUM_WEAPONS * 2 + 2 + 2;
        let hide_chat_emote = (ctx.gs.extented.floating_chat != 0
            && ctx.gs.extented.floating_chat_replace_emote != 0)
            || (ctx.gs.extented.identity_hide != 0
                && ctx.gs.extented.identity_hide_extras != 0
                && crate::gameclient::is_identity_hidden_client(ctx, client_id));
        if player.player_flags & PLAYERFLAG_CHATTING != 0 && !cd.afk && !hide_chat_emote {
            let cur_emoticon = SPRITE_DOTDOT - SPRITE_OOP;
            gfx.texture_set(ctx.gs.emoticons_skin.sprite_emoticons[cur_emoticon as usize]);
            let quad_offset = quad_offset_to_emoticon + cur_emoticon;
            gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
            gfx.render_quad_container_as_sprite(
                self.weapon_emote_quad_container_index,
                quad_offset,
                position.x + 24.0,
                position.y - 40.0,
                1.0,
                1.0,
            );
            gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
            gfx.quads_set_rotation(0.0);
        }

        if cfg.cl_afk_emote != 0 && cd.afk && client_id != ctx.gs.local_ids[1 - dummy] {
            let cur_emoticon = SPRITE_ZZZ - SPRITE_OOP;
            gfx.texture_set(ctx.gs.emoticons_skin.sprite_emoticons[cur_emoticon as usize]);
            let quad_offset = quad_offset_to_emoticon + cur_emoticon;
            gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
            gfx.render_quad_container_as_sprite(
                self.weapon_emote_quad_container_index,
                quad_offset,
                position.x + 24.0,
                position.y - 40.0,
                1.0,
                1.0,
            );
            gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
            gfx.quads_set_rotation(0.0);
        }

        if cfg.cl_showemotes != 0 && !cd.emoticon_ignore && cd.emoticon_start_tick != -1 {
            let tick_speed = ctx.client.game_tick_speed();
            let since_start = (ctx.client.game_tick(dummy) - cd.emoticon_start_tick) as f32
                + (ctx.client.intra_game_tick_since_prev(dummy) - cd.emoticon_start_fraction);
            let from_end = (2 * tick_speed) as f32 - since_start;

            if 0.0 <= since_start && from_end > 0.0 {
                let mut a = 1.0;
                if from_end < (tick_speed / 5) as f32 {
                    a = from_end / (tick_speed as f32 / 5.0);
                }
                let mut h = 1.0;
                if since_start < (tick_speed / 10) as f32 {
                    h = since_start / (tick_speed as f32 / 10.0);
                }
                let mut wiggle = 0.0;
                if since_start < (tick_speed / 5) as f32 {
                    wiggle = since_start / (tick_speed as f32 / 5.0);
                }
                let wiggle_angle = (2.0 * PI * wiggle).sin();

                gfx.quads_set_rotation(PI / 6.0 * wiggle_angle);
                gfx.set_color_rgba(1.0, 1.0, 1.0, a * alpha);
                // client_datas::emoticon is an offset from the first emoticon
                let quad_offset = quad_offset_to_emoticon + cd.emoticon;
                gfx.texture_set(ctx.gs.emoticons_skin.sprite_emoticons[cd.emoticon as usize]);
                gfx.render_quad_container_as_sprite(
                    self.weapon_emote_quad_container_index,
                    quad_offset,
                    position.x,
                    position.y - 23.0 - 32.0 * h,
                    1.0,
                    (64.0 * h) / 64.0,
                );
                gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
                gfx.quads_set_rotation(0.0);
            }
        }
    }

    /// `IsPlayerInfoAvailable`.
    fn is_player_info_available(ctx: &Ctx<'_>, client_id: i32) -> bool {
        let i = client_id as usize;
        ctx.gs.snap.characters[i].active
            && ctx.gs.snap.prev_player_infos[i].is_some()
            && ctx.gs.snap.player_infos[i].is_some()
    }

    fn create_tee_render_info(ctx: &mut Ctx<'_>, skin: &str) -> SharedTeeRenderInfo {
        let mut tee = TeeRenderInfo::new();
        tee.size = 64.0;
        let mut desc = SkinDescriptor::new();
        desc.flags |= SkinDescriptor::FLAG_SIX;
        desc.skin_name = skin.to_owned();
        crate::skins_glue::create_managed_tee_render_info(ctx, tee, desc, None)
    }
}

impl Component for Players {
    crate::component_any!();

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        {
            let mut gfx = ctx.media.graphics.borrow_mut();
            let weapons = DATA.weapons.id;
            self.weapon_emote_quad_container_index = gfx.create_quad_container(false);
            let idx = self.weapon_emote_quad_container_index;

            gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);

            for w in weapons.iter().take(NUM_WEAPONS as usize) {
                let scale = Graphics::sprite_scale_of(w.sprite_body);
                let (sw, sh) = (
                    w.visual_size as f32 * scale.x,
                    w.visual_size as f32 * scale.y,
                );
                gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
                gfx.quad_container_add_sprite_wh(idx, sw, sh);
                gfx.quads_set_subset(0.0, 1.0, 1.0, 0.0);
                gfx.quad_container_add_sprite_wh(idx, sw, sh);
            }

            // at the end the hand
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            gfx.quad_container_add_sprite(idx, 20.0);
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            gfx.quad_container_add_sprite(idx, 20.0);

            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            gfx.quad_container_add_sprite_rect(idx, -12.0, -8.0, 24.0, 16.0);
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            gfx.quad_container_add_sprite_rect(idx, -12.0, -8.0, 24.0, 16.0);

            for _ in 0..NUM_EMOTICONS {
                gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
                gfx.quad_container_add_sprite(idx, 64.0);
            }
            gfx.quad_container_upload(idx);

            // `float ScaleX, ScaleY;` keeps its value between weapons
            let mut scale: GVec2;
            for i in 0..NUM_WEAPONS as usize {
                let w = &weapons[i];
                self.weapon_sprite_muzzle_quad_container_index[i] =
                    gfx.create_quad_container(false);
                let midx = self.weapon_sprite_muzzle_quad_container_index[i];
                for muzzle in w.sprite_muzzles {
                    if i as i32 == WEAPON_GUN || i as i32 == WEAPON_SHOTGUN {
                        // TODO: hardcoded for now to get the same particle size as before
                        scale = Graphics::sprite_scale_impl(96, 64);
                    } else {
                        scale = Graphics::sprite_scale_of(muzzle);
                    }

                    let s_width = (w.visual_size as f32 * scale.x) * (4.0 / 3.0);
                    let s_height = w.visual_size as f32 * scale.y;

                    gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
                    if i as i32 == WEAPON_NINJA {
                        gfx.quad_container_add_sprite_wh(midx, 160.0 * scale.x, 160.0 * scale.y);
                    } else {
                        gfx.quad_container_add_sprite_wh(midx, s_width, s_height);
                    }

                    gfx.quads_set_subset(0.0, 1.0, 1.0, 0.0);
                    if i as i32 == WEAPON_NINJA {
                        gfx.quad_container_add_sprite_wh(midx, 160.0 * scale.x, 160.0 * scale.y);
                    } else {
                        gfx.quad_container_add_sprite_wh(midx, s_width, s_height);
                    }
                }
                gfx.quad_container_upload(midx);
            }

            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            gfx.quads_set_rotation(0.0);
        }

        self.ninja_tee_render_info = Some(Self::create_tee_render_info(ctx, "x_ninja"));
        self.spectator_tee_render_info = Some(Self::create_tee_render_info(ctx, "x_spec"));
        ctx.gs.default_tee_render_info = Some(Self::create_tee_render_info(ctx, "default"));
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return;
        }
        let dummy = ctx.dummy();
        let cfg = ctx.config().clone();
        let dt = ctx.client.render_frame_time();
        let rgb_col = ctx.gs.rgb_animator.step(
            dt,
            ctx.gs.extented.rgb_mode,
            ctx.gs.extented.rgb_speed,
        );

        // update render info for ninja
        let is_team_play = is_team_play(ctx.gs);
        let ninja = self
            .ninja_tee_render_info
            .as_ref()
            .map(|n| n.borrow().tee_render_info)
            .unwrap_or_default();
        let mut render_infos: Vec<TeeRenderInfo> = Vec::with_capacity(MAX_CLIENTS);
        for i in 0..MAX_CLIENTS {
            let c = &ctx.gs.clients[i];
            let mut ri = c.render_info;
            ri.tee_render_flags = 0;

            // predict freeze skin only for local players
            let frozen;
            if i as i32 == ctx.gs.local_ids[0] || i as i32 == ctx.gs.local_ids[1] {
                if c.predicted.freeze_end != 0 {
                    ri.tee_render_flags |= TEE_EFFECT_FROZEN | TEE_NO_WEAPON;
                }
                if c.predicted.live_frozen {
                    ri.tee_render_flags |= TEE_EFFECT_FROZEN;
                }
                if c.predicted.invincible {
                    ri.tee_render_flags |= TEE_EFFECT_SPARKLE;
                }
                frozen = c.predicted.freeze_end != 0;
            } else {
                if c.freeze_end != 0 {
                    ri.tee_render_flags |= TEE_EFFECT_FROZEN | TEE_NO_WEAPON;
                }
                if c.live_frozen {
                    ri.tee_render_flags |= TEE_EFFECT_FROZEN;
                }
                if c.invincible {
                    ri.tee_render_flags |= TEE_EFFECT_SPARKLE;
                }
                let ch = &ctx.gs.snap.characters[i];
                frozen = ch.has_extended_data && ch.extended_data.freeze_end != 0;
            }

            let keep_frozen_skin = frozen && ctx.gs.extented.frozen_keep_skin != 0;
            if keep_frozen_skin && ctx.gs.extented.frozen_show_weapon != 0 {
                ri.tee_render_flags &= !TEE_NO_WEAPON;
            }
            if ((c.render_cur.weapon == WEAPON_NINJA && !keep_frozen_skin)
                || (frozen && !keep_frozen_skin && !ctx.gs.game_info.no_skin_change_for_frozen))
                && cfg.cl_show_ninja != 0
            {
                // change the skin for the player to the ninja
                ri.sixup[dummy].reset();
                ri.apply_skin(&ninja);
                ri.custom_colored_skin = is_team_play;
                if !is_team_play {
                    ri.color_body = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                    ri.color_feet = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                }
            }
            if ctx.gs.extented.white_feet != 0 && ri.custom_colored_skin {
                ri.colorable_render_skin.feet = ninja.original_render_skin.feet;
                ri.colorable_render_skin.feet_outline = ninja.original_render_skin.feet_outline;
            }
            if ctx.gs.extented.rgb_tees != 0
                && (i as i32 == ctx.gs.local_ids[0]
                    || i as i32 == ctx.gs.local_ids[1]
                    || ctx.gs.extented.rgb_others != 0)
            {
                ri.custom_colored_skin = true;
                ri.color_body = rgb_col;
                ri.color_feet = rgb_col;
            }
            if keep_frozen_skin {
                let time_s = ctx.client.local_time();
                let filter = ctx.gs.extented.frozen_skin_filter;
                let intensity = ctx.gs.extented.frozen_skin_intensity;
                let tint = ctx.gs.extented.frozen_skin_color;
                ri.color_body =
                    renet_extented::apply_frozen_skin_filter(ri.color_body, filter, intensity, tint, time_s);
                if ctx.gs.extented.frozen_skin_feet != 0 {
                    ri.color_feet =
                        renet_extented::apply_frozen_skin_filter(ri.color_feet, filter, intensity, tint, time_s);
                }
                for (part, part_color) in ri.sixup[dummy].colors.iter_mut().enumerate() {
                    if part == SKINPART_FEET as usize && ctx.gs.extented.frozen_skin_feet == 0 {
                        continue;
                    }
                    *part_color =
                        renet_extented::apply_frozen_skin_filter(*part_color, filter, intensity, tint, time_s);
                }
            }
            crate::gameclient::apply_identity_hide_tee(ctx, i as i32, &mut ri);
            let ch = &ctx.gs.snap.characters[i];
            if ctx.gs.clients[i].active && ch.active && ctx.gs.clients[i].team != renet_protocol::game::TEAM_SPECTATORS {
                ri.stretch = ctx.gs.tee_elastic.stretch_for(i, &ctx.gs.extented);
            } else {
                ctx.gs.tee_elastic.clear_client(i);
                ctx.gs.pistol_fx.clear_client(i);
            }
            render_infos.push(ri);
        }

        // get screen edges to avoid rendering offscreen
        let mut screen_rect = ctx.media.graphics.borrow().screen();
        let player_border_buffer = 100.0;
        screen_rect.expand(player_border_buffer, player_border_buffer);

        // render everyone else's hook, then our own
        let local_client_id = ctx.gs.snap.local_client_id;
        for client_id in 0..MAX_CLIENTS as i32 {
            if client_id == local_client_id || !Self::is_player_info_available(ctx, client_id) {
                if !Self::is_player_info_available(ctx, client_id) {
                    ctx.gs.hook_wheel.clear_slot(client_id as usize);
                }
                continue;
            }
            let (prev, cur) = {
                let c = &ctx.gs.clients[client_id as usize];
                (c.render_prev, c.render_cur)
            };
            self.render_hook(
                ctx,
                &screen_rect,
                &prev,
                &cur,
                &render_infos[client_id as usize],
                client_id,
                0.0,
            );
            self.render_hook_wheel_for_client(ctx, client_id, dt);
        }
        if local_client_id != -1 && Self::is_player_info_available(ctx, local_client_id) {
            let (prev, cur) = {
                let c = &ctx.gs.clients[local_client_id as usize];
                (c.render_prev, c.render_cur)
            };
            self.render_hook(
                ctx,
                &screen_rect,
                &prev,
                &cur,
                &render_infos[local_client_id as usize],
                local_client_id,
                0.0,
            );
            self.render_hook_wheel_for_client(ctx, local_client_id, dt);
        }

        // render spectating players
        let spec_info = self
            .spectator_tee_render_info
            .as_ref()
            .map(|s| s.borrow().tee_render_info)
            .unwrap_or_default();
        let config = crate::components::map_layers::render_config(ctx);
        for i in 0..MAX_CLIENTS {
            let c = &ctx.gs.clients[i];
            if !c.spec_char_present {
                continue;
            }
            let client_id = c.client_id();
            let mut alpha = if is_other_team(ctx.gs, client_id) || client_id < 0 {
                cfg.cl_show_others_alpha as f32 / 100.0
            } else {
                1.0
            };
            if client_id == -2 {
                // ghost
                alpha = cfg.cl_race_ghost_alpha as f32 / 100.0;
            }
            if !screen_rect.inside(gv(c.spec_char)) {
                continue;
            }
            let rt = ctx.media.render_tools.borrow();
            let rt = rt.as_ref().expect("render tools not initialized");
            let mut gfx = ctx.media.graphics.borrow_mut();
            rt.render_tee(
                &mut gfx,
                &config,
                &AnimState::idle(),
                &spec_info,
                EMOTE_BLINK,
                GVec2::new(1.0, 0.0),
                gv(c.spec_char),
                alpha,
            );
        }

        // render everyone else's tee, then either our own or the tee we are spectating.
        let spec = &ctx.gs.snap.spec_info;
        let render_last_id = if spec.spectator_id != SPEC_FREEVIEW && spec.active {
            spec.spectator_id
        } else {
            local_client_id
        };

        for client_id in 0..MAX_CLIENTS as i32 {
            if !Self::is_player_info_available(ctx, client_id) {
                ctx.gs.tee_tail.clear_client(client_id as usize);
                continue;
            }
            if client_id == render_last_id {
                continue;
            }
            render_tee_tail_for_client(
                ctx,
                client_id,
                render_last_id,
                &render_infos[client_id as usize],
            );
            let (prev, cur) = {
                let c = &ctx.gs.clients[client_id as usize];
                (c.render_prev, c.render_cur)
            };
            self.render_hook_coll_line(ctx, &screen_rect, &prev, &cur, client_id);
            self.render_player(
                ctx,
                &screen_rect,
                &prev,
                &cur,
                &render_infos[client_id as usize],
                client_id,
                0.0,
            );
        }
        if render_last_id != -1 && Self::is_player_info_available(ctx, render_last_id) {
            render_tee_tail_for_client(
                ctx,
                render_last_id,
                render_last_id,
                &render_infos[render_last_id as usize],
            );
            let (prev, cur) = {
                let c = &ctx.gs.clients[render_last_id as usize];
                (c.render_prev, c.render_cur)
            };
            if render_last_id == local_client_id {
                render_jump_height_line(ctx, &screen_rect, render_last_id);
            }
            self.render_hook_coll_line(ctx, &screen_rect, &prev, &cur, render_last_id);
            self.render_player(
                ctx,
                &screen_rect,
                &prev,
                &cur,
                &render_infos[render_last_id as usize],
                render_last_id,
                0.0,
            );
        }

        {
            let mut gfx = ctx.media.graphics.borrow_mut();
            ctx.gs.pistol_fx.render(&mut gfx);
        }

        self.render_pet(ctx);
    }
}

impl Players {
    fn render_pet(&self, ctx: &mut Ctx<'_>) {
        if ctx.gs.extented.pet_show <= 0 {
            ctx.gs.pet_state.reset();
            return;
        }
        let dummy = ctx.dummy();
        let player_id = ctx.gs.local_ids[dummy];
        if player_id < 0 {
            return;
        }
        let idx = player_id as usize;
        let player_active = ctx.gs.snap.characters[idx].active
            && ctx.gs.clients[idx].active
            && ctx.gs.clients[idx].team != renet_protocol::game::TEAM_SPECTATORS;
        let now_s =
            ctx.client.game_tick(dummy) as f32 / ctx.client.game_tick_speed().max(1) as f32;
        let input = renet_extented::PetInput {
            active: player_active,
            player_pos: ctx.gs.clients[idx].render_pos,
            dt_s: ctx.client.render_frame_time(),
            now_s,
            size_pct: ctx.gs.extented.pet_size,
            alpha_pct: ctx.gs.extented.pet_alpha,
            spec_active: ctx.gs.snap.spec_info.active,
            camera_center: ctx.comps.camera().center,
            mouse_pos: ctx.comps.controls().mouse_pos[dummy],
            player_emote: ctx.gs.clients[idx].render_cur.emote,
        };
        let Some(frame) = ctx.gs.pet_state.update(input) else {
            return;
        };

        let cfg = ctx.config().clone();
        let skin_name = if ctx.gs.extented.pet_skin.trim().is_empty() {
            renet_extented::DEFAULT_PET_SKIN
        } else {
            ctx.gs.extented.pet_skin.trim()
        };
        let skin = ctx.comps.skins().find(&cfg, skin_name);
        let mut tee = TeeRenderInfo::default();
        tee.apply(&skin);
        tee.size = frame.size;
        tee.got_air_jump = frame.got_air_jump;

        let render_cfg = crate::components::map_layers::render_config(ctx);
        let rt = ctx.media.render_tools.borrow();
        let Some(rt) = rt.as_ref() else {
            return;
        };
        let mut gfx = ctx.media.graphics.borrow_mut();
        rt.render_tee(
            &mut gfx,
            &render_cfg,
            &AnimState::idle(),
            &tee,
            frame.emote,
            gv(frame.dir),
            gv(frame.position),
            frame.alpha,
        );
    }
    fn client_frozen_fire_and_wanted(&self, ctx: &Ctx<'_>, client_id: i32) -> (i32, i32) {
        let ci = client_id as usize;
        let is_local_0 = client_id == ctx.gs.local_ids[0];
        let is_local_1 = client_id == ctx.gs.local_ids[1];
        if is_local_0 || is_local_1 {
            let dummy_idx = if is_local_1 { 1 } else { 0 };
            ctx.comps
                .controls
                .as_ref()
                .map(|ctrl| {
                    let input = ctrl.input_data[dummy_idx];
                    (input.wanted_weapon, input.fire)
                })
                .unwrap_or((0, 0))
        } else if let Some(pre) = ctx.gs.clients[ci].latest_pre_input.as_ref() {
            let dummy = ctx.dummy();
            let tick = ctx.client.game_tick(dummy);
            let max_age = ctx.client.game_tick_speed().max(1);
            if (tick - pre.intended_tick).abs() <= max_age {
                (pre.wanted_weapon, pre.fire)
            } else {
                (0, 0)
            }
        } else {
            (0, 0)
        }
    }

    fn render_frozen_hammer_icon(
        &self,
        ctx: &mut Ctx<'_>,
        client_id: i32,
        body_pos: Vec2,
        dir: Vec2,
        alpha: f32,
    ) {
        let ci = client_id as usize;
        let is_local_or_dummy =
            client_id == ctx.gs.local_ids[0] || client_id == ctx.gs.local_ids[1];
        let same_team = !is_other_team(ctx.gs, client_id);
        let (wanted_weapon, fire) = self.client_frozen_fire_and_wanted(ctx, client_id);

        let c = &ctx.gs.clients[ci];
        let active_or_last = if c.last_unfrozen_weapon >= 0 {
            c.last_unfrozen_weapon
        } else {
            c.predicted.active_weapon
        };
        if !renet_extented::should_show_frozen_hammer_icon(
            ctx.gs.extented.frozen_hammer_scope,
            is_local_or_dummy,
            same_team,
            true,
            wanted_weapon,
            active_or_last,
            fire,
        ) {
            return;
        }

        let facing_left = dir.x < 0.0;
        let offset = Vec2::new(if facing_left { -18.0 } else { 18.0 }, -14.0);
        let icon_pos = body_pos + offset;
        let scale = 0.52 * (ctx.gs.extented.frozen_hammer_size.clamp(40, 150) as f32 / 100.0);
        let icon_alpha =
            alpha * (ctx.gs.extented.frozen_hammer_alpha.clamp(20, 100) as f32 / 100.0);
        let quad_offset = WEAPON_HAMMER * 2 + if facing_left { 1 } else { 0 };
        let tilt = if facing_left { 0.35 } else { -0.35 };

        let mut gfx = ctx.media.graphics.borrow_mut();
        gfx.texture_set(ctx.gs.game_skin.sprite_weapons[WEAPON_HAMMER as usize]);
        gfx.set_color_rgba(1.0, 1.0, 1.0, icon_alpha);
        gfx.quads_set_rotation(tilt);
        gfx.render_quad_container_as_sprite(
            self.weapon_emote_quad_container_index,
            quad_offset,
            icon_pos.x,
            icon_pos.y,
            scale,
            scale,
        );
        gfx.quads_set_rotation(0.0);
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
    }

    fn render_hook_wheel_for_client(&self, ctx: &mut Ctx<'_>, client_id: i32, dt: f32) {
        let dummy = ctx.dummy();
        let is_local = client_id == ctx.gs.local_ids[0] || client_id == ctx.gs.local_ids[1];
        let active =
            ctx.gs.extented.hook_wheel != 0 && (is_local || ctx.gs.extented.hook_wheel_others != 0);
        let ci = client_id as usize;
        let fast_hook = crate::prediction::get_fast_input_hook_pos(ctx, client_id);
        let c = &ctx.gs.clients[ci];
        let prev = c.render_prev;
        let cur = c.render_cur;
        let hooked_player = fast_hook.map_or(cur.character_core.hooked_player, |s| s.hooked_player);
        let hooked_valid = hooked_player >= 0
            && (hooked_player as usize) < MAX_CLIENTS
            && ctx.gs.snap.characters[hooked_player as usize].active;
        let hook_attached = hooked_valid
            && if let Some(sample) = fast_hook {
                sample.active
            } else {
                cur.character_core.hook_state == HOOK_GRABBED
            };
        let source_pos = c.render_pos;
        let target_pos = if hooked_valid {
            ctx.gs.clients[hooked_player as usize].render_pos
        } else {
            source_pos
        };
        let intra = if c.is_predicted {
            ctx.client.pred_intra_game_tick(dummy)
        } else {
            ctx.client.intra_game_tick(dummy)
        };
        let same_grab = prev.character_core.hook_state == HOOK_GRABBED
            && prev.character_core.hooked_player == cur.character_core.hooked_player;
        let hook_tick = renet_extented::interpolate_hook_tick(
            prev.character_core.hook_tick,
            cur.character_core.hook_tick,
            intra,
            same_grab,
        );
        let endless_hook = c.endless_hook;
        let other_team = is_other_team(ctx.gs, client_id);
        let cfg = ctx.config();
        let alpha_mul = if other_team || client_id < 0 {
            cfg.cl_show_others_alpha as f32 / 100.0
        } else {
            1.0
        };
        let input = renet_extented::HookWheelInput {
            active,
            hook_attached,
            hooked_player,
            endless_hook,
            hook_tick,
            hook_duration_s: ctx.gs.tuning[dummy].hook_duration.get(),
            tick_speed: ctx.client.game_tick_speed().max(1) as f32,
            source_pos,
            target_pos,
        };

        let mut gfx = ctx.media.graphics.borrow_mut();
        let view = gfx.screen();
        let pixel_size =
            ((view.bottom_right.x - view.top_left.x) / gfx.screen_width().max(1) as f32).max(0.1);
        gfx.quads_set_rotation(0.0);
        let gs = &mut *ctx.gs;
        gs.hook_wheel.update_and_render(
            &mut gfx,
            &gs.extented,
            ci,
            dt,
            pixel_size,
            alpha_mul,
            input,
        );
    }
}

fn set_rgb_tint_color(
    ctx: &Ctx<'_>,
    gfx: &mut Graphics,
    client_id: i32,
    enabled: bool,
    alpha: f32,
) {
    let apply = enabled
        && client_id >= 0
        && (client_id == ctx.gs.local_ids[0]
            || client_id == ctx.gs.local_ids[1]
            || ctx.gs.extented.rgb_others != 0);
    if apply {
        let col = ctx.gs.rgb_animator.current();
        gfx.set_color(ColorRgba::new(col.r, col.g, col.b, alpha));
    } else {
        gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
    }
}

fn render_tee_tail_for_client(
    ctx: &mut Ctx<'_>,
    client_id: i32,
    local_render_id: i32,
    render_info: &TeeRenderInfo,
) {
    let ext = ctx.gs.extented.clone();
    if ext.tee_tail == 0 {
        return;
    }
    let idx = client_id as usize;
    if ext.tee_tail_others == 0 && client_id != local_render_id {
        ctx.gs.tee_tail.clear_client(idx);
        return;
    }
    let dummy = ctx.dummy();
    let other_team = is_other_team(ctx.gs, client_id);
    let alpha_mul = if other_team {
        ctx.config().cl_show_others_alpha as f32 / 100.0
    } else {
        1.0
    };
    let c = &ctx.gs.clients[idx];
    let tee_color = if render_info.custom_colored_skin {
        render_info.color_body
    } else if ctx.client.is_sixup() {
        let six = &c.render_info.sixup[dummy];
        if six.use_custom_colors[SKINPART_BODY as usize] {
            six.colors[SKINPART_BODY as usize]
        } else {
            six.blood_color
        }
    } else if c.render_info.custom_colored_skin {
        c.render_info.color_body
    } else {
        c.render_info.blood_color
    };
    let input = renet_extented::TeeTailInput {
        client_id: idx,
        active: !c.paused,
        use_pred_history: c.is_predicted && c.is_predicted_local,
        game_tick: ctx.client.game_tick(dummy),
        pred_tick: ctx.client.pred_game_tick(dummy),
        intra_tick: ctx.client.intra_game_tick(dummy),
        pred_intra_tick: ctx.client.pred_intra_game_tick(dummy),
        render_pos: c.render_pos,
        pred_ticks: &c.pred_tick,
        pred_positions: &c.pred_pos,
        tee_color,
        alpha_mul,
    };
    let mut gfx = ctx.media.graphics.borrow_mut();
    let mut tracker = std::mem::take(&mut ctx.gs.tee_tail);
    tracker.render_for_client(&mut gfx, &ext, &input);
    ctx.gs.tee_tail = tracker;
}

fn render_jump_height_line(ctx: &mut Ctx<'_>, screen_rect: &ScreenRect, client_id: i32) {
    let ext = ctx.gs.extented.clone();
    if (ext.jump_height == 0 && !ctx.gs.jump_height_hold) || ext.jump_height_alpha <= 0 {
        return;
    }
    let pos = ctx.gs.clients[client_id as usize].render_pos;
    let grounded = ctx.gs.collision.is_on_ground(pos, PHYSICAL_SIZE);
    let (tune_zone, jumped) = if let Some(pc) = ctx.gs.predicted_world.character(client_id) {
        (pc.overridden_tune_zone(), pc.core.jumped)
    } else {
        (
            ctx.gs.collision.is_tune(ctx.gs.collision.get_map_index(pos)),
            ctx.gs.clients[client_id as usize].render_cur.character_core.jumped,
        )
    };
    let tuning = ctx
        .gs
        .tuning_list
        .get(tune_zone as usize)
        .copied()
        .unwrap_or(ctx.gs.tuning_list[0]);
    let gravity = tuning.gravity.get();
    let impulse = if grounded {
        tuning.ground_jump_impulse.get()
    } else if ext.jump_height_hide_no_jump == 0 || (jumped & 2) == 0 {
        tuning.air_jump_impulse.get()
    } else {
        return;
    };

    let apex_y = if ext.jump_height_ceiling_stop != 0 {
        renet_extented::compute_jump_apex_y(pos.y, impulse, gravity, |y, vy| {
            let mut sim_pos = Vec2::new(pos.x, y);
            let mut sim_vel = Vec2::new(0.0, vy);
            ctx.gs.collision.move_box(
                &mut sim_pos,
                &mut sim_vel,
                Vec2::new(PHYSICAL_SIZE, PHYSICAL_SIZE),
                Vec2::default(),
                None,
            );
            (sim_pos.y, sim_vel.y)
        })
    } else {
        renet_extented::compute_jump_apex_y(pos.y, impulse, gravity, |y, vy| (y + vy, vy))
    };
    let Some(apex_y) = apex_y else {
        return;
    };

    if (pos.y - apex_y).abs() <= 0.5 {
        return;
    }
    let half_box = PHYSICAL_SIZE * 0.5;
    let half_bar = 22.0f32;
    let min_y = pos.y.min(apex_y) - half_box;
    let max_y = pos.y.max(apex_y) + half_box;
    if pos.x + half_bar < screen_rect.top_left.x
        || pos.x - half_bar > screen_rect.bottom_right.x
        || max_y < screen_rect.top_left.y
        || min_y > screen_rect.bottom_right.y
    {
        return;
    }

    let color = with_alpha(
        hsl(ext.jump_height_color, false),
        ext.jump_height_alpha as f32 / 100.0,
    );
    let size = ext.jump_height_size;
    let zoom = ctx.comps.camera().zoom;
    let mut gfx = ctx.media.graphics.borrow_mut();
    gfx.texture_clear();

    let (x0, x1) = (pos.x - half_box, pos.x + half_box);
    let (y0, y1) = (apex_y - half_box, apex_y + half_box);
    let segments = [
        (pos.x, pos.y, pos.x, apex_y),
        (pos.x - half_bar, apex_y, pos.x + half_bar, apex_y),
        (x0, y0, x1, y0),
        (x0, y1, x1, y1),
        (x0, y0, x0, y1),
        (x1, y0, x1, y1),
    ];

    if size > 0 {
        let half_w = renet_extented::jump_line_width(size) * zoom;
        let quads: Vec<FreeformItem> = segments
            .iter()
            .map(|&(sx0, sy0, sx1, sy1)| axis_segment_quad(sx0, sy0, sx1, sy1, half_w))
            .collect();
        gfx.quads_begin();
        gfx.set_color(color);
        gfx.quads_draw_freeform(&quads);
        gfx.quads_end();
    } else {
        let lines: Vec<LineItem> = segments
            .iter()
            .map(|&(sx0, sy0, sx1, sy1)| LineItem::new(sx0, sy0, sx1, sy1))
            .collect();
        gfx.lines_begin();
        gfx.set_color(color);
        gfx.lines_draw(&lines);
        gfx.lines_end();
    }
}

fn axis_segment_quad(x0: f32, y0: f32, x1: f32, y1: f32, half_w: f32) -> FreeformItem {
    if (y0 - y1).abs() < 1e-4 {
        let (lx, rx) = (x0.min(x1) - half_w, x0.max(x1) + half_w);
        FreeformItem::new(
            lx,
            y0 - half_w,
            rx,
            y0 - half_w,
            lx,
            y0 + half_w,
            rx,
            y0 + half_w,
        )
    } else {
        let (ty, by) = (y0.min(y1), y0.max(y1));
        FreeformItem::new(
            x0 - half_w,
            ty,
            x0 + half_w,
            ty,
            x0 - half_w,
            by,
            x0 + half_w,
            by,
        )
    }
}
