//! The prediction of `CGameClient`: `OnPredict`, `UpdatePrediction`,
//! `UpdateLocalTuning`, `DetectStrongHook`, `ApplyPreInputs`,
//! `HandlePredictedEvents`, the anti-ping smoothing (`GetSmoothPos`),
//! `UpdateRenderedCharacters` and `UpdateSpectatorCursor`.
//!
//! The effects and sounds the original plays while it predicts (air jumps,
//! jump/hook sounds, predicted events) are collected in order and played
//! right after the prediction loop of the same call; they do not change
//! the prediction.

use renet_client::{Client, ClientState};
use renet_game::GameConfig;
use renet_game::gamecore::{
    COREEVENT_AIR_JUMP, COREEVENT_GROUND_JUMP, COREEVENT_HOOK_ATTACH_GROUND,
    COREEVENT_HOOK_ATTACH_PLAYER, COREEVENT_HOOK_HIT_NOHOOK, CharacterCore, CoreEnv, CoreWorld,
    HOOK_IDLE, slot,
};
use renet_game::prediction::{
    Character, ENTTYPE_PROJECTILE, EntityId, EntityKind, GameWorld, NetObj, WorldCtx, data,
};
use renet_game::vmath::*;
use renet_net::time::{time_freq, time_get};
use renet_protocol::game::*;
use renet_protocol::system::{MAX_CLIENTS, tune_zone};

use crate::component::Ctx;
use crate::gameclient::{PredictEnv, is_demo_playback_paused, is_other_team, is_team_play};
use crate::state::*;

/// `MIN_TICK`.
const MIN_TICK: i32 = 0;

/// The `g_Config` values the prediction world reads.
pub fn game_config(cfg: &renet_console::Config) -> GameConfig {
    GameConfig {
        sv_hit: cfg.sv_hit,
        sv_deepfly: cfg.sv_deepfly,
        sv_freeze_delay: cfg.sv_freeze_delay,
        sv_dragger_range: cfg.sv_dragger_range,
        sv_team: cfg.sv_team,
        cl_antiping_players: cfg.cl_antiping_players,
        cl_predict_events: cfg.cl_predict_events,
        snd_enable: cfg.snd_enable,
    }
}

/// `Client()->GetInput(Tick, IsDummy)` as a player input.
fn get_input(client: &Client, tick: i32, is_dummy: bool) -> Option<NetObjPlayerInput> {
    client.get_input(tick, is_dummy).map(|d| read_obj(&d[..]))
}

fn chr(world: &GameWorld, e: EntityId) -> &Character {
    match &world.entity(e).kind {
        EntityKind::Character(c) => c,
        _ => panic!("not a character"),
    }
}

fn chr_mut(world: &mut GameWorld, e: EntityId) -> &mut Character {
    match &mut world.entity_mut(e).kind {
        EntityKind::Character(c) => c,
        _ => panic!("not a character"),
    }
}

/// An effect or sound triggered while predicting, played after the loop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PredictionFx {
    /// `m_Effects.AirJump(Pos, 1, 1)`.
    AirJump(Vec2),
    /// `m_Sounds.PlayAndRecord(CHN_WORLD, Sound, 1, Pos)`.
    PlayAndRecord(i32, Vec2),
    /// `m_Sounds.PlayAt(CHN_WORLD, Sound, 1, Pos)`.
    PlayAt(i32, Vec2),
    Explosion(Vec2),
    HammerHit(Vec2),
    DamageIndicator(Vec2, Vec2),
}

/// Plays the collected effects and sounds.
pub fn play_fx(ctx: &mut Ctx<'_>, fx: Vec<PredictionFx>) {
    use renet_sound::components::CHN_WORLD;
    for f in fx {
        match f {
            PredictionFx::AirJump(pos) => {
                crate::with_slot!(ctx, effects, |e, cx| e.air_jump(cx, pos, 1.0, 1.0))
            }
            PredictionFx::Explosion(pos) => {
                crate::with_slot!(ctx, effects, |e, cx| e.explosion(cx, pos, 1.0))
            }
            PredictionFx::HammerHit(pos) => {
                crate::with_slot!(ctx, effects, |e, cx| e.hammer_hit(cx, pos, 1.0, 1.0))
            }
            PredictionFx::DamageIndicator(pos, dir) => {
                crate::with_slot!(ctx, effects, |e, cx| e.damage_indicator(cx, pos, dir, 1.0))
            }
            PredictionFx::PlayAndRecord(sound, pos) => {
                let mut s = ctx.comps.sounds.take().expect("sounds busy");
                s.play_and_record(ctx, CHN_WORLD, sound, 1.0, pos);
                ctx.comps.sounds = Some(s);
            }
            PredictionFx::PlayAt(sound, pos) => {
                let mut s = ctx.comps.sounds.take().expect("sounds busy");
                s.play_at(ctx, CHN_WORLD, sound, 1.0, pos);
                ctx.comps.sounds = Some(s);
            }
        }
    }
}

/// `pChar->ResetPrediction()` of the character of `client_id` in the game
/// world.
pub fn reset_prediction(ctx: &mut Ctx<'_>, client_id: i32) {
    let gc = game_config(ctx.client.config());
    let gs = &mut *ctx.gs;
    reset_prediction_in(
        &mut gs.game_world,
        &mut gs.collision,
        &gs.tuning_list[..],
        &gc,
        client_id,
    );
}

/// `CCharacter::ResetPrediction` on `world`, through the public world API
/// (`SetSolo(false)`, `SetSuper(false)`, the flags, the weapons, the hook).
pub fn reset_prediction_in(
    world: &mut GameWorld,
    collision: &mut renet_map::collision::Collision,
    tuning: &[renet_game::TuningParams],
    gc: &GameConfig,
    client_id: i32,
) {
    let Some(id) = world.character_by_id(client_id) else {
        return;
    };
    // SetSolo(false)
    chr_mut(world, id).core.solo = false;
    world.teams.set_solo(client_id, false);
    {
        let c = chr_mut(world, id);
        // SetSuper(false)
        c.core.super_ = false;
        c.core.endless_hook = false;
        c.core.hammer_hit_disabled = false;
        c.core.shotgun_hit_disabled = false;
        c.core.grenade_hit_disabled = false;
        c.core.laser_hit_disabled = false;
        c.core.endless_jump = false;
        c.core.jetpack = false;
        c.ninja_jetpack = false;
        c.core.jumps = 2;
        c.core.hook_hit_disabled = false;
        c.core.collision_disabled = false;
        c.num_inputs = 0;
        c.freeze_time = 0;
        c.core.freeze_start = 0;
        c.core.is_in_freeze = false;
        c.core.deep_frozen = false;
        c.core.live_frozen = false;
        c.frozen_last_tick = false;
        for w in &mut c.core.weapons {
            w.got = false;
            w.ammo = -1;
        }
    }
    if chr(world, id).core.hooked_player() >= 0 {
        // SetHookedPlayer(-1) through the world (unlinks the attached
        // player), then HOOK_IDLE. `ResetHook` is the public way to unlink;
        // it also writes the hook state, a retract event and the hook
        // position, which are restored here.
        let c = chr(world, id);
        let events = c.core.triggered_events;
        let hook_pos = c.core.hook_pos;
        let mut wctx = WorldCtx {
            collision,
            tuning,
            config: gc,
        };
        world.chr_reset_hook(&mut wctx, id);
        let c = chr_mut(world, id);
        c.core.hook_state = HOOK_IDLE;
        c.core.triggered_events = events;
        c.core.hook_pos = hook_pos;
    }
    let c = chr_mut(world, id);
    c.last_weapon_switch_tick = 0;
    c.last_tune_zone_tick = 0;
    c.interfering = false;
}

