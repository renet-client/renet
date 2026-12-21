//! Differential tests: `renet-gameclient` against the original game client
//! code (copied verbatim out of `vendor/ddnet` into `cpp/gameclient.cpp` by
//! `scripts/gen_gameclient_parity_shim.py`).
//!
//! Covered: `GetGameInfo` (game info flags and version detection), the race
//! time parsers of `CRaceHelper`, `CensorReplaceWords`,
//! `CChat::LineShouldHighlight`, `CControls::ClampMousePos` with
//! `GetMin/MaxMouseDistance`, `CCubicBezier`, `CCamera::ZoomStepsToValue`,
//! `CMultiView::CalculateZoom`/`CalculateMultiplier`, and the libstdc++
//! `std::sort` order the snapshot entity collection depends on.
//! Floats are compared as bit patterns.

use std::ffi::{CString, c_char};

use renet_game::vmath::Vec2;
use renet_gameclient::components::camera::{Camera, CubicBezier};
use renet_gameclient::components::censor::censor_replace_words;
use renet_gameclient::components::chat::line_should_highlight;
use renet_gameclient::components::controls::Controls;
use renet_gameclient::components::multiview::MultiView;
use renet_gameclient::race::RaceHelper;
use renet_gameclient::renet_console::Config;
use renet_gameclient::snapshot::get_game_info;
use renet_gameclient::stdsort::std_sort_by;
use renet_parity::Rng;
use renet_protocol::game::NetObjGameInfoEx;

unsafe extern "C" {
    fn cpp_gameclient_get_game_info(
        info_ex: *const i32,
        size: i32,
        game_type: *const c_char,
        out: *mut i32,
    );
    fn cpp_gameclient_time_from_seconds_str(s: *const c_char) -> i32;
    fn cpp_gameclient_time_from_str(s: *const c_char) -> i32;
    fn cpp_gameclient_time_from_finish_message(
        s: *const c_char,
        name: *mut c_char,
        name_size: i32,
    ) -> i32;
    fn cpp_gameclient_censor(
        buf: *mut c_char,
        words: *const c_char,
        num_words: i32,
        replacement: c_char,
    );
    fn cpp_gameclient_line_should_highlight(line: *const c_char, name: *const c_char) -> i32;
    fn cpp_gameclient_controls_clamp(
        cfg: *const i32,
        spec_active: i32,
        spec_id: i32,
        w: i32,
        h: i32,
        x: f32,
        y: f32,
        out: *mut f32,
    );
    fn cpp_gameclient_bezier(a: f32, b: f32, c: f32, d: f32, t: f32, out: *mut f32);
    fn cpp_gameclient_zoom_steps(steps: f32) -> f32;
    #[allow(clippy::too_many_arguments)]
    fn cpp_gameclient_multiview(
        state: *mut f32,
        aspect: f32,
        default_zoom: i32,
        sensitivity: i32,
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
        vel: f32,
        tx: f32,
        ty: f32,
        out: *mut f32,
    );
    fn cpp_gameclient_std_sort(keys: *const i32, num: i32, out_idx: *mut i32);
}

fn cstr(b: &[u8]) -> CString {
    CString::new(b.to_vec()).expect("no NUL")
}

fn pick<'a, T>(rng: &mut Rng, v: &'a [T]) -> &'a T {
    &v[rng.below(v.len() as u64) as usize]
}

/// A random float with an interesting distribution (small, large, exact,
/// negative zero).
fn rand_f32(rng: &mut Rng, scale: f32) -> f32 {
    match rng.below(8) {
        0 => 0.0,
        1 => -0.0,
        2 => (rng.below(2001) as f32 - 1000.0) * scale / 1000.0,
        3 => rng.below(64) as f32 * 0.25,
        _ => (rng.next_u64() as u32 as f32 / u32::MAX as f32 * 2.0 - 1.0) * scale,
    }
}

fn game_info_ints(g: &renet_gameclient::state::GameInfo) -> Vec<i32> {
    let b = [
        g.flag_starts_race,
        g.time_score,
        g.unlimited_ammo,
        g.ddrace_record_message,
        g.race_record_message,
        g.race_sounds,
        g.allow_eye_wheel,
        g.allow_hook_coll,
        g.allow_zoom,
        g.bug_ddrace_ghost,
        g.bug_ddrace_input,
        g.bug_fng_laser_range,
        g.bug_vanilla_bounce,
        g.predict_fng,
        g.predict_ddrace,
        g.predict_ddrace_tiles,
        g.predict_vanilla,
        g.entities_ddnet,
        g.entities_ddrace,
        g.entities_race,
        g.entities_fng,
        g.entities_vanilla,
        g.entities_bw,
        g.entities_fddrace,
        g.race,
        g.pvp,
        g.dont_mask_entities,
        g.allow_x_skins,
        g.hud_health_armor,
        g.hud_ammo,
        g.hud_ddrace,
        g.no_weak_hook_and_bounce,
        g.no_skin_change_for_frozen,
        g.ddrace_team,
        g.predict_events,
        g.old_laser,
    ];
    let mut v: Vec<i32> = b.iter().map(|&x| x as i32).collect();
    v.extend([g.min_team_size, g.max_team_size, g.num_ddrace_teams]);
    v
}

