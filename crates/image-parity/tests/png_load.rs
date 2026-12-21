//! `CImageLoader::LoadPng` (libpng 1.6.43) against `renet_image::png::load_png`:
//! same acceptance, same decoded bytes, same `PngliteIncompatible` bits and
//! the same log lines, over the real assets, a generated corpus covering
//! every PNG kind and a corrupted corpus.

mod common;

use common::*;
use flate2::{Compress, Compression, FlushCompress};
use renet_image::png::{load_png, load_png_file};

#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    ok: bool,
    w: usize,
    h: usize,
    fmt: i32,
    data: Vec<u8>,
    incompatible: i32,
}

fn cpp_load(png: &[u8], ctx: &str) -> (Outcome, String) {
    let c = cstr(ctx);
    let (mut w, mut h, mut fmt, mut p, mut inc) = (0, 0, -1, std::ptr::null_mut(), -1);
    let ok = unsafe {
        cpp_image_load_png(
            png.as_ptr(),
            png.len(),
            c.as_ptr(),
            &mut w,
            &mut h,
            &mut fmt,
            &mut p,
            &mut inc,
        )
    };
    let data = if ok {
        unsafe { take_buf(p, w * h * cpp_image_pixel_size(fmt)) }
    } else {
        Vec::new()
    };
    let o = if ok {
        Outcome {
            ok,
            w,
            h,
            fmt,
            data,
            incompatible: inc,
        }
    } else {
        Outcome {
            ok,
            w: 0,
            h: 0,
            fmt: -1,
            data: Vec::new(),
            incompatible: inc,
        }
    };
    (o, take_cpp_logs())
}

fn rust_load(png: &[u8], ctx: &str) -> (Outcome, String) {
    let o = match load_png(png, ctx) {
        Ok(l) => Outcome {
            ok: true,
            w: l.image.width,
            h: l.image.height,
            fmt: l.image.format as i32,
            data: l.image.data,
            incompatible: l.pnglite_incompatible,
        },
        // the C++ out parameter is untouched on failure
        Err(_) => Outcome {
            ok: false,
            w: 0,
            h: 0,
            fmt: -1,
            data: Vec::new(),
            incompatible: -1,
        },
    };
    (o, take_rust_logs())
}

struct Compared {
    result: Tally,
    logs: Tally,
    accepted: usize,
}

impl Compared {
    fn new(name: &'static str, log_name: &'static str) -> Self {
        Compared {
            result: Tally::new(name),
            logs: Tally::new(log_name),
            accepted: 0,
        }
    }
    fn run(&mut self, png: &[u8], label: &str) {
        let (c, cl) = cpp_load(png, label);
        let (r, rl) = rust_load(png, label);
        if c.ok {
            self.accepted += 1;
        }
        self.result.check(c == r, || format!("{label}: cpp ok={} {}x{} fmt {} inc {} / rust ok={} {}x{} fmt {} inc {}\ncpp logs:\n{cl}rust logs:\n{rl}", c.ok, c.w, c.h, c.fmt, c.incompatible, r.ok, r.w, r.h, r.fmt, r.incompatible));
        self.logs
            .check(cl == rl, || format!("{label}:\ncpp:\n{cl}rust:\n{rl}"));
    }
    fn finish(self) {
        println!("  ({} accepted by the C++)", self.accepted);
        self.result.finish();
        self.logs.finish();
    }
}

fn collect_pngs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            collect_pngs(&p, out);
        } else if p.extension().is_some_and(|e| e == "png") {
            out.push(p);
        }
    }
}

fn asset_files() -> Vec<std::path::PathBuf> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/ddnet-resources/data");
    let mut files = Vec::new();
    collect_pngs(&dir, &mut files);
    files.sort();
    files
}

// --- a PNG writer for arbitrary (also invalid) files ---

fn chunk_bytes(name: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(name);
    out.extend_from_slice(data);
    let mut crc = crc32fast::Hasher::new();
    crc.update(name);
    crc.update(data);
    out.extend_from_slice(&crc.finalize().to_be_bytes());
    out
}

fn zlib(data: &[u8], level: u32, window_bits: u8) -> Vec<u8> {
    let mut c = Compress::new_with_window_bits(Compression::new(level), true, window_bits);
    let mut out = Vec::with_capacity(data.len() + 64);
    loop {
        let status = c
            .compress_vec(
                &data[c.total_in() as usize..],
                &mut out,
                FlushCompress::Finish,
            )
            .unwrap();
        if status == flate2::Status::StreamEnd {
            return out;
        }
        out.reserve(out.capacity().max(64));
    }
}

const SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

#[derive(Clone)]
struct Spec {
    w: u32,
    h: u32,
    bit_depth: u8,
    color_type: u8,
    interlace: u8,
}

fn channels(ct: u8) -> usize {
    match ct {
        2 => 3,
        4 => 2,
        6 => 4,
        _ => 1,
    }
}

fn rowbytes(pd: usize, w: usize) -> usize {
    (w * pd).div_ceil(8)
}

/// Filtered scanlines for `spec` (all passes for Adam7).
fn scanlines(rng: &mut Rng, spec: &Spec, palette_len: usize, bad_filter: bool) -> Vec<u8> {
    let pd = usize::from(spec.bit_depth) * channels(spec.color_type);
    let (w, h) = (spec.w as usize, spec.h as usize);
    let mut rows = Vec::new();
    if spec.interlace == 0 {
        rows.extend(std::iter::repeat_n(w, h));
    } else {
        const S: [usize; 7] = [0, 4, 0, 2, 0, 1, 0];
        const I: [usize; 7] = [8, 8, 4, 4, 2, 2, 1];
        const YS: [usize; 7] = [0, 0, 4, 0, 2, 0, 1];
        const YI: [usize; 7] = [8, 8, 8, 4, 4, 2, 2];
        for p in 0..7 {
            let pw = (w + I[p] - 1 - S[p]) / I[p];
            let ph = (h + YI[p] - 1 - YS[p]) / YI[p];
            if pw > 0 {
                rows.extend(std::iter::repeat_n(pw, ph));
            }
        }
    }
    let mut out = Vec::new();
    for (r, &pw) in rows.iter().enumerate() {
        let filter = if bad_filter && r == rows.len() / 2 {
            5 + rng.below(250) as u8
        } else {
            rng.below(5) as u8
        };
        out.push(filter);
        let n = rowbytes(pd, pw);
        if spec.color_type == 3 && rng.chance(70) && palette_len > 0 {
            // mostly valid indices, unfiltered so they stay valid
            *out.last_mut().unwrap() = 0;
            let bd = usize::from(spec.bit_depth);
            let mut row = vec![0u8; n];
            for i in 0..pw {
                let v = (rng.below(palette_len + 1).min((1 << bd) - 1)) as u8;
                let bit = i * bd;
                row[bit / 8] |= v << (8 - bd - bit % 8);
            }
            out.extend_from_slice(&row);
        } else {
            out.extend(rng.bytes(n));
        }
    }
    out
}

