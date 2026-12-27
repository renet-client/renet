//! Snapshot processing of `CGameClient`: `InvalidateSnapshot`,
//! `OnNewSnapshot` (all items into `m_Snap` and the client data, game info
//! detection, sorting, the settings messages it sends), `GetGameInfo`,
//! `GetScoreComparator`, `ProcessEvents`, `SnapCollectEntities` and
//! `ProcessDemoSnapshot`.

use renet_client::{CONN_DUMMY, CONN_MAIN, ClientState, SNAP_CURRENT, SNAP_PREV};
use renet_game::TeamsCore;
use renet_game::gamecore::{CharacterCore, CoreEnv, CoreWorld, SHOW_OTHERS_ONLY_TEAM};
use renet_game::prediction::PredictedEvent;
use renet_game::teams::{NUM_DDRACE_TEAMS, TEAM_FLOCK};
use renet_game::vmath::*;
use renet_map::mapitems::{
    TILE_SWITCHCLOSE, TILE_SWITCHOPEN, TILE_SWITCHTIMEDCLOSE, TILE_SWITCHTIMEDOPEN,
};
use renet_protocol::game::*;
use renet_protocol::message::MsgPacker;
use renet_protocol::system::{
    MAX_CLIENTS, MSGFLAG_NOSEND, MSGFLAG_RECORD, MSGFLAG_VITAL, country_code, finish_time,
};
use renet_snapshot::Snapshot;

use crate::component::Ctx;
use crate::gameclient::{PredictEnv, is_other_team, is_team_play};
use crate::localization::localize;
use crate::state::*;
use crate::util::*;

/// `GetGameInfo(pInfoEx, InfoExSize, pFallbackServerInfo)`.
pub fn get_game_info(
    info_ex: Option<&NetObjGameInfoEx>,
    info_ex_size: i32,
    fallback_game_type: &str,
) -> GameInfo {
    let mut version = -1;
    if let Some(ex) = info_ex {
        if info_ex_size >= 12 {
            version = ex.version;
        } else if info_ex_size >= 8 {
            version = ex.version.min(4);
        } else if info_ex_size >= 4 {
            version = 0;
        }
    }
    let mut flags = 0;
    if version >= 0 {
        flags = info_ex.map_or(0, |e| e.flags);
    }
    let mut flags2 = 0;
    if version >= 5 {
        flags2 = info_ex.map_or(0, |e| e.flags2);
    }
    let f = |flag: i32| flags & flag != 0;
    let f2 = |flag: i32| flags2 & flag != 0;

    let (race, fast_cap, fng, mut ddrace, ddnet, block_worlds, city, vanilla, plus, fddrace);
    if version < 1 {
        // The game type is intentionally only available inside this `if`.
        let game_type = fallback_game_type;
        race = str_find_nocase(game_type, "race") || str_find_nocase(game_type, "fastcap");
        fast_cap = str_find_nocase(game_type, "fastcap");
        fng = str_find_nocase(game_type, "fng");
        ddrace = str_find_nocase(game_type, "ddrace") || str_find_nocase(game_type, "mkrace");
        ddnet = str_find_nocase(game_type, "ddracenet") || str_find_nocase(game_type, "ddnet");
        block_worlds = str_startswith(game_type, "bw  ")
            || str_comp_nocase(game_type, "bw") == std::cmp::Ordering::Equal;
        city = str_find_nocase(game_type, "city");
        vanilla = game_type == "DM" || game_type == "TDM" || game_type == "CTF";
        plus = game_type.contains('+');
        fddrace = false;
    } else {
        let r = f(GAMEINFOFLAG_GAMETYPE_RACE);
        fast_cap = f(GAMEINFOFLAG_GAMETYPE_FASTCAP);
        fng = f(GAMEINFOFLAG_GAMETYPE_FNG);
        ddrace = f(GAMEINFOFLAG_GAMETYPE_DDRACE);
        ddnet = f(GAMEINFOFLAG_GAMETYPE_DDNET);
        block_worlds = f(GAMEINFOFLAG_GAMETYPE_BLOCK_WORLDS);
        vanilla = f(GAMEINFOFLAG_GAMETYPE_VANILLA);
        plus = f(GAMEINFOFLAG_GAMETYPE_PLUS);
        city = version >= 5 && f2(GAMEINFOFLAG2_GAMETYPE_CITY);
        fddrace = version >= 6 && f2(GAMEINFOFLAG2_GAMETYPE_FDDRACE);

        // Ensure invariants upheld by the server info parsing business.
        ddrace = ddrace || ddnet || fddrace;
        race = r || fast_cap || ddrace;
    }

    let mut info = GameInfo {
        flag_starts_race: fast_cap,
        time_score: race,
        unlimited_ammo: race,
        ddrace_record_message: ddrace && !ddnet,
        race_record_message: ddnet || (race && !ddrace),
        race_sounds: ddrace || fng || block_worlds,
        allow_eye_wheel: ddrace || block_worlds || city || plus,
        allow_hook_coll: ddrace,
        allow_zoom: race || block_worlds || city,
        bug_ddrace_ghost: ddrace,
        bug_ddrace_input: ddrace,
        bug_fng_laser_range: fng,
        bug_vanilla_bounce: vanilla,
        predict_fng: fng,
        predict_ddrace: ddrace,
        predict_ddrace_tiles: ddrace && !block_worlds,
        predict_vanilla: vanilla || fast_cap,
        entities_ddnet: ddnet,
        entities_ddrace: ddrace,
        entities_race: race,
        entities_fng: fng,
        entities_vanilla: vanilla,
        entities_bw: block_worlds,
        race,
        pvp: !race,
        dont_mask_entities: !ddnet,
        allow_x_skins: false,
        entities_fddrace: fddrace,
        hud_health_armor: true,
        hud_ammo: true,
        hud_ddrace: false,
        no_weak_hook_and_bounce: false,
        no_skin_change_for_frozen: false,
        ddrace_team: false,
        predict_events: vanilla,
        min_team_size: 0,
        max_team_size: 0,
        num_ddrace_teams: 65, // `TEAM_SUPER + 1`, fallback for ddrace64 servers
        old_laser: false,
    };

    if version >= 0 {
        info.time_score = f(GAMEINFOFLAG_TIMESCORE);
    }
    if version >= 2 {
        info.flag_starts_race = f(GAMEINFOFLAG_FLAG_STARTS_RACE);
        info.unlimited_ammo = f(GAMEINFOFLAG_UNLIMITED_AMMO);
        info.ddrace_record_message = f(GAMEINFOFLAG_DDRACE_RECORD_MESSAGE);
        info.race_record_message = f(GAMEINFOFLAG_RACE_RECORD_MESSAGE);
        info.allow_eye_wheel = f(GAMEINFOFLAG_ALLOW_EYE_WHEEL);
        info.allow_hook_coll = f(GAMEINFOFLAG_ALLOW_HOOK_COLL);
        info.allow_zoom = f(GAMEINFOFLAG_ALLOW_ZOOM);
        info.bug_ddrace_ghost = f(GAMEINFOFLAG_BUG_DDRACE_GHOST);
        info.bug_ddrace_input = f(GAMEINFOFLAG_BUG_DDRACE_INPUT);
        info.bug_fng_laser_range = f(GAMEINFOFLAG_BUG_FNG_LASER_RANGE);
        info.bug_vanilla_bounce = f(GAMEINFOFLAG_BUG_VANILLA_BOUNCE);
        info.predict_fng = f(GAMEINFOFLAG_PREDICT_FNG);
        info.predict_ddrace = f(GAMEINFOFLAG_PREDICT_DDRACE);
        info.predict_ddrace_tiles = f(GAMEINFOFLAG_PREDICT_DDRACE_TILES);
        info.predict_vanilla = f(GAMEINFOFLAG_PREDICT_VANILLA);
        info.entities_ddnet = f(GAMEINFOFLAG_ENTITIES_DDNET);
        info.entities_ddrace = f(GAMEINFOFLAG_ENTITIES_DDRACE);
        info.entities_race = f(GAMEINFOFLAG_ENTITIES_RACE);
        info.entities_fng = f(GAMEINFOFLAG_ENTITIES_FNG);
        info.entities_vanilla = f(GAMEINFOFLAG_ENTITIES_VANILLA);
    }
    if version >= 3 {
        info.race = f(GAMEINFOFLAG_RACE);
        info.dont_mask_entities = f(GAMEINFOFLAG_DONT_MASK_ENTITIES);
    }
    if version >= 4 {
        info.entities_bw = f(GAMEINFOFLAG_ENTITIES_BW);
    }
    if version >= 5 {
        info.allow_x_skins = f2(GAMEINFOFLAG2_ALLOW_X_SKINS);
    }
    if version >= 6 {
        info.entities_fddrace = f2(GAMEINFOFLAG2_ENTITIES_FDDRACE);
    }
    if version >= 7 {
        info.hud_health_armor = f2(GAMEINFOFLAG2_HUD_HEALTH_ARMOR);
        info.hud_ammo = f2(GAMEINFOFLAG2_HUD_AMMO);
        info.hud_ddrace = f2(GAMEINFOFLAG2_HUD_DDRACE);
    }
    if version >= 8 {
        info.no_weak_hook_and_bounce = f2(GAMEINFOFLAG2_NO_WEAK_HOOK);
    }
    if version >= 9 {
        info.no_skin_change_for_frozen = f2(GAMEINFOFLAG2_NO_SKIN_CHANGE_FOR_FROZEN);
    }
    if version >= 10 {
        info.ddrace_team = f2(GAMEINFOFLAG2_DDRACE_TEAM);
    }
    if version >= 11 {
        info.predict_events = f2(GAMEINFOFLAG2_PREDICT_EVENTS);
    }
    if version >= 12 {
        let ex = info_ex.expect("version >= 12 has an object");
        info.min_team_size = ex.min_team_size;
        info.max_team_size = ex.max_team_size;
        // Servers from before this field was added send 0, and this client
        // cannot represent more teams than it was compiled with.
        let n = ex.num_dd_race_teams;
        info.num_ddrace_teams = if n > TEAM_FLOCK + 1 && n <= NUM_DDRACE_TEAMS {
            n
        } else {
            NUM_DDRACE_TEAMS
        };
        info.old_laser = f2(GAMEINFOFLAG2_OLD_LASER);
    }

    info
}

