//! `CParticles` (game/client/components/particles.cpp): the particle
//! system, and its `CRenderGroup<...>` components that draw one group each
//! at their place in the render order.

use renet_client::ClientState;
use renet_game::vmath::{Vec2, mix_f32};
use renet_graphics::{ColorRgba, QuadItem, RenderSpriteInfo, Vec2 as GVec2};
use renet_protocol::data::*;

use crate::component::{Component, ComponentId, Ctx};

pub const GROUP_PROJECTILE_TRAIL: usize = 0;
pub const GROUP_TRAIL_EXTRA: usize = 1;
pub const GROUP_EXPLOSIONS: usize = 2;
pub const GROUP_EXTRA: usize = 3;
pub const GROUP_GENERAL: usize = 4;
pub const NUM_GROUPS: usize = 5;

const MAX_PARTICLES: usize = 1024 * 8;

/// `CParticle`.
#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub pos: Vec2,
    pub vel: Vec2,
    pub spr: i32,
    pub flow_affected: f32,
    pub life_span: f32,
    pub start_size: f32,
    pub end_size: f32,
    pub use_alpha_fading: bool,
    pub start_alpha: f32,
    pub end_alpha: f32,
    pub rot: f32,
    pub rotspeed: f32,
    pub gravity: f32,
    pub friction: f32,
    pub color: ColorRgba,
    pub collides: bool,
    // set by the particle system
    pub life: f32,
    pub(crate) prev_part: i32,
    pub(crate) next_part: i32,
}

impl Default for Particle {
    /// `SetDefault()` (`m_Spr`, `m_Life` and the links are left at 0; the
    /// original leaves them uninitialized).
    fn default() -> Self {
        Particle {
            pos: Vec2::new(0.0, 0.0),
            vel: Vec2::new(0.0, 0.0),
            spr: 0,
            flow_affected: 1.0,
            life_span: 0.0,
            start_size: 32.0,
            end_size: 32.0,
            use_alpha_fading: false,
            start_alpha: 1.0,
            end_alpha: 1.0,
            rot: 0.0,
            rotspeed: 0.0,
            gravity: 0.0,
            friction: 0.0,
            color: ColorRgba::new(1.0, 1.0, 1.0, 1.0),
            collides: true,
            life: 0.0,
            prev_part: 0,
            next_part: 0,
        }
    }
}

/// `CParticles`.
pub struct Particles {
    particle_quad_container_index: i32,
    extra_particle_quad_container_index: i32,
    particles: Vec<Particle>,
    first_free: i32,
    first_part: [i32; NUM_GROUPS],
    friction_fraction: f32,
    last_render_time: i64,
}

impl Default for Particles {
    fn default() -> Self {
        Self::new()
    }
}

impl Particles {
    pub fn new() -> Self {
        let mut p = Particles {
            particle_quad_container_index: -1,
            extra_particle_quad_container_index: -1,
            particles: vec![Particle::default(); MAX_PARTICLES],
            first_free: 0,
            first_part: [-1; NUM_GROUPS],
            friction_fraction: 0.0,
            last_render_time: 0,
        };
        p.reset();
        p
    }

    fn reset(&mut self) {
        // reset particles
        for i in 0..MAX_PARTICLES {
            self.particles[i].prev_part = i as i32 - 1;
            self.particles[i].next_part = i as i32 + 1;
        }
        self.particles[0].prev_part = 0;
        self.particles[MAX_PARTICLES - 1].next_part = -1;
        self.first_free = 0;
        self.first_part = [-1; NUM_GROUPS];
    }

    /// `Add(Group, pPart, TimePassed)`.
    pub fn add(&mut self, ctx: &Ctx<'_>, group: usize, part: &Particle, time_passed: f32) {
        if crate::gameclient::is_world_paused(ctx.gs)
            || crate::gameclient::is_demo_playback_paused(ctx)
        {
            return;
        }
        if self.first_free == -1 {
            return;
        }

        // remove from the free list
        let id = self.first_free as usize;
        self.first_free = self.particles[id].next_part;
        if self.first_free != -1 {
            self.particles[self.first_free as usize].prev_part = -1;
        }

        // copy data
        self.particles[id] = *part;

        // insert to the group list
        self.particles[id].prev_part = -1;
        self.particles[id].next_part = self.first_part[group];
        if self.first_part[group] != -1 {
            self.particles[self.first_part[group] as usize].prev_part = id as i32;
        }
        self.first_part[group] = id as i32;

        // set some parameters
        self.particles[id].life = time_passed;
    }

