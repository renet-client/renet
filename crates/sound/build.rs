//! Links libopusfile, libwavpack and SDL2 (from ddnet-libs when
//! `RENET_PREFER_BUNDLED_LIBS=1` or cross-compiling to Windows, otherwise via
//! pkg-config with ddnet-libs fallback).

use std::env;
use std::path::{Path, PathBuf};

fn res_dir(manifest: &Path) -> PathBuf {
    env::var_os("DEP_DDNET_RESOURCES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../build/ddnet-resources"))
}

fn probe(
    name: &str,
    cfg: &str,
    require: bool,
    prefer_bundled: bool,
    res_dir: &Path,
    includes: &mut Vec<PathBuf>,
) -> bool {
    if prefer_bundled && bundled(name, res_dir, includes) {
        println!("cargo::rustc-cfg={cfg}");
        return true;
    }
    match pkg_config::Config::new().probe(name) {
        Ok(lib) => {
            println!("cargo::rustc-cfg={cfg}");
            includes.extend(lib.include_paths);
            true
        }
        Err(e) => {
            if !prefer_bundled && bundled(name, res_dir, includes) {
                println!("cargo::rustc-cfg={cfg}");
                return true;
            }
            if require {
                panic!("renet-sound: {name} not found: {e}");
            }
            println!(
                "cargo::warning=renet-sound: {name} not found, building without it"
            );
            false
        }
    }
}

