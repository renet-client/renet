//! Differential tests: `renet-game` (gamecore, tuning, teams, prng and the
//! client prediction world) against the original C++ compiled from
//! `vendor/ddnet` (see `cpp/game.cpp`).
//!
//! Every comparison is of a full state dump (floats as bit patterns), so a
//! single differing bit anywhere in a core or entity fails the test.

#![allow(clippy::precedence)]

use std::ffi::{CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use renet_game::config::GameConfig;
use renet_game::gamecore::{self, CharacterCore, CoreEnv, CoreWorld, slot};
use renet_game::prediction::data::{LaserObj, PickupObj, ProjectileObj};
use renet_game::prediction::{EntityKind, GameWorld, NUM_ENTTYPES, NetObj, WorldConfig, WorldCtx};
use renet_game::prng::Prng;
use renet_game::teams::TeamsCore;
use renet_game::tuning::{TUNING_NAMES, TuningParams};
use renet_map::collision::Collision;
use renet_map::datafile::{CompressionLevel, DataFileWriter};
use renet_map::layers::Layers;
use renet_map::map::Map;
use renet_map::mapitems::*;
use renet_map::math::Vec2;
use renet_parity::Rng;
use renet_protocol::game::*;

#[link(name = "z")]
unsafe extern "C" {
    fn cpp_game_set_config(p: *const i32);
    fn cpp_game_map_load(path: *const c_char) -> *mut c_void;
    fn cpp_game_map_free(p: *mut c_void);
    fn cpp_game_map_highest_switch(p: *mut c_void) -> i32;
    fn cpp_game_map_door_hash(p: *mut c_void) -> u32;

    fn cpp_game_tuning_default(out: *mut i32) -> i32;
    fn cpp_game_tuning_set(ints: *mut i32, index: i32, value: f32) -> i32;
    fn cpp_game_tuning_set_name(ints: *mut i32, name: *const c_char, value: f32) -> i32;
    fn cpp_game_tuning_get_name(ints: *const i32, name: *const c_char, value: *mut f32) -> i32;
    fn cpp_game_tuning_fire_delay(ints: *const i32, weapon: i32) -> f32;
    fn cpp_game_velocity_ramp(v: f32, s: f32, r: f32, c: f32) -> f32;
    fn cpp_game_count_input(prev: i32, cur: i32, out: *mut i32);
    fn cpp_game_calc_pos(px: f32, py: f32, vx: f32, vy: f32, c: f32, s: f32, t: f32, out: *mut f32);
    fn cpp_game_prng(s0: u64, s1: u64, n: i32, out: *mut u32, desc: *mut c_char) -> u32;
    fn cpp_game_teams(sv_team: i32, ops: *const i32, n: i32, out: *mut i32);

    fn cpp_game_cw_new(map: *mut c_void) -> *mut c_void;
    fn cpp_game_cw_free(p: *mut c_void);
    fn cpp_game_cw_seed(p: *mut c_void, s0: u64, s1: u64);
    fn cpp_game_cw_init_switchers(p: *mut c_void, n: i32);
    fn cpp_game_cw_set_switch(p: *mut c_void, number: i32, team: i32, status: i32);
    fn cpp_game_cw_set_team(p: *mut c_void, cid: i32, team: i32);
    fn cpp_game_cw_set_solo(p: *mut c_void, cid: i32, solo: i32);
    fn cpp_game_cw_add(p: *mut c_void, i: i32, external: i32, state: *const i32);
    fn cpp_game_cw_set_input(p: *mut c_void, i: i32, external: i32, input: *const i32);
    fn cpp_game_cw_set_tuning(p: *mut c_void, i: i32, external: i32, tune: *const i32);
    fn cpp_game_cw_op(p: *mut c_void, i: i32, external: i32, op: i32, a: i32, b: i32);
    fn cpp_game_cw_write(p: *mut c_void, i: i32, external: i32, out: *mut i32);
    fn cpp_game_cw_read(p: *mut c_void, i: i32, external: i32, obj: *const i32);
    fn cpp_game_cw_read_ddnet(p: *mut c_void, i: i32, external: i32, obj: *const i32);
    fn cpp_game_cw_dump(p: *mut c_void, i: i32, external: i32, out: *mut i32, max: i32) -> i32;
    fn cpp_game_cw_dump_switchers(p: *mut c_void, out: *mut i32, max: i32) -> i32;

    fn cpp_game_gw_new(map: *mut c_void) -> *mut c_void;
    fn cpp_game_gw_free(p: *mut c_void);
    fn cpp_game_gw_set_tuning(p: *mut c_void, zone: i32, tune: *const i32);
    fn cpp_game_gw_set_world_config(p: *mut c_void, c: *const i32);
    fn cpp_game_gw_init_switchers(p: *mut c_void, n: i32);
    fn cpp_game_gw_set_tick(p: *mut c_void, tick: i32);
    fn cpp_game_gw_tick(p: *mut c_void);
    fn cpp_game_gw_net_begin(p: *mut c_void, teams: *const i32, local: i32);
    fn cpp_game_gw_net_char_add(
        p: *mut c_void,
        id: i32,
        ch: *const i32,
        ext: *const i32,
        game_team: i32,
        is_local: i32,
    );
    fn cpp_game_gw_net_obj_add(
        p: *mut c_void,
        id: i32,
        type_: i32,
        data: *const i32,
        ex: *const i32,
    );
    fn cpp_game_gw_net_end(p: *mut c_void);
    fn cpp_game_gw_copy(dst: *mut c_void, src: *mut c_void);
    fn cpp_game_gw_input(p: *mut c_void, cid: i32, direct: i32, input: *const i32) -> i32;
    fn cpp_game_gw_char_op(p: *mut c_void, cid: i32, op: i32, a: i32) -> i32;
    fn cpp_game_gw_dump(p: *mut c_void, out: *mut i32, max: i32) -> i32;
}

/// `g_Config` is a single global in the C++ library: serialize the tests.
static CPP: Mutex<()> = Mutex::new(());

const MAXC: usize = 128;

/// The `int` fields of a snapshot object (`renet_protocol` objects are
/// `#[repr(C)]` structs of `i32`).
fn as_ints<T: renet_protocol::NetObject>(x: &T) -> &[i32] {
    // SAFETY: NetObject types are Pod structs made only of i32 fields.
    unsafe { std::slice::from_raw_parts(x as *const T as *const i32, size_of::<T>() / 4) }
}

fn from_ints<T: renet_protocol::NetObject + Default>(v: &[i32]) -> T {
    let mut x = T::default();
    assert_eq!(v.len() * 4, size_of::<T>());
    // SAFETY: as above; the lengths match.
    unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), &mut x as *mut T as *mut i32, v.len()) };
    x
}

fn nan_canon(f: f32) -> i32 {
    if f.is_nan() { fb(f32::NAN) } else { fb(f) }
}

fn fb(f: f32) -> i32 {
    f.to_bits() as i32
}

fn vendor() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/ddnet-resources")
}

fn scratch_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("renet-game-parity-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn pick<T: Copy>(rng: &mut Rng, items: &[T]) -> T {
    items[rng.below(items.len() as u64) as usize]
}

fn chance(rng: &mut Rng, percent: u64) -> bool {
    rng.below(100) < percent
}

fn rand_range(rng: &mut Rng, lo: i32, hi: i32) -> i32 {
    lo + rng.below((hi - lo + 1) as u64) as i32
}

/// Full config (`GameConfig` + the two collision switches) as the C++ shim reads it.
#[derive(Clone, Copy)]
struct Cfg {
    game: GameConfig,
    old_tele_hook: bool,
    old_tele_weapons: bool,
}

impl Cfg {
    fn random(rng: &mut Rng) -> Cfg {
        Cfg {
            game: GameConfig {
                sv_hit: chance(rng, 85) as i32,
                sv_deepfly: chance(rng, 80) as i32,
                sv_freeze_delay: pick(rng, &[3, 3, 1, 2, 5]),
                sv_dragger_range: pick(rng, &[700, 700, 300, 1500]),
                sv_team: pick(rng, &[1, 1, 0, 2, 3]),
                cl_antiping_players: pick(rng, &[1, 2, 3, 3]),
                cl_predict_events: chance(rng, 70) as i32,
                snd_enable: chance(rng, 90) as i32,
            },
            old_tele_hook: chance(rng, 20),
            old_tele_weapons: chance(rng, 20),
        }
    }
    fn apply_cpp(&self) {
        let g = &self.game;
        let a = [
            g.sv_hit,
            g.sv_deepfly,
            g.sv_freeze_delay,
            g.sv_dragger_range,
            g.sv_team,
            g.cl_antiping_players,
            g.cl_predict_events,
            g.snd_enable,
            self.old_tele_hook as i32,
            self.old_tele_weapons as i32,
        ];
        unsafe { cpp_game_set_config(a.as_ptr()) };
    }
}

// ---------------------------------------------------------------------------
// maps

/// A map loaded in both implementations.
struct Both {
    name: String,
    rust: Collision,
    cpp: *mut c_void,
}

impl Drop for Both {
    fn drop(&mut self) {
        unsafe { cpp_game_map_free(self.cpp) };
    }
}

fn load_both(path: &Path) -> Option<Both> {
    let mut map = Map::load(path.to_str().unwrap()).ok()?;
    let layers = Layers::new(&mut map, false, false);
    let rust = Collision::new(&mut map, &layers);
    let c = CString::new(path.to_str().unwrap()).unwrap();
    let cpp = unsafe { cpp_game_map_load(c.as_ptr()) };
    assert!(!cpp.is_null(), "C++ failed to load {path:?}");
    Some(Both {
        name: path.file_name().unwrap().to_string_lossy().into_owned(),
        rust,
        cpp,
    })
}

fn upstream_maps() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(vendor().join("data/maps"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "map"))
        .collect();
    out.sort();
    out
}

fn tile_layer_item(
    width: i32,
    height: i32,
    flags: i32,
    data: i32,
    slots: [i32; 5],
    name: &[u8],
) -> Vec<i32> {
    let mut name_ints = [0i32; 3];
    str_to_ints(&mut name_ints, name);
    let main = if flags == TILESLAYERFLAG_GAME {
        data
    } else {
        -1
    };
    let mut v = vec![
        0,
        LAYERTYPE_TILES,
        0,
        3,
        width,
        height,
        flags,
        255,
        255,
        255,
        255,
        -1,
        0,
        -1,
        main,
    ];
    v.extend(name_ints);
    v.extend(slots);
    v
}

const ROT: [u8; 4] = [0, 8, 3, 11];

