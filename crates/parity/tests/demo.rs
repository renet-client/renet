//! Differential tests for the `demo` module (demo recorder / player /
//! editor, ghost recorder / loader) against the original C++ compiled
//! through `cpp/demo.cpp` (+ `cpp/demo.list`).
//!
//! The C++ side has process-wide state (fake clock, storage root, event
//! log, snapshot deltas), so every test holds `LOCK`.

use renet_demo::player::KeyFrame;
use renet_demo::*;
use renet_parity::Rng;
use renet_snapshot::{Snapshot, SnapshotBuilder, SnapshotDelta, UuidResolver};
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct CInfoOut {
    last_update: i64,
    last_scan: i64,
    current_time: i64,
    paused: i32,
    live_demo: i32,
    live_playback: i32,
    speed: f32,
    first_tick: i32,
    current_tick: i32,
    last_tick: i32,
    num_timeline_markers: i32,
    timeline_markers: [i32; 64],
    next_tick: i32,
    previous_tick: i32,
    intra_tick: f32,
    intra_tick_since_prev: f32,
    tick_time: f32,
    live_state_updating: i32,
    live_state_failed_count: i32,
    live_state_unchanged_count: i32,
    is_playing: i32,
    sixup: i32,
    speed_index: i32,
    header: [u8; 176],
    markers: [u8; 260],
}

impl CInfoOut {
    fn zeroed() -> Self {
        CInfoOut {
            last_update: 0,
            last_scan: 0,
            current_time: 0,
            paused: 0,
            live_demo: 0,
            live_playback: 0,
            speed: 0.0,
            first_tick: 0,
            current_tick: 0,
            last_tick: 0,
            num_timeline_markers: 0,
            timeline_markers: [0; 64],
            next_tick: 0,
            previous_tick: 0,
            intra_tick: 0.0,
            intra_tick_since_prev: 0.0,
            tick_time: 0.0,
            live_state_updating: 0,
            live_state_failed_count: 0,
            live_state_unchanged_count: 0,
            is_playing: 0,
            sixup: 0,
            speed_index: 0,
            header: [0; 176],
            markers: [0; 260],
        }
    }

    /// Every field, floats as bits.
    fn key(&self) -> Vec<i64> {
        let mut v = vec![
            self.last_update,
            self.last_scan,
            self.current_time,
            self.paused as i64,
            self.live_demo as i64,
            self.live_playback as i64,
            self.speed.to_bits() as i64,
            self.first_tick as i64,
            self.current_tick as i64,
            self.last_tick as i64,
            self.num_timeline_markers as i64,
            self.next_tick as i64,
            self.previous_tick as i64,
            self.intra_tick.to_bits() as i64,
            self.intra_tick_since_prev.to_bits() as i64,
            self.tick_time.to_bits() as i64,
            self.live_state_updating as i64,
            self.live_state_failed_count as i64,
            self.live_state_unchanged_count as i64,
            self.is_playing as i64,
            self.sixup as i64,
            self.speed_index as i64,
        ];
        v.extend(self.timeline_markers.iter().map(|&m| m as i64));
        v.extend(self.header.iter().map(|&b| b as i64));
        v.extend(self.markers.iter().map(|&b| b as i64));
        v
    }
}

unsafe extern "C" {
    fn cpp_demo_init(root: *const c_char);
    fn cpp_demo_set_time(now: i64);
    fn cpp_demo_set_timestamp(ts: *const c_char);
    fn cpp_demo_delta_set_staticsize(sixup: c_int, ty: c_int, size: c_int);
    fn cpp_demo_delta_data_rate(sixup: c_int, ty: c_int) -> u64;
    fn cpp_demo_delta_data_updates(sixup: c_int, ty: c_int) -> u64;
    fn cpp_demo_build_snapshot(items: *const c_int, num: c_int, out: *mut u8) -> c_int;

    fn cpp_demo_rec_new(sixup: c_int, no_map_data: c_int) -> *mut c_void;
    fn cpp_demo_rec_free(p: *mut c_void);
    fn cpp_demo_rec_start(
        p: *mut c_void,
        filename: *const c_char,
        netversion: *const c_char,
        map: *const c_char,
        sha: *const u8,
        crc: c_uint,
        ty: *const c_char,
        map_size: c_uint,
        map_data: *const u8,
        map_mode: c_int,
        map_file: *const c_char,
        filter: c_int,
    ) -> c_int;
    fn cpp_demo_rec_snapshot(p: *mut c_void, tick: c_int, data: *const u8, size: c_int);
    fn cpp_demo_rec_message(p: *mut c_void, data: *const u8, size: c_int);
    fn cpp_demo_rec_marker(p: *mut c_void, tick: c_int);
    fn cpp_demo_rec_stop(p: *mut c_void, remove: c_int, target: *const c_char) -> c_int;
    fn cpp_demo_rec_length(p: *mut c_void) -> c_int;
    fn cpp_demo_rec_is_recording(p: *mut c_void) -> c_int;
    fn cpp_demo_rec_has_markers(p: *mut c_void) -> c_int;

    fn cpp_demo_player_new(listener: c_int, intra: c_int) -> *mut c_void;
    fn cpp_demo_player_free(p: *mut c_void);
    fn cpp_demo_player_load(p: *mut c_void, filename: *const c_char, ty: c_int) -> c_int;
    fn cpp_demo_player_error(p: *mut c_void) -> *const c_char;
    fn cpp_demo_player_play(p: *mut c_void);
    fn cpp_demo_player_update(p: *mut c_void, real_time: c_int);
    fn cpp_demo_player_set_pos(p: *mut c_void, tick: c_int) -> c_int;
    fn cpp_demo_player_seek_percent(p: *mut c_void, percent: f32) -> c_int;
    fn cpp_demo_player_seek_time(p: *mut c_void, seconds: f32) -> c_int;
    fn cpp_demo_player_seek_tick(p: *mut c_void, offset: c_int) -> c_int;
    fn cpp_demo_player_set_speed(p: *mut c_void, speed: f32);
    fn cpp_demo_player_set_speed_index(p: *mut c_void, index: c_int);
    fn cpp_demo_player_adjust_speed_index(p: *mut c_void, offset: c_int);
    fn cpp_demo_player_pause(p: *mut c_void);
    fn cpp_demo_player_unpause(p: *mut c_void);
    fn cpp_demo_player_extract_map(p: *mut c_void) -> c_int;
    fn cpp_demo_player_demo_name(p: *mut c_void, out: *mut c_char, size: c_int);
    fn cpp_demo_player_map_data(p: *mut c_void, out: *mut u8, cap: c_int) -> c_int;
    fn cpp_demo_player_map_info(
        p: *mut c_void,
        name: *mut c_char,
        name_size: c_int,
        has_sha: *mut c_int,
        sha: *mut u8,
        crc: *mut c_uint,
        size: *mut c_uint,
    );
    fn cpp_demo_player_keyframes(
        p: *mut c_void,
        pos: *mut i64,
        ticks: *mut c_int,
        cap: c_int,
    ) -> c_int;
    fn cpp_demo_player_info(p: *mut c_void, out: *mut CInfoOut);
    fn cpp_demo_events(out: *mut u8, cap: c_int) -> c_int;
    fn cpp_demo_events_clear();
    fn cpp_demo_get_demo_info(
        filename: *const c_char,
        ty: c_int,
        header: *mut u8,
        markers: *mut u8,
        name: *mut c_char,
        name_size: c_int,
        has_sha: *mut c_int,
        sha: *mut u8,
        crc: *mut c_uint,
        size: *mut c_uint,
        err: *mut c_char,
        err_size: c_int,
    ) -> c_int;

    fn cpp_demo_slice(
        demo: *const c_char,
        dst: *const c_char,
        start: c_int,
        end: c_int,
        filter: c_int,
    ) -> c_int;

    fn cpp_demo_ghostrec_new() -> *mut c_void;
    fn cpp_demo_ghostrec_free(p: *mut c_void);
    fn cpp_demo_ghostrec_start(
        p: *mut c_void,
        filename: *const c_char,
        map: *const c_char,
        sha: *const u8,
        name: *const c_char,
    ) -> c_int;
    fn cpp_demo_ghostrec_write(p: *mut c_void, ty: c_int, data: *const u8, size: c_int);
    fn cpp_demo_ghostrec_stop(p: *mut c_void, ticks: c_int, time: c_int);
    fn cpp_demo_ghostload_new() -> *mut c_void;
    fn cpp_demo_ghostload_free(p: *mut c_void);
    fn cpp_demo_ghostload_load(
        p: *mut c_void,
        filename: *const c_char,
        map: *const c_char,
        sha: *const u8,
        crc: c_uint,
        strict: c_int,
    ) -> c_int;
    fn cpp_demo_ghostload_next_type(p: *mut c_void, ty: *mut c_int) -> c_int;
    fn cpp_demo_ghostload_read(p: *mut c_void, ty: c_int, data: *mut u8, size: c_int) -> c_int;
    fn cpp_demo_ghostload_info(
        p: *mut c_void,
        owner: *mut c_char,
        map: *mut c_char,
        ticks: *mut c_int,
        time: *mut c_int,
    );
    fn cpp_demo_ghost_get_info(
        filename: *const c_char,
        map: *const c_char,
        sha: *const u8,
        crc: c_uint,
        strict: c_int,
        owner: *mut c_char,
        ghost_map: *mut c_char,
        ticks: *mut c_int,
        time: *mut c_int,
    ) -> c_int;
}

