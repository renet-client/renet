//! The component side of `CMenus`: `OnInit`, `OnStateChange`, `OnRender`,
//! input, `SetActive` and the [`MenusApi`] other code calls.

use renet_client::ClientState;
use renet_client::input::{FLAG_PRESS, InputEvent};
use renet_console::keys::KEY_ESCAPE;
use renet_ui::{CursorType, HOTKEY_ESCAPE};

use super::*;
use crate::component::{Component, Ctx, MenusApi};
use crate::localization::localize;
use crate::state::SERVERMODE_PUREMOD;

/// `GameClient()->OnRelease()`, run once the calling component is back in
/// its slot.
fn queue_on_release(ctx: &mut Ctx<'_>) {
    ctx.cmds
        .push_ctx(|ctx| ctx.for_all(|c, ctx| c.on_release(ctx)));
}

/// Runs `f` on the menus component (from a deferred command).
fn with_menus(ctx: &mut Ctx<'_>, f: impl FnOnce(&mut Menus, &mut Ctx<'_>)) {
    ctx.with_component(crate::component::ComponentId::Menus, |c, ctx| {
        if let Some(m) = c.as_any_mut().downcast_mut::<Menus>() {
            f(m, ctx);
        }
    });
}

impl Menus {
    /// `SetActive`, with the UI already lent (the UI pass).
    pub(super) fn set_active_ui(&mut self, ui: &mut renet_ui::Ui, ctx: &mut Ctx<'_>, active: bool) {
        if active != self.menu_active {
            ui.set_hot_item(None);
            ui.set_active_item(None);
            if active {
                ui.suppress_hover_sound();
            }
        }
        self.set_active_inner(ctx, active);
    }

    /// `SetActive`.
    pub(super) fn set_active_impl(&mut self, ctx: &mut Ctx<'_>, active: bool) {
        if active != self.menu_active {
            let mut ui = ctx.media.ui.borrow_mut();
            ui.set_hot_item(None);
            ui.set_active_item(None);
            if active {
                ui.suppress_hover_sound();
            }
        }
        self.set_active_inner(ctx, active);
    }

    fn set_active_inner(&mut self, ctx: &mut Ctx<'_>, active: bool) {
        let prev_active = self.menu_active;
        self.menu_active = active;
        if self.is_init && active != prev_active {
            let storage = ctx.client.storage.clone();
            let cfg = ctx.client.config().clone();
            let sound = ctx.media.sound.borrow();
            let kind = if active {
                renet_ui::UiSoundKind::Open
            } else {
                renet_ui::UiSoundKind::Close
            };
            ctx.gs
                .ui_sounds
                .play_one(&sound, &storage, &cfg, &ctx.gs.extented, kind);
        }
        if !self.menu_active {
            if self.need_sendinfo {
                crate::gameclient::send_info(ctx, false);
                self.need_sendinfo = false;
            }

            if self.need_send_dummyinfo {
                crate::gameclient::send_dummy_info(ctx, false);
                self.need_send_dummyinfo = false;
            }

            if ctx.client.state() == ClientState::Online {
                queue_on_release(ctx);
            }
        } else if ctx.client.state() == ClientState::DemoPlayback {
            queue_on_release(ctx);
        }
    }

