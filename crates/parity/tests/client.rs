//! Differential tests: `renet-client` against the original C++ of
//! `engine/client/{smooth_time,graph,client,sixup_translate_system}.cpp`
//! (shim: `cpp/client.cpp`).

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_longlong, c_void};

use renet_client::graph::Graph;
use renet_client::sixup::{self, TranslationContext};
use renet_client::smooth_time::{AdjustDirection, SmoothTime};
use renet_client::{timing, util};
use renet_engine::renet_console::ColorRGBA;
use renet_engine::serverinfo::ServerInfo;
use renet_net::addr::NetAddr;
use renet_parity::Rng;
use renet_protocol::message::MsgPacker;
use renet_protocol::uuid::OFFSET_UUID;
use renet_shared::packer::{Packer, Unpacker};

unsafe extern "C" {
    fn cpp_client_st_new() -> *mut c_void;
    fn cpp_client_st_free(p: *mut c_void);
    fn cpp_client_st_init(p: *mut c_void, target: c_longlong, now: c_longlong);
    fn cpp_client_st_set_adjust_speed(p: *mut c_void, dir: c_int, value: f32);
    fn cpp_client_st_get(p: *mut c_void, now: c_longlong) -> c_longlong;
    fn cpp_client_st_update(
        p: *mut c_void,
        graph: *mut c_void,
        target: c_longlong,
        time_left: c_int,
        dir: c_int,
        now: c_longlong,
    );
    fn cpp_client_st_update_margin(p: *mut c_void, margin: c_longlong);
    fn cpp_client_st_state(
        p: *mut c_void,
        out4: *mut c_longlong,
        spike: *mut c_int,
        speed2: *mut f32,
    );

    fn cpp_client_graph_new(max_entries: c_int, precision: c_int, summary: c_int) -> *mut c_void;
    fn cpp_client_graph_free(p: *mut c_void);
    fn cpp_client_graph_init(p: *mut c_void, min: f32, max: f32);
    fn cpp_client_graph_insert(
        p: *mut c_void,
        time: c_longlong,
        value: f32,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    );
    fn cpp_client_graph_scale(p: *mut c_void, wanted: c_longlong);
    fn cpp_client_graph_dump(
        p: *mut c_void,
        stats: *mut c_longlong,
        entries: *mut c_longlong,
        max: c_int,
        first_scaled: *mut c_int,
    ) -> c_int;

    fn cpp_client_prediction_time(predicted: c_longlong, game: c_longlong) -> c_int;
    fn cpp_client_prediction_tick(
        pt: c_int,
        limit: c_int,
        percent: c_int,
        pred_tick: c_int,
        game_tick: c_int,
    ) -> c_int;
    fn cpp_client_smooth_tick(
        game: c_longlong,
        pred: c_longlong,
        mix: f32,
        tick: *mut c_int,
        intra: *mut f32,
    );
    fn cpp_client_intra_ticks(
        cur: c_int,
        prev: c_int,
        now: c_longlong,
        pred_now: c_longlong,
        out4: *mut f32,
        new_pred: *mut c_int,
    );
    fn cpp_client_snapshot_time_left(game_tick: c_int, now: c_longlong) -> c_longlong;
    fn cpp_client_input_timing_target(
        predicted: c_longlong,
        now: c_longlong,
        time: c_longlong,
        time_left: c_int,
    ) -> c_longlong;

    fn cpp_client_repack(
        id: c_int,
        system: c_int,
        no_translate: c_int,
        data: *const u8,
        size: c_int,
        sixup: c_int,
        out: *mut u8,
        out_size: *mut c_int,
    ) -> c_int;
    fn cpp_client_timeout_code(
        seed: *const c_char,
        addrs: *const u8,
        n: c_int,
        dummy: c_int,
        out: *mut c_char,
        out_size: c_int,
    );
    fn cpp_client_map_download_filename(
        name: *const c_char,
        has_sha: c_int,
        sha: *const u8,
        crc: c_int,
        temp: c_int,
        out: *mut c_char,
        out_size: c_int,
    );
    fn cpp_client_server_caps(version: c_int, flags: c_int, sixup: c_int) -> c_int;
    fn cpp_client_to_version(s: *const c_char, out3: *mut c_int);
    fn cpp_client_valid_filename(s: *const c_char) -> c_int;
    fn cpp_client_player_flags_six_to_seven(flags: c_int) -> c_int;
    fn cpp_client_translate_sys(
        msg_id: *mut c_int,
        system: c_int,
        data: *const u8,
        size: c_int,
        addr: *const u8,
        ctx3: *mut c_int,
        is_ex: *mut c_int,
        packed: *mut u8,
        packed_size: *mut c_int,
        unpacker_pos: *mut c_int,
        info_strings: *mut c_char,
        info_ints: *mut c_int,
    ) -> c_int;
}

