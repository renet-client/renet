//! The skin glue of `CGameClient` and `CClientData`: `UpdateSkinInfo`,
//! `UpdateRenderInfo`, `ToSkinDescriptor`, `RefreshSkin(s)`, the managed
//! tee render infos and the 0.7 hat/bot decoration sprites.

use std::cell::RefCell;
use std::rc::Rc;

use renet_graphics::ColorRgba;
use renet_render::render_tools::{SkinDescriptor, TeeRenderInfo};

use crate::component::Ctx;
use crate::components::skins7::{
    HAT_NUM, HAT_OFFSET_SIDE, SKINPART_BODY, SKINPART_DECORATION, SKINPART_MARKING, Skins7,
};
use crate::gameclient::is_team_play;
use crate::state::*;

const TEAM_RED: i32 = 0;
const TEAM_BLUE: i32 = 1;
/// `protocol7::PLAYERFLAG_BOT`.
const PLAYERFLAG_BOT7: i32 = renet_protocol::game7::PLAYERFLAG_BOT;

fn hsla_rgba(packed: i32) -> ColorRgba {
    let c = renet_console::ColorHSLA::from_packed(packed as u32, false).to_rgba();
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

fn rgb_hex(v: u32) -> ColorRgba {
    // ColorRGBA(unsigned col): 0xRRGGBB, alpha 1
    let c = renet_console::ColorRGBA::from_packed(v, false);
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

/// `CClientData::ToSkinDescriptor()`.
pub fn to_skin_descriptor(gs: &GameState, client_id: usize) -> SkinDescriptor {
    let mut d = SkinDescriptor::new();
    let c = &gs.clients[client_id];
    let translated = &gs.translation_context.clients[client_id];
    if c.active && !translated.active {
        d.flags |= SkinDescriptor::FLAG_SIX;
        d.skin_name = c.skin_name.clone();
    } else if translated.active {
        d.flags |= SkinDescriptor::FLAG_SEVEN;
        let xmas = crate::util::time_season() == crate::util::TimeSeason::Xmas;
        for dummy in 0..NUM_DUMMIES {
            for part in 0..NUM_SKINPARTS {
                d.sixup[dummy].skin_part_names[part] = c.sixup[dummy].skin_part_names[part].clone();
            }
            d.sixup[dummy].xmas_hat = xmas;
            d.sixup[dummy].bot_decoration = translated.player_flags7 & PLAYERFLAG_BOT7 != 0;
        }
    }
    d
}

/// `CClientData::UpdateRenderInfo()`: the rendered tee from the skin info,
/// with team colours forced in team play.
pub fn update_render_info(gs: &mut GameState, client_id: usize) {
    let Some(skin) = gs.clients[client_id].skin_info.clone() else {
        return;
    };
    let team_play = is_team_play(gs);
    let c = &mut gs.clients[client_id];
    c.render_info = skin.borrow().tee_render_info;

    // force team colors
    if team_play {
        c.render_info.custom_colored_skin = true;
        for sixup in &mut c.render_info.sixup {
            sixup.use_custom_colors = [true; NUM_SKINPARTS];
        }
        if c.team >= TEAM_RED && c.team <= TEAM_BLUE {
            const TEAM_COLORS: [i32; 2] = [65461, 10223541];
            let col = hsla_rgba(TEAM_COLORS[c.team as usize]);
            c.render_info.color_body = col;
            c.render_info.color_feet = col;
            // 0.7
            let team_colors_sixup = [
                ColorRgba::new(0.753, 0.318, 0.318, 1.0),
                ColorRgba::new(0.318, 0.471, 0.753, 1.0),
            ];
            let marking_colors_sixup = [
                ColorRgba::new(0.824, 0.345, 0.345, 1.0),
                ColorRgba::new(0.345, 0.514, 0.824, 1.0),
            ];
            for sixup in &mut c.render_info.sixup {
                let marking_alpha = sixup.colors[SKINPART_MARKING].a;
                for color in &mut sixup.colors {
                    *color = team_colors_sixup[c.team as usize];
                }
                if marking_alpha > 0.1 {
                    sixup.colors[SKINPART_MARKING] = marking_colors_sixup[c.team as usize];
                }
            }
        } else {
            let col = hsla_rgba(12829350);
            c.render_info.color_body = col;
            c.render_info.color_feet = col;
            for sixup in &mut c.render_info.sixup {
                for color in &mut sixup.colors {
                    *color = col;
                }
            }
        }
    }
}

/// Runs the refresh callback of a managed tee render info.
fn run_refresh(gs: &mut GameState, info: &SharedTeeRenderInfo) {
    let target = info.borrow().refresh;
    match target {
        Some(RefreshTarget::Client(i)) => update_render_info(gs, i),
        None => {}
    }
}

/// `RefreshSkin(pManagedTeeRenderInfo)`.
pub fn refresh_skin(ctx: &mut Ctx<'_>, info: &SharedTeeRenderInfo) {
    let desc = info.borrow().skin_descriptor.clone();
    if desc.flags & SkinDescriptor::FLAG_SIX != 0 {
        // during the UI pass (the ghost page loading a ghost) the graphics
        // are lent out: refresh once the pass is over
        if ctx.media.graphics.try_borrow_mut().is_err() {
            let info = info.clone();
            ctx.cmds.push_ctx(move |ctx| refresh_skin(ctx, &info));
            return;
        }
        let skin = {
            let mut gfx = ctx.media.graphics.borrow_mut();
            let cfg = ctx.client.config().clone();
            ctx.comps.skins().find_load(&mut gfx, &cfg, &desc.skin_name)
        };
        info.borrow_mut().tee_render_info.apply(&skin);
    }
    if desc.flags & SkinDescriptor::FLAG_SEVEN != 0 {
        let skins7 = ctx.comps.skins7();
        let mut i = info.borrow_mut();
        for dummy in 0..NUM_DUMMIES {
            for part in 0..crate::state::NUM_SKINPARTS {
                skins7
                    .find_skin_part_ref(part, &desc.sixup[dummy].skin_part_names[part], true)
                    .apply_to(&mut i.tee_render_info.sixup[dummy]);

                i.tee_render_info.sixup[dummy].hat_texture = if desc.sixup[dummy].xmas_hat {
                    skins7.xmas_hat_texture()
                } else {
                    Default::default()
                };

                i.tee_render_info.sixup[dummy].bot_texture = if desc.sixup[dummy].bot_decoration {
                    skins7.bot_decoration_texture()
                } else {
                    Default::default()
                };
            }
        }
    }
    if desc.flags != 0 && info.borrow().refresh.is_some() {
        run_refresh(ctx.gs, info);
    }
}

/// `RefreshSkins(SkinDescriptorFlags)`.
pub fn refresh_skins(ctx: &mut Ctx<'_>, flags: u32) {
    assert!(flags != 0, "SkinDescriptorFlags invalid");
    let skin_start_load_time = std::time::Instant::now();
    let mut progress = |ctx: &mut Ctx<'_>| {
        // if skin refreshing takes to long, swap to a loading screen
        if skin_start_load_time.elapsed() > std::time::Duration::from_millis(500) {
            let c = crate::localization::localize("Loading skin files");
            crate::with_slot!(ctx, menus, |m, cx| m.render_loading(cx, &c, "", 0));
        }
    };
    if flags & SkinDescriptor::FLAG_SIX != 0 {
        let mut s = ctx.comps.skins.take().expect("skins busy");
        s.refresh(ctx, &mut progress);
        ctx.comps.skins = Some(s);
    }
    if flags & SkinDescriptor::FLAG_SEVEN != 0 {
        let mut s = ctx.comps.skins7.take().expect("skins7 busy");
        s.refresh(ctx, &mut progress);
        ctx.comps.skins7 = Some(s);
    }
    let infos = ctx.gs.managed_tee_render_infos.clone();
    for info in infos {
        if info.borrow().skin_descriptor.flags & flags == 0 {
            continue;
        }
        refresh_skin(ctx, &info);
    }
}

/// `CreateManagedTeeRenderInfo(TeeRenderInfo, SkinDescriptor)`.
pub fn create_managed_tee_render_info(
    ctx: &mut Ctx<'_>,
    tee: TeeRenderInfo,
    desc: SkinDescriptor,
    refresh: Option<RefreshTarget>,
) -> SharedTeeRenderInfo {
    let info = Rc::new(RefCell::new(ManagedTeeRenderInfo {
        tee_render_info: tee,
        skin_descriptor: desc,
        refresh: None,
    }));
    refresh_skin(ctx, &info);
    info.borrow_mut().refresh = refresh;
    ctx.gs.managed_tee_render_infos.push(info.clone());
    info
}

/// `UpdateManagedTeeRenderInfos()`: drops the infos nobody else holds.
pub fn update_managed_tee_render_infos(gs: &mut GameState) {
    gs.managed_tee_render_infos
        .retain(|i| Rc::strong_count(i) > 1);
}

/// `CClientData::UpdateSkin7HatSprite(Dummy)`.
fn update_skin7_hat_sprite(gs: &mut GameState, client_id: usize, dummy: usize) {
    let c = &gs.clients[client_id];
    let Some(skin) = c.skin_info.clone() else {
        return;
    };
    let mut s = skin.borrow_mut();
    let info = &mut s.tee_render_info.sixup[dummy];
    if info.hat_texture.is_valid() {
        let data = &c.sixup[dummy];
        if data.skin_part_names[SKINPART_BODY] != "standard"
            || data.skin_part_names[SKINPART_DECORATION] == "twinbopp"
        {
            info.hat_sprite_index = HAT_OFFSET_SIDE + c.client_id % HAT_NUM;
        } else {
            info.hat_sprite_index = c.client_id % HAT_NUM;
        }
    }
}

/// `CClientData::UpdateSkin7BotDecoration(Dummy)`.
fn update_skin7_bot_decoration(gs: &mut GameState, client_id: usize, dummy: usize) {
    const BOT_COLORS: [u32; 12] = [
        0xff0000, 0xff6600, 0x4d9f45, 0xd59e29, 0x9fd3a9, 0xbdd85e, 0xc07f94, 0xc3a267, 0xf8a83b,
        0xcce2bf, 0xe6b498, 0x74c7a3,
    ];
    let Some(skin) = gs.clients[client_id].skin_info.clone() else {
        return;
    };
    let bot = gs.translation_context.clients[client_id].player_flags7 & PLAYERFLAG_BOT7 != 0;
    let mut s = skin.borrow_mut();
    let info = &mut s.tee_render_info.sixup[dummy];
    if bot {
        if info.bot_color.a == 0.0 {
            // bot color has not been set; pick a random color once
            info.bot_color = rgb_hex(BOT_COLORS[(crate::rand::rand() as usize) % BOT_COLORS.len()]);
        }
    } else {
        info.bot_color = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
    }
}

/// `CClientData::UpdateSkinInfo()`.
pub fn update_skin_info(ctx: &mut Ctx<'_>, client_id: usize) {
    let desc = to_skin_descriptor(ctx.gs, client_id);
    if desc.flags == 0 {
        return;
    }

    let apply_skin_properties = |gs: &mut GameState| {
        let Some(skin) = gs.clients[client_id].skin_info.clone() else {
            return;
        };
        if desc.flags & SkinDescriptor::FLAG_SIX != 0 {
            let c = &gs.clients[client_id];
            skin.borrow_mut().tee_render_info.apply_colors(
                c.use_custom_color != 0,
                c.color_body,
                c.color_feet,
            );
        }
        if desc.flags & SkinDescriptor::FLAG_SEVEN != 0 {
            for dummy in 0..NUM_DUMMIES {
                {
                    let data = gs.clients[client_id].sixup[dummy].clone();
                    let mut s = skin.borrow_mut();
                    for part in 0..NUM_SKINPARTS {
                        Skins7::apply_color_to(
                            &mut s.tee_render_info.sixup[dummy],
                            data.use_custom_colors[part] != 0,
                            data.skin_part_colors[part],
                            part,
                        );
                    }
                }
                update_skin7_hat_sprite(gs, client_id, dummy);
                update_skin7_bot_decoration(gs, client_id, dummy);
            }
        }
        skin.borrow_mut().tee_render_info.size = 64.0;
    };

    match ctx.gs.clients[client_id].skin_info.clone() {
        None => {
            let info = create_managed_tee_render_info(
                ctx,
                TeeRenderInfo::default(),
                desc.clone(),
                Some(RefreshTarget::Client(client_id)),
            );
            ctx.gs.clients[client_id].skin_info = Some(info.clone());
            apply_skin_properties(ctx.gs);
            run_refresh(ctx.gs, &info);
        }
        Some(info) if info.borrow().skin_descriptor != desc => {
            info.borrow_mut().skin_descriptor = desc.clone();
            refresh_skin(ctx, &info);
            apply_skin_properties(ctx.gs);
        }
        Some(info) => {
            apply_skin_properties(ctx.gs);
            run_refresh(ctx.gs, &info);
        }
    }
}