/// `GetScoreComparator(TimeScore, ReceivedMillisecondFinishTimes, Race7)`:
/// `(a1, a2, b1, b2) -> bool` ("1 before 2").
pub fn score_comparator(
    time_score: bool,
    received_ms_finish_times: bool,
    race7: bool,
) -> fn(i32, i32, i32, i32) -> bool {
    // 0.7 race score
    if race7 {
        return |t1, t2, _, _| {
            let t1 = if t1 == renet_protocol::system7::finish_time::NOT_FINISHED {
                i32::MAX
            } else {
                t1
            };
            let t2 = if t2 == renet_protocol::system7::finish_time::NOT_FINISHED {
                i32::MAX
            } else {
                t2
            };
            t1 < t2
        };
    }

    // normal scores (like points), biggest score is highest in scoreboard
    if !time_score {
        return |s1, s2, _, _| s1 > s2;
    }

    // 'classical' times, times are send negative, so biggest value has
    // shortest time
    if !received_ms_finish_times {
        return |t1, t2, _, _| {
            let t1 = if t1 == finish_time::NOT_FINISHED_TIMESCORE {
                i32::MIN
            } else {
                t1
            };
            let t2 = if t2 == finish_time::NOT_FINISHED_TIMESCORE {
                i32::MIN
            } else {
                t2
            };
            t1 > t2
        };
    }

    // long precise times, smallest value first, subsorting by milliseconds
    |s1, s2, m1, m2| {
        let s1 = if s1 == finish_time::NOT_FINISHED_MILLIS {
            i32::MAX
        } else {
            s1
        };
        let s2 = if s2 == finish_time::NOT_FINISHED_MILLIS {
            i32::MAX
        } else {
            s2
        };
        if s1 == s2 {
            return m1 < m2;
        }
        s1 < s2
    }
}

/// `std::stable_sort` with a strict weak "less" predicate.
fn stable_sort_by_less<T>(v: &mut [T], less: impl Fn(&T, &T) -> bool) {
    v.sort_by(|a, b| {
        if less(a, b) {
            std::cmp::Ordering::Less
        } else if less(b, a) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
}

/// `InvalidateSnapshot()`.
pub fn invalidate_snapshot(ctx: &mut Ctx<'_>) {
    // clear all pointers
    ctx.gs.snap = SnapState::default();
    snap_collect_entities(ctx);
}

/// `SnapCollectEntities()`.
pub fn snap_collect_entities(ctx: &mut Ctx<'_>) {
    let num = ctx.client.snap_num_items(SNAP_CURRENT);
    let mut item_data: Vec<SnapEntity> = Vec::new();
    let mut item_ex: Vec<SnapEntity> = Vec::new();

    for index in 0..num {
        let item = ctx.client.snap_get_item(SNAP_CURRENT, index);
        if item.type_ == NETOBJTYPE_ENTITYEX {
            item_ex.push(SnapEntity {
                type_: item.type_,
                id: item.id,
                data: item.data.to_vec(),
                data_ex: None,
            });
        } else if item.type_ == NETOBJTYPE_PICKUP
            || item.type_ == NETOBJTYPE_DDNETPICKUP
            || item.type_ == NETOBJTYPE_LASER
            || item.type_ == NETOBJTYPE_DDNETLASER
            || item.type_ == NETOBJTYPE_PROJECTILE
            || item.type_ == NETOBJTYPE_DDRACEPROJECTILE
            || item.type_ == NETOBJTYPE_DDNETPROJECTILE
        {
            item_data.push(SnapEntity {
                type_: item.type_,
                id: item.id,
                data: item.data.to_vec(),
                data_ex: None,
            });
        }
    }
    ctx.gs.snap_entities = merge_snap_entities(item_data, item_ex);
}

/// The sort and merge of `SnapCollectEntities`. `std::sort` is not stable;
/// libstdc++'s introsort keeps equal ids in insertion order for the small
/// inputs where it uses insertion sort (fewer than 17 elements) and may
/// not otherwise. Item ids of one type are unique in a snapshot, so only
/// entities of different types with the same id can tie.
pub fn merge_snap_entities(
    mut item_data: Vec<SnapEntity>,
    mut item_ex: Vec<SnapEntity>,
) -> Vec<SnapEntity> {
    crate::stdsort::std_sort_by(&mut item_data, |l, r| l.id < r.id);
    crate::stdsort::std_sort_by(&mut item_ex, |l, r| l.id < r.id);

    // merge extended items with items they belong to
    let mut out = Vec::with_capacity(item_data.len());
    let mut index_ex = 0;
    for mut ent in item_data {
        while index_ex < item_ex.len() && item_ex[index_ex].id < ent.id {
            index_ex += 1;
        }
        if index_ex < item_ex.len() && item_ex[index_ex].id == ent.id {
            ent.data_ex = Some(read_obj(&item_ex[index_ex].data));
        }
        out.push(ent);
    }
    out
}

/// `ProcessEvents()`.
fn predicted_event_without_extra_info(event_id: i32, pos: Vec2, tick: i32) -> PredictedEvent {
    PredictedEvent::new(event_id, pos, -1, tick, -1)
}

fn process_events(ctx: &mut Ctx<'_>) {
    if ctx.gs.suppress_events {
        return;
    }
    let tick = ctx.client.game_tick(ctx.dummy());
    let num = ctx.client.snap_num_items(SNAP_CURRENT);
    for index in 0..num {
        let item = ctx.client.snap_get_item(SNAP_CURRENT, index);
        let ty = item.type_;
        let data = item.data.to_vec();

        // TODO: We don't have enough info about us, others, to know a
        // correct alpha or volume value.
        let alpha = 1.0f32;
        let volume = 1.0f32;

        if ty == NETEVENTTYPE_DAMAGEIND {
            let ev: NetEventDamageInd = read_obj(&data);
            let pos = Vec2::new(ev.common.x as f32, ev.common.y as f32);
            if !ctx
                .gs
                .predicted_world
                .check_predicted_event_handled(&PredictedEvent::new(ty, pos, -1, tick, ev.angle))
            {
                let dir = direction(ev.angle as f32 / 256.0);
                crate::with_slot!(ctx, effects, |e, cx| e
                    .damage_indicator(cx, pos, dir, alpha));
            }
        } else if ty == NETEVENTTYPE_EXPLOSION {
            let ev: NetEventExplosion = read_obj(&data);
            let pos = Vec2::new(ev.common.x as f32, ev.common.y as f32);
            if !ctx
                .gs
                .predicted_world
                .check_predicted_event_handled(&predicted_event_without_extra_info(ty, pos, tick))
            {
                crate::with_slot!(ctx, effects, |e, cx| e.explosion(cx, pos, alpha));
            }
        } else if ty == NETEVENTTYPE_HAMMERHIT {
            let ev: NetEventHammerHit = read_obj(&data);
            let pos = Vec2::new(ev.common.x as f32, ev.common.y as f32);
            if !ctx
                .gs
                .predicted_world
                .check_predicted_event_handled(&predicted_event_without_extra_info(ty, pos, tick))
            {
                crate::with_slot!(ctx, effects, |e, cx| e.hammer_hit(cx, pos, alpha, volume));
            }
        } else if ty == NETEVENTTYPE_BIRTHDAY {
            let ev: NetEventBirthday = read_obj(&data);
            let pos = Vec2::new(ev.common.x as f32, ev.common.y as f32);
            crate::with_slot!(ctx, effects, |e, cx| e.confetti(cx, pos, alpha));
        } else if ty == NETEVENTTYPE_FINISH {
            let ev: NetEventFinish = read_obj(&data);
            let pos = Vec2::new(ev.common.x as f32, ev.common.y as f32);
            crate::with_slot!(ctx, effects, |e, cx| e.confetti(cx, pos, alpha));
        } else if ty == NETEVENTTYPE_SPAWN {
            let ev: NetEventSpawn = read_obj(&data);
            let pos = Vec2::new(ev.common.x as f32, ev.common.y as f32);
            crate::with_slot!(ctx, effects, |e, cx| e.player_spawn(cx, pos, alpha, volume));
        } else if ty == NETEVENTTYPE_DEATH {
            let ev: NetEventDeath = read_obj(&data);
            let pos = Vec2::new(ev.common.x as f32, ev.common.y as f32);
            let d = ctx.dummy();
            if ev.client_id >= 0 && ev.client_id == ctx.gs.local_ids[d] {
                ctx.gs.local_death_seq[d] = ctx.gs.local_death_seq[d].wrapping_add(1);
            }
            crate::with_slot!(ctx, effects, |e, cx| e.player_death(
                cx,
                pos,
                ev.client_id,
                alpha
            ));
        } else if ty == NETEVENTTYPE_SOUNDWORLD {
            let ev: NetEventSoundWorld = read_obj(&data);
            let pos = Vec2::new(ev.common.x as f32, ev.common.y as f32);
            let cfg = ctx.client.config();
            let pred_handled = ctx
                .gs
                .predicted_world
                .check_predicted_event_handled(&PredictedEvent::new(ty, pos, -1, tick, ev.sound_id));
            if !pred_handled && ev.sound_id == renet_protocol::game::SOUND_PLAYER_JUMP {
                ctx.gs
                    .shockwaves
                    .emit_jump(pos + Vec2::new(0.0, 14.0), false, &ctx.gs.extented);
            }
            if cfg.snd_game == 0 {
                continue;
            }
            if ctx.gs.game_info.race_sounds
                && ((ev.sound_id == SOUND_GUN_FIRE && cfg.snd_gun == 0)
                    || (ev.sound_id == SOUND_PLAYER_PAIN_LONG && cfg.snd_long_pain == 0))
            {
                continue;
            }
            if !pred_handled {
                let mut s = ctx.comps.sounds.take().expect("sounds busy");
                s.play_at(
                    ctx,
                    renet_sound::components::CHN_WORLD,
                    ev.sound_id,
                    1.0,
                    pos,
                );
                ctx.comps.sounds = Some(s);
            }
        } else if ty == NETEVENTTYPE_MAPSOUNDWORLD {
            let ev: NetEventMapSoundWorld = read_obj(&data);
            let pos = Vec2::new(ev.common.x as f32, ev.common.y as f32);
            let mut ms = ctx.comps.map_sounds.take().expect("mapsounds busy");
            ms.play_at(ctx, renet_sound::components::CHN_WORLD, ev.sound_id, pos);
            ctx.comps.map_sounds = Some(ms);
        }
    }
}

/// `Evolve(pCharacter, Tick)` of `OnNewSnapshot`: ticks the snapped
/// character forward to `tick` in a temporary world.
pub fn evolve(
    collision: &renet_map::collision::Collision,
    sv_team: i32,
    ch: &mut NetObjCharacter,
    tick: i32,
) {
    let mut temp_world = CoreWorld::default();
    let mut temp_core = CharacterCore::default();
    let temp_teams = TeamsCore::new(sv_team);
    temp_core.init();
    temp_core.read(&ch.character_core, Some(&mut temp_world.characters));
    temp_core.active_weapon = ch.weapon;

    while ch.character_core.tick < tick {
        ch.character_core.tick += 1;
        let mut env = CoreEnv {
            collision,
            teams: Some(&temp_teams),
            world: Some((&mut temp_world.core, &mut temp_world.characters)),
            anti_ping: None,
        };
        temp_core.tick(&mut env, false, true);
        temp_core.move_(&mut env);
        temp_core.quantize();
    }

    temp_core.write(&mut ch.character_core);
}

/// The snapshot-dependent callbacks of the item loop (`OnGameOver`,
/// `OnStartGame`, `OnStartRound`, `OnFlagGrab`), run after the loop (they
/// change nothing the loop reads).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapEvent {
    GameOver,
    StartGame,
    StartRound,
    FlagGrab(i32),
    PlayerDeath,
}

/// What the item loop of `OnNewSnapshot` reads from the engine.
#[derive(Clone, Debug)]
pub struct SnapEnv {
    pub game_tick: i32,
    pub prev_game_tick: i32,
    pub game_tick_speed: i32,
    pub sixup: bool,
    pub sv_team: i32,
    pub cl_dummy: usize,
}

/// A snapshot item: type, id, data.
pub type Item<'a> = (i32, i32, &'a [i32]);