/// `m_GameWorld.ReleaseHooked(ClientId)`.
pub fn release_hooked(ctx: &mut Ctx<'_>, client_id: i32) {
    let gc = game_config(ctx.client.config());
    let gs = &mut *ctx.gs;
    let mut wctx = WorldCtx {
        collision: &mut gs.collision,
        tuning: &gs.tuning_list[..],
        config: &gc,
    };
    gs.game_world.release_hooked(&mut wctx, client_id);
}

/// `ApplyPreInputs(Tick, Direct, GameWorld)`.
#[allow(clippy::too_many_arguments)]
fn apply_pre_inputs(
    clients: &[ClientData],
    local_ids: [i32; NUM_DUMMIES],
    dummy_connected: bool,
    enabled: bool,
    tick: i32,
    direct: bool,
    world: &mut GameWorld,
    wctx: &mut WorldCtx<'_>,
) {
    if !enabled {
        return;
    }

    for client_id in 0..MAX_CLIENTS {
        let Some(e) = world.character_by_id(client_id) else {
            continue;
        };
        if client_id == local_ids[0] || (dummy_connected && client_id == local_ids[1]) {
            continue;
        }

        let pre_input = &clients[client_id as usize].pre_inputs[tick.rem_euclid(200) as usize];
        if pre_input.intended_tick != tick {
            continue;
        }

        // convert preinput to input
        let input = NetObjPlayerInput {
            direction: pre_input.direction,
            target_x: pre_input.target_x,
            target_y: pre_input.target_y,
            jump: pre_input.jump,
            fire: pre_input.fire,
            hook: pre_input.hook,
            player_flags: 0,
            wanted_weapon: pre_input.wanted_weapon,
            next_weapon: pre_input.next_weapon,
            prev_weapon: pre_input.prev_weapon,
        };

        if direct {
            world.on_direct_input(wctx, e, &input);
        } else {
            world.on_predicted_input(e, &input);
        }
    }
}

/// `GetSmoothPos(ClientId)`.
pub fn get_smooth_pos(client: &Client, gs: &GameState, client_id: usize) -> Vec2 {
    let d = client.cl_dummy();
    let c = &gs.clients[client_id];
    let mut pos = mix(
        c.prev_predicted.pos,
        c.predicted.pos,
        client.pred_intra_game_tick(d),
    );
    let now = time_get();
    for i in 0..2 {
        let len = c.smooth_len[i].clamp(1, time_freq());
        let time_passed = now - c.smooth_start[i];
        if (0..=len - 1).contains(&time_passed) {
            let mix_amount = 1.0 - (1.0 - time_passed as f32 / len as f32).powf(1.2);
            let (smooth_tick, smooth_intra) = client.get_smooth_tick(mix_amount);
            if smooth_tick > 0
                && c.pred_tick[((smooth_tick - 1) % 200) as usize] >= client.prev_game_tick(d)
                && c.pred_tick[(smooth_tick % 200) as usize] <= client.pred_game_tick(d)
            {
                let a = c.pred_pos[((smooth_tick - 1) % 200) as usize];
                let b = c.pred_pos[(smooth_tick % 200) as usize];
                if i == 0 {
                    pos.x = mix_f32(a.x, b.x, smooth_intra);
                } else {
                    pos.y = mix_f32(a.y, b.y, smooth_intra);
                }
            }
        }
    }
    pos
}

fn comp(v: Vec2, i: usize) -> f32 {
    if i == 0 { v.x } else { v.y }
}

/// `HandlePredictedEvents(Tick)`.
fn handle_predicted_events(
    events: &mut Vec<renet_game::prediction::PredictedEvent>,
    race_sounds: bool,
    cfg: &renet_console::Config,
    tick: i32,
    tick_speed: i32,
    fx: &mut Vec<PredictionFx>,
) {
    let mut i = 0;
    while i < events.len() {
        let e = events[i];
        if !e.handled && e.tick <= tick {
            if e.event_id == NETEVENTTYPE_SOUNDWORLD {
                if race_sounds
                    && ((e.extra_info == SOUND_GUN_FIRE && cfg.snd_gun == 0)
                        || (e.extra_info == SOUND_PLAYER_PAIN_LONG && cfg.snd_long_pain == 0))
                {
                    events.remove(i);
                    continue;
                }
                fx.push(PredictionFx::PlayAt(e.extra_info, e.pos));
            } else if e.event_id == NETEVENTTYPE_EXPLOSION {
                fx.push(PredictionFx::Explosion(e.pos));
            } else if e.event_id == NETEVENTTYPE_HAMMERHIT {
                fx.push(PredictionFx::HammerHit(e.pos));
            } else if e.event_id == NETEVENTTYPE_DAMAGEIND {
                fx.push(PredictionFx::DamageIndicator(
                    e.pos,
                    direction(e.extra_info as f32 / 256.0),
                ));
            }

            events[i].handled = true;
            i += 1;
        } else if tick - e.tick > 3 * tick_speed {
            // remove too old events
            events.remove(i);
        } else {
            i += 1;
        }
    }
}

/// `OnPredict()`.
pub fn on_predict(ctx: &mut Ctx<'_>) {
    let fx = predict_world(ctx.client, ctx.gs);
    let new_predicted_tick = ctx.gs.new_predicted_tick;
    play_fx(ctx, fx.unwrap_or_default());
    if new_predicted_tick {
        let mut ghost = ctx.comps.ghost.take().expect("ghost busy");
        ghost.on_new_predicted_snapshot(ctx);
        ctx.comps.ghost = Some(ghost);
    }
}

