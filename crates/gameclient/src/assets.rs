//! `assets.cpp`: the skinnable content images (`cl_asset_game`,
//! `cl_asset_emoticons`, `cl_asset_particles`, `cl_asset_hud`,
//! `cl_asset_extras`), cut into one texture per sprite.
//!
//! `LoadAssetFromPath` resolves `assets/<dir>/<name>.png` (or the directory
//! variant, or the default image) and also loads the default image as the
//! fallback for sprites that are fully transparent in the custom asset.
//! Each `Load*Skin` unloads the previous textures, retries with the
//! directory variant and then `default` when the image cannot be loaded,
//! and only cuts the sprites when the image passes the divisibility and
//! RGBA checks.

use renet_engine::storage::TYPE_ALL;
use renet_graphics::{Graphics, TextureHandle};
use renet_image::ImageInfo;
use renet_protocol::data::*;

/// The path `LoadAssetFromPath(pPath, AsDir, AssetId, pDirectory)` loads.
pub fn asset_path(path: &str, as_dir: bool, asset_id: i32, directory: &str) -> String {
    let filename = DATA.images[asset_id as usize].filename;
    if path == "default" {
        filename.to_owned()
    } else if as_dir {
        format!("assets/{directory}/{path}/{filename}")
    } else {
        format!("assets/{directory}/{path}.png")
    }
}

/// `CGameClient::CImageAsset`.
struct ImageAsset {
    path: String,
    is_default: bool,
    image: Option<ImageInfo>,
    fallback: Option<ImageInfo>,
}

/// `CGameClient::LoadAssetFromPath`.
fn load_asset_from_path(
    g: &mut Graphics,
    path: &str,
    as_dir: bool,
    asset_id: i32,
    directory: &str,
) -> ImageAsset {
    let is_default = path == "default";
    let p = asset_path(path, as_dir, asset_id, directory);
    let image = g.load_png(&p, TYPE_ALL);
    ImageAsset {
        path: p,
        is_default,
        image,
        fallback: None,
    }
}

/// The checks shared by every `Load*Skin`: returns the image to cut when it
/// may be cut (`CheckImageDivisibility` with resizing, then
/// `IsImageFormatRgba`, in that order and short-circuiting like `&&`).
fn checked_image<'a>(
    g: &mut Graphics,
    asset: &'a mut ImageAsset,
    grid_sprite: i32,
) -> Option<&'a ImageInfo> {
    let set = DATA.sprites[grid_sprite as usize].set;
    let img = asset.image.as_mut()?;
    if !g.check_image_divisibility(&asset.path, img, set.gridx, set.gridy, true) {
        return None;
    }
    if !g.is_image_format_rgba(&asset.path, img) {
        return None;
    }
    Some(img)
}

fn sprite(
    g: &mut Graphics,
    img: &ImageInfo,
    fallback: Option<&ImageInfo>,
    id: i32,
) -> TextureHandle {
    g.load_sprite_texture(img, fallback, &DATA.sprites[id as usize])
}

/// `CGameClient::CGameSkin`.
#[derive(Clone, Debug, Default)]
pub struct GameSkin {
    pub loaded: bool,
    pub sprite_health_full: TextureHandle,
    pub sprite_health_empty: TextureHandle,
    pub sprite_armor_full: TextureHandle,
    pub sprite_armor_empty: TextureHandle,

    pub sprite_weapon_hammer_cursor: TextureHandle,
    pub sprite_weapon_gun_cursor: TextureHandle,
    pub sprite_weapon_shotgun_cursor: TextureHandle,
    pub sprite_weapon_grenade_cursor: TextureHandle,
    pub sprite_weapon_ninja_cursor: TextureHandle,
    pub sprite_weapon_laser_cursor: TextureHandle,
    pub sprite_weapon_cursors: [TextureHandle; 6],

    pub sprite_hook_chain: TextureHandle,
    pub sprite_hook_head: TextureHandle,
    pub sprite_weapon_hammer: TextureHandle,
    pub sprite_weapon_gun: TextureHandle,
    pub sprite_weapon_shotgun: TextureHandle,
    pub sprite_weapon_grenade: TextureHandle,
    pub sprite_weapon_ninja: TextureHandle,
    pub sprite_weapon_laser: TextureHandle,
    pub sprite_weapons: [TextureHandle; 6],

    pub sprite_particles: [TextureHandle; 9],
    pub sprite_stars: [TextureHandle; 3],