#[test]
fn get_game_info_matches() {
    const TYPES: &[&str] = &[
        "DDraceNetwork",
        "DDRace",
        "ddnet",
        "DM",
        "TDM",
        "CTF",
        "dm",
        "Race",
        "FastCap",
        "fng2",
        "iFNG",
        "bw",
        "BW",
        "bw  x",
        "bw x",
        "City",
        "Gores+",
        "MKRace",
        "zCatch",
        "",
        "Infection",
        "DDRaceNetwork+",
    ];
    let mut rng = Rng::new(0x6a3e);
    let n = 30_000;
    for case in 0..n {
        let version = match rng.below(4) {
            0 => rng.below(10) as i32,
            1 => rng.next_u64() as i32,
            _ => rng.below(12) as i32 - 1,
        };
        let ints = [
            rng.next_u64() as i32 & if rng.below(2) == 0 { -1 } else { 0x3ff },
            version,
            rng.next_u64() as i32 & if rng.below(2) == 0 { -1 } else { 0xff },
            rng.below(5) as i32,
            rng.below(70) as i32,
            rng.below(130) as i32,
        ];
        let size = *pick(&mut rng, &[0, 4, 8, 12, 16, 20, 24]);
        let ty = if rng.below(6) == 0 {
            // a random mix of the known game types
            format!("{}{}", pick(&mut rng, TYPES), pick(&mut rng, TYPES))
        } else {
            pick(&mut rng, TYPES).to_string()
        };
        let ty: String = ty.chars().take(15).collect();
        let ex = NetObjGameInfoEx {
            flags: ints[0],
            version: ints[1],
            flags2: ints[2],
            min_team_size: ints[3],
            max_team_size: ints[4],
            num_dd_race_teams: ints[5],
        };
        let rust = game_info_ints(&get_game_info((size > 0).then_some(&ex), size, &ty));
        let mut cpp = vec![0i32; rust.len()];
        let cty = cstr(ty.as_bytes());
        let ptr = if size > 0 {
            ints.as_ptr()
        } else {
            std::ptr::null()
        };
        unsafe { cpp_gameclient_get_game_info(ptr, size, cty.as_ptr(), cpp.as_mut_ptr()) };
        assert_eq!(
            rust, cpp,
            "case {case}: ints {ints:?} size {size} type {ty:?}"
        );
    }
    eprintln!("GetGameInfo: {n}/{n} cases identical");
}

fn race_string(rng: &mut Rng) -> Vec<u8> {
    const TOKENS: &[&str] = &[
        " ",
        "  ",
        "0",
        "1",
        "12",
        "59",
        "123456789",
        "99999999999",
        "-1",
        ".",
        ",",
        "5.",
        ".5",
        "3.14159",
        "0,07",
        " minute(s) ",
        " second(s)",
        " seconds",
        " minute(s)",
        "x",
        "é",
        " finished in: ",
        "Name",
        "nameless tee",
        "a very long player name indeed",
        "\t",
    ];
    let len = rng.below(9);
    let mut s = Vec::new();
    for _ in 0..len {
        s.extend_from_slice(pick(rng, TOKENS).as_bytes());
    }
    if rng.below(4) == 0 {
        // the shapes the server sends
        let name = *pick(
            rng,
            &[
                "Tee",
                "x",
                "",
                " spaced ",
                "nameless tee",
                "0123456789abcdef",
                "ÄÖÜ",
            ],
        );
        let mins = rng.below(70);
        let secs = rng.below(60);
        let frac = rng.below(1000);
        s = match rng.below(3) {
            0 => format!("{name} finished in: {mins} minute(s) {secs}.{frac:03} second(s)"),
            1 => format!("{name} finished in: {secs}.{frac:02} second(s)"),
            _ => format!("{name} finished in: {mins} minute(s) {secs},{frac} second(s)"),
        }
        .into_bytes();
    }
    s
}

