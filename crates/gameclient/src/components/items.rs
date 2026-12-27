//! `CItems` (game/client/components/items.cpp): projectiles, pickups,
//! lasers (rifle, shotgun, doors, freeze lights, draggers, turrets) and
//! flags.

use renet_client::ClientState;
use renet_console::ColorHSLA;
use renet_game::gamecore::calc_pos;
use renet_game::prediction::data::{
    LaserData, LaserObj, PickupObj, ProjectileData, ProjectileObj, extract_laser_info,
    extract_pickup_info, extract_projectile_info,
};
use renet_game::prediction::{
    ENTTYPE_LASER, ENTTYPE_PICKUP, ENTTYPE_PROJECTILE, EntityKind, NetObj, WorldCtx,
};
use renet_game::tuning::TuningParams;
use renet_game::vmath::{
    Vec2, absolute, angle, clamp_f32, direction, distance, length, mix, normalize_pre_length,
};
use renet_graphics::{ColorRgba, FreeformItem, Graphics, QuadItem, ScreenRect, Vec2 as GVec2};
use renet_map::mapitems::LAYER_SWITCH;
use renet_protocol::data::*;
use renet_protocol::game::*;

use crate::component::{Component, Ctx};
use crate::gameclient::{PredictEnv, is_local_char_super, is_other_team, switch_state_team};
use crate::state::SnapEntity;

const PI: f32 = std::f32::consts::PI;

fn gv(v: Vec2) -> GVec2 {
    GVec2::new(v.x, v.y)
}

/// `rotate(vec2, Angle)` (base/vmath.h): `Angle` in degrees.
fn rotate(a: Vec2, angle: f32) -> Vec2 {
    let angle = angle * PI / 180.0;
    let s = angle.sin();
    let c = angle.cos();
    Vec2::new(c * a.x - s * a.y, s * a.x + c * a.y)
}

/// `color_cast<ColorRGBA>(ColorHSLA(Packed).WithAlpha(Alpha))`.
fn hsl_alpha(col: u32, alpha: f32) -> ColorRgba {
    let mut h = ColorHSLA::from_packed(col, false);
    h.a = alpha;
    let c = h.to_rgba();
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

fn read_obj<T: bytemuck::Pod>(data: &[i32]) -> T {
    let mut out = T::zeroed();
    let bytes = bytemuck::bytes_of_mut(&mut out);
    let src: &[u8] = bytemuck::cast_slice(data);
    let n = bytes.len().min(src.len());
    bytes[..n].copy_from_slice(&src[..n]);
    out
}

/// The snapshot object of an entity as the prediction world's `NetObj`.
enum OwnedObj {
    Proj(NetObjProjectile),
    DDRaceProj(NetObjDDRaceProjectile),
    DDNetProj(NetObjDDNetProjectile),
    Laser(NetObjLaser),
    DDNetLaser(NetObjDDNetLaser),
    Pickup(NetObjPickup),
    DDNetPickup(NetObjDDNetPickup),
}

impl OwnedObj {
    fn read(ty: i32, data: &[i32]) -> Option<OwnedObj> {
        Some(match ty {
            NETOBJTYPE_PROJECTILE => OwnedObj::Proj(read_obj(data)),
            NETOBJTYPE_DDRACEPROJECTILE => OwnedObj::DDRaceProj(read_obj(data)),
            NETOBJTYPE_DDNETPROJECTILE => OwnedObj::DDNetProj(read_obj(data)),
            NETOBJTYPE_LASER => OwnedObj::Laser(read_obj(data)),
            NETOBJTYPE_DDNETLASER => OwnedObj::DDNetLaser(read_obj(data)),
            NETOBJTYPE_PICKUP => OwnedObj::Pickup(read_obj(data)),
            NETOBJTYPE_DDNETPICKUP => OwnedObj::DDNetPickup(read_obj(data)),
            _ => return None,
        })
    }

    fn net_obj(&self) -> NetObj<'_> {
        match self {
            OwnedObj::Proj(o) => NetObj::Projectile(ProjectileObj::Projectile(o)),
            OwnedObj::DDRaceProj(o) => NetObj::Projectile(ProjectileObj::DDRaceProjectile(o)),
            OwnedObj::DDNetProj(o) => NetObj::Projectile(ProjectileObj::DDNetProjectile(o)),
            OwnedObj::Laser(o) => NetObj::Laser(LaserObj::Laser(o)),
            OwnedObj::DDNetLaser(o) => NetObj::Laser(LaserObj::DDNetLaser(o)),
            OwnedObj::Pickup(o) => NetObj::Pickup(PickupObj::Pickup(o)),
            OwnedObj::DDNetPickup(o) => NetObj::Pickup(PickupObj::DDNetPickup(o)),
        }
    }
}

/// `CItems`.
#[derive(Default)]
pub struct Items {
    pub(crate) items_quad_container_index: i32,
    blue_flag_offset: i32,
    red_flag_offset: i32,
    pickup_health_offset: i32,
    pickup_armor_offset: i32,
    pickup_freeze_offset: i32,
    pickup_weapon_offset: [i32; NUM_WEAPONS as usize],
    pickup_ninja_offset: i32,
    pickup_weapon_armor_offset: [i32; 4],
    projectile_offset: [i32; NUM_WEAPONS as usize],
    particle_splat_offset: [i32; 3],
    pub(crate) door_head_offset: i32,
    pulley_head_offset: i32,
    freeze_head_offset: i32,

    /// `RenderProjectile`'s statics: `s_LastGameTickTime`, and the grenade
    /// rotation's `s_Time`/`s_LastLocalTime`.
    proj_last_game_tick_time: Option<f32>,
    grenade_time: f32,
    grenade_last_local_time: Option<f32>,
    /// `RenderPickup`'s `s_Time`/`s_LastLocalTime`.
    pickup_time: f32,
    pickup_last_local_time: Option<f32>,
}

impl Items {
    pub fn new() -> Self {
        Self::default()
    }

    fn tuning<'a>(ctx: &'a Ctx<'_>, zone: i32) -> &'a TuningParams {
        &ctx.gs.tuning_list[zone as usize]
    }

