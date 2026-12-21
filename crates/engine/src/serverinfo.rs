//! `CServerInfo` (`engine/serverbrowser.h`), `CServerInfo2` and `ParseCrc`
//! (`engine/shared/serverinfo.cpp`) and the master server packet headers
//! (`engine/shared/masterserver.{h,cpp}`).

use renet_console::{ColorHSLA, ColorRGBA};
use renet_net::addr::NetAddr;

use serde_json::Value;
use crate::strutil::{copy_trunc_str, find_nocase, has_cc};

pub const MAX_NAME_LENGTH: usize = 16;
pub const MAX_CLAN_LENGTH: usize = 12;
pub const MAX_SKIN_LENGTH: usize = 24;
/// `protocol7::MAX_SKIN_LENGTH`.
pub const MAX_SKIN_LENGTH7: usize = 24;
/// `protocol7::NUM_SKINPARTS`.
pub const NUM_SKINPARTS: usize = 6;
pub const SKINPART_BODY: usize = 0;
pub const SKINPART_MARKING: usize = 1;
pub const SKINPART_DECORATION: usize = 2;
pub const MAX_MAP_LENGTH: usize = 128;
pub const SERVER_FLAG_PASSWORD: i32 = 1 << 0;
pub const MAX_SERVER_ADDRESSES: usize = 16;
pub const SERVERINFO_MAX_CLIENTS: usize = 128;
pub const MAX_CLIENTS: usize = 128;
pub const VANILLA_MAX_CLIENTS: i32 = 16;
/// `NETADDR_MAXSTRSIZE`.
pub const NETADDR_MAXSTRSIZE: usize = renet_net::addr::NETADDR_MAXSTRSIZE;
/// Size of `CServerInfo::m_aAddress`.
pub const SERVERINFO_ADDRESS_SIZE: usize = MAX_SERVER_ADDRESSES * NETADDR_MAXSTRSIZE;

/// `CountryCode`.
pub mod country_code {
    pub const DEFAULT: i32 = -1;
    pub const MINIMUM: i32 = -1;
    pub const MAXIMUM: i32 = 999;
}

// --- masterserver.h ---
pub const SERVERBROWSE_SIZE: usize = 8;
pub const SERVERBROWSE_GETINFO: [u8; 8] = [255, 255, 255, 255, b'g', b'i', b'e', b'3'];
pub const SERVERBROWSE_INFO: [u8; 8] = [255, 255, 255, 255, b'i', b'n', b'f', b'3'];
pub const SERVERBROWSE_GETINFO_64_LEGACY: [u8; 8] = [255, 255, 255, 255, b'f', b's', b't', b'd'];
pub const SERVERBROWSE_INFO_64_LEGACY: [u8; 8] = [255, 255, 255, 255, b'd', b't', b's', b'f'];
pub const SERVERBROWSE_INFO_EXTENDED: [u8; 8] = [255, 255, 255, 255, b'i', b'e', b'x', b't'];
pub const SERVERBROWSE_INFO_EXTENDED_MORE: [u8; 8] = [255, 255, 255, 255, b'i', b'e', b'x', b'+'];
pub const SERVERBROWSE_CHALLENGE: [u8; 8] = [255, 255, 255, 255, b'c', b'h', b'a', b'l'];

pub const SERVERINFO_VANILLA: i32 = 0;
pub const SERVERINFO_64_LEGACY: i32 = 1;
pub const SERVERINFO_EXTENDED: i32 = 2;
pub const SERVERINFO_EXTENDED_MORE: i32 = 3;
pub const SERVERINFO_INGAME: i32 = 4;

/// `TRISTATE`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tristate {
    #[default]
    None,
    Some,
    All,
}