/// The world part of `OnPredict`: returns the effects to play, or `None`
/// when it returned early.
pub fn predict_world(client: &Client, gs: &mut GameState) -> Option<Vec<PredictionFx>> {
    let d = client.cl_dummy();
    let cfg = client.config().clone();
    let gc = game_config(&cfg);
    let penv = PredictEnv::from_client(client);
    let mut fx = Vec::new();

    // store the previous values so we can detect prediction errors
    let before_prev_char = gs.predicted_prev_char.clone();
    let before_char = gs.predicted_char.clone();

    // we can't predict without our own id or own character
    if gs.snap.local_client_id == -1 || !gs.snap.characters[gs.snap.local_client_id as usize].active
    {
        return None;
    }

    // don't predict anything if we are paused
    if gs
        .snap
        .game_info_obj
        .is_some_and(|g| g.game_state_flags & GAMESTATEFLAG_PAUSED != 0)
    {
        if let Some(c) = gs.snap.local_character().copied() {
            gs.predicted_char.read(&c.character_core, None);
            gs.predicted_char.active_weapon = c.weapon;
        }
        if let Some(c) = gs.snap.local_prev_character().copied() {
            gs.predicted_prev_char.read(&c.character_core, None);
            gs.predicted_prev_char.active_weapon = c.weapon;
        }
        return None;
    }

    let before_render: Vec<Vec2> = (0..MAX).map(|i| get_smooth_pos(client, gs, i)).collect();

    // init
    let dummy = ((d as i32) ^ gs.is_dummy_swapping) as usize;

    // PredictedEvents are only handled in predicted world, so update them here
    gs.game_world.predicted_events = gs.predicted_world.predicted_events.clone();
    gs.predicted_world.copy_world(&mut gs.game_world);

    // don't predict inactive players, or entities from other teams
    let other_team: Vec<bool> = (0..MAX_CLIENTS).map(|i| is_other_team(gs, i)).collect();
    let mut to_destroy = Vec::new();
    for i in 0..MAX_CLIENTS {
        if let Some(e) = gs.predicted_world.character_by_id(i)
            && ((!gs.snap.characters[i as usize].active
                && gs.predicted_world.entity(e).base.snap_ticks > 10)
                || other_team[i as usize])
        {
            to_destroy.push(e);
        }
    }
    let mut proj_destroy = Vec::new();
    for p in gs.predicted_world.entities(ENTTYPE_PROJECTILE) {
        if let EntityKind::Projectile(proj) = &gs.predicted_world.entity(p).kind
            && is_other_team(gs, proj.owner)
        {
            proj_destroy.push(p);
        }
    }
    let predict_dummy = penv.predict_dummy(gs);
    let anti_ping_players = penv.anti_ping_players(gs);

    let mut wctx = WorldCtx {
        collision: &mut gs.collision,
        tuning: &gs.tuning_list[..],
        config: &gc,
    };
    for e in to_destroy {
        gs.predicted_world.destroy(&mut wctx, e);
    }
    for p in proj_destroy {
        gs.predicted_world.destroy(&mut wctx, p);
    }

    let local_cid = gs.snap.local_client_id;
    let local_char = gs.predicted_world.character_by_id(local_cid)?;
    let dummy_cid = gs.local_ids[1 - d];
    let dummy_char = if predict_dummy {
        gs.predicted_world.character_by_id(dummy_cid)
    } else {
        None
    };

    let prediction_tick = client.get_prediction_tick();
    let pred_game_tick = client.pred_game_tick(d);
    let dummy_connected = client.dummy_connected();
    let pre_input = cfg.cl_antiping_preinput != 0;

    // predict
    let mut tick = client.game_tick(d) + 1;
    while tick <= pred_game_tick {
        // fetch the previous characters
        if tick == prediction_tick {
            for i in 0..MAX_CLIENTS {
                if let Some(c) = gs.predicted_world.character(i) {
                    gs.clients[i as usize].prev_predicted = c.core.clone();
                }
            }
        }

        if tick == pred_game_tick {
            let core = chr(&gs.predicted_world, local_char).core.clone();
            gs.predicted_prev_char = core.clone();
            gs.clients[local_cid as usize].prev_predicted = core;

            if let Some(dc) = dummy_char {
                gs.clients[dummy_cid as usize].prev_predicted =
                    chr(&gs.predicted_world, dc).core.clone();
            }
        }

        // optionally allow some movement in freeze by not predicting freeze
        // the last one to two ticks
        if cfg.cl_predict_freeze == 2 && pred_game_tick - 1 - pred_game_tick % 2 <= tick {
            chr_mut(&mut gs.predicted_world, local_char).can_move_in_freeze = true;
        }

        // apply inputs and tick
        let input_data = get_input(client, tick, gs.is_dummy_swapping != 0);
        let dummy_input_data = match dummy_char {
            None => None,
            Some(_) => get_input(client, tick, (gs.is_dummy_swapping ^ 1) != 0),
        };
        let dummy_first =
            input_data.is_some() && dummy_input_data.is_some() && dummy_cid < local_cid;

        if dummy_first {
            gs.predicted_world.on_direct_input(
                &mut wctx,
                dummy_char.expect("dummy"),
                dummy_input_data.as_ref().expect("input"),
            );
        }
        if let Some(inp) = &input_data {
            gs.predicted_world
                .on_direct_input(&mut wctx, local_char, inp);
        }
        if let Some(inp) = &dummy_input_data
            && !dummy_first
        {
            gs.predicted_world
                .on_direct_input(&mut wctx, dummy_char.expect("dummy"), inp);
        }

        apply_pre_inputs(
            &gs.clients,
            gs.local_ids,
            dummy_connected,
            pre_input,
            tick,
            true,
            &mut gs.predicted_world,
            &mut wctx,
        );

        gs.predicted_world.game_tick = tick;
        if let Some(inp) = &input_data {
            gs.predicted_world.on_predicted_input(local_char, inp);
        }
        if let Some(inp) = &dummy_input_data {
            gs.predicted_world
                .on_predicted_input(dummy_char.expect("dummy"), inp);
        }

        apply_pre_inputs(
            &gs.clients,
            gs.local_ids,
            dummy_connected,
            pre_input,
            tick,
            false,
            &mut gs.predicted_world,
            &mut wctx,
        );

        gs.predicted_world.tick(&mut wctx);

        // fetch the current characters
        if tick == prediction_tick {
            gs.prev_predicted_world.copy_world(&mut gs.predicted_world);

            for i in 0..MAX_CLIENTS {
                if let Some(c) = gs.predicted_world.character(i) {
                    gs.clients[i as usize].predicted = c.core.clone();
                }
            }
        }

        if tick == pred_game_tick {
            let core = chr(&gs.predicted_world, local_char).core.clone();
            gs.predicted_char = core.clone();
            gs.clients[local_cid as usize].predicted = core;

            if let Some(dc) = dummy_char {
                gs.clients[dummy_cid as usize].predicted =
                    chr(&gs.predicted_world, dc).core.clone();
            }
        }

        for i in 0..MAX_CLIENTS {
            if let Some(c) = gs.predicted_world.character(i) {
                gs.clients[i as usize].pred_pos[(tick % 200) as usize] = c.core.pos;
                gs.clients[i as usize].pred_tick[(tick % 200) as usize] = tick;
            }
        }

        // check if we want to trigger effects
        if tick > gs.last_new_predicted_tick[dummy] {
            gs.last_new_predicted_tick[dummy] = tick;
            gs.new_predicted_tick = true;
            let lc = chr(&gs.predicted_world, local_char);
            let pos = lc.core.pos;
            let events = lc.core.triggered_events;
            if cfg.cl_predict != 0 && !gs.suppress_events && events & COREEVENT_AIR_JUMP != 0 {
                fx.push(PredictionFx::AirJump(pos));
            }
            if cfg.snd_game != 0 && !gs.suppress_events {
                if events & COREEVENT_GROUND_JUMP != 0 {
                    fx.push(PredictionFx::PlayAndRecord(SOUND_PLAYER_JUMP, pos));
                }
                if events & COREEVENT_HOOK_ATTACH_GROUND != 0 {
                    fx.push(PredictionFx::PlayAndRecord(SOUND_HOOK_ATTACH_GROUND, pos));
                }
                if events & COREEVENT_HOOK_HIT_NOHOOK != 0 {
                    fx.push(PredictionFx::PlayAndRecord(SOUND_HOOK_NOATTACH, pos));
                }
                if events & COREEVENT_HOOK_ATTACH_PLAYER != 0 {
                    gs.predicted_world.create_predicted_sound(
                        &gc,
                        pos,
                        SOUND_HOOK_ATTACH_PLAYER,
                        local_cid,
                    );
                }
            }
        }

        // check if we want to trigger predicted airjump for dummy
        if anti_ping_players != 0
            && let Some(dc) = dummy_char
            && tick > gs.last_new_predicted_tick[1 - dummy]
        {
            gs.last_new_predicted_tick[1 - dummy] = tick;
            let c = chr(&gs.predicted_world, dc);
            let pos = c.core.pos;
            let events = c.core.triggered_events;
            if cfg.cl_predict != 0 && !gs.suppress_events && events & COREEVENT_AIR_JUMP != 0 {
                fx.push(PredictionFx::AirJump(pos));
            }
        }

        handle_predicted_events(
            &mut gs.predicted_world.predicted_events,
            gs.game_info.race_sounds,
            &cfg,
            tick,
            client.game_tick_speed(),
            &mut fx,
        );

        tick += 1;
    }

    // detect mispredictions of other players and make corrections smoother
    // when possible
    if cfg.cl_antiping_smooth != 0
        && penv.predict(gs)
        && anti_ping_players != 0
        && gs.new_tick
        && gs.predicted_tick >= MIN_TICK
        && absolute_i32(gs.predicted_tick - pred_game_tick) <= 1
        && absolute_i32(client.game_tick(d) - client.prev_game_tick(d)) <= 2
    {
        let pred_time = client.get_prediction_time().clamp(0, 800);
        // smoothing pace (a lower value will make the smoothing quicker)
        let smooth_pace = 4.0 - 1.5 * pred_time as f32 / 800.0;
        let len = ((1000 * pred_time) as f32 * smooth_pace) as i64;

        for i in 0..MAX {
            if !gs.snap.characters[i].active
                || i as i32 == gs.snap.local_client_id
                || !gs.last_active[i]
            {
                continue;
            }
            let new_pos = if gs.predicted_tick == pred_game_tick {
                gs.clients[i].predicted.pos
            } else {
                gs.clients[i].prev_predicted.pos
            };
            let pred_err =
                (gs.last_pos[i] - new_pos) / client.get_prediction_time().min(200) as f32;
            let l = length(pred_err);
            if (0.05..=5.0).contains(&l) {
                let pred_pos = mix(
                    gs.clients[i].prev_predicted.pos,
                    gs.clients[i].predicted.pos,
                    client.pred_intra_game_tick(d),
                );
                let ch = &gs.snap.characters[i];
                let cur_pos = mix(
                    Vec2::new(
                        ch.prev.character_core.x as f32,
                        ch.prev.character_core.y as f32,
                    ),
                    Vec2::new(
                        ch.cur.character_core.x as f32,
                        ch.cur.character_core.y as f32,
                    ),
                    client.intra_game_tick(d),
                );
                let render_diff = pred_pos - before_render[i];
                let pred_diff = pred_pos - cur_pos;

                let mut mix_amount = [0.0f32; 2];
                for j in 0..2 {
                    mix_amount[j] = 1.0;
                    if absolute(comp(pred_err, j)) > 0.05 {
                        mix_amount[j] = 0.0;
                        if absolute(comp(render_diff, j)) > 0.01 {
                            mix_amount[j] = 1.0
                                - clamp_f32(comp(render_diff, j) / comp(pred_diff, j), 0.0, 1.0);
                            mix_amount[j] = 1.0 - (1.0 - mix_amount[j]).powf(1.0 / 1.2);
                        }
                    }
                    let time_passed = time_get() - gs.clients[i].smooth_start[j];
                    if (0..=len - 1).contains(&time_passed) {
                        // std::min(a, b): b < a ? b : a
                        let v = (time_passed as f64 / len as f64) as f32;
                        if v < mix_amount[j] {
                            mix_amount[j] = v;
                        }
                    }
                }
                for j in 0..2 {
                    if absolute(comp(render_diff, j)) < 0.01
                        && absolute(comp(pred_diff, j)) < 0.01
                        && absolute(
                            comp(gs.clients[i].prev_predicted.pos, j)
                                - comp(gs.clients[i].predicted.pos, j),
                        ) < 0.01
                        && mix_amount[j] > mix_amount[j ^ 1]
                    {
                        mix_amount[j] = mix_amount[j ^ 1];
                    }
                }
                for j in 0..2 {
                    // don't smooth for longer than 700ms, or more than 300ms
                    // longer along one axis than the other axis
                    let a = (1.0 - mix_amount[j]) * len as f32;
                    let b = time_freq() as f32 * 0.700;
                    let c = (1.0 - mix_amount[j ^ 1]) * len as f32 + time_freq() as f32 * 0.300;
                    // std::min({a, b, c}): the first smallest
                    let mut m = a;
                    if b < m {
                        m = b;
                    }
                    if c < m {
                        m = c;
                    }
                    let remaining = m as i64;
                    let start = time_get() - (len - remaining);
                    let s = gs.clients[i].smooth_start[j];
                    if !(s..=s + len).contains(&(start + len)) {
                        gs.clients[i].smooth_start[j] = start;
                        gs.clients[i].smooth_len[j] = len;
                    }
                }
            }
        }
    }

    for i in 0..MAX {
        if gs.snap.characters[i].active {
            gs.last_pos[i] = gs.clients[i].predicted.pos;
            gs.last_active[i] = true;
        } else {
            gs.last_active[i] = false;
        }
    }

    if cfg.debug != 0 && cfg.cl_predict != 0 && gs.predicted_tick == pred_game_tick {
        let mut before = NetObjCharacterCore::default();
        let mut now = NetObjCharacterCore::default();
        let mut before_prev = NetObjCharacterCore::default();
        let mut now_prev = NetObjCharacterCore::default();
        before_char.write(&mut before);
        before_prev_char.write(&mut before_prev);
        gs.predicted_char.write(&mut now);
        gs.predicted_prev_char.write(&mut now_prev);

        if before != now {
            renet_client::logger::trace("client", "prediction error");
            let (b, n, bp, np) = (
                obj_ints(&before),
                obj_ints(&now),
                obj_ints(&before_prev),
                obj_ints(&now_prev),
            );
            for i in 0..b.len() {
                if b[i] != n[i] {
                    renet_client::logger::trace(
                        "client",
                        &format!("	{} {} {} ({} {})", i, b[i], n[i], bp[i], np[i]),
                    );
                }
            }
        }
    }

    gs.predicted_tick = pred_game_tick;
    Some(fx)
}

