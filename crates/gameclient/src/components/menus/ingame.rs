//! `menus_ingame.cpp`: the in-game pages of the menus.
//!
//! The touch controls editor of `RenderGame` lives in `touch_editor.rs`.

use renet_client::RECORDER_MANUAL;
use renet_console::console::CLIENT_ID_UNSPECIFIED;
use renet_graphics::{ColorRgba, Corners};
use renet_protocol::game::{TEAM_BLUE, TEAM_GAME, TEAM_RED, TEAM_SPECTATORS};
use renet_ui::{BUTTONFLAG_LEFT, ButtonContainer, UiCtx, UiId, UiRect, font_icon};

use super::{Menus, POPUP_NONE, Pending, PopupCallback};
use crate::component::Ctx;
use crate::components::camera::CameraEnv;
use crate::localization::localize;

/// The function statics of `RenderGame`.
pub struct IngameState {
    disconnect_button: UiId,
    dummy_button: UiId,
    demo_button: UiId,
    spectate_button: UiId,
    join_red_button: UiId,
    join_blue_button: UiId,
    join_game_button: UiId,
    kill_button: UiId,
    pause_button: UiId,
    auto_camera_button: ButtonContainer,
    touch_controls_edit_checkbox: UiId,
    close_button: UiId,
    remote_console_button: UiId,
    local_console_button: UiId,
}

impl Default for IngameState {
    fn default() -> Self {
        IngameState {
            disconnect_button: UiId::new_unique(),
            dummy_button: UiId::new_unique(),
            demo_button: UiId::new_unique(),
            spectate_button: UiId::new_unique(),
            join_red_button: UiId::new_unique(),
            join_blue_button: UiId::new_unique(),
            join_game_button: UiId::new_unique(),
            kill_button: UiId::new_unique(),
            pause_button: UiId::new_unique(),
            auto_camera_button: ButtonContainer::new(),
            touch_controls_edit_checkbox: UiId::new_unique(),
            close_button: UiId::new_unique(),
            remote_console_button: UiId::new_unique(),
            local_console_button: UiId::new_unique(),
        }
    }
}

impl Menus {
    /// `RenderGame`.
    pub(super) fn render_game(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, main_view: UiRect) {
        let st = std::mem::take(&mut self.ingame);
        self.render_game_impl(ui, ctx, main_view, &st);
        self.ingame = st;
    }

    fn render_game_impl(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
        st: &IngameState,
    ) {
        let show_ddrace_buttons = main_view.w > 855.0;
        let touch_controls = ctx.config().cl_touch_controls != 0;
        let (button_bars, main_view) =
            main_view.h_split_top(45.0 + if touch_controls { 35.0 } else { 0.0 });
        button_bars.draw(ui.gfx, self.colors.tabbar_active, Corners::B, 10.0);
        let button_bars = button_bars.margin(10.0);
        let (mut button_bar, button_bars) = button_bars.h_split_top(25.0);
        let mut button_bar2 = UiRect::default();
        if touch_controls {
            let button_bars = button_bars.h_split_top(10.0).1;
            button_bar2 = button_bars.h_split_top(25.0).0;
        }

        let confirm_disconnect_time = ctx.config().cl_confirm_disconnect_time;
        let race_minutes = crate::gameclient::current_race_time(ctx) / 60;
        let confirm_disconnect =
            race_minutes >= confirm_disconnect_time && confirm_disconnect_time >= 0;

        let (bb, button) = button_bar.v_split_right(120.0);
        button_bar = bb;
        if self.do_button_menu_simple(
            ui,
            st.disconnect_button,
            &localize("Disconnect"),
            0,
            &button,
        ) != 0
        {
            let touch_unsaved = Self::touch_controls_unsaved(ctx);
            if confirm_disconnect || touch_unsaved {
                let mut text = String::new();
                if confirm_disconnect {
                    text = localize("Are you sure that you want to disconnect?");
                }
                if touch_unsaved {
                    if !text.is_empty() {
                        text.push_str("\n\n");
                    }
                    text.push_str(&localize(
                        "There's an unsaved change in the touch controls editor, you might want to save it.",
                    ));
                }
                self.popup_confirm(
                    ui.ui,
                    &localize("Disconnect"),
                    &text,
                    &localize("Yes"),
                    &localize("No"),
                    PopupCallback::Disconnect,
                    POPUP_NONE,
                    PopupCallback::Default,
                    POPUP_NONE,
                );
            } else {
                self.pending.push(Pending::Disconnect);
                self.refresh_browser_tab(ctx, true);
            }
        }

        button_bar = button_bar.v_split_right(5.0).0;
        let (bb, button) = button_bar.v_split_right(170.0);
        button_bar = bb;

        if !ctx.client.dummy_allowed() {
            self.do_button_menu_simple(ui, st.dummy_button, &localize("Connect Dummy"), 1, &button);
            ui.do_tooltip(
                st.dummy_button,
                &button,
                &localize("Dummy is not allowed on this server"),
                -1.0,
            );
        } else if ctx.client.dummy_connecting_delayed() {
            self.do_button_menu_simple(ui, st.dummy_button, &localize("Connect Dummy"), 1, &button);
            ui.do_tooltip(st.dummy_button, &button, &localize("Please wait…"), -1.0);
        } else if ctx.client.dummy_connecting() {
            self.do_button_menu_simple(
                ui,
                st.dummy_button,
                &localize("Connecting dummy"),
                1,
                &button,
            );
        } else if self.do_button_menu_simple(
            ui,
            st.dummy_button,
            &if ctx.client.dummy_connected() {
                localize("Disconnect Dummy")
            } else {
                localize("Connect Dummy")
            },
            0,
            &button,
        ) != 0
        {
            if !ctx.client.dummy_connected() {
                ctx.client.dummy_connect();
            } else if confirm_disconnect {
                self.popup_confirm(
                    ui.ui,
                    &localize("Disconnect Dummy"),
                    &localize("Are you sure that you want to disconnect your dummy?"),
                    &localize("Yes"),
                    &localize("No"),
                    PopupCallback::DisconnectDummy,
                    POPUP_NONE,
                    PopupCallback::Default,
                    POPUP_NONE,
                );
            } else {
                ctx.cmds
                    .push_top(|gc, client| client.dummy_disconnect(gc, None));
                self.set_active_ui(ui.ui, ctx, false);
            }
        }

        button_bar = button_bar.v_split_right(5.0).0;
        let (bb, button) = button_bar.v_split_right(140.0);
        button_bar = bb;
        let recording = ctx.client.demo_recorder(RECORDER_MANUAL).is_recording();
        if self.do_button_menu_simple(
            ui,
            st.demo_button,
            &if recording {
                localize("Stop record")
            } else {
                localize("Record demo")
            },
            0,
            &button,
        ) != 0
        {
            if !recording {
                let name = ctx.client.map().base_name().to_owned();
                ctx.client.demo_recorder_start(&name, true, RECORDER_MANUAL);
            } else {
                ctx.client.demo_recorder_stop_keep(RECORDER_MANUAL);
            }
        }

        let mut paused = false;
        let mut spec = false;
        let local_id = ctx.gs.snap.local_client_id;
        if local_id >= 0 {
            paused = ctx.gs.clients[local_id as usize].paused;
            spec = ctx.gs.clients[local_id as usize].spec;
        }

        let local_team = ctx.gs.snap.local_info.map(|i| i.team);
        let team_play = crate::gameclient::is_team_play(ctx.gs);
        let dummy_connecting = ctx.client.dummy_connecting();

        if let Some(team) = local_team
            && ctx.gs.snap.game_info_obj.is_some()
            && !paused
            && !spec
        {
            if team != TEAM_SPECTATORS {
                let (button, bb) = button_bar.v_split_left(120.0);
                button_bar = bb.v_split_left(5.0).1;
                if !dummy_connecting
                    && self.do_button_menu_simple(
                        ui,
                        st.spectate_button,
                        &localize("Spectate"),
                        0,
                        &button,
                    ) != 0
                    && (ctx.config().cl_dummy == 0 || ctx.client.dummy_connected())
                {
                    crate::gameclient::send_switch_team(ctx.client, TEAM_SPECTATORS);
                    self.set_active_ui(ui.ui, ctx, false);
                }
            }

            if team_play {
                if team != TEAM_RED {
                    let (button, bb) = button_bar.v_split_left(100.0);
                    button_bar = bb.v_split_left(5.0).1;
                    if !dummy_connecting
                        && self.do_button_menu_simple(
                            ui,
                            st.join_red_button,
                            &localize("Join red"),
                            0,
                            &button,
                        ) != 0
                    {
                        crate::gameclient::send_switch_team(ctx.client, TEAM_RED);
                        self.set_active_ui(ui.ui, ctx, false);
                    }
                }

                if team != TEAM_BLUE {
                    let (button, bb) = button_bar.v_split_left(100.0);
                    button_bar = bb.v_split_left(5.0).1;
                    if !dummy_connecting
                        && self.do_button_menu_simple(
                            ui,
                            st.join_blue_button,
                            &localize("Join blue"),
                            0,
                            &button,
                        ) != 0
                    {
                        crate::gameclient::send_switch_team(ctx.client, TEAM_BLUE);
                        self.set_active_ui(ui.ui, ctx, false);
                    }
                }
            } else if team != TEAM_GAME {
                let (button, bb) = button_bar.v_split_left(120.0);
                button_bar = bb.v_split_left(5.0).1;
                if !dummy_connecting
                    && self.do_button_menu_simple(
                        ui,
                        st.join_game_button,
                        &localize("Join game"),
                        0,
                        &button,
                    ) != 0
                {
                    crate::gameclient::send_switch_team(ctx.client, TEAM_GAME);
                    self.set_active_ui(ui.ui, ctx, false);
                }
            }

            if team != TEAM_SPECTATORS && (show_ddrace_buttons || !team_play) {
                let (button, bb) = button_bar.v_split_left(65.0);
                button_bar = bb.v_split_left(5.0).1;

                if self.do_button_menu_simple(ui, st.kill_button, &localize("Kill"), 0, &button)
                    != 0
                {
                    crate::gameclient::send_kill(ctx.client);
                    self.set_active_ui(ui.ui, ctx, false);
                }
            }
        }

        if ctx.gs.received_ddnet_player
            && let Some(team) = local_team
            && (show_ddrace_buttons || !team_play)
            && (team != TEAM_SPECTATORS || paused || spec)
        {
            let (button, bb) = button_bar.v_split_left(if !paused && !spec { 65.0 } else { 120.0 });
            button_bar = bb.v_split_left(5.0).1;

            if self.do_button_menu_simple(
                ui,
                st.pause_button,
                &if !paused && !spec {
                    localize("Pause")
                } else {
                    localize("Join game")
                },
                0,
                &button,
            ) != 0
            {
                ctx.client
                    .console
                    .execute_line("say /pause", CLIENT_ID_UNSPECIFIED, true);
                self.set_active_ui(ui.ui, ctx, false);
            }
        }

        if let Some(team) = local_team
            && (team == TEAM_SPECTATORS || paused || spec)
        {
            let (button, bb) = button_bar.v_split_left(32.0);
            button_bar = bb.v_split_left(5.0).1;

            let env =
                CameraEnv::from_ctx_with_tile_buffering(ctx, ui.gfx.is_tile_buffering_enabled());
            let cfg = ctx.config().clone();
            let camera = ctx.comps.camera();
            let active = camera.auto_spec_camera
                && camera.spectating_player()
                && camera.can_use_auto_spec_camera(&cfg, &env);
            let enabled = cfg.cl_spec_auto_sync != 0;
            if ui.do_button_font_icon(
                &st.auto_camera_button,
                font_icon::CAMERA,
                if active { 0 } else { 1 },
                &button,
                BUTTONFLAG_LEFT,
                Corners::ALL,
                enabled,
                None,
            ) != 0
            {
                let mut cfg = ctx.config().clone();
                ctx.comps.camera().toggle_auto_spec_camera(&mut cfg, &env);
                let sync = cfg.cl_spec_auto_sync;
                ctx.client.config_mut().cl_spec_auto_sync = sync;
            }
            let cfg = ctx.config().clone();
            let camera = ctx.comps.camera();
            camera.update_auto_spec_camera_tooltip(&cfg, &env);
            let tooltip = camera.auto_spec_camera_tooltip().to_owned();
            ui.do_tooltip(st.auto_camera_button.id(), &button, &tooltip, -1.0);
        }
        let _ = button_bar;

        if touch_controls {
            let (button, bb) = button_bar2.v_split_left(200.0);
            button_bar2 = bb;
            self.touch_controls_edit_checkbox(ui, ctx, st.touch_controls_edit_checkbox, &button);

            let (bb, button) = button_bar2.v_split_right(80.0);
            button_bar2 = bb;
            if self.do_button_menu_simple(ui, st.close_button, &localize("Close"), 0, &button) != 0
            {
                self.set_active_ui(ui.ui, ctx, false);
            }

            button_bar2 = button_bar2.v_split_right(5.0).0;
            let (bb, button) = button_bar2.v_split_right(160.0);
            button_bar2 = bb;
            if self.do_button_menu_simple(
                ui,
                st.remote_console_button,
                &localize("Remote console"),
                0,
                &button,
            ) != 0
            {
                ctx.client.console.execute_line(
                    "toggle_remote_console",
                    CLIENT_ID_UNSPECIFIED,
                    true,
                );
            }

            button_bar2 = button_bar2.v_split_right(5.0).0;
            let (_, button) = button_bar2.v_split_right(120.0);
            if self.do_button_menu_simple(
                ui,
                st.local_console_button,
                &localize("Console"),
                0,
                &button,
            ) != 0
            {
                ctx.client.console.execute_line(
                    "toggle_local_console",
                    CLIENT_ID_UNSPECIFIED,
                    true,
                );
            }
            self.render_touch_controls_editor_page(ui, ctx, main_view);
        }
    }