    pub sprite_weapon_gun_projectile: TextureHandle,
    pub sprite_weapon_shotgun_projectile: TextureHandle,
    pub sprite_weapon_grenade_projectile: TextureHandle,
    pub sprite_weapon_hammer_projectile: TextureHandle,
    pub sprite_weapon_ninja_projectile: TextureHandle,
    pub sprite_weapon_laser_projectile: TextureHandle,
    pub sprite_weapon_projectiles: [TextureHandle; 6],

    pub sprite_weapon_gun_muzzles: [TextureHandle; 3],
    pub sprite_weapon_shotgun_muzzles: [TextureHandle; 3],
    pub sprite_weapon_ninja_muzzles: [TextureHandle; 3],
    pub sprite_weapons_muzzles: [[TextureHandle; 3]; 6],

    pub sprite_pickup_health: TextureHandle,
    pub sprite_pickup_freeze: TextureHandle,
    pub sprite_pickup_armor: TextureHandle,
    pub sprite_pickup_armor_shotgun: TextureHandle,
    pub sprite_pickup_armor_grenade: TextureHandle,
    pub sprite_pickup_armor_ninja: TextureHandle,
    pub sprite_pickup_armor_laser: TextureHandle,
    pub sprite_pickup_grenade: TextureHandle,
    pub sprite_pickup_shotgun: TextureHandle,
    pub sprite_pickup_laser: TextureHandle,
    pub sprite_pickup_ninja: TextureHandle,
    pub sprite_pickup_gun: TextureHandle,
    pub sprite_pickup_hammer: TextureHandle,
    pub sprite_pickup_weapons: [TextureHandle; 6],
    pub sprite_pickup_weapon_armor: [TextureHandle; 4],

    pub sprite_flag_blue: TextureHandle,
    pub sprite_flag_red: TextureHandle,

    pub sprite_ninja_bar_full_left: TextureHandle,
    pub sprite_ninja_bar_full: TextureHandle,
    pub sprite_ninja_bar_empty: TextureHandle,
    pub sprite_ninja_bar_empty_right: TextureHandle,
}

impl GameSkin {
    /// `IsSixup`: the 0.7 ninja bar sprites are present.
    pub fn is_sixup(&self) -> bool {
        self.sprite_ninja_bar_full_left.is_valid()
    }
}

/// `CGameClient::CParticlesSkin`.
#[derive(Clone, Debug, Default)]
pub struct ParticlesSkin {
    pub loaded: bool,
    pub sprite_particle_slice: TextureHandle,
    pub sprite_particle_ball: TextureHandle,
    pub sprite_particle_splat: [TextureHandle; 3],
    pub sprite_particle_smoke: TextureHandle,
    pub sprite_particle_shell: TextureHandle,
    pub sprite_particle_expl: TextureHandle,
    pub sprite_particle_air_jump: TextureHandle,
    pub sprite_particle_hit: TextureHandle,
    pub sprite_particles: [TextureHandle; 10],
}

/// `CGameClient::CEmoticonsSkin`.
#[derive(Clone, Debug, Default)]
pub struct EmoticonsSkin {
    pub loaded: bool,
    pub sprite_emoticons: [TextureHandle; 16],
}

/// `CGameClient::CHudSkin`.
#[derive(Clone, Debug, Default)]
pub struct HudSkin {
    pub loaded: bool,
    pub sprite_hud_airjump: TextureHandle,
    pub sprite_hud_airjump_empty: TextureHandle,
    pub sprite_hud_solo: TextureHandle,
    pub sprite_hud_collision_disabled: TextureHandle,
    pub sprite_hud_endless_jump: TextureHandle,
    pub sprite_hud_endless_hook: TextureHandle,
    pub sprite_hud_jetpack: TextureHandle,
    pub sprite_hud_freeze_bar_full_left: TextureHandle,
    pub sprite_hud_freeze_bar_full: TextureHandle,
    pub sprite_hud_freeze_bar_empty: TextureHandle,
    pub sprite_hud_freeze_bar_empty_right: TextureHandle,
    pub sprite_hud_ninja_bar_full_left: TextureHandle,
    pub sprite_hud_ninja_bar_full: TextureHandle,
    pub sprite_hud_ninja_bar_empty: TextureHandle,
    pub sprite_hud_ninja_bar_empty_right: TextureHandle,
    pub sprite_hud_hook_hit_disabled: TextureHandle,
    pub sprite_hud_hammer_hit_disabled: TextureHandle,
    pub sprite_hud_shotgun_hit_disabled: TextureHandle,
    pub sprite_hud_grenade_hit_disabled: TextureHandle,
    pub sprite_hud_laser_hit_disabled: TextureHandle,
    pub sprite_hud_gun_hit_disabled: TextureHandle,
    pub sprite_hud_deep_frozen: TextureHandle,
    pub sprite_hud_live_frozen: TextureHandle,
    pub sprite_hud_teleport_grenade: TextureHandle,
    pub sprite_hud_teleport_gun: TextureHandle,
    pub sprite_hud_teleport_laser: TextureHandle,
    pub sprite_hud_practice_mode: TextureHandle,
    pub sprite_hud_lock_mode: TextureHandle,
    pub sprite_hud_team0_mode: TextureHandle,
    pub sprite_hud_dummy_hammer: TextureHandle,
    pub sprite_hud_dummy_copy: TextureHandle,
}