    /// `RenderLoadingDirect`.
    pub fn render_loading_direct(
        &mut self,
        ctx: &mut Ctx<'_>,
        caption: &str,
        content: &str,
        progress: Option<f32>,
    ) {
        // make sure that we don't render for each little thing we load
        // because that will slow down loading if we have vsync
        // make sure we otherwise update the progressbar if we have one for a smoother animation
        let now = time_get_nanoseconds();

        // Limit FPS to something reasonable.
        let cfg = ctx.config();
        let refresh_rate: i64 = if cfg.gfx_vsync != 0 || progress.is_none() {
            60
        } else if (1..=300).contains(&cfg.gfx_refresh_rate) {
            cfg.gfx_refresh_rate as i64
        } else {
            300
        };
        if refresh_rate > 0 && now - self.loading_last_render < 1_000_000_000 / refresh_rate {
            return;
        }

        // need up date this here to get correct
        self.colors.gui = hsla_alpha(ctx.config().ui_color);

        if ctx.comps.menu_background().is_loading() {
            // Avoid rendering while loading the menu background as this would otherwise
            // cause the regular menu background to be rendered for a few frames while
            // the menu background is not loaded yet.
            return;
        }
        let rendered = crate::with_slot!(ctx, menu_background, |mb, cx| mb.render(cx));
        if !rendered {
            let global_time = ctx.client.global_time();
            let mut gfx = ctx.media.graphics.borrow_mut();
            self.render_background(&mut gfx, global_time);
        }

        self.loading_last_render = now;

        crate::ui_glue::with_ui(ctx, |ui, _ctx| {
            ui.map_screen();
            let b = ui.screen().margin(160.0);

            ui.gfx.texture_clear();
            b.draw(
                ui.gfx,
                renet_graphics::ColorRgba::new(0.0, 0.0, 0.0, 0.5),
                renet_graphics::Corners::ALL,
                15.0,
            );
            let b = b.margin(20.0);

            let props = renet_ui::LabelProperties::default();
            let (label, b) = b.h_split_top(24.0);
            ui.do_label(&label, caption, 24.0, renet_text::TEXTALIGN_MC, &props);

            let b = b.h_split_top(20.0).1;
            let (label, b) = b.h_split_top(24.0);
            ui.do_label(&label, content, 20.0, renet_text::TEXTALIGN_MC, &props);

            if let Some(p) = progress {
                let b = b.h_split_bottom(30.0).0;
                let (_, progress_bar) = b.h_split_bottom(25.0);
                let progress_bar = progress_bar.v_margin(20.0);
                ui.render_progress_bar(progress_bar, p.clamp(0.0, 1.0));
            }

            ui.gfx
                .set_color(renet_graphics::ColorRgba::new(1.0, 1.0, 1.0, 1.0));
        });

        ctx.client.update_and_swap();
    }

    /// `MenuImageScan` over `menuimages/`.
    fn load_menu_images(&mut self, ctx: &mut Ctx<'_>) {
        self.menu_images.clear();
        let mut names: Vec<(String, i32)> = Vec::new();
        ctx.client.storage.list_directory(
            renet_engine::storage::TYPE_ALL,
            "menuimages",
            &mut |name, is_dir, dir_type| {
                names.push((
                    format!("{}{}", if is_dir { "/" } else { "" }, name),
                    dir_type,
                ));
                false
            },
        );
        for (name, dir_type) in names {
            let ext = ".png";
            if name.starts_with('/') || !name.ends_with(ext) || name.len() - ext.len() >= 64 {
                continue;
            }

            let path = format!("menuimages/{name}");

            let mut gfx = ctx.media.graphics.borrow_mut();
            let Some(mut info) = gfx.load_png(&path, dir_type) else {
                renet_client::logger::error(
                    "menus",
                    &format!("Failed to load menu image from '{path}'"),
                );
                continue;
            };
            if info.format != renet_image::ImageFormat::Rgba {
                renet_client::logger::error(
                    "menus",
                    &format!("Failed to load menu image from '{path}': must be an RGBA image"),
                );
                continue;
            }

            let org_texture = gfx.load_texture_raw(&info, 0, Some(&path));

            renet_image::manipulation::convert_to_grayscale(&mut info);
            let grey_texture = gfx.load_texture_raw_move(info, 0, Some(&path));
            drop(gfx);

            self.menu_images.push(MenuImage {
                name: name[..name.len() - ext.len()].to_string(),
                org_texture,
                grey_texture,
            });

            let (c, m) = (
                localize("Loading DDNet Client"),
                localize("Loading menu images"),
            );
            self.render_loading(ctx, &c, &m, 0);
        }
    }

