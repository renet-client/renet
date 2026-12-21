//! `engine/client/serverbrowser_http.{h,cpp}`: the server list from the HTTP
//! master servers (`CServerBrowserHttp`) and the choice of the fastest
//! master (`CChooseMaster`).

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use renet_net::addr::{NetAddr, net_addr_from_url};
use renet_net::random::RandomSource;

use crate::http::{Http, HttpLog, HttpRequest, HttpState, Timeout};
use crate::jobs::{Job, JobCore, JobPool, JobState};
use serde_json::Value;
use crate::serverinfo::{LOC_UNKNOWN, MAX_SERVER_ADDRESSES, ServerInfo, ServerInfo2};
use crate::storage::{IOFLAG_READ, Storage, TYPE_ALL};

/// `IServerBrowserHttp`: where the server browser gets its internet list.
pub trait ServerListSource {
    fn shutdown(&mut self);
    fn update(&mut self);
    fn is_refreshing(&self) -> bool;
    fn is_error(&self) -> bool;
    fn refresh(&mut self);
    /// `GetBestUrl` (`None` = `true` upstream).
    fn best_url(&self) -> Option<String>;
    fn num_servers(&self) -> usize;
    /// `Server(Index)`.
    fn server(&self, index: usize) -> ServerInfo;
}

/// `SanitizeAge`.
pub fn sanitize_age(age: Option<i64>) -> i32 {
    match age {
        Some(a) if (0..31415927).contains(&a) => a as i32,
        _ => 31415927,
    }
}

/// `ClassifyAge`.
pub fn classify_age(age_seconds: i32) -> i32 {
    (age_seconds >= 15) as i32
        + (age_seconds >= 60) as i32
        + (age_seconds >= 300) as i32
        + age_seconds / 3600
}

/// `secure_rand_below`.
pub fn secure_rand_below(random: &dyn RandomSource, below: i32) -> i32 {
    assert!(below > 0, "below must be positive");
    let mut mask = (below as u32).wrapping_sub(1);
    mask |= mask >> 1;
    mask |= mask >> 2;
    mask |= mask >> 4;
    mask |= mask >> 8;
    mask |= mask >> 16;
    loop {
        let mut b = [0u8; 4];
        random.fill(&mut b);
        let n = u32::from_ne_bytes(b) & mask;
        if (n as i32) < below {
            return n as i32;
        }
    }
}

/// `MAX_URLS`.
pub const MAX_URLS: usize = 16;

type Validator = fn(&Value) -> bool;

struct ChooseMasterData {
    best_index: AtomicI32,
    validator: Validator,
    urls: Vec<String>,
}

/// `m_pHead` and `m_pGet` of the running `CChooseMaster::CJob`.
type CurrentRequests = (Option<Arc<HttpRequest>>, Option<Arc<HttpRequest>>);

struct ChooseMasterJob {
    core: JobCore,
    data: Arc<ChooseMasterData>,
    http: Arc<Http>,
    random: Arc<dyn RandomSource>,
    current: Mutex<CurrentRequests>,
}

impl Job for ChooseMasterJob {
    fn core(&self) -> &JobCore {
        &self.core
    }

    fn abort(&self) -> bool {
        if !self.core.abort() {
            return false;
        }
        let cur = self.current.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(h) = &cur.0 {
            h.abort();
        }
        if let Some(g) = &cur.1 {
            g.abort();
        }
        true
    }