/// `CGameClient::CExtrasSkin`.
#[derive(Clone, Debug, Default)]
pub struct ExtrasSkin {
    pub loaded: bool,
    pub sprite_particle_snowflake: TextureHandle,
    pub sprite_particle_sparkle: TextureHandle,
    pub sprite_pulley: TextureHandle,
    pub sprite_hectagon: TextureHandle,
    pub sprite_particles: [TextureHandle; 4],
}

/// `CGameClient::LoadGameSkin`.
pub fn load_game_skin(g: &mut Graphics, skin: &mut GameSkin, path: &str, as_dir: bool) {
    if skin.loaded {
        let s = &mut *skin;
        for t in [
            &mut s.sprite_health_full,
            &mut s.sprite_health_empty,
            &mut s.sprite_armor_full,
            &mut s.sprite_armor_empty,
            &mut s.sprite_weapon_hammer_cursor,
            &mut s.sprite_weapon_gun_cursor,
            &mut s.sprite_weapon_shotgun_cursor,
            &mut s.sprite_weapon_grenade_cursor,
            &mut s.sprite_weapon_ninja_cursor,
            &mut s.sprite_weapon_laser_cursor,
        ] {
            g.unload_texture(t);
        }
        s.sprite_weapon_cursors = Default::default();
        for t in [
            &mut s.sprite_hook_chain,
            &mut s.sprite_hook_head,
            &mut s.sprite_weapon_hammer,
            &mut s.sprite_weapon_gun,
            &mut s.sprite_weapon_shotgun,
            &mut s.sprite_weapon_grenade,
            &mut s.sprite_weapon_ninja,
            &mut s.sprite_weapon_laser,
        ] {
            g.unload_texture(t);
        }
        s.sprite_weapons = Default::default();
        for t in s.sprite_particles.iter_mut() {
            g.unload_texture(t);
        }
        for t in s.sprite_stars.iter_mut() {
            g.unload_texture(t);
        }
        for t in [
            &mut s.sprite_weapon_gun_projectile,
            &mut s.sprite_weapon_shotgun_projectile,
            &mut s.sprite_weapon_grenade_projectile,
            &mut s.sprite_weapon_hammer_projectile,
            &mut s.sprite_weapon_ninja_projectile,
            &mut s.sprite_weapon_laser_projectile,
        ] {
            g.unload_texture(t);
        }
        s.sprite_weapon_projectiles = Default::default();
        for i in 0..3 {
            g.unload_texture(&mut s.sprite_weapon_gun_muzzles[i]);
            g.unload_texture(&mut s.sprite_weapon_shotgun_muzzles[i]);
            g.unload_texture(&mut s.sprite_weapon_ninja_muzzles[i]);
        }
        s.sprite_weapons_muzzles = Default::default();
        for t in [
            &mut s.sprite_pickup_health,
            &mut s.sprite_pickup_freeze,
            &mut s.sprite_pickup_armor,
            &mut s.sprite_pickup_armor_shotgun,
            &mut s.sprite_pickup_armor_grenade,
            &mut s.sprite_pickup_armor_laser,
            &mut s.sprite_pickup_armor_ninja,
            &mut s.sprite_pickup_grenade,
            &mut s.sprite_pickup_shotgun,
            &mut s.sprite_pickup_laser,
            &mut s.sprite_pickup_ninja,
            &mut s.sprite_pickup_gun,
            &mut s.sprite_pickup_hammer,
        ] {
            g.unload_texture(t);
        }
        s.sprite_pickup_weapons = Default::default();
        s.sprite_pickup_weapon_armor = Default::default();
        g.unload_texture(&mut s.sprite_flag_blue);
        g.unload_texture(&mut s.sprite_flag_red);
        if s.is_sixup() {
            g.unload_texture(&mut s.sprite_ninja_bar_full_left);
            g.unload_texture(&mut s.sprite_ninja_bar_full);
            g.unload_texture(&mut s.sprite_ninja_bar_empty);
            g.unload_texture(&mut s.sprite_ninja_bar_empty_right);
        }
        s.loaded = false;
    }

    let mut asset = load_asset_from_path(g, path, as_dir, IMAGE_GAME, "game");
    if asset.image.is_none() && !asset.is_default {
        if as_dir {
            load_game_skin(g, skin, "default", false);
        } else {
            load_game_skin(g, skin, path, true);
        }
        return;
    }
    let fallback = asset.fallback.take();
    let fb = fallback.as_ref();
    let Some(img) = checked_image(g, &mut asset, SPRITE_HEALTH_FULL) else {
        return;
    };
    let s = skin;
    s.sprite_health_full = sprite(g, img, fb, SPRITE_HEALTH_FULL);
    s.sprite_health_empty = sprite(g, img, fb, SPRITE_HEALTH_EMPTY);
    s.sprite_armor_full = sprite(g, img, fb, SPRITE_ARMOR_FULL);
    s.sprite_armor_empty = sprite(g, img, fb, SPRITE_ARMOR_EMPTY);

    s.sprite_weapon_hammer_cursor = sprite(g, img, fb, SPRITE_WEAPON_HAMMER_CURSOR);
    s.sprite_weapon_gun_cursor = sprite(g, img, fb, SPRITE_WEAPON_GUN_CURSOR);
    s.sprite_weapon_shotgun_cursor = sprite(g, img, fb, SPRITE_WEAPON_SHOTGUN_CURSOR);
    s.sprite_weapon_grenade_cursor = sprite(g, img, fb, SPRITE_WEAPON_GRENADE_CURSOR);
    s.sprite_weapon_ninja_cursor = sprite(g, img, fb, SPRITE_WEAPON_NINJA_CURSOR);
    s.sprite_weapon_laser_cursor = sprite(g, img, fb, SPRITE_WEAPON_LASER_CURSOR);
    s.sprite_weapon_cursors = [
        s.sprite_weapon_hammer_cursor,
        s.sprite_weapon_gun_cursor,
        s.sprite_weapon_shotgun_cursor,
        s.sprite_weapon_grenade_cursor,
        s.sprite_weapon_laser_cursor,
        s.sprite_weapon_ninja_cursor,
    ];

    // weapons and hook
    s.sprite_hook_chain = sprite(g, img, fb, SPRITE_HOOK_CHAIN);
    s.sprite_hook_head = sprite(g, img, fb, SPRITE_HOOK_HEAD);
    s.sprite_weapon_hammer = sprite(g, img, fb, SPRITE_WEAPON_HAMMER_BODY);
    s.sprite_weapon_gun = sprite(g, img, fb, SPRITE_WEAPON_GUN_BODY);
    s.sprite_weapon_shotgun = sprite(g, img, fb, SPRITE_WEAPON_SHOTGUN_BODY);
    s.sprite_weapon_grenade = sprite(g, img, fb, SPRITE_WEAPON_GRENADE_BODY);
    s.sprite_weapon_ninja = sprite(g, img, fb, SPRITE_WEAPON_NINJA_BODY);
    s.sprite_weapon_laser = sprite(g, img, fb, SPRITE_WEAPON_LASER_BODY);
    s.sprite_weapons = [
        s.sprite_weapon_hammer,
        s.sprite_weapon_gun,
        s.sprite_weapon_shotgun,
        s.sprite_weapon_grenade,
        s.sprite_weapon_laser,
        s.sprite_weapon_ninja,
    ];

    // particles
    for i in 0..9 {
        s.sprite_particles[i] = sprite(g, img, fb, SPRITE_PART1 + i as i32);
    }
    // stars
    for i in 0..3 {
        s.sprite_stars[i] = sprite(g, img, fb, SPRITE_STAR1 + i as i32);
    }

    // projectiles
    s.sprite_weapon_gun_projectile = sprite(g, img, fb, SPRITE_WEAPON_GUN_PROJ);
    s.sprite_weapon_shotgun_projectile = sprite(g, img, fb, SPRITE_WEAPON_SHOTGUN_PROJ);
    s.sprite_weapon_grenade_projectile = sprite(g, img, fb, SPRITE_WEAPON_GRENADE_PROJ);
    // these weapons have no projectiles
    s.sprite_weapon_hammer_projectile = TextureHandle::default();
    s.sprite_weapon_ninja_projectile = TextureHandle::default();
    s.sprite_weapon_laser_projectile = sprite(g, img, fb, SPRITE_WEAPON_LASER_PROJ);
    s.sprite_weapon_projectiles = [
        s.sprite_weapon_hammer_projectile,
        s.sprite_weapon_gun_projectile,
        s.sprite_weapon_shotgun_projectile,
        s.sprite_weapon_grenade_projectile,
        s.sprite_weapon_laser_projectile,
        s.sprite_weapon_ninja_projectile,
    ];

    // muzzles
    for i in 0..3 {
        s.sprite_weapon_gun_muzzles[i] = sprite(g, img, fb, SPRITE_WEAPON_GUN_MUZZLE1 + i as i32);
        s.sprite_weapon_shotgun_muzzles[i] =
            sprite(g, img, fb, SPRITE_WEAPON_SHOTGUN_MUZZLE1 + i as i32);
        s.sprite_weapon_ninja_muzzles[i] =
            sprite(g, img, fb, SPRITE_WEAPON_NINJA_MUZZLE1 + i as i32);
        s.sprite_weapons_muzzles[1][i] = s.sprite_weapon_gun_muzzles[i];
        s.sprite_weapons_muzzles[2][i] = s.sprite_weapon_shotgun_muzzles[i];
        s.sprite_weapons_muzzles[5][i] = s.sprite_weapon_ninja_muzzles[i];
    }

    // pickups
    s.sprite_pickup_health = sprite(g, img, fb, SPRITE_PICKUP_HEALTH);
    s.sprite_pickup_freeze = sprite(g, img, fb, SPRITE_PICKUP_FREEZE);
    s.sprite_pickup_armor = sprite(g, img, fb, SPRITE_PICKUP_ARMOR);
    s.sprite_pickup_hammer = sprite(g, img, fb, SPRITE_PICKUP_HAMMER);
    s.sprite_pickup_gun = sprite(g, img, fb, SPRITE_PICKUP_GUN);
    s.sprite_pickup_shotgun = sprite(g, img, fb, SPRITE_PICKUP_SHOTGUN);
    s.sprite_pickup_grenade = sprite(g, img, fb, SPRITE_PICKUP_GRENADE);
    s.sprite_pickup_laser = sprite(g, img, fb, SPRITE_PICKUP_LASER);
    s.sprite_pickup_ninja = sprite(g, img, fb, SPRITE_PICKUP_NINJA);
    s.sprite_pickup_armor_shotgun = sprite(g, img, fb, SPRITE_PICKUP_ARMOR_SHOTGUN);
    s.sprite_pickup_armor_grenade = sprite(g, img, fb, SPRITE_PICKUP_ARMOR_GRENADE);
    s.sprite_pickup_armor_ninja = sprite(g, img, fb, SPRITE_PICKUP_ARMOR_NINJA);
    s.sprite_pickup_armor_laser = sprite(g, img, fb, SPRITE_PICKUP_ARMOR_LASER);
    s.sprite_pickup_weapons = [
        s.sprite_pickup_hammer,
        s.sprite_pickup_gun,
        s.sprite_pickup_shotgun,
        s.sprite_pickup_grenade,
        s.sprite_pickup_laser,
        s.sprite_pickup_ninja,
    ];
    s.sprite_pickup_weapon_armor = [
        s.sprite_pickup_armor_shotgun,
        s.sprite_pickup_armor_grenade,
        s.sprite_pickup_armor_ninja,
        s.sprite_pickup_armor_laser,
    ];

    // flags
    s.sprite_flag_blue = sprite(g, img, fb, SPRITE_FLAG_BLUE);
    s.sprite_flag_red = sprite(g, img, fb, SPRITE_FLAG_RED);

    // ninja bar (0.7)
    {
        use renet_protocol::data7 as d7;
        let sp7 = |id: i32| &d7::DATA.sprites[id as usize];
        if !g.is_sprite_texture_fully_transparent(img, sp7(d7::SPRITE_NINJA_BAR_FULL_LEFT))
            || !g.is_sprite_texture_fully_transparent(img, sp7(d7::SPRITE_NINJA_BAR_FULL))
            || !g.is_sprite_texture_fully_transparent(img, sp7(d7::SPRITE_NINJA_BAR_EMPTY))
            || !g.is_sprite_texture_fully_transparent(img, sp7(d7::SPRITE_NINJA_BAR_EMPTY_RIGHT))
        {
            s.sprite_ninja_bar_full_left =
                g.load_sprite_texture(img, fb, sp7(d7::SPRITE_NINJA_BAR_FULL_LEFT));
            s.sprite_ninja_bar_full =
                g.load_sprite_texture(img, fb, sp7(d7::SPRITE_NINJA_BAR_FULL));
            s.sprite_ninja_bar_empty =
                g.load_sprite_texture(img, fb, sp7(d7::SPRITE_NINJA_BAR_EMPTY));
            s.sprite_ninja_bar_empty_right =
                g.load_sprite_texture(img, fb, sp7(d7::SPRITE_NINJA_BAR_EMPTY_RIGHT));
        }
    }

    s.loaded = true;
}