    /// Runs the engine calls the UI pass queued.
    fn run_pending(&mut self, ctx: &mut Ctx<'_>) {
        for p in std::mem::take(&mut self.pending) {
            match p {
                Pending::Quit => ctx.cmds.push_top(|gc, client| client.quit(gc)),
                Pending::Restart => ctx.cmds.push_top(|gc, client| client.restart(gc)),
                Pending::Disconnect => ctx.cmds.push_top(|gc, client| client.disconnect(gc)),
                Pending::Connect(addr, pw) => ctx
                    .cmds
                    .push_top(move |gc, client| client.connect(gc, &addr, pw.as_deref())),
                Pending::MouseModeRelative => ctx.client.input.mouse_mode_relative(),
                Pending::ToggleLocalConsole => ctx.cmds.push_ctx(|ctx| {
                    crate::with_slot!(ctx, game_console, |c, cx| c
                        .toggle_console(cx, crate::components::console::CONSOLETYPE_LOCAL));
                }),
                Pending::LanguageChange => ctx
                    .cmds
                    .push_ctx(crate::gameclient::handle_language_changed),
                Pending::RunLocalServer(args) => {
                    crate::gameclient::with_local_server(ctx, |ls, cx| {
                        let a: Vec<&str> = args.iter().map(String::as_str).collect();
                        ls.run_server(cx.client, &a);
                    });
                }
                Pending::KillLocalServer => {
                    crate::gameclient::with_local_server(ctx, |ls, cx| ls.kill_server(cx.client));
                }
                Pending::ConnectLocalServer => ctx.gs.local_server.connect(),
                Pending::CancelConnectLocalServer => {
                    // `m_LocalServer` keeps its own state; nothing pending
                }
            }
        }
    }
}

impl Component for Menus {
    crate::component_any!();

    fn on_console_init(&mut self, ctx: &mut Ctx<'_>) {
        super::settings_assets::register_custom_asset_commands(
            ctx,
            self.settings.assets.custom_assets(),
        );
    }

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        if ctx.config().cl_show_welcome != 0 {
            self.popup = POPUP_LANGUAGE;
            self.create_default_favorite_communities = true;
        }

        let ui_page = ctx.config().ui_page;
        let num_fav = ctx
            .client
            .server_browser
            .borrow()
            .favorite_communities()
            .len();
        if (PAGE_FAVORITE_COMMUNITY_1..=PAGE_FAVORITE_COMMUNITY_5).contains(&ui_page)
            && (ui_page - PAGE_FAVORITE_COMMUNITY_1) as usize >= num_fav
        {
            // Reset page to internet when there is no favorite community for this page.
            ctx.client.config_mut().ui_page = PAGE_INTERNET;
        }

        if ctx.config().cl_skip_start_menu != 0 {
            self.show_start = false;
        }
        self.menu_page = ctx.config().ui_page;

        for cmd in ["add_favorite", "remove_favorite"] {
            ctx.chain(cmd, |_c, r| {
                (r.num_arguments() >= 1).then(|| {
                    Box::new(|ctx: &mut Ctx<'_>| {
                        if ctx.config().ui_page == PAGE_FAVORITES {
                            ctx.client.server_browser_refresh(
                                renet_engine::serverbrowser::TYPE_FAVORITES,
                                false,
                            );
                        }
                    }) as Box<dyn FnOnce(&mut Ctx<'_>)>
                })
            });
        }
        for cmd in ["add_friend", "remove_friend"] {
            ctx.chain(cmd, |_c, r| {
                (r.num_arguments() >= 1).then(|| {
                    Box::new(|ctx: &mut Ctx<'_>| {
                        let state = ctx.client.state();
                        if state == ClientState::Offline || state == ClientState::Online {
                            ctx.client.server_browser_update();
                        }
                    }) as Box<dyn FnOnce(&mut Ctx<'_>)>
                })
            });
        }
        for cmd in [
            "add_excluded_community",
            "remove_excluded_community",
            "add_excluded_country",
            "remove_excluded_country",
            "add_excluded_type",
            "remove_excluded_type",
        ] {
            ctx.chain(cmd, |_c, r| {
                (r.num_arguments() >= 1).then(|| {
                    Box::new(|ctx: &mut Ctx<'_>| {
                        let p = ctx.config().ui_page;
                        if p == PAGE_INTERNET
                            || p == PAGE_FAVORITES
                            || (PAGE_FAVORITE_COMMUNITY_1..=PAGE_FAVORITE_COMMUNITY_5).contains(&p)
                        {
                            with_menus(ctx, |m, ctx| m.update_community_cache(ctx, true));
                            ctx.client.server_browser_update();
                        }
                    }) as Box<dyn FnOnce(&mut Ctx<'_>)>
                })
            });
        }
        ctx.chain("ui_page", |_c, r| {
            (r.num_arguments() >= 1).then(|| {
                Box::new(|ctx: &mut Ctx<'_>| {
                    let p = ctx.config().ui_page;
                    let num_fav = ctx
                        .client
                        .server_browser
                        .borrow()
                        .favorite_communities()
                        .len();
                    if (PAGE_FAVORITE_COMMUNITY_1..=PAGE_FAVORITE_COMMUNITY_5).contains(&p)
                        && (p - PAGE_FAVORITE_COMMUNITY_1) as usize >= num_fav
                    {
                        // Reset page to internet when there is no favorite community for this page.
                        ctx.client.config_mut().ui_page = PAGE_INTERNET;
                    }
                    let p = ctx.config().ui_page;
                    with_menus(ctx, |m, ctx| m.set_menu_page(ctx, p));
                }) as Box<dyn FnOnce(&mut Ctx<'_>)>
            })
        });