pub const LOC_UNKNOWN: i32 = 0;
pub const LOC_AFRICA: i32 = 1;
pub const LOC_ASIA: i32 = 2;
pub const LOC_AUSTRALIA: i32 = 3;
pub const LOC_EUROPE: i32 = 4;
pub const LOC_NORTH_AMERICA: i32 = 5;
pub const LOC_SOUTH_AMERICA: i32 = 6;
pub const LOC_CHINA: i32 = 7;
pub const NUM_LOCS: i32 = 8;

/// `CServerInfo::EClientScoreKind`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClientScoreKind {
    #[default]
    Unspecified,
    Points,
    Time,
    TimeBackcompat,
}

/// `CServerInfo::ERankState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RankState {
    #[default]
    Unavailable,
    Ranked,
    Unranked,
}

pub const MAX_COMMUNITY_ID_LENGTH: usize = 32;
pub const MAX_COMMUNITY_COUNTRY_LENGTH: usize = 32;
pub const MAX_COMMUNITY_TYPE_LENGTH: usize = 32;

/// `CServerInfo::CClient`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerInfoClient {
    pub name: String,
    pub clan: String,
    /// ISO 3166-1 numeric.
    pub country: i32,
    pub score: i32,
    pub player: bool,
    pub afk: bool,
    pub friend_state: i32,
    pub skin: String,
    pub custom_skin_colors: bool,
    pub custom_skin_color_body: i32,
    pub custom_skin_color_feet: i32,
    pub skin7: [String; NUM_SKINPARTS],
    pub use_custom_skin_color7: [bool; NUM_SKINPARTS],
    pub custom_skin_color7: [i32; NUM_SKINPARTS],
}

/// `CServerInfo`. `Default` is the zero-initialised `CServerInfo Info = {0}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerInfo {
    pub server_index: i32,
    pub type_: i32,
    pub received_packets: u64,
    pub num_addresses: i32,
    pub addresses: [NetAddr; MAX_SERVER_ADDRESSES],
    pub quick_search_hit: i32,
    pub friend_state: i32,
    pub friend_num: i32,
    pub max_clients: i32,
    pub num_clients: i32,
    pub max_players: i32,
    pub num_players: i32,
    pub flags: i32,
    pub client_score_kind: ClientScoreKind,
    pub favorite: Tristate,
    pub favorite_allow_ping: Tristate,
    pub community_id: String,
    pub community_country: String,
    pub community_type: String,
    pub location: i32,
    pub latency_is_estimated: bool,
    /// In ms.
    pub latency: i32,
    pub has_rank: RankState,
    pub game_type: String,
    pub gametype_color: ColorRGBA,
    pub name: String,
    pub map: String,
    pub map_crc: i32,
    pub map_size: i32,
    pub version: String,
    pub address: String,
    pub clients: Vec<ServerInfoClient>,
    pub num_filtered_players: i32,
    pub requires_login: bool,
}

impl ServerInfo {
    /// The used part of [`ServerInfo::addresses`].
    pub fn addrs(&self) -> &[NetAddr] {
        &self.addresses[..(self.num_addresses.max(0) as usize).min(MAX_SERVER_ADDRESSES)]
    }

    /// `CServerInfo::EstimateLatency`.
    pub fn estimate_latency(loc1: i32, loc2: i32) -> i32 {
        if loc1 == LOC_UNKNOWN || loc2 == LOC_UNKNOWN {
            999
        } else if loc1 != loc2 {
            199
        } else {
            99
        }
    }

    /// `CServerInfo::ParseLocation`: `None` on failure (the C++ then stores
    /// `LOC_UNKNOWN` and returns true).
    pub fn parse_location(s: &str) -> Option<i32> {
        if s.len() < 2 {
            return None;
        }
        const LOCATIONS: [&str; NUM_LOCS as usize] =
            ["an", "af", "as", "oc", "eu", "na", "sa", "as:cn"];
        (0..LOCATIONS.len())
            .rev()
            .find(|&i| s.starts_with(LOCATIONS[i]))
            .map(|i| i as i32)
    }

