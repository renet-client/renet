//! Records `rustc --version` for the `rust_version` command (upstream's
//! `src/engine/shared/rust_version.rs` does the same in its build script).
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let version = Command::new(rustc)
        .arg("--version")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_else(|| "unknown".to_owned());
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("rustc-version");
    std::fs::write(out, version.trim_end()).unwrap();
}