/// `CGameClient::LoadEmoticonsSkin`.
pub fn load_emoticons_skin(g: &mut Graphics, skin: &mut EmoticonsSkin, path: &str, as_dir: bool) {
    if skin.loaded {
        for t in skin.sprite_emoticons.iter_mut() {
            g.unload_texture(t);
        }
        skin.loaded = false;
    }
    let mut asset = load_asset_from_path(g, path, as_dir, IMAGE_EMOTICONS, "emoticons");
    if asset.image.is_none() && !asset.is_default {
        if as_dir {
            load_emoticons_skin(g, skin, "default", false);
        } else {
            load_emoticons_skin(g, skin, path, true);
        }
        return;
    }
    let fallback = asset.fallback.take();
    let fb = fallback.as_ref();
    let Some(img) = checked_image(g, &mut asset, SPRITE_OOP) else {
        return;
    };
    for i in 0..16 {
        skin.sprite_emoticons[i] = sprite(g, img, fb, SPRITE_OOP + i as i32);
    }
    skin.loaded = true;
}

/// `CGameClient::LoadParticlesSkin`.
pub fn load_particles_skin(g: &mut Graphics, skin: &mut ParticlesSkin, path: &str, as_dir: bool) {
    if skin.loaded {
        let s = &mut *skin;
        g.unload_texture(&mut s.sprite_particle_slice);
        g.unload_texture(&mut s.sprite_particle_ball);
        for t in s.sprite_particle_splat.iter_mut() {
            g.unload_texture(t);
        }
        g.unload_texture(&mut s.sprite_particle_smoke);
        g.unload_texture(&mut s.sprite_particle_shell);
        g.unload_texture(&mut s.sprite_particle_expl);
        g.unload_texture(&mut s.sprite_particle_air_jump);
        g.unload_texture(&mut s.sprite_particle_hit);
        s.sprite_particles = Default::default();
        s.loaded = false;
    }
    let mut asset = load_asset_from_path(g, path, as_dir, IMAGE_PARTICLES, "particles");
    if asset.image.is_none() && !asset.is_default {
        if as_dir {
            load_particles_skin(g, skin, "default", false);
        } else {
            load_particles_skin(g, skin, path, true);
        }
        return;
    }
    let fallback = asset.fallback.take();
    let fb = fallback.as_ref();
    let Some(img) = checked_image(g, &mut asset, SPRITE_PART_SLICE) else {
        return;
    };
    let s = skin;
    s.sprite_particle_slice = sprite(g, img, fb, SPRITE_PART_SLICE);
    s.sprite_particle_ball = sprite(g, img, fb, SPRITE_PART_BALL);
    for i in 0..3 {
        s.sprite_particle_splat[i] = sprite(g, img, fb, SPRITE_PART_SPLAT01 + i as i32);
    }
    s.sprite_particle_smoke = sprite(g, img, fb, SPRITE_PART_SMOKE);
    s.sprite_particle_shell = sprite(g, img, fb, SPRITE_PART_SHELL);
    s.sprite_particle_expl = sprite(g, img, fb, SPRITE_PART_EXPL01);
    s.sprite_particle_air_jump = sprite(g, img, fb, SPRITE_PART_AIRJUMP);
    s.sprite_particle_hit = sprite(g, img, fb, SPRITE_PART_HIT01);
    s.sprite_particles = [
        s.sprite_particle_slice,
        s.sprite_particle_ball,
        s.sprite_particle_splat[0],
        s.sprite_particle_splat[1],
        s.sprite_particle_splat[2],
        s.sprite_particle_smoke,
        s.sprite_particle_shell,
        s.sprite_particle_expl,
        s.sprite_particle_air_jump,
        s.sprite_particle_hit,
    ];
    s.loaded = true;
}

