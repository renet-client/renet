//! `CEffects` (game/client/components/effects.cpp): spawns particles and
//! plays the sounds of game events.
//!
//! `CFlow::Add`/`Update` are not called: the flow field is never
//! initialized in the original (`CFlow::Init` has no caller), so both
//! return at once there.
//!
//! Where the original builds a value from two random calls in one
//! expression (`vec2(random_float(..), random_float(..))`), C++ leaves the
//! evaluation order unspecified; this port evaluates left to right.

use renet_extented::HAMMER_HIT_COLOR_VICTIM;
use renet_game::vmath::{Vec2, direction, distance, length, normalize};
use renet_graphics::ColorRgba;
use renet_protocol::data::*;
use renet_protocol::game::{
    SOUND_HAMMER_HIT, SOUND_PLAYER_AIRJUMP, SOUND_PLAYER_SKID, SOUND_PLAYER_SPAWN, WEAPON_HAMMER,
};
use renet_protocol::game7::SKINPART_BODY;
use renet_sound::components::CHN_WORLD;

use crate::component::{Component, ComponentId, Ctx, EffectsApi};
use crate::components::particles::{
    self, GROUP_EXPLOSIONS, GROUP_EXTRA, GROUP_GENERAL, GROUP_PROJECTILE_TRAIL, GROUP_TRAIL_EXTRA,
    Particle,
};
use crate::rand::{
    rand, random_angle, random_direction, random_float, random_float_max, random_float_range,
};

const PI: f32 = std::f32::consts::PI;

/// `CEffects`.
#[derive(Default)]
pub struct Effects {
    add_5hz: bool,
    last_update_5hz: i64,
    add_50hz: bool,
    last_update_50hz: i64,
    add_100hz: bool,
    last_update_100hz: i64,
    skid_sound_timer: i64,
}

impl Effects {
    pub fn new() -> Self {
        Self::default()
    }
}

fn play_at(ctx: &mut Ctx<'_>, set_id: i32, volume: f32, pos: Vec2) {
    if ctx.config().snd_game != 0 {
        let mut sounds = ctx.comps.sounds.take().expect("sounds busy");
        sounds.play_at(ctx, CHN_WORLD, set_id, volume, pos);
        ctx.comps.sounds = Some(sounds);
    }
}

fn multiply(c: ColorRgba, f: f32) -> ColorRgba {
    // `color4_base::Multiply(Factor)`: the colour channels only
    ColorRgba::new(c.r * f, c.g * f, c.b * f, c.a)
}

fn with_alpha(c: ColorRgba, a: f32) -> ColorRgba {
    ColorRgba::new(c.r, c.g, c.b, a)
}

fn with_multiplied_alpha(c: ColorRgba, a: f32) -> ColorRgba {
    ColorRgba::new(c.r, c.g, c.b, c.a * a)
}

impl Component for Effects {
    crate::component_any!();

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let speed = crate::gameclient::get_animation_playback_speed(ctx);
        let now = renet_net::time::time_get();
        let freq = renet_net::time::time_freq();
        let update = |add: &mut bool, last: &mut i64, frequency: i32| {
            *add = (now - *last) as f32 / freq as f32 * speed > 1.0 / frequency as f32;
            if *add {
                *last = now;
            }
        };
        update(&mut self.add_5hz, &mut self.last_update_5hz, 5);
        update(&mut self.add_50hz, &mut self.last_update_50hz, 50);
        update(&mut self.add_100hz, &mut self.last_update_100hz, 100);
        // if(m_Add50hz) GameClient()->m_Flow.Update(): no-op, see the module docs
    }
}

