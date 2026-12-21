//! Minimal `log_*` / `dbg_msg` sink for the networking code. The client's
//! logger can replace it with [`set_logger`].

use std::sync::RwLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

pub type Logger = fn(Level, &str, &str);

fn stderr_logger(level: Level, sys: &str, msg: &str) {
    if level <= Level::Info {
        eprintln!("{sys}: {msg}");
    }
}

static LOGGER: RwLock<Logger> = RwLock::new(stderr_logger);

/// Replaces the log sink (default: errors, warnings and infos to stderr).
pub fn set_logger(logger: Logger) {
    *LOGGER.write().unwrap_or_else(|e| e.into_inner()) = logger;
}

pub(crate) fn log(level: Level, sys: &str, msg: &str) {
    let logger = *LOGGER.read().unwrap_or_else(|e| e.into_inner());
    logger(level, sys, msg);
}

/// `dbg_msg` (always shown, level info).
pub(crate) fn dbg_msg(sys: &str, msg: &str) {
    log(Level::Info, sys, msg);
}
