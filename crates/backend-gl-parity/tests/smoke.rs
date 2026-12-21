use std::cell::RefCell;
use std::rc::Rc;

use renet_backend_gl::GlConfig;
use renet_backend_gl_parity::{Pair, TeeBackend, lock};
use renet_graphics::{ColorRgba, GfxConfig, Graphics, QuadItem, Storage};

#[test]
fn smoke() {
    let _guard = lock();
    let pair = Rc::new(RefCell::new(Pair::new(320, 240, GlConfig::default())));
    let config = GfxConfig {
        gfx_gl_major: 3,
        gfx_gl_minor: 3,
        gfx_screen_width: 320,
        gfx_screen_height: 240,
        gfx_fullscreen: 0,
        ..GfxConfig::default()
    };
    let mut g = Graphics::new(
        config,
        Box::new(TeeBackend(pair.clone())),
        None::<Box<dyn Storage>>,
    );
    assert_eq!(g.init(), 0);
    g.clear(0.2, 0.3, 0.4, false);
    g.map_screen(renet_graphics::ScreenRect::from_corners(
        renet_graphics::Vec2::new(0.0, 0.0),
        renet_graphics::Vec2::new(320.0, 240.0),
    ));
    g.texture_clear();
    g.quads_begin();
    g.set_color(ColorRgba::new(1.0, 0.5, 0.0, 1.0));
    g.quads_draw_tl(&[QuadItem::new(10.0, 10.0, 100.0, 50.0)]);
    g.quads_end();
    g.swap();
    g.shutdown();
    let p = pair.borrow();
    println!("{}", p.report.summary());
    for e in &p.report.first_problems {
        println!("{e}");
    }
    assert!(p.report.is_clean());
}