    fn local_player_in_game(ctx: &Ctx<'_>) -> bool {
        match &ctx.gs.snap.local_info {
            Some(info) => ctx.gs.clients[info.client_id as usize].team != TEAM_SPECTATORS,
            None => false,
        }
    }

    fn curvature_speed(t: &TuningParams, weapon: i32) -> (f32, f32) {
        if weapon == WEAPON_GRENADE {
            (t.grenade_curvature.get(), t.grenade_speed.get())
        } else if weapon == WEAPON_SHOTGUN {
            (t.shotgun_curvature.get(), t.shotgun_speed.get())
        } else if weapon == WEAPON_GUN {
            (t.gun_curvature.get(), t.gun_speed.get())
        } else {
            (0.0, 0.0)
        }
    }

    /// `RenderProjectile`.
    fn render_projectile(
        &mut self,
        ctx: &mut Ctx<'_>,
        current: &ProjectileData,
        item_id: i32,
        screen_rect: &ScreenRect,
    ) {
        let cur_weapon = current.type_.clamp(0, NUM_WEAPONS - 1);
        let dummy = ctx.dummy();

        // get positions
        let (curvature, speed) =
            Self::curvature_speed(Self::tuning(ctx, current.tune_zone), cur_weapon);

        let local_player_in_game = Self::local_player_in_game(ctx);

        let client = &*ctx.client;
        let last = *self
            .proj_last_game_tick_time
            .get_or_insert_with(|| client.game_tick_time(dummy));
        let mut last_game_tick_time = last;
        if !crate::gameclient::is_world_paused(ctx.gs)
            && !crate::gameclient::is_demo_playback_paused(ctx)
        {
            last_game_tick_time = ctx.client.game_tick_time(dummy);
            self.proj_last_game_tick_time = Some(last_game_tick_time);
        }

        let is_other =
            current.extra_info && current.owner >= 0 && is_other_team(ctx.gs, current.owner);

        let prediction_tick = ctx.client.get_prediction_tick();
        let env = PredictEnv::from_client(ctx.client);
        let tick_speed = ctx.client.game_tick_speed();

        let mut ct = if env.predict(ctx.gs)
            && env.anti_ping_grenade(ctx.gs)
            && local_player_in_game
            && !is_other
        {
            ((prediction_tick - 1 - current.start_tick) as f32
                + ctx.client.pred_intra_game_tick(dummy))
                / tick_speed as f32
        } else {
            (ctx.client.prev_game_tick(dummy) - current.start_tick) as f32 / tick_speed as f32
                + last_game_tick_time
        };
        if ct < 0.0 {
            if ct > -last_game_tick_time / 2.0 {
                // Fixup the timing which might be screwed during demo playback because
                // s_LastGameTickTime depends on the system timer, while the other part
                // is virtually constant (for projectiles fired on the current game tick).
                // Round up those to 0.0 to fix missing rendering of the projectile.
                ct = 0.0;
            } else {
                return; // projectile haven't been shot yet
            }
        }

        let pos = calc_pos(current.start_pos, current.start_vel, curvature, speed, ct);
        if !screen_rect.inside(gv(pos)) {
            return;
        }
        let prev_pos = calc_pos(
            current.start_pos,
            current.start_vel,
            curvature,
            speed,
            ct - 0.001,
        );

        let mut alpha = 1.0;
        if is_other {
            alpha = ctx.config().cl_show_others_alpha as f32 / 100.0;
        }

        let vel = pos - prev_pos;

        // add particle for this projectile
        // don't check for validity of the projectile for the current weapon here, so particle effects are rendered for mod compatibility
        if cur_weapon == WEAPON_GRENADE {
            let v = vel * -1.0;
            crate::with_slot!(ctx, effects, |e, cx| e.smoke_trail(cx, pos, v, alpha, 0.0));
            let local_time = ctx.local_time();
            let last_local = *self.grenade_last_local_time.get_or_insert(local_time);
            self.grenade_time +=
                (local_time - last_local) * crate::gameclient::get_animation_playback_speed(ctx);
            ctx.media
                .graphics
                .borrow_mut()
                .quads_set_rotation(self.grenade_time * PI * 2.0 * 2.0 + item_id as f32);
            self.grenade_last_local_time = Some(local_time);
        } else {
            crate::with_slot!(ctx, effects, |e, cx| e.bullet_trail(cx, pos, alpha, 0.0));
            let mut gfx = ctx.media.graphics.borrow_mut();
            if length(vel) > 0.00001 {
                gfx.quads_set_rotation(angle(vel));
            } else {
                gfx.quads_set_rotation(0.0);
            }
        }

        let tex = ctx.gs.game_skin.sprite_weapon_projectiles[cur_weapon as usize];
        if tex.is_valid() {
            let mut gfx = ctx.media.graphics.borrow_mut();
            gfx.texture_set(tex);
            gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
            gfx.render_quad_container_as_sprite(
                self.items_quad_container_index,
                self.projectile_offset[cur_weapon as usize],
                pos.x,
                pos.y,
                1.0,
                1.0,
            );
        }
    }