/// `CGameClient::LoadHudSkin`.
pub fn load_hud_skin(g: &mut Graphics, skin: &mut HudSkin, path: &str, as_dir: bool) {
    if skin.loaded {
        for t in hud_fields(skin) {
            g.unload_texture(t);
        }
        skin.loaded = false;
    }
    let mut asset = load_asset_from_path(g, path, as_dir, IMAGE_HUD, "hud");
    if asset.image.is_none() && !asset.is_default {
        if as_dir {
            load_hud_skin(g, skin, "default", false);
        } else {
            load_hud_skin(g, skin, path, true);
        }
        return;
    }
    let fallback = asset.fallback.take();
    let fb = fallback.as_ref();
    let Some(img) = checked_image(g, &mut asset, SPRITE_HUD_AIRJUMP) else {
        return;
    };
    // same order as the original
    const IDS: [i32; 31] = [
        SPRITE_HUD_AIRJUMP,
        SPRITE_HUD_AIRJUMP_EMPTY,
        SPRITE_HUD_SOLO,
        SPRITE_HUD_COLLISION_DISABLED,
        SPRITE_HUD_ENDLESS_JUMP,
        SPRITE_HUD_ENDLESS_HOOK,
        SPRITE_HUD_JETPACK,
        SPRITE_HUD_FREEZE_BAR_FULL_LEFT,
        SPRITE_HUD_FREEZE_BAR_FULL,
        SPRITE_HUD_FREEZE_BAR_EMPTY,
        SPRITE_HUD_FREEZE_BAR_EMPTY_RIGHT,
        SPRITE_HUD_NINJA_BAR_FULL_LEFT,
        SPRITE_HUD_NINJA_BAR_FULL,
        SPRITE_HUD_NINJA_BAR_EMPTY,
        SPRITE_HUD_NINJA_BAR_EMPTY_RIGHT,
        SPRITE_HUD_HOOK_HIT_DISABLED,
        SPRITE_HUD_HAMMER_HIT_DISABLED,
        SPRITE_HUD_SHOTGUN_HIT_DISABLED,
        SPRITE_HUD_GRENADE_HIT_DISABLED,
        SPRITE_HUD_LASER_HIT_DISABLED,
        SPRITE_HUD_GUN_HIT_DISABLED,
        SPRITE_HUD_DEEP_FROZEN,
        SPRITE_HUD_LIVE_FROZEN,
        SPRITE_HUD_TELEPORT_GRENADE,
        SPRITE_HUD_TELEPORT_GUN,
        SPRITE_HUD_TELEPORT_LASER,
        SPRITE_HUD_PRACTICE_MODE,
        SPRITE_HUD_LOCK_MODE,
        SPRITE_HUD_TEAM0_MODE,
        SPRITE_HUD_DUMMY_HAMMER,
        SPRITE_HUD_DUMMY_COPY,
    ];
    let handles: Vec<TextureHandle> = IDS.iter().map(|&id| sprite(g, img, fb, id)).collect();
    for (t, h) in hud_fields(skin).into_iter().zip(handles) {
        *t = h;
    }
    skin.loaded = true;
}

