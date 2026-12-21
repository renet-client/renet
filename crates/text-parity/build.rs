//! Compiles the original text renderer (`CTextRender`) with the graphics
//! frontend (`CGraphics_Threaded`) it draws through and what they need, plus
//! the `cpp_text_*` shim with its recording backend and font storage.
//!
//! `base/time.cpp` is left out: the shim defines `time_get_nanoseconds` so
//! the cursor blink clock is driven by the test program.
use std::path::PathBuf;

fn include_dirs(b: &mut cc::Build, package: &str) {
    if let Ok(out) = std::process::Command::new("pkg-config")
        .args(["--cflags-only-I", package])
        .output()
    {
        for flag in String::from_utf8_lossy(&out.stdout).split_whitespace() {
            if let Some(dir) = flag.strip_prefix("-I") {
                b.include(dir);
            }
        }
    }
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let src = manifest.join("../../build/ddnet-resources/src");
    let gen_dir = manifest.join("../../target/vendor-gen/src");
    let shim = manifest.join("cpp/shim.cpp");
    let upstream = [
        "engine/client/text.cpp",
        "engine/shared/json.cpp",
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
        "base/log.cpp",
        "base/dbg.cpp",
        "base/color.cpp",
        "engine/shared/jobs.cpp",
        "base/thread.cpp",
        "base/sphore.cpp",
    ];
    println!("cargo:rerun-if-changed={}", shim.display());

    // json-parser is C
    let mut c = cc::Build::new();
    c.warnings(false)
        .file(src.join("engine/external/json-parser/json.c"));
    c.compile("renet_text_json_parser");

    let mut b = cc::Build::new();
    b.cpp(true)
        .std("c++20")
        .include(&src)
        .include(&gen_dir)
        .warnings(false)
        .define("CONF_FAMILY_UNIX", None);
    include_dirs(&mut b, "libpng");
    include_dirs(&mut b, "freetype2");
    for f in upstream {
        let path = src.join(f);
        println!("cargo:rerun-if-changed={}", path.display());
        b.file(path);
    }
    for f in ["generated/client_data.cpp", "generated/client_data7.cpp"] {
        b.file(gen_dir.join(f));
    }
    b.file(&shim);
    b.compile("renet_text_cpp");
    println!("cargo:rustc-link-lib=freetype");
    println!("cargo:rustc-link-lib=png16");
    println!("cargo:rustc-link-lib=z");
}