impl EffectsApi for Effects {
    fn air_jump(&mut self, ctx: &mut Ctx<'_>, pos: Vec2, alpha: f32, volume: f32) {
        let mut p = Particle {
            spr: SPRITE_PART_AIRJUMP,
            pos: pos + Vec2::new(-6.0, 16.0),
            vel: Vec2::new(0.0, -200.0),
            life_span: 0.5,
            start_size: 48.0,
            end_size: 0.0,
            ..Default::default()
        };
        p.rot = random_angle();
        p.rotspeed = PI * 2.0;
        p.gravity = 500.0;
        p.friction = 0.7;
        p.flow_affected = 0.0;
        p.color.a = alpha;
        p.start_alpha = alpha;
        particles::add(ctx, GROUP_GENERAL, &p, 0.0);

        p.pos = pos + Vec2::new(6.0, 16.0);
        particles::add(ctx, GROUP_GENERAL, &p, 0.0);

        play_at(ctx, SOUND_PLAYER_AIRJUMP, volume, pos);
    }

    fn damage_indicator(&mut self, ctx: &mut Ctx<'_>, pos: Vec2, dir: Vec2, alpha: f32) {
        ctx.with_component(ComponentId::DamageInd, |c, _| {
            if let Some(d) = c
                .as_any_mut()
                .downcast_mut::<crate::components::damageind::DamageInd>()
            {
                d.create(pos, dir, alpha);
            }
        });
    }

    fn powerup_shine(&mut self, ctx: &mut Ctx<'_>, pos: Vec2, size: Vec2, alpha: f32) {
        if !self.add_50hz {
            return;
        }
        let mut p = Particle {
            spr: SPRITE_PART_SLICE,
            ..Default::default()
        };
        let rx = random_float_range(-0.5, 0.5);
        let ry = random_float_range(-0.5, 0.5);
        p.pos = pos + Vec2::new(rx * size.x, ry * size.y);
        p.vel = Vec2::new(0.0, 0.0);
        p.life_span = 0.5;
        p.start_size = 16.0;
        p.end_size = 0.0;
        p.rot = random_angle();
        p.rotspeed = PI * 2.0;
        p.gravity = 500.0;
        p.friction = 0.9;
        p.flow_affected = 0.0;
        p.color.a = alpha;
        p.start_alpha = alpha;
        particles::add(ctx, GROUP_GENERAL, &p, 0.0);
    }

    fn freezing_flakes(&mut self, ctx: &mut Ctx<'_>, pos: Vec2, size: Vec2, alpha: f32) {
        if !self.add_5hz {
            return;
        }
        let mut p = Particle {
            spr: SPRITE_PART_SNOWFLAKE,
            ..Default::default()
        };
        let rx = random_float_range(-0.5, 0.5);
        let ry = random_float_range(-0.5, 0.5);
        p.pos = pos + Vec2::new(rx * size.x, ry * size.y);
        p.vel = Vec2::new(0.0, 0.0);
        p.life_span = 1.5;
        p.start_size = random_float_range(0.5, 1.5) * 16.0;
        p.end_size = p.start_size * 0.5;
        p.use_alpha_fading = true;
        p.start_alpha = 1.0;
        p.end_alpha = 0.0;
        p.rot = random_angle();
        p.rotspeed = PI;
        p.gravity = random_float_max(250.0);
        p.friction = 0.9;
        p.flow_affected = 0.0;
        p.collides = false;
        p.color.a = alpha;
        p.start_alpha = alpha;
        particles::add(ctx, GROUP_EXTRA, &p, 0.0);
    }

    fn sparkle_trail(&mut self, ctx: &mut Ctx<'_>, pos: Vec2, alpha: f32) {
        if !self.add_50hz {
            return;
        }
        let mut p = Particle {
            spr: SPRITE_PART_SPARKLE,
            ..Default::default()
        };
        let d = random_direction();
        p.pos = pos + d * random_float_max(40.0);
        p.vel = Vec2::new(0.0, 0.0);
        p.life_span = 0.5;
        p.start_size = 0.0;
        p.end_size = random_float_range(20.0, 30.0);
        p.use_alpha_fading = true;
        p.start_alpha = alpha;
        p.end_alpha = 0.2f32.min(alpha);
        p.collides = false;
        particles::add(ctx, GROUP_TRAIL_EXTRA, &p, 0.0);
    }