/// The item loop of `OnNewSnapshot`: gathers every item of the current
/// snapshot into `m_Snap` and the client data. `prev` finds an item of the
/// previous snapshot (`SnapFindItem(SNAP_PREV, ...)`). Returns the game
/// info object (data) and the callbacks to run.
pub fn process_snapshot_items<'a>(
    gs: &mut GameState,
    env: &SnapEnv,
    items: impl Iterator<Item = Item<'a>>,
    prev: &dyn Fn(i32, i32) -> Option<Vec<i32>>,
    events: &mut Vec<SnapEvent>,
) -> (bool, bool, bool) {
    let mut found_game_info_ex = false;
    let mut got_switch_state_team = false;
    let mut has_unset_ddnet_finish_times = false;
    let mut has_true_millisecond_finish_times = false;
    gs.switch_state_team[env.cl_dummy] = -1;

    for c in &mut gs.clients {
        c.spec_char_present = false;
    }

    gs.snap.team_size = [0; 2];

    for (ty, id, data) in items {
        if ty == NETOBJTYPE_CLIENTINFO {
            let info: NetObjClientInfo = read_obj(data);
            let client_id = id;
            if client_id < MAX_CLIENTS {
                let c = &mut gs.clients[client_id as usize];

                match ints_to_string(&info.name, MAX_NAME_LENGTH) {
                    Some(n) => c.name = n,
                    None => c.name = "nameless tee".to_owned(),
                }
                c.clan = ints_to_string(&info.clan, MAX_CLAN_LENGTH).unwrap_or_default();
                c.country = info.country;
                if !(country_code::MINIMUM..=country_code::MAXIMUM).contains(&c.country) {
                    c.country = country_code::DEFAULT;
                }

                c.skin_name = ints_to_string(&info.skin, MAX_SKIN_LENGTH).unwrap_or_default();
                if !crate::components::skins::is_valid_name(&c.skin_name)
                    || (!gs.game_info.allow_x_skins
                        && crate::components::skins::is_special_skin(&c.skin_name))
                {
                    c.skin_name = "default".to_owned();
                }

                c.use_custom_color = info.use_custom_color;
                c.color_body = info.color_body;
                c.color_feet = info.color_feet;
            }
        } else if ty == NETOBJTYPE_PLAYERINFO {
            let info: NetObjPlayerInfo = read_obj(data);
            if info.client_id < MAX_CLIENTS && info.client_id == id {
                let cid = info.client_id as usize;
                gs.clients[cid].team = info.team;
                gs.clients[cid].active = true;
                gs.snap.player_infos[cid] = Some(info);
                gs.snap.prev_player_infos[cid] = prev(ty, info.client_id).map(|d| read_obj(&d));
                gs.snap.num_players += 1;

                if info.local != 0 {
                    gs.snap.local_client_id = info.client_id;
                    gs.snap.local_info = Some(info);

                    if info.team == TEAM_SPECTATORS {
                        gs.snap.spec_info.active = true;
                    }
                }

                gs.snap.highest_client_id = gs.snap.highest_client_id.max(info.client_id);

                // calculate team-balance
                if info.team != TEAM_SPECTATORS {
                    gs.snap.team_size[info.team as usize] += 1;
                    if !gs.stats[cid].is_active() {
                        gs.stats[cid].join_game(env.game_tick);
                    }
                } else if gs.stats[cid].is_active() {
                    gs.stats[cid].join_spec(env.game_tick);
                }
            }
        } else if ty == NETOBJTYPE_DDNETPLAYER {
            gs.received_ddnet_player = true;
            let info: NetObjDDNetPlayer = read_obj(data);
            if id < MAX_CLIENTS {
                let c = &mut gs.clients[id as usize];
                c.auth_level = info.auth_level;
                c.afk = info.flags & EXPLAYERFLAG_AFK != 0;
                c.paused = info.flags & EXPLAYERFLAG_PAUSED != 0;
                c.spec = info.flags & EXPLAYERFLAG_SPEC != 0;
                c.finish_time_seconds = info.finish_time_seconds;
                c.finish_time_millis = info.finish_time_millis;

                if c.finish_time_seconds == finish_time::UNSET {
                    has_unset_ddnet_finish_times = true;
                }
                // Sub-second precision is only rendered for times under an
                // hour in the scoreboard
                else if c.finish_time_seconds < 60 * 60 && c.finish_time_millis % 10 != 0 {
                    has_true_millisecond_finish_times = true;
                }

                if id == gs.snap.local_client_id && (c.paused || c.spec) {
                    gs.snap.spec_info.active = true;
                }
            }
        } else if ty == NETOBJTYPE_CHARACTER {
            if id < MAX_CLIENTS {
                let i = id as usize;
                let old = prev(NETOBJTYPE_CHARACTER, id);
                gs.snap.characters[i].cur = read_obj(data);
                if let Some(old) = old {
                    gs.snap.characters[i].active = true;
                    gs.snap.characters[i].prev = read_obj(&old);

                    // limit evolving to 3 seconds
                    let evolve_prev = env
                        .prev_game_tick
                        .wrapping_sub(gs.snap.characters[i].prev.character_core.tick)
                        <= 3 * env.game_tick_speed;
                    let evolve_cur = env
                        .game_tick
                        .wrapping_sub(gs.snap.characters[i].cur.character_core.tick)
                        <= 3 * env.game_tick_speed;

                    // reuse the result from the previous evolve if the
                    // snapped character didn't change since the previous
                    // snapshot
                    if evolve_cur && gs.clients[i].evolved.character_core.tick == env.prev_game_tick
                    {
                        if gs.snap.characters[i].prev == gs.clients[i].snapped {
                            gs.snap.characters[i].prev = gs.clients[i].evolved;
                        }
                        if gs.snap.characters[i].cur == gs.clients[i].snapped {
                            gs.snap.characters[i].cur = gs.clients[i].evolved;
                        }
                    }

                    if evolve_prev && gs.snap.characters[i].prev.character_core.tick != 0 {
                        evolve(
                            &gs.collision,
                            env.sv_team,
                            &mut gs.snap.characters[i].prev,
                            env.prev_game_tick,
                        );
                    }
                    if evolve_cur && gs.snap.characters[i].cur.character_core.tick != 0 {
                        evolve(
                            &gs.collision,
                            env.sv_team,
                            &mut gs.snap.characters[i].cur,
                            env.game_tick,
                        );
                    }

                    gs.clients[i].snapped = read_obj(data);
                    gs.clients[i].evolved = gs.snap.characters[i].cur;
                } else {
                    gs.clients[i].evolved.character_core.tick = -1;
                }
            }
        } else if ty == NETOBJTYPE_DDNETCHARACTER {
            let cd: NetObjDDNetCharacter = read_obj(data);
            if id < MAX_CLIENTS {
                let i = id as usize;
                let ch = &mut gs.snap.characters[i];
                ch.extended_data = cd;
                ch.prev_extended_data = prev(NETOBJTYPE_DDNETCHARACTER, id).map(|d| read_obj(&d));
                ch.has_extended_data = true;
                ch.has_extended_display_info = false;
                if cd.jumped_total != -1 {
                    ch.has_extended_display_info = true;
                }
                let c = &mut gs.clients[i];
                let fl = |f: i32| cd.flags & f != 0;
                // Collision
                c.solo = fl(CHARACTERFLAG_SOLO);
                c.jetpack = fl(CHARACTERFLAG_JETPACK);
                c.collision_disabled = fl(CHARACTERFLAG_COLLISION_DISABLED);
                c.hammer_hit_disabled = fl(CHARACTERFLAG_HAMMER_HIT_DISABLED);
                c.grenade_hit_disabled = fl(CHARACTERFLAG_GRENADE_HIT_DISABLED);
                c.laser_hit_disabled = fl(CHARACTERFLAG_LASER_HIT_DISABLED);
                c.shotgun_hit_disabled = fl(CHARACTERFLAG_SHOTGUN_HIT_DISABLED);
                c.hook_hit_disabled = fl(CHARACTERFLAG_HOOK_HIT_DISABLED);
                c.super_ = fl(CHARACTERFLAG_SUPER);
                c.invincible = fl(CHARACTERFLAG_INVINCIBLE);

                // Endless
                c.endless_hook = fl(CHARACTERFLAG_ENDLESS_HOOK);
                c.endless_jump = fl(CHARACTERFLAG_ENDLESS_JUMP);

                // Freeze
                c.freeze_end = cd.freeze_end;
                c.deep_frozen = cd.freeze_end == -1;
                c.live_frozen = fl(CHARACTERFLAG_MOVEMENTS_DISABLED);

                // Telegun
                c.has_telegun_grenade = fl(CHARACTERFLAG_TELEGUN_GRENADE);
                c.has_telegun_gun = fl(CHARACTERFLAG_TELEGUN_GUN);
                c.has_telegun_laser = fl(CHARACTERFLAG_TELEGUN_LASER);

                c.predicted.read_ddnet(&cd);

                let solo = c.solo;
                gs.teams.set_solo(id, solo);
            }
        } else if ty == NETOBJTYPE_SPECCHAR {
            let sc: NetObjSpecChar = read_obj(data);
            if id < MAX_CLIENTS {
                let c = &mut gs.clients[id as usize];
                c.spec_char_present = true;
                c.spec_char.x = sc.x as f32;
                c.spec_char.y = sc.y as f32;
            }
        } else if ty == NETOBJTYPE_SPECTATORINFO {
            let si: NetObjSpectatorInfo = read_obj(data);
            gs.snap.spectator_info = Some(si);
            gs.snap.prev_spectator_info = prev(NETOBJTYPE_SPECTATORINFO, id).map(|d| read_obj(&d));

            // needed for 0.7 survival to auto spec players when dead
            if env.sixup {
                gs.snap.spec_info.active = true;
            }
            gs.snap.spec_info.spectator_id = si.spectator_id;
        } else if ty == NETOBJTYPE_DDNETSPECTATORINFO {
            let si: NetObjDDNetSpectatorInfo = read_obj(data);
            gs.snap.spec_info.has_camera_info = si.has_camera_info != 0;
            gs.snap.spec_info.zoom = si.zoom as f32 / 1000.0;
            gs.snap.spec_info.deadzone = si.deadzone;
            gs.snap.spec_info.follow_factor = si.follow_factor;
        } else if ty == NETOBJTYPE_SPECTATORCOUNT {
            gs.snap.spectator_count = Some(read_obj(data));
        } else if ty == NETOBJTYPE_GAMEINFO {
            let gi: NetObjGameInfo = read_obj(data);
            gs.snap.game_info_obj = Some(gi);
            let current_tick_game_over = gi.game_state_flags & GAMESTATEFLAG_GAMEOVER != 0;
            let current_tick_game_paused = gi.game_state_flags & GAMESTATEFLAG_PAUSED != 0;
            if !gs.game_over && current_tick_game_over {
                events.push(SnapEvent::GameOver);
            } else if gs.game_over && !current_tick_game_over {
                events.push(SnapEvent::StartGame);
            }
            // Handle case that a new round is started (RoundStartTick
            // changed); new round is usually started after `restart` on
            // server
            if gi.round_start_tick != gs.last_round_start_tick
                && !(current_tick_game_over || current_tick_game_paused || gs.game_paused)
            {
                events.push(SnapEvent::StartRound);
            }
            gs.last_round_start_tick = gi.round_start_tick;
            gs.game_over = current_tick_game_over;
            gs.game_paused = current_tick_game_paused;
        } else if ty == NETOBJTYPE_GAMEINFOEX {
            if found_game_info_ex {
                continue;
            }
            found_game_info_ex = true;
            let ex: NetObjGameInfoEx = read_obj(data);
            gs.game_info = get_game_info(Some(&ex), (data.len() * 4) as i32, &gs.server_game_type);
        } else if ty == NETOBJTYPE_GAMEDATA {
            let gd: NetObjGameData = read_obj(data);
            gs.snap.game_data_obj = Some(gd);
            gs.snap.prev_game_data_obj = prev(ty, id).map(|d| read_obj(&d));
            if gd.flag_carrier_red == FLAG_TAKEN {
                if gs.flag_drop_tick[TEAM_RED as usize] == 0 {
                    gs.flag_drop_tick[TEAM_RED as usize] = env.game_tick;
                }
            } else {
                gs.flag_drop_tick[TEAM_RED as usize] = 0;
            }
            if gd.flag_carrier_blue == FLAG_TAKEN {
                if gs.flag_drop_tick[TEAM_BLUE as usize] == 0 {
                    gs.flag_drop_tick[TEAM_BLUE as usize] = env.game_tick;
                }
            } else {
                gs.flag_drop_tick[TEAM_BLUE as usize] = 0;
            }
            if gs.last_flag_carrier_red == FLAG_ATSTAND && gd.flag_carrier_red >= 0 {
                on_flag_grab(gs, TEAM_RED);
            } else if gs.last_flag_carrier_blue == FLAG_ATSTAND && gd.flag_carrier_blue >= 0 {
                on_flag_grab(gs, TEAM_BLUE);
            }

            gs.last_flag_carrier_red = gd.flag_carrier_red;
            gs.last_flag_carrier_blue = gd.flag_carrier_blue;
        } else if ty == NETOBJTYPE_FLAG {
            let Some(prev_flag) = prev(ty, id) else {
                continue;
            };
            gs.snap.flags.push(read_obj(data));
            gs.snap.prev_flags.push(read_obj(&prev_flag));
        } else if ty == NETOBJTYPE_SWITCHSTATE {
            if (data.len() * 4) < 36 {
                continue;
            }
            let ss: NetObjSwitchState = read_obj(data);
            let team = id.clamp(TEAM_FLOCK, NUM_DDRACE_TEAMS - 1) as usize;

            let highest = ss
                .highest_switch_number
                .max(gs.collision.highest_switch_number)
                .clamp(0, 255);
            let switchers_len = gs.game_world.core.switchers.len() as i32;
            if highest != 0.max(switchers_len - 1) {
                gs.game_world.core.init_switchers(highest);
                gs.collision.highest_switch_number = highest;
            }

            let switchers = &mut gs.game_world.core.switchers;
            for (j, s) in switchers.iter_mut().enumerate() {
                s.status[team] = (ss.status[j / 32] >> (j % 32)) & 1 != 0;
            }

            if data.len() * 4 >= 68 {
                // update the endtick of up to four timed switchers
                for j in 0..ss.end_ticks.len() {
                    let switch_number = ss.switch_numbers[j];
                    let end_tick = ss.end_ticks[j];
                    if end_tick > 0
                        && switch_number >= 0
                        && (switch_number as usize) < switchers.len()
                    {
                        switchers[switch_number as usize].end_tick[team] = end_tick;
                    }
                }
            }

            // update switch types
            for s in switchers.iter_mut() {
                if s.status[team] {
                    s.type_[team] = if s.end_tick[team] != 0 {
                        TILE_SWITCHTIMEDOPEN
                    } else {
                        TILE_SWITCHOPEN
                    };
                } else {
                    s.type_[team] = if s.end_tick[team] != 0 {
                        TILE_SWITCHTIMEDCLOSE
                    } else {
                        TILE_SWITCHCLOSE
                    };
                }
            }

            if !got_switch_state_team {
                gs.switch_state_team[env.cl_dummy] = team as i32;
            } else {
                gs.switch_state_team[env.cl_dummy] = -1;
            }
            got_switch_state_team = true;
        } else if ty == NETOBJTYPE_MAPBESTTIME {
            let mbt: NetObjMapBestTime = read_obj(data);
            gs.map_best_time_seconds = mbt.map_best_time_seconds;
            gs.map_best_time_millis = mbt.map_best_time_millis;
        }
    }

    (
        found_game_info_ex,
        has_unset_ddnet_finish_times,
        has_true_millisecond_finish_times,
    )
}

