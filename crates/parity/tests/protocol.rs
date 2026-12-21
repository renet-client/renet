//! Differential tests: `renet-protocol` against the original generated C++
//! (`protocol.cpp`, `protocol7.cpp`, `client_data*.cpp`, `protocolglue`) and
//! the UUID machinery (`uuid_manager.cpp`, `protocol_ex.cpp`, ...).
//!
//! The C++ handlers are process-global statics, so every test takes `LOCK`
//! and compares counters as deltas.

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::sync::Mutex;

use renet_parity::Rng;
use renet_protocol::data_types::*;
use renet_protocol::ex::{self, UnpackMessageId};
use renet_protocol::uuid::{self, Uuid};
use renet_protocol::{data, data7, game, game7, glue, system, system7};
use renet_shared::packer::{Packer, Unpacker};

unsafe extern "C" {
    fn cpp_protocol_unpack_msg(
        seven: c_int,
        ty: c_int,
        data: *const u8,
        size: c_int,
        out: *mut u8,
        failed: *mut c_char,
        failed_size: c_int,
        num_failures: *mut c_int,
    ) -> c_int;
    fn cpp_protocol_msg_schema(seven: c_int, ty: c_int) -> *const c_char;
    fn cpp_protocol_unpack_obj(
        ty: c_int,
        data: *const u8,
        size: c_int,
        out: *mut c_int,
        failed: *mut c_char,
        failed_size: c_int,
        corrected: *mut c_char,
        corrected_size: c_int,
        num_corrections: *mut c_int,
    ) -> c_int;
    fn cpp_protocol7_validate_obj(
        ty: c_int,
        data: *const c_int,
        size: c_int,
        failed: *mut c_char,
        failed_size: c_int,
        num_failures: *mut c_int,
    ) -> c_int;
    fn cpp_protocol_obj_name(seven: c_int, ty: c_int, out: *mut c_char, size: c_int);
    fn cpp_protocol_msg_name(seven: c_int, ty: c_int, out: *mut c_char, size: c_int);
    fn cpp_protocol_obj_size(seven: c_int, ty: c_int) -> c_int;
    fn cpp_protocol_unpacked_obj_size(ty: c_int) -> c_int;
    fn cpp_protocol_teehistorian_record_msg(ty: c_int) -> c_int;
    fn cpp_protocol_glue(which: c_int, a: c_int) -> c_int;
    fn cpp_uuid_calculate(name: *const c_char, out: *mut u8);
    fn cpp_uuid_format(uuid: *const u8, out: *mut c_char, size: c_int);
    fn cpp_uuid_parse(s: *const c_char, out: *mut u8) -> c_int;
    fn cpp_uuid_to_ints(uuid: *const u8, out: *mut c_int);
    fn cpp_uuid_from_ints(ints: *const c_int, out: *mut u8);
    fn cpp_uuid_num() -> c_int;
    fn cpp_uuid_get(id: c_int, out: *mut u8, name: *mut c_char, name_size: c_int);
    fn cpp_uuid_lookup(uuid: *const u8) -> c_int;
    fn cpp_uuid_unpack(data: *const u8, size: c_int, out: *mut u8, after: *mut c_int) -> c_int;
    fn cpp_protocol_unpack_message_id(
        data: *const u8,
        size: c_int,
        id: *mut c_int,
        sys: *mut c_int,
        packed: *mut u8,
        packed_size: *mut c_int,
        packed_msg_id: *mut c_int,
        packed_system: *mut c_int,
        after: *mut c_int,
    ) -> c_int;
    fn cpp_protocol_content_dump(seven: c_int, out: *mut c_char, size: c_int) -> c_int;
    fn cpp_protocol_num_consts() -> c_int;
    fn cpp_protocol_const(i: c_int, table: *mut c_char, name: *mut c_char, value: *mut c_int);
}