#[test]
fn race_time_parsing_matches() {
    let mut rng = Rng::new(0x7ace);
    let n = 40_000;
    for case in 0..n {
        let s = race_string(&mut rng);
        let c = cstr(&s);
        let a = RaceHelper::time_from_seconds_str(&s);
        let b = unsafe { cpp_gameclient_time_from_seconds_str(c.as_ptr()) };
        assert_eq!(
            a,
            b,
            "case {case}: TimeFromSecondsStr({:?})",
            String::from_utf8_lossy(&s)
        );
        let a = RaceHelper::time_from_str(&s);
        let b = unsafe { cpp_gameclient_time_from_str(c.as_ptr()) };
        assert_eq!(
            a,
            b,
            "case {case}: TimeFromStr({:?})",
            String::from_utf8_lossy(&s)
        );
        let name_size = *pick(&mut rng, &[1usize, 2, 8, 16, 64]);
        let (a, name) = RaceHelper::time_from_finish_message(&s, name_size);
        let mut buf = vec![0 as c_char; name_size];
        let b = unsafe {
            cpp_gameclient_time_from_finish_message(c.as_ptr(), buf.as_mut_ptr(), name_size as i32)
        };
        assert_eq!(
            a,
            b,
            "case {case}: TimeFromFinishMessage({:?})",
            String::from_utf8_lossy(&s)
        );
        if b != -1 {
            let cname: Vec<u8> = buf
                .iter()
                .take_while(|&&ch| ch != 0)
                .map(|&ch| ch as u8)
                .collect();
            assert_eq!(
                name,
                cname,
                "case {case}: finish name of {:?}",
                String::from_utf8_lossy(&s)
            );
        }
    }
    eprintln!("race time parsing: 3x {n}/{n} cases identical");
}

#[test]
fn censor_matches() {
    const VOCAB: &[&str] = &[
        "bad", "BAD", "Bad", "word", "äÖ", "ÄÖ", "x", "badword", "wor", "ß", "İ", "ı",
    ];
    const SEP: &[&str] = &[
        " ", "  ", "\t", "\n", ".", ",", "", "\u{a0}", "\u{3000}", "é",
    ];
    let mut rng = Rng::new(0xce50);
    let n = 20_000;
    for case in 0..n {
        let mut text = Vec::new();
        for _ in 0..rng.below(8) {
            text.extend_from_slice(pick(&mut rng, SEP).as_bytes());
            text.extend_from_slice(pick(&mut rng, VOCAB).as_bytes());
        }
        if rng.below(3) == 0 {
            text.extend_from_slice(pick(&mut rng, SEP).as_bytes());
        }
        let words: Vec<Vec<u8>> = (0..1 + rng.below(3))
            .map(|_| pick(&mut rng, VOCAB).as_bytes().to_vec())
            .collect();
        let mut rust = text.clone();
        let refs: Vec<&[u8]> = words.iter().map(Vec::as_slice).collect();
        censor_replace_words(&mut rust, &refs, b'*');

        let mut cbuf: Vec<c_char> = text.iter().map(|&b| b as c_char).collect();
        cbuf.push(0);
        let mut wl = Vec::new();
        for w in &words {
            wl.extend_from_slice(w);
            wl.push(0);
        }
        let wl: Vec<c_char> = wl.iter().map(|&b| b as c_char).collect();
        unsafe {
            cpp_gameclient_censor(
                cbuf.as_mut_ptr(),
                wl.as_ptr(),
                words.len() as i32,
                b'*' as c_char,
            )
        };
        let cpp: Vec<u8> = cbuf[..text.len()].iter().map(|&c| c as u8).collect();
        assert_eq!(
            rust,
            cpp,
            "case {case}: {:?} words {:?}",
            String::from_utf8_lossy(&text),
            words
                .iter()
                .map(|w| String::from_utf8_lossy(w).into_owned())
                .collect::<Vec<_>>()
        );
    }
    eprintln!("CensorReplaceWords: {n}/{n} cases identical");
}

