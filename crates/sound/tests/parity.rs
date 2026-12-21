//! Differential tests against the original `engine/client/sound.cpp`
//! (built with `--features cpp-parity`, see build.rs and parity/).
#![cfg(renet_cpp_parity)]

use std::os::raw::{c_char, c_int, c_uchar, c_void};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, Once};

use renet_sound::{
    FLAG_LOOP, FLAG_NO_PANNING, FLAG_POS, FLAG_PREVIEW, NUM_CHANNELS, NUM_SAMPLES, NUM_VOICES,
    NullBackend, Sound, VoiceHandle,
};

unsafe extern "C" {
    fn cpp_sound_new(rate: c_int, max_frames: u32, master: c_int) -> *mut c_void;
    fn cpp_sound_free(s: *mut c_void);
    fn cpp_sound_set_enabled(s: *mut c_void, en: c_int);
    fn cpp_sound_load_mem(
        s: *mut c_void,
        wv: c_int,
        data: *const c_uchar,
        size: u32,
        force: c_int,
        name: *const c_char,
    ) -> c_int;
    fn cpp_sound_unload(s: *mut c_void, id: c_int);
    fn cpp_sound_sample(s: *mut c_void, id: c_int, out: *mut c_int);
    fn cpp_sound_sample_data(s: *mut c_void, id: c_int, buf: *mut i16, cap: usize) -> usize;
    fn cpp_sound_voice(s: *mut c_void, id: c_int, i: *mut c_int, f: *mut f32);
    fn cpp_sound_indices(s: *mut c_void, first_free: *mut c_int, next_voice: *mut c_int);
    fn cpp_sound_channel(s: *mut c_void, id: c_int, vol: *mut c_int, pan: *mut c_int);
    fn cpp_sound_set_channel(s: *mut c_void, id: c_int, vol: f32, pan: f32);
    fn cpp_sound_set_listener(s: *mut c_void, x: f32, y: f32);
    fn cpp_sound_play(
        s: *mut c_void,
        how: c_int,
        ch: c_int,
        sid: c_int,
        flags: c_int,
        vol: f32,
        x: f32,
        y: f32,
        id: *mut c_int,
        age: *mut c_int,
    );
    fn cpp_sound_voice_op(s: *mut c_void, op: c_int, id: c_int, age: c_int, a: f32, b: f32);
    fn cpp_sound_sample_op(s: *mut c_void, op: c_int, sid: c_int, t: f32) -> f32;
    fn cpp_sound_mix(s: *mut c_void, out: *mut i16, frames: u32);
    fn cpp_sound_advance_playback(s: *mut c_void, now: i64);
    fn cpp_sound_take_log(buf: *mut c_char, cap: usize) -> usize;
    fn cpp_gen_opus(
        channels: c_int,
        frames: c_int,
        gain: c_int,
        comments: *const c_char,
        seed: u32,
        size: *mut usize,
    ) -> *mut c_uchar;
    fn cpp_gen_wv(
        channels: c_int,
        bits: c_int,
        rate: c_int,
        frames: c_int,
        mode: c_int,
        seed: u32,
        size: *mut usize,
    ) -> *mut c_uchar;
    fn cpp_gen_free(p: *mut c_uchar);
}

// ---- deterministic rng (xorshift64*) ----
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn f(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.next() >> 40) as f32 / (1u64 << 24) as f32 * (hi - lo)
    }
    fn wild(&mut self) -> f32 {
        match self.below(12) {
            0 => -self.f(0.0, 2.0),
            1 => self.f(1.0, 3.0),
            2 => 0.0,
            3 => 1.0,
            4 => -0.0,
            5 => self.f(-1e6, 1e6),
            _ => self.f(0.0, 1.0),
        }
    }
}

// ---- log capture (C++ g_Log and a `log` logger, compared line by line) ----
static LOG: Mutex<String> = Mutex::new(String::new());
static SERIAL: Mutex<()> = Mutex::new(());

struct Capture;
impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        if !r.target().starts_with("sound") {
            return;
        }
        let lvl = match r.level() {
            log::Level::Error => 0,
            log::Level::Warn => 1,
            log::Level::Info => 2,
            log::Level::Debug => 3,
            log::Level::Trace => 4,
        };
        let mut l = LOG.lock().unwrap();
        l.push_str(&format!("{lvl} {}: {}\n", r.target(), r.args()));
    }
    fn flush(&self) {}
}