/// The HUD textures in the order the original loads and unloads them.
fn hud_fields(s: &mut HudSkin) -> [&mut TextureHandle; 31] {
    [
        &mut s.sprite_hud_airjump,
        &mut s.sprite_hud_airjump_empty,
        &mut s.sprite_hud_solo,
        &mut s.sprite_hud_collision_disabled,
        &mut s.sprite_hud_endless_jump,
        &mut s.sprite_hud_endless_hook,
        &mut s.sprite_hud_jetpack,
        &mut s.sprite_hud_freeze_bar_full_left,
        &mut s.sprite_hud_freeze_bar_full,
        &mut s.sprite_hud_freeze_bar_empty,
        &mut s.sprite_hud_freeze_bar_empty_right,
        &mut s.sprite_hud_ninja_bar_full_left,
        &mut s.sprite_hud_ninja_bar_full,
        &mut s.sprite_hud_ninja_bar_empty,
        &mut s.sprite_hud_ninja_bar_empty_right,
        &mut s.sprite_hud_hook_hit_disabled,
        &mut s.sprite_hud_hammer_hit_disabled,
        &mut s.sprite_hud_shotgun_hit_disabled,
        &mut s.sprite_hud_grenade_hit_disabled,
        &mut s.sprite_hud_laser_hit_disabled,
        &mut s.sprite_hud_gun_hit_disabled,
        &mut s.sprite_hud_deep_frozen,
        &mut s.sprite_hud_live_frozen,
        &mut s.sprite_hud_teleport_grenade,
        &mut s.sprite_hud_teleport_gun,
        &mut s.sprite_hud_teleport_laser,
        &mut s.sprite_hud_practice_mode,
        &mut s.sprite_hud_lock_mode,
        &mut s.sprite_hud_team0_mode,
        &mut s.sprite_hud_dummy_hammer,
        &mut s.sprite_hud_dummy_copy,
    ]
}