static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn cstr(buf: &[c_char]) -> String {
    unsafe { CStr::from_ptr(buf.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

// ---------------------------------------------------------------------------
// corpus helpers

const EDGE_INTS: &[i32] = &[
    i32::MIN,
    i32::MIN + 1,
    -1000,
    -4,
    -3,
    -2,
    -1,
    0,
    1,
    2,
    3,
    5,
    6,
    9,
    10,
    11,
    15,
    16,
    31,
    32,
    60,
    61,
    63,
    64,
    127,
    128,
    129,
    255,
    256,
    257,
    999,
    1000,
    65535,
    65536,
    0x6FFFFFFF,
    0x70000000,
    i32::MAX - 1,
    i32::MAX,
];

fn rand_int(rng: &mut Rng) -> i32 {
    match rng.below(4) {
        0 | 1 => rng.below(26) as i32 - 5,
        2 => EDGE_INTS[rng.below(EDGE_INTS.len() as u64) as usize],
        _ => rng.next_u64() as i32,
    }
}

fn rand_string(rng: &mut Rng) -> Vec<u8> {
    const STRS: &[&[u8]] = &[
        b"",
        b"hello",
        b"nameless tee",
        b"  leading spaces",
        b"\tleading tab",
        b"ctrl\x01\x02\x1fchars",
        b"\x7fdel",
        "\u{e4}\u{f6}\u{fc} unicode \u{1f600}".as_bytes(),
        "\u{3000}\u{3000}ideographic lead".as_bytes(),
        "\u{200b}zero width lead".as_bytes(),
        "\u{a0}nbsp lead".as_bytes(),
        b"\xff\xfe invalid utf8",
        b"truncated \xc3",
        b"\xed\xa0\x80 surrogate",
        b"\xc0\xaf overlong",
        b"   ",
        b"\n\r newline",
    ];
    if rng.below(8) == 0 {
        let n = rng.below(300) as usize;
        return (0..n).map(|_| b'a' + rng.below(26) as u8).collect();
    }
    if rng.below(10) == 0 {
        // random non-NUL bytes
        let n = rng.below(20) as usize;
        return (0..n).map(|_| (rng.below(255) + 1) as u8).collect();
    }
    STRS[rng.below(STRS.len() as u64) as usize].to_vec()
}

/// A payload following `schema` ('i'/'s'), then mutated with some probability.
fn msg_payload(rng: &mut Rng, schema: &[u8]) -> Vec<u8> {
    let mut p = Packer::with_capacity(16 * 1024);
    for &k in schema {
        if k == b'i' {
            p.add_int(rand_int(rng));
        } else {
            p.add_raw(&rand_string(rng));
            p.add_raw(&[0]);
        }
    }
    let mut data = p.data().to_vec();
    match rng.below(10) {
        0 if !data.is_empty() => {
            let n = rng.below(data.len() as u64) as usize;
            data.truncate(n);
        }
        1 => data.extend({
            let n = rng.below(8) as usize;
            rng.bytes(n)
        }),
        2 if !data.is_empty() => {
            let i = rng.below(data.len() as u64) as usize;
            data[i] = rng.next_u64() as u8;
        }
        3 => {
            data = {
                let n = rng.below(40) as usize;
                rng.bytes(n)
            }
        }
        _ => {}
    }
    data
}

// ---------------------------------------------------------------------------
// messages

fn rust_unpack_msg6(h: &mut game::NetObjHandler, ty: i32, data: &[u8]) -> (i32, Vec<u8>, String) {
    let mut u = Unpacker::new(data);
    match h.secure_unpack_msg(ty, &mut u) {
        Some(m) => {
            assert_eq!(m.msg_id(), ty);
            let mut p = Packer::new();
            if m.pack(&mut p) {
                (-1, Vec::new(), h.failed_msg_on().to_string())
            } else {
                (
                    p.size() as i32,
                    p.data().to_vec(),
                    h.failed_msg_on().to_string(),
                )
            }
        }
        None => (-1, Vec::new(), h.failed_msg_on().to_string()),
    }
}

fn rust_unpack_msg7(h: &mut game7::NetObjHandler, ty: i32, data: &[u8]) -> (i32, Vec<u8>, String) {
    let mut u = Unpacker::new(data);
    let r = h.secure_unpack_msg(ty, &mut u);
    let failed = format!("{}|{}", h.failed_msg_on(), h.failed_obj_on());
    match r {
        Some(m) => {
            assert_eq!(m.msg_id(), ty);
            let mut p = Packer::new();
            if m.pack(&mut p) {
                (-1, Vec::new(), failed)
            } else {
                (p.size() as i32, p.data().to_vec(), failed)
            }
        }
        None => (-1, Vec::new(), failed),
    }
}

fn cpp_unpack_msg(seven: bool, ty: i32, data: &[u8]) -> (i32, Vec<u8>, String, i32) {
    let mut out = vec![0u8; 8192];
    let mut failed = [0 as c_char; 256];
    let mut num = 0;
    let n = unsafe {
        cpp_protocol_unpack_msg(
            seven as c_int,
            ty,
            data.as_ptr(),
            data.len() as c_int,
            out.as_mut_ptr(),
            failed.as_mut_ptr(),
            256,
            &mut num,
        )
    };
    out.truncate(n.max(0) as usize);
    (n, out, cstr(&failed), num)
}

fn msg_types(seven: bool) -> Vec<i32> {
    let mut v: Vec<i32> = (-3..80).collect();
    if !seven {
        v.extend(game::__NETMSGTYPE_UUID_HELPER - 2..game::OFFSET_MAPITEMTYPE_UUID + 3);
    }
    v.extend([1000, 65535, i32::MAX, i32::MIN]);
    v
}

fn schema(seven: bool, ty: i32) -> Option<Vec<u8>> {
    let p = unsafe { cpp_protocol_msg_schema(seven as c_int, ty) };
    if p.is_null() {
        None
    } else {
        Some(unsafe { CStr::from_ptr(p) }.to_bytes().to_vec())
    }
}

#[test]
fn messages_06() {
    let _g = lock();
    let mut rng = Rng::new(0x0606);
    let mut h = game::NetObjHandler::new();
    let (mut total, mut ok, mut types) = (0, 0, 0);
    let mut failures = std::collections::BTreeMap::<String, u32>::new();
    for ty in msg_types(false) {
        let sch = schema(false, ty);
        if sch.is_some() {
            types += 1;
        }
        let n = if sch.is_some() { 400 } else { 5 };
        for i in 0..n {
            let data = match &sch {
                // first payload: every int 0, every string "a"
                Some(s) if i == 0 => {
                    let mut p = Packer::new();
                    for &k in s {
                        if k == b'i' {
                            p.add_int(0)
                        } else {
                            p.add_string("a")
                        }
                    }
                    p.data().to_vec()
                }
                Some(s) => msg_payload(&mut rng, s),
                None => {
                    let n = rng.below(16) as usize;
                    rng.bytes(n)
                }
            };
            let (cn, cout, cfail, _) = cpp_unpack_msg(false, ty, &data);
            let (rn, rout, rfail) = rust_unpack_msg6(&mut h, ty, &data);
            assert_eq!(
                (cn, &cout, &cfail),
                (rn, &rout, &rfail),
                "0.6 msg {ty} payload {data:02x?}"
            );
            total += 1;
            if cn >= 0 {
                ok += 1;
            } else {
                *failures.entry(cfail).or_default() += 1;
            }
        }
    }
    eprintln!(
        "0.6 messages: {total} payloads over {types} message types compared, {ok} unpacked, 0 differences; failures by reason: {failures:?}"
    );
}

#[test]
fn messages_07() {
    let _g = lock();
    let mut rng = Rng::new(0x0707);
    let mut h = game7::NetObjHandler::new();
    let (_, _, _, base) = cpp_unpack_msg(true, -1, &[]);
    let (mut total, mut ok, mut types) = (0, 0, 0);
    let mut failures = std::collections::BTreeMap::<String, u32>::new();
    for ty in msg_types(true) {
        let sch = schema(true, ty);
        if sch.is_some() {
            types += 1;
        }
        let n = if sch.is_some() { 400 } else { 5 };
        for i in 0..n {
            let data = match &sch {
                Some(s) if i == 0 => {
                    let mut p = Packer::new();
                    for &k in s {
                        if k == b'i' {
                            p.add_int(0)
                        } else {
                            p.add_string("a")
                        }
                    }
                    p.data().to_vec()
                }
                Some(s) => msg_payload(&mut rng, s),
                None => {
                    let n = rng.below(16) as usize;
                    rng.bytes(n)
                }
            };
            let (cn, cout, cfail, cnum) = cpp_unpack_msg(true, ty, &data);
            let (rn, rout, rfail) = rust_unpack_msg7(&mut h, ty, &data);
            assert_eq!(
                (cn, &cout, &cfail),
                (rn, &rout, &rfail),
                "0.7 msg {ty} payload {data:02x?}"
            );
            assert_eq!(
                cnum - base,
                h.num_obj_failures(),
                "0.7 failure count after msg {ty}"
            );
            total += 1;
            if cn >= 0 {
                ok += 1;
            } else {
                *failures.entry(cfail).or_default() += 1;
            }
        }
    }
    eprintln!(
        "0.7 messages: {total} payloads over {types} message types compared, {ok} unpacked, 0 differences; failures by reason: {failures:?}"
    );
}

// ---------------------------------------------------------------------------
// objects

fn obj_types06() -> Vec<i32> {
    let mut v: Vec<i32> = (-3..game::NUM_NETOBJTYPES + 3).collect();
    v.extend(game::__NETOBJTYPE_UUID_HELPER - 2..game::OFFSET_NETMSGTYPE_UUID + 3);
    v.extend([1000, i32::MAX, i32::MIN]);
    v
}

#[test]
fn objects_06() {
    let _g = lock();
    let mut rng = Rng::new(0x0b06);
    let mut h = game::NetObjHandler::new();
    let mut out = [0 as c_int; 512];
    let mut failed = [0 as c_char; 256];
    let mut corrected = [0 as c_char; 256];
    let mut base = 0;
    unsafe {
        cpp_protocol_unpack_obj(
            -1,
            [].as_ptr(),
            0,
            out.as_mut_ptr(),
            failed.as_mut_ptr(),
            256,
            corrected.as_mut_ptr(),
            256,
            &mut base,
        )
    };
    let (mut total, mut ok) = (0, 0);
    for ty in obj_types06() {
        let size = game::NetObjHandler::get_unpacked_obj_size(ty).max(16) as usize / 4;
        for i in 0..300 {
            let n = match i % 6 {
                0..=2 => size,
                3 => rng.below(size as u64 + 1) as usize,
                4 => size + rng.below(4) as usize,
                _ => rng.below(64) as usize,
            };
            let ints: Vec<i32> = (0..n).map(|_| rand_int(&mut rng)).collect();
            let mut data: Vec<u8> = ints.iter().flat_map(|v| v.to_ne_bytes()).collect();
            if i % 7 == 0 && !data.is_empty() {
                // unaligned tail
                let cut = rng.below(4) as usize;
                data.truncate(data.len() - cut.min(data.len()));
            }
            let mut cnum = 0;
            let cn = unsafe {
                cpp_protocol_unpack_obj(
                    ty,
                    data.as_ptr(),
                    data.len() as c_int,
                    out.as_mut_ptr(),
                    failed.as_mut_ptr(),
                    256,
                    corrected.as_mut_ptr(),
                    256,
                    &mut cnum,
                )
            };
            let mut u = Unpacker::new(&data);
            let r = h.secure_unpack_obj(ty, &mut u).map(|s| s.to_vec());
            match &r {
                Some(v) => {
                    assert_eq!(cn as usize, v.len(), "obj {ty} size");
                    assert_eq!(&out[..v.len()], &v[..], "obj {ty} data {ints:?}");
                    ok += 1;
                }
                None => assert_eq!(cn, -1, "obj {ty} {ints:?}"),
            }
            assert_eq!(cstr(&failed), h.failed_obj_on(), "obj {ty} failed on");
            assert_eq!(
                cstr(&corrected),
                h.corrected_obj_on(),
                "obj {ty} corrected on"
            );
            assert_eq!(cnum - base, h.num_obj_corrections(), "obj {ty} corrections");
            total += 1;
        }
    }
    eprintln!(
        "0.6 objects: {total} items over {} type ids compared, {ok} unpacked, {} corrections, 0 differences",
        obj_types06().len(),
        h.num_obj_corrections()
    );
}

#[test]
fn objects_07() {
    let _g = lock();
    let mut rng = Rng::new(0x0b07);
    let mut h = game7::NetObjHandler::new();
    let mut failed = [0 as c_char; 256];
    let mut base = 0;
    unsafe { cpp_protocol7_validate_obj(-1, [].as_ptr(), 0, failed.as_mut_ptr(), 256, &mut base) };
    let (mut total, mut valid) = (0, 0);
    for ty in -3..game7::NUM_NETOBJTYPES + 3 {
        let size = (game7::NetObjHandler::get_obj_size(ty) / 4).max(1) as usize;
        for i in 0..400 {
            let n = if i % 5 == 4 {
                rng.below(size as u64 + 3) as usize
            } else {
                size
            };
            let ints: Vec<i32> = (0..n)
                .map(|_| {
                    if rng.below(3) == 0 {
                        rand_int(&mut rng)
                    } else {
                        rng.below(3) as i32
                    }
                })
                .collect();
            let mut cnum = 0;
            let cr = unsafe {
                cpp_protocol7_validate_obj(
                    ty,
                    ints.as_ptr(),
                    (n * 4) as c_int,
                    failed.as_mut_ptr(),
                    256,
                    &mut cnum,
                )
            };
            let rr = h.validate_obj(ty, &ints);
            assert_eq!(cr, rr, "0.7 obj {ty} {ints:?}");
            assert_eq!(cstr(&failed), h.failed_obj_on(), "0.7 obj {ty} failed on");
            assert_eq!(cnum - base, h.num_obj_failures());
            total += 1;
            if cr == 0 {
                valid += 1;
            }
        }
    }
    eprintln!(
        "0.7 objects: {total} ValidateObj calls compared, {valid} valid, {} failures, 0 differences",
        h.num_obj_failures()
    );
}

#[test]
fn names_sizes_tables() {
    let _g = lock();
    let mut buf = [0 as c_char; 256];
    let mut n = 0;
    let mut types: Vec<i32> = (-5..120).collect();
    types.extend(game::__NETOBJTYPE_UUID_HELPER - 3..game::OFFSET_MAPITEMTYPE_UUID + 5);
    types.extend([i32::MIN, i32::MAX]);
    for &ty in &types {
        unsafe { cpp_protocol_obj_name(0, ty, buf.as_mut_ptr(), 256) };
        assert_eq!(
            cstr(&buf),
            game::NetObjHandler::get_obj_name(ty),
            "obj name {ty}"
        );
        unsafe { cpp_protocol_msg_name(0, ty, buf.as_mut_ptr(), 256) };
        assert_eq!(
            cstr(&buf),
            game::NetObjHandler::get_msg_name(ty),
            "msg name {ty}"
        );
        unsafe { cpp_protocol_obj_name(1, ty, buf.as_mut_ptr(), 256) };
        assert_eq!(
            cstr(&buf),
            game7::NetObjHandler::get_obj_name(ty),
            "obj7 name {ty}"
        );
        unsafe { cpp_protocol_msg_name(1, ty, buf.as_mut_ptr(), 256) };
        assert_eq!(
            cstr(&buf),
            game7::NetObjHandler::get_msg_name(ty),
            "msg7 name {ty}"
        );
        assert_eq!(
            unsafe { cpp_protocol_obj_size(0, ty) },
            game::NetObjHandler::get_obj_size(ty),
            "obj size {ty}"
        );
        assert_eq!(
            unsafe { cpp_protocol_obj_size(1, ty) },
            game7::NetObjHandler::get_obj_size(ty),
            "obj7 size {ty}"
        );
        assert_eq!(
            unsafe { cpp_protocol_unpacked_obj_size(ty) },
            game::NetObjHandler::get_unpacked_obj_size(ty),
            "unpacked size {ty}"
        );
        assert_eq!(
            unsafe { cpp_protocol_teehistorian_record_msg(ty) } != 0,
            game::NetObjHandler::tee_historian_record_msg(ty),
            "teehistorian {ty}"
        );
        n += 8;
    }
    let mut glue_n = 0;
    for which in 0..4 {
        for a in -3..80 {
            let r = match which {
                0 => glue::msg_six_to_seven(a),
                1 => glue::msg_seven_to_six(a),
                2 => glue::obj_six_to_seven(a),
                _ => glue::obj_seven_to_six(a),
            };
            assert_eq!(
                unsafe { cpp_protocol_glue(which, a) },
                r,
                "glue {which} {a}"
            );
            glue_n += 1;
        }
    }
    eprintln!(
        "tables: {n} name/size/teehistorian lookups over {} type ids, {glue_n} glue lookups, 0 differences",
        types.len()
    );
}

#[test]
fn constants() {
    let _g = lock();
    let n = unsafe { cpp_protocol_num_consts() };
    let tables: &[(&str, &[(&str, i32)])] = &[
        ("game", game::CONSTANTS),
        ("game7", game7::CONSTANTS),
        ("data", data::CONSTANTS),
        ("data7", data7::CONSTANTS),
        ("system", system::CONSTANTS),
        ("system7", system7::CONSTANTS),
        ("ex", ex::CONSTANTS),
        ("uuid", uuid::CONSTANTS),
    ];
    let ex_ids: Vec<(i32, &str)> = ex::PROTOCOL_EX_MSGS
        .iter()
        .chain(ex::TEEHISTORIAN_EX_CHUNKS)
        .chain(ex::MAPITEMS_EX_TYPES)
        .copied()
        .collect();
    let mut seen = std::collections::HashMap::<&str, usize>::new();
    let mut ex_idx = 0;
    let mut table = [0 as c_char; 64];
    let mut name = [0 as c_char; 128];
    for i in 0..n {
        let mut v = 0;
        unsafe { cpp_protocol_const(i, table.as_mut_ptr(), name.as_mut_ptr(), &mut v) };
        let (t, nm) = (cstr(&table), cstr(&name));
        if t == "exids" {
            assert_eq!(ex_ids[ex_idx].0, v, "ex id {nm}");
            ex_idx += 1;
            continue;
        }
        let (tn, rt) = tables.iter().find(|(tn, _)| *tn == t).unwrap();
        let idx = seen.entry(tn).or_default();
        assert_eq!(rt[*idx].0, nm, "table {t} order");
        assert_eq!(rt[*idx].1, v, "constant {t}::{nm}");
        *idx += 1;
    }
    for (tn, rt) in tables {
        assert_eq!(
            seen.get(tn).copied().unwrap_or(0),
            rt.len(),
            "table {tn} fully compared"
        );
    }
    assert_eq!(ex_idx, ex_ids.len());
    eprintln!(
        "constants: {n} compared ({} tables + {} extension ids), 0 differences",
        tables.len(),
        ex_ids.len()
    );
}

// ---------------------------------------------------------------------------
// content

fn bits(f: f32) -> String {
    format!("{:08x}", f.to_bits())
}

fn index_of<T>(arr: &[T], p: &T) -> usize {
    arr.iter()
        .position(|x| std::ptr::eq(x, p))
        .expect("pointer into the table")
}

fn dump_sequence(out: &mut String, name: &str, s: &AnimSequence) {
    out.push_str(&format!(" {name}={}:", s.frames.len()));
    for f in s.frames {
        out.push_str(&format!(
            " [{} {} {} {}]",
            bits(f.time),
            bits(f.x),
            bits(f.y),
            bits(f.angle)
        ));
    }
}

fn dump_container(d: &DataContainer) -> String {
    let mut o = String::new();
    o += &format!("sounds {}\n", d.sounds.len());
    for s in d.sounds {
        o += &format!("soundset {} last={} n={}\n", s.name, s.last, s.sounds.len());
        for f in s.sounds {
            o += &format!(" sound id={} {}\n", f.id, f.filename);
        }
    }
    o += &format!("images {}\n", d.images.len());
    for i in d.images {
        o += &format!("image {} '{}' flag={}\n", i.name, i.filename, i.flag);
    }
    o += &format!("pickups {}\n", d.pickups.len());
    for p in d.pickups {
        o += &format!("pickup {} {} {}\n", p.name, p.respawntime, p.spawndelay);
    }
    o += &format!("spritesets {}\n", d.spritesets.len());
    for s in d.spritesets {
        o += &format!(
            "spriteset image={} grid={},{}\n",
            index_of(d.images, s.image),
            s.gridx,
            s.gridy
        );
    }
    o += &format!("sprites {}\n", d.sprites.len());
    for s in d.sprites {
        o += &format!(
            "sprite {} set={} {},{},{},{}\n",
            s.name,
            index_of(d.spritesets, s.set),
            s.x,
            s.y,
            s.w,
            s.h
        );
    }
    o += &format!("animations {}\n", d.animations.len());
    for a in d.animations {
        o += &format!("animation {}", a.name);
        dump_sequence(&mut o, "body", &a.body);
        dump_sequence(&mut o, "back_foot", &a.back_foot);
        dump_sequence(&mut o, "front_foot", &a.front_foot);
        dump_sequence(&mut o, "attach", &a.attach);
        o += "\n";
    }
    let w = &d.weapons;
    o += &format!("weapons {}\n", w.id.len());
    for s in w.id {
        o += &format!(
            "{} body={} cursor={} proj={} muzzles={}:",
            s.name,
            index_of(d.sprites, s.sprite_body),
            index_of(d.sprites, s.sprite_cursor),
            index_of(d.sprites, s.sprite_proj),
            s.sprite_muzzles.len()
        );
        for m in s.sprite_muzzles {
            o += &format!(" {}", index_of(d.sprites, m));
        }
        o += &format!(
            " visual_size={} firedelay={} maxammo={} ammoregentime={} damage={} offset={},{} muzzleoffset={},{} muzzleduration={}\n",
            s.visual_size,
            s.firedelay,
            s.maxammo,
            s.ammoregentime,
            s.damage,
            bits(s.offsetx),
            bits(s.offsety),
            bits(s.muzzleoffsetx),
            bits(s.muzzleoffsety),
            bits(s.muzzleduration)
        );
    }
    o += &format!("hammer base={}\n", index_of(w.id, w.hammer.base));
    o += &format!(
        "gun base={} {} {} {}\n",
        index_of(w.id, w.gun.base),
        bits(w.gun.curvature),
        bits(w.gun.speed),
        bits(w.gun.lifetime)
    );
    o += &format!(
        "shotgun base={} {} {} {} {}\n",
        index_of(w.id, w.shotgun.base),
        bits(w.shotgun.curvature),
        bits(w.shotgun.speed),
        bits(w.shotgun.speeddiff),
        bits(w.shotgun.lifetime)
    );
    o += &format!(
        "grenade base={} {} {} {}\n",
        index_of(w.id, w.grenade.base),
        bits(w.grenade.curvature),
        bits(w.grenade.speed),
        bits(w.grenade.lifetime)
    );
    o += &format!(
        "laser base={} {} {} {} {}\n",
        index_of(w.id, w.laser.base),
        bits(w.laser.reach),
        w.laser.bounce_delay,
        w.laser.bounce_num,
        bits(w.laser.bounce_cost)
    );
    o += &format!(
        "ninja base={} {} {} {}\n",
        index_of(w.id, w.ninja.base),
        w.ninja.duration,
        w.ninja.movetime,
        w.ninja.velocity
    );
    o
}

#[test]
fn content_tables() {
    let _g = lock();
    for (seven, d) in [(0, &data::DATA), (1, &data7::DATA)] {
        let mut buf = vec![0 as c_char; 1 << 20];
        let n = unsafe { cpp_protocol_content_dump(seven, buf.as_mut_ptr(), buf.len() as c_int) };
        let cpp = cstr(&buf);
        assert_eq!(cpp.len(), n as usize);
        let rust = dump_container(d);
        for (i, (a, b)) in cpp.lines().zip(rust.lines()).enumerate() {
            assert_eq!(
                a,
                b,
                "content{} line {i}",
                if seven == 1 { "7" } else { "" }
            );
        }
        assert_eq!(cpp, rust);
        eprintln!(
            "content{}: {} lines / {} sprites / {} images / {} sound sets / {} animations / {} weapons compared, 0 differences",
            if seven == 1 { "7" } else { "" },
            rust.lines().count(),
            d.sprites.len(),
            d.images.len(),
            d.sounds.len(),
            d.animations.len(),
            d.weapons.id.len()
        );
    }
}

// ---------------------------------------------------------------------------
// UUIDs

#[test]
fn uuids() {
    let _g = lock();
    let m = uuid::global_uuid_manager();
    let num = unsafe { cpp_uuid_num() };
    assert_eq!(num, m.num_uuids());
    let mut raw = [0u8; 16];
    let mut name = [0 as c_char; 256];
    for i in 0..num {
        let id = uuid::OFFSET_UUID + i;
        unsafe { cpp_uuid_get(id, raw.as_mut_ptr(), name.as_mut_ptr(), 256) };
        assert_eq!(Uuid(raw), m.get_uuid(id), "uuid {id}");
        assert_eq!(cstr(&name), m.get_name(id), "uuid name {id}");
        assert_eq!(
            unsafe { cpp_uuid_lookup(raw.as_ptr()) },
            m.lookup_uuid(Uuid(raw))
        );
    }
    let mut rng = Rng::new(0x0u64.wrapping_add(0x1d));
    let mut names: Vec<Vec<u8>> = (0..num)
        .map(|i| m.get_name(uuid::OFFSET_UUID + i).as_bytes().to_vec())
        .collect();
    for _ in 0..300 {
        names.push(rand_string(&mut rng));
    }
    names.push(b"with\0nul".to_vec());
    for n in &names {
        let c = CString::new(&n[..n.iter().position(|&b| b == 0).unwrap_or(n.len())]).unwrap();
        unsafe { cpp_uuid_calculate(c.as_ptr(), raw.as_mut_ptr()) };
        assert_eq!(Uuid(raw), uuid::calculate_uuid(n), "CalculateUuid {n:?}");
    }
    let mut fmt = [0 as c_char; 64];
    let mut strings = Vec::new();
    let mut ints = [0 as c_int; 4];
    for i in 0..500 {
        let u = if i < 100 {
            uuid::calculate_uuid(&rng.bytes(8))
        } else {
            Uuid(rng.bytes(16).try_into().unwrap())
        };
        unsafe { cpp_uuid_format(u.0.as_ptr(), fmt.as_mut_ptr(), 64) };
        assert_eq!(cstr(&fmt), u.to_string());
        assert_eq!(unsafe { cpp_uuid_lookup(u.0.as_ptr()) }, m.lookup_uuid(u));
        unsafe { cpp_uuid_to_ints(u.0.as_ptr(), ints.as_mut_ptr()) };
        assert_eq!(ints, uuid::uuid_to_ints(&u));
        let r: [i32; 4] = std::array::from_fn(|_| rng.next_u64() as i32);
        unsafe { cpp_uuid_from_ints(r.as_ptr(), raw.as_mut_ptr()) };
        assert_eq!(Uuid(raw), uuid::uuid_from_ints(&r));
        let mut s = u.to_string().into_bytes();
        match i % 8 {
            0 => s.make_ascii_uppercase(),
            1 => s[rng.below(36) as usize] = b"-g x0Z"[rng.below(6) as usize],
            2 => s.truncate(rng.below(37) as usize),
            3 => s.push(b'0'),
            4 => s = rand_string(&mut rng),
            5 => {
                let i = rng.below(35) as usize;
                s.splice(i..i + 2, "\u{e4}".bytes());
            }
            _ => {}
        }
        strings.push(s);
    }
    for s in &strings {
        let c = CString::new(s.clone()).unwrap();
        let code = unsafe { cpp_uuid_parse(c.as_ptr(), raw.as_mut_ptr()) };
        match uuid::parse_uuid(s) {
            Ok(u) => {
                assert_eq!(code, 0, "{s:?}");
                assert_eq!(Uuid(raw), u);
            }
            Err(e) => assert_eq!(code, e.code(), "{s:?}"),
        }
    }
    // UnpackUuid
    let mut unpacks = 0;
    for i in 0..300 {
        let mut d = if i % 3 == 0 {
            m.get_uuid(uuid::OFFSET_UUID + rng.below(num as u64) as i32)
                .0
                .to_vec()
        } else {
            rng.bytes(16)
        };
        d.truncate(if i % 5 == 0 {
            rng.below(17) as usize
        } else {
            16
        });
        if i % 2 == 0 {
            d.push(rng.below(64) as u8);
        }
        let mut after = 0;
        raw = [0; 16];
        let cid =
            unsafe { cpp_uuid_unpack(d.as_ptr(), d.len() as c_int, raw.as_mut_ptr(), &mut after) };
        let mut u = Unpacker::new(&d);
        let (rid, ru) = m.unpack_uuid(&mut u);
        let rafter = u.get_int();
        assert_eq!(cid, rid);
        assert_eq!(Uuid(raw), ru.unwrap_or(uuid::UUID_ZEROED));
        assert_eq!(after, if u.error() { -12345 } else { rafter });
        unpacks += 1;
    }
    eprintln!(
        "uuids: {num} registered compared, {} CalculateUuid, 500 Format/Lookup/ToInts/FromInts, {} ParseUuid, {unpacks} UnpackUuid, 0 differences",
        names.len(),
        strings.len()
    );
}

#[test]
fn unpack_message_ids() {
    let _g = lock();
    let m = uuid::global_uuid_manager();
    let mut rng = Rng::new(0x1d1d);
    let (mut total, mut answers, mut oks) = (0, 0, 0);
    for i in 0..3000 {
        let mut p = Packer::new();
        match i % 6 {
            0 => p.add_int(rand_int(&mut rng)),
            1..=3 => {
                p.add_int(rng.below(2) as i32);
                let id = match rng.below(4) {
                    0 => ex::NETMSG_WHATIS,
                    1 => ex::NETMSG_ITIS,
                    2 => ex::NETMSG_IDONTKNOW,
                    _ => uuid::OFFSET_UUID + rng.below(m.num_uuids() as u64) as i32,
                };
                p.add_raw(&m.get_uuid(id).0);
                match rng.below(4) {
                    0 => p.add_raw(
                        &m.get_uuid(uuid::OFFSET_UUID + rng.below(m.num_uuids() as u64) as i32)
                            .0,
                    ),
                    1 => p.add_raw(&rng.bytes(16)),
                    2 => p.add_raw(&{
                        let n = rng.below(16) as usize;
                        rng.bytes(n)
                    }),
                    _ => {}
                }
            }
            4 => {
                p.add_int(rng.below(2) as i32);
                p.add_raw(&{
                    let n = rng.below(20) as usize;
                    rng.bytes(n)
                });
            }
            _ => p.add_int(((rng.below(70) as i32) << 1) | rng.below(2) as i32),
        }
        if rng.below(2) == 0 {
            p.add_int(rand_int(&mut rng));
        }
        let data = p.data().to_vec();
        let (mut id, mut sys, mut psize, mut pmsg, mut psys, mut after) = (0, 0, 0, 0, 0, 0);
        let mut packed = [0u8; 4096];
        let cr = unsafe {
            cpp_protocol_unpack_message_id(
                data.as_ptr(),
                data.len() as c_int,
                &mut id,
                &mut sys,
                packed.as_mut_ptr(),
                &mut psize,
                &mut pmsg,
                &mut psys,
                &mut after,
            )
        };
        let mut u = Unpacker::new(&data);
        let r = ex::unpack_message_id(&mut u);
        let rafter = u.get_int();
        let rafter = if u.error() { -12345 } else { rafter };
        assert_eq!(cr, r.code(), "{data:02x?}");
        assert_eq!(after, rafter, "rest of the unpacker {data:02x?}");
        match r {
            UnpackMessageId::Error => {}
            UnpackMessageId::Ok { id: rid, sys: rsys } => {
                assert_eq!((id, sys != 0), (rid, rsys));
                oks += 1;
            }
            UnpackMessageId::Answer {
                id: rid,
                sys: rsys,
                packer,
            } => {
                assert_eq!((id, sys != 0), (rid, rsys));
                assert_eq!(&packed[..psize as usize], packer.data());
                assert_eq!((pmsg, psys != 0), (packer.msg_id, packer.system));
                answers += 1;
            }
        }
        total += 1;
    }
    eprintln!(
        "UnpackMessageId: {total} payloads compared ({oks} ok, {answers} answers), 0 differences"
    );
}