    fn smoke_trail(
        &mut self,
        ctx: &mut Ctx<'_>,
        pos: Vec2,
        vel: Vec2,
        alpha: f32,
        time_passed: f32,
    ) {
        if !self.add_50hz && time_passed < 0.001 {
            return;
        }
        let mut p = Particle {
            spr: SPRITE_PART_SMOKE,
            pos,
            ..Default::default()
        };
        p.vel = vel + random_direction() * 50.0;
        p.life_span = random_float_range(0.5, 1.0);
        p.start_size = random_float_range(12.0, 20.0);
        p.end_size = 0.0;
        p.friction = 0.7;
        p.gravity = random_float_max(-500.0);
        p.color.a = alpha;
        p.start_alpha = alpha;
        particles::add(ctx, GROUP_PROJECTILE_TRAIL, &p, time_passed);
    }

    fn skid_trail(
        &mut self,
        ctx: &mut Ctx<'_>,
        pos: Vec2,
        vel: Vec2,
        direction: i32,
        alpha: f32,
        volume: f32,
    ) {
        if self.add_100hz {
            let mut p = Particle {
                spr: SPRITE_PART_SMOKE,
                ..Default::default()
            };
            p.pos = pos + Vec2::new(-direction as f32 * 6.0, 12.0);
            p.vel = Vec2::new(-direction as f32 * 100.0 * length(vel), -50.0)
                + random_direction() * 50.0;
            p.life_span = random_float_range(0.5, 1.0);
            p.start_size = random_float_range(24.0, 36.0);
            p.end_size = 0.0;
            p.friction = 0.7;
            p.gravity = random_float_max(-500.0);
            p.color = ColorRgba::new(0.75, 0.75, 0.75, alpha);
            p.start_alpha = alpha;
            particles::add(ctx, GROUP_GENERAL, &p, 0.0);
        }
        if ctx.config().snd_game != 0 {
            let now = renet_net::time::time_get();
            if now - self.skid_sound_timer > renet_net::time::time_freq() / 10 {
                self.skid_sound_timer = now;
                play_at(ctx, SOUND_PLAYER_SKID, volume, pos);
            }
        }
    }

    fn bullet_trail(&mut self, ctx: &mut Ctx<'_>, pos: Vec2, alpha: f32, time_passed: f32) {
        if !self.add_100hz && time_passed < 0.001 {
            return;
        }
        let mut p = Particle {
            spr: SPRITE_PART_BALL,
            pos,
            ..Default::default()
        };
        p.life_span = random_float_range(0.25, 0.5);
        p.start_size = 8.0;
        p.end_size = 0.0;
        p.friction = 0.7;
        p.color.a *= alpha;
        p.start_alpha = alpha;
        particles::add(ctx, GROUP_PROJECTILE_TRAIL, &p, time_passed);
    }

    fn player_spawn(&mut self, ctx: &mut Ctx<'_>, pos: Vec2, alpha: f32, volume: f32) {
        for _ in 0..32 {
            let mut p = Particle {
                spr: SPRITE_PART_SHELL,
                pos,
                ..Default::default()
            };
            let d = random_direction();
            p.vel = d * (random_float().powi(3) * 600.0);
            p.life_span = random_float_range(0.3, 0.6);
            p.start_size = random_float_range(64.0, 96.0);
            p.end_size = 0.0;
            p.rot = random_angle();
            p.rotspeed = random_float();
            p.gravity = random_float_max(-400.0);
            p.friction = 0.7;
            p.color = ColorRgba::new(
                0xb5 as f32 / 255.0,
                0x50 as f32 / 255.0,
                0xcb as f32 / 255.0,
                alpha,
            );
            p.start_alpha = alpha;
            particles::add(ctx, GROUP_GENERAL, &p, 0.0);
        }
        play_at(ctx, SOUND_PLAYER_SPAWN, volume, pos);
    }

