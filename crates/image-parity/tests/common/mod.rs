//! Shared pieces of the differential tests: the C++ shim's ABI, a
//! deterministic RNG, log capture on both sides and image helpers.
#![allow(dead_code, clippy::needless_range_loop)]

// Links the compiled C++ (bundled in the library crate).
extern crate renet_image_parity;

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char};

use renet_image::{ImageFormat, ImageInfo};

unsafe extern "C" {
    pub fn cpp_image_take_logs(out: *mut c_char, cap: usize) -> usize;
    pub fn cpp_image_free(p: *mut u8);
    pub fn cpp_image_pixel_size(fmt: i32) -> usize;
    pub fn cpp_image_format_name(fmt: i32) -> *const c_char;
    pub fn cpp_image_data_size(w: usize, h: usize, fmt: i32) -> usize;
    pub fn cpp_image_data_equals(
        w1: usize,
        h1: usize,
        f1: i32,
        p1: *const u8,
        w2: usize,
        h2: usize,
        f2: i32,
        p2: *const u8,
    ) -> bool;
    pub fn cpp_image_pixel_color(
        w: usize,
        h: usize,
        fmt: i32,
        data: *const u8,
        x: usize,
        y: usize,
        out: *mut f32,
    );
    pub fn cpp_image_set_pixel_color(
        w: usize,
        h: usize,
        fmt: i32,
        data: *mut u8,
        x: usize,
        y: usize,
        color: *const f32,
    );
    pub fn cpp_image_copy_rect_from(
        dw: usize,
        dh: usize,
        dfmt: i32,
        dest: *mut u8,
        sw: usize,
        sh: usize,
        sfmt: i32,
        src: *const u8,
        src_x: usize,
        src_y: usize,
        width: usize,
        height: usize,
        dest_x: usize,
        dest_y: usize,
    );
    pub fn cpp_image_convert_to_rgba(
        w: usize,
        h: usize,
        fmt: i32,
        data: *const u8,
        dest: *mut u8,
    ) -> bool;
    pub fn cpp_image_convert_to_rgba_inplace(
        w: usize,
        h: usize,
        fmt: i32,
        data: *const u8,
        was_rgba: *mut bool,
        new_fmt: *mut i32,
    ) -> *mut u8;
    pub fn cpp_image_grayscale(w: usize, h: usize, fmt: i32, data: *mut u8);
    pub fn cpp_image_grayscale_rect(
        w: usize,
        h: usize,
        fmt: i32,
        data: *mut u8,
        x: usize,
        y: usize,
        rw: usize,
        rh: usize,
    );
    pub fn cpp_image_colorize(
        w: usize,
        h: usize,
        fmt: i32,
        data: *mut u8,
        hue: f32,
        sat: f32,
        x: usize,
        y: usize,
        rw: usize,
        rh: usize,
    );
    pub fn cpp_image_dilate(data: *mut u8, w: i32, h: i32);
    pub fn cpp_image_dilate_sub(data: *mut u8, w: i32, h: i32, x: i32, y: i32, sw: i32, sh: i32);
    pub fn cpp_image_resize(data: *const u8, w: i32, h: i32, nw: i32, nh: i32, bpp: i32)
    -> *mut u8;
    pub fn cpp_image_highest_bit(v: i32) -> i32;
    pub fn cpp_image_load_png(
        png: *const u8,
        size: usize,
        ctx: *const c_char,
        w: *mut usize,
        h: *mut usize,
        fmt: *mut i32,
        data: *mut *mut u8,
        incompatible: *mut i32,
    ) -> bool;
    pub fn cpp_image_load_png_file(
        path: *const c_char,
        w: *mut usize,
        h: *mut usize,
        fmt: *mut i32,
        data: *mut *mut u8,
        incompatible: *mut i32,
    ) -> bool;
    pub fn cpp_image_save_png(
        w: usize,
        h: usize,
        fmt: i32,
        data: *const u8,
        out: *mut *mut u8,
        size: *mut usize,
    ) -> bool;
}

/// xorshift64* — deterministic corpora.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
    pub fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + self.below(hi - lo + 1)
    }
    pub fn byte(&mut self) -> u8 {
        self.next_u64() as u8
    }
    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.byte()).collect()
    }
    pub fn f32_unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