    /// `CServerInfo::GametypeColor`.
    pub fn gametype_color(gametype: &str) -> ColorRGBA {
        let g = gametype.as_bytes();
        let has = |n: &str| find_nocase(g, n.as_bytes()).is_some();
        let hsla = if ["DM", "TDM", "CTF", "LMS", "LTS"].contains(&gametype) {
            ColorHSLA::rgb(0.33, 1.0, 0.75)
        } else if has("catch") {
            ColorHSLA::rgb(0.17, 1.0, 0.75)
        } else if has("dm") || has("tdm") || has("ctf") || has("lms") || has("lts") {
            if g.first() == Some(&b'i') || g.first() == Some(&b'g') {
                ColorHSLA::rgb(0.0, 1.0, 0.75)
            } else {
                ColorHSLA::rgb(0.40, 1.0, 0.75)
            }
        } else if has("s-ddracex") {
            ColorHSLA::rgb(1.0, 1.0, 0.7)
        } else if has("f-ddrace") || has("freeze") {
            ColorHSLA::rgb(0.0, 1.0, 0.75)
        } else if has("fng") {
            ColorHSLA::rgb(0.83, 1.0, 0.75)
        } else if has("gores") {
            ColorHSLA::rgb(0.525, 1.0, 0.75)
        } else if has("BW") {
            ColorHSLA::rgb(0.05, 1.0, 0.75)
        } else if has("ddracenet") || has("ddnet") || has("0xf") {
            ColorHSLA::rgb(0.58, 1.0, 0.75)
        } else if has("ddrace") || has("mkrace") {
            ColorHSLA::rgb(0.75, 1.0, 0.75)
        } else if has("race") || has("fastcap") {
            ColorHSLA::rgb(0.46, 1.0, 0.75)
        } else {
            ColorHSLA::rgb(1.0, 1.0, 1.0)
        };
        hsla.to_rgba()
    }
}

/// `CServerInfo2::CClient`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerInfo2Client {
    pub name: String,
    pub clan: String,
    pub country: i32,
    pub score: i32,
    pub is_player: bool,
    pub is_afk: bool,
    pub skin: String,
    pub custom_skin_colors: bool,
    pub custom_skin_color_body: i32,
    pub custom_skin_color_feet: i32,
    pub skin7: [String; NUM_SKINPARTS],
    pub use_custom_skin_color7: [bool; NUM_SKINPARTS],
    pub custom_skin_color7: [i32; NUM_SKINPARTS],
}

/// `CServerInfo2`: the server info of the HTTP master server JSON.
/// `clients` holds at most `SERVERINFO_MAX_CLIENTS` entries; `num_clients`
/// counts all of them.
#[derive(Clone, Debug, Default)]
pub struct ServerInfo2 {
    pub clients: Vec<ServerInfo2Client>,
    pub max_clients: i32,
    pub num_clients: i32,
    pub max_players: i32,
    pub num_players: i32,
    pub client_score_kind: ClientScoreKind,
    pub passworded: bool,
    pub game_type: String,
    pub name: String,
    pub map_name: String,
    pub version: String,
    pub requires_login: bool,
}

const SKIN_PART_NAMES: [&str; NUM_SKINPARTS] =
    ["body", "marking", "decoration", "hands", "feet", "eyes"];

fn json_str(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
        .filter(|s| !has_cc(s.as_bytes()))
}

impl ServerInfo2 {
    /// `CServerInfo2::FromJson`: `None` on error (`true` upstream).
    pub fn from_json(json: &Value) -> Option<ServerInfo2> {
        let out = Self::from_json_raw(json)?;
        if out.validate() { None } else { Some(out) }
    }

    /// `CServerInfo2::Validate`: true on error.
    pub fn validate(&self) -> bool {
        self.max_clients < self.max_players
            || self.num_clients < self.num_players
            || self.max_clients < self.num_clients
            || self.max_players < self.num_players
    }