    fn run(&self) {
        let n = self.data.urls.len();
        let mut randomized: Vec<usize> = (0..n).collect();
        let mut i = 0usize;
        while (i as i64) <= n as i64 - 2 {
            let j = i + secure_rand_below(&*self.random, (n - i) as i32) as usize;
            randomized.swap(i, j);
            i += 1;
        }
        let timeout = Timeout::new(10000, 0, 8000, 10);
        let mut time_ms = vec![-1i32; n];
        let mut age_s = vec![sanitize_age(None); n];
        for i in 0..n {
            let url = &self.data.urls[randomized[i]];
            let mut head = HttpRequest::head(url);
            head.set_timeout(timeout);
            head.set_log_progress(HttpLog::Failure);
            let head = Arc::new(head);
            self.current.lock().unwrap_or_else(|e| e.into_inner()).0 = Some(head.clone());
            self.http.run(head.clone());
            head.wait();
            if head.state() == HttpState::Aborted || self.core.state() == JobState::Aborted {
                log::debug!(target: "serverbrowser_http", "master chooser aborted");
                return;
            }
            if head.state() != HttpState::Done {
                continue;
            }
            let start = Instant::now();
            let mut get = HttpRequest::get(url);
            get.set_timeout(timeout);
            get.set_log_progress(HttpLog::Failure);
            let get = Arc::new(get);
            self.current.lock().unwrap_or_else(|e| e.into_inner()).1 = Some(get.clone());
            self.http.run(get.clone());
            get.wait();
            let time = start.elapsed().as_millis() as i64;
            if get.state() == HttpState::Aborted || self.core.state() == JobState::Aborted {
                log::debug!(target: "serverbrowser_http", "master chooser aborted");
                return;
            }
            if get.state() != HttpState::Done {
                continue;
            }
            let Some(json) = get.result_json() else {
                continue;
            };
            if (self.data.validator)(&json) {
                continue;
            }
            let age = sanitize_age(get.result_age_seconds());
            log::info!(target: "serverbrowser_http", "found master, url='{url}' time={time}ms age={age}s");
            time_ms[i] = time as i32;
            age_s[i] = age;
        }
        let mut best_index: i32 = -1;
        let mut best_time = 0;
        let mut best_age = 0;
        for i in 0..n {
            if time_ms[i] < 0 {
                continue;
            }
            if best_index == -1
                || (classify_age(age_s[i]), time_ms[i]) < (classify_age(best_age), best_time)
            {
                best_time = time_ms[i];
                best_age = age_s[i];
                best_index = randomized[i] as i32;
            }
        }
        if best_index == -1 {
            log::error!(target: "serverbrowser_http", "WARNING: no usable masters found");
            return;
        }
        log::info!(
            target: "serverbrowser_http",
            "determined best master, url='{}' time={best_time}ms age={best_age}s",
            self.data.urls[best_index as usize]
        );
        self.data.best_index.store(best_index, Ordering::SeqCst);
    }
}

/// `CChooseMaster`.
pub struct ChooseMaster {
    jobs: Arc<JobPool>,
    http: Arc<Http>,
    random: Arc<dyn RandomSource>,
    previous_best_index: i32,
    data: Arc<ChooseMasterData>,
    job: Option<Arc<ChooseMasterJob>>,
}

impl ChooseMaster {
    fn new(
        jobs: Arc<JobPool>,
        http: Arc<Http>,
        random: Arc<dyn RandomSource>,
        validator: Validator,
        urls: Vec<String>,
        previous_best_index: i32,
    ) -> Self {
        assert!(urls.len() <= MAX_URLS, "too many master URLs");
        assert!(
            previous_best_index >= -1,
            "previous best index negative and not -1"
        );
        assert!(
            previous_best_index < urls.len() as i32,
            "previous best index too high"
        );
        let urls = urls
            .into_iter()
            .map(|u| crate::strutil::copy_trunc_str(&u, 256))
            .collect();
        ChooseMaster {
            jobs,
            http,
            random,
            previous_best_index,
            data: Arc::new(ChooseMasterData {
                best_index: AtomicI32::new(-1),
                validator,
                urls,
            }),
            job: None,
        }
    }

    fn best_index(&self) -> i32 {
        let b = self.data.best_index.load(Ordering::SeqCst);
        if b >= 0 { b } else { self.previous_best_index }
    }