    /// `RenderIngameHint`.
    pub(super) fn render_ingame_hint(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>) {
        // With touch controls enabled there is a Close button in the menu and usually no Escape key available.
        if ctx.config().cl_touch_controls != 0 {
            return;
        }

        let width = 300.0 * ui.gfx.screen_aspect();
        ui.gfx.map_screen_to_size(width, 300.0);
        ui.text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
        ui.text.text(
            ui.gfx,
            5.0,
            280.0,
            5.0,
            &localize("Menu opened. Press Esc key again to close menu."),
            -1.0,
        );
        ui.map_screen();
    }

    /// `PopupConfirmDisconnect`.
    pub(super) fn popup_confirm_disconnect(&mut self) {
        self.pending.push(Pending::Disconnect);
    }

    /// `PopupConfirmDisconnectDummy`.
    pub(super) fn popup_confirm_disconnect_dummy(&mut self, ctx: &mut Ctx<'_>) {
        ctx.cmds
            .push_top(|gc, client| client.dummy_disconnect(gc, None));
        self.set_active_impl(ctx, false);
    }
}

/// The function statics of `RenderPlayers`, `RenderServerInfo` and
/// `RenderServerInfoMotd`.
pub struct InfoPagesState {
    players_list_box: renet_ui::ListBox,
    /// `s_aPlayerIds[MAX_CLIENTS][4]`.
    player_ids: Vec<[UiId; 4]>,
    /// `&CurrentClient`: the list box item ids.
    client_item_ids: Vec<UiId>,
    copy_button: UiId,
    copy_address_button: renet_ui::ButtonContainer,
    add_fav_button: UiId,
    community_tooltip_button_id: UiId,
    motd_scroll_region: renet_ui::ScrollRegion,
    motd_height: f32,
    motd_last_update_time: i64,
    motd_text_container: renet_text::TextContainerIndex,
}

impl Default for InfoPagesState {
    fn default() -> Self {
        InfoPagesState {
            players_list_box: renet_ui::ListBox::default(),
            player_ids: (0..renet_protocol::system::MAX_CLIENTS as usize)
                .map(|_| std::array::from_fn(|_| UiId::new_unique()))
                .collect(),
            client_item_ids: (0..renet_protocol::system::MAX_CLIENTS as usize)
                .map(|_| UiId::new_unique())
                .collect(),
            copy_button: UiId::new_unique(),
            copy_address_button: renet_ui::ButtonContainer::new(),
            add_fav_button: UiId::new_unique(),
            community_tooltip_button_id: UiId::new_unique(),
            motd_scroll_region: renet_ui::ScrollRegion::new(),
            motd_height: 0.0,
            motd_last_update_time: -1,
            motd_text_container: renet_text::TextContainerIndex::default(),
        }
    }
}

impl Menus {
    /// `RenderPlayers`.
    pub(super) fn render_players(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        use renet_graphics::Vec2 as GVec2;
        use renet_protocol::data::{
            IMAGE_GUIICONS, SPRITE_GUIICON_EMOTICON_MUTE, SPRITE_GUIICON_FRIEND,
            SPRITE_GUIICON_MUTE,
        };
        use renet_text::TEXTALIGN_ML;
        use renet_ui::{BUTTONFLAG_NONE, LabelProperties};

        let mut st = std::mem::take(&mut self.info_pages);
        main_view.draw(ui.gfx, self.colors.tabbar_active, Corners::B, 10.0);

        // list background color
        let player_list = main_view.margin(10.0);
        player_list.draw(
            ui.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.25),
            Corners::ALL,
            10.0,
        );
        let player_list = player_list.margin(10.0);

        // headline
        let (button_bar, player_list) = player_list.h_split_top(34.0);
        let (player, button_bar) = button_bar.v_split_right(231.0);
        ui.do_label(
            &player,
            &localize("Player"),
            24.0,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );

        let gui_icons = ctx.gs.image_textures[IMAGE_GUIICONS as usize];
        let render_icon = |ui: &mut UiCtx<'_>, ctx: &Ctx<'_>, sprite: i32, r: &UiRect| {
            if let Some(rt) = ctx.media.render_tools.borrow().as_ref() {
                rt.render_icon(ui.gfx, gui_icons, sprite, [r.x, r.y, r.w, r.h], None);
            }
        };
        let button_bar = button_bar.h_margin(1.0);
        let width = button_bar.h * 2.0;
        let (button, button_bar) = button_bar.v_split_left(width);
        render_icon(ui, ctx, SPRITE_GUIICON_MUTE, &button);