fn ancillary(rng: &mut Rng, spec: &Spec, iccp: &[u8]) -> Vec<Vec<u8>> {
    let mut chunks = Vec::new();
    let n = rng.below(4);
    for _ in 0..n {
        let c = match rng.below(19) {
            0 => chunk_bytes(
                b"gAMA",
                &[0, 0, 0xb1, 0x8f][..if rng.chance(85) { 4 } else { 3 }],
            ),
            1 => chunk_bytes(b"sRGB", &[rng.below(5) as u8]),
            2 => {
                let mut d = Vec::new();
                for v in [31270u32, 32900, 64000, 33000, 30000, 60000, 15000, 6000] {
                    d.extend_from_slice(&v.to_be_bytes());
                }
                chunk_bytes(b"cHRM", &d)
            }
            3 => chunk_bytes(b"pHYs", &[0, 0, 11, 19, 0, 0, 11, 19, 1]),
            4 => chunk_bytes(b"tEXt", b"Software\0renet test"),
            5 => {
                let mut d = b"Comment\0\0".to_vec();
                d.extend(zlib(b"compressed text", 6, 15));
                if rng.chance(30) {
                    d.truncate(d.len() - rng.range(1, 4));
                }
                chunk_bytes(b"zTXt", &d)
            }
            6 => {
                let mut d = b"Title\0".to_vec();
                if rng.chance(50) {
                    d.extend_from_slice(b"\x01\x00en\0Titel\0");
                    d.extend(zlib("international".as_bytes(), 9, 15));
                } else {
                    d.extend_from_slice(b"\x00\x00\0\0plain");
                }
                chunk_bytes(b"iTXt", &d)
            }
            7 => {
                let len = if spec.color_type == 3 {
                    1
                } else if spec.color_type & 2 != 0 {
                    6
                } else {
                    2
                };
                {
                    let n = if rng.chance(85) { len } else { len + 1 };
                    chunk_bytes(
                        b"bKGD",
                        &rng.bytes(n).iter().map(|b| b & 1).collect::<Vec<_>>(),
                    )
                }
            }
            8 => chunk_bytes(b"tIME", &[7, 0xea, rng.range(0, 13) as u8, 19, 12, 30, 0]),
            9 => {
                let len = if spec.color_type == 3 {
                    3
                } else {
                    channels(spec.color_type)
                };
                chunk_bytes(b"sBIT", &vec![spec.bit_depth.min(8); len])
            }
            10 => chunk_bytes(b"vpAg", &rng.bytes(9)),
            11 => {
                if iccp.is_empty() {
                    continue;
                }
                chunk_bytes(b"iCCP", iccp)
            }
            12 => chunk_bytes(
                b"eXIf",
                if rng.chance(70) {
                    b"MM\0*\0\0\0\x08"
                } else {
                    b"MI"
                },
            ),
            13 => chunk_bytes(b"oFFs", &[0, 0, 0, 1, 0, 0, 0, 2, 0]),
            14 => chunk_bytes(
                b"sCAL",
                if rng.chance(60) {
                    b"\x011.5\x002e3"
                } else {
                    b"\x01-1\x002"
                },
            ),
            15 => chunk_bytes(b"pCAL", b"calib\0\0\0\0\0\0\0\0\x0a\0\x02unit\x001.0\x002"),
            16 => chunk_bytes(b"sPLT", b"pal\0\x08\x01\x02\x03\x04\x00\x01"),
            17 => chunk_bytes(b"hIST", &[0, 1, 0, 2]),
            _ => {
                let n = rng.range(0, 7);
                chunk_bytes(b"tRNS", &rng.bytes(n))
            }
        };
        chunks.push(c);
    }
    chunks
}

struct Built {
    png: Vec<u8>,
    label: String,
}

fn build(rng: &mut Rng, iccp: &[u8], id: usize) -> Built {
    let (ct, bd) = [
        (0, 1),
        (0, 2),
        (0, 4),
        (0, 8),
        (0, 16),
        (2, 8),
        (2, 16),
        (3, 1),
        (3, 2),
        (3, 4),
        (3, 8),
        (4, 8),
        (4, 16),
        (6, 8),
        (6, 16),
    ][rng.below(15)];
    let (w, h) = match rng.below(6) {
        0 => (1, 1),
        1 => (rng.range(1, 9) as u32, rng.range(1, 9) as u32),
        _ => (rng.range(1, 70) as u32, rng.range(1, 50) as u32),
    };
    let spec = Spec {
        w,
        h,
        bit_depth: bd,
        color_type: ct,
        interlace: u8::from(rng.chance(35)),
    };
    let mut png = SIG.to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[bd, ct, 0, 0, spec.interlace]);
    png.extend(chunk_bytes(b"IHDR", &ihdr));
    let mut chunks = ancillary(rng, &spec, iccp);

    let palette_len = if ct == 3 || (ct & 2 != 0 && rng.chance(20)) {
        let max = if ct == 3 { 1 << bd } else { 256 };
        let extra = if rng.chance(10) { 4 } else { 0 };
        let n = rng.range(1, max.min(256) + extra);
        chunks.push(chunk_bytes(b"PLTE", &rng.bytes(n * 3)));
        n
    } else {
        0
    };
    // tRNS after PLTE (valid most of the time)
    if rng.chance(45) {
        let d = match ct {
            0 => {
                let v: u16 = if rng.chance(50) {
                    rng.below(1 << bd.min(8)) as u16
                } else {
                    rng.next_u64() as u16
                };
                v.to_be_bytes().to_vec()
            }
            2 => (0..3)
                .flat_map(|_| {
                    (if rng.chance(50) {
                        u16::from(rng.byte())
                    } else {
                        rng.next_u64() as u16
                    })
                    .to_be_bytes()
                })
                .collect(),
            3 => {
                let n = rng.range(1, palette_len.max(1));
                rng.bytes(n)
            }
            _ => rng.bytes(2),
        };
        chunks.push(chunk_bytes(b"tRNS", &d));
    }
    if rng.chance(15) {
        chunks.extend(ancillary(rng, &spec, iccp));
    }
    for c in chunks {
        png.extend(c);
    }

    let bad_filter = rng.chance(3);
    let raw = scanlines(rng, &spec, palette_len, bad_filter);
    let mut z = zlib(&raw, rng.below(10) as u32, rng.range(9, 15) as u8);
    match rng.below(40) {
        0 => z.truncate(z.len().saturating_sub(rng.range(1, 8))), // short stream
        1 => {
            // trailing garbage
            let n = rng.range(1, 20);
            z.extend(rng.bytes(n));
        }
        2 => {
            // wrong adler
            let n = z.len();
            z[n - 1] ^= 0x55;
        }
        3 => z[0] = (z[0] & 0x0f) | ((rng.range(0, 15) as u8) << 4), // CINFO
        4 => z[1] ^= 0x20,                                           // FDICT / header check
        _ => {}
    }
    // split into IDAT chunks, sometimes with empty ones
    let mut pos = 0;
    while pos < z.len() {
        let n = if rng.chance(50) {
            z.len() - pos
        } else {
            rng.range(1, (z.len() - pos).max(1))
        };
        if rng.chance(5) {
            png.extend(chunk_bytes(b"IDAT", &[]));
        }
        png.extend(chunk_bytes(b"IDAT", &z[pos..pos + n]));
        pos += n;
    }
    if rng.chance(10) {
        png.extend(chunk_bytes(b"tEXt", b"after\0idat"));
    }
    png.extend(chunk_bytes(b"IEND", &[]));
    Built {
        png,
        label: format!("gen{id}-ct{ct}-bd{bd}-i{}-{w}x{h}", spec.interlace),
    }
}

