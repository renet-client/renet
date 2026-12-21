//! Command streams from the Rust graphics frontend (random programs over
//! every drawing path) and hand-made command buffers for the edge cases,
//! run through both backends: GL trace, frames, replies, texture memory and
//! logs must match.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use renet_backend_gl::GlConfig;
use renet_backend_gl_parity::{Pair, Report, TeeBackend, lock};
use renet_graphics::command::{
    BlendMode, BufferAttribute, ColorF, Command, CommandBuffer, PrimitiveType, State, Vertex,
    VertexTex3DStream, WrapMode, graphics_type, texture_flag,
};
use renet_graphics::math::IVec2;
use renet_graphics::{
    BufferContainerInfo, ColorRgba, FreeformItem, GfxConfig, Graphics, LineItem, QuadItem,
    QuadRenderInfo, RenderSpriteInfo, ScreenRect, Storage, TEXLOAD_NO_2D_TEXTURE,
    TEXLOAD_TO_2D_ARRAY_TEXTURE, TextureHandle, Vec2,
};
use renet_image::{ImageFormat, ImageInfo};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo + 1) as u64) as i32
    }
    fn f(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.below(1_000_001) as f32 / 1_000_000.0) * (hi - lo)
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn color(&mut self) -> ColorRgba {
        ColorRgba::new(
            self.f(0.0, 1.0),
            self.f(0.0, 1.0),
            self.f(0.0, 1.0),
            self.f(0.2, 1.0),
        )
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

/// A frontend on a [`TeeBackend`] over a new window pair.
fn session(
    width: i32,
    height: i32,
    gl: GlConfig,
    f: impl FnOnce(&mut Graphics, &Rc<RefCell<Pair>>),
) -> Report {
    let pair = Rc::new(RefCell::new(Pair::new(width, height, gl)));
    let config = GfxConfig {
        gfx_gl_major: 3,
        gfx_gl_minor: 3,
        gfx_screen_width: width,
        gfx_screen_height: height,
        gfx_fullscreen: 0,
        ..GfxConfig::default()
    };
    let mut g = Graphics::new(
        config,
        Box::new(TeeBackend(pair.clone())),
        None::<Box<dyn Storage>>,
    );
    assert_eq!(g.init(), 0);
    f(&mut g, &pair);
    g.swap();
    g.shutdown();
    drop(g);
    let pair = Rc::try_unwrap(pair).ok().expect("one owner").into_inner();
    std::mem::take(&mut { pair }.report)
}

fn check(name: &str, report: &Report) {
    println!("{name}: {}", report.summary());
    for p in &report.first_problems {
        println!("  {p}");
    }
    assert!(report.is_clean(), "{name} differs");
}

fn random_image(r: &mut Rng, w: usize, h: usize) -> ImageInfo {
    let mut img = ImageInfo::new(w, h, ImageFormat::Rgba);
    // smooth content with some noise, so that filtering matters
    let (a, b) = (r.f(0.0, 6.0), r.f(0.0, 6.0));
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let fx = x as f32 / w.max(1) as f32;
            let fy = y as f32 / h.max(1) as f32;
            img.data[i] = ((fx * a).sin() * 127.0 + 128.0) as u8;
            img.data[i + 1] = ((fy * b).cos() * 127.0 + 128.0) as u8;
            img.data[i + 2] = (r.next() & 0x3f) as u8 + ((fx + fy) * 90.0) as u8;
            img.data[i + 3] = if r.chance(10) {
                0
            } else {
                255 - (r.next() & 0x7f) as u8
            };
        }
    }
    img
}

fn random_state(g: &mut Graphics, r: &mut Rng, textures: &[TextureHandle], w: i32, h: i32) {
    match r.below(3) {
        0 => g.blend_none(),
        1 => g.blend_normal(),
        _ => g.blend_additive(),
    }
    if r.chance(50) {
        g.wrap_clamp();
    } else {
        g.wrap_normal();
    }
    if r.chance(20) {
        g.clip_enable(
            r.range(-20, w),
            r.range(-20, h),
            r.range(0, w),
            r.range(0, h),
        );
    } else {
        g.clip_disable();
    }
    if r.chance(15) {
        let (x0, y0) = (r.f(-200.0, 100.0), r.f(-200.0, 100.0));
        g.map_screen(ScreenRect::from_corners(
            Vec2::new(x0, y0),
            Vec2::new(x0 + r.f(50.0, 900.0), y0 + r.f(50.0, 900.0)),
        ));
    }
    if !textures.is_empty() && r.chance(70) {
        g.texture_set(textures[r.below(textures.len() as u64) as usize]);
    } else {
        g.texture_clear();
    }
}

fn quad(r: &mut Rng, w: i32, h: i32) -> QuadItem {
    QuadItem::new(
        r.f(-30.0, w as f32),
        r.f(-30.0, h as f32),
        r.f(1.0, 200.0),
        r.f(1.0, 200.0),
    )
}