        let button_bar = button_bar.v_split_left(20.0).1;
        let (button, button_bar) = button_bar.v_split_left(width);
        render_icon(ui, ctx, SPRITE_GUIICON_EMOTICON_MUTE, &button);

        let button_bar = button_bar.v_split_left(20.0).1;
        let (button, _) = button_bar.v_split_left(width);
        render_icon(ui, ctx, SPRITE_GUIICON_FRIEND, &button);

        let local_id = ctx.gs.snap.local_client_id;
        let total_players = ctx
            .gs
            .snap
            .info_by_name
            .iter()
            .flatten()
            .filter(|i| i.client_id != local_id)
            .count();

        st.players_list_box.do_start(
            ui,
            24.0,
            total_players as i32,
            1,
            3,
            -1,
            Some(&player_list),
            true,
            Corners::ALL,
            false,
        );

        let render_config = crate::components::map_layers::render_config(ctx);
        let show_chat_friends = ctx.config().cl_show_chat_friends != 0;
        let mut count = 0;
        for i in 0..renet_protocol::system::MAX_CLIENTS as usize {
            let Some(info) = ctx.gs.snap.info_by_name[i] else {
                continue;
            };
            let index = info.client_id;
            if index == local_id {
                continue;
            }
            let index = index as usize;

            let item = st
                .players_list_box
                .do_next_item(ui, st.client_item_ids[index], false, 5.0);

            count += 1;

            if !item.visible {
                continue;
            }

            let mut row = item.rect;
            if count % 2 == 1 {
                row.draw(
                    ui.gfx,
                    ColorRgba::new(1.0, 1.0, 1.0, 0.25),
                    Corners::ALL,
                    5.0,
                );
            }
            row = row
                .v_split_right(
                    st.players_list_box.scrollbar_width_max()
                        - st.players_list_box.scrollbar_width(),
                )
                .0;
            let (player, r) = row.v_split_right(300.0);
            row = r;

            // player info
            let (button, player) = player.v_split_left(28.0);

            let current = &ctx.gs.clients[index];
            let mut tee_info = current.render_info;
            tee_info.size = button.h;

            if let Some(rt) = ctx.media.render_tools.borrow().as_ref() {
                rt.render_idle_tee_at_center(
                    ui.gfx,
                    &render_config,
                    &tee_info,
                    GVec2::new(button.x + button.h / 2.0, button.y + button.h / 2.0),
                    renet_protocol::game::EMOTE_NORMAL,
                    GVec2::new(1.0, 0.0),
                    1.0,
                );
            }
            let ids = st.player_ids[index];
            ui.do_button_logic(ids[3], 0, &button, BUTTONFLAG_NONE);
            let skin_name = current.skin_name.clone();
            ui.do_tooltip(ids[3], &button, &skin_name, -1.0);

            let player = player.h_split_top(1.5).1;
            let (player, button) = player.v_split_mid(0.0);
            let (button2, r) = row.v_split_right(210.0);
            row = r;

            let name = current.name.clone();
            let clan = current.clan.clone();
            let country = current.country;
            ui.do_label(
                &player,
                &name,
                14.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
            ui.do_label(
                &button,
                &clan,
                14.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );

            ctx.comps.country_flags().render(
                ui.gfx,
                country,
                ColorRgba::new(1.0, 1.0, 1.0, 0.5),
                button2.x,
                button2.y + button2.h / 2.0 - 0.75 * button2.h / 2.0,
                1.5 * button2.h,
                0.75 * button2.h,
            );

            let toggle_rect = |row: &mut UiRect, skip: f32| -> UiRect {
                let r = row.v_split_left(skip).1;
                let (button, r) = r.v_split_left(width);
                *row = r;
                let button = button.v_split_left((width - button.h) / 4.0).1;
                button.v_split_left(button.h).0
            };

            // ignore chat button
            row = row.h_margin(2.0);
            let button = toggle_rect(&mut row, 0.0);
            let friend = ctx.gs.clients[index].friend;
            if show_chat_friends && !friend {
                self.do_button_toggle(ui, ctx, ids[0], 1, &button, false, BUTTONFLAG_LEFT);
            } else {
                let checked = ctx.gs.clients[index].chat_ignore as i32;
                if self.do_button_toggle(ui, ctx, ids[0], checked, &button, true, BUTTONFLAG_LEFT)
                    != 0
                {
                    ctx.gs.clients[index].chat_ignore ^= true;
                }
            }

            // ignore emoticon button
            let button = toggle_rect(&mut row, 30.0);
            if show_chat_friends && !friend {
                self.do_button_toggle(ui, ctx, ids[1], 1, &button, false, BUTTONFLAG_LEFT);
            } else {
                let checked = ctx.gs.clients[index].emoticon_ignore as i32;
                if self.do_button_toggle(ui, ctx, ids[1], checked, &button, true, BUTTONFLAG_LEFT)
                    != 0
                {
                    ctx.gs.clients[index].emoticon_ignore ^= true;
                }
            }

            // friend button
            let button = toggle_rect(&mut row, 10.0);
            if self.do_button_toggle(
                ui,
                ctx,
                ids[2],
                friend as i32,
                &button,
                true,
                BUTTONFLAG_LEFT,
            ) != 0
            {
                let ignore_clan = ctx.config().cl_friends_ignore_clan != 0;
                {
                    let mut friends = ctx.client.friends.borrow_mut();
                    if friend {
                        friends.remove_friend(&name, &clan, ignore_clan);
                    } else {
                        friends.add_friend(&name, &clan, ignore_clan);
                    }
                }
                ctx.client.server_browser_update();
            }
        }

        st.players_list_box.do_end(ui);
        self.info_pages = st;
    }

    /// `RenderServerInfo`.
    pub(super) fn render_server_info(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        use renet_engine::serverinfo::SERVER_FLAG_PASSWORD;
        use renet_engine::serverinfo::Tristate;
        use renet_game::teams::{
            SV_TEAM_ALLOWED, SV_TEAM_FORBIDDEN, SV_TEAM_FORCED_SOLO, SV_TEAM_MANDATORY,
        };
        use renet_text::TEXTALIGN_ML;
        use renet_ui::{BUTTONFLAG_NONE, LabelProperties};

        let mut st = std::mem::take(&mut self.info_pages);
        let font_size_title = 32.0;
        let font_size_body = 20.0;
        let label = |ui: &mut UiCtx<'_>, r: &UiRect, t: &str, size: f32| {
            ui.do_label(r, t, size, TEXTALIGN_ML, &LabelProperties::default());
        };

        let info = ctx.client.server_info().clone();

        main_view.draw(ui.gfx, self.colors.tabbar_active, Corners::B, 10.0);
        let main_view = main_view.margin(10.0);
        let (server_info, motd) = main_view.h_split_mid(10.0);
        let (server_info, game_info) = server_info.v_split_mid(10.0);