fn setup() -> MutexGuard<'static, ()> {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        log::set_logger(&Capture).unwrap();
        log::set_max_level(log::LevelFilter::Trace);
    });
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    take_logs();
    g
}

fn take_logs() -> (String, String) {
    let mut buf = vec![0 as c_char; 1 << 16];
    let mut c = Vec::new();
    loop {
        let n = unsafe { cpp_sound_take_log(buf.as_mut_ptr(), buf.len()) };
        if n == 0 {
            break;
        }
        c.extend(buf[..n].iter().map(|&b| b as u8));
    }
    let r = std::mem::take(&mut *LOG.lock().unwrap());
    (r, String::from_utf8_lossy(&c).into_owned())
}

// ---- generators ----
fn take(p: *mut c_uchar, n: usize) -> Vec<u8> {
    assert!(!p.is_null());
    let v = unsafe { std::slice::from_raw_parts(p, n) }.to_vec();
    unsafe { cpp_gen_free(p) };
    v
}
fn gen_opus(channels: i32, frames: i32, gain: i32, comments: &str, seed: u32) -> Vec<u8> {
    let c = std::ffi::CString::new(comments).unwrap();
    let mut n = 0;
    take(
        unsafe { cpp_gen_opus(channels, frames, gain, c.as_ptr(), seed, &mut n) },
        n,
    )
}
fn gen_wv(channels: i32, bits: i32, rate: i32, frames: i32, mode: i32, seed: u32) -> Vec<u8> {
    let mut n = 0;
    take(
        unsafe { cpp_gen_wv(channels, bits, rate, frames, mode, seed, &mut n) },
        n,
    )
}

fn vendor_audio() -> Vec<(String, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/ddnet-resources/data/audio");
    let mut v: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "wv"))
        .collect();
    v.sort();
    v.into_iter()
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read(&p).unwrap(),
            )
        })
        .collect()
}

// ---- the pair under test ----
struct Pair {
    r: Sound,
    c: *mut c_void,
    max_frames: u32,
}

impl Pair {
    fn new(rate: i32, max_frames: u32, master: i32) -> Self {
        let mut r = Sound::new(Box::new(NullBackend), None);
        r.init_headless(rate, max_frames, master);
        Pair {
            r,
            c: unsafe { cpp_sound_new(rate, max_frames, master) },
            max_frames,
        }
    }

    fn load(&mut self, wv: bool, data: &[u8], force: bool, name: &str) -> i32 {
        let cname = std::ffi::CString::new(name).unwrap();
        let a = if wv {
            self.r.load_wv_from_mem(data, force, name)
        } else {
            self.r.load_opus_from_mem(data, force, name)
        };
        let b = unsafe {
            cpp_sound_load_mem(
                self.c,
                wv as c_int,
                data.as_ptr(),
                data.len() as u32,
                force as c_int,
                cname.as_ptr(),
            )
        };
        assert_eq!(a, b, "load result for {name}");
        let (lr, lc) = take_logs();
        assert_eq!(lr, lc, "log lines for {name}");
        a
    }

    fn check_sample(&self, id: i32, with_data: bool) {
        let s = self.r.sample(id).unwrap();
        let mut o = [0 as c_int; 8];
        unsafe { cpp_sound_sample(self.c, id, o.as_mut_ptr()) };
        let mine = [
            s.is_loaded() as i32,
            s.num_frames(),
            s.rate(),
            s.channels(),
            s.loop_start(),
            s.paused_at(),
        ];
        assert_eq!(&mine[..], &o[..6], "sample {id} fields");
        if with_data && s.is_loaded() {
            let n = unsafe { cpp_sound_sample_data(self.c, id, std::ptr::null_mut(), 0) };
            let mut buf = vec![0i16; n];
            unsafe { cpp_sound_sample_data(self.c, id, buf.as_mut_ptr(), n) };
            assert!(
                s.data().unwrap() == &buf[..],
                "sample {id} data ({} vs {} shorts)",
                s.data().unwrap().len(),
                n
            );
        }
    }

