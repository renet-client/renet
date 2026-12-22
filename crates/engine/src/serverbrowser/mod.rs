//! `engine/serverbrowser.h` + `engine/client/serverbrowser.{h,cpp}`
//! (`CServerBrowser`, `CCommunityCache`): the server list (internet,
//! favorites, favorite communities, LAN), info requests, filtering,
//! sorting, communities from `ddnet-info.json`, plus the connectionless
//! server info packets the client feeds it (`connless`).
//!
//! What the C++ takes from the kernel and `g_Config` comes in through
//! [`BrowserHost`] (config, network client, friends, favorites, console
//! output, clock).

pub mod community;
pub mod connless;
pub mod http;
pub mod ping_cache;
pub mod sort;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use renet_console::config::SharedConfigManager;
use renet_console::{CFGFLAG_CLIENT, Config, Console, OUTPUT_LEVEL_DEBUG, OUTPUT_LEVEL_STANDARD};
use renet_net::addr::{
    NETADDR_ZEROED, NETTYPE_IPV4, NETTYPE_IPV6, NETTYPE_LINK_BROADCAST, NETTYPE_TW7,
    NETTYPE_WEBSOCKET_IPV4, NETTYPE_WEBSOCKET_IPV6, NetAddr, net_addr_comp, net_addr_from_str,
    net_addr_str, net_addr_url_str,
};
use renet_net::network::{NETSENDFLAG_CONNLESS, NETSENDFLAG_EXTENDED, NetChunk};
use renet_net::random::RandomSource;
use renet_net::time::time_freq;
use renet_shared::packer::Packer;
use sha2::{Digest, Sha256};

pub use community::*;
pub use http::{ServerBrowserHttp, ServerListSource};
pub use ping_cache::PingCache;

use serde_json::Value;

use crate::favorites::Favorites;
use crate::friends::FRIEND_NO;
use crate::parse_json;
use crate::serverinfo::*;
use crate::storage::{Storage, TYPE_SAVE};
use crate::strutil::{
    copy_trunc_str, find_nocase, has_cc, next_token, quickhash, str_comp_nocase, utf8_find_nocase,
    utf8_skip_whitespaces, utf8_trim_right,
};

pub const DDNET_INFO_FILE: &str = "ddnet-info.json";
pub const DDNET_INFO_URL: &str = "https://info.ddnet.org/info";

pub const SORT_NAME: i32 = 0;
pub const SORT_PING: i32 = 1;
pub const SORT_MAP: i32 = 2;
pub const SORT_GAMETYPE: i32 = 3;
pub const SORT_NUMPLAYERS: i32 = 4;
pub const SORT_NUMFRIENDS: i32 = 5;
pub const SORT_FAVORITES: i32 = 6;

pub const QUICK_SERVERNAME: i32 = 1;
pub const QUICK_PLAYER: i32 = 2;
pub const QUICK_MAPNAME: i32 = 4;

pub const TYPE_INTERNET: i32 = 0;
pub const TYPE_LAN: i32 = 1;
pub const TYPE_FAVORITES: i32 = 2;
pub const TYPE_FAVORITE_COMMUNITY_1: i32 = 3;
pub const TYPE_FAVORITE_COMMUNITY_2: i32 = 4;
pub const TYPE_FAVORITE_COMMUNITY_3: i32 = 5;
pub const TYPE_FAVORITE_COMMUNITY_4: i32 = 6;
pub const TYPE_FAVORITE_COMMUNITY_5: i32 = 7;
pub const NUM_TYPES: i32 = 8;

pub const LAN_PORT_BEGIN: u16 = 8303;
pub const LAN_PORT_END: u16 = 8310;

pub const SEARCH_EXCLUDE_TOKEN: u8 = b';';

/// What the server browser needs from the client.
pub trait BrowserHost {
    /// `g_Config`.
    fn config(&self) -> &Config;
    fn config_mut(&mut self) -> &mut Config;
    /// `time_get()`.
    fn time_get(&self) -> i64 {
        renet_net::time::time_get()
    }
    /// `m_pNetClient->NetType()`.
    fn net_type(&self) -> u32;
    /// `m_pNetClient->Send(&Packet)` (connectionless).
    fn send(&mut self, chunk: &NetChunk);
    /// `IFavorites`.
    fn favorites(&self) -> &Favorites;
    /// `IFriends::GetFriendState` (with `cl_friends_ignore_clan` applied).
    fn friend_state(&self, name: &str, clan: &str) -> i32;
    /// `IConsole::Print`.
    fn print(&mut self, level: i32, system: &str, line: &str);
}

/// `IServerBrowser::CServerEntry` (the request list links are indices).
#[derive(Clone, Debug, Default)]
pub struct ServerEntry {
    pub request_time: i64,
    pub request_ignore_info: bool,
    pub got_info: bool,
    pub info: ServerInfo,
    prev_req: Option<usize>,
    next_req: Option<usize>,
}

/// `CCommunityCache`. The selected communities are kept as indices into
/// [`ServerBrowser::communities`] like the C++ keeps pointers into the
/// vector, so they follow the slots when `Filter` re-sorts the communities.
#[derive(Clone, Debug)]
pub struct CommunityCache {
    info_sha256: Option<[u8; 32]>,
    last_type: i32,
    selected_hash: u32,
    selected: Vec<usize>,
    selectable_countries: Vec<(usize, usize)>,
    selectable_types: Vec<(usize, usize)>,
    any_ranks_available: bool,
    countries_types_filter_available: bool,
    /// `None` = `COMMUNITY_ALL`, else the favorite community's slot.
    filter_key: Option<usize>,
}

impl Default for CommunityCache {
    fn default() -> Self {
        CommunityCache {
            info_sha256: None,
            last_type: NUM_TYPES,
            selected_hash: 0,
            selected: Vec::new(),
            selectable_countries: Vec::new(),
            selectable_types: Vec::new(),
            any_ranks_available: false,
            countries_types_filter_available: false,
            filter_key: None,
        }
    }
}

impl CommunityCache {
    pub fn any_ranks_available(&self) -> bool {
        self.any_ranks_available
    }
    pub fn countries_types_filter_available(&self) -> bool {
        self.countries_types_filter_available
    }
}

/// `CServerBrowser`.
pub struct ServerBrowser {
    net_version: String,
    refreshing_http: bool,
    http: Option<Box<dyn ServerListSource>>,
    ping_cache: PingCache,
    http_prev_best_url: Option<String>,
    random: Arc<dyn RandomSource>,

    entries: Vec<ServerEntry>,
    sorted: Vec<usize>,
    by_addr: HashMap<NetAddr, usize>,

    communities: Vec<Community>,
    community_servers_by_addr: HashMap<NetAddr, CommunityServer>,
    own_location: i32,

    cache: CommunityCache,
    favorite_communities_filter: FavoriteCommunityFilterList,
    communities_filter: ExcludedCommunityFilterList,
    countries_filter: ExcludedNameFilterList,
    types_filter: ExcludedNameFilterList,

    ddnet_info: Option<Value>,
    ddnet_info_sha256: Option<[u8; 32]>,

    first_req: Option<usize>,
    last_req: Option<usize>,
    num_requests: i32,
    need_resort: bool,
    sorthash: i32,
    current_max_requests: i32,
    num_sorted_players: i32,
    serverlist_type: i32,
    broadcast_time: i64,
    token_seed: [u8; 16],
}

impl std::fmt::Debug for ServerBrowser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerBrowser")
            .field("servers", &self.entries.len())
            .field("type", &self.serverlist_type)
            .finish()
    }
}

fn community_address_key(addr: &NetAddr) -> NetAddr {
    let mut a = *addr;
    a.type_ &= !NETTYPE_TW7;
    a
}

/// `ServerBrowserFormatAddresses`.
fn format_addresses(addrs: &[NetAddr]) -> String {
    let mut out = String::new();
    for (i, a) in addrs.iter().enumerate() {
        if i != 0 {
            out.push(',');
        }
        out.push_str(&net_addr_url_str(a, true));
    }
    copy_trunc_str(&out, SERVERINFO_ADDRESS_SIZE)
}

/// The bytes of a `NETADDR` (24 bytes, the 2 padding bytes zero).
fn netaddr_bytes(a: &NetAddr) -> [u8; 24] {
    let mut b = [0u8; 24];
    b[..4].copy_from_slice(&a.type_.to_ne_bytes());
    b[4..20].copy_from_slice(&a.ip);
    b[20..22].copy_from_slice(&a.port.to_ne_bytes());
    b
}

fn valid_identifier(id: &str, max_length: usize) -> bool {
    !id.is_empty()
        && id.len() < max_length
        && !id.bytes().any(|c| c == b'"' || c == b'/' || c == b'\\')
}

/// `ValidateIdentifier`: prints `<context> '<id>' is not valid` on failure.
fn validate_identifier(console: &Console, id: &str, max_length: usize, context: &str) -> bool {
    if !valid_identifier(id, max_length) {
        console.print(
            OUTPUT_LEVEL_STANDARD,
            "serverbrowser",
            &format!("{context} '{id}' is not valid"),
            renet_console::CONSOLE_DEFAULT_COLOR,
        );
        return false;
    }
    true
}

fn sha256_from_str(s: &str) -> Option<[u8; 32]> {
    let b = s.as_bytes();
    if b.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        let hi = (b[2 * i] as char).to_digit(16)?;
        let lo = (b[2 * i + 1] as char).to_digit(16)?;
        *o = (hi * 16 + lo) as u8;
    }
    Some(out)
}