/// Immediate drawing: quads, lines, triangles, freeform, 3D-texture quads,
/// with textures of many sizes and flags, blending, wrapping, clipping.
fn primitives_program(g: &mut Graphics, r: &mut Rng, frames: usize) {
    let (w, h) = (g.screen_width(), g.screen_height());
    let sizes = [
        (1, 1),
        (3, 5),
        (16, 16),
        (17, 33),
        (64, 48),
        (256, 256),
        (100, 300),
        (1024, 1024),
        (2048, 1024),
        (512, 512),
    ];
    let mut textures = Vec::new();
    let mut array_textures = Vec::new();
    for (i, &(tw, th)) in sizes.iter().enumerate() {
        let img = random_image(r, tw, th);
        let flags = match i % 4 {
            0 => 0,
            1 => TEXLOAD_TO_2D_ARRAY_TEXTURE,
            2 => TEXLOAD_TO_2D_ARRAY_TEXTURE | TEXLOAD_NO_2D_TEXTURE,
            _ => 0,
        };
        let t = g.load_texture_raw(&img, flags, Some("t"));
        if flags & TEXLOAD_TO_2D_ARRAY_TEXTURE != 0 {
            array_textures.push(t);
        }
        if flags & TEXLOAD_NO_2D_TEXTURE == 0 {
            textures.push(t);
        }
    }
    let mut last_clear = (0.1, 0.2, 0.3);
    for frame in 0..frames {
        if r.chance(60) {
            last_clear = (r.f(0.0, 1.0), r.f(0.0, 1.0), r.f(0.0, 1.0));
        }
        g.clear(last_clear.0, last_clear.1, last_clear.2, r.chance(20));
        g.map_screen(ScreenRect::from_corners(
            Vec2::new(0.0, 0.0),
            Vec2::new(w as f32, h as f32),
        ));
        for _ in 0..r.range(3, 12) {
            random_state(g, r, &textures, w, h);
            match r.below(6) {
                0 | 1 => {
                    g.quads_begin();
                    if r.chance(50) {
                        g.quads_set_rotation(r.f(-3.0, 3.0));
                    }
                    if r.chance(50) {
                        g.set_color4(r.color(), r.color(), r.color(), r.color());
                    } else {
                        g.set_color(r.color());
                    }
                    if r.chance(40) {
                        g.quads_set_subset(
                            r.f(-1.0, 1.0),
                            r.f(-1.0, 1.0),
                            r.f(0.0, 2.0),
                            r.f(0.0, 2.0),
                        );
                    }
                    let items: Vec<QuadItem> = (0..r.range(1, 40)).map(|_| quad(r, w, h)).collect();
                    g.quads_draw_tl(&items);
                    g.quads_end();
                }
                2 => {
                    g.lines_begin();
                    g.set_color(r.color());
                    let items: Vec<LineItem> = (0..r.range(1, 30))
                        .map(|_| {
                            LineItem::new(
                                r.f(0.0, w as f32),
                                r.f(0.0, h as f32),
                                r.f(0.0, w as f32),
                                r.f(0.0, h as f32),
                            )
                        })
                        .collect();
                    g.lines_draw(&items);
                    g.lines_end();
                }
                3 => {
                    g.triangles_begin();
                    g.set_color(r.color());
                    let items: Vec<FreeformItem> = (0..r.range(1, 20))
                        .map(|_| {
                            let (x, y) = (r.f(0.0, w as f32), r.f(0.0, h as f32));
                            FreeformItem::new(
                                x,
                                y,
                                x + r.f(-80.0, 80.0),
                                y + r.f(-80.0, 80.0),
                                x + r.f(-80.0, 80.0),
                                y,
                                x,
                                y,
                            )
                        })
                        .collect();
                    g.quads_draw_freeform(&items);
                    g.triangles_end();
                }
                4 => {
                    g.quads_begin();
                    g.set_color(r.color());
                    let items: Vec<FreeformItem> = (0..r.range(1, 20))
                        .map(|_| {
                            let (x, y) = (r.f(0.0, w as f32), r.f(0.0, h as f32));
                            FreeformItem::new(
                                x,
                                y,
                                x + r.f(10.0, 90.0),
                                y,
                                x,
                                y + r.f(10.0, 90.0),
                                x + r.f(0.0, 90.0),
                                y + r.f(0.0, 90.0),
                            )
                        })
                        .collect();
                    g.quads_draw_freeform(&items);
                    g.quads_end();
                }
                _ => {
                    if !array_textures.is_empty() && r.chance(80) {
                        g.texture_set(
                            array_textures[r.below(array_textures.len() as u64) as usize],
                        );
                    }
                    g.quads_tex3d_begin();
                    g.set_color(r.color());
                    let layer = r.range(0, 255);
                    g.quads_set_subset_free(0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, layer);
                    let items: Vec<QuadItem> = (0..r.range(1, 30)).map(|_| quad(r, w, h)).collect();
                    g.quads_tex3d_draw_tl(&items);
                    g.quads_tex3d_end();
                }
            }
        }
        if frame % 3 == 1 {
            let color = Arc::new(Mutex::new(ColorRgba::new(0.0, 0.0, 0.0, 0.0)));
            g.read_pixel(
                IVec2 {
                    x: r.range(0, w - 1),
                    y: r.range(0, h - 1),
                },
                color,
            );
        }
        g.swap();
    }
    let mut all: Vec<TextureHandle> = textures.into_iter().chain(array_textures).collect();
    all.sort_by_key(|t| t.id());
    all.dedup();
    for mut t in all {
        g.unload_texture(&mut t);
    }
}

