use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct ShaderSpec {
    args: &'static [&'static str],
    input: &'static str,
    output: &'static str,
}

const SHADERS: &[ShaderSpec] = &[
    ShaderSpec { args: &[], input: "prim.frag", output: "prim.frag.spv" },
    ShaderSpec { args: &[], input: "color_lut.frag", output: "color_lut.frag.spv" },
    ShaderSpec { args: &[], input: "prim.vert", output: "prim.vert.spv" },
    ShaderSpec { args: &["-DTW_TEXTURED"], input: "prim.frag", output: "prim_textured.frag.spv" },
    ShaderSpec { args: &["-DTW_TEXTURED"], input: "prim.vert", output: "prim_textured.vert.spv" },
    ShaderSpec { args: &[], input: "prim3d.frag", output: "prim3d.frag.spv" },
    ShaderSpec { args: &[], input: "prim3d.vert", output: "prim3d.vert.spv" },
    ShaderSpec { args: &["-DTW_TEXTURED"], input: "prim3d.frag", output: "prim3d_textured.frag.spv" },
    ShaderSpec { args: &["-DTW_TEXTURED"], input: "prim3d.vert", output: "prim3d_textured.vert.spv" },
    ShaderSpec { args: &[], input: "text.frag", output: "text.frag.spv" },
    ShaderSpec { args: &[], input: "text.vert", output: "text.vert.spv" },
    ShaderSpec { args: &[], input: "primex.frag", output: "primex.frag.spv" },
    ShaderSpec { args: &[], input: "primex.vert", output: "primex.vert.spv" },
    ShaderSpec { args: &[], input: "primex.frag", output: "primex_rotationless.frag.spv" },
    ShaderSpec { args: &["-DTW_ROTATIONLESS"], input: "primex.vert", output: "primex_rotationless.vert.spv" },
    ShaderSpec { args: &["-DTW_TEXTURED"], input: "primex.frag", output: "primex_tex.frag.spv" },
    ShaderSpec { args: &[], input: "primex.vert", output: "primex_tex.vert.spv" },
    ShaderSpec { args: &["-DTW_TEXTURED"], input: "primex.frag", output: "primex_tex_rotationless.frag.spv" },
    ShaderSpec { args: &["-DTW_ROTATIONLESS"], input: "primex.vert", output: "primex_tex_rotationless.vert.spv" },
    ShaderSpec { args: &[], input: "spritemulti.frag", output: "spritemulti.frag.spv" },
    ShaderSpec { args: &[], input: "spritemulti.vert", output: "spritemulti.vert.spv" },
    ShaderSpec { args: &["-DTW_PUSH_CONST"], input: "spritemulti.frag", output: "spritemulti_push.frag.spv" },
    ShaderSpec { args: &["-DTW_PUSH_CONST"], input: "spritemulti.vert", output: "spritemulti_push.vert.spv" },
    ShaderSpec { args: &[], input: "tile.frag", output: "tile.frag.spv" },
    ShaderSpec { args: &[], input: "tile.vert", output: "tile.vert.spv" },
    ShaderSpec { args: &["-DTW_TILE_TEXTURED"], input: "tile.frag", output: "tile_textured.frag.spv" },
    ShaderSpec { args: &["-DTW_TILE_TEXTURED"], input: "tile.vert", output: "tile_textured.vert.spv" },
    ShaderSpec { args: &[], input: "tile_border.frag", output: "tile_border.frag.spv" },
    ShaderSpec { args: &[], input: "tile_border.vert", output: "tile_border.vert.spv" },
    ShaderSpec { args: &["-DTW_TILE_TEXTURED"], input: "tile_border.frag", output: "tile_border_textured.frag.spv" },
    ShaderSpec { args: &["-DTW_TILE_TEXTURED"], input: "tile_border.vert", output: "tile_border_textured.vert.spv" },
    ShaderSpec { args: &[], input: "quad.frag", output: "quad.frag.spv" },
    ShaderSpec { args: &[], input: "quad.vert", output: "quad.vert.spv" },
    ShaderSpec { args: &["-DTW_QUAD_GROUPED"], input: "quad.frag", output: "quad_grouped.frag.spv" },
    ShaderSpec { args: &["-DTW_QUAD_GROUPED"], input: "quad.vert", output: "quad_grouped.vert.spv" },
    ShaderSpec { args: &["-DTW_QUAD_TEXTURED"], input: "quad.frag", output: "quad_textured.frag.spv" },
    ShaderSpec { args: &["-DTW_QUAD_TEXTURED"], input: "quad.vert", output: "quad_textured.vert.spv" },
    ShaderSpec { args: &["-DTW_QUAD_TEXTURED", "-DTW_QUAD_GROUPED"], input: "quad.frag", output: "quad_grouped_textured.frag.spv" },
    ShaderSpec { args: &["-DTW_QUAD_TEXTURED", "-DTW_QUAD_GROUPED"], input: "quad.vert", output: "quad_grouped_textured.vert.spv" },
];