/// The players-before-others score order of `SetInfo` (`CPlayerScoreNameLess`).
fn player_score_name_less(
    kind: ClientScoreKind,
    c0: &ServerInfoClient,
    c1: &ServerInfoClient,
) -> bool {
    if c0.player && !c1.player {
        return true;
    }
    if !c0.player && c1.player {
        return false;
    }
    let (s0, s1) = (c0.score, c1.score);
    if kind == ClientScoreKind::Time || kind == ClientScoreKind::TimeBackcompat {
        if s0 < 0 && s1 >= 0 {
            return false;
        }
        if s0 >= 0 && s1 < 0 {
            return true;
        }
    }
    if s0 != s1 {
        return if kind == ClientScoreKind::Time {
            s0 < s1
        } else {
            s0 > s1
        };
    }
    str_comp_nocase(c0.name.as_bytes(), c1.name.as_bytes()) < 0
}

/// A filter token: exact match for `"..."`.
enum Matcher<'a> {
    Part(&'a [u8]),
    Exactly(&'a [u8]),
}

impl Matcher<'_> {
    fn matches(&self, s: &str) -> bool {
        match self {
            Matcher::Part(n) => utf8_find_nocase(s.as_bytes(), n).is_some(),
            Matcher::Exactly(n) => s.as_bytes() == *n,
        }
    }
}

/// Splits a `br_filter_string`/`br_exclude_string` into trimmed tokens.
fn filter_tokens(s: &str, buffer_size: usize) -> Vec<Vec<u8>> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some((tok, next)) = next_token(b, pos, SEARCH_EXCLUDE_TOKEN, buffer_size) {
        pos = next;
        let start = utf8_skip_whitespaces(&tok);
        let trimmed = &tok[start..];
        let end = utf8_trim_right(trimmed);
        out.push(trimmed[..end].to_vec());
    }
    out
}

fn matcher(tok: &[u8]) -> Matcher<'_> {
    let len = tok.len();
    if tok[0] == b'"' && tok[len - 1] == b'"' {
        Matcher::Exactly(if len == 1 { &[] } else { &tok[1..len - 1] })
    } else {
        Matcher::Part(tok)
    }
}

impl ServerBrowser {
    /// `CServerBrowser()`: an empty list; `random` is `secure_random_fill`.
    pub fn new(random: Arc<dyn RandomSource>) -> Self {
        let mut token_seed = [0u8; 16];
        random.fill(&mut token_seed);
        ServerBrowser {
            net_version: String::new(),
            refreshing_http: false,
            http: None,
            ping_cache: PingCache::in_memory(Box::new(|_, _| {})),
            http_prev_best_url: None,
            random,
            entries: Vec::new(),
            sorted: Vec::new(),
            by_addr: HashMap::new(),
            communities: Vec::new(),
            community_servers_by_addr: HashMap::new(),
            own_location: LOC_UNKNOWN,
            cache: CommunityCache::default(),
            favorite_communities_filter: FavoriteCommunityFilterList::default(),
            communities_filter: ExcludedCommunityFilterList::default(),
            countries_filter: ExcludedNameFilterList::countries(),
            types_filter: ExcludedNameFilterList::types(),
            ddnet_info: None,
            ddnet_info_sha256: None,
            first_req: None,
            last_req: None,
            num_requests: 0,
            need_resort: false,
            sorthash: 0,
            current_max_requests: 100,
            num_sorted_players: 0,
            serverlist_type: 0,
            broadcast_time: 0,
            token_seed,
        }
    }

    /// `SetBaseInfo` (without the console commands, see
    /// [`ServerBrowser::register_commands`]): the network version string and
    /// the ping cache.
    pub fn set_base_info(&mut self, net_version: &str, ping_cache: PingCache) {
        self.net_version = copy_trunc_str(net_version, 128);
        self.ping_cache = ping_cache;
    }

    /// `OnInit`: the HTTP server list source (normally a
    /// [`ServerBrowserHttp`]).
    pub fn on_init(&mut self, source: Box<dyn ServerListSource>) {
        self.http = Some(source);
    }

    fn http(&self) -> &dyn ServerListSource {
        self.http
            .as_deref()
            .expect("server browser not initialised (OnInit)")
    }

    fn http_mut(&mut self) -> &mut dyn ServerListSource {
        self.http
            .as_deref_mut()
            .expect("server browser not initialised (OnInit)")
    }

    /// `Shutdown`.
    pub fn shutdown(&mut self) {
        self.http_mut().shutdown();
    }

    /// `RegisterCommands`: the community filter commands, the IP leak
    /// command and the config save callback.
    pub fn register_commands(
        this: &Rc<RefCell<ServerBrowser>>,
        console: &mut Console,
        config: &SharedConfigManager,
    ) {
        let me = this.clone();
        config.borrow_mut().register_callback(Rc::new(move |_c, w| {
            for line in me.borrow().filter_save_lines() {
                w.write_line(&line);
            }
        }));
        type Op = fn(&mut ServerBrowser, &str, &str);
        let reg = |console: &mut Console,
                   name: &str,
                   params: &str,
                   two: bool,
                   second_ctx: &'static str,
                   second_max: usize,
                   op: Op,
                   help: &str| {
            let me = this.clone();
            console.register(
                name,
                params,
                CFGFLAG_CLIENT,
                Rc::new(move |c, r| {
                    let id = r.get_string(0).to_string();
                    if !validate_identifier(c, &id, MAX_COMMUNITY_ID_LENGTH, "Community ID") {
                        return;
                    }
                    let second = if two {
                        r.get_string(1).to_string()
                    } else {
                        String::new()
                    };
                    if two && !validate_identifier(c, &second, second_max, second_ctx) {
                        return;
                    }
                    op(&mut me.borrow_mut(), &id, &second);
                }),
                help,
            );
        };
        reg(
            console,
            "add_favorite_community",
            "s[community_id]",
            false,
            "",
            0,
            |b, id, _| b.favorite_communities_filter.add(id),
            "Add a community as a favorite",
        );
        reg(
            console,
            "remove_favorite_community",
            "s[community_id]",
            false,
            "",
            0,
            |b, id, _| b.favorite_communities_filter.remove(id),
            "Remove a community from the favorites",
        );
        reg(
            console,
            "add_excluded_community",
            "s[community_id]",
            false,
            "",
            0,
            |b, id, _| b.communities_filter.add(id),
            "Add a community to the exclusion filter",
        );
        reg(
            console,
            "remove_excluded_community",
            "s[community_id]",
            false,
            "",
            0,
            |b, id, _| b.communities_filter.remove(id),
            "Remove a community from the exclusion filter",
        );
        reg(
            console,
            "add_excluded_country",
            "s[community_id] s[country_code]",
            true,
            "Country name",
            MAX_COMMUNITY_COUNTRY_LENGTH,
            |b, id, n| b.countries_filter.add_for(id, n),
            "Add a country to the exclusion filter for a specific community (ISO 3166-1 numeric)",
        );
        reg(
            console,
            "remove_excluded_country",
            "s[community_id] s[country_code]",
            true,
            "Country name",
            MAX_COMMUNITY_COUNTRY_LENGTH,
            |b, id, n| b.countries_filter.remove_for(id, n),
            "Remove a country from the exclusion filter for a specific community (ISO 3166-1 numeric)",
        );
        reg(
            console,
            "add_excluded_type",
            "s[community_id] s[type]",
            true,
            "Type name",
            MAX_COMMUNITY_TYPE_LENGTH,
            |b, id, n| b.types_filter.add_for(id, n),
            "Add a type to the exclusion filter for a specific community",
        );
        reg(
            console,
            "remove_excluded_type",
            "s[community_id] s[type]",
            true,
            "Type name",
            MAX_COMMUNITY_TYPE_LENGTH,
            |b, id, n| b.types_filter.remove_for(id, n),
            "Remove a type from the exclusion filter for a specific community",
        );
        let me = this.clone();
        console.register(
            "leak_ip_address_to_all_servers",
            "",
            CFGFLAG_CLIENT,
            Rc::new(move |_c, _r| me.borrow_mut().leak_ip_address()),
            "Leaks your IP address to all servers by pinging each of them, also acquiring the latency in the process",
        );
    }

    /// The lines of `ConfigSaveCallback`.
    pub fn filter_save_lines(&self) -> Vec<String> {
        let mut lines = self.favorite_communities_filter.save_lines();
        lines.extend(self.communities_filter.save_lines());
        lines.extend(self.countries_filter.save_lines());
        lines.extend(self.types_filter.save_lines());
        lines
    }

    /// `Con_LeakIpAddress`: queues one ping request per IP address.
    pub fn leak_ip_address(&mut self) {
        let key = |e: &ServerEntry| {
            let mut a = e.info.addresses[0];
            a.port = 0;
            a
        };
        let mut sorted: Vec<usize> = (0..self.entries.len()).collect();
        {
            let entries = &self.entries;
            sort::sort(&mut sorted, &mut |&i, &j| {
                net_addr_comp(&key(&entries[i]), &key(&entries[j])) < 0
            });
        }
        let mut addr = NETADDR_ZEROED;
        let mut start: Option<usize> = None;
        for i in 0..=sorted.len() {
            let next = if i < sorted.len() {
                key(&self.entries[sorted[i]])
            } else {
                NETADDR_ZEROED
            };
            let new = start.is_none() || i == sorted.len() || net_addr_comp(&addr, &next) != 0;
            if let Some(s) = start
                && new
            {
                let chosen = s + http::secure_rand_below(&*self.random, (i - s) as i32) as usize;
                let idx = sorted[chosen];
                self.entries[idx].request_ignore_info = true;
                self.queue_request(idx);
                log::info!(target: "serverbrowser", "queuing ping request for {}", net_addr_str(&self.entries[idx].info.addresses[0], true));
            }
            if i < sorted.len() && new {
                start = Some(i);
                addr = next;
            }
        }
    }

    /// `Players`.
    pub fn players(cfg: &Config, info: &ServerInfo) -> i32 {
        if cfg.br_filter_spectators != 0 {
            info.num_players
        } else {
            info.num_clients
        }
    }

