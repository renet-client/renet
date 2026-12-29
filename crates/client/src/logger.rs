//! The client's global logger (`base/log.h` + the loggers `main` installs):
//! `log_error/warn/info/debug/trace` and `dbg_msg` write
//! `YYYY-MM-DD HH:MM:SS <E|W|I|D|T> <system>: <line>` to stdout (unless
//! `-s`/`--silent`) and to the log file, each with its own level filter
//! (`stdout_output_level`, `loglevel`). Console output goes through the same
//! path (the console's log sink is [`log_message`]).

use std::fs::File;
#[cfg(all(not(target_os = "android"), not(target_os = "windows")))]
use std::io::IsTerminal;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard};
#[cfg(all(not(target_os = "android"), not(target_os = "windows")))]
use std::sync::OnceLock;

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
    let line_no_nl = format!("{timestamp} {} {system}: {line}", letter(level));
    if stdout {
        write_stdout(level, &system, line, &line_no_nl, color);
    }
    if to_file && let Some(f) = file.as_mut() {
        let _ = f.write_all(line_no_nl.as_bytes());
        let _ = f.write_all(b"\n");
    }
}

#[cfg_attr(target_os = "android", allow(dead_code))]
fn format_stdout_line(line: &str, color: Option<[u8; 3]>, ansi_truecolor: bool) -> String {
    if ansi_truecolor && let Some([r, g, b]) = color {
        format!("\x1b[38;2;{r};{g};{b}m{line}\x1b[0m\n")
    } else {
        format!("{line}\n")
    }
}

#[cfg(any(target_os = "windows", test))]
fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let min = r.min(g).min(b);
    let max = r.max(g).max(b);
    let h = if max != min {
        let c = max - min;
        let raw = if max == r {
            (g - b) / c + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / c + 2.0
        } else {
            (r - g) / c + 4.0
        };
        raw / 6.0
    } else {
        0.0
    };
    let s = if max == 0.0 { 0.0 } else { (max - min) / max };
    (h, s, max)
}

#[cfg(any(target_os = "windows", test))]
fn color_hsv_to_windows_console_color(h: f32, s: f32, v: f32) -> u16 {
    const FG_BLUE: u16 = 0x0001;
    const FG_GREEN: u16 = 0x0002;
    const FG_RED: u16 = 0x0004;
    const FG_INTENSITY: u16 = 0x0008;
    const FG_WHITE_BRIGHT: u16 = FG_BLUE | FG_GREEN | FG_RED | FG_INTENSITY;

    let h = (h * 255.0) as i32;
    let s = (s * 255.0) as i32;
    let v = (v * 255.0) as i32;
    if (0..=10).contains(&s) {
        return if v <= 150 { FG_INTENSITY } else { FG_WHITE_BRIGHT };
    }
    if h < 0 {
        FG_WHITE_BRIGHT
    } else if h < 15 {
        FG_RED | FG_INTENSITY
    } else if h < 30 {
        FG_GREEN | FG_RED
    } else if h < 60 {
        FG_GREEN | FG_RED | FG_INTENSITY
    } else if h < 110 {
        FG_GREEN | FG_INTENSITY
    } else if h < 140 {
        FG_BLUE | FG_GREEN | FG_INTENSITY
    } else if h < 170 {
        FG_BLUE | FG_INTENSITY
    } else if h < 195 {
        FG_BLUE | FG_RED
    } else if h < 240 {
        FG_BLUE | FG_RED | FG_INTENSITY
    } else {
        FG_RED | FG_INTENSITY
    }
}

#[cfg(target_os = "android")]
fn write_stdout(level: Level, system: &str, line: &str, _line_no_nl: &str, _color: Option<[u8; 3]>) {
    write_android_log(level, system, line);
}

#[cfg(all(not(target_os = "android"), not(target_os = "windows")))]
fn use_ansi_truecolor() -> bool {
    static ANSI_TRUECOLOR: OnceLock<bool> = OnceLock::new();
    *ANSI_TRUECOLOR.get_or_init(|| {
        std::env::var_os("NO_COLOR").is_none() && std::io::stdout().is_terminal()
    })
}

#[cfg(all(not(target_os = "android"), not(target_os = "windows")))]
fn write_stdout(
    _level: Level,
    _system: &str,
    _line: &str,
    line_no_nl: &str,
    color: Option<[u8; 3]>,
) {
    let formatted = format_stdout_line(line_no_nl, color, use_ansi_truecolor());
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(formatted.as_bytes());
    let _ = out.flush();
}