/// An iCCP payload taken from a real asset, when one has it.
fn real_iccp() -> Vec<u8> {
    for f in asset_files() {
        let d = std::fs::read(&f).unwrap();
        let mut p = 8;
        while p + 8 <= d.len() {
            let len = u32::from_be_bytes(d[p..p + 4].try_into().unwrap()) as usize;
            if &d[p + 4..p + 8] == b"iCCP" {
                return d[p + 8..p + 8 + len].to_vec();
            }
            p += 12 + len;
        }
    }
    Vec::new()
}

#[test]
fn load_real_assets() {
    init_logs();
    let mut cmp = Compared::new("LoadPng real assets", "LoadPng real assets logs");
    for f in asset_files() {
        let png = std::fs::read(&f).unwrap();
        cmp.run(&png, &f.file_name().unwrap().to_string_lossy());
    }
    cmp.finish();
}

#[test]
fn load_generated() {
    init_logs();
    let iccp = real_iccp();
    let mut rng = Rng::new(1234);
    let mut cmp = Compared::new("LoadPng generated", "LoadPng generated logs");
    for id in 0..4000 {
        let b = build(&mut rng, &iccp, id);
        cmp.run(&b.png, &b.label);
    }
    cmp.finish();
}

fn fix_crcs(png: &mut [u8]) {
    let mut p = 8;
    while p + 12 <= png.len() {
        let len = u32::from_be_bytes(png[p..p + 4].try_into().unwrap()) as usize;
        if p + 12 + len > png.len() {
            break;
        }
        let crc = crc32fast::hash(&png[p + 4..p + 8 + len]);
        png[p + 8 + len..p + 12 + len].copy_from_slice(&crc.to_be_bytes());
        p += 12 + len;
    }
}