fn bundled(name: &str, res_dir: &Path, includes: &mut Vec<PathBuf>) -> bool {
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let libs = res_dir.join("ddnet-libs");

    if os == "windows" {
        let sub = if arch == "x86" { "lib32" } else { "lib64" };
        match name {
            "opusfile" => {
                let dir = libs.join("opus/windows").join(sub);
                if !dir.join("opusfile.lib").exists() {
                    return false;
                }
                println!("cargo::rustc-link-search=native={}", dir.display());
                for n in ["opusfile", "opus", "ogg"] {
                    println!("cargo::rustc-link-lib={n}");
                }
                includes.push(libs.join("opus/include"));
                return true;
            }
            "wavpack" => {
                let dir = libs.join("wavpack/windows").join(sub);
                if !dir.join("wavpack.lib").exists() {
                    return false;
                }
                println!("cargo::rustc-link-search=native={}", dir.display());
                println!("cargo::rustc-link-lib=wavpack");
                includes.push(libs.join("wavpack/include"));
                return true;
            }
            "sdl2" => {
                let dir = libs.join("sdl/windows").join(sub);
                if !dir.join("SDL2.lib").exists() {
                    return false;
                }
                println!("cargo::rustc-link-search=native={}", dir.display());
                println!("cargo::rustc-link-lib=SDL2");
                return true;
            }
            _ => return false,
        }
    }

    if os == "macos" {
        let sub = match arch.as_str() {
            "aarch64" => "libarm64",
            "x86_64" => "lib64",
            _ => return false,
        };
        let static_mac = |dir: &str, names: &[&str]| -> bool {
            let lib_dir = libs.join(dir).join("mac").join(sub);
            if !names
                .iter()
                .all(|n| lib_dir.join(format!("lib{n}.a")).exists())
            {
                return false;
            }
            println!("cargo::rustc-link-search=native={}", lib_dir.display());
            for n in names {
                println!("cargo::rustc-link-lib=static={n}");
            }
            true
        };
        match name {
            "opusfile" => {
                let ok = static_mac("opus", &["opusfile", "opus", "ogg"]);
                if ok {
                    includes.push(libs.join("opus/include"));
                }
                return ok;
            }
            "wavpack" => {
                let ok = static_mac("wavpack", &["wavpack"]);
                if ok {
                    includes.push(libs.join("wavpack/include"));
                }
                return ok;
            }
            "sdl2" => {
                let fw_dir = libs.join("sdl/mac").join(sub);
                if !fw_dir.join("SDL2.framework").exists() {
                    return false;
                }
                println!("cargo::rustc-link-search=framework={}", fw_dir.display());
                println!("cargo::rustc-link-lib=framework=SDL2");
                println!("cargo::rustc-link-arg=-Wl,-rpath,@executable_path");
                println!("cargo::rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
                includes.push(libs.join("sdl/include/mac"));
                return true;
            }
            _ => return false,
        }
    }

    if os == "android" {
        let sub = match arch.as_str() {
            "aarch64" => "libarm64",
            "arm" => "libarm",
            "x86_64" => "lib64",
            "x86" => "lib32",
            _ => return false,
        };
        let static_android = |dir: &str, names: &[&str]| -> bool {
            let lib_dir = libs.join(dir).join("android").join(sub);
            if !names
                .iter()
                .all(|n| lib_dir.join(format!("lib{n}.a")).exists())
            {
                return false;
            }
            println!("cargo::rustc-link-search=native={}", lib_dir.display());
            for n in names {
                println!("cargo::rustc-link-lib=static={n}");
            }
            true
        };
        match name {
            "opusfile" => {
                let ok = static_android("opus", &["opusfile", "opus", "ogg"]);
                if ok {
                    includes.push(libs.join("opus/include"));
                }
                return ok;
            }
            "wavpack" => {
                let ok = static_android("wavpack", &["wavpack"]);
                if ok {
                    includes.push(libs.join("wavpack/include"));
                }
                return ok;
            }
            "sdl2" => {
                let ok = static_android("sdl", &["SDL2"]);
                if ok {
                    includes.push(libs.join("sdl/include/android"));
                }
                return ok;
            }
            _ => return false,
        }
    }

    if os != "linux" || arch != "x86_64" {
        return false;
    }

    let static_libs = |dir: &str, names: &[&str]| -> bool {
        let lib_dir = libs.join(dir).join("linux/lib64");
        if !names
            .iter()
            .all(|n| lib_dir.join(format!("lib{n}.a")).exists())
        {
            return false;
        }
        println!("cargo::rustc-link-search=native={}", lib_dir.display());
        for n in names {
            println!("cargo::rustc-link-lib=static={n}");
        }
        true
    };
    match name {
        "opusfile" => {
            let ok = static_libs("opus", &["opusfile", "opus", "ogg"]);
            if ok {
                includes.push(libs.join("opus/include"));
            }
            ok
        }
        "wavpack" => {
            let ok = static_libs("wavpack", &["wavpack"]);
            if ok {
                includes.push(libs.join("wavpack/include"));
            }
            ok
        }
        "sdl2" => {
            let prefer = env::var("RENET_PREFER_BUNDLED_LIBS").is_ok_and(|v| v == "1");
            let mut candidates: Vec<PathBuf> = Vec::new();
            if prefer {
                candidates.push(libs.join("sdl/linux/lib64/libSDL2-2.0.so.0"));
            }
            for dir in [
                "/usr/lib/x86_64-linux-gnu",
                "/usr/lib64",
                "/usr/lib",
                "/usr/local/lib",
            ] {
                candidates.push(PathBuf::from(dir).join("libSDL2-2.0.so.0"));
            }
            if !prefer {
                candidates.push(libs.join("sdl/linux/lib64/libSDL2-2.0.so.0"));
            }
            let Some(lib) = candidates.into_iter().find(|p| p.exists()) else {
                return false;
            };
            let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
            let link = out.join("libSDL2.so");
            let _ = std::fs::remove_file(&link);
            #[cfg(unix)]
            if std::os::unix::fs::symlink(&lib, &link).is_err() {
                return false;
            }
            println!("cargo::rustc-link-search=native={}", out.display());
            println!("cargo::rustc-link-lib=dylib=SDL2");
            true
        }
        _ => false,
    }
}

fn main() {
    println!("cargo::rustc-check-cfg=cfg(renet_opusfile)");
    println!("cargo::rustc-check-cfg=cfg(renet_wavpack)");
    println!("cargo::rustc-check-cfg=cfg(renet_sdl2)");
    println!("cargo::rustc-check-cfg=cfg(renet_cpp_parity)");
    println!("cargo::rerun-if-env-changed=RENET_SOUND_REQUIRE_LIBS");
    println!("cargo::rerun-if-env-changed=RENET_SOUND_NO_SDL");
    println!("cargo::rerun-if-env-changed=RENET_PREFER_BUNDLED_LIBS");
    println!("cargo::rerun-if-env-changed=PKG_CONFIG_PATH");
    println!("cargo::rerun-if-changed=build.rs");

    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let res = res_dir(&manifest);
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let prefer_bundled = os == "windows"
        || os == "android"
        || env::var("RENET_PREFER_BUNDLED_LIBS").is_ok_and(|v| v == "1");
    let require = env::var("RENET_SOUND_REQUIRE_LIBS").is_ok_and(|v| v == "1");
    let mut includes = Vec::new();
    let opus = probe("opusfile", "renet_opusfile", require, prefer_bundled, &res, &mut includes);
    let wv = probe("wavpack", "renet_wavpack", require, prefer_bundled, &res, &mut includes);
    if !env::var("RENET_SOUND_NO_SDL").is_ok_and(|v| v == "1") {
        probe("sdl2", "renet_sdl2", require, prefer_bundled, &res, &mut includes);
    }

    #[cfg(feature = "cpp-parity")]
    parity(opus && wv, &res, &includes);
    #[cfg(not(feature = "cpp-parity"))]
    let _ = (opus, wv, includes);
}

#[cfg(feature = "cpp-parity")]
fn parity(have_libs: bool, res_dir: &Path, includes: &[PathBuf]) {
    assert!(
        have_libs,
        "renet-sound: cpp-parity needs libopusfile and libwavpack"
    );
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = res_dir.join("src");
    let parity = manifest.join("parity");
    println!("cargo::rerun-if-changed={}", parity.display());
    let mut b = cc::Build::new();
    b.cpp(true)
        .std("c++20")
        .include(parity.join("stubs"))
        .include(&root)
        .warnings(false)
        .define("CONF_FAMILY_UNIX", None);
    for i in includes {
        b.include(i);
        b.include(i.join("wavpack"));
        b.include(i.join("opus"));
    }
    for f in ["base/str.cpp", "base/mem.cpp"] {
        println!("cargo::rerun-if-changed={}", root.join(f).display());
        b.file(root.join(f));
    }
    b.file(parity.join("sound_parity.cpp"));
    b.compile("renet_sound_cpp_parity");
    for l in ["opusfile", "opus", "ogg", "wavpack", "m"] {
        println!("cargo::rustc-link-lib={l}");
    }
    println!("cargo::rustc-cfg=renet_cpp_parity");
}