    /// `CServerInfo2::FromJsonRaw`.
    pub fn from_json_raw(server_info: &Value) -> Option<ServerInfo2> {
        let mut out = ServerInfo2::default();
        let max_clients = server_info.get("max_clients").and_then(Value::as_i64)?;
        let max_players = server_info.get("max_players").and_then(Value::as_i64)?;
        let passworded = server_info.get("passworded").and_then(Value::as_bool)?;
        let client_score_kind = match server_info.get("client_score_kind") {
            None => None,
            Some(v) => Some(v.as_str()?),
        };
        let game_type = json_str(server_info.get("game_type"))?;
        let name = json_str(server_info.get("name"))?;
        let map_name = json_str(server_info.get("map").and_then(|m| m.get("name")))?;
        let version = json_str(server_info.get("version"))?;
        let clients = server_info.get("clients").and_then(Value::as_array)?;

        out.max_clients = max_clients as i32;
        out.max_players = max_players as i32;
        out.client_score_kind = ClientScoreKind::Unspecified;
        if let Some(kind) = client_score_kind {
            if kind.starts_with("points") {
                out.client_score_kind = ClientScoreKind::Points;
            } else if kind.starts_with("time") {
                out.client_score_kind = ClientScoreKind::Time;
            }
        }
        out.requires_login = server_info
            .get("requires_login")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        out.passworded = passworded;
        out.game_type = copy_trunc_str(game_type, 16);
        out.name = copy_trunc_str(name, 64);
        out.map_name = copy_trunc_str(map_name, MAX_MAP_LENGTH);
        out.version = copy_trunc_str(version, 32);

        out.num_clients = 0;
        out.num_players = 0;
        for (i, client) in clients.iter().enumerate() {
            let client_name = json_str(client.get("name"))?;
            let clan = json_str(client.get("clan"))?;
            let country = client.get("country").and_then(Value::as_i64)?;
            let score = client.get("score").and_then(Value::as_i64)?;
            let is_player = client.get("is_player").and_then(Value::as_bool)?;
            if i < SERVERINFO_MAX_CLIENTS {
                let mut c = ServerInfo2Client {
                    name: copy_trunc_str(client_name, MAX_NAME_LENGTH),
                    clan: copy_trunc_str(clan, MAX_CLAN_LENGTH),
                    country: country as i32,
                    ..Default::default()
                };
                if !(country_code::MINIMUM..=country_code::MAXIMUM).contains(&c.country) {
                    c.country = country_code::DEFAULT;
                }
                c.score = score as i32;
                c.is_player = is_player;
                c.is_afk = client
                    .get("afk")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);

                let mut has_skin = false;
                if let Some(skin) = client.get("skin").filter(|s| s.is_object()) {
                    if let Some(skin_name) = json_str(skin.get("name")) {
                        has_skin = true;
                        c.skin = copy_trunc_str(skin_name, MAX_SKIN_LENGTH);
                        if c.skin.is_empty() {
                            c.skin = "default".to_string();
                        }
                        if let (Some(body), Some(feet)) = (
                            skin.get("color_body").and_then(Value::as_i64),
                            skin.get("color_feet").and_then(Value::as_i64),
                        ) {
                            c.custom_skin_colors = true;
                            c.custom_skin_color_body = body as i32;
                            c.custom_skin_color_feet = feet as i32;
                        } else {
                            c.custom_skin_colors = false;
                        }
                    } else if skin
                        .get(SKIN_PART_NAMES[SKINPART_BODY])
                        .is_some_and(Value::is_object)
                    {
                        #[allow(clippy::needless_range_loop)]
                        for part in 0..NUM_SKINPARTS {
                            if let Some(part_obj) = skin.get(SKIN_PART_NAMES[part]).filter(|p| p.is_object()) {
                                if let Some(part_name) = json_str(part_obj.get("name")) {
                                    has_skin = true;
                                    c.skin7[part] = copy_trunc_str(part_name, MAX_SKIN_LENGTH7);
                                    if c.skin7[part].is_empty()
                                        && part != SKINPART_MARKING
                                        && part != SKINPART_DECORATION
                                    {
                                        c.skin7[part] = "standard".to_string();
                                    }
                                } else {
                                    has_skin = false;
                                }
                                if let Some(part_color) =
                                    part_obj.get("color").and_then(Value::as_i64)
                                {
                                    c.use_custom_skin_color7[part] = true;
                                    c.custom_skin_color7[part] = part_color as i32;
                                } else {
                                    c.use_custom_skin_color7[part] = false;
                                }
                            } else {
                                has_skin = false;
                            }
                        }
                    }
                }
                if !has_skin {
                    c.skin.clear();
                    c.skin7[SKINPART_BODY].clear();
                }
                out.clients.push(c);
            }
            out.num_clients += 1;
            if is_player {
                out.num_players += 1;
            }
        }
        Some(out)
    }

    /// `operator CServerInfo`.
    pub fn to_server_info(&self) -> ServerInfo {
        let mut r = ServerInfo {
            max_clients: self.max_clients,
            num_clients: self.num_clients,
            max_players: self.max_players,
            num_players: self.num_players,
            client_score_kind: self.client_score_kind,
            requires_login: self.requires_login,
            flags: if self.passworded {
                SERVER_FLAG_PASSWORD
            } else {
                0
            },
            game_type: self.game_type.clone(),
            name: self.name.clone(),
            map: self.map_name.clone(),
            version: self.version.clone(),
            ..Default::default()
        };
        let n = (self.num_clients.max(0) as usize)
            .min(SERVERINFO_MAX_CLIENTS)
            .min(self.clients.len());
        r.clients = self.clients[..n]
            .iter()
            .map(|c| ServerInfoClient {
                name: c.name.clone(),
                clan: c.clan.clone(),
                country: c.country,
                score: c.score,
                player: c.is_player,
                afk: c.is_afk,
                friend_state: 0,
                skin: c.skin.clone(),
                custom_skin_colors: c.custom_skin_colors,
                custom_skin_color_body: c.custom_skin_color_body,
                custom_skin_color_feet: c.custom_skin_color_feet,
                skin7: c.skin7.clone(),
                use_custom_skin_color7: c.use_custom_skin_color7,
                custom_skin_color7: c.custom_skin_color7,
            })
            .collect();
        r.latency = -1;
        r
    }
}

