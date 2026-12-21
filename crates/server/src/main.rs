//! `DDNet-Server`: runs the original C++ DDNet server that `build.rs` built.
//!
//! All arguments are passed through unchanged. The working directory is the
//! caller's, exactly as with the upstream binary; the server finds its `data`
//! directory next to the real executable.

use std::path::PathBuf;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let dir = PathBuf::from(env!("DDNET_SERVER_DIR"));
    let exe = dir.join(if cfg!(windows) {
        "DDNet-Server.exe"
    } else {
        "DDNet-Server"
    });
    let mut cmd = Command::new(&exe);
    cmd.args(std::env::args_os().skip(1));

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = cmd.exec();
        eprintln!("failed to start {}: {err}", exe.display());
        ExitCode::FAILURE
    }
    #[cfg(not(unix))]
    {
        match cmd.status() {
            Ok(s) => ExitCode::from(s.code().unwrap_or(1) as u8),
            Err(err) => {
                eprintln!("failed to start {}: {err}", exe.display());
                ExitCode::FAILURE
            }
        }
    }
}
