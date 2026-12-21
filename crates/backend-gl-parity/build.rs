//! Compiles the original OpenGL 3.3 backend fragment (with its OpenGL calls
//! routed through the tracing wrappers of `cpp/trace.cpp`), what it needs
//! from `base/` and `engine/`, the vendored GLEW, and the `cpp_backendgl_*`
//! shim that drives it on an offscreen GLX window.
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let src = manifest.join("../../build/ddnet-resources/src");
    let gen_dir = manifest.join("../../target/vendor-gen/src");
    let glew = src.join("engine/external/glew");
    let cpp = manifest.join("cpp");

    let upstream = [
        "engine/client/backend/glsl_shader_compiler.cpp",
        "engine/client/backend/backend_base.cpp",
        "engine/client/blocklist_driver.cpp",
        "engine/gfx/image_manipulation.cpp",
        "engine/gfx/image.cpp",
        "engine/shared/linereader.cpp",
        "base/mem.cpp",
        "base/io.cpp",
        "base/fs.cpp",
        "base/str.cpp",
        "base/time.cpp",
        "base/log.cpp",
        "base/dbg.cpp",
        "base/color.cpp",
        "base/thread.cpp",
        "base/sphore.cpp",
    ];
    // the original GL sources, each included by a traced wrapper
    let traced = [
        "traced_backend_opengl.cpp",
        "traced_backend_opengl3.cpp",
        "traced_opengl_sl.cpp",
        "traced_opengl_sl_program.cpp",
    ];
    for f in [
        "opengl/backend_opengl.cpp",
        "opengl/backend_opengl3.cpp",
        "opengl/opengl_sl.cpp",
        "opengl/opengl_sl_program.cpp",
    ] {
        println!(
            "cargo:rerun-if-changed={}",
            src.join("engine/client/backend").join(f).display()
        );
    }

    let mut c = cc::Build::new();
    c.warnings(false)
        .include(&glew)
        .define("GLEW_STATIC", None)
        .define("GLEW_NO_GLU", None)
        .file(glew.join("glew.c"))
        .file(cpp.join("glx.c"));
    println!("cargo:rerun-if-changed={}", cpp.join("glx.c").display());
    c.compile("renet_backendgl_glew");

    let mut b = cc::Build::new();
    b.cpp(true)
        .std("c++20")
        .include(&src)
        .include(&gen_dir)
        .include(&glew)
        .include(&cpp)
        .warnings(false)
        .define("CONF_FAMILY_UNIX", None)
        .define("BACKEND_NO_SDL", None)
        .define("GLEW_STATIC", None)
        .define("GLEW_NO_GLU", None);
    for f in upstream {
        let path = src.join(f);
        println!("cargo:rerun-if-changed={}", path.display());
        b.file(path);
    }
    for f in traced.iter().chain(["trace.cpp", "shim.cpp"].iter()) {
        let path = cpp.join(f);
        println!("cargo:rerun-if-changed={}", path.display());
        b.file(path);
    }
    println!(
        "cargo:rerun-if-changed={}",
        cpp.join("gl_redirect.h").display()
    );
    b.compile("renet_backendgl_cpp");
    // static libs resolve left to right: the shim before GLEW
    println!("cargo:rustc-link-lib=static=renet_backendgl_glew");
    // there is no libGL.so development link, only the runtime library
    println!("cargo:rustc-link-arg=-l:libGL.so.1");
    println!("cargo:rustc-link-lib=dylib=X11");
}
