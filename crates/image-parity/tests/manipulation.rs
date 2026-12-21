//! `CImageInfo` and `image_manipulation.cpp` against renet-image.

mod common;

use common::*;
use renet_image::manipulation as m;
use renet_image::{ColorRgba, ImageFormat, ImageInfo};

fn fmt_i(f: ImageFormat) -> i32 {
    f as i32
}

#[test]
fn image_info_basics() {
    let mut t = Tally::new("PixelSize/FormatName/DataSize");
    for f in FORMATS {
        t.check(
            unsafe { cpp_image_pixel_size(fmt_i(f)) } == f.pixel_size(),
            || format!("pixel size {f:?}"),
        );
        t.check(format_name_cpp(fmt_i(f)) == f.name(), || {
            format!("name {f:?}")
        });
        for (w, h) in [(0, 0), (1, 1), (3, 5), (17, 1), (1000, 1000)] {
            let img_size = w * h * f.pixel_size();
            t.check(
                unsafe { cpp_image_data_size(w, h, fmt_i(f)) } == img_size,
                || format!("data size {w}x{h} {f:?}"),
            );
        }
    }
    t.check(format_name_cpp(-1) == "UNDEFINED", || {
        "undefined name".into()
    });
    t.finish();
}

#[test]
fn data_equals() {
    let mut rng = Rng::new(1);
    let mut t = Tally::new("DataEquals");
    for _ in 0..400 {
        let f = FORMATS[rng.below(4)];
        let (w, h) = random_size(&mut rng, 9);
        let a = random_image(&mut rng, w, h, f);
        let mut b = a.clone();
        match rng.below(5) {
            0 => {}
            1 => {
                let i = rng.below(b.data.len());
                b.data[i] ^= 1 << rng.below(8);
            }
            2 => b = random_image(&mut rng, w, h, f),
            3 => {
                // same bytes, other shape
                b.width = h;
                b.height = w;
            }
            _ => {
                let g = FORMATS[rng.below(4)];
                b = random_image(&mut rng, w, h, g);
            }
        }
        let cpp = unsafe {
            cpp_image_data_equals(
                a.width,
                a.height,
                fmt_i(a.format),
                a.data.as_ptr(),
                b.width,
                b.height,
                fmt_i(b.format),
                b.data.as_ptr(),
            )
        };
        t.check(cpp == (a == b), || format!("{w}x{h} {f:?}"));
        // DeepCopy == Clone
        t.check(a.clone() == a, || "clone".into());
    }
    t.finish();
}

#[test]
fn pixel_color_get_set() {
    let mut rng = Rng::new(2);
    let mut get = Tally::new("PixelColor");
    let mut set = Tally::new("SetPixelColor");
    let specials = [
        0.0,
        1.0,
        -0.0,
        0.5,
        0.501_960_8,
        1.0 / 255.0,
        -1.5,
        2.5,
        1.002,
        -0.002,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1e10,
        -1e10,
    ];
    for _ in 0..300 {
        let f = FORMATS[rng.below(4)];
        let (w, h) = random_size(&mut rng, 12);
        let img = random_image(&mut rng, w, h, f);
        for y in 0..h {
            for x in 0..w {
                let mut out = [0f32; 4];
                unsafe {
                    cpp_image_pixel_color(w, h, fmt_i(f), img.data.as_ptr(), x, y, out.as_mut_ptr())
                };
                let c = img.pixel_color(x, y);
                get.check(
                    [c.r, c.g, c.b, c.a].map(f32::to_bits) == out.map(f32::to_bits),
                    || format!("{f:?} {x},{y}"),
                );
            }
        }
        for _ in 0..20 {
            let (x, y) = (rng.below(w), rng.below(h));
            let mut comp = || {
                if rng.chance(30) {
                    specials[rng.below(specials.len())]
                } else {
                    rng.f32_unit() * 1.2 - 0.1
                }
            };
            let color = [comp(), comp(), comp(), comp()];
            let mut cpp = img.data.clone();
            unsafe {
                cpp_image_set_pixel_color(w, h, fmt_i(f), cpp.as_mut_ptr(), x, y, color.as_ptr())
            };
            let mut rs = img.clone();
            rs.set_pixel_color(x, y, ColorRgba::new(color[0], color[1], color[2], color[3]));
            set.check(rs.data == cpp, || format!("{f:?} {x},{y} {color:?}"));
        }
    }
    get.finish();
    set.finish();
}