/// A DDRace map with every physics layer: freeze/unfreeze/deep/live freeze,
/// stoppers, through tiles, movers, walljump, tele in/out/hook/weapon,
/// speedups (old and new), switch layer timed/permanent switches, switch
/// freezes, jump and hit tiles, tune zones and door entities.
fn write_synthetic_map(path: &Path, rng: &mut Rng) {
    let w = 40 + rng.below(40) as i32;
    let h = 30 + rng.below(25) as i32;
    let n = (w * h) as usize;
    let mut game = vec![[0u8; 4]; n];
    let mut front = vec![[0u8; 4]; n];
    let mut tele = vec![[0u8; 2]; n];
    let mut speedup = vec![[0u8; 6]; n];
    let mut switch = vec![[0u8; 4]; n];
    let mut tune = vec![[0u8; 2]; n];
    let idx = |x: i32, y: i32| (y * w + x) as usize;
    for x in 0..w {
        game[idx(x, 0)][0] = TILE_SOLID as u8;
        game[idx(x, h - 1)][0] = TILE_SOLID as u8;
    }
    for y in 0..h {
        game[idx(0, y)][0] = TILE_SOLID as u8;
        game[idx(w - 1, y)][0] = TILE_SOLID as u8;
    }
    // platforms and walls
    for _ in 0..(n / 25) {
        let (x0, y0) = (rand_range(rng, 1, w - 2), rand_range(rng, 2, h - 2));
        let len = rand_range(rng, 2, 9);
        let vertical = chance(rng, 25);
        let tile = pick(
            rng,
            &[
                TILE_SOLID,
                TILE_SOLID,
                TILE_SOLID,
                TILE_NOHOOK,
                TILE_NOHOOK,
                TILE_DEATH,
                TILE_NOLASER,
                TILE_FREEZE,
                TILE_THROUGH,
                TILE_THROUGH_CUT,
            ],
        ) as u8;
        for k in 0..len {
            let (x, y) = if vertical { (x0, y0 + k) } else { (x0 + k, y0) };
            if x < w - 1 && y < h - 1 {
                game[idx(x, y)] = [tile, pick(rng, &ROT), 0, 0];
                // walljump tiles along walls
                if vertical && tile == TILE_SOLID as u8 && chance(rng, 60) {
                    for side in [x - 1, x + 1] {
                        if side > 0 && side < w - 1 && game[idx(side, y)][0] == 0 {
                            front[idx(side, y)] = [TILE_WALLJUMP as u8, 0, 0, 0];
                        }
                    }
                }
            }
        }
    }
    let specials = [
        TILE_FREEZE,
        TILE_UNFREEZE,
        TILE_DFREEZE,
        TILE_DUNFREEZE,
        TILE_LFREEZE,
        TILE_LUNFREEZE,
        TILE_WALLJUMP,
        TILE_EHOOK_ENABLE,
        TILE_EHOOK_DISABLE,
        TILE_HIT_ENABLE,
        TILE_HIT_DISABLE,
        TILE_SOLO_ENABLE,
        TILE_SOLO_DISABLE,
        TILE_REFILL_JUMPS,
        TILE_NPC_DISABLE,
        TILE_NPC_ENABLE,
        TILE_NPH_DISABLE,
        TILE_NPH_ENABLE,
        TILE_UNLIMITED_JUMPS_ENABLE,
        TILE_UNLIMITED_JUMPS_DISABLE,
        TILE_JETPACK_ENABLE,
        TILE_JETPACK_DISABLE,
        TILE_TELE_GUN_ENABLE,
        TILE_TELE_GUN_DISABLE,
        TILE_TELE_GRENADE_ENABLE,
        TILE_TELE_GRENADE_DISABLE,
        TILE_TELE_LASER_ENABLE,
        TILE_TELE_LASER_DISABLE,
        TILE_STOP,
        TILE_STOPS,
        TILE_STOPA,
        TILE_CP,
        TILE_CP_F,
        TILE_THROUGH_ALL,
        TILE_THROUGH_DIR,
        TILE_DEATH,
    ];
    for _ in 0..(n / 10) {
        let (x, y) = (rand_range(rng, 1, w - 2), rand_range(rng, 1, h - 2));
        let t = [pick(rng, &specials) as u8, pick(rng, &ROT), 0, 0];
        if game[idx(x, y)][0] == 0 && chance(rng, 60) {
            game[idx(x, y)] = t;
        } else if t[0] as i32 != TILE_DEATH || chance(rng, 50) {
            front[idx(x, y)] = t;
        }
    }
    // door entities with their length tile
    for _ in 0..4 {
        let (x, y) = (rand_range(rng, 2, w - 3), rand_range(rng, 2, h - 3));
        let layer: &mut Vec<[u8; 4]> = if chance(rng, 50) {
            &mut game
        } else {
            &mut front
        };
        layer[idx(x, y)] = [(ENTITY_OFFSET + ENTITY_DOOR) as u8, 0, 0, 0];
        let side = rng.below(8) as i32;
        let ox = [0, 1, 1, 1, 0, -1, -1, -1][side as usize];
        let oy = [1, 1, 0, -1, -1, -1, 0, 1][side as usize];
        let len = rand_range(rng, ENTITY_LASER_SHORT, ENTITY_LASER_LONG);
        layer[idx(x + ox, y + oy)] = [(ENTITY_OFFSET + len) as u8, 0, 0, 0];
    }
    let tele_types = [
        TILE_TELEIN,
        TILE_TELEOUT,
        TILE_TELEOUT,
        TILE_TELEINEVIL,
        TILE_TELEINHOOK,
        TILE_TELEINHOOK,
        TILE_TELEINWEAPON,
        TILE_TELECHECK,
        TILE_TELECHECKOUT,
        TILE_TELECHECKIN,
        TILE_TELECHECKINEVIL,
    ];
    for _ in 0..(n / 40) {
        let i = idx(rand_range(rng, 1, w - 2), rand_range(rng, 1, h - 2));
        tele[i] = [rand_range(rng, 1, 4) as u8, pick(rng, &tele_types) as u8];
    }
    for _ in 0..(n / 30) {
        let i = idx(rand_range(rng, 1, w - 2), rand_range(rng, 1, h - 2));
        let angle = rng.below(360) as i16;
        let force = pick(rng, &[0u8, 2, 5, 10, 30, 255]);
        let max_speed = pick(rng, &[0u8, 0, 3, 10, 30]);
        let ty = pick(rng, &[TILE_SPEED_BOOST_OLD, TILE_SPEED_BOOST]) as u8;
        let a = angle.to_le_bytes();
        speedup[i] = [force, max_speed, ty, 0, a[0], a[1]];
    }
    let switch_types = [
        TILE_SWITCHOPEN,
        TILE_SWITCHCLOSE,
        TILE_SWITCHTIMEDOPEN,
        TILE_SWITCHTIMEDCLOSE,
        TILE_FREEZE,
        TILE_DFREEZE,
        TILE_DUNFREEZE,
        TILE_LFREEZE,
        TILE_LUNFREEZE,
        TILE_HIT_ENABLE,
        TILE_HIT_DISABLE,
        TILE_JUMP,
        TILE_JUMP,
    ];
    for _ in 0..(n / 25) {
        let i = idx(rand_range(rng, 1, w - 2), rand_range(rng, 1, h - 2));
        let ty = pick(rng, &switch_types);
        let delay = if ty == TILE_JUMP {
            pick(rng, &[0u8, 1, 2, 3, 5, 255])
        } else if ty == TILE_HIT_ENABLE || ty == TILE_HIT_DISABLE {
            rng.below(6) as u8
        } else {
            rng.below(4) as u8
        };
        switch[i] = [rand_range(rng, 0, 5) as u8, ty as u8, 0, delay];
    }
    for _ in 0..(n / 20) {
        let i = idx(rand_range(rng, 1, w - 2), rand_range(rng, 1, h - 2));
        tune[i] = [rand_range(rng, 1, 3) as u8, TILE_TUNE as u8];
    }

    let mut wr = DataFileWriter::create(path.to_str().unwrap()).unwrap();
    wr.add_item(MAPITEMTYPE_VERSION, 0, &[1], None);
    wr.add_item(MAPITEMTYPE_INFO, 0, &[1, -1, -1, -1, -1], None);
    let flat = |v: &[[u8; 4]]| v.concat();
    let d_game = wr.add_data(&flat(&game), CompressionLevel::Default);
    let d_front = wr.add_data(&flat(&front), CompressionLevel::Default);
    let d_tele = wr.add_data(&tele.concat(), CompressionLevel::Default);
    let d_speedup = wr.add_data(&speedup.concat(), CompressionLevel::Default);
    let d_switch = wr.add_data(&flat(&switch), CompressionLevel::Default);
    let d_tune = wr.add_data(&tune.concat(), CompressionLevel::Default);
    let layers = [
        tile_layer_item(w, h, TILESLAYERFLAG_GAME, d_game, [-1; 5], b"Game"),
        tile_layer_item(
            w,
            h,
            TILESLAYERFLAG_FRONT,
            -1,
            [-1, -1, d_front, -1, -1],
            b"Front",
        ),
        tile_layer_item(
            w,
            h,
            TILESLAYERFLAG_TELE,
            -1,
            [d_tele, -1, -1, -1, -1],
            b"Tele",
        ),
        tile_layer_item(
            w,
            h,
            TILESLAYERFLAG_SPEEDUP,
            -1,
            [-1, d_speedup, -1, -1, -1],
            b"Speedup",
        ),
        tile_layer_item(
            w,
            h,
            TILESLAYERFLAG_SWITCH,
            -1,
            [-1, -1, -1, d_switch, -1],
            b"Switch",
        ),
        tile_layer_item(
            w,
            h,
            TILESLAYERFLAG_TUNE,
            -1,
            [-1, -1, -1, -1, d_tune],
            b"Tune",
        ),
    ];
    for (i, l) in layers.iter().enumerate() {
        wr.add_item(MAPITEMTYPE_LAYER, i as i32, l, None);
    }
    let mut group_name = [0i32; 3];
    str_to_ints(&mut group_name, b"Game");
    let mut group = vec![3, 0, 0, 100, 100, 0, layers.len() as i32, 0, 0, 0, 0, 0];
    group.extend(group_name);
    wr.add_item(MAPITEMTYPE_GROUP, 0, &group, None);
    wr.finish().unwrap();
}

fn test_maps(rng: &mut Rng, synthetic: usize) -> Vec<Both> {
    let mut maps: Vec<Both> = upstream_maps()
        .iter()
        .filter_map(|p| load_both(p))
        .collect();
    let dir = scratch_dir();
    for k in 0..synthetic {
        let p = dir.join(format!("synthetic{k}.map"));
        write_synthetic_map(&p, rng);
        maps.push(load_both(&p).expect("synthetic map loads"));
    }
    maps
}

fn free_spot(rng: &mut Rng, col: &Collision) -> Vec2 {
    for _ in 0..2000 {
        let x = rand_range(rng, 1, col.width() - 2);
        let y = rand_range(rng, 1, col.height() - 2);
        let pos = Vec2::new(x as f32 * 32.0 + 16.0, y as f32 * 32.0 + 16.0);
        if !col.test_box(pos, Vec2::new(28.0, 28.0)) && col.get_collision_at(pos.x, pos.y) == 0 {
            return pos;
        }
    }
    Vec2::new(col.width() as f32 * 16.0, col.height() as f32 * 16.0)
}

// ---------------------------------------------------------------------------
// dumps (same layout as cpp/game.cpp)

fn push_v(o: &mut Vec<i32>, v: Vec2) {
    o.push(fb(v.x));
    o.push(fb(v.y));
}

fn push_input(o: &mut Vec<i32>, i: &NetObjPlayerInput) {
    o.extend_from_slice(as_ints(i));
}

