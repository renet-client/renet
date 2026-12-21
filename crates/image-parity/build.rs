//! Compiles the original C++ image code (and the base files it needs) plus
//! the `cpp_image_*` C ABI shim, linked against the system libpng and zlib.
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let src = manifest.join("../../build/ddnet-resources/src");
    let shim = manifest.join("cpp/shim.cpp");
    let upstream = [
        "engine/gfx/image.cpp",
        "engine/gfx/image_manipulation.cpp",
        "engine/gfx/image_loader.cpp",
        "base/mem.cpp",
        "base/io.cpp",
        "base/fs.cpp",
        "base/str.cpp",
    ];
    println!("cargo:rerun-if-changed={}", shim.display());
    let mut b = cc::Build::new();
    b.cpp(true)
        .std("c++20")
        .include(&src)
        .warnings(false)
        .define("CONF_FAMILY_UNIX", None);
    // libpng's headers (png.h is also in /usr/include on most systems)
    if let Ok(out) = std::process::Command::new("pkg-config")
        .args(["--cflags-only-I", "libpng"])
        .output()
    {
        for flag in String::from_utf8_lossy(&out.stdout).split_whitespace() {
            if let Some(dir) = flag.strip_prefix("-I") {
                b.include(dir);
            }
        }
    }
    for f in upstream {
        let path = src.join(f);
        println!("cargo:rerun-if-changed={}", path.display());
        b.file(path);
    }
    b.file(&shim);
    b.compile("renet_image_cpp");
    println!("cargo:rustc-link-lib=png16");
    println!("cargo:rustc-link-lib=z");
}
