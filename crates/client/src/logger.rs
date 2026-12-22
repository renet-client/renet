//! The client's global logger (`base/log.h` + the loggers `main` installs):
//! `log_error/warn/info/debug/trace` and `dbg_msg` write
//! `YYYY-MM-DD HH:MM:SS <E|W|I|D|T> <system>: <line>` to stdout (unless
//! `-s`/`--silent`) and to the log file, each with its own level filter
//! (`stdout_output_level`, `loglevel`). Console output goes through the same
//! path (the console's log sink is [`log_message`]).

use std::fs::File;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard};

pub use renet_console::LogLevel as Level;

static STDOUT_ENABLED: AtomicBool = AtomicBool::new(true);
/// `CLogFilter::m_MaxLevel` of the stdout logger (`LEVEL_INFO` = 2).
static STDOUT_MAX_LEVEL: AtomicI32 = AtomicI32::new(2);
static FILE_MAX_LEVEL: AtomicI32 = AtomicI32::new(2);
static FILE: Mutex<Option<File>> = Mutex::new(None);
/// One message as an extra logger sees it (`CLogMessage`): the whole line
/// (`<timestamp> <E|W|I|D|T> <system>: <text>`) and its colour, if any.
pub struct HookMessage<'a> {
    pub level: Level,
    pub line: &'a str,
    pub color: Option<[u8; 3]>,
}
type Hook = Box<dyn Fn(&HookMessage<'_>) + Send>;
static HOOK: Mutex<Option<Hook>> = Mutex::new(None);
type Pending = Vec<(Level, String, Option<[u8; 3]>)>;
/// `CFutureLogger::m_vPending`: messages logged before the hook was set.
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn letter(level: Level) -> char {
    b"EWIDT"[level as usize] as char
}

/// `log_log`: logs one line.
pub fn log(level: Level, system: &str, line: &str) {
    log_with_color(level, system, line, None);
}

/// `log_log_color` (`color` `Some`) / `log_log`.
pub fn log_with_color(level: Level, system: &str, line: &str, color: Option<[u8; 3]>) {
    // CLogMessage::m_aSystem is 32 bytes.
    let system = renet_console::cstr::copy_trunc_str(system, 32);
    let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    {
        let hook = lock(&HOOK);
        let mut pending = lock(&PENDING);
        if hook.is_some() || pending.is_some() {
            // CLogMessage::m_aLine is 4096 bytes.
            let full = renet_console::cstr::copy_trunc_str(
                &format!("{timestamp} {} {system}: {line}", letter(level)),
                4096,
            );
            if let Some(hook) = hook.as_ref() {
                hook(&HookMessage {
                    level,
                    line: &full,
                    color,
                });
            } else if let Some(p) = pending.as_mut() {
                p.push((level, full, color));
            }
        }
    }
    let stdout = STDOUT_ENABLED.load(Ordering::Relaxed)
        && (level as i32) <= STDOUT_MAX_LEVEL.load(Ordering::Relaxed);
    let mut file = lock(&FILE);
    let to_file = file.is_some() && (level as i32) <= FILE_MAX_LEVEL.load(Ordering::Relaxed);
    if !stdout && !to_file {
        return;
    }
    let text = format!("{timestamp} {} {system}: {line}\n", letter(level));
    if stdout {
        #[cfg(target_os = "android")]
        write_android_log(level, &system, line);
        #[cfg(not(target_os = "android"))]
        {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(text.as_bytes());
            let _ = out.flush();
        }
    }
    if to_file && let Some(f) = file.as_mut() {
        let _ = f.write_all(text.as_bytes());
    }
}

#[cfg(target_os = "android")]
fn write_android_log(level: Level, system: &str, line: &str) {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int};

    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }

    let prio: c_int = match level {
        Level::Error => 6,
        Level::Warn => 5,
        Level::Info => 4,
        Level::Debug => 3,
        Level::Trace => 2,
    };
    let clean = |s: &str| {
        CString::new(s.replace('\0', ""))
            .unwrap_or_else(|_| CString::new("").expect("empty CString"))
    };
    let tag = clean(&format!("de.shareui.renet/{system}"));
    let msg = clean(line);
    // SAFETY: valid NUL-terminated strings for __android_log_write.
    unsafe {
        __android_log_write(prio, tag.as_ptr(), msg.as_ptr());
    }
}