    /// `Max`.
    pub fn max(cfg: &Config, info: &ServerInfo) -> i32 {
        if cfg.br_filter_spectators != 0 {
            info.max_players
        } else {
            info.max_clients
        }
    }

    pub fn num_servers(&self) -> usize {
        self.entries.len()
    }

    /// `Get`.
    pub fn get(&self, index: usize) -> Option<&ServerInfo> {
        self.entries.get(index).map(|e| &e.info)
    }

    /// The entry behind `Get`/`Find`.
    pub fn entry(&self, index: usize) -> &ServerEntry {
        &self.entries[index]
    }

    /// Mutable access to an entry (`CServerEntry *` of `Find`).
    pub fn entry_mut(&mut self, index: usize) -> &mut ServerEntry {
        &mut self.entries[index]
    }

    /// The request list (`m_pFirstReqServer` .. `m_pNextReq`) as indices.
    pub fn request_list(&self) -> Vec<usize> {
        let mut out = Vec::new();
        let mut e = self.first_req;
        while let Some(i) = e {
            out.push(i);
            e = self.entries[i].next_req;
        }
        out
    }

    /// `m_NumRequests`, `m_CurrentMaxRequests`.
    pub fn request_counts(&self) -> (i32, i32) {
        (self.num_requests, self.current_max_requests)
    }

    pub fn num_sorted_servers(&self) -> usize {
        self.sorted.len()
    }

    pub fn num_sorted_players(&self) -> i32 {
        self.num_sorted_players
    }

    /// `SortedGet`.
    pub fn sorted_get(&self, index: usize) -> Option<&ServerInfo> {
        self.sorted.get(index).map(|&i| &self.entries[i].info)
    }

    /// The sorted list as server indices.
    pub fn sorted_indices(&self) -> &[usize] {
        &self.sorted
    }

    /// `RequestResort`.
    pub fn request_resort(&mut self) {
        self.need_resort = true;
    }

    /// `GetCurrentType`.
    pub fn get_current_type(&self) -> i32 {
        self.serverlist_type
    }

    /// `GenerateToken`: the 24-bit request token for an address.
    pub fn generate_token(&self, addr: &NetAddr) -> i32 {
        let mut sha = Sha256::new();
        sha.update(self.token_seed);
        sha.update(netaddr_bytes(addr));
        let d = sha.finalize();
        ((d[0] as i32) << 16) | ((d[1] as i32) << 8) | d[2] as i32
    }

    fn basic_token(token: i32) -> i32 {
        token & 0xff
    }

    fn extra_token(token: i32) -> i32 {
        token >> 8
    }

    // ---------------------------------------------------------- sorting

    fn sort_hash(cfg: &Config) -> i32 {
        let mut i = cfg.br_sort & 0xff;
        i |= cfg.br_filter_empty << 4;
        i |= cfg.br_filter_full << 5;
        i |= cfg.br_filter_spectators << 6;
        i |= cfg.br_filter_friends << 7;
        i |= cfg.br_filter_pw << 8;
        i |= cfg.br_sort_order << 9;
        i |= cfg.br_filter_gametype_strict << 12;
        i |= cfg.br_filter_unfinished_map << 13;
        i |= cfg.br_filter_country << 14;
        i |= cfg.br_filter_connecting_players << 15;
        i |= cfg.br_filter_login << 16;
        i
    }

    fn country_view(&self) -> (String, Vec<String>) {
        self.filter_view(true)
    }

    fn type_view(&self) -> (String, Vec<String>) {
        self.filter_view(false)
    }

    fn filter_view(&self, countries: bool) -> (String, Vec<String>) {
        let key = match self.cache.filter_key {
            None => COMMUNITY_ALL.to_string(),
            Some(i) => self
                .communities
                .get(i)
                .map(|c| c.id.clone())
                .unwrap_or_default(),
        };
        let list = if countries {
            &self.cache.selectable_countries
        } else {
            &self.cache.selectable_types
        };
        let names = list
            .iter()
            .filter_map(|&(c, k)| {
                let com = self.communities.get(c)?;
                if countries {
                    com.countries.get(k).map(|x| x.name.clone())
                } else {
                    com.types.get(k).map(|x| x.name.clone())
                }
            })
            .collect();
        (key, names)
    }

    /// `Filter`.
    // the else-if chain mirrors CServerBrowser::Filter, branches included
    #[allow(clippy::if_same_then_else)]
    fn filter(&mut self, host: &dyn BrowserHost) {
        let cfg = host.config();
        self.num_sorted_players = 0;
        self.sorted.clear();
        for c in &mut self.communities {
            c.num_players = 0;
        }
        let (ckey, cnames) = self.country_view();
        let (tkey, tnames) = self.type_view();
        let cview = FilterKeyView {
            key: &ckey,
            selectable: &cnames,
        };
        let tview = FilterKeyView {
            key: &tkey,
            selectable: &tnames,
        };
        let filter_tokens_list = filter_tokens(&cfg.br_filter_string, 128);
        let exclude_tokens_list = filter_tokens(&cfg.br_exclude_string, 128);

        for index in 0..self.entries.len() {
            let mut filtered = false;
            {
                let info = &mut self.entries[index].info;
                if cfg.br_filter_empty != 0 && info.num_filtered_players == 0 {
                    filtered = true;
                } else if cfg.br_filter_full != 0
                    && Self::players(cfg, info) == Self::max(cfg, info)
                {
                    filtered = true;
                } else if cfg.br_filter_pw != 0 && info.flags & SERVER_FLAG_PASSWORD != 0 {
                    filtered = true;
                } else if !cfg.br_filter_serveraddress.is_empty()
                    && find_nocase(
                        info.address.as_bytes(),
                        cfg.br_filter_serveraddress.as_bytes(),
                    )
                    .is_none()
                {
                    filtered = true;
                } else if cfg.br_filter_gametype_strict != 0
                    && !cfg.br_filter_gametype.is_empty()
                    && str_comp_nocase(info.game_type.as_bytes(), cfg.br_filter_gametype.as_bytes())
                        != 0
                {
                    filtered = true;
                } else if cfg.br_filter_gametype_strict == 0
                    && !cfg.br_filter_gametype.is_empty()
                    && utf8_find_nocase(
                        info.game_type.as_bytes(),
                        cfg.br_filter_gametype.as_bytes(),
                    )
                    .is_none()
                {
                    filtered = true;
                } else if cfg.br_filter_unfinished_map != 0 && info.has_rank == RankState::Ranked {
                    filtered = true;
                } else if cfg.br_filter_login != 0 && info.requires_login {
                    filtered = true;
                } else {
                    if !self.communities.is_empty() {
                        let t = self.serverlist_type;
                        if t == TYPE_INTERNET || t == TYPE_FAVORITES {
                            filtered = self.communities_filter.filtered(&info.community_id);
                        }
                        if t == TYPE_INTERNET
                            || t == TYPE_FAVORITES
                            || (TYPE_FAVORITE_COMMUNITY_1..=TYPE_FAVORITE_COMMUNITY_5).contains(&t)
                        {
                            filtered = filtered
                                || self
                                    .countries_filter
                                    .filtered(&info.community_country, cview);
                            filtered =
                                filtered || self.types_filter.filtered(&info.community_type, tview);
                        }
                    }
                    if !filtered && cfg.br_filter_country != 0 {
                        filtered = !info
                            .clients
                            .iter()
                            .any(|c| c.country == cfg.br_filter_country_index);
                    }
                    if !filtered && !cfg.br_filter_string.is_empty() {
                        info.quick_search_hit = 0;
                        for tok in &filter_tokens_list {
                            if tok.is_empty() {
                                continue;
                            }
                            let m = matcher(tok);
                            if m.matches(&info.name) {
                                info.quick_search_hit |= QUICK_SERVERNAME;
                            }
                            for c in &info.clients {
                                if m.matches(&c.name) || m.matches(&c.clan) {
                                    if cfg.br_filter_connecting_players != 0
                                        && c.name == "(connecting)"
                                        && c.clan.is_empty()
                                    {
                                        continue;
                                    }
                                    info.quick_search_hit |= QUICK_PLAYER;
                                    break;
                                }
                            }
                            if m.matches(&info.map) {
                                info.quick_search_hit |= QUICK_MAPNAME;
                            }
                        }
                        if info.quick_search_hit == 0 {
                            filtered = true;
                        }
                    }
                    if !filtered && !cfg.br_exclude_string.is_empty() {
                        for tok in &exclude_tokens_list {
                            if tok.is_empty() {
                                continue;
                            }
                            let m = matcher(tok);
                            if m.matches(&info.name)
                                || m.matches(&info.map)
                                || m.matches(&info.game_type)
                            {
                                filtered = true;
                                break;
                            }
                        }
                    }
                }
            }
            // Friends are shown regardless of the filter.
            Self::update_server_friends(host, &mut self.entries[index].info);
            let info = &self.entries[index].info;
            if !filtered && (cfg.br_filter_friends == 0 || info.friend_state != FRIEND_NO) {
                self.num_sorted_players += info.num_filtered_players;
                self.sorted.push(index);
            }
            if info.num_clients > 0 {
                let num = info.num_clients;
                if let Some(c) = self
                    .communities
                    .iter_mut()
                    .find(|c| c.id == info.community_id)
                {
                    c.num_players += num;
                }
            }
        }
        sort::stable_sort(&mut self.communities, &mut |a, b| {
            a.num_players > b.num_players
        });
    }