/// `UpdateLocalTuning()`.
pub fn update_local_tuning(ctx: &mut Ctx<'_>) {
    let d = ctx.dummy();
    let gs = &mut *ctx.gs;
    gs.game_world.world_config.use_tune_zones = gs.game_info.predict_ddrace_tiles;

    // always update default tune zone, even without character
    if !gs.game_world.world_config.use_tune_zones {
        gs.tuning_list[0] = gs.tuning[d];
    }

    let local_pos = if let Some(c) = gs.snap.local_character() {
        Vec2::new(c.character_core.x as f32, c.character_core.y as f32)
    } else if let Some(s) = gs.snap.spectator_info {
        Vec2::new(s.x as f32, s.y as f32)
    } else {
        return;
    };

    // update the tuning at the local position with the latest tunings
    // received before the new snapshot
    if gs.game_world.world_config.use_tune_zones {
        let local = gs.snap.local_client_id;
        let ch = if local >= 0 {
            Some(&gs.snap.characters[local as usize])
        } else {
            None
        };
        let tune_zone = match ch {
            Some(ch)
                if ch.has_extended_data
                    && ch.extended_data.tune_zone_override != tune_zone::OVERRIDE_NONE =>
            {
                ch.extended_data.tune_zone_override
            }
            _ => gs.collision.is_tune(gs.collision.get_map_index(local_pos)),
        };

        if tune_zone != gs.local_tune_zone[d] {
            // our tunezone changed, expecting tuning message
            gs.local_tune_zone[d] = tune_zone;
            gs.expecting_tuning_for_zone[d] = tune_zone;
            gs.expecting_tuning_since[d] = 0;
        }

        // tunezone could have changed, send dummy tuning to demo
        if gs.active_recordings != 0
            && gs.is_dummy_swapping != 0
            && gs.local_tune_zone[0] != gs.local_tune_zone[1]
        {
            crate::snapshot::send_tuning_to_demo(ctx);
        }
        let gs = &mut *ctx.gs;

        if gs.expecting_tuning_for_zone[d] >= 0 {
            if gs.received_tuning[d] {
                let z = gs.expecting_tuning_for_zone[d] as usize;
                gs.tuning_list[z] = gs.tuning[d];
                gs.received_tuning[d] = false;
                gs.expecting_tuning_for_zone[d] = -1;
            } else if gs.expecting_tuning_since[d] >= 5 {
                // if we are expecting tuning for more than 10 snaps (less
                // than a quarter of a second) it is probably dropped or it
                // was received out of order or applied to another tunezone.
                // we need to fallback to current tuning to fix ourselves.
                gs.expecting_tuning_for_zone[d] = -1;
                gs.expecting_tuning_since[d] = 0;
                gs.received_tuning[d] = false;
                renet_client::logger::debug("tunezone", "the tuning was missed");
            } else {
                // if we are expecting tuning and have not received one yet.
                // do not update any tuning, so we don't apply it to the
                // wrong tunezone.
                renet_client::logger::debug(
                    "tunezone",
                    &format!(
                        "waiting for tuning for zone {}",
                        gs.expecting_tuning_for_zone[d]
                    ),
                );
                gs.expecting_tuning_since[d] += 1;
            }
        } else {
            // if we have processed what we need, and the tuning is still
            // wrong due to out of order message fix our tuning by using the
            // current one
            gs.tuning_list[tune_zone as usize] = gs.tuning[d];
            gs.expecting_tuning_since[d] = 0;
            gs.received_tuning[d] = false;
        }
    }
}