fn dump_core(o: &mut Vec<i32>, c: &CharacterCore) {
    push_v(o, c.pos);
    push_v(o, c.vel);
    push_v(o, c.hook_pos);
    push_v(o, c.hook_dir);
    push_v(o, c.hook_tele_base);
    o.push(c.hook_tick);
    o.push(c.hook_state);
    o.push(c.hooked_player());
    o.push(c.attached_players.len() as i32);
    o.extend(c.attached_players.iter().copied());
    o.push(c.active_weapon);
    for w in &c.weapons {
        o.extend([w.ammo_regen_start, w.ammo, w.ammocost, w.got as i32]);
    }
    push_v(o, c.ninja.activation_dir);
    o.extend([
        c.ninja.activation_tick,
        c.ninja.current_move_time,
        c.ninja.old_vel_amount,
    ]);
    o.extend([
        c.new_hook as i32,
        c.jumped,
        c.jumped_total,
        c.jumps,
        c.direction,
        c.angle,
    ]);
    push_input(o, &c.input);
    o.extend([
        c.triggered_events,
        c.id,
        c.reset as i32,
        c.colliding,
        c.left_wall as i32,
    ]);
    for b in [
        c.solo,
        c.jetpack,
        c.collision_disabled,
        c.endless_hook,
        c.endless_jump,
        c.hammer_hit_disabled,
        c.grenade_hit_disabled,
        c.laser_hit_disabled,
        c.shotgun_hit_disabled,
        c.hook_hit_disabled,
        c.super_,
        c.invincible,
        c.has_telegun_gun,
        c.has_telegun_grenade,
        c.has_telegun_laser,
    ] {
        o.push(b as i32);
    }
    o.extend([
        c.freeze_start,
        c.freeze_end,
        c.is_in_freeze as i32,
        c.deep_frozen as i32,
        c.live_frozen as i32,
    ]);
    o.extend_from_slice(c.tuning.network_array());
    o.push(c.move_restrictions);
}

fn dump_switchers(o: &mut Vec<i32>, sw: &[gamecore::Switchers]) {
    o.push(sw.len() as i32);
    for s in sw {
        o.push(s.initial as i32);
        for j in 0..(MAXC + 1) {
            o.extend([
                s.status[j] as i32,
                s.end_tick[j],
                s.type_[j],
                s.last_update_tick[j],
            ]);
        }
    }
}

fn dump_world(w: &GameWorld) -> Vec<i32> {
    let mut o = vec![
        w.game_tick,
        if w.has_parent() {
            -1
        } else {
            w.local_client_id
        },
        (w.is_valid_copy() && w.has_parent()) as i32,
    ];
    for i in 0..MAXC as i32 {
        o.push(w.teams.team(i));
    }
    for i in 0..MAXC as i32 {
        o.push(w.teams.get_solo(i) as i32);
    }
    o.push(w.teams.num_ddrace_teams);
    dump_switchers(&mut o, &w.core.switchers);
    o.push(w.predicted_events.len() as i32);
    for e in &w.predicted_events {
        o.push(e.event_id);
        push_v(&mut o, e.pos);
        o.extend([e.id, e.tick, e.extra_info, e.handled as i32]);
    }
    for t in 0..NUM_ENTTYPES as i32 {
        let ents = w.entities(t);
        o.push(ents.len() as i32);
        for id in ents {
            let e = w.entity(id);
            let b = &e.base;
            o.extend([b.obj_type(), b.id, b.marked_for_destroy as i32]);
            push_v(&mut o, b.pos);
            o.extend([
                fb(b.proximity_radius),
                b.number,
                b.layer,
                b.snap_ticks,
                b.destroy_tick(),
                b.last_render_tick,
            ]);
            match &e.kind {
                EntityKind::Character(c) => {
                    o.extend([
                        c.is_local as i32,
                        c.ninja_jetpack as i32,
                        c.freeze_time,
                        c.frozen_last_tick as i32,
                    ]);
                    push_v(&mut o, c.prev_pos);
                    push_v(&mut o, c.prev_prev_pos);
                    o.extend([
                        c.tele_checkpoint,
                        c.tile_index,
                        c.tile_f_index,
                        c.last_refill_jumps as i32,
                        c.last_snap_weapon,
                        c.keep_hooked as i32,
                        c.game_team,
                        c.can_move_in_freeze as i32,
                    ]);
                    for k in 0..4 {
                        o.push((c.ninja_hit_clients >> (32 * k)) as u32 as i32);
                    }
                    o.extend([
                        c.last_weapon,
                        c.queued_weapon,
                        c.reload_timer,
                        c.attack_tick,
                        c.move_restrictions,
                        c.pain_sound_timer,
                    ]);
                    for inp in [
                        &c.latest_prev_input,
                        &c.latest_input,
                        &c.prev_input,
                        &c.input,
                        &c.saved_input,
                    ] {
                        push_input(&mut o, inp);
                    }
                    o.extend([c.num_inputs, c.tune_zone, c.tune_zone_override]);
                    dump_core(&mut o, &c.core);
                    o.extend([
                        c.strong_weak_id,
                        c.last_weapon_switch_tick,
                        c.last_tune_zone_tick,
                        c.interfering as i32,
                    ]);
                }
                EntityKind::Projectile(p) => {
                    push_v(&mut o, p.direction);
                    o.extend([
                        p.life_span,
                        p.owner,
                        p.type_,
                        p.sound_impact,
                        p.start_tick,
                        p.explosive as i32,
                        p.bouncing,
                        p.freeze as i32,
                        p.tune_zone,
                    ]);
                }
                EntityKind::Laser(l) => {
                    push_v(&mut o, l.from);
                    push_v(&mut o, l.dir);
                    o.extend([
                        fb(l.energy),
                        l.bounces,
                        l.eval_tick,
                        l.owner,
                        l.zero_energy_bounce_in_last_tick as i32,
                    ]);
                    push_v(&mut o, l.prev_pos);
                    o.extend([l.type_, l.tune_zone]);
                }
                EntityKind::Pickup(p) => {
                    o.extend([p.type_, p.subtype, p.flags]);
                    push_v(&mut o, p.core);
                    o.push(p.is_core_active as i32);
                }
                EntityKind::Dragger(d) => {
                    push_v(&mut o, d.core);
                    o.extend([fb(d.strength), d.ignore_walls as i32, d.target_id]);
                }
                EntityKind::Door(d) => {
                    push_v(&mut o, d.to);
                    o.push(d.active as i32);
                    if d.active {
                        push_v(&mut o, d.direction);
                        o.push(d.length);
                    }
                }
                EntityKind::Plasma(p) => {
                    push_v(&mut o, p.core);
                    o.extend([
                        p.freeze as i32,
                        p.explosive as i32,
                        p.for_client_id,
                        p.eval_tick,
                        p.life_time,
                    ]);
                }
            }
        }
    }
    for i in 0..MAXC as i32 {
        o.push(w.character_by_id(i).map_or(-1, |e| w.entity(e).base.id));
    }
    o
}

fn door_hash(col: &Collision) -> u32 {
    if col.switch_layer().is_none() {
        return 0;
    }
    let mut h: u32 = 2166136261;
    for i in 0..col.width() * col.height() {
        let d = col.get_door_tile(i);
        for b in [d.index, d.flags, d.number] {
            h = (h ^ b as u32).wrapping_mul(16777619);
        }
    }
    h
}

fn cpp_dump(f: impl Fn(*mut i32, i32) -> i32) -> Vec<i32> {
    let mut buf = vec![0i32; 1 << 16];
    loop {
        let n = f(buf.as_mut_ptr(), buf.len() as i32) as usize;
        if n <= buf.len() {
            buf.truncate(n);
            return buf;
        }
        buf.resize(n, 0);
    }
}

/// Differences found so far and the number of compared values.
#[derive(Default)]
struct Tally {
    compared: u64,
    states: u64,
}

impl Tally {
    fn check(&mut self, what: impl Fn() -> String, rust: &[i32], cpp: &[i32]) {
        self.states += 1;
        self.compared += rust.len().max(cpp.len()) as u64;
        if rust != cpp {
            let at = rust
                .iter()
                .zip(cpp)
                .position(|(a, b)| a != b)
                .unwrap_or(rust.len().min(cpp.len()));
            let lo = at.saturating_sub(6);
            panic!(
                "{}: state differs at {at} (len rust {} cpp {})\n rust {:?}\n  cpp {:?}",
                what(),
                rust.len(),
                cpp.len(),
                &rust[lo..(at + 6).min(rust.len())],
                &cpp[lo..(at + 6).min(cpp.len())]
            );
        }
    }
}

// ---------------------------------------------------------------------------
// tuning, helpers, prng, teams

fn random_float(rng: &mut Rng) -> f32 {
    match rng.below(8) {
        0 => f32::from_bits(rng.next_u64() as u32),
        1 => pick(
            rng,
            &[
                f32::NAN,
                f32::INFINITY,
                -f32::INFINITY,
                0.0,
                -0.0,
                3e7,
                -3e7,
                2.1474836e7,
            ],
        ),
        2 => rng.below(2000) as f32 - 1000.0,
        _ => (rng.below(1_000_000) as f32 - 500_000.0) / 997.0,
    }
}