#[test]
fn primitives_match_cpp() {
    let _guard = lock();
    let mut total = Report::default();
    for seed in 1..=4u64 {
        let report = session(300, 220, GlConfig::default(), |g, _| {
            primitives_program(g, &mut Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)), 8)
        });
        check(&format!("primitives seed {seed}"), &report);
        total.add(&report);
    }
    check("primitives total", &total);
}

/// Quad containers (plain, extended with rotation, sprite multiple across
/// the 228-sprite uniform batches) and rect containers.
fn containers_program(g: &mut Graphics, r: &mut Rng, frames: usize) {
    let (w, h) = (g.screen_width(), g.screen_height());
    let img = random_image(r, 64, 64);
    let tex = g.load_texture_raw(&img, 0, None);
    let mut containers = Vec::new();
    for _ in 0..4 {
        let c = g.create_quad_container(r.chance(50));
        // the vertex colors are the current color at the time quads are added
        // (unset it is transparent black, which draws nothing)
        g.set_color(r.color());
        let items: Vec<QuadItem> = (0..r.range(1, 50)).map(|_| quad(r, w, h)).collect();
        g.quad_container_add_quads(c, &items);
        g.set_color(r.color());
        let free: Vec<FreeformItem> = (0..r.range(0, 10))
            .map(|_| {
                let (x, y) = (r.f(-20.0, 20.0), r.f(-20.0, 20.0));
                FreeformItem::new(x, y, x + 10.0, y, x, y + 10.0, x + 10.0, y + 10.0)
            })
            .collect();
        g.quad_container_add_freeform(c, &free);
        g.quad_container_upload(c);
        containers.push(c);
    }
    containers.push(g.create_rect_quad_container(10.0, 10.0, 120.0, 60.0, 8.0, 15));
    for _ in 0..frames {
        g.clear(r.f(0.0, 0.3), r.f(0.0, 0.3), r.f(0.0, 0.3), false);
        g.map_screen(ScreenRect::from_corners(
            Vec2::new(0.0, 0.0),
            Vec2::new(w as f32, h as f32),
        ));
        for _ in 0..r.range(4, 10) {
            random_state(g, r, &[tex], w, h);
            let c = containers[r.below(containers.len() as u64) as usize];
            let len = g.quad_container_len(c) as i32;
            let offset = r.range(0, (len - 1).max(0));
            let num = r.range(-1, len - offset);
            g.set_color(r.color());
            match r.below(3) {
                0 => g.render_quad_container(c, offset, num, r.chance(50)),
                1 => {
                    if r.chance(50) {
                        g.quads_set_rotation(r.f(-3.0, 3.0));
                    }
                    g.render_quad_container_ex(
                        c,
                        offset,
                        num.max(1),
                        r.f(0.0, w as f32),
                        r.f(0.0, h as f32),
                        r.f(0.2, 3.0),
                        r.f(0.2, 3.0),
                    );
                }
                _ => {
                    let count = [1, 5, 228, 229, 500][r.below(5) as usize];
                    let info: Vec<RenderSpriteInfo> = (0..count)
                        .map(|_| RenderSpriteInfo {
                            pos: Vec2::new(r.f(0.0, w as f32), r.f(0.0, h as f32)),
                            scale: r.f(0.1, 1.5),
                            rotation: r.f(-3.0, 3.0),
                        })
                        .collect();
                    g.render_quad_container_as_sprite_multiple(c, offset, &info);
                }
            }
        }
        g.swap();
    }
    for mut c in containers {
        g.delete_quad_container(&mut c);
    }
}

#[test]
fn quad_containers_match_cpp() {
    let _guard = lock();
    let mut total = Report::default();
    for seed in 1..=3u64 {
        let report = session(280, 200, GlConfig::default(), |g, _| {
            containers_program(g, &mut Rng(seed.wrapping_mul(0xD1B5_4A32_D192_ED03)), 6)
        });
        check(&format!("containers seed {seed}"), &report);
        total.add(&report);
    }
    check("containers total", &total);
}