        server_info.draw(
            ui.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.25),
            Corners::ALL,
            10.0,
        );
        let server_info = server_info.margin(10.0);

        let (l, server_info) = server_info.h_split_top(font_size_title);
        let server_info = server_info.h_split_top(5.0).1;
        label(ui, &l, &localize("Server info"), font_size_title);

        let (l, server_info) = server_info.h_split_top(font_size_body);
        let server_info = server_info.h_split_top(font_size_body).1;
        label(ui, &l, &info.name, font_size_body);

        let (l, mut server_info) = server_info.h_split_top(font_size_body);
        let addr_buf = format!("{}: {}", localize("Address"), info.address);
        label(ui, &l, &addr_buf, font_size_body);
        let addr_width = ui
            .text
            .text_width(ui.gfx, font_size_body, &addr_buf, None, -1.0, 0);
        let space_width = ui
            .text
            .text_width(ui.gfx, font_size_body, " ", None, -1.0, 0);
        let copy_btn_size = font_size_body;
        if addr_width + space_width + copy_btn_size <= l.w {
            let mut copy_button = l.v_split_left(addr_width + space_width).1;
            copy_button = copy_button.v_split_left(copy_btn_size).0;
            copy_button.y += (copy_button.h - copy_btn_size) / 2.0;
            copy_button.h = copy_btn_size;
            if ui.do_button_font_icon(
                &st.copy_address_button,
                renet_ui::font_icon::COPY,
                0,
                &copy_button,
                BUTTONFLAG_LEFT,
                Corners::ALL,
                true,
                None,
            ) != 0
            {
                ui.input.set_clipboard_text(&info.address);
            }
        }

        if let Some(local_info) = ctx.gs.snap.local_info {
            let (l, r) = server_info.h_split_top(font_size_body);
            server_info = r;
            label(
                ui,
                &l,
                &format!("{}: {}", localize("Ping"), local_info.latency),
                font_size_body,
            );
        }

        let (l, server_info) = server_info.h_split_top(font_size_body);
        label(
            ui,
            &l,
            &format!("{}: {}", localize("Version"), info.version),
            font_size_body,
        );

        let (l, server_info) = server_info.h_split_top(font_size_body);
        label(
            ui,
            &l,
            &format!(
                "{}: {}",
                localize("Password"),
                if info.flags & SERVER_FLAG_PASSWORD != 0 {
                    localize("Yes")
                } else {
                    localize("No")
                }
            ),
            font_size_body,
        );

        let mut server_info = server_info;
        let community = ctx
            .client
            .server_browser
            .borrow()
            .community(&info.community_id)
            .map(|c| (c.id.clone(), c.name.clone()));
        if let Some((community_id, community_name)) = community {
            let (l, r) = server_info.h_split_top(font_size_body);
            server_info = r;
            let buf = format!("{}:", localize("Community"));
            label(ui, &l, &buf, font_size_body);

            if let Some(icon) = self.community_icons.find(&community_id) {
                let width = ui
                    .text
                    .text_width(ui.gfx, font_size_body, &buf, None, -1.0, 0);
                let l = l.v_split_left(width + 8.0).1;
                let l = l.v_split_left(2.0 * l.h).0;
                crate::components::community_icons::CommunityIcons::render(ui.gfx, icon, l, true);
                ui.do_button_logic(st.community_tooltip_button_id, 0, &l, BUTTONFLAG_NONE);
                ui.do_tooltip(st.community_tooltip_button_id, &l, &community_name, -1.0);
            }
        }

        // copy info button
        {
            let (si, button) = server_info.h_split_bottom(20.0);
            let (si, button) = {
                let _ = si;
                button.v_split_right(200.0)
            };
            server_info = si;
            if self.do_button_menu_simple(ui, st.copy_button, &localize("Copy info"), 0, &button)
                != 0
            {
                let text = format!(
                    "{}\nAddress: ddnet://{}\nMy IGN: {}\n",
                    info.name,
                    info.address,
                    crate::gameclient::mask_identity_str(ctx, ctx.client.player_name())
                );
                let text = renet_console::cstr::copy_trunc_str(&text, 256);
                ui.input.set_clipboard_text(&text);
            }
        }

        // favorite checkbox
        {
            let is_favorite = ctx.client.favorites.borrow().is_favorite(info.addrs());
            let (_, button) = server_info.h_split_bottom(20.0);
            if self.do_button_checkbox(
                ui,
                st.add_fav_button,
                &localize("Favorite"),
                is_favorite != Tristate::None,
                &button,
            ) != 0
            {
                let mut fav = ctx.client.favorites.borrow_mut();
                if is_favorite != Tristate::None {
                    fav.remove(info.addrs());
                } else {
                    fav.add(info.addrs());
                }
            }
        }

        game_info.draw(
            ui.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.25),
            Corners::ALL,
            10.0,
        );
        let game_info = game_info.margin(10.0);

        let (l, game_info) = game_info.h_split_top(font_size_title);
        let game_info = game_info.h_split_top(5.0).1;
        label(ui, &l, &localize("Game info"), font_size_title);

        let (l, game_info) = game_info.h_split_top(font_size_body);
        label(
            ui,
            &l,
            &format!("{}: {}", localize("Game type"), info.game_type),
            font_size_body,
        );

        let (l, mut game_info) = game_info.h_split_top(font_size_body);
        label(
            ui,
            &l,
            &format!("{}: {}", localize("Map"), info.map),
            font_size_body,
        );

        if let Some(obj) = ctx.gs.snap.game_info_obj {
            if obj.score_limit != 0 {
                let (l, r) = game_info.h_split_top(font_size_body);
                game_info = r;
                label(
                    ui,
                    &l,
                    &format!("{}: {}", localize("Score limit"), obj.score_limit),
                    font_size_body,
                );
            }

            if obj.time_limit != 0 {
                let (l, r) = game_info.h_split_top(font_size_body);
                game_info = r;
                label(
                    ui,
                    &l,
                    &localize("Time limit: %d min").replacen("%d", &obj.time_limit.to_string(), 1),
                    font_size_body,
                );
            }

            if obj.round_current != 0 && obj.round_num != 0 {
                let (l, r) = game_info.h_split_top(font_size_body);
                game_info = r;
                label(
                    ui,
                    &l,
                    &localize("Round %d/%d")
                        .replacen("%d", &obj.round_current.to_string(), 1)
                        .replacen("%d", &obj.round_num.to_string(), 1),
                    font_size_body,
                );
            }
        }

        if ctx.gs.game_info.ddrace_team {
            let cfg = ctx.config();
            let team_mode = match cfg.sv_team {
                SV_TEAM_FORBIDDEN => crate::localization::localize_ctx("forbidden", "Team status"),
                SV_TEAM_ALLOWED => {
                    if cfg.sv_solo_server != 0 {
                        crate::localization::localize_ctx("solo", "Team status")
                    } else {
                        crate::localization::localize_ctx("allowed", "Team status")
                    }
                }
                SV_TEAM_MANDATORY => crate::localization::localize_ctx("required", "Team status"),
                SV_TEAM_FORCED_SOLO => crate::localization::localize_ctx("solo", "Team status"),
                _ => panic!("unknown team mode"),
            };
            let min_team_size = crate::gameclient::min_team_size(ctx);
            let max_team_size = crate::gameclient::max_team_size(ctx);
            let default_min = renet_console::Config::default().sv_min_team_size;
            let default_max = renet_console::Config::default().sv_max_team_size;
            let sv_team = ctx.config().sv_team;
            let minimum = crate::localization::localize_ctx("minimum", "Team size");
            let maximum = crate::localization::localize_ctx("maximum", "Team size");
            let teams = localize("Teams");
            let text = if (sv_team == SV_TEAM_ALLOWED || sv_team == SV_TEAM_MANDATORY)
                && (min_team_size != default_min || max_team_size != default_max)
            {
                if min_team_size != default_min && max_team_size != default_max {
                    format!(
                        "{teams}: {team_mode} ({minimum} {min_team_size}, {maximum} {max_team_size})"
                    )
                } else if min_team_size != default_min {
                    format!("{teams}: {team_mode} ({minimum} {min_team_size})")
                } else {
                    format!("{teams}: {team_mode} ({maximum} {max_team_size})")
                }
            } else {
                format!("{teams}: {team_mode}")
            };
            let (l, r) = game_info.h_split_top(font_size_body);
            game_info = r;
            label(ui, &l, &text, font_size_body);
        }

        let (l, _) = game_info.h_split_top(font_size_body);
        label(
            ui,
            &l,
            &format!(
                "{}: {}/{}",
                localize("Players"),
                ctx.gs.snap.num_players,
                info.max_clients
            ),
            font_size_body,
        );

        self.render_server_info_motd(ui, ctx, motd, &mut st);
        self.info_pages = st;
    }

    /// `RenderServerInfoMotd`.
    fn render_server_info_motd(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        motd: UiRect,
        st: &mut InfoPagesState,
    ) {
        use renet_text::TEXTALIGN_ML;
        use renet_ui::{LabelProperties, ScrollRegionParams};

        let motd_font_size = 16.0;
        motd.draw(
            ui.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.25),
            Corners::ALL,
            10.0,
        );
        let motd = motd.margin(10.0);

        let (motd_header, motd) = motd.h_split_top(2.0 * motd_font_size);
        let mut motd = motd.h_split_top(5.0).1;
        ui.do_label(
            &motd_header,
            &localize("MOTD"),
            2.0 * motd_font_size,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );

        let (server_motd, update_time) = {
            let m = ctx.comps.motd();
            let m = m
                .as_any_mut()
                .downcast_mut::<crate::components::motd::Motd>()
                .expect("motd");
            (m.server_motd().to_owned(), m.server_motd_update_time())
        };
        if server_motd.is_empty() {
            return;
        }

        let params = ScrollRegionParams {
            scroll_unit: 5.0 * motd_font_size,
            ..ScrollRegionParams::default()
        };
        st.motd_scroll_region.begin(ui, &mut motd, Some(&params));

        if !st.motd_text_container.valid()
            || st.motd_last_update_time == -1
            || st.motd_last_update_time != update_time
        {
            let mut cursor = renet_text::TextCursor::default();
            cursor.font_size = motd_font_size;
            cursor.line_width = motd.w;
            ui.text.recreate_text_container(
                ui.gfx,
                &mut st.motd_text_container,
                &mut cursor,
                &server_motd,
                None,
            );
            st.motd_height = cursor.height();
            st.motd_last_update_time = update_time;
        }

        let (motd_text_area, _) = motd.h_split_top(st.motd_height);
        st.motd_scroll_region.add_rect(&motd_text_area, false);

        if st.motd_text_container.valid() {
            ui.text.render_text_container_at(
                ui.gfx,
                &st.motd_text_container,
                renet_text::DEFAULT_TEXT_COLOR,
                renet_text::DEFAULT_TEXT_OUTLINE_COLOR,
                motd_text_area.x,
                motd_text_area.y,
            );
        }

        st.motd_scroll_region.end(ui);
    }
}

/// `EServerControlTab`.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum ServerControlTab {
    #[default]
    Settings,
    KickVote,
    SpecVote,
}