    /// `Sort`: updates the filtered player counts, filters and sorts.
    pub fn sort(&mut self, host: &dyn BrowserHost) {
        let cfg = host.config();
        for e in &mut self.entries {
            Self::update_server_filtered_players(cfg, &mut e.info);
        }
        self.filter(host);
        let cfg = host.config();
        let reverse = cfg.br_sort_order != 0;
        let entries = &self.entries;
        let e = |i: usize| &entries[i];
        let name = |a: usize, b: usize| {
            let (x, y) = (e(a), e(b));
            if x.got_info == y.got_info {
                x.info.name < y.info.name
            } else {
                x.got_info
            }
        };
        let ping = |a: usize, b: usize| e(a).info.latency < e(b).info.latency;
        let map = |a: usize, b: usize| e(a).info.map < e(b).info.map;
        let gametype = |a: usize, b: usize| e(a).info.game_type < e(b).info.game_type;
        let num_players =
            |a: usize, b: usize| e(a).info.num_filtered_players > e(b).info.num_filtered_players;
        let num_friends = |a: usize, b: usize| {
            let (x, y) = (&e(a).info, &e(b).info);
            if x.friend_num == y.friend_num {
                x.num_filtered_players > y.num_filtered_players
            } else {
                x.friend_num > y.friend_num
            }
        };
        let players_and_ping = |a: usize, b: usize| {
            let (x, y) = (&e(a).info, &e(b).info);
            if x.num_filtered_players == y.num_filtered_players {
                x.latency > y.latency
            } else if x.num_filtered_players == 0
                || y.num_filtered_players == 0
                || x.latency / 100 == y.latency / 100
            {
                x.num_filtered_players < y.num_filtered_players
            } else {
                x.latency > y.latency
            }
        };
        let favorites = |a: usize, b: usize| {
            let f1 = e(a).info.favorite != Tristate::None;
            let f2 = e(b).info.favorite != Tristate::None;
            if f1 == f2 {
                players_and_ping(a, b)
            } else {
                f1 && !f2
            }
        };
        let cmp: Option<&dyn Fn(usize, usize) -> bool> = if cfg.br_sort_order == 2
            && (cfg.br_sort == SORT_NUMPLAYERS || cfg.br_sort == SORT_PING)
        {
            Some(&players_and_ping)
        } else {
            match cfg.br_sort {
                SORT_NAME => Some(&name),
                SORT_PING => Some(&ping),
                SORT_MAP => Some(&map),
                SORT_NUMFRIENDS => Some(&num_friends),
                SORT_NUMPLAYERS => Some(&num_players),
                SORT_GAMETYPE => Some(&gametype),
                SORT_FAVORITES => Some(&favorites),
                _ => None,
            }
        };
        if let Some(cmp) = cmp {
            let mut sorted = std::mem::take(&mut self.sorted);
            sort::stable_sort(&mut sorted, &mut |&a, &b| {
                if reverse { cmp(b, a) } else { cmp(a, b) }
            });
            self.sorted = sorted;
        }
        self.sorthash = Self::sort_hash(host.config());
    }

    // ---------------------------------------------------------- requests

    fn remove_request(&mut self, index: usize) {
        let (prev, next) = (self.entries[index].prev_req, self.entries[index].next_req);
        if prev.is_some() || next.is_some() || self.first_req == Some(index) {
            match prev {
                Some(p) => self.entries[p].next_req = next,
                None => self.first_req = next,
            }
            match next {
                Some(n) => self.entries[n].prev_req = prev,
                None => self.last_req = prev,
            }
            self.entries[index].prev_req = None;
            self.entries[index].next_req = None;
            self.num_requests -= 1;
        }
    }

    /// `Find`: the server index of an address.
    pub fn find(&self, addr: &NetAddr) -> Option<usize> {
        self.by_addr.get(addr).copied()
    }

    /// `QueueRequest`.
    pub fn queue_request(&mut self, index: usize) {
        self.entries[index].prev_req = self.last_req;
        match self.last_req {
            Some(l) => self.entries[l].next_req = Some(index),
            None => self.first_req = Some(index),
        }
        self.last_req = Some(index);
        self.entries[index].next_req = None;
        self.num_requests += 1;
    }

    fn set_info(&mut self, index: usize, info: &ServerInfo) {
        let old = &self.entries[index].info;
        let favorite = old.favorite;
        let favorite_allow_ping = old.favorite_allow_ping;
        let server_index = old.server_index;
        let num_addresses = old.num_addresses;
        let addresses = old.addresses;
        let community_id = old.community_id.clone();
        let community_country = old.community_country.clone();
        let community_type = old.community_type.clone();

        let mut new = info.clone();
        new.favorite = favorite;
        new.favorite_allow_ping = favorite_allow_ping;
        new.server_index = server_index;
        new.addresses = addresses;
        new.num_addresses = num_addresses;
        new.address = format_addresses(new.addrs());
        new.community_id = community_id;
        new.community_country = community_country;
        new.community_type = community_type;
        self.update_server_rank(&mut new);
        new.gametype_color = ServerInfo::gametype_color(&new.game_type);
        if new.client_score_kind == ClientScoreKind::Unspecified {
            let g = new.game_type.as_bytes();
            new.client_score_kind =
                if find_nocase(g, b"race").is_some() || find_nocase(g, b"fastcap").is_some() {
                    ClientScoreKind::TimeBackcompat
                } else {
                    ClientScoreKind::Points
                };
        }
        let kind = new.client_score_kind;
        sort::sort(&mut new.clients, &mut |a, b| {
            player_score_name_less(kind, a, b)
        });
        let entry = &mut self.entries[index];
        entry.info = new;
        entry.got_info = true;
    }

    fn set_latency(&mut self, mut addr: NetAddr, latency: i32) {
        self.ping_cache.cache_ping(&addr, latency);
        addr.port = 0;
        for i in 0..self.entries.len() {
            let e = &self.entries[i];
            if !e.got_info {
                continue;
            }
            let found = e.info.addrs().iter().any(|a| {
                let mut o = *a;
                o.port = 0;
                o == addr
            });
            if !found {
                continue;
            }
            let ping = self.ping_cache.get_ping(e.info.addrs());
            if ping == -1 {
                continue;
            }
            let e = &mut self.entries[i];
            e.info.latency = ping;
            e.info.latency_is_estimated = false;
        }
    }

    fn add(&mut self, addrs: &[NetAddr], host: &dyn BrowserHost) -> usize {
        let mut info = ServerInfo::default();
        let n = addrs.len().min(MAX_SERVER_ADDRESSES);
        info.addresses[..n].copy_from_slice(&addrs[..n]);
        info.num_addresses = addrs.len() as i32;
        info.latency = 999;
        info.has_rank = RankState::Unavailable;
        info.address = format_addresses(info.addrs());
        self.update_server_community(&mut info);
        info.name = copy_trunc_str(&info.address, 64);
        info.favorite = host.favorites().is_favorite(info.addrs());
        info.favorite_allow_ping = host.favorites().is_ping_allowed(info.addrs());
        let index = self.entries.len();
        for a in addrs {
            self.by_addr.insert(*a, index);
        }
        info.server_index = index as i32;
        self.entries.push(ServerEntry {
            info,
            ..Default::default()
        });
        index
    }

    fn replace_entry(&mut self, index: usize, addrs: &[NetAddr], host: &dyn BrowserHost) -> usize {
        for a in self.entries[index].info.addrs().to_vec() {
            self.by_addr.remove(&a);
        }
        let mut info = std::mem::take(&mut self.entries[index].info);
        let n = addrs.len().min(MAX_SERVER_ADDRESSES);
        info.addresses[..n].copy_from_slice(&addrs[..n]);
        info.num_addresses = addrs.len() as i32;
        info.latency = 999;
        info.has_rank = RankState::Unavailable;
        info.address = format_addresses(info.addrs());
        self.update_server_community(&mut info);
        info.name = copy_trunc_str(&info.address, 64);
        info.favorite = host.favorites().is_favorite(info.addrs());
        info.favorite_allow_ping = host.favorites().is_ping_allowed(info.addrs());
        for a in addrs {
            self.by_addr.insert(*a, info.server_index as usize);
        }
        self.entries[index].info = info;
        index
    }

    /// `OnServerInfoUpdate`: checks the token and stores the info.
    pub fn on_server_info_update(
        &mut self,
        addr: &NetAddr,
        token: i32,
        info: &ServerInfo,
        host: &mut dyn BrowserHost,
    ) {
        let mut basic_token = token;
        let mut extra_token = 0;
        if info.type_ == SERVERINFO_EXTENDED {
            basic_token = token & 0xff;
            extra_token = token >> 8;
        }
        let mut entry = self.find(addr);
        if self.serverlist_type == TYPE_LAN {
            if entry.is_none() {
                let mut lookup = *addr;
                if addr.type_ & NETTYPE_TW7 != 0 {
                    // don't add 0.7 server if 0.6 server with the same IP and port already exists
                    lookup.type_ &= !NETTYPE_TW7;
                    if self.find(&lookup).is_some() {
                        return;
                    }
                } else {
                    // replace 0.7 bridge server with 0.6
                    lookup.type_ |= NETTYPE_TW7;
                    entry = self.find(&lookup);
                    if let Some(e) = entry {
                        entry = Some(self.replace_entry(e, &[*addr], host));
                    }
                }
            }
            let mut broadcast = NETADDR_ZEROED;
            broadcast.type_ = (host.net_type()
                & !(NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_IPV6))
                | NETTYPE_LINK_BROADCAST;
            let token_bc = self.generate_token(&broadcast);
            if basic_token != Self::basic_token(token_bc)
                || (info.type_ == SERVERINFO_EXTENDED && extra_token != Self::extra_token(token_bc))
            {
                return;
            }
            if entry.is_none()
                && let Some(existing) = self.find_lan_loopback_duplicate(addr, info)
            {
                let existing_tw7 = self.entries[existing]
                    .info
                    .addrs()
                    .first()
                    .is_some_and(|a| a.type_ & NETTYPE_TW7 != 0);
                let incoming_tw7 = addr.type_ & NETTYPE_TW7 != 0;
                if incoming_tw7 && !existing_tw7 {
                    return;
                }
                entry = Some(if !incoming_tw7 && existing_tw7 {
                    self.replace_entry(existing, &[*addr], host)
                } else {
                    existing
                });
            }
            if entry.is_none() {
                entry = Some(self.add(&[*addr], host));
            }
        } else {
            let Some(_) = entry else {
                return;
            };
            let token_addr = self.generate_token(addr);
            if basic_token != Self::basic_token(token_addr)
                || (info.type_ == SERVERINFO_EXTENDED
                    && extra_token != Self::extra_token(token_addr))
            {
                return;
            }
        }
        let e = entry.expect("entry");
        let now = host.time_get();
        if self.serverlist_type == TYPE_LAN {
            self.set_info(e, info);
            self.entries[e].info.latency =
                (((now - self.broadcast_time) * 1000 / time_freq()) as i32).min(999);
        } else if self.entries[e].request_time > 0 {
            if !self.entries[e].request_ignore_info {
                self.set_info(e, info);
            }
            let latency =
                (((now - self.entries[e].request_time) * 1000 / time_freq()) as i32).min(999);
            if !self.entries[e].request_ignore_info {
                self.entries[e].info.latency = latency;
            } else {
                log::info!(target: "serverbrowser", "received ping response from {}", net_addr_str(addr, true));
                self.set_latency(*addr, latency);
            }
            self.entries[e].request_time = -1; // Request has been answered
        }
        self.remove_request(e);
        self.request_resort();
    }