fn put_f32(v: &mut Vec<u8>, f: f32) {
    v.extend_from_slice(&f.to_le_bytes());
}

/// Buffer objects and containers as the map renderer builds them: tile
/// layers (`RenderTileLayer`, `RenderBorderTiles`) on 2D array textures,
/// quad layers (grouped and in uniform batches), the index buffer growing
/// past its initial size, buffer updates, copies and recreation, and text.
fn buffers_program(g: &mut Graphics, r: &mut Rng, frames: usize) {
    let (w, h) = (g.screen_width(), g.screen_height());
    let tile_img = random_image(r, 256, 256);
    let tiles_tex = g.load_texture_raw(&tile_img, TEXLOAD_TO_2D_ARRAY_TEXTURE, None);
    let quad_img = random_image(r, 128, 64);
    let quad_tex = g.load_texture_raw(&quad_img, 0, None);

    // a tile layer: quads of 4 vertices (vec2 position + uvec4 texture coordinates)
    let tiles = 400usize;
    let mut tile_data = Vec::new();
    for i in 0..tiles {
        let (x, y) = ((i % 20) as f32 * 16.0, (i / 20) as f32 * 16.0);
        let index = r.range(0, 255) as u8;
        for (k, (dx, dy)) in [(0.0, 0.0), (16.0, 0.0), (16.0, 16.0), (0.0, 16.0)]
            .iter()
            .enumerate()
        {
            put_f32(&mut tile_data, x + dx);
            put_f32(&mut tile_data, y + dy);
            let (u, v) = [(0u8, 0u8), (1, 0), (1, 1), (0, 1)][k];
            tile_data.extend_from_slice(&[u, v, index, 0]);
        }
    }
    let tile_bo = g.create_buffer_object(&tile_data, 0);
    let tile_info = BufferContainerInfo {
        stride: 12,
        vert_buffer_binding_index: tile_bo,
        attributes: vec![
            BufferAttribute {
                data_type_count: 2,
                ty: graphics_type::FLOAT,
                normalized: false,
                offset: 0,
                func_type: 0,
            },
            BufferAttribute {
                data_type_count: 4,
                ty: graphics_type::UNSIGNED_BYTE,
                normalized: false,
                offset: 8,
                func_type: 1,
            },
        ],
    };
    let mut tile_container = g.create_buffer_container(&tile_info);

    // a quad layer: vec4 position, vec4 color, vec2 texture coordinates
    let quads = 600usize;
    let mut quad_data = Vec::new();
    for _ in 0..quads {
        let (x, y, s) = (r.f(-50.0, w as f32), r.f(-50.0, h as f32), r.f(4.0, 40.0));
        for (k, (dx, dy)) in [(0.0, 0.0), (s, 0.0), (s, s), (0.0, s)].iter().enumerate() {
            for v in [x + dx, y + dy, x + s / 2.0, y + s / 2.0] {
                put_f32(&mut quad_data, v);
            }
            quad_data.extend_from_slice(&r.bytes(4));
            let (u, v) = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)][k];
            put_f32(&mut quad_data, u);
            put_f32(&mut quad_data, v);
        }
    }
    let quad_bo = g.create_buffer_object(&quad_data, 0);
    let quad_info = BufferContainerInfo {
        stride: 28,
        vert_buffer_binding_index: quad_bo,
        attributes: vec![
            BufferAttribute {
                data_type_count: 4,
                ty: graphics_type::FLOAT,
                normalized: false,
                offset: 0,
                func_type: 0,
            },
            BufferAttribute {
                data_type_count: 4,
                ty: graphics_type::UNSIGNED_BYTE,
                normalized: true,
                offset: 16,
                func_type: 0,
            },
            BufferAttribute {
                data_type_count: 2,
                ty: graphics_type::FLOAT,
                normalized: false,
                offset: 20,
                func_type: 0,
            },
        ],
    };
    let mut quad_container = g.create_buffer_container(&quad_info);
    g.indices_num_required_notify((tiles.max(quads) * 6 * 3) as u32);

    // text: glyph and outline textures, a text container
    let (tw, th) = (128usize, 128usize);
    let (mut text_tex, mut outline_tex) = g
        .load_text_textures(tw, th, r.bytes(tw * th), r.bytes(tw * th))
        .unwrap();
    let mut text_data = Vec::new();
    for i in 0..30 {
        let (x, y) = (10.0 + (i % 10) as f32 * 20.0, 10.0 + (i / 10) as f32 * 24.0);
        for (dx, dy, u, v) in [
            (0.0, 0.0, 0.0, 0.0),
            (16.0, 0.0, 16.0, 0.0),
            (16.0, 20.0, 16.0, 20.0),
            (0.0, 20.0, 0.0, 20.0),
        ] {
            put_f32(&mut text_data, x + dx);
            put_f32(&mut text_data, y + dy);
            put_f32(&mut text_data, u + (i % 6) as f32 * 16.0);
            put_f32(&mut text_data, v);
            text_data.extend_from_slice(&[255, 255, 255, 255]);
        }
    }
    let text_bo = g.create_buffer_object(&text_data, 0);
    let text_info = BufferContainerInfo {
        stride: 20,
        vert_buffer_binding_index: text_bo,
        attributes: vec![
            BufferAttribute {
                data_type_count: 2,
                ty: graphics_type::FLOAT,
                normalized: false,
                offset: 0,
                func_type: 0,
            },
            BufferAttribute {
                data_type_count: 2,
                ty: graphics_type::FLOAT,
                normalized: false,
                offset: 8,
                func_type: 0,
            },
            BufferAttribute {
                data_type_count: 4,
                ty: graphics_type::UNSIGNED_BYTE,
                normalized: true,
                offset: 16,
                func_type: 0,
            },
        ],
    };
    let mut text_container = g.create_buffer_container(&text_info);

    for frame in 0..frames {
        g.clear(0.1, 0.1, r.f(0.0, 0.4), false);
        g.map_screen(ScreenRect::from_corners(
            Vec2::new(0.0, 0.0),
            Vec2::new(w as f32, h as f32),
        ));
        for _ in 0..r.range(3, 7) {
            random_state(g, r, &[tiles_tex], w, h);
            if r.chance(30) {
                g.texture_clear();
            } else {
                g.texture_set(tiles_tex);
            }
            match r.below(5) {
                0 => {
                    let n = r.range(1, 12) as usize;
                    let offsets: Vec<usize> = (0..n)
                        .map(|_| r.below(tiles as u64 - 50) as usize * 6 * 4)
                        .collect();
                    let counts: Vec<u32> = (0..n).map(|_| r.range(1, 50) as u32 * 6).collect();
                    g.render_tile_layer(tile_container, r.color(), &offsets, &counts);
                }
                1 => g.render_border_tiles(
                    tile_container,
                    r.color(),
                    r.below(tiles as u64) as usize * 6 * 4,
                    Vec2::new(r.f(-100.0, 100.0), r.f(-100.0, 100.0)),
                    Vec2::new(r.f(-2.0, 2.0), r.f(-2.0, 2.0)),
                    r.range(1, 30) as u32,
                ),
                2 => {
                    if r.chance(50) {
                        g.texture_set(quad_tex);
                    }
                    let grouped = r.chance(30);
                    let num = [1usize, 10, 256, 257, 400, quads][r.below(6) as usize];
                    let offset = r.range(0, (quads - num) as i32);
                    let info: Vec<QuadRenderInfo> = (0..if grouped { 1 } else { num })
                        .map(|_| QuadRenderInfo {
                            color: r.color().into(),
                            offsets: Vec2::new(r.f(-20.0, 20.0), r.f(-20.0, 20.0)),
                            rotation: r.f(-3.0, 3.0),
                            padding: 0.0,
                        })
                        .collect();
                    g.render_quad_layer(quad_container, &info, num, offset, grouped);
                }
                3 => g.render_text(
                    text_container,
                    r.range(0, 30) * 6,
                    tw as i32,
                    text_tex.id(),
                    outline_tex.id(),
                    r.color(),
                    r.color(),
                ),
                _ => {
                    let x = r.range(0, (tw - 20) as i32);
                    let y = r.range(0, (th - 20) as i32);
                    let target = if r.chance(50) { text_tex } else { outline_tex };
                    g.update_text_texture(target, x, y, 20, 20, &r.bytes(400));
                }
            }
        }
        match frame % 4 {
            1 => {
                // buffer object changes
                let patch = r.bytes(12 * 4 * 10);
                g.update_buffer_object(tile_bo, &patch, r.below(100) as usize * 48);
                g.copy_buffer_object(quad_bo, quad_bo, 0, 28 * 4 * 10, 28 * 4 * 5);
            }
            2 => {
                let mut data = tile_data.clone();
                data.truncate(12 * 4 * 300);
                g.recreate_buffer_object(tile_bo, &data, 0);
                g.update_buffer_container(tile_container, &tile_info);
            }
            _ => {}
        }
        g.swap();
    }
    g.delete_buffer_container(&mut tile_container, true);
    g.delete_buffer_container(&mut quad_container, false);
    g.delete_buffer_object(quad_bo);
    g.delete_buffer_container(&mut text_container, true);
    g.unload_text_textures(&mut text_tex, &mut outline_tex);
}

