//! Links SDL2 like DDNet does: the system library when pkg-config finds it
//! (unless `RENET_PREFER_BUNDLED_LIBS=1`), otherwise a `libSDL2-2.0.so.0` from
//! the system library directories or DDNet's bundled `ddnet-libs/sdl`.
use std::env;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=RENET_SDL2_LIB");
    println!("cargo::rerun-if-env-changed=RENET_PREFER_BUNDLED_LIBS");

    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let res_dir = env::var_os("DEP_DDNET_RESOURCES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../build/ddnet-resources"));
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let prefer_bundled = env::var("RENET_PREFER_BUNDLED_LIBS").is_ok_and(|v| v == "1");

    if os == "windows" {
        let sub = if arch == "x86" { "lib32" } else { "lib64" };
        let dir = res_dir.join("ddnet-libs/sdl/windows").join(sub);
        println!("cargo::rustc-link-search=native={}", dir.display());
        println!("cargo::rustc-link-lib=SDL2");
        return;
    }

    if os == "android" {
        let sub = match arch.as_str() {
            "aarch64" => "libarm64",
            "arm" => "libarm",
            "x86_64" => "lib64",
            "x86" => "lib32",
            _ => panic!("renet-sdl: unsupported Android arch {arch}"),
        };
        let dir = res_dir.join("ddnet-libs/sdl/android").join(sub);
        assert!(
            dir.join("libSDL2.a").exists(),
            "renet-sdl: libSDL2.a not found at {}",
            dir.display()
        );
        println!("cargo::rustc-link-search=native={}", dir.display());
        println!("cargo::rustc-link-lib=static:+whole-archive=SDL2");
        for lib in ["EGL", "GLESv1_CM", "GLESv2", "GLESv3", "log", "android", "OpenSLES"] {
            println!("cargo::rustc-link-lib={lib}");
        }

        let res_src = res_dir.join("src");
        let shim = manifest.join("cpp/android_shim.cpp");
        println!("cargo::rerun-if-changed={}", shim.display());

        let mut c = cc::Build::new();
        c.warnings(false)
            .include(&res_src)
            .define("CONF_FAMILY_UNIX", None)
            .define("CONF_PLATFORM_ANDROID", None)
            .define("ANDROID_PACKAGE_NAME", "\"de.shareui.renet\"")
            .file(res_src.join("engine/external/md5/md5.c"));
        c.compile("renet_sdl_android_c");

        let mut cpp = cc::Build::new();
        cpp.cpp(true)
            .std("c++20")
            .cpp_set_stdlib(None)
            .warnings(false)
            .include(&res_src)
            .include(res_dir.join("ddnet-libs/sdl/include/android"))
            .define("CONF_FAMILY_UNIX", None)
            .define("CONF_PLATFORM_ANDROID", None)
            .define("ANDROID_PACKAGE_NAME", "\"de.shareui.renet\"")
            .file(&shim);
        for rel in [
            "android/android_main.cpp",
            "base/hash.cpp",
            "base/hash_bundled.cpp",
            "base/hash_libtomcrypt.cpp",
            "engine/shared/linereader.cpp",
        ] {
            let p = res_src.join(rel);
            println!("cargo::rerun-if-changed={}", p.display());
            cpp.file(p);
        }
        cpp.compile("renet_sdl_android_cpp");
        return;
    }

    if os == "macos" {
        if !prefer_bundled && pkg_config_probe() {
            return;
        }
        let sub = if arch == "aarch64" {
            "libarm64"
        } else {
            "lib64"
        };
        let fw_dir = res_dir.join("ddnet-libs/sdl/mac").join(sub);
        let framework = fw_dir.join("SDL2.framework");
        assert!(
            framework.exists(),
            "renet-sdl: SDL2.framework not found at {}",
            framework.display()
        );
        println!("cargo::rustc-link-search=framework={}", fw_dir.display());
        println!("cargo::rustc-link-lib=framework=SDL2");
        println!("cargo::rustc-link-arg=-Wl,-rpath,@executable_path");
        println!("cargo::rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
        return;
    }

    if !prefer_bundled && pkg_config_probe() {
        return;
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let bundled_lib = res_dir.join("ddnet-libs/sdl/linux/lib64/libSDL2-2.0.so.0");
    let has_bundled = arch == "x86_64";
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = env::var_os("RENET_SDL2_LIB") {
        candidates.push(PathBuf::from(p));
    }
    if prefer_bundled && has_bundled {
        candidates.push(bundled_lib.clone());
    }
    let arch_lib_dir = if arch == "aarch64" {
        "/usr/lib/aarch64-linux-gnu"
    } else {
        "/usr/lib/x86_64-linux-gnu"
    };
    for dir in [arch_lib_dir, "/usr/lib64", "/usr/lib", "/usr/local/lib"] {
        candidates.push(Path::new(dir).join("libSDL2-2.0.so.0"));
    }
    if !prefer_bundled && has_bundled {
        candidates.push(bundled_lib);
    }

    let Some(lib) = candidates.into_iter().find(|p| p.exists()) else {
        panic!(
            "renet-sdl: SDL2 not found (pkg-config sdl2, system libSDL2-2.0.so.0 or ddnet-libs)"
        );
    };
    let link = out.join("libSDL2.so");
    let _ = std::fs::remove_file(&link);
    #[cfg(unix)]
    std::os::unix::fs::symlink(&lib, &link).unwrap();
    println!("cargo::rustc-link-search=native={}", out.display());
    println!("cargo::rustc-link-lib=dylib=SDL2");
    if prefer_bundled {
        println!("cargo::rustc-link-arg=-Wl,-rpath,$ORIGIN");
    } else if let Some(dir) = lib.parent() {
        println!("cargo::rustc-link-arg=-Wl,-rpath,{}", dir.display());
    }
}

fn pkg_config_probe() -> bool {
    let Ok(output) = std::process::Command::new("pkg-config")
        .args(["--libs", "sdl2"])
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    for flag in String::from_utf8_lossy(&output.stdout).split_whitespace() {
        if let Some(dir) = flag.strip_prefix("-L") {
            println!("cargo::rustc-link-search=native={dir}");
        } else if let Some(name) = flag.strip_prefix("-l") {
            println!("cargo::rustc-link-lib={name}");
        }
    }
    true
}