    /// `Refresh`.
    pub fn refresh(&mut self, ty: i32, force: bool, host: &mut dyn BrowserHost) {
        let changed = force || self.serverlist_type != ty;
        let old = self.serverlist_type;
        self.serverlist_type = ty;
        self.random.fill(&mut self.token_seed);

        if ty == TYPE_LAN || (changed && old == TYPE_LAN) {
            self.clean_up(host.config());
        }
        if ty == TYPE_LAN {
            let mut packet = NetChunk {
                client_id: 0,
                flags: NETSENDFLAG_CONNLESS | NETSENDFLAG_EXTENDED,
                ..Default::default()
            };
            packet.address.type_ = (host.net_type()
                & !(NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_IPV6))
                | NETTYPE_LINK_BROADCAST;
            let token = self.generate_token(&packet.address);
            let mut data = SERVERBROWSE_GETINFO.to_vec();
            data.push(Self::basic_token(token) as u8);
            packet.data = data;
            packet.extra_data[0] = (Self::extra_token(token) >> 8) as u8;
            packet.extra_data[1] = (Self::extra_token(token) & 0xff) as u8;
            self.broadcast_time = host.time_get();

            let mut packer = Packer::new();
            packer.add_raw(&SERVERBROWSE_GETINFO);
            packer.add_int(token);
            let mut packet7 = NetChunk {
                client_id: 0,
                flags: NETSENDFLAG_CONNLESS,
                data: packer.data().to_vec(),
                ..Default::default()
            };
            packet7.address.type_ = (host.net_type()
                & !(NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_IPV6))
                | NETTYPE_TW7
                | NETTYPE_LINK_BROADCAST;
            for port in LAN_PORT_BEGIN..=LAN_PORT_END {
                packet.address.port = port;
                host.send(&packet);
                packet7.address.port = port;
                host.send(&packet7);
            }
            if host.config().debug != 0 {
                host.print(
                    OUTPUT_LEVEL_DEBUG,
                    "serverbrowser",
                    "broadcasting for servers",
                );
            }
        } else {
            self.http_mut().refresh();
            self.ping_cache.load();
            self.refreshing_http = true;
            if changed && self.http().num_servers() > 0 {
                self.clean_up(host.config());
                self.update_from_http(host);
                self.sort(host);
            }
        }
    }

    /// `RequestImpl`: returns `(basic token, token)`.
    fn request_impl(
        &mut self,
        addr: &NetAddr,
        entry: Option<usize>,
        random_token: bool,
        host: &mut dyn BrowserHost,
    ) -> (i32, i32) {
        if host.config().debug != 0 {
            let line = format!("requesting server info from {}", net_addr_str(addr, true));
            host.print(OUTPUT_LEVEL_DEBUG, "serverbrowser", &line);
        }
        let mut token = self.generate_token(addr);
        if random_token {
            let avoid = Self::basic_token(token);
            loop {
                let mut b = [0u8; 4];
                self.random.fill(&mut b);
                token = i32::from_ne_bytes(b) & 0xffffff;
                if Self::basic_token(token) != avoid {
                    break;
                }
            }
        }
        if addr.type_ & NETTYPE_TW7 != 0 {
            let mut packer = Packer::new();
            packer.add_raw(&SERVERBROWSE_GETINFO);
            packer.add_int(token);
            let packet = NetChunk {
                client_id: -1,
                address: *addr,
                flags: NETSENDFLAG_CONNLESS,
                data: packer.data().to_vec(),
                ..Default::default()
            };
            host.send(&packet);
        } else {
            let mut data = SERVERBROWSE_GETINFO.to_vec();
            data.push(Self::basic_token(token) as u8);
            let mut packet = NetChunk {
                client_id: -1,
                address: *addr,
                flags: NETSENDFLAG_CONNLESS | NETSENDFLAG_EXTENDED,
                data,
                ..Default::default()
            };
            packet.extra_data[0] = (Self::extra_token(token) >> 8) as u8;
            packet.extra_data[1] = (Self::extra_token(token) & 0xff) as u8;
            host.send(&packet);
        }
        if let Some(e) = entry {
            self.entries[e].request_time = host.time_get();
        }
        (Self::basic_token(token), token)
    }

    /// `RequestCurrentServer`.
    pub fn request_current_server(&mut self, addr: &NetAddr, host: &mut dyn BrowserHost) {
        self.request_impl(addr, None, false, host);
    }

    /// `RequestCurrentServerWithRandomToken`: `(basic token, token)`.
    pub fn request_current_server_with_random_token(
        &mut self,
        addr: &NetAddr,
        host: &mut dyn BrowserHost,
    ) -> (i32, i32) {
        self.request_impl(addr, None, true, host)
    }

    /// `SetCurrentServerPing`.
    pub fn set_current_server_ping(&mut self, addr: &NetAddr, ping: i32) {
        self.set_latency(*addr, ping.min(999));
    }

    fn update_from_http(&mut self, host: &dyn BrowserHost) {
        let own_location = self.determine_own_location(host.config());
        let num = self.http().num_servers();
        let ty = self.serverlist_type;
        let wanted_community =
            if (TYPE_FAVORITE_COMMUNITY_1..=TYPE_FAVORITE_COMMUNITY_5).contains(&ty) {
                let index = (ty - TYPE_FAVORITE_COMMUNITY_1) as usize;
                let favs = self.favorite_communities();
                assert!(index < favs.len(), "Invalid community index");
                Some(self.communities[favs[index]].id.clone())
            } else {
                None
            };
        let want = |me: &ServerBrowser, addrs: &[NetAddr]| -> bool {
            if ty == TYPE_FAVORITES {
                return host.favorites().is_favorite(addrs) != Tristate::None;
            }
            let Some(wanted) = &wanted_community else {
                return true;
            };
            let is_none = wanted == COMMUNITY_NONE;
            for a in addrs {
                if let Some(cs) = me.community_servers_by_addr.get(&community_address_key(a)) {
                    if is_none {
                        return false;
                    } else if cs.community_id == *wanted {
                        return true;
                    }
                }
            }
            is_none
        };
        for i in 0..num {
            let info = self.http().server(i);
            if !want(self, info.addrs()) {
                continue;
            }
            let e = self.add(info.addrs(), host);
            self.set_info(e, &info);
            let mut i2 = std::mem::take(&mut self.entries[e].info);
            self.update_server_latency(&mut i2, own_location);
            self.entries[e].info = i2;
            self.entries[e].request_ignore_info = true;
        }
        if ty == TYPE_FAVORITES {
            for fav in host.favorites().all_entries() {
                if fav.addrs.iter().any(|a| self.find(a).is_some()) {
                    continue;
                }
                // (Also add favorites we're not allowed to ping.)
                let e = self.add(&fav.addrs, host);
                if fav.allow_ping {
                    self.queue_request(e);
                }
            }
        }
        self.request_resort();
    }

    fn clean_up(&mut self, cfg: &Config) {
        self.sorted.clear();
        self.entries.clear();
        self.num_sorted_players = 0;
        self.by_addr.clear();
        self.first_req = None;
        self.last_req = None;
        self.num_requests = 0;
        self.current_max_requests = cfg.br_max_requests;
    }

    /// `Update`: drives the HTTP list, info requests and re-sorting.
    pub fn update(&mut self, host: &mut dyn BrowserHost) {
        let timeout = time_freq();
        let now = host.time_get();
        let best = self.http().best_url();
        if let Some(best) = best
            && self.http_prev_best_url.as_deref() != Some(best.as_str())
        {
            host.config_mut().br_cached_best_serverinfo_url = copy_trunc_str(&best, 256);
            self.http_prev_best_url = Some(best);
        }
        self.http_mut().update();
        if self.serverlist_type != TYPE_LAN && self.refreshing_http && !self.http().is_refreshing()
        {
            self.refreshing_http = false;
            self.clean_up(host.config());
            self.update_from_http(host);
            self.sort(host);
            return;
        }
        {
            let mut entry = self.first_req;
            let mut count = 0;
            while let Some(e) = entry {
                let rt = self.entries[e].request_time;
                if rt != 0 && rt + timeout < now {
                    entry = self.entries[e].next_req;
                    continue;
                }
                // no more than 10 concurrent requests
                if count == self.current_max_requests {
                    break;
                }
                if rt == 0 {
                    let addr = self.entries[e].info.addresses[0];
                    self.request_impl(&addr, Some(e), false, host);
                }
                count += 1;
                entry = self.entries[e].next_req;
            }
            if self.first_req.is_some() && count == 0 && self.current_max_requests > 1 {
                let mut entry = self.first_req;
                while let Some(e) = entry {
                    self.entries[e].request_time = 0;
                    entry = self.entries[e].next_req;
                }
                self.current_max_requests = (self.current_max_requests / 2).max(1);
            } else if count == 0 && self.current_max_requests == 1 {
                let mut entry = self.first_req;
                while let Some(e) = entry {
                    let next = self.entries[e].next_req;
                    self.remove_request(e);
                    entry = next;
                }
            }
        }
        if self.sorthash != Self::sort_hash(host.config()) || self.need_resort {
            for e in &mut self.entries {
                e.info.favorite = host.favorites().is_favorite(e.info.addrs());
                e.info.favorite_allow_ping = host.favorites().is_ping_allowed(e.info.addrs());
            }
            self.sort(host);
            self.need_resort = false;
        }
    }

