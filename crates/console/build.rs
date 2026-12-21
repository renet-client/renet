//! Only with `--features parity`: compiles the original C++ console from
//! `vendor/ddnet` plus `parity/shim.cpp` for the differential tests. A
//! normal build compiles no C++.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "parity")]
    parity::build();
}

#[cfg(feature = "parity")]
mod parity {
    use std::path::PathBuf;

    pub fn build() {
        let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let root = manifest.join("../../build/ddnet-resources/src");
        let list = manifest.join("parity/files.list");
        println!("cargo:rerun-if-changed={}", list.display());
        println!(
            "cargo:rerun-if-changed={}",
            manifest.join("parity/shim.cpp").display()
        );
        let mut b = cc::Build::new();
        b.cpp(true)
            .std("c++20")
            .include(&root)
            .warnings(false)
            .define("CONF_FAMILY_UNIX", None);
        for line in std::fs::read_to_string(&list).unwrap().lines() {
            let line = line.trim();
            if !line.is_empty() && !line.starts_with('#') {
                let p = root.join(line);
                println!("cargo:rerun-if-changed={}", p.display());
                b.file(p);
            }
        }
        b.file(manifest.join("parity/shim.cpp"));
        b.compile("renet_console_cpp");
    }
}