#[test]
fn line_should_highlight_matches() {
    const NAMES: &[&str] = &["Tee", "tee", "nameless tee", "ÄÖ", "äö", "", "a", "x:y"];
    const PARTS: &[&str] = &[
        " ",
        ".",
        "!",
        ",",
        "?",
        ":",
        ";",
        "-",
        "hi",
        "Tee",
        "tEe",
        "TeeTee",
        "ÄÖ",
        "äö",
        "a",
        "nameless tee",
    ];
    let mut rng = Rng::new(0x9a7e);
    let n = 40_000;
    for case in 0..n {
        let name = *pick(&mut rng, NAMES);
        let mut line = String::new();
        for _ in 0..rng.below(7) {
            line.push_str(pick(&mut rng, PARTS));
        }
        let a = line_should_highlight(line.as_bytes(), name.as_bytes());
        let (cl, cn) = (cstr(line.as_bytes()), cstr(name.as_bytes()));
        let b = unsafe { cpp_gameclient_line_should_highlight(cl.as_ptr(), cn.as_ptr()) } != 0;
        assert_eq!(a, b, "case {case}: line {line:?} name {name:?}");
    }
    eprintln!("LineShouldHighlight: {n}/{n} cases identical");
}

#[test]
fn controls_clamp_mouse_matches() {
    let mut rng = Rng::new(0xc1a5);
    let n = 40_000;
    for case in 0..n {
        let cfg_ints = [
            rng.below(2) as i32,
            rng.below(2001) as i32,
            rng.below(2001) as i32,
            rng.below(201) as i32,
            1 + rng.below(1300) as i32,
            rng.below(5001) as i32,
            rng.below(5001) as i32,
            if rng.below(3) == 0 {
                0
            } else {
                rng.below(201) as i32
            },
            rng.below(3001) as i32,
            rng.below(2) as i32,
        ];
        let mut cfg = Config::default();
        cfg.cl_dyncam = cfg_ints[0];
        cfg.cl_dyncam_min_distance = cfg_ints[1];
        cfg.cl_dyncam_max_distance = cfg_ints[2];
        cfg.cl_dyncam_follow_factor = cfg_ints[3];
        cfg.cl_dyncam_deadzone = cfg_ints[4];
        cfg.cl_mouse_min_distance = cfg_ints[5];
        cfg.cl_mouse_max_distance = cfg_ints[6];
        cfg.cl_mouse_followfactor = cfg_ints[7];
        cfg.cl_mouse_deadzone = cfg_ints[8];
        cfg.cl_dummy = cfg_ints[9];
        let dummy = cfg_ints[9] as usize;
        let spec_active = rng.below(2) as i32;
        let spec_id = rng.below(4) as i32 - 2;
        let (w, h) = (rng.below(1000) as i32, rng.below(1000) as i32);
        let (x, y) = (rand_f32(&mut rng, 40_000.0), rand_f32(&mut rng, 40_000.0));

        let mut c = Controls::default();
        c.mouse_pos[dummy] = Vec2::new(x, y);
        c.clamp_mouse_pos(&cfg, dummy, spec_active != 0 && spec_id < 0, (w, h));
        let rust = [
            Controls::get_min_mouse_distance(&cfg).to_bits(),
            Controls::get_max_mouse_distance(&cfg).to_bits(),
            c.mouse_pos[dummy].x.to_bits(),
            c.mouse_pos[dummy].y.to_bits(),
        ];
        let mut out = [0f32; 4];
        unsafe {
            cpp_gameclient_controls_clamp(
                cfg_ints.as_ptr(),
                spec_active,
                spec_id,
                w,
                h,
                x,
                y,
                out.as_mut_ptr(),
            )
        };
        let cpp = out.map(f32::to_bits);
        assert_eq!(
            rust, cpp,
            "case {case}: cfg {cfg_ints:?} spec {spec_active}/{spec_id} pos ({x}, {y})"
        );
    }
    eprintln!("ClampMousePos + mouse distances: {n}/{n} cases identical");
}

#[test]
fn camera_math_matches() {
    let mut rng = Rng::new(0xbe21);
    let n = 40_000;
    for case in 0..n {
        let (a, b, c, d) = (
            rand_f32(&mut rng, 30.0),
            rand_f32(&mut rng, 30.0),
            rand_f32(&mut rng, 30.0),
            rand_f32(&mut rng, 30.0),
        );
        let t = rand_f32(&mut rng, 1.5);
        let bez = CubicBezier::with(a, b, c, d);
        let rust = [bez.evaluate(t).to_bits(), bez.derivative(t).to_bits()];
        let mut out = [0f32; 2];
        unsafe { cpp_gameclient_bezier(a, b, c, d, t, out.as_mut_ptr()) };
        assert_eq!(
            rust,
            out.map(f32::to_bits),
            "case {case}: bezier({a}, {b}, {c}, {d}) at {t}"
        );

        let steps = if rng.below(2) == 0 {
            rng.below(41) as f32 - 20.0
        } else {
            rand_f32(&mut rng, 30.0)
        };
        let r = Camera::zoom_steps_to_value(steps);
        let cp = unsafe { cpp_gameclient_zoom_steps(steps) };
        assert_eq!(
            r.to_bits(),
            cp.to_bits(),
            "case {case}: ZoomStepsToValue({steps})"
        );
    }
    eprintln!("CCubicBezier + ZoomStepsToValue: {n}/{n} cases identical");
}

