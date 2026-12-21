//! Only with `--features parity`: compiles the original UI
//! (`game/client/ui*.cpp`, `lineinput.cpp`, `tooltips.cpp`) with the
//! original text renderer and graphics frontend from `vendor/ddnet`, plus
//! `parity/shim.cpp` (recording backend, fake input and the driver) for the
//! differential tests. A normal build compiles no C++.
//!
//! `base/time.cpp` is left out: the shim defines the clock functions so the
//! test drives them.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "parity")]
    parity::build();
}

#[cfg(feature = "parity")]
mod parity {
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

    pub fn build() {
        let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let src = manifest.join("../../build/ddnet-resources/src");
        let gen_dir = manifest.join("../../target/vendor-gen/src");
        let shim = manifest.join("parity/shim.cpp");
        let upstream = [
            // the UI
            "game/client/ui.cpp",
            "game/client/ui_rect.cpp",
            "game/client/ui_scrollregion.cpp",
            "game/client/ui_listbox.cpp",
            "game/client/ui_popups.cpp",
            "game/client/lineinput.cpp",
            "game/client/tooltips.cpp",
            // text and graphics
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
            "base/bytes.cpp",
            "base/hash.cpp",
            "base/hash_bundled.cpp",
            "base/hash_libtomcrypt.cpp",
            "base/unicode/tolower.cpp",
            "engine/shared/jobs.cpp",
            "base/thread.cpp",
            "base/sphore.cpp",
        ];
        println!("cargo:rerun-if-changed={}", shim.display());

        let mut c = cc::Build::new();
        c.warnings(false)
            .file(src.join("engine/external/json-parser/json.c"))
            .file(src.join("engine/external/md5/md5.c"));
        c.compile("renet_ui_c");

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
        for f in [
            "generated/client_data.cpp",
            "generated/client_data7.cpp",
            "generated/protocol.cpp",
        ] {
            b.file(gen_dir.join(f));
        }
        b.file(&shim);
        b.compile("renet_ui_cpp");
        println!("cargo:rustc-link-lib=freetype");
        println!("cargo:rustc-link-lib=png16");
        println!("cargo:rustc-link-lib=z");
    }
}