/// `UpdatePrediction()`.
pub fn update_prediction(ctx: &mut Ctx<'_>) {
    update_prediction_world(ctx.client, ctx.gs);
}

/// `UpdatePrediction` over the engine and the game state.
pub fn update_prediction_world(client: &Client, gs: &mut GameState) {
    let d = client.cl_dummy();
    let cfg = client.config().clone();
    let gc = game_config(&cfg);
    let penv = PredictEnv::from_client(client);

    let anti_ping_weapons = penv.anti_ping_weapons(gs);
    let wc = &mut gs.game_world.world_config;
    wc.is_vanilla = gs.game_info.predict_vanilla;
    wc.is_ddrace = gs.game_info.predict_ddrace;
    wc.is_fng = gs.game_info.predict_fng;
    wc.predict_ddrace = gs.game_info.predict_ddrace;
    wc.predict_tiles = gs.game_info.predict_ddrace && gs.game_info.predict_ddrace_tiles;
    wc.predict_freeze = cfg.cl_predict_freeze;
    wc.predict_weapons = anti_ping_weapons;
    let wc = &mut gs.game_world.world_config;
    wc.bug_ddrace_input = gs.game_info.bug_ddrace_input;
    wc.no_weak_hook_and_bounce = gs.game_info.no_weak_hook_and_bounce;
    wc.predict_events = gs.game_info.predict_events;
    wc.old_laser = gs.game_info.old_laser;

    let Some(local) = gs.snap.local_character().copied() else {
        if let Some(e) = gs.game_world.character_by_id(gs.snap.local_client_id) {
            let mut wctx = WorldCtx {
                collision: &mut gs.collision,
                tuning: &gs.tuning_list[..],
                config: &gc,
            };
            gs.game_world.destroy(&mut wctx, e);
        }
        return;
    };

    if local.ammo_count > 0 && local.weapon != WEAPON_NINJA {
        gs.game_world.world_config.infinite_ammo = false;
    }
    let local_id = gs.snap.local_client_id;
    gs.game_world.world_config.is_solo = !gs.snap.characters[local_id as usize].has_extended_data
        && !gs.tuning[d].player_collision.as_bool()
        && !gs.tuning[d].player_hooking.as_bool();

    let local_char = gs.game_world.character_by_id(local_id);
    let predict_dummy = penv.predict_dummy(gs);
    let mut dummy_char = None;
    if predict_dummy {
        dummy_char = gs.game_world.character_by_id(gs.local_ids[1 - d]);
    }

    // update strong and weak hook
    if local_char.is_some()
        && !gs.snap.spec_info.active
        && client.state() != ClientState::DemoPlayback
        && (gs.tuning[d].player_collision.as_bool() || gs.tuning[d].player_hooking.as_bool())
    {
        if gs.snap.characters[local_id as usize].has_extended_data {
            let mut ids = [-1i32; MAX];
            for i in 0..MAX_CLIENTS {
                if let Some(c) = gs.game_world.character(i) {
                    ids[c.strong_weak_id as usize] = i;
                }
            }
            for id in ids {
                if id >= 0 {
                    gs.char_order.give_strong(id);
                }
            }
        } else {
            // manual detection
            detect_strong_hook(client, gs);
        }
        let order: Vec<i32> = gs.char_order.ids.iter().copied().collect();
        for i in order {
            if let Some(e) = gs.game_world.character_by_id(i) {
                gs.game_world.remove_entity(e);
                gs.game_world.insert_entity(e, false);
            }
        }
    }

    let game_tick = client.game_tick(d);
    let team_play = is_team_play(gs);
    let mut wctx = WorldCtx {
        collision: &mut gs.collision,
        tuning: &gs.tuning_list[..],
        config: &gc,
    };
    // advance the gameworld to the current gametick
    if let Some(lc) = local_char
        && absolute_i32(gs.game_world.game_tick() - game_tick) < client.game_tick_speed()
    {
        let dummy_connected = client.dummy_connected();
        let pre_input = cfg.cl_antiping_preinput != 0;
        let mut tick = gs.game_world.game_tick() + 1;
        while tick <= game_tick {
            let input = get_input(client, tick, false);
            let dummy_input = match dummy_char {
                Some(_) => get_input(client, tick, true),
                None => None,
            };
            if let Some(inp) = &input {
                gs.game_world.on_direct_input(&mut wctx, lc, inp);
            }
            if let Some(inp) = &dummy_input {
                gs.game_world
                    .on_direct_input(&mut wctx, dummy_char.expect("dummy"), inp);
            }

            apply_pre_inputs(
                &gs.clients,
                gs.local_ids,
                dummy_connected,
                pre_input,
                tick,
                true,
                &mut gs.game_world,
                &mut wctx,
            );

            gs.game_world.game_tick = tick;
            if let Some(inp) = &input {
                gs.game_world.on_predicted_input(lc, inp);
            }
            if let Some(inp) = &dummy_input {
                gs.game_world
                    .on_predicted_input(dummy_char.expect("dummy"), inp);
            }

            apply_pre_inputs(
                &gs.clients,
                gs.local_ids,
                dummy_connected,
                pre_input,
                tick,
                false,
                &mut gs.game_world,
                &mut wctx,
            );

            gs.game_world.tick(&mut wctx);

            for i in 0..MAX_CLIENTS {
                if let Some(c) = gs.game_world.character(i) {
                    gs.clients[i as usize].pred_pos[(tick % 200) as usize] = c.core.pos;
                    gs.clients[i as usize].pred_tick[(tick % 200) as usize] = tick;
                }
            }
            tick += 1;
        }
    } else {
        // skip to current gametick
        gs.game_world.game_tick = game_tick;
        if let Some(lc) = local_char
            && let Some(inp) = get_input(client, game_tick, false)
        {
            chr_mut(&mut gs.game_world, lc).set_input(&inp);
        }
        if let Some(dc) = dummy_char
            && let Some(inp) = get_input(client, game_tick, true)
        {
            chr_mut(&mut gs.game_world, dc).set_input(&inp);
        }
    }

    for i in 0..MAX_CLIENTS {
        if let Some(c) = gs.game_world.character(i) {
            gs.clients[i as usize].pred_pos[(game_tick % 200) as usize] = c.core.pos;
            gs.clients[i as usize].pred_tick[(game_tick % 200) as usize] = game_tick;
        }
    }

    // update the local gameworld with the new snapshot
    gs.game_world.net_obj_begin(gs.teams, local_id);

    for i in 0..MAX {
        let ch = gs.snap.characters[i];
        if ch.active {
            let is_local =
                i as i32 == local_id || (predict_dummy && i as i32 == gs.local_ids[1 - d]);
            let game_team = if team_play {
                gs.clients[i].team
            } else {
                i as i32
            };
            gs.game_world.net_char_add(
                &mut wctx,
                i as i32,
                &ch.cur,
                ch.has_extended_data.then_some(&ch.extended_data),
                game_team,
                is_local,
            );
        }
    }

    for ent in &gs.snap_entities {
        net_obj_add(&mut gs.game_world, &mut wctx, ent);
    }

    gs.game_world.net_obj_end(&mut wctx);
}

