use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const DDNET_REPO: &str = "https://github.com/ddnet/ddnet.git";
const DDNET_COMMIT: &str = "81a2cb137033e75048ef3427432bc381720f6766";

fn run_git(dir: Option<&Path>, args: &[&str]) {
    let mut cmd = Command::new("git");
    if let Some(d) = dir {
        cmd.current_dir(d);
    }
    cmd.args(args);
    let status = cmd
        .status()
        .unwrap_or_else(|e| panic!("failed to run git {}: {e}", args.join(" ")));
    assert!(
        status.success(),
        "git {} failed with {status}",
        args.join(" ")
    );
}

fn manifest_matches(manifest_path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(manifest_path) else {
        return false;
    };
    let expected_commit = format!("\"commit\": \"{DDNET_COMMIT}\"");
    let expected_repo = format!("\"repo\": \"{DDNET_REPO}\"");
    text.contains(&expected_commit) && text.contains(&expected_repo)
}

fn write_manifest(manifest_path: &Path) {
    if let Some(parent) = manifest_path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let json = format!(
        "{{\n  \"repo\": \"{DDNET_REPO}\",\n  \"commit\": \"{DDNET_COMMIT}\"\n}}\n"
    );
    fs::write(manifest_path, json).unwrap();
}

fn resources_ready(res_dir: &Path) -> bool {
    res_dir.join("CMakeLists.txt").is_file()
        && res_dir.join("src/base/mem.cpp").is_file()
        && res_dir.join("ddnet-libs/sdl/linux/lib64/libSDL2-2.0.so.0").is_file()
}

fn clone_resources(res_dir: &Path) {
    if res_dir.exists() {
        fs::remove_dir_all(res_dir).expect("failed to clear stale build/ddnet-resources");
    }
    fs::create_dir_all(res_dir).unwrap();
    run_git(Some(res_dir), &["init"]);
    run_git(Some(res_dir), &["remote", "add", "origin", DDNET_REPO]);
    run_git(
        Some(res_dir),
        &["fetch", "--depth", "1", "origin", DDNET_COMMIT],
    );
    run_git(Some(res_dir), &["checkout", "--detach", "FETCH_HEAD"]);
    run_git(
        Some(res_dir),
        &[
            "submodule",
            "update",
            "--init",
            "--depth",
            "1",
            "ddnet-libs",
        ],
    );
}

fn generate_cpp_reference(res_dir: &Path, gen_out: &Path) {
    let py = ["python3", "python"]
        .into_iter()
        .find(|p| Command::new(p).arg("--version").output().is_ok());
    let Some(py) = py else {
        return;
    };
    let jobs: &[(&str, &[&str])] = &[
        ("client_data.cpp", &["datasrc/compile.py", "client_content_source"]),
        ("client_data.h", &["datasrc/compile.py", "client_content_header"]),
        ("data_types.h", &["datasrc/compile.py", "content_types_header"]),
        ("protocol.cpp", &["datasrc/compile.py", "network_source"]),
        ("protocol.h", &["datasrc/compile.py", "network_header"]),
        ("server_data.cpp", &["datasrc/compile.py", "server_content_source"]),
        ("server_data.h", &["datasrc/compile.py", "server_content_header"]),
        ("client_data7.cpp", &["-m", "datasrc.seven.compile", "client_content_source"]),
        ("client_data7.h", &["-m", "datasrc.seven.compile", "client_content_header"]),
        ("protocol7.cpp", &["-m", "datasrc.seven.compile", "network_source"]),
        ("protocol7.h", &["-m", "datasrc.seven.compile", "network_header"]),
        ("protocolglue.h", &["datasrc/crosscompile.py", "map_header"]),
        ("protocolglue_generated.cpp", &["datasrc/crosscompile.py", "map_source"]),
        ("wordlist.h", &["scripts/wordlist.py"]),
        ("git_revision.cpp", &["scripts/git_revision.py"]),
    ];
    if jobs.iter().all(|(f, _)| gen_out.join(f).is_file()) {
        return;
    }
    fs::create_dir_all(gen_out).unwrap();
    for (out_name, args) in jobs {
        let out_path = gen_out.join(out_name);
        if out_path.is_file() {
            continue;
        }
        let Ok(out) = Command::new(py)
            .current_dir(res_dir)
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .args(*args)
            .output()
        else {
            continue;
        };
        if out.status.success() {
            let _ = fs::write(&out_path, out.stdout);
        }
    }
}

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.parent().unwrap().parent().unwrap();
    let build_dir = root.join("build");
    let res_dir = build_dir.join("ddnet-resources");
    let manifest_path = build_dir.join("res.json");

    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={}", manifest_path.display());

    if !manifest_matches(&manifest_path) || !resources_ready(&res_dir) {
        clone_resources(&res_dir);
        write_manifest(&manifest_path);
    }

    let target_dir = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    generate_cpp_reference(&res_dir, &target_dir.join("vendor-gen/src/generated"));

    let abs = fs::canonicalize(&res_dir).unwrap_or(res_dir);
    println!("cargo::rustc-env=DDNET_RESOURCES_DIR={}", abs.display());
    println!("cargo::metadata=dir={}", abs.display());
}