    fn player_death(&mut self, ctx: &mut Ctx<'_>, pos: Vec2, client_id: i32, alpha: f32) {
        let mut blood_color = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
        if client_id >= 0 {
            let ri = &ctx.gs.clients[client_id as usize].render_info;
            if ctx.client.is_sixup() {
                let six = &ri.sixup[ctx.dummy()];
                if six.use_custom_colors[SKINPART_BODY as usize] {
                    blood_color = six.colors[SKINPART_BODY as usize];
                } else {
                    blood_color = six.blood_color;
                }
            } else if ri.custom_colored_skin {
                blood_color = ri.color_body;
            } else {
                blood_color = ri.blood_color;
            }
        }

        for _ in 0..64 {
            let mut p = Particle {
                spr: SPRITE_PART_SPLAT01 + (rand() % 3),
                pos,
                ..Default::default()
            };
            let d = random_direction();
            p.vel = d * (random_float_range(0.1, 1.1) * 900.0);
            p.life_span = random_float_range(0.3, 0.6);
            p.start_size = random_float_range(24.0, 40.0);
            p.end_size = 0.0;
            p.rot = random_angle();
            p.rotspeed = random_float_range(-0.5, 0.5) * PI;
            p.gravity = 800.0;
            p.friction = 0.8;
            p.color = with_alpha(
                multiply(blood_color, random_float_range(0.75, 1.0)),
                0.75 * alpha,
            );
            p.start_alpha = alpha;
            particles::add(ctx, GROUP_GENERAL, &p, 0.0);
        }
    }

    fn confetti(&mut self, ctx: &mut Ctx<'_>, pos: Vec2, alpha: f32) {
        let colors = [
            ColorRgba::new(1.0, 0.4, 0.4, 1.0),
            ColorRgba::new(0.4, 1.0, 0.4, 1.0),
            ColorRgba::new(0.4, 0.4, 1.0, 1.0),
            ColorRgba::new(1.0, 1.0, 0.4, 1.0),
            ColorRgba::new(0.4, 1.0, 1.0, 1.0),
            ColorRgba::new(1.0, 0.4, 1.0, 1.0),
        ];

        // powerful confettis, then broader confettis
        for (spread, speed, life) in [
            (0.2f32, 2000.0f32, (1.0f32, 1.2f32)),
            (0.8, 1500.0, (0.8, 1.0)),
        ] {
            for _ in 0..32 {
                let mut p = Particle {
                    spr: SPRITE_PART_SPLAT01 + (rand() % 3),
                    pos,
                    ..Default::default()
                };
                let d = direction(-0.5 * PI + random_float_range(-spread, spread));
                p.vel = d * random_float_range(0.01, 1.0) * speed;
                p.life_span = random_float_range(life.0, life.1);
                p.start_size = random_float_range(12.0, 24.0);
                p.end_size = 0.0;
                p.rot = random_angle();
                p.rotspeed = random_float_range(-0.5, 0.5) * PI;
                p.gravity = -700.0;
                p.friction = 0.6;
                let c = colors[(rand() % colors.len() as i32) as usize];
                p.color = with_multiplied_alpha(c, 0.75 * alpha);
                p.start_alpha = alpha;
                particles::add(ctx, GROUP_GENERAL, &p, 0.0);
            }
        }
    }

