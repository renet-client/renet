//! The GLSL preprocessing (`CGLSLCompiler::ParseLine`, the source
//! `CGLSL::LoadShader` passes to `glShaderSource`) and the driver block list,
//! against the original.

use renet_backend_gl::glsl::{GlslCompiler, ShaderType, TextureReplaceType};
use renet_backend_gl::version::parse_blocklist_driver_versions;
use renet_backend_gl_parity::{
    GlWindow, cpp_blocklist, cpp_load_shader, cpp_parse_line, data_dir, glew_init, lock,
};

const SHADERS: [&str; 16] = [
    "pipeline.frag",
    "pipeline.vert",
    "prim.frag",
    "prim.vert",
    "primex.frag",
    "primex.vert",
    "quad.frag",
    "quad.vert",
    "spritemulti.frag",
    "spritemulti.vert",
    "text.frag",
    "text.vert",
    "tile.frag",
    "tile.vert",
    "tile_border.frag",
    "tile_border.vert",
];

const VERSIONS: [(i32, i32, i32); 11] = [
    (1, 1, 0),
    (1, 5, 0),
    (2, 0, 0),
    (2, 1, 0),
    (3, 0, 0),
    (3, 1, 0),
    (3, 2, 0),
    (3, 3, 0),
    (4, 0, 0),
    (4, 6, 0),
    (3, 4, 0),
];

fn compiler(cfg: &[i32; 8]) -> GlslCompiler {
    let mut c = GlslCompiler::new(cfg[0], cfg[1], cfg[2], cfg[3] != 0, cfg[4] as f32 / 1000.0);
    c.set_has_texture_array(cfg[5] != 0);
    c.set_texture_replace_type(match cfg[6] {
        0 => TextureReplaceType::Texture2D,
        1 => TextureReplaceType::Texture3D,
        _ => TextureReplaceType::Texture2DArray,
    });
    c
}

fn shader_type(cfg: &[i32; 8]) -> ShaderType {
    if cfg[7] != 0 {
        ShaderType::Fragment
    } else {
        ShaderType::Vertex
    }
}