fn find_program(names: &[&str]) -> Option<String> {
    for name in names {
        if Command::new(name).arg("--version").output().is_ok() {
            return Some((*name).to_owned());
        }
    }
    None
}

fn compile_shaders(manifest: &Path, res_dir: &Path, out_dir: &Path) {
    let shader_dir = manifest.join("shaders");
    let spv_dir = out_dir.join("spv");
    fs::create_dir_all(&spv_dir).unwrap();

    let win_glslang = res_dir.join("ddnet-libs/vulkan/windows/lib64/glslangValidator.exe");
    let glslang = find_program(&["glslangValidator", "glslang"])
        .or_else(|| win_glslang.exists().then(|| win_glslang.to_string_lossy().into_owned()))
        .expect("renet-backend-vulkan: glslangValidator or glslang is required to compile Vulkan shaders");
    let spirv_opt = find_program(&["spirv-opt"]);

    println!("cargo::rerun-if-changed={}", shader_dir.display());

    let mut table = String::from("pub fn lookup_shader(path: &str) -> Option<&'static [u8]> {\n    match path {\n");
    for spec in SHADERS {
        let input = shader_dir.join(spec.input);
        let output = spv_dir.join(spec.output);
        let tmp = spv_dir.join(format!("{}.tmp", spec.output));
        println!("cargo::rerun-if-changed={}", input.display());

        let mut cmd = Command::new(&glslang);
        cmd.arg("--quiet").arg("--client").arg("vulkan100");
        for arg in spec.args {
            cmd.arg(arg);
        }
        cmd.arg(&input).arg("-o").arg(&tmp);
        let status = cmd.status().expect("failed to run glslangValidator");
        assert!(status.success(), "glslangValidator failed for {}", spec.output);

        if let Some(opt) = &spirv_opt {
            let status = Command::new(opt)
                .arg("-O")
                .arg(&tmp)
                .arg("-o")
                .arg(&output)
                .status()
                .expect("failed to run spirv-opt");
            assert!(status.success(), "spirv-opt failed for {}", spec.output);
            let _ = fs::remove_file(&tmp);
        } else {
            fs::rename(&tmp, &output).unwrap();
        }

        let key = format!("shader/vulkan/{}", spec.output);
        let path_str = output.to_string_lossy().replace('\\', "\\\\");
        table.push_str(&format!(
            "        \"{key}\" => Some(include_bytes!(\"{path_str}\")),\n"
        ));
    }
    table.push_str("        _ => None,\n    }\n}\n");
    fs::write(out_dir.join("shaders_embed.rs"), table).unwrap();
}

fn add_pkg_includes(build: &mut cc::Build, package: &str) {
    let mut cfg = pkg_config::Config::new();
    cfg.cargo_metadata(false);
    if let Ok(lib) = cfg.probe(package) {
        for p in &lib.include_paths {
            build.include(p);
        }
    }
}

fn find_static_lib(compiler: &cc::Tool, name: &str) -> Option<PathBuf> {
    let mut cmd = compiler.to_command();
    let out = cmd
        .arg(format!("-print-file-name={name}"))
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let p = PathBuf::from(s);
    p.is_file().then_some(p)
}

