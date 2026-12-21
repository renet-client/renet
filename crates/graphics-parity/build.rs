//! Compiles the original graphics frontend (`CGraphics_Threaded`) and what it
//! needs, plus the `cpp_graphics_*` shim with its recording backend.
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let src = manifest.join("../../build/ddnet-resources/src");
    let gen_dir = manifest.join("../../target/vendor-gen/src");
    let shim = manifest.join("cpp/shim.cpp");
    let upstream = [
        "engine/client/graphics_threaded.cpp",
        "engine/client/graphics_threaded_sprites.cpp",
        "engine/client/warning.cpp",
        "engine/graphics.cpp",
        "engine/gfx/image.cpp",
        "engine/gfx/image_manipulation.cpp",
        "engine/gfx/image_loader.cpp",
        "base/mem.cpp",
        "base/io.cpp",
        "base/fs.cpp",
        "base/str.cpp",
        "base/time.cpp",
        "base/log.cpp",
        "base/dbg.cpp",
        "base/color.cpp",
        "engine/shared/jobs.cpp",
        "base/thread.cpp",
        "base/sphore.cpp",
    ];
    println!("cargo:rerun-if-changed={}", shim.display());
    let mut b = cc::Build::new();
    b.cpp(true)
        .std("c++20")
        .include(&src)
        .include(&gen_dir)
        .warnings(false)
        .define("CONF_FAMILY_UNIX", None);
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
    for f in ["generated/client_data.cpp", "generated/client_data7.cpp"] {
        b.file(gen_dir.join(f));
    }
    b.file(&shim);
    b.compile("renet_graphics_cpp");
    println!("cargo:rustc-link-lib=png16");
    println!("cargo:rustc-link-lib=z");
}