/// `NetObjAdd(Id, Type, pData, pDataEx)` for a collected snapshot entity.
fn net_obj_add(world: &mut GameWorld, wctx: &mut WorldCtx<'_>, ent: &SnapEntity) {
    use data::{LaserObj, PickupObj, ProjectileObj};
    let ex = ent.data_ex.as_ref();
    match ent.type_ {
        NETOBJTYPE_PROJECTILE => {
            let o: NetObjProjectile = read_obj(&ent.data);
            world.net_obj_add(
                wctx,
                ent.id,
                NetObj::Projectile(ProjectileObj::Projectile(&o)),
                ex,
            );
        }
        NETOBJTYPE_DDRACEPROJECTILE => {
            let o: NetObjDDRaceProjectile = read_obj(&ent.data);
            world.net_obj_add(
                wctx,
                ent.id,
                NetObj::Projectile(ProjectileObj::DDRaceProjectile(&o)),
                ex,
            );
        }
        NETOBJTYPE_DDNETPROJECTILE => {
            let o: NetObjDDNetProjectile = read_obj(&ent.data);
            world.net_obj_add(
                wctx,
                ent.id,
                NetObj::Projectile(ProjectileObj::DDNetProjectile(&o)),
                ex,
            );
        }
        NETOBJTYPE_LASER => {
            let o: NetObjLaser = read_obj(&ent.data);
            world.net_obj_add(wctx, ent.id, NetObj::Laser(LaserObj::Laser(&o)), ex);
        }
        NETOBJTYPE_DDNETLASER => {
            let o: NetObjDDNetLaser = read_obj(&ent.data);
            world.net_obj_add(wctx, ent.id, NetObj::Laser(LaserObj::DDNetLaser(&o)), ex);
        }
        NETOBJTYPE_PICKUP => {
            let o: NetObjPickup = read_obj(&ent.data);
            world.net_obj_add(wctx, ent.id, NetObj::Pickup(PickupObj::Pickup(&o)), ex);
        }
        NETOBJTYPE_DDNETPICKUP => {
            let o: NetObjDDNetPickup = read_obj(&ent.data);
            world.net_obj_add(wctx, ent.id, NetObj::Pickup(PickupObj::DDNetPickup(&o)), ex);
        }
        _ => {}
    }
}