/// The call vote and network page members and statics.
pub struct ControlPagesState {
    control_page: ServerControlTab,
    /// `m_FilterInput`.
    filter_input: renet_ui::LineInput,
    callvote_selected_option: i32,
    callvote_selected_player: i32,
    /// `m_CallvoteReasonInput`.
    callvote_reason_input: renet_ui::LineInput,
    server_list_box: renet_ui::ListBox,
    kick_list_box: renet_ui::ListBox,
    option_ids: Vec<UiId>,
    player_item_ids: Vec<UiId>,
    tab_buttons: [UiId; 3],
    call_vote_button: UiId,
    cancel_queued_vote_button: UiId,
    force_vote_button: UiId,
    remove_vote_button: UiId,
    add_vote_button: UiId,
    vote_description_input: renet_ui::LineInput,
    vote_command_input: renet_ui::LineInput,
    internet_button: UiId,
    lan_button: UiId,
    favorites_button: UiId,
    favorite_community_buttons: [UiId; 5],
}

impl Default for ControlPagesState {
    fn default() -> Self {
        ControlPagesState {
            control_page: ServerControlTab::Settings,
            filter_input: renet_ui::LineInput::with_size(64),
            callvote_selected_option: 0,
            callvote_selected_player: 0,
            callvote_reason_input: renet_ui::LineInput::with_size(16),
            server_list_box: renet_ui::ListBox::default(),
            kick_list_box: renet_ui::ListBox::default(),
            option_ids: Vec::new(),
            player_item_ids: (0..renet_protocol::system::MAX_CLIENTS)
                .map(|_| UiId::new_unique())
                .collect(),
            tab_buttons: std::array::from_fn(|_| UiId::new_unique()),
            call_vote_button: UiId::new_unique(),
            cancel_queued_vote_button: UiId::new_unique(),
            force_vote_button: UiId::new_unique(),
            remove_vote_button: UiId::new_unique(),
            add_vote_button: UiId::new_unique(),
            vote_description_input: renet_ui::LineInput::with_size(64),
            vote_command_input: renet_ui::LineInput::with_size(512),
            internet_button: UiId::new_unique(),
            lan_button: UiId::new_unique(),
            favorites_button: UiId::new_unique(),
            favorite_community_buttons: std::array::from_fn(|_| UiId::new_unique()),
        }
    }
}

/// `str_utf8_find_nocase(haystack, needle) != nullptr`.
fn find_nocase(haystack: &str, needle: &str) -> bool {
    renet_engine::strutil::utf8_find_nocase(haystack.as_bytes(), needle.as_bytes()).is_some()
}

fn menu_button_width(ui: &mut UiCtx<'_>, label: &str, min_w: f32, button_h: f32) -> f32 {
    let v_margin = if button_h >= 20.0 { 4.0 } else { 2.0 };
    let font_size = (button_h - v_margin).max(1.0) * renet_ui::FONTMOD_HEIGHT;
    let text_w = ui.text.text_width(ui.gfx, font_size, label, None, -1.0, 0);
    (text_w + 20.0).max(min_w)
}