    fn update(&mut self, ctx: &Ctx<'_>, time_passed: f32) {
        if time_passed <= 0.0 {
            return;
        }

        self.friction_fraction += time_passed;

        if self.friction_fraction > 2.0 {
            // safety measure
            self.friction_fraction = 0.0;
        }

        let mut friction_count = 0;
        while self.friction_fraction > 0.05 {
            friction_count += 1;
            self.friction_fraction -= 0.05;
        }

        for g in 0..NUM_GROUPS {
            let mut i = self.first_part[g];
            while i != -1 {
                let iu = i as usize;
                let next = self.particles[iu].next_part;
                {
                    let p = &mut self.particles[iu];
                    p.vel.y += p.gravity * time_passed;

                    for _ in 0..friction_count {
                        // apply friction
                        p.vel = p.vel * p.friction;
                    }

                    // move the point
                    let mut vel = p.vel * time_passed;
                    if p.collides {
                        let elasticity = crate::rand::random_float_range(0.1, 1.0);
                        ctx.gs
                            .collision
                            .move_point(&mut p.pos, &mut vel, elasticity);
                    } else {
                        p.pos = p.pos + vel;
                    }
                    p.vel = vel * (1.0 / time_passed);

                    p.life += time_passed;
                    p.rot += time_passed * p.rotspeed;
                }

                // check particle death
                if self.particles[iu].life > self.particles[iu].life_span {
                    let (prev, nextp) =
                        (self.particles[iu].prev_part, self.particles[iu].next_part);
                    // remove it from the group list
                    if prev != -1 {
                        self.particles[prev as usize].next_part = nextp;
                    } else {
                        self.first_part[g] = nextp;
                    }
                    if nextp != -1 {
                        self.particles[nextp as usize].prev_part = prev;
                    }

                    // insert to the free list
                    if self.first_free != -1 {
                        self.particles[self.first_free as usize].prev_part = i;
                    }
                    self.particles[iu].prev_part = -1;
                    self.particles[iu].next_part = self.first_free;
                    self.first_free = i;
                }

                i = next;
            }
        }
    }

    /// `ParticleIsVisibleOnScreen`.
    fn particle_is_visible_on_screen(
        screen: &renet_graphics::ScreenRect,
        cur_pos: Vec2,
        cur_size: f32,
    ) -> bool {
        let mut screen_rect = *screen;
        // for simplicity assume the worst case rotation, that increases the bounding box around the particle by its diagonal
        let sqrt_of_2 = (2.0f64).sqrt() as f32;
        let cur_size = sqrt_of_2 * cur_size;
        // always uses the mid of the particle
        let size_half = cur_size / 2.0;
        screen_rect.expand(size_half, size_half);
        screen_rect.inside(GVec2::new(cur_pos.x, cur_pos.y))
    }