#[test]
fn buffers_match_cpp() {
    let _guard = lock();
    let mut total = Report::default();
    for seed in 1..=3u64 {
        let report = session(320, 240, GlConfig::default(), |g, _| {
            buffers_program(g, &mut Rng(seed.wrapping_mul(0xA076_1D64_78BD_642F)), 8)
        });
        check(&format!("buffers seed {seed}"), &report);
        total.add(&report);
    }
    check("buffers total", &total);
}

/// Viewports (with display cutouts), read pixel, screenshots, the presented
/// image, vsync, multi sampling and window notifications.
#[test]
fn viewport_and_readback_match_cpp() {
    let _guard = lock();
    let mut r = Rng(77);
    let report = session(320, 240, GlConfig::default(), |g, pair| {
        let (w, h) = (g.screen_width(), g.screen_height());
        for step in 0..8 {
            let (vx, vy, vw, vh, by_resize) = match step % 4 {
                1 => (20, 10, w - 40, h - 20, true),
                2 => (0, 0, w, h, false),
                3 => (5, 7, w - 30, h - 9, false),
                _ => (0, 0, w, h, true),
            };
            g.update_viewport(vx, vy, vw, vh, by_resize);
            g.clear(r.f(0.0, 1.0), r.f(0.0, 1.0), r.f(0.0, 1.0), false);
            if step % 2 == 0 {
                g.clip_enable(10, 10, 50, 40);
            }
            g.map_screen(ScreenRect::from_corners(
                Vec2::new(0.0, 0.0),
                Vec2::new(w as f32, h as f32),
            ));
            // a second clear right away (the clear color cache)
            g.clear(r.f(0.0, 1.0), 0.5, 0.5, false);
            g.quads_begin();
            g.set_color(r.color());
            g.quads_draw_tl(&[QuadItem::new(30.0, 20.0, 200.0, 150.0)]);
            g.quads_end();
            g.clip_disable();
            // inside the viewport: outside the drawable, glReadPixels leaves
            // the original's uninitialized pixel buffer as it was
            let color = Arc::new(Mutex::new(ColorRgba::new(0.0, 0.0, 0.0, 0.0)));
            let (x0, y0) = ((vx + vw - w).max(0), (vy + vh - h).max(0));
            g.read_pixel(
                IVec2 {
                    x: r.range(0, vw - 1 - x0),
                    y: r.range(y0, vh - 1),
                },
                color,
            );
            g.swap();
            pair.borrow_mut().compare_presented();
            let _ = g.read_framebuffer();
            if step == 3 {
                g.take_custom_screenshot("never-saved.png");
                g.swap();
            }
            g.set_vsync(step % 2 == 0);
            let mut count = 4;
            g.set_multi_sampling(4, &mut count);
            g.window_create_ntf(1);
            g.window_destroy_ntf(1);
        }
    });
    check("viewport", &report);
}