impl Menus {
    /// `RenderServerControlServer`.
    fn render_server_control_server(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        st: &mut ControlPagesState,
        main_view: UiRect,
        update_scroll: bool,
    ) -> bool {
        use renet_text::TEXTALIGN_ML;
        use renet_ui::LabelProperties;

        let options = ctx.comps.voting().options.clone();
        while st.option_ids.len() < options.len() {
            st.option_ids.push(UiId::new_unique());
        }
        let filter = st.filter_input.string().to_owned();
        let mut indices = Vec::new();
        let mut selected = -1;
        let mut total_shown = 0;
        for (i, desc) in options.iter().enumerate() {
            if !filter.is_empty() && !find_nocase(desc, &filter) {
                continue;
            }
            if i as i32 == st.callvote_selected_option {
                selected = total_shown;
            }
            total_shown += 1;
        }

        st.server_list_box.do_start(
            ui,
            19.0,
            total_shown,
            1,
            3,
            selected,
            Some(&main_view),
            true,
            Corners::ALL,
            false,
        );

        for (i, desc) in options.iter().enumerate() {
            if !filter.is_empty() && !find_nocase(desc, &filter) {
                continue;
            }
            indices.push(i as i32);

            let item = st
                .server_list_box
                .do_next_item(ui, st.option_ids[i], false, 5.0);
            if !item.visible {
                continue;
            }

            let label = item.rect.v_margin(2.0);
            ui.do_label(
                &label,
                desc,
                13.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
        }

        let selected = st.server_list_box.do_end(ui);
        if update_scroll {
            st.server_list_box.scroll_to_selected();
        }
        st.callvote_selected_option = if selected != -1 {
            indices[selected as usize]
        } else {
            -1
        };
        st.server_list_box.was_item_activated()
    }

    /// `RenderServerControlKick`.
    fn render_server_control_kick(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        st: &mut ControlPagesState,
        main_view: UiRect,
        filter_spectators: bool,
        update_scroll: bool,
    ) -> bool {
        use renet_graphics::Vec2 as GVec2;
        use renet_text::TEXTALIGN_ML;
        use renet_ui::LabelProperties;

        let filter = st.filter_input.string().to_owned();
        let local_id = ctx.gs.snap.local_client_id;
        let mut selected = -1;
        let mut player_ids = Vec::new();
        for info in ctx.gs.snap.info_by_name.iter().flatten() {
            let index = info.client_id;
            if index == local_id || (filter_spectators && info.team == TEAM_SPECTATORS) {
                continue;
            }

            if !find_nocase(&ctx.gs.clients[index as usize].name, &filter) {
                continue;
            }

            if st.callvote_selected_player == index {
                selected = player_ids.len() as i32;
            }
            player_ids.push(index);
        }

        st.kick_list_box.do_start(
            ui,
            24.0,
            player_ids.len() as i32,
            1,
            3,
            selected,
            Some(&main_view),
            true,
            Corners::ALL,
            false,
        );

        let render_config = crate::components::map_layers::render_config(ctx);
        for (i, &id) in player_ids.iter().enumerate() {
            // `&aPlayerIds[i]`: the id of the list position
            let item = st
                .kick_list_box
                .do_next_item(ui, st.player_item_ids[i], false, 5.0);
            if !item.visible {
                continue;
            }

            let (tee_rect, label) = item.rect.v_split_left(item.rect.h);

            let mut tee_info = ctx.gs.clients[id as usize].render_info;
            tee_info.size = tee_rect.h;

            if let Some(rt) = ctx.media.render_tools.borrow().as_ref() {
                rt.render_idle_tee_at_center(
                    ui.gfx,
                    &render_config,
                    &tee_info,
                    GVec2::new(
                        tee_rect.x + tee_info.size / 2.0,
                        tee_rect.y + tee_info.size / 2.0,
                    ),
                    renet_protocol::game::EMOTE_NORMAL,
                    GVec2::new(1.0, 0.0),
                    1.0,
                );
            }

            let name = ctx.gs.clients[id as usize].name.clone();
            ui.do_label(
                &label,
                &name,
                16.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
        }

        let selected = st.kick_list_box.do_end(ui);
        if update_scroll {
            st.kick_list_box.scroll_to_selected();
        }
        st.callvote_selected_player = if selected != -1 {
            player_ids[selected as usize]
        } else {
            -1
        };
        st.kick_list_box.was_item_activated()
    }

    /// Whether `m_apPlayerInfos[CallvoteSelectedPlayer]` exists.
    fn callvote_player_valid(ctx: &Ctx<'_>, player: i32) -> bool {
        player >= 0
            && player < renet_protocol::system::MAX_CLIENTS
            && ctx.gs.snap.player_infos[player as usize].is_some()
    }

    /// `RenderServerControl`.
    pub(super) fn render_server_control(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        use renet_console::keys::KEY_R;
        use renet_text::TEXTALIGN_ML;
        use renet_ui::{LabelProperties, ProgressSpinnerProperties};

        let mut st = std::mem::take(&mut self.control_pages);

        // render background
        let (bottom, main_view) = main_view.h_split_top(20.0);
        bottom.draw(ui.gfx, self.colors.tabbar_active, Corners::NONE, 0.0);
        let (tab_bar, main_view) = main_view.h_split_top(20.0);
        main_view.draw(ui.gfx, self.colors.tabbar_active, Corners::B, 10.0);
        let mut main_view = main_view.margin(10.0);

        let rcon_authed = ctx.client.rcon_authed();
        let mut rcon_extension = UiRect::default();
        if rcon_authed {
            (main_view, rcon_extension) = main_view.h_split_bottom(90.0);
        }

        // tab bar
        let (button, tab_bar) = tab_bar.v_split_left(tab_bar.w / 3.0);
        if self.do_button_menu_tab(
            ui,
            st.tab_buttons[0],
            &localize("Change settings"),
            st.control_page == ServerControlTab::Settings,
            &button,
            Corners::NONE,
            None,
            None,
            None,
            None,
            10.0,
        ) != 0
        {
            st.control_page = ServerControlTab::Settings;
        }

        let (button, tab_bar) = tab_bar.v_split_mid(0.0);
        if self.do_button_menu_tab(
            ui,
            st.tab_buttons[1],
            &localize("Kick player"),
            st.control_page == ServerControlTab::KickVote,
            &button,
            Corners::NONE,
            None,
            None,
            None,
            None,
            10.0,
        ) != 0
        {
            st.control_page = ServerControlTab::KickVote;
        }

        if self.do_button_menu_tab(
            ui,
            st.tab_buttons[2],
            &localize("Move player to spectators"),
            st.control_page == ServerControlTab::SpecVote,
            &tab_bar,
            Corners::NONE,
            None,
            None,
            None,
            None,
            10.0,
        ) != 0
        {
            st.control_page = ServerControlTab::SpecVote;
        }

        // render page
        if let Some(restored) = ctx.gs.vote_ext.restored_reason.take() {
            st.callvote_reason_input.set(&restored);
            st.callvote_reason_input.set_cursor_offset(restored.len());
        }
        let (main_view, bottom) = main_view.h_split_bottom(super::BUTTON_HEIGHT + 5.0 * 2.0);
        let bottom = bottom.h_margin(5.0);
        let bottom = bottom.h_split_top(5.0).1;

        // render quick search
        let bottom = bottom.v_split_left(5.0).1;
        let (quick_search, bottom) = bottom.v_split_left(250.0);
        if self.control_page_opening {
            self.control_page_opening = false;
            ui.ui.set_active_item(Some(st.filter_input.id()));
            st.filter_input.select_all();
        }
        let hotkey_enabled = !ui.ui.is_popup_open() && !ctx.comps.game_console().is_active();
        let searching =
            ui.do_edit_box_search(&st.filter_input, &quick_search, 14.0, hotkey_enabled);

        // vote menu
        let call = match st.control_page {
            ServerControlTab::Settings => {
                self.render_server_control_server(ui, ctx, &mut st, main_view, searching)
            }
            ServerControlTab::KickVote => {
                self.render_server_control_kick(ui, ctx, &mut st, main_view, false, searching)
            }
            ServerControlTab::SpecVote => {
                self.render_server_control_kick(ui, ctx, &mut st, main_view, true, searching)
            }
        };

        // call vote
        let bottom = bottom.v_split_right(10.0).0;
        let queue_active = ctx.gs.extented.vote_queue != 0 && ctx.comps.voting().is_voting();
        let call_label = if queue_active {
            localize("Queue vote")
        } else {
            localize("Call vote")
        };
        let call_w = menu_button_width(ui, &call_label, 120.0, bottom.h);
        let (mut bottom, button) = bottom.v_split_right(call_w);

        if self.do_button_menu_simple(ui, st.call_vote_button, &call_label, 0, &button) != 0
            || call
        {
            let reason = st.callvote_reason_input.string().to_owned();
            match st.control_page {
                ServerControlTab::Settings => {
                    let voting = ctx.comps.voting.take().expect("voting busy");
                    if let Some(desc) = voting.option_description(st.callvote_selected_option) {
                        let desc = desc.to_owned();
                        if queue_active {
                            ctx.gs.vote_ext.enqueue(renet_extented::QueuedVote {
                                kind: renet_extented::VoteCallKind::Option,
                                value: desc.clone(),
                                reason: reason.clone(),
                                display_label: desc,
                            });
                        } else {
                            voting.callvote_option(
                                ctx,
                                st.callvote_selected_option,
                                &reason,
                                false,
                            );
                            ctx.gs.vote_ext.record_call_attempt(&reason);
                        }
                        if ctx.config().ui_close_window_after_changing_setting != 0 {
                            self.set_active_ui(ui.ui, ctx, false);
                        }
                    }
                    ctx.comps.voting = Some(voting);
                }
                ServerControlTab::KickVote | ServerControlTab::SpecVote => {
                    let is_spec = st.control_page == ServerControlTab::SpecVote;
                    let pid = st.callvote_selected_player;
                    if Self::callvote_player_valid(ctx, pid) {
                        if queue_active {
                            let name = ctx.gs.clients[pid as usize].name.clone();
                            let kind = if is_spec {
                                renet_extented::VoteCallKind::Spectate
                            } else {
                                renet_extented::VoteCallKind::Kick
                            };
                            let prefix = if is_spec {
                                localize("Move to spectators")
                            } else {
                                localize("Kick")
                            };
                            ctx.gs.vote_ext.enqueue(renet_extented::QueuedVote {
                                kind,
                                value: pid.to_string(),
                                reason: reason.clone(),
                                display_label: format!("{prefix}: {name}"),
                            });
                        } else {
                            if is_spec {
                                crate::components::voting::Voting::callvote_spectate(
                                    ctx, pid, &reason, false,
                                );
                            } else {
                                crate::components::voting::Voting::callvote_kick(
                                    ctx, pid, &reason, false,
                                );
                            }
                            ctx.gs.vote_ext.record_call_attempt(&reason);
                        }
                        self.set_active_ui(ui.ui, ctx, false);
                    }
                }
            }
            st.callvote_reason_input.clear();
        }

        if ctx.gs.vote_ext.queued.is_some() {
            let cancel_label = localize("Cancel queue");
            let cancel_w = menu_button_width(ui, &cancel_label, 100.0, bottom.h);
            let bottom_after_gap = bottom.v_split_right(10.0).0;
            let (rest, cancel_rect) = bottom_after_gap.v_split_right(cancel_w);
            bottom = rest;
            if self.do_button_menu_simple(
                ui,
                st.cancel_queued_vote_button,
                &cancel_label,
                0,
                &cancel_rect,
            ) != 0
            {
                ctx.gs.vote_ext.cancel();
            }
        }

        // render kick reason
        let reason_gap = if bottom.w >= 220.0 {
            20.0
        } else {
            10.0_f32.min(bottom.w.max(0.0))
        };
        let bottom = bottom.v_split_right(reason_gap).0;
        let reason_w = 200.0_f32.min(bottom.w.max(0.0));
        let (mut bottom, reason) = bottom.v_split_right(reason_w);
        let label = localize("Reason:");
        ui.do_label(
            &reason,
            &label,
            14.0,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );
        let w = ui.text.text_width(ui.gfx, 14.0, &label, None, -1.0, 0);
        let reason = reason.v_split_left((w + 10.0).min(reason.w)).1;
        if ui.input.key_press(KEY_R) && ui.input.modifier_is_pressed() {
            ui.ui.set_active_item(Some(st.callvote_reason_input.id()));
            st.callvote_reason_input.select_all();
        }
        ui.do_edit_box(&st.callvote_reason_input, &reason, 14.0, Corners::ALL, &[]);

        // vote option loading indicator
        if st.control_page == ServerControlTab::Settings && ctx.comps.voting().receiving_options {
            let b = bottom.v_split_left(20.0).1;
            let (spinner, b) = b.v_split_left(16.0);
            let b = b.v_split_left(5.0).1;
            let loading_label = b.v_split_right(10.0).0;
            ui.render_progress_spinner(
                spinner.center(),
                8.0,
                &ProgressSpinnerProperties::default(),
            );
            ui.do_label(
                &loading_label,
                &localize("Loading…"),
                14.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
        }

        // extended features (only available when authed in rcon)
        if rcon_authed {
            // background
            let r = rcon_extension.h_split_top(10.0).1;
            let (b, r) = r.h_split_top(20.0);
            bottom = b;
            let mut rcon_extension = r.h_split_top(5.0).1;

            // force vote
            let b = bottom.v_split_left(5.0).1;
            let (button, b) = b.v_split_left(120.0);
            bottom = b;

            if self.do_button_menu_simple(
                ui,
                st.force_vote_button,
                &localize("Force vote"),
                0,
                &button,
            ) != 0
            {
                let reason = st.callvote_reason_input.string().to_owned();
                match st.control_page {
                    ServerControlTab::Settings => {
                        let voting = ctx.comps.voting.take().expect("voting busy");
                        voting.callvote_option(ctx, st.callvote_selected_option, &reason, true);
                        ctx.comps.voting = Some(voting);
                    }
                    ServerControlTab::KickVote => {
                        if Self::callvote_player_valid(ctx, st.callvote_selected_player) {
                            crate::components::voting::Voting::callvote_kick(
                                ctx,
                                st.callvote_selected_player,
                                &reason,
                                true,
                            );
                            self.set_active_ui(ui.ui, ctx, false);
                        }
                    }
                    ServerControlTab::SpecVote => {
                        if Self::callvote_player_valid(ctx, st.callvote_selected_player) {
                            crate::components::voting::Voting::callvote_spectate(
                                ctx,
                                st.callvote_selected_player,
                                &reason,
                                true,
                            );
                            self.set_active_ui(ui.ui, ctx, false);
                        }
                    }
                }
                st.callvote_reason_input.clear();
            }

            if st.control_page == ServerControlTab::Settings {
                // remove vote
                let b = bottom.v_split_right(10.0).0;
                let (_, button) = b.v_split_right(120.0);
                if self.do_button_menu_simple(
                    ui,
                    st.remove_vote_button,
                    &localize("Remove"),
                    0,
                    &button,
                ) != 0
                {
                    let voting = ctx.comps.voting.take().expect("voting busy");
                    voting.removevote_option(ctx, st.callvote_selected_option);
                    ctx.comps.voting = Some(voting);
                }

                // add vote
                let (b, r) = rcon_extension.h_split_top(20.0);
                rcon_extension = r;
                let b = b.v_split_left(5.0).1;
                let (button, b) = b.v_split_left(250.0);
                ui.do_label(
                    &button,
                    &localize("Vote description:"),
                    14.0,
                    TEXTALIGN_ML,
                    &LabelProperties::default(),
                );

                let button = b.v_split_left(20.0).1;
                ui.do_label(
                    &button,
                    &localize("Vote command:"),
                    14.0,
                    TEXTALIGN_ML,
                    &LabelProperties::default(),
                );

                let (b, _) = rcon_extension.h_split_top(20.0);
                let b = b.v_split_right(10.0).0;
                let (b, button) = b.v_split_right(120.0);
                if self.do_button_menu_simple(ui, st.add_vote_button, &localize("Add"), 0, &button)
                    != 0
                    && !st.vote_description_input.is_empty()
                    && !st.vote_command_input.is_empty()
                {
                    let desc = st.vote_description_input.string().to_owned();
                    let cmd = st.vote_command_input.string().to_owned();
                    crate::components::voting::Voting::addvote_option(ctx, &desc, &cmd);
                }

                let b = b.v_split_left(5.0).1;
                let (button, b) = b.v_split_left(250.0);
                ui.do_edit_box(&st.vote_description_input, &button, 14.0, Corners::ALL, &[]);

                let button = b.v_margin(20.0);
                ui.do_edit_box(&st.vote_command_input, &button, 14.0, Corners::ALL, &[]);
            }
        }

        self.control_pages = st;
    }

    /// `RenderInGameNetwork`.
    pub(super) fn render_ingame_network(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        use renet_console::keys::{KEY_LEFT, KEY_RIGHT};
        use renet_text::{
            FontPreset, TEXT_RENDER_FLAG_NO_OVERSIZE, TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT,
            TEXT_RENDER_FLAG_NO_X_BEARING, TEXT_RENDER_FLAG_NO_Y_BEARING,
            TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH,
        };

        let st = std::mem::take(&mut self.control_pages);
        main_view.draw(ui.gfx, self.colors.tabbar_active, Corners::B, 10.0);

        let (mut tab_bar, main_view) = main_view.h_split_top(24.0);

        let ui_page = ctx.config().ui_page;
        let mut new_page = ui_page;

        ui.text.set_font_preset(FontPreset::IconFont);
        ui.text.set_render_flags(
            TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                | TEXT_RENDER_FLAG_NO_X_BEARING
                | TEXT_RENDER_FLAG_NO_Y_BEARING
                | TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT
                | TEXT_RENDER_FLAG_NO_OVERSIZE,
        );

        let tabs = [
            (
                st.internet_button,
                font_icon::EARTH_AMERICAS,
                super::PAGE_INTERNET,
                "Internet",
            ),
            (
                st.lan_button,
                font_icon::NETWORK_WIRED,
                super::PAGE_LAN,
                "LAN",
            ),
            (
                st.favorites_button,
                font_icon::STAR,
                super::PAGE_FAVORITES,
                "Favorites",
            ),
        ];
        for (id, icon, page, tooltip) in tabs {
            let (button, rest) = tab_bar.v_split_left(75.0);
            tab_bar = rest;
            if self.do_button_menu_tab(
                ui,
                id,
                icon,
                ui_page == page,
                &button,
                Corners::NONE,
                None,
                None,
                None,
                None,
                10.0,
            ) != 0
            {
                new_page = page;
            }
            ui.do_tooltip(id, &button, &localize(tooltip), -1.0);
        }

        let (favorite_community_ids, favorite_communities): (Vec<String>, Vec<String>) = {
            let sb = ctx.client.server_browser.borrow();
            let all = sb.communities();
            sb.favorite_communities()
                .into_iter()
                .map(|i| (all[i].id.clone(), all[i].name.clone()))
                .unzip()
        };
        let max_page = super::PAGE_FAVORITES + favorite_communities.len() as i32;
        if !ui.ui.is_popup_open()
            && renet_ui::LineInput::active_input().is_none()
            && (super::PAGE_INTERNET..=max_page).contains(&ui_page)
            && (super::PAGE_INTERNET..=super::PAGE_FAVORITE_COMMUNITY_5).contains(&self.menu_page)
        {
            if ui.input.key_press(KEY_RIGHT) {
                new_page = ui_page + 1;
                if new_page > max_page {
                    new_page = super::PAGE_INTERNET;
                }
            }
            if ui.input.key_press(KEY_LEFT) {
                new_page = ui_page - 1;
                if new_page < super::PAGE_INTERNET {
                    new_page = max_page;
                }
            }
        }

        for (index, name) in favorite_communities.iter().enumerate().take(5) {
            let (button, rest) = tab_bar.v_split_left(75.0);
            tab_bar = rest;
            let page = super::PAGE_FAVORITE_COMMUNITY_1 + index as i32;
            let icon = self
                .community_icons
                .find(&favorite_community_ids[index])
                .cloned();
            if self.do_button_menu_tab_icon(
                ui,
                st.favorite_community_buttons[index],
                font_icon::ELLIPSIS,
                ui_page == page,
                &button,
                Corners::NONE,
                None,
                None,
                None,
                None,
                10.0,
                icon.as_ref(),
            ) != 0
            {
                new_page = page;
            }
            ui.do_tooltip(st.favorite_community_buttons[index], &button, name, -1.0);
        }

        ui.text.set_render_flags(0);
        ui.text.set_font_preset(FontPreset::DefaultFont);

        self.control_pages = st;
        if new_page != ui_page {
            self.set_menu_page(ctx, new_page);
        }

        self.render_serverbrowser(ui, ctx, main_view);
    }
}

/// The function statics of `RenderGhost`.
pub struct GhostPageState {
    col_ids: [UiId; 5],
    selected_index: i32,
    list_box: renet_ui::ListBox,
    reload_button: ButtonContainer,
    directory_button: UiId,
    activate_all: UiId,
    ghost_button: UiId,
    delete_button: UiId,
    save_button: UiId,
}

impl Default for GhostPageState {
    fn default() -> Self {
        GhostPageState {
            col_ids: std::array::from_fn(|_| UiId::new_unique()),
            selected_index: 0,
            list_box: renet_ui::ListBox::default(),
            reload_button: ButtonContainer::new(),
            directory_button: UiId::new_unique(),
            activate_all: UiId::new_unique(),
            ghost_button: UiId::new_unique(),
            delete_button: UiId::new_unique(),
            save_button: UiId::new_unique(),
        }
    }
}

impl Menus {
    /// `RenderGhost`.
    pub(super) fn render_ghost(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        let mut st = std::mem::take(&mut self.ghost_page);
        let mut ghost = ctx.comps.ghost.take().expect("ghost busy");
        self.render_ghost_impl(ui, ctx, main_view, &mut st, &mut ghost);
        ctx.comps.ghost = Some(ghost);
        self.ghost_page = st;
    }

    fn render_ghost_impl(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
        st: &mut GhostPageState,
        ghost: &mut crate::components::ghost::Ghost,
    ) {
        use crate::components::ghost::{
            GHOST_DIR, GHOST_SORT_DATE, GHOST_SORT_NAME, GHOST_SORT_NONE, GHOST_SORT_TIME,
        };
        use renet_console::keys::{KEY_F5, KEY_R};
        use renet_graphics::QuadItem;
        use renet_protocol::data::SPRITE_OOP;
        use renet_text::TEXTALIGN_ML;
        use renet_ui::LabelProperties;

        // render background
        main_view.draw(ui.gfx, self.colors.tabbar_active, Corners::B, 10.0);

        let main_view = main_view.h_split_top(10.0).1;
        let main_view = main_view.h_split_bottom(5.0).0;
        let main_view = main_view.v_split_left(5.0).1;
        let main_view = main_view.v_split_right(5.0).0;

        let (headers, view) = main_view.h_split_top(17.0);
        let (view, status) = view.h_split_bottom(28.0);

        // split of the scrollbar
        headers.draw(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 0.25), Corners::T, 5.0);
        let mut headers = headers.v_split_right(20.0).0;

        const COL_ACTIVE: i32 = 0;
        const COL_NAME: i32 = 1;
        const COL_TIME: i32 = 2;
        const COL_DATE: i32 = 3;
        // (caption, id, sort, width)
        let cols: [(&str, i32, i32, f32); 5] = [
            ("", -1, GHOST_SORT_NONE, 2.0),
            ("", COL_ACTIVE, GHOST_SORT_NONE, 30.0),
            ("Name", COL_NAME, GHOST_SORT_NAME, 200.0),
            ("Time", COL_TIME, GHOST_SORT_TIME, 90.0),
            ("Date", COL_DATE, GHOST_SORT_DATE, 150.0),
        ];
        let num_cols = cols.len();

        // do layout
        let mut col_rects = [UiRect::default(); 5];
        for i in 0..num_cols {
            let (r, rest) = headers.v_split_left(cols[i].3);
            col_rects[i] = r;
            headers = rest;

            if i + 1 < num_cols {
                headers = headers.v_split_left(2.0).1;
            }
        }

        // do headers
        // (`&Col.m_Id`: the two columns with id -1 and 0 differ)
        for (i, col) in cols.iter().enumerate() {
            let caption = if col.0.is_empty() {
                String::new()
            } else {
                localize(col.0)
            };
            let gh_sort = ctx.config().gh_sort;
            if self.do_button_grid_header(
                ui,
                st.col_ids[i],
                &caption,
                (gh_sort == col.2) as i32,
                &col_rects[i],
                TEXTALIGN_ML,
            ) != 0
                && col.2 != GHOST_SORT_NONE
            {
                let cfg = ctx.client.config_mut();
                if cfg.gh_sort == col.2 {
                    cfg.gh_sort_order ^= 1;
                } else {
                    cfg.gh_sort_order = 0;
                }
                cfg.gh_sort = col.2;

                ghost.sort_ghostlist(ctx);
            }
        }

        view.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.15),
            Corners::NONE,
            0.0,
        );

        let counts = |ghost: &crate::components::ghost::Ghost| {
            let num_ghosts = ghost.list.len() as i32;
            let mut num_failed = 0;
            let mut num_activated = 0;
            for g in &ghost.list {
                if g.failed || !g.has_file() {
                    num_failed += 1;
                } else if g.active() {
                    num_activated += 1;
                }
            }
            (num_ghosts, num_failed, num_activated)
        };
        let (mut num_ghosts, mut num_failed, mut num_activated) = counts(ghost);

        st.list_box.do_start(
            ui,
            17.0,
            num_ghosts,
            1,
            3,
            st.selected_index,
            Some(&view),
            false,
            Corners::ALL,
            false,
        );

        let oop_texture =
            ctx.gs.emoticons_skin.sprite_emoticons[((SPRITE_OOP + 7) - SPRITE_OOP) as usize];
        for i in 0..num_ghosts as usize {
            let g = ghost.list[i].clone();
            let item = st.list_box.do_next_item(ui, g.id, false, 5.0);

            if !item.visible {
                continue;
            }

            let mut color = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
            if g.own {
                color = renet_ui::color::hsl_to_rgb(renet_ui::color::ColorHsla {
                    h: 0.33,
                    s: 1.0,
                    l: 0.75,
                    a: 1.0,
                });
            }

            if g.failed {
                color = ColorRgba::new(0.6, 0.6, 0.6, 1.0);
            }

            color.a = if g.has_file() { 1.0 } else { 0.5 };
            ui.text.set_text_color(color);

            for c in 0..num_cols {
                let button = UiRect {
                    x: col_rects[c].x,
                    y: item.rect.y,
                    h: item.rect.h,
                    w: col_rects[c].w,
                };

                let id = cols[c].1;

                if id == COL_ACTIVE {
                    if g.active() {
                        ui.gfx.wrap_clamp();
                        ui.gfx.texture_set(oop_texture);
                        ui.gfx.quads_begin();
                        let mut q = [QuadItem::new(
                            button.x + button.w / 2.0,
                            button.y + button.h / 2.0,
                            20.0,
                            20.0,
                        )];
                        ui.gfx.quads_draw(&mut q);

                        ui.gfx.quads_end();
                        ui.gfx.wrap_normal();
                    }
                } else if id == COL_NAME {
                    ui.do_label(
                        &button,
                        &g.player,
                        12.0,
                        TEXTALIGN_ML,
                        &LabelProperties::default(),
                    );
                } else if id == COL_TIME {
                    let buf = crate::util::str_time(
                        (g.time / 10) as i64,
                        crate::util::TimeFormat::HoursCentisecs,
                    );
                    ui.do_label(
                        &button,
                        &buf,
                        12.0,
                        TEXTALIGN_ML,
                        &LabelProperties::default(),
                    );
                } else if id == COL_DATE {
                    use chrono::TimeZone;
                    let buf = chrono::Local
                        .timestamp_opt(g.date, 0)
                        .single()
                        .map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string())
                        .unwrap_or_default();
                    ui.do_label(
                        &button,
                        &buf,
                        12.0,
                        TEXTALIGN_ML,
                        &LabelProperties::default(),
                    );
                }
            }

            ui.text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
        }

