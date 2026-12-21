//! `CDamageInd` (game/client/components/damageind.cpp): the stars that fly
//! off a tee when it takes damage.

use renet_client::ClientState;
use renet_game::vmath::{Vec2, clamp_f32, mix};
use renet_graphics::{ColorRgba, Graphics, Vec2 as GVec2};
use renet_protocol::data::SPRITE_STAR1;

use crate::component::{Component, Ctx};

const MAX_ITEMS: usize = 1024;

struct Item {
    pos: Vec2,
    dir: Vec2,
    remaining_life: f32,
    start_angle: f32,
    color: ColorRgba,
}

/// `CDamageInd`.
#[derive(Default)]
pub struct DamageInd {
    items: Vec<Item>,
    expand_size: f32,
    quad_container_index: i32,
    /// `OnRender`'s `static s_LastLocalTime`.
    last_local_time: Option<f32>,
}

impl DamageInd {
    pub fn new() -> Self {
        Self::default()
    }

    /// `Create(Pos, Dir, Alpha)`.
    pub fn create(&mut self, pos: Vec2, dir: Vec2, alpha: f32) {
        if self.items.len() >= MAX_ITEMS {
            return;
        }
        self.items.push(Item {
            pos,
            dir: Vec2::new(-dir.x, -dir.y),
            remaining_life: 0.75,
            start_angle: -crate::rand::random_angle(),
            color: ColorRgba::new(1.0, 1.0, 1.0, alpha),
        });
    }
}

impl Component for DamageInd {
    crate::component_any!();

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return;
        }
        let local_time = ctx.local_time();
        let last = *self.last_local_time.get_or_insert(local_time);
        let life_adjustment =
            (local_time - last) * crate::gameclient::get_animation_playback_speed(ctx);
        self.last_local_time = Some(local_time);

        let mut gfx = ctx.media.graphics.borrow_mut();
        gfx.texture_set(ctx.gs.game_skin.sprite_stars[0]);

        // Get screen edges to avoid rendering offscreen
        let mut screen_rect = gfx.screen();
        // Expand screen slightly so items don't randomly pop in
        screen_rect.expand(self.expand_size, self.expand_size);

        for item in &mut self.items {
            item.remaining_life -= life_adjustment;
        }
        self.items.retain(|i| i.remaining_life > 0.0);

        for item in &self.items {
            let pos = mix(
                item.pos + item.dir * 75.0,
                item.pos,
                clamp_f32((item.remaining_life - 0.60) / 0.15, 0.0, 1.0),
            );
            if !screen_rect.inside(GVec2::new(pos.x, pos.y)) {
                continue;
            }
            let life_alpha = item.remaining_life / 0.1;
            let c = item.color;
            gfx.set_color(ColorRgba::new(c.r, c.g, c.b, c.a * life_alpha));
            gfx.quads_set_rotation(item.start_angle + item.remaining_life * 2.0);
            gfx.render_quad_container_as_sprite(
                self.quad_container_index,
                0,
                pos.x,
                pos.y,
                1.0,
                1.0,
            );
        }

        gfx.quads_set_rotation(0.0);
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
    }

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        let mut gfx = ctx.media.graphics.borrow_mut();
        gfx.quads_set_rotation(0.0);
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);

        self.quad_container_index = gfx.create_quad_container(false);
        let scale = Graphics::sprite_scale(SPRITE_STAR1);
        gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
        gfx.quad_container_add_sprite_wh(self.quad_container_index, 48.0 * scale.x, 48.0 * scale.y);
        gfx.quad_container_upload(self.quad_container_index);

        self.expand_size = scale.x.max(scale.y) * 24.0;
    }

    fn on_reset(&mut self, _ctx: &mut Ctx<'_>) {
        self.items.clear();
    }
}
