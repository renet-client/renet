//! Builds the unmodified DDNet C++ server (`game-server` CMake target) from
//! `vendor/ddnet`. The server is not ported to Rust; cargo only drives its
//! CMake build so that `cargo build` produces a working `DDNet-Server`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=RENET_PREFER_BUNDLED_LIBS");
    println!("cargo:rerun-if-env-changed=ANDROID_NDK_HOME");
    println!("cargo:rerun-if-env-changed=ANDROID_NDK_ROOT");
    println!("cargo:rerun-if-env-changed=NDK_HOME");
    println!("cargo:rerun-if-env-changed=CARGO_NDK_API");
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let src = env::var_os("DDNET_SOURCE_DIR")
        .or_else(|| env::var_os("DEP_DDNET_RESOURCES_DIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../build/ddnet-resources"));
    if !src.join("CMakeLists.txt").exists() {
        panic!(
            "DDNet sources not found at {}. Check crates/ddnet-resources or set DDNET_SOURCE_DIR.",
            src.display()
        );
    }
    println!("cargo:rerun-if-env-changed=DDNET_SOURCE_DIR");
    println!(
        "cargo:rerun-if-changed={}",
        src.join("src/engine/server").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        src.join("src/game/server").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        src.join("CMakeLists.txt").display()
    );

    let profile = env::var("PROFILE").unwrap();
    let build_type = if profile == "release" {
        "Release"
    } else {
        "RelWithDebInfo"
    };

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let prefer_bundled = target_os == "windows"
        || target_os == "android"
        || ((target_os != "linux" || target_arch == "x86_64")
            && env::var("RENET_PREFER_BUNDLED_LIBS").is_ok_and(|v| v == "1"));

    let mut cfg = cmake::Config::new(&src);
    cfg.profile(build_type)
        .define("CLIENT", "OFF")
        .define("TOOLS", "OFF")
        .define("DOWNLOAD_GTEST", "OFF")
        .define("CMAKE_DISABLE_FIND_PACKAGE_GTest", "ON")
        .define("AUTOUPDATE", "OFF")
        .define("WEBSOCKETS", "OFF")
        .build_target("game-server")
        // The DDNet CMake build calls cargo itself for its own Rust parts; give
        // it a separate target dir so it never waits on our build lock.
        .env(
            "CARGO_TARGET_DIR",
            PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("ddnet-cargo"),
        )
        .env("CARGO_ENCODED_RUSTFLAGS", "");
    if prefer_bundled {
        cfg.define("PREFER_BUNDLED_LIBS", "ON");
    }
    if target_os == "windows" && target_env == "gnu" {
        // statically link MinGW runtime (winpthread, ssp, libstdc++, libgcc) into DDNet-Server.exe
        // so it never depends on bundled libwinpthread-1.dll / libssp-0.dll versions
        cfg.define("CMAKE_EXE_LINKER_FLAGS", "-static");
    }
    if target_os == "windows" && cfg!(unix) && target_env == "gnu" {
        let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        clear_stale_windows_gnu_cache(&out_dir.join("build"), &src);
        cfg.define("CMAKE_SYSTEM_NAME", "Windows")
            .define("CMAKE_SYSTEM_PROCESSOR", "x86_64")
            .define("CMAKE_C_COMPILER", "x86_64-w64-mingw32-gcc")
            .define("CMAKE_CXX_COMPILER", "x86_64-w64-mingw32-g++")
            .define("CMAKE_RC_COMPILER", "x86_64-w64-mingw32-windres")
            .define("CMAKE_FIND_ROOT_PATH", "")
            .define("CMAKE_FIND_ROOT_PATH_MODE_PROGRAM", "NEVER")
            .define("CMAKE_FIND_ROOT_PATH_MODE_LIBRARY", "ONLY")
            .define("CMAKE_FIND_ROOT_PATH_MODE_INCLUDE", "ONLY")
            .define("CMAKE_RUST_COMPILER_TARGET", "x86_64-pc-windows-gnu");
    } else if target_os == "macos" {
        let osx_arch = match target_arch.as_str() {
            "aarch64" => "arm64",
            "x86_64" => "x86_64",
            other => other,
        };
        if let Ok(triple) = env::var("TARGET") {
            cfg.define("CMAKE_RUST_COMPILER_TARGET", triple);
        }
        cfg.define("CMAKE_SYSTEM_NAME", "Darwin")
            .define("CMAKE_OSX_ARCHITECTURES", osx_arch)
            .define("CMAKE_BUILD_WITH_INSTALL_RPATH", "ON")
            .define("CMAKE_INSTALL_RPATH", "@executable_path");
    } else if target_os == "android" {
        for var in [
            "_CARGO_NDK_LINK_CLANG",
            "_CARGO_NDK_LINK_TARGET",
            "_CARGO_NDK_LDFLAGS",
            "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER",
        ] {
            // SAFETY: build script is single-threaded before spawning CMake.
            unsafe { env::remove_var(var) };
        }
        let ndk = env::var_os("ANDROID_NDK_HOME")
            .or_else(|| env::var_os("ANDROID_NDK_ROOT"))
            .or_else(|| env::var_os("NDK_HOME"))
            .map(PathBuf::from)
            .expect("ANDROID_NDK_HOME must be set when building renet-server for Android");
        let toolchain = ndk.join("build/cmake/android.toolchain.cmake");
        assert!(
            toolchain.exists(),
            "Android toolchain file missing at {}",
            toolchain.display()
        );
        let android_abi = match target_arch.as_str() {
            "aarch64" => "arm64-v8a",
            "arm" => "armeabi-v7a",
            "x86_64" => "x86_64",
            "x86" => "x86",
            other => panic!("Unsupported Android arch {other} for renet-server"),
        };
        let api = env::var("CARGO_NDK_API").unwrap_or_else(|_| "24".to_owned());
        let triple = env::var("TARGET").unwrap_or_else(|_| "aarch64-linux-android".to_owned());
        cfg.define("CMAKE_SYSTEM_NAME", "Android")
            .define("CMAKE_TOOLCHAIN_FILE", &toolchain)
            .define("ANDROID_NDK", &ndk)
            .define("CMAKE_ANDROID_NDK", &ndk)
            .define("ANDROID_ABI", android_abi)
            .define("CMAKE_ANDROID_ARCH_ABI", android_abi)
            .define("ANDROID_PLATFORM", format!("android-{api}"))
            .define("CMAKE_SYSTEM_VERSION", &api)
            .define("ANDROID_ARM_NEON", "ON")
            .define("ANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES", "ON")
            .define("ANDROID_STL", "c++_static")
            .define("CARGO_NDK_TARGET", triple)
            .define("CARGO_NDK_API", api)
            .define("ANDROID_PACKAGE_NAME", "de.shareui.renet")
            .define("ANDROID_PACKAGE_NAME_JNI", "de_shareui_renet");
    } else if target_os == "linux" {
        cfg.define("CMAKE_BUILD_WITH_INSTALL_RPATH", "ON")
            .define("CMAKE_INSTALL_RPATH", "$ORIGIN");
    }
    if let Ok(jobs) = env::var("NUM_JOBS") {
        cfg.build_arg(format!("-j{jobs}"));
    }
    let dst = cfg.build();
    let build_dir = dst.join("build");
    let exe = if target_os == "windows" {
        "DDNet-Server.exe"
    } else if target_os == "android" {
        "libDDNet-Server.so"
    } else {
        "DDNet-Server"
    };
    let mut bin = build_dir.join(exe);
    if !bin.exists() {
        // Multi-config generators (MSVC) put it under the configuration name.
        bin = build_dir.join(build_type).join(exe);
    }
    assert!(
        bin.exists(),
        "CMake finished but {} is missing",
        bin.display()
    );

    // Lay the server out next to cargo's own binaries: target/<profile>/server/
    // holds the real binary and its `data` directory.
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let profile_dir = out_dir.ancestors().nth(3).unwrap().to_path_buf();
    let server_dir = profile_dir.join("renet-server");
    fs::create_dir_all(&server_dir).unwrap();
    let target_bin = server_dir.join(exe);
    // a running server keeps the old file busy: replace it instead of
    // writing into it
    let _ = fs::remove_file(&target_bin);
    fs::copy(&bin, &target_bin).unwrap();
    if target_os != "android" {
        copy_dir(&build_dir.join("data"), &server_dir.join("data"));
        for f in ["storage.cfg", "autoexec_server.cfg"] {
            let p = src.join(f);
            if p.exists() {
                fs::copy(&p, server_dir.join(f)).unwrap();
            }
        }
    }
    if target_os == "windows" {
        for dll in [
            "curl/windows/lib64/libcurl.dll",
            "curl/windows/lib64/zlib1.dll",
            "sqlite3/windows/lib64/sqlite3.dll",
            "ssp/windows/lib64/libssp-0.dll",
            "opus/windows/lib64/libwinpthread-1.dll",
        ] {
            let p = src.join("ddnet-libs").join(dll);
            if p.exists() {
                fs::copy(&p, server_dir.join(p.file_name().unwrap())).unwrap();
            }
        }
    }
    println!("cargo:rustc-env=DDNET_SERVER_DIR={}", server_dir.display());
}

fn clear_stale_windows_gnu_cache(cmake_build_dir: &Path, src: &Path) {
    let cache = cmake_build_dir.join("CMakeCache.txt");
    let Ok(contents) = fs::read_to_string(&cache) else {
        return;
    };
    let src_str = src.to_string_lossy();
    let stale_root = contents
        .lines()
        .any(|line| line.starts_with("CMAKE_FIND_ROOT_PATH:") && !line.ends_with('='));
    let stale_ssp = contents.lines().any(|line| {
        line.strip_prefix("SSP_LIBRARY:FILEPATH=")
            .is_some_and(|p| !p.starts_with(src_str.as_ref()))
    });
    if stale_root || stale_ssp {
        let _ = fs::remove_file(&cache);
    }
}

fn copy_dir(from: &Path, to: &Path) {
    if !from.exists() {
        return;
    }
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let dest = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&path, &dest);
        } else {
            let fresh = dest
                .metadata()
                .and_then(|d| Ok((d.len(), d.modified()?)))
                .ok()
                == path
                    .metadata()
                    .and_then(|s| Ok((s.len(), s.modified()?)))
                    .ok();
            if !fresh {
                fs::copy(&path, &dest).unwrap();
            }
        }
    }
}
