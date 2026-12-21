//! `SCommand_Init` and `SCommand_Shutdown` of the fragment against the
//! original, over driver strings (served by the traced `glGetString`),
//! requested versions, block-list state, backend type, LOD bias and debug
//! mode. Compared: init error, capabilities, block state, error string, the
//! driver strings, the GL call trace, the logs and the shader sources.

use renet_backend_gl::{BackendType, Capabilities, Gl3Processor, GlConfig, InitParams};
use renet_backend_gl_parity::{
    DataStorage, GlWindow, Report, capture, cpp_fragment_init, fake_strings, ffi, glew_init,
    glow_context, lock, take_cpp_logs, take_rust_logs, take_sources, take_trace,
};

struct Case {
    gles: bool,
    vendor: &'static str,
    version: &'static str,
    requested: (i32, i32, i32),
    blocked: i32,
    lod: i32,
    dbg: i32,
}

struct Sides {
    cpp: GlWindow,
    rust: GlWindow,
    processor: Gl3Processor,
    glew: (i32, i32, i32),
}

impl Sides {
    fn new() -> Self {
        let cpp = GlWindow::open(0, 0, 64, 64);
        let rust = GlWindow::open(80, 0, 64, 64);
        cpp.make_current();
        let glew = glew_init();
        rust.make_current();
        // SAFETY: the Rust window's context is current, and is made current
        // again before every use of the processor.
        let processor = unsafe { Gl3Processor::new(glow_context()) };
        Sides {
            cpp,
            rust,
            processor,
            glew,
        }
    }

    fn run(&mut self, case: &Case, report: &mut Report) -> bool {
        let config = GlConfig {
            gfx_gl_texture_lod_bias: case.lod,
            gfx_driver_is_blocked: case.blocked,
            dbg_gfx: case.dbg,
        };
        let caps_in = Capabilities::default();

        self.cpp.make_current();
        // SAFETY: a live window; a new fragment.
        unsafe { ffi::cpp_backendgl_fragment_new(self.cpp.raw()) };
        fake_strings(Some((case.vendor, case.version, "fake renderer")));
        capture(true);
        let cpp = cpp_fragment_init(
            case.gles,
            case.requested,
            self.glew,
            &config,
            (64, 64),
            &caps_in,
        );
        if cpp.init_error == 0 {
            // SAFETY: the fragment was initialized.
            unsafe { ffi::cpp_backendgl_fragment_shutdown() };
        }
        capture(false);
        let (cpp_trace, cpp_logs, cpp_sources) = (take_trace(), take_cpp_logs(), take_sources());

        self.rust.make_current();
        capture(true);
        self.processor.reset();
        let params = InitParams {
            storage: &DataStorage,
            requested_backend: if case.gles {
                BackendType::OpenGlEs
            } else {
                BackendType::OpenGl
            },
            requested_version: case.requested,
            glew_version: self.glew,
            texture_lod_bias: case.lod,
            dbg_gfx: case.dbg,
        };
        let mut caps = caps_in;
        let mut blocked = case.blocked;
        let outcome = self.processor.init(&params, &mut caps, &mut blocked);
        if outcome.init_error == 0 {
            self.processor.shutdown();
        }
        capture(false);
        fake_strings(None);
        let (rust_trace, rust_logs, rust_sources) =
            (take_trace(), take_rust_logs(), take_sources());

        report.compare_text(
            "init trace",
            &cpp_trace,
            &rust_trace,
            |r| &mut r.trace_lines,
            |r| &mut r.trace_mismatches,
        );
        report.compare_text(
            "init log",
            &cpp_logs,
            &rust_logs,
            |r| &mut r.log_lines,
            |r| &mut r.log_mismatches,
        );
        report.shader_sources += cpp_sources.len();
        if cpp_sources != rust_sources {
            report.shader_source_mismatches += 1;
        }
        report.replies += 1;
        let rust_result = (
            outcome.init_error,
            blocked,
            caps,
            outcome.error_string.map(str::to_owned),
            (outcome.vendor, outcome.version, outcome.renderer),
        );
        let cpp_result = (
            cpp.init_error,
            cpp.driver_is_blocked,
            cpp.caps,
            cpp.error_string,
            cpp.strings,
        );
        if rust_result != cpp_result {
            report.reply_mismatches += 1;
            eprintln!(
                "{} / {:?}: {cpp_result:?}\n vs {rust_result:?}",
                case.version, case.requested
            );
        }
        cpp.init_error == 0
    }
}

#[test]
fn init_matches_cpp() {
    let _guard = lock();
    let versions = [
        "4.5 (Core Profile) Mesa 25.2.8",
        "4.6.0 NVIDIA 535.54",
        "3.3.0 NVIDIA",
        "3.3.1",
        "3.2 Mesa",
        "3.1",
        "3.0 Mesa 10.0",
        "2.1 Mesa 7.0",
        "2.0",
        "1.5",
        "1.4.0",
        "4",
        "x4.5",
        "",
        "12345678901.1",
        "OpenGL ES 3.2 Mesa",
        "OpenGL ES-CM 1.1",
        "4.0.5 - Build 26.20.100.7900",
    ];
    let requested = [
        (3, 3, 0),
        (4, 0, 0),
        (4, 6, 0),
        (5, 0, 0),
        (3, 3, 1),
        (3, 0, 0),
        (3, 2, 0),
        (2, 1, 0),
        (2, 0, 0),
        (1, 5, 0),
    ];
    let vendors = ["Mesa", "Intel"];

    let mut sides = Sides::new();
    let mut report = Report::default();
    let (mut cases, mut succeeded) = (0, 0);
    for version in versions {
        for &req in &requested {
            for blocked in [0, 1] {
                for vendor in vendors {
                    for gles in [false, true] {
                        // GLES requests of the desktop fragment only for a few versions
                        if gles
                            && !version.starts_with("OpenGL ES")
                            && version != "4.5 (Core Profile) Mesa 25.2.8"
                        {
                            continue;
                        }
                        let case = Case {
                            gles,
                            vendor,
                            version,
                            requested: req,
                            blocked,
                            lod: -500,
                            dbg: 0,
                        };
                        cases += 1;
                        succeeded += sides.run(&case, &mut report) as usize;
                    }
                }
            }
        }
    }
    // LOD bias variants (0 skips the sampler LOD bias calls)
    for lod in [0, 1000, -15000, 15000, -1] {
        let case = Case {
            gles: false,
            vendor: "Mesa",
            version: "4.5 (Core Profile) Mesa",
            requested: (3, 3, 0),
            blocked: 0,
            lod,
            dbg: 0,
        };
        cases += 1;
        succeeded += sides.run(&case, &mut report) as usize;
    }
    println!(
        "init cases {cases} ({succeeded} initialized): {}",
        report.summary()
    );
    for p in &report.first_problems {
        println!("{p}");
    }
    assert!(report.is_clean());
}

#[test]
fn init_debug_output_matches_cpp() {
    let _guard = lock();
    // fresh contexts: the debug callback is installed once per context
    let mut sides = Sides::new();
    let mut report = Report::default();
    let case = Case {
        gles: false,
        vendor: "Mesa",
        version: "4.5 (Core Profile) Mesa",
        requested: (3, 3, 0),
        blocked: 0,
        lod: -500,
        dbg: 1,
    };
    assert!(sides.run(&case, &mut report));
    println!("debug init: {}", report.summary());
    for p in &report.first_problems {
        println!("{p}");
    }
    assert!(report.is_clean());
}
