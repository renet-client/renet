//! Port of `CEditor::RenderIngameEntities` (`editor.cpp`): the pickups,
//! flags and laser doors of the game, front and switch layers drawn the way
//! the game shows them (`ed_show_ingame_entities`).
//!
//! The original reaches into `CGameClient` for the game skin textures and
//! `m_Items.RenderLaser`; the game client hands those over as
//! [`IngameEntitiesAssets`] before every editor frame.

use renet_console::ColorHSLA;
use renet_graphics::screen::ScreenRect;
use renet_graphics::{ColorRgba, FreeformItem, Graphics, QuadItem, TextureHandle, Vec2};
use renet_map::mapitems::*;
use renet_map::math::direction;
use renet_protocol::data::{
    DATA, SPRITE_PICKUP_ARMOR_GRENADE, SPRITE_PICKUP_ARMOR_LASER, SPRITE_PICKUP_ARMOR_NINJA,
    SPRITE_PICKUP_ARMOR_SHOTGUN, SPRITE_PICKUP_FREEZE, SPRITE_PICKUP_GRENADE, SPRITE_PICKUP_HEALTH,
    SPRITE_PICKUP_LASER, SPRITE_PICKUP_NINJA, SPRITE_PICKUP_SHOTGUN,
};
use renet_protocol::game::{WEAPON_GRENADE, WEAPON_LASER, WEAPON_NINJA, WEAPON_SHOTGUN};

use crate::editor::Editor;
use crate::mapitems::layer::{LayerTiles, TilesSpecial};

/// The parts of `CGameClient` that `RenderIngameEntities` uses.
#[derive(Clone, Debug, Default)]
pub struct IngameEntitiesAssets {
    /// `m_GameSkin.m_SpriteFlagRed`.
    pub flag_red: TextureHandle,
    /// `m_GameSkin.m_SpriteFlagBlue`.
    pub flag_blue: TextureHandle,
    pub pickup_armor: TextureHandle,
    pub pickup_freeze: TextureHandle,
    pub pickup_health: TextureHandle,
    /// `m_GameSkin.m_aSpritePickupWeapons`.
    pub pickup_weapons: [TextureHandle; 6],
    pub pickup_armor_shotgun: TextureHandle,
    pub pickup_armor_grenade: TextureHandle,
    pub pickup_armor_ninja: TextureHandle,
    pub pickup_armor_laser: TextureHandle,
    /// `m_Items.m_ItemsQuadContainerIndex`.
    pub items_quad_container_index: i32,
    /// `m_Items.m_DoorHeadOffset`.
    pub door_head_offset: i32,
}

/// `gs_apModEntitiesNames`.
const MOD_ENTITIES_NAMES: [&str; 7] = [
    "ddnet",
    "ddrace",
    "race",
    "blockworlds",
    "fng",
    "vanilla",
    "f-ddrace",
];