    fn check(&self, ctx: &str) {
        let (ff, nv) = self.r.debug_indices();
        let (mut cf, mut cn) = (0, 0);
        unsafe { cpp_sound_indices(self.c, &mut cf, &mut cn) };
        assert_eq!((ff, nv), (cf, cn), "indices ({ctx})");
        for id in 0..NUM_SAMPLES as i32 {
            self.check_sample(id, false);
        }
        let voices = self.r.voices();
        for (i, v) in voices.iter().enumerate().take(NUM_VOICES) {
            let mut ci = [0 as c_int; 7];
            let mut cf = [0f32; 5];
            unsafe { cpp_sound_voice(self.c, i as c_int, ci.as_mut_ptr(), cf.as_mut_ptr()) };
            let mi = [
                v.sample.map_or(-1, |s| s as i32),
                v.channel as i32,
                v.age,
                v.tick,
                v.vol,
                v.flags,
                v.shape,
            ];
            assert_eq!(mi, ci, "voice {i} ints ({ctx})");
            let mf = [
                v.position[0],
                v.position[1],
                v.falloff,
                v.shape_a,
                v.shape_b,
            ];
            for k in 0..5 {
                assert!(
                    mf[k].to_bits() == cf[k].to_bits() || (mf[k].is_nan() && cf[k].is_nan()),
                    "voice {i} float {k}: {} vs {} ({ctx})",
                    mf[k],
                    cf[k]
                );
            }
        }
        let ch = self.r.channels();
        for (i, c) in ch.iter().enumerate().take(NUM_CHANNELS) {
            let (mut v, mut p) = (0, 0);
            unsafe { cpp_sound_channel(self.c, i as c_int, &mut v, &mut p) };
            assert_eq!((c.vol, c.pan), (v, p), "channel {i} ({ctx})");
        }
    }

    fn mix(&self, frames: u32) -> usize {
        let n = frames.min(self.max_frames) as usize * 2;
        let mut a = vec![0x5555i16; n + 8];
        let mut b = vec![0x5555i16; n + 8];
        self.r.mix(&mut a, frames);
        unsafe { cpp_sound_mix(self.c, b.as_mut_ptr(), frames) };
        assert!(a == b, "mix output differs ({} frames)", frames);
        a[..n].iter().filter(|&&x| x != 0).count()
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        unsafe { cpp_sound_free(self.c) };
    }
}

#[test]
fn decode_vendor_wv_all_rates() {
    let _g = setup();
    let files = vendor_audio();
    assert!(
        files.len() > 100,
        "data/audio has {} .wv files",
        files.len()
    );
    let mut compared = 0;
    for rate in [48000, 44100, 22050, 96000] {
        let mut p = Pair::new(rate, 2048, 100);
        for (name, data) in &files {
            let id = p.load(true, data, false, name);
            assert!(id >= 0, "{name} failed to load");
            p.check_sample(id, true);
            compared += 1;
        }
        p.check("after loading vendor files");
    }
    eprintln!(
        "vendor .wv decodes compared: {compared} ({} files x 4 mixing rates)",
        files.len()
    );
}