/// `OnFlagGrab(TeamId)`.
fn on_flag_grab(gs: &mut GameState, team_id: i32) {
    let gd = gs.snap.game_data_obj.expect("game data");
    let carrier = if team_id == TEAM_RED {
        gd.flag_carrier_red
    } else {
        gd.flag_carrier_blue
    };
    gs.stats[carrier as usize].flag_grabs += 1;
}

/// `IntsToStr(pInts, NumInts, pStr, StrSize)`: `None` when the result is
/// invalid (the caller then keeps an empty or default string).
fn ints_to_string(ints: &[i32], size: i32) -> Option<String> {
    let bytes = renet_map::mapitems::ints_to_str(ints)?;
    let s = String::from_utf8_lossy(&bytes).into_owned();
    Some(str_copy(&s, size as usize))
}

/// `MAX_NAME_LENGTH`, `MAX_CLAN_LENGTH`, `MAX_SKIN_LENGTH` (`protocol.h`).
pub const MAX_NAME_LENGTH: i32 = 16;
pub const MAX_CLAN_LENGTH: i32 = 12;
pub const MAX_SKIN_LENGTH: i32 = 24;

/// The part of `OnNewSnapshot` after the item loop that sorts the players
/// (by name, score, team) and updates friends, foes and the finish time
/// flags.
pub fn finish_snapshot_state(
    gs: &mut GameState,
    has_unset_ddnet_finish_times: bool,
    has_true_millisecond_finish_times: bool,
    sixup: bool,
    is_friend: &dyn Fn(&str, &str) -> bool,
    is_foe: &dyn Fn(&str, &str) -> bool,
) {
    for i in 0..MAX {
        let not_self = !(i as i32 == gs.snap.local_client_id || gs.snap.player_infos[i].is_none());
        // update friend state
        gs.clients[i].friend = not_self && is_friend(&gs.clients[i].name, &gs.clients[i].clan);
        // update foe state
        gs.clients[i].foe = not_self && is_foe(&gs.clients[i].name, &gs.clients[i].clan);
        if !gs.snap.characters[i].active {
            gs.clients[i].latest_pre_input = None;
            gs.clients[i].last_unfrozen_weapon = -1;
        } else if gs.clients[i].freeze_end == 0 && !gs.clients[i].deep_frozen {
            let w = gs.snap.characters[i].cur.weapon;
            if w != WEAPON_NINJA {
                gs.clients[i].last_unfrozen_weapon = w;
            }
        }
    }

    // check if we received all finish times
    gs.received_ddnet_player_finish_times =
        gs.received_ddnet_player && !has_unset_ddnet_finish_times;
    gs.received_ddnet_player_finish_times_millis =
        gs.received_ddnet_player && has_true_millisecond_finish_times;

    // sort player infos by name
    gs.snap.info_by_name = gs.snap.player_infos;
    {
        let clients = &gs.clients;
        stable_sort_by_less(&mut gs.snap.info_by_name, |p1, p2| {
            let Some(p2) = p2 else { return p1.is_some() };
            let Some(p1) = p1 else { return false };
            str_comp_nocase(
                &clients[p1.client_id as usize].name,
                &clients[p2.client_id as usize].name,
            ) == std::cmp::Ordering::Less
        });
    }

    let time_score = gs.game_info.time_score;
    let race7 = sixup
        && gs
            .snap
            .game_info_obj
            .is_some_and(|g| g.game_flags & renet_protocol::game7::GAMEFLAG_RACE != 0);

    // sort player infos by score
    gs.snap.info_by_score = gs.snap.info_by_name;
    let cmp = score_comparator(time_score, gs.received_ddnet_player_finish_times, race7);
    {
        let clients = &gs.clients;
        let received = gs.received_ddnet_player_finish_times;
        stable_sort_by_less(&mut gs.snap.info_by_score, |p1, p2| {
            let Some(p2) = p2 else { return p1.is_some() };
            let Some(p1) = p1 else { return false };
            if received {
                let c1 = &clients[p1.client_id as usize];
                let c2 = &clients[p2.client_id as usize];
                return cmp(
                    c1.finish_time_seconds,
                    c2.finish_time_seconds,
                    c1.finish_time_millis,
                    c2.finish_time_millis,
                );
            }
            cmp(p1.score, p2.score, 0, 0)
        });
    }

    // sort player infos by DDRace Team (and score between)
    let mut index = 0;
    for team in TEAM_FLOCK..NUM_DDRACE_TEAMS {
        for i in 0..MAX {
            if index >= MAX {
                break;
            }
            if let Some(p) = gs.snap.info_by_score[i]
                && gs.teams.team(p.client_id) == team
            {
                gs.snap.info_by_dd_team_score[index] = Some(p);
                index += 1;
            }
        }
    }

    // sort player infos by DDRace Team (and name between)
    index = 0;
    for team in TEAM_FLOCK..NUM_DDRACE_TEAMS {
        for i in 0..MAX {
            if index >= MAX {
                break;
            }
            if let Some(p) = gs.snap.info_by_name[i]
                && gs.teams.team(p.client_id) == team
            {
                gs.snap.info_by_dd_team_name[index] = Some(p);
                index += 1;
            }
        }
    }
}