/// The console's log sink.
pub fn log_message(message: &renet_console::LogMessage) {
    log_with_color(message.level, &message.system, &message.line, message.color);
}

pub fn error(system: &str, line: &str) {
    log(Level::Error, system, line);
}
pub fn warn(system: &str, line: &str) {
    log(Level::Warn, system, line);
}
pub fn info(system: &str, line: &str) {
    log(Level::Info, system, line);
}
pub fn debug(system: &str, line: &str) {
    log(Level::Debug, system, line);
}
pub fn trace(system: &str, line: &str) {
    log(Level::Trace, system, line);
}
/// `dbg_msg` (logged at info level).
pub fn debug_msg(system: &str, line: &str) {
    log(Level::Info, system, line);
}

/// `-s`/`--silent`: no stdout logger.
pub fn set_stdout_enabled(enabled: bool) {
    STDOUT_ENABLED.store(enabled, Ordering::Relaxed);
}

/// `m_pStdoutLogger->SetFilter(CLogFilter{...})` (a `ToLogLevelFilter` value).
pub fn set_stdout_filter(max_level: i32) {
    STDOUT_MAX_LEVEL.store(max_level, Ordering::Relaxed);
}

/// `pFutureFileLogger->Set(log_logger_file(...))`.
pub fn set_file(file: Option<File>, max_level: i32) {
    *lock(&FILE) = file;
    FILE_MAX_LEVEL.store(max_level, Ordering::Relaxed);
}

/// `m_pFileLogger->SetFilter(...)`.
pub fn set_file_filter(max_level: i32) {
    FILE_MAX_LEVEL.store(max_level, Ordering::Relaxed);
}

/// The extra logger is a `CFutureLogger`: from now on, lines are kept until
/// [`set_hook`] gives it its receiver, which then gets them first.
pub fn expect_hook() {
    let mut p = lock(&PENDING);
    if p.is_none() {
        *p = Some(Vec::new());
    }
}

/// `CFutureLogger::Set`: the extra receiver of every line (the in-game
/// console), after the lines kept since [`expect_hook`].
pub fn set_hook(hook: Option<Hook>) {
    let mut h = lock(&HOOK);
    let pending = lock(&PENDING).take();
    if let (Some(hook), Some(pending)) = (hook.as_ref(), pending) {
        for (level, line, color) in &pending {
            hook(&HookMessage {
                level: *level,
                line,
                color: *color,
            });
        }
    }
    *h = hook;
}

/// Forwards the `log` crate records of the other ReNet crates (map, demo,
/// engine, ...) to [`log`], with the record target as the system name.
struct Bridge;

impl ::log::Log for Bridge {
    fn enabled(&self, _metadata: &::log::Metadata<'_>) -> bool {
        true
    }
    fn log(&self, record: &::log::Record<'_>) {
        let level = match record.level() {
            ::log::Level::Error => Level::Error,
            ::log::Level::Warn => Level::Warn,
            ::log::Level::Info => Level::Info,
            ::log::Level::Debug => Level::Debug,
            ::log::Level::Trace => Level::Trace,
        };
        // `log_log_color`: the crates without the logger mark the colour
        // in the target as `<system>|color=rrggbb`
        let (system, color) = match record.target().split_once("|color=") {
            Some((sys, hex)) => {
                let v = u32::from_str_radix(hex, 16).unwrap_or(0);
                (sys, Some([(v >> 16) as u8, (v >> 8) as u8, v as u8]))
            }
            None => (record.target(), None),
        };
        log_with_color(level, system, &record.args().to_string(), color);
    }
    fn flush(&self) {}
}

/// Installs the `log` crate bridge (once per process).
pub fn install_log_bridge() {
    static BRIDGE: Bridge = Bridge;
    if ::log::set_logger(&BRIDGE).is_ok() {
        ::log::set_max_level(::log::LevelFilter::Trace);
    }
}
