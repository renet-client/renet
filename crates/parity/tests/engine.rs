//! Differential tests: `renet-engine` against the original C++ engine
//! services compiled from vendor/ddnet (`cpp/engine.cpp`, `cpp/engine.list`):
//! JSON parser/writer, server info JSON, the master server list, the
//! connectionless server info packets, friends, favorites, storage and the
//! server browser (communities, filters, sorting, requests).
//!
//! Both sides produce the same textual dump of their state, which is
//! compared byte for byte. The C++ objects are globals, so every test holds
//! [`CPP`].

extern crate renet_parity;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::{CStr, CString, c_char, c_int};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};

use renet_console::config::{Config, VARIABLES, VarKind};
use renet_engine::favorites::Favorites;
use renet_engine::friends::Friends;
use renet_engine::parse_json;
use renet_engine::renet_console;
use renet_engine::serverbrowser::connless::{
    connless_server_info_type, preprocess_connless_packet7,
};
use renet_engine::serverbrowser::*;
use renet_engine::serverinfo::*;
use renet_engine::storage::{self, InitializationType, Storage};
use renet_engine::strutil::quickhash;
use renet_net::addr::*;
use renet_net::network::NetChunk;
use renet_net::random::RandomSource;
use renet_parity::Rng;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
struct CAddr {
    type_: u32,
    ip: [u8; 16],
    port: u16,
    // explicit so that the padding GenerateToken hashes is zero
    pad: u16,
}

impl From<NetAddr> for CAddr {
    fn from(a: NetAddr) -> Self {
        CAddr {
            type_: a.type_,
            ip: a.ip,
            port: a.port,
            pad: 0,
        }
    }
}

unsafe extern "C" {
    fn cpp_engine_cfg_reset();
    fn cpp_engine_cfg_set(name: *const c_char, value: *const c_char) -> c_int;
    fn cpp_engine_cfg_get_str(name: *const c_char) -> *const c_char;
    fn cpp_engine_set_time(now: i64);
    fn cpp_engine_set_rand(seed: u64);
    fn cpp_engine_set_nettype(t: c_int);
    fn cpp_engine_take_sent() -> *const c_char;
    fn cpp_engine_take_printed() -> *const c_char;
    fn cpp_engine_serverinfo2(data: *const c_char, len: c_int) -> *const c_char;
    fn cpp_engine_misc(s: *const c_char) -> *const c_char;
    fn cpp_engine_parse_servers(data: *const c_char, len: c_int) -> *const c_char;
    fn cpp_engine_preprocess7(data: *mut u8, size: c_int, out_size: *mut c_int) -> c_int;
    fn cpp_engine_connless(data: *const u8, size: c_int, from: *const CAddr) -> *const c_char;
    fn cpp_engine_friends(
        op: c_int,
        name: *const c_char,
        clan: *const c_char,
        arg: c_int,
    ) -> *const c_char;
    fn cpp_engine_favorites(
        op: c_int,
        addrs: *const CAddr,
        num: c_int,
        arg: c_int,
    ) -> *const c_char;
    fn cpp_engine_storage_create(ty: c_int, argv0: *const c_char, tmp: *const c_char) -> c_int;
    fn cpp_engine_storage(
        op: c_int,
        ty: c_int,
        path: *const c_char,
        arg2: *const c_char,
    ) -> *const c_char;
    fn cpp_engine_browser_new();
    fn cpp_engine_browser_friend(name: *const c_char, clan: *const c_char);
    fn cpp_engine_browser_set_servers(data: *const c_char, len: c_int) -> c_int;
    fn cpp_engine_browser_http_state(refreshing: c_int, error: c_int, best: *const c_char);
    fn cpp_engine_browser_load_info();
    fn cpp_engine_browser_op(op: c_int, a: c_int, b: c_int, addr: *const CAddr) -> *const c_char;
    fn cpp_engine_browser_filter(
        list: c_int,
        action: c_int,
        a: *const c_char,
        b: *const c_char,
    ) -> *const c_char;
    fn cpp_engine_browser_dump(full: c_int) -> *const c_char;
}

static CPP: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    CPP.lock().unwrap_or_else(|e| e.into_inner())
}

fn s(p: *const c_char) -> String {
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

fn cs(x: &str) -> CString {
    CString::new(x.replace('\0', "")).unwrap()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ------------------------------------------------------------------ dumps

fn dump_client(c: &ServerInfoClient) -> String {
    let mut s = format!(
        " c name={} clan={} country={} score={} p={} afk={} fs={} skin={} csc={},{},{} s7=",
        c.name,
        c.clan,
        c.country,
        c.score,
        c.player as i32,
        c.afk as i32,
        c.friend_state,
        c.skin,
        c.custom_skin_colors as i32,
        c.custom_skin_color_body,
        c.custom_skin_color_feet
    );
    for p in 0..NUM_SKINPARTS {
        s += &format!(
            "{}/{}/{},",
            c.skin7[p], c.use_custom_skin_color7[p] as i32, c.custom_skin_color7[p]
        );
    }
    s + "\n"
}

fn sk(k: ClientScoreKind) -> i32 {
    match k {
        ClientScoreKind::Unspecified => 0,
        ClientScoreKind::Points => 1,
        ClientScoreKind::Time => 2,
        ClientScoreKind::TimeBackcompat => 3,
    }
}

fn tri(t: Tristate) -> i32 {
    match t {
        Tristate::None => 0,
        Tristate::Some => 1,
        Tristate::All => 2,
    }
}

fn rank(r: RankState) -> i32 {
    match r {
        RankState::Unavailable => 0,
        RankState::Ranked => 1,
        RankState::Unranked => 2,
    }
}

fn dump_info(i: &ServerInfo) -> String {
    let mut s = format!(
        "idx={} type={} rp={} na={} addrs=",
        i.server_index, i.type_, i.received_packets, i.num_addresses
    );
    for a in i.addrs() {
        s += &net_addr_url_str(a, true);
        s += ",";
    }
    s += &format!(
        " qs={} fs={} fn={} mc={} nc={} mp={} np={} fl={} sk={} fav={} favp={}",
        i.quick_search_hit,
        i.friend_state,
        i.friend_num,
        i.max_clients,
        i.num_clients,
        i.max_players,
        i.num_players,
        i.flags,
        sk(i.client_score_kind),
        tri(i.favorite),
        tri(i.favorite_allow_ping)
    );
    s += &format!(
        " cid={} cco={} cty={} loc={} est={} lat={} rank={} gt={}",
        i.community_id,
        i.community_country,
        i.community_type,
        i.location,
        i.latency_is_estimated as i32,
        i.latency,
        rank(i.has_rank),
        i.game_type
    );
    let c = i.gametype_color;
    s += &format!(
        " col={:08x},{:08x},{:08x},{:08x}",
        c.x.to_bits(),
        c.y.to_bits(),
        c.z.to_bits(),
        c.a.to_bits()
    );
    s += &format!(
        " name={} map={} crc={} size={} ver={} addr={} nfp={} login={} clients={}\n",
        i.name,
        i.map,
        i.map_crc,
        i.map_size,
        i.version,
        i.address,
        i.num_filtered_players,
        i.requires_login as i32,
        i.clients.len()
    );
    for cl in &i.clients {
        s += &dump_client(cl);
    }
    s
}

// ------------------------------------------------------------- generators

const WORDS: &[&str] = &[
    "DDNet",
    "ddrace",
    "Gores",
    "Block",
    "KoG",
    "fng",
    "zCatch",
    "iCTF",
    "gCTF",
    "Race",
    "fastcap",
    "Novice",
    "Moderate",
    "Brutal",
    "Insane",
    "Dummy",
    "Solo",
    "Ünicode",
    "ÄÖÜ",
    "русский",
    "日本",
    "Test",
    "Server",
    "[DE]",
    "#1",
    "\"quoted\"",
    "semi;colon",
    "  spaced  ",
    "x",
];
const GAMETYPES: &[&str] = &[
    "DDraceNetwork",
    "DDNet",
    "Gores",
    "CTF",
    "DM",
    "TDM",
    "iDM",
    "gDM",
    "fng2",
    "zCatch",
    "Race",
    "fastcap",
    "BW",
    "0xF",
    "s-DDRaceX",
    "F-DDrace",
    "mkRace",
    "LMS",
    "Block",
    "Infection",
    "foo",
];
const MAPS: &[&str] = &[
    "Kobra 4",
    "ctf5",
    "dm1",
    "Tutorial",
    "Multeasymap",
    "Grimace",
    "Sunny Side Up",
    "Linear",
    "ctf_duel",
    "Gold Mine",
    "Ünimap",
    "LongMapName_With_More",
];
const NAMES: &[&str] = &[
    "nameless tee",
    "brainless tee",
    "(connecting)",
    "Mun",
    "Ryozuki",
    "deen",
    "heinrich5991",
    "Ä tee",
    "Tee",
    "tee",
    "TEE",
    "x",
    "",
    " lead",
];
const CLANS: &[&str] = &["", "DDNet", "Tee Clan", "Kog", "ÄBC", "-x-"];
const LOCATIONS: &[&str] = &["eu", "na", "as", "as:cn", "oc", "sa", "af", "an", "xx", ""];
// an unknown server location rejects the whole servers.json, so documents
// get one only from the explicit mutations in `masterserver_list_parity`
const SERVER_LOCATIONS: &[&str] = &[
    "eu", "na", "as", "as:cn", "oc", "sa", "af", "an", "eu:de", "na:us",
];

fn pick<'a>(rng: &mut Rng, list: &[&'a str]) -> &'a str {
    list[rng.below(list.len() as u64) as usize]
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn gen_name(rng: &mut Rng) -> String {
    let n = 1 + rng.below(4);
    let mut v = Vec::new();
    for _ in 0..n {
        v.push(pick(rng, WORDS));
    }
    let mut s = v.join(" ");
    if rng.below(30) == 0 {
        s.push('\u{7}');
    }
    if rng.below(20) == 0 {
        s = s.repeat(5);
    }
    s
}