pub const FORMATS: [ImageFormat; 4] = [
    ImageFormat::Rgb,
    ImageFormat::Rgba,
    ImageFormat::R,
    ImageFormat::Ra,
];

pub fn format_from_i32(v: i32) -> ImageFormat {
    match v {
        0 => ImageFormat::Rgb,
        1 => ImageFormat::Rgba,
        2 => ImageFormat::R,
        3 => ImageFormat::Ra,
        _ => panic!("format {v}"),
    }
}

/// Random image data with a structure picked from noise, gradients, flat
/// areas and alpha patterns.
pub fn random_image(rng: &mut Rng, w: usize, h: usize, format: ImageFormat) -> ImageInfo {
    let ps = format.pixel_size();
    let mut img = ImageInfo::new(w, h, format);
    let kind = rng.below(5);
    let base = rng.bytes(4);
    for y in 0..h {
        for x in 0..w {
            for c in 0..ps {
                let v = match kind {
                    0 => rng.byte(),
                    1 => (x * 7 + y * 3 + c * 50) as u8,
                    2 => base[c],
                    3 => {
                        if rng.chance(10) {
                            rng.byte()
                        } else {
                            base[c]
                        }
                    }
                    _ => [0u8, 1, 9, 10, 11, 254, 255][rng.below(7)],
                };
                img.data[(y * w + x) * ps + c] = v;
            }
        }
    }
    img
}

pub fn random_size(rng: &mut Rng, max: usize) -> (usize, usize) {
    match rng.below(6) {
        0 => (1, 1),
        1 => (1, rng.range(1, max)),
        2 => (rng.range(1, max), 1),
        _ => (rng.range(1, max), rng.range(1, max)),
    }
}

// --- log capture ---

thread_local! {
    static RUST_LOGS: RefCell<String> = const { RefCell::new(String::new()) };
}

struct Capture;

impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        let level = match record.level() {
            log::Level::Error => 0,
            log::Level::Warn => 1,
            log::Level::Info => 2,
            log::Level::Debug => 3,
            log::Level::Trace => 4,
        };
        RUST_LOGS.with(|l| {
            l.borrow_mut()
                .push_str(&format!("{level}|{}|{}\n", record.target(), record.args()))
        });
    }
    fn flush(&self) {}
}

static CAPTURE: Capture = Capture;

pub fn init_logs() {
    let _ = log::set_logger(&CAPTURE);
    log::set_max_level(log::LevelFilter::Trace);
}

pub fn take_rust_logs() -> String {
    RUST_LOGS.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

pub fn take_cpp_logs() -> String {
    unsafe {
        let n = cpp_image_take_logs(std::ptr::null_mut(), 0);
        let mut buf = vec![0u8; n];
        cpp_image_take_logs(buf.as_mut_ptr().cast(), n);
        String::from_utf8_lossy(&buf).into_owned()
    }
}

pub fn cstr(s: &str) -> CString {
    CString::new(s).unwrap()
}

pub fn format_name_cpp(fmt: i32) -> String {
    unsafe {
        CStr::from_ptr(cpp_image_format_name(fmt))
            .to_string_lossy()
            .into_owned()
    }
}

/// Takes ownership of a malloc'd C++ buffer.
pub unsafe fn take_buf(p: *mut u8, n: usize) -> Vec<u8> {
    let v = unsafe { std::slice::from_raw_parts(p, n) }.to_vec();
    unsafe { cpp_image_free(p) };
    v
}

/// Counts comparisons and the first few mismatches for a report line.
pub struct Tally {
    pub name: &'static str,
    pub total: usize,
    pub same: usize,
    pub failures: Vec<String>,
}

impl Tally {
    pub fn new(name: &'static str) -> Self {
        Tally {
            name,
            total: 0,
            same: 0,
            failures: Vec::new(),
        }
    }
    pub fn check(&mut self, ok: bool, what: impl FnOnce() -> String) {
        self.total += 1;
        if ok {
            self.same += 1;
        } else if self.failures.len() < 8 {
            self.failures.push(what());
        }
    }
    pub fn finish(self) {
        println!(
            "PARITY {}: {}/{} identical",
            self.name, self.same, self.total
        );
        assert!(
            self.failures.is_empty(),
            "{}: {}/{} identical; first mismatches:\n{}",
            self.name,
            self.same,
            self.total,
            self.failures.join("\n")
        );
    }
}