/// `DetectStrongHook()`.
fn detect_strong_hook(client: &Client, gs: &mut GameState) {
    let d = client.cl_dummy();
    let game_tick = client.game_tick(d);
    let prev_game_tick = client.prev_game_tick(d);
    let tick_speed = client.game_tick_speed();
    // attempt to detect strong/weak between players
    for from_player in 0..MAX {
        if !gs.snap.characters[from_player].active {
            continue;
        }
        let to_player = gs.snap.characters[from_player]
            .prev
            .character_core
            .hooked_player;
        if to_player < 0
            || to_player >= MAX_CLIENTS
            || !gs.snap.characters[to_player as usize].active
            || to_player
                != gs.snap.characters[from_player]
                    .cur
                    .character_core
                    .hooked_player
        {
            continue;
        }
        let to = to_player as usize;
        if absolute_i32(gs.last_update_tick[to].min(gs.last_update_tick[from_player]) - game_tick)
            < tick_speed / 4
        {
            continue;
        }
        if gs.snap.characters[from_player]
            .prev
            .character_core
            .direction
            != gs.snap.characters[from_player].cur.character_core.direction
            || gs.snap.characters[to].prev.character_core.direction
                != gs.snap.characters[to].cur.character_core.direction
        {
            continue;
        }

        let (Some(from_core), Some(_)) = (
            gs.game_world
                .character(from_player as i32)
                .map(|c| c.core.clone()),
            gs.game_world.character(to_player),
        ) else {
            continue;
        };

        gs.last_update_tick[to] = game_tick;
        gs.last_update_tick[from_player] = game_tick;

        let mut predict_err = [0.0f32; 2];
        let mut to_char_cur = CharacterCore::default();
        to_char_cur.read(&gs.snap.characters[to].cur.character_core, None);

        let mut world = CoreWorld::default();

        for (direction, err) in predict_err.iter_mut().enumerate() {
            // CCharacterCore ToChar = pFromCharWorld->GetCore(); (sic)
            let mut to_char = from_core.clone();
            to_char.init();
            world.characters[to] = Some(to_char);
            {
                let mut env = CoreEnv {
                    collision: &gs.collision,
                    teams: Some(&gs.teams),
                    world: Some((&mut world.core, &mut world.characters)),
                    anti_ping: None,
                };
                slot::read(&mut env, to, &gs.snap.characters[to].prev.character_core);
            }

            let mut from_char = from_core.clone();
            from_char.init();
            world.characters[from_player] = Some(from_char);
            {
                let mut env = CoreEnv {
                    collision: &gs.collision,
                    teams: Some(&gs.teams),
                    world: Some((&mut world.core, &mut world.characters)),
                    anti_ping: None,
                };
                slot::read(
                    &mut env,
                    from_player,
                    &gs.snap.characters[from_player].prev.character_core,
                );
            }

            let mut tick = prev_game_tick;
            while tick < game_tick {
                let mut env = CoreEnv {
                    collision: &gs.collision,
                    teams: Some(&gs.teams),
                    world: Some((&mut world.core, &mut world.characters)),
                    anti_ping: None,
                };
                if direction == 0 {
                    slot::tick(&mut env, from_player, false, true);
                    slot::tick(&mut env, to, false, true);
                } else {
                    slot::tick(&mut env, to, false, true);
                    slot::tick(&mut env, from_player, false, true);
                }
                slot::move_(&mut env, from_player);
                world.characters[from_player]
                    .as_mut()
                    .expect("from")
                    .quantize();
                let mut env = CoreEnv {
                    collision: &gs.collision,
                    teams: Some(&gs.teams),
                    world: Some((&mut world.core, &mut world.characters)),
                    anti_ping: None,
                };
                slot::move_(&mut env, to);
                world.characters[to].as_mut().expect("to").quantize();
                tick += 1;
            }
            *err = distance(
                world.characters[to].as_ref().expect("to").vel,
                to_char_cur.vel,
            );
        }
        const LOW: f32 = 0.0001;
        const HIGH: f32 = 0.07;
        let local = gs.snap.local_client_id;
        let from_player = from_player as i32;
        if predict_err[1] < LOW && predict_err[0] > HIGH {
            if gs.char_order.has_strong_against(to_player, from_player) {
                if to_player != local {
                    gs.char_order.give_weak(to_player);
                } else {
                    gs.char_order.give_strong(from_player);
                }
            }
        } else if predict_err[0] < LOW
            && predict_err[1] > HIGH
            && gs.char_order.has_strong_against(from_player, to_player)
        {
            if to_player != local {
                gs.char_order.give_strong(to_player);
            } else {
                gs.char_order.give_weak(from_player);
            }
        }
    }
}

/// `UpdateRenderedCharacters()`.
pub fn update_rendered_characters(ctx: &mut Ctx<'_>) {
    let client = &*ctx.client;
    let gs = &mut *ctx.gs;
    let d = client.cl_dummy();
    let penv = PredictEnv::from_client(client);
    let predict = penv.predict(gs);
    let anti_ping_players = penv.anti_ping_players(gs);
    let predict_dummy = penv.predict_dummy(gs);
    let gunfire = penv.anti_ping_gunfire(gs);
    let smooth = client.config().cl_antiping_smooth != 0;
    for i in 0..MAX {
        if !gs.snap.characters[i].active {
            continue;
        }
        let ch = gs.snap.characters[i];
        gs.clients[i].render_cur = ch.cur;
        gs.clients[i].render_prev = ch.prev;
        gs.clients[i].is_predicted = false;
        gs.clients[i].is_predicted_local = false;
        let unpred_pos = mix(
            Vec2::new(
                ch.prev.character_core.x as f32,
                ch.prev.character_core.y as f32,
            ),
            Vec2::new(
                ch.cur.character_core.x as f32,
                ch.cur.character_core.y as f32,
            ),
            client.intra_game_tick(d),
        );
        let mut pos = unpred_pos;

        let pchar = gs.predicted_world.character(i as i32);
        let is_dummy = predict_dummy && i as i32 == gs.local_ids[1 - d];
        let anti_ping_player = anti_ping_players == 1
            || (anti_ping_players >= 2 && (is_dummy || pchar.is_some_and(|c| c.interfering)));
        if predict
            && (i as i32 == gs.snap.local_client_id
                || (anti_ping_player && !is_other_team(gs, i as i32)))
            && let Some(pchar) = gs.predicted_world.character(i as i32)
        {
            let (ninja_jetpack, freeze_time, attack_tick, active_weapon) = (
                pchar.ninja_jetpack,
                pchar.freeze_time,
                pchar.attack_tick,
                pchar.core.active_weapon,
            );
            let c = &mut gs.clients[i];
            c.predicted.write(&mut c.render_cur.character_core);
            c.prev_predicted.write(&mut c.render_prev.character_core);

            c.is_predicted = true;

            pos = mix(
                Vec2::new(
                    c.render_prev.character_core.x as f32,
                    c.render_prev.character_core.y as f32,
                ),
                Vec2::new(
                    c.render_cur.character_core.x as f32,
                    c.render_cur.character_core.y as f32,
                ),
                if c.is_predicted {
                    client.pred_intra_game_tick(d)
                } else {
                    client.intra_game_tick(d)
                },
            );

            if i as i32 == gs.snap.local_client_id || is_dummy {
                c.is_predicted_local = true;
                if gunfire
                    && ((ninja_jetpack && freeze_time == 0)
                        || ch.cur.weapon != WEAPON_NINJA
                        || ch.cur.weapon == c.predicted.active_weapon)
                {
                    c.render_cur.attack_tick = attack_tick;
                    if ch.cur.weapon != WEAPON_NINJA
                        && !(ninja_jetpack && active_weapon == WEAPON_GUN)
                    {
                        c.render_cur.weapon = c.predicted.active_weapon;
                    }
                }
            } else {
                // use unpredicted values for other players
                c.render_prev.character_core.angle = ch.prev.character_core.angle;
                c.render_cur.character_core.angle = ch.cur.character_core.angle;

                if smooth {
                    pos = get_smooth_pos(client, gs, i);
                }
            }
        }
        gs.clients[i].render_pos = pos;
        if predict && i as i32 == gs.snap.local_client_id {
            gs.local_character_pos = pos;
        }
    }
}