fn gen_addr(rng: &mut Rng, i: usize) -> (String, NetAddr) {
    let port = 8303 + (rng.below(8) as u16);
    let a = (i / 7 % 200) as u8 + 1;
    let b = (i % 7) as u8;
    match rng.below(10) {
        0 => {
            let s = format!("[2001:db8::{a:x}:{b:x}]:{port}");
            (s.clone(), net_addr_from_str(&s).unwrap())
        }
        _ => {
            let s = format!("10.{a}.{b}.{}:{port}", rng.below(4));
            (s.clone(), net_addr_from_str(&s).unwrap())
        }
    }
}

/// One server of a `servers.json`.
fn gen_server(rng: &mut Rng, i: usize, addrs_out: &mut Vec<NetAddr>) -> String {
    let (a1, n1) = gen_addr(rng, i);
    addrs_out.push(n1);
    let mut addresses = vec![format!("\"tw-0.6+udp://{a1}\"")];
    match rng.below(6) {
        0 => addresses.push(format!("\"tw-0.7+udp://{a1}\"")),
        1 => addresses.insert(0, format!("\"tw-0.7+udp://{a1}\"")),
        2 => addresses.push("\"bogus://1.2.3.4:1\"".to_string()),
        3 => {
            addresses.clear();
            addresses.push(format!("\"tw-0.7+udp://{a1}\""));
        }
        4 => addresses.push(format!("\"tw-0.6+udp://{}\"", gen_addr(rng, i + 1000).0)),
        _ => {}
    }
    let max_clients = [16, 32, 63, 64, 128, 8][rng.below(6) as usize];
    let n_clients = rng.below(max_clients as u64 + 1) as usize;
    let mut clients = Vec::new();
    let mut players = 0;
    for _ in 0..n_clients.min(40) {
        let player = rng.below(4) != 0;
        if player {
            players += 1;
        }
        let score = match rng.below(6) {
            0 => -9999,
            1 => -1,
            2 => 0,
            _ => rng.below(5000) as i32 - 100,
        };
        let skin = match rng.below(4) {
            0 => String::new(),
            1 => ",\"skin\":{\"name\":\"default\",\"color_body\":123,\"color_feet\":456}".to_string(),
            2 => ",\"skin\":{\"body\":{\"name\":\"kitty\",\"color\":1},\"marking\":{\"name\":\"\"},\"decoration\":{\"name\":\"x\"},\"hands\":{\"name\":\"standard\"},\"feet\":{\"name\":\"\"},\"eyes\":{\"name\":\"standard\",\"color\":5}}".to_string(),
            _ => ",\"skin\":{\"name\":\"\"}".to_string(),
        };
        clients.push(format!(
            "{{\"name\":{},\"clan\":{},\"country\":{},\"score\":{},\"is_player\":{},\"afk\":{}{skin}}}",
            json_str(pick(rng, NAMES)),
            json_str(pick(rng, CLANS)),
            [-1, 0, 276, 840, 1000, -5][rng.below(6) as usize],
            score,
            player,
            rng.below(5) == 0
        ));
    }
    let max_players = if rng.below(3) == 0 {
        max_clients
    } else {
        players.max(max_clients / 2)
    };
    let max_players = max_players.max(players);
    let score_kind = [
        "",
        ",\"client_score_kind\":\"points\"",
        ",\"client_score_kind\":\"time\"",
        ",\"client_score_kind\":\"x\"",
    ][rng.below(4) as usize];
    let location = if rng.below(8) == 0 {
        String::new()
    } else {
        format!(",\"location\":{}", json_str(pick(rng, SERVER_LOCATIONS)))
    };
    format!(
        "{{\"addresses\":[{}]{location},\"info\":{{\"max_clients\":{max_clients},\"max_players\":{max_players},\"passworded\":{},\"game_type\":{},\"name\":{},\"map\":{{\"name\":{},\"sha256\":\"00\",\"size\":5}},\"version\":\"0.6.4, 19.0\",\"requires_login\":{},\"clients\":[{}]{score_kind}}}}}",
        addresses.join(","),
        rng.below(6) == 0,
        json_str(pick(rng, GAMETYPES)),
        json_str(&gen_name(rng)),
        json_str(pick(rng, MAPS)),
        rng.below(10) == 0,
        clients.join(",")
    )
}

fn gen_servers_json(rng: &mut Rng, n: usize) -> (String, Vec<NetAddr>) {
    let mut addrs = Vec::new();
    let servers: Vec<String> = (0..n).map(|i| gen_server(rng, i, &mut addrs)).collect();
    (format!("{{\"servers\":[{}]}}", servers.join(",")), addrs)
}

fn gen_ddnet_info(rng: &mut Rng, addrs: &[NetAddr]) -> String {
    let mut communities = Vec::new();
    let ids = ["ddnet", "kog", "fng", "bad", "none2"];
    for (ci, id) in ids.iter().enumerate() {
        let mut countries = Vec::new();
        for k in 0..(1 + rng.below(4)) {
            let mut types = Vec::new();
            for t in [
                "Novice",
                "Moderate",
                "Tutorial",
                "Gores",
                "Very Long Type Name That Exceeds Limit",
            ]
            .iter()
            .take(1 + rng.below(5) as usize)
            {
                let mut list = Vec::new();
                for _ in 0..rng.below(12) {
                    let a = addrs[rng.below(addrs.len() as u64) as usize];
                    list.push(format!("\"{}\"", net_addr_str(&a, true)));
                }
                if rng.below(10) == 0 {
                    list.push("\"not an address\"".to_string());
                }
                types.push(format!("{}:[{}]", json_str(t), list.join(",")));
            }
            countries.push(format!(
                "{{\"name\":{},\"flagId\":{},\"servers\":{{{}}}}}",
                json_str(["GER", "USA", "CHN", "RUS", "BRA"][((ci as u64 + k) % 5) as usize]),
                [276, 840, 156, 643, 76][((ci as u64 + k) % 5) as usize],
                types.join(",")
            ));
        }
        let maps: Vec<String> = MAPS
            .iter()
            .filter(|_| rng.below(2) == 0)
            .map(|m| json_str(m))
            .collect();
        let sha = if *id == "bad" {
            "zz".to_string()
        } else {
            "ab".repeat(32)
        };
        let servers_key = if *id == "kog" && rng.below(2) == 0 {
            "servers_wrong"
        } else {
            "servers"
        };
        communities.push(format!(
            "{{\"id\":\"{id}\",\"name\":\"{id} name\",\"has_finishes\":{},\"icon\":{{\"sha256\":\"{sha}\",\"url\":\"https://x/{id}.png\"}},\"finishes\":[{}],\"{servers_key}\":[{}]}}",
            ci < 2,
            maps.join(","),
            countries.join(",")
        ));
    }
    let mut kog_servers = Vec::new();
    for _ in 0..5 {
        let a = addrs[rng.below(addrs.len() as u64) as usize];
        kog_servers.push(format!("\"{}\"", net_addr_str(&a, true)));
    }
    format!(
        "{{\"location\":{},\"communities\":[{}],\"servers-kog\":[{{\"name\":\"FIN\",\"flagId\":246,\"servers\":{{\"Gores\":[{}]}}}}]}}",
        json_str(pick(rng, LOCATIONS)),
        communities.join(","),
        kog_servers.join(",")
    )
}

