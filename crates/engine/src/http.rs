//! `engine/http.{h,cpp}` (`IHttpRequest`, helpers) and
//! `engine/shared/http_curl.{h,cpp}` (`CHttpRequestCurl`, `CHttpCurl`): HTTP
//! requests run on one libcurl multi handle in a background thread.
//!
//! The config variables the C++ reads from `g_Config` while setting up a
//! request (`dbg_http`, `http_allow_insecure`, `bindaddr`) are passed in as
//! [`HttpConfig`] (see [`Http::set_config`]).

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::CString;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use curl::easy::{Easy2, Handler, InfoType, List, WriteError};
use curl::multi::{Easy2Handle, Multi, MultiWaker};
use sha2::{Digest, Sha256};

use crate::parse_json;
use crate::storage::{self, IOFLAG_READ, IOFLAG_WRITE, Storage};

/// `GAME_RELEASE_VERSION`.
pub const GAME_RELEASE_VERSION: &str = "20.4";

/// `CONF_PLATFORM_STRING`.
pub const CONF_PLATFORM_STRING: &str = if cfg!(all(windows, target_pointer_width = "64")) {
    "win64"
} else if cfg!(windows) {
    "win32"
} else if cfg!(target_os = "freebsd") {
    "freebsd"
} else if cfg!(target_os = "netbsd") {
    "netbsd"
} else if cfg!(target_os = "openbsd") {
    "openbsd"
} else if cfg!(target_os = "android") {
    "android"
} else if cfg!(target_os = "linux") {
    "linux"
} else if cfg!(target_os = "ios") {
    "ios"
} else if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(target_os = "solaris") {
    "solaris"
} else if cfg!(target_os = "haiku") {
    "haiku"
} else {
    "unknown"
};

/// `CONF_ARCH_STRING`.
pub const CONF_ARCH_STRING: &str = if cfg!(target_arch = "x86") {
    "ia32"
} else if cfg!(target_arch = "x86_64") {
    "amd64"
} else if cfg!(any(target_arch = "powerpc", target_arch = "powerpc64")) {
    "ppc"
} else if cfg!(target_arch = "sparc64") {
    "sparc"
} else if cfg!(target_arch = "arm") {
    "arm"
} else if cfg!(target_arch = "aarch64") {
    "arm64"
} else if cfg!(target_arch = "wasm32") {
    "wasm32"
} else {
    "unknown"
};

/// `IHttpRequest::USER_AGENT_STRING`: `DDNet 20.4 (linux; amd64)`.
pub fn user_agent() -> String {
    format!("DDNet {GAME_RELEASE_VERSION} ({CONF_PLATFORM_STRING}; {CONF_ARCH_STRING})")
}

/// `EHttpState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HttpState {
    Error = -1,
    Queued = 0,
    Running = 1,
    Done = 2,
    Aborted = 3,
}

impl HttpState {
    fn from_i32(v: i32) -> HttpState {
        match v {
            -1 => HttpState::Error,
            0 => HttpState::Queued,
            1 => HttpState::Running,
            2 => HttpState::Done,
            _ => HttpState::Aborted,
        }
    }
}

/// `HTTPLOG`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum HttpLog {
    None,
    Failure,
    #[default]
    All,
}

/// `IPRESOLVE`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IpResolve {
    #[default]
    Whatever,
    V4,
    V6,
}

/// `CTimeout` (all values 0 = no limit).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timeout {
    pub connect_timeout_ms: i64,
    pub timeout_ms: i64,
    pub low_speed_limit: i64,
    pub low_speed_time: i64,
}

impl Timeout {
    pub const fn new(
        connect_timeout_ms: i64,
        timeout_ms: i64,
        low_speed_limit: i64,
        low_speed_time: i64,
    ) -> Self {
        Timeout {
            connect_timeout_ms,
            timeout_ms,
            low_speed_limit,
            low_speed_time,
        }
    }
}

/// `IHttpRequest::IProgressCallback`. Called from the HTTP thread.
pub trait ProgressCallback: Send + Sync {
    fn on_progress(&self);
    fn on_completion(&self, state: HttpState);
}

/// The `g_Config` values the HTTP thread reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpConfig {
    /// `dbg_http`
    pub dbg_http: bool,
    /// `http_allow_insecure`
    pub http_allow_insecure: bool,
    /// `bindaddr`
    pub bindaddr: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RequestType {
    Get,
    Head,
    Post,
    PostJson,
}

impl RequestType {
    fn as_str(self) -> &'static str {
        match self {
            RequestType::Get => "GET",
            RequestType::Head => "HEAD",
            RequestType::Post | RequestType::PostJson => "POST",
        }
    }
}

#[derive(Default)]
struct Runtime {
    if_modified_since: i64,
    sha_ctx: Option<Sha256>,
    actual_sha256: Option<[u8; 32]>,
    response_length: u64,
    status_code: i32,
    result_date: Option<i64>,
    result_last_modified: Option<i64>,
    buffer: Vec<u8>,
    file: Option<File>,
    response_headers_ended: bool,
    err: String,
}