/// `mix_polynomial(time, data, samples, amount, init)` with `double` time.
fn mix_polynomial(time: &[f64], data: &[Vec2], amount: f64, init: Vec2) -> Vec2 {
    let mut result = init;
    for i in 0..time.len() {
        let mut term = data[i];
        for j in 0..time.len() {
            if j != i {
                term = term * ((amount - time[j]) as f32) / ((time[i] - time[j]) as f32);
            }
        }
        result += term;
    }
    result
}

/// `UpdateSpectatorCursor()`.
pub fn update_spectator_cursor(ctx: &mut Ctx<'_>) {
    let multi_view = ctx.comps.multi_view().is_activated();
    let (cam_zooming_auto, cam_zoom) = {
        let cam = ctx.comps.camera();
        (cam.zooming && cam.auto_spec_camera_zooming, cam.zoom)
    };
    let demo_paused = is_demo_playback_paused(ctx);
    let debug = ctx.config().debug != 0;
    let d = ctx.dummy();
    let tick = ctx.client.game_tick(d) as f64;
    let intra = ctx.client.intra_game_tick(d);
    let intra_since_prev = ctx.client.intra_game_tick_since_prev(d);
    let gs = &mut *ctx.gs;

    let mut cursor_owner_id = gs.snap.local_client_id;
    if gs.snap.spec_info.active {
        cursor_owner_id = gs.snap.spec_info.spectator_id;
    }

    let ci = &mut gs.cursor_info;
    if cursor_owner_id != ci.cursor_owner_id {
        // reset cursor sample count upon changing spectating character
        ci.num_samples = 0;
        ci.cursor_owner_id = cursor_owner_id;
    }

    if multi_view || cursor_owner_id < 0 || cursor_owner_id >= MAX_CLIENTS {
        // do not show spec cursor in multi-view
        ci.available = false;
        ci.num_samples = 0;
        return;
    }

    let char_info = gs.snap.characters[cursor_owner_id as usize];
    let owner = &gs.clients[cursor_owner_id as usize];
    if !char_info.has_extended_display_info || !owner.active || (!debug && owner.paused) {
        // hide cursor when the spectating player is paused
        ci.available = false;
        ci.num_samples = 0;
        return;
    }

    ci.available = true;
    ci.position = owner.render_pos;
    ci.weapon = char_info.cur.weapon;

    let target = Vec2::new(
        char_info.extended_data.target_x as f32,
        char_info.extended_data.target_y as f32,
    );

    if demo_paused {
        ci.cursor_owner_id = -1;
        ci.num_samples = 0;
        let target_new = target;
        if let Some(prev) = char_info.prev_extended_data {
            let target_old = Vec2::new(prev.target_x as f32, prev.target_y as f32);
            ci.target = mix(target_old, target_new, intra);
        } else {
            ci.target = target_new;
        }
    } else {
        // interpolate cursor positions
        let has_sample = ci.num_samples > 0;
        let last_input = if has_sample {
            ci.target_samples_data[(ci.num_samples - 1) as usize]
        } else {
            Vec2::new(0.0, 0.0)
        };
        let last_time = if has_sample {
            ci.target_samples_time[(ci.num_samples - 1) as usize]
        } else {
            0.0
        };
        let mut new_sample = last_input != target || last_time + CursorInfo::REST_THRESHOLD < tick;

        if last_time > tick {
            // clear samples when time flows backwards
            ci.num_samples = 0;
            new_sample = true;
        }

        if ci.num_samples == 0 {
            ci.target_samples_time[0] = tick - CursorInfo::INTERP_DELAY;
            ci.target_samples_data[0] = target;
        }

        if new_sample {
            if ci.num_samples == CursorInfo::CURSOR_SAMPLES as i32 {
                ci.num_samples -= 1;
                ci.target_samples_time.copy_within(1.., 0);
                ci.target_samples_data.copy_within(1.., 0);
            }
            ci.target_samples_time[ci.num_samples as usize] = tick;
            ci.target_samples_data[ci.num_samples as usize] = target;
            ci.num_samples += 1;
        }

        // using double to avoid precision loss when converting int tick to
        // decimal type
        let display_time = tick - CursorInfo::INTERP_DELAY + intra_since_prev as f64;
        let mut a_time = [0.0f64; CursorInfo::SAMPLE_FRAME_WINDOW];
        let mut a_data = [Vec2::default(); CursorInfo::SAMPLE_FRAME_WINDOW];

        // find the available sample timing
        let mut index = ci.num_samples;
        for i in 0..ci.num_samples {
            if ci.target_samples_time[i as usize] > display_time {
                index = i;
                break;
            }
        }

        for i in 0..CursorInfo::SAMPLE_FRAME_WINDOW {
            let offset = i as i32 - CursorInfo::SAMPLE_FRAME_OFFSET;
            let sample_index = index + offset;
            if sample_index < 0 {
                a_time[i] = ci.target_samples_time[0] + CursorInfo::REST_THRESHOLD * offset as f64;
                a_data[i] = ci.target_samples_data[0];
            } else if sample_index >= ci.num_samples {
                a_time[i] = ci.target_samples_time[(ci.num_samples - 1) as usize]
                    + CursorInfo::REST_THRESHOLD * (offset + 1) as f64;
                a_data[i] = ci.target_samples_data[(ci.num_samples - 1) as usize];
            } else {
                a_time[i] = ci.target_samples_time[sample_index as usize];
                a_data[i] = ci.target_samples_data[sample_index as usize];
            }
        }

        ci.target = mix_polynomial(&a_time, &a_data, display_time, Vec2::new(0.0, 0.0));
    }

    let mut target_camera_offset = Vec2::new(0.0, 0.0);
    let l = length(ci.target);

    if l > 0.0001 {
        // make sure that this isn't 0
        let diff = l - gs.snap.spec_info.deadzone as f32;
        let offset_amount = (if diff < 0.0 { 0.0 } else { diff })
            * (gs.snap.spec_info.follow_factor as f32 / 100.0);
        target_camera_offset = normalize(ci.target) * offset_amount;
    }

    // if we are in auto spec mode, use camera zoom to smooth out cursor
    // transitions
    let zoom = if cam_zooming_auto {
        cam_zoom
    } else {
        gs.snap.spec_info.zoom
    };
    ci.world_target =
        ci.position + (ci.target - target_camera_offset) * zoom + target_camera_offset;
}