fn main() {
    println!("cargo::rerun-if-env-changed=RENET_PREFER_BUNDLED_LIBS");
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let res_dir = env::var_os("DEP_DDNET_RESOURCES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../build/ddnet-resources"));

    compile_shaders(&manifest, &res_dir, &out_dir);

    let cpp_dir = manifest.join("cpp");
    let res_src = res_dir.join("src");
    println!("cargo::rerun-if-changed={}", cpp_dir.join("shim.cpp").display());
    println!(
        "cargo::rerun-if-changed={}",
        cpp_dir.join("engine/client/backend/backend_base.h").display()
    );
    println!(
        "cargo::rerun-if-changed={}",
        cpp_dir.join("engine/client/backend/backend_base.cpp").display()
    );
    println!(
        "cargo::rerun-if-changed={}",
        cpp_dir
            .join("engine/client/backend/vulkan/backend_vulkan.h")
            .display()
    );
    println!(
        "cargo::rerun-if-changed={}",
        cpp_dir
            .join("engine/client/backend/vulkan/backend_vulkan.cpp")
            .display()
    );

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let prefer_bundled = env::var("RENET_PREFER_BUNDLED_LIBS").is_ok_and(|v| v == "1");

    let mut b = cc::Build::new();
    b.cpp(true)
        .std("c++20")
        .warnings(false)
        .include(&cpp_dir)
        .include(&res_src)
        .define("CONF_BACKEND_VULKAN", None);

    let mut upstream = vec![
        "engine/gfx/image_manipulation.cpp",
        "engine/gfx/image.cpp",
        "base/mem.cpp",
        "base/io.cpp",
        "base/fs.cpp",
        "base/str.cpp",
        "base/time.cpp",
        "base/log.cpp",
        "base/aio.cpp",
        "base/secure.cpp",
        "base/unicode/tolower.cpp",
        "base/unicode/tolower_data.cpp",
        "base/dbg.cpp",
        "base/color.cpp",
        "base/thread.cpp",
        "base/sphore.cpp",
    ];

    if target_os == "windows" {
        b.define("CONF_FAMILY_WINDOWS", None)
            .define("WIN32_LEAN_AND_MEAN", None)
            .define("UNICODE", None)
            .define("_UNICODE", None)
            .include(res_dir.join("ddnet-libs/sdl/include/windows"))
            .include(res_dir.join("ddnet-libs/vulkan/include"));
        upstream.push("base/windows.cpp");
    } else if target_os == "macos" {
        b.define("CONF_FAMILY_UNIX", None);
        if !prefer_bundled {
            add_pkg_includes(&mut b, "sdl2");
            add_pkg_includes(&mut b, "vulkan");
        }
        b.include(res_dir.join("ddnet-libs/sdl/include/mac"))
            .include(res_dir.join("ddnet-libs/vulkan/include"));
        if let Some(sdk) = env::var_os("VULKAN_SDK") {
            b.include(PathBuf::from(sdk).join("include"));
        }
    } else if target_os == "android" {
        b.define("CONF_FAMILY_UNIX", None)
            .define("CONF_PLATFORM_ANDROID", None)
            .define("ANDROID_PACKAGE_NAME", "\"de.shareui.renet_e\"")
            .include(res_dir.join("ddnet-libs/sdl/include/android"))
            .include(res_dir.join("ddnet-libs/vulkan/include"));
    } else {
        b.define("CONF_FAMILY_UNIX", None);
        add_pkg_includes(&mut b, "sdl2");
        if !prefer_bundled {
            add_pkg_includes(&mut b, "vulkan");
        }
        b.include(res_dir.join("ddnet-libs/vulkan/include"));
    }

    b.file(cpp_dir.join("engine/client/backend/backend_base.cpp"));
    b.file(cpp_dir.join("engine/client/backend/vulkan/backend_vulkan.cpp"));
    b.file(cpp_dir.join("shim.cpp"));

    for f in upstream {
        let p = res_src.join(f);
        println!("cargo::rerun-if-changed={}", p.display());
        b.file(p);
    }

    let compiler = b.get_compiler();
    let static_libcpp = target_os == "android";
    let static_stdcpp = target_os != "macos"
        && target_os != "android"
        && (prefer_bundled || target_os == "windows")
        && target_env != "msvc"
        && find_static_lib(&compiler, "libstdc++.a").is_some();
    if static_stdcpp || static_libcpp {
        b.cpp_set_stdlib(None);
    }

    b.compile("renet_backend_vulkan_cpp");

    if static_libcpp {
        let cpp_static = find_static_lib(&compiler, "libc++_static.a")
            .expect("renet-backend-vulkan: libc++_static.a not found via Android NDK compiler");
        let cpp_abi = find_static_lib(&compiler, "libc++abi.a")
            .expect("renet-backend-vulkan: libc++abi.a not found via Android NDK compiler");
        // isolate libc++ archives so sysroot libc.a cannot shadow NDK api libc.so
        let cpp_dir = out_dir.join("android-cpp-libs");
        fs::create_dir_all(&cpp_dir).unwrap();
        for (src, name) in [(&cpp_static, "libc++_static.a"), (&cpp_abi, "libc++abi.a")] {
            let dst = cpp_dir.join(name);
            let _ = fs::remove_file(&dst);
            #[cfg(unix)]
            std::os::unix::fs::symlink(src, &dst).unwrap();
            #[cfg(not(unix))]
            fs::copy(src, &dst).unwrap();
        }
        println!("cargo::rustc-link-search=native={}", cpp_dir.display());
        println!("cargo::rustc-link-lib=static=c++_static");
        println!("cargo::rustc-link-lib=static=c++abi");
    } else if static_stdcpp {
        if let Some(p) = find_static_lib(&compiler, "libstdc++.a") {
            println!(
                "cargo::rustc-link-search=native={}",
                p.parent().unwrap().display()
            );
            println!("cargo::rustc-link-lib=static=stdc++");
        }
        if target_os == "windows" && target_env == "gnu" {
            println!("cargo::rustc-link-arg=-static-libgcc");
            println!("cargo::rustc-link-arg=-static-libstdc++");
        }
    }

    if target_os == "windows" {
        let vk_lib = res_dir.join("ddnet-libs/vulkan/windows/lib64");
        println!("cargo::rustc-link-search=native={}", vk_lib.display());
        println!("cargo::rustc-link-lib=vulkan-1");
        for sys in [
            "ws2_32", "ole32", "shell32", "advapi32", "user32", "gdi32", "winmm", "shlwapi",
            "uuid",
        ] {
            println!("cargo::rustc-link-lib={sys}");
        }
    } else if target_os == "macos" {
        link_macos_vulkan();
    } else if target_os == "android" {
        println!("cargo::rustc-link-lib=vulkan");
        println!("cargo::rustc-link-lib=android");
        println!("cargo::rustc-link-lib=log");
    } else {
        println!("cargo::rustc-link-lib=vulkan");
    }
}