/// The server mode detection of `OnNewSnapshot`.
pub fn detect_server_mode(gs: &mut GameState, game_type: &str, dummy: usize) {
    if !game_type.starts_with('0') {
        // Vanilla servers send laser_bounce_num 1, DDNet has
        // laser_bounce_num 1000 since ~2014
        let mut vanilla = renet_game::TuningParams::default();
        vanilla.laser_bounce_num.set(1.0);
        if game_type != "DM" && game_type != "TDM" && game_type != "CTF" {
            gs.server_mode = SERVERMODE_MOD;
        } else if vanilla.network_array()[..33] == gs.tuning[dummy].network_array()[..33] {
            gs.server_mode = SERVERMODE_PURE;
        } else {
            gs.server_mode = SERVERMODE_PUREMOD;
        }
    }
}

/// `OnNewSnapshot(DummySwapped)`.
pub fn on_new_snapshot(ctx: &mut Ctx<'_>, dummy_swapped: bool) {
    invalidate_snapshot(ctx);

    ctx.gs.new_tick = true;

    process_events(ctx);

    let d = ctx.dummy();
    if ctx.config().dbg_stress != 0 && ctx.client.game_tick(d) % 100 == 0 {
        let rand = crate::rand::rand;
        let len = (rand() % 63) as usize;
        let message: String = (0..len)
            .map(|_| (b'a' + (rand() % 25) as u8) as char)
            .collect();
        let team = rand() & 1;
        crate::with_slot!(ctx, chat, |c, cx| c.send_chat(cx, team, &message));
    }

    ctx.gs.server_game_type = ctx.client.server_info().game_type.clone();

    let env = SnapEnv {
        game_tick: ctx.client.game_tick(d),
        prev_game_tick: ctx.client.prev_game_tick(d),
        game_tick_speed: ctx.client.game_tick_speed(),
        sixup: ctx.client.is_sixup(),
        sv_team: ctx.config().sv_team,
        cl_dummy: d,
    };
    let mut events = Vec::new();
    let (found_game_info_ex, has_unset, has_true_ms) = {
        let client = &*ctx.client;
        let num = client.snap_num_items(SNAP_CURRENT);
        let items = (0..num).map(|i| {
            let it = client.snap_get_item(SNAP_CURRENT, i);
            (it.type_, it.id, it.data)
        });
        let prev = |ty: i32, id: i32| {
            client
                .snap_find_item(SNAP_PREV, ty, id)
                .map(<[i32]>::to_vec)
        };
        process_snapshot_items(ctx.gs, &env, items, &prev, &mut events)
    };

    if !found_game_info_ex {
        ctx.gs.game_info = get_game_info(None, 0, &ctx.gs.server_game_type);
    }

    // Sv_TeamsState can arrive before the first snapshot, so derive this
    // here instead of in the message handler
    ctx.gs.teams.num_ddrace_teams = ctx.gs.game_info.num_ddrace_teams;

    for ev in events {
        match ev {
            SnapEvent::GameOver => {
                // OnGameOver
                if ctx.client.state() != ClientState::DemoPlayback && ctx.config().cl_editor == 0 {
                    ctx.client.auto_screenshot_start();
                }
            }
            SnapEvent::StartGame => {
                // OnStartGame
                if ctx.client.state() != ClientState::DemoPlayback
                    && ctx.config().cl_auto_demo_on_connect == 0
                {
                    ctx.client.demo_recorder_handle_auto_start();
                }
                ctx.with_component(crate::component::ComponentId::Statboard, |c, ctx| {
                    c.on_reset(ctx)
                });
            }
            SnapEvent::StartRound => {
                // OnStartRound: In GamePaused or GameOver state
                // RoundStartTick is updated on each tick hence no need to
                // reset stats until player leaves GameOver and it would be a
                // mistake to reset stats after or during the pause
                ctx.with_component(crate::component::ComponentId::Statboard, |c, ctx| {
                    c.on_reset(ctx)
                });

                // Restart automatic race demo recording
                ctx.with_component(crate::component::ComponentId::RaceDemo, |c, ctx| {
                    c.on_reset(ctx)
                });
            }
            SnapEvent::FlagGrab(_) | SnapEvent::PlayerDeath => {}
        }
    }

    for i in 0..MAX {
        crate::skins_glue::update_skin_info(ctx, i);
    }

    // setup local pointers
    if ctx.gs.snap.local_client_id >= 0 {
        let local = ctx.gs.snap.local_client_id;
        ctx.gs.local_ids[d] = local;

        let chr = ctx.gs.snap.characters[local as usize];
        let local_ping = ctx
            .gs
            .snap
            .player_infos
            .get(local as usize)
            .copied()
            .flatten()
            .map(|info| info.latency);
        if ctx.client.state() == ClientState::Online {
            ctx.gs.auto_margin.on_snapshot_ping(local_ping);
        } else {
            ctx.gs.auto_margin.reset_samples();
        }
        if chr.active {
            if !ctx.gs.snap.spec_info.active {
                ctx.gs.snap.local_character_id = Some(local as usize);
                ctx.gs.local_character_pos = Vec2::new(
                    chr.cur.character_core.x as f32,
                    chr.cur.character_core.y as f32,
                );
            }
        } else if ctx
            .client
            .snap_find_item(SNAP_PREV, NETOBJTYPE_CHARACTER, local)
            .is_some()
        {
            // player died
            ctx.gs.local_death_seq[d] = ctx.gs.local_death_seq[d].wrapping_add(1);
            ctx.gs.predicted_death.reset_client(local);
            ctx.comps.controls().on_player_death();
        }
    }
    if ctx.client.state() == ClientState::DemoPlayback {
        if ctx.gs.snap.local_client_id == -1 && ctx.gs.demo_spec_id == SPEC_FOLLOW {
            // TODO: can this be done in the translation layer?
            if !ctx.client.is_sixup() {
                ctx.gs.demo_spec_id = SPEC_FREEVIEW;
            }
        }
        if ctx.gs.demo_spec_id != SPEC_FOLLOW {
            ctx.gs.snap.spec_info.active = true;
            let ds = ctx.gs.demo_spec_id;
            if ds > SPEC_FREEVIEW && ctx.gs.snap.characters[ds as usize].active {
                ctx.gs.snap.spec_info.spectator_id = ds;
            } else {
                ctx.gs.snap.spec_info.spectator_id = SPEC_FREEVIEW;
            }
        }
    }

    // clear out unneeded client data
    for i in 0..MAX {
        if ctx.gs.snap.player_infos[i].is_none() && ctx.gs.clients[i].active {
            ctx.gs.clients[i].reset_fields();
            ctx.gs.stats[i].reset();
        }
    }

    // m_pDiscord->UpdatePlayerCount: no Discord

    {
        let ignore_clan = ctx.config().cl_friends_ignore_clan != 0;
        let friends = ctx.client.friends.clone();
        let foes = ctx.client.foes.clone();
        let friends = friends.borrow();
        let foes = foes.borrow();
        let sixup = ctx.client.is_sixup();
        finish_snapshot_state(
            ctx.gs,
            has_unset,
            has_true_ms,
            sixup,
            &|n, c| friends.is_friend(n, c, true, ignore_clan),
            &|n, c| foes.is_friend(n, c, true, ignore_clan),
        );
    }

    update_friend_presence_notifications(ctx);

    let game_type = ctx.gs.server_game_type.clone();
    detect_server_mode(ctx.gs, &game_type, d);

    // add tuning to demo when new recording was started, because server
    // tune message was already received before
    let mut current_recordings = 0u32;
    for i in 0..RECORDER_MAX {
        if ctx.client.demo_recorder(i).is_recording() {
            current_recordings |= 1 << i;
        }
    }
    let has_new_recordings = (current_recordings & !ctx.gs.active_recordings) != 0;
    ctx.gs.active_recordings = current_recordings;
    if has_new_recordings {
        send_tuning_to_demo(ctx);
    }

    for i in 0..2 {
        if ctx.gs.ddrace_msg_sent[i] || ctx.gs.snap.local_info.is_none() {
            continue;
        }
        if i == CONN_DUMMY && !ctx.client.dummy_connected() {
            continue;
        }
        let mut msg = MsgPacker::new(NETMSGTYPE_CL_ISDDNETLEGACY, false, false);
        msg.add_int(renet_protocol::version::DDNET_VERSION_NUMBER);
        ctx.client.send_msg(i, &msg, MSGFLAG_VITAL);
        ctx.gs.ddrace_msg_sent[i] = true;
    }

    let show_others = ctx.config().cl_show_others;
    if ctx.gs.snap.spec_info.active && ctx.comps.multi_view().is_activated() {
        // dont show other teams while spectating in multi view
        let msg = NetMsgClShowOthers {
            show: SHOW_OTHERS_ONLY_TEAM,
        };
        ctx.client.send_pack_msg_active(&msg, MSGFLAG_VITAL, false);

        // update state
        ctx.gs.show_others[d] = SHOW_OTHERS_ONLY_TEAM;
    } else if ctx.gs.show_others[d] == renet_game::gamecore::SHOW_OTHERS_NOT_SET
        || ctx.gs.show_others[d] != show_others
    {
        let msg = NetMsgClShowOthers { show: show_others };
        ctx.client.send_pack_msg_active(&msg, MSGFLAG_VITAL, false);

        // update state
        ctx.gs.show_others[d] = show_others;
    }

    let spec_count = ctx.config().cl_showhud_spectator_count;
    if ctx.gs.enable_spectator_count[0] == -1 || ctx.gs.enable_spectator_count[0] != spec_count {
        let msg = NetMsgClEnableSpectatorCount { enable: spec_count };
        ctx.client
            .send_pack_msg(CONN_MAIN, &msg, MSGFLAG_VITAL, false);
        ctx.gs.enable_spectator_count[0] = spec_count;
    }
    if ctx.client.dummy_connected()
        && (ctx.gs.enable_spectator_count[1] == -1
            || ctx.gs.enable_spectator_count[1] != spec_count)
    {
        let msg = NetMsgClEnableSpectatorCount { enable: spec_count };
        ctx.client
            .send_pack_msg(CONN_DUMMY, &msg, MSGFLAG_VITAL, false);
        ctx.gs.enable_spectator_count[1] = spec_count;
    }

    if dummy_swapped {
        let mut cam = ctx.comps.camera.take().expect("camera busy");
        cam.update_camera_ctx(ctx);
        ctx.comps.camera = Some(cam);
    }

    send_camera_settings(ctx);

    ctx.for_all(|c, ctx| c.on_new_snapshot(ctx));

    // notify editor when local character moved: no editor
    update_editor_ingame_moved(ctx);

    // detect air jump for other players
    let penv = PredictEnv::from_client(ctx.client);
    let intra = ctx.client.intra_game_tick(d);
    for i in 0..MAX {
        let ch = ctx.gs.snap.characters[i];
        if ch.active
            && (ch.cur.character_core.jumped & 2) != 0
            && (ch.prev.character_core.jumped & 2) == 0
        {
            let is_dummy = ctx.client.dummy_connected() && i as i32 == ctx.gs.local_ids[1 - d];
            let is_local_player = i as i32 == ctx.gs.snap.local_client_id;

            if !penv.predict(ctx.gs)
                || (!is_local_player && penv.anti_ping_players(ctx.gs) == 0)
                || (!is_local_player && !is_dummy)
            {
                let pos = mix(
                    Vec2::new(
                        ch.prev.character_core.x as f32,
                        ch.prev.character_core.y as f32,
                    ),
                    Vec2::new(
                        ch.cur.character_core.x as f32,
                        ch.cur.character_core.y as f32,
                    ),
                    intra,
                );
                let mut alpha = 1.0f32;
                if is_other_team(ctx.gs, i as i32) {
                    alpha = ctx.config().cl_show_others_alpha as f32 / 100.0;
                }
                let volume = 1.0f32; // TODO snd_game_volume_others

                let grounded = ctx.gs.collision.is_on_ground(
                    Vec2::new(
                        ch.prev.character_core.x as f32,
                        ch.prev.character_core.y as f32,
                    ),
                    renet_game::gamecore::PHYSICAL_SIZE,
                );
                if !grounded {
                    crate::with_slot!(ctx, effects, |e, cx| e.air_jump(cx, pos, alpha, volume));
                }
            }
        }
    }

    if ctx.config().cl_freeze_stars != 0 && !ctx.gs.suppress_events {
        let game_tick = ctx.client.game_tick(d);
        let prev_game_tick = ctx.client.prev_game_tick(d);
        let speed = ctx.client.game_tick_speed();
        for i in 0..MAX {
            let ch = ctx.gs.snap.characters[i];
            if ch.active
                && ch.has_extended_data
                && let Some(prev_ext) = ch.prev_extended_data
            {
                let freeze_time_now = ch.extended_data.freeze_end.wrapping_sub(game_tick);
                let freeze_time_prev = prev_ext.freeze_end.wrapping_sub(prev_game_tick);
                let pos = Vec2::new(
                    ch.cur.character_core.x as f32,
                    ch.cur.character_core.y as f32,
                );
                let stars_now = freeze_time_now.wrapping_add(1) / speed;
                let stars_prev = freeze_time_prev.wrapping_add(1) / speed;
                if stars_now < stars_prev || (stars_prev == 0 && stars_now > 0) {
                    let amount = stars_now + 1;
                    let mid = 3.0 * PI / 2.0;
                    let min = mid - PI / 3.0;
                    let max = mid + PI / 3.0;
                    for j in 0..amount {
                        let angle = mix_f32(min, max, (j + 1) as f32 / (amount + 2) as f32);
                        let dir = direction(angle);
                        crate::with_slot!(ctx, effects, |e, cx| e
                            .damage_indicator(cx, pos, dir, 1.0));
                    }
                }
            }
        }
    }

    // Record m_LastRaceTick for g_Config.m_ClConfirmDisconnect/QuitTime
    if ctx.gs.game_info.race
        && ctx.client.state() == ClientState::Online
        && !ctx.gs.snap.spec_info.active
        && ctx.gs.snap.local_character_id.is_some()
        && let Some(gi) = ctx.gs.snap.game_info_obj
    {
        let race_flag = gi.game_state_flags & GAMESTATEFLAG_RACETIME != 0;
        ctx.gs.last_race_tick = if race_flag {
            gi.warmup_timer.wrapping_neg()
        } else {
            -1
        };
    }

    // creates a collection that associates EntityEx snap items with the
    // entities they belong to
    snap_collect_entities(ctx);

    crate::prediction::update_local_tuning(ctx);
    ctx.gs.is_dummy_swapping = 0;
    if ctx.client.state() != ClientState::DemoPlayback {
        crate::prediction::update_prediction(ctx);
    }
}