#[test]
fn decode_generated_and_broken_inputs() {
    let _g = setup();
    let mut cases: Vec<(bool, String, Vec<u8>)> = Vec::new();
    let comments = [
        "",
        "LOOP_START=1000",
        "LOOP_START=0",
        "LOOP_START=-5",
        "LOOP_START=99999999",
        "LOOP_START=abc",
        "LOOP_START=",
        "LOOP_START= 12",
        "LOOP_START=12 ",
        "LOOP_START=+",
        "loop_start=5",
        "TITLE=x\nLOOP_START=200\nLOOP_START=300",
        "LOOP_START=4294967297",
        "ENCODER=renet",
    ];
    let mut seed = 1;
    for ch in [1, 2, 3] {
        for frames in [0, 1, 500, 960, 4801, 48000, 100_001] {
            for (ci, c) in comments.iter().enumerate() {
                if ch == 3 && ci > 1 {
                    continue;
                }
                for gain in [0, 256, -1000] {
                    if gain != 0 && (ci > 1 || frames > 48000) {
                        continue;
                    }
                    seed += 1;
                    cases.push((
                        false,
                        format!("opus ch{ch} f{frames} g{gain} '{c}'"),
                        gen_opus(ch, frames, gain, c, seed),
                    ));
                }
            }
        }
    }
    for ch in [1, 2, 3] {
        for bits in [8, 16, 24] {
            for rate in [11025, 22050, 44100, 48000, 96000] {
                for mode in [0, 1, 2, 3] {
                    if mode == 2 && bits != 16 {
                        continue;
                    }
                    let b = if mode == 2 { 32 } else { bits };
                    for frames in [1, 777, 30_000] {
                        seed += 1;
                        cases.push((
                            true,
                            format!("wv ch{ch} b{b} r{rate} m{mode} f{frames}"),
                            gen_wv(ch, b, rate, frames, mode, seed),
                        ));
                    }
                }
            }
        }
    }
    // broken inputs: truncations, flipped bytes, garbage, empty, the other format
    let mut rng = Rng::new(7);
    let base: Vec<_> = cases
        .iter()
        .filter(|c| c.2.len() > 200)
        .take(40)
        .cloned()
        .collect();
    for (wv, name, data) in &base {
        for cut in [
            0,
            1,
            4,
            27,
            60,
            data.len() / 3,
            data.len() / 2,
            data.len() - 1,
        ] {
            cases.push((*wv, format!("{name} cut {cut}"), data[..cut].to_vec()));
        }
        for k in 0..4 {
            let mut d = data.clone();
            for _ in 0..1 + k * 3 {
                let i = rng.below(d.len() as u64) as usize;
                d[i] ^= 1 << rng.below(8);
            }
            cases.push((*wv, format!("{name} flip {k}"), d));
        }
        cases.push((!*wv, format!("{name} as other format"), data.clone()));
    }
    for k in 0..30 {
        let len = rng.below(3000) as usize;
        let d: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        cases.push((k % 2 == 0, format!("garbage {k}"), d));
    }

    let mut loaded = 0;
    let mut failed = 0;
    for rate in [48000, 44100] {
        let mut p = Pair::new(rate, 1024, 100);
        for (wv, name, data) in &cases {
            let id = p.load(*wv, data, false, name);
            if id >= 0 {
                p.check_sample(id, true);
                p.r.unload_sample(id);
                unsafe { cpp_sound_unload(p.c, id) };
                loaded += 1;
            } else {
                failed += 1;
            }
        }
        p.check("after generated inputs");
    }
    eprintln!(
        "generated/broken decodes compared: {} ({loaded} loaded, {failed} rejected)",
        loaded + failed
    );
    assert!(loaded > 200 && failed > 100);
}

#[test]
fn disabled_and_forced_loads() {
    let _g = setup();
    let wv = gen_wv(1, 16, 44100, 1000, 0, 3);
    let opus = gen_opus(2, 2000, 0, "LOOP_START=10", 4);
    let mut p = Pair::new(48000, 1024, 100);
    p.r.debug_set_enabled(false);
    unsafe { cpp_sound_set_enabled(p.c, 0) };
    for force in [false, true] {
        assert_eq!(p.load(true, &wv, force, "wv"), -1);
        let id = p.load(false, &opus, force, "opus");
        assert_eq!(id >= 0, force);
    }
    p.check("disabled");
}

#[test]
fn slot_exhaustion_and_reuse() {
    let _g = setup();
    let wv = gen_wv(2, 16, 48000, 50, 0, 9);
    let mut p = Pair::new(48000, 1024, 100);
    let mut ids = Vec::new();
    for _ in 0..NUM_SAMPLES + 3 {
        ids.push(p.load(true, &wv, false, "x"));
    }
    assert_eq!(ids.iter().filter(|&&i| i == -1).count(), 3);
    let mut rng = Rng::new(5);
    for _ in 0..2000 {
        let id = rng.below(NUM_SAMPLES as u64) as i32;
        if rng.below(2) == 0 {
            p.r.unload_sample(id);
            unsafe { cpp_sound_unload(p.c, id) };
        } else {
            p.load(true, &wv, false, "y");
        }
    }
    p.r.unload_sample(-1);
    unsafe { cpp_sound_unload(p.c, -1) };
    p.check("slot churn");
}