#[test]
fn copy_rect_from() {
    let mut rng = Rng::new(3);
    let mut t = Tally::new("CopyRectFrom");
    for _ in 0..500 {
        let f = FORMATS[rng.below(4)];
        let (sw, sh) = random_size(&mut rng, 20);
        let (dw, dh) = random_size(&mut rng, 20);
        let src = random_image(&mut rng, sw, sh, f);
        let dest = random_image(&mut rng, dw, dh, f);
        let w = rng.range(0, sw.min(dw));
        let h = rng.range(0, sh.min(dh));
        let (sx, sy) = (rng.range(0, sw - w), rng.range(0, sh - h));
        let (dx, dy) = (rng.range(0, dw - w), rng.range(0, dh - h));
        let mut cpp = dest.data.clone();
        unsafe {
            cpp_image_copy_rect_from(
                dw,
                dh,
                fmt_i(f),
                cpp.as_mut_ptr(),
                sw,
                sh,
                fmt_i(f),
                src.data.as_ptr(),
                sx,
                sy,
                w,
                h,
                dx,
                dy,
            )
        };
        let mut rs = dest.clone();
        rs.copy_rect_from(&src, sx, sy, w, h, dx, dy);
        t.check(rs.data == cpp, || format!("{f:?} {sw}x{sh} -> {dw}x{dh}"));
    }
    t.finish();
}

#[test]
fn convert_to_rgba() {
    let mut rng = Rng::new(4);
    let mut into = Tally::new("ConvertToRgba(pDest)");
    let mut alloc = Tally::new("ConvertToRgbaAlloc");
    let mut inplace = Tally::new("ConvertToRgba(Image)");
    for _ in 0..400 {
        let f = FORMATS[rng.below(4)];
        let (w, h) = random_size(&mut rng, 24);
        let img = random_image(&mut rng, w, h, f);
        let mut cpp = vec![0u8; w * h * 4];
        let cpp_ret = unsafe {
            cpp_image_convert_to_rgba(w, h, fmt_i(f), img.data.as_ptr(), cpp.as_mut_ptr())
        };
        let mut rs = vec![0u8; w * h * 4];
        let rs_ret = m::convert_to_rgba_into(&mut rs, &img);
        into.check(rs == cpp && rs_ret == cpp_ret, || format!("{f:?} {w}x{h}"));
        let (rs_alloc, rs_alloc_ret) = m::convert_to_rgba_alloc(&img);
        alloc.check(rs_alloc == cpp && rs_alloc_ret == cpp_ret, || {
            format!("{f:?} {w}x{h}")
        });

        let (mut was, mut nf) = (false, -1);
        let p = unsafe {
            cpp_image_convert_to_rgba_inplace(w, h, fmt_i(f), img.data.as_ptr(), &mut was, &mut nf)
        };
        let cpp_data = unsafe { take_buf(p, w * h * 4) };
        let mut rs_img = img.clone();
        let rs_was = m::convert_to_rgba(&mut rs_img);
        inplace.check(
            rs_img.data == cpp_data && rs_was == was && rs_img.format as i32 == nf,
            || format!("{f:?} {w}x{h}"),
        );
    }
    into.finish();
    alloc.finish();
    inplace.finish();
}