/// `IHttpRequest` / `CHttpRequestCurl`. Configure it with the builder-style
/// methods, wrap it in an `Arc` and hand it to [`Http::run`]; the state,
/// progress and results are then read through the `Arc`.
pub struct HttpRequest {
    url: String,
    ty: RequestType,
    body: Vec<u8>,
    timeout: Timeout,
    max_response_size: i64,
    log_progress: HttpLog,
    skip_by_file_time: bool,
    ip_resolve: IpResolve,
    fail_on_error_status: bool,
    expected_sha256: Option<[u8; 32]>,
    headers: Vec<String>,
    write_to_memory: bool,
    write_to_file: bool,
    dest: String,
    dest_absolute: String,
    dest_absolute_tmp: String,
    progress_callback: Option<Arc<dyn ProgressCallback>>,

    validate_before_overwrite: AtomicBool,
    rt: Mutex<Runtime>,
    size: AtomicU64,
    current: AtomicU64,
    progress: AtomicI32,
    state: AtomicI32,
    abort: AtomicBool,
    wait_mutex: Mutex<()>,
    wait_cond: Condvar,
}

impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpRequest")
            .field("url", &self.url)
            .field("state", &self.state())
            .finish()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn sha256_hex(d: &[u8; 32]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

impl HttpRequest {
    /// `CreateHttpRequest` / `HttpGet`.
    pub fn new(url: &str) -> HttpRequest {
        HttpRequest {
            url: crate::strutil::copy_trunc_str(url, 256),
            ty: RequestType::Get,
            body: Vec::new(),
            timeout: Timeout::default(),
            max_response_size: -1,
            log_progress: HttpLog::All,
            skip_by_file_time: true,
            ip_resolve: IpResolve::Whatever,
            fail_on_error_status: true,
            expected_sha256: None,
            headers: Vec::new(),
            write_to_memory: true,
            write_to_file: false,
            dest: String::new(),
            dest_absolute: String::new(),
            dest_absolute_tmp: String::new(),
            progress_callback: None,
            validate_before_overwrite: AtomicBool::new(false),
            rt: Mutex::new(Runtime {
                if_modified_since: -1,
                sha_ctx: Some(Sha256::new()),
                ..Default::default()
            }),
            size: AtomicU64::new(0f64.to_bits()),
            current: AtomicU64::new(0f64.to_bits()),
            progress: AtomicI32::new(0),
            state: AtomicI32::new(HttpState::Queued as i32),
            abort: AtomicBool::new(false),
            wait_mutex: Mutex::new(()),
            wait_cond: Condvar::new(),
        }
    }

    /// `HttpHead`.
    pub fn head(url: &str) -> HttpRequest {
        let mut r = Self::new(url);
        r.set_head();
        r
    }

    /// `HttpGet`.
    pub fn get(url: &str) -> HttpRequest {
        Self::new(url)
    }

    /// `HttpGetFile`: to a file only, 4 s connect timeout, 500 B/s for 5 s.
    pub fn get_file(
        url: &str,
        storage: &Storage,
        output_file: &str,
        storage_type: i32,
    ) -> HttpRequest {
        let mut r = Self::new(url);
        r.write_to_file(storage, output_file, storage_type);
        r.set_timeout(Timeout::new(4000, 0, 500, 5));
        r
    }

    /// `HttpGetBoth`: to a file and memory.
    pub fn get_both(
        url: &str,
        storage: &Storage,
        output_file: &str,
        storage_type: i32,
    ) -> HttpRequest {
        let mut r = Self::new(url);
        r.write_to_file_and_memory(storage, output_file, storage_type);
        r.set_timeout(Timeout::new(4000, 0, 500, 5));
        r
    }

    /// `HttpPost`.
    pub fn post(url: &str, data: &[u8]) -> HttpRequest {
        let mut r = Self::new(url);
        r.set_post(data);
        r.set_timeout(Timeout::new(4000, 15000, 500, 5));
        r
    }

    /// `HttpPostJson`.
    pub fn post_json(url: &str, json: &str) -> HttpRequest {
        let mut r = Self::new(url);
        r.set_post_json(json);
        r.set_timeout(Timeout::new(4000, 15000, 500, 5));
        r
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// `Timeout`.
    pub fn set_timeout(&mut self, timeout: Timeout) {
        self.timeout = timeout;
    }
    /// `MaxResponseSize`.
    pub fn set_max_response_size(&mut self, size: i64) {
        self.max_response_size = size;
    }
    /// `LogProgress`.
    pub fn set_log_progress(&mut self, log: HttpLog) {
        self.log_progress = log;
    }
    /// `SkipByFileTime`: send `If-Modified-Since` with the local file's time.
    pub fn set_skip_by_file_time(&mut self, skip: bool) {
        self.skip_by_file_time = skip;
    }
    /// `IpResolve`.
    pub fn set_ip_resolve(&mut self, r: IpResolve) {
        self.ip_resolve = r;
    }
    /// `FailOnErrorStatus`.
    pub fn set_fail_on_error_status(&mut self, fail: bool) {
        self.fail_on_error_status = fail;
    }
    /// `ValidateBeforeOverwrite`.
    pub fn set_validate_before_overwrite(&mut self, v: bool) {
        self.validate_before_overwrite.store(v, Ordering::SeqCst);
    }
    /// `ExpectSha256`.
    pub fn expect_sha256(&mut self, sha256: [u8; 32]) {
        self.expected_sha256 = Some(sha256);
    }
    /// `SetProgressCallback`.
    pub fn set_progress_callback(&mut self, cb: Arc<dyn ProgressCallback>) {
        self.progress_callback = Some(cb);
    }

    /// `WriteToMemory`.
    pub fn write_to_memory(&mut self) {
        self.write_to_memory = true;
        self.write_to_file = false;
    }

    /// `WriteToFile`: storage type `-2` means the binary directory.
    pub fn write_to_file(&mut self, storage: &Storage, dest: &str, storage_type: i32) {
        self.write_to_memory = false;
        self.write_to_file = true;
        self.dest = crate::strutil::copy_trunc_str(dest, storage::IO_MAX_PATH_LENGTH);
        self.dest_absolute = if storage_type == -2 {
            storage.get_binary_path(&self.dest)
        } else {
            storage.get_complete_path(storage_type, &self.dest)
        };
        self.dest_absolute_tmp = Storage::format_tmp_path(&self.dest_absolute);
    }

    /// `WriteToFileAndMemory`.
    pub fn write_to_file_and_memory(&mut self, storage: &Storage, dest: &str, storage_type: i32) {
        self.write_to_file(storage, dest, storage_type);
        self.write_to_memory = true;
    }

    /// `Head`.
    pub fn set_head(&mut self) {
        self.ty = RequestType::Head;
    }

    /// `Post`.
    pub fn set_post(&mut self, data: &[u8]) {
        self.ty = RequestType::Post;
        self.body = data.to_vec();
    }

    /// `PostJson`.
    pub fn set_post_json(&mut self, json: &str) {
        self.ty = RequestType::PostJson;
        self.body = crate::strutil::cstr(json.as_bytes()).to_vec();
    }

    /// `Header("Name: value")`.
    pub fn header(&mut self, name_colon_value: &str) {
        self.headers.push(name_colon_value.to_string());
    }

    /// `HeaderString`.
    pub fn header_string(&mut self, name: &str, value: &str) {
        let h = crate::strutil::copy_trunc_str(&format!("{name}: {value}"), 256);
        self.header(&h);
    }

    /// `HeaderInt`.
    pub fn header_int(&mut self, name: &str, value: i32) {
        let h = crate::strutil::copy_trunc_str(&format!("{name}: {value}"), 256);
        self.header(&h);
    }

    /// `Dest`: the destination file if writing to a file.
    pub fn dest(&self) -> Option<&str> {
        if self.write_to_file {
            Some(&self.dest)
        } else {
            None
        }
    }

    pub fn current(&self) -> f64 {
        f64::from_bits(self.current.load(Ordering::Relaxed))
    }
    pub fn size(&self) -> f64 {
        f64::from_bits(self.size.load(Ordering::Relaxed))
    }
    pub fn progress(&self) -> i32 {
        self.progress.load(Ordering::Relaxed)
    }
    pub fn state(&self) -> HttpState {
        HttpState::from_i32(self.state.load(Ordering::SeqCst))
    }
    /// `Done`: neither queued nor running.
    pub fn done(&self) -> bool {
        !matches!(self.state(), HttpState::Queued | HttpState::Running)
    }
    /// `Abort`: the transfer stops at its next progress callback.
    pub fn abort(&self) {
        self.abort.store(true, Ordering::SeqCst);
    }
    pub fn is_abort_requested(&self) -> bool {
        self.abort.load(Ordering::SeqCst)
    }

    /// `Wait`: blocks until the request is done.
    pub fn wait(&self) {
        let mut g = lock(&self.wait_mutex);
        while !self.done() {
            g = self.wait_cond.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn set_state(&self, state: HttpState) {
        {
            let _g = lock(&self.wait_mutex);
            self.state.store(state as i32, Ordering::SeqCst);
        }
        self.wait_cond.notify_all();
    }

    /// `OnValidation`: after `ValidateBeforeOverwrite`, moves the temporary
    /// file into place (`true`) or deletes it (`false`).
    ///
    /// # Panics
    /// Without `ValidateBeforeOverwrite`.
    pub fn on_validation(&self, success: bool) {
        assert!(
            self.validate_before_overwrite.swap(false, Ordering::SeqCst),
            "this function is illegal to call without having set ValidateBeforeOverwrite"
        );
        let status = lock(&self.rt).status_code;
        let if_modified_since = lock(&self.rt).if_modified_since;
        if success {
            if status == 304 {
                if if_modified_since < 0 {
                    log::error!(target: "http", "got unexpected '304 Not Modified' status: {}", self.dest);
                    self.state.store(HttpState::Error as i32, Ordering::SeqCst);
                }
                storage::fs_remove(&self.dest_absolute_tmp);
                return;
            }
            if !storage::fs_rename(&self.dest_absolute_tmp, &self.dest_absolute) {
                log::error!(target: "http", "i/o error, cannot move file: {}", self.dest);
                self.state.store(HttpState::Error as i32, Ordering::SeqCst);
                storage::fs_remove(&self.dest_absolute_tmp);
            }
        } else {
            self.state.store(HttpState::Error as i32, Ordering::SeqCst);
            storage::fs_remove(&self.dest_absolute_tmp);
        }
    }

    /// `Result`: the response body.
    ///
    /// # Panics
    /// When the request is not done or not written to memory.
    pub fn result(&self) -> Vec<u8> {
        assert!(self.state() == HttpState::Done, "Request not done");
        assert!(
            self.write_to_memory,
            "Result only usable when written to memory"
        );
        let rt = lock(&self.rt);
        rt.buffer[..rt.response_length as usize].to_vec()
    }

    /// `ResultJson`: parses the response body as JSON.
    pub fn result_json(&self) -> Option<serde_json::Value> {
        parse_json(&self.result()).ok()
    }

    /// `ResultSha256`.
    pub fn result_sha256(&self) -> [u8; 32] {
        assert!(self.state() == HttpState::Done, "Request not done");
        lock(&self.rt).actual_sha256.expect("Result SHA256 missing")
    }

    /// `StatusCode`.
    pub fn status_code(&self) -> i32 {
        assert!(self.state() == HttpState::Done, "Request not done");
        lock(&self.rt).status_code
    }

    /// `ResultAgeSeconds`: `Date` minus `Last-Modified`.
    pub fn result_age_seconds(&self) -> Option<i64> {
        assert!(self.state() == HttpState::Done, "Request not done");
        let rt = lock(&self.rt);
        Some(rt.result_date? - rt.result_last_modified?)
    }

    /// `ResultLastModified`.
    pub fn result_last_modified(&self) -> Option<i64> {
        assert!(self.state() == HttpState::Done, "Request not done");
        lock(&self.rt).result_last_modified
    }

    fn should_skip_request(&self) -> bool {
        if self.write_to_file
            && let Some(expected) = self.expected_sha256
            && let Some(actual) = calculate_sha256(&self.dest_absolute)
            && actual == expected
        {
            log::debug!(target: "http", "skipping download because expected file already exists: {}", self.dest);
            return true;
        }
        false
    }

    fn before_init(&self) -> bool {
        if self.write_to_file {
            let mut rt = lock(&self.rt);
            if self.skip_by_file_time
                && let Some((_, modified)) = storage::fs_file_time(&self.dest_absolute)
            {
                rt.if_modified_since = modified;
            }
            if !storage::fs_makedir_rec_for(&self.dest_absolute_tmp) {
                log::error!(target: "http", "i/o error, cannot create folder for: {}", self.dest);
                return false;
            }
            rt.file = storage::io_open(&self.dest_absolute_tmp, IOFLAG_WRITE);
            if rt.file.is_none() {
                log::error!(target: "http", "i/o error, cannot open file: {}", self.dest);
                return false;
            }
        }
        true
    }

    /// `OnData`: the number of bytes taken (less aborts the transfer).
    fn on_data(&self, data: &[u8]) -> usize {
        let mut rt = lock(&self.rt);
        if self.max_response_size >= 0
            && rt.response_length + data.len() as u64 > self.max_response_size as u64
        {
            return 0;
        }
        if data.is_empty() {
            return 0;
        }
        if let Some(ctx) = rt.sha_ctx.as_mut() {
            ctx.update(data);
        }
        let mut result = data.len();
        if self.write_to_memory {
            let len = rt.response_length as usize;
            rt.buffer.truncate(len);
            rt.buffer.extend_from_slice(data);
        }
        if self.write_to_file
            && let Some(f) = rt.file.as_mut()
            && f.write_all(data).is_err()
        {
            result = 0;
        }
        rt.response_length += data.len() as u64;
        result
    }

    /// `CHttpRequestCurl::OnHeader`.
    fn on_header(&self, header: &[u8]) {
        let mut rt = lock(&self.rt);
        if header.len() <= 1 || header == b"\r\n" {
            rt.response_headers_ended = true;
            return;
        }
        if rt.response_headers_ended {
            // redirect, clear old headers
            rt.response_headers_ended = false;
            rt.result_date = None;
            rt.result_last_modified = None;
        }
        let value_of = |prefix: &[u8]| -> Option<i64> {
            if header.len() > prefix.len() && header[..prefix.len()].eq_ignore_ascii_case(prefix) {
                let value = &header[prefix.len()..header.len() - 1];
                let value = &value[..value.len().min(127)];
                curl_getdate(value)
            } else {
                None
            }
        };
        if let Some(v) = value_of(b"Date: ") {
            rt.result_date = Some(v);
        }
        if let Some(v) = value_of(b"Last-Modified: ") {
            rt.result_last_modified = Some(v);
        }
    }

    fn on_progress(&self, dl_total: f64, dl_curr: f64) -> bool {
        self.current.store(dl_curr.to_bits(), Ordering::Relaxed);
        self.size.store(dl_total.to_bits(), Ordering::Relaxed);
        let p = if dl_total == 0.0 {
            0
        } else {
            ((100.0 * dl_curr) / dl_total) as i32
        };
        self.progress.store(p, Ordering::Relaxed);
        if let Some(cb) = &self.progress_callback {
            cb.on_progress();
        }
        !self.is_abort_requested()
    }

    /// `CHttpRequestCurl::OnCompletionInternal` + `IHttpRequest::OnCompletionInternal`.
    fn on_completion_curl(
        &self,
        status_code: Option<i32>,
        result: Result<(), (u32, String)>,
        cfg: &HttpConfig,
    ) {
        if let Some(code) = status_code {
            lock(&self.rt).status_code = code;
        }
        let state = match result {
            Err((code, msg)) => {
                if cfg.dbg_http || self.log_progress >= HttpLog::Failure {
                    log::error!(target: "http", "{} failed. libcurl error ({code}): {msg}", self.url);
                }
                if code == curl_sys::CURLE_ABORTED_BY_CALLBACK {
                    HttpState::Aborted
                } else {
                    HttpState::Error
                }
            }
            Ok(()) => {
                if cfg.dbg_http || self.log_progress >= HttpLog::All {
                    log::info!(target: "http", "task done: {}", self.url);
                }
                HttpState::Done
            }
        };
        self.on_completion(state, cfg);
    }

    fn on_completion(&self, mut state: HttpState, cfg: &HttpConfig) {
        let mut rt = lock(&self.rt);
        if state == HttpState::Done {
            let actual: [u8; 32] = rt.sha_ctx.take().unwrap_or_default().finalize().into();
            rt.actual_sha256 = Some(actual);
            if let Some(expected) = self.expected_sha256
                && actual != expected
            {
                if cfg.dbg_http || self.log_progress >= HttpLog::Failure {
                    log::error!(target: "http", "SHA256 mismatch: got={}, expected={}, url={}", sha256_hex(&actual), sha256_hex(&expected), self.url);
                }
                state = HttpState::Error;
            }
        }
        if self.write_to_file {
            // io_close: `File` writes are unbuffered, so closing cannot fail.
            drop(rt.file.take());
            if state == HttpState::Error || state == HttpState::Aborted {
                storage::fs_remove(&self.dest_absolute_tmp);
            } else if rt.status_code == 304 {
                storage::fs_remove(&self.dest_absolute_tmp);
                if rt.if_modified_since < 0 {
                    log::error!(target: "http", "got unexpected '304 Not Modified' status: {}", self.dest);
                    state = HttpState::Error;
                } else if self.write_to_memory {
                    rt.buffer.clear();
                    rt.response_length = 0;
                    match storage::io_open(&self.dest_absolute, IOFLAG_READ)
                        .and_then(|mut f| storage::io_read_all(&mut f))
                    {
                        Some(data) => {
                            rt.response_length = data.len() as u64;
                            rt.buffer = data;
                        }
                        None => {
                            log::error!(target: "http", "i/o error, cannot read existing file: {}", self.dest);
                            state = HttpState::Error;
                        }
                    }
                }
            } else if !self.validate_before_overwrite.load(Ordering::SeqCst)
                && !storage::fs_rename(&self.dest_absolute_tmp, &self.dest_absolute)
            {
                log::error!(target: "http", "i/o error, cannot move file: {}", self.dest);
                state = HttpState::Error;
                storage::fs_remove(&self.dest_absolute_tmp);
            }
        }
        drop(rt);
        if let Some(cb) = &self.progress_callback {
            cb.on_completion(state);
        }
        self.set_state(state);
    }
}

impl Drop for HttpRequest {
    fn drop(&mut self) {
        if self.state() == HttpState::Done && self.validate_before_overwrite.load(Ordering::SeqCst)
        {
            self.on_validation(false);
        }
    }
}

fn calculate_sha256(path: &str) -> Option<[u8; 32]> {
    use std::io::Read;
    let mut f = storage::io_open(path, IOFLAG_READ)?;
    let mut sha = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).unwrap_or(0);
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
    }
    Some(sha.finalize().into())
}

/// `curl_getdate`.
pub fn curl_getdate(value: &[u8]) -> Option<i64> {
    let c = CString::new(
        value
            .iter()
            .copied()
            .take_while(|&b| b != 0)
            .collect::<Vec<u8>>(),
    )
    .ok()?;
    // SAFETY: `c` is a valid NUL-terminated string; a null `now` is allowed.
    let v = unsafe { curl_sys::curl_getdate(c.as_ptr(), std::ptr::null()) };
    if v == -1 { None } else { Some(v as i64) }
}

/// `EscapeUrl`: `curl_easy_escape` (every byte except `A-Za-z0-9-._~`
/// percent-encoded), cut to `size - 1` bytes.
pub fn escape_url(size: usize, s: &str) -> String {
    let mut out = String::new();
    for &b in crate::strutil::cstr(s.as_bytes()) {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out.truncate(size.saturating_sub(1));
    out
}

/// The handler the curl easy handle calls back into.
struct Transfer {
    req: Arc<HttpRequest>,
}

impl Handler for Transfer {
    fn write(&mut self, data: &[u8]) -> Result<usize, WriteError> {
        Ok(self.req.on_data(data))
    }

    fn header(&mut self, data: &[u8]) -> bool {
        self.req.on_header(data);
        true
    }

    fn progress(&mut self, dltotal: f64, dlnow: f64, _ultotal: f64, _ulnow: f64) -> bool {
        self.req.on_progress(dltotal, dlnow)
    }

    fn debug(&mut self, kind: InfoType, mut data: &[u8]) {
        let c = match kind {
            InfoType::Text => '*',
            InfoType::HeaderOut => '<',
            InfoType::HeaderIn => '>',
            _ => return,
        };
        while let Some(end) = data.iter().position(|&b| b == b'\n') {
            log::debug!(target: "curl", "{c} {}", String::from_utf8_lossy(&data[..end]));
            data = &data[end + 1..];
        }
    }
}

fn set_protocols(easy: &mut Easy2<Transfer>, protocols: i64) {
    // CURLOPT_PROTOCOLS is not wrapped by the curl crate.
    // SAFETY: valid easy handle, option takes a long.
    unsafe {
        curl_sys::curl_easy_setopt(
            easy.raw(),
            curl_sys::CURLOPT_PROTOCOLS,
            protocols as std::os::raw::c_long,
        );
    }
}

fn configure(req: &Arc<HttpRequest>, cfg: &HttpConfig) -> Option<Easy2<Transfer>> {
    if !req.before_init() {
        return None;
    }
    let mut easy = Easy2::new(Transfer { req: req.clone() });
    let r: Result<(), curl::Error> = (|| {
        if cfg.dbg_http {
            easy.verbose(true)?;
        }
        let mut protocols = curl_sys::CURLPROTO_HTTPS as i64;
        if cfg.http_allow_insecure {
            protocols |= curl_sys::CURLPROTO_HTTP as i64;
        }
        let t = req.timeout;
        easy.connect_timeout(Duration::from_millis(t.connect_timeout_ms.max(0) as u64))?;
        easy.timeout(Duration::from_millis(t.timeout_ms.max(0) as u64))?;
        easy.low_speed_limit(t.low_speed_limit.max(0) as u32)?;
        easy.low_speed_time(Duration::from_secs(t.low_speed_time.max(0) as u64))?;
        if req.max_response_size >= 0 {
            easy.max_filesize(req.max_response_size as u64)?;
        }
        let ims = lock(&req.rt).if_modified_since;
        if ims >= 0 {
            easy.time_value(ims)?;
            easy.time_condition(curl::easy::TimeCondition::IfModifiedSince)?;
        }
        set_protocols(&mut easy, protocols);
        easy.follow_location(true)?;
        easy.max_redirections(4)?;
        if req.fail_on_error_status {
            easy.fail_on_error(true)?;
        }
        easy.url(&req.url)?;
        easy.signal(false)?;
        easy.useragent(&user_agent())?;
        easy.accept_encoding("")?;
        easy.progress(true)?;
        easy.ip_resolve(match req.ip_resolve {
            IpResolve::V4 => curl::easy::IpResolve::V4,
            IpResolve::V6 => curl::easy::IpResolve::V6,
            IpResolve::Whatever => curl::easy::IpResolve::Any,
        })?;
        if !cfg.bindaddr.is_empty() {
            easy.interface(&cfg.bindaddr)?;
        }
        if curl::Version::get().version_num() < 0x074400 {
            easy.forbid_reuse(true)?;
        }
        if cfg!(target_os = "android") {
            let ca_blob = android_ca_bundle();
            if !ca_blob.is_empty() {
                easy.ssl_cainfo_blob(ca_blob)?;
            } else {
                easy.capath("/system/etc/security/cacerts")?;
            }
        }
        let mut headers = req.headers.clone();
        match req.ty {
            RequestType::Get => {}
            RequestType::Head => easy.nobody(true)?,
            RequestType::Post | RequestType::PostJson => {
                headers.push(if req.ty == RequestType::PostJson {
                    "Content-Type: application/json".into()
                } else {
                    "Content-Type:".into()
                });
                easy.post(true)?;
                easy.post_field_size(req.body.len() as u64)?;
                easy.post_fields_copy(&req.body)?;
            }
        }
        if !headers.is_empty() {
            let mut list = List::new();
            for h in &headers {
                list.append(h)?;
            }
            easy.http_headers(list)?;
        }
        Ok(())
    })();
    r.ok()?;
    Some(easy)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EngineState {
    Uninitialized,
    Running,
    Error,
}

struct Locked {
    state: EngineState,
    pending: VecDeque<Arc<HttpRequest>>,
}

struct Shared {
    lock: Mutex<Locked>,
    cond_init: Condvar,
    shutdown: AtomicBool,
    waker: Mutex<Option<MultiWaker>>,
    config: Mutex<HttpConfig>,
    shutdown_delay: Duration,
}

impl Shared {
    fn wake(&self) {
        if let Some(w) = lock(&self.waker).as_ref() {
            let _ = w.wakeup();
        }
    }
}

/// `CHttpCurl` (`IEngineHttp`).
pub struct Http {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Http {
    /// `Init`: starts the HTTP thread; `None` if libcurl failed to start.
    /// `shutdown_delay` is how long running requests may continue after
    /// [`Http::shutdown`].
    pub fn init(shutdown_delay: Duration, config: HttpConfig) -> Option<Http> {
        let shared = Arc::new(Shared {
            lock: Mutex::new(Locked {
                state: EngineState::Uninitialized,
                pending: VecDeque::new(),
            }),
            cond_init: Condvar::new(),
            shutdown: AtomicBool::new(false),
            waker: Mutex::new(None),
            config: Mutex::new(config),
            shutdown_delay,
        });
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("http".into())
            .spawn(move || run_loop(&s))
            .ok()?;
        let mut http = Http {
            shared,
            thread: Some(thread),
        };
        let mut g = lock(&http.shared.lock);
        while g.state == EngineState::Uninitialized {
            g = http
                .shared
                .cond_init
                .wait(g)
                .unwrap_or_else(|e| e.into_inner());
        }
        let ok = g.state == EngineState::Running;
        drop(g);
        if !ok {
            if let Some(t) = http.thread.take() {
                let _ = t.join();
            }
            return None;
        }
        Some(http)
    }

    /// Updates the config values read when the next requests are set up.
    pub fn set_config(&self, config: HttpConfig) {
        *lock(&self.shared.config) = config;
    }

    /// `Run`: queues the request.
    pub fn run(&self, req: Arc<HttpRequest>) {
        let mut g = lock(&self.shared.lock);
        if self.shared.shutdown.load(Ordering::SeqCst) || g.state == EngineState::Error {
            drop(g);
            lock(&req.rt).err = "Shutting down".into();
            let cfg = lock(&self.shared.config).clone();
            req.on_completion_curl(
                None,
                Err((curl_sys::CURLE_ABORTED_BY_CALLBACK, "Shutting down".into())),
                &cfg,
            );
            return;
        }
        g.pending.push_back(req);
        drop(g);
        self.shared.wake();
    }

    /// `HasIpresolveBug`: curl < 7.77.0.
    pub fn has_ipresolve_bug(&self) -> bool {
        curl::Version::get().version_num() < 0x074d00
    }

    /// `Shutdown`: lets the running requests finish within the shutdown
    /// delay, then aborts the rest.
    pub fn shutdown(&self) {
        let g = lock(&self.shared.lock);
        if self.shared.shutdown.load(Ordering::SeqCst) || g.state != EngineState::Running {
            return;
        }
        self.shared.shutdown.store(true, Ordering::SeqCst);
        drop(g);
        self.shared.wake();
    }
}

impl Drop for Http {
    fn drop(&mut self) {
        if let Some(t) = self.thread.take() {
            self.shutdown();
            let _ = t.join();
        }
    }
}

fn curl_error(e: &curl::Error) -> (u32, String) {
    let msg = e
        .extra_description()
        .map(str::to_string)
        .unwrap_or_else(|| e.description().to_string());
    (e.code(), msg)
}

fn run_loop(shared: &Shared) {
    curl::init();
    let multi = Multi::new();
    *lock(&shared.waker) = Some(multi.waker());
    log::info!(target: "http", "libcurl version {} (compiled = {})", curl::Version::get().version(), curl::Version::get().version());
    {
        let mut g = lock(&shared.lock);
        g.state = EngineState::Running;
        shared.cond_init.notify_all();
    }
    let mut next_timeout = Duration::from_millis(i32::MAX as u64);
    let mut shutdown_time: Option<Instant> = None;
    let mut running: HashMap<usize, (Easy2Handle<Transfer>, Arc<HttpRequest>)> = HashMap::new();
    let mut next_token = 0usize;
    let mut error = false;

    loop {
        let poll = multi.poll(&mut [], next_timeout);
        if shared.shutdown.load(Ordering::SeqCst) {
            if running.is_empty() && lock(&shared.lock).pending.is_empty() {
                break;
            }
            let now = Instant::now();
            match shutdown_time {
                None => {
                    shutdown_time = Some(now + shared.shutdown_delay);
                    next_timeout = shared.shutdown_delay;
                }
                Some(t) if t < now => break,
                Some(_) => {}
            }
        }
        if let Err(e) = poll {
            log::error!(target: "http", "curl_multi_poll failed: {e}");
            error = true;
            break;
        }
        if let Err(e) = multi.perform() {
            log::error!(target: "http", "curl_multi_perform failed: {e}");
            error = true;
            break;
        }
        let mut finished = Vec::new();
        multi.messages(|msg| {
            if let Ok(token) = msg.token()
                && let Some((handle, _)) = running.get(&token)
                && let Some(result) = msg.result_for2(handle)
            {
                finished.push((token, result));
            }
        });
        let cfg = lock(&shared.config).clone();
        for (token, result) in finished {
            let (handle, req) = running
                .remove(&token)
                .expect("Running handle not added to map");
            let code = handle.response_code().map(|c| c as i32).unwrap_or(0);
            req.on_completion_curl(Some(code), result.map_err(|e| curl_error(&e)), &cfg);
            let _ = multi.remove2(handle);
        }

        let new_requests: VecDeque<Arc<HttpRequest>> =
            std::mem::take(&mut lock(&shared.lock).pending);
        for req in new_requests {
            if cfg.dbg_http {
                log::debug!(target: "http", "task: {} {}", req.ty.as_str(), req.url);
            }
            if req.should_skip_request() {
                if let Some(cb) = &req.progress_callback {
                    cb.on_completion(HttpState::Done);
                }
                req.set_state(HttpState::Done);
                continue;
            }
            let Some(easy) = configure(&req, &cfg) else {
                lock(&req.rt).err = "Failed to initialize request".into();
                req.on_completion_curl(
                    None,
                    Err((
                        curl_sys::CURLE_FAILED_INIT,
                        "Failed to initialize request".into(),
                    )),
                    &cfg,
                );
                continue;
            };
            match multi.add2(easy) {
                Ok(mut handle) => {
                    let token = next_token;
                    next_token += 1;
                    let _ = handle.set_token(token);
                    req.set_state(HttpState::Running);
                    running.insert(token, (handle, req));
                }
                Err(_) => {
                    log::error!(target: "http", "curl_multi_add_handle failed");
                    lock(&shared.lock).pending.push_back(req);
                    error = true;
                    break;
                }
            }
        }
        if error {
            break;
        }
    }

    let mut g = lock(&shared.lock);
    if error {
        g.state = EngineState::Error;
    }
    let pending: Vec<_> = g.pending.drain(..).collect();
    drop(g);
    let cfg = lock(&shared.config).clone();
    for req in pending {
        req.on_completion_curl(
            None,
            Err((curl_sys::CURLE_ABORTED_BY_CALLBACK, "Shutting down".into())),
            &cfg,
        );
    }
    for (_, (handle, req)) in running.drain() {
        let code = handle.response_code().map(|c| c as i32).unwrap_or(0);
        req.on_completion_curl(
            Some(code),
            Err((curl_sys::CURLE_ABORTED_BY_CALLBACK, "Shutting down".into())),
            &cfg,
        );
        if !error {
            let _ = multi.remove2(handle);
        }
    }
    *lock(&shared.waker) = None;
}

fn extract_pem_certs(bytes: &[u8], seen: &mut HashSet<Vec<u8>>, out: &mut Vec<u8>) {
    const BEGIN: &[u8] = b"-----BEGIN CERTIFICATE-----";
    const END: &[u8] = b"-----END CERTIFICATE-----";
    let mut pos = 0;
    while let Some(rel_start) = bytes[pos..].windows(BEGIN.len()).position(|w| w == BEGIN) {
        let start = pos + rel_start;
        let search_from = start + BEGIN.len();
        let Some(rel_end) = bytes[search_from..].windows(END.len()).position(|w| w == END) else {
            break;
        };
        let end = search_from + rel_end + END.len();
        let block = &bytes[start..end];
        if seen.insert(block.to_vec()) {
            out.extend_from_slice(block);
            out.push(b'\n');
        }
        pos = end;
    }
}

fn collect_pem_certs_from_dirs(dirs: &[&Path]) -> Vec<u8> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&path) {
                extract_pem_certs(&bytes, &mut seen, &mut out);
            }
        }
    }
    out
}

fn android_ca_bundle() -> &'static [u8] {
    static BUNDLE: OnceLock<Vec<u8>> = OnceLock::new();
    BUNDLE.get_or_init(|| {
        // openssl-src compiles OpenSSL with no-stdio on Android, so CURLOPT_CAPATH
        // cannot open cert files; load system PEM roots into memory for CAINFO_BLOB.
        let dirs = [
            Path::new("/apex/com.android.conscrypt/cacerts"),
            Path::new("/system/etc/security/cacerts"),
        ];
        let bundle = collect_pem_certs_from_dirs(&dirs);
        if bundle.is_empty() {
            log::error!(
                target: "http",
                "failed to load any CA certificates from Android system cert directories"
            );
        }
        bundle
    })
}