fn link_macos_vulkan() {
    println!("cargo::rerun-if-env-changed=VULKAN_SDK");
    println!("cargo::rustc-link-arg=-Wl,-rpath,@executable_path");
    println!("cargo::rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");

    if let Some(sdk) = env::var_os("VULKAN_SDK") {
        let lib_dir = PathBuf::from(sdk).join("lib");
        if lib_dir.is_dir() {
            println!("cargo::rustc-link-search=native={}", lib_dir.display());
            if lib_dir.join("libvulkan.1.dylib").exists() || lib_dir.join("libvulkan.dylib").exists() {
                println!("cargo::rustc-link-lib=vulkan");
                return;
            }
            if lib_dir.join("libMoltenVK.dylib").exists() || lib_dir.join("libMoltenVK.a").exists() {
                println!("cargo::rustc-link-lib=MoltenVK");
                return;
            }
        }
    }

    let mut cfg = pkg_config::Config::new();
    cfg.cargo_metadata(true);
    if cfg.probe("vulkan").is_ok() {
        return;
    }

    for dir in ["/opt/homebrew/lib", "/usr/local/lib"] {
        let p = Path::new(dir);
        if p.join("libvulkan.1.dylib").exists() || p.join("libvulkan.dylib").exists() {
            println!("cargo::rustc-link-search=native={dir}");
            println!("cargo::rustc-link-lib=vulkan");
            return;
        }
        if p.join("libMoltenVK.dylib").exists() {
            println!("cargo::rustc-link-search=native={dir}");
            println!("cargo::rustc-link-lib=MoltenVK");
            return;
        }
    }

    println!("cargo::rustc-link-lib=vulkan");
}
