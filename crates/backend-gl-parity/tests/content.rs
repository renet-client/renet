//! Real content through both backends: the Rust frontend (renet-graphics,
//! renet-render, renet-text) draws tees with real skins, real maps from
//! `data/maps` with their real images and text, and every command buffer it
//! produces runs on the original GL 3.3 fragment and on the Rust one (live
//! tee, see `TeeBackend`). GL trace, frames, replies, texture memory and logs
//! must match.

use std::cell::RefCell;
use std::rc::Rc;

use renet_backend_gl::GlConfig;
use renet_backend_gl_parity::{DataStorage, Pair, Report, TeeBackend, lock};
use renet_graphics::{
    ColorRgba, GfxConfig, Graphics, ScreenRect, Storage, TEXLOAD_TO_2D_ARRAY_TEXTURE,
    TextureHandle, Vec2,
};
use renet_image::{ImageFormat, ImageInfo};
use renet_map::layers::Layers;
use renet_map::map::Map;
use renet_map::mapitems::{MAPITEMTYPE_IMAGE, MapItemImage};
use renet_protocol::data::*;
use renet_render::render_tools::SkinTextures;
use renet_render::*;
use renet_text::{TextContainerIndex, TextCursor, TextRender};

const W: i32 = 480;
const H: i32 = 320;