    pub fn best_url(&self) -> Option<&str> {
        let i = self.best_index();
        if i < 0 {
            None
        } else {
            Some(&self.data.urls[i as usize])
        }
    }

    pub fn shutdown(&mut self) {
        if let Some(job) = self.job.take() {
            job.abort();
        }
    }

    pub fn reset(&mut self) {
        self.previous_best_index = -1;
        self.data.best_index.store(-1, Ordering::SeqCst);
    }

    pub fn is_refreshing(&self) -> bool {
        self.job.as_ref().is_some_and(|j| !j.core.done())
    }

    pub fn refresh(&mut self) {
        if self
            .job
            .as_ref()
            .is_none_or(|j| j.core.state() == JobState::Done)
        {
            let job = Arc::new(ChooseMasterJob {
                core: JobCore::new(),
                data: self.data.clone(),
                http: self.http.clone(),
                random: self.random.clone(),
                current: Mutex::new((None, None)),
            });
            job.core.set_abortable(true);
            self.jobs.add(job.clone());
            self.job = Some(job);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Done,
    WantRefresh,
    Refreshing,
    NoMaster,
}

/// `CServerBrowserHttp`.
pub struct ServerBrowserHttp {
    http: Arc<Http>,
    state: State,
    get_servers: Option<Arc<HttpRequest>>,
    choose_master: ChooseMaster,
    servers: Vec<ServerInfo>,
}

/// `DEFAULT_SERVERLIST_URLS`.
pub const DEFAULT_SERVERLIST_URLS: [&str; 4] = [
    "https://master1.ddnet.org/ddnet/15/servers.json",
    "https://master2.ddnet.org/ddnet/15/servers.json",
    "https://master3.ddnet.org/ddnet/15/servers.json",
    "https://master4.ddnet.org/ddnet/15/servers.json",
];

/// The master URLs: `ddnet-serverlist-urls.cfg` (up to 16 lines, any
/// storage path) or the defaults.
pub fn serverlist_urls(storage: &Storage) -> Vec<String> {
    let mut urls = Vec::new();
    if let Some((mut f, _)) = storage.open_file("ddnet-serverlist-urls.cfg", IOFLAG_READ, TYPE_ALL)
        && let Some(mut reader) =
            crate::storage::io_read_all(&mut f).and_then(renet_console::LineReader::open)
    {
        while let Some(line) = reader.next() {
            if urls.len() == MAX_URLS {
                break;
            }
            urls.push(String::from_utf8_lossy(line).into_owned());
        }
    }
    if urls.is_empty() {
        urls = DEFAULT_SERVERLIST_URLS
            .iter()
            .map(|s| s.to_string())
            .collect();
    }
    urls
}

impl ServerBrowserHttp {
    /// `CreateServerBrowserHttp`.
    pub fn new(
        jobs: Arc<JobPool>,
        storage: &Storage,
        http: Arc<Http>,
        random: Arc<dyn RandomSource>,
        previous_best_url: &str,
    ) -> Self {
        let urls = serverlist_urls(storage);
        let previous = urls
            .iter()
            .position(|u| u == previous_best_url)
            .map(|i| i as i32)
            .unwrap_or(-1);
        let choose_master = ChooseMaster::new(
            jobs,
            http.clone(),
            random,
            |j| parse(j).is_none(),
            urls,
            previous,
        );
        let mut s = ServerBrowserHttp {
            http,
            state: State::WantRefresh,
            get_servers: None,
            choose_master,
            servers: Vec::new(),
        };
        ServerListSource::refresh(&mut s);
        s
    }
}

impl ServerListSource for ServerBrowserHttp {
    fn shutdown(&mut self) {
        if let Some(r) = self.get_servers.take() {
            r.abort();
        }
        self.choose_master.shutdown();
    }

    fn update(&mut self) {
        match self.state {
            State::WantRefresh => {
                let Some(best) = self.choose_master.best_url() else {
                    if !self.choose_master.is_refreshing() {
                        log::error!(target: "serverbrowser_http", "no working serverlist URL found");
                        self.state = State::NoMaster;
                    }
                    return;
                };
                let mut req = HttpRequest::get(best);
                req.set_timeout(Timeout::new(10000, 0, 8000, 10));
                let req = Arc::new(req);
                self.http.run(req.clone());
                self.get_servers = Some(req);
                self.state = State::Refreshing;
            }
            State::Refreshing => {
                if !self.get_servers.as_ref().is_some_and(|r| r.done()) {
                    return;
                }
                self.state = State::Done;
                let req = self.get_servers.take().expect("request");
                let json = if req.state() == HttpState::Done {
                    req.result_json()
                } else {
                    None
                };
                let parsed = json.as_ref().and_then(parse);
                match parsed {
                    None => {
                        log::error!(target: "serverbrowser_http", "failed getting serverlist, trying to find best URL");
                        self.choose_master.reset();
                        self.choose_master.refresh();
                    }
                    Some(servers) => {
                        self.servers = servers;
                        let age = sanitize_age(req.result_age_seconds());
                        if age > 300 {
                            log::info!(target: "serverbrowser_http", "got stale serverlist, age={age}s, trying to find best URL");
                            self.choose_master.refresh();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn is_refreshing(&self) -> bool {
        self.state != State::Done && self.state != State::NoMaster
    }

    fn is_error(&self) -> bool {
        self.state == State::NoMaster
    }

    fn refresh(&mut self) {
        if matches!(
            self.state,
            State::WantRefresh | State::Refreshing | State::NoMaster
        ) {
            if self.state == State::NoMaster {
                self.state = State::WantRefresh;
            }
            self.choose_master.refresh();
        }
        if self.state == State::Done {
            self.state = State::WantRefresh;
        }
        self.update();
    }

    fn best_url(&self) -> Option<String> {
        self.choose_master.best_url().map(str::to_string)
    }

    fn num_servers(&self) -> usize {
        self.servers.len()
    }

    fn server(&self, index: usize) -> ServerInfo {
        self.servers[index].clone()
    }
}

/// `ServerbrowserParseUrl`: a URL with a port.
fn parse_url(url: &str) -> Option<NetAddr> {
    match net_addr_from_url(url) {
        Ok(u) if u.addr.port != 0 => Some(u.addr),
        _ => None,
    }
}

/// `CServerBrowserHttp::Parse`: the servers of a `servers.json`, `None` if
/// the document is malformed (servers with invalid info are skipped).
pub fn parse(json: &Value) -> Option<Vec<ServerInfo>> {
    let servers = json.get("servers").and_then(Value::as_array)?;
    let mut out = Vec::with_capacity(servers.len());
    for server in servers {
        let addresses = server.get("addresses").and_then(Value::as_array)?;
        let info = server.get("info")?;
        let location = server.get("location");
        let parsed_location = match location {
            None => LOC_UNKNOWN,
            Some(v) => ServerInfo::parse_location(v.as_str()?)?,
        };
        let Some(parsed_info) = ServerInfo2::from_json(info) else {
            continue;
        };
        let mut set_info = parsed_info.to_server_info();
        set_info.location = parsed_location;
        set_info.num_addresses = 0;
        let mut got_version6 = false;
        for a in addresses {
            let s = a.as_str()?;
            if s.starts_with("tw-0.6+udp://") {
                got_version6 = true;
                break;
            }
        }
        for a in addresses {
            let s = a.as_str()?;
            if got_version6 && s.starts_with("tw-0.7+udp://") {
                continue;
            }
            let Some(addr) = parse_url(s) else {
                continue;
            };
            if (set_info.num_addresses as usize) < MAX_SERVER_ADDRESSES {
                set_info.addresses[set_info.num_addresses as usize] = addr;
                set_info.num_addresses += 1;
            }
        }
        if set_info.num_addresses > 0 {
            out.push(set_info);
        }
    }
    Some(out)
}