#[cfg(test)]
mod android_ca_tests {
    use super::collect_pem_certs_from_dirs;

    #[test]
    fn collects_and_deduplicates_pem_certs() {
        let base = std::env::temp_dir().join(format!("renet_ca_test_{}", std::process::id()));
        let dir1 = base.join("apex");
        let dir2 = base.join("system");
        std::fs::create_dir_all(&dir1).unwrap();
        std::fs::create_dir_all(&dir2).unwrap();

        let cert_a = b"-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
        let cert_b = b"-----BEGIN CERTIFICATE-----\nBBBB\n-----END CERTIFICATE-----\n";
        let mut with_metadata = cert_a.to_vec();
        with_metadata.extend_from_slice(b"\nCertificate:\n    Subject: CN=Test\n");
        std::fs::write(dir1.join("11111111.0"), &with_metadata).unwrap();
        std::fs::write(dir2.join("11111111.0"), cert_a).unwrap();
        std::fs::write(dir2.join("22222222.0"), cert_b).unwrap();

        let bundle = collect_pem_certs_from_dirs(&[&dir1, &dir2]);
        let text = std::str::from_utf8(&bundle).unwrap();
        assert_eq!(text.matches("-----BEGIN CERTIFICATE-----").count(), 2);
        assert!(text.contains("AAAA"));
        assert!(text.contains("BBBB"));
        assert!(!text.contains("Subject: CN=Test"));

        let _ = std::fs::remove_dir_all(&base);
    }
}