#[test]
fn multiview_math_matches() {
    let mut rng = Rng::new(0x3171);
    let n = 40_000;
    for case in 0..n {
        let mut state = [
            rand_f32(&mut rng, 5.0),
            rand_f32(&mut rng, 5.0),
            rand_f32(&mut rng, 3000.0),
            rand_f32(&mut rng, 3000.0),
            rng.below(2) as f32,
            if rng.below(3) == 0 {
                0.0
            } else {
                rand_f32(&mut rng, 400.0).abs()
            },
        ];
        if rng.below(3) == 0 {
            state[1] = state[0];
        }
        let aspect = *pick(&mut rng, &[1.0f32, 4.0 / 3.0, 16.0 / 9.0, 21.0 / 9.0, 0.5]);
        let default_zoom = rng.below(21) as i32;
        let sens = rng.below(201) as i32;
        let (min_x, min_y) = (rand_f32(&mut rng, 3000.0), rand_f32(&mut rng, 3000.0));
        let (max_x, max_y) = (
            min_x + rand_f32(&mut rng, 2000.0).abs(),
            min_y + rand_f32(&mut rng, 2000.0).abs(),
        );
        let vel = rand_f32(&mut rng, 120.0).abs();
        let (tx, ty) = (rand_f32(&mut rng, 3000.0), rand_f32(&mut rng, 3000.0));

        let mut mv = MultiView {
            personal_zoom: state[0],
            old_personal_zoom: state[1],
            old_pos: Vec2::new(state[2], state[3]),
            teleported: state[4] != 0.0,
            old_camera_distance: state[5],
            ..Default::default()
        };
        let zoom = mv.calculate_zoom_with(
            aspect,
            default_zoom,
            Vec2::new(min_x, min_y),
            Vec2::new(max_x, max_y),
            vel,
        );
        let mult = mv.calculate_multiplier_with(sens, Vec2::new(tx, ty));
        let rust = [
            zoom.to_bits(),
            mult.to_bits(),
            mv.personal_zoom.to_bits(),
            mv.old_personal_zoom.to_bits(),
            mv.old_pos.x.to_bits(),
            mv.old_pos.y.to_bits(),
            (mv.teleported as i32 as f32).to_bits(),
            mv.old_camera_distance.to_bits(),
        ];
        let mut out = [0f32; 2];
        let mut cstate = state;
        unsafe {
            cpp_gameclient_multiview(
                cstate.as_mut_ptr(),
                aspect,
                default_zoom,
                sens,
                min_x,
                min_y,
                max_x,
                max_y,
                vel,
                tx,
                ty,
                out.as_mut_ptr(),
            )
        };
        let mut cpp = vec![out[0].to_bits(), out[1].to_bits()];
        cpp.extend(cstate.iter().map(|f| f.to_bits()));
        assert_eq!(rust.to_vec(), cpp, "case {case}: state {state:?}");
    }
    eprintln!("CMultiView CalculateZoom/CalculateMultiplier: {n}/{n} cases identical");
}

#[test]
fn std_sort_order_matches() {
    let mut rng = Rng::new(0x5027);
    let n = 5_000;
    for case in 0..n {
        let len = match rng.below(4) {
            0 => rng.below(17) as usize,
            1 => 17 + rng.below(50) as usize,
            _ => rng.below(400) as usize,
        };
        let range = *pick(&mut rng, &[1u64, 2, 3, 10, 1000, 1 << 31]);
        let mut keys: Vec<i32> = (0..len).map(|_| rng.below(range) as i32).collect();
        if rng.below(4) == 0 {
            keys.sort();
            if rng.below(2) == 0 {
                keys.reverse();
            }
        }
        let mut v: Vec<(i32, i32)> = keys
            .iter()
            .enumerate()
            .map(|(i, &k)| (k, i as i32))
            .collect();
        std_sort_by(&mut v, |a, b| a.0 < b.0);
        let rust: Vec<i32> = v.iter().map(|p| p.1).collect();
        let mut cpp = vec![0i32; len];
        unsafe { cpp_gameclient_std_sort(keys.as_ptr(), len as i32, cpp.as_mut_ptr()) };
        assert_eq!(rust, cpp, "case {case}: keys {keys:?}");
    }
    eprintln!("std::sort tie order: {n}/{n} arrays identical");
}