// ---- hand-made command buffers ---------------------------------------------

fn state(texture: i32) -> State {
    State {
        blend_mode: BlendMode::Alpha,
        wrap_mode: WrapMode::Repeat,
        texture,
        screen_tl: Vec2::new(0.0, 0.0),
        screen_br: Vec2::new(200.0, 150.0),
        clip_enable: false,
        clip_x: 0,
        clip_y: 0,
        clip_w: 0,
        clip_h: 0,
    }
}

fn run(pair: &Rc<RefCell<Pair>>, cmds: Vec<Command>) {
    // one buffer per command: the memory counter is compared after each
    for c in cmds {
        let mut buffer = CommandBuffer::new(1 << 20, 1 << 22);
        buffer.commands = vec![c];
        pair.borrow_mut().run_buffer(&mut buffer);
    }
}

fn quad_vertices(color: [u8; 4]) -> Vec<Vertex> {
    [(10.0, 10.0), (120.0, 10.0), (120.0, 90.0), (10.0, 90.0)]
        .iter()
        .map(|&(x, y)| Vertex {
            pos: Vec2::new(x, y),
            tex: Vec2::new(x / 100.0, y / 100.0),
            color: renet_graphics::Color8::new(color[0], color[1], color[2], color[3]),
        })
        .collect()
}