#[test]
fn grayscale() {
    let mut rng = Rng::new(5);
    let mut full = Tally::new("ConvertToGrayscale");
    let mut rect = Tally::new("ConvertToGrayscaleRect");
    // every RGB triple's luma on a row of extreme values too
    let mut extremes = ImageInfo::new(4, 2, ImageFormat::Rgb);
    extremes.data.copy_from_slice(&[
        255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 254, 255, 255, 255, 254, 255, 128,
        128, 128,
    ]);
    let mut cases = vec![extremes];
    for _ in 0..400 {
        let f = FORMATS[rng.below(4)];
        let (w, h) = random_size(&mut rng, 24);
        cases.push(random_image(&mut rng, w, h, f));
    }
    for img in &cases {
        let (w, h, f) = (img.width, img.height, img.format);
        let mut cpp = img.data.clone();
        unsafe { cpp_image_grayscale(w, h, fmt_i(f), cpp.as_mut_ptr()) };
        let mut rs = img.clone();
        m::convert_to_grayscale(&mut rs);
        full.check(rs.data == cpp, || format!("{f:?} {w}x{h}"));

        let rw = rng.range(0, w);
        let rh = rng.range(0, h);
        let (x, y) = (rng.range(0, w - rw), rng.range(0, h - rh));
        let mut cpp = img.data.clone();
        unsafe { cpp_image_grayscale_rect(w, h, fmt_i(f), cpp.as_mut_ptr(), x, y, rw, rh) };
        let mut rs = img.clone();
        m::convert_to_grayscale_rect(&mut rs, x, y, rw, rh);
        rect.check(rs.data == cpp, || {
            format!("{f:?} {w}x{h} rect {x},{y} {rw}x{rh}")
        });
    }
    // all 2^24 colors would be slow; all 256 grays and a lattice of colors
    let mut lattice = ImageInfo::new(256, 52, ImageFormat::Rgb);
    for y in 0..52 {
        for x in 0..256 {
            let i = (y * 256 + x) * 3;
            lattice.data[i..i + 3].copy_from_slice(&[
                x as u8,
                (y * 5) as u8,
                (x as u8).wrapping_mul(y as u8),
            ]);
        }
    }
    let mut cpp = lattice.data.clone();
    unsafe { cpp_image_grayscale(256, 52, 0, cpp.as_mut_ptr()) };
    m::convert_to_grayscale(&mut lattice);
    full.check(lattice.data == cpp, || "lattice".into());
    full.finish();
    rect.finish();
}

#[test]
fn colorize_with_hue_rect() {
    let mut rng = Rng::new(6);
    let mut t = Tally::new("ColorizeWithHueRect");
    let special = [
        0.0f32,
        1.0,
        0.5,
        1.0 / 6.0,
        2.0 / 6.0,
        0.5 + 1e-7,
        0.75,
        0.999_999_9,
    ];
    for i in 0..600 {
        let f = [ImageFormat::Rgb, ImageFormat::Rgba][rng.below(2)];
        let (w, h) = random_size(&mut rng, 20);
        let img = random_image(&mut rng, w, h, f);
        let hue = if rng.chance(40) {
            special[rng.below(special.len())]
        } else {
            rng.f32_unit()
        };
        let sat = if i % 3 == 0 {
            0.75
        } else if rng.chance(30) {
            special[rng.below(special.len())]
        } else {
            rng.f32_unit()
        };
        let rw = rng.range(0, w);
        let rh = rng.range(0, h);
        let (x, y) = (rng.range(0, w - rw), rng.range(0, h - rh));
        let mut cpp = img.data.clone();
        unsafe { cpp_image_colorize(w, h, fmt_i(f), cpp.as_mut_ptr(), hue, sat, x, y, rw, rh) };
        let mut rs = img.clone();
        m::colorize_with_hue_rect(&mut rs, hue, sat, x, y, rw, rh);
        t.check(rs.data == cpp, || {
            format!("{f:?} {w}x{h} hue {hue} sat {sat}")
        });
    }
    // every 8-bit gray level and hue sixth
    for k in 0..=12 {
        let hue = k as f32 / 12.0;
        let mut img = ImageInfo::new(256, 3, ImageFormat::Rgb);
        for x in 0..256 {
            for y in 0..3 {
                let i = (y * 256 + x) * 3;
                img.data[i..i + 3].copy_from_slice(&[
                    x as u8,
                    (x as u8).wrapping_add(y as u8 * 40),
                    255 - x as u8,
                ]);
            }
        }
        let mut cpp = img.data.clone();
        unsafe { cpp_image_colorize(256, 3, 0, cpp.as_mut_ptr(), hue, 0.75, 0, 0, 256, 3) };
        m::colorize_with_hue_rect(&mut img, hue, 0.75, 0, 0, 256, 3);
        t.check(img.data == cpp, || format!("levels hue {hue}"));
    }
    t.finish();
}

fn random_rgba_for_dilate(rng: &mut Rng, w: usize, h: usize) -> Vec<u8> {
    let transparent = rng.range(20, 95);
    let mut d = rng.bytes(w * h * 4);
    for px in d.chunks_exact_mut(4) {
        if rng.chance(transparent) {
            px[3] = [0, 0, 1, 5, 10][rng.below(5)];
        } else if rng.chance(20) {
            px[3] = 11;
        }
    }
    d
}