    /// `RenderPickup`.
    fn render_pickup(
        &mut self,
        ctx: &mut Ctx<'_>,
        prev: &NetObjPickup,
        current: &NetObjPickup,
        is_predicted: bool,
        flags: i32,
    ) {
        let cur_weapon = current.subtype.clamp(0, NUM_WEAPONS - 1);
        let quad_offset;
        let dummy = ctx.dummy();
        let intra_tick = if is_predicted {
            ctx.client.pred_intra_game_tick(dummy)
        } else {
            ctx.client.intra_game_tick(dummy)
        };
        let mut pos = mix(
            Vec2::new(prev.x as f32, prev.y as f32),
            Vec2::new(current.x as f32, current.y as f32),
            intra_tick,
        );
        let skin = &ctx.gs.game_skin;
        let texture;
        if current.type_ == POWERUP_HEALTH {
            quad_offset = self.pickup_health_offset;
            texture = skin.sprite_pickup_health;
        } else if current.type_ == POWERUP_FREEZE {
            quad_offset = self.pickup_freeze_offset;
            texture = skin.sprite_pickup_freeze;
        } else if current.type_ == POWERUP_ARMOR {
            quad_offset = self.pickup_armor_offset;
            texture = skin.sprite_pickup_armor;
        } else if current.type_ == POWERUP_WEAPON {
            quad_offset = self.pickup_weapon_offset[cur_weapon as usize];
            texture = skin.sprite_pickup_weapons[cur_weapon as usize];
        } else if current.type_ == POWERUP_NINJA {
            quad_offset = self.pickup_ninja_offset;
            texture = skin.sprite_pickup_ninja;
            let size = if flags & PICKUPFLAG_ROTATE != 0 {
                Vec2::new(18.0, 96.0)
            } else {
                Vec2::new(96.0, 18.0)
            };
            crate::with_slot!(ctx, effects, |e, cx| e.powerup_shine(cx, pos, size, 1.0));
        } else if current.type_ >= POWERUP_ARMOR_SHOTGUN && current.type_ <= POWERUP_ARMOR_LASER {
            let i = (current.type_ - POWERUP_ARMOR_SHOTGUN) as usize;
            quad_offset = self.pickup_weapon_armor_offset[i];
            texture = skin.sprite_pickup_weapon_armor[i];
        } else {
            return;
        }
        let mut gfx = ctx.media.graphics.borrow_mut();
        gfx.texture_set(texture);
        gfx.quads_set_rotation(0.0);
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);

        let mut scale = Vec2::new(1.0, 1.0);
        if flags & PICKUPFLAG_XFLIP != 0 {
            scale.x = -scale.x;
        }
        if flags & PICKUPFLAG_YFLIP != 0 {
            scale.y = -scale.y;
        }

        if flags & PICKUPFLAG_ROTATE != 0 {
            gfx.quads_set_rotation(90.0 * (PI / 180.0));
            std::mem::swap(&mut scale.x, &mut scale.y);
            if current.type_ == POWERUP_NINJA {
                if flags & PICKUPFLAG_XFLIP != 0 {
                    pos.y += 10.0;
                } else {
                    pos.y -= 10.0;
                }
            }
        } else if current.type_ == POWERUP_NINJA {
            if flags & PICKUPFLAG_XFLIP != 0 {
                pos.x += 10.0;
            } else {
                pos.x -= 10.0;
            }
        }

        let local_time = ctx.local_time();
        let last_local = *self.pickup_last_local_time.get_or_insert(local_time);
        let offset = pos.y / 32.0 + pos.x / 32.0;
        self.pickup_time +=
            (local_time - last_local) * crate::gameclient::get_animation_playback_speed(ctx);
        pos = pos + direction(self.pickup_time * 2.0 + offset) * 2.5;
        self.pickup_last_local_time = Some(local_time);