/// Random API sequences on both engines; state is compared after every call
/// and every mix buffer must be identical.
#[test]
fn engine_fuzz() {
    let _g = setup();
    let mut inputs: Vec<(bool, Vec<u8>)> = Vec::new();
    let files = vendor_audio();
    for (_, d) in files.iter().step_by(9) {
        inputs.push((true, d.clone()));
    }
    inputs.push((false, gen_opus(2, 30_000, 0, "LOOP_START=12000", 11)));
    inputs.push((false, gen_opus(1, 9_000, 0, "LOOP_START=8999", 12)));
    inputs.push((false, gen_opus(2, 3_000, 0, "", 13)));
    inputs.push((true, gen_wv(2, 16, 22050, 4000, 0, 14)));
    inputs.push((true, gen_wv(1, 16, 96000, 20000, 1, 15)));

    let mut ops = 0u64;
    let mut mixes = 0u64;
    let mut nonzero = 0usize;
    for (round, (rate, max_frames, master)) in [
        (48000, 2048u32, 30),
        (44100, 1024, 100),
        (48000, 256, 77),
        (22050, 4096, 100),
        (48000, 2048, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let mut p = Pair::new(rate, max_frames, master);
        let mut loaded: Vec<i32> = Vec::new();
        for (wv, d) in &inputs {
            let id = p.load(*wv, d, false, "fuzz");
            assert!(id >= 0);
            loaded.push(id);
        }
        let mut handles: Vec<VoiceHandle> = Vec::new();
        let mut rng = Rng::new(1000 + round as u64);
        let mut now: i64 = 1_000_000;
        for step in 0..6000 {
            let ctx = format!("round {round} step {step}");
            let pick_sample =
                |rng: &mut Rng, loaded: &[i32]| loaded[rng.below(loaded.len() as u64) as usize];
            let pick_handle = |rng: &mut Rng, h: &[VoiceHandle]| {
                if h.is_empty() || rng.below(10) == 0 {
                    VoiceHandle::new(rng.below(NUM_VOICES as u64) as i32, rng.below(3) as i32 - 1)
                } else {
                    h[rng.below(h.len() as u64) as usize]
                }
            };
            match rng.below(100) {
                0..=19 => {
                    let how = rng.below(3) as i32;
                    let ch = rng.below(NUM_CHANNELS as u64) as i32;
                    let sid = pick_sample(&mut rng, &loaded);
                    let mut flags = 0;
                    for f in [FLAG_LOOP, FLAG_POS, FLAG_NO_PANNING, FLAG_PREVIEW] {
                        if rng.below(3) == 0 {
                            flags |= f;
                        }
                    }
                    let vol = rng.wild();
                    let pos = [rng.f(-3000.0, 3000.0), rng.f(-3000.0, 3000.0)];
                    let h = match how {
                        0 => p.r.play(ch, sid, flags, vol),
                        1 => p.r.play_at(ch, sid, flags, vol, pos),
                        _ => p.r.play_with_position(ch, sid, flags, vol, pos),
                    };
                    let (mut id, mut age) = (0, 0);
                    unsafe {
                        cpp_sound_play(
                            p.c, how, ch, sid, flags, vol, pos[0], pos[1], &mut id, &mut age,
                        )
                    };
                    assert_eq!((h.id(), h.age()), (id, age), "play ({ctx})");
                    handles.push(h);
                    if handles.len() > 64 {
                        handles.remove(0);
                    }
                }
                20..=27 => {
                    let ch = rng.below(NUM_CHANNELS as u64) as i32;
                    let (v, pan) = (rng.wild(), if rng.below(2) == 0 { 0.0 } else { rng.wild() });
                    p.r.set_channel(ch, v, pan);
                    unsafe { cpp_sound_set_channel(p.c, ch, v, pan) };
                }
                28..=31 => {
                    let l = [rng.f(-3000.0, 3000.0), rng.f(-3000.0, 3000.0)];
                    p.r.set_listener_position(l);
                    unsafe { cpp_sound_set_listener(p.c, l[0], l[1]) };
                }
                32..=59 => {
                    let h = pick_handle(&mut rng, &handles);
                    let op = rng.below(7) as i32;
                    let (a, b) = match op {
                        2 => (rng.f(-3000.0, 3000.0), rng.f(-3000.0, 3000.0)),
                        3 => (
                            if rng.below(4) == 0 {
                                rng.f(-5.0, 0.0)
                            } else {
                                rng.f(0.0, 30.0)
                            },
                            0.0,
                        ),
                        4 | 5 => (rng.f(-10.0, 4000.0), rng.f(-10.0, 4000.0)),
                        _ => (rng.wild(), 0.0),
                    };
                    match op {
                        0 => p.r.set_voice_volume(h, a),
                        1 => p.r.set_voice_falloff(h, a),
                        2 => p.r.set_voice_position(h, [a, b]),
                        3 => p.r.set_voice_time_offset(h, a),
                        4 => p.r.set_voice_circle(h, a),
                        5 => p.r.set_voice_rectangle(h, a, b),
                        _ => p.r.stop_voice(h),
                    }
                    unsafe { cpp_sound_voice_op(p.c, op, h.id(), h.age(), a, b) };
                }
                60..=67 => {
                    let sid = pick_sample(&mut rng, &loaded);
                    let op = rng.below(7) as i32;
                    let t = rng.f(0.0, 0.999);
                    let mine = match op {
                        0 => {
                            p.r.pause(sid);
                            0.0
                        }
                        1 => {
                            p.r.stop(sid);
                            0.0
                        }
                        2 => {
                            p.r.stop_all();
                            0.0
                        }
                        3 => p.r.is_playing(sid) as i32 as f32,
                        4 => p.r.sample_total_time(sid),
                        5 => p.r.sample_current_time(sid),
                        _ => {
                            p.r.set_sample_current_time(sid, t);
                            0.0
                        }
                    };
                    let theirs = unsafe { cpp_sound_sample_op(p.c, op, sid, t) };
                    assert_eq!(mine.to_bits(), theirs.to_bits(), "sample op {op} ({ctx})");
                }
                68..=69 => {
                    // unload and reload one sample
                    let k = rng.below(loaded.len() as u64) as usize;
                    p.r.unload_sample(loaded[k]);
                    unsafe { cpp_sound_unload(p.c, loaded[k]) };
                    let (wv, d) = &inputs[k];
                    loaded[k] = p.load(*wv, d, false, "reload");
                }
                70..=79 => {
                    now += rng.below(40_000_000) as i64;
                    if rng.below(50) == 0 {
                        now += 3_000_000_000;
                    }
                    p.r.advance_playback(now);
                    unsafe { cpp_sound_advance_playback(p.c, now) };
                }
                _ => {
                    let frames = rng.below(max_frames as u64 + 300) as u32;
                    nonzero += p.mix(frames);
                    mixes += 1;
                }
            }
            ops += 1;
            if step % 7 == 0 {
                p.check(&ctx);
            }
        }
        p.check("end");
    }
    eprintln!(
        "engine fuzz: {ops} calls compared, {mixes} mix buffers identical ({nonzero} non-zero output samples)"
    );
    assert!(nonzero > 100_000);
}

/// The Opus sound embedded in data/maps/Sunny Side Up.map, decoded at
/// several mixing rates and mixed looping with positional falloff.
#[test]
fn decode_and_mix_embedded_map_sound() {
    use renet_map::mapitems::{MAPITEMTYPE_SOUND, MapItemSound};
    let _g = setup();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/ddnet-resources/data/maps/Sunny Side Up.map");
    let mut map = renet_map::map::Map::load(path.to_str().unwrap()).unwrap();
    let (start, num) = map.get_type(MAPITEMTYPE_SOUND);
    assert_eq!(num, 1);
    let item: MapItemSound = map.item_as(start);
    assert_eq!(item.external, 0);
    let size = map.data_size(item.sound_data) as usize;
    let data = map.data(item.sound_data).unwrap()[..size].to_vec();
    let mut mixed = 0;
    for rate in [48000, 44100, 22050] {
        let mut p = Pair::new(rate, 2048, 100);
        let id = p.load(false, &data, false, "Sunny Side Up");
        assert!(id >= 0);
        p.check_sample(id, true);
        for ch in 0..NUM_CHANNELS as i32 {
            p.r.set_channel(ch, 1.0, 1.0);
            unsafe { cpp_sound_set_channel(p.c, ch, 1.0, 1.0) };
        }
        let mut h = Vec::new();
        for (k, (x, flags)) in [
            (0.0f32, FLAG_LOOP),
            (300.0, FLAG_LOOP | FLAG_NO_PANNING),
            (-900.0, 0),
        ]
        .into_iter()
        .enumerate()
        {
            let v = p.r.play_at(4, id, flags, 1.0, [x, 50.0]);
            let (mut i, mut a) = (0, 0);
            unsafe { cpp_sound_play(p.c, 1, 4, id, flags, 1.0, x, 50.0, &mut i, &mut a) };
            assert_eq!((v.id(), v.age()), (i, a));
            p.r.set_voice_falloff(v, 0.3 * k as f32);
            unsafe { cpp_sound_voice_op(p.c, 1, i, a, 0.3 * k as f32, 0.0) };
            h.push(v);
        }
        for step in 0..400 {
            let l = [(step as f32 * 7.0).sin() * 1200.0, 40.0];
            p.r.set_listener_position(l);
            unsafe { cpp_sound_set_listener(p.c, l[0], l[1]) };
            p.mix(1024);
            mixed += 1;
        }
        p.check("map sound");
    }
    eprintln!("embedded map sound: {mixed} mix buffers identical");
}