#[cfg(target_os = "windows")]
mod win_console {
    use super::{color_hsv_to_windows_console_color, format_stdout_line, rgb_to_hsv};
    use std::ffi::c_void;
    use std::io::{IsTerminal, Write};
    use std::sync::OnceLock;

    const STD_OUTPUT_HANDLE: u32 = (-11i32) as u32;
    const ATTACH_PARENT_PROCESS: u32 = (-1i32) as u32;
    const INVALID_HANDLE_VALUE: isize = -1;
    const FILE_TYPE_UNKNOWN: u32 = 0;
    const FILE_TYPE_DISK: u32 = 1;
    const FILE_TYPE_CHAR: u32 = 2;
    const FILE_TYPE_PIPE: u32 = 3;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
    const DISABLE_NEWLINE_AUTO_RETURN: u32 = 0x0008;
    const CP_UTF8: u32 = 65001;
    const BACKGROUND_MASK: u16 = 0x00F0;
    const FOREGROUND_MASK: u16 = 0x000F;

    #[repr(C)]
    #[derive(Default)]
    struct Coord {
        x: i16,
        y: i16,
    }

    #[repr(C)]
    #[derive(Default)]
    struct SmallRect {
        left: i16,
        top: i16,
        right: i16,
        bottom: i16,
    }

    #[repr(C)]
    #[derive(Default)]
    struct ConsoleScreenBufferInfo {
        size: Coord,
        cursor_position: Coord,
        attributes: u16,
        window: SmallRect,
        maximum_window_size: Coord,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(dwProcessId: u32) -> i32;
        fn GetStdHandle(nStdHandle: u32) -> *mut c_void;
        fn GetFileType(hFile: *mut c_void) -> u32;
        fn GetConsoleMode(hConsoleHandle: *mut c_void, lpMode: *mut u32) -> i32;
        fn SetConsoleMode(hConsoleHandle: *mut c_void, dwMode: u32) -> i32;
        fn SetConsoleOutputCP(wCodePageID: u32) -> i32;
        fn GetConsoleScreenBufferInfo(
            hConsoleOutput: *mut c_void,
            lpConsoleScreenBufferInfo: *mut ConsoleScreenBufferInfo,
        ) -> i32;
        fn SetConsoleTextAttribute(hConsoleOutput: *mut c_void, wAttributes: u16) -> i32;
        fn WriteConsoleW(
            hConsoleOutput: *mut c_void,
            lpBuffer: *const u16,
            nNumberOfCharsToWrite: u32,
            lpNumberOfCharsWritten: *mut u32,
            lpReserved: *mut c_void,
        ) -> i32;
    }

    enum WindowsStdout {
        Disabled,
        Plain,
        Ansi { color: bool },
        LegacyConsole {
            handle: usize,
            color: bool,
            bg_attr: u16,
            orig_fg_attr: u16,
        },
    }

    fn init_windows_stdout() -> WindowsStdout {
        unsafe {
            if GetFileType(GetStdHandle(STD_OUTPUT_HANDLE)) == FILE_TYPE_UNKNOWN {
                let _ = AttachConsole(ATTACH_PARENT_PROCESS);
            }
            let handle = GetStdHandle(STD_OUTPUT_HANDLE);
            if handle.is_null() || handle as isize == INVALID_HANDLE_VALUE {
                return WindowsStdout::Disabled;
            }
            match GetFileType(handle) {
                FILE_TYPE_CHAR => {
                    let mut old_mode: u32 = 0;
                    if GetConsoleMode(handle, &mut old_mode) == 0 {
                        return WindowsStdout::Disabled;
                    }
                    let color = std::env::var_os("NO_COLOR").is_none();
                    let vt_both =
                        old_mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING | DISABLE_NEWLINE_AUTO_RETURN;
                    let vt_min = old_mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING;
                    if SetConsoleMode(handle, vt_both) != 0 || SetConsoleMode(handle, vt_min) != 0 {
                        let _ = SetConsoleOutputCP(CP_UTF8);
                        return WindowsStdout::Ansi { color };
                    }
                    let mut info = ConsoleScreenBufferInfo::default();
                    let (bg_attr, orig_fg_attr) =
                        if GetConsoleScreenBufferInfo(handle, &mut info) != 0 {
                            (info.attributes & BACKGROUND_MASK, info.attributes & FOREGROUND_MASK)
                        } else {
                            (0, FOREGROUND_MASK)
                        };
                    WindowsStdout::LegacyConsole {
                        handle: handle as usize,
                        color,
                        bg_attr,
                        orig_fg_attr,
                    }
                }
                FILE_TYPE_DISK | FILE_TYPE_PIPE => WindowsStdout::Plain,
                _ => {
                    if std::io::stdout().is_terminal() {
                        WindowsStdout::Ansi {
                            color: std::env::var_os("NO_COLOR").is_none(),
                        }
                    } else {
                        WindowsStdout::Plain
                    }
                }
            }
        }
    }