/// Lines that reach the rewriting's edge cases.
fn synthetic_lines() -> Vec<String> {
    let mut v: Vec<String> = [
        "",
        "   ",
        "\t\t",
        "layout",
        "layout (location = 0)",
        "layout (location = 0) in vec4 inVertex;",
        "layout(location=1)in vec2 x;",
        "noperspective out vec4 QuadColor;",
        "noperspective centroid out vec4 c;",
        "noperspective  centroid  in vec4 c;",
        "noperspective",
        "smooth out vec2 a;",
        "flat in int b;",
        "flat",
        "flat ;",
        "out vec4 FragClr;",
        "in vec4 x;",
        "  out vec2 TexCoord;",
        "outer = 1;",
        "inner in x",
        "FragClr = vec4(1.0);",
        "FragClr.a = 0.5;",
        "\tvec4 tex = texture(gTextureSampler, vec3(texCoord.xy, texCoord.z));",
        "x = texture(a, texture(b, c)) + texture(d, e(f(g)));",
        "x = texture;",
        "x = texture (a , b);",
        "x = texture(a, (b);",
        "texture(a)",
        "vec4 c = texture(s, t) * texture(u, v);",
        "a.texture(b);",
        "texturex(a);",
        "if (x) { y = texture(z, w); }",
        "uniform sampler2DArray gTextureSampler;",
        "#ifdef TW_TEXTURED",
        "// layout comment in",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    // words around the 1023-byte limit of `aTmpStr`
    for n in [1022, 1023, 1024, 1500, 2047, 2048] {
        v.push(format!("{} in x", "a".repeat(n)));
        v.push(format!("{}texture(a, b)", "b".repeat(n)));
        v.push(format!("{} layout in", "c".repeat(n)));
    }
    v.push(format!("layout{} in vec2 x;", "d".repeat(1100)));
    v
}

fn all_configs() -> Vec<[i32; 8]> {
    let mut v = Vec::new();
    for &(major, minor, patch) in &VERSIONS {
        for gles in [0, 1] {
            for lod in [-500, 0, 1234] {
                for array in [0, 1] {
                    for replace in [0, 1, 2] {
                        for frag in [0, 1] {
                            v.push([major, minor, patch, gles, lod, array, replace, frag]);
                        }
                    }
                }
            }
        }
    }
    v
}

#[test]
fn parse_line_matches_cpp() {
    let _guard = lock();
    let mut lines = synthetic_lines();
    for f in SHADERS {
        let text = std::fs::read_to_string(format!("{}/shader/{f}", data_dir())).unwrap();
        lines.extend(text.lines().map(str::to_owned));
    }
    lines.sort();
    lines.dedup();
    let configs = all_configs();
    let (mut total, mut differing) = (0usize, 0usize);
    for cfg in &configs {
        let c = compiler(cfg);
        for line in &lines {
            let cpp = cpp_parse_line(cfg, line);
            let rust = c.parse_line(line.as_bytes(), shader_type(cfg));
            total += 1;
            if cpp != rust {
                differing += 1;
                if differing < 5 {
                    eprintln!(
                        "cfg {cfg:?} line {line:?}\n  C++  {:?}\n  Rust {:?}",
                        String::from_utf8_lossy(&cpp),
                        String::from_utf8_lossy(&rust)
                    );
                }
            }
        }
    }
    println!(
        "ParseLine: {} configs x {} lines = {total} compared, {differing} differing",
        configs.len(),
        lines.len()
    );
    assert_eq!(differing, 0);
}

#[test]
fn shader_sources_match_cpp() {
    let _guard = lock();
    let win = GlWindow::open(0, 0, 64, 64);
    win.make_current();
    glew_init();
    let define_sets: [&[(&str, &str)]; 4] = [
        &[],
        &[("TW_TEXTURED", "")],
        &[
            ("TW_MODERN_GL", ""),
            ("TW_TEXTURED", ""),
            ("TW_3D_TEXTURED", ""),
        ],
        &[("TW_QUAD_TEXTURED", ""), ("TW_MAX_QUADS", "256")],
    ];
    let mut files: Vec<String> = SHADERS.iter().map(|f| format!("shader/{f}")).collect();
    files.push("shader/missing.vert".into());
    let (mut total, mut differing, mut passed_to_gl) = (0usize, 0usize, 0usize);
    for cfg in all_configs().iter().filter(|c| c[4] != 1234) {
        let c = compiler(cfg);
        for defines in define_sets {
            let mut c = c.clone();
            for (n, v) in defines {
                c.add_define(n, v);
            }
            for file in &files {
                // the source type follows the file in the original's callers;
                // here every file is loaded with both types
                let cpp = cpp_load_shader(cfg, defines, file);
                let rust = std::fs::read(format!("{}/{file}", data_dir()))
                    .ok()
                    .and_then(|data| c.shader_lines(&data, shader_type(cfg)))
                    .map(|lines| lines.concat());
                total += 1;
                passed_to_gl += cpp.is_some() as usize;
                if cpp != rust {
                    differing += 1;
                    if differing < 3 {
                        eprintln!(
                            "cfg {cfg:?} {defines:?} {file}\n  C++  {cpp:?}\n  Rust {rust:?}"
                        );
                    }
                }
            }
        }
    }
    drop(win);
    println!(
        "LoadShader sources: {total} compared ({passed_to_gl} passed to GL), {differing} differing"
    );
    assert_eq!(differing, 0);
}

#[test]
fn blocklist_matches_cpp() {
    let vendors = [
        "Intel",
        "intel open source technology center",
        "AMD",
        "NVIDIA Corporation",
        "Mesa",
        "",
        "INTEL",
    ];
    let versions = [
        "4.6.0 - Build 26.20.100.7900",
        "4.6.0 - Build 27.20.100.8853",
        "4.6.0 - Build 27.20.100.8854",
        "4.6.0 - Build 26.20.100.7799",
        "4.6.0 - build 26.20.100.7900",
        "4.6.0 - Build 26.20.100",
        "4.6.0 - Build ..26.20.100.7900",
        "4.6.0 - Build 26..20.100.7900",
        "4.6.0 - Build x.y.z.w",
        "4.6.0 - Build 99999999999.1.2.3",
        "4.6.0 - Build -1.2.3.4",
        "Build ",
        "4.5 (Core Profile) Mesa 25.2.8",
        "",
    ];
    let (mut total, mut differing) = (0, 0);
    for v in vendors {
        for ver in versions {
            let cpp = cpp_blocklist(v, ver);
            let rust = parse_blocklist_driver_versions(v, ver).map(|b| {
                (
                    b.allowed_version.0,
                    b.allowed_version.1,
                    b.allowed_version.2,
                    b.requires_warning,
                )
            });
            total += 1;
            if cpp != rust {
                differing += 1;
                eprintln!("{v:?} {ver:?}: {cpp:?} vs {rust:?}");
            }
        }
    }
    println!("ParseBlocklistDriverVersions: {total} compared, {differing} differing");
    assert_eq!(differing, 0);
}