fn hsl(col: u32) -> ColorRgba {
    let c = ColorHSLA::from_packed(col, false).to_rgba();
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

/// `CItems::RenderLaser(From, Pos, Outer, Inner, 0, 0, LASERTYPE_DOOR)`.
fn render_door_laser(
    gfx: &mut Graphics,
    assets: &IngameEntitiesAssets,
    from: Vec2,
    pos: Vec2,
    outer_color: ColorRgba,
    inner_color: ColorRgba,
) {
    let d = pos - from;
    let len = (d.x * d.x + d.y * d.y).sqrt();

    if len > 0.0 {
        let dir = Vec2::new(d.x / len, d.y / len);
        // TicksBody is 0, so the laser is at full width
        let ia = 1.0;

        gfx.texture_clear();
        gfx.quads_begin();

        let quad = |a: Vec2, b: Vec2, c: Vec2, d: Vec2| {
            FreeformItem::new(a.x, a.y, b.x, b.y, c.x, c.y, d.x, d.y)
        };

        // do outline
        gfx.set_color(outer_color);
        let mut out = Vec2::new(dir.y, -dir.x) * (7.0 * ia);
        gfx.quads_draw_freeform(&[quad(from - out, from + out, pos - out, pos + out)]);

        // do inner
        out = Vec2::new(dir.y, -dir.x) * (5.0 * ia);
        let extra_outline_pos = dir;
        let extra_outline_from = Vec2::new(0.0, 0.0);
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
    gfx.texture_clear();
    gfx.quads_set_rotation(0.0);
    gfx.set_color(outer_color);
    gfx.render_quad_container_ex(
        assets.items_quad_container_index,
        assets.door_head_offset,
        1,
        pos.x - 8.0,
        pos.y - 8.0,
        1.0,
        1.0,
    );
    gfx.set_color(inner_color);
    gfx.render_quad_container_ex(
        assets.items_quad_container_index,
        assets.door_head_offset,
        1,
        pos.x - 6.0,
        pos.y - 6.0,
        6.0 / 8.0,
        6.0 / 8.0,
    );
}

impl Editor {
    /// `RenderIngameEntities(Group, TilesLayer)`. `screen_rect` is
    /// `Group.Mapping()`.
    pub(crate) fn render_ingame_entities(
        &self,
        gfx: &mut Graphics,
        screen_rect: &ScreenRect,
        tiles_layer: &LayerTiles,
    ) {
        let Some(assets) = &self.ingame_entities_assets else {
            return;
        };
        const TILE_SIZE: f32 = 32.0;

        let ddnet_or_custom_entities = !MOD_ENTITIES_NAMES.iter().any(|name| {
            self.select_entities_image.eq_ignore_ascii_case(name)
                && !name.eq_ignore_ascii_case("ddnet")
        });

        let switch_tiles = match &tiles_layer.special {
            TilesSpecial::Switch(s) if tiles_layer.has_switch => Some(&s.switch_tiles),
            _ => None,
        };
        let is_switch = tiles_layer.has_switch;
        let w = tiles_layer.width;
        let h = tiles_layer.height;
        let get_tile = |x: i32, y: i32| -> (u8, u8) {
            let i = (y * w + x) as usize;
            match switch_tiles {
                Some(t) => (t[i].type_.wrapping_sub(ENTITY_OFFSET as u8), t[i].flags),
                None => {
                    let t = tiles_layer.tiles[i];
                    (t.index.wrapping_sub(ENTITY_OFFSET as u8), t.flags)
                }
            }
        };
        let get_index_checked = |x: i32, y: i32| -> u8 {
            if x < 0 || y < 0 || x >= w || y >= h {
                return 0;
            }
            get_tile(x, y).0
        };

        const DOOR_OFFSETS: [(i32, i32); 8] = [
            (1, 0),
            (1, 1),
            (0, 1),
            (-1, 1),
            (-1, 0),
            (-1, -1),
            (0, -1),
            (1, -1),
        ];
        let door_outer_color = hsl(self.config().cl_laser_door_outline_color);
        let door_inner_color = hsl(self.config().cl_laser_door_inner_color);

        const EXTRA_BORDER: i32 = 9; // doors extend beyond the tile on which they are placed
        let start_x = 0.max((screen_rect.top_left.x / TILE_SIZE).floor() as i32 - EXTRA_BORDER);
        let end_x = w.min((screen_rect.bottom_right.x / TILE_SIZE).ceil() as i32 + EXTRA_BORDER);
        let start_y = 0.max((screen_rect.top_left.y / TILE_SIZE).floor() as i32 - EXTRA_BORDER);
        let end_y = h.min((screen_rect.bottom_right.y / TILE_SIZE).ceil() as i32 + EXTRA_BORDER);
        for y in start_y..end_y {
            for x in start_x..end_x {
                let (index, flags) = get_tile(x, y);
                let index = index as i32;
                let flags = flags as i32;

                if index == ENTITY_DOOR {
                    for (ox, oy) in DOOR_OFFSETS {
                        let index_door_length = get_index_checked(x + ox, y + oy) as i32;
                        if (ENTITY_LASER_SHORT..=ENTITY_LASER_LONG).contains(&index_door_length) {
                            let length = ((index_door_length - ENTITY_LASER_SHORT + 1) * 3) as f32;
                            let pos = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                            let (dx, dy) = (ox as f32, oy as f32);
                            let l = (dx * dx + dy * dy).sqrt();
                            let to = pos + Vec2::new(dx / l, dy / l) * length;
                            render_door_laser(
                                gfx,
                                assets,
                                to * TILE_SIZE,
                                pos * TILE_SIZE,
                                door_outer_color,
                                door_inner_color,
                            );
                        }
                    }
                } else if (!is_switch
                    && (ENTITY_FLAGSTAND_RED..=ENTITY_FLAGSTAND_BLUE).contains(&index))
                    || (ENTITY_ARMOR_1..=ENTITY_WEAPON_LASER).contains(&index)
                    || (ddnet_or_custom_entities
                        && (ENTITY_ARMOR_SHOTGUN..=ENTITY_ARMOR_LASER).contains(&index))
                {
                    let mut pos = Vec2::new(x as f32, y as f32) * TILE_SIZE;
                    let mut scale;
                    let visual_size;
                    let weapon_visual_size = |w: i32| DATA.weapons.id[w as usize].visual_size;

                    match index {
                        ENTITY_FLAGSTAND_RED => {
                            gfx.texture_set(assets.flag_red);
                            scale = Vec2::new(42.0, 84.0);
                            visual_size = 1;
                            pos.y -= (scale.y / 2.0) * 0.75;
                        }
                        ENTITY_FLAGSTAND_BLUE => {
                            gfx.texture_set(assets.flag_blue);
                            scale = Vec2::new(42.0, 84.0);
                            visual_size = 1;
                            pos.y -= (scale.y / 2.0) * 0.75;
                        }
                        ENTITY_ARMOR_1 => {
                            gfx.texture_set(assets.pickup_armor);
                            scale = Graphics::sprite_scale(SPRITE_PICKUP_HEALTH);
                            visual_size = 64;
                        }
                        ENTITY_HEALTH_1 => {
                            if ddnet_or_custom_entities {
                                gfx.texture_set(assets.pickup_freeze);
                                scale = Graphics::sprite_scale(SPRITE_PICKUP_FREEZE);
                            } else {
                                gfx.texture_set(assets.pickup_health);
                                scale = Graphics::sprite_scale(SPRITE_PICKUP_HEALTH);
                            }
                            visual_size = 64;
                        }
                        ENTITY_WEAPON_SHOTGUN => {
                            gfx.texture_set(assets.pickup_weapons[WEAPON_SHOTGUN as usize]);
                            scale = Graphics::sprite_scale(SPRITE_PICKUP_SHOTGUN);
                            visual_size = weapon_visual_size(WEAPON_SHOTGUN);
                        }
                        ENTITY_WEAPON_GRENADE => {
                            gfx.texture_set(assets.pickup_weapons[WEAPON_GRENADE as usize]);
                            scale = Graphics::sprite_scale(SPRITE_PICKUP_GRENADE);
                            visual_size = weapon_visual_size(WEAPON_GRENADE);
                        }
                        ENTITY_POWERUP_NINJA => {
                            gfx.texture_set(assets.pickup_weapons[WEAPON_NINJA as usize]);
                            scale = Graphics::sprite_scale(SPRITE_PICKUP_NINJA);
                            visual_size = 128;
                        }
                        ENTITY_WEAPON_LASER => {
                            gfx.texture_set(assets.pickup_weapons[WEAPON_LASER as usize]);
                            scale = Graphics::sprite_scale(SPRITE_PICKUP_LASER);
                            visual_size = weapon_visual_size(WEAPON_LASER);
                        }
                        ENTITY_ARMOR_SHOTGUN => {
                            gfx.texture_set(assets.pickup_armor_shotgun);
                            scale = Graphics::sprite_scale(SPRITE_PICKUP_ARMOR_SHOTGUN);
                            visual_size = 64;
                        }
                        ENTITY_ARMOR_GRENADE => {
                            gfx.texture_set(assets.pickup_armor_grenade);
                            scale = Graphics::sprite_scale(SPRITE_PICKUP_ARMOR_GRENADE);
                            visual_size = 64;
                        }
                        ENTITY_ARMOR_NINJA => {
                            gfx.texture_set(assets.pickup_armor_ninja);
                            scale = Graphics::sprite_scale(SPRITE_PICKUP_ARMOR_NINJA);
                            visual_size = 64;
                        }
                        ENTITY_ARMOR_LASER => {
                            gfx.texture_set(assets.pickup_armor_laser);
                            scale = Graphics::sprite_scale(SPRITE_PICKUP_ARMOR_LASER);
                            visual_size = 64;
                        }
                        _ => panic!("Unhandled ingame entities index: {index}"),
                    }

                    gfx.quads_begin();

                    if index != ENTITY_FLAGSTAND_RED && index != ENTITY_FLAGSTAND_BLUE {
                        if flags & TILEFLAG_XFLIP != 0 {
                            scale.x = -scale.x;
                        }

                        if flags & TILEFLAG_YFLIP != 0 {
                            scale.y = -scale.y;
                        }

                        if flags & TILEFLAG_ROTATE != 0 {
                            gfx.quads_set_rotation(90.0 * (std::f32::consts::PI / 180.0));

                            if index == ENTITY_POWERUP_NINJA {
                                pos.y += if flags & TILEFLAG_XFLIP != 0 {
                                    10.0
                                } else {
                                    -10.0
                                };
                            }
                        } else if index == ENTITY_POWERUP_NINJA {
                            pos.x += if flags & TILEFLAG_XFLIP != 0 {
                                10.0
                            } else {
                                -10.0
                            };
                        }
                    }

                    scale = scale * visual_size as f32;
                    pos = pos - (scale - Vec2::new(TILE_SIZE, TILE_SIZE)) * 0.5;
                    let dir = direction(self.global_time() * 2.0 + x as f32 + y as f32);
                    pos = pos + Vec2::new(dir.x, dir.y) * 2.5;

                    gfx.quads_draw_tl(&[QuadItem::new(pos.x, pos.y, scale.x, scale.y)]);
                    gfx.quads_end();
                }
            }
        }
    }
}
