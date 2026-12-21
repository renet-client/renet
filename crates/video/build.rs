//! Links FFmpeg (libavformat, libavcodec, libavutil, libswscale,
//! libswresample and libx264) via pkg-config or DDNet's bundled `ddnet-libs`.
//! When `RENET_PREFER_BUNDLED_LIBS=1` or cross-compiling to Windows, uses
//! `ddnet-libs` directly.

use std::env;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo::rerun-if-changed=src/ffmpeg.c");
    println!("cargo::rerun-if-env-changed=RENET_VIDEO_REQUIRE_LIBS");
    println!("cargo::rerun-if-env-changed=RENET_PREFER_BUNDLED_LIBS");
    println!("cargo::rustc-check-cfg=cfg(renet_video_none)");

    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let res_dir = env::var_os("DEP_DDNET_RESOURCES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../build/ddnet-resources"));

    let require = env::var("RENET_VIDEO_REQUIRE_LIBS").is_ok_and(|v| v == "1");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "android" {
        if require {
            panic!("renet-video: FFmpeg is not supported on Android");
        }
        println!("cargo::warning=renet-video: FFmpeg disabled on Android, building without the video recorder");
        println!("cargo::rustc-cfg=renet_video_none");
        return;
    }
    let prefer_bundled =
        os == "windows" || env::var("RENET_PREFER_BUNDLED_LIBS").is_ok_and(|v| v == "1");

    let mut includes: Vec<PathBuf> = Vec::new();
    let mut found = false;

    if prefer_bundled {
        found = bundled(&res_dir, &mut includes);
    }
    if !found && os != "windows" {
        let mut cfg = pkg_config::Config::new();
        cfg.cargo_metadata(false);
        let mods = [
            "libavformat",
            "libavcodec",
            "libswscale",
            "libswresample",
            "libavutil",
        ];
        let mut probed = Vec::new();
        let mut ok = true;
        for m in mods {
            match cfg.probe(m) {
                Ok(lib) => probed.push(lib),
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            for lib in &probed {
                for p in &lib.link_paths {
                    println!("cargo::rustc-link-search=native={}", p.display());
                }
                for l in &lib.libs {
                    println!("cargo::rustc-link-lib={l}");
                }
                includes.extend(lib.include_paths.iter().cloned());
            }
            found = true;
        } else {
            found = bundled(&res_dir, &mut includes);
        }
    }

    if !found {
        if require {
            panic!("renet-video: FFmpeg not found with pkg-config or in ddnet-libs");
        }
        println!(
            "cargo::warning=renet-video: FFmpeg not found, building without the video recorder"
        );
        println!("cargo::rustc-cfg=renet_video_none");
        return;
    }

    let mut build = cc::Build::new();
    build.file("src/ffmpeg.c").warnings(false);
    for i in &includes {
        build.include(i);
    }
    build.compile("renet_video_ffmpeg");
}

fn bundled(res_dir: &Path, includes: &mut Vec<PathBuf>) -> bool {
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let ffmpeg = res_dir.join("ddnet-libs/ffmpeg");

    if os == "windows" {
        let sub = if arch == "x86" { "lib32" } else { "lib64" };
        let lib_dir = ffmpeg.join("windows").join(sub);
        let names = ["avformat", "avcodec", "swscale", "swresample", "avutil"];
        if !names.iter().all(|n| lib_dir.join(format!("{n}.lib")).exists()) {
            return false;
        }
        println!("cargo::rustc-link-search=native={}", lib_dir.display());
        for n in names {
            println!("cargo::rustc-link-lib={n}");
        }
        includes.push(ffmpeg.join("include"));
        return true;
    }

    if os == "macos" {
        let sub = match arch.as_str() {
            "aarch64" => "libarm64",
            "x86_64" => "lib64",
            _ => return false,
        };
        let lib_dir = ffmpeg.join("mac").join(sub);
        let libs = [
            ("avformat", "61"),
            ("avcodec", "61"),
            ("swscale", "8"),
            ("swresample", "5"),
            ("avutil", "59"),
        ];
        if !libs
            .iter()
            .all(|(n, v)| lib_dir.join(format!("lib{n}.{v}.dylib")).exists())
        {
            return false;
        }
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        let link_dir = out.join("ffmpeg-mac-links");
        std::fs::create_dir_all(&link_dir).unwrap();
        for (n, v) in libs {
            let src_lib = lib_dir.join(format!("lib{n}.{v}.dylib"));
            let dst_link = link_dir.join(format!("lib{n}.dylib"));
            let _ = std::fs::remove_file(&dst_link);
            #[cfg(unix)]
            if std::os::unix::fs::symlink(&src_lib, &dst_link).is_err() {
                return false;
            }
            println!("cargo::rustc-link-lib=dylib={n}");
        }
        println!("cargo::rustc-link-search=native={}", link_dir.display());
        println!("cargo::rustc-link-arg=-Wl,-rpath,@executable_path");
        println!("cargo::rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
        includes.push(ffmpeg.join("include"));
        return true;
    }

    if os != "linux" || arch != "x86_64" {
        return false;
    }
    let lib_dir = ffmpeg.join("linux/lib64");
    let names = [
        "avformat",
        "avcodec",
        "swscale",
        "swresample",
        "avutil",
        "x264",
    ];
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
    for n in ["dl", "m", "pthread"] {
        println!("cargo::rustc-link-lib={n}");
    }
    includes.push(ffmpeg.join("include"));
    true
}