// ------------------------------------------------------------ serverinfo

#[test]
fn serverinfo_parity() {
    let _g = lock();
    let mut rng = Rng::new(3);
    let mut compared = 0;
    let mut docs = Vec::new();
    for i in 0..400 {
        let mut addrs = Vec::new();
        let server = gen_server(&mut rng, i, &mut addrs);
        // extract the info object and mutate it
        let start = server.find("\"info\":").unwrap() + 7;
        let mut info = server[start..server.len() - 1].to_string();
        match rng.below(8) {
            0 => info = info.replace("\"max_clients\"", "\"max_clientz\""),
            1 => info = info.replace("\"passworded\":false", "\"passworded\":0"),
            2 => info = info.replace("\"score\":", "\"score\":1.5,\"x\":"),
            3 => info = info.replace("\"is_player\":true", "\"is_player\":1"),
            4 => info = info.replacen("\"max_players\":", "\"max_players\":999,\"y\":", 1),
            5 => info = info.replace("\"name\":\"", "\"name\":\"\\u0001"),
            _ => {}
        }
        docs.push(info);
    }
    docs.push("{}".into());
    docs.push("[]".into());
    docs.push("{\"max_clients\":4,\"max_players\":4,\"passworded\":true,\"game_type\":\"x\",\"name\":\"n\",\"map\":{\"name\":\"m\"},\"version\":\"v\",\"clients\":[]}".into());
    for d in &docs {
        let c = s(unsafe { cpp_engine_serverinfo2(d.as_ptr() as *const c_char, d.len() as c_int) });
        let r = match parse_json(d.as_bytes()) {
            Err(_) => "NOJSON".to_string(),
            Ok(j) => match ServerInfo2::from_json(&j) {
                None => "ERR".to_string(),
                Some(info) => {
                    format!("eq={} ", (info.clone() == info) as i32)
                        + &dump_info(&info.to_server_info())
                }
            },
        };
        assert_eq!(r, c, "serverinfo2 {d}");
        compared += 1;
    }
    let mut misc_inputs: Vec<String> = vec![
        "",
        "0",
        "deadbeef",
        "DEADBEEF",
        "deadbee",
        "deadbeeff",
        "dead beef",
        "+eadbeef",
        "0x123456",
        "ffffffff",
        "eu",
        "na",
        "as:cn",
        "as",
        "as:jp",
        "e",
        "an",
        "oc",
        "sa",
        "af",
        "xx",
        "EU",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    misc_inputs.extend(GAMETYPES.iter().map(|s| s.to_string()));
    misc_inputs.extend(
        [
            "catch", "idm", "gdm", "xtdm", "freezE", "racefoo", "BW!", "äöü",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    for m in &misc_inputs {
        let c = s(unsafe { cpp_engine_misc(cs(m).as_ptr()) });
        let crc = parse_crc(m);
        let loc = ServerInfo::parse_location(m);
        let col = ServerInfo::gametype_color(m);
        let r = format!(
            "crc={},{:08x} loc={},{} col={:08x},{:08x},{:08x},{:08x} hash={}",
            crc.is_none() as i32,
            crc.unwrap_or(0),
            loc.is_none() as i32,
            loc.unwrap_or(0),
            col.x.to_bits(),
            col.y.to_bits(),
            col.z.to_bits(),
            col.a.to_bits(),
            quickhash(m.as_bytes())
        );
        assert_eq!(r, c, "misc {m}");
        compared += 1;
    }
    println!(
        "serverinfo: {compared}/{compared} identical ({} CServerInfo2 documents, {} crc/location/colour/hash strings)",
        docs.len(),
        misc_inputs.len()
    );
}

#[test]
fn masterserver_list_parity() {
    let _g = lock();
    let mut rng = Rng::new(5);
    let mut compared = 0;
    let mut servers_total = 0;
    for round in 0..40 {
        let n = 1 + rng.below(60) as usize;
        let (mut doc, _) = gen_servers_json(&mut rng, n);
        match round % 5 {
            1 => doc = doc.replacen("\"location\":\"eu\"", "\"location\":\"zz\"", 1),
            2 => doc = doc.replacen("\"addresses\":[", "\"addresses\":[5,", 1),
            3 => doc = doc.replacen("\"location\":", "\"location\":null,\"x\":", 1),
            4 if round % 10 == 4 => {
                doc = doc.replacen("\"location\":\"eu\"", "\"location\":\"\"", 1)
            }
            _ => {}
        }
        let c = s(unsafe {
            cpp_engine_parse_servers(doc.as_ptr() as *const c_char, doc.len() as c_int)
        });
        let r = match parse_json(doc.as_bytes()) {
            Err(_) => "NOJSON".to_string(),
            Ok(j) => match http::parse(&j) {
                None => "ERR".to_string(),
                Some(v) => {
                    servers_total += v.len();
                    let mut out = format!("n={}\n", v.len());
                    for i in &v {
                        out += &dump_info(i);
                    }
                    out
                }
            },
        };
        assert_eq!(r, c, "servers.json round {round}");
        compared += 1;
    }
    println!(
        "masterserver servers.json: {compared}/{compared} documents identical ({servers_total} servers)"
    );
}

// --------------------------------------------------------------- connless

fn pack_info(rng: &mut Rng, ty: i32, token: i32, n_clients: usize, corrupt: u64) -> Vec<u8> {
    let mut p = renet_shared::packer::Packer::new();
    let header = match ty {
        SERVERINFO_VANILLA => SERVERBROWSE_INFO,
        SERVERINFO_EXTENDED => SERVERBROWSE_INFO_EXTENDED,
        _ => SERVERBROWSE_INFO_EXTENDED_MORE,
    };
    p.add_raw(&header);
    p.add_string(&token.to_string());
    if ty == SERVERINFO_EXTENDED_MORE {
        p.add_string(&(1 + rng.below(3) as i32 - (corrupt == 7) as i32 * 1).to_string());
        p.add_string("");
    } else {
        p.add_string("0.6.4, 19.0");
        p.add_string(&format!("  {}  ", gen_name(rng)));
        p.add_string(pick(rng, MAPS));
        if ty == SERVERINFO_EXTENDED {
            p.add_string(&format!("{}", rng.next_u64() as i32));
            p.add_string(&format!("{}", rng.below(100000)));
        }
        p.add_string(pick(rng, GAMETYPES));
        p.add_string(&format!("{}", rng.below(2)));
        let maxc = if ty == SERVERINFO_VANILLA { 16 } else { 64 };
        let nump = (n_clients as i32 / 2).min(maxc);
        p.add_string(&format!("{}", if corrupt == 1 { -1 } else { nump }));
        p.add_string(&format!("{maxc}"));
        p.add_string(&format!("{}", n_clients));
        p.add_string(&format!("{}", if corrupt == 2 { 999 } else { maxc }));
        if ty == SERVERINFO_EXTENDED {
            p.add_string("");
        }
    }
    for k in 0..n_clients {
        p.add_string(pick(rng, NAMES));
        p.add_string(pick(rng, CLANS));
        p.add_string(&format!("{}", [-1, 276, 5000, 0][rng.below(4) as usize]));
        p.add_string(&format!("{}", rng.below(2000) as i32 - 500));
        p.add_string(&format!("{}", (k % 3 != 0) as i32));
        if ty != SERVERINFO_VANILLA {
            p.add_string("");
        }
    }
    let mut d = p.data().to_vec();
    match corrupt {
        3 => {
            let cut = SERVERBROWSE_SIZE + rng.below((d.len() - SERVERBROWSE_SIZE) as u64) as usize;
            d.truncate(cut);
        }
        4 => {
            let i = SERVERBROWSE_SIZE + rng.below((d.len() - SERVERBROWSE_SIZE) as u64) as usize;
            d[i] = 0xff;
        }
        5 => d.push(b'x'),
        _ => {}
    }
    d
}

fn pack_info7(rng: &mut Rng, n_clients: usize, maxc: i32, corrupt: bool) -> Vec<u8> {
    let mut p = renet_shared::packer::Packer::new();
    p.add_raw(&SERVERBROWSE_INFO);
    p.add_int(rng.next_u64() as i32 & 0xffffff);
    p.add_string("0.7.5");
    p.add_string(&format!(" {} ", gen_name(rng)));
    p.add_string("hostname");
    p.add_string(pick(rng, MAPS));
    p.add_string(pick(rng, GAMETYPES));
    p.add_int(rng.below(3) as i32);
    p.add_int(0);
    p.add_int(n_clients as i32 / 2);
    p.add_int(maxc);
    p.add_int(if corrupt { -3 } else { n_clients as i32 });
    p.add_int(maxc);
    for _ in 0..n_clients {
        p.add_string(pick(rng, NAMES));
        p.add_string(pick(rng, CLANS));
        p.add_int([-1, 276, 5000][rng.below(3) as usize]);
        p.add_int(rng.below(100) as i32);
        p.add_int(rng.below(4) as i32);
    }
    let mut d = p.data().to_vec();
    if corrupt && rng.below(2) == 0 {
        let cut = SERVERBROWSE_SIZE + rng.below((d.len() - SERVERBROWSE_SIZE) as u64) as usize;
        d.truncate(cut);
    }
    d
}

#[test]
fn preprocess7_parity() {
    let _g = lock();
    let mut rng = Rng::new(9);
    let mut compared = 0;
    for i in 0..600 {
        let n = rng.below(70) as usize;
        let maxc = [8, 16, 17, 64, 128][rng.below(5) as usize];
        let mut d = pack_info7(&mut rng, n, maxc, i % 7 == 0);
        if i % 13 == 0 {
            d[5] = b'x'; // not an info packet
        }
        // a received packet never exceeds NET_MAX_PACKETSIZE
        d.truncate(1400);
        let mut c = d.clone();
        c.resize(2048, 0);
        let mut out_size: c_int = 0;
        let ok_c =
            unsafe { cpp_engine_preprocess7(c.as_mut_ptr(), d.len() as c_int, &mut out_size) } != 0;
        c.truncate(out_size as usize);
        let mut r = d.clone();
        let ok_r = preprocess_connless_packet7(&mut r);
        // A rejected packet is dropped; C++ may have sanitised it in place
        // (CUnpacker::GetString), which is unobservable.
        assert_eq!(ok_r, ok_c, "preprocess7 case {i}");
        if ok_r {
            assert_eq!(hex(&r), hex(&c), "preprocess7 case {i}");
        }
        compared += 1;
    }
    println!("PreprocessConnlessPacket7: {compared}/{compared} identical");
}

// ---------------------------------------------------- friends / favorites

fn set_cfg(config: &mut Config, name: &str, value: &str) {
    let def = VARIABLES
        .iter()
        .find(|v| v.script_name == name)
        .unwrap_or_else(|| panic!("no variable {name}"));
    match &def.kind {
        VarKind::Int { set, .. } => set(
            config,
            renet_console::cstr::str_toint_loose(value.as_bytes()),
        ),
        VarKind::Color { set, .. } => set(config, value.parse().unwrap()),
        VarKind::Str { set, len, .. } => {
            set(config, renet_console::cstr::copy_trunc_str(value, *len))
        }
    }
    assert_eq!(
        unsafe { cpp_engine_cfg_set(cs(name).as_ptr(), cs(value).as_ptr()) },
        1
    );
}

#[test]
fn friends_parity() {
    let _g = lock();
    unsafe { cpp_engine_cfg_reset() };
    let mut config = Config::default();
    let mut rng = Rng::new(13);
    let names = [
        "a",
        "b",
        "nameless tee",
        "",
        "Ä",
        "averyveryverylongname",
        "x\"y",
        "back\\",
    ];
    let clans = ["", "c", "DDNet", "averyverylongclan", "Ä"];
    let mut f = Friends::new(false);
    unsafe { cpp_engine_friends(7, cs("").as_ptr(), cs("").as_ptr(), 0) };
    let mut compared = 0;
    for _ in 0..4000 {
        if rng.below(50) == 0 {
            let v = rng.below(2).to_string();
            set_cfg(&mut config, "cl_friends_ignore_clan", &v);
        }
        let ignore = config.cl_friends_ignore_clan != 0;
        let name = names[rng.below(names.len() as u64) as usize];
        let clan = clans[rng.below(clans.len() as u64) as usize];
        let op = rng.below(7) as i32;
        let arg = rng.below(2) as i32;
        let r = match op {
            0 => {
                f.add_friend(name, clan, ignore);
                String::new()
            }
            1 => {
                f.remove_friend(name, clan, ignore);
                String::new()
            }
            2 => f.get_friend_state(name, clan, ignore).to_string(),
            3 => (f.is_friend(name, clan, arg != 0, ignore) as i32).to_string(),
            4 => {
                if f.num_friends() == 0 {
                    continue;
                }
                let idx = rng.below(f.num_friends() as u64) as i32;
                f.remove_friend_index(idx as usize);
                unsafe { cpp_engine_friends(4, cs(name).as_ptr(), cs(clan).as_ptr(), idx) };
                compared += 1;
                continue;
            }
            5 => {
                let mut out = format!("n={}\n", f.num_friends());
                for x in f.all() {
                    out += &format!("{}|{}|{}|{}\n", x.name, x.clan, x.name_hash, x.clan_hash);
                }
                out
            }
            _ => {
                f.set_foes(arg != 0);
                f.save_lines().iter().map(|l| format!("{l}\n")).collect()
            }
        };
        let c = s(unsafe { cpp_engine_friends(op, cs(name).as_ptr(), cs(clan).as_ptr(), arg) });
        assert_eq!(r, c, "friends op {op} {name:?} {clan:?}");
        compared += 1;
    }
    println!("friends: {compared}/{compared} operations identical");
}

fn addr_pool() -> Vec<NetAddr> {
    let mut v = Vec::new();
    for s in [
        "1.2.3.4:8303",
        "1.2.3.4:8304",
        "1.2.3.5:8303",
        "[::1]:8303",
        "10.0.0.1:1",
        "10.0.0.2:2",
        "10.0.0.3:3",
        "10.0.0.4:4",
    ] {
        v.push(net_addr_from_str(s).unwrap());
    }
    let mut tw7 = net_addr_from_str("1.2.3.4:8303").unwrap();
    tw7.type_ |= NETTYPE_TW7;
    v.push(tw7);
    v
}

fn dump_favorites(f: &Favorites) -> String {
    let mut out = String::new();
    for e in f.all_entries() {
        out += &format!("{}:", e.allow_ping as i32);
        for a in &e.addrs {
            out += &net_addr_url_str(a, true);
            out += ",";
        }
        out += "\n";
    }
    out += "--\n";
    for l in f.save_lines() {
        out += &l;
        out += "\n";
    }
    out
}

#[test]
fn favorites_parity() {
    let _g = lock();
    let pool = addr_pool();
    let mut rng = Rng::new(17);
    let mut f = Favorites::new();
    unsafe { cpp_engine_favorites(5, std::ptr::null(), 0, 0) };
    let mut compared = 0;
    for _ in 0..4000 {
        let n = rng.below(5) as usize;
        let mut addrs: Vec<NetAddr> = Vec::new();
        for _ in 0..n {
            // A group holding the same address twice makes both sides fail
            // `m_ByAddr.at` later (C++ throws std::out_of_range, Rust panics).
            let a = pool[rng.below(pool.len() as u64) as usize];
            if !addrs.contains(&a) {
                addrs.push(a);
            }
        }
        let n = addrs.len();
        let caddrs: Vec<CAddr> = addrs.iter().map(|a| (*a).into()).collect();
        let op = rng.below(5) as i32;
        let arg = rng.below(2) as i32;
        let r = match op {
            0 => {
                f.add(&addrs);
                String::new()
            }
            1 => {
                f.remove(&addrs);
                String::new()
            }
            2 => {
                f.allow_ping(&addrs, arg != 0);
                String::new()
            }
            3 => format!(
                "{},{}",
                tri(f.is_favorite(&addrs)),
                tri(f.is_ping_allowed(&addrs))
            ),
            _ => dump_favorites(&f),
        };
        let c = s(unsafe { cpp_engine_favorites(op, caddrs.as_ptr(), n as c_int, arg) });
        assert_eq!(r, c, "favorites op {op} {addrs:?}");
        compared += 1;
    }
    println!("favorites: {compared}/{compared} operations identical");
}

// ---------------------------------------------------------------- storage

fn tmpdir(name: &str) -> String {
    let d = std::env::temp_dir().join(format!("renet-engine-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.to_str().unwrap().to_string()
}

fn rust_storage_op(st: &Storage, op: i32, ty: i32, path: &str, arg2: &str) -> String {
    match op {
        0 => st.num_paths().to_string(),
        1 => st.get_complete_path(ty, path),
        2 => (st.file_exists(path, ty) as i32).to_string(),
        3 => (st.folder_exists(path, ty) as i32).to_string(),
        4 => st
            .read_file(path, ty)
            .map(|d| format!("OK {}", hex(&d)))
            .unwrap_or("FAIL".into()),
        5 => st
            .read_file_str(path, ty)
            .map(|d| format!("OK {}", hex(&d)))
            .unwrap_or("FAIL".into()),
        6 => match st.find_file(path, arg2, ty) {
            Some(p) => format!("1 {p}"),
            None => "0 ".into(),
        },
        7 => {
            let mut set = BTreeSet::new();
            let n = st.find_files(path, arg2, ty, &mut set);
            let mut out = n.to_string();
            for e in set {
                out += " ";
                out += &e;
            }
            out
        }
        8 | 9 => {
            let mut list = Vec::new();
            if op == 8 {
                st.list_directory(ty, path, &mut |n, d, t| {
                    list.push(format!("{n}:{}:{t}", d as i32));
                    false
                });
            } else {
                st.list_directory_info(ty, path, &mut |i, d, t| {
                    list.push(format!("{}:{}:{t}:{}", i.name, d as i32, i.time_modified));
                    false
                });
            }
            list.sort();
            list.iter().map(|l| format!("{l}\n")).collect()
        }
        10 => match st.open_file(path, storage::IOFLAG_READ, ty) {
            Some((_, p)) => format!("1 {p}"),
            None => "0 ".into(),
        },
        11 => (st.create_folder(path, ty) as i32).to_string(),
        12 => (st.remove_file(path, ty) as i32).to_string(),
        13 => (st.rename_file(path, arg2, ty) as i32).to_string(),
        14 => st
            .calculate_hashes(path, ty)
            .map(|(sha, crc)| format!("{} {crc:08x}", hex(&sha)))
            .unwrap_or("FAIL".into()),
        15 => (st.remove_folder(path, ty) as i32).to_string(),
        16 => st.get_binary_path(path),
        _ => Storage::format_tmp_path(path),
    }
}

#[test]
fn storage_parity() {
    let _g = lock();
    let base = tmpdir("storage");
    let home = format!("{base}/home");
    std::fs::create_dir_all(&home).unwrap();
    // SAFETY: only this test (holding CPP) reads these variables.
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::remove_var("XDG_DATA_HOME");
    }
    let bin = format!("{base}/bin");
    let extra = format!("{base}/extra");
    for d in [
        &bin,
        &extra,
        &format!("{bin}/data/mapres"),
        &format!("{extra}/maps/sub/deeper"),
        &format!("{extra}/maps/.hidden"),
        &format!("{extra}/skins"),
    ] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(format!("{extra}/maps/a.map"), b"map a").unwrap();
    std::fs::write(format!("{extra}/maps/sub/deeper/x.map"), b"map x").unwrap();
    std::fs::write(format!("{extra}/maps/.hidden/x.map"), b"hidden").unwrap();
    std::fs::write(format!("{extra}/maps/sub/x.map"), b"map sub x").unwrap();
    std::fs::write(format!("{extra}/nul.txt"), b"a\0b").unwrap();
    std::fs::write(format!("{extra}/skins/s.png"), b"png").unwrap();
    std::fs::write(format!("{bin}/data/mapres/grass.png"), b"grass").unwrap();
    std::fs::write(
        format!("{bin}/storage.cfg"),
        format!("# comment\nadd_path $USERDIR\nadd_path {extra}\nadd_path /does/not/exist\nadd_path $DATADIR\nadd_path $CURRENTDIR\nbogus line\n"),
    )
    .unwrap();
    let argv0 = format!("{bin}/DDNet");
    let mut compared = 0;
    let paths = [
        "maps/a.map",
        "maps",
        "maps/sub/x.map",
        "nul.txt",
        "skins/s.png",
        "mapres/grass.png",
        "mapres/../skins/s.png",
        "../etc/passwd",
        "/etc/hostname",
        "missing",
        "x.map",
        "settings_ddnet.cfg",
        "",
        "demos",
        "data",
    ];
    for ty_create in [2i32, 1, 0, 3, 4] {
        let cpp_ok = unsafe {
            cpp_engine_storage_create(ty_create, cs(&argv0).as_ptr(), cs(&extra).as_ptr())
        } != 0;
        let rust = match ty_create {
            3 => Storage::create_temp(&extra, &[&argv0]),
            4 => Storage::create_local(),
            t => Storage::create(
                match t {
                    0 => InitializationType::Basic,
                    1 => InitializationType::Server,
                    _ => InitializationType::Client,
                },
                &[&argv0],
            ),
        };
        assert_eq!(rust.is_some(), cpp_ok, "create {ty_create}");
        let st = rust.unwrap();
        let n = st.num_paths();
        for op in 0..18 {
            for ty in -4..n {
                for path in paths {
                    let arg2 = if op == 13 {
                        "renamed.tmp"
                    } else if op == 6 || op == 7 {
                        "maps"
                    } else {
                        ""
                    };
                    let (path, arg2) = if op == 6 || op == 7 {
                        ("x.map", arg2)
                    } else {
                        (path, arg2)
                    };
                    // keep to the types each function accepts (dbg_assert upstream)
                    let ok_ty = match op {
                        0 | 16 | 17 => ty == 0,
                        1 => ty >= 0 || ty == -3,
                        2..=5 | 10 | 14 => ty != -2 || fs_abs(path),
                        6..=9 => ty >= -1,
                        11 | 13 => ty >= 0,
                        12 | 15 => ty >= 0,
                        _ => false,
                    };
                    if !ok_ty || ((op == 11 || op == 12 || op == 13 || op == 15) && ty != 0) {
                        continue;
                    }
                    if op == 1 && ty == -3 && !path.is_empty() && path.starts_with('/') {
                        continue;
                    }
                    if (op == 12 || op == 15) && !path.starts_with("demos") && path != "x.map" {
                        continue;
                    }
                    // Mutating operations run on the same files: undo the
                    // C++ side's effect before the Rust side runs.
                    let full = st.get_complete_path(0, path);
                    let full2 = st.get_complete_path(0, arg2);
                    let existed = std::path::Path::new(&full).exists();
                    let saved = std::fs::read(&full).ok();
                    let c = s(unsafe {
                        cpp_engine_storage(op, ty, cs(path).as_ptr(), cs(arg2).as_ptr())
                    });
                    if c == "1" {
                        match op {
                            11 if !existed => std::fs::remove_dir(&full).unwrap(),
                            12 => std::fs::write(&full, saved.as_deref().unwrap()).unwrap(),
                            13 => std::fs::rename(&full2, &full).unwrap(),
                            15 => std::fs::create_dir(&full).unwrap(),
                            _ => {}
                        }
                    }
                    let r = rust_storage_op(&st, op, ty, path, arg2);
                    assert_eq!(
                        r, c,
                        "storage create={ty_create} op={op} type={ty} path={path:?}"
                    );
                    compared += 1;
                }
            }
        }
    }
    println!("storage: {compared}/{compared} queries identical (5 storage setups)");
}

fn fs_abs(p: &str) -> bool {
    p.starts_with('/')
}

// ----------------------------------------------------------- server browser

struct Lcg(Mutex<u64>);

impl RandomSource for Lcg {
    fn fill(&self, buf: &mut [u8]) {
        let mut st = self.0.lock().unwrap();
        for b in buf.iter_mut() {
            *st = st
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            *b = (*st >> 56) as u8;
        }
    }
}

#[derive(Default)]
struct FakeState {
    servers: Vec<ServerInfo>,
    refreshing: bool,
    error: bool,
    best: Option<String>,
}

struct FakeHttp(Rc<RefCell<FakeState>>);

impl ServerListSource for FakeHttp {
    fn shutdown(&mut self) {}
    fn update(&mut self) {}
    fn is_refreshing(&self) -> bool {
        self.0.borrow().refreshing
    }
    fn is_error(&self) -> bool {
        self.0.borrow().error
    }
    fn refresh(&mut self) {}
    fn best_url(&self) -> Option<String> {
        self.0.borrow().best.clone()
    }
    fn num_servers(&self) -> usize {
        self.0.borrow().servers.len()
    }
    fn server(&self, index: usize) -> ServerInfo {
        self.0.borrow().servers[index].clone()
    }
}

struct TestHost {
    config: Config,
    now: i64,
    net_type: u32,
    sent: String,
    printed: String,
    favorites: Favorites,
    friends: Friends,
}

impl BrowserHost for TestHost {
    fn config(&self) -> &Config {
        &self.config
    }
    fn config_mut(&mut self) -> &mut Config {
        &mut self.config
    }
    fn time_get(&self) -> i64 {
        self.now
    }
    fn net_type(&self) -> u32 {
        self.net_type
    }
    fn send(&mut self, c: &NetChunk) {
        self.sent += &format!(
            "send t={} a={} f={} x={} d={}\n",
            c.address.type_,
            net_addr_str(&c.address, true),
            c.flags,
            hex(&c.extra_data[..2]),
            hex(&c.data)
        );
    }
    fn favorites(&self) -> &Favorites {
        &self.favorites
    }
    fn friend_state(&self, name: &str, clan: &str) -> i32 {
        self.friends
            .get_friend_state(name, clan, self.config.cl_friends_ignore_clan != 0)
    }
    fn print(&mut self, level: i32, system: &str, line: &str) {
        self.printed += &format!("print {level} {system} {line}\n");
    }
}

struct Pair {
    b: ServerBrowser,
    host: TestHost,
    fake: Rc<RefCell<FakeState>>,
    compared: usize,
    accepted: usize,
}

fn rust_dump(b: &ServerBrowser, host: &TestHost, full: bool) -> String {
    let (reqs, maxreq) = b.request_counts();
    let mut s = format!(
        "type={} n={} sorted={} players={} refreshing={} getting={} error={} progress={} reqs={} maxreq={}\n",
        b.get_current_type(),
        b.num_servers(),
        b.num_sorted_servers(),
        b.num_sorted_players(),
        b.is_refreshing() as i32,
        b.is_getting_serverlist() as i32,
        b.is_serverlist_error() as i32,
        b.loading_progression(),
        reqs,
        maxreq
    );
    s += "order=";
    for i in b.sorted_indices() {
        s += &format!("{i},");
    }
    s += "\ncommunities=";
    for c in b.communities() {
        s += &format!(
            "{}/{}/{}/{}/{},",
            c.id,
            c.num_players,
            c.countries.len(),
            c.types.len(),
            c.has_ranks() as i32
        );
    }
    s += "\ncache=";
    for c in b.cache_selected_communities() {
        s += &format!("{},", c.id);
    }
    s += " countries=";
    for c in b.cache_selectable_countries() {
        s += &format!("{}/{},", c.name, c.flag_id);
    }
    s += " types=";
    for t in b.cache_selectable_types() {
        s += &format!("{},", t.name);
    }
    let cache = b.community_cache();
    s += &format!(
        " ranks={} avail={} key={} hash={}\n",
        cache.any_ranks_available() as i32,
        cache.countries_types_filter_available() as i32,
        b.cache_country_type_filter_key(),
        b.current_communities_hash()
    );
    s += &format!(
        "tutorial={}\n",
        b.get_tutorial_server().unwrap_or("(null)".into())
    );
    for l in b.filter_save_lines() {
        s += &l;
        s += "\n";
    }
    s += "reqlist=";
    for i in b.request_list() {
        s += &format!(
            "{}/{},",
            b.entry(i).info.server_index,
            b.entry(i).request_time
        );
    }
    s += "\n";
    if full {
        for i in 0..b.num_servers() {
            let e = b.entry(i);
            s += &format!(
                "got={} ign={} ",
                e.got_info as i32, e.request_ignore_info as i32
            );
            s += &dump_info(&e.info);
        }
    }
    let _ = host;
    s
}

impl Pair {
    fn new(seed: u64) -> Pair {
        unsafe {
            cpp_engine_set_rand(seed);
            cpp_engine_browser_new();
            cpp_engine_take_sent();
            cpp_engine_take_printed();
        }
        let fake = Rc::new(RefCell::new(FakeState::default()));
        let mut b = ServerBrowser::new(Arc::new(Lcg(Mutex::new(seed))));
        b.on_init(Box::new(FakeHttp(fake.clone())));
        let mut config = Config::default();
        // CServerBrowser::CleanUp ran in the C++ constructor with the
        // current g_Config; mirror m_CurrentMaxRequests.
        config.br_max_requests = 100;
        Pair {
            b,
            host: TestHost {
                config,
                now: 1_000_000_000_000,
                net_type: NETTYPE_IPV4 | NETTYPE_IPV6,
                sent: String::new(),
                printed: String::new(),
                favorites: Favorites::new(),
                friends: Friends::new(false),
            },
            fake,
            compared: 0,
            accepted: 0,
        }
    }

    fn cfg(&mut self, name: &str, value: &str) {
        set_cfg(&mut self.host.config, name, value);
    }

    fn set_net_type(&mut self, t: u32) {
        self.host.net_type = t;
        unsafe { cpp_engine_set_nettype(t as c_int) };
    }

    fn set_time(&mut self, now: i64) {
        self.host.now = now;
        unsafe { cpp_engine_set_time(now) };
    }

    fn set_servers(&mut self, doc: &str) {
        assert_eq!(
            unsafe {
                cpp_engine_browser_set_servers(doc.as_ptr() as *const c_char, doc.len() as c_int)
            },
            1
        );
        self.fake.borrow_mut().servers = http::parse(&parse_json(doc.as_bytes()).unwrap()).unwrap();
    }

    fn http_state(&mut self, refreshing: bool, error: bool, best: Option<&str>) {
        let c = best.map(cs);
        unsafe {
            cpp_engine_browser_http_state(
                refreshing as c_int,
                error as c_int,
                c.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
            )
        };
        let mut f = self.fake.borrow_mut();
        f.refreshing = refreshing;
        f.error = error;
        f.best = best.map(str::to_string);
    }

    fn op(&mut self, op: i32, a: i32, b: i32, addr: Option<NetAddr>) -> String {
        let ca: CAddr = addr.unwrap_or_default().into();
        let c = s(unsafe { cpp_engine_browser_op(op, a, b, &ca) });
        let h = &mut self.host;
        let r = match op {
            0 => {
                self.b.refresh(a, b != 0, h);
                String::new()
            }
            1 => {
                self.b.update(h);
                String::new()
            }
            2 => {
                self.b.sort(h);
                String::new()
            }
            3 => {
                self.b.set_current_server_ping(&addr.unwrap(), a);
                String::new()
            }
            4 => {
                self.b.community_cache_update(a != 0, h);
                String::new()
            }
            5 => {
                if a >= 0 && (a as usize) < self.b.num_servers() {
                    self.b.queue_request(a as usize);
                }
                String::new()
            }
            6 => {
                self.b.leak_ip_address();
                String::new()
            }
            7 => {
                let (basic, token) = self
                    .b
                    .request_current_server_with_random_token(&addr.unwrap(), h);
                format!("{basic} {token}")
            }
            8 => {
                if a >= 0 && (a as usize) < self.b.num_servers() {
                    self.b.entry_mut(a as usize).request_time = h.now - b as i64;
                }
                String::new()
            }
            9 => {
                self.b.request_resort();
                String::new()
            }
            10 => {
                self.b.validate_serverlist_type();
                String::new()
            }
            _ => self.b.generate_token(&addr.unwrap()).to_string(),
        };
        assert_eq!(r, c, "browser op {op}");
        self.compare_io(&format!("op {op}"));
        r
    }

    fn compare_io(&mut self, what: &str) {
        let c_sent = s(unsafe { cpp_engine_take_sent() });
        let r_sent = std::mem::take(&mut self.host.sent);
        assert_eq!(r_sent, c_sent, "sent packets after {what}");
        let c_printed = s(unsafe { cpp_engine_take_printed() });
        let r_printed = std::mem::take(&mut self.host.printed);
        assert_eq!(r_printed, c_printed, "console output after {what}");
        let cfg =
            s(unsafe { cpp_engine_cfg_get_str(cs("br_cached_best_serverinfo_url").as_ptr()) });
        assert_eq!(
            self.host.config.br_cached_best_serverinfo_url, cfg,
            "br_cached_best_serverinfo_url after {what}"
        );
    }

    fn filter(&mut self, list: i32, action: i32, a: &str, bb: &str) -> String {
        let c =
            s(unsafe { cpp_engine_browser_filter(list, action, cs(a).as_ptr(), cs(bb).as_ptr()) });
        let b = &mut self.b;
        let r = match (list, action) {
            (0, 0) => {
                b.favorite_communities_filter_mut().add(a);
                String::new()
            }
            (0, 1) => {
                b.favorite_communities_filter_mut().remove(a);
                String::new()
            }
            (0, 4) => {
                b.favorite_communities_filter_mut().clear();
                String::new()
            }
            (0, 5) => (b.favorite_communities_filter().filtered(a) as i32).to_string(),
            (0, 6) => (b.favorite_communities_filter().empty() as i32).to_string(),
            (1, 0) => {
                b.communities_filter_mut().add(a);
                String::new()
            }
            (1, 1) => {
                b.communities_filter_mut().remove(a);
                String::new()
            }
            (1, 4) => {
                b.communities_filter_mut().clear();
                String::new()
            }
            (1, 5) => (b.communities_filter().filtered(a) as i32).to_string(),
            (1, 6) => (b.communities_filter().empty() as i32).to_string(),
            (2, 0) => {
                b.countries_filter_add(a);
                String::new()
            }
            (2, 1) => {
                b.countries_filter_remove(a);
                String::new()
            }
            (2, 2) => {
                b.countries_filter_add_for(a, bb);
                String::new()
            }
            (2, 3) => {
                b.countries_filter_remove_for(a, bb);
                String::new()
            }
            (2, 4) => {
                b.countries_filter_clear();
                String::new()
            }
            (2, 5) => (b.countries_filter_filtered(a) as i32).to_string(),
            (2, 6) => (b.countries_filter_empty() as i32).to_string(),
            (3, 0) => {
                b.types_filter_add(a);
                String::new()
            }
            (3, 1) => {
                b.types_filter_remove(a);
                String::new()
            }
            (3, 2) => {
                b.types_filter_add_for(a, bb);
                String::new()
            }
            (3, 3) => {
                b.types_filter_remove_for(a, bb);
                String::new()
            }
            (3, 4) => {
                b.types_filter_clear();
                String::new()
            }
            (3, 5) => (b.types_filter_filtered(a) as i32).to_string(),
            (3, 6) => (b.types_filter_empty() as i32).to_string(),
            _ => String::new(),
        };
        assert_eq!(r, c, "filter list {list} action {action} {a:?} {bb:?}");
        r
    }

    fn compare(&mut self, what: &str, full: bool) {
        let c = s(unsafe { cpp_engine_browser_dump(full as c_int) });
        let r = rust_dump(&self.b, &self.host, full);
        if r != c {
            let rl: Vec<&str> = r.lines().collect();
            let cl: Vec<&str> = c.lines().collect();
            for i in 0..rl.len().max(cl.len()) {
                if rl.get(i) != cl.get(i) {
                    panic!(
                        "browser dump differs after {what} at line {i}:\n rust {:?}\n cpp  {:?}",
                        rl.get(i),
                        cl.get(i)
                    );
                }
            }
        }
        self.compared += 1;
    }

    fn connless(&mut self, data: &[u8], from: &NetAddr) {
        let ca: CAddr = (*from).into();
        let c = s(unsafe { cpp_engine_connless(data.as_ptr(), data.len() as c_int, &ca) });
        let r = match connless_server_info_type(data) {
            None => "none".to_string(),
            Some((ty, payload)) => {
                format!("type={ty} ")
                    + &match self
                        .b
                        .process_server_info(ty, from, payload, &mut self.host)
                    {
                        None => String::new(),
                        Some(p) => {
                            format!("tok={} dup={} ", p.token, p.duplicated_packet as i32)
                                + &dump_info(&p.info)
                        }
                    }
            }
        };
        assert_eq!(r, c, "connless packet");
        self.compare_io("connless");
        self.compared += 1;
        if r.contains("tok=") {
            self.accepted += 1;
        }
    }
}

fn add_favorites_both(pair: &mut Pair, groups: &[Vec<NetAddr>], allow_ping: &[bool]) {
    unsafe { cpp_engine_favorites(5, std::ptr::null(), 0, 0) };
    pair.host.favorites = Favorites::new();
    for (g, ping) in groups.iter().zip(allow_ping) {
        let ca: Vec<CAddr> = g.iter().map(|a| (*a).into()).collect();
        unsafe {
            cpp_engine_favorites(0, ca.as_ptr(), ca.len() as c_int, 0);
            cpp_engine_favorites(2, ca.as_ptr(), ca.len() as c_int, *ping as c_int);
        }
        pair.host.favorites.add(g);
        pair.host.favorites.allow_ping(g, *ping);
    }
}

const SORT_FILTER_VARS: &[(&str, &[&str])] = &[
    ("br_filter_empty", &["0", "1"]),
    ("br_filter_full", &["0", "1"]),
    ("br_filter_spectators", &["0", "1"]),
    ("br_filter_friends", &["0", "1"]),
    ("br_filter_pw", &["0", "1"]),
    (
        "br_filter_gametype",
        &["", "DDrace", "ddracenetwork", "ctf", "Ä"],
    ),
    ("br_filter_gametype_strict", &["0", "1"]),
    ("br_filter_unfinished_map", &["0", "1"]),
    ("br_filter_country", &["0", "1"]),
    ("br_filter_country_index", &["-1", "276", "840"]),
    ("br_filter_connecting_players", &["0", "1"]),
    ("br_filter_login", &["0", "1"]),
    (
        "br_filter_serveraddress",
        &["", "10.1", "8303", "2001", "TW-0.7"],
    ),
    (
        "br_filter_string",
        &[
            "",
            "Novice",
            "novice;gores",
            "\"Gold Mine\"",
            "\"",
            "\"\"",
            " ; ",
            ";",
            "ünicode",
            "tee",
            "  DDNet  ;  Kobra  ",
        ],
    ),
    (
        "br_exclude_string",
        &["", "fng", "\"ctf5\";Block", "dm", ";;", "\"\""],
    ),
    ("br_filter_spectators", &["0", "1"]),
    ("cl_friends_ignore_clan", &["0", "1"]),
];

#[test]
fn server_browser_parity() {
    let _g = lock();
    unsafe { cpp_engine_cfg_reset() };
    let mut rng = Rng::new(42);
    let (doc, addrs) = gen_servers_json(&mut rng, 300);

    // storage + ddnet-info.json
    let dir = tmpdir("browser");
    let argv0 = format!("{dir}/DDNet");
    // temporary storage needs a data directory next to the binary
    std::fs::create_dir_all(format!("{dir}/data/mapres")).unwrap();
    let info = gen_ddnet_info(&mut rng, &addrs);
    std::fs::write(format!("{dir}/ddnet-info.json"), &info).unwrap();
    assert_eq!(
        unsafe { cpp_engine_storage_create(3, cs(&argv0).as_ptr(), cs(&dir).as_ptr()) },
        1
    );
    let storage = Storage::create_temp(&dir, &[&argv0]).unwrap();

    let mut p = Pair::new(1234);
    p.set_time(5_000_000_000_000);
    // friends of the browser
    for (n, c) in [
        ("nameless tee", ""),
        ("", "DDNet"),
        ("Mun", "Kog"),
        ("deen", ""),
    ] {
        unsafe { cpp_engine_browser_friend(cs(n).as_ptr(), cs(c).as_ptr()) };
        p.host.friends.add_friend(n, c, true);
    }
    add_favorites_both(
        &mut p,
        &[vec![addrs[3]], vec![addrs[10], addrs[11]], vec![addrs[50]]],
        &[false, true, false],
    );
    p.set_servers(&doc);
    p.compare("new", true);

    // load the community info
    unsafe { cpp_engine_browser_load_info() };
    p.b.load_ddnet_info(&storage, &p.host.config);
    p.compare("load info", true);
    p.op(0, TYPE_INTERNET, 1, None);
    p.compare("refresh internet", true);
    p.op(4, 1, 0, None);
    p.compare("cache update", false);

    // pings for half of the addresses
    for (i, a) in addrs.iter().enumerate() {
        if i % 2 == 0 {
            let ping = rng.below(400) as i32;
            p.op(3, ping, 0, Some(*a));
        }
    }
    p.op(2, 0, 0, None);
    p.compare("pings", true);

    // every sort column and order with many filter combinations
    let mut configs = 0;
    for sort in 0..8 {
        for order in 0..3 {
            p.cfg("br_sort", &sort.to_string());
            p.cfg("br_sort_order", &order.to_string());
            for k in 0..12 {
                if k > 0 {
                    let (name, values) =
                        SORT_FILTER_VARS[rng.below(SORT_FILTER_VARS.len() as u64) as usize];
                    let v = values[rng.below(values.len() as u64) as usize];
                    p.cfg(name, v);
                }
                p.op(1, 0, 0, None); // Update re-sorts on a changed sort hash
                p.op(2, 0, 0, None);
                p.compare(&format!("sort {sort} order {order} filter {k}"), k == 11);
                configs += 1;
            }
        }
    }
    // each filter variable alone
    for (name, values) in SORT_FILTER_VARS {
        for v in values.iter() {
            p.cfg(name, v);
            p.op(2, 0, 0, None);
            p.compare(&format!("{name}={v}"), false);
            configs += 1;
        }
        p.cfg(name, values[0]);
    }
    p.cfg("br_filter_string", "");
    p.cfg("br_exclude_string", "");
    p.cfg("br_filter_gametype", "");
    p.cfg("br_filter_serveraddress", "");

    // community filters
    let ids = ["ddnet", "kog", "fng", "none", "bad", "unknown"];
    let countries = ["GER", "USA", "CHN", "none", "RUS", "XXX"];
    let types = ["Novice", "Moderate", "Gores", "None", "Tutorial", "Zzz"];
    let mut filter_ops = 0;
    for _ in 0..300 {
        let list = rng.below(4) as i32;
        let action = [0, 1, 2, 3, 4, 5, 6][rng.below(7) as usize];
        let a = match list {
            0 | 1 => ids[rng.below(ids.len() as u64) as usize],
            2 => {
                if action == 2 || action == 3 {
                    ids[rng.below(ids.len() as u64) as usize]
                } else {
                    countries[rng.below(countries.len() as u64) as usize]
                }
            }
            _ => {
                if action == 2 || action == 3 {
                    ids[rng.below(ids.len() as u64) as usize]
                } else {
                    types[rng.below(types.len() as u64) as usize]
                }
            }
        };
        let bb = if list == 2 {
            countries[rng.below(6) as usize]
        } else {
            types[rng.below(6) as usize]
        };
        if (action == 2 || action == 3) && list < 2 {
            continue;
        }
        p.filter(list, action, a, bb);
        filter_ops += 1;
        if list == 0 && (action == 1 || action == 4) {
            // as remove_favorite_community does
            p.op(10, 0, 0, None);
        }
        if rng.below(5) == 0 {
            p.op(4, rng.below(2) as i32, 0, None);
        }
        if rng.below(4) == 0 {
            p.op(2, 0, 0, None);
            p.compare("community filter", false);
        }
        if rng.below(15) == 0 {
            let t = [
                TYPE_INTERNET,
                TYPE_FAVORITES,
                TYPE_FAVORITE_COMMUNITY_1,
                TYPE_FAVORITE_COMMUNITY_2,
                TYPE_FAVORITE_COMMUNITY_3,
            ][rng.below(5) as usize];
            let favs = p.b.favorite_communities().len() as i32;
            if t < TYPE_FAVORITE_COMMUNITY_1 || t - TYPE_FAVORITE_COMMUNITY_1 < favs {
                p.op(0, t, rng.below(2) as i32, None);
                p.op(4, 1, 0, None);
                p.compare(&format!("type {t}"), true);
            }
        }
    }
    p.op(10, 0, 0, None);
    p.compare("validate type", false);

    // favorites list with ping requests, request scheduling and timeouts
    p.op(0, TYPE_FAVORITES, 1, None);
    p.compare("favorites", true);
    p.cfg("br_max_requests", "2");
    p.op(0, TYPE_FAVORITES, 1, None);
    for step in 0..12 {
        p.set_time(p.host.now + 400_000_000);
        p.op(1, 0, 0, None);
        p.compare(&format!("favorite requests {step}"), false);
    }
    p.cfg("debug", "1");
    p.op(6, 0, 0, None); // leak ip address
    p.compare("leak ip", false);
    for step in 0..6 {
        p.set_time(p.host.now + 700_000_000);
        p.op(1, 0, 0, None);
        p.compare(&format!("leak requests {step}"), false);
    }
    p.cfg("debug", "0");
    // an IPv4-only client skips the IPv6 addresses
    p.set_net_type(NETTYPE_IPV4);
    p.op(0, TYPE_FAVORITES, 1, None);
    for step in 0..4 {
        p.set_time(p.host.now + 400_000_000);
        p.op(1, 0, 0, None);
        p.compare(&format!("ipv4 requests {step}"), false);
    }
    p.set_net_type(NETTYPE_IPV4 | NETTYPE_IPV6);

    // server info packets for the internet list
    p.cfg("br_max_requests", "100");
    p.op(0, TYPE_INTERNET, 1, None);
    let mut packets = 0;
    for k in 0..250 {
        let i = rng.below(p.b.num_servers() as u64) as usize;
        let from = p.b.entry(i).info.addresses[0];
        p.op(8, i as i32, rng.below(900_000_000) as i32, None);
        let token = p.op(11, 0, 0, Some(from)).parse::<i32>().unwrap();
        let ty = [
            SERVERINFO_VANILLA,
            SERVERINFO_EXTENDED,
            SERVERINFO_EXTENDED,
            SERVERINFO_EXTENDED_MORE,
        ][rng.below(4) as usize];
        let tok = match rng.below(5) {
            0 => token ^ 1,
            1 => token & 0xff,
            _ => {
                if ty == SERVERINFO_VANILLA {
                    token & 0xff
                } else {
                    token
                }
            }
        };
        let corrupt = if k % 3 == 0 { rng.below(8) } else { 0 };
        let n = rng.below(if ty == SERVERINFO_VANILLA { 17 } else { 70 }) as usize;
        let d = pack_info(&mut rng, ty, tok, n, corrupt);
        p.connless(&d, &from);
        packets += 1;
    }
    p.op(1, 0, 0, None);
    p.compare("after info packets", true);

    // LAN: broadcast, answers from new addresses (0.6 and 0.7)
    p.op(0, TYPE_LAN, 0, None);
    let bc = {
        let mut a = NETADDR_ZEROED;
        a.type_ = (NETTYPE_IPV4 | NETTYPE_IPV6) | NETTYPE_LINK_BROADCAST;
        a
    };
    let bc_token = p.op(11, 0, 0, Some(bc)).parse::<i32>().unwrap();
    for k in 0..60 {
        let mut from =
            net_addr_from_str(&format!("192.168.0.{}:{}", 1 + k % 9, 8303 + k % 3)).unwrap();
        if k % 4 == 0 {
            from.type_ |= NETTYPE_TW7;
        }
        let ty = if k % 2 == 0 {
            SERVERINFO_VANILLA
        } else {
            SERVERINFO_EXTENDED
        };
        let tok = if k % 7 == 0 {
            bc_token ^ 0x100
        } else if ty == SERVERINFO_VANILLA {
            bc_token & 0xff
        } else {
            bc_token
        };
        p.set_time(p.host.now + 1_000_000);
        let n = rng.below(10) as usize;
        let d = pack_info(&mut rng, ty, tok, n, 0);
        p.connless(&d, &from);
        packets += 1;
    }
    p.op(1, 0, 0, None);
    p.compare("lan", true);
    // the current server token and best URL handling
    for _ in 0..20 {
        let a = addrs[rng.below(addrs.len() as u64) as usize];
        p.op(7, 0, 0, Some(a));
    }
    p.http_state(
        false,
        false,
        Some("https://master2.ddnet.org/ddnet/15/servers.json"),
    );
    p.op(0, TYPE_INTERNET, 1, None);
    p.op(1, 0, 0, None);
    p.http_state(
        true,
        false,
        Some("https://master2.ddnet.org/ddnet/15/servers.json"),
    );
    p.op(0, TYPE_INTERNET, 0, None);
    p.op(1, 0, 0, None);
    p.http_state(false, true, None);
    p.op(1, 0, 0, None);
    p.compare("http state", true);

    println!(
        "server browser: {} state dumps identical ({configs} sort/filter configurations over 300 servers, {filter_ops} community filter operations, {packets} server info packets of which {} were accepted)",
        p.compared, p.accepted
    );
}

#[test]
fn ping_cache_roundtrip() {
    // characterization (the C++ side of the browser uses a fake ping cache)
    let dir = tmpdir("pingcache");
    std::fs::create_dir_all(format!("{dir}/data/mapres")).unwrap();
    let st = Storage::create_temp(&dir, &[&format!("{dir}/DDNet")]).unwrap();
    let printed = Rc::new(RefCell::new(Vec::<String>::new()));
    let pr = printed.clone();
    let mut cache = PingCache::new(
        &st,
        Box::new(move |sys, l| pr.borrow_mut().push(format!("{sys}: {l}"))),
    );
    let mut a = net_addr_from_str("1.2.3.4:8303").unwrap();
    cache.cache_ping(&a, 50);
    a.type_ |= NETTYPE_TW7;
    a.port = 1;
    assert_eq!(cache.get_ping(&[a]), 50);
    cache.cache_ping(&net_addr_from_str("[::1]:1").unwrap(), 20);
    drop(cache);
    let mut cache = PingCache::new(&st, Box::new(|_, _| {}));
    assert_eq!(cache.num_entries(), 0);
    cache.load();
    assert_eq!(cache.num_entries(), 2);
    assert_eq!(
        cache.get_ping(&[
            net_addr_from_str("1.2.3.4:1").unwrap(),
            net_addr_from_str("[::1]:5").unwrap()
        ]),
        20
    );
    assert!(printed.borrow().is_empty());
}
