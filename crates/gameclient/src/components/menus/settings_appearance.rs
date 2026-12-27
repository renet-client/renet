//! `CMenus::RenderSettingsAppearance` and `DoLaserPreview`
//! (`menus_settings_appearance.cpp`).

use renet_console::ColorHSLA;
use renet_graphics::{ColorRgba, Corners, LineItem, QuadItem, Vec2 as GVec2};
use renet_protocol::game::{
    EMOTE_NORMAL, EMOTE_PAIN, LASERTYPE_DOOR, LASERTYPE_DRAGGER, LASERTYPE_FREEZE, LASERTYPE_RIFLE,
    LASERTYPE_SHOTGUN,
};
use renet_render::render_tools::{AnimState, TEE_EFFECT_FROZEN, TeeRenderInfo};
use renet_text::{TEXTALIGN_ML, TEXTFLAG_RENDER, TextCursor};
use renet_ui::{
    BUTTONFLAG_NONE, LINEAR_SCROLLBAR_SCALE, LabelProperties, SCROLLBAR_OPTION_MULTILINE, UiCtx,
    UiId, UiRect,
};

use super::Menus;
use crate::component::Ctx;
use crate::components::chat::{Chat, MESSAGE_TEE_PADDING_RIGHT};
use crate::localization::{localize, localize_ctx};

const APPEARANCE_TAB_HUD: usize = 0;
const APPEARANCE_TAB_CHAT: usize = 1;
const APPEARANCE_TAB_NAME_PLATE: usize = 2;
const APPEARANCE_TAB_HOOK_COLLISION: usize = 3;
const APPEARANCE_TAB_INFO_MESSAGES: usize = 4;
const APPEARANCE_TAB_LASER: usize = 5;
const NUMBER_OF_APPEARANCE_TABS: usize = 6;

/// The function statics of `RenderSettingsAppearance`.
pub struct AppearanceState {
    cur_tab: usize,
    page_tabs: [UiId; NUMBER_OF_APPEARANCE_TABS],
    ids: [UiId; 40],
    name_plate_show_ids: [UiId; 4],
    name_plate_key_presses_ids: [UiId; 4],
    hook_coll_pressed: bool,
    /// `m_DummyNamePlatePreview`.
    dummy_name_plate_preview: bool,
}

impl Default for AppearanceState {
    fn default() -> Self {
        AppearanceState {
            cur_tab: 0,
            page_tabs: std::array::from_fn(|_| UiId::new_unique()),
            ids: std::array::from_fn(|_| UiId::new_unique()),
            name_plate_show_ids: std::array::from_fn(|_| UiId::new_unique()),
            name_plate_key_presses_ids: std::array::from_fn(|_| UiId::new_unique()),
            hook_coll_pressed: false,
            dummy_name_plate_preview: false,
        }
    }
}

// indices into `AppearanceState::ids`
const ID_AUTHED_COLOR: usize = 0;
const ID_SAME_CLAN_COLOR: usize = 1;
const ID_SHOW_CHAT: usize = 2;
const ID_BACKGROUND_COLOR: usize = 3;
const ID_SYSTEM_MESSAGE_COLOR: usize = 4;
const ID_HIGHLIGHTED_MESSAGE_COLOR: usize = 5;
const ID_TEAM_MESSAGE_COLOR: usize = 6;
const ID_FRIEND_MESSAGE_COLOR: usize = 7;
const ID_NORMAL_MESSAGE_COLOR: usize = 8;
const ID_CLIENT_MESSAGE_COLOR: usize = 9;
const ID_NAME_PLATES_STRONG: usize = 10;
const ID_SHOW_HOOK_COLL_OWN: usize = 11;
const ID_SHOW_HOOK_COLL_OTHER: usize = 12;
const ID_HOOK_COLL_NO_COLL: usize = 13;
const ID_HOOK_COLL_HOOKABLE: usize = 14;
const ID_HOOK_COLL_TEE: usize = 15;
const ID_HOOK_COLL_TIP: usize = 16;
const ID_HOOK_COLL_TOOLTIP: usize = 17;
const ID_HOOK_COLL_PRESSED: usize = 18;
const ID_KILL_NORMAL: usize = 19;
const ID_KILL_HIGHLIGHT: usize = 20;
const ID_LASER_RIFLE_OUT: usize = 21;
const ID_LASER_RIFLE_IN: usize = 22;
const ID_LASER_SG_OUT: usize = 23;
const ID_LASER_SG_IN: usize = 24;
const ID_LASER_DOOR_OUT: usize = 25;
const ID_LASER_DOOR_IN: usize = 26;
const ID_LASER_FREEZE_OUT: usize = 27;
const ID_LASER_FREEZE_IN: usize = 28;
const ID_LASER_DRAGGER_OUT: usize = 29;
const ID_LASER_DRAGGER_IN: usize = 30;
const ID_ALL_TO_RIFLE: usize = 31;
const ID_ALL_TO_DEFAULT: usize = 32;
const ID_DUMMY_NAME_PLATE_PREVIEW: usize = 33;
const ID_KILL_OVERRIDDEN: usize = 34;
const ID_FINISH_OVERRIDDEN: usize = 35;