        ctx.chain("snd_enable", |_c, r| {
            let has_args = r.num_arguments() > 0;
            has_args.then(|| {
                Box::new(|ctx: &mut Ctx<'_>| with_menus(ctx, |m, ctx| m.update_music_state(ctx)))
                    as Box<dyn FnOnce(&mut Ctx<'_>)>
            })
        });
        ctx.chain("snd_enable_music", |_c, r| {
            let has_args = r.num_arguments() > 0;
            has_args.then(|| {
                Box::new(|ctx: &mut Ctx<'_>| with_menus(ctx, |m, ctx| m.update_music_state(ctx)))
                    as Box<dyn FnOnce(&mut Ctx<'_>)>
            })
        });
        super::settings_assets::register_asset_chains(ctx);
        super::demo::register_demo_chains(ctx);
        ctx.chain("cl_background_entities", |_c, r| {
            let has_args = r.num_arguments() > 0;
            has_args.then(|| {
                Box::new(|ctx: &mut Ctx<'_>| {
                    let want = ctx.config().cl_background_entities.clone();
                    crate::with_slot!(ctx, background, |b, cx| {
                        if let Some(bg) = b
                            .as_any_mut()
                            .downcast_mut::<crate::components::background::Background>()
                        {
                            if want != bg.map_name() {
                                bg.load_background(cx);
                            }
                        }
                    });
                }) as Box<dyn FnOnce(&mut Ctx<'_>)>
            })
        });

        self.texture_blob = ctx.media.graphics.borrow_mut().load_texture(
            "blob.png",
            renet_engine::storage::TYPE_ALL,
            0,
        );

        // setup load amount
        self.loading_current = 0;
        self.loading_total = renet_protocol::data::DATA.images.len() as i32
            + crate::component::RENDER_ORDER.len() as i32;
        if ctx.config().cl_threadsoundloading == 0 {
            self.loading_total += renet_protocol::data::DATA.sounds.len() as i32;
        }

        self.is_init = true;

        // load menu images
        self.load_menu_images(ctx);

        self.community_icons.load(ctx);

        // Quad for the direction arrows above the player
        let mut gfx = ctx.media.graphics.borrow_mut();
        self.direction_quad_container_index = gfx.create_quad_container(false);
        gfx.quad_container_add_sprite_at(self.direction_quad_container_index, 0.0, 0.0, 22.0);
        gfx.quad_container_upload(self.direction_quad_container_index);
    }

    fn on_shutdown(&mut self, _ctx: &mut Ctx<'_>) {
        self.community_icons.shutdown();
    }

    fn on_state_change(&mut self, ctx: &mut Ctx<'_>, new: ClientState, old: ClientState) {
        // reset active item
        ctx.media.ui.borrow_mut().set_active_item(None);

        if new == ClientState::Offline {
            if old >= ClientState::Online && new < ClientState::Quitting {
                self.update_music_state(ctx);
            }
            self.popup = POPUP_NONE;
            let err = ctx.client.error_string().to_string();
            if !err.is_empty() {
                if err.contains("password") {
                    self.popup = POPUP_PASSWORD;
                    self.password_input.select_all();
                    ctx.media
                        .ui
                        .borrow_mut()
                        .set_active_item(Some(self.password_input.id()));
                } else {
                    self.popup = POPUP_DISCONNECTED;
                }
            }
        } else if new == ClientState::Loading {
            self.download_last_check_time = renet_net::time::time_get();
            self.download_last_check_size = 0;
            self.download_speed = 0.0;
        } else if (new == ClientState::Online || new == ClientState::DemoPlayback)
            && self.popup != POPUP_WARNING
        {
            self.popup = POPUP_NONE;
            self.set_active_impl(ctx, false);
        }
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let state = ctx.client.state();
        if state != ClientState::Online && state != ClientState::DemoPlayback {
            self.set_active_impl(ctx, true);
        }

        if state == ClientState::Online && ctx.gs.server_mode == SERVERMODE_PUREMOD {
            ctx.cmds.push_top(|gc, client| client.disconnect(gc));
            self.set_active_impl(ctx, true);
            let (t, m, b) = (
                localize("Disconnected"),
                localize("The server is running a non-standard tuning on a pure game type."),
                localize("Ok"),
            );
            let mut ui = ctx.media.ui.borrow_mut();
            self.popup_message_ex(&mut ui, &t, &m, &b, POPUP_NONE);
        }

        if !self.menu_active {
            let consumed = ctx.media.ui.borrow_mut().consume_hotkey(HOTKEY_ESCAPE);
            if consumed {
                self.set_active_impl(ctx, true);
            } else if ctx.client.state() != ClientState::DemoPlayback {
                ctx.media.ui.borrow_mut().clear_hotkeys();
                return;
            }
        }

        ctx.media.ui.borrow_mut().start_check();
        self.update_colors(ctx);

        // Determine the client state once before rendering because it can change
        // while rendering which causes frames with broken user interface.
        let client_state = ctx.client.state();

        // the menu background (drawn first by `Render`)
        if client_state != ClientState::Online && client_state != ClientState::DemoPlayback {
            let rendered = crate::with_slot!(ctx, menu_background, |mb, cx| mb.render(cx));
            if !rendered {
                let global_time = ctx.client.global_time();
                let mut gfx = ctx.media.graphics.borrow_mut();
                self.render_background(&mut gfx, global_time);
            }
        }

        let cursor_texture = ctx.gs.image_textures[renet_protocol::data::IMAGE_CURSOR as usize];
        let debug = ctx.config().debug != 0;
        crate::ui_glue::with_ui(ctx, |ui, ctx| {
            ui.update();

            if self.menu_active {
                ui.do_back_button();
            }

            self.render(ui, ctx, client_state);

            if self.menu_active {
                ui.render_back_button();
                if !cfg!(any(target_os = "android", target_os = "ios")) {
                    let pos = ui.ui.mouse_pos();
                    let use_tee_cursor = ctx.gs.extented.menu_tee_cursor != 0;
                    let main_tee = use_tee_cursor.then(|| main_tee_cursor_info(ctx));
                    if let Some(rt) = ctx.media.render_tools.borrow().as_ref() {
                        if let Some(mut tee_info) = main_tee {
                            let rc = crate::components::map_layers::render_config(ctx);
                            tee_info.size = 28.0;
                            rt.render_idle_tee_at_center(
                                ui.gfx,
                                &rc,
                                &tee_info,
                                renet_graphics::Vec2::new(pos.x, pos.y),
                                renet_protocol::game::EMOTE_NORMAL,
                                renet_graphics::Vec2::new(1.0, 0.0),
                                1.0,
                            );
                        } else {
                            rt.render_cursor(
                                ui.gfx,
                                cursor_texture,
                                renet_graphics::Vec2::new(pos.x, pos.y),
                                24.0,
                            );
                        }
                    }
                }
            }

            // render debug information
            if debug {
                let h = ui.screen().h;
                ui.debug_render(2.0, h - 12.0);
            }

            if ui.ui.consume_hotkey(HOTKEY_ESCAPE) {
                self.set_active_ui(ui.ui, ctx, false);
            }

            ui.ui.finish_check();
            ui.ui.clear_hotkeys();
        });

        self.run_pending(ctx);
    }

    fn on_cursor_move(
        &mut self,
        ctx: &mut Ctx<'_>,
        x: f32,
        y: f32,
        ty: crate::component::CursorType,
    ) -> bool {
        let ty = match ty {
            crate::component::CursorType::None => CursorType::None,
            crate::component::CursorType::Mouse => CursorType::Mouse,
            crate::component::CursorType::Joystick => CursorType::Joystick,
        };
        if !self.menu_active {
            return false;
        }

        let (mut x, mut y) = (x, y);
        crate::ui_glue::with_ui(ctx, |ui, _ctx| {
            ui.ui.convert_mouse_move(&mut x, &mut y, ty);
            ui.on_cursor_move(x, y);
        });

        true
    }

    fn on_input(&mut self, ctx: &mut Ctx<'_>, event: &InputEvent) -> bool {
        // Escape key is always handled to activate/deactivate menu
        if (event.flags & FLAG_PRESS != 0 && event.key == KEY_ESCAPE) || self.menu_active {
            crate::ui_glue::with_ui(ctx, |ui, _ctx| {
                let ui_event = renet_ui::InputEvent {
                    flags: event.flags,
                    key: event.key,
                    input_count: event.input_count,
                    text: event.text.clone(),
                };
                ui.on_input(&ui_event);
            });
            return true;
        }
        false
    }
}

impl MenusApi for Menus {
    fn is_init(&self) -> bool {
        self.is_init
    }

    fn clear_asset_preview_lists(&mut self, gfx: &mut Graphics) {
        self.settings.assets.clear_preview_lists(gfx);
    }

    fn update_music_state(&mut self, ctx: &mut Ctx<'_>) {
        Menus::update_music_state(self, ctx);
    }

    fn is_active(&self) -> bool {
        self.menu_active
    }

    fn can_display_warning(&self) -> bool {
        self.popup == POPUP_NONE
    }

    fn set_active(&mut self, ctx: &mut Ctx<'_>, active: bool) {
        self.set_active_impl(ctx, active);
    }

    fn render_loading(&mut self, ctx: &mut Ctx<'_>, caption: &str, content: &str, increase: i32) {
        // does not support multithreading
        let cur_load_render_count = self.loading_current;
        self.loading_current += increase;
        assert!(
            self.loading_current <= self.loading_total,
            "Invalid progress for RenderLoading"
        );
        let progress = if self.loading_total > 0 {
            Some(cur_load_render_count as f32 / self.loading_total as f32)
        } else {
            None
        };
        self.render_loading_direct(ctx, caption, content, progress);
    }

    fn finish_loading(&mut self, _ctx: &mut Ctx<'_>) {
        self.loading_current = 0;
        self.loading_total = 0;
    }

    fn popup_warning(
        &mut self,
        ctx: &mut Ctx<'_>,
        topic: &str,
        body: &str,
        button: &str,
        duration_ns: i64,
    ) {
        // no multiline support for console
        let body_str = body.replace('\n', " ");
        renet_client::logger::warn("client", &format!("{topic}: {body_str}"));

        ctx.media.ui.borrow_mut().set_active_item(None);

        self.message_topic = renet_console::cstr::copy_trunc_str(topic, 256);
        self.message_body = renet_console::cstr::copy_trunc_str(body, 1024);
        self.message_button = renet_console::cstr::copy_trunc_str(button, 128);
        self.popup = POPUP_WARNING;
        self.set_active_impl(ctx, true);

        self.popup_warning_duration = duration_ns;
        self.popup_warning_last_time = time_get_nanoseconds();
    }

    fn popup_message(&mut self, ctx: &mut Ctx<'_>, title: &str, message: &str, button: &str) {
        let mut ui = ctx.media.ui.borrow_mut();
        self.popup_message_ex(&mut ui, title, message, button, POPUP_NONE);
    }
}

fn main_tee_cursor_info(ctx: &mut Ctx<'_>) -> renet_render::render_tools::TeeRenderInfo {
    let local_id = ctx.gs.local_ids[0];
    if ctx.client.state() == ClientState::Online
        && local_id >= 0
        && let Some(c) = ctx.gs.clients.get(local_id as usize)
        && c.active
    {
        return c.render_info;
    }

    let cfg = ctx.client.config();
    let skins = ctx.comps.skins();
    let default_skin = skins.find(cfg, "default");
    let lookup = if cfg.player_skin.is_empty() {
        "default"
    } else {
        cfg.player_skin.as_str()
    };
    let skin = skins
        .find_container_or_none(cfg, lookup)
        .and_then(|n| skins.container(&n))
        .filter(|c| !c.is_special())
        .and_then(|c| c.skin().copied());
    let mut info = renet_render::render_tools::TeeRenderInfo::default();
    info.apply(skin.as_ref().unwrap_or(&default_skin));
    info.apply_colors(
        cfg.player_use_custom_color != 0,
        cfg.player_color_body as i32,
        cfg.player_color_feet as i32,
    );
    info
}