/// Paths the frontend does not take but the backend handles: missing
/// containers, nothing to draw, out-of-range texture states, slots past the
/// initial texture list, double destruction (memory counter wrap), deleted
/// buffer names, blend mode none, index requests below and above the size
/// (the original writes past its index array for counts that are no
/// multiple of 6, so only multiples are compared),
/// negative quad offsets, 3D-texture lines.
#[test]
fn edge_cases_match_cpp() {
    let _guard = lock();
    let report = session(200, 150, GlConfig::default(), |_, pair| {
        let img: Vec<u8> = (0..32 * 32 * 4).map(|i| (i * 7 % 251) as u8).collect();
        let clear = || Command::Clear {
            color: ColorF {
                r: 0.2,
                g: 0.3,
                b: 0.4,
                a: 1.0,
            },
            force_clear: false,
        };
        run(
            pair,
            vec![
                Command::TextureCreate {
                    slot: 5,
                    width: 32,
                    height: 32,
                    flags: 0,
                    data: img.clone(),
                },
                Command::TextureCreate {
                    slot: 9000,
                    width: 32,
                    height: 32,
                    flags: texture_flag::NO_MIPMAPS,
                    data: img.clone(),
                },
                Command::TextureCreate {
                    slot: 6,
                    width: 32,
                    height: 32,
                    flags: texture_flag::TO_2D_ARRAY_TEXTURE | texture_flag::NO_2D_TEXTURE,
                    data: img.clone(),
                },
                Command::TextureCreate {
                    slot: 7,
                    width: 30,
                    height: 18,
                    flags: texture_flag::TO_2D_ARRAY_TEXTURE,
                    data: img.clone(),
                },
                clear(),
                Command::Render {
                    state: state(5),
                    prim_type: PrimitiveType::Quads,
                    prim_count: 1,
                    vertices: quad_vertices([255, 0, 0, 255]),
                },
                Command::Render {
                    state: state(20000),
                    prim_type: PrimitiveType::Quads,
                    prim_count: 1,
                    vertices: quad_vertices([0, 255, 0, 128]),
                },
                Command::Render {
                    state: State {
                        blend_mode: BlendMode::None,
                        wrap_mode: WrapMode::Clamp,
                        ..state(9000)
                    },
                    prim_type: PrimitiveType::Triangles,
                    prim_count: 1,
                    vertices: quad_vertices([0, 0, 255, 200]),
                },
                Command::Render {
                    state: State {
                        blend_mode: BlendMode::Additive,
                        ..state(6)
                    },
                    prim_type: PrimitiveType::Lines,
                    prim_count: 2,
                    vertices: quad_vertices([255, 255, 0, 255]),
                },
                Command::Render {
                    state: state(5),
                    prim_type: PrimitiveType::Quads,
                    prim_count: 0,
                    vertices: Vec::new(),
                },
                Command::RenderTex3D {
                    state: state(7),
                    prim_type: PrimitiveType::Lines,
                    prim_count: 2,
                    vertices: quad_vertices([9, 9, 9, 255])
                        .iter()
                        .map(|v| VertexTex3DStream {
                            pos: v.pos,
                            color: v.color,
                            tex: renet_graphics::TexCoord3 {
                                u: v.tex.x,
                                v: v.tex.y,
                                w: 3.0,
                            },
                        })
                        .collect(),
                },
                Command::Swap,
            ],
        );
        // containers that do not exist or have no vertex array
        let s = state(5);
        let white = ColorF {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        };
        run(
            pair,
            vec![
                Command::RenderTileLayer {
                    state: s,
                    color: white,
                    indices_offsets: vec![0],
                    draw_count: vec![6],
                    indices_draw_num: 1,
                    buffer_container_index: 3,
                },
                Command::RenderBorderTile {
                    state: s,
                    color: white,
                    indices_offset: 0,
                    draw_num: 1,
                    buffer_container_index: 3,
                    offset: Vec2::new(0.0, 0.0),
                    scale: Vec2::new(1.0, 1.0),
                },
                Command::RenderQuadLayer {
                    grouped: false,
                    state: s,
                    buffer_container_index: 9,
                    quad_info: Vec::new(),
                    quad_num: 1,
                    quad_offset: 0,
                },
                Command::RenderQuadContainer {
                    state: s,
                    buffer_container_index: 2,
                    draw_num: 6,
                    offset: 0,
                },
                Command::RenderQuadContainer {
                    state: s,
                    buffer_container_index: 2,
                    draw_num: 0,
                    offset: 0,
                },
                Command::CreateBufferObject {
                    buffer_index: 2,
                    upload_data: Some(bytemuck::cast_slice(&quad_vertices([1, 2, 3, 4])).to_vec()),
                    data_size: 80,
                    flags: 0,
                },
                Command::CreateBufferObject {
                    buffer_index: 0,
                    upload_data: None,
                    data_size: 4096,
                    flags: 0,
                },
                Command::UpdateBufferObject {
                    buffer_index: 0,
                    offset: 16,
                    upload_data: vec![7; 64],
                },
                Command::CopyBufferObject {
                    write_buffer_index: 0,
                    read_buffer_index: 2,
                    read_offset: 0,
                    write_offset: 128,
                    copy_size: 80,
                },
                Command::RecreateBufferObject {
                    buffer_index: 0,
                    upload_data: None,
                    data_size: 512,
                    flags: 0,
                },
                Command::CreateBufferContainer {
                    buffer_container_index: 4,
                    stride: 20,
                    vert_buffer_binding_index: 2,
                    attributes: vec![
                        BufferAttribute {
                            data_type_count: 2,
                            ty: graphics_type::FLOAT,
                            normalized: false,
                            offset: 0,
                            func_type: 0,
                        },
                        BufferAttribute {
                            data_type_count: 2,
                            ty: graphics_type::FLOAT,
                            normalized: false,
                            offset: 8,
                            func_type: 0,
                        },
                        BufferAttribute {
                            data_type_count: 4,
                            ty: graphics_type::UNSIGNED_BYTE,
                            normalized: true,
                            offset: 16,
                            func_type: 0,
                        },
                        BufferAttribute {
                            data_type_count: 1,
                            ty: graphics_type::INT,
                            normalized: false,
                            offset: 0,
                            func_type: 2,
                        },
                    ],
                },
                Command::RenderQuadContainer {
                    state: s,
                    buffer_container_index: 4,
                    draw_num: 6,
                    offset: 0,
                },
                Command::RenderQuadContainerEx {
                    state: s,
                    buffer_container_index: 4,
                    rotation: 0.5,
                    center: Vec2::new(60.0, 50.0),
                    vertex_color: ColorF {
                        r: 1.0,
                        g: 0.5,
                        b: 0.5,
                        a: 1.0,
                    },
                    draw_num: 6,
                    offset: 0,
                },
                Command::RenderQuadContainerEx {
                    state: s,
                    buffer_container_index: 4,
                    rotation: 0.0,
                    center: Vec2::new(1.0, 1.0),
                    vertex_color: white,
                    draw_num: 6,
                    offset: 0,
                },
                Command::RenderQuadContainerAsSpriteMultiple {
                    state: s,
                    buffer_container_index: 4,
                    render_info: vec![RenderSpriteInfo {
                        pos: Vec2::new(5.0, 5.0),
                        scale: 0.3,
                        rotation: 0.1,
                    }],
                    center: Vec2::new(0.0, 0.0),
                    vertex_color: white,
                    draw_num: 6,
                    draw_count: 0,
                    offset: 0,
                },
                Command::RenderTileLayer {
                    state: s,
                    color: white,
                    indices_offsets: vec![],
                    draw_count: vec![],
                    indices_draw_num: 0,
                    buffer_container_index: 4,
                },
                Command::RenderQuadLayer {
                    grouped: true,
                    state: s,
                    buffer_container_index: 4,
                    quad_info: vec![QuadRenderInfo {
                        color: white,
                        offsets: Vec2::new(3.0, 3.0),
                        rotation: 0.2,
                        padding: 0.0,
                    }],
                    quad_num: 1,
                    quad_offset: -1,
                },
                Command::RenderQuadLayer {
                    grouped: false,
                    state: s,
                    buffer_container_index: 4,
                    quad_info: Vec::new(),
                    quad_num: 0,
                    quad_offset: 0,
                },
                Command::RenderText {
                    state: s,
                    buffer_container_index: 4,
                    texture_size: 32,
                    text_texture_index: 5,
                    text_outline_texture_index: 9000,
                    draw_num: 0,
                    text_color: white,
                    text_outline_color: white,
                },
                Command::UpdateBufferContainer {
                    buffer_container_index: 4,
                    stride: 20,
                    vert_buffer_binding_index: 0,
                    attributes: vec![BufferAttribute {
                        data_type_count: 2,
                        ty: graphics_type::FLOAT,
                        normalized: false,
                        offset: 0,
                        func_type: 0,
                    }],
                },
                Command::IndicesRequiredNumNotify {
                    required_indices_num: 96,
                },
                Command::IndicesRequiredNumNotify {
                    required_indices_num: 50_004,
                },
                Command::DeleteBufferObject { buffer_index: 2 },
                Command::DeleteBufferContainer {
                    buffer_container_index: 4,
                    destroy_all_bo: true,
                },
                Command::CreateBufferObject {
                    buffer_index: 3,
                    upload_data: Some(vec![1; 40]),
                    data_size: 40,
                    flags: 0,
                },
                Command::DeleteBufferContainer {
                    buffer_container_index: 4,
                    destroy_all_bo: true,
                },
                Command::RenderQuadContainer {
                    state: s,
                    buffer_container_index: 4,
                    draw_num: 6,
                    offset: 0,
                },
                Command::TextureDestroy { slot: 5 },
                Command::TextureDestroy { slot: 5 },
                Command::TextTexturesDestroy {
                    slot: 9000,
                    slot_outline: 7,
                },
                Command::Render {
                    state: state(9000),
                    prim_type: PrimitiveType::Quads,
                    prim_count: 1,
                    vertices: quad_vertices([200, 100, 50, 255]),
                },
                Command::UpdateViewport {
                    x: 10,
                    y: 5,
                    width: 150,
                    height: 120,
                    drawable_width: 200,
                    drawable_height: 150,
                    by_resize: true,
                },
                clear(),
                Command::Clear {
                    color: ColorF {
                        r: 0.2,
                        g: 0.3,
                        b: 0.4,
                        a: 0.0,
                    },
                    force_clear: true,
                },
                Command::Swap,
            ],
        );
    });
    check("edge cases", &report);
}
