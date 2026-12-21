//! Compiles the original C++ sources the differential tests compare against.
//!
//! Each module adds `cpp/<module>.list` (one upstream path per line, relative
//! to `vendor/ddnet/src`) and `cpp/<module>.cpp` (its C ABI shim). Generated
//! upstream sources live under `vendor-gen/` (see `scripts/`).
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.join("../../build/ddnet-resources/src");
    let gen_dir = manifest.join("../../target/vendor-gen");
    let cpp = manifest.join("cpp");
    println!("cargo:rerun-if-changed={}", cpp.display());
    let mut upstream = BTreeSet::new();
    let mut shims = Vec::new();
    let mut entries: Vec<_> = fs::read_dir(&cpp)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        println!("cargo:rerun-if-changed={}", p.display());
        match p.extension().and_then(|e| e.to_str()) {
            Some("list") => {
                for line in fs::read_to_string(&p).unwrap().lines() {
                    let line = line.trim();
                    if !line.is_empty() && !line.starts_with('#') {
                        upstream.insert(line.to_string());
                    }
                }
            }
            Some("cpp") => shims.push(p),
            _ => {}
        }
    }
    let mut b = cc::Build::new();
    b.cpp(true)
        .std("c++20")
        .include(&root)
        .include(gen_dir.join("src"))
        .warnings(false)
        .define("CONF_FAMILY_UNIX", None);
    for f in &upstream {
        let path = if let Some(g) = f.strip_prefix("generated/") {
            gen_dir.join("src/generated").join(g)
        } else {
            root.join(f)
        };
        println!("cargo:rerun-if-changed={}", path.display());
        b.file(path);
    }
    for s in &shims {
        b.file(s);
    }
    b.compile("renet_cpp_parity");
}