#[test]
fn tuning_and_helpers_match_cpp() {
    let _g = CPP.lock().unwrap_or_else(|e| e.into_inner());
    let mut rng = Rng::new(0x7e57_0001);
    let mut t = Tally::default();

    let mut cpp_def = [0i32; 64];
    let n = unsafe { cpp_game_tuning_default(cpp_def.as_mut_ptr()) } as usize;
    t.check(
        || "tuning defaults".into(),
        TuningParams::default().network_array(),
        &cpp_def[..n],
    );

    for k in 0..20000 {
        let mut rust = TuningParams::default();
        let mut cpp = cpp_def;
        for _ in 0..3 {
            let index = rand_range(&mut rng, -2, TuningParams::num() + 1);
            let value = random_float(&mut rng);
            let r = rust.set(index, value) as i32;
            let c = unsafe { cpp_game_tuning_set(cpp.as_mut_ptr(), index, value) };
            t.check(|| format!("tuning set {k} {index} {value}"), &[r], &[c]);
        }
        let name_index = rng.below(TUNING_NAMES.len() as u64 + 3) as usize;
        let mut name = TUNING_NAMES
            .get(name_index)
            .copied()
            .unwrap_or("nonexistent")
            .to_string();
        if chance(&mut rng, 30) {
            name = name.to_uppercase();
        }
        let value = random_float(&mut rng);
        let cname = CString::new(name.clone()).unwrap();
        let r = rust.set_by_name(&name, value) as i32;
        let c = unsafe { cpp_game_tuning_set_name(cpp.as_mut_ptr(), cname.as_ptr(), value) };
        t.check(|| format!("tuning set_name {name}"), &[r], &[c]);
        t.check(
            || format!("tuning array {k}"),
            rust.network_array(),
            &cpp[..n],
        );
        let mut cv = 0.0f32;
        let c = unsafe { cpp_game_tuning_get_name(cpp.as_ptr(), cname.as_ptr(), &mut cv) };
        let r = rust.get_by_name(&name);
        t.check(
            || format!("tuning get {name}"),
            &[r.is_some() as i32, fb(r.unwrap_or(0.0))],
            &[c, if c != 0 { fb(cv) } else { 0 }],
        );
        for w in 0..NUM_WEAPONS {
            let c = unsafe { cpp_game_tuning_fire_delay(cpp.as_ptr(), w) };
            t.check(
                || format!("fire delay {w}"),
                &[fb(rust.weapon_fire_delay(w))],
                &[fb(c)],
            );
        }
    }

    for _ in 0..50000 {
        let (v, s, r, c) = (
            random_float(&mut rng).abs(),
            random_float(&mut rng),
            random_float(&mut rng),
            random_float(&mut rng),
        );
        let cpp = unsafe { cpp_game_velocity_ramp(v, s, r, c) };
        t.check(
            || format!("velocity_ramp {v} {s} {r} {c}"),
            &[nan_canon(gamecore::velocity_ramp(v, s, r, c))],
            &[nan_canon(cpp)],
        );
        let a: Vec<f32> = (0..7).map(|_| random_float(&mut rng)).collect();
        let mut out = [0f32; 2];
        unsafe { cpp_game_calc_pos(a[0], a[1], a[2], a[3], a[4], a[5], a[6], out.as_mut_ptr()) };
        let r = gamecore::calc_pos(
            Vec2::new(a[0], a[1]),
            Vec2::new(a[2], a[3]),
            a[4],
            a[5],
            a[6],
        );
        // NaN sign/payload depends on the operand order the compiler picks, not on
        // the expression: compare NaNs as equal.
        let nan = |f: f32| if f.is_nan() { fb(f32::NAN) } else { fb(f) };
        t.check(
            || format!("calc_pos {a:?}"),
            &[nan(r.x), nan(r.y)],
            &[nan(out[0]), nan(out[1])],
        );
    }

    for prev in -70..70 {
        for cur in -70..70 {
            let mut out = [0i32; 2];
            unsafe { cpp_game_count_input(prev, cur, out.as_mut_ptr()) };
            let r = gamecore::count_input(prev, cur);
            t.check(
                || format!("count_input {prev} {cur}"),
                &[r.presses, r.releases],
                &out,
            );
        }
    }

    for _ in 0..300 {
        let (s0, s1) = (rng.next_u64(), rng.next_u64());
        let mut out = vec![0u32; 200];
        let mut desc = [0 as c_char; 64];
        unsafe { cpp_game_prng(s0, s1, 200, out.as_mut_ptr(), desc.as_mut_ptr()) };
        let mut p = Prng::new();
        assert_eq!(p.description(), "pcg-xsh-rr:unseeded");
        p.seed([s0, s1]);
        let r: Vec<i32> = (0..200).map(|_| p.random_bits() as i32).collect();
        let c: Vec<i32> = out.iter().map(|&x| x as i32).collect();
        t.check(|| "prng bits".into(), &r, &c);
        let cdesc = unsafe { std::ffi::CStr::from_ptr(desc.as_ptr()) }
            .to_str()
            .unwrap();
        assert_eq!(p.description(), cdesc);
        t.compared += 1;
    }

    for sv_team in 0..4 {
        for _ in 0..50 {
            let mut ops = Vec::new();
            for _ in 0..400 {
                let k = rng.below(7) as i32;
                let a = rng.below(MAXC as u64) as i32;
                let b = match k {
                    0 => {
                        let r = rng.below(129) as i32;
                        pick(&mut rng, &[0, 0, 1, 2, 3, 128, r])
                    }
                    1 => rng.below(2) as i32,
                    _ => rng.below(MAXC as u64) as i32,
                };
                ops.extend([k, a, b]);
            }
            let mut out = vec![0i32; 400];
            unsafe { cpp_game_teams(sv_team, ops.as_ptr(), 400, out.as_mut_ptr()) };
            let mut teams = TeamsCore::new(sv_team);
            let r: Vec<i32> = ops
                .chunks(3)
                .map(|o| match o[0] {
                    0 => {
                        teams.set_team(o[1], o[2]);
                        0
                    }
                    1 => {
                        teams.set_solo(o[1], o[2] != 0);
                        0
                    }
                    2 => teams.same_team(o[1], o[2]) as i32,
                    3 => teams.can_keep_hook(o[1], o[2]) as i32,
                    4 => teams.can_collide(o[1], o[2]) as i32,
                    5 => teams.get_solo(o[1]) as i32,
                    _ => teams.team(o[1]),
                })
                .collect();
            t.check(|| format!("teams sv_team={sv_team}"), &r, &out);
        }
    }
    eprintln!(
        "tuning/helpers/prng/teams: {} values in {} comparisons, 0 differences",
        t.compared, t.states
    );
}

// ---------------------------------------------------------------------------
// character cores in a CWorldCore

fn random_tuning(rng: &mut Rng) -> TuningParams {
    let mut t = TuningParams::default();
    if chance(rng, 50) {
        return t;
    }
    let changes: [(&str, &[f32]); 33] = [
        ("laser_bounce_cost", &[0.0, 50.0]),
        ("laser_bounce_num", &[1000.0, 1.0, 3.0]),
        ("laser_bounce_delay", &[150.0, 0.0, 400.0]),
        ("laser_reach", &[800.0, 300.0, 5.0]),
        ("shotgun_strength", &[10.0, 3.0, -5.0]),
        ("explosion_strength", &[6.0, 12.0, 0.5]),
        ("hammer_strength", &[1.0, 3.0]),
        ("jetpack_strength", &[400.0, 0.0, 1000.0]),
        ("gun_speed", &[2200.0, 800.0]),
        ("gun_curvature", &[1.25, 0.0, 5.0]),
        ("grenade_speed", &[1000.0, 600.0]),
        ("grenade_curvature", &[7.0, 0.0]),
        ("grenade_lifetime", &[2.0, 0.3]),
        ("gun_lifetime", &[2.0, 0.1]),
        ("grenade_fire_delay", &[500.0, 100.0]),
        ("hammer_hit_fire_delay", &[320.0, 50.0]),
        ("gravity", &[0.5, 0.25, 1.0, 0.0, -0.5]),
        ("hook_length", &[380.0, 200.0, 800.0]),
        ("hook_fire_speed", &[80.0, 40.0, 150.0]),
        ("hook_drag_accel", &[3.0, 6.0, 0.5]),
        ("hook_drag_speed", &[15.0, 30.0]),
        ("ground_control_speed", &[10.0, 20.0]),
        ("air_control_speed", &[5.0, 12.0]),
        ("ground_jump_impulse", &[13.2, 20.0]),
        ("air_jump_impulse", &[12.0, 0.0, 16.0]),
        ("player_collision", &[1.0, 0.0]),
        ("player_hooking", &[1.0, 0.0]),
        ("velramp_start", &[550.0, 100.0]),
        ("velramp_curvature", &[1.4, 1.0, 2.0]),
        ("hook_duration", &[1.25, 0.5, 3.0]),
        ("ground_elasticity_x", &[0.0, 0.5, 1.0]),
        ("ground_elasticity_y", &[0.0, 0.5, 2.0]),
        ("ground_friction", &[0.5, 0.9]),
    ];
    for _ in 0..rand_range(rng, 1, 4) {
        let (name, vals) = changes[rng.below(changes.len() as u64) as usize];
        let v = pick(rng, vals);
        t.set_by_name(name, v);
    }
    t
}

fn random_input(
    rng: &mut Rng,
    prev: &NetObjPlayerInput,
    others: &[Vec2],
    me: Vec2,
) -> NetObjPlayerInput {
    let mut i = *prev;
    if chance(rng, 12) {
        i.direction = rand_range(rng, -1, 1);
    }
    if chance(rng, 15) {
        i.jump = (i.jump == 0) as i32;
    }
    if chance(rng, 10) {
        i.hook = (i.hook == 0) as i32;
    }
    if chance(rng, 20) {
        if !others.is_empty() && chance(rng, 60) {
            let o = others[rng.below(others.len() as u64) as usize];
            i.target_x = (o.x - me.x) as i32 + rand_range(rng, -20, 20);
            i.target_y = (o.y - me.y) as i32 + rand_range(rng, -20, 20);
        } else if chance(rng, 3) {
            i.target_x = 0;
            i.target_y = 0;
        } else {
            i.target_x = rand_range(rng, -400, 400);
            i.target_y = rand_range(rng, -400, 400);
        }
    }
    if chance(rng, 15) {
        i.fire = (i.fire + 1) & INPUT_STATE_MASK;
    }
    if chance(rng, 3) {
        i.wanted_weapon = rand_range(rng, 0, 7);
    }
    if chance(rng, 3) {
        i.next_weapon = (i.next_weapon + rand_range(rng, 1, 3)) & INPUT_STATE_MASK;
    }
    if chance(rng, 3) {
        i.prev_weapon = (i.prev_weapon + rand_range(rng, 1, 3)) & INPUT_STATE_MASK;
    }
    i.player_flags = if chance(rng, 3) {
        pick(
            rng,
            &[PLAYERFLAG_CHATTING, PLAYERFLAG_SPEC_CAM, PLAYERFLAG_PLAYING],
        )
    } else {
        PLAYERFLAG_PLAYING
    };
    i
}

fn input_ints(i: &NetObjPlayerInput) -> &[i32] {
    as_ints(i)
}

struct CoreSim {
    cw: CoreWorld,
    ext: Vec<(usize, CharacterCore)>,
    teams: TeamsCore,
    cpp: *mut c_void,
    ids: Vec<(usize, bool)>,
    /// External cores whose world pointer is null.
    no_world: Vec<usize>,
}

impl Drop for CoreSim {
    fn drop(&mut self) {
        unsafe { cpp_game_cw_free(self.cpp) };
    }
}

impl CoreSim {
    fn core(&self, id: usize, ext: bool) -> &CharacterCore {
        if ext {
            &self.ext.iter().find(|e| e.0 == id).unwrap().1
        } else {
            self.cw.characters[id].as_ref().unwrap()
        }
    }
    fn core_mut(&mut self, id: usize, ext: bool) -> &mut CharacterCore {
        if ext {
            &mut self.ext.iter_mut().find(|e| e.0 == id).unwrap().1
        } else {
            self.cw.characters[id].as_mut().unwrap()
        }
    }
    /// Runs one core operation on both sides (0 Tick, 1 TickDeferred, 2 Move,
    /// 3 Quantize, 4 SetHookedPlayer).
    fn op(&mut self, col: &Collision, id: usize, ext: bool, op: i32, a: i32, b: i32) {
        unsafe { cpp_game_cw_op(self.cpp, id as i32, ext as i32, op, a, b) };
        let CoreSim {
            cw,
            ext: exts,
            teams,
            ..
        } = self;
        let no_world = ext && self.no_world.contains(&id);
        let mut env = CoreEnv {
            collision: col,
            teams: Some(teams),
            world: if no_world {
                None
            } else {
                Some((&mut cw.core, &mut cw.characters))
            },
            anti_ping: None,
        };
        if ext {
            let c = &mut exts.iter_mut().find(|e| e.0 == id).unwrap().1;
            match op {
                0 => c.tick(&mut env, a != 0, b != 0),
                1 => c.tick_deferred(&mut env),
                2 => c.move_(&mut env),
                3 => c.quantize(),
                _ => {
                    let slots = env.world.as_mut().map(|(_, s)| &mut **s);
                    c.set_hooked_player(a, slots);
                }
            }
        } else {
            match op {
                0 => slot::tick(&mut env, id, a != 0, b != 0),
                1 => slot::tick_deferred(&mut env, id),
                2 => slot::move_(&mut env, id),
                3 => cw.characters[id].as_mut().unwrap().quantize(),
                _ => slot::set_hooked_player(&mut env, id, a),
            }
        }
    }
    fn compare(&self, t: &mut Tally, what: &dyn Fn() -> String) {
        for &(id, ext) in &self.ids {
            let mut r = Vec::new();
            dump_core(&mut r, self.core(id, ext));
            let c =
                cpp_dump(|p, m| unsafe { cpp_game_cw_dump(self.cpp, id as i32, ext as i32, p, m) });
            t.check(|| format!("{} core {id} ext={ext}", what()), &r, &c);
        }
        let mut r = Vec::new();
        dump_switchers(&mut r, &self.cw.core.switchers);
        let c = cpp_dump(|p, m| unsafe { cpp_game_cw_dump_switchers(self.cpp, p, m) });
        t.check(|| format!("{} switchers", what()), &r, &c);
    }
}

