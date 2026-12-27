//! `CMenus::Render` and the full-screen popups, the menu bar, the news page
//! and the language selection (`menus.cpp`, `menus_settings_language.cpp`).

use renet_client::ClientState;
use renet_graphics::{ColorRgba, Corners};
use renet_text::{FontPreset, TEXTALIGN_MC, TEXTALIGN_ML, TEXTALIGN_TL};
use renet_ui::{
    BUTTONFLAG_LEFT, BUTTONFLAG_NONE, HOTKEY_ENTER, HOTKEY_ESCAPE, LabelProperties, UiCtx, UiId,
    UiRect, font_icon,
};

use super::*;
use crate::component::Ctx;
use crate::localization::{localize, localize_ctx};

/// `{.m_MaxWidth = W}`.
pub fn max_width(w: f32) -> LabelProperties {
    LabelProperties {
        max_width: w,
        ..LabelProperties::default()
    }
}

/// `SLabelProperties::SetColor`.
pub fn colored(color: ColorRgba) -> LabelProperties {
    LabelProperties {
        color_splits: vec![renet_text::TextColorSplit {
            char_index: 0,
            length: -1,
            color,
        }],
        ..LabelProperties::default()
    }
}

fn label(ui: &mut UiCtx<'_>, rect: &UiRect, text: &str, size: f32, align: i32) {
    ui.do_label(rect, text, size, align, &LabelProperties::default());
}

impl Menus {
    /// `Render`, inside the UI pass (the menu background is already drawn).
    pub(super) fn render(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        client_state: ClientState,
    ) {
        ui.map_screen();
        ui.ui.set_mouse_slow(false);

        let show_menu_3d = ctx.gs.extented.particles_3d != 0
            && ctx.gs.extented.particles_3d_in_menu != 0
            && (client_state == ClientState::Offline || self.menu_active);
        if show_menu_3d {
            let screen = ui.screen();
            let mouse = ui.ui.mouse_pos();
            let dt = ctx.client.render_frame_time();
            let ext = ctx.gs.extented.clone();
            let cursor_pos = if ext.particles_3d_cursor_physics != 0 {
                Some(renet_game::vmath::Vec2::new(mouse.x, mouse.y))
            } else {
                None
            };
            ctx.gs.particles_3d.menu.update_and_render(
                ui.gfx,
                dt,
                screen,
                screen,
                renet_game::vmath::Vec2::new(
                    screen.x + screen.w * 0.5,
                    screen.y + screen.h * 0.5,
                ),
                None,
                cursor_pos,
                &ext,
            );
        } else {
            ctx.gs.particles_3d.menu.reset();
        }

        if self.render_frame == 0 {
            self.refresh_browser_tab(ctx, true);
            self.render_frame += 1;
        } else if self.render_frame == 1 {
            self.update_music_state(ctx);
            self.render_frame += 1;
        } else {
            self.community_icons.update(ctx, ui.gfx);
        }

        // Initially add DDNet as favorite community and select its tab.
        // This must be delayed until the DDNet info is available.
        if self.create_default_favorite_communities
            && ctx.client.server_browser.borrow().ddnet_info_available()
        {
            self.create_default_favorite_communities = false;
            let has_ddnet = ctx
                .client
                .server_browser
                .borrow()
                .community(renet_engine::serverbrowser::COMMUNITY_DDNET)
                .is_some();
            if has_ddnet {
                {
                    let mut b = ctx.client.server_browser.borrow_mut();
                    let f = b.favorite_communities_filter_mut();
                    f.clear();
                    f.add(renet_engine::serverbrowser::COMMUNITY_DDNET);
                }
                self.set_menu_page(ctx, PAGE_FAVORITE_COMMUNITY_1);
                ctx.client.server_browser_refresh(
                    renet_engine::serverbrowser::TYPE_FAVORITE_COMMUNITY_1,
                    false,
                );
            }
        }
        if self.join_tutorial.queued && self.popup == POPUP_NONE {
            let addr = ctx.client.server_browser.borrow().get_tutorial_server();
            match addr {
                Some(a) => self.pending.push(Pending::Connect(a, None)),
                None => self.popup = POPUP_JOIN_TUTORIAL,
            }
            self.join_tutorial.queued = false;
        }

        if client_state == ClientState::Online || client_state == ClientState::DemoPlayback {
            self.colors.tabbar_inactive = self.colors.tabbar_inactive_ingame;
            self.colors.tabbar_active = self.colors.tabbar_active_ingame;
            self.colors.tabbar_hover = self.colors.tabbar_hover_ingame;
        } else {
            // the menu background was drawn before the UI pass
            self.colors.tabbar_inactive = self.colors.tabbar_inactive_outgame;
            self.colors.tabbar_active = self.colors.tabbar_active_outgame;
            self.colors.tabbar_hover = self.colors.tabbar_hover_outgame;
        }

        if client_state == ClientState::Offline && self.show_start && self.popup == POPUP_NONE {
            if !self.was_show_start {
                self.start_menu_open_anim = 0.0;
                self.was_show_start = true;
            }
        } else {
            self.was_show_start = false;
        }
        if self.popup != self.last_popup {
            self.last_popup = self.popup;
            self.popup_open_anim = if self.popup != POPUP_NONE { 0.0 } else { 1.0 };
        }

        let mut screen = ui.screen();
        if ctx.client.state() != ClientState::DemoPlayback || self.popup != POPUP_NONE {
            screen = screen.margin(10.0);
        }

        match client_state {
            ClientState::Quitting | ClientState::Restarting => {
                // Render nothing except menu background. This should not happen for more than one frame.
                return;
            }
            ClientState::Connecting => self.render_popup_connecting(ui, ctx, screen),
            ClientState::Loading => self.render_popup_loading(ui, ctx, screen),
            ClientState::Offline => {
                if self.popup != POPUP_NONE {
                    self.render_popup_fullscreen(ui, ctx, screen);
                } else if self.show_start {
                    self.render_start_menu(ui, ctx, screen);
                } else {
                    let (tab_bar, main_view) = screen.h_split_top(24.0);

                    if self.menu_page == PAGE_NEWS {
                        self.render_news(ui, ctx, main_view);
                    } else if (PAGE_INTERNET..=PAGE_FAVORITE_COMMUNITY_5).contains(&self.menu_page)
                    {
                        self.render_serverbrowser(ui, ctx, main_view);
                    } else if self.menu_page == PAGE_DEMOS {
                        self.render_demo_browser(ui, ctx, main_view);
                    } else if self.menu_page == PAGE_SETTINGS {
                        self.render_settings(ui, ctx, main_view);
                    } else {
                        panic!("Invalid m_MenuPage: {}", self.menu_page);
                    }

                    self.render_menubar(ui, ctx, tab_bar, client_state);
                }
            }
            ClientState::Online => {
                if self.popup != POPUP_NONE {
                    self.render_popup_fullscreen(ui, ctx, screen);
                } else {
                    let (tab_bar, main_view) = screen.h_split_top(24.0);
                    if self.game_page == PAGE_GAME {
                        self.render_game(ui, ctx, main_view);
                        self.render_ingame_hint(ui, ctx);
                    } else if self.game_page == PAGE_PLAYERS {
                        self.render_players(ui, ctx, main_view);
                    } else if self.game_page == PAGE_SERVER_INFO {
                        self.render_server_info(ui, ctx, main_view);
                    } else if self.game_page == PAGE_NETWORK {
                        self.render_ingame_network(ui, ctx, main_view);
                    } else if self.game_page == PAGE_GHOST {
                        self.render_ghost(ui, ctx, main_view);
                    } else if self.game_page == PAGE_CALLVOTE {
                        self.render_server_control(ui, ctx, main_view);
                    } else if self.game_page == PAGE_SETTINGS {
                        self.render_settings(ui, ctx, main_view);
                    } else if self.game_page == PAGE_DEMOS {
                        self.render_demo_browser(ui, ctx, main_view);
                    } else {
                        panic!("Invalid m_GamePage: {}", self.game_page);
                    }
                    self.render_menubar(ui, ctx, tab_bar, client_state);
                }
            }
            ClientState::DemoPlayback => {
                if self.popup != POPUP_NONE {
                    self.render_popup_fullscreen(ui, ctx, screen);
                } else {
                    self.render_demo_player(ui, ctx, screen);
                }
            }
        }

        ui.render_popup_menus();

        // Prevent UI elements from being hovered while a key reader is active
        if ctx.comps.key_binder().is_active() {
            ui.ui.set_hot_item(None);
        }

        // Handle this escape hotkey after popup menus
        if !self.show_start
            && client_state == ClientState::Offline
            && ui.ui.consume_hotkey(HOTKEY_ESCAPE)
        {
            self.show_start = true;
        }
    }