    fn explosion(&mut self, ctx: &mut Ctx<'_>, mut pos: Vec2, alpha: f32) {
        // add to flow: no-op, see the module docs

        // add the explosion
        let mut p = Particle {
            spr: SPRITE_PART_EXPL01,
            pos,
            ..Default::default()
        };
        p.life_span = 0.4;
        p.start_size = 150.0;
        p.end_size = 0.0;
        p.rot = random_angle();
        p.color.a = alpha;
        p.start_alpha = alpha;
        particles::add(ctx, GROUP_EXPLOSIONS, &p, 0.0);

        // Nudge position slightly to edge of closest tile so the
        // smoke doesn't get stuck inside the tile.
        let col = &ctx.gs.collision;
        if col.check_point_v(pos) {
            let trunc = |f: f32| renet_game::vmath::round_truncate(f) as f32;
            let distance_to_top_left =
                pos - Vec2::new(trunc(pos.x / 32.0), trunc(pos.y / 32.0)) * 32.0;
            let mut check_offset = Vec2::new(
                if distance_to_top_left.x > 16.0 {
                    32.0
                } else {
                    -1.0
                },
                if distance_to_top_left.y > 16.0 {
                    32.0
                } else {
                    -1.0
                },
            );
            check_offset = check_offset - distance_to_top_left;
            for mask in [
                Vec2::new(1.0, 0.0),
                Vec2::new(0.0, 1.0),
                Vec2::new(1.0, 1.0),
            ] {
                let new_pos = pos + Vec2::new(check_offset.x * mask.x, check_offset.y * mask.y);
                if !col.check_point_v(new_pos) {
                    pos = new_pos;
                    break;
                }
            }
        }

        // add the smoke
        for _ in 0..24 {
            let mut p = Particle {
                spr: SPRITE_PART_SMOKE,
                pos,
                ..Default::default()
            };
            let d = random_direction();
            p.vel = d * (random_float_range(1.0, 1.2) * 1000.0);
            p.life_span = random_float_range(0.5, 0.9);
            p.start_size = random_float_range(32.0, 40.0);
            p.end_size = 0.0;
            p.gravity = random_float_max(-800.0);
            p.friction = 0.4;
            p.color = with_alpha(
                multiply(
                    ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                    random_float_range(0.5, 0.75),
                ),
                alpha,
            );
            p.start_alpha = p.color.a;
            particles::add(ctx, GROUP_GENERAL, &p, 0.0);
        }
    }

    fn hammer_hit(&mut self, ctx: &mut Ctx<'_>, pos: Vec2, alpha: f32, volume: f32) {
        if ctx.gs.extented.tee_elastic != 0 {
            let clients = active_tee_positions(ctx);
            ctx.gs.tee_elastic.trigger_near(pos, Vec2::new(1.0, 0.0), 64.0, 0.30, clients);
        }
        if ctx.gs.extented.hammer_hit != 0 {
            let style = ctx.gs.extented.hammer_hit_style;
            let (angle, color) = resolve_hammer_hit_params(ctx, pos);
            ctx.gs.hammer_hit_fx.spawn(pos, angle, color, alpha, style);
        } else {
            // add the explosion
            let mut p = Particle {
                spr: SPRITE_PART_HIT01,
                pos,
                ..Default::default()
            };
            p.life_span = 0.3;
            p.start_size = 120.0;
            p.end_size = 0.0;
            p.rot = random_angle();
            p.color.a = alpha;
            p.start_alpha = alpha;
            particles::add(ctx, GROUP_EXPLOSIONS, &p, 0.0);
        }
        play_at(ctx, SOUND_HAMMER_HIT, volume, pos);
    }
}

fn active_tee_positions(ctx: &Ctx<'_>) -> Vec<(usize, Vec2)> {
    (0..ctx.gs.clients.len())
        .filter(|&i| ctx.gs.clients[i].active && ctx.gs.snap.characters[i].active)
        .map(|i| (i, ctx.gs.clients[i].render_pos))
        .collect()
}

fn hammer_client_sample(ctx: &Ctx<'_>, client_id: usize, pos: Vec2) -> Option<(Vec2, f32, i32, i32)> {
    let ch = &ctx.gs.snap.characters[client_id];
    if !ch.active {
        return None;
    }
    let dummy = ctx.dummy();
    let c = &ctx.gs.clients[client_id];
    let snap_p = Vec2::new(ch.cur.character_core.x as f32, ch.cur.character_core.y as f32);
    if c.is_predicted && distance(c.predicted.pos, pos) < distance(snap_p, pos) {
        return Some((
            c.predicted.pos,
            c.predicted.angle as f32 / 256.0,
            c.predicted.active_weapon,
            ctx.client.pred_game_tick(dummy),
        ));
    }
    Some((
        snap_p,
        ch.cur.character_core.angle as f32 / 256.0,
        ch.cur.weapon,
        ctx.client.game_tick(dummy),
    ))
}