        gfx.render_quad_container_as_sprite(
            self.items_quad_container_index,
            quad_offset,
            pos.x,
            pos.y,
            scale.x,
            scale.y,
        );
        gfx.quads_set_rotation(0.0);
    }

    /// `RenderFlags`.
    fn render_flags(&self, ctx: &mut Ctx<'_>) {
        let snap = &ctx.gs.snap;
        for flag in 0..snap.flags.len() {
            self.render_flag(
                ctx,
                &snap.prev_flags[flag],
                &snap.flags[flag],
                snap.prev_game_data_obj.as_ref(),
                snap.game_data_obj.as_ref(),
            );
        }
    }

    /// `RenderFlag`.
    fn render_flag(
        &self,
        ctx: &Ctx<'_>,
        prev: &NetObjFlag,
        current: &NetObjFlag,
        prev_game_data: Option<&NetObjGameData>,
        cur_game_data: Option<&NetObjGameData>,
    ) {
        let mut pos = mix(
            Vec2::new(prev.x as f32, prev.y as f32),
            Vec2::new(current.x as f32, current.y as f32),
            ctx.client.intra_game_tick(ctx.dummy()),
        );
        if let Some(cur) = cur_game_data {
            let flag_carrier = if current.team == TEAM_RED {
                cur.flag_carrier_red
            } else {
                cur.flag_carrier_blue
            };
            // use the flagcarriers position if available
            if flag_carrier >= 0 && ctx.gs.snap.characters[flag_carrier as usize].active {
                pos = ctx.gs.clients[flag_carrier as usize].render_pos;
            }

            // make sure that the flag isn't interpolated between capture and return
            if let Some(p) = prev_game_data
                && ((current.team == TEAM_RED && p.flag_carrier_red != cur.flag_carrier_red)
                    || (current.team == TEAM_BLUE && p.flag_carrier_blue != cur.flag_carrier_blue))
            {
                pos = Vec2::new(current.x as f32, current.y as f32);
            }
        }

        let size = 42.0;
        let mut gfx = ctx.media.graphics.borrow_mut();
        let quad_offset = if current.team == TEAM_RED {
            gfx.texture_set(ctx.gs.game_skin.sprite_flag_red);
            self.red_flag_offset
        } else {
            gfx.texture_set(ctx.gs.game_skin.sprite_flag_blue);
            self.blue_flag_offset
        };
        gfx.quads_set_rotation(0.0);
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        gfx.render_quad_container_as_sprite(
            self.items_quad_container_index,
            quad_offset,
            pos.x,
            pos.y - size * 0.75,
            1.0,
            1.0,
        );
    }

    /// `RenderLaser(const CLaserData *, IsPredicted)`.
    fn render_laser_data(&self, ctx: &Ctx<'_>, current: &LaserData, is_predicted: bool) {
        let ty = current.type_.clamp(-1, NUM_LASERTYPES - 1);
        let cfg = ctx.config();
        let (color_out, color_in) = match ty {
            LASERTYPE_RIFLE => (
                cfg.cl_laser_rifle_outline_color,
                cfg.cl_laser_rifle_inner_color,
            ),
            LASERTYPE_SHOTGUN => (cfg.cl_laser_sg_outline_color, cfg.cl_laser_sg_inner_color),
            LASERTYPE_DOOR => (
                cfg.cl_laser_door_outline_color,
                cfg.cl_laser_door_inner_color,
            ),
            LASERTYPE_FREEZE => (
                cfg.cl_laser_freeze_outline_color,
                cfg.cl_laser_freeze_inner_color,
            ),
            LASERTYPE_DRAGGER => (
                cfg.cl_laser_dragger_outline_color,
                cfg.cl_laser_dragger_inner_color,
            ),
            LASERTYPE_GUN | LASERTYPE_PLASMA => {
                if current.subtype == LASERGUNTYPE_FREEZE
                    || current.subtype == LASERGUNTYPE_EXPFREEZE
                {
                    (
                        cfg.cl_laser_freeze_outline_color,
                        cfg.cl_laser_freeze_inner_color,
                    )
                } else {
                    (
                        cfg.cl_laser_rifle_outline_color,
                        cfg.cl_laser_rifle_inner_color,
                    )
                }
            }
            _ => (
                cfg.cl_laser_rifle_outline_color,
                cfg.cl_laser_rifle_inner_color,
            ),
        };

        let is_other =
            current.extra_info && current.owner >= 0 && is_other_team(ctx.gs, current.owner);
        let alpha = if is_other {
            cfg.cl_show_others_alpha as f32 / 100.0
        } else {
            1.0
        };

        let outer_color = hsl_alpha(color_out, alpha);
        let inner_color = hsl_alpha(color_in, alpha);

        let dummy = ctx.dummy();
        let ticks;
        let mut ticks_head = ctx.client.game_tick(dummy) as f32;
        if ty == LASERTYPE_DOOR {
            ticks = 1.0;
        } else if is_predicted {
            let prediction_tick = ctx.client.get_prediction_tick();
            ticks = (prediction_tick - current.start_tick) as f32
                + ctx.client.pred_intra_game_tick(dummy);
            ticks_head += ctx.client.pred_intra_game_tick(dummy);
        } else {
            ticks = (ctx.client.game_tick(dummy) - current.start_tick) as f32
                + ctx.client.intra_game_tick(dummy);
            ticks_head += ctx.client.intra_game_tick(dummy);
        }

        if ty == LASERTYPE_DRAGGER {
            ticks_head *= (((current.subtype >> 1) % 3) as f32 * 4.0) + 1.0;
            ticks_head *= if current.subtype & 1 != 0 { -1.0 } else { 1.0 };
        }
        self.render_laser(
            ctx,
            current.from,
            current.to,
            outer_color,
            inner_color,
            ticks,
            ticks_head,
            ty,
        );
    }

    /// `RenderLaser(From, Pos, OuterColor, InnerColor, TicksBody, TicksHead, Type)`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_laser(
        &self,
        ctx: &Ctx<'_>,
        from: Vec2,
        pos: Vec2,
        outer_color: ColorRgba,
        inner_color: ColorRgba,
        ticks_body: f32,
        ticks_head: f32,
        ty: i32,
    ) {
        let mut gfx = ctx.media.graphics.borrow_mut();
        self.render_laser_gfx(
            ctx,
            &mut gfx,
            from,
            pos,
            outer_color,
            inner_color,
            ticks_body,
            ticks_head,
            ty,
        );
    }

    /// `RenderLaser` with the graphics already borrowed (the menus' laser
    /// preview).
    #[allow(clippy::too_many_arguments)]
    pub fn render_laser_gfx(
        &self,
        ctx: &Ctx<'_>,
        gfx: &mut renet_graphics::Graphics,
        from: Vec2,
        pos: Vec2,
        outer_color: ColorRgba,
        inner_color: ColorRgba,
        mut ticks_body: f32,
        ticks_head: f32,
        ty: i32,
    ) {
        let len = distance(pos, from);
        if ty == LASERTYPE_RIFLE || ty == LASERTYPE_SHOTGUN {
            let col = &ctx.gs.collision;
            let is_shotgun = ty == LASERTYPE_SHOTGUN;
            let tune_zone = if ctx.client.state() == ClientState::Online
                && ctx.gs.game_world.world_config.use_tune_zones
            {
                col.is_tune(col.get_map_index(from))
            } else {
                0
            };
            let bounce_delay = Self::tuning(ctx, tune_zone).laser_bounce_delay.get();
            let tick_speed = ctx.client.game_tick_speed() as f32;
            let global_time = ctx.client.global_time();
            let splats = &ctx.gs.particles_skin.sprite_particle_splat;
            if renet_extented::render_custom_weapon_laser(
                gfx,
                from,
                pos,
                outer_color,
                inner_color,
                ticks_body,
                ticks_head,
                is_shotgun,
                bounce_delay,
                tick_speed,
                global_time,
                    splats,
                &ctx.gs.extented,
            ) {
                return;
            }
        }

        if len > 0.0 {
            if ty == LASERTYPE_DRAGGER {
                // rubber band effect
                let thickness = len.sqrt() / 5.0;
                ticks_body = clamp_f32(thickness, 1.0, 5.0);
            }
            let dir = normalize_pre_length(pos - from, len);

            let ms = ticks_body * 1000.0 / ctx.client.game_tick_speed() as f32;
            let mut a;
            if ty == LASERTYPE_RIFLE || ty == LASERTYPE_SHOTGUN {
                let col = &ctx.gs.collision;
                let tune_zone = if ctx.client.state() == ClientState::Online
                    && ctx.gs.game_world.world_config.use_tune_zones
                {
                    col.is_tune(col.get_map_index(from))
                } else {
                    0
                };
                a = ms / Self::tuning(ctx, tune_zone).laser_bounce_delay.get();
            } else {
                a = ms / TuningParams::default().laser_bounce_delay.get();
            }
            a = clamp_f32(a, 0.0, 1.0);
            let ia = 1.0 - a;

            gfx.texture_clear();
            gfx.quads_begin();

            // do outline
            gfx.set_color(outer_color);
            let mut out = Vec2::new(dir.y, -dir.x) * (7.0 * ia);
            let quad = |a: Vec2, b: Vec2, c: Vec2, d: Vec2| {
                FreeformItem::new(a.x, a.y, b.x, b.y, c.x, c.y, d.x, d.y)
            };
            gfx.quads_draw_freeform(&[quad(from - out, from + out, pos - out, pos + out)]);

            // do inner
            out = Vec2::new(dir.y, -dir.x) * (5.0 * ia);
            let extra_outline_pos = dir;
            let extra_outline_from = if ty == LASERTYPE_DOOR {
                Vec2::new(0.0, 0.0)
            } else {
                dir
            };
            gfx.set_color(inner_color); // center
            gfx.quads_draw_freeform(&[quad(
                from - out + extra_outline_from,
                from + out + extra_outline_from,
                pos - out - extra_outline_pos,
                pos + out - extra_outline_pos,
            )]);

            gfx.quads_end();
        }

        // render head
        if ty == LASERTYPE_DOOR {
            gfx.texture_clear();
            gfx.quads_set_rotation(0.0);
            gfx.set_color(outer_color);
            gfx.render_quad_container_ex(
                self.items_quad_container_index,
                self.door_head_offset,
                1,
                pos.x - 8.0,
                pos.y - 8.0,
                1.0,
                1.0,
            );
            gfx.set_color(inner_color);
            gfx.render_quad_container_ex(
                self.items_quad_container_index,
                self.door_head_offset,
                1,
                pos.x - 6.0,
                pos.y - 6.0,
                6.0 / 8.0,
                6.0 / 8.0,
            );
        } else if ty == LASERTYPE_DRAGGER {
            gfx.texture_set(ctx.gs.extras_skin.sprite_pulley);
            for inner in 0..2 {
                gfx.set_color(if inner != 0 { inner_color } else { outer_color });

                let mut size = if inner != 0 { 4.0 / 5.0 } else { 1.0 };

                // circle at laser end
                if len > 0.0 {
                    gfx.quads_set_rotation(0.0);
                    gfx.render_quad_container_as_sprite(
                        self.items_quad_container_index,
                        self.pulley_head_offset,
                        from.x,
                        from.y,
                        size,
                        size,
                    );
                }

                //rotating orbs
                size = if inner != 0 { 0.75 - 1.0 / 5.0 } else { 0.75 };
                for orb in 0..3 {
                    let offset = rotate(Vec2::new(10.0, 0.0), (orb * 120) as f32 + ticks_head);
                    gfx.quads_set_rotation(ticks_head + orb as f32 * PI * 2.0 / 3.0); // rotate the sprite as well, as it might be customized
                    gfx.render_quad_container_as_sprite(
                        self.items_quad_container_index,
                        self.pulley_head_offset,
                        from.x + offset.x,
                        from.y + offset.y,
                        size,
                        size,
                    );
                }
            }
        } else if ty == LASERTYPE_FREEZE {
            let pulsation = 6.0 / 5.0 + 1.0 / 10.0 * (ticks_head / 2.0).sin();
            let ang = angle(pos - from);
            gfx.texture_set(ctx.gs.extras_skin.sprite_hectagon);
            gfx.quads_set_rotation(ang);
            gfx.set_color(outer_color);
            gfx.render_quad_container_as_sprite(
                self.items_quad_container_index,
                self.freeze_head_offset,
                pos.x,
                pos.y,
                6.0 / 5.0 * pulsation,
                6.0 / 5.0 * pulsation,
            );
            gfx.texture_set(ctx.gs.extras_skin.sprite_particle_snowflake);
            // snowflakes are white
            gfx.set_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
            gfx.render_quad_container_as_sprite(
                self.items_quad_container_index,
                self.freeze_head_offset,
                pos.x,
                pos.y,
                pulsation,
                pulsation,
            );
        } else {
            let cur_particle = (ticks_head as i32 % 3) as usize;
            gfx.texture_set(ctx.gs.particles_skin.sprite_particle_splat[cur_particle]);
            gfx.quads_set_rotation(ticks_head as i32 as f32);
            gfx.set_color(outer_color);
            gfx.render_quad_container_as_sprite(
                self.items_quad_container_index,
                self.particle_splat_offset[cur_particle],
                pos.x,
                pos.y,
                1.0,
                1.0,
            );
            gfx.set_color(inner_color);
            gfx.render_quad_container_as_sprite(
                self.items_quad_container_index,
                self.particle_splat_offset[cur_particle],
                pos.x,
                pos.y,
                20.0 / 24.0,
                20.0 / 24.0,
            );
        }
    }

    /// `ReconstructSmokeTrail`.
    pub fn reconstruct_smoke_trail(
        &self,
        ctx: &mut Ctx<'_>,
        current: &ProjectileData,
        destroy_tick: i32,
    ) {
        let local_player_in_game = Self::local_player_in_game(ctx);
        let env = PredictEnv::from_client(ctx.client);
        if !env.anti_ping_gunfire(ctx.gs) || !local_player_in_game {
            return;
        }

        let prediction_tick = ctx.client.get_prediction_tick();
        if prediction_tick == current.start_tick {
            return;
        }

        // get positions
        let (curvature, speed) =
            Self::curvature_speed(Self::tuning(ctx, current.tune_zone), current.type_);

        let dummy = ctx.dummy();
        let tick_speed = ctx.client.game_tick_speed() as f32;
        let pt = ((prediction_tick - current.start_tick) as f32
            + ctx.client.pred_intra_game_tick(dummy))
            / tick_speed;
        if pt < 0.0 {
            return; // projectile haven't been shot yet
        }

        let gt = (ctx.client.prev_game_tick(dummy) - current.start_tick) as f32 / tick_speed
            + ctx.client.game_tick_time(dummy);

        let mut alpha = 1.0;
        if current.extra_info && current.owner >= 0 && is_other_team(ctx.gs, current.owner) {
            alpha = ctx.config().cl_show_others_alpha as f32 / 100.0;
        }

        let mut t_end = pt;
        if destroy_tick >= 0 {
            t_end = pt.min(
                ((destroy_tick - 1 - current.start_tick) as f32
                    + ctx.client.pred_intra_game_tick(dummy))
                    / tick_speed,
            );
        }

        let min_trail_span = 0.4
            * if current.type_ == WEAPON_GRENADE {
                0.5
            } else {
                0.25
            };
        let step = ctx
            .client
            .frame_time_average()
            .max(if current.type_ == WEAPON_GRENADE {
                0.02
            } else {
                0.01
            });
        let mut i = 1 + (gt / step) as i32;
        while i < (t_end / step) as i32 {
            let t = step * i as f32 + 0.4 * step * crate::rand::random_float_range(-0.5, 0.5);
            let pos = calc_pos(current.start_pos, current.start_vel, curvature, speed, t);
            let prev_pos = calc_pos(
                current.start_pos,
                current.start_vel,
                curvature,
                speed,
                t - 0.001,
            );
            let vel = pos - prev_pos;
            let mut time_passed = pt - t;
            if pt - min_trail_span > 0.01 {
                time_passed = time_passed.min(
                    (time_passed - min_trail_span) / (pt - min_trail_span) * (min_trail_span * 0.5)
                        + min_trail_span,
                );
            }
            // add particle for this projectile
            if current.type_ == WEAPON_GRENADE {
                let v = vel * -1.0;
                crate::with_slot!(ctx, effects, |e, cx| e.smoke_trail(
                    cx,
                    pos,
                    v,
                    alpha,
                    time_passed
                ));
            } else {
                crate::with_slot!(ctx, effects, |e, cx| e.bullet_trail(
                    cx,
                    pos,
                    alpha,
                    time_passed
                ));
            }
            i += 1;
        }
    }

    fn switcher_inactive(ctx: &Ctx<'_>, is_super: bool, number: i32, switcher_team: i32) -> bool {
        let switchers = &ctx.gs.game_world.core.switchers;
        !is_super
            && number > 0
            && number < switchers.len() as i32
            && !switchers[number as usize].status[switcher_team as usize]
    }
}