fn hsla_rgb(packed: u32, alpha: bool) -> ColorRgba {
    let c = ColorHSLA::from_packed(packed, alpha).to_rgba();
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

fn hsla_to_rgb(c: ColorHSLA) -> ColorRgba {
    let c = c.to_rgba();
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

/// `SPreviewLine`.
#[derive(Clone, Default)]
struct PreviewLine {
    client_id: i32,
    team: bool,
    name: String,
    text: String,
    friend: bool,
    player: bool,
    client: bool,
    highlighted: bool,
    times_repeated: i32,
    render_info: TeeRenderInfo,
}

const FLAG_TEAM: i32 = 1 << 0;
const FLAG_FRIEND: i32 = 1 << 1;
const FLAG_HIGHLIGHT: i32 = 1 << 2;
const FLAG_CLIENT: i32 = 1 << 3;

const PREVIEW_SYS: usize = 0;
const PREVIEW_HIGHLIGHT: usize = 1;
const PREVIEW_TEAM: usize = 2;
const PREVIEW_FRIEND: usize = 3;
const PREVIEW_SPAMMER: usize = 4;
const PREVIEW_CLIENT: usize = 5;

impl Menus {
    /// `RenderSettingsAppearance`.
    pub(super) fn render_settings_appearance(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        let mut st = std::mem::take(&mut self.settings.appearance);
        self.render_settings_appearance_impl(ui, ctx, main_view, &mut st);
        self.settings.appearance = st;
    }

    #[allow(clippy::too_many_arguments)]
    fn color_line(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        reset_id: UiId,
        rect: &mut UiRect,
        text: &str,
        get: fn(&renet_console::Config) -> &u32,
        set: fn(&mut renet_console::Config, u32),
        default_color: ColorRgba,
        check_box_spacing: bool,
        check_box: Option<(
            fn(&renet_console::Config) -> &i32,
            fn(&mut renet_console::Config, i32),
        )>,
        alpha: bool,
    ) -> renet_ui::color::ColorHsla {
        let mut v = *get(ctx.config());
        let value_id = UiId::of(get(ctx.config()));
        let mut cb_value = check_box.map(|(g, _)| *g(ctx.config()));
        let cb_id = check_box.map(|(g, _)| UiId::of(g(ctx.config())));
        let check = match (cb_id, cb_value.as_mut()) {
            (Some(id), Some(v)) => Some((id, v)),
            _ => None,
        };
        let picked = self.do_line_color_picker(
            ui,
            reset_id,
            25.0,
            13.0,
            5.0,
            rect,
            text,
            &mut v,
            value_id,
            default_color,
            check_box_spacing,
            check,
            alpha,
        );
        if v != *get(ctx.config()) {
            set(ctx.client.config_mut(), v);
        }
        if let (Some((g, s)), Some(nv)) = (check_box, cb_value)
            && nv != *g(ctx.config())
        {
            s(ctx.client.config_mut(), nv);
        }
        picked
    }

    fn render_settings_appearance_impl(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
        st: &mut AppearanceState,
    ) {
        let (mut tab_bar, main_view) = main_view.h_split_top(20.0);
        let tab_width = tab_bar.w / NUMBER_OF_APPEARANCE_TABS as f32;
        let tab_names = [
            localize("HUD"),
            localize("Chat"),
            localize("Name Plate"),
            localize("Hook Collisions"),
            localize("Info Messages"),
            localize("Laser"),
        ];

        for tab in APPEARANCE_TAB_HUD..NUMBER_OF_APPEARANCE_TABS {
            let (button, rest) = tab_bar.v_split_left(tab_width);
            tab_bar = rest;
            let corners = if tab == APPEARANCE_TAB_HUD {
                Corners::L
            } else if tab == NUMBER_OF_APPEARANCE_TABS - 1 {
                Corners::R
            } else {
                Corners::NONE
            };
            if self.do_button_menu_tab(
                ui,
                st.page_tabs[tab],
                &tab_names[tab],
                st.cur_tab == tab,
                &button,
                corners,
                None,
                None,
                None,
                None,
                4.0,
            ) != 0
            {
                st.cur_tab = tab;
            }
        }

        let main_view = main_view.h_split_top(10.0).1;

        const LINE_SIZE: f32 = 20.0;
        const HEADLINE_FONT_SIZE: f32 = 20.0;
        const HEADLINE_HEIGHT: f32 = 30.0;
        const MARGIN_SMALL: f32 = 5.0;
        const MARGIN_BETWEEN_VIEWS: f32 = 20.0;

        macro_rules! headline {
            ($text:expr, $view:expr) => {
                ui.do_label_auto_line_size(
                    $text,
                    HEADLINE_FONT_SIZE,
                    TEXTALIGN_ML,
                    &mut $view,
                    HEADLINE_HEIGHT,
                    &LabelProperties::default(),
                );
            };
        }
        macro_rules! cb_set {
            ($field:ident, $label:expr, $view:expr) => {{
                let mut v = ctx.config().$field;
                let r = self.do_button_checkbox_auto_vmargin_and_set(
                    ui,
                    UiId::of(&ctx.config().$field),
                    $label,
                    &mut v,
                    &mut $view,
                    LINE_SIZE,
                );
                ctx.client.config_mut().$field = v;
                #[allow(unused_comparisons)]
                let pressed = r != 0;
                pressed
            }};
        }
        macro_rules! checkbox {
            ($field:ident, $label:expr, $checked:expr, $rect:expr) => {
                self.do_button_checkbox(ui, UiId::of(&ctx.config().$field), $label, $checked, $rect)
                    != 0
            };
        }
        macro_rules! scrollbar {
            ($field:ident, $rect:expr, $label:expr, $min:expr, $max:expr, $flags:expr, $suffix:expr) => {{
                let mut v = ctx.config().$field;
                let changed = ui.do_scrollbar_option_with_reset(
                    UiId::of(&ctx.config().$field),
                    &mut v,
                    $rect,
                    $label,
                    $min,
                    $max,
                    renet_console::Config::default().$field,
                    &LINEAR_SCROLLBAR_SCALE,
                    $flags,
                    $suffix,
                );
                if changed {
                    ctx.client.config_mut().$field = v;
                }
                changed
            }};
        }
        macro_rules! color_line {
            ($reset:expr, $view:expr, $label:expr, $field:ident, $default:expr, $spacing:expr) => {
                color_line!(
                    $reset, $view, $label, $field, $default, $spacing, None, false
                )
            };
            ($reset:expr, $view:expr, $label:expr, $field:ident, $default:expr, $spacing:expr, $cb:expr, $alpha:expr) => {
                self.color_line(
                    ui,
                    ctx,
                    st.ids[$reset],
                    &mut $view,
                    $label,
                    |c| &c.$field,
                    |c, v| c.$field = v,
                    $default,
                    $spacing,
                    $cb,
                    $alpha,
                )
            };
        }

        if st.cur_tab == APPEARANCE_TAB_HUD {
            let (mut left_view, mut right_view) = main_view.v_split_mid(MARGIN_BETWEEN_VIEWS);

            // ***** HUD ***** //
            headline!(&localize("HUD"), left_view);
            left_view = left_view.h_split_top(MARGIN_SMALL).1;

            // Switch of the entire HUD
            cb_set!(cl_showhud, &localize("Show ingame HUD"), left_view);

            // Switches of the various normal HUD elements
            cb_set!(
                cl_showhud_healthammo,
                &localize("Show health, shields and ammo"),
                left_view
            );
            cb_set!(cl_showhud_score, &localize("Show score"), left_view);
            cb_set!(
                cl_show_local_time_always,
                &localize("Show local time always"),
                left_view
            );
            cb_set!(
                cl_spec_cursor,
                &localize("Show spectator cursor"),
                left_view
            );

            // Settings of the HUD element for votes
            cb_set!(
                cl_show_votes_after_voting,
                &localize("Show votes window after voting"),
                left_view
            );

            // ***** Scoreboard ***** //
            left_view = left_view.h_split_top(MARGIN_BETWEEN_VIEWS).1;
            headline!(&localize("Scoreboard"), left_view);
            left_view = left_view.h_split_top(MARGIN_SMALL).1;

            let green_default = ColorRgba::new(0.78, 1.0, 0.8, 1.0);
            color_line!(
                ID_AUTHED_COLOR,
                left_view,
                &localize("Authed name color in scoreboard"),
                cl_authed_player_color,
                green_default,
                false
            );
            color_line!(
                ID_SAME_CLAN_COLOR,
                left_view,
                &localize("Same clan color in scoreboard"),
                cl_same_clan_color,
                green_default,
                false
            );

            // ***** DDRace HUD ***** //
            headline!(&localize("DDRace HUD"), right_view);
            right_view = right_view.h_split_top(MARGIN_SMALL).1;

            // Switches of various DDRace HUD elements
            cb_set!(
                cl_show_ids,
                &localize("Show client IDs (scoreboard, chat, spectator)"),
                right_view
            );
            cb_set!(cl_showhud_ddrace, &localize("Show DDRace HUD"), right_view);
            if ctx.config().cl_showhud_ddrace != 0 {
                cb_set!(
                    cl_showhud_jumps_indicator,
                    &localize("Show jumps indicator"),
                    right_view
                );
            } else {
                right_view = right_view.h_split_top(LINE_SIZE).1; // Create empty space for hidden option
            }

            // Eye with a number of spectators
            cb_set!(
                cl_showhud_spectator_count,
                &localize("Show number of spectators"),
                right_view
            );

            // Switch for dummy actions display
            cb_set!(
                cl_showhud_dummy_actions,
                &localize("Show dummy actions"),
                right_view
            );

            // Player movement information display settings
            cb_set!(
                cl_showhud_player_position,
                &localize("Show player position"),
                right_view
            );
            cb_set!(
                cl_showhud_player_speed,
                &localize("Show player speed"),
                right_view
            );
            cb_set!(
                cl_showhud_player_angle,
                &localize("Show player target angle"),
                right_view
            );

            // Freeze bar settings
            cb_set!(
                cl_show_freeze_bars,
                &localize("Show freeze bars"),
                right_view
            );
            let (button, _) = right_view.h_split_top(LINE_SIZE * 2.0);
            if ctx.config().cl_show_freeze_bars != 0 {
                scrollbar!(
                    cl_freezebars_alpha_inside_freeze,
                    &button,
                    &localize("Opacity of freeze bars inside freeze"),
                    0,
                    100,
                    SCROLLBAR_OPTION_MULTILINE,
                    "%"
                );
            }
        } else if st.cur_tab == APPEARANCE_TAB_CHAT {
            let (top_view, preview_view) = main_view.h_split_bottom(220.0);
            let (top_view, _) = top_view.h_split_bottom(MARGIN_BETWEEN_VIEWS);
            let (mut left_view, mut right_view) = top_view.v_split_mid(MARGIN_BETWEEN_VIEWS);

            // ***** Chat ***** //
            headline!(&localize("Chat"), left_view);
            left_view = left_view.h_split_top(MARGIN_SMALL).1;

            // General chat settings
            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if checkbox!(
                cl_showchat,
                &localize("Show chat"),
                ctx.config().cl_showchat != 0,
                &button
            ) {
                let v = &mut ctx.client.config_mut().cl_showchat;
                *v = if *v != 0 { 0 } else { 1 };
            }
            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if ctx.config().cl_showchat != 0
                && self.do_button_checkbox(
                    ui,
                    st.ids[ID_SHOW_CHAT],
                    &localize("Always show chat"),
                    ctx.config().cl_showchat == 2,
                    &button,
                ) != 0
            {
                let v = &mut ctx.client.config_mut().cl_showchat;
                *v = if *v != 2 { 2 } else { 1 };
            }

            cb_set!(
                cl_chat_teamcolors,
                &localize("Show names in chat in team colors"),
                left_view
            );
            cb_set!(
                cl_show_chat_friends,
                &localize("Show only chat messages from friends"),
                left_view
            );
            cb_set!(
                cl_show_chat_team_members_only,
                &localize("Show only chat messages from team members"),
                left_view
            );

            if cb_set!(cl_chat_old, &localize("Use old chat style"), left_view) {
                ctx.cmds.push_ctx(|ctx| {
                    crate::with_slot!(ctx, chat, |c, cx| {
                        if let Some(c) = c.as_any_mut().downcast_mut::<Chat>() {
                            c.rebuild_chat(cx);
                        }
                    });
                });
            }

            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if scrollbar!(
                cl_chat_size,
                &button,
                &localize("Chat font size"),
                10,
                100,
                0,
                ""
            ) {
                Chat::ensure_coherent_width(ctx.client.config_mut());
                ctx.cmds.push_ctx(|ctx| {
                    crate::with_slot!(ctx, chat, |c, cx| {
                        if let Some(c) = c.as_any_mut().downcast_mut::<Chat>() {
                            c.rebuild_chat(cx);
                        }
                    });
                });
            }

            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if scrollbar!(
                cl_chat_width,
                &button,
                &localize("Chat width"),
                120,
                400,
                0,
                ""
            ) {
                Chat::ensure_coherent_font_size(ctx.client.config_mut());
                ctx.cmds.push_ctx(|ctx| {
                    crate::with_slot!(ctx, chat, |c, cx| {
                        if let Some(c) = c.as_any_mut().downcast_mut::<Chat>() {
                            c.rebuild_chat(cx);
                        }
                    });
                });
            }

            let default_bg = hsla_rgb(
                renet_console::Config::default().cl_chat_background_color,
                true,
            );
            color_line!(
                ID_BACKGROUND_COLOR,
                left_view,
                &localize("Chat background color"),
                cl_chat_background_color,
                default_bg,
                false,
                None,
                true
            );

            // ***** Messages ***** //
            headline!(&localize("Messages"), right_view);
            right_view = right_view.h_split_top(MARGIN_SMALL).1;

            // Message Colors and extra settings
            color_line!(
                ID_SYSTEM_MESSAGE_COLOR,
                right_view,
                &localize("System message"),
                cl_message_system_color,
                ColorRgba::new(1.0, 1.0, 0.5, 1.0),
                true,
                Some((|c| &c.cl_show_chat_system, |c, v| c.cl_show_chat_system = v)),
                false
            );
            color_line!(
                ID_HIGHLIGHTED_MESSAGE_COLOR,
                right_view,
                &localize("Highlighted message"),
                cl_message_highlight_color,
                ColorRgba::new(1.0, 0.5, 0.5, 1.0),
                true
            );
            color_line!(
                ID_TEAM_MESSAGE_COLOR,
                right_view,
                &localize("Team message"),
                cl_message_team_color,
                ColorRgba::new(0.65, 1.0, 0.65, 1.0),
                true
            );
            color_line!(
                ID_FRIEND_MESSAGE_COLOR,
                right_view,
                &localize("Friend message"),
                cl_message_friend_color,
                ColorRgba::new(1.0, 0.137, 0.137, 1.0),
                true,
                Some((|c| &c.cl_message_friend, |c, v| c.cl_message_friend = v)),
                false
            );
            color_line!(
                ID_NORMAL_MESSAGE_COLOR,
                right_view,
                &localize("Normal message"),
                cl_message_color,
                ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                true
            );

            let buf = format!("{} (echo)", localize("Client message"));
            color_line!(
                ID_CLIENT_MESSAGE_COLOR,
                right_view,
                &buf,
                cl_message_client_color,
                ColorRgba::new(0.5, 0.78, 1.0, 1.0),
                true
            );

            // ***** Chat Preview ***** //
            let mut preview_view = preview_view;
            headline!(&localize("Preview"), preview_view);
            preview_view = preview_view.h_split_top(MARGIN_SMALL).1;

            // Use the rest of the view for preview
            preview_view.draw(
                ui.gfx,
                ColorRgba::new(1.0, 1.0, 1.0, 0.1),
                Corners::ALL,
                5.0,
            );
            let preview_view = preview_view.margin(MARGIN_SMALL);

            self.render_chat_preview(ui, ctx, preview_view);
        } else if st.cur_tab == APPEARANCE_TAB_NAME_PLATE {
            let (mut left_view, mut right_view) = main_view.v_split_mid(MARGIN_BETWEEN_VIEWS);

            // ***** Name Plate ***** //
            headline!(&localize("Name Plate"), left_view);
            left_view = left_view.h_split_top(MARGIN_SMALL).1;

            // General name plate settings
            {
                let mut pressed = (if ctx.config().cl_nameplates != 0 {
                    2
                } else {
                    0
                }) + (if ctx.config().cl_nameplates_own != 0 {
                    1
                } else {
                    0
                });
                let c = "Show name plates";
                let labels = [
                    localize_ctx("None", c),
                    localize_ctx("Own", c),
                    localize_ctx("Others", c),
                    localize_ctx("All", c),
                ];
                if self.do_line_radio_menu(
                    ui,
                    &mut left_view,
                    &localize("Show name plates"),
                    &st.name_plate_show_ids,
                    &labels,
                    &[0, 1, 2, 3],
                    &mut pressed,
                ) {
                    let cfg = ctx.client.config_mut();
                    cfg.cl_nameplates = if pressed & 2 != 0 { 1 } else { 0 };
                    cfg.cl_nameplates_own = if pressed & 1 != 0 { 1 } else { 0 };
                }
            }
            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            scrollbar!(
                cl_nameplates_size,
                &button,
                &localize("Name plates size"),
                -50,
                100,
                0,
                ""
            );
            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            scrollbar!(
                cl_nameplates_offset,
                &button,
                &localize("Name plates offset"),
                10,
                50,
                0,
                ""
            );

            cb_set!(
                cl_nameplates_clan,
                &localize("Show clan above name plates"),
                left_view
            );
            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if ctx.config().cl_nameplates_clan != 0 {
                scrollbar!(
                    cl_nameplates_clan_size,
                    &button,
                    &localize("Clan plates size"),
                    -50,
                    100,
                    0,
                    ""
                );
            }

            cb_set!(
                cl_nameplates_teamcolors,
                &localize("Use team colors for name plates"),
                left_view
            );
            cb_set!(
                cl_nameplates_friendmark,
                &localize("Show friend icon in name plates"),
                left_view
            );

            cb_set!(
                cl_nameplates_ids,
                &localize("Show client IDs in name plates"),
                left_view
            );
            if ctx.config().cl_nameplates_ids > 0 {
                cb_set!(
                    cl_nameplates_ids_seperate_line,
                    &localize("Show client IDs on a separate line"),
                    left_view
                );
            } else {
                left_view = left_view.h_split_top(LINE_SIZE).1;
            }
            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if ctx.config().cl_nameplates_ids > 0
                && ctx.config().cl_nameplates_ids_seperate_line > 0
            {
                scrollbar!(
                    cl_nameplates_ids_size,
                    &button,
                    &localize("Client IDs size"),
                    -50,
                    100,
                    0,
                    ""
                );
            }

            // ***** Hook Strength ***** //
            left_view = left_view.h_split_top(MARGIN_BETWEEN_VIEWS).1;
            headline!(&localize("Hook Strength"), left_view);
            left_view = left_view.h_split_top(MARGIN_SMALL).1;

            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if checkbox!(
                cl_nameplates_strong,
                &localize("Show hook strength icon indicator"),
                ctx.config().cl_nameplates_strong != 0,
                &button
            ) {
                let v = &mut ctx.client.config_mut().cl_nameplates_strong;
                *v = if *v != 0 { 0 } else { 1 };
            }
            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if ctx.config().cl_nameplates_strong != 0
                && self.do_button_checkbox(
                    ui,
                    st.ids[ID_NAME_PLATES_STRONG],
                    &localize("Show hook strength number indicator"),
                    ctx.config().cl_nameplates_strong == 2,
                    &button,
                ) != 0
            {
                let v = &mut ctx.client.config_mut().cl_nameplates_strong;
                *v = if *v != 2 { 2 } else { 1 };
            }

            let (button, rest) = left_view.h_split_top(LINE_SIZE * 2.0);
            left_view = rest;
            if ctx.config().cl_nameplates_strong != 0 {
                scrollbar!(
                    cl_nameplates_strong_size,
                    &button,
                    &localize("Size of hook strength icon and number indicator"),
                    -50,
                    100,
                    SCROLLBAR_OPTION_MULTILINE,
                    ""
                );
            }

            // ***** Key Presses ***** //
            left_view = left_view.h_split_top(MARGIN_BETWEEN_VIEWS).1;
            headline!(&localize("Key Presses"), left_view);
            left_view = left_view.h_split_top(MARGIN_SMALL).1;

            {
                let c = "Show players' key presses";
                let labels = [
                    localize_ctx("None", c),
                    localize_ctx("Own", c),
                    localize_ctx("Others", c),
                    localize_ctx("All", c),
                ];
                let mut v = ctx.config().cl_show_direction;
                self.do_line_radio_menu(
                    ui,
                    &mut left_view,
                    &localize("Show players' key presses"),
                    &st.name_plate_key_presses_ids,
                    &labels,
                    &[0, 3, 1, 2],
                    &mut v,
                );
                ctx.client.config_mut().cl_show_direction = v;
            }

            let (button, _) = left_view.h_split_top(LINE_SIZE);
            if ctx.config().cl_show_direction > 0 {
                scrollbar!(
                    cl_direction_size,
                    &button,
                    &localize("Size of key press icons"),
                    -50,
                    100,
                    0,
                    ""
                );
            }

            // ***** Name Plate Preview ***** //
            headline!(&localize("Preview"), right_view);
            right_view = right_view.h_split_top(2.0 * MARGIN_SMALL).1;

            // ***** Name Plate Dummy Preview ***** //
            let (right_view, button) = right_view.h_split_bottom(LINE_SIZE);
            let label = if ctx.config().cl_dummy != 0 {
                localize("Preview player's name plate")
            } else {
                localize("Preview dummy's name plate")
            };
            if self.do_button_checkbox(
                ui,
                st.ids[ID_DUMMY_NAME_PLATE_PREVIEW],
                &label,
                st.dummy_name_plate_preview,
                &button,
            ) != 0
            {
                st.dummy_name_plate_preview = !st.dummy_name_plate_preview;
            }

            let dummy =
                (ctx.config().cl_dummy != if st.dummy_name_plate_preview { 1 } else { 0 }) as i32;

            let position = right_view.center();

            crate::components::nameplates::render_name_plate_preview(
                ui,
                ctx,
                renet_game::vmath::Vec2::new(position.x, position.y),
                dummy,
            );
        } else if st.cur_tab == APPEARANCE_TAB_HOOK_COLLISION {
            let (mut left_view, mut right_view) = main_view.v_split_mid(MARGIN_BETWEEN_VIEWS);

            // ***** Hookline ***** //
            headline!(&localize("Hook collision line"), left_view);
            left_view = left_view.h_split_top(MARGIN_SMALL).1;

            // General hookline settings
            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if checkbox!(
                cl_show_hook_coll_own,
                &localize("Show own player's hook collision line"),
                ctx.config().cl_show_hook_coll_own != 0,
                &button
            ) {
                let v = &mut ctx.client.config_mut().cl_show_hook_coll_own;
                *v = if *v != 0 { 0 } else { 1 };
            }
            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if ctx.config().cl_show_hook_coll_own != 0
                && self.do_button_checkbox(
                    ui,
                    st.ids[ID_SHOW_HOOK_COLL_OWN],
                    &localize("Always show own player's hook collision line"),
                    ctx.config().cl_show_hook_coll_own == 2,
                    &button,
                ) != 0
            {
                let v = &mut ctx.client.config_mut().cl_show_hook_coll_own;
                *v = if *v != 2 { 2 } else { 1 };
            }

            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if checkbox!(
                cl_show_hook_coll_other,
                &localize("Show other players' hook collision lines"),
                ctx.config().cl_show_hook_coll_other != 0,
                &button
            ) {
                let v = &mut ctx.client.config_mut().cl_show_hook_coll_other;
                *v = if *v >= 1 { 0 } else { 1 };
            }
            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if ctx.config().cl_show_hook_coll_other != 0
                && self.do_button_checkbox(
                    ui,
                    st.ids[ID_SHOW_HOOK_COLL_OTHER],
                    &localize("Always show other players' hook collision lines"),
                    ctx.config().cl_show_hook_coll_other == 2,
                    &button,
                ) != 0
            {
                let v = &mut ctx.client.config_mut().cl_show_hook_coll_other;
                *v = if *v != 2 { 2 } else { 1 };
            }

            let (button, rest) = left_view.h_split_top(LINE_SIZE * 2.0);
            left_view = rest;
            scrollbar!(
                cl_hook_coll_size,
                &button,
                &localize("Width of your own hook collision line"),
                0,
                20,
                SCROLLBAR_OPTION_MULTILINE,
                ""
            );

            let (button, rest) = left_view.h_split_top(LINE_SIZE * 2.0);
            left_view = rest;
            scrollbar!(
                cl_hook_coll_size_other,
                &button,
                &localize("Width of others' hook collision line"),
                0,
                20,
                SCROLLBAR_OPTION_MULTILINE,
                ""
            );

            let (button, rest) = left_view.h_split_top(LINE_SIZE * 2.0);
            left_view = rest;
            scrollbar!(
                cl_hook_coll_alpha,
                &button,
                &localize("Hook collision line opacity"),
                0,
                100,
                SCROLLBAR_OPTION_MULTILINE,
                "%"
            );

            ui.do_label_auto_line_size(
                &localize("Colors of the hook collision line:"),
                13.0,
                TEXTALIGN_ML,
                &mut left_view,
                HEADLINE_HEIGHT,
                &LabelProperties::default(),
            );

            ui.do_button_logic(st.ids[ID_HOOK_COLL_TOOLTIP], 0, &left_view, BUTTONFLAG_NONE); // Just for the tooltip, result ignored
            ui.do_tooltip(
                st.ids[ID_HOOK_COLL_TOOLTIP],
                &left_view,
                &localize(
                    "Your movements are not taken into account when calculating the line colors",
                ),
                -1.0,
            );
            let c = "Hook collision line color";
            color_line!(
                ID_HOOK_COLL_NO_COLL,
                left_view,
                &localize_ctx("When nothing is hookable", c),
                cl_hook_coll_color_no_coll,
                ColorRgba::new(1.0, 0.0, 0.0, 1.0),
                false
            );
            color_line!(
                ID_HOOK_COLL_HOOKABLE,
                left_view,
                &localize_ctx("When something is hookable", c),
                cl_hook_coll_color_hookable_coll,
                ColorRgba::new(130.0 / 255.0, 232.0 / 255.0, 160.0 / 255.0, 1.0),
                false
            );
            color_line!(
                ID_HOOK_COLL_TEE,
                left_view,
                &localize_ctx("When a Tee is hookable", c),
                cl_hook_coll_color_tee_coll,
                ColorRgba::new(1.0, 1.0, 0.0, 1.0),
                false
            );
            color_line!(
                ID_HOOK_COLL_TIP,
                left_view,
                &localize_ctx("Hook collision line tip", c),
                cl_hook_coll_tip_color,
                ColorRgba::new(1.0, 1.0, 0.0, 0.5),
                false,
                None,
                true
            );

            // ***** Hook collisions preview ***** //
            headline!(&localize("Preview"), right_view);
            right_view = right_view.h_split_top(2.0 * MARGIN_SMALL).1;

            self.render_hook_collision_preview(ui, ctx, &mut right_view, st);

            // ***** Preview +hookcoll pressed toggle *****
            let (button, _) = right_view.h_split_top(LINE_SIZE);
            if self.do_button_checkbox(
                ui,
                st.ids[ID_HOOK_COLL_PRESSED],
                &localize("Preview 'Hook collisions' being pressed"),
                st.hook_coll_pressed,
                &button,
            ) != 0
            {
                st.hook_coll_pressed = !st.hook_coll_pressed;
            }
        } else if st.cur_tab == APPEARANCE_TAB_INFO_MESSAGES {
            let (mut left_view, _right_view) = main_view.v_split_mid(MARGIN_BETWEEN_VIEWS);

            // ***** Info Messages ***** //
            headline!(&localize("Info Messages"), left_view);
            left_view = left_view.h_split_top(MARGIN_SMALL).1;

            // General info messages settings
            let override_kill = renet_extented::notifications_override_kill(&ctx.gs.extented);
            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if override_kill {
                ui.text.set_text_color(ColorRgba::new(0.6, 0.6, 0.6, 0.65));
                let _ = self.do_button_checkbox_common(
                    ui,
                    st.ids[ID_KILL_OVERRIDDEN],
                    &localize("Show kill messages"),
                    "",
                    &button,
                    BUTTONFLAG_NONE,
                );
                ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
                ui.do_tooltip(
                    st.ids[ID_KILL_OVERRIDDEN],
                    &button,
                    &localize("Controlled by Extented -> QoL -> Notification center"),
                    -1.0,
                );
            } else if checkbox!(
                cl_showkillmessages,
                &localize("Show kill messages"),
                ctx.config().cl_showkillmessages != 0,
                &button
            ) {
                ctx.client.config_mut().cl_showkillmessages ^= 1;
            }

            let override_finish = renet_extented::notifications_override_finish(&ctx.gs.extented);
            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if override_finish {
                ui.text.set_text_color(ColorRgba::new(0.6, 0.6, 0.6, 0.65));
                let _ = self.do_button_checkbox_common(
                    ui,
                    st.ids[ID_FINISH_OVERRIDDEN],
                    &localize("Show finish messages"),
                    "",
                    &button,
                    BUTTONFLAG_NONE,
                );
                ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
                ui.do_tooltip(
                    st.ids[ID_FINISH_OVERRIDDEN],
                    &button,
                    &localize("Controlled by Extented -> QoL -> Notification center"),
                    -1.0,
                );
            } else if checkbox!(
                cl_show_finish_messages,
                &localize("Show finish messages"),
                ctx.config().cl_show_finish_messages != 0,
                &button
            ) {
                ctx.client.config_mut().cl_show_finish_messages ^= 1;
            }

            color_line!(
                ID_KILL_NORMAL,
                left_view,
                &localize("Normal Color"),
                cl_kill_message_normal_color,
                ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                false
            );
            color_line!(
                ID_KILL_HIGHLIGHT,
                left_view,
                &localize("Highlight Color"),
                cl_kill_message_highlight_color,
                ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                false
            );
        } else if st.cur_tab == APPEARANCE_TAB_LASER {
            let (mut left_view, mut right_view) = main_view.v_split_mid(MARGIN_BETWEEN_VIEWS);

            // ***** Weapons ***** //
            headline!(&localize("Weapons"), left_view);
            left_view = left_view.h_split_top(MARGIN_SMALL).1;

            // General weapon laser settings
            let rifle_out = color_line!(
                ID_LASER_RIFLE_OUT,
                left_view,
                &localize("Rifle Laser Outline Color"),
                cl_laser_rifle_outline_color,
                ColorRgba::new(0.074402, 0.074402, 0.247166, 1.0),
                false
            );
            let rifle_in = color_line!(
                ID_LASER_RIFLE_IN,
                left_view,
                &localize("Rifle Laser Inner Color"),
                cl_laser_rifle_inner_color,
                ColorRgba::new(0.498039, 0.498039, 1.0, 1.0),
                false
            );
            let sg_out = color_line!(
                ID_LASER_SG_OUT,
                left_view,
                &localize("Shotgun Laser Outline Color"),
                cl_laser_sg_outline_color,
                ColorRgba::new(0.125490, 0.098039, 0.043137, 1.0),
                false
            );
            let sg_in = color_line!(
                ID_LASER_SG_IN,
                left_view,
                &localize("Shotgun Laser Inner Color"),
                cl_laser_sg_inner_color,
                ColorRgba::new(0.570588, 0.417647, 0.252941, 1.0),
                false
            );

            // ***** Entities ***** //
            left_view = left_view.h_split_top(10.0).1;
            headline!(&localize("Entities"), left_view);
            left_view = left_view.h_split_top(MARGIN_SMALL).1;

            // General entity laser settings
            let door_out = color_line!(
                ID_LASER_DOOR_OUT,
                left_view,
                &localize("Door Laser Outline Color"),
                cl_laser_door_outline_color,
                ColorRgba::new(0.0, 0.131372, 0.096078, 1.0),
                false
            );
            let door_in = color_line!(
                ID_LASER_DOOR_IN,
                left_view,
                &localize("Door Laser Inner Color"),
                cl_laser_door_inner_color,
                ColorRgba::new(0.262745, 0.760784, 0.639215, 1.0),
                false
            );
            let freeze_out = color_line!(
                ID_LASER_FREEZE_OUT,
                left_view,
                &localize("Freeze Laser Outline Color"),
                cl_laser_freeze_outline_color,
                ColorRgba::new(0.131372, 0.123529, 0.182352, 1.0),
                false
            );
            let freeze_in = color_line!(
                ID_LASER_FREEZE_IN,
                left_view,
                &localize("Freeze Laser Inner Color"),
                cl_laser_freeze_inner_color,
                ColorRgba::new(0.482352, 0.443137, 0.564705, 1.0),
                false
            );
            let dragger_out = color_line!(
                ID_LASER_DRAGGER_OUT,
                left_view,
                &localize("Dragger Outline Color"),
                cl_laser_dragger_outline_color,
                ColorRgba::new(0.1640625, 0.015625, 0.015625, 1.0),
                false
            );
            let dragger_in = color_line!(
                ID_LASER_DRAGGER_IN,
                left_view,
                &localize("Dragger Inner Color"),
                cl_laser_dragger_inner_color,
                ColorRgba::new(0.8666666, 0.3725490, 0.3725490, 1.0),
                false
            );

            left_view = left_view.h_split_top(4.0 * MARGIN_SMALL).1;
            let (button, rest) = left_view.h_split_top(LINE_SIZE);
            left_view = rest;
            if self.do_button_menu_simple(
                ui,
                st.ids[ID_ALL_TO_RIFLE],
                &localize("Set all to Rifle"),
                0,
                &button,
            ) != 0
            {
                let c = ctx.client.config_mut();
                c.cl_laser_sg_outline_color = c.cl_laser_rifle_outline_color;
                c.cl_laser_sg_inner_color = c.cl_laser_rifle_inner_color;
                c.cl_laser_door_outline_color = c.cl_laser_rifle_outline_color;
                c.cl_laser_door_inner_color = c.cl_laser_rifle_inner_color;
                c.cl_laser_freeze_outline_color = c.cl_laser_rifle_outline_color;
                c.cl_laser_freeze_inner_color = c.cl_laser_rifle_inner_color;
                c.cl_laser_dragger_outline_color = c.cl_laser_rifle_outline_color;
                c.cl_laser_dragger_inner_color = c.cl_laser_rifle_inner_color;
            }

            // values taken from the CL commands
            left_view = left_view.h_split_top(2.0 * MARGIN_SMALL).1;
            let (button, _) = left_view.h_split_top(LINE_SIZE);
            if self.do_button_menu_simple(
                ui,
                st.ids[ID_ALL_TO_DEFAULT],
                &localize("Reset to defaults"),
                0,
                &button,
            ) != 0
            {
                let c = ctx.client.config_mut();
                c.cl_laser_rifle_outline_color = 11176233;
                c.cl_laser_rifle_inner_color = 11206591;
                c.cl_laser_sg_outline_color = 1866773;
                c.cl_laser_sg_inner_color = 1467241;
                c.cl_laser_door_outline_color = 7667473;
                c.cl_laser_door_inner_color = 7701379;
                c.cl_laser_freeze_outline_color = 11613223;
                c.cl_laser_freeze_inner_color = 12001153;
                c.cl_laser_dragger_outline_color = 57618;
                c.cl_laser_dragger_inner_color = 42398;
            }

            // ***** Laser Preview ***** //
            headline!(&localize("Preview"), right_view);
            right_view = right_view.h_split_top(MARGIN_SMALL).1;

            const LASER_PREVIEW_HEIGHT: f32 = 60.0;
            for (out, inn, ty) in [
                (rifle_out, rifle_in, LASERTYPE_RIFLE),
                (sg_out, sg_in, LASERTYPE_SHOTGUN),
                (door_out, door_in, LASERTYPE_DOOR),
                (freeze_out, freeze_in, LASERTYPE_FREEZE),
                (dragger_out, dragger_in, LASERTYPE_DRAGGER),
            ] {
                let (laser_preview, rest) = right_view.h_split_top(LASER_PREVIEW_HEIGHT);
                right_view = rest.h_split_top(2.0 * MARGIN_SMALL).1;
                self.do_laser_preview(ui, ctx, &laser_preview, out, inn, ty);
            }
        }
    }

    /// The chat preview of the chat tab.
    fn render_chat_preview(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, preview_view: UiRect) {
        let cfg = ctx.config().clone();
        let system_color = hsla_rgb(cfg.cl_message_system_color, false);
        let highlighted_color = hsla_rgb(cfg.cl_message_highlight_color, false);
        let team_color = hsla_rgb(cfg.cl_message_team_color, false);
        let friend_color = hsla_rgb(cfg.cl_message_friend_color, false);
        let normal_color = hsla_rgb(cfg.cl_message_color, false);
        let client_color = hsla_rgb(cfg.cl_message_client_color, false);
        let default_name_color = ColorRgba::new(0.8, 0.8, 0.8, 1.0);

        let old = cfg.cl_chat_old != 0;
        let real_font_size = Chat::font_size(&cfg) * 2.0;
        let real_msg_padding_x = if !old {
            Chat::message_padding_x(&cfg)
        } else {
            0.0
        } * 2.0;
        let real_msg_padding_y = if !old {
            Chat::message_padding_y(&cfg)
        } else {
            0.0
        } * 2.0;
        let real_msg_padding_tee = if !old {
            Chat::message_tee_size(&cfg) + MESSAGE_TEE_PADDING_RIGHT
        } else {
            0.0
        } * 2.0;
        let real_offset_y = real_font_size + real_msg_padding_y;

        let x = real_msg_padding_x / 2.0 + preview_view.x;
        let mut y = preview_view.y;
        let line_width =
            cfg.cl_chat_width as f32 * 2.0 - (real_msg_padding_x * 1.5) - real_msg_padding_tee;

        let player_name = crate::gameclient::mask_identity_str(ctx, ctx.client.player_name());

        let idle = AnimState::idle();
        let real_tee_size = Chat::message_tee_size(&cfg) * 2.0;
        let real_tee_size_halved = Chat::message_tee_size(&cfg);
        const TW_SKIN_UNRELIABLE_OFFSET: f32 = -0.25;
        let offset_tee_y = real_tee_size_halved;
        let full_height_minus_tee = real_offset_y - real_tee_size;

        let mut lines: Vec<PreviewLine> = Vec::new();
        let mut set_preview_line =
            |index: usize, client_id: i32, name: &str, text: &str, flag: i32, repeats: i32| {
                if lines.len() <= index {
                    lines.push(PreviewLine::default());
                }
                let line = &mut lines[index];
                line.client_id = client_id;
                line.team = flag & FLAG_TEAM != 0;
                line.friend = flag & FLAG_FRIEND != 0;
                line.player = client_id >= 0;
                line.highlighted = flag & FLAG_HIGHLIGHT != 0;
                line.client = flag & FLAG_CLIENT != 0;
                line.times_repeated = repeats;
                line.name = renet_console::cstr::copy_trunc_str(name, 64);
                line.text = renet_console::cstr::copy_trunc_str(text, 256);
            };

        // Set preview lines
        {
            let b = renet_console::cstr::copy_trunc_str(
                &format!("'{player_name}' entered and joined the game"),
                128,
            );
            set_preview_line(PREVIEW_SYS, -1, "*** ", &b, 0, 0);

            let b = renet_console::cstr::copy_trunc_str(
                &format!("Hey, how are you {player_name}?"),
                128,
            );
            set_preview_line(PREVIEW_HIGHLIGHT, 7, "Random Tee", &b, FLAG_HIGHLIGHT, 0);

            set_preview_line(
                PREVIEW_TEAM,
                11,
                "Your Teammate",
                "Let's speedrun this!",
                FLAG_TEAM,
                0,
            );
            set_preview_line(PREVIEW_FRIEND, 8, "Friend", "Hello there", FLAG_FRIEND, 0);
            set_preview_line(
                PREVIEW_SPAMMER,
                9,
                "Spammer",
                "Hey fools, I'm spamming here!",
                0,
                5,
            );
            set_preview_line(
                PREVIEW_CLIENT,
                -1,
                "— ",
                "Echo command executed",
                FLAG_CLIENT,
                0,
            );
        }

        for (index, skin_name) in [
            (1, "pinky"),
            (2, "default"),
            (3, "cammostripes"),
            (4, "beast"),
        ] {
            let skin = ctx.comps.skins().find(&cfg, skin_name);
            if index < lines.len() {
                lines[index].render_info.size = real_tee_size;
                lines[index].render_info.apply(&skin);
            }
        }

        let render_preview =
            |ui: &mut UiCtx<'_>, line_index: usize, px: i32, py: i32, render: bool| -> GVec2 {
                if line_index >= lines.len() {
                    return GVec2::new(0.0, 0.0);
                }
                let mut local_cursor = TextCursor::default();
                local_cursor.set_position(GVec2::new(px as f32, py as f32));
                local_cursor.font_size = real_font_size;
                local_cursor.flags = if render { TEXTFLAG_RENDER } else { 0 };
                local_cursor.line_width = line_width;
                let line = &lines[line_index];

                let client_id =
                    if cfg.cl_show_ids != 0 && line.client_id >= 0 && !line.name.is_empty() {
                        crate::gameclient::format_client_id(
                            0,
                            line.client_id,
                            crate::gameclient::ClientIdFormat::IndentForce,
                        )
                    } else {
                        String::new()
                    };

                let count = if line.client_id < 0 {
                    format!("[{}] ", line.times_repeated + 1)
                } else {
                    format!(" [{}]", line.times_repeated + 1)
                };

                if line.player {
                    local_cursor.x += real_msg_padding_tee;

                    if line.friend && cfg.cl_message_friend != 0 {
                        if render {
                            ui.text.set_text_color(friend_color);
                        }
                        ui.text.text_ex(ui.gfx, &mut local_cursor, "♥ ", None);
                    }
                }

                let name_color = if line.team {
                    let c = crate::gameclient::calculate_name_color(ColorHSLA::from_packed(
                        cfg.cl_message_team_color,
                        false,
                    ));
                    ColorRgba::new(c.x, c.y, c.z, c.a)
                } else if line.player {
                    default_name_color
                } else if line.client {
                    client_color
                } else {
                    system_color
                };

                if render {
                    ui.text.set_text_color(name_color);
                }

                ui.text.text_ex(ui.gfx, &mut local_cursor, &client_id, None);
                ui.text.text_ex(ui.gfx, &mut local_cursor, &line.name, None);

                if line.times_repeated > 0 {
                    if render {
                        ui.text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 0.3));
                    }
                    ui.text.text_ex(ui.gfx, &mut local_cursor, &count, None);
                }

                if line.client_id >= 0 && !line.name.is_empty() {
                    if render {
                        ui.text.set_text_color(name_color);
                    }
                    ui.text.text_ex(ui.gfx, &mut local_cursor, ": ", None);
                }

                let mut append_cursor = local_cursor.clone();
                append_cursor.longest_line_width = 0.0;
                if !old {
                    append_cursor.start_x = local_cursor.x;
                    append_cursor.line_width -= local_cursor.longest_line_width;
                }

                if render {
                    if line.highlighted {
                        ui.text.set_text_color(highlighted_color);
                    } else if line.team {
                        ui.text.set_text_color(team_color);
                    } else if line.player {
                        ui.text.set_text_color(normal_color);
                    }
                }

                ui.text
                    .text_ex(ui.gfx, &mut append_cursor, &line.text, None);
                if render {
                    ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
                }

                GVec2::new(
                    local_cursor.longest_line_width + append_cursor.longest_line_width,
                    append_cursor.height() + real_msg_padding_y,
                )
            };

        // Backgrounds first
        if !old {
            ui.gfx.texture_clear();
            ui.gfx.quads_begin();
            ui.gfx
                .set_color(hsla_rgb(cfg.cl_chat_background_color, true));

            let mut temp_y = y;
            let real_background_rounding = Chat::message_rounding(&cfg) * 2.0;

            let render_message_background = |ui: &mut UiCtx<'_>, line_index: usize, temp_y: f32| {
                let size = render_preview(ui, line_index, 0, 0, false);
                ui.gfx.draw_rect_ext(
                    x - real_msg_padding_x / 2.0,
                    temp_y - real_msg_padding_y / 2.0,
                    size.x + real_msg_padding_x * 1.5,
                    size.y,
                    real_background_rounding,
                    Corners::ALL,
                );
                size.y
            };

            if cfg.cl_show_chat_system != 0 {
                temp_y += render_message_background(ui, PREVIEW_SYS, temp_y);
            }

            if cfg.cl_show_chat_friends == 0 {
                if cfg.cl_show_chat_team_members_only == 0 {
                    temp_y += render_message_background(ui, PREVIEW_HIGHLIGHT, temp_y);
                }
                temp_y += render_message_background(ui, PREVIEW_TEAM, temp_y);
            }

            if cfg.cl_show_chat_team_members_only == 0 {
                temp_y += render_message_background(ui, PREVIEW_FRIEND, temp_y);
            }

            if cfg.cl_show_chat_friends == 0 && cfg.cl_show_chat_team_members_only == 0 {
                temp_y += render_message_background(ui, PREVIEW_SPAMMER, temp_y);
            }

            render_message_background(ui, PREVIEW_CLIENT, temp_y);

            ui.gfx.quads_end();
        }

        let render_config = crate::components::map_layers::render_config(ctx);
        let render_tools = ctx.media.render_tools.clone();
        let render_tee = |ui: &mut UiCtx<'_>, info: &TeeRenderInfo, y: f32| {
            if let Some(rt) = render_tools.borrow().as_ref() {
                rt.render_tee(
                    ui.gfx,
                    &render_config,
                    &idle,
                    info,
                    EMOTE_NORMAL,
                    GVec2::new(1.0, 0.1),
                    GVec2::new(
                        x + real_tee_size_halved,
                        y + offset_tee_y + full_height_minus_tee / 2.0 + TW_SKIN_UNRELIABLE_OFFSET,
                    ),
                    1.0,
                );
            }
        };

        // System
        if cfg.cl_show_chat_system != 0 {
            y += render_preview(ui, PREVIEW_SYS, x as i32, y as i32, true).y;
        }

        if cfg.cl_show_chat_friends == 0 {
            // Highlighted
            if !old && cfg.cl_show_chat_team_members_only == 0 {
                render_tee(ui, &lines[PREVIEW_HIGHLIGHT].render_info, y);
            }
            if cfg.cl_show_chat_team_members_only == 0 {
                y += render_preview(ui, PREVIEW_HIGHLIGHT, x as i32, y as i32, true).y;
            }

            // Team
            if !old {
                render_tee(ui, &lines[PREVIEW_TEAM].render_info, y);
            }
            y += render_preview(ui, PREVIEW_TEAM, x as i32, y as i32, true).y;
        }

        // Friend
        if !old && cfg.cl_show_chat_team_members_only == 0 {
            render_tee(ui, &lines[PREVIEW_FRIEND].render_info, y);
        }
        if cfg.cl_show_chat_team_members_only == 0 {
            y += render_preview(ui, PREVIEW_FRIEND, x as i32, y as i32, true).y;
        }

        // Normal
        if cfg.cl_show_chat_friends == 0 && cfg.cl_show_chat_team_members_only == 0 {
            if !old {
                render_tee(ui, &lines[PREVIEW_SPAMMER].render_info, y);
            }
            y += render_preview(ui, PREVIEW_SPAMMER, x as i32, y as i32, true).y;
        }
        // Client
        render_preview(ui, PREVIEW_CLIENT, x as i32, y as i32, true);

        ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
    }

    /// The previews of the hook collision tab.
    fn render_hook_collision_preview(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        right_view: &mut UiRect,
        st: &AppearanceState,
    ) {
        const MARGIN_SMALL: f32 = 5.0;
        let cfg = ctx.config().clone();
        let hook_coll_alpha = cfg.cl_hook_coll_alpha as f32 / 100.0;

        let do_hook_collision = |ui: &mut UiCtx<'_>,
                                 pos: GVec2,
                                 length: f32,
                                 size: i32,
                                 color: ColorRgba,
                                 tip_color: ColorRgba,
                                 invert: bool| {
            let mut color_modified = color;
            if invert {
                color_modified = ColorRgba::new(
                    1.0 - color_modified.r,
                    1.0 - color_modified.g,
                    1.0 - color_modified.b,
                    color_modified.a,
                );
            }
            color_modified.a = hook_coll_alpha;
            let mut tip_color_modified = tip_color;
            tip_color_modified.a *= hook_coll_alpha;
            ui.gfx.texture_clear();
            if size > 0 {
                ui.gfx.quads_begin();
                ui.gfx.set_color(color_modified);
                let line_width = 0.5 + (size - 1) as f32 * 0.25;
                ui.gfx.quads_draw_tl(&[QuadItem::new(
                    pos.x,
                    pos.y - line_width,
                    length,
                    line_width * 2.0,
                )]);
                if tip_color.a > 0.0 {
                    ui.gfx.set_color(tip_color_modified);
                    ui.gfx.quads_draw_tl(&[QuadItem::new(
                        pos.x + length,
                        pos.y - line_width,
                        15.0,
                        line_width * 2.0,
                    )]);
                }
                ui.gfx.quads_end();
            } else {
                ui.gfx.lines_begin();
                ui.gfx.set_color(color_modified);
                ui.gfx.lines_draw(&[LineItem {
                    x0: pos.x,
                    y0: pos.y,
                    x1: pos.x + length,
                    y1: pos.y,
                }]);
                if tip_color.a > 0.0 {
                    ui.gfx.set_color(tip_color_modified);
                    ui.gfx.lines_draw(&[LineItem {
                        x0: pos.x + length,
                        y0: pos.y,
                        x1: pos.x + length + 15.0,
                        y1: pos.y,
                    }]);
                }
                ui.gfx.lines_end();
            }
        };

        let (own_skin, dummy_skin) = {
            let skins = ctx.comps.skins();
            (
                skins.find(&cfg, &cfg.player_skin),
                skins.find(&cfg, &cfg.dummy_skin),
            )
        };
        let mut own_skin_info = TeeRenderInfo::default();
        own_skin_info.apply(&own_skin);
        own_skin_info.apply_colors(
            cfg.player_use_custom_color != 0,
            cfg.player_color_body as i32,
            cfg.player_color_feet as i32,
        );
        own_skin_info.size = 50.0;

        let mut dummy_skin_info = TeeRenderInfo::default();
        dummy_skin_info.apply(&dummy_skin);
        dummy_skin_info.apply_colors(
            cfg.dummy_use_custom_color != 0,
            cfg.dummy_color_body as i32,
            cfg.dummy_color_feet as i32,
        );
        dummy_skin_info.size = 50.0;

        let render_config = crate::components::map_layers::render_config(ctx);
        let render_tools = ctx.media.render_tools.clone();
        let idle = AnimState::idle();
        let render_tee = |ui: &mut UiCtx<'_>, info: &TeeRenderInfo, pos: GVec2| {
            if let Some(rt) = render_tools.borrow().as_ref() {
                rt.render_tee(
                    ui.gfx,
                    &render_config,
                    &idle,
                    info,
                    0,
                    GVec2::new(1.0, 0.0),
                    pos,
                    1.0,
                );
            }
        };

        // `GetEntities(MAP_IMAGE_ENTITY_LAYER_TYPE_ALL_EXCEPT_SWITCH)`
        let entities = {
            use renet_render::MapImages as _;
            let gi = ctx.gs.game_info.clone();
            let mi = ctx.comps.map_images();
            mi.entities_masked = !gi.dont_mask_entities;
            mi.entities_mod_type = crate::components::map_images::entities_mod_type(&gi);
            mi.get_entities(
                ui.gfx,
                renet_render::interfaces::MapImageEntityLayerType::AllExceptSwitch,
            )
        };
        let render_tile = |ui: &mut UiCtx<'_>, rect: &UiRect, index: i32| {
            ui.gfx.texture_clear();
            ui.gfx.texture_set(entities);
            ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
            let mut rm = renet_render::render_map::RenderMap {
                graphics: ui.gfx,
                text: ui.text,
                config: &render_config,
            };
            rm.render_tile(
                rect.x as i32,
                rect.y as i32,
                index as u8,
                32.0,
                ColorRgba::new(1.0, 1.0, 1.0, 1.0),
            );
        };

        const LINE_LENGTH: f32 = 150.0;
        const LEFT_MARGIN: f32 = 30.0;

        let pressed = st.hook_coll_pressed;

        // ***** Unhookable Tile Preview *****
        let (preview_no_coll, rest) = right_view.h_split_top(50.0);
        *right_view = rest.h_split_top(4.0 * MARGIN_SMALL).1;
        let tee_render_pos = GVec2::new(
            preview_no_coll.x + LEFT_MARGIN,
            preview_no_coll.y + preview_no_coll.h / 2.0,
        );
        do_hook_collision(
            ui,
            tee_render_pos,
            preview_no_coll.w - LINE_LENGTH,
            cfg.cl_hook_coll_size,
            hsla_rgb(cfg.cl_hook_coll_color_no_coll, false),
            ColorRgba::new(0.0, 0.0, 0.0, 0.0),
            pressed,
        );
        render_tee(ui, &own_skin_info, tee_render_pos);

        let (_, no_hook_tile_rect) = preview_no_coll.v_split_right(LINE_LENGTH);
        let (no_hook_tile_rect, _) = no_hook_tile_rect.v_split_left(50.0);
        let no_hook_tile_rect = no_hook_tile_rect.margin(10.0);

        // Render unhookable tile
        render_tile(ui, &no_hook_tile_rect, renet_map::mapitems::TILE_NOHOOK);

        // ***** Hookable Tile Preview *****
        let (preview_coll, rest) = right_view.h_split_top(50.0);
        *right_view = rest.h_split_top(4.0 * MARGIN_SMALL).1;
        let tee_render_pos = GVec2::new(
            preview_coll.x + LEFT_MARGIN,
            preview_coll.y + preview_coll.h / 2.0,
        );
        do_hook_collision(
            ui,
            tee_render_pos,
            preview_coll.w - LINE_LENGTH,
            cfg.cl_hook_coll_size,
            hsla_rgb(cfg.cl_hook_coll_color_hookable_coll, false),
            ColorRgba::new(0.0, 0.0, 0.0, 0.0),
            pressed,
        );
        render_tee(ui, &own_skin_info, tee_render_pos);

        let (_, hook_tile_rect) = preview_coll.v_split_right(LINE_LENGTH);
        let (hook_tile_rect, _) = hook_tile_rect.v_split_left(50.0);
        let hook_tile_rect = hook_tile_rect.margin(10.0);

        // Render hookable tile
        render_tile(ui, &hook_tile_rect, renet_map::mapitems::TILE_SOLID);

        // ***** Hook Dummy Preview *****
        let (preview_coll, rest) = right_view.h_split_top(50.0);
        *right_view = rest.h_split_top(4.0 * MARGIN_SMALL).1;
        let tee_render_pos = GVec2::new(
            preview_coll.x + LEFT_MARGIN,
            preview_coll.y + preview_coll.h / 2.0,
        );
        let dummy_render_pos = GVec2::new(
            preview_coll.x + preview_coll.w - LINE_LENGTH - 5.0 + LEFT_MARGIN,
            preview_coll.y + preview_coll.h / 2.0,
        );
        do_hook_collision(
            ui,
            tee_render_pos,
            preview_coll.w - LINE_LENGTH - 15.0,
            cfg.cl_hook_coll_size,
            hsla_rgb(cfg.cl_hook_coll_color_tee_coll, false),
            ColorRgba::new(0.0, 0.0, 0.0, 0.0),
            pressed,
        );
        render_tee(ui, &dummy_skin_info, dummy_render_pos);
        render_tee(ui, &own_skin_info, tee_render_pos);

        // ***** Hook Dummy Reverse Preview *****
        let (preview_coll, rest) = right_view.h_split_top(50.0);
        *right_view = rest.h_split_top(4.0 * MARGIN_SMALL).1;
        let tee_render_pos = GVec2::new(
            preview_coll.x + LEFT_MARGIN,
            preview_coll.y + preview_coll.h / 2.0,
        );
        let dummy_render_pos = GVec2::new(
            preview_coll.x + preview_coll.w - LINE_LENGTH - 5.0 + LEFT_MARGIN,
            preview_coll.y + preview_coll.h / 2.0,
        );
        do_hook_collision(
            ui,
            tee_render_pos,
            preview_coll.w - LINE_LENGTH - 15.0,
            cfg.cl_hook_coll_size_other,
            hsla_rgb(cfg.cl_hook_coll_color_tee_coll, false),
            ColorRgba::new(0.0, 0.0, 0.0, 0.0),
            false,
        );
        render_tee(ui, &own_skin_info, dummy_render_pos);
        render_tee(ui, &dummy_skin_info, tee_render_pos);

        // ***** Hook Line Tip Preview *****
        let (preview_coll, rest) = right_view.h_split_top(50.0);
        *right_view = rest.h_split_top(4.0 * MARGIN_SMALL).1;
        let tee_render_pos = GVec2::new(
            preview_coll.x + LEFT_MARGIN,
            preview_coll.y + preview_coll.h / 2.0,
        );
        do_hook_collision(
            ui,
            tee_render_pos,
            preview_coll.w - LINE_LENGTH - 15.0,
            cfg.cl_hook_coll_size,
            hsla_rgb(cfg.cl_hook_coll_color_no_coll, false),
            hsla_rgb(cfg.cl_hook_coll_tip_color, true),
            pressed,
        );
        render_tee(ui, &own_skin_info, tee_render_pos);
    }

    /// `DoLaserPreview`.
    pub(crate) fn do_laser_preview(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        rect: &UiRect,
        laser_outline_color: renet_ui::color::ColorHsla,
        laser_inner_color: renet_ui::color::ColorHsla,
        laser_type: i32,
    ) {
        let section = *rect;
        let from = renet_game::vmath::Vec2::new(section.x + 30.0, section.y + section.h / 2.0);
        let pos =
            renet_game::vmath::Vec2::new(section.x + section.w - 20.0, section.y + section.h / 2.0);

        let to_console = |c: renet_ui::color::ColorHsla| ColorHSLA::new(c.h, c.s, c.l, c.a);
        let outer_color = hsla_to_rgb(to_console(laser_outline_color));
        let inner_color = hsla_to_rgb(to_console(laser_inner_color));
        let ticks_head = ctx.client.global_time() * ctx.client.game_tick_speed() as f32;

        // TicksBody = 4.0 for less laser width for weapon alignment
        {
            let items = ctx.comps.items.take().expect("items busy");
            let it = items
                .as_any()
                .downcast_ref::<crate::components::items::Items>()
                .expect("items");
            it.render_laser_gfx(
                ctx,
                ui.gfx,
                from,
                pos,
                outer_color,
                inner_color,
                4.0,
                ticks_head,
                laser_type,
            );
            ctx.comps.items = Some(items);
        }

        let cfg = ctx.config().clone();
        let render_config = crate::components::map_layers::render_config(ctx);
        let render_tools = ctx.media.render_tools.clone();
        match laser_type {
            LASERTYPE_RIFLE | LASERTYPE_SHOTGUN => {
                let (texture, sprite) = if laser_type == LASERTYPE_RIFLE {
                    (
                        ctx.gs.game_skin.sprite_weapon_laser,
                        renet_protocol::data::SPRITE_WEAPON_LASER_BODY,
                    )
                } else {
                    (
                        ctx.gs.game_skin.sprite_weapon_shotgun,
                        renet_protocol::data::SPRITE_WEAPON_SHOTGUN_BODY,
                    )
                };
                ui.gfx.texture_set(texture);
                ui.gfx.select_sprite(sprite, 0);
                ui.gfx.quads_begin();
                ui.gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
                ui.gfx
                    .draw_sprite(section.x + 30.0, section.y + section.h / 2.0, 60.0);
                ui.gfx.quads_end();
            }
            LASERTYPE_DRAGGER => {
                let skin = ctx.comps.skins().find(&cfg, &cfg.player_skin);
                let mut tee_render_info = TeeRenderInfo::default();
                tee_render_info.apply(&skin);
                tee_render_info.apply_colors(
                    cfg.player_use_custom_color != 0,
                    cfg.player_color_body as i32,
                    cfg.player_color_feet as i32,
                );
                tee_render_info.size = 64.0;
                if let Some(rt) = render_tools.borrow().as_ref() {
                    rt.render_tee(
                        ui.gfx,
                        &render_config,
                        &AnimState::idle(),
                        &tee_render_info,
                        EMOTE_NORMAL,
                        GVec2::new(-1.0, 0.0),
                        GVec2::new(pos.x, pos.y),
                        1.0,
                    );
                }
            }
            LASERTYPE_FREEZE => {
                let skin = if cfg.cl_show_ninja != 0 {
                    ctx.comps.skins().find(&cfg, "x_ninja")
                } else {
                    ctx.comps.skins().find(&cfg, &cfg.player_skin)
                };
                let mut tee_render_info = TeeRenderInfo::default();
                tee_render_info.apply(&skin);
                tee_render_info.tee_render_flags = TEE_EFFECT_FROZEN;
                tee_render_info.size = 64.0;
                tee_render_info.color_body = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                tee_render_info.color_feet = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                if let Some(rt) = render_tools.borrow().as_ref() {
                    rt.render_tee(
                        ui.gfx,
                        &render_config,
                        &AnimState::idle(),
                        &tee_render_info,
                        EMOTE_PAIN,
                        GVec2::new(1.0, 0.0),
                        GVec2::new(from.x, from.y),
                        1.0,
                    );
                }
            }
            _ => {
                let items = ctx.comps.items.take().expect("items busy");
                let it = items
                    .as_any()
                    .downcast_ref::<crate::components::items::Items>()
                    .expect("items");
                it.render_laser_gfx(
                    ctx,
                    ui.gfx,
                    from,
                    from,
                    outer_color,
                    inner_color,
                    4.0,
                    ticks_head,
                    laser_type,
                );
                ctx.comps.items = Some(items);
            }
        }
    }
}