impl PartialEq for ServerInfo2 {
    /// `CServerInfo2::operator==` (compares the scalar fields and each
    /// client's name, clan, country, score, player and afk flags).
    fn eq(&self, other: &Self) -> bool {
        if self.max_clients != other.max_clients
            || self.num_clients != other.num_clients
            || self.max_players != other.max_players
            || self.num_players != other.num_players
            || self.client_score_kind != other.client_score_kind
            || self.passworded != other.passworded
            || self.game_type != other.game_type
            || self.name != other.name
            || self.map_name != other.map_name
            || self.version != other.version
            || self.requires_login != other.requires_login
        {
            return false;
        }
        let n = (self.num_clients.max(0) as usize).min(SERVERINFO_MAX_CLIENTS);
        let empty = ServerInfo2Client::default();
        for i in 0..n {
            let a = self.clients.get(i).unwrap_or(&empty);
            let b = other.clients.get(i).unwrap_or(&empty);
            if a.name != b.name
                || a.clan != b.clan
                || a.country != b.country
                || a.score != b.score
                || a.is_player != b.is_player
                || a.is_afk != b.is_afk
            {
                return false;
            }
        }
        true
    }
}

/// `ParseCrc`: exactly eight hex digits; `None` on failure.
pub fn parse_crc(s: &str) -> Option<u32> {
    if s.len() != 8 || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}