    /// `UpdateMusicState`.
    pub fn update_music_state(&mut self, ctx: &mut Ctx<'_>) {
        use renet_protocol::game::SOUND_MENU;
        let cfg = ctx.config();
        let should_play = ctx.client.state() == ClientState::Offline
            && cfg.snd_enable != 0
            && cfg.snd_enable_music != 0;
        let playing = crate::with_slot!(ctx, sounds, |s, cx| s.is_playing(cx, SOUND_MENU));
        if should_play && !playing {
            crate::with_slot!(ctx, sounds, |s, cx| s.enqueue(
                cx,
                renet_sound::components::CHN_MUSIC,
                SOUND_MENU
            ));
        } else if !should_play && playing {
            crate::with_slot!(ctx, sounds, |s, cx| s.stop(cx, SOUND_MENU));
        }
        if !should_play {
            let sound = ctx.media.sound.clone();
            ctx.comps.map_sounds().inner.stop_all(&sound.borrow());
        }
    }

    /// `RenderMenubar`.
    fn render_menubar(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        mut b: UiRect,
        client_state: ClientState,
    ) {
        let mut new_page = -1;
        let active_page = match client_state {
            ClientState::Offline => self.menu_page,
            ClientState::Online => self.game_page,
            _ => panic!("Client state {client_state:?} is invalid for RenderMenubar"),
        };

        // First render buttons aligned from right side so remaining
        // width is known when rendering buttons from left side.
        ui.text.set_font_preset(FontPreset::IconFont);
        ui.text.set_render_flags(ICON_RENDER_FLAGS);

        let (rest, button) = b.v_split_right(33.0);
        b = rest;
        let id = self.statics.id("menubar_quit");
        let quit_color = ColorRgba::new(1.0, 0.0, 0.0, 0.5);
        let mut anim = self.animators_small_page[SMALL_TAB_QUIT];
        if self.do_button_menu_tab(
            ui,
            id,
            font_icon::POWER_OFF,
            false,
            &button,
            Corners::T,
            Some(&mut anim),
            None,
            None,
            Some(quit_color),
            10.0,
        ) != 0
        {
            if (crate::gameclient::current_race_time(ctx) / 60 >= ctx.config().cl_confirm_quit_time
                && ctx.config().cl_confirm_quit_time >= 0)
                || Self::touch_controls_unsaved(ctx)
            {
                self.popup = POPUP_QUIT;
            } else {
                self.pending.push(Pending::Quit);
            }
        }
        self.animators_small_page[SMALL_TAB_QUIT] = anim;
        ui.do_tooltip(id, &button, &localize("Quit"), -1.0);

        b = b.v_split_right(10.0).0;
        let (rest, button) = b.v_split_right(33.0);
        b = rest;
        let id = self.statics.id("menubar_settings");
        let mut anim = self.animators_small_page[SMALL_TAB_SETTINGS];
        if self.do_button_menu_tab(
            ui,
            id,
            font_icon::GEAR,
            active_page == PAGE_SETTINGS,
            &button,
            Corners::T,
            Some(&mut anim),
            None,
            None,
            None,
            10.0,
        ) != 0
        {
            new_page = PAGE_SETTINGS;
        }
        self.animators_small_page[SMALL_TAB_SETTINGS] = anim;
        ui.do_tooltip(id, &button, &localize("Settings"), -1.0);

        b = b.v_split_right(10.0).0;
        let (rest, button) = b.v_split_right(33.0);
        b = rest;
        let id = self.statics.id("menubar_editor");
        let mut anim = self.animators_small_page[SMALL_TAB_EDITOR];
        if self.do_button_menu_tab(
            ui,
            id,
            font_icon::PEN_TO_SQUARE,
            false,
            &button,
            Corners::T,
            Some(&mut anim),
            None,
            None,
            None,
            10.0,
        ) != 0
        {
            ctx.client.config_mut().cl_editor = 1;
        }
        self.animators_small_page[SMALL_TAB_EDITOR] = anim;
        ui.do_tooltip(id, &button, &localize("Editor"), -1.0);

        if client_state == ClientState::Offline {
            b = b.v_split_right(10.0).0;
            let (rest, button) = b.v_split_right(33.0);
            b = rest;
            let id = self.statics.id("menubar_demo");
            let mut anim = self.animators_small_page[SMALL_TAB_DEMOBUTTON];
            if self.do_button_menu_tab(
                ui,
                id,
                font_icon::CLAPPERBOARD,
                active_page == PAGE_DEMOS,
                &button,
                Corners::T,
                Some(&mut anim),
                None,
                None,
                None,
                10.0,
            ) != 0
            {
                new_page = PAGE_DEMOS;
            }
            self.animators_small_page[SMALL_TAB_DEMOBUTTON] = anim;
            ui.do_tooltip(id, &button, &localize("Demos"), -1.0);
            b = b.v_split_right(10.0).0;

            let (button, rest) = b.v_split_left(33.0);
            b = rest;

            let got_news_or_update = ctx.config().ui_unread_news != 0;

            let alert = ColorRgba::new(0.0, 1.0, 0.0, 0.25);
            let alert_hover = ColorRgba::new(0.0, 1.0, 0.0, 0.5);
            let (label_text, color, color_hover) = if got_news_or_update {
                (font_icon::NEWSPAPER, Some(alert), Some(alert_hover))
            } else {
                (font_icon::HOUSE, None, None)
            };

            let id = self.statics.id("menubar_start");
            let mut anim = self.animators_small_page[SMALL_TAB_HOME];
            if self.do_button_menu_tab(
                ui,
                id,
                label_text,
                false,
                &button,
                Corners::T,
                Some(&mut anim),
                color,
                color,
                color_hover,
                10.0,
            ) != 0
            {
                self.show_start = true;
            }
            self.animators_small_page[SMALL_TAB_HOME] = anim;
            ui.do_tooltip(id, &button, &localize("Main menu"), -1.0);

            let browser_button_width = 75.0;
            b = b.v_split_left(10.0).1;
            let tabs: [(&'static str, &str, i32, usize, String); 3] = [
                (
                    "menubar_internet",
                    font_icon::EARTH_AMERICAS,
                    PAGE_INTERNET,
                    BIG_TAB_INTERNET,
                    localize("Internet"),
                ),
                (
                    "menubar_lan",
                    font_icon::NETWORK_WIRED,
                    PAGE_LAN,
                    BIG_TAB_LAN,
                    localize("LAN"),
                ),
                (
                    "menubar_favorites",
                    font_icon::STAR,
                    PAGE_FAVORITES,
                    BIG_TAB_FAVORITES,
                    localize("Favorites"),
                ),
            ];
            for (key, icon, page, tab, tip) in tabs {
                let (button, rest) = b.v_split_left(browser_button_width);
                b = rest;
                let id = self.statics.id(key);
                let mut anim = self.animators_big_page[tab];
                if self.do_button_menu_tab(
                    ui,
                    id,
                    icon,
                    active_page == page,
                    &button,
                    Corners::T,
                    Some(&mut anim),
                    None,
                    None,
                    None,
                    10.0,
                ) != 0
                {
                    new_page = page;
                }
                self.animators_big_page[tab] = anim;
                ui.do_tooltip(id, &button, &tip, -1.0);
            }

            let favorite_communities: Vec<(String, String)> = {
                let b = ctx.client.server_browser.borrow();
                b.favorite_communities()
                    .iter()
                    .map(|&i| {
                        (
                            b.communities()[i].id.clone(),
                            b.communities()[i].name.clone(),
                        )
                    })
                    .collect()
            };
            let max_page = PAGE_FAVORITES + favorite_communities.len() as i32;
            let ui_page = ctx.config().ui_page;
            if !ui.ui.is_popup_open()
                && renet_ui::LineInput::active_input().is_none()
                && (PAGE_INTERNET..=max_page).contains(&ui_page)
                && (PAGE_INTERNET..=PAGE_FAVORITE_COMMUNITY_5).contains(&self.menu_page)
            {
                if ui.input.key_press(renet_console::keys::KEY_RIGHT) {
                    new_page = ui_page + 1;
                    if new_page > max_page {
                        new_page = PAGE_INTERNET;
                    }
                }
                if ui.input.key_press(renet_console::keys::KEY_LEFT) {
                    new_page = ui_page - 1;
                    if new_page < PAGE_INTERNET {
                        new_page = max_page;
                    }
                }
            }

            const COMMUNITY_KEYS: [&str; 5] = [
                "menubar_fav_comm_0",
                "menubar_fav_comm_1",
                "menubar_fav_comm_2",
                "menubar_fav_comm_3",
                "menubar_fav_comm_4",
            ];
            for (index, (community_id, community_name)) in favorite_communities.iter().enumerate() {
                if b.w < browser_button_width {
                    break;
                }
                let (button, rest) = b.v_split_left(browser_button_width);
                b = rest;
                let page = PAGE_FAVORITE_COMMUNITY_1 + index as i32;
                let id = self.statics.id(COMMUNITY_KEYS[index]);
                let mut anim = self.animators_big_page[BIT_TAB_FAVORITE_COMMUNITY_1 + index];
                let icon = self.community_icons.find(community_id).cloned();
                if self.do_button_menu_tab_icon(
                    ui,
                    id,
                    font_icon::ELLIPSIS,
                    active_page == page,
                    &button,
                    Corners::T,
                    Some(&mut anim),
                    None,
                    None,
                    None,
                    10.0,
                    icon.as_ref(),
                ) != 0
                {
                    new_page = page;
                }
                self.animators_big_page[BIT_TAB_FAVORITE_COMMUNITY_1 + index] = anim;
                ui.do_tooltip(id, &button, community_name, -1.0);

                if index + 1 >= COMMUNITY_KEYS.len() {
                    break;
                }
            }

            ui.text.set_render_flags(0);
            ui.text.set_font_preset(FontPreset::DefaultFont);
        } else {
            ui.text.set_render_flags(0);
            ui.text.set_font_preset(FontPreset::DefaultFont);

            // online menus
            let tab = |menus: &mut Menus,
                       ui: &mut UiCtx<'_>,
                       b: &mut UiRect,
                       w: f32,
                       key: &'static str,
                       text: String,
                       page: i32,
                       corners: i32|
             -> bool {
                let (button, rest) = b.v_split_left(w);
                *b = rest;
                let id = menus.statics.id(key);
                menus.do_button_menu_tab(
                    ui,
                    id,
                    &text,
                    active_page == page,
                    &button,
                    corners,
                    None,
                    None,
                    None,
                    None,
                    10.0,
                ) != 0
            };
            if tab(
                self,
                ui,
                &mut b,
                90.0,
                "menubar_game",
                localize("Game"),
                PAGE_GAME,
                Corners::TL,
            ) {
                new_page = PAGE_GAME;
            }
            if tab(
                self,
                ui,
                &mut b,
                90.0,
                "menubar_players",
                localize("Players"),
                PAGE_PLAYERS,
                Corners::NONE,
            ) {
                new_page = PAGE_PLAYERS;
            }
            if tab(
                self,
                ui,
                &mut b,
                130.0,
                "menubar_server_info",
                localize("Server info"),
                PAGE_SERVER_INFO,
                Corners::NONE,
            ) {
                new_page = PAGE_SERVER_INFO;
            }
            if tab(
                self,
                ui,
                &mut b,
                90.0,
                "menubar_network",
                localize("Browser"),
                PAGE_NETWORK,
                Corners::NONE,
            ) {
                new_page = PAGE_NETWORK;
            }
            if ctx.gs.game_info.race
                && tab(
                    self,
                    ui,
                    &mut b,
                    90.0,
                    "menubar_ghost",
                    localize("Ghost"),
                    PAGE_GHOST,
                    Corners::NONE,
                )
            {
                new_page = PAGE_GHOST;
            }

            let (button, rest) = b.v_split_left(100.0);
            b = rest.v_split_left(4.0).1;
            let id = self.statics.id("menubar_callvote");
            if self.do_button_menu_tab(
                ui,
                id,
                &localize("Call vote"),
                active_page == PAGE_CALLVOTE,
                &button,
                Corners::TR,
                None,
                None,
                None,
                None,
                10.0,
            ) != 0
            {
                new_page = PAGE_CALLVOTE;
                self.control_page_opening = true;
            }

            if b.w >= 10.0 + 33.0 + 10.0 {
                ui.text.set_font_preset(FontPreset::IconFont);
                ui.text.set_render_flags(ICON_RENDER_FLAGS);

                b = b.v_split_right(10.0).0;
                let (rest, button) = b.v_split_right(33.0);
                b = rest;
                let id = self.statics.id("menubar_demo_online");
                let mut anim = self.animators_small_page[SMALL_TAB_DEMOBUTTON];
                if self.do_button_menu_tab(
                    ui,
                    id,
                    font_icon::CLAPPERBOARD,
                    active_page == PAGE_DEMOS,
                    &button,
                    Corners::T,
                    Some(&mut anim),
                    None,
                    None,
                    None,
                    10.0,
                ) != 0
                {
                    new_page = PAGE_DEMOS;
                }
                self.animators_small_page[SMALL_TAB_DEMOBUTTON] = anim;
                ui.do_tooltip(id, &button, &localize("Demos"), -1.0);
                let _ = b.v_split_right(10.0);

                ui.text.set_render_flags(0);
                ui.text.set_font_preset(FontPreset::DefaultFont);
            }
        }

        if new_page != -1 {
            if client_state == ClientState::Offline {
                self.set_menu_page(ctx, new_page);
            } else {
                self.game_page = new_page;
            }
        }
    }

    /// `RenderNews`.
    fn render_news(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, main_view: UiRect) {
        ctx.comps
            .menu_background()
            .change_position(crate::components::background::POS_NEWS);

        ctx.client.config_mut().ui_unread_news = 0;

        main_view.draw(ui.gfx, self.colors.tabbar_active, Corners::B, 10.0);

        let mut main_view = main_view.h_split_top(10.0).1;
        main_view = main_view.v_split_left(15.0).1;

        let news = ctx.client.news().to_string();
        for line in news.split('\n').filter(|l| !l.is_empty()) {
            let line = renet_console::cstr::copy_trunc_str(line, 256);
            let len = line.len();
            if len > 0 && line.starts_with('|') && line.ends_with('|') && len >= 2 {
                let (l, rest) = main_view.h_split_top(30.0);
                main_view = rest;
                label(ui, &l, &line[1..len - 1], 20.0, TEXTALIGN_ML);
            } else {
                let (l, rest) = main_view.h_split_top(20.0);
                main_view = rest;
                label(ui, &l, &line, 15.0, TEXTALIGN_ML);
            }
        }
    }

    /// `RenderLanguageSelection`: `true` when an item was activated.
    pub fn render_language_selection(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) -> bool {
        use crate::localization::with_localization;
        let languages = with_localization(|l| l.languages().to_vec());

        if self.selected_language == -2 {
            self.selected_language = -1;
            let file = crate::localization::normalize_language_filename(&ctx.config().cl_languagefile);
            if let Some(i) = languages.iter().position(|l| l.filename == file) {
                self.selected_language = i as i32;
                self.language_list_box.scroll_to_selected();
            }
        }

        let old_selected = self.selected_language;

        let mut list_box = std::mem::take(&mut self.language_list_box);
        list_box.do_start(
            ui,
            24.0,
            languages.len() as i32,
            1,
            3,
            self.selected_language,
            Some(&main_view),
            true,
            Corners::ALL,
            false,
        );

        for (i, language) in languages.iter().enumerate() {
            let selected = self.selected_language != -1
                && languages[self.selected_language as usize].name == language.name;
            let item = list_box.do_next_item(ui, self.language_ids(i), selected, 5.0);
            if !item.visible {
                continue;
            }

            let (flag_rect, l) = item.rect.v_split_left(item.rect.h * 2.0);
            let flag_rect = flag_rect.v_margin(6.0).h_margin(3.0);
            ctx.comps.country_flags().render(
                ui.gfx,
                language.country_code,
                ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                flag_rect.x,
                flag_rect.y,
                flag_rect.w,
                flag_rect.h,
            );

            label(ui, &l, &language.name, 16.0, TEXTALIGN_ML);
        }

        self.selected_language = list_box.do_end(ui);
        let activated = list_box.was_item_activated();
        self.language_list_box = list_box;

        if old_selected != self.selected_language && self.selected_language >= 0 {
            ctx.client.config_mut().cl_languagefile =
                languages[self.selected_language as usize].filename.clone();
            ctx.gs.language_changed = true;
            self.pending.push(Pending::LanguageChange);
        }

        activated
    }

    /// The id of a language list item (`&Language.m_Name`).
    fn language_ids(&mut self, index: usize) -> UiId {
        while self.language_item_ids.len() <= index {
            self.language_item_ids.push(UiId::new_unique());
        }
        self.language_item_ids[index]
    }

    /// `RenderPopupFullscreen`.
    fn render_popup_fullscreen(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, screen: UiRect) {
        let mut title = String::new();
        let mut extra_text = String::new();
        let mut button_text = String::new();
        let mut top_align = false;

        let mut bg_color = ColorRgba::new(0.0, 0.0, 0.0, 0.5);
        if self.popup == POPUP_MESSAGE || self.popup == POPUP_CONFIRM {
            title = self.popup_title.clone();
            extra_text = self.popup_message.clone();
            top_align = true;
        } else if self.popup == POPUP_DISCONNECTED {
            title = localize("Disconnected");
            extra_text = ctx.client.error_string().to_string();
            button_text = localize("Ok");
            if ctx.client.reconnect_time() > 0 {
                let secs = ((ctx.client.reconnect_time() - renet_net::time::time_get())
                    / renet_net::time::time_freq()) as i32
                    + 1;
                let buf = localize("Reconnect in %d sec").replacen("%d", &secs.to_string(), 1);
                title = ctx.client.error_string().to_string();
                extra_text = buf;
                button_text = localize("Abort");
            }
        } else if self.popup == POPUP_PASSWORD {
            title = localize("Password incorrect");
            button_text = localize("Try again");
        } else if self.popup == POPUP_RESTART {
            title = localize("Restart");
            extra_text = localize("Are you sure that you want to restart?");
        } else if self.popup == POPUP_QUIT {
            title = localize("Quit");
            extra_text = localize("Are you sure that you want to quit?");
        } else if self.popup == POPUP_FIRST_LAUNCH {
            title = localize("Welcome to DDNet");
            extra_text = format!(
                "{}\n\n{}\n\n{}\n\n{}",
                localize(
                    "DDraceNetwork is a cooperative online game where the goal is for you and your group of tees to reach the finish line of the map. As a newcomer you should start on Novice servers, which host the easiest maps. Consider the ping to choose a server close to you."
                ),
                localize(
                    "Use k key to kill (restart), q to pause and watch other players. See settings for other key binds."
                ),
                localize(
                    "It's recommended that you check the settings to adjust them to your liking before joining a server."
                ),
                localize("Please enter your nickname below.")
            );
            extra_text = renet_console::cstr::copy_trunc_str(&extra_text, 1536);
            button_text = localize("Ok");
            top_align = true;
        } else if self.popup == POPUP_JOIN_TUTORIAL {
            title = localize("Joining Tutorial server");
        } else if self.popup == POPUP_POINTS {
            title = localize("Existing Player");
            if ctx.client.info_state() == renet_client::InfoState::Success
                && ctx.client.points() > 50
            {
                extra_text = localize(
                    "Your nickname '%s' is already used (%d points). Do you still want to use it?",
                )
                .replacen(
                    "%s",
                    &crate::gameclient::mask_identity_str(ctx, ctx.client.player_name()),
                    1,
                )
                .replacen("%d", &ctx.client.points().to_string(), 1);
                top_align = true;
            } else {
                extra_text = localize("Checking for existing player with your name");
            }
        } else if self.popup == POPUP_WARNING {
            bg_color = ColorRgba::new(0.5, 0.0, 0.0, 0.7);
            title = self.message_topic.clone();
            extra_text = self.message_body.clone();
            button_text = self.message_button.clone();
            top_align = true;
        } else if self.popup == POPUP_RENAME_DEMO {
            title = self.rename_demo_popup_title();
        } else if self.popup == POPUP_RENDER_DEMO {
            title = localize("Render demo");
        } else if self.popup == POPUP_RENDER_DONE {
            title = localize("Render complete");
        } else if self.popup == POPUP_SAVE_SKIN {
            title = localize("Save skin");
            extra_text = localize(
                "Are you sure you want to save your skin? If a skin with this name already exists, it will be replaced.",
            );
        }

        let mut b = screen;
        if self.popup != POPUP_FIRST_LAUNCH {
            b = b.margin(150.0);
        }
        let dialog_anim = if ui.ui.anim_config.menu_anim_other {
            self.popup_open_anim = (self.popup_open_anim + ui.ui.anim.dt() * 6.0).min(1.0);
            let ease = renet_ui::anim::ease_out_back(self.popup_open_anim);
            let scale = 0.93 + 0.07 * ease;
            let w = b.w * scale;
            let h = b.h * scale;
            b = UiRect::new(b.x + (b.w - w) * 0.5, b.y + (b.h - h) * 0.5, w, h);
            let alpha = self.popup_open_anim.clamp(0.0, 1.0);
            bg_color.a *= alpha;
            alpha
        } else {
            self.popup_open_anim = 1.0;
            1.0
        };

        // Background
        b.draw(ui.gfx, bg_color, Corners::ALL, 15.0);
        let _ = dialog_anim;

        // Title
        {
            b = b.h_split_top(20.0).1;
            let (t, rest) = b.h_split_top(24.0);
            b = rest.h_split_top(20.0).1;
            let t = t.v_margin(20.0);

            let title_font_size = 24.0;
            if ui
                .text
                .text_width(ui.gfx, title_font_size, &title, None, -1.0, 0)
                > t.w
            {
                ui.do_label(&t, &title, title_font_size, TEXTALIGN_ML, &max_width(t.w));
            } else {
                label(ui, &t, &title, title_font_size, TEXTALIGN_MC);
            }
        }

        // Extra text (optional)
        if self.popup != POPUP_JOIN_TUTORIAL {
            let (et, rest) = b.h_split_top(24.0);
            b = rest;
            let et = et.v_margin(20.0);
            if !extra_text.is_empty() {
                let size = if self.popup == POPUP_FIRST_LAUNCH {
                    16.0
                } else {
                    20.0
                };
                if top_align {
                    ui.do_label(&et, &extra_text, size, TEXTALIGN_TL, &max_width(et.w));
                } else if ui.text.text_width(ui.gfx, size, &extra_text, None, -1.0, 0) > et.w {
                    ui.do_label(&et, &extra_text, size, TEXTALIGN_ML, &max_width(et.w));
                } else {
                    label(ui, &et, &extra_text, size, TEXTALIGN_MC);
                }
            }
        }

        if self.popup == POPUP_MESSAGE || self.popup == POPUP_CONFIRM {
            let (rest, _) = b.h_split_bottom(20.0);
            let (_rest, button_bar) = rest.h_split_bottom(24.0);
            let button_bar = button_bar.v_margin(100.0);

            if self.popup == POPUP_MESSAGE {
                let id = self.statics.id("popup_message_confirm");
                let lbl = self.popup_buttons[0].label.clone();
                if self.do_button_menu_simple(ui, id, &lbl, 0, &button_bar) != 0
                    || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
                    || ui.ui.consume_hotkey(HOTKEY_ENTER)
                {
                    self.popup = self.popup_buttons[0].next_popup;
                    let cb = self.popup_buttons[0].callback;
                    self.run_popup_callback(ui.ui, ctx, cb);
                }
            } else {
                let (cancel, confirm) = button_bar.v_split_mid(40.0);

                let id = self.statics.id("popup_confirm_cancel");
                let lbl = self.popup_buttons[1].label.clone();
                if self.do_button_menu_simple(ui, id, &lbl, 0, &cancel) != 0
                    || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
                {
                    self.popup = self.popup_buttons[1].next_popup;
                    let cb = self.popup_buttons[1].callback;
                    self.run_popup_callback(ui.ui, ctx, cb);
                }

                let id = self.statics.id("popup_confirm_confirm");
                let lbl = self.popup_buttons[0].label.clone();
                if self.do_button_menu_simple(ui, id, &lbl, 0, &confirm) != 0
                    || ui.ui.consume_hotkey(HOTKEY_ENTER)
                {
                    self.popup = self.popup_buttons[0].next_popup;
                    let cb = self.popup_buttons[0].callback;
                    self.run_popup_callback(ui.ui, ctx, cb);
                }
            }
        } else if self.popup == POPUP_QUIT || self.popup == POPUP_RESTART {
            let (rest, _part) = b.h_split_bottom(20.0);
            let (rest, part) = rest.h_split_bottom(24.0);

            // additional info
            let rest = rest.v_margin(20.0);
            if Self::touch_controls_unsaved(ctx) {
                let text = format!(
                    "{}\n\n{}",
                    localize(
                        "There's an unsaved change in the touch controls editor, you might want to save it."
                    ),
                    localize("Continue anyway?")
                );
                ui.do_label(
                    &rest,
                    &text,
                    20.0,
                    renet_text::TEXTALIGN_ML,
                    &renet_ui::LabelProperties {
                        max_width: part.w - 20.0,
                        ..Default::default()
                    },
                );
            }

            // buttons
            let part = part.v_margin(80.0);
            let (no, yes) = part.v_split_mid(0.0);
            let yes = yes.v_margin(20.0);
            let no = no.v_margin(20.0);

            let id = self.statics.id("popup_quit_abort");
            if self.do_button_menu_simple(ui, id, &localize("No"), 0, &no) != 0
                || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
            {
                self.popup = POPUP_NONE;
            }

            let id = self.statics.id("popup_quit_try_again");
            if self.do_button_menu_simple(ui, id, &localize("Yes"), 0, &yes) != 0
                || ui.ui.consume_hotkey(HOTKEY_ENTER)
            {
                if self.popup == POPUP_RESTART {
                    self.popup = POPUP_NONE;
                    self.pending.push(Pending::Restart);
                } else {
                    self.popup = POPUP_NONE;
                    self.pending.push(Pending::Quit);
                }
            }
        } else if self.popup == POPUP_PASSWORD {
            let (rest, _) = b.h_split_bottom(20.0);
            let (rest, part) = rest.h_split_bottom(24.0);
            b = rest;
            let part = part.v_margin(100.0);

            let (abort, try_again) = part.v_split_mid(40.0);

            let id = self.statics.id("popup_password_abort");
            if self.do_button_menu_simple(ui, id, &localize("Abort"), 0, &abort) != 0
                || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
            {
                self.popup = POPUP_NONE;
            }

            let addr = ctx.client.server_address().to_string_port(true);

            let id = self.statics.id("popup_password_try_again");
            if self.do_button_menu_simple(ui, id, &localize("Try again"), 0, &try_again) != 0
                || ui.ui.consume_hotkey(HOTKEY_ENTER)
            {
                let pw = self.password_input.string().to_string();
                ctx.client.config_mut().password = pw.clone();
                self.pending.push(Pending::Connect(addr.clone(), Some(pw)));
            }

            b = b.v_margin(60.0);
            b = b.h_split_bottom(32.0).0;
            let (rest, part) = b.h_split_bottom(24.0);
            b = rest;

            let (l, text_box) = part.v_split_left(100.0);
            let text_box = text_box.v_split_left(20.0).1;
            label(ui, &l, &localize("Password"), 18.0, TEXTALIGN_ML);
            self.sync_password_input(ctx);
            if ui.do_clearable_edit_box(&self.password_input, &text_box, 12.0, Corners::ALL, &[]) {
                ctx.client.config_mut().password = self.password_input.string().to_string();
            }

            b = b.h_split_bottom(32.0).0;
            let (rest, part) = b.h_split_bottom(24.0);
            b = rest;

            let (l, address) = part.v_split_left(100.0);
            let address = address.v_split_left(20.0).1;
            label(ui, &l, &localize("Address"), 18.0, TEXTALIGN_ML);
            label(ui, &address, &addr, 18.0, TEXTALIGN_ML);

            let server_address = ctx.client.server_address();
            let entry_info = {
                let sb = ctx.client.server_browser.borrow();
                sb.find(&server_address)
                    .map(|i| sb.entry(i))
                    .filter(|e| e.got_info)
                    .map(|e| {
                        let community = sb.community(&e.info.community_id);
                        (
                            e.info.name.clone(),
                            community.map(|c| (c.id.clone(), c.name.clone())),
                        )
                    })
            };
            if let Some((server_name, community)) = entry_info {
                let icon = community
                    .as_ref()
                    .and_then(|(id, _)| self.community_icons.find(id).cloned());

                b = b.h_split_bottom(32.0).0;
                let (_rest, part) = b.h_split_bottom(24.0);

                let (l, name) = part.v_split_left(100.0);
                let mut name = name.v_split_left(20.0).1;
                if let Some(icon) = icon {
                    let icon_rect;
                    (icon_rect, name) = name.v_split_left(2.5 * name.h);
                    crate::components::community_icons::CommunityIcons::render(
                        ui.gfx, &icon, icon_rect, true,
                    );
                    let id = self.statics.id("s_CommunityTooltipButtonId");
                    ui.do_button_logic(id, 0, &icon_rect, BUTTONFLAG_NONE);
                    let community_name = community.map(|(_, n)| n).unwrap_or_default();
                    ui.do_tooltip(id, &icon_rect, &community_name, -1.0);
                }

                label(ui, &l, &localize("Name"), 18.0, TEXTALIGN_ML);
                label(ui, &name, &server_name, 18.0, TEXTALIGN_ML);
            }
        } else if self.popup == POPUP_LANGUAGE {
            let b = screen.margin(150.0);
            let b = b.h_split_top(20.0).1;
            let (b, _) = b.h_split_bottom(20.0);
            let (b, button) = b.h_split_bottom(24.0);
            let (b, _) = b.h_split_bottom(20.0);
            let b = b.v_margin(20.0);
            let activated = self.render_language_selection(ui, ctx, b);
            let button = button.v_margin(120.0);

            let id = self.statics.id("popup_language_ok");
            if self.do_button_menu_simple(ui, id, &localize("Ok"), 0, &button) != 0
                || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
                || ui.ui.consume_hotkey(HOTKEY_ENTER)
                || activated
            {
                self.popup = POPUP_FIRST_LAUNCH;
            }
        } else if self.popup == POPUP_RENAME_DEMO {
            self.render_popup_rename_demo(ui, ctx, b);
        } else if self.popup == POPUP_RENDER_DEMO {
            self.render_popup_render_demo(ui, ctx, b);
        } else if self.popup == POPUP_RENDER_DONE {
            self.render_popup_render_done(ui, ctx, b);
        } else if self.popup == POPUP_SAVE_SKIN {
            self.render_popup_save_skin(ui, ctx, b);
        } else if self.popup == POPUP_FIRST_LAUNCH {
            let (rest, _) = b.h_split_bottom(20.0);
            let (rest, part) = rest.h_split_bottom(24.0);
            b = rest;
            let part = part.v_margin(80.0);
            let (skip, join) = part.v_split_mid(0.0);
            let skip = skip.v_margin(20.0);
            let join = join.v_margin(20.0);

            let id = self.statics.id("popup_first_launch_join");
            if self.do_button_menu_simple(ui, id, &localize("Join Tutorial Server"), 0, &join) != 0
                || ui.ui.consume_hotkey(HOTKEY_ENTER)
            {
                ctx.client.request_ddnet_info();
                self.popup = if ctx.config().br_indicate_finished != 0 {
                    POPUP_POINTS
                } else {
                    POPUP_NONE
                };
                self.join_tutorial();
            }

            let id = self.statics.id("popup_first_launch_skip");
            if self.do_button_menu_simple(ui, id, &localize("Skip Tutorial"), 0, &skip) != 0
                || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
            {
                ctx.client.request_ddnet_info();
                self.join_tutorial.queued = false;
                self.popup = if ctx.config().br_indicate_finished != 0 {
                    POPUP_POINTS
                } else {
                    POPUP_NONE
                };
            }

            b = b.h_split_bottom(20.0).0;
            let (rest, part) = b.h_split_bottom(24.0);
            b = rest;

            let part = part.v_split_left(30.0).1;
            let buf = format!(
                "{}\n({})",
                localize("Show DDNet map finishes in server browser"),
                localize("transmits your player name to info.ddnet.org")
            );

            let id = UiId::of(&ctx.config().br_indicate_finished);
            let checked = ctx.config().br_indicate_finished != 0;
            if self.do_button_checkbox(ui, id, &buf, checked, &part) != 0 {
                ctx.client.config_mut().br_indicate_finished ^= 1;
            }

            b = b.h_split_bottom(20.0).0;
            let (_rest, part) = b.h_split_bottom(24.0);

            let (_, l) = part.v_split_left(60.0);
            let (l, text_box) = l.v_split_left(100.0);
            let text_box = text_box.v_split_left(20.0).1;
            let (text_box, _) = text_box.v_split_right(60.0);
            label(ui, &l, &localize("Nickname"), 16.0, TEXTALIGN_ML);
            self.sync_player_name_input(ctx);
            self.player_name_input
                .set_empty_text(Some(ctx.client.player_name()));
            if ui.do_edit_box(&self.player_name_input, &text_box, 12.0, Corners::ALL, &[]) {
                ctx.client.config_mut().player_name = self.player_name_input.string().to_string();
            }
        } else if self.popup == POPUP_JOIN_TUTORIAL {
            self.render_popup_join_tutorial(ui, ctx, b);
        } else if self.popup == POPUP_POINTS {
            let (rest, _) = b.h_split_bottom(20.0);
            let (_rest, part) = rest.h_split_bottom(24.0);
            let part = part.v_margin(120.0);

            if ctx.client.info_state() == renet_client::InfoState::Success
                && ctx.client.points() > 50
            {
                let (no, yes) = part.v_split_mid(40.0);
                let id = self.statics.id("popup_points_no");
                if self.do_button_menu_simple(ui, id, &localize("No"), 0, &no) != 0
                    || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
                {
                    self.popup = POPUP_FIRST_LAUNCH;
                }

                let id = self.statics.id("popup_points_yes");
                if self.do_button_menu_simple(ui, id, &localize("Yes"), 0, &yes) != 0
                    || ui.ui.consume_hotkey(HOTKEY_ENTER)
                {
                    self.popup = POPUP_NONE;
                }
            } else {
                let id = self.statics.id("popup_points_cancel");
                if self.do_button_menu_simple(ui, id, &localize("Cancel"), 0, &part) != 0
                    || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
                    || ui.ui.consume_hotkey(HOTKEY_ENTER)
                    || ctx.client.info_state() == renet_client::InfoState::Success
                {
                    self.popup = POPUP_NONE;
                }
                if ctx.client.info_state() == renet_client::InfoState::Error {
                    let (t, m, o) = (
                        localize("Error checking player name"),
                        localize(
                            "Could not check for existing player with your name. Check your internet connection.",
                        ),
                        localize("Ok"),
                    );
                    self.popup_message_ex(ui.ui, &t, &m, &o, POPUP_NONE);
                }
            }
        } else if self.popup == POPUP_WARNING {
            let (rest, _) = b.h_split_bottom(20.0);
            let (_rest, part) = rest.h_split_bottom(24.0);
            let part = part.v_margin(120.0);

            let id = self.statics.id("popup_warning");
            if self.do_button_menu_simple(ui, id, &button_text, 0, &part) != 0
                || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
                || ui.ui.consume_hotkey(HOTKEY_ENTER)
                || (self.popup_warning_duration > 0
                    && time_get_nanoseconds() - self.popup_warning_last_time
                        >= self.popup_warning_duration)
            {
                self.popup = POPUP_NONE;
                self.set_active_ui(ui.ui, ctx, false);
            }
        } else {
            let (rest, _) = b.h_split_bottom(20.0);
            let (_rest, part) = rest.h_split_bottom(24.0);
            let part = part.v_margin(120.0);

            let id = self.statics.id("popup_generic");
            if self.do_button_menu_simple(ui, id, &button_text, 0, &part) != 0
                || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
                || ui.ui.consume_hotkey(HOTKEY_ENTER)
            {
                if self.popup == POPUP_DISCONNECTED && ctx.client.reconnect_time() > 0 {
                    ctx.client.set_reconnect_time(0);
                }
                self.popup = POPUP_NONE;
            }
        }

        if self.popup == POPUP_NONE {
            ui.ui.set_active_item(None);
        }
    }

    /// `m_PasswordInput.SetBuffer(g_Config.m_Password)`: the input edits the
    /// config value.
    fn sync_password_input(&mut self, ctx: &Ctx<'_>) {
        super::settings::sync_input(&self.password_input, &ctx.config().password);
    }

    /// `s_PlayerNameInput(g_Config.m_PlayerName)`.
    fn sync_player_name_input(&mut self, ctx: &Ctx<'_>) {
        super::settings::sync_input(&self.player_name_input, &ctx.config().player_name);
    }

    /// The `POPUP_JOIN_TUTORIAL` part of `RenderPopupFullscreen`.
    fn render_popup_join_tutorial(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, b: UiRect) {
        let (rest, _) = b.h_split_bottom(20.0);
        let (rest, button_bar) = rest.h_split_bottom(24.0);
        let button_bar = button_bar.v_margin(120.0);
        let (status_label, _) = rest.h_split_bottom(20.0);
        let status_label = status_label.v_margin(20.0);
        let (status_label, progress_label) = status_label.h_split_mid(0.0);
        let (progress_indicator, progress_label) = progress_label.v_split_left(50.0);

        if self.join_tutorial.status == TutorialStatus::Refreshing {
            let (getting, error) = {
                let b = ctx.client.server_browser.borrow();
                (b.is_getting_serverlist(), b.is_serverlist_error())
            };
            if getting || ctx.client.info_state() == renet_client::InfoState::Loading {
                // Still refreshing
            } else if error || ctx.client.info_state() == renet_client::InfoState::Error {
                self.join_tutorial.status = TutorialStatus::ServerListError;
            } else {
                let addr = ctx.client.server_browser.borrow().get_tutorial_server();
                match addr {
                    Some(a) => self.pending.push(Pending::Connect(a, None)),
                    None => self.join_tutorial.status = TutorialStatus::NoTutorialAvailable,
                }
            }
        }

        let status = match self.join_tutorial.status {
            TutorialStatus::Refreshing => localize("Getting server list from master server"),
            TutorialStatus::ServerListError => {
                localize("Could not get server list from master server")
            }
            TutorialStatus::NoTutorialAvailable => {
                localize("There are no Tutorial servers available")
            }
        };
        label(ui, &status_label, &status, 20.0, TEXTALIGN_ML);

        let mut progress_text: Option<String> = None;
        let mut progress_determinate = true;
        let last_state_change_seconds =
            (time_get_nanoseconds() - self.join_tutorial.state_change) as f32 / 1e9;
        let refresh_delay = 5.0f32;

        if self.join_tutorial.status == TutorialStatus::Refreshing {
            progress_text = Some(localize("Please wait…"));
            progress_determinate = false;
        } else if !self.join_tutorial.try_refresh {
            if !self.join_tutorial.tried_refresh {
                self.join_tutorial.try_refresh = true;
                self.join_tutorial.state_change = time_get_nanoseconds();
            } else if self.join_tutorial.local_server_state == LocalServerState::NotTried {
                self.join_tutorial.local_server_state = LocalServerState::Try;
                self.join_tutorial.state_change = time_get_nanoseconds();
            }
        }

        if self.join_tutorial.try_refresh {
            if last_state_change_seconds >= refresh_delay {
                // Activate internet tab before joining tutorial to make sure the server info
                // for the tutorial servers is available.
                self.set_menu_page(ctx, PAGE_INTERNET);
                self.refresh_browser_tab(ctx, true);
                self.join_tutorial.status = TutorialStatus::Refreshing;
                self.join_tutorial.try_refresh = false;
                self.join_tutorial.tried_refresh = true;
                self.join_tutorial.state_change = time_get_nanoseconds();
            } else {
                progress_text = Some(localize("Retrying…"));
            }
        }

        let final_error = |menus: &mut Menus, ui: &mut UiCtx<'_>| {
            let (t, m, o) = (
                localize("Error joining Tutorial server"),
                localize("Could not find a Tutorial server. Check your internet connection."),
                localize("Ok"),
            );
            menus.popup_message_ex(ui.ui, &t, &m, &o, POPUP_NONE);
        };
        let run_server = |menus: &mut Menus| {
            let mut motd = String::from("sv_motd \"");
            motd.push_str(&escape_str(&localize(
                "You're playing on a local server because no online Tutorial server could be found.\n\nYour record will only be saved locally.",
            )));
            let motd = renet_console::cstr::copy_trunc_str(&motd, 255);
            let motd = format!("{motd}\"");
            menus.pending.push(Pending::RunLocalServer(vec![
                "sv_register 0".to_string(),
                "sv_map Tutorial".to_string(),
                motd,
            ]));
            menus.join_tutorial.local_server_state = LocalServerState::WaitingStart;
            menus.join_tutorial.state_change = time_get_nanoseconds();
        };
        let server_running =
            crate::gameclient::with_local_server(ctx, |ls, cx| ls.is_server_running(cx.client));
        match self.join_tutorial.local_server_state {
            LocalServerState::Try => {
                if last_state_change_seconds >= refresh_delay {
                    if server_running {
                        self.pending.push(Pending::KillLocalServer);
                        self.join_tutorial.local_server_state = LocalServerState::WaitingStop;
                        self.join_tutorial.state_change = time_get_nanoseconds();
                    } else {
                        run_server(self);
                    }
                } else {
                    progress_text = Some(localize(
                        "Could not find online Tutorial server.\nStarting and connecting to local server…",
                    ));
                }
            }
            LocalServerState::WaitingStop => {
                if last_state_change_seconds >= 5.0 {
                    final_error(self, ui);
                } else {
                    if !server_running {
                        run_server(self);
                    }
                    progress_text = Some(localize("Waiting for local server to stop…"));
                    progress_determinate = false;
                }
            }
            LocalServerState::WaitingStart => {
                let starting = ctx.gs.local_server.is_starting();
                if last_state_change_seconds >= 5.0 && !starting {
                    final_error(self, ui);
                } else {
                    if last_state_change_seconds >= 2.0 && server_running {
                        self.pending.push(Pending::ConnectLocalServer);
                    }
                    progress_text = Some(localize("Waiting for local server to start…"));
                    progress_determinate = false;
                }
            }
            LocalServerState::NotTried => {}
        }

        if let Some(p) = progress_text {
            let props = renet_ui::ProgressSpinnerProperties {
                progress: if progress_determinate {
                    last_state_change_seconds / refresh_delay
                } else {
                    -1.0
                },
                ..Default::default()
            };
            ui.render_progress_spinner(progress_indicator.center(), 12.0, &props);
            label(ui, &progress_label, &p, 20.0, TEXTALIGN_ML);
        }

        let id = self.statics.id("popup_join_tutorial_cancel");
        if self.do_button_menu_simple(ui, id, &localize("Cancel"), 0, &button_bar) != 0
            || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
            || ui.ui.consume_hotkey(HOTKEY_ENTER)
        {
            self.pending.push(Pending::CancelConnectLocalServer);
            self.popup = POPUP_NONE;
        }
    }