impl Component for Items {
    crate::component_any!();

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return;
        }
        let dummy = ctx.dummy();

        let is_super = is_local_char_super(ctx.gs);
        let game_tick = ctx.client.game_tick(dummy);
        let ticks = game_tick % ctx.client.game_tick_speed();
        let blinking_pickup = (ticks % 22) < 4;
        let blinking_gun = (ticks % 22) < 4;
        let blinking_dragger = (ticks % 22) < 4;
        let blinking_proj = (ticks % 20) < 2;
        let blinking_proj_ex = (ticks % 6) < 2;
        let blinking_light = (ticks % 6) < 2;
        let switcher_team = switch_state_team(ctx.gs, dummy);
        let dragger_start_tick = ((game_tick / 7) * 7).max(game_tick - 4);
        let gun_start_tick = (game_tick / 7) * 7;

        let env = PredictEnv::from_client(ctx.client);
        let use_predicted = env.predict(ctx.gs) && env.anti_ping_gunfire(ctx.gs);

        let mut screen_rect_laser = ctx.media.graphics.borrow().screen();
        let mut screen_rect_projectile = screen_rect_laser;
        let mut screen_rect_pickup = screen_rect_laser;

        let tile_size = 64.0;
        screen_rect_projectile.expand(tile_size, tile_size);
        screen_rect_laser.expand(tile_size / 2.0, tile_size / 2.0);
        screen_rect_pickup.expand(1.75 * tile_size, 0.75 * tile_size);

        let is_laser_inside = |l: &LaserData| -> bool {
            let (f, t) = (l.from, l.to);
            let r = &screen_rect_laser;
            !((f.x < r.top_left.x && t.x < r.top_left.x)
                || (f.x > r.bottom_right.x && t.x > r.bottom_right.x)
                || (f.y < r.top_left.y && t.y < r.top_left.y)
                || (f.y > r.bottom_right.y && t.y > r.bottom_right.y))
        };

        if use_predicted {
            let world = &ctx.gs.prev_predicted_world;
            let projectiles: Vec<(ProjectileData, i32)> = world
                .entities(ENTTYPE_PROJECTILE)
                .into_iter()
                .filter_map(|id| {
                    let e = world.entity(id);
                    let EntityKind::Projectile(p) = &e.kind else {
                        return None;
                    };
                    if Self::switcher_inactive(ctx, is_super, e.base.number, switcher_team)
                        && if p.explosive {
                            blinking_proj_ex
                        } else {
                            blinking_proj
                        }
                    {
                        return None;
                    }
                    Some((p.data(&e.base), e.base.id))
                })
                .collect();
            for (data, id) in projectiles {
                self.render_projectile(ctx, &data, id, &screen_rect_projectile);
            }

            let world = &ctx.gs.prev_predicted_world;
            let lasers: Vec<LaserData> = world
                .entities(ENTTYPE_LASER)
                .into_iter()
                .filter_map(|id| {
                    let e = world.entity(id);
                    let EntityKind::Laser(l) = &e.kind else {
                        return None;
                    };
                    if l.owner < 0 || !ctx.gs.clients[l.owner as usize].is_predicted_local {
                        return None;
                    }
                    let data = l.data(&e.base);
                    is_laser_inside(&data).then_some(data)
                })
                .collect();
            for data in lasers {
                self.render_laser_data(ctx, &data, true);
            }

            let world = &ctx.gs.prev_predicted_world;
            let pickups: Vec<(NetObjPickup, NetObjPickup, i32)> = world
                .entities(ENTTYPE_PICKUP)
                .into_iter()
                .filter_map(|id| {
                    let e = world.entity(id);
                    let EntityKind::Pickup(p) = &e.kind else {
                        return None;
                    };
                    if e.base.layer == LAYER_SWITCH
                        && Self::switcher_inactive(ctx, is_super, e.base.number, switcher_team)
                        && blinking_pickup
                    {
                        return None;
                    }
                    if !p.in_ddnet_tile() {
                        return None;
                    }
                    let prev_id = world.get_entity(e.base.id, ENTTYPE_PICKUP)?;
                    let pe = world.entity(prev_id);
                    let EntityKind::Pickup(pp) = &pe.kind else {
                        return None;
                    };
                    Some((pp.fill_info(&pe.base), p.fill_info(&e.base), p.flags))
                })
                .collect();
            for (prev, data, flags) in pickups {
                self.render_pickup(ctx, &prev, &data, true, flags);
            }
        }

        let entities: Vec<SnapEntity> = ctx.gs.snap_entities.clone();
        for ent in &entities {
            let Some(obj) = OwnedObj::read(ent.type_, &ent.data) else {
                continue;
            };
            let ent_ex = ent.data_ex.as_ref();

            match obj.net_obj() {
                NetObj::Projectile(p) => {
                    let data = extract_projectile_info(p, tune_zones(ctx), ent_ex);
                    let inactive =
                        Self::switcher_inactive(ctx, is_super, data.switch_number, switcher_team);
                    if inactive
                        && if data.explosive {
                            blinking_proj_ex
                        } else {
                            blinking_proj
                        }
                    {
                        continue;
                    }
                    if use_predicted && let Some(eid) = find_match(ctx, ent.id, &obj) {
                        let (owner, last_render_tick, type_, freeze, explosive, dir, destroy_tick) = {
                            let e = ctx.gs.game_world.entity(eid);
                            let EntityKind::Projectile(pr) = &e.kind else {
                                unreachable!()
                            };
                            (
                                pr.owner,
                                e.base.last_render_tick,
                                pr.type_,
                                pr.freeze,
                                pr.explosive,
                                pr.direction,
                                e.base.destroy_tick(),
                            )
                        };
                        let is_other = is_other_team(ctx.gs, owner);
                        if last_render_tick <= 0
                            && (type_ != WEAPON_SHOTGUN || (!freeze && !explosive)) // skip ddrace shotgun bullets
                            && (type_ == WEAPON_SHOTGUN || absolute(length(dir) - 1.0) < 0.02) // workaround to skip grenades on ball mod
                            && (owner < 0 || !ctx.gs.clients[owner as usize].is_predicted_local || is_other) // skip locally predicted projectiles
                            && ctx.client.snap_find_item(renet_client::SNAP_PREV, ent.type_, ent.id).is_none()
                        {
                            self.reconstruct_smoke_trail(ctx, &data, destroy_tick);
                        }
                        ctx.gs.game_world.entity_mut(eid).base.last_render_tick =
                            ctx.client.game_tick(dummy);
                        if !is_other {
                            continue;
                        }
                    }
                    self.render_projectile(ctx, &data, ent.id, &screen_rect_projectile);
                }
                NetObj::Pickup(p) => {
                    let data = extract_pickup_info(p, ent_ex);
                    if !screen_rect_pickup.inside(gv(data.pos)) {
                        continue;
                    }
                    let inactive =
                        Self::switcher_inactive(ctx, is_super, data.switch_number, switcher_team);
                    if inactive && blinking_pickup {
                        continue;
                    }
                    if use_predicted && let Some(eid) = find_match(ctx, ent.id, &obj) {
                        let e = ctx.gs.game_world.entity(eid);
                        if let EntityKind::Pickup(pk) = &e.kind
                            && pk.in_ddnet_tile()
                        {
                            continue;
                        }
                    }
                    if let Some(prev) =
                        ctx.client
                            .snap_find_item(renet_client::SNAP_PREV, ent.type_, ent.id)
                    {
                        let prev: NetObjPickup = read_obj(prev);
                        let cur: NetObjPickup = read_obj(&ent.data);
                        self.render_pickup(ctx, &prev, &cur, false, data.flags);
                    }
                }
                NetObj::Laser(l) => {
                    if use_predicted && let Some(eid) = find_match(ctx, ent.id, &obj) {
                        let e = ctx.gs.game_world.entity(eid);
                        if let EntityKind::Laser(la) = &e.kind
                            && la.owner >= 0
                            && ctx.gs.clients[la.owner as usize].is_predicted_local
                        {
                            continue;
                        }
                    }

                    let mut data = extract_laser_info(l, tune_zones(ctx), ent_ex);
                    if !is_laser_inside(&data) {
                        continue;
                    }
                    let inactive =
                        Self::switcher_inactive(ctx, is_super, data.switch_number, switcher_team);

                    let mut is_ent_blink = false;
                    let ent_start_tick;
                    if data.type_ == LASERTYPE_FREEZE {
                        is_ent_blink = blinking_light;
                        ent_start_tick = dragger_start_tick;
                    } else if data.type_ == LASERTYPE_GUN {
                        is_ent_blink = blinking_gun;
                        ent_start_tick = gun_start_tick;
                    } else if data.type_ == LASERTYPE_DRAGGER {
                        is_ent_blink = blinking_dragger;
                        ent_start_tick = dragger_start_tick;
                    } else if data.type_ == LASERTYPE_DOOR {
                        if data.predict && (inactive || is_super) {
                            data.from = data.to;
                        }
                        ent_start_tick = game_tick;
                    } else {
                        is_ent_blink = blinking_dragger;
                        ent_start_tick = game_tick;
                    }

                    if data.predict && inactive && is_ent_blink {
                        continue;
                    }

                    if data.start_tick <= 0 && ent_start_tick != -1 {
                        data.start_tick = ent_start_tick;
                    }

                    self.render_laser_data(ctx, &data, false);
                }
            }
        }

        self.render_flags(ctx);

        let show_world_3d = ctx.gs.extented.particles_3d != 0
            && (ctx.gs.extented.particles_3d_only_entities == 0
                || ctx.config().cl_overlay_entities != 0);
        if show_world_3d {
            let map_w = ctx.gs.collision.width() as f32 * 32.0;
            let map_h = ctx.gs.collision.height() as f32 * 32.0;
            let (center, zoom) = {
                let cam = ctx.comps.camera();
                (cam.center, cam.zoom)
            };
            let target_mode = ctx.gs.extented.particles_3d_target;
            let want_tee = target_mode == renet_extented::PARTICLE_3D_TARGET_TEE
                || target_mode == renet_extented::PARTICLE_3D_TARGET_BOTH;
            let want_cursor = ctx.gs.extented.particles_3d_cursor_physics != 0
                && (target_mode == renet_extented::PARTICLE_3D_TARGET_CURSOR
                    || target_mode == renet_extented::PARTICLE_3D_TARGET_BOTH);
            let tee_pos = if want_tee && ctx.gs.snap.local_character().is_some() {
                Some(ctx.gs.local_character_pos)
            } else {
                None
            };
            let dt = ctx.client.render_frame_time();
            let ext = ctx.gs.extented.clone();
            let aspect = ctx.media.graphics.borrow().screen_aspect();
            let cursor_pos = if want_cursor {
                in_game_cursor_world_pos(ctx, center, zoom, aspect)
            } else {
                None
            };
            let mut gfx = ctx.media.graphics.borrow_mut();
            let screen_r = gfx.screen();
            let screen_rect = renet_ui::UiRect::new(
                screen_r.top_left.x,
                screen_r.top_left.y,
                screen_r.bottom_right.x - screen_r.top_left.x,
                screen_r.bottom_right.y - screen_r.top_left.y,
            );
            let bounds = renet_ui::UiRect::new(0.0, 0.0, map_w, map_h);
            ctx.gs.particles_3d.world.update_and_render(
                &mut gfx,
                dt,
                bounds,
                screen_rect,
                center,
                tee_pos,
                cursor_pos,
                &ext,
            );
        } else {
            ctx.gs.particles_3d.world.reset();
        }

        let mut gfx = ctx.media.graphics.borrow_mut();
        gfx.quads_set_rotation(0.0);
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
    }

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        let mut gfx = ctx.media.graphics.borrow_mut();
        gfx.quads_set_rotation(0.0);
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);

        let idx = gfx.create_quad_container(false);
        self.items_quad_container_index = idx;

        gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
        self.red_flag_offset = gfx.quad_container_add_sprite_rect(idx, -21.0, -42.0, 42.0, 84.0);
        gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
        self.blue_flag_offset = gfx.quad_container_add_sprite_rect(idx, -21.0, -42.0, 42.0, 84.0);

        let add_scaled = |gfx: &mut Graphics, sprite: i32, size: f32| {
            let s = Graphics::sprite_scale(sprite);
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            gfx.quad_container_add_sprite_wh(idx, size * s.x, size * s.y)
        };
        self.pickup_health_offset = add_scaled(&mut gfx, SPRITE_PICKUP_HEALTH, 64.0);
        self.pickup_armor_offset = add_scaled(&mut gfx, SPRITE_PICKUP_ARMOR, 64.0);
        self.pickup_freeze_offset = add_scaled(&mut gfx, SPRITE_PICKUP_FREEZE, 64.0);

        for i in 0..NUM_WEAPONS as usize {
            let w = &DATA.weapons.id[i];
            let s = Graphics::sprite_scale_of(w.sprite_body);
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            self.pickup_weapon_offset[i] = gfx.quad_container_add_sprite_wh(
                idx,
                w.visual_size as f32 * s.x,
                w.visual_size as f32 * s.y,
            );
        }
        self.pickup_ninja_offset = add_scaled(&mut gfx, SPRITE_PICKUP_NINJA, 128.0);

        for i in 0..4 {
            self.pickup_weapon_armor_offset[i] =
                add_scaled(&mut gfx, SPRITE_PICKUP_ARMOR_SHOTGUN + i as i32, 64.0);
        }

        for o in self.projectile_offset.iter_mut() {
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            *o = gfx.quad_container_add_sprite(idx, 32.0);
        }

        for o in self.particle_splat_offset.iter_mut() {
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            *o = gfx.quad_container_add_sprite(idx, 24.0);
        }

        let s = Graphics::sprite_scale(SPRITE_PART_PULLEY);
        gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
        self.pulley_head_offset = gfx.quad_container_add_sprite(idx, 20.0 * s.x);

        let s = Graphics::sprite_scale(SPRITE_PART_HECTAGON);
        gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
        self.freeze_head_offset = gfx.quad_container_add_sprite(idx, 20.0 * s.x);

        self.door_head_offset =
            gfx.quad_container_add_quads(idx, &[QuadItem::new(0.0, 0.0, 16.0, 16.0)]);

        gfx.quad_container_upload(idx);
    }
}