/// Loads a core state into the C++ core (via the dump layout).
fn core_state(c: &CharacterCore) -> Vec<i32> {
    let mut v = Vec::new();
    dump_core(&mut v, c);
    v
}

fn run_core_world(map: &mut Both, rng: &mut Rng, ticks: u32, t: &mut Tally) {
    let cfg = Cfg::random(rng);
    cfg.apply_cpp();
    map.rust.config.old_teleport_hook = cfg.old_tele_hook;
    map.rust.config.old_teleport_weapons = cfg.old_tele_weapons;
    let col = &map.rust;
    let mut sim = CoreSim {
        cw: CoreWorld::default(),
        ext: Vec::new(),
        teams: TeamsCore::new(cfg.game.sv_team),
        cpp: unsafe { cpp_game_cw_new(map.cpp) },
        ids: Vec::new(),
        no_world: Vec::new(),
    };
    let highest = unsafe { cpp_game_map_highest_switch(map.cpp) };
    assert_eq!(highest, col.highest_switch_number);
    sim.cw.core.init_switchers(highest);
    unsafe { cpp_game_cw_init_switchers(sim.cpp, highest) };
    if chance(rng, 50) {
        let (s0, s1) = (rng.next_u64(), rng.next_u64());
        let mut p = Prng::new();
        p.seed([s0, s1]);
        sim.cw.core.prng = Some(p);
        unsafe { cpp_game_cw_seed(sim.cpp, s0, s1) };
    }

    let n = rand_range(rng, 2, 8) as usize;
    let mut used = Vec::new();
    while used.len() < n {
        let id = if chance(rng, 50) {
            rng.below(8)
        } else {
            rng.below(MAXC as u64)
        } as usize;
        if !used.contains(&id) {
            used.push(id);
        }
    }
    for &id in &used {
        let ext = chance(rng, 20);
        let mut c = CharacterCore::default();
        c.reset(None);
        c.init();
        c.id = if ext && chance(rng, 30) {
            -1
        } else {
            id as i32
        };
        c.pos = free_spot(rng, col);
        c.hook_pos = c.pos;
        c.solo = chance(rng, 8);
        c.super_ = chance(rng, 5);
        c.collision_disabled = chance(rng, 8);
        c.hook_hit_disabled = chance(rng, 8);
        c.endless_hook = chance(rng, 10);
        c.endless_jump = chance(rng, 10);
        c.jetpack = chance(rng, 10);
        c.jumps = pick(rng, &[2, 2, 2, -1, 0, 1, 3, 5]);
        c.tuning = random_tuning(rng);
        c.input.target_x = rand_range(rng, -200, 200);
        c.input.target_y = rand_range(rng, -200, 200);
        let state = core_state(&c);
        let no_world = ext && chance(rng, 30);
        if no_world {
            sim.no_world.push(id);
        }
        let kind = if no_world { 2 } else { ext as i32 };
        unsafe { cpp_game_cw_add(sim.cpp, id as i32, kind, state.as_ptr()) };
        if ext {
            sim.ext.push((id, c));
        } else {
            sim.cw.characters[id] = Some(c);
        }
        sim.ids.push((id, ext));
        let team = pick(rng, &[0, 0, 0, 1, 2, 128]);
        sim.teams.set_team(id as i32, team);
        unsafe { cpp_game_cw_set_team(sim.cpp, id as i32, team) };
        if chance(rng, 10) {
            sim.teams.set_solo(id as i32, true);
            unsafe { cpp_game_cw_set_solo(sim.cpp, id as i32, 1) };
        }
    }
    let name = map.name.clone();
    sim.compare(t, &|| format!("{name} init"));

    let separate_deferred = chance(rng, 40);
    let mut inputs: Vec<NetObjPlayerInput> = vec![NetObjPlayerInput::default(); sim.ids.len()];
    for tick in 0..ticks {
        let positions: Vec<Vec2> = sim.ids.iter().map(|&(id, e)| sim.core(id, e).pos).collect();
        for (k, &(id, ext)) in sim.ids.clone().iter().enumerate() {
            inputs[k] = random_input(rng, &inputs[k], &positions, positions[k]);
            sim.core_mut(id, ext).input = inputs[k];
            unsafe {
                cpp_game_cw_set_input(
                    sim.cpp,
                    id as i32,
                    ext as i32,
                    input_ints(&inputs[k]).as_ptr(),
                )
            };
            if chance(rng, 1) {
                let tune = random_tuning(rng);
                sim.core_mut(id, ext).tuning = tune;
                unsafe {
                    cpp_game_cw_set_tuning(
                        sim.cpp,
                        id as i32,
                        ext as i32,
                        tune.network_array().as_ptr(),
                    )
                };
            }
            if chance(rng, 2) {
                // a snapshot of this core, possibly with another hooked player
                let mut obj = NetObjCharacterCore::default();
                sim.core(id, ext).write(&mut obj);
                let mut cobj = [0i32; 15];
                unsafe { cpp_game_cw_write(sim.cpp, id as i32, ext as i32, cobj.as_mut_ptr()) };
                t.check(|| format!("{name} write {tick}"), as_ints(&obj), &cobj);
                if chance(rng, 50) {
                    obj.hooked_player = if chance(rng, 50) {
                        sim.ids[rng.below(sim.ids.len() as u64) as usize].0 as i32
                    } else {
                        -1
                    };
                    obj.hook_state = pick(rng, &[-1, 0, 1, 4, 5]);
                    obj.vel_x = obj.vel_x.wrapping_add(rand_range(rng, -500, 500));
                }
                unsafe { cpp_game_cw_read(sim.cpp, id as i32, ext as i32, as_ints(&obj).as_ptr()) };
                if ext {
                    let no_world = sim.no_world.contains(&id);
                    let CoreSim { cw, ext: exts, .. } = &mut sim;
                    let c = &mut exts.iter_mut().find(|e| e.0 == id).unwrap().1;
                    c.read(
                        &obj,
                        if no_world {
                            None
                        } else {
                            Some(&mut cw.characters)
                        },
                    );
                } else {
                    let CoreSim { cw, teams, .. } = &mut sim;
                    let mut env = CoreEnv {
                        collision: col,
                        teams: Some(teams),
                        world: Some((&mut cw.core, &mut cw.characters)),
                        anti_ping: None,
                    };
                    slot::read(&mut env, id, &obj);
                }
            }
            if chance(rng, 1) {
                let ddnet = NetObjDDNetCharacter {
                    flags: (rng.next_u64() as i32)
                        & ((1 << 26) - 1)
                        & !(CHARACTERFLAG_SUPER * chance(rng, 80) as i32),
                    freeze_end: pick(rng, &[0, 0, -1, tick as i32 + 30]),
                    jumps: pick(rng, &[2, 1, 0, -1, 3]),
                    jumped_total: pick(rng, &[-1, 0, 1, 2]),
                    ninja_activation_tick: pick(rng, &[-1, tick as i32]),
                    freeze_start: pick(rng, &[-1, tick as i32]),
                    ..NetObjDDNetCharacter::default()
                };
                sim.core_mut(id, ext).read_ddnet(&ddnet);
                unsafe {
                    cpp_game_cw_read_ddnet(sim.cpp, id as i32, ext as i32, as_ints(&ddnet).as_ptr())
                };
            }
        }
        if chance(rng, 3) && highest > 0 {
            let number = rand_range(rng, 0, highest);
            let team = pick(rng, &[0, 1, 2]);
            let status = chance(rng, 50);
            sim.cw.core.switchers[number as usize].status[team] = status;
            unsafe { cpp_game_cw_set_switch(sim.cpp, number, team as i32, status as i32) };
        }
        let use_input = !chance(rng, 5);
        for &(id, ext) in &sim.ids.clone() {
            sim.op(col, id, ext, 0, use_input as i32, !separate_deferred as i32);
        }
        if separate_deferred {
            for &(id, ext) in &sim.ids.clone() {
                sim.op(col, id, ext, 1, 0, 0);
            }
        }
        for &(id, ext) in &sim.ids.clone() {
            sim.op(col, id, ext, 2, 0, 0);
            sim.op(col, id, ext, 3, 0, 0);
        }
        sim.compare(t, &|| format!("{name} tick {tick}"));
    }
}

#[test]
fn character_cores_match_cpp() {
    let _g = CPP.lock().unwrap_or_else(|e| e.into_inner());
    let mut rng = Rng::new(0x7e57_0002);
    let mut maps = test_maps(&mut rng, 6);
    let mut t = Tally::default();
    let mut ticks = 0;
    for map in &mut maps {
        for _ in 0..3 {
            let n = 1500;
            run_core_world(map, &mut rng, n, &mut t);
            ticks += n;
        }
    }
    eprintln!(
        "character cores: {} maps, {ticks} world ticks, {} core states / {} values compared, 0 differences",
        maps.len(),
        t.states,
        t.compared
    );
}

// ---------------------------------------------------------------------------
// prediction worlds

struct Side {
    rust: GameWorld,
    cpp: *mut c_void,
}

impl Drop for Side {
    fn drop(&mut self) {
        unsafe { cpp_game_gw_free(self.cpp) };
    }
}

fn world_config_ints(c: &WorldConfig) -> [i32; 14] {
    [
        c.is_ddrace as i32,
        c.is_vanilla as i32,
        c.is_fng as i32,
        c.infinite_ammo as i32,
        c.predict_tiles as i32,
        c.predict_freeze,
        c.predict_weapons as i32,
        c.predict_ddrace as i32,
        c.is_solo as i32,
        c.use_tune_zones as i32,
        c.bug_ddrace_input as i32,
        c.no_weak_hook_and_bounce as i32,
        c.predict_events as i32,
        c.old_laser as i32,
    ]
}

fn random_world_config(rng: &mut Rng) -> WorldConfig {
    let is_ddrace = chance(rng, 80);
    WorldConfig {
        is_ddrace,
        is_vanilla: !is_ddrace && chance(rng, 60),
        is_fng: chance(rng, 8),
        infinite_ammo: chance(rng, 50),
        predict_tiles: is_ddrace && chance(rng, 85),
        predict_freeze: pick(rng, &[1, 1, 0, 2]),
        predict_weapons: chance(rng, 90),
        predict_ddrace: is_ddrace,
        is_solo: chance(rng, 5),
        use_tune_zones: chance(rng, 50),
        bug_ddrace_input: chance(rng, 15),
        no_weak_hook_and_bounce: chance(rng, 50),
        predict_events: chance(rng, 70),
        old_laser: chance(rng, 20),
    }
}