#[test]
fn load_corrupted() {
    init_logs();
    let iccp = real_iccp();
    let mut rng = Rng::new(99);
    let mut cmp = Compared::new("LoadPng corrupted", "LoadPng corrupted logs");
    let assets: Vec<Vec<u8>> = asset_files()
        .iter()
        .step_by(7)
        .map(|f| std::fs::read(f).unwrap())
        .collect();
    for id in 0..5000 {
        let mut png = if rng.chance(25) {
            assets[rng.below(assets.len())].clone()
        } else {
            build(&mut rng, &iccp, id).png
        };
        let what = rng.below(9);
        match what {
            0 => png.truncate(rng.below(png.len())),
            1 | 2 => {
                // flip bytes; with CRCs fixed up afterwards half of the time
                for _ in 0..rng.range(1, 4) {
                    let i = rng.range(8, png.len() - 1);
                    png[i] ^= 1 << rng.below(8);
                }
                if what == 2 {
                    fix_crcs(&mut png);
                }
            }
            3 => {
                let i = rng.below(png.len());
                let n = rng.range(1, 16);
                let junk = rng.bytes(n);
                png.splice(i..i, junk);
            }
            4 => {
                // a chunk with a huge or out-of-range length
                let mut c = chunk_bytes(
                    &[b"tEXt", b"IDAT", b"zzZz", b"abcd"][rng.below(4)][..],
                    b"x",
                );
                let len: u32 = [0x8000_0000, 0x7fff_ffff, 9_000_000, 2][rng.below(4)];
                c[..4].copy_from_slice(&len.to_be_bytes());
                png.splice(33..33, c);
            }
            5 => {
                // an invalid chunk name or an unknown critical chunk
                let name: &[u8; 4] = [b"ABCD", b"ab1d", b"a\x00cd", b"tEX\xff"][rng.below(4)];
                let n = rng.below(10);
                let c = chunk_bytes(name, &rng.bytes(n));
                png.splice(33..33, c);
            }
            6 => {
                // chunks before IHDR / missing IHDR
                let c = chunk_bytes(
                    [&b"gAMA"[..], b"tEXt", b"PLTE", b"IDAT", b"IEND", b"tRNS"][rng.below(6)],
                    &[0, 0, 0xb1, 0x8f],
                );
                if rng.chance(50) {
                    png.splice(8..8, c);
                } else {
                    png.splice(8..33, c);
                }
            }
            7 => png[..8].copy_from_slice(
                &[
                    [137, 80, 78, 71, 13, 10, 26, 0],
                    [0; 8],
                    *b"\x89PNG\r\n\x1a\n",
                ][rng.below(3)],
            ),
            _ => {
                // IHDR field damage with a valid CRC
                let field = rng.range(16, 28);
                png[field] = [0, 1, 3, 5, 7, 9, 0xff, 0x10, 0x20][rng.below(9)];
                fix_crcs(&mut png);
            }
        }
        cmp.run(&png, &format!("corrupt{id}-{what}"));
    }
    // tiny files
    for n in 0..20 {
        cmp.run(&SIG[..n.min(8)], &format!("tiny{n}"));
    }
    cmp.finish();
}