#[test]
fn dilate() {
    let mut rng = Rng::new(7);
    let mut full = Tally::new("DilateImage");
    let mut sub = Tally::new("DilateImageSub");
    for _ in 0..300 {
        let (w, h) = random_size(&mut rng, 30);
        let d = random_rgba_for_dilate(&mut rng, w, h);
        let mut cpp = d.clone();
        unsafe { cpp_image_dilate(cpp.as_mut_ptr(), w as i32, h as i32) };
        let mut rs = d.clone();
        m::dilate_image_buffer(&mut rs, w, h);
        full.check(rs == cpp, || format!("{w}x{h}"));

        let mut img = ImageInfo {
            width: w,
            height: h,
            format: ImageFormat::Rgba,
            data: d.clone(),
        };
        m::dilate_image(&mut img);
        full.check(img.data == cpp, || format!("image {w}x{h}"));

        let sw = rng.range(0, w);
        let sh = rng.range(0, h);
        let (x, y) = (rng.range(0, w - sw), rng.range(0, h - sh));
        let mut cpp = d.clone();
        unsafe {
            cpp_image_dilate_sub(
                cpp.as_mut_ptr(),
                w as i32,
                h as i32,
                x as i32,
                y as i32,
                sw as i32,
                sh as i32,
            )
        };
        let mut rs = d.clone();
        m::dilate_image_sub(&mut rs, w, h, x, y, sw, sh);
        sub.check(rs == cpp, || format!("{w}x{h} sub {x},{y} {sw}x{sh}"));
    }
    full.finish();
    sub.finish();
}

#[test]
fn resize() {
    let mut rng = Rng::new(8);
    let mut t = Tally::new("ResizeImage");
    let mut img_t = Tally::new("ResizeImage(CImageInfo)");
    for i in 0..400 {
        let bpp = rng.range(1, 4);
        let (w, h) = random_size(&mut rng, 40);
        let (nw, nh) = match rng.below(5) {
            0 => (w * 2, h * 2),
            1 => ((w / 2).max(1), (h / 2).max(1)),
            2 => (rng.range(1, 3), rng.range(1, 3)),
            3 => (1usize << rng.range(0, 6), 1usize << rng.range(0, 6)),
            _ => random_size(&mut rng, 70),
        };
        let data = random_image(
            &mut rng,
            w,
            h,
            [
                ImageFormat::R,
                ImageFormat::Ra,
                ImageFormat::Rgb,
                ImageFormat::Rgba,
            ][bpp - 1],
        )
        .data;
        let p = unsafe {
            cpp_image_resize(
                data.as_ptr(),
                w as i32,
                h as i32,
                nw as i32,
                nh as i32,
                bpp as i32,
            )
        };
        let cpp = unsafe { take_buf(p, nw * nh * bpp) };
        let rs = m::resize_image_data(&data, w, h, nw, nh, bpp);
        t.check(rs == cpp, || format!("{w}x{h} -> {nw}x{nh} bpp {bpp}"));
        if i % 4 == 0 {
            let mut img = ImageInfo {
                width: w,
                height: h,
                format: [
                    ImageFormat::R,
                    ImageFormat::Ra,
                    ImageFormat::Rgb,
                    ImageFormat::Rgba,
                ][bpp - 1],
                data,
            };
            m::resize_image(&mut img, nw, nh);
            img_t.check(
                img.data == cpp && img.width == nw && img.height == nh,
                || format!("{w}x{h} -> {nw}x{nh}"),
            );
        }
    }
    // a bigger texture-like case (the backends' power-of-two resize)
    let img = random_image(&mut rng, 300, 77, ImageFormat::Rgba);
    let p = unsafe { cpp_image_resize(img.data.as_ptr(), 300, 77, 256, 64, 4) };
    let cpp = unsafe { take_buf(p, 256 * 64 * 4) };
    t.check(
        m::resize_image_data(&img.data, 300, 77, 256, 64, 4) == cpp,
        || "300x77 -> 256x64".into(),
    );
    t.finish();
    img_t.finish();
}

#[test]
fn highest_bit() {
    let mut rng = Rng::new(9);
    let mut t = Tally::new("HighestBit");
    let mut values: Vec<i32> = (0..=4096).collect();
    values.extend((0..31).map(|b| 1 << b));
    values.extend((1..31).map(|b| (1 << b) - 1));
    values.push(i32::MAX);
    values.extend((0..2000).map(|_| (rng.next_u64() >> 33) as i32));
    for v in values {
        let cpp = unsafe { cpp_image_highest_bit(v) };
        t.check(m::highest_bit(v as u32) as i32 == cpp, || format!("{v}"));
    }
    t.finish();
}