    pub(super) fn write_stdout(line_no_nl: &str, color: Option<[u8; 3]>) {
        static STATE: OnceLock<WindowsStdout> = OnceLock::new();
        match STATE.get_or_init(init_windows_stdout) {
            WindowsStdout::Disabled => {}
            WindowsStdout::Plain => {
                let mut out = std::io::stdout().lock();
                let _ = out.write_all(line_no_nl.as_bytes());
                let _ = out.write_all(b"\n");
                let _ = out.flush();
            }
            WindowsStdout::Ansi { color: ansi_color } => {
                let formatted = format_stdout_line(line_no_nl, color, *ansi_color);
                let mut out = std::io::stdout().lock();
                let _ = out.write_all(formatted.as_bytes());
                let _ = out.flush();
            }
            WindowsStdout::LegacyConsole {
                handle,
                color: legacy_color,
                bg_attr,
                orig_fg_attr,
            } => {
                let attr = *bg_attr
                    | if *legacy_color && let Some(rgb) = color {
                        let (h, s, v) = rgb_to_hsv(rgb);
                        color_hsv_to_windows_console_color(h, s, v)
                    } else {
                        FOREGROUND_MASK
                    };
                let wide: Vec<u16> = line_no_nl
                    .encode_utf16()
                    .chain("\r\n".encode_utf16())
                    .collect();
                let _lock = std::io::stdout().lock();
                let raw = *handle as *mut c_void;
                let mut written: u32 = 0;
                unsafe {
                    let _ = SetConsoleTextAttribute(raw, attr);
                    let _ = WriteConsoleW(
                        raw,
                        wide.as_ptr(),
                        wide.len() as u32,
                        &mut written,
                        std::ptr::null_mut(),
                    );
                    let _ = SetConsoleTextAttribute(raw, *bg_attr | *orig_fg_attr);
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn write_stdout(
    _level: Level,
    _system: &str,
    _line: &str,
    line_no_nl: &str,
    color: Option<[u8; 3]>,
) {
    win_console::write_stdout(line_no_nl, color);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_stdout_line_wraps_ansi_truecolor_only_when_enabled() {
        assert_eq!(
            format_stdout_line("2026-12-29 12:00:00 I chat: hi", Some([255, 128, 16]), true),
            "\x1b[38;2;255;128;16m2026-12-29 12:00:00 I chat: hi\x1b[0m\n"
        );
        assert_eq!(
            format_stdout_line("2026-12-29 12:00:00 I chat: hi", None, true),
            "2026-12-29 12:00:00 I chat: hi\n"
        );
        assert_eq!(
            format_stdout_line("2026-12-29 12:00:00 I chat: hi", Some([255, 128, 16]), false),
            "2026-12-29 12:00:00 I chat: hi\n"
        );
    }

    #[test]
    fn windows_console_color_mapping_matches_upstream_ranges() {
        let (h, s, v) = rgb_to_hsv([255, 0, 0]);
        assert_eq!(color_hsv_to_windows_console_color(h, s, v), 0x000C);

        let (h, s, v) = rgb_to_hsv([0, 255, 0]);
        assert_eq!(color_hsv_to_windows_console_color(h, s, v), 0x000A);

        let (h, s, v) = rgb_to_hsv([0, 64, 255]);
        assert_eq!(color_hsv_to_windows_console_color(h, s, v), 0x0009);

        let (h, s, v) = rgb_to_hsv([0, 0, 255]);
        assert_eq!(color_hsv_to_windows_console_color(h, s, v), 0x0005);

        let (h, s, v) = rgb_to_hsv([100, 100, 100]);
        assert_eq!(color_hsv_to_windows_console_color(h, s, v), 0x0008);

        let (h, s, v) = rgb_to_hsv([220, 220, 220]);
        assert_eq!(color_hsv_to_windows_console_color(h, s, v), 0x000F);
    }
}