#[test]
fn load_file_variant() {
    init_logs();
    let mut t = Tally::new("LoadPng(IOHANDLE)");
    let mut logs = Tally::new("LoadPng(IOHANDLE) logs");
    let dir = std::env::temp_dir().join(format!("renet-image-parity-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut rng = Rng::new(7);
    let iccp = real_iccp();
    let mut files: Vec<(std::path::PathBuf, Option<Vec<u8>>)> = asset_files()
        .into_iter()
        .step_by(40)
        .map(|f| (f, None))
        .collect();
    for id in 0..150 {
        let b = build(&mut rng, &iccp, id);
        files.push((dir.join(format!("{}.png", b.label)), Some(b.png)));
    }
    files.push((dir.join("does-not-exist.png"), None));
    for (path, content) in &files {
        if let Some(c) = content {
            std::fs::write(path, c).unwrap();
        }
        let p = path.to_string_lossy().into_owned();
        let c = cstr(&p);
        let (mut w, mut h, mut fmt, mut ptr, mut inc) = (0, 0, -1, std::ptr::null_mut(), -1);
        let ok = unsafe {
            cpp_image_load_png_file(c.as_ptr(), &mut w, &mut h, &mut fmt, &mut ptr, &mut inc)
        };
        let cdata = if ok {
            unsafe { take_buf(ptr, w * h * cpp_image_pixel_size(fmt)) }
        } else {
            Vec::new()
        };
        let cl = take_cpp_logs();
        let r = load_png_file(std::fs::File::open(path).ok(), &p);
        let rl = take_rust_logs();
        let same = match &r {
            Ok(l) => {
                ok && l.image.width == w
                    && l.image.height == h
                    && l.image.format as i32 == fmt
                    && l.image.data == cdata
                    && l.pnglite_incompatible == inc
            }
            Err(_) => !ok,
        };
        t.check(same, || format!("{p}: cpp {ok}"));
        logs.check(cl == rl, || format!("{p}:\ncpp:\n{cl}rust:\n{rl}"));
    }
    let _ = std::fs::remove_dir_all(&dir);
    t.finish();
    logs.finish();
}

fn inflate_all(z: &[u8]) -> Vec<u8> {
    let mut d = flate2::Decompress::new(true);
    let mut out = Vec::with_capacity(1 << 16);
    let _ = d.decompress_vec(z, &mut out, flate2::FlushDecompress::Finish);
    out
}

/// A random ancillary chunk with random (often invalid) content.
fn zoo_chunk(rng: &mut Rng, profile: &[u8]) -> Vec<u8> {
    let fixed = |rng: &mut Rng| -> [u8; 4] {
        match rng.below(6) {
            0 => [0, 0, 0, 0],
            1 => (rng.next_u64() as u32).to_be_bytes(),
            2 => [0x80, 0, 0, 1],
            _ => (rng.range(0, 110_000) as u32).to_be_bytes(),
        }
    };
    match rng.below(20) {
        0 => {
            let g: u32 = [
                0,
                15,
                16,
                45455,
                45000,
                100_000,
                625_000_000,
                625_000_001,
                0x8000_0000,
                rng.next_u64() as u32,
            ][rng.below(10)];
            chunk_bytes(b"gAMA", &g.to_be_bytes())
        }
        1 => {
            let mut v = [31270i64, 32900, 64000, 33000, 30000, 60000, 15000, 6000];
            let mut d = Vec::new();
            for x in &mut v {
                match rng.below(4) {
                    0 => *x += rng.range(0, 400) as i64 - 200,
                    1 => *x = rng.range(0, 100_000) as i64,
                    _ => {}
                }
                d.extend_from_slice(&(*x as u32).to_be_bytes());
            }
            if rng.chance(10) {
                d[..4].copy_from_slice(&fixed(rng));
            }
            chunk_bytes(b"cHRM", &d)
        }
        2 => chunk_bytes(
            b"sRGB",
            &[rng.below(6) as u8][..if rng.chance(90) { 1 } else { 0 }],
        ),
        3 | 4 => {
            // iCCP with a damaged profile header or tag table
            let mut p = profile.to_vec();
            if p.len() >= 132 {
                match rng.below(12) {
                    0 => {}
                    1 => p[0..4].copy_from_slice(&fixed(rng)),
                    2 => p[8] = rng.byte(),
                    3 => p[128..132].copy_from_slice(&(rng.range(0, 400) as u32).to_be_bytes()),
                    4 => p[64..68].copy_from_slice(&[0, 0, 0, rng.range(0, 6) as u8]),
                    5 => p[36] ^= 1,
                    6 => p[70] ^= 1,
                    7 => p[16..20].copy_from_slice(
                        [b"RGB ", b"GRAY", b"CMYK", b"\x01\x02\x03\x04"][rng.below(4)],
                    ),
                    8 => p[12..16].copy_from_slice(
                        [b"mntr", b"abst", b"link", b"nmcl", b"xxxx"][rng.below(5)],
                    ),
                    9 => p[20..24].copy_from_slice([b"XYZ ", b"Lab ", b"abcd"][rng.below(3)]),
                    10 => {
                        let t = 132 + 12 * rng.below(4);
                        if t + 12 <= p.len() {
                            p[t + 4..t + 8].copy_from_slice(&fixed(rng));
                        }
                    }
                    _ => p.truncate(rng.below(p.len())),
                }
            }
            let kw: &[u8] = [&b"ICC Profile"[..], b"", &[b'k'; 80], b"x"]
                [if rng.chance(85) { 0 } else { rng.range(1, 3) }];
            let mut d = kw.to_vec();
            d.push(0);
            d.push(if rng.chance(95) { 0 } else { 1 });
            let mut z = zlib(&p, 9, 15);
            if rng.chance(10) {
                z.extend(rng.bytes(3));
            }
            if rng.chance(10) {
                let n = z.len();
                z.truncate(n - rng.range(1, n.min(40)));
            }
            d.extend(z);
            chunk_bytes(b"iCCP", &d)
        }
        5 => {
            let n = rng.range(0, 30);
            let mut d = rng.bytes(n);
            if rng.chance(70) && n > 3 {
                d[0] = b'k';
                d[1] = 0;
                d[2] = [8, 16][rng.below(2)];
            }
            chunk_bytes(b"sPLT", &d)
        }
        6 => {
            let mut d = b"purpose\0".to_vec();
            d.extend_from_slice(&rng.bytes(8));
            let ty = rng.below(5) as u8;
            let np = rng.below(5) as u8;
            d.extend_from_slice(&[ty, np]);
            d.extend_from_slice(b"unit");
            for _ in 0..np {
                d.push(0);
                d.extend_from_slice([&b"1.5"[..], b"-2e3", b"x", b"", b"1e"][rng.below(5)]);
            }
            if rng.chance(20) {
                d.truncate(rng.below(d.len()));
            }
            chunk_bytes(b"pCAL", &d)
        }
        7 => {
            let parts: [&[u8]; 8] = [b"1", b"0", b"-1", b"1.5e3", b".5", b"5.", b"1e+", b"abc"];
            let mut d = vec![rng.range(0, 3) as u8];
            d.extend_from_slice(parts[rng.below(8)]);
            d.push(0);
            d.extend_from_slice(parts[rng.below(8)]);
            chunk_bytes(b"sCAL", &d)
        }
        8 => chunk_bytes(
            b"tIME",
            &[
                7,
                0xea,
                rng.range(0, 13) as u8,
                rng.range(0, 32) as u8,
                rng.range(0, 25) as u8,
                rng.range(0, 61) as u8,
                rng.range(0, 62) as u8,
            ],
        ),
        9 => {
            let n = rng.below(5) * 2 + rng.below(2);
            chunk_bytes(b"hIST", &rng.bytes(n))
        }
        10 => {
            let n = [1, 2, 6, 3][rng.below(4)];
            let b: Vec<u8> = (0..n).map(|_| [0u8, 1, 3, 255][rng.below(4)]).collect();
            chunk_bytes(b"bKGD", &b)
        }
        11 => {
            let n = rng.range(1, 5);
            let b: Vec<u8> = (0..n).map(|_| rng.range(0, 17) as u8).collect();
            chunk_bytes(b"sBIT", &b)
        }
        12 => chunk_bytes(
            b"eXIf",
            [&b"MM"[..], b"II", b"MI", b"M", b"IIxx"][rng.below(5)],
        ),
        13 => {
            let mut d = [b"key".to_vec(), b"".to_vec(), vec![b'k'; 80]][rng.below(3)].clone();
            d.push(0);
            d.push(rng.below(2) as u8);
            let n = rng.range(0, 300);
            let mut z = zlib(&rng.bytes(n), 6, 15);
            match rng.below(4) {
                0 => z.extend(rng.bytes(4)),
                1 => z.truncate(z.len() / 2),
                2 => z[0] = 0xf8,
                _ => {}
            }
            d.extend(z);
            chunk_bytes(b"zTXt", &d)
        }
        14 => {
            let mut d = b"key\0".to_vec();
            d.extend_from_slice(&[rng.below(3) as u8, rng.below(2) as u8]);
            d.extend_from_slice(b"de\0Schluessel\0");
            if d[4] == 1 {
                let mut z = zlib(b"compressed international text", 6, 15);
                if rng.chance(30) {
                    z.truncate(z.len() - 2);
                }
                d.extend(z);
            } else {
                d.extend_from_slice(b"text");
            }
            if rng.chance(15) {
                d.truncate(rng.below(d.len()));
            }
            chunk_bytes(b"iTXt", &d)
        }
        15 => {
            let n = rng.range(0, 20);
            chunk_bytes(b"tEXt", &rng.bytes(n))
        }
        16 => {
            let n = if rng.chance(80) { 9 } else { 8 };
            chunk_bytes(b"oFFs", &rng.bytes(n))
        }
        17 => {
            let n = if rng.chance(80) { 9 } else { 10 };
            chunk_bytes(b"pHYs", &rng.bytes(n))
        }
        18 => {
            let mut c = chunk_bytes(b"gAMA", &[0, 0, 0xb1, 0x8f]);
            let n = c.len();
            c[n - 1] ^= 1; // ancillary CRC error
            c
        }
        _ => {
            let name = [b"vpAg", b"prVW", b"zzzZ"][rng.below(3)];
            let n = rng.range(0, 12);
            chunk_bytes(name, &rng.bytes(n))
        }
    }
}

#[test]
fn load_chunk_zoo() {
    init_logs();
    let iccp = real_iccp();
    let profile = if iccp.is_empty() {
        Vec::new()
    } else {
        inflate_all(&iccp[iccp.iter().position(|&b| b == 0).unwrap() + 2..])
    };
    let mut rng = Rng::new(4242);
    let mut cmp = Compared::new(
        "LoadPng ancillary chunk zoo",
        "LoadPng ancillary chunk zoo logs",
    );
    for id in 0..3000 {
        let (ct, bd) = [
            (0, 8),
            (0, 2),
            (2, 8),
            (3, 4),
            (3, 8),
            (4, 8),
            (6, 8),
            (6, 16),
            (0, 16),
            (2, 16),
        ][rng.below(10)];
        let (w, h) = (rng.range(1, 12) as u32, rng.range(1, 12) as u32);
        let spec = Spec {
            w,
            h,
            bit_depth: bd,
            color_type: ct,
            interlace: u8::from(rng.chance(20)),
        };
        let mut png = SIG.to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[bd, ct, 0, 0, spec.interlace]);
        png.extend(chunk_bytes(b"IHDR", &ihdr));
        let palette_at = rng.below(8);
        let palette_len = if ct == 3 || rng.chance(15) {
            rng.range(1, 1 << bd.min(8))
        } else {
            0
        };
        let n = rng.range(1, 8);
        for i in 0..n {
            if i == palette_at && palette_len > 0 {
                png.extend(chunk_bytes(b"PLTE", &rng.bytes(palette_len * 3)));
            }
            png.extend(zoo_chunk(&mut rng, &profile));
        }
        if palette_len > 0 && palette_at >= n {
            png.extend(chunk_bytes(b"PLTE", &rng.bytes(palette_len * 3)));
        }
        if id % 500 == 0 {
            // the text chunk cache limit (1000)
            for k in 0..1003 {
                png.extend(chunk_bytes(
                    if k % 3 == 0 { b"zTXt" } else { b"tEXt" },
                    b"k\0v",
                ));
            }
        }
        let raw = scanlines(&mut rng, &spec, palette_len, false);
        png.extend(chunk_bytes(b"IDAT", &zlib(&raw, 6, 15)));
        png.extend(chunk_bytes(b"IEND", &[]));
        cmp.run(&png, &format!("zoo{id}"));
    }
    cmp.finish();
}

#[test]
fn load_zlib_window_edge_cases() {
    // Streams that use distances beyond the window their header declares,
    // split over IDAT chunks of every size: zlib's acceptance depends on the
    // call boundaries libpng creates.
    init_logs();
    let mut rng = Rng::new(77);
    let mut cmp = Compared::new(
        "LoadPng zlib window/header edge cases",
        "LoadPng zlib window/header edge cases logs",
    );
    for id in 0..600 {
        let w = rng.range(1, 64) as u32;
        let h = rng.range(1, 64) as u32;
        let spec = Spec {
            w,
            h,
            bit_depth: 8,
            color_type: [0, 2, 6][rng.below(3)],
            interlace: 0,
        };
        // repetitive rows so long-distance matches exist
        let n = rng.range(1, 700);
        let pattern = rng.bytes(n);
        let mut raw = scanlines(&mut rng, &spec, 0, false);
        let rb = raw.len() / h as usize;
        for (i, b) in raw.iter_mut().enumerate() {
            if i % rb != 0 {
                *b = pattern[i % pattern.len()];
            } else {
                *b = 0;
            }
        }
        let mut z = zlib(&raw, 9, 15);
        let cinfo = rng.range(0, 7) as u8;
        let cmf = (cinfo << 4) | 8;
        let mut flg = z[1] & 0xe0;
        flg += 0x1f - ((u16::from(cmf) << 8 | u16::from(flg)) % 31) as u8;
        z[0] = cmf;
        z[1] = flg;
        let mut png = SIG.to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, spec.color_type, 0, 0, 0]);
        png.extend(chunk_bytes(b"IHDR", &ihdr));
        let mut pos = 0;
        let step = rng.range(1, 600);
        while pos < z.len() {
            let n = step.min(z.len() - pos);
            png.extend(chunk_bytes(b"IDAT", &z[pos..pos + n]));
            pos += n;
        }
        png.extend(chunk_bytes(b"IEND", &[]));
        cmp.run(&png, &format!("window{id}-cinfo{cinfo}"));
    }
    cmp.finish();
}
