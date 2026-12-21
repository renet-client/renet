//! `engine/shared/fifo.{h,cpp}` (`CFifo`), the Unix part: a named pipe
//! (`cl_input_fifo`) whose lines are executed as console commands.
//!
//! [`Fifo::update`] returns the lines instead of executing them, so the
//! client runs them through its own `execute_line`.

use crate::logger as log;

#[derive(Debug, Default)]
pub struct Fifo {
    #[cfg(unix)]
    file: Option<std::fs::File>,
    filename: String,
    flag: i32,
    is_init: bool,
}

impl Fifo {
    /// `IsInit`.
    pub fn is_init(&self) -> bool {
        self.is_init
    }

    /// The console flag mask the lines are executed with.
    pub fn flag(&self) -> i32 {
        self.flag
    }

    /// `Init(pConsole, pFifoFile, Flag)`.
    #[cfg(unix)]
    pub fn init(&mut self, fifo_file: &str, flag: i32) {
        use nix::sys::stat::{Mode, SFlag, stat};
        use std::os::unix::fs::OpenOptionsExt;

        self.file = None;
        self.is_init = true;
        if fifo_file.is_empty() {
            return;
        }
        self.filename = fifo_file.to_owned();
        self.flag = flag;
        let name = self.filename.clone();
        let is_fifo_mode =
            |m: u32| SFlag::from_bits_truncate(m & SFlag::S_IFMT.bits()) == SFlag::S_IFIFO;

        let is_fifo = match nix::unistd::mkfifo(name.as_str(), Mode::from_bits_truncate(0o600)) {
            Ok(()) => match stat(name.as_str()) {
                Ok(attr) => is_fifo_mode(attr.st_mode),
                Err(e) => {
                    log::warn(
                        "fifo",
                        &format!("Failed to stat fifo '{name}' ({} '{}')", e as i32, e.desc()),
                    );
                    false
                }
            },
            Err(e) => {
                log::warn(
                    "fifo",
                    &format!(
                        "Failed to create fifo '{name}' ({} '{}')",
                        e as i32,
                        e.desc()
                    ),
                );
                false
            }
        };
        if !is_fifo {
            log::warn("fifo", &format!("File '{name}' is not a fifo, removing"));
            if std::fs::remove_file(&name).is_err() {
                log::error("fifo", &format!("Failed to remove non-fifo '{name}'"));
                return;
            }
            if let Err(e) = nix::unistd::mkfifo(name.as_str(), Mode::from_bits_truncate(0o600)) {
                log::error(
                    "fifo",
                    &format!(
                        "Failed to create fifo '{name}' ({} '{}')",
                        e as i32,
                        e.desc()
                    ),
                );
                return;
            }
            match stat(name.as_str()) {
                Ok(attr) if is_fifo_mode(attr.st_mode) => {}
                Ok(_) => {
                    log::error("fifo", &format!("File '{name}' is not a fifo"));
                    return;
                }
                Err(e) => {
                    log::error(
                        "fifo",
                        &format!("Failed to stat fifo '{name}' ({} '{}')", e as i32, e.desc()),
                    );
                    return;
                }
            }
        }

        match std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(nix::fcntl::OFlag::O_NONBLOCK.bits())
            .open(&name)
        {
            Ok(f) => {
                self.file = Some(f);
                log::info("fifo", &format!("Opened fifo '{name}'"));
            }
            Err(e) => {
                log::error(
                    "fifo",
                    &format!(
                        "Failed to open fifo '{name}' ({} '{e}')",
                        e.raw_os_error().unwrap_or(0)
                    ),
                );
            }
        }
    }

    #[cfg(not(unix))]
    pub fn init(&mut self, fifo_file: &str, flag: i32) {
        self.is_init = true;
        self.filename = fifo_file.to_owned();
        self.flag = flag;
    }

    /// `Shutdown`.
    pub fn shutdown(&mut self) {
        #[cfg(unix)]
        if self.file.take().is_some() {
            let _ = std::fs::remove_file(&self.filename);
        }
    }

    /// `Update`: the complete lines read since the last call (a trailing
    /// line without newline counts too), valid UTF-8 only.
    pub fn update(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        #[cfg(unix)]
        {
            use std::io::Read;
            let Some(file) = self.file.as_mut() else {
                return lines;
            };
            let mut buf = [0u8; 8192 - 1];
            let len = match file.read(&mut buf) {
                Ok(n) if n > 0 => n,
                _ => return lines,
            };
            let data = &buf[..len];
            // The C++ treats the buffer as a C string: a NUL ends each line early.
            let as_line = |s: &[u8]| {
                let s = &s[..renet_shared::str::c_len(s)];
                std::str::from_utf8(s).ok().map(str::to_owned)
            };
            let mut cur = 0;
            for i in 0..len {
                if data[i] != b'\n' {
                    continue;
                }
                if let Some(l) = as_line(&data[cur..i]) {
                    lines.push(l);
                }
                cur = i + 1;
            }
            if cur < len
                && let Some(l) = as_line(&data[cur..])
            {
                lines.push(l);
            }
        }
        lines
    }
}