/// Counters showing which paths the random streams reached.
#[derive(Default, Debug)]
struct Coverage {
    hooked_player_ticks: u64,
    frozen_ticks: u64,
    projectiles: u64,
    lasers: u64,
    pickups: u64,
    draggers: u64,
    doors: u64,
    plasmas: u64,
    events: u64,
}

struct WorldSim<'m> {
    map: &'m mut Both,
    rng: Rng,
    cfg: Cfg,
    tuning: Vec<TuningParams>,
    game: Side,
    pred: Side,
    ids: Vec<i32>,
    local: i32,
    dummy: i32,
    team_of: [i32; MAXC],
    solo_of: [bool; MAXC],
    inputs: Vec<NetObjPlayerInput>,
    doors: Vec<(i32, Vec2, Vec2)>,
    /// Characters spawn close to each other (and carry ninja more often).
    crowd: bool,
    tally: Tally,
    cov: Coverage,
    ticks: u64,
}

impl WorldSim<'_> {
    fn new_side(
        map: &Both,
        cfg: &Cfg,
        wc: &WorldConfig,
        tuning: &[TuningParams],
        highest: i32,
    ) -> Side {
        let cpp = unsafe { cpp_game_gw_new(map.cpp) };
        for (z, t) in tuning.iter().enumerate() {
            unsafe { cpp_game_gw_set_tuning(cpp, z as i32, t.network_array().as_ptr()) };
        }
        unsafe { cpp_game_gw_set_world_config(cpp, world_config_ints(wc).as_ptr()) };
        unsafe { cpp_game_gw_init_switchers(cpp, highest) };
        let mut rust = GameWorld::new(cfg.game.sv_team);
        rust.world_config = *wc;
        rust.core.init_switchers(highest);
        Side { rust, cpp }
    }

    fn ctx<'a>(map: &'a mut Both, tuning: &'a [TuningParams], cfg: &'a Cfg) -> WorldCtx<'a> {
        WorldCtx {
            collision: &mut map.rust,
            tuning,
            config: &cfg.game,
        }
    }

    fn compare(&mut self, pred: bool, what: &str) {
        let side = if pred { &self.pred } else { &self.game };
        let r = dump_world(&side.rust);
        let c = cpp_dump(|p, m| unsafe { cpp_game_gw_dump(side.cpp, p, m) });
        let name = &self.map.name;
        self.tally.check(
            || format!("{name} {} {what}", if pred { "pred" } else { "game" }),
            &r,
            &c,
        );
        let rh = door_hash(&self.map.rust);
        let ch = unsafe { cpp_game_map_door_hash(self.map.cpp) };
        self.tally.check(
            || format!("{name} door collision {what}"),
            &[rh as i32],
            &[ch as i32],
        );
        // coverage
        let w = &side.rust;
        for id in w.entities(renet_game::prediction::ENTTYPE_CHARACTER) {
            if let EntityKind::Character(c) = &w.entity(id).kind {
                self.cov.hooked_player_ticks += (c.core.hooked_player() != -1) as u64;
                self.cov.frozen_ticks += (c.freeze_time > 0) as u64;
            }
        }
        self.cov.projectiles += w.entities(renet_game::prediction::ENTTYPE_PROJECTILE).len() as u64;
        self.cov.lasers += w.entities(renet_game::prediction::ENTTYPE_LASER).len() as u64;
        self.cov.pickups += w.entities(renet_game::prediction::ENTTYPE_PICKUP).len() as u64;
        self.cov.draggers += w.entities(renet_game::prediction::ENTTYPE_DRAGGER).len() as u64;
        self.cov.doors += w.entities(renet_game::prediction::ENTTYPE_DOOR).len() as u64;
        self.cov.plasmas += w.entities(renet_game::prediction::ENTTYPE_PLASMA).len() as u64;
        self.cov.events += w.predicted_events.len() as u64;
    }

    fn snapshot(&mut self) {
        let rng = &mut self.rng;
        let tick = self.game.rust.game_tick;
        // teams
        if chance(rng, 10) {
            let id = self.ids[rng.below(self.ids.len() as u64) as usize] as usize;
            self.team_of[id] = pick(rng, &[0, 0, 1, 2, 128]);
            self.solo_of[id] = chance(rng, 10);
        }
        let mut teams_ints = vec![0i32; MAXC * 2];
        let mut teams = TeamsCore::new(self.cfg.game.sv_team);
        for i in 0..MAXC {
            teams_ints[i] = self.team_of[i];
            teams_ints[MAXC + i] = self.solo_of[i] as i32;
            teams.set_team(i as i32, self.team_of[i]);
            teams.set_solo(i as i32, self.solo_of[i]);
        }
        unsafe { cpp_game_gw_net_begin(self.game.cpp, teams_ints.as_ptr(), self.local) };
        self.game.rust.net_obj_begin(teams, self.local);

        let col = &self.map.rust;
        let mut chars = Vec::new();
        for (k, &id) in self.ids.iter().enumerate() {
            if !chance(rng, 92) {
                continue;
            }
            let mut core = NetObjCharacterCore {
                tick,
                ..NetObjCharacterCore::default()
            };
            if let Some(c) = self.game.rust.character(id) {
                c.core.write(&mut core);
                if chance(rng, 30) {
                    core.x = core.x.wrapping_add(rand_range(rng, -40, 40));
                    core.y = core.y.wrapping_add(rand_range(rng, -40, 40));
                    core.vel_x = core.vel_x.wrapping_add(rand_range(rng, -1500, 1500));
                    core.vel_y = core.vel_y.wrapping_add(rand_range(rng, -1500, 1500));
                }
                if chance(rng, 10) {
                    core.hooked_player = if chance(rng, 50) {
                        self.ids[rng.below(self.ids.len() as u64) as usize]
                    } else {
                        -1
                    };
                    core.hook_state = pick(rng, &[-1, 0, 2, 4, 5]);
                    core.hook_tick = rand_range(rng, 0, 70);
                }
            } else {
                let mut p = free_spot(rng, col);
                if self.crowd && !chars.is_empty() {
                    let (_, other, _, _): &(
                        i32,
                        NetObjCharacter,
                        Option<NetObjDDNetCharacter>,
                        i32,
                    ) = &chars[rng.below(chars.len() as u64) as usize];
                    let q = Vec2::new(
                        other
                            .character_core
                            .x
                            .wrapping_add(rand_range(rng, -60, 60)) as f32,
                        other
                            .character_core
                            .y
                            .wrapping_add(rand_range(rng, -60, 60)) as f32,
                    );
                    if !col.test_box(q, Vec2::new(28.0, 28.0)) {
                        p = q;
                    }
                }
                core.x = p.x as i32;
                core.y = p.y as i32;
                core.hooked_player = -1;
                core.angle = rand_range(rng, -804, 804);
                core.direction = rand_range(rng, -1, 1);
                core.jumped = rand_range(rng, 0, 3);
            }
            let weapon = pick(rng, &[-1, 0, 1, 1, 2, 3, 4, 5]);
            let ch = NetObjCharacter {
                character_core: core,
                player_flags: PLAYERFLAG_PLAYING,
                health: 10,
                armor: 0,
                ammo_count: rand_range(rng, -1, 10),
                weapon: if chance(rng, 60) {
                    self.game
                        .rust
                        .character(id)
                        .map_or(weapon, |c| c.core.active_weapon)
                } else {
                    weapon
                },
                emote: rand_range(rng, 0, 5),
                attack_tick: tick - rand_range(rng, 0, 80),
            };
            let ext = chance(rng, 75).then(|| {
                let mut flags = CHARACTERFLAG_WEAPON_HAMMER | CHARACTERFLAG_WEAPON_GUN;
                for (f, p) in [
                    (CHARACTERFLAG_WEAPON_SHOTGUN, 70),
                    (CHARACTERFLAG_WEAPON_GRENADE, 70),
                    (CHARACTERFLAG_WEAPON_LASER, 70),
                    (CHARACTERFLAG_WEAPON_NINJA, if self.crowd { 40 } else { 8 }),
                    (CHARACTERFLAG_SOLO, 4),
                    (CHARACTERFLAG_SUPER, 2),
                    (CHARACTERFLAG_JETPACK, 10),
                    (CHARACTERFLAG_ENDLESS_HOOK, 6),
                    (CHARACTERFLAG_ENDLESS_JUMP, 6),
                    (CHARACTERFLAG_COLLISION_DISABLED, 4),
                    (CHARACTERFLAG_HOOK_HIT_DISABLED, 4),
                    (CHARACTERFLAG_HAMMER_HIT_DISABLED, 4),
                    (CHARACTERFLAG_SHOTGUN_HIT_DISABLED, 4),
                    (CHARACTERFLAG_GRENADE_HIT_DISABLED, 4),
                    (CHARACTERFLAG_LASER_HIT_DISABLED, 4),
                    (CHARACTERFLAG_MOVEMENTS_DISABLED, 4),
                    (CHARACTERFLAG_IN_FREEZE, 10),
                    (CHARACTERFLAG_INVINCIBLE, 3),
                    (CHARACTERFLAG_TELEGUN_GUN, 5),
                ] {
                    if chance(rng, p) {
                        flags |= f;
                    }
                }
                NetObjDDNetCharacter {
                    flags,
                    freeze_end: if chance(rng, 80) {
                        0
                    } else if chance(rng, 80) {
                        tick + rand_range(rng, 1, 150)
                    } else {
                        -1
                    },
                    jumps: pick(rng, &[2, 2, 2, 1, 0, -1, 3]),
                    tele_checkpoint: rand_range(rng, 0, 3),
                    strong_weak_id: k as i32,
                    jumped_total: pick(rng, &[-1, 0, 1, 2]),
                    ninja_activation_tick: if chance(rng, 50) {
                        -1
                    } else {
                        tick - rand_range(rng, 0, 600)
                    },
                    freeze_start: if chance(rng, 50) {
                        -1
                    } else {
                        tick - rand_range(rng, 0, 100)
                    },
                    target_x: if chance(rng, 20) {
                        0
                    } else {
                        rand_range(rng, -300, 300)
                    },
                    target_y: if chance(rng, 20) {
                        0
                    } else {
                        rand_range(rng, -300, 300)
                    },
                    tune_zone_override: if chance(rng, 85) {
                        -1
                    } else {
                        rand_range(rng, 0, 3)
                    },
                }
            });
            let game_team = rand_range(rng, 0, 1);
            chars.push((id, ch, ext, game_team));
        }
        let mut objs: Vec<(i32, i32, Vec<i32>, Option<NetObjEntityEx>)> = Vec::new();
        let ex = |rng: &mut Rng| {
            chance(rng, 20).then(|| NetObjEntityEx {
                switch_number: rand_range(rng, 0, 5),
                layer: rand_range(rng, 0, 4),
                entity_class: rand_range(rng, 0, 10),
            })
        };
        // projectiles already predicted, sent back like the server would
        let w = &self.game.rust;
        for id in w.entities(renet_game::prediction::ENTTYPE_PROJECTILE) {
            if !chance(rng, 60) {
                continue;
            }
            let e = w.entity(id);
            let EntityKind::Projectile(p) = &e.kind else {
                unreachable!()
            };
            let d = p.data(&e.base);
            let obj_id = if e.base.id >= 0 {
                e.base.id
            } else {
                rand_range(rng, 0, 40)
            };
            let flags = (d.bouncing & 1) * PROJECTILEFLAG_BOUNCE_HORIZONTAL
                | ((d.bouncing >> 1) & 1) * PROJECTILEFLAG_BOUNCE_VERTICAL
                | (d.explosive as i32) * PROJECTILEFLAG_EXPLOSIVE
                | (d.freeze as i32) * PROJECTILEFLAG_FREEZE
                | PROJECTILEFLAG_NORMALIZE_VEL;
            if chance(rng, 50) {
                let o = NetObjDDNetProjectile {
                    x: (d.start_pos.x * 100.0) as i32,
                    y: (d.start_pos.y * 100.0) as i32,
                    vel_x: (d.start_vel.x * 1e6) as i32,
                    vel_y: (d.start_vel.y * 1e6) as i32,
                    type_: d.type_,
                    start_tick: d.start_tick,
                    owner: d.owner,
                    switch_number: d.switch_number,
                    tune_zone: d.tune_zone,
                    flags,
                };
                objs.push((
                    obj_id,
                    NETOBJTYPE_DDNETPROJECTILE,
                    as_ints(&o).to_vec(),
                    None,
                ));
            } else {
                let o = NetObjProjectile {
                    x: d.start_pos.x as i32,
                    y: d.start_pos.y as i32,
                    vel_x: (d.start_vel.x * 100.0) as i32,
                    vel_y: (d.start_vel.y * 100.0) as i32,
                    type_: d.type_,
                    start_tick: d.start_tick,
                };
                objs.push((obj_id, NETOBJTYPE_PROJECTILE, as_ints(&o).to_vec(), ex(rng)));
            }
        }
        // new projectiles of every kind
        for _ in 0..rand_range(rng, 0, 2) {
            let p = if !chars.is_empty() && chance(rng, 60) {
                let c = &chars[rng.below(chars.len() as u64) as usize]
                    .1
                    .character_core;
                Vec2::new(c.x as f32, c.y as f32)
            } else {
                free_spot(rng, col)
            };
            let a = rng.below(6283) as f32 / 1000.0;
            let type_ = pick(rng, &[1, 2, 3, 3]);
            let start_tick = tick - rand_range(rng, 0, 6);
            let obj_id = rand_range(rng, 0, 40);
            match rng.below(3) {
                0 => {
                    let o = NetObjProjectile {
                        x: p.x as i32,
                        y: p.y as i32,
                        vel_x: (a.cos() * 100.0) as i32,
                        vel_y: (a.sin() * 100.0) as i32,
                        type_,
                        start_tick,
                    };
                    objs.push((obj_id, NETOBJTYPE_PROJECTILE, as_ints(&o).to_vec(), ex(rng)));
                }
                1 => {
                    let owner = if chance(rng, 70) {
                        pick(rng, &self.ids)
                    } else {
                        rand_range(rng, 0, 255)
                    };
                    let data = owner
                        | (rand_range(rng, 0, 3) << 10)
                        | (chance(rng, 50) as i32) * LEGACYPROJECTILEFLAG_EXPLOSIVE
                        | (chance(rng, 20) as i32) * LEGACYPROJECTILEFLAG_FREEZE
                        | (chance(rng, 10) as i32) * LEGACYPROJECTILEFLAG_NO_OWNER;
                    let o = NetObjDDRaceProjectile {
                        x: (p.x * 100.0) as i32,
                        y: (p.y * 100.0) as i32,
                        angle: (a * 1000000.0) as i32,
                        data,
                        type_,
                        start_tick,
                    };
                    objs.push((
                        obj_id,
                        NETOBJTYPE_DDRACEPROJECTILE,
                        as_ints(&o).to_vec(),
                        ex(rng),
                    ));
                }
                _ => {
                    let owner = if chance(rng, 70) {
                        pick(rng, &self.ids)
                    } else {
                        -1
                    };
                    let o = NetObjDDNetProjectile {
                        x: (p.x * 100.0) as i32,
                        y: (p.y * 100.0) as i32,
                        vel_x: (a.cos() * 1e6) as i32,
                        vel_y: (a.sin() * 1e6) as i32,
                        type_,
                        start_tick,
                        owner,
                        switch_number: rand_range(rng, 0, 4),
                        tune_zone: rand_range(rng, 0, 3),
                        flags: rng.below(32) as i32 | PROJECTILEFLAG_NORMALIZE_VEL,
                    };
                    objs.push((
                        obj_id,
                        NETOBJTYPE_DDNETPROJECTILE,
                        as_ints(&o).to_vec(),
                        None,
                    ));
                }
            }
        }
        // lasers already predicted
        for id in w.entities(renet_game::prediction::ENTTYPE_LASER) {
            if !chance(rng, 60) {
                continue;
            }
            let e = w.entity(id);
            let EntityKind::Laser(l) = &e.kind else {
                unreachable!()
            };
            let d = l.data(&e.base);
            let mut to = d.to;
            if chance(rng, 30) {
                // stopped earlier than predicted
                to = d.from + (d.to - d.from) * 0.5;
            }
            let o = NetObjDDNetLaser {
                to_x: to.x as i32,
                to_y: to.y as i32,
                from_x: d.from.x as i32,
                from_y: d.from.y as i32,
                start_tick: d.start_tick,
                owner: d.owner,
                type_: d.type_,
                switch_number: 0,
                subtype: -1,
                flags: 0,
            };
            let obj_id = if e.base.id >= 0 {
                e.base.id
            } else {
                rand_range(rng, 0, 40)
            };
            objs.push((obj_id, NETOBJTYPE_DDNETLASER, as_ints(&o).to_vec(), None));
        }
        // doors (stable ids), draggers, plasma, other laser types
        for &(id, from, to) in &self.doors {
            if chance(rng, 90) {
                let o = NetObjDDNetLaser {
                    to_x: to.x as i32,
                    to_y: to.y as i32,
                    from_x: from.x as i32,
                    from_y: from.y as i32,
                    start_tick: 0,
                    owner: -1,
                    type_: LASERTYPE_DOOR,
                    switch_number: id % 3,
                    subtype: 0,
                    flags: 0,
                };
                objs.push((id, NETOBJTYPE_DDNETLASER, as_ints(&o).to_vec(), None));
            }
        }
        for k in 0..rand_range(rng, 0, 3) {
            let p = free_spot(rng, col);
            let type_ = pick(
                rng,
                &[
                    LASERTYPE_DRAGGER,
                    LASERTYPE_DRAGGER,
                    LASERTYPE_PLASMA,
                    LASERTYPE_PLASMA,
                    LASERTYPE_FREEZE,
                    LASERTYPE_GUN,
                    LASERTYPE_RIFLE,
                    LASERTYPE_SHOTGUN,
                    LASERTYPE_DOOR,
                ],
            );
            let target = if chance(rng, 80) {
                pick(rng, &self.ids)
            } else {
                -1
            };
            let a = rng.below(6283) as f32 / 1000.0;
            let len = rand_range(rng, 0, 300) as f32;
            let o = NetObjDDNetLaser {
                to_x: (p.x + a.cos() * len) as i32,
                to_y: (p.y + a.sin() * len) as i32,
                from_x: p.x as i32,
                from_y: p.y as i32,
                start_tick: tick - rand_range(rng, 0, 3),
                owner: target,
                type_,
                switch_number: rand_range(rng, -1, 4),
                subtype: rand_range(rng, -1, 6),
                flags: (chance(rng, 8) as i32) * LASERFLAG_NO_PREDICT,
            };
            objs.push((
                100 + (tick % 7) * 10 + k,
                NETOBJTYPE_DDNETLASER,
                as_ints(&o).to_vec(),
                ex(rng),
            ));
            if chance(rng, 20) {
                let o = NetObjLaser {
                    x: o.to_x,
                    y: o.to_y,
                    from_x: o.from_x,
                    from_y: o.from_y,
                    start_tick: o.start_tick,
                };
                objs.push((150 + k, NETOBJTYPE_LASER, as_ints(&o).to_vec(), ex(rng)));
            }
        }
        // pickups
        for k in 0..rand_range(rng, 0, 3) {
            let p = if !chars.is_empty() && chance(rng, 50) {
                let c = &chars[rng.below(chars.len() as u64) as usize]
                    .1
                    .character_core;
                Vec2::new(c.x as f32 + rand_range(rng, -20, 20) as f32, c.y as f32)
            } else {
                free_spot(rng, col)
            };
            let type_ = rand_range(rng, 0, 8);
            let subtype = rand_range(rng, -1, 5);
            let obj_id = 200 + k + (tick % 3) * 5;
            if chance(rng, 50) {
                let o = NetObjPickup {
                    x: p.x as i32,
                    y: p.y as i32,
                    type_,
                    subtype,
                };
                objs.push((obj_id, NETOBJTYPE_PICKUP, as_ints(&o).to_vec(), ex(rng)));
            } else {
                let o = NetObjDDNetPickup {
                    x: p.x as i32,
                    y: p.y as i32,
                    type_,
                    subtype,
                    switch_number: rand_range(rng, 0, 4),
                    flags: (chance(rng, 10) as i32) * PICKUPFLAG_NO_PREDICT,
                };
                objs.push((obj_id, NETOBJTYPE_DDNETPICKUP, as_ints(&o).to_vec(), None));
            }
        }

        let mut ctx = Self::ctx(self.map, &self.tuning, &self.cfg);
        for (id, ch, ext, game_team) in &chars {
            let is_local = *id == self.local || *id == self.dummy;
            unsafe {
                cpp_game_gw_net_char_add(
                    self.game.cpp,
                    *id,
                    as_ints(ch).as_ptr(),
                    ext.as_ref()
                        .map_or(std::ptr::null(), |e| as_ints(e).as_ptr()),
                    *game_team,
                    is_local as i32,
                )
            };
            self.game
                .rust
                .net_char_add(&mut ctx, *id, ch, ext.as_ref(), *game_team, is_local);
        }
        for (id, type_, data, ex) in &objs {
            unsafe {
                cpp_game_gw_net_obj_add(
                    self.game.cpp,
                    *id,
                    *type_,
                    data.as_ptr(),
                    ex.as_ref()
                        .map_or(std::ptr::null(), |e| as_ints(e).as_ptr()),
                )
            };
            let p1;
            let p2;
            let p3;
            let l1;
            let l2;
            let k1;
            let k2;
            let obj = match *type_ {
                NETOBJTYPE_PROJECTILE => {
                    p1 = from_ints::<NetObjProjectile>(data);
                    NetObj::Projectile(ProjectileObj::Projectile(&p1))
                }
                NETOBJTYPE_DDRACEPROJECTILE => {
                    p2 = from_ints::<NetObjDDRaceProjectile>(data);
                    NetObj::Projectile(ProjectileObj::DDRaceProjectile(&p2))
                }
                NETOBJTYPE_DDNETPROJECTILE => {
                    p3 = from_ints::<NetObjDDNetProjectile>(data);
                    NetObj::Projectile(ProjectileObj::DDNetProjectile(&p3))
                }
                NETOBJTYPE_LASER => {
                    l1 = from_ints::<NetObjLaser>(data);
                    NetObj::Laser(LaserObj::Laser(&l1))
                }
                NETOBJTYPE_DDNETLASER => {
                    l2 = from_ints::<NetObjDDNetLaser>(data);
                    NetObj::Laser(LaserObj::DDNetLaser(&l2))
                }
                NETOBJTYPE_PICKUP => {
                    k1 = from_ints::<NetObjPickup>(data);
                    NetObj::Pickup(PickupObj::Pickup(&k1))
                }
                _ => {
                    k2 = from_ints::<NetObjDDNetPickup>(data);
                    NetObj::Pickup(PickupObj::DDNetPickup(&k2))
                }
            };
            self.game.rust.net_obj_add(&mut ctx, *id, obj, ex.as_ref());
        }
        unsafe { cpp_game_gw_net_end(self.game.cpp) };
        self.game.rust.net_obj_end(&mut ctx);
    }

    fn apply_inputs(&mut self, pred: bool, tick: i32) {
        let rng = &mut self.rng;
        let side = if pred { &mut self.pred } else { &mut self.game };
        let mut ctx = WorldCtx {
            collision: &mut self.map.rust,
            tuning: &self.tuning,
            config: &self.cfg.game,
        };
        let positions: Vec<Vec2> = self
            .ids
            .iter()
            .filter_map(|&id| side.rust.character(id).map(|c| c.core.pos))
            .collect();
        let mut predicted = Vec::new();
        for (k, &id) in self.ids.iter().enumerate() {
            let me = side
                .rust
                .character(id)
                .map(|c| c.core.pos)
                .unwrap_or_default();
            let local = id == self.local || id == self.dummy;
            if !local && !chance(rng, 5) {
                continue;
            }
            self.inputs[k] = random_input(rng, &self.inputs[k], &positions, me);
            let input = self.inputs[k];
            let c = unsafe { cpp_game_gw_input(side.cpp, id, 1, as_ints(&input).as_ptr()) };
            let r = side.rust.character_by_id(id);
            assert_eq!(c != 0, r.is_some());
            if let Some(e) = r {
                side.rust.on_direct_input(&mut ctx, e, &input);
                if local {
                    predicted.push((id, input));
                }
            }
        }
        unsafe { cpp_game_gw_set_tick(side.cpp, tick) };
        side.rust.game_tick = tick;
        for (id, input) in predicted {
            unsafe { cpp_game_gw_input(side.cpp, id, 0, as_ints(&input).as_ptr()) };
            let e = side.rust.character_by_id(id).unwrap();
            side.rust.on_predicted_input(e, &input);
        }
    }

    fn char_op(&mut self, pred: bool) {
        let rng = &mut self.rng;
        let id = pick(rng, &self.ids);
        let op = pick(rng, &[0, 1, 1, 2, 3, 4, 5, 6]);
        let a = if op == 5 {
            rand_range(rng, 0, 5)
        } else {
            rand_range(rng, 0, 1)
        };
        let side = if pred { &mut self.pred } else { &mut self.game };
        let mut ctx = WorldCtx {
            collision: &mut self.map.rust,
            tuning: &self.tuning,
            config: &self.cfg.game,
        };
        let c = unsafe { cpp_game_gw_char_op(side.cpp, id, op, a) };
        let Some(e) = side.rust.character_by_id(id) else {
            assert_eq!(c, 0);
            return;
        };
        assert_eq!(c, 1);
        let w = &mut side.rust;
        match op {
            0 => w.destroy(&mut ctx, e),
            1 => {
                w.remove_entity(e);
                w.insert_entity(e, false);
            }
            2 => w.character_mut(id).unwrap().can_move_in_freeze = a != 0,
            3 => w.release_hooked(&mut ctx, id),
            4 => w.chr_reset_hook(&mut ctx, e),
            5 => w.chr_give_weapon(&mut ctx, e, a, false),
            _ => w.chr_give_all_weapons(&mut ctx, e),
        }
    }

    fn tick_side(&mut self, pred: bool) {
        let side = if pred { &mut self.pred } else { &mut self.game };
        let mut ctx = WorldCtx {
            collision: &mut self.map.rust,
            tuning: &self.tuning,
            config: &self.cfg.game,
        };
        unsafe { cpp_game_gw_tick(side.cpp) };
        side.rust.tick(&mut ctx);
        self.ticks += 1;
    }
}