/// The collision when the world uses tune zones (`pGameWorld->m_WorldConfig.m_UseTuneZones`).
fn tune_zones<'a>(ctx: &'a Ctx<'_>) -> Option<&'a renet_map::collision::Collision> {
    ctx.gs
        .game_world
        .world_config
        .use_tune_zones
        .then_some(&ctx.gs.collision)
}

/// `GameClient()->m_GameWorld.FindMatch(Id, Type, pData)`.
fn find_match(
    ctx: &mut Ctx<'_>,
    id: i32,
    obj: &OwnedObj,
) -> Option<renet_game::prediction::EntityId> {
    let gc = crate::prediction::game_config(ctx.client.config());
    let gs = &mut *ctx.gs;
    let wctx = WorldCtx {
        collision: &mut gs.collision,
        tuning: &gs.tuning_list[..],
        config: &gc,
    };
    gs.game_world.find_match(&wctx, id, obj.net_obj())
}

fn in_game_cursor_world_pos(
    ctx: &mut Ctx<'_>,
    center: Vec2,
    zoom: f32,
    aspect: f32,
) -> Option<Vec2> {
    if ctx.client.state() != ClientState::DemoPlayback && ctx.gs.snap.local_character_id.is_some()
    {
        let dummy = ctx.dummy();
        let target_pos = ctx.comps.controls().target_pos[dummy];
        return Some(center + (target_pos - center) * zoom);
    }
    if ctx.config().cl_spec_cursor == 0 || !ctx.gs.cursor_info.is_available() {
        return None;
    }
    let render_spec = (ctx.gs.snap.spec_info.active
        && ctx.gs.snap.spec_info.spectator_id != SPEC_FREEVIEW)
        || ctx.client.state() == ClientState::DemoPlayback;
    if !render_spec {
        return None;
    }
    let screen_1x = renet_graphics::screen::map_screen_to_world(
        center.x, center.y, 100.0, 100.0, 100.0, 0.0, 0.0, aspect, 1.0,
    );
    let half_size = center - Vec2::new(screen_1x.top_left.x, screen_1x.top_left.y);
    let world_target = Vec2::new(
        ctx.gs.cursor_info.world_target().x,
        ctx.gs.cursor_info.world_target().y,
    );
    let screen_pos = (world_target - center) / zoom;
    let clamp_factor = 1.0f32
        .max((screen_pos.x / half_size.x).abs())
        .max((screen_pos.y / half_size.y).abs());
    let unzoomed = screen_pos / clamp_factor + center;
    Some(center + (unzoomed - center) * zoom)
}