    // ---------------------------------------------------------- ddnet info

    /// `LoadDDNetInfo`: reads `ddnet-info.json`, the location and the
    /// communities, and updates the servers.
    pub fn load_ddnet_info(&mut self, storage: &Storage, cfg: &Config) -> Option<&Value> {
        self.load_ddnet_info_json(storage);
        let previous = self.determine_own_location(cfg);
        self.load_ddnet_location();
        let own = self.determine_own_location(cfg);
        let update_latency = previous != own;
        self.load_ddnet_servers();
        for i in 0..self.entries.len() {
            let mut info = std::mem::take(&mut self.entries[i].info);
            self.update_server_community(&mut info);
            self.update_server_rank(&mut info);
            if update_latency {
                self.update_server_latency(&mut info, own);
            }
            self.entries[i].info = info;
        }
        self.validate_serverlist_type();
        self.request_resort();
        self.ddnet_info.as_ref()
    }

    /// `LoadDDNetInfoJson`.
    pub fn load_ddnet_info_json(&mut self, storage: &Storage) {
        let Some(data) = storage.read_file(DDNET_INFO_FILE, TYPE_SAVE) else {
            // Keep old info if available
            return;
        };
        self.load_ddnet_info_from_bytes(&data);
    }

    /// The part of `LoadDDNetInfoJson` after reading the file.
    pub fn load_ddnet_info_from_bytes(&mut self, data: &[u8]) {
        self.ddnet_info_sha256 = Some(Sha256::digest(data).into());
        match parse_json(data) {
            Err(e) => {
                log::error!(target: "serverbrowser", "invalid info json: '{e}'");
                self.ddnet_info = None;
            }
            Ok(v) if !v.is_object() => {
                log::error!(target: "serverbrowser", "invalid info root");
                self.ddnet_info = None;
            }
            Ok(v) => self.ddnet_info = Some(v),
        }
    }

    /// `LoadDDNetLocation`.
    pub fn load_ddnet_location(&mut self) {
        self.own_location = LOC_UNKNOWN;
        if let Some(info) = &self.ddnet_info {
            let parsed = info
                .get("location")
                .and_then(Value::as_str)
                .and_then(ServerInfo::parse_location);
            match parsed {
                Some(l) => self.own_location = l,
                None => log::error!(target: "serverbrowser", "invalid location"),
            }
        }
    }

    fn parse_community_servers(community: &mut Community, servers: &[Value]) -> bool {
        for (server_index, server) in servers.iter().enumerate() {
            if !server.is_object() {
                log::error!(target: "serverbrowser", "invalid server (ServerIndex={server_index})");
                return false;
            }
            let Some(name) = server.get("name").and_then(Value::as_str) else {
                log::error!(target: "serverbrowser", "invalid server attribute (ServerIndex={server_index})");
                return false;
            };
            let Some(flag) = server.get("flagId").and_then(Value::as_i64) else {
                log::error!(target: "serverbrowser", "invalid server attribute (ServerIndex={server_index})");
                return false;
            };
            let Some(types) = server.get("servers").and_then(Value::as_object) else {
                log::error!(target: "serverbrowser", "invalid server attribute (ServerIndex={server_index})");
                return false;
            };
            if types.is_empty() {
                continue;
            }
            if has_cc(name.as_bytes()) {
                log::error!(target: "serverbrowser", "invalid community country name (ServerIndex={server_index})");
                return false;
            }
            if !(country_code::MINIMUM as i64..=country_code::MAXIMUM as i64).contains(&flag) {
                log::error!(target: "serverbrowser", "invalid community country code (ServerIndex={server_index})");
                return false;
            }
            community
                .countries
                .push(CommunityCountry::new(name, flag as i32));
            let country_index = community.countries.len() - 1;
            for (type_index, (type_name, addresses_val)) in types.iter().enumerate() {
                let Some(addresses) = addresses_val.as_array() else {
                    log::error!(target: "serverbrowser", "invalid addresses (ServerIndex={server_index}, TypeIndex={type_index})");
                    return false;
                };
                if addresses.is_empty() {
                    continue;
                }
                let type_name = type_name.split('\0').next().unwrap_or("");
                if !community.types.iter().any(|t| t.name == type_name) {
                    community.types.push(CommunityType::new(type_name));
                }
                for (address_index, address_val) in addresses.iter().enumerate() {
                    let Some(address) = address_val.as_str() else {
                        log::error!(target: "serverbrowser", "invalid address (ServerIndex={server_index}, TypeIndex={type_index}, AddressIndex={address_index})");
                        return false;
                    };
                    match net_addr_from_str(address) {
                        Ok(addr) => community.countries[country_index].servers.push(
                            CommunityCountryServer {
                                address: addr,
                                type_name: copy_trunc_str(type_name, MAX_COMMUNITY_TYPE_LENGTH),
                            },
                        ),
                        Err(_) => {
                            log::error!(target: "serverbrowser", "invalid address (ServerIndex={server_index}, TypeIndex={type_index}, AddressIndex={address_index})");
                            continue;
                        }
                    }
                }
            }
        }
        true
    }

    fn parse_community_finishes(community: &mut Community, finishes: &[Value]) -> bool {
        for (finish_index, finish_val) in finishes.iter().enumerate() {
            let Some(finish) = finish_val.as_str() else {
                log::error!(target: "serverbrowser", "invalid rank (FinishIndex={finish_index})");
                return false;
            };
            community
                .finished_maps
                .insert(copy_trunc_str(finish, MAX_MAP_LENGTH));
        }
        true
    }

    /// `LoadDDNetServers`: the communities of `ddnet-info.json` plus the
    /// "none" community.
    pub fn load_ddnet_servers(&mut self) {
        self.communities.clear();
        self.community_servers_by_addr.clear();
        let Some(info) = self.ddnet_info.take() else {
            return;
        };
        let Some(communities) = info.get("communities").and_then(Value::as_array) else {
            self.ddnet_info = Some(info);
            return;
        };
        for (community_index, community) in communities.iter().enumerate() {
            if !community.is_object() {
                log::error!(target: "serverbrowser", "invalid community (CommunityIndex={community_index})");
                continue;
            }
            let Some(id) = community.get("id").and_then(Value::as_str) else {
                log::error!(target: "serverbrowser", "invalid community id (CommunityIndex={community_index})");
                continue;
            };
            let icon = community.get("icon");
            let icon_sha256 = icon.and_then(|v| v.get("sha256"));
            let icon_url = icon.and_then(|v| v.get("url"));
            let name = community.get("name");
            let has_finishes = community.get("has_finishes");
            let mut finishes = community.get("finishes");
            let mut servers = community.get("servers");
            // We accidentally set finishes/servers to be part of icon in the past.
            if finishes.is_none() {
                servers = icon.and_then(|v| v.get("finishes"));
            }
            if servers.is_none() {
                servers = icon.and_then(|v| v.get("servers"));
            }
            // Backward compatibility.
            if finishes.is_none() && id == COMMUNITY_DDNET {
                finishes = info.get("maps");
            }
            if servers.is_none() {
                if id == COMMUNITY_DDNET {
                    servers = info.get("servers");
                } else if id == "kog" {
                    servers = info.get("servers-kog");
                }
            }
            let (
                Some(icon_sha256),
                Some(icon_url),
                Some(name),
                Some(has_finishes),
                Some(servers),
            ) = (
                icon.filter(|v| v.is_object()).and(icon_sha256).and_then(Value::as_str),
                icon_url.and_then(Value::as_str),
                name.and_then(Value::as_str),
                has_finishes.and_then(Value::as_bool),
                servers.and_then(Value::as_array),
            )
            else {
                log::error!(target: "serverbrowser", "invalid community attribute (CommunityId={id})");
                continue;
            };
            if finishes.is_some_and(|v| !v.is_array()) {
                log::error!(target: "serverbrowser", "invalid community attribute (CommunityId={id})");
                continue;
            }
            let Some(sha) = sha256_from_str(icon_sha256) else {
                log::error!(target: "serverbrowser", "invalid community icon sha256 (CommunityId={id})");
                continue;
            };
            let mut new = Community::new(id, name, Some(sha), icon_url);
            if !Self::parse_community_servers(&mut new, servers) {
                log::error!(target: "serverbrowser", "invalid community servers (CommunityId={})", new.id);
                continue;
            }
            new.has_finishes = has_finishes;
            if new.has_finishes
                && let Some(finishes_arr) = finishes.and_then(Value::as_array)
                && !Self::parse_community_finishes(&mut new, finishes_arr)
            {
                log::error!(target: "serverbrowser", "invalid community finishes (CommunityId={})", new.id);
                continue;
            }
            for country in &new.countries {
                for server in &country.servers {
                    self.community_servers_by_addr
                        .entry(community_address_key(&server.address))
                        .or_insert_with(|| CommunityServer {
                            community_id: new.id.clone(),
                            country_name: country.name.clone(),
                            type_name: server.type_name.clone(),
                        });
                }
            }
            self.communities.push(new);
        }
        self.ddnet_info = Some(info);
        let mut none = Community::new(COMMUNITY_NONE, "None", None, "");
        none.countries.push(CommunityCountry::new(
            COMMUNITY_COUNTRY_NONE,
            country_code::DEFAULT,
        ));
        none.types.push(CommunityType::new(COMMUNITY_TYPE_NONE));
        self.communities.push(none);
        self.clean_filters();
    }