const FREQ: i64 = 1_000_000_000;

fn cstr_out(buf: &[c_char]) -> String {
    unsafe { CStr::from_ptr(buf.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

fn rand_i64(rng: &mut Rng, span: i64) -> i64 {
    (rng.below(2 * span as u64) as i64) - span
}

fn rand_f32(rng: &mut Rng) -> f32 {
    rng.below(100_000) as f32 / 1000.0
}

// ---------------------------------------------------------------- graph

struct CppGraph(*mut c_void);

impl CppGraph {
    fn new(max: i32, precision: i32, summary: bool) -> Self {
        CppGraph(unsafe { cpp_client_graph_new(max, precision, summary as c_int) })
    }
    fn dump(&self) -> (Vec<i64>, Vec<[i64; 7]>, i32) {
        let mut stats = [0i64; 6];
        let mut entries = vec![0i64; 7 * 4096];
        let mut first = -1;
        let n = unsafe {
            cpp_client_graph_dump(
                self.0,
                stats.as_mut_ptr(),
                entries.as_mut_ptr(),
                4096,
                &mut first,
            )
        };
        let e = (0..n as usize)
            .map(|i| {
                let mut a = [0i64; 7];
                a.copy_from_slice(&entries[i * 7..i * 7 + 7]);
                a
            })
            .collect();
        (stats.to_vec(), e, first)
    }
}

impl Drop for CppGraph {
    fn drop(&mut self) {
        unsafe { cpp_client_graph_free(self.0) }
    }
}

fn bits(f: f32) -> i64 {
    f.to_bits() as i32 as i64 & 0xffff_ffff
}

fn rust_graph_dump(g: &Graph) -> (Vec<i64>, Vec<[i64; 7]>, i32) {
    let (total, avg, min_axis, max_axis, min_v, max_v) = g.stats();
    let stats = vec![
        total,
        bits(avg),
        bits(min_axis),
        bits(max_axis),
        bits(min_v),
        bits(max_v),
    ];
    let all = g.entries();
    let scaled = g.scaled_entries();
    let first = if scaled.is_empty() {
        -1
    } else {
        (all.len() - scaled.len()) as i32
    };
    let e = all
        .iter()
        .map(|e| {
            [
                e.time,
                bits(e.value),
                bits(e.color.x),
                bits(e.color.y),
                bits(e.color.z),
                bits(e.color.a),
                e.apply_color as i64,
            ]
        })
        .collect();
    (stats, e, first)
}

fn cpp_dump_normalized(g: &CppGraph) -> (Vec<i64>, Vec<[i64; 7]>, i32) {
    let (mut s, mut e, f) = g.dump();
    for v in s.iter_mut().skip(1) {
        *v &= 0xffff_ffff;
    }
    for row in e.iter_mut() {
        for v in row.iter_mut().skip(1).take(5) {
            *v &= 0xffff_ffff;
        }
    }
    (s, e, f)
}

#[test]
fn graph_insert_scale() {
    let mut rng = Rng::new(0x6EA9);
    let mut cases = 0;
    for _ in 0..300 {
        let max = 8 + rng.below(200) as i32;
        let precision = rng.below(4) as i32;
        let summary = rng.below(2) == 1;
        let mut rg = Graph::new(max as usize, precision, summary);
        let cg = CppGraph::new(max, precision, summary);
        let (min, maxv) = (rand_f32(&mut rng) - 50.0, rand_f32(&mut rng));
        rg.init(min, maxv);
        unsafe { cpp_client_graph_init(cg.0, min, maxv) };
        let mut t = rng.below(FREQ as u64) as i64;
        let ops = 1 + rng.below(400);
        for _ in 0..ops {
            match rng.below(10) {
                0 => {
                    let w = rng.below(5 * FREQ as u64) as i64;
                    rg.scale(w);
                    unsafe { cpp_client_graph_scale(cg.0, w) };
                }
                1 => {
                    let (a, b) = (rand_f32(&mut rng) - 50.0, rand_f32(&mut rng));
                    rg.init(a, b);
                    unsafe { cpp_client_graph_init(cg.0, a, b) };
                }
                _ => {
                    t += rng.below(FREQ as u64 / 10) as i64;
                    let v = rand_f32(&mut rng) - 20.0;
                    let c =
                        ColorRGBA::new(rng.below(2) as f32, rng.below(3) as f32 / 2.0, 0.5, 0.75);
                    rg.insert_at(t, v, c);
                    unsafe { cpp_client_graph_insert(cg.0, t, v, c.x, c.y, c.z, c.a) };
                }
            }
            assert_eq!(
                rust_graph_dump(&rg),
                cpp_dump_normalized(&cg),
                "graph max={max} p={precision} s={summary}"
            );
            cases += 1;
        }
    }
    eprintln!("graph: {cases} states compared");
}

// ---------------------------------------------------------------- smooth time

struct CppSt(*mut c_void);
impl Drop for CppSt {
    fn drop(&mut self) {
        unsafe { cpp_client_st_free(self.0) }
    }
}

fn cpp_st_state(p: *mut c_void) -> (i64, i64, i64, i64, i32, [f32; 2]) {
    let mut o = [0i64; 4];
    let mut spike = 0;
    let mut sp = [0f32; 2];
    unsafe { cpp_client_st_state(p, o.as_mut_ptr(), &mut spike, sp.as_mut_ptr()) };
    (o[0], o[1], o[2], o[3], spike, sp)
}

#[test]
fn smooth_time_sequences() {
    let mut rng = Rng::new(0x5A007);
    let mut cases = 0;
    for _ in 0..400 {
        let mut rs = SmoothTime::default();
        let cs = CppSt(unsafe { cpp_client_st_new() });
        let mut rg = Graph::new(128, 2, false);
        let cg = CppGraph::new(128, 2, false);
        rg.init(-200.0, 200.0);
        unsafe { cpp_client_graph_init(cg.0, -200.0, 200.0) };
        let mut now = 1_000 * FREQ + rng.below(FREQ as u64) as i64;
        let target = now + rand_i64(&mut rng, FREQ);
        rs.init(target, now);
        unsafe { cpp_client_st_init(cs.0, target, now) };
        for _ in 0..200 {
            now += rng.below(FREQ as u64 / 20) as i64;
            match rng.below(8) {
                0 => {
                    let dir = rng.below(2) as i32;
                    let v = rng.below(1000) as f32 / 100.0;
                    let d = if dir == 0 {
                        AdjustDirection::Down
                    } else {
                        AdjustDirection::Up
                    };
                    rs.set_adjust_speed(d, v);
                    unsafe { cpp_client_st_set_adjust_speed(cs.0, dir, v) };
                }
                1 => {
                    let m = rand_i64(&mut rng, FREQ / 10);
                    rs.update_margin(m);
                    unsafe { cpp_client_st_update_margin(cs.0, m) };
                }
                2 | 3 => {
                    assert_eq!(rs.get(now), unsafe { cpp_client_st_get(cs.0, now) });
                }
                _ => {
                    // targets near the current value, with occasional spikes
                    let base = rs.get(now);
                    let span = if rng.below(6) == 0 { FREQ } else { FREQ / 50 };
                    let t = base + rand_i64(&mut rng, span);
                    let time_left = rand_i64(&mut rng, 200) as i32;
                    let dir = rng.below(2) as i32;
                    let d = if dir == 0 {
                        AdjustDirection::Down
                    } else {
                        AdjustDirection::Up
                    };
                    rs.update(&mut rg, t, time_left, d, now);
                    unsafe { cpp_client_st_update(cs.0, cg.0, t, time_left, dir, now) };
                }
            }
            assert_eq!(rs.state(), cpp_st_state(cs.0));
            cases += 1;
        }
        assert_eq!(rust_graph_dump(&rg), cpp_dump_normalized(&cg));
    }
    eprintln!("smooth time: {cases} states compared");
}

// ---------------------------------------------------------------- tick math

#[test]
fn tick_arithmetic() {
    let mut rng = Rng::new(0x71C);
    let n = 20_000;
    for _ in 0..n {
        let game = 100 * FREQ + rng.below(1000 * FREQ as u64) as i64;
        let pred = game + rng.below(FREQ as u64) as i64;
        assert_eq!(timing::prediction_time(pred, game), unsafe {
            cpp_client_prediction_time(pred, game)
        });

        let pt = rng.below(2000) as i32;
        let limit = if rng.below(2) == 0 {
            0
        } else {
            rng.below(500) as i32
        };
        let percent = rng.below(101) as i32;
        let gt = rng.below(1_000_000) as i32;
        let ptk = gt + rng.below(100) as i32;
        assert_eq!(
            timing::prediction_tick(pt, limit, percent, ptk, gt),
            unsafe { cpp_client_prediction_tick(pt, limit, percent, ptk, gt) },
            "prediction_tick({pt},{limit},{percent},{ptk},{gt})"
        );

        let mix = rng.below(1200) as f32 / 1000.0 - 0.1;
        let (mut t, mut i) = (0, 0.0);
        unsafe { cpp_client_smooth_tick(game, pred, mix, &mut t, &mut i) };
        let (rt, ri) = timing::smooth_tick(game, pred, mix);
        assert_eq!((rt, ri.to_bits()), (t, i.to_bits()));

        let cur = 1 + rng.below(1_000_000) as i32;
        let prev = cur - 1 - rng.below(3) as i32;
        let now = prev as i64 * FREQ / 50 + rng.below(FREQ as u64 / 25) as i64;
        let pred_now = now + rng.below(FREQ as u64) as i64;
        let mut o = [0f32; 4];
        let mut np = 0;
        unsafe { cpp_client_intra_ticks(cur, prev, now, pred_now, o.as_mut_ptr(), &mut np) };
        let r = timing::intra_ticks(cur, prev, now, pred_now);
        assert_eq!(
            [
                r.game_intra_tick,
                r.game_tick_time,
                r.game_intra_tick_since_prev,
                r.pred_intra_tick
            ]
            .map(f32::to_bits),
            o.map(f32::to_bits)
        );
        assert_eq!(r.new_pred_tick, np);

        assert_eq!(timing::snapshot_time_left(cur, now), unsafe {
            cpp_client_snapshot_time_left(cur, now)
        });
        let tl = rand_i64(&mut rng, 2000) as i32;
        let time = now - rng.below(FREQ as u64) as i64;
        assert_eq!(timing::input_timing_target(pred, now, time, tl), unsafe {
            cpp_client_input_timing_target(pred, now, time, tl)
        });
    }
    eprintln!("tick math: {n} inputs x 6 functions");
}

// ---------------------------------------------------------------- repack

fn rand_msg_id(rng: &mut Rng) -> i32 {
    match rng.below(4) {
        0 => OFFSET_UUID + rng.below(40) as i32,
        1 => rng.below(64) as i32,
        _ => rng.below(32) as i32,
    }
}

#[test]
fn repack_msg() {
    let mut rng = Rng::new(0x2E9AC);
    let n = 20_000;
    let mut sendable = 0;
    for _ in 0..n {
        let id = rand_msg_id(&mut rng);
        let system = rng.below(2) == 1;
        let no_translate = rng.below(5) == 0;
        let sixup = rng.below(2) == 1;
        let len = rng.below(64) as usize;
        let data = rng.bytes(len);
        let mut msg = MsgPacker::new(id, system, no_translate);
        msg.packer.add_raw(&data);
        let r = sixup::repack_msg(&msg, sixup);
        let mut out = vec![0u8; 4096];
        let mut out_size = 0;
        let ok = unsafe {
            cpp_client_repack(
                id,
                system as c_int,
                no_translate as c_int,
                data.as_ptr(),
                len as c_int,
                sixup as c_int,
                out.as_mut_ptr(),
                &mut out_size,
            )
        };
        assert_eq!(
            r.is_some(),
            ok != 0,
            "repack id={id} sys={system} nt={no_translate} sixup={sixup}"
        );
        if let Some(p) = r {
            assert_eq!(
                p.data(),
                &out[..out_size as usize],
                "repack id={id} sys={system} sixup={sixup}"
            );
            sendable += 1;
        }
    }
    eprintln!("repack: {n} messages ({sendable} sendable)");
}

// ---------------------------------------------------------------- small helpers

fn rand_ascii(rng: &mut Rng, max: usize, alphabet: &[u8]) -> String {
    let len = rng.below(max as u64 + 1) as usize;
    (0..len)
        .map(|_| alphabet[rng.below(alphabet.len() as u64) as usize] as char)
        .collect()
}

fn rand_addr(rng: &mut Rng) -> NetAddr {
    let mut ip = [0u8; 16];
    ip.copy_from_slice(&rng.bytes(16));
    NetAddr {
        type_: [1u32, 2, 1 | 32, 4][rng.below(4) as usize],
        ip,
        port: rng.below(65536) as u16,
    }
}

#[test]
fn timeout_codes() {
    let mut rng = Rng::new(0x7140);
    let n = 3000;
    for _ in 0..n {
        let seed = rand_ascii(&mut rng, 63, b"0123456789abcdefABCDEF-_ ");
        let count = rng.below(17) as usize;
        let addrs: Vec<NetAddr> = (0..count).map(|_| rand_addr(&mut rng)).collect();
        let dummy = rng.below(2) == 1;
        let bytes: Vec<u8> = addrs.iter().flat_map(util::netaddr_bytes).collect();
        let mut out = [0 as c_char; 64];
        let cs = CString::new(seed.clone()).unwrap();
        unsafe {
            cpp_client_timeout_code(
                cs.as_ptr(),
                bytes.as_ptr(),
                count as c_int,
                dummy as c_int,
                out.as_mut_ptr(),
                64,
            )
        };
        assert_eq!(
            util::generate_timeout_code(&seed, &addrs, dummy),
            cstr_out(&out)
        );
    }
    eprintln!("timeout codes: {n}");
}

#[test]
fn map_download_filenames() {
    let mut rng = Rng::new(0xD0E);
    let n = 3000;
    for _ in 0..n {
        let name = rand_ascii(&mut rng, 300, b"abcdefghijklmnopqrstuvwxyz_0123456789-");
        let sha: Option<[u8; 32]> = if rng.below(2) == 0 {
            let mut s = [0u8; 32];
            s.copy_from_slice(&rng.bytes(32));
            Some(s)
        } else {
            None
        };
        let crc = rng.next_u64() as i32;
        let temp = rng.below(2) == 1;
        let mut out = [0 as c_char; 512];
        let cn = CString::new(name.clone()).unwrap();
        let zero = [0u8; 32];
        unsafe {
            cpp_client_map_download_filename(
                cn.as_ptr(),
                sha.is_some() as c_int,
                sha.as_ref().unwrap_or(&zero).as_ptr(),
                crc,
                temp as c_int,
                out.as_mut_ptr(),
                256,
            )
        };
        let r = util::format_map_download_filename(&name, sha.as_ref(), crc, temp);
        assert_eq!(r, cstr_out(&out), "name={name} temp={temp}");
    }
    eprintln!("map download filenames: {n}");
}

#[test]
fn capabilities_versions_flags_filenames() {
    let mut rng = Rng::new(0xCA95);
    let n = 5000;
    for _ in 0..n {
        let version = rng.below(8) as i32 - 1;
        let flags = rng.next_u64() as i32 & 0x7f;
        let sixup = rng.below(2) == 1;
        let c = util::get_server_capabilities(version, flags, sixup);
        let rb = c.chat_timeout_code as i32
            | (c.any_player_flag as i32) << 1
            | (c.ping_ex as i32) << 2
            | (c.allow_dummy as i32) << 3
            | (c.sync_weapon_input as i32) << 4;
        assert_eq!(
            rb,
            unsafe { cpp_client_server_caps(version, flags, sixup as c_int) },
            "caps v={version} f={flags}"
        );

        let s = rand_ascii(&mut rng, 20, b"0123456789..-abc ");
        let cs = CString::new(s.clone()).unwrap();
        let mut o = [0i32; 3];
        unsafe { cpp_client_to_version(cs.as_ptr(), o.as_mut_ptr()) };
        let (a, b, c) = util::to_version(&s);
        assert_eq!([a, b, c], o, "to_version({s:?})");

        let pf = rng.next_u64() as i32;
        assert_eq!(sixup::player_flags_six_to_seven(pf), unsafe {
            cpp_client_player_flags_six_to_seven(pf)
        });

        let f: String = rand_ascii(&mut rng, 12, b"ab.-_ /\\:*?\"<>|\x01\x7fAZ09\t");
        let cf = CString::new(f.clone()).unwrap();
        assert_eq!(
            util::str_valid_filename(&f),
            unsafe { cpp_client_valid_filename(cf.as_ptr()) } != 0,
            "valid_filename({f:?})"
        );
    }
    eprintln!("caps/versions/player flags/valid filenames: {n} each");
}

// ---------------------------------------------------------------- TranslateSysMsg

fn rand_payload(rng: &mut Rng) -> Vec<u8> {
    let mut p = Packer::new();
    for _ in 0..rng.below(14) {
        if rng.below(3) == 0 {
            let s = rand_ascii(rng, 40, b" abcXYZ019-_.\x01\t");
            p.add_string_ex(s.as_bytes(), 0, true);
        } else {
            p.add_int(rand_i64(rng, 1 << 20) as i32);
        }
    }
    let mut v = p.data().to_vec();
    if rng.below(10) == 0 {
        v.truncate(rng.below(v.len() as u64 + 1) as usize);
    }
    v
}

#[test]
fn translate_sys_msg() {
    let mut rng = Rng::new(0x7E57);
    let n = 20_000;
    let mut translated = 0;
    for _ in 0..n {
        let id0 = match rng.below(5) {
            0 => OFFSET_UUID + rng.below(30) as i32,
            _ => rng.below(40) as i32 - 1,
        };
        let system = rng.below(6) != 0;
        let data = rand_payload(&mut rng);
        let addr = NetAddr {
            type_: 1 | 32,
            ip: {
                let mut ip = [0u8; 16];
                ip[..4].copy_from_slice(&rng.bytes(4));
                ip
            },
            port: rng.below(65536) as u16,
        };
        let ctx0 = [
            rng.below(1 << 20) as i32,
            rng.below(2000) as i32,
            rng.below(20) as i32,
        ];

        // C++
        let mut cid = id0;
        let mut cctx = ctx0;
        let mut is_ex = 0;
        let mut packed = vec![0u8; 4096];
        let mut packed_size = 0;
        let mut pos = 0;
        let mut strs = [0 as c_char; 512];
        let mut ints = [0i32; 6];
        let cres = unsafe {
            cpp_client_translate_sys(
                &mut cid,
                system as c_int,
                data.as_ptr(),
                data.len() as c_int,
                util::netaddr_bytes(&addr).as_ptr(),
                cctx.as_mut_ptr(),
                &mut is_ex,
                packed.as_mut_ptr(),
                &mut packed_size,
                &mut pos,
                strs.as_mut_ptr(),
                ints.as_mut_ptr(),
            )
        };

        // Rust
        let mut rid = id0;
        let mut ctx = TranslationContext {
            map_download_total_size: ctx0[0],
            map_download_chunk_size: ctx0[1],
            map_download_chunks_per_request: ctx0[2],
        };
        let mut up = Unpacker::new(&data);
        let mut packer = Packer::new();
        let mut info = ServerInfo::default();
        let r = sixup::translate_sys_msg(
            &mut rid,
            system,
            &mut up,
            &mut packer,
            &addr,
            &mut ctx,
            &mut info,
        );

        let what = format!("id={id0} sys={system} data={data:?}");
        assert_eq!(
            (r.result, r.is_ex_msg, rid),
            (cres, is_ex != 0, cid),
            "{what}"
        );
        assert_eq!(
            [
                ctx.map_download_total_size,
                ctx.map_download_chunk_size,
                ctx.map_download_chunks_per_request
            ],
            cctx,
            "{what}"
        );
        // the packer is only meaningful (and only reset) when translated
        if cres == 0 && is_ex == 0 {
            assert_eq!(packer.data(), &packed[..packed_size as usize], "{what}");
            translated += 1;
        }
        assert_eq!(up.error() as i32, ints[5], "{what}");
        let rs = format!(
            "{}|{}|{}|{}",
            info.address, info.version, info.name, info.game_type
        );
        assert_eq!(rs, cstr_out(&strs), "{what}");
        assert_eq!(
            [
                info.flags,
                info.num_players,
                info.max_players,
                info.num_clients,
                info.max_clients
            ],
            ints[..5],
            "{what}"
        );
    }
    eprintln!("translate_sys_msg: {n} messages ({translated} translated into the packer)");
}
