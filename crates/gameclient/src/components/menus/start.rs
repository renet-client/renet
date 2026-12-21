//! `CMenusStart` (`components/menus_start.cpp`): the start menu.

use renet_console::keys::{KEY_D, KEY_E, KEY_J, KEY_N, KEY_P, KEY_Q, KEY_R, KEY_S};
use renet_graphics::{ColorRgba, Corners, QuadItem};
use renet_text::{FontPreset, TEXTALIGN_ML, TEXTALIGN_MR};
use renet_ui::{
    BUTTONFLAG_LEFT, HOTKEY_ENTER, HOTKEY_ESCAPE, LabelProperties, UiCtx, UiRect, font_icon,
};

use super::*;
use crate::component::Ctx;
use crate::localization::{localize, localize_ctx};

impl Menus {
    /// `CMenusStart::RenderStartMenu`.
    pub(super) fn render_start_menu(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        ctx.comps
            .menu_background()
            .change_position(crate::components::background::POS_START);

        // render logo
        let banner = ctx.gs.image_textures[renet_protocol::data::IMAGE_BANNER as usize];
        ui.gfx.texture_set(banner);
        ui.gfx.quads_begin();
        ui.gfx.set_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
        ui.gfx
            .quads_draw_tl(&[QuadItem::new(main_view.w / 2.0 - 170.0, 60.0, 360.0, 103.0)]);
        ui.gfx.quads_end();

        let rounding = 10.0;
        let vmargin = main_view.w / 2.0 - 190.0;

        let mut new_page = -1;

        let ext_menu = main_view.v_split_left(30.0).1;
        let mut ext_menu = ext_menu.v_split_left(100.0).0;

        let small = ColorRgba::new(0.0, 0.0, 0.0, 0.25);

        let (rest, button) = ext_menu.h_split_bottom(20.0);
        ext_menu = rest;
        let id = self.statics.id("start_discord");
        if self.do_button_menu(
            ui,
            id,
            &localize("Discord"),
            0,
            &button,
            BUTTONFLAG_LEFT,
            None,
            Corners::ALL,
            5.0,
            0.0,
            small,
            None,
        ) != 0
        {
            ctx.client.view_link(&localize("https://ddnet.org/discord"));
        }

        ext_menu = ext_menu.h_split_bottom(5.0).0; // little space
        let (rest, button) = ext_menu.h_split_bottom(20.0);
        ext_menu = rest;
        let id = self.statics.id("start_learn");
        if self.do_button_menu(
            ui,
            id,
            &localize("Learn"),
            0,
            &button,
            BUTTONFLAG_LEFT,
            None,
            Corners::ALL,
            5.0,
            0.0,
            small,
            None,
        ) != 0
        {
            ctx.client.view_link(&localize("https://wiki.ddnet.org/"));
        }

        ext_menu = ext_menu.h_split_bottom(5.0).0; // little space
        let (rest, button) = ext_menu.h_split_bottom(20.0);
        ext_menu = rest;
        let id = self.statics.id("start_tutorial");
        if self.do_button_menu(
            ui,
            id,
            &localize("Tutorial"),
            0,
            &button,
            BUTTONFLAG_LEFT,
            None,
            Corners::ALL,
            5.0,
            0.0,
            small,
            None,
        ) != 0
        {
            self.join_tutorial();
        }

        ext_menu = ext_menu.h_split_bottom(5.0).0; // little space
        let (rest, button) = ext_menu.h_split_bottom(20.0);
        ext_menu = rest;
        let id = self.statics.id("start_website");
        if self.do_button_menu(
            ui,
            id,
            &localize("Website"),
            0,
            &button,
            BUTTONFLAG_LEFT,
            None,
            Corners::ALL,
            5.0,
            0.0,
            small,
            None,
        ) != 0
        {
            ctx.client.view_link("https://ddnet.org/");
        }

        ext_menu = ext_menu.h_split_bottom(5.0).0; // little space
        let (_rest, button) = ext_menu.h_split_bottom(20.0);
        let id = self.statics.id("start_news");
        let news_color = if ctx.config().ui_unread_news != 0 {
            ColorRgba::new(0.0, 1.0, 0.0, 0.25)
        } else {
            small
        };
        if self.do_button_menu(
            ui,
            id,
            &localize("News"),
            0,
            &button,
            BUTTONFLAG_LEFT,
            None,
            Corners::ALL,
            5.0,
            0.0,
            news_color,
            None,
        ) != 0
            || check_hot_key(ui, ctx, KEY_N)
        {
            new_page = PAGE_NEWS;
        }

        let menu = main_view.v_margin(vmargin);
        let mut menu = menu.h_split_bottom(25.0).0;

        let images = ctx.config().cl_show_start_menu_images != 0;

        let (rest, button) = menu.h_split_bottom(40.0);
        menu = rest;
        let id = self.statics.id("start_quit");
        let mut used_escape = false;
        if self.do_button_menu(
            ui,
            id,
            &localize("Quit"),
            0,
            &button,
            BUTTONFLAG_LEFT,
            None,
            Corners::ALL,
            rounding,
            0.5,
            small,
            None,
        ) != 0
            || {
                used_escape = ui.ui.consume_hotkey(HOTKEY_ESCAPE);
                used_escape
            }
            || check_hot_key(ui, ctx, KEY_Q)
        {
            if used_escape
                || (crate::gameclient::current_race_time(ctx) / 60
                    >= ctx.config().cl_confirm_quit_time
                    && ctx.config().cl_confirm_quit_time >= 0)
            {
                self.popup = POPUP_QUIT;
            } else {
                self.pending.push(Pending::Quit);
            }
        }

        menu = menu.h_split_bottom(100.0).0;
        let (rest, button) = menu.h_split_bottom(40.0);
        menu = rest;
        let id = self.statics.id("start_settings");
        if self.do_button_menu(
            ui,
            id,
            &localize("Settings"),
            0,
            &button,
            BUTTONFLAG_LEFT,
            images.then_some("settings"),
            Corners::ALL,
            rounding,
            0.5,
            small,
            None,
        ) != 0
            || check_hot_key(ui, ctx, KEY_S)
        {
            new_page = PAGE_SETTINGS;
        }

        menu = menu.h_split_bottom(5.0).0; // little space
        let (rest, button) = menu.h_split_bottom(40.0);
        menu = rest;
        let local_server_id = self.statics.id("start_local_server");

        let local_server_image = images.then_some("local_server");
        let local_server_running =
            crate::gameclient::with_local_server(ctx, |ls, cx| ls.is_server_running(cx.client));
        if local_server_running {
            // Split in the middle of the label area, the image is rendered on the right
            let image_width = if local_server_image.is_none() {
                0.0
            } else {
                button.h * BUTTON_IMAGE_WIDTH_FACTOR
            };
            let (join_button, stop_button) = button.v_split_left((button.w - image_width) / 2.0);
            if self.do_button_menu(
                ui,
                local_server_id,
                &localize("Join"),
                0,
                &join_button,
                BUTTONFLAG_LEFT,
                None,
                Corners::L,
                rounding,
                0.5,
                ColorRgba::new(0.0, 1.0, 0.0, 0.25),
                None,
            ) != 0
                || check_hot_key(ui, ctx, KEY_J)
            {
                self.pending.push(Pending::ConnectLocalServer);
            }
            let id = self.statics.id("start_stop_server");
            if self.do_button_menu(
                ui,
                id,
                &localize("Stop server"),
                0,
                &stop_button,
                BUTTONFLAG_LEFT,
                local_server_image,
                Corners::R,
                rounding,
                0.5,
                ColorRgba::new(1.0, 0.0, 0.0, 0.25),
                Some(local_server_id),
            ) != 0
                || check_hot_key(ui, ctx, KEY_R)
            {
                self.pending.push(Pending::KillLocalServer);
            }
        } else if self.do_button_menu(
            ui,
            local_server_id,
            &localize("Run server"),
            0,
            &button,
            BUTTONFLAG_LEFT,
            local_server_image,
            Corners::ALL,
            rounding,
            0.5,
            small,
            None,
        ) != 0
            || check_hot_key(ui, ctx, KEY_R)
        {
            self.pending.push(Pending::RunLocalServer(Vec::new()));
        }

        menu = menu.h_split_bottom(5.0).0; // little space
        let (rest, button) = menu.h_split_bottom(40.0);
        menu = rest;
        let id = self.statics.id("start_editor");
        if self.do_button_menu(
            ui,
            id,
            &localize("Editor"),
            0,
            &button,
            BUTTONFLAG_LEFT,
            images.then_some("editor"),
            Corners::ALL,
            rounding,
            0.5,
            small,
            None,
        ) != 0
            || check_hot_key(ui, ctx, KEY_E)
        {
            ctx.client.config_mut().cl_editor = 1;
            self.pending.push(Pending::MouseModeRelative);
        }

        menu = menu.h_split_bottom(5.0).0; // little space
        let (rest, button) = menu.h_split_bottom(40.0);
        menu = rest;
        let id = self.statics.id("start_demos");
        if self.do_button_menu(
            ui,
            id,
            &localize("Demos"),
            0,
            &button,
            BUTTONFLAG_LEFT,
            images.then_some("demos"),
            Corners::ALL,
            rounding,
            0.5,
            small,
            None,
        ) != 0
            || check_hot_key(ui, ctx, KEY_D)
        {
            new_page = PAGE_DEMOS;
        }

        menu = menu.h_split_bottom(5.0).0; // little space
        let (_rest, button) = menu.h_split_bottom(40.0);
        let id = self.statics.id("start_play");
        if self.do_button_menu(
            ui,
            id,
            &localize_ctx("Play", "Start menu"),
            0,
            &button,
            BUTTONFLAG_LEFT,
            images.then_some("play_game"),
            Corners::ALL,
            rounding,
            0.5,
            small,
            None,
        ) != 0
            || ui.ui.consume_hotkey(HOTKEY_ENTER)
            || check_hot_key(ui, ctx, KEY_P)
        {
            let ui_page = ctx.config().ui_page;
            new_page = if (PAGE_INTERNET..=PAGE_FAVORITE_COMMUNITY_5).contains(&ui_page) {
                ui_page
            } else {
                PAGE_INTERNET
            };
        }

        // render version
        let cur_version = main_view.h_split_bottom(45.0).1;
        let cur_version = cur_version.v_split_right(40.0).0;
        let (console_button, cur_version) = cur_version.h_split_top(20.0);
        let cur_version = cur_version.h_split_top(5.0).1;
        let console_button = console_button.v_split_right(40.0).1;
        ui.do_label(
            &cur_version,
            renet_protocol::version::GAME_RELEASE_VERSION,
            14.0,
            TEXTALIGN_MR,
            &LabelProperties::default(),
        );

        ui.text.set_font_preset(FontPreset::IconFont);
        ui.text.set_render_flags(ICON_RENDER_FLAGS);
        let id = self.statics.id("start_console");
        if self.do_button_menu(
            ui,
            id,
            font_icon::TERMINAL,
            0,
            &console_button,
            BUTTONFLAG_LEFT,
            None,
            Corners::ALL,
            5.0,
            0.0,
            ColorRgba::new(0.0, 0.0, 0.0, 0.1),
            None,
        ) != 0
        {
            self.pending.push(Pending::ToggleLocalConsole);
        }
        ui.text.set_render_flags(0);
        ui.text.set_font_preset(FontPreset::DefaultFont);

        let version_update = main_view.h_split_bottom(20.0).1;
        let version_update = version_update.v_margin(vmargin);
        // CONF_AUTOUPDATE is off on Linux; CONF_INFORM_UPDATE is on for
        // release builds of the original.
        if ctx.client.latest_version() != "0" {
            let (version_update, download_button) = version_update.v_split_right(100.0);
            let version_update = version_update.v_split_right(10.0).0;

            let id = self.statics.id("start_download");
            if self.do_button_menu(
                ui,
                id,
                &localize("Download"),
                0,
                &download_button,
                BUTTONFLAG_LEFT,
                None,
                Corners::ALL,
                5.0,
                0.0,
                small,
                None,
            ) != 0
            {
                ctx.client.view_link("https://ddnet.org/downloads/");
            }

            let buf = localize("DDNet %s is out!").replacen("%s", ctx.client.latest_version(), 1);
            let props = super::render::colored(ColorRgba::new(1.0, 0.4, 0.4, 1.0));
            ui.do_label(&version_update, &buf, 14.0, TEXTALIGN_ML, &props);
        }

        if new_page != -1 {
            self.show_start = false;
            self.set_menu_page(ctx, new_page);
        }
    }
}

/// `CMenusStart::CheckHotKey`.
fn check_hot_key(ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, key: i32) -> bool {
    !ui.input.shift_is_pressed()
        && !ui.input.modifier_is_pressed()
        && !ui.input.alt_is_pressed() // no modifier
        && ui.input.key_press(key)
        && !ctx.comps.game_console().is_active()
}