/// A frontend (with a storage over the data directory) on a [`TeeBackend`].
fn session(f: impl FnOnce(&mut Graphics)) -> Report {
    let pair = Rc::new(RefCell::new(Pair::new(W, H, GlConfig::default())));
    let config = GfxConfig {
        gfx_gl_major: 3,
        gfx_gl_minor: 3,
        gfx_screen_width: W,
        gfx_screen_height: H,
        gfx_fullscreen: 0,
        ..GfxConfig::default()
    };
    let storage: Box<dyn Storage> = Box::new(DataStorage);
    let mut g = Graphics::new(config, Box::new(TeeBackend(pair.clone())), Some(storage));
    assert_eq!(g.init(), 0);
    f(&mut g);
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

fn skin(g: &mut Graphics, name: &str) -> SkinTextures {
    let img = g
        .load_png(&format!("skins/{name}.png"), -1)
        .expect("skin png");
    let mut cut = |sprite: i32| g.load_sprite_texture(&img, None, &DATA.sprites[sprite as usize]);
    SkinTextures {
        body: cut(SPRITE_TEE_BODY),
        body_outline: cut(SPRITE_TEE_BODY_OUTLINE),
        feet: cut(SPRITE_TEE_FOOT),
        feet_outline: cut(SPRITE_TEE_FOOT_OUTLINE),
        hands: cut(SPRITE_TEE_HAND),
        hands_outline: cut(SPRITE_TEE_HAND_OUTLINE),
        eyes: std::array::from_fn(|e| cut(SPRITE_TEE_EYE_NORMAL + e as i32)),
    }
}

#[test]
fn tees() {
    let _guard = lock();
    let mut total = Report::default();
    let report = session(|g| {
        let tools = RenderTools::init(g);
        let skins: Vec<SkinTextures> = [
            "default",
            "bluekitty",
            "coala",
            "PaladiN",
            "beast",
            "cammostripes",
        ]
        .iter()
        .map(|s| skin(g, s))
        .collect();
        let mut config = RenderConfig::default();
        for frame in 0..12 {
            let mut scr =
                ScreenRect::from_corners(Vec2::new(0.0, 0.0), Vec2::new(W as f32, H as f32));
            if frame % 3 == 1 {
                scr = ScreenRect::from_corners(
                    Vec2::new(-40.0, -20.0),
                    Vec2::new(W as f32 * 0.7, H as f32 * 0.7),
                );
            }
            g.clear(0.3 + frame as f32 * 0.03, 0.4, 0.55, false);
            g.map_screen(scr);
            config.cl_fat_skins = (frame % 4 == 3) as i32;
            config.cl_airjumpindicator = (frame % 2) as i32;
            for k in 0..18 {
                let mut info = TeeRenderInfo::new();
                info.original_render_skin = skins[k % skins.len()];
                info.colorable_render_skin = skins[(k + 1) % skins.len()];
                let custom = (k + frame) % 3 == 0;
                info.apply_colors(
                    custom,
                    0x00FF_00FF ^ (k as i32 * 0x1234),
                    0x0055_AAFF ^ (frame as i32 * 777),
                );
                info.got_air_jump = k % 2 == 0;
                info.feet_flipped = k % 5 == 1;
                info.size = 48.0 + (k % 4) as f32 * 16.0;
                let anim = match k % 4 {
                    0 => AnimState::idle(),
                    a => {
                        let mut s = AnimState::default();
                        s.set(&DATA.animations[a], frame as f32 / 12.0);
                        if a == 3 {
                            s.add(&DATA.animations[ANIM_HAMMER_SWING as usize], 0.3, 1.0);
                        }
                        s
                    }
                };
                let angle = (k as f32 * 0.7 + frame as f32 * 0.2).sin();
                let dir = Vec2::new(angle.cos(), angle.sin());
                let pos = Vec2::new(
                    40.0 + (k % 6) as f32 * 75.0,
                    50.0 + (k / 6) as f32 * 100.0 + frame as f32,
                );
                let emote = ((k + frame) % 6) as i32;
                let alpha = if k % 7 == 6 { 0.5 } else { 1.0 };
                tools.render_tee(g, &config, &anim, &info, emote, dir, pos, alpha);
            }
            g.swap();
        }
    });
    check("tees", &report);
    total.add(&report);
}

/// `CMapImages`: map images (external from `mapres`, embedded raw RGBA) as
/// 2D-array textures, and the editor textures for the game layers.
struct Images {
    map: Vec<TextureHandle>,
    entities: TextureHandle,
    switch: TextureHandle,
    speedup_arrow: TextureHandle,
    tune: TextureHandle,
    overlay_bottom: TextureHandle,
    overlay_top: TextureHandle,
    overlay_center: TextureHandle,
}

impl Images {
    fn load(g: &mut Graphics, map: &mut Map) -> Self {
        let (start, num) = map.get_type(MAPITEMTYPE_IMAGE);
        let mut handles = Vec::new();
        for i in 0..num {
            let item: MapItemImage = map.item_as(start + i);
            let name = map.data_string(item.image_name).unwrap_or("").to_owned();
            let flags = TEXLOAD_TO_2D_ARRAY_TEXTURE;
            let h = if item.external != 0 {
                g.load_texture(&format!("mapres/{name}.png"), -1, flags)
            } else {
                let data = map.data(item.image_data).expect("image data").to_vec();
                let mut img =
                    ImageInfo::new(item.width as usize, item.height as usize, ImageFormat::Rgba);
                let n = img.data.len();
                img.data.copy_from_slice(&data[..n]);
                g.load_texture_raw_move(img, flags, Some(&name))
            };
            handles.push(h);
        }
        let flags = TEXLOAD_TO_2D_ARRAY_TEXTURE;
        Images {
            map: handles,
            entities: g.load_texture("editor/entities_clear/ddnet.png", -1, flags),
            switch: g.load_texture("editor/entities_clear/ddrace.png", -1, flags),
            speedup_arrow: g.load_texture("editor/speed_arrow_array.png", -1, flags),
            tune: g.load_texture("editor/tune.png", -1, flags),
            overlay_bottom: g.load_texture("editor/front.png", -1, flags),
            overlay_top: g.load_texture("editor/tele.png", -1, flags),
            overlay_center: g.load_texture("editor/switch.png", -1, flags),
        }
    }
}

impl MapImages for Images {
    fn get(&self, index: i32) -> TextureHandle {
        self.map[index as usize]
    }
    fn num(&self) -> i32 {
        self.map.len() as i32
    }
    fn get_entities(&mut self, _: &mut Graphics, ty: MapImageEntityLayerType) -> TextureHandle {
        if ty == MapImageEntityLayerType::Switch {
            self.switch
        } else {
            self.entities
        }
    }
    fn get_speedup_arrow(&mut self, _: &mut Graphics) -> TextureHandle {
        self.speedup_arrow
    }
    fn get_tune_colors(&mut self, _: &mut Graphics) -> TextureHandle {
        self.tune
    }
    fn get_overlay_bottom(&mut self, _: &mut Graphics) -> TextureHandle {
        self.overlay_bottom
    }
    fn get_overlay_top(&mut self, _: &mut Graphics) -> TextureHandle {
        self.overlay_top
    }
    fn get_overlay_center(&mut self, _: &mut Graphics) -> TextureHandle {
        self.overlay_center
    }
}

fn render_map(name: &str, buffering: bool) -> Report {
    session(|g| {
        let mut text = TextRender::with_clock(g, Box::new(|| 0)).expect("FreeType");
        assert!(text.load_fonts(&DataStorage));
        let mut map = Map::load(&format!(
            "{}/maps/{name}.map",
            renet_backend_gl_parity::data_dir()
        ))
        .expect("map");
        let layers = Layers::new(&mut map, false, true);
        let mut images = Images::load(g, &mut map);
        let (gw, gh) = layers
            .game_layer(&map)
            .map(|l| (l.width, l.height))
            .unwrap_or((50, 50));
        let mut renderer = MapRenderer::new();
        renderer.load(
            g,
            RenderType::FullDesign,
            &mut map,
            &layers,
            &mut images,
            None,
            buffering,
        );
        let mut env = EnvelopeState::new(&map);
        let config = RenderConfig {
            speedup_arrow_texture: images.speedup_arrow,
            ..RenderConfig::default()
        };
        let spots = [
            (0.5, 0.5, 1.0),
            (0.25, 0.4, 0.6),
            (0.7, 0.3, 1.6),
            (0.1, 0.8, 1.0),
            (0.9, 0.9, 2.5),
        ];
        for (frame, &(fx, fy, zoom)) in spots.iter().enumerate() {
            let center = Vec2::new(fx * gw as f32 * 32.0, fy * gh as f32 * 32.0);
            env.cached_time = frame as i64 * 370_000_000;
            g.clear(0.0, 0.0, 0.0, false);
            for (render_type, overlay) in [(RenderType::Background, 0), (RenderType::Foreground, 0)]
            {
                let params = RenderLayerParams {
                    render_type,
                    entity_overlay_val: if frame == 3 { 60 } else { overlay },
                    center,
                    zoom,
                    render_text: true,
                    render_invalid_tiles: false,
                    render_tile_border: true,
                    debug_render_group_clips: false,
                    debug_render_quad_clips: false,
                    debug_render_cluster_clips: false,
                    debug_render_tile_clips: false,
                };
                let mut rm = RenderMap {
                    graphics: g,
                    text: &mut text,
                    config: &config,
                };
                renderer.render(&mut rm, &mut images, &env, &params);
            }
            g.swap();
        }
        renderer.clear(g);
        text.shutdown(g);
    })
}

#[test]
fn maps() {
    let _guard = lock();
    let mut total = Report::default();
    for (name, buffering) in [
        ("ctf1", true),
        ("dm1", true),
        ("coverage", true),
        ("coverage", false),
        ("Gold Mine", true),
        ("Tutorial", true),
        ("Sunny Side Up", false),
    ] {
        let report = render_map(name, buffering);
        check(&format!("map {name} (buffering {buffering})"), &report);
        total.add(&report);
    }
    println!("maps total: {}", total.summary());
}

#[test]
fn text() {
    let _guard = lock();
    let report = session(|g| {
        let mut text = TextRender::with_clock(g, Box::new(|| 0)).expect("FreeType");
        assert!(text.load_fonts(&DataStorage));
        let mut containers = Vec::new();
        for (k, s) in [
            "DDNet — ReNet",
            "Привет, мир! 12345",
            "∑ αβγ ★ ✓ ☺",
            "Hello\nmultiline text that wraps around",
        ]
        .iter()
        .enumerate()
        {
            let mut cursor = TextCursor::default();
            cursor.set_position(Vec2::new(10.0, 20.0 + k as f32 * 60.0));
            cursor.font_size = 14.0 + k as f32 * 6.0;
            cursor.line_width = 300.0;
            let mut index = TextContainerIndex::default();
            text.create_text_container(g, &mut index, &mut cursor, s, None);
            containers.push(index);
        }
        for frame in 0..4 {
            g.clear(0.2, 0.2, 0.25, false);
            g.map_screen(ScreenRect::from_corners(
                Vec2::new(0.0, 0.0),
                Vec2::new(W as f32, H as f32),
            ));
            for (k, c) in containers.iter().enumerate() {
                let color =
                    ColorRgba::new(1.0, 1.0 - k as f32 * 0.2, 0.5, 1.0 - frame as f32 * 0.2);
                text.render_text_container(g, c, color, ColorRgba::new(0.0, 0.0, 0.0, 0.3));
            }
            text.text(
                g,
                300.0,
                10.0 + frame as f32 * 5.0,
                10.0,
                "one-shot text",
                -1.0,
            );
            g.swap();
        }
        for mut c in containers {
            text.delete_text_container(g, &mut c);
        }
        text.shutdown(g);
    });
    check("text", &report);
}