/// The `NETMSGTYPE_SV_TUNEPARAMS` message recorded into demos (`MSGFLAG_RECORD |
/// MSGFLAG_NOSEND`).
pub(crate) fn send_tuning_to_demo(ctx: &mut Ctx<'_>) {
    let d = ctx.dummy();
    let mut msg = MsgPacker::new(NETMSGTYPE_SV_TUNEPARAMS, false, false);
    for &p in ctx.gs.tuning[d].network_array() {
        msg.add_int(p);
    }
    ctx.client
        .send_msg_active(&msg, MSGFLAG_RECORD | MSGFLAG_NOSEND);
}

/// The show distance and camera info messages of `OnNewSnapshot`.
fn send_camera_settings(ctx: &mut Ctx<'_>) {
    let cfg = ctx.config().clone();
    let camera = ctx.comps.camera();
    let mut show_distance_zoom = camera.base_zoom();
    let mut zoom = camera.base_zoom();
    if camera.zooming {
        if camera.zoom_smoothing_target > camera.zoom {
            // Zooming out
            show_distance_zoom = camera.zoom_smoothing_target;
        } else if camera.zoom_smoothing_target < camera.zoom && ctx.gs.last_show_distance_zoom > 0.0
        {
            // Zooming in
            show_distance_zoom = ctx.gs.last_show_distance_zoom;
        }

        zoom = camera.zoom_smoothing_target;
    }

    let mut deadzone = camera.deadzone(&cfg) as f32;
    let mut follow_factor = camera.follow_factor(&cfg) as f32;

    if ctx.gs.snap.spec_info.active {
        // don't send camera information when spectating
        zoom = ctx.gs.last_zoom;
        deadzone = ctx.gs.last_deadzone;
        follow_factor = ctx.gs.last_follow_factor;
    }

    let aspect = ctx.media.graphics.borrow().screen_aspect();
    let dummy_connected = ctx.client.dummy_connected();

    let show_distance = |zoom: f32| {
        let (x, y) = renet_graphics::screen::calc_screen_params(aspect, zoom);
        NetMsgClShowDistance {
            x: x as i32,
            y: y as i32,
        }
    };
    let camera_info = NetMsgClCameraInfo {
        zoom: round_truncate(zoom * 1000.0),
        deadzone: deadzone as i32,
        follow_factor: follow_factor as i32,
    };

    // initialize dummy vital when first connected
    if dummy_connected && !ctx.gs.last_dummy_connected {
        ctx.client.send_pack_msg(
            CONN_DUMMY,
            &show_distance(show_distance_zoom),
            MSGFLAG_VITAL,
            false,
        );
        ctx.client
            .send_pack_msg(CONN_DUMMY, &camera_info, MSGFLAG_VITAL, false);
    }

    // send show distance
    if show_distance_zoom != ctx.gs.last_show_distance_zoom || aspect != ctx.gs.last_screen_aspect {
        let msg = show_distance(show_distance_zoom);
        ctx.client
            .send_pack_msg(CONN_MAIN, &msg, MSGFLAG_VITAL, false);
        if dummy_connected && ctx.gs.last_dummy_connected {
            ctx.client
                .send_pack_msg(CONN_DUMMY, &msg, MSGFLAG_VITAL, false);
        }
    }

    // send camera info
    if zoom != ctx.gs.last_zoom
        || deadzone != ctx.gs.last_deadzone
        || follow_factor != ctx.gs.last_follow_factor
    {
        ctx.client
            .send_pack_msg(CONN_MAIN, &camera_info, MSGFLAG_VITAL, false);
        if dummy_connected && ctx.gs.last_dummy_connected {
            ctx.client
                .send_pack_msg(CONN_DUMMY, &camera_info, MSGFLAG_VITAL, false);
        }
    }

    ctx.gs.last_show_distance_zoom = show_distance_zoom;
    ctx.gs.last_zoom = zoom;
    ctx.gs.last_screen_aspect = aspect;
    ctx.gs.last_deadzone = deadzone;
    ctx.gs.last_follow_factor = follow_factor;
    ctx.gs.last_dummy_connected = dummy_connected;
}

