//! `CGameClient::OnInit()`.

use renet_client::{Client, Warning};
use renet_protocol::game::{NUM_NETOBJTYPES, NetObjHandler};

use crate::component::{Ctx, RENDER_ORDER};
use crate::gameclient::{GameClient, on_reset};
use crate::localization::localize;

/// `OLD_NUM_NETOBJTYPES`: the 0.7 items of the first 0.7 release.
const OLD_NUM_NETOBJTYPES: i32 = 23;

/// `GIT_SHORTREV_HASH`-dependent `m_aDDNetVersionStr`.
pub fn ddnet_version_str() -> String {
    use renet_protocol::version::{GAME_NAME, GAME_RELEASE_VERSION, GIT_SHORTREV_HASH};
    match GIT_SHORTREV_HASH {
        Some(h) => format!("{GAME_NAME} {GAME_RELEASE_VERSION} ({h})"),
        None => format!("{GAME_NAME} {GAME_RELEASE_VERSION}"),
    }
}

/// `OnInit()`.
pub fn on_init(gc: &mut GameClient, client: &mut Client) {
    {
        let mut ctx = gc.ctx(client);
        // m_RenderTools.Init(Graphics(), TextRender())
        {
            let mut g = ctx.media.graphics.borrow_mut();
            *ctx.media.render_tools.borrow_mut() =
                Some(renet_render::render_tools::RenderTools::init(&mut g));
        }
        ctx.gs.ddnet_version_str = ddnet_version_str();

        // setup item sizes
        for i in 0..NUM_NETOBJTYPES {
            ctx.client
                .snap_set_staticsize(i, NetObjHandler::get_obj_size(i) as usize);
        }
        // HACK: only set static size for items, which were available in the
        // first 0.7 release so new items don't break the snapshot delta
        for i in 0..OLD_NUM_NETOBJTYPES {
            ctx.client.snap_set_staticsize7(
                i,
                renet_protocol::game7::NetObjHandler::get_obj_size(i) as usize,
            );
        }

        if let Some(text) = ctx.media.text.clone() {
            let storage = crate::text_storage::TextStorage(ctx.client.storage.clone());
            if !text.borrow_mut().load_fonts(&storage) {
                ctx.client.add_warning(Warning::new(
                    "",
                    &localize(
                        "Some fonts could not be loaded. Check the local console for details.",
                    ),
                ));
            }
            let lang = ctx.config().cl_languagefile.clone();
            let mut g = ctx.media.graphics.borrow_mut();
            text.borrow_mut().set_font_language_variant(&mut g, &lang);
        }

        let caption = localize("Loading DDNet Client");
        let msg_components = localize("Initializing components");
        let msg_special = localize("Why are you slowmo replaying to read this?");

        // init all components
        let mut skipped = 1;
        let mut counter = 1;
        let num = RENDER_ORDER.len();
        for &id in RENDER_ORDER.iter().rev() {
            ctx.with_component(id, |c, ctx| c.on_init(ctx));
            ctx.run_pending();
            // try to render a frame after each component
            if ctx.comps.menus().is_init() {
                let msg = format!(
                    "{} [{}/{}]",
                    if counter == num {
                        &msg_special
                    } else {
                        &msg_components
                    },
                    counter,
                    num
                );
                let msg = crate::util::str_copy(&msg, 256);
                crate::with_slot!(&mut ctx, menus, |m, cx| m
                    .render_loading(cx, &caption, &msg, skipped));
                skipped = 1;
            } else {
                skipped += 1;
            }
            counter += 1;
        }

        // setup load amount, load textures
        let msg_assets = localize("Initializing assets");
        load_images(&mut ctx);
        for _ in renet_protocol::data::DATA.images {
            crate::with_slot!(&mut ctx, menus, |m, cx| m.render_loading(
                cx,
                &caption,
                &msg_assets,
                1
            ));
        }

        on_reset(&mut ctx);

        // Set free binds to DDRace binds if it's active
        let binds = ctx.comps.binds.take().expect("binds busy");
        binds.set_ddrace_binds(&mut ctx, true);
        ctx.comps.binds = Some(binds);

        ctx.media.graphics.borrow_mut().set_window_grab(true);

        crate::with_slot!(&mut ctx, menus, |m, cx| m.finish_loading(cx));
        ctx.run_pending();
    }
    gc.process_pending(client);
}

/// The image loop of `OnInit`: the content images (the skinnable ones —
/// game, emoticons, particles, HUD, extras — through `assets.cpp` in the
/// original, see [`crate::assets`]).
fn load_images(ctx: &mut Ctx<'_>) {
    use renet_protocol::data::*;
    let cfg = ctx.config().clone();
    let mut textures = Vec::with_capacity(DATA.images.len());
    for (i, image) in DATA.images.iter().enumerate() {
        let i = i as i32;
        let mut g = ctx.media.graphics.borrow_mut();
        let handle = if i == IMAGE_GAME {
            crate::assets::load_game_skin(&mut g, &mut ctx.gs.game_skin, &cfg.cl_asset_game, false);
            renet_graphics::TextureHandle::default()
        } else if i == IMAGE_EMOTICONS {
            crate::assets::load_emoticons_skin(
                &mut g,
                &mut ctx.gs.emoticons_skin,
                &cfg.cl_asset_emoticons,
                false,
            );
            renet_graphics::TextureHandle::default()
        } else if i == IMAGE_PARTICLES {
            crate::assets::load_particles_skin(
                &mut g,
                &mut ctx.gs.particles_skin,
                &cfg.cl_asset_particles,
                false,
            );
            renet_graphics::TextureHandle::default()
        } else if i == IMAGE_HUD {
            crate::assets::load_hud_skin(&mut g, &mut ctx.gs.hud_skin, &cfg.cl_asset_hud, false);
            renet_graphics::TextureHandle::default()
        } else if i == IMAGE_EXTRAS {
            crate::assets::load_extras_skin(
                &mut g,
                &mut ctx.gs.extras_skin,
                &cfg.cl_asset_extras,
                false,
            );
            renet_graphics::TextureHandle::default()
        } else if i == IMAGE_CURSOR {
            let mut handle = renet_graphics::TextureHandle::default();
            crate::assets::load_cursor_texture(&mut g, &mut handle, &ctx.gs.asset_cursors);
            handle
        } else if i == IMAGE_ARROW {
            let mut handle = renet_graphics::TextureHandle::default();
            crate::assets::load_arrow_texture(&mut g, &mut handle, &ctx.gs.asset_arrows);
            handle
        } else if image.filename.is_empty() {
            // handle special null image without filename
            renet_graphics::TextureHandle::default()
        } else {
            g.load_texture(image.filename, renet_engine::storage::TYPE_ALL, 0)
        };
        textures.push(handle);
    }
    ctx.gs.image_textures = textures;
    ctx.gs.assets_initialized = true;
}