/// `CGameClient::LoadExtrasSkin`.
pub fn load_extras_skin(g: &mut Graphics, skin: &mut ExtrasSkin, path: &str, as_dir: bool) {
    if skin.loaded {
        g.unload_texture(&mut skin.sprite_particle_snowflake);
        g.unload_texture(&mut skin.sprite_particle_sparkle);
        g.unload_texture(&mut skin.sprite_pulley);
        g.unload_texture(&mut skin.sprite_hectagon);
        skin.sprite_particles = Default::default();
        skin.loaded = false;
    }
    let mut asset = load_asset_from_path(g, path, as_dir, IMAGE_EXTRAS, "extras");
    if asset.image.is_none() && !asset.is_default {
        if as_dir {
            load_extras_skin(g, skin, "default", false);
        } else {
            load_extras_skin(g, skin, path, true);
        }
        return;
    }
    let fallback = asset.fallback.take();
    let fb = fallback.as_ref();
    let Some(img) = checked_image(g, &mut asset, SPRITE_PART_SNOWFLAKE) else {
        return;
    };
    skin.sprite_particle_snowflake = sprite(g, img, fb, SPRITE_PART_SNOWFLAKE);
    skin.sprite_particle_sparkle = sprite(g, img, fb, SPRITE_PART_SPARKLE);
    skin.sprite_pulley = sprite(g, img, fb, SPRITE_PART_PULLEY);
    skin.sprite_hectagon = sprite(g, img, fb, SPRITE_PART_HECTAGON);
    skin.sprite_particles = [
        skin.sprite_particle_snowflake,
        skin.sprite_particle_sparkle,
        skin.sprite_pulley,
        skin.sprite_hectagon,
    ];
    skin.loaded = true;
}