    /// `RenderGroup(Group)`.
    pub fn render_group(&self, ctx: &Ctx<'_>, group: usize) {
        let mut particle_textures: &[renet_graphics::TextureHandle] =
            &ctx.gs.particles_skin.sprite_particles;
        let mut first_particle_offset = SPRITE_PART_SLICE;
        let mut container = self.particle_quad_container_index;
        if group == GROUP_EXTRA || group == GROUP_TRAIL_EXTRA {
            particle_textures = &ctx.gs.extras_skin.sprite_particles;
            first_particle_offset = SPRITE_PART_SNOWFLAKE;
            container = self.extra_particle_quad_container_index;
        }

        let mut gfx = ctx.media.graphics.borrow_mut();
        let screen = gfx.screen();
        let alpha_of = |p: &Particle, a: f32| {
            if p.use_alpha_fading {
                mix_f32(p.start_alpha, p.end_alpha, a)
            } else {
                p.color.a
            }
        };

        // don't use the buffer methods here, else the old renderer gets many draw calls
        if gfx.is_quad_container_buffering_enabled() {
            let mut i = self.first_part[group];
            let mut render_info: Vec<RenderSpriteInfo> = Vec::new();

            // batching makes sense for stuff like ninja particles
            let mut last_color = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
            let mut last_quad_offset = 0;

            if i != -1 {
                let p = &self.particles[i as usize];
                let alpha = if p.use_alpha_fading {
                    let a = p.life / p.life_span;
                    mix_f32(p.start_alpha, p.end_alpha, a)
                } else {
                    p.color.a
                };
                last_color = ColorRgba::new(p.color.r, p.color.g, p.color.b, alpha);
                gfx.set_color_rgba(p.color.r, p.color.g, p.color.b, alpha);
                last_quad_offset = p.spr;
            }

            while i != -1 {
                let p = &self.particles[i as usize];
                let quad_offset = p.spr;
                let a = p.life / p.life_span;
                let pos = p.pos;
                let size = mix_f32(p.start_size, p.end_size, a);
                let alpha = alpha_of(p, a);

                // the current position, respecting the size, is inside the viewport, render it, else ignore
                if Self::particle_is_visible_on_screen(&screen, pos, size) {
                    if render_info.len()
                        == renet_graphics::command::GRAPHICS_MAX_PARTICLES_RENDER_COUNT
                        || last_color.r != p.color.r
                        || last_color.g != p.color.g
                        || last_color.b != p.color.b
                        || last_color.a != alpha
                        || last_quad_offset != quad_offset
                    {
                        assert!(
                            last_quad_offset >= first_particle_offset,
                            "Invalid particle offsets: {last_quad_offset} < {first_particle_offset}"
                        );
                        gfx.texture_set(
                            particle_textures[(last_quad_offset - first_particle_offset) as usize],
                        );
                        gfx.render_quad_container_as_sprite_multiple(
                            container,
                            last_quad_offset - first_particle_offset,
                            &render_info,
                        );
                        render_info.clear();
                        last_quad_offset = quad_offset;

                        gfx.set_color_rgba(p.color.r, p.color.g, p.color.b, alpha);
                        last_color = ColorRgba::new(p.color.r, p.color.g, p.color.b, alpha);
                    }

                    render_info.push(RenderSpriteInfo {
                        pos: GVec2::new(pos.x, pos.y),
                        scale: size,
                        rotation: p.rot,
                    });
                }

                i = p.next_part;
            }

            if !render_info.is_empty() {
                assert!(
                    last_quad_offset >= first_particle_offset,
                    "Invalid particle offsets: {last_quad_offset} < {first_particle_offset}"
                );
                gfx.texture_set(
                    particle_textures[(last_quad_offset - first_particle_offset) as usize],
                );
                gfx.render_quad_container_as_sprite_multiple(
                    container,
                    last_quad_offset - first_particle_offset,
                    &render_info,
                );
            }
        } else {
            let mut i = self.first_part[group];
            gfx.wrap_clamp();
            while i != -1 {
                let p = &self.particles[i as usize];
                let a = p.life / p.life_span;
                let pos = p.pos;
                let size = mix_f32(p.start_size, p.end_size, a);
                let alpha = alpha_of(p, a);

                // the current position, respecting the size, is inside the viewport, render it, else ignore
                if Self::particle_is_visible_on_screen(&screen, pos, size) {
                    gfx.texture_set(particle_textures[(p.spr - first_particle_offset) as usize]);
                    gfx.quads_begin();
                    gfx.quads_set_rotation(p.rot);
                    gfx.set_color_rgba(p.color.r, p.color.g, p.color.b, alpha);
                    let mut item = [QuadItem::new(pos.x, pos.y, size, size)];
                    gfx.quads_draw(&mut item);
                    gfx.quads_end();
                }
                i = p.next_part;
            }
            gfx.wrap_normal();
        }
    }
}

impl Component for Particles {
    crate::component_any!();

    fn on_reset(&mut self, _ctx: &mut Ctx<'_>) {
        self.reset();
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return;
        }
        renet_net::time::set_new_tick();
        let now = renet_net::time::time_get();
        let speed = crate::gameclient::get_animation_playback_speed(ctx);
        self.update(
            ctx,
            ((now - self.last_render_time) as f64 / renet_net::time::time_freq() as f64) as f32
                * speed,
        );
        self.last_render_time = now;
    }

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        let mut gfx = ctx.media.graphics.borrow_mut();
        gfx.quads_set_rotation(0.0);
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);

        self.particle_quad_container_index = gfx.create_quad_container(false);
        for _ in 0..=(SPRITE_PART9 - SPRITE_PART_SLICE) {
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            gfx.quad_container_add_sprite(self.particle_quad_container_index, 1.0);
        }
        gfx.quad_container_upload(self.particle_quad_container_index);

        self.extra_particle_quad_container_index = gfx.create_quad_container(false);
        for _ in 0..=(SPRITE_PART_SPARKLE - SPRITE_PART_SNOWFLAKE) {
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            gfx.quad_container_add_sprite(self.extra_particle_quad_container_index, 1.0);
        }
        gfx.quad_container_upload(self.extra_particle_quad_container_index);
    }
}

/// `CParticles::CRenderGroup<TGROUP>`.
pub struct RenderGroup(pub usize);

impl Component for RenderGroup {
    crate::component_any!();

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let group = self.0;
        ctx.with_component(ComponentId::Particles, |c, cx| {
            if let Some(p) = c.as_any().downcast_ref::<Particles>() {
                p.render_group(cx, group);
            }
        });
        if group == GROUP_EXPLOSIONS {
            render_custom_hammer_hits(ctx);
        }
    }
}