/// `UpdateEditorIngameMoved()`: without an editor only the delay counter
/// is kept.
fn update_editor_ingame_moved(ctx: &mut Ctx<'_>) {
    let moved = match (
        ctx.gs.snap.local_character(),
        ctx.gs.snap.local_prev_character(),
    ) {
        (Some(c), Some(p)) => {
            c.character_core.x != p.character_core.x || c.character_core.y != p.character_core.y
        }
        _ => false,
    };
    if ctx.config().cl_editor == 0 {
        ctx.gs.editor_movement_delay = 5;
    } else if ctx.gs.editor_movement_delay > 0 && !moved {
        ctx.gs.editor_movement_delay -= 1;
    }
}

/// `ProcessDemoSnapshot(pSnap)`.
pub fn process_demo_snapshot(snap: &mut Snapshot, zoom: f32, deadzone: i32, follow_factor: i32) {
    let uuids = renet_client::demo_glue::GlobalUuids;
    let mut words = snap.as_words().to_vec();
    let num_items = snap.num_items();
    let mut changed = false;
    for index in 0..num_items {
        let ty = snap.get_item_type(index, &uuids);
        if ty != NETOBJTYPE_PROJECTILE && ty != NETOBJTYPE_DDNETSPECTATORINFO {
            continue;
        }
        // the item's data: after the header (data size, item count), the
        // offsets and the item's key
        let offset = words[2 + index as usize] as usize;
        let start = 2 + num_items as usize + offset / 4 + 1;
        let len = (snap.get_item_size(index).max(0) / 4) as usize;
        let data = &mut words[start..start + len];
        if ty == NETOBJTYPE_PROJECTILE {
            // for antiping: if the projectile netobjects from the server
            // contains extra data, this is removed and the original content
            // restored before recording demo
            let mut proj: NetObjProjectile = read_obj(data);
            renet_game::prediction::data::demo_object_remove_extra_projectile_info(&mut proj);
            let ints = obj_ints(&proj);
            let n = ints.len().min(data.len());
            data[..n].copy_from_slice(&ints[..n]);
        } else {
            // always record local camera info as follow mode
            let mut info: NetObjDDNetSpectatorInfo = read_obj(data);
            info.has_camera_info = 1;
            info.zoom = (zoom * 1000.0) as i32;
            info.deadzone = deadzone;
            info.follow_factor = follow_factor;
            let ints = obj_ints(&info);
            let n = ints.len().min(data.len());
            data[..n].copy_from_slice(&ints[..n]);
        }
        changed = true;
    }
    if changed {
        *snap = Snapshot::from_words(words);
    }
}