/// Loads a single-image asset (such as cursor or arrow) from
/// `assets/<directory>/<path>.png` or `assets/<directory>/<path>/<default_filename>`,
/// falling back to `default_filename` when the custom texture cannot be loaded.
pub fn load_single_image_asset(
    g: &mut Graphics,
    current: &mut TextureHandle,
    path: &str,
    directory: &str,
    default_filename: &str,
) {
    g.unload_texture(current);
    let tex = if path.is_empty() || path.eq_ignore_ascii_case("default") {
        g.load_texture(default_filename, TYPE_ALL, 0)
    } else {
        let mut t = g.load_texture(&format!("assets/{directory}/{path}.png"), TYPE_ALL, 0);
        if t.is_null_texture() {
            t = g.load_texture(
                &format!("assets/{directory}/{path}/{default_filename}"),
                TYPE_ALL,
                0,
            );
        }
        if t.is_null_texture() {
            t = g.load_texture(default_filename, TYPE_ALL, 0);
        }
        t
    };
    *current = tex;
}

/// Loads the UI cursor texture (`IMAGE_CURSOR`) from `assets/cursors/`.
pub fn load_cursor_texture(g: &mut Graphics, current: &mut TextureHandle, path: &str) {
    load_single_image_asset(
        g,
        current,
        path,
        "cursors",
        DATA.images[IMAGE_CURSOR as usize].filename,
    );
}

/// Loads the nameplate direction arrow texture (`IMAGE_ARROW`) from `assets/arrows/`.
pub fn load_arrow_texture(g: &mut Graphics, current: &mut TextureHandle, path: &str) {
    load_single_image_asset(
        g,
        current,
        path,
        "arrows",
        DATA.images[IMAGE_ARROW as usize].filename,
    );
}

#[cfg(test)]
mod tests {
    use renet_graphics::{GfxConfig, Graphics};
    use renet_image::{ImageFormat, ImageInfo};
    use renet_protocol::data::SPRITE_PART_SNOWFLAKE;

    use super::{load_asset_from_path, sprite};
    use crate::headless::NullBackend;

    #[test]
    fn transparent_sprite_in_custom_asset_does_not_fallback_to_default() {
        let mut g = Graphics::new(GfxConfig::default(), Box::new(NullBackend), None);
        assert_eq!(g.init(), 0);
        // 8x8 grid, 16x16 RGBA image with all pixels transparent (alpha = 0).
        let img = ImageInfo::new(16, 16, ImageFormat::Rgba);
        let h = sprite(&mut g, &img, None, SPRITE_PART_SNOWFLAKE);
        assert!(h.is_valid());
        assert!(!h.is_null_texture());
        assert!(g.is_sprite_texture_fully_transparent(
            &img,
            &renet_protocol::data::DATA.sprites[SPRITE_PART_SNOWFLAKE as usize]
        ));
        let asset = load_asset_from_path(&mut g, "nonexistent_custom_asset", false, 0, "extras");
        assert!(asset.fallback.is_none());
    }
}