fn run_prediction_world(map: &mut Both, seed: u64, ticks: i32) -> (Tally, Coverage, u64) {
    let mut rng = Rng::new(seed);
    let cfg = Cfg::random(&mut rng);
    cfg.apply_cpp();
    map.rust.config.old_teleport_hook = cfg.old_tele_hook;
    map.rust.config.old_teleport_weapons = cfg.old_tele_weapons;
    let wc = random_world_config(&mut rng);
    let mut tuning = vec![TuningParams::default(); 256];
    for t in tuning.iter_mut().take(4) {
        *t = random_tuning(&mut rng);
    }
    let highest = map.rust.highest_switch_number;
    let game = WorldSim::new_side(map, &cfg, &wc, &tuning, highest);
    let pred = WorldSim::new_side(map, &cfg, &wc, &tuning, highest);

    // door lasers: at door entities of the map (with their configured length) and random
    let mut doors = Vec::new();
    let col = &map.rust;
    for y in 0..col.height() {
        for x in 0..col.width() {
            for layer in [LAYER_GAME, LAYER_FRONT] {
                if layer == LAYER_FRONT && col.front_layer().is_none() {
                    continue;
                }
                if col.entity(x, y, layer) == ENTITY_DOOR {
                    let from = Vec2::new(x as f32 * 32.0 + 16.0, y as f32 * 32.0 + 16.0);
                    let a = rng.below(8) as f32 * std::f32::consts::FRAC_PI_4;
                    let to =
                        from + Vec2::new(a.sin(), a.cos()) * rand_range(&mut rng, 32, 200) as f32;
                    doors.push((300 + doors.len() as i32, to, from));
                    if chance(&mut rng, 50) {
                        // a second door from the same tile (game/front and switch layer doors)
                        let to = from
                            + Vec2::new(a.cos(), a.sin()) * rand_range(&mut rng, 32, 200) as f32;
                        doors.push((300 + doors.len() as i32, to, from));
                    }
                }
            }
        }
    }
    for _ in 0..rand_range(&mut rng, 0, 3) {
        let from = free_spot(&mut rng, col);
        let to = free_spot(&mut rng, col);
        doors.push((300 + doors.len() as i32, to, from));
    }

    let n = rand_range(&mut rng, 2, 7) as usize;
    let mut ids = Vec::new();
    while ids.len() < n {
        let id = if chance(&mut rng, 70) {
            rng.below(8)
        } else {
            rng.below(MAXC as u64)
        } as i32;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let local = ids[0];
    let dummy = if chance(&mut rng, 40) { ids[1] } else { -1 };
    let mut team_of = [0i32; MAXC];
    let mut solo_of = [false; MAXC];
    for &id in &ids {
        team_of[id as usize] = pick(&mut rng, &[0, 0, 0, 1, 128]);
        solo_of[id as usize] = chance(&mut rng, 5);
    }
    let start_tick = rand_range(&mut rng, 0, 100000);
    let mut sim = WorldSim {
        map,
        rng,
        cfg,
        tuning,
        game,
        pred,
        inputs: vec![NetObjPlayerInput::default(); ids.len()],
        ids,
        local,
        dummy,
        team_of,
        solo_of,
        doors,
        crowd: false,
        tally: Tally::default(),
        cov: Coverage::default(),
        ticks: 0,
    };
    sim.crowd = chance(&mut sim.rng, 40);
    sim.game.rust.game_tick = start_tick;
    unsafe { cpp_game_gw_set_tick(sim.game.cpp, start_tick) };

    let mut next_snap = 0;
    for step in 0..ticks {
        let tick = sim.game.rust.game_tick;
        if step >= next_snap {
            sim.snapshot();
            sim.compare(false, &format!("snapshot at {tick}"));
            next_snap = step + rand_range(&mut sim.rng, 1, 8);
            if chance(&mut sim.rng, 5) {
                // tuning change (zone 0 or a tune zone), as the server sends it
                let z = rand_range(&mut sim.rng, 0, 3) as usize;
                sim.tuning[z] = random_tuning(&mut sim.rng);
                unsafe {
                    cpp_game_gw_set_tuning(
                        sim.game.cpp,
                        z as i32,
                        sim.tuning[z].network_array().as_ptr(),
                    )
                };
            }
        }
        if chance(&mut sim.rng, 3) {
            sim.char_op(false);
            sim.compare(false, &format!("char op at {tick}"));
        }
        sim.apply_inputs(false, tick + 1);
        sim.tick_side(false);
        sim.compare(false, &format!("tick {}", tick + 1));

        if chance(&mut sim.rng, 30) {
            // the client's prediction: copy and run ahead
            unsafe { cpp_game_gw_copy(sim.pred.cpp, sim.game.cpp) };
            let WorldSim { game, pred, .. } = &mut sim;
            pred.rust.copy_world(&mut game.rust);
            sim.compare(true, &format!("copy at {}", tick + 1));
            if chance(&mut sim.rng, 20) {
                sim.char_op(true);
            }
            let ahead = rand_range(&mut sim.rng, 1, 10);
            for k in 1..=ahead {
                let t = tick + 1 + k;
                sim.apply_inputs(true, t);
                sim.tick_side(true);
                sim.compare(true, &format!("predicted tick {t}"));
            }
            sim.compare(false, "after prediction");
        }
    }
    (
        std::mem::take(&mut sim.tally),
        std::mem::take(&mut sim.cov),
        sim.ticks,
    )
}

#[test]
fn prediction_world_matches_cpp() {
    let _g = CPP.lock().unwrap_or_else(|e| e.into_inner());
    let mut rng = Rng::new(0x7e57_0003);
    let mut maps = test_maps(&mut rng, 8);
    let mut total = Tally::default();
    let mut cov = Coverage::default();
    let mut ticks = 0;
    let mut runs = 0;
    for (m, map) in maps.iter_mut().enumerate() {
        for r in 0..4 {
            let (t, c, n) = run_prediction_world(map, 0x9000 + (m * 16 + r) as u64, 600);
            total.compared += t.compared;
            total.states += t.states;
            cov.hooked_player_ticks += c.hooked_player_ticks;
            cov.frozen_ticks += c.frozen_ticks;
            cov.projectiles += c.projectiles;
            cov.lasers += c.lasers;
            cov.pickups += c.pickups;
            cov.draggers += c.draggers;
            cov.doors += c.doors;
            cov.plasmas += c.plasmas;
            cov.events += c.events;
            ticks += n;
            runs += 1;
        }
    }
    eprintln!(
        "prediction worlds: {} maps, {runs} runs, {ticks} world ticks, {} world states / {} values compared, 0 differences",
        maps.len(),
        total.states,
        total.compared
    );
    eprintln!("coverage (entity-ticks): {cov:?}");
}