static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn cs(s: &str) -> CString {
    CString::new(s).unwrap()
}

fn cstr_buf(b: &[u8]) -> String {
    CStr::from_bytes_until_nul(b)
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

const TIMESTAMP: &str = "2026-12-19_16-07-00";
const FREQ: i64 = 1_000_000_000;

struct NoUuids;
impl UuidResolver for NoUuids {
    fn get_uuid(&self, _id: i32) -> [u8; 16] {
        [0; 16]
    }
    fn lookup_uuid(&self, _uuid: &[u8; 16]) -> i32 {
        -1
    }
}

/// One test environment: a Rust root and a C++ root with the same content,
/// the shared deltas and the clocks.
struct Env {
    rs_root: PathBuf,
    cpp_root: PathBuf,
    storage: Arc<DirStorage>,
    clock: Arc<ManualClock>,
    delta: SharedSnapshotDelta,
    delta7: SharedSnapshotDelta,
}

/// Static item sizes (in ints) of the generated item types; types 1..=4
/// are registered as static in the 0.6 delta, 2..=5 in the sixup one.
const TYPE_SIZES: [usize; 9] = [0, 2, 4, 6, 3, 10, 1, 5, 8];

impl Env {
    fn new(name: &str) -> Env {
        let base =
            std::env::temp_dir().join(format!("renet-demo-parity-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let rs_root = base.join("rs");
        let cpp_root = base.join("cpp");
        for r in [&rs_root, &cpp_root] {
            fs::create_dir_all(r.join("downloadedmaps")).unwrap();
            fs::create_dir_all(r.join("maps/sub")).unwrap();
        }
        unsafe {
            cpp_demo_init(cs(cpp_root.to_str().unwrap()).as_ptr());
            cpp_demo_set_timestamp(cs(TIMESTAMP).as_ptr());
            cpp_demo_set_time(0);
            cpp_demo_events_clear();
        }
        let mut d = SnapshotDelta::new();
        let mut d7 = SnapshotDelta::new();
        for ty in 1..=4 {
            d.set_staticsize(ty, TYPE_SIZES[ty as usize] * 4);
            unsafe { cpp_demo_delta_set_staticsize(0, ty, (TYPE_SIZES[ty as usize] * 4) as c_int) };
        }
        for ty in 2..=5 {
            d7.set_staticsize(ty, TYPE_SIZES[ty as usize] * 4);
            unsafe { cpp_demo_delta_set_staticsize(1, ty, (TYPE_SIZES[ty as usize] * 4) as c_int) };
        }
        Env {
            storage: Arc::new(DirStorage::new(&rs_root)),
            rs_root,
            cpp_root,
            clock: Arc::new(ManualClock::new(0, TIMESTAMP)),
            delta: Arc::new(Mutex::new(d)),
            delta7: Arc::new(Mutex::new(d7)),
        }
    }

    /// Writes the same file into both roots.
    fn put(&self, rel: &str, data: &[u8]) {
        for r in [&self.rs_root, &self.cpp_root] {
            let p = r.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, data).unwrap();
        }
    }

    fn rs_file(&self, rel: &str) -> Option<Vec<u8>> {
        fs::read(self.rs_root.join(rel)).ok()
    }
    fn cpp_file(&self, rel: &str) -> Option<Vec<u8>> {
        fs::read(self.cpp_root.join(rel)).ok()
    }

    fn set_time(&self, t: i64) {
        self.clock.set(t);
        unsafe { cpp_demo_set_time(t) };
    }

    fn compare_delta_stats(&self) -> usize {
        let mut n = 0;
        for (sixup, d) in [(0, &self.delta), (1, &self.delta7)] {
            let d = d.lock().unwrap();
            for ty in 0..12 {
                assert_eq!(d.get_data_rate(ty), unsafe {
                    cpp_demo_delta_data_rate(sixup, ty as c_int)
                });
                assert_eq!(d.get_data_updates(ty), unsafe {
                    cpp_demo_delta_data_updates(sixup, ty as c_int)
                });
                n += 2;
            }
        }
        n
    }
}

// ---------------------------------------------------------------------------
// Generated input stream

/// A game world whose items change every tick.
struct World {
    items: Vec<(i32, i32, Vec<i32>)>,
}

impl World {
    fn new(rng: &mut Rng) -> World {
        let mut w = World { items: Vec::new() };
        for _ in 0..rng.below(12) + 1 {
            w.add(rng);
        }
        w
    }

    fn add(&mut self, rng: &mut Rng) {
        let ty = rng.below(8) as i32 + 1;
        let id = rng.below(64) as i32;
        if self.items.iter().any(|(t, i, _)| *t == ty && *i == id) {
            return;
        }
        let data = (0..TYPE_SIZES[ty as usize])
            .map(|_| rng.below(2000) as i32 - 1000)
            .collect();
        self.items.push((ty, id, data));
    }

    fn step(&mut self, rng: &mut Rng, big: bool) {
        for (_, _, data) in self.items.iter_mut() {
            for v in data.iter_mut() {
                match rng.below(10) {
                    0..=4 => {}
                    5..=8 => *v = v.wrapping_add(rng.below(21) as i32 - 10),
                    _ => *v = rng.next_u64() as i32,
                }
                if big {
                    *v = rng.next_u64() as i32;
                }
            }
        }
        if rng.below(4) == 0 {
            self.add(rng);
        }
        if rng.below(6) == 0 && !self.items.is_empty() {
            let i = rng.below(self.items.len() as u64) as usize;
            self.items.remove(i);
        }
    }

    fn snapshot(&self) -> Snapshot {
        let mut b = SnapshotBuilder::new();
        b.init(false);
        for (ty, id, data) in &self.items {
            b.new_item(*ty, *id, data, &NoUuids);
        }
        b.finish()
    }

    fn cpp_snapshot(&self) -> Vec<u8> {
        let mut flat = Vec::new();
        for (ty, id, data) in &self.items {
            flat.extend([*ty, *id, data.len() as i32]);
            flat.extend(data);
        }
        let mut out = vec![0u8; renet_snapshot::MAX_SIZE];
        let n = unsafe {
            cpp_demo_build_snapshot(flat.as_ptr(), flat.len() as c_int, out.as_mut_ptr())
        };
        out.truncate(n as usize);
        out
    }
}

/// One recording step applied to both recorders.
enum RecOp {
    Snapshot(i32, Snapshot),
    Message(Vec<u8>),
    Marker(i32),
}

struct RecScenario {
    sixup: bool,
    no_map_data: bool,
    netversion: String,
    map_name: String,
    sha: [u8; 32],
    crc: u32,
    type_: String,
    /// 0 data, 1 file, 2 search (downloadedmaps), 3 search (maps/), 4 search (maps/sub), 5 search fails
    map_mode: i32,
    map_data: Vec<u8>,
    map_size: u32,
    filter: bool,
    ops: Vec<RecOp>,
    /// 0 keep, 1 rename, 2 remove
    stop_mode: i32,
}

fn map_bytes() -> Vec<u8> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/ddnet-resources/data/maps/dm1.map");
    fs::read(p).unwrap()
}

fn gen_scenario(rng: &mut Rng, snapshot_checks: &mut usize) -> RecScenario {
    let sixup = rng.below(4) == 0;
    let map_mode = rng.below(6) as i32;
    let map_data = if map_mode == 0 {
        let n = rng.below(3) as usize;
        let len = rng.below(5000) as usize;
        [Vec::new(), rng.bytes(len), map_bytes()][n].clone()
    } else {
        map_bytes()
    };
    let map_size = if map_mode == 0 && rng.below(5) == 0 {
        (map_data.len() as u32).saturating_sub(rng.below(100) as u32)
    } else {
        map_data.len() as u32
    };
    let mut world = World::new(rng);
    let mut ops = Vec::new();
    let mut tick = rng.below(5000) as i32;
    let num_ticks = rng.below(1500) as usize + 1;
    let mut last_snap_tick = -1;
    for _ in 0..num_ticks {
        tick += match rng.below(20) {
            0 => rng.below(400) as i32 + 32,
            1 => 31,
            2 => 32,
            3..=5 => rng.below(3) as i32 + 1,
            _ => 1,
        };
        let big = rng.below(200) == 0;
        world.step(rng, big);
        if rng.below(15) != 0 {
            let snap = world.snapshot();
            let cpp = world.cpp_snapshot();
            assert_eq!(
                snap.as_bytes(),
                &cpp[..],
                "Rust and C++ snapshot builders disagree"
            );
            *snapshot_checks += 1;
            ops.push(RecOp::Snapshot(tick, snap));
            last_snap_tick = tick;
        }
        for _ in 0..rng.below(4) {
            let len = match rng.below(50) {
                0 => 70_000,
                1 => 65_536,
                2..=5 => rng.below(3000) as usize,
                _ => rng.below(60) as usize,
            };
            ops.push(RecOp::Message(rng.bytes(len)));
        }
        if rng.below(60) == 0 && last_snap_tick >= 0 {
            // -1: AddDemoMarker() at the last tick marker
            ops.push(RecOp::Marker(if rng.below(2) == 0 {
                -1
            } else {
                last_snap_tick
            }));
        }
    }
    let netversions = [
        "0.6 626fce9a778df4d4",
        "0.7 802f1be60a05665f",
        "0.6 ",
        "0.7",
    ];
    let names = [
        "dm1",
        "Gold Mine",
        "ünïcödé",
        "a_very_long_map_name_that_is_longer_than_sixty_four_bytes_xxxxxxxxxxxxxxxx",
    ];
    RecScenario {
        sixup,
        no_map_data: rng.below(6) == 0,
        netversion: netversions[if sixup {
            1 + 2 * rng.below(2) as usize
        } else {
            2 * rng.below(2) as usize
        }]
        .to_owned(),
        map_name: names[rng.below(names.len() as u64) as usize].to_owned(),
        sha: rng.bytes(32).try_into().unwrap(),
        crc: rng.next_u64() as u32,
        type_: ["client", "server", "ëëëëëëëë"][rng.below(3) as usize].to_owned(),
        map_mode,
        map_data,
        map_size,
        filter: rng.below(3) == 0,
        ops,
        stop_mode: [0, 0, 0, 0, 1, 2][rng.below(6) as usize],
    }
}

/// Records `sc` with both recorders into `name`; returns (rust ok, cpp ok, comparisons).
fn record_both(env: &Env, sc: &RecScenario, name: &str) -> (bool, usize) {
    let mut checks = 0;
    let sha_s = sha256_str(&sc.sha);
    // the map files the search modes find
    match sc.map_mode {
        1 => env.put("mapfile.map", &sc.map_data),
        2 => env.put(
            &format!("downloadedmaps/{}_{sha_s}.map", sc.map_name),
            &sc.map_data,
        ),
        3 => env.put(&format!("maps/{}.map", sc.map_name), &sc.map_data),
        4 => env.put(&format!("maps/sub/{}.map", sc.map_name), &sc.map_data),
        _ => {}
    }
    let delta = if sc.sixup {
        env.delta7.clone()
    } else {
        env.delta.clone()
    };
    let mut rec = DemoRecorder::new(delta, sc.no_map_data, env.clock.clone());
    let crec = unsafe { cpp_demo_rec_new(sc.sixup as c_int, sc.no_map_data as c_int) };

    let mut map_file = if sc.map_mode == 1 {
        Some(fs::File::open(env.rs_root.join("mapfile.map")).unwrap())
    } else {
        None
    };
    let filter: Option<MessageFilter> = if sc.filter {
        Some(Box::new(|d: &[u8]| !d.is_empty() && d[0] % 3 == 0))
    } else {
        None
    };
    let rs_ok = rec
        .start(
            env.storage.clone(),
            StartParams {
                filename: name,
                netversion: &sc.netversion,
                map_name: &sc.map_name,
                sha256: sc.sha,
                map_crc: sc.crc,
                type_: &sc.type_,
                map_size: sc.map_size,
                map: match sc.map_mode {
                    0 => MapSource::Data(&sc.map_data),
                    1 => MapSource::File(map_file.as_mut().unwrap()),
                    _ => MapSource::Search,
                },
                filter,
            },
        )
        .is_ok();
    let cpp_ok = unsafe {
        cpp_demo_rec_start(
            crec,
            cs(name).as_ptr(),
            cs(&sc.netversion).as_ptr(),
            cs(&sc.map_name).as_ptr(),
            sc.sha.as_ptr(),
            sc.crc,
            cs(&sc.type_).as_ptr(),
            sc.map_size,
            sc.map_data.as_ptr(),
            sc.map_mode.min(2),
            cs("mapfile.map").as_ptr(),
            sc.filter as c_int,
        )
    } == 0;
    assert_eq!(rs_ok, cpp_ok, "start result");
    checks += 1;
    if !rs_ok {
        unsafe { cpp_demo_rec_free(crec) };
        return (false, checks);
    }
    for op in &sc.ops {
        match op {
            RecOp::Snapshot(tick, snap) => {
                rec.record_snapshot(*tick, snap);
                unsafe {
                    cpp_demo_rec_snapshot(
                        crec,
                        *tick,
                        snap.as_bytes().as_ptr(),
                        snap.size() as c_int,
                    )
                };
            }
            RecOp::Message(m) => {
                rec.record_message(m);
                unsafe { cpp_demo_rec_message(crec, m.as_ptr(), m.len() as c_int) };
            }
            RecOp::Marker(t) => {
                if *t < 0 {
                    rec.add_demo_marker();
                } else {
                    rec.add_demo_marker_at(*t);
                }
                unsafe { cpp_demo_rec_marker(crec, *t) };
            }
        }
    }
    assert_eq!(rec.length(), unsafe { cpp_demo_rec_length(crec) });
    assert_eq!(
        rec.has_markers(),
        unsafe { cpp_demo_rec_has_markers(crec) } != 0
    );
    assert!(rec.is_recording() && unsafe { cpp_demo_rec_is_recording(crec) } != 0);
    checks += 3;
    let target = if sc.stop_mode == 1 {
        format!("renamed_{name}")
    } else {
        String::new()
    };
    let rs_stop = rec
        .stop(
            if sc.stop_mode == 2 {
                StopMode::RemoveFile
            } else {
                StopMode::KeepFile
            },
            &target,
        )
        .is_ok();
    let cpp_stop =
        unsafe { cpp_demo_rec_stop(crec, (sc.stop_mode == 2) as c_int, cs(&target).as_ptr()) } == 0;
    assert_eq!(rs_stop, cpp_stop);
    unsafe { cpp_demo_rec_free(crec) };
    let final_name = if sc.stop_mode == 1 {
        target
    } else {
        name.to_owned()
    };
    let (a, b) = (env.rs_file(&final_name), env.cpp_file(&final_name));
    assert_eq!(a.is_some(), b.is_some(), "file existence {final_name}");
    if let (Some(a), Some(b)) = (&a, &b) {
        assert_eq!(a.len(), b.len(), "demo file length {final_name}");
        assert!(a == b, "demo file bytes differ: {final_name}");
    }
    checks += 2;
    (sc.stop_mode != 2, checks)
}

#[test]
fn recorder_matches_cpp() {
    let _g = lock();
    let env = Env::new("rec");
    let mut rng = Rng::new(0xdead_beef);
    let mut checks = 0;
    let mut snaps = 0;
    let mut bytes = 0usize;
    let n = 60;
    let mut failed_start = 0;
    for i in 0..n {
        let sc = gen_scenario(&mut rng, &mut snaps);
        let name = format!("rec{i}.demo");
        let (ok, c) = record_both(&env, &sc, &name);
        checks += c;
        if ok {
            bytes += env.rs_file(&name).map(|f| f.len()).unwrap_or(0);
        } else if sc.stop_mode != 2 {
            failed_start += 1;
        }
    }
    // invalid filenames
    for bad in [
        "con.demo",
        "a:b.demo",
        "x ",
        "dir/ lead.demo",
        "",
        "trailing.",
    ] {
        let mut rec = DemoRecorder::new(env.delta.clone(), false, env.clock.clone());
        let r = rec.start(
            env.storage.clone(),
            StartParams {
                filename: bad,
                netversion: "0.6",
                map_name: "m",
                sha256: [0; 32],
                map_crc: 0,
                type_: "client",
                map_size: 0,
                map: MapSource::Data(&[]),
                filter: None,
            },
        );
        let crec = unsafe { cpp_demo_rec_new(0, 0) };
        let c = unsafe {
            cpp_demo_rec_start(
                crec,
                cs(bad).as_ptr(),
                cs("0.6").as_ptr(),
                cs("m").as_ptr(),
                [0u8; 32].as_ptr(),
                0,
                cs("client").as_ptr(),
                0,
                [0u8; 1].as_ptr(),
                0,
                cs("").as_ptr(),
                0,
            )
        };
        assert_eq!(r.is_ok(), c == 0, "{bad:?}");
        if r.is_ok() {
            rec.stop(StopMode::RemoveFile, "").unwrap();
            unsafe { cpp_demo_rec_stop(crec, 1, cs("").as_ptr()) };
        }
        unsafe { cpp_demo_rec_free(crec) };
        checks += 1;
    }
    eprintln!(
        "recorder: {n} scenarios ({failed_start} failed starts), {snaps} snapshots built by both builders, {bytes} demo bytes compared, {checks} checks"
    );
}

// ---------------------------------------------------------------------------
// Player

#[derive(Default)]
struct EventLog(Rc<RefCell<Vec<u8>>>);

fn push_ev(log: &RefCell<Vec<u8>>, kind: u8, info: &PlaybackInfo, data: &[u8]) {
    let mut v = log.borrow_mut();
    v.push(kind);
    v.extend(info.info.current_tick.to_ne_bytes());
    v.extend(info.previous_tick.to_ne_bytes());
    v.extend((data.len() as i32).to_ne_bytes());
    v.extend(data);
}

impl DemoPlayerListener for EventLog {
    fn on_demo_player_snapshot(&mut self, info: &PlaybackInfo, snap: &Snapshot) {
        push_ev(&self.0, 1, info, snap.as_bytes());
    }
    fn on_demo_player_message(&mut self, info: &PlaybackInfo, data: &[u8]) {
        push_ev(&self.0, 2, info, data);
    }
}

struct Players {
    rs: DemoPlayer,
    cpp: *mut c_void,
    log: Rc<RefCell<Vec<u8>>>,
}

impl Players {
    fn new(env: &Env, listener: bool, intra: bool) -> Players {
        let mut rs = DemoPlayer::new(env.delta.clone(), env.delta7.clone(), env.clock.clone());
        let log = Rc::new(RefCell::new(Vec::new()));
        if listener {
            rs.set_listener(Some(Box::new(EventLog(log.clone()))));
        }
        if intra {
            let l = log.clone();
            rs.set_update_intra_times(Some(Box::new(move |i: &PlaybackInfo| {
                let mut v = l.borrow_mut();
                v.push(3);
                v.extend(i.info.current_tick.to_ne_bytes());
                v.extend(i.previous_tick.to_ne_bytes());
                v.extend(i.intra_tick.to_ne_bytes());
                v.extend(i.intra_tick_since_prev.to_ne_bytes());
                v.extend(i.tick_time.to_ne_bytes());
                v.extend(i.current_time.to_ne_bytes());
            })));
        }
        unsafe { cpp_demo_events_clear() };
        let cpp = unsafe { cpp_demo_player_new(listener as c_int, intra as c_int) };
        Players { rs, cpp, log }
    }

    fn rs_info(&self) -> CInfoOut {
        let i = self.rs.info();
        let mut o = CInfoOut::zeroed();
        o.last_update = i.last_update;
        o.last_scan = i.last_scan;
        o.current_time = i.current_time;
        o.paused = i.info.paused as i32;
        o.live_demo = i.info.live_demo as i32;
        o.live_playback = i.info.live_playback as i32;
        o.speed = i.info.speed;
        o.first_tick = i.info.first_tick;
        o.current_tick = i.info.current_tick;
        o.last_tick = i.info.last_tick;
        o.num_timeline_markers = i.info.num_timeline_markers;
        for k in 0..i.info.num_timeline_markers as usize {
            o.timeline_markers[k] = i.info.timeline_markers[k];
        }
        o.next_tick = i.next_tick;
        o.previous_tick = i.previous_tick;
        o.intra_tick = i.intra_tick;
        o.intra_tick_since_prev = i.intra_tick_since_prev;
        o.tick_time = i.tick_time;
        o.live_state_updating = i.live_state_updating as i32;
        o.live_state_failed_count = i.live_state_failed_count;
        o.live_state_unchanged_count = i.live_state_unchanged_count;
        o.is_playing = self.rs.is_playing() as i32;
        o.sixup = self.rs.is_sixup() as i32;
        o.speed_index = self.rs.speed_index() as i32;
        o.header = i.header.to_bytes();
        o.markers = i.timeline_markers.to_bytes();
        o
    }

    fn cpp_info(&self) -> CInfoOut {
        let mut o = CInfoOut::zeroed();
        unsafe { cpp_demo_player_info(self.cpp, &mut o) };
        o
    }

    /// Compares the full state and the events since the last call.
    fn compare(&self, what: &str) -> usize {
        let (a, b) = (self.rs_info(), self.cpp_info());
        if a.key() != b.key() {
            panic!("{what}: playback info differs\nrust: {a:?}\ncpp:  {b:?}");
        }
        let err = unsafe { CStr::from_ptr(cpp_demo_player_error(self.cpp)) }
            .to_string_lossy()
            .into_owned();
        assert_eq!(self.rs.error_message(), err, "{what}: error message");
        let n = unsafe { cpp_demo_events(std::ptr::null_mut(), 0) };
        let mut ev = vec![0u8; n as usize];
        unsafe { cpp_demo_events(ev.as_mut_ptr(), n) };
        unsafe { cpp_demo_events_clear() };
        let mine = std::mem::take(&mut *self.log.borrow_mut());
        if mine != ev {
            let first = mine.iter().zip(&ev).position(|(x, y)| x != y);
            panic!(
                "{what}: events differ (rust {} bytes, cpp {} bytes, first difference at {first:?})",
                mine.len(),
                ev.len()
            );
        }
        3 + ev.len()
    }

    fn load(&mut self, env: &Env, name: &str) -> (bool, usize) {
        let r = self
            .rs
            .load(&*env.storage, name, storage_type::SAVE)
            .is_ok();
        let c =
            unsafe { cpp_demo_player_load(self.cpp, cs(name).as_ptr(), storage_type::SAVE) } == 0;
        assert_eq!(r, c, "load {name}: rust err {:?}", self.rs.error_message());
        let mut n = 1 + self.compare("load");
        // key frames
        let mut pos = vec![0i64; 4096];
        let mut ticks = vec![0i32; 4096];
        let k = unsafe {
            cpp_demo_player_keyframes(self.cpp, pos.as_mut_ptr(), ticks.as_mut_ptr(), 4096)
        } as usize;
        let cpp_kf: Vec<KeyFrame> = (0..k.min(4096))
            .map(|i| KeyFrame {
                filepos: pos[i],
                tick: ticks[i],
            })
            .collect();
        assert_eq!(self.rs.key_frames(), &cpp_kf[..], "key frames");
        n += 1;
        // map info, name, map data
        let mut name_buf = [0u8; 128];
        let (mut has_sha, mut sha, mut crc, mut size) = (0, [0u8; 32], 0u32, 0u32);
        unsafe {
            cpp_demo_player_map_info(
                self.cpp,
                name_buf.as_mut_ptr() as *mut c_char,
                128,
                &mut has_sha,
                sha.as_mut_ptr(),
                &mut crc,
                &mut size,
            )
        };
        let mi = self.rs.map_info();
        assert_eq!(mi.name, cstr_buf(&name_buf));
        assert_eq!(mi.sha256, if has_sha != 0 { Some(sha) } else { None });
        assert_eq!((mi.crc, mi.size), (crc, size));
        let mut dn = [0u8; 256];
        unsafe { cpp_demo_player_demo_name(self.cpp, dn.as_mut_ptr() as *mut c_char, 256) };
        assert_eq!(self.rs.get_demo_name(), cstr_buf(&dn));
        n += 5;
        (r, n)
    }

    fn map_data(&mut self) -> usize {
        let rs = self.rs.get_map_data();
        let mut buf = vec![0u8; self.rs.map_info().size as usize + 1];
        let c = unsafe { cpp_demo_player_map_data(self.cpp, buf.as_mut_ptr(), buf.len() as c_int) };
        match rs {
            None => assert_eq!(c, -1),
            Some(d) => {
                assert_eq!(c as usize, d.len());
                assert!(buf[..d.len()] == d[..]);
            }
        }
        1
    }
}

impl Drop for Players {
    fn drop(&mut self) {
        self.rs.stop("");
        unsafe { cpp_demo_player_free(self.cpp) };
    }
}

/// Runs a random playback script on both players, comparing after every step.
fn play_script(
    env: &Env,
    p: &mut Players,
    rng: &mut Rng,
    steps: usize,
    counts: &mut [usize; 12],
) -> usize {
    let mut n = 0;
    let mut now = 1_000 * FREQ + rng.below(FREQ as u64) as i64;
    env.set_time(now);
    p.rs.play();
    unsafe { cpp_demo_player_play(p.cpp) };
    n += p.compare("play");
    counts[0] += 1;
    for step in 0..steps {
        // the client only drives a playing demo player (Update on a stopped
        // one dereferences the closed file upstream)
        if !p.rs.is_playing() {
            counts[10] += 1;
            break;
        }
        let op = rng.below(24);
        let what;
        match op {
            0..=9 => {
                now += match rng.below(6) {
                    0 => 0,
                    1 => rng.below(FREQ as u64 * 3) as i64,
                    _ => rng.below(FREQ as u64 / 25) as i64,
                };
                env.set_time(now);
                let real = rng.below(12) != 0;
                p.rs.update(real);
                unsafe { cpp_demo_player_update(p.cpp, real as c_int) };
                what = "update";
                counts[1] += 1;
            }
            10 | 11 => {
                let pc = [
                    rng.below(1001) as f32 / 1000.0,
                    -0.5,
                    1.5,
                    0.0,
                    1.0,
                    f32::NAN,
                ][rng.below(6) as usize];
                assert_eq!(
                    p.rs.seek_percent(pc),
                    unsafe { cpp_demo_player_seek_percent(p.cpp, pc) } != 0
                );
                what = "seek_percent";
                counts[2] += 1;
            }
            12 | 13 => {
                let s = rng.below(4000) as f32 / 100.0 - 20.0;
                assert_eq!(
                    p.rs.seek_time(s),
                    unsafe { cpp_demo_player_seek_time(p.cpp, s) } != 0
                );
                what = "seek_time";
                counts[3] += 1;
            }
            14 | 15 => {
                let o = rng.below(3) as i32;
                let t = [TickOffset::Current, TickOffset::Previous, TickOffset::Next][o as usize];
                assert_eq!(
                    p.rs.seek_tick(t),
                    unsafe { cpp_demo_player_seek_tick(p.cpp, o) } != 0
                );
                what = "seek_tick";
                counts[4] += 1;
            }
            16 => {
                let i = p.rs.info().info;
                let t = match rng.below(4) {
                    0 => {
                        i.first_tick
                            + rng.below((i.last_tick - i.first_tick).max(0) as u64 + 1) as i32
                    }
                    1 => p.rs.info().next_tick + 1,
                    2 => i.current_tick,
                    _ => rng.next_u64() as i32,
                };
                assert_eq!(
                    p.rs.set_pos(t),
                    unsafe { cpp_demo_player_set_pos(p.cpp, t) } != 0
                );
                what = "set_pos";
                counts[5] += 1;
            }
            17 => {
                let s =
                    [rng.below(1000) as f32 / 37.0, -1.0, 300.0, 1.0, 0.0][rng.below(5) as usize];
                p.rs.set_speed(s);
                unsafe { cpp_demo_player_set_speed(p.cpp, s) };
                what = "set_speed";
                counts[6] += 1;
            }
            18 => {
                let i = rng.below(DEMO_SPEEDS.len() as u64) as i32;
                p.rs.set_speed_index(i);
                unsafe { cpp_demo_player_set_speed_index(p.cpp, i) };
                what = "set_speed_index";
                counts[7] += 1;
            }
            19 => {
                let o = rng.below(9) as i32 - 4;
                p.rs.adjust_speed_index(o);
                unsafe { cpp_demo_player_adjust_speed_index(p.cpp, o) };
                what = "adjust_speed_index";
                counts[8] += 1;
            }
            20 => {
                p.rs.pause();
                unsafe { cpp_demo_player_pause(p.cpp) };
                what = "pause";
                counts[9] += 1;
            }
            21 | 22 => {
                p.rs.unpause();
                unsafe { cpp_demo_player_unpause(p.cpp) };
                what = "unpause";
                counts[9] += 1;
            }
            _ => {
                p.rs.play();
                unsafe { cpp_demo_player_play(p.cpp) };
                what = "play";
                counts[0] += 1;
            }
        }
        n += p.compare(&format!("step {step} {what}"));
    }
    n
}

/// Records a scenario (Rust recorder; the bytes were shown identical to the
/// C++ one) and copies it into both roots.
fn make_demo(env: &Env, rng: &mut Rng, name: &str) -> Option<Vec<u8>> {
    let mut snaps = 0;
    let mut sc = gen_scenario(rng, &mut snaps);
    sc.stop_mode = 0;
    let (ok, _) = record_both(env, &sc, name);
    if !ok {
        return None;
    }
    env.rs_file(name)
}

#[test]
fn player_matches_cpp() {
    let _g = lock();
    let env = Env::new("play");
    let mut rng = Rng::new(42);
    let mut n = 0;
    let mut counts = [0usize; 12];
    let mut demos = 0;
    for i in 0..40 {
        let name = format!("p{i}.demo");
        if make_demo(&env, &mut rng, &name).is_none() {
            continue;
        }
        demos += 1;
        for variant in 0..3 {
            let mut p = Players::new(&env, variant != 2, variant == 1);
            let (ok, c) = p.load(&env, &name);
            n += c;
            assert!(ok);
            n += p.map_data();
            n += play_script(&env, &mut p, &mut rng, 300, &mut counts);
            n += p.map_data();
        }
        n += env.compare_delta_stats();
    }
    eprintln!(
        "player: {demos} demos x 3 listener variants, ops play {} update {} seek_percent {} seek_time {} seek_tick {} set_pos {} set_speed {} speed_index {} adjust {} pause/unpause {}, stopped early {}; {n} compared values",
        counts[0],
        counts[1],
        counts[2],
        counts[3],
        counts[4],
        counts[5],
        counts[6],
        counts[7],
        counts[8],
        counts[9],
        counts[10]
    );
}

/// `GetDemoInfo` on both sides.
fn compare_demo_info(env: &Env, name: &str) -> (bool, usize) {
    let rs = DemoPlayer::get_demo_info(&*env.storage, name, storage_type::SAVE);
    let mut header = [0u8; 176];
    let mut markers = [0u8; 260];
    let mut nb = [0u8; 128];
    let (mut has_sha, mut sha, mut crc, mut size) = (0, [0u8; 32], 0u32, 0u32);
    let mut err = [0u8; 256];
    let ok = unsafe {
        cpp_demo_get_demo_info(
            cs(name).as_ptr(),
            storage_type::SAVE,
            header.as_mut_ptr(),
            markers.as_mut_ptr(),
            nb.as_mut_ptr() as *mut c_char,
            128,
            &mut has_sha,
            sha.as_mut_ptr(),
            &mut crc,
            &mut size,
            err.as_mut_ptr() as *mut c_char,
            256,
        )
    } != 0;
    match rs {
        Ok(info) => {
            assert!(ok, "{name}: rust ok, cpp: {}", cstr_buf(&err));
            assert_eq!(info.header.to_bytes(), header);
            assert_eq!(info.timeline_markers.to_bytes(), markers);
            assert_eq!(info.map_info.name, cstr_buf(&nb));
            assert_eq!(
                info.map_info.sha256,
                if has_sha != 0 { Some(sha) } else { None }
            );
            assert_eq!((info.map_info.crc, info.map_info.size), (crc, size));
            (true, 6)
        }
        Err(e) => {
            assert!(!ok, "{name}: rust error {e}, cpp ok");
            assert_eq!(e, cstr_buf(&err));
            (false, 2)
        }
    }
}

/// A copy of `demo` with one mutation; returns a label for statistics.
fn mutate(rng: &mut Rng, demo: &[u8]) -> (Vec<u8>, &'static str) {
    let mut d = demo.to_vec();
    let header_end = 176 + 260 + 48;
    let label = match rng.below(12) {
        0 => {
            let cut = rng.below(d.len() as u64 + 1) as usize;
            d.truncate(cut);
            "truncated"
        }
        1 => {
            let cut = rng.below(header_end as u64 + 40) as usize;
            d.truncate(cut.min(d.len()));
            "truncated header"
        }
        2 | 3 => {
            for _ in 0..rng.below(4) + 1 {
                let i = rng.below(d.len() as u64) as usize;
                d[i] ^= 1 << rng.below(8);
            }
            "bit flips"
        }
        4 => {
            let i = header_end.min(d.len() - 1)
                + rng.below((d.len() - header_end.min(d.len() - 1)) as u64) as usize;
            if i < d.len() {
                d[i] = rng.next_u64() as u8;
            }
            "chunk byte"
        }
        5 => {
            d[7] = [0, 1, 2, 3, 4, 5, 6, 7, 255][rng.below(9) as usize];
            "version"
        }
        6 => {
            // timeline markers: count and values
            let num = [0u32, 1, 3, 64, 65, u32::MAX][rng.below(6) as usize];
            d[176..180].copy_from_slice(&num.to_be_bytes());
            let k = rng.below(64) as usize;
            let v = rng.next_u64() as u32 % 10000;
            d[180 + 4 * k..184 + 4 * k].copy_from_slice(&v.to_be_bytes());
            "markers"
        }
        7 => {
            // header strings: unterminated / invalid UTF-8 / bad marker
            match rng.below(3) {
                0 => d[8..72].fill(b'a'),
                1 => d[72] = 0xff,
                _ => d[0] = b'X',
            }
            "header strings"
        }
        8 => {
            // SHA256 extension uuid changed
            d[436] ^= 0x55;
            "sha uuid"
        }
        9 => {
            // map size larger than the file
            let v = u32::from_be_bytes(d[136..140].try_into().unwrap())
                .wrapping_add(rng.below(1 << 20) as u32 + 1);
            d[136..140].copy_from_slice(&v.to_be_bytes());
            "map size"
        }
        10 => {
            // a version 3/4 demo: drop the parts the old versions do not have
            let v = 3 + rng.below(3) as u8;
            d[7] = v;
            let mut out = d[..176].to_vec();
            if v > 3 {
                out.extend_from_slice(&d[176..436]);
            }
            out.extend_from_slice(&d[484..]);
            d = out;
            "old version"
        }
        _ => {
            // garbage appended
            let len = rng.below(64) as usize + 1;
            let extra = rng.bytes(len);
            d.extend(extra);
            "garbage tail"
        }
    };
    (d, label)
}

#[test]
fn player_corrupt_and_old_demos_match_cpp() {
    let _g = lock();
    let env = Env::new("corrupt");
    let mut rng = Rng::new(7);
    let mut n = 0;
    let mut counts = [0usize; 12];
    let mut loaded = 0;
    let mut rejected = 0;
    let mut labels: std::collections::BTreeMap<&str, usize> = Default::default();
    let mut errors: std::collections::BTreeMap<String, usize> = Default::default();
    let mut base = Vec::new();
    while base.len() < 6 {
        if let Some(d) = make_demo(&env, &mut rng, "base.demo")
            && d.len() > 600
        {
            base.push(d);
        }
    }
    for i in 0..400 {
        let src = &base[i % base.len()];
        let (d, label) = mutate(&mut rng, src);
        *labels.entry(label).or_default() += 1;
        let name = format!("c{i}.demo");
        env.put(&name, &d);
        n += compare_demo_info(&env, &name).1;
        let mut p = Players::new(&env, true, rng.below(2) == 0);
        let (ok, c) = p.load(&env, &name);
        n += c;
        if ok {
            loaded += 1;
            n += p.map_data();
            n += play_script(&env, &mut p, &mut rng, 120, &mut counts);
        } else {
            rejected += 1;
        }
        *errors.entry(p.rs.error_message().to_owned()).or_default() += 1;
    }
    // a missing file
    n += compare_demo_info(&env, "missing.demo").1;
    eprintln!(
        "corrupt: 400 mutated demos {labels:?}, {loaded} loaded / {rejected} rejected, final errors {errors:?}, {n} compared values"
    );
}

#[test]
fn live_demo_matches_cpp() {
    let _g = lock();
    let env = Env::new("live");
    let mut rng = Rng::new(99);
    let mut n = 0;
    let mut counts = [0usize; 12];
    let mut live_seen = 0;
    let mut runs = 0;
    while runs < 12 {
        let Some(full) = make_demo(&env, &mut rng, "full.demo") else {
            continue;
        };
        if full.len() < 3000 {
            continue;
        }
        runs += 1;
        // the file grows while it is played
        let mut written = 484 + (full.len() - 484) / 5;
        env.put("live.demo", &full[..written]);
        let mut p = Players::new(&env, true, true);
        let (ok, c) = p.load(&env, "live.demo");
        n += c;
        if !ok {
            continue;
        }
        let mut now = 5_000 * FREQ;
        env.set_time(now);
        p.rs.play();
        unsafe { cpp_demo_player_play(p.cpp) };
        n += p.compare("live play");
        for step in 0..400 {
            if written < full.len() && rng.below(3) == 0 {
                written = (written + rng.below(4000) as usize).min(full.len());
                // append to the existing files (keeps the open handles valid)
                for r in [&env.rs_root, &env.cpp_root] {
                    use std::io::Write;
                    let mut f = fs::OpenOptions::new()
                        .append(true)
                        .open(r.join("live.demo"))
                        .unwrap();
                    let cur = f.metadata().unwrap().len() as usize;
                    f.write_all(&full[cur..written]).unwrap();
                }
            }
            now += match rng.below(5) {
                0 => FREQ + rng.below(FREQ as u64) as i64,
                _ => rng.below(FREQ as u64 / 20) as i64,
            };
            env.set_time(now);
            if rng.below(15) == 0 {
                let s = rng.below(DEMO_SPEEDS.len() as u64) as i32;
                p.rs.set_speed_index(s);
                unsafe { cpp_demo_player_set_speed_index(p.cpp, s) };
            }
            if rng.below(25) == 0 {
                let pc = rng.below(1001) as f32 / 1000.0;
                assert_eq!(
                    p.rs.seek_percent(pc),
                    unsafe { cpp_demo_player_seek_percent(p.cpp, pc) } != 0
                );
                counts[2] += 1;
            }
            p.rs.update(true);
            unsafe { cpp_demo_player_update(p.cpp, 1) };
            n += p.compare(&format!("live step {step}"));
            if p.rs.info().info.live_demo {
                live_seen += 1;
            }
            if !p.rs.is_playing() {
                break;
            }
            if p.rs.info().info.paused && rng.below(3) == 0 {
                p.rs.unpause();
                unsafe { cpp_demo_player_unpause(p.cpp) };
            }
        }
    }
    eprintln!("live: {runs} growing demos, {live_seen} steps in live state, {n} compared values");
}

// ---------------------------------------------------------------------------
// Editor

#[test]
fn editor_slice_matches_cpp() {
    let _g = lock();
    let env = Env::new("slice");
    let mut rng = Rng::new(1234);
    let mut n = 0;
    let mut sliced = 0;
    let mut asserts = 0;
    let mut failed = 0;
    let mut bytes = 0;
    let mut unplayable = 0;
    let editor = DemoEditor::new(
        env.delta.clone(),
        env.delta7.clone(),
        env.storage.clone(),
        env.clock.clone(),
    );
    let mut i = 0;
    while i < 40 {
        let src = format!("s{i}.demo");
        let Some(demo) = make_demo(&env, &mut rng, &src) else {
            continue;
        };
        i += 1;
        // old versions take the SHA256 from the extracted map
        let src = if rng.below(4) == 0 {
            let mut d = demo.clone();
            d[7] = 5;
            let mut out = d[..436].to_vec();
            out.extend_from_slice(&d[484..]);
            env.put(&src, &out);
            src
        } else {
            src
        };
        let info = DemoPlayer::get_demo_info(&*env.storage, &src, storage_type::SAVE);
        let (first, last) = {
            let mut p = Players::new(&env, false, false);
            let (ok, _) = p.load(&env, &src);
            if !ok {
                continue;
            }
            (p.rs.info().info.first_tick, p.rs.info().info.last_tick)
        };
        drop(info);
        for k in 0..4 {
            let span = (last - first).max(1) as u64;
            let start = if rng.below(4) == 0 {
                -1
            } else {
                first + rng.below(span) as i32
            };
            let end = if rng.below(4) == 0 {
                -1
            } else {
                start.max(first) + rng.below(span) as i32
            };
            let filter = rng.below(3) == 0;
            let dst = format!("s{i}_{k}.demo");
            let f: Option<MessageFilter> = if filter {
                Some(Box::new(|d: &[u8]| !d.is_empty() && d[0] % 3 == 0))
            } else {
                None
            };
            let rs = catch_unwind(AssertUnwindSafe(|| editor.slice(&src, &dst, start, end, f)));
            let Ok(rs) = rs else {
                // upstream aborts on the same dbg_assert (marker outside the sliced range)
                asserts += 1;
                continue;
            };
            let c = unsafe {
                cpp_demo_slice(
                    cs(&src).as_ptr(),
                    cs(&dst).as_ptr(),
                    start,
                    end,
                    filter as c_int,
                )
            } != 0;
            assert_eq!(rs, c, "slice result");
            n += 1;
            if !rs {
                failed += 1;
                continue;
            }
            let (a, b) = (env.rs_file(&dst).unwrap(), env.cpp_file(&dst).unwrap());
            assert!(
                a == b,
                "sliced demo {dst} differs ({} vs {} bytes)",
                a.len(),
                b.len()
            );
            // the extracted map of old demos
            for entry in fs::read_dir(env.rs_root.join("downloadedmaps")).unwrap() {
                let e = entry.unwrap();
                let rel = format!("downloadedmaps/{}", e.file_name().to_string_lossy());
                assert_eq!(env.rs_file(&rel), env.cpp_file(&rel), "{rel}");
                n += 1;
            }
            bytes += a.len();
            sliced += 1;
            n += 1;
            // and the slice plays back the same
            let mut p = Players::new(&env, true, false);
            let (ok, c) = p.load(&env, &dst);
            n += c;
            if ok {
                let mut counts = [0; 12];
                n += play_script(&env, &mut p, &mut rng, 60, &mut counts);
            } else {
                unplayable += 1;
            }
        }
    }
    // missing source
    let rs = editor.slice("nope.demo", "x.demo", -1, -1, None);
    let c =
        unsafe { cpp_demo_slice(cs("nope.demo").as_ptr(), cs("x.demo").as_ptr(), -1, -1, 0) } != 0;
    assert_eq!(rs, c);
    eprintln!(
        "slice: {sliced} slices identical ({bytes} bytes; {unplayable} without key frames), {failed} failed on both, {asserts} hit the upstream assert (C++ not run), {n} compared values"
    );
}

#[test]
fn extract_map_matches_cpp() {
    let _g = lock();
    let env = Env::new("extract");
    let mut rng = Rng::new(555);
    let mut n = 0;
    let mut extracted = 0;
    for i in 0..20 {
        let name = format!("e{i}.demo");
        let Some(demo) = make_demo(&env, &mut rng, &name) else {
            continue;
        };
        let name = if i % 2 == 0 {
            let mut d = demo;
            d[7] = 4;
            let mut out = d[..436].to_vec();
            out.extend_from_slice(&d[484..]);
            env.put(&name, &out);
            name
        } else {
            name
        };
        let mut p = Players::new(&env, false, false);
        let (ok, c) = p.load(&env, &name);
        n += c;
        if !ok {
            continue;
        }
        let rs = p.rs.extract_map(&*env.storage);
        let cpp = unsafe { cpp_demo_player_extract_map(p.cpp) } != 0;
        assert_eq!(rs, cpp);
        n += 1 + p.compare("extract");
        if rs {
            extracted += 1;
        }
        let mut nb = [0u8; 128];
        let (mut has_sha, mut sha, mut crc, mut size) = (0, [0u8; 32], 0u32, 0u32);
        unsafe {
            cpp_demo_player_map_info(
                p.cpp,
                nb.as_mut_ptr() as *mut c_char,
                128,
                &mut has_sha,
                sha.as_mut_ptr(),
                &mut crc,
                &mut size,
            )
        };
        assert_eq!(
            p.rs.map_info().sha256,
            if has_sha != 0 { Some(sha) } else { None }
        );
        n += 1;
    }
    let mut files = 0;
    for entry in fs::read_dir(env.rs_root.join("downloadedmaps")).unwrap() {
        let e = entry.unwrap();
        let rel = format!("downloadedmaps/{}", e.file_name().to_string_lossy());
        assert_eq!(env.rs_file(&rel), env.cpp_file(&rel), "{rel}");
        files += 1;
    }
    eprintln!("extract: {extracted} maps extracted, {files} files identical, {n} compared values");
}

// ---------------------------------------------------------------------------
// Ghosts

/// Ghost item sizes (bytes) per type.
const GHOST_SIZES: [usize; 6] = [4, 16, 64, 128, 40, 8];

struct GhostScenario {
    map: String,
    owner: String,
    sha: [u8; 32],
    items: Vec<(i32, Vec<u8>)>,
    ticks: i32,
    time: i32,
}

fn gen_ghost(rng: &mut Rng) -> GhostScenario {
    let mut items = Vec::new();
    let mut ty = rng.below(6) as i32;
    let mut cur: Vec<u32> = (0..GHOST_SIZES[ty as usize] / 4)
        .map(|_| rng.next_u64() as u32)
        .collect();
    for _ in 0..rng.below(400) {
        if rng.below(12) == 0 {
            ty = rng.below(6) as i32;
            cur = (0..GHOST_SIZES[ty as usize] / 4)
                .map(|_| rng.next_u64() as u32)
                .collect();
        }
        for w in cur.iter_mut() {
            match rng.below(4) {
                0 => {}
                1 => *w = w.wrapping_add(rng.below(7) as u32).wrapping_sub(3),
                2 => *w = w.wrapping_add(rng.below(300) as u32),
                _ => *w = rng.next_u64() as u32,
            }
        }
        items.push((ty, cur.iter().flat_map(|w| w.to_ne_bytes()).collect()));
    }
    let names = [
        "nameless tee",
        "ü",
        "sixteen_bytes_xx",
        "a name too long for sixteen",
    ];
    GhostScenario {
        map: ["dm1", "Gold Mine", "ünï"][rng.below(3) as usize].to_owned(),
        owner: names[rng.below(4) as usize].to_owned(),
        sha: rng.bytes(32).try_into().unwrap(),
        items,
        ticks: [rng.below(10000) as i32 + 1, 0, -5, 1][rng.below(4) as usize],
        time: [rng.below(100000) as i32 + 1, 0, 1][rng.below(3) as usize],
    }
}

/// Reads a ghost with both loaders, comparing every type and item.
fn read_ghost_both(
    env: &Env,
    name: &str,
    map: &str,
    sha: &[u8; 32],
    crc: u32,
    strict: bool,
) -> (bool, usize) {
    let mut rs = GhostLoader::new(env.storage.clone());
    rs.strict_map = strict;
    let c = unsafe { cpp_demo_ghostload_new() };
    let a = rs.load(name, map, sha, crc);
    let b = unsafe {
        cpp_demo_ghostload_load(
            c,
            cs(name).as_ptr(),
            cs(map).as_ptr(),
            sha.as_ptr(),
            crc,
            strict as c_int,
        )
    } != 0;
    assert_eq!(a, b, "ghost load {name}");
    let mut n = 1;
    // GetGhostInfo
    let gi = rs.get_ghost_info(name, map, sha, crc);
    let (mut owner, mut gmap, mut ticks, mut time) = ([0u8; 16], [0u8; 64], 0, 0);
    let ok = unsafe {
        cpp_demo_ghost_get_info(
            cs(name).as_ptr(),
            cs(map).as_ptr(),
            sha.as_ptr(),
            crc,
            strict as c_int,
            owner.as_mut_ptr() as *mut c_char,
            gmap.as_mut_ptr() as *mut c_char,
            &mut ticks,
            &mut time,
        )
    } != 0;
    assert_eq!(gi.is_some(), ok);
    if let Some(gi) = gi {
        assert_eq!(
            gi,
            GhostInfo {
                owner: cstr_buf(&owner),
                map: cstr_buf(&gmap),
                num_ticks: ticks,
                time
            }
        );
    }
    n += 1;
    if a {
        let (mut owner, mut gmap, mut ticks, mut time) = ([0u8; 16], [0u8; 64], 0, 0);
        unsafe {
            cpp_demo_ghostload_info(
                c,
                owner.as_mut_ptr() as *mut c_char,
                gmap.as_mut_ptr() as *mut c_char,
                &mut ticks,
                &mut time,
            )
        };
        assert_eq!(
            rs.info(),
            &GhostInfo {
                owner: cstr_buf(&owner),
                map: cstr_buf(&gmap),
                num_ticks: ticks,
                time
            }
        );
        n += 1;
        loop {
            let t = rs.read_next_type();
            let mut ct = 0;
            let cok = unsafe { cpp_demo_ghostload_next_type(c, &mut ct) } != 0;
            assert_eq!(t.is_some(), cok, "read_next_type");
            n += 1;
            let Some(t) = t else { break };
            assert_eq!(t, ct);
            let size = GHOST_SIZES.get(t as usize).copied().unwrap_or(4);
            let mut x = vec![0u8; size];
            let mut y = vec![0u8; size];
            let r1 = rs.read_data(t, &mut x);
            let r2 = unsafe { cpp_demo_ghostload_read(c, t, y.as_mut_ptr(), size as c_int) } != 0;
            assert_eq!(r1, r2, "read_data");
            n += 1;
            if !r1 {
                break;
            }
            assert_eq!(x, y);
            n += 1;
        }
    }
    rs.close();
    unsafe { cpp_demo_ghostload_free(c) };
    (a, n)
}

#[test]
fn ghost_matches_cpp() {
    let _g = lock();
    let env = Env::new("ghost");
    let mut rng = Rng::new(31337);
    let mut n = 0;
    let mut written = 0;
    let mut items = 0;
    let mut loaded = 0;
    let mut files = Vec::new();
    for i in 0..60 {
        let sc = gen_ghost(&mut rng);
        let name = format!("g{i}.gho");
        let mut rs = GhostRecorder::new(env.storage.clone());
        let c = unsafe { cpp_demo_ghostrec_new() };
        let a = rs.start(&name, &sc.map, &sc.sha, &sc.owner);
        let b = unsafe {
            cpp_demo_ghostrec_start(
                c,
                cs(&name).as_ptr(),
                cs(&sc.map).as_ptr(),
                sc.sha.as_ptr(),
                cs(&sc.owner).as_ptr(),
            )
        } != 0;
        assert_eq!(a, b);
        for (ty, d) in &sc.items {
            rs.write_data(*ty, d);
            unsafe { cpp_demo_ghostrec_write(c, *ty, d.as_ptr(), d.len() as c_int) };
        }
        items += sc.items.len();
        assert_eq!(rs.is_recording(), true);
        rs.stop(sc.ticks, sc.time);
        unsafe { cpp_demo_ghostrec_stop(c, sc.ticks, sc.time) };
        unsafe { cpp_demo_ghostrec_free(c) };
        let (x, y) = (env.rs_file(&name), env.cpp_file(&name));
        assert_eq!(x, y, "ghost file {name}");
        n += 2;
        if let Some(x) = x {
            written += 1;
            files.push((name.clone(), x, sc));
        }
    }
    // cross-load: Rust-written and C++-written files are identical, so each
    // file is read by both loaders; plus map mismatches, old versions and
    // corruptions.
    for (k, (name, data, sc)) in files.iter().enumerate() {
        let (ok, c) = read_ghost_both(&env, name, &sc.map, &sc.sha, 0, k % 2 == 0);
        n += c;
        loaded += ok as usize;
        n += read_ghost_both(&env, name, "other", &sc.sha, 0, false).1;
        n += read_ghost_both(&env, name, &sc.map, &[7; 32], 0, k % 2 == 0).1;
        for _ in 0..6 {
            let mut d = data.clone();
            match rng.below(6) {
                0 => d.truncate(rng.below(d.len() as u64) as usize),
                1 | 2 => {
                    let i = rng.below(d.len() as u64) as usize;
                    d[i] ^= 1 << rng.below(8);
                }
                3 => {
                    // version 4/5: no SHA256, CRC in the zeroes
                    d[8] = 4 + rng.below(2) as u8;
                    d.drain(101..133);
                    d[89..93].copy_from_slice(&(rng.below(3) as u32).to_be_bytes());
                }
                4 => d[8] = [0, 3, 7, 255][rng.below(4) as usize],
                _ => {
                    let i = 133 + rng.below((d.len() - 133).max(1) as u64) as usize;
                    if i < d.len() {
                        d[i] = rng.next_u64() as u8;
                    }
                }
            }
            let cname = format!("{name}.mut");
            env.put(&cname, &d);
            let crc = rng.below(3) as u32;
            let (ok, c) = read_ghost_both(&env, &cname, &sc.map, &sc.sha, crc, rng.below(2) == 0);
            n += c;
            loaded += ok as usize;
        }
    }
    eprintln!(
        "ghost: 60 recordings ({items} items), {written} files byte-identical, {loaded} successful loads, {n} compared values"
    );
}

// ---------------------------------------------------------------------------
// Hand-made chunk streams: every chunk kind and error path of the reader.

fn rbytes(rng: &mut Rng, max: u64, mul: usize) -> Vec<u8> {
    let len = rng.below(max) as usize * mul;
    rng.bytes(len)
}

fn rbytes1(rng: &mut Rng, max: u64) -> Vec<u8> {
    let len = rng.below(max) as usize + 1;
    rng.bytes(len)
}

fn encode_payload(bytes: &[u8]) -> Vec<u8> {
    let mut padded = bytes.to_vec();
    while padded.len() % 4 != 0 {
        padded.push(0);
    }
    let ints: Vec<i32> = padded
        .chunks_exact(4)
        .map(|c| i32::from_ne_bytes(c.try_into().unwrap()))
        .collect();
    let mut tmp = vec![0u8; 1 << 17];
    let n = renet_shared::compression::compress(&ints, &mut tmp).unwrap();
    huffman(&tmp[..n])
}

fn huffman(raw: &[u8]) -> Vec<u8> {
    let h = renet_shared::huffman::Huffman::new();
    let mut out = vec![0u8; 1 << 17];
    let n = h.compress(raw, &mut out).unwrap();
    out.truncate(n);
    out
}

fn chunk(ty: u8, payload: &[u8], size_form: u8) -> Vec<u8> {
    let size = payload.len();
    let mut v = Vec::new();
    match size_form {
        0 if size < 30 => v.push((ty << 5) | size as u8),
        0 | 1 if size < 256 => {
            v.push((ty << 5) | 30);
            v.push(size as u8);
        }
        _ => {
            v.push((ty << 5) | 31);
            v.push(size as u8);
            v.push((size >> 8) as u8);
        }
    }
    v.extend_from_slice(payload);
    v
}

fn crafted_demo(rng: &mut Rng, version: u8, delta: &SnapshotDelta) -> (Vec<u8>, usize) {
    let mut d = Vec::new();
    let mut h = DemoHeader {
        marker: HEADER_MARKER,
        version,
        ..Default::default()
    };
    h.netversion[..3].copy_from_slice(b"0.6");
    h.map_name[..3].copy_from_slice(b"dm1");
    h.type_[..6].copy_from_slice(b"client");
    let map = rbytes(rng, 100, 1);
    h.map_size = (map.len() as u32).to_be_bytes();
    d.extend_from_slice(&h.to_bytes());
    if version > 3 {
        d.extend_from_slice(&TimelineMarkers::default().to_bytes());
    }
    if version >= 6 {
        d.extend_from_slice(&SHA256_EXTENSION);
        d.extend(rng.bytes(32));
    }
    d.extend(&map);
    let mut world = World::new(rng);
    let mut last: Option<Snapshot> = None;
    let mut tick: i32 = rng.below(1000) as i32;
    let mut kinds = 0;
    // start with a key frame so that most streams scan
    d.push(0xc0);
    d.extend((tick as u32).to_be_bytes());
    if rng.below(5) != 0 {
        let s = world.snapshot();
        d.extend(chunk(1, &encode_payload(s.as_bytes()), 0));
        last = Some(s);
    }
    let fatal_rate = [2, 8, 30, 200][rng.below(4) as usize];
    // many key frames on few (also decreasing) ticks: SetPos' key frame guess
    // goes through the float -> size_t conversion of negative values
    let dense = rng.below(3) == 0;
    let mut max_tick = tick;
    for _ in 0..rng.below(600) + 20 {
        let mut k = rng.below(40);
        if k >= 33 && rng.below(fatal_rate) != 0 {
            k = 28;
        }
        match k {
            0..=7 => {
                // full tick marker, keyframe or not; sometimes backwards or duplicate
                tick = if dense {
                    tick + rng.below(5) as i32 - 2
                } else {
                    match rng.below(10) {
                        0 => tick - rng.below(300) as i32,
                        1 => tick,
                        _ => tick + rng.below(400) as i32 + 1,
                    }
                }
                .max(0);
                let kf = dense || rng.below(3) == 0;
                d.push(0x80 | if kf { 0x40 } else { 0 });
                d.extend((tick as u32).to_be_bytes());
            }
            8..=15 => {
                // compressed tick delta (0x20) or legacy delta for old versions
                let delta = rng.below(if dense { 2 } else { 32 }) as u8;
                if version < 5 && rng.below(2) == 0 {
                    let legacy = rng.below(if dense { 2 } else { 64 }) as u8;
                    d.push(0x80 | legacy);
                    tick += legacy as i32;
                } else {
                    d.push(0x80 | 0x20 | delta);
                    tick += delta as i32;
                }
            }
            16..=21 => {
                world.step(rng, false);
                let s = world.snapshot();
                d.extend(chunk(1, &encode_payload(s.as_bytes()), rng.below(3) as u8));
                last = Some(s);
            }
            22..=27 => {
                world.step(rng, false);
                let s = world.snapshot();
                let payload = match &last {
                    Some(l) if rng.below(4) != 0 => {
                        let dl = delta.create_delta(l, &s);
                        let b: Vec<u8> = dl.iter().flat_map(|i| i.to_ne_bytes()).collect();
                        encode_payload(&b)
                    }
                    _ => encode_payload(&rbytes(rng, 40, 4)),
                };
                d.extend(chunk(3, &payload, rng.below(3) as u8));
                last = Some(s);
            }
            28..=31 => {
                let m = rbytes(rng, 80, 1);
                d.extend(chunk(2, &encode_payload(&m), rng.below(3) as u8));
            }
            32 => d.extend(chunk(0, &encode_payload(&rng.bytes(8)), 0)),
            33 => {
                // invalid snapshot words
                d.extend(chunk(1, &encode_payload(&rbytes(rng, 10, 4)), 0));
            }
            34 => {
                // intpack error: a varint that never ends
                d.extend(chunk(rng.below(4) as u8, &huffman(&[0x80, 0x80]), 0));
            }
            35 => d.extend(chunk(rng.below(4) as u8, &rbytes1(rng, 20), 0)),
            36 => d.extend(chunk(rng.below(4) as u8, &[], rng.below(3) as u8)),
            37 => {
                // tick out of range
                d.push(0xc0);
                d.extend([0x70, 0, 0, rng.below(256) as u8]);
            }
            38 => {
                // huge declared size
                d.push((2 << 5) | 31);
                d.extend([0xff, 0xff]);
            }
            _ => d.extend(rbytes(rng, 4, 1)),
        }
        kinds += 1;
        max_tick = max_tick.max(tick);
    }
    // End on the highest tick: upstream (and the port) loops forever in
    // SetPos when the wanted tick is never reached again, e.g. with a first
    // tick above the last one.
    d.push(0x80);
    d.extend(((max_tick + 1) as u32).to_be_bytes());
    (d, kinds)
}

#[test]
fn player_crafted_chunks_match_cpp() {
    let _g = lock();
    let env = Env::new("crafted");
    let mut rng = Rng::new(2024);
    let mut n = 0;
    let mut counts = [0usize; 12];
    let mut loaded = 0;
    let mut chunks = 0;
    let mut errors: std::collections::BTreeMap<String, usize> = Default::default();
    let delta = env.delta.lock().unwrap().clone();
    for i in 0..300 {
        let version = [3, 4, 5, 6, 6, 6][rng.below(6) as usize];
        let (d, k) = crafted_demo(&mut rng, version, &delta);
        chunks += k;
        let name = format!("x{i}.demo");
        env.put(&name, &d);
        let mut p = Players::new(&env, true, rng.below(2) == 0);
        let (ok, c) = p.load(&env, &name);
        n += c;
        if ok {
            loaded += 1;
            n += play_script(&env, &mut p, &mut rng, 150, &mut counts);
        }
        *errors.entry(p.rs.error_message().to_owned()).or_default() += 1;
    }
    n += env.compare_delta_stats();
    eprintln!(
        "crafted: 300 demos ({chunks} chunks, versions 3-6), {loaded} loaded, final errors {errors:?}, {n} compared values"
    );
}