    /// `UpdateServerFilteredPlayers`.
    pub fn update_server_filtered_players(cfg: &Config, info: &mut ServerInfo) {
        info.num_filtered_players = if cfg.br_filter_spectators != 0 {
            info.num_players
        } else {
            info.num_clients
        };
        if cfg.br_filter_connecting_players != 0 {
            for c in &info.clients {
                if (cfg.br_filter_spectators == 0 || c.player)
                    && c.name == "(connecting)"
                    && c.clan.is_empty()
                {
                    info.num_filtered_players -= 1;
                }
            }
        }
    }

    /// `UpdateServerFriends`.
    pub fn update_server_friends(host: &dyn BrowserHost, info: &mut ServerInfo) {
        info.friend_state = FRIEND_NO;
        info.friend_num = 0;
        for c in &mut info.clients {
            c.friend_state = host.friend_state(&c.name, &c.clan);
            info.friend_state = info.friend_state.max(c.friend_state);
            if c.friend_state != FRIEND_NO {
                info.friend_num += 1;
            }
        }
    }

    /// `UpdateServerCommunity`.
    pub fn update_server_community(&self, info: &mut ServerInfo) {
        for a in info.addrs() {
            if let Some(cs) = self
                .community_servers_by_addr
                .get(&community_address_key(a))
            {
                info.community_id = cs.community_id.clone();
                info.community_country = cs.country_name.clone();
                info.community_type = cs.type_name.clone();
                return;
            }
        }
        info.community_id = COMMUNITY_NONE.to_string();
        info.community_country = COMMUNITY_COUNTRY_NONE.to_string();
        info.community_type = COMMUNITY_TYPE_NONE.to_string();
    }

    /// `UpdateServerRank`.
    pub fn update_server_rank(&self, info: &mut ServerInfo) {
        info.has_rank = match self.community(&info.community_id) {
            None => RankState::Unavailable,
            Some(c) => c.has_rank(&info.map),
        };
    }

    /// `UpdateServerLatency`.
    pub fn update_server_latency(&self, info: &mut ServerInfo, own_location: i32) {
        let ping = self.ping_cache.get_ping(info.addrs());
        info.latency_is_estimated = ping == -1;
        info.latency = if info.latency_is_estimated {
            ServerInfo::estimate_latency(own_location, info.location)
        } else {
            ping
        };
    }

    /// `DetermineOwnLocation`.
    pub fn determine_own_location(&self, cfg: &Config) -> i32 {
        if cfg.br_location == "auto" {
            return self.own_location;
        }
        match ServerInfo::parse_location(&cfg.br_location) {
            Some(l) => l,
            None => {
                log::error!(target: "serverbrowser", "Cannot parse br_location: '{}'", cfg.br_location);
                LOC_UNKNOWN
            }
        }
    }

    /// `ValidateServerlistType`.
    pub fn validate_serverlist_type(&mut self) {
        let t = self.serverlist_type;
        if (TYPE_FAVORITE_COMMUNITY_1..=TYPE_FAVORITE_COMMUNITY_5).contains(&t) {
            let index = (t - TYPE_FAVORITE_COMMUNITY_1) as usize;
            if index >= self.favorite_communities().len() {
                self.serverlist_type = TYPE_INTERNET;
            }
        }
    }

    /// `GetTutorialServer`: the address string of the lowest-latency DDNet
    /// tutorial server with room.
    pub fn get_tutorial_server(&self) -> Option<String> {
        let community = self.community(COMMUNITY_DDNET)?;
        let mut best: Option<&str> = None;
        let mut best_latency = i32::MAX;
        for country in &community.countries {
            for server in &country.servers {
                if server.type_name != "Tutorial" {
                    continue;
                }
                let Some(e) = self.find(&server.address) else {
                    continue;
                };
                let info = &self.entries[e].info;
                if info.num_players > info.max_players - 10 {
                    continue;
                }
                if info.latency >= best_latency {
                    continue;
                }
                best_latency = info.latency;
                best = Some(&info.address);
            }
        }
        best.map(str::to_string)
    }

    /// `IsRefreshing`.
    pub fn is_refreshing(&self) -> bool {
        self.first_req.is_some()
    }

    /// `IsGettingServerlist`.
    pub fn is_getting_serverlist(&self) -> bool {
        self.http().is_refreshing()
    }

    /// `IsServerlistError`.
    pub fn is_serverlist_error(&self) -> bool {
        self.http().is_error()
    }

    /// `LoadingProgression` (percent).
    pub fn loading_progression(&self) -> i32 {
        if self.entries.is_empty() {
            return 0;
        }
        let servers = self.entries.len() as i32;
        let loaded = servers - self.num_requests;
        (100.0f32 * loaded as f32 / servers as f32) as i32
    }

    // ---------------------------------------------------------- communities

    /// `Communities`.
    pub fn communities(&self) -> &[Community] {
        &self.communities
    }

    /// `Community`.
    pub fn community(&self, id: &str) -> Option<&Community> {
        self.communities.iter().find(|c| c.id == id)
    }

    fn community_index(&self, id: &str) -> Option<usize> {
        self.communities.iter().position(|c| c.id == id)
    }

    /// `SelectedCommunities` (indices into [`ServerBrowser::communities`]).
    pub fn selected_communities(&self) -> Vec<usize> {
        (0..self.communities.len())
            .filter(|&i| !self.communities_filter.filtered(&self.communities[i].id))
            .collect()
    }

    /// `FavoriteCommunities`, in the order the user added them.
    pub fn favorite_communities(&self) -> Vec<usize> {
        self.favorite_communities_filter
            .entries()
            .iter()
            .filter_map(|id| self.community_index(id))
            .collect()
    }

    /// `CurrentCommunities`.
    pub fn current_communities(&self) -> Vec<usize> {
        let t = self.serverlist_type;
        if t == TYPE_INTERNET || t == TYPE_FAVORITES {
            self.selected_communities()
        } else if (TYPE_FAVORITE_COMMUNITY_1..=TYPE_FAVORITE_COMMUNITY_5).contains(&t) {
            let index = (t - TYPE_FAVORITE_COMMUNITY_1) as usize;
            let favs = self.favorite_communities();
            assert!(
                index < favs.len(),
                "Invalid favorite community serverbrowser type"
            );
            vec![favs[index]]
        } else {
            Vec::new()
        }
    }

    /// `CurrentCommunitiesHash`.
    pub fn current_communities_hash(&self) -> u32 {
        let mut hash: u32 = 5381;
        for i in self.current_communities() {
            hash = (hash << 5)
                .wrapping_add(hash)
                .wrapping_add(quickhash(self.communities[i].id.as_bytes()));
        }
        hash
    }

    pub fn ddnet_info_available(&self) -> bool {
        self.ddnet_info.is_some()
    }

    pub fn ddnet_info(&self) -> Option<&Value> {
        self.ddnet_info.as_ref()
    }

    pub fn ddnet_info_sha256(&self) -> Option<[u8; 32]> {
        self.ddnet_info_sha256
    }

    pub fn community_cache(&self) -> &CommunityCache {
        &self.cache
    }

    /// `CommunityCache().SelectedCommunities()`.
    pub fn cache_selected_communities(&self) -> Vec<&Community> {
        self.cache
            .selected
            .iter()
            .filter_map(|&i| self.communities.get(i))
            .collect()
    }

    /// `CommunityCache().SelectableCountries()`.
    pub fn cache_selectable_countries(&self) -> Vec<&CommunityCountry> {
        self.cache
            .selectable_countries
            .iter()
            .filter_map(|&(c, k)| self.communities.get(c)?.countries.get(k))
            .collect()
    }

    /// `CommunityCache().SelectableTypes()`.
    pub fn cache_selectable_types(&self) -> Vec<&CommunityType> {
        self.cache
            .selectable_types
            .iter()
            .filter_map(|&(c, k)| self.communities.get(c)?.types.get(k))
            .collect()
    }

    /// `CommunityCache().CountryTypeFilterKey()`.
    pub fn cache_country_type_filter_key(&self) -> String {
        self.country_view().0
    }