        st.selected_index = st.list_box.do_end(ui);

        status.draw(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 0.25), Corners::B, 5.0);
        let status = status.margin(5.0);

        let (button, status) = status.v_split_left(25.0);

        if ui.do_button_font_icon(
            &st.reload_button,
            font_icon::ARROW_ROTATE_RIGHT,
            0,
            &button,
            BUTTONFLAG_LEFT,
            Corners::ALL,
            true,
            None,
        ) != 0
            || ui.input.key_press(KEY_F5)
            || (ui.input.key_press(KEY_R) && ui.input.modifier_is_pressed())
        {
            ghost.unload_all();
            ghost.ghostlist_populate(ctx);
            (num_ghosts, num_failed, num_activated) = counts(ghost);
        }

        let status = status.v_split_left(5.0).1;
        let (button, status) = status.v_split_left(175.0);
        if self.do_button_menu_simple(
            ui,
            st.directory_button,
            &localize("Ghosts directory"),
            0,
            &button,
        ) != 0
        {
            let storage = ctx.client.storage.clone();
            let path = storage.get_complete_path(renet_engine::storage::TYPE_SAVE, GHOST_DIR);
            storage.create_folder(GHOST_DIR, renet_engine::storage::TYPE_SAVE);
            ctx.client.view_file(&path);
        }

        let mut status = status.v_split_left(5.0).1;
        if num_ghosts - num_failed > 0 {
            let (button, s) = status.v_split_left(175.0);
            status = s;
            let activate_all =
                (num_ghosts - num_failed) != num_activated && ghost.free_slots() != 0;

            let action_text = if activate_all {
                localize("Activate all")
            } else {
                localize("Deactivate all")
            };
            if self.do_button_menu_simple(ui, st.activate_all, &action_text, 0, &button) != 0 {
                for i in 0..num_ghosts as usize {
                    if ghost.list[i].failed || !ghost.list[i].has_file() {
                        continue;
                    }

                    if activate_all {
                        if !ghost.list[i].active() {
                            if ghost.free_slots() == 0 {
                                break;
                            }

                            let filename = ghost.list[i].filename.clone();
                            let slot = ghost.load(ctx, &filename);
                            ghost.list[i].slot = slot;
                            if slot == -1 {
                                ghost.list[i].failed = true;
                            }
                        }
                    } else if ghost.list[i].active() {
                        let slot = ghost.list[i].slot;
                        ghost.unload(slot);
                        ghost.list[i].slot = -1;
                    }
                }
            }
        }

        if st.selected_index == -1 || st.selected_index >= ghost.list.len() as i32 {
            return;
        }

        let mut sel = st.selected_index as usize;

        let own_active = ghost.own_ghost().is_some_and(|o| ghost.list[o].active());
        let reserved_slots = (!ghost.list[sel].own && !own_active) as i32;
        if !ghost.list[sel].failed
            && ghost.list[sel].has_file()
            && (ghost.list[sel].active() || ghost.free_slots() > reserved_slots)
        {
            let (s, button) = status.v_split_right(120.0);
            status = s;

            let text = if ghost.list[sel].active() {
                localize("Deactivate")
            } else {
                localize("Activate")
            };
            if self.do_button_menu_simple(ui, st.ghost_button, &text, 0, &button) != 0
                || st.list_box.was_item_activated()
            {
                if ghost.list[sel].active() {
                    let slot = ghost.list[sel].slot;
                    ghost.unload(slot);
                    ghost.list[sel].slot = -1;
                } else {
                    let filename = ghost.list[sel].filename.clone();
                    let slot = ghost.load(ctx, &filename);
                    ghost.list[sel].slot = slot;
                    if slot == -1 {
                        ghost.list[sel].failed = true;
                    }
                }
            }
            status = status.v_split_right(5.0).0;
        }

        let (s, button) = status.v_split_right(120.0);
        status = s;

        if self.do_button_menu_simple(ui, st.delete_button, &localize("Delete"), 0, &button) != 0 {
            if ghost.list[sel].active() {
                let slot = ghost.list[sel].slot;
                ghost.unload(slot);
            }
            ghost.delete_ghost_item(ctx, sel);
            st.selected_index = st.selected_index.min(ghost.list.len() as i32 - 1);
            if st.selected_index == -1 {
                return;
            }
            sel = st.selected_index as usize;
        }

        status = status.v_split_right(5.0).0;

        let recording = crate::components::ghost::Ghost::is_recording_file(ctx);
        if !ghost.list[sel].has_file() && !recording && ghost.list[sel].active() {
            let (_, button) = status.v_split_right(120.0);
            if self.do_button_menu_simple(ui, st.save_button, &localize("Save"), 0, &button) != 0 {
                ghost.save_ghost(ctx, sel);
            }
        }
    }
}