fn client_tee_color(ctx: &Ctx<'_>, client_id: usize) -> ColorRgba {
    let cid = client_id as i32;
    let is_local = cid == ctx.gs.local_ids[0] || cid == ctx.gs.local_ids[1];
    if ctx.gs.extented.rgb_tees != 0 && (is_local || ctx.gs.extented.rgb_others != 0) {
        return ctx.gs.rgb_animator.current();
    }
    let ri = &ctx.gs.clients[client_id].render_info;
    if ctx.client.is_sixup() {
        let six = &ri.sixup[ctx.dummy()];
        if six.use_custom_colors[SKINPART_BODY as usize] {
            return six.colors[SKINPART_BODY as usize];
        }
        return six.blood_color;
    }
    if ri.custom_colored_skin {
        return ri.color_body;
    }
    ri.blood_color
}

fn find_hammer_participants(
    ctx: &Ctx<'_>,
    pos: Vec2,
) -> (Option<(usize, Vec2, f32)>, Option<(usize, Vec2)>) {
    let count = ctx.gs.snap.characters.len();
    let mut attacker: Option<(usize, Vec2, f32, f32)> = None;
    for i in 0..count {
        let Some((p, aim_angle, weapon, tick)) = hammer_client_sample(ctx, i, pos) else {
            continue;
        };
        let dist = distance(p, pos);
        if dist > 105.0 {
            continue;
        }
        let align = if dist > 1.0 {
            let to_hit = normalize(pos - p);
            let aim = direction(aim_angle);
            aim.x * to_hit.x + aim.y * to_hit.y
        } else {
            1.0
        };
        let ch = &ctx.gs.snap.characters[i];
        let mut score = align * 35.0 - dist * 0.4;
        if ch.cur.weapon == WEAPON_HAMMER || weapon == WEAPON_HAMMER {
            score += 100.0;
        }
        if tick >= ch.cur.attack_tick && tick - ch.cur.attack_tick <= 6 {
            score += 40.0;
        }
        if attacker.is_none_or(|(_, _, _, best)| score > best) {
            attacker = Some((i, p, aim_angle, score));
        }
    }

    let attacker_id = attacker.map(|a| a.0);
    let mut victim: Option<(usize, Vec2, f32)> = None;
    for i in 0..count {
        if Some(i) == attacker_id {
            continue;
        }
        let Some((p, _, _, _)) = hammer_client_sample(ctx, i, pos) else {
            continue;
        };
        let dist = distance(p, pos);
        if dist <= 85.0 && victim.is_none_or(|(_, _, best_d)| dist < best_d) {
            victim = Some((i, p, dist));
        }
    }
    (
        attacker.map(|(i, p, a, _)| (i, p, a)),
        victim.map(|(i, p, _)| (i, p)),
    )
}

fn resolve_hammer_hit_params(ctx: &Ctx<'_>, pos: Vec2) -> (f32, ColorRgba) {
    let (attacker, victim) = find_hammer_participants(ctx, pos);
    let hit_angle = match (attacker, victim) {
        (Some((_, a_pos, a_angle)), Some((_, v_pos))) => {
            let delta = v_pos - a_pos;
            if length(delta) > 2.0 {
                delta.y.atan2(delta.x)
            } else {
                a_angle
            }
        }
        (Some((_, a_pos, a_angle)), None) => {
            let delta = pos - a_pos;
            if length(delta) > 2.0 {
                delta.y.atan2(delta.x)
            } else {
                a_angle
            }
        }
        _ => 0.0,
    };
    let color_id = match ctx.gs.extented.hammer_hit_color_mode {
        HAMMER_HIT_COLOR_VICTIM => victim.map(|v| v.0).or_else(|| attacker.map(|a| a.0)),
        _ => attacker.map(|a| a.0).or_else(|| victim.map(|v| v.0)),
    };
    let color = color_id
        .map(|id| client_tee_color(ctx, id))
        .unwrap_or_else(|| ColorRgba::new(1.0, 0.72, 0.25, 1.0));
    (hit_angle, color)
}