    /// `CCommunityCache::Update`.
    pub fn community_cache_update(&mut self, force: bool, host: &mut dyn BrowserHost) {
        let hash = self.current_communities_hash();
        let ty = self.serverlist_type;
        let type_changed = self.cache.last_type != ty;
        let current_changed = self.cache.last_type == ty && self.cache.selected_hash != hash;
        if current_changed && (TYPE_FAVORITE_COMMUNITY_1..=TYPE_FAVORITE_COMMUNITY_5).contains(&ty)
        {
            self.refresh(ty, true, host);
        }
        if !force
            && self.cache.info_sha256 == self.ddnet_info_sha256
            && !current_changed
            && !type_changed
        {
            return;
        }
        let ty = self.serverlist_type;
        self.cache.info_sha256 = self.ddnet_info_sha256;
        self.cache.last_type = ty;
        self.cache.selected_hash = hash;
        self.cache.selected = self.current_communities();
        self.cache.selectable_countries.clear();
        self.cache.selectable_types.clear();
        for &ci in &self.cache.selected {
            let c = &self.communities[ci];
            for (ki, country) in c.countries.iter().enumerate() {
                let exists = self.cache.selectable_countries.iter().any(|&(oc, ok)| {
                    let other = &self.communities[oc].countries[ok];
                    country.name == other.name && country.flag_id == other.flag_id
                });
                if !exists {
                    self.cache.selectable_countries.push((ci, ki));
                }
            }
            for (ki, t) in c.types.iter().enumerate() {
                let exists = self
                    .cache
                    .selectable_types
                    .iter()
                    .any(|&(oc, ok)| t.name == self.communities[oc].types[ok].name);
                if !exists {
                    self.cache.selectable_types.push((ci, ki));
                }
            }
        }
        self.cache.any_ranks_available = self
            .cache
            .selected
            .iter()
            .any(|&i| self.communities[i].has_ranks());
        self.cache.countries_types_filter_available = (!self.cache.selectable_countries.is_empty()
            || !self.cache.selectable_types.is_empty())
            && (self.cache.selected.len() != 1
                || self.communities[self.cache.selected[0]].id != COMMUNITY_NONE);
        if (TYPE_FAVORITE_COMMUNITY_1..=TYPE_FAVORITE_COMMUNITY_5).contains(&ty) {
            let index = (ty - TYPE_FAVORITE_COMMUNITY_1) as usize;
            let favs = self.favorite_communities();
            assert!(
                index < favs.len(),
                "Invalid favorite community serverbrowser type"
            );
            self.cache.filter_key = Some(favs[index]);
        } else {
            self.cache.filter_key = None;
        }
        self.clean_filters();
    }

    pub fn favorite_communities_filter(&self) -> &FavoriteCommunityFilterList {
        &self.favorite_communities_filter
    }
    pub fn favorite_communities_filter_mut(&mut self) -> &mut FavoriteCommunityFilterList {
        &mut self.favorite_communities_filter
    }
    pub fn communities_filter(&self) -> &ExcludedCommunityFilterList {
        &self.communities_filter
    }
    pub fn communities_filter_mut(&mut self) -> &mut ExcludedCommunityFilterList {
        &mut self.communities_filter
    }
    pub fn countries_filter(&self) -> &ExcludedNameFilterList {
        &self.countries_filter
    }
    pub fn types_filter(&self) -> &ExcludedNameFilterList {
        &self.types_filter
    }

    /// `CountriesFilter().Add(name)` (for the current filter key).
    pub fn countries_filter_add(&mut self, name: &str) {
        let (k, n) = self.country_view();
        self.countries_filter.add(
            name,
            FilterKeyView {
                key: &k,
                selectable: &n,
            },
        );
    }
    /// `CountriesFilter().Add(community_id, name)`.
    pub fn countries_filter_add_for(&mut self, id: &str, name: &str) {
        self.countries_filter.add_for(id, name);
    }
    /// `CountriesFilter().Remove(community_id, name)`.
    pub fn countries_filter_remove_for(&mut self, id: &str, name: &str) {
        self.countries_filter.remove_for(id, name);
    }
    /// `CountriesFilter().Remove(name)`.
    pub fn countries_filter_remove(&mut self, name: &str) {
        let (k, n) = self.country_view();
        self.countries_filter.remove(
            name,
            FilterKeyView {
                key: &k,
                selectable: &n,
            },
        );
    }
    /// `CountriesFilter().Clear()`.
    pub fn countries_filter_clear(&mut self) {
        let (k, n) = self.country_view();
        self.countries_filter.clear(FilterKeyView {
            key: &k,
            selectable: &n,
        });
    }
    /// `CountriesFilter().Filtered(name)`.
    pub fn countries_filter_filtered(&self, name: &str) -> bool {
        let (k, n) = self.country_view();
        self.countries_filter.filtered(
            name,
            FilterKeyView {
                key: &k,
                selectable: &n,
            },
        )
    }
    /// `CountriesFilter().Empty()`.
    pub fn countries_filter_empty(&self) -> bool {
        let (k, n) = self.country_view();
        self.countries_filter.empty(FilterKeyView {
            key: &k,
            selectable: &n,
        })
    }
    /// `TypesFilter().Add(name)`.
    pub fn types_filter_add(&mut self, name: &str) {
        let (k, n) = self.type_view();
        self.types_filter.add(
            name,
            FilterKeyView {
                key: &k,
                selectable: &n,
            },
        );
    }
    /// `TypesFilter().Add(community_id, name)`.
    pub fn types_filter_add_for(&mut self, id: &str, name: &str) {
        self.types_filter.add_for(id, name);
    }
    /// `TypesFilter().Remove(community_id, name)`.
    pub fn types_filter_remove_for(&mut self, id: &str, name: &str) {
        self.types_filter.remove_for(id, name);
    }
    /// `TypesFilter().Remove(name)`.
    pub fn types_filter_remove(&mut self, name: &str) {
        let (k, n) = self.type_view();
        self.types_filter.remove(
            name,
            FilterKeyView {
                key: &k,
                selectable: &n,
            },
        );
    }
    /// `TypesFilter().Clear()`.
    pub fn types_filter_clear(&mut self) {
        let (k, n) = self.type_view();
        self.types_filter.clear(FilterKeyView {
            key: &k,
            selectable: &n,
        });
    }
    /// `TypesFilter().Filtered(name)`.
    pub fn types_filter_filtered(&self, name: &str) -> bool {
        let (k, n) = self.type_view();
        self.types_filter.filtered(
            name,
            FilterKeyView {
                key: &k,
                selectable: &n,
            },
        )
    }
    /// `TypesFilter().Empty()`.
    pub fn types_filter_empty(&self) -> bool {
        let (k, n) = self.type_view();
        self.types_filter.empty(FilterKeyView {
            key: &k,
            selectable: &n,
        })
    }

    /// `CleanFilters`: keeps the filters if no communities were loaded.
    pub fn clean_filters(&mut self) {
        if self.communities.is_empty() {
            return;
        }
        self.favorite_communities_filter.clean(&self.communities);
        self.communities_filter.clean(&self.communities);
        self.countries_filter.clean(&self.communities);
        self.types_filter.clean(&self.communities);
    }

    /// `IsRegistered`: the address is in the HTTP server list.
    pub fn is_registered(&self, addr: &NetAddr) -> bool {
        let http = self.http();
        (0..http.num_servers()).any(|i| {
            http.server(i)
                .addrs()
                .iter()
                .any(|a| net_addr_comp(a, addr) == 0)
        })
    }

    /// The ping cache (`IServerBrowserPingCache`).
    pub fn ping_cache(&self) -> &PingCache {
        &self.ping_cache
    }

    pub fn net_version(&self) -> &str {
        &self.net_version
    }

    fn find_lan_loopback_duplicate(&self, addr: &NetAddr, info: &ServerInfo) -> Option<usize> {
        let incoming_loopback = is_loopback_addr(addr);
        self.entries.iter().position(|e| {
            let same_port = e.info.addrs().iter().any(|a| a.port == addr.port);
            if !same_port {
                return false;
            }
            let any_loopback =
                incoming_loopback || e.info.addrs().iter().any(is_loopback_addr);
            if !any_loopback {
                return false;
            }
            !e.got_info
                || (e.info.name == info.name
                    && e.info.map == info.map
                    && e.info.game_type == info.game_type)
        })
    }
}

fn is_loopback_addr(addr: &NetAddr) -> bool {
    if addr.type_ & (NETTYPE_IPV4 | NETTYPE_WEBSOCKET_IPV4) != 0 {
        addr.ip[0] == 127
    } else if addr.type_ & (NETTYPE_IPV6 | NETTYPE_WEBSOCKET_IPV6) != 0 {
        addr.ip == std::net::Ipv6Addr::LOCALHOST.octets()
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestHost {
        cfg: Config,
        favs: Favorites,
        now: i64,
    }

    impl BrowserHost for TestHost {
        fn config(&self) -> &Config {
            &self.cfg
        }
        fn config_mut(&mut self) -> &mut Config {
            &mut self.cfg
        }
        fn time_get(&self) -> i64 {
            self.now
        }
        fn net_type(&self) -> u32 {
            NETTYPE_IPV4 | NETTYPE_IPV6
        }
        fn send(&mut self, _chunk: &NetChunk) {}
        fn favorites(&self) -> &Favorites {
            &self.favs
        }
        fn friend_state(&self, _name: &str, _clan: &str) -> i32 {
            FRIEND_NO
        }
        fn print(&mut self, _level: i32, _system: &str, _line: &str) {}
    }

    struct TestRng;

    impl RandomSource for TestRng {
        fn fill(&self, buf: &mut [u8]) {
            buf.fill(0x42);
        }
    }

    #[test]
    fn lan_deduplicates_loopback_and_lan_ip_for_same_server() {
        let mut sb = ServerBrowser::new(Arc::new(TestRng));
        let mut host = TestHost {
            cfg: Config::default(),
            favs: Favorites::default(),
            now: 1000,
        };
        sb.refresh(TYPE_LAN, true, &mut host);

        let mut bc = NETADDR_ZEROED;
        bc.type_ = NETTYPE_IPV4 | NETTYPE_IPV6 | NETTYPE_LINK_BROADCAST;
        let token = sb.generate_token(&bc);

        let mut info = ServerInfo::default();
        info.type_ = SERVERINFO_EXTENDED;
        info.name = "Local Test".to_owned();
        info.map = "dm1".to_owned();
        info.game_type = "DDraceNetwork".to_owned();

        let lo = net_addr_from_str("127.0.0.1:8303").expect("loopback");
        let lan = net_addr_from_str("192.168.1.10:8303").expect("lan");
        let lo6 = net_addr_from_str("[::1]:8303").expect("loopback6");

        sb.on_server_info_update(&lo, token, &info, &mut host);
        sb.on_server_info_update(&lan, token, &info, &mut host);
        sb.on_server_info_update(&lo6, token, &info, &mut host);
        assert_eq!(sb.num_servers(), 1);
    }
}