fn render_custom_hammer_hits(ctx: &mut Ctx<'_>) {
    let st = ctx.client.state();
    if (st != ClientState::Online && st != ClientState::DemoPlayback)
        || ctx.gs.hammer_hit_fx.active_count() == 0
    {
        return;
    }
    let dt = ctx.client.render_frame_time() * crate::gameclient::get_animation_playback_speed(ctx);
    let rgb_override = (ctx.gs.extented.hammer_hit_color_mode == renet_extented::HAMMER_HIT_COLOR_ATTACKER
        && ctx.gs.extented.rgb_weapons != 0)
        .then(|| ctx.gs.rgb_animator.current());
    let ext = ctx.gs.extented.clone();
    let (cam_center, cam_zoom) = {
        let cam = ctx.comps.camera();
        (cam.center, cam.zoom)
    };
    let mut gfx = ctx.media.graphics.borrow_mut();
    gfx.map_screen_to_interface(cam_center.x, cam_center.y, cam_zoom);
    let mut tracker = std::mem::take(&mut ctx.gs.hammer_hit_fx);
    tracker.step_and_render(&mut gfx, &ext, dt, rgb_override);
    ctx.gs.hammer_hit_fx = tracker;
}

/// `GameClient()->m_Particles.Add(Group, &Part, TimePassed)`.
pub fn add(ctx: &mut Ctx<'_>, group: usize, part: &Particle, time_passed: f32) {
    ctx.with_component(ComponentId::Particles, |c, cx| {
        if let Some(p) = c.as_any_mut().downcast_mut::<Particles>() {
            p.add(cx, group, part, time_passed);
        }
    });
}

#[cfg(test)]
mod tests {
    use crate::headless::NullBackend;
    use renet_extented::{ExtentedConfig, HammerHitFxTracker};
    use renet_game::vmath::Vec2;
    use renet_graphics::{GfxConfig, Graphics};

    #[test]
    fn custom_hammer_hit_styles_render_without_panicking() {
        let mut gfx = Graphics::new(GfxConfig::default(), Box::new(NullBackend), None);
        assert_eq!(gfx.init(), 0);
        gfx.map_screen_to_size(1280.0, 720.0);

        let cfg = ExtentedConfig {
            hammer_hit: 1,
            hammer_hit_size: 120,
            ..ExtentedConfig::default()
        };
        let mut tracker = HammerHitFxTracker::default();
        for style in 0..=5 {
            tracker.spawn(
                Vec2::new(640.0, 360.0),
                0.4,
                renet_graphics::ColorRgba::new(1.0, 0.5, 0.2, 1.0),
                1.0,
                style,
            );
        }
        for _ in 0..14 {
            tracker.step_and_render(&mut gfx, &cfg, 0.05, None);
        }
        assert_eq!(tracker.active_count(), 0);
    }

    #[test]
    fn custom_tee_tail_styles_render_without_panicking() {
        let mut gfx = Graphics::new(GfxConfig::default(), Box::new(NullBackend), None);
        assert_eq!(gfx.init(), 0);
        gfx.map_screen_to_size(1280.0, 720.0);

        let pred_ticks = [-1; 200];
        let pred_positions = [Vec2::new(0.0, 0.0); 200];
        let mut pred_t = pred_ticks;
        let mut pred_p = pred_positions;
        for tick in 10..=24i32 {
            let slot = tick as usize;
            pred_t[slot] = tick;
            pred_p[slot] = Vec2::new(tick as f32 * 22.0, 360.0 + (tick as f32).sin() * 14.0);
        }

        let input = renet_extented::TeeTailInput {
            client_id: 0,
            active: true,
            use_pred_history: true,
            game_tick: 24,
            pred_tick: 24,
            intra_tick: 0.25,
            pred_intra_tick: 0.25,
            render_pos: Vec2::new(24.0 * 22.0, 360.0),
            pred_ticks: &pred_t,
            pred_positions: &pred_p,
            tee_color: renet_graphics::ColorRgba::new(0.5, 0.85, 1.0, 1.0),
            alpha_mul: 1.0,
        };

        for style in 0..=6 {
            let mut tracker = renet_extented::TeeTailTracker::default();
            let cfg = ExtentedConfig {
                tee_tail: 1,
                tee_tail_style: style,
                tee_tail_length: 14,
                ..ExtentedConfig::default()
            };
            tracker.render_for_client(&mut gfx, &cfg, &input);
        }
    }
}
