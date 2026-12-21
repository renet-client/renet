//! `CImageLoader::SavePng` (libpng 1.6 + zlib) against `renet_image::png::save_png`:
//! the files must be byte-identical.

mod common;

use common::*;
use renet_image::png::{load_png, save_png, save_png_file};
use renet_image::{ImageFormat, ImageInfo};

fn cpp_save(img: &ImageInfo) -> Vec<u8> {
    let mut p = std::ptr::null_mut();
    let mut n = 0;
    let ok = unsafe {
        cpp_image_save_png(
            img.width,
            img.height,
            img.format as i32,
            img.data.as_ptr(),
            &mut p,
            &mut n,
        )
    };
    assert!(ok);
    unsafe { take_buf(p, n) }
}

fn corpus() -> Vec<ImageInfo> {
    let mut rng = Rng::new(42);
    let mut images = Vec::new();
    for f in FORMATS {
        for (w, h) in [
            (1, 1),
            (1, 2),
            (2, 1),
            (1, 300),
            (300, 1),
            (3, 3),
            (7, 5),
            (64, 64),
            (127, 33),
        ] {
            images.push(random_image(&mut rng, w, h, f));
        }
    }
    for _ in 0..240 {
        let f = FORMATS[rng.below(4)];
        let (w, h) = random_size(&mut rng, 90);
        images.push(random_image(&mut rng, w, h, f));
    }
    // large enough to slide the 32K window, fill symbol buffers (block
    // splits) and produce several IDAT chunks
    for (w, h) in [(256, 256), (400, 300), (1024, 64), (97, 811)] {
        for f in [ImageFormat::Rgba, ImageFormat::Rgb] {
            images.push(random_image(&mut rng, w, h, f));
        }
    }
    // smooth content where filters and long matches matter
    let mut grad = ImageInfo::new(512, 384, ImageFormat::Rgba);
    for y in 0..384 {
        for x in 0..512 {
            let i = (y * 512 + x) * 4;
            grad.data[i..i + 4].copy_from_slice(&[
                x as u8,
                y as u8,
                ((x + y) / 4) as u8,
                if (x / 16 + y / 16) % 2 == 0 { 255 } else { 0 },
            ]);
        }
    }
    images.push(grad);
    // real assets: decode and re-save
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/ddnet-resources/data");
    let mut files = Vec::new();
    collect_pngs(&dir, &mut files);
    files.sort();
    for f in files.iter().step_by(6) {
        if let Ok(loaded) = load_png(&std::fs::read(f).unwrap(), "asset") {
            images.push(loaded.image);
        }
    }
    images
}

pub fn collect_pngs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            collect_pngs(&p, out);
        } else if p.extension().is_some_and(|e| e == "png") {
            out.push(p);
        }
    }
}

#[test]
fn save_png_bytes() {
    init_logs();
    let mut t = Tally::new("SavePng bytes");
    let mut roundtrip = Tally::new("SavePng -> LoadPng roundtrip");
    let images = corpus();
    let mut total_bytes = 0;
    for img in &images {
        let cpp = cpp_save(img);
        let rs = save_png(img);
        total_bytes += cpp.len();
        t.check(rs == cpp, || {
            let first = rs
                .iter()
                .zip(&cpp)
                .position(|(a, b)| a != b)
                .unwrap_or(rs.len().min(cpp.len()));
            format!(
                "{}x{} {:?}: len {} vs {}, first diff at {first}",
                img.width,
                img.height,
                img.format,
                rs.len(),
                cpp.len()
            )
        });
        let back = load_png(&rs, "roundtrip").unwrap();
        roundtrip.check(back.image == *img, || {
            format!("{}x{} {:?}", img.width, img.height, img.format)
        });
        take_rust_logs();
        take_cpp_logs();
    }
    println!(
        "SavePng corpus: {} images, {} bytes of C++ output",
        images.len(),
        total_bytes
    );
    t.finish();
    roundtrip.finish();
}

#[test]
fn save_png_file_variant() {
    init_logs();
    let mut t = Tally::new("SavePng(IOHANDLE) paths");
    let img = random_image(&mut Rng::new(5), 5, 4, ImageFormat::Rgb);
    let mut buf = Vec::new();
    t.check(
        save_png_file(Some(&mut buf), "x.png", &img).is_ok() && buf == cpp_save(&img),
        || "write".into(),
    );
    t.check(
        save_png_file(None::<&mut Vec<u8>>, "missing.png", &img).is_err(),
        || "no file".into(),
    );
    let logs = take_rust_logs();
    t.check(
        logs == "0|png|failed to open file for writing. filename='missing.png'\n",
        || logs.clone(),
    );
    t.finish();
}