/// `CNetObj_DDNetCharacter` of a snapshot item padded with the defaults
/// (unused, kept for components that read raw items).
#[allow(dead_code)]
fn is_team_play_gs(gs: &GameState) -> bool {
    is_team_play(gs)
}

fn update_friend_presence_notifications(ctx: &mut Ctx<'_>) {
    let online = ctx.client.state() == ClientState::Online;
    if !online {
        ctx.gs.notifications_last_friend_time = None;
        ctx.gs.notifications.friend_tracker.reset();
        return;
    }

    let now = ctx.client.global_time();
    let dt_s = ctx
        .gs
        .notifications_last_friend_time
        .map_or(0.0, |prev| (now - prev).max(0.0));
    ctx.gs.notifications_last_friend_time = Some(now);

    let local_ready = ctx.gs.snap.local_client_id >= 0;
    let tracked: Vec<renet_extented::TrackedClientSnapshot<renet_render::render_tools::TeeRenderInfo>> =
        (0..MAX)
            .map(|i| {
                let cid = i as i32;
                let c = &ctx.gs.clients[i];
                let is_local = cid == ctx.gs.snap.local_client_id
                    || cid == ctx.gs.local_ids[0]
                    || cid == ctx.gs.local_ids[1];
                renet_extented::TrackedClientSnapshot {
                    active: c.active && ctx.gs.snap.player_infos[i].is_some(),
                    is_local,
                    is_friend: c.friend,
                    name: c.name.clone(),
                    tee: c.render_info,
                }
            })
            .collect();

    let events = ctx
        .gs
        .notifications
        .friend_tracker
        .update(dt_s, true, local_ready, &tracked);

    let ext = ctx.gs.extented.clone();
    for ev in events {
        if ev.joined && ext.desktop_notify != 0 && ext.desktop_notify_friend_join != 0 {
            ctx.client
                .notify_desktop_event(&localize("Friend joined"), &ev.name);
        }
        if ext.notify_center == 0 {
            continue;
        }
        if ev.joined && ext.notify_friend_join != 0 {
            ctx.gs.notifications.push(
                &ext,
                renet_extented::NotificationRequest {
                    category: renet_extented::NotificationCategory::FriendJoin,
                    title: localize("Friend joined"),
                    body: ev.name,
                    visual: renet_extented::NotificationVisual::Tee {
                        tee: renet_extented::NotificationTee {
                            payload: ev.tee,
                            emote: EMOTE_HAPPY,
                            facing_x: 1.0,
                        },
                        badge: Some(renet_extented::NotificationIcon::Font(
                            renet_ui::font_icon::RIGHT_TO_BRACKET,
                        )),
                    },
                    accent_override: None,
                    dedup_key: None,
                    duration_ms_override: None,
                },
            );
        } else if !ev.joined && ext.notify_friend_leave != 0 {
            ctx.gs.notifications.push(
                &ext,
                renet_extented::NotificationRequest {
                    category: renet_extented::NotificationCategory::FriendLeave,
                    title: localize("Friend left"),
                    body: ev.name,
                    visual: renet_extented::NotificationVisual::Tee {
                        tee: renet_extented::NotificationTee {
                            payload: ev.tee,
                            emote: EMOTE_PAIN,
                            facing_x: -1.0,
                        },
                        badge: Some(renet_extented::NotificationIcon::Font(
                            renet_ui::font_icon::RIGHT_FROM_BRACKET,
                        )),
                    },
                    accent_override: None,
                    dedup_key: None,
                    duration_ms_override: None,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use renet_game::config::GameConfig;
    use renet_game::prediction::GameWorld;

    #[test]
    fn confirmed_events_without_extra_info_match_predictions() {
        let pos = Vec2::new(128.0, 64.0);
        let tick = 42;
        let mut world = GameWorld::new(1);
        let config = GameConfig {
            cl_predict_events: 1,
            ..GameConfig::default()
        };
        world.world_config.predict_events = true;
        world.game_tick = tick;

        for event_id in [NETEVENTTYPE_EXPLOSION, NETEVENTTYPE_HAMMERHIT] {
            world.predicted_events.clear();
            if event_id == NETEVENTTYPE_EXPLOSION {
                world.create_predicted_explosion_event(&config, pos, 0);
            } else {
                world.create_predicted_hammer_hit_event(&config, pos, 0);
            }
            world.predicted_events[0].handled = true;

            assert!(
                world.check_predicted_event_handled(&predicted_event_without_extra_info(
                    event_id, pos, tick,
                ))
            );
            assert!(world.predicted_events.is_empty());
        }
    }
}