    /// `RenderPopupConnecting`.
    fn render_popup_connecting(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, screen: UiRect) {
        let font_size = 20.0;

        let b = screen.margin(150.0);
        b.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.5),
            Corners::ALL,
            15.0,
        );
        let mut b = b.margin(20.0);

        let (l, rest) = b.h_split_top(24.0);
        b = rest;
        label(ui, &l, &localize("Connecting to"), 24.0, TEXTALIGN_MC);

        b = b.h_split_top(20.0).1;
        let (l, rest) = b.h_split_top(24.0);
        b = rest;
        let props = LabelProperties {
            max_width: l.w,
            ellipsis_at_end: true,
            ..LabelProperties::default()
        };
        let addr = ctx.client.connect_address_string().to_string();
        ui.do_label(&l, &addr, font_size, TEXTALIGN_MC, &props);

        if renet_net::time::time_get() - ctx.client.state_start_time()
            > renet_net::time::time_freq()
        {
            use renet_client::UdpConnectivity as C;
            let conn = ctx.client.udp_connectivity(ctx.client.connect_net_types());
            let text = match conn {
                C::Unknown => String::new(),
                C::Checking => localize("Trying to determine UDP connectivity…"),
                C::Unreachable => localize("UDP seems to be filtered."),
                C::DifferingUdpTcpIpAddresses => localize(
                    "UDP and TCP IP addresses seem to be different. Try disabling VPN, proxy or network accelerators.",
                ),
                C::Reachable => localize("No answer from server yet."),
            };
            if !text.is_empty() {
                b = b.h_split_top(20.0).1;
                let (l, rest) = b.h_split_top(24.0);
                b = rest;
                if ui.text.text_width(ui.gfx, font_size, &text, None, -1.0, 0) > l.w {
                    ui.do_label(&l, &text, font_size, TEXTALIGN_ML, &max_width(l.w));
                } else {
                    label(ui, &l, &text, font_size, TEXTALIGN_MC);
                }
            }
        }

        let (_rest, button) = b.h_split_bottom(24.0);
        let button = button.v_margin(100.0);

        let id = self.statics.id("popup_connecting_abort");
        if self.do_button_menu_simple(ui, id, &localize("Abort"), 0, &button) != 0
            || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
        {
            self.pending.push(Pending::Disconnect);
            ui.ui.set_active_item(None);
            self.refresh_browser_tab(ctx, true);
        }
    }

    /// `RenderPopupLoading`.
    fn render_popup_loading(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, screen: UiRect) {
        let title;
        let label1;
        let mut label2 = String::new();
        let total = ctx.client.map_download_total_size();
        let amount = ctx.client.map_download_amount();
        if total > 0 {
            let now = renet_net::time::time_get();
            let freq = renet_net::time::time_freq();
            if now - self.download_last_check_time >= freq {
                if self.download_last_check_size > amount {
                    // map downloaded restarted
                    self.download_last_check_size = 0;
                }

                // update download speed
                let diff = (amount - self.download_last_check_size) as f32
                    / (((now - self.download_last_check_time) / freq) as i32) as f32;
                let start_diff = self.download_last_check_size as f32 - 0.0;
                if start_diff + diff > 0.0 {
                    self.download_speed = (diff / (start_diff + diff)) * (diff / 1.0)
                        + (start_diff / (diff + start_diff)) * self.download_speed;
                } else {
                    self.download_speed = 0.0;
                }
                self.download_last_check_time = now;
                self.download_last_check_size = amount;
            }

            title = format!(
                "{}: {}",
                localize("Downloading map"),
                ctx.client.map_download_name()
            );

            label1 = localize("%d/%d KiB (%.1f KiB/s)")
                .replacen("%d", &(amount / 1024).to_string(), 1)
                .replacen("%d", &(total / 1024).to_string(), 1)
                .replacen("%.1f", &format!("{:.1}", self.download_speed / 1024.0), 1);

            let seconds_left = 1.max(if self.download_speed > 0.0 {
                ((total - amount) as f32 / self.download_speed) as i32
            } else {
                1
            });
            let minutes_left = seconds_left / 60;
            label2 = if minutes_left > 0 {
                (if minutes_left == 1 {
                    localize("%i minute left")
                } else {
                    localize("%i minutes left")
                })
                .replacen("%i", &minutes_left.to_string(), 1)
            } else {
                (if seconds_left == 1 {
                    localize("%i second left")
                } else {
                    localize("%i seconds left")
                })
                .replacen("%i", &seconds_left.to_string(), 1)
            };
        } else {
            title = localize("Connected");
            use renet_client::LoadingStateDetail as L;
            label1 = match ctx.client.loading_state_detail() {
                L::Initial => localize("Getting game info"),
                L::LoadingMap => localize("Loading map file from storage"),
                L::LoadingDemo => localize("Loading demo file from storage"),
                L::SendingReady => localize("Requesting to join the game"),
                L::GettingReady => localize("Sending initial client info"),
            };
        }

        let font_size = 20.0;

        let b = screen.margin(150.0);
        b.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.5),
            Corners::ALL,
            15.0,
        );
        let mut b = b.margin(20.0);

        let (l, rest) = b.h_split_top(24.0);
        b = rest;
        label(ui, &l, &title, 24.0, TEXTALIGN_MC);

        b = b.h_split_top(20.0).1;
        let (l, rest) = b.h_split_top(24.0);
        b = rest;
        label(ui, &l, &label1, font_size, TEXTALIGN_MC);

        if !label2.is_empty() {
            b = b.h_split_top(20.0).1;
            let (l, rest) = b.h_split_top(24.0);
            b = rest;
            if ui
                .text
                .text_width(ui.gfx, font_size, &label2, None, -1.0, 0)
                > l.w
            {
                ui.do_label(&l, &label2, font_size, TEXTALIGN_ML, &max_width(l.w));
            } else {
                label(ui, &l, &label2, font_size, TEXTALIGN_MC);
            }
        }

        if total > 0 {
            b = b.h_split_top(20.0).1;
            let (pb, rest) = b.h_split_top(24.0);
            b = rest;
            let pb = pb.v_margin(20.0);
            ui.render_progress_bar(pb, amount as f32 / total as f32);
        }

        let (_rest, button) = b.h_split_bottom(24.0);
        let button = button.v_margin(100.0);

        let id = self.statics.id("popup_loading_abort");
        if self.do_button_menu_simple(ui, id, &localize("Abort"), 0, &button) != 0
            || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
        {
            self.pending.push(Pending::Disconnect);
            ui.ui.set_active_item(None);
            self.refresh_browser_tab(ctx, true);
        }
    }
}

/// `str_escape`: quotes and backslashes are escaped.
fn escape_str(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[allow(dead_code)]
fn _unused(_: &str) -> (i32, u32) {
    (
        localize_ctx("", "").len() as i32,
        BUTTONFLAG_LEFT | BUTTONFLAG_NONE,
    )
}
