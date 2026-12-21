//! `CMenus::RenderSettingsTee7` (`menus_settings_tee7.cpp`): the Tee tab on
//! 0.7 servers.

use renet_console::keys::{KEY_F5, KEY_R};
use renet_graphics::{ColorRgba, Corners, Vec2 as GVec2};
use renet_protocol::game::{
    EMOTE_HAPPY, EMOTE_NORMAL, GAMEFLAG_TEAMS, NUM_EMOTES, TEAM_BLUE, TEAM_RED,
};
use renet_render::render_tools::{AnimState, RenderTools, SkinDescriptor, TeeRenderInfo};
use renet_text::{
    FontPreset, TEXT_RENDER_FLAG_NO_OVERSIZE, TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT,
    TEXT_RENDER_FLAG_NO_X_BEARING, TEXT_RENDER_FLAG_NO_Y_BEARING,
    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH, TEXTALIGN_MC, TEXTALIGN_ML,
};
use renet_ui::{
    BUTTONFLAG_LEFT, HOTKEY_DELETE, HOTKEY_ENTER, HOTKEY_ESCAPE, LabelProperties, LineInput,
    ListBox, UiCtx, UiId, UiRect,
};

use super::settings::sync_input;
use super::*;
use crate::component::Ctx;
use crate::components::skins7::{
    self, DARKEST_LGT7, SKIN_PART_NAMES_LOCALIZED, SKINFLAG_SPECIAL, SKINFLAG_STANDARD,
    SKINPART_EYES, SKINPART_MARKING, Skins7,
};
use crate::localization::{localize, localize_ctx};
use crate::state::NUM_SKINPARTS;

const ICON_FLAGS: u32 = TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
    | TEXT_RENDER_FLAG_NO_X_BEARING
    | TEXT_RENDER_FLAG_NO_Y_BEARING
    | TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT
    | TEXT_RENDER_FLAG_NO_OVERSIZE;

const DICE: [&str; 6] = [
    renet_ui::font_icon::DICE_ONE,
    renet_ui::font_icon::DICE_TWO,
    renet_ui::font_icon::DICE_THREE,
    renet_ui::font_icon::DICE_FOUR,
    renet_ui::font_icon::DICE_FIVE,
    renet_ui::font_icon::DICE_SIX,
];

/// The 0.7 Tee tab members of `CMenus` and the statics of its functions.
pub struct Tee7State {
    pub custom_skin_menu: bool,
    pub tee_part_selected: usize,
    /// `m_pSelectedSkin`: the selected skin's name.
    pub selected_skin: Option<String>,
    pub selected_skin_index7: i32,
    pub deleted_skin_index7: i32,
    /// `m_SkinNameInput`.
    pub skin_name_input: LineInput,
    player_tab: UiId,
    dummy_tab: UiId,
    basic_tab: UiId,
    custom_tab: UiId,
    interactive_tee_id: UiId,
    save_button: UiId,
    delete_button: UiId,
    skin_filter_input: LineInput,
    directory_button: UiId,
    refresh_button: UiId,
    skin_part_buttons: [UiId; NUM_SKINPARTS],
    random_skin_button: UiId,
    current_die: Option<usize>,
    last_selection_time: f32,
    skin_list_box: ListBox,
    part_list_box: ListBox,
    skin_ids: Vec<UiId>,
    part_ids: [Vec<UiId>; NUM_SKINPARTS],
}

impl Default for Tee7State {
    fn default() -> Self {
        Tee7State {
            custom_skin_menu: false,
            tee_part_selected: skins7::SKINPART_BODY,
            selected_skin: None,
            selected_skin_index7: -1,
            deleted_skin_index7: -1,
            skin_name_input: LineInput::new(
                renet_protocol::system7::MAX_SKIN_ARRAY_SIZE as usize,
                renet_protocol::system7::MAX_SKIN_LENGTH as usize,
            ),
            player_tab: UiId::new_unique(),
            dummy_tab: UiId::new_unique(),
            basic_tab: UiId::new_unique(),
            custom_tab: UiId::new_unique(),
            interactive_tee_id: UiId::new_unique(),
            save_button: UiId::new_unique(),
            delete_button: UiId::new_unique(),
            skin_filter_input: LineInput::with_size(25),
            directory_button: UiId::new_unique(),
            refresh_button: UiId::new_unique(),
            skin_part_buttons: std::array::from_fn(|_| UiId::new_unique()),
            random_skin_button: UiId::new_unique(),
            current_die: None,
            last_selection_time: -10.0,
            skin_list_box: ListBox::new(),
            part_list_box: ListBox::new(),
            skin_ids: Vec::new(),
            part_ids: Default::default(),
        }
    }
}

/// The skin variables of a dummy, validated with `GameFlags`.
fn validated_parts(
    ctx: &mut Ctx<'_>,
    dummy: usize,
    game_flags: i32,
) -> (
    [String; NUM_SKINPARTS],
    [i32; NUM_SKINPARTS],
    [i32; NUM_SKINPARTS],
) {
    let cfg = ctx.client.config_mut();
    let mut names: [String; NUM_SKINPARTS] = std::array::from_fn(|part| {
        crate::util::str_copy(
            skins7::skin_part_var(cfg, dummy, part),
            renet_protocol::system7::MAX_SKIN_ARRAY_SIZE as usize,
        )
    });
    let mut uccs: [i32; NUM_SKINPARTS] =
        std::array::from_fn(|part| *skins7::ucc_var(cfg, dummy, part));
    let mut colors: [i32; NUM_SKINPARTS] =
        std::array::from_fn(|part| *skins7::color_var(cfg, dummy, part) as i32);
    ctx.comps
        .skins7()
        .validate_skin_parts(&mut names, &mut uccs, &mut colors, game_flags);
    (names, uccs, colors)
}

/// A stable id per list position (the item's address upstream).
fn ids(v: &mut Vec<UiId>, n: usize) -> &[UiId] {
    while v.len() < n {
        v.push(UiId::new_unique());
    }
    &v[..n]
}

impl Menus {
    /// `RenderSettingsTee7`.
    pub(super) fn render_settings_tee7(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        let mut st = std::mem::take(&mut self.tee7);
        let (main_view, buttons) = main_view.h_split_bottom(20.0);
        let (main_view, _) = main_view.h_split_bottom(5.0);
        let (buttons, refresh_button) = buttons.v_split_right(25.0);
        let (buttons, _) = buttons.v_split_right(10.0);
        let (buttons, directory_button) = buttons.v_split_right(140.0);
        let (quick_search, buttons) = buttons.v_split_left(220.0);
        let buttons = buttons.v_split_left(10.0).1;
        let (save_delete_button, _buttons) = buttons.v_split_left(120.0);
        let (tab_bars, main_view) = main_view.h_split_top(50.0);
        let main_view = main_view.h_split_top(10.0).1;
        let (tab_bars, skin_preview) = tab_bars.v_split_mid(20.0);

        let (tab_bar, tab_bars) = tab_bars.h_split_top(20.0);
        let (left_tab, right_tab) = tab_bar.v_split_mid(0.0);
        let tab_bars = tab_bars.h_split_top(10.0).1;

        skin_preview.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.25),
            Corners::ALL,
            5.0,
        );
        let skin_preview = skin_preview.v_margin(10.0);
        let (skin_preview, blue_team_skin_preview) = skin_preview.v_split_right(50.0);
        let (skin_preview, _) = skin_preview.v_split_right(10.0);
        let (skin_preview, red_team_skin_preview) = skin_preview.v_split_right(50.0);
        let (skin_preview, _) = skin_preview.v_split_right(10.0);
        let (skin_preview, normal_skin_preview) = skin_preview.v_split_right(50.0);
        let (skin_preview, _) = skin_preview.v_split_right(10.0);

        let dummy = self.settings.dummy;
        if self.do_button_menu_tab(
            ui,
            st.player_tab,
            &localize("Player"),
            !dummy,
            &left_tab,
            Corners::L,
            None,
            None,
            None,
            None,
            4.0,
        ) != 0
        {
            self.settings.dummy = false;
        }

        if self.do_button_menu_tab(
            ui,
            st.dummy_tab,
            &localize("Dummy"),
            dummy,
            &right_tab,
            Corners::R,
            None,
            None,
            None,
            None,
            4.0,
        ) != 0
        {
            self.settings.dummy = true;
        }

        let (tab_bar, _tab_bars) = tab_bars.h_split_top(20.0);
        let (left_tab, right_tab) = tab_bar.v_split_mid(0.0);

        if self.do_button_menu_tab(
            ui,
            st.basic_tab,
            &localize("Basic"),
            !st.custom_skin_menu,
            &left_tab,
            Corners::L,
            None,
            None,
            None,
            None,
            4.0,
        ) != 0
        {
            st.custom_skin_menu = false;
        }

        if self.do_button_menu_tab(
            ui,
            st.custom_tab,
            &localize("Custom"),
            st.custom_skin_menu,
            &right_tab,
            Corners::R,
            None,
            None,
            None,
            None,
            4.0,
        ) != 0
        {
            st.custom_skin_menu = true;
            if st.custom_skin_menu
                && let Some(name) = st.selected_skin.clone()
            {
                let flags = ctx
                    .comps
                    .skins7()
                    .skins()
                    .iter()
                    .find(|s| s.name == name)
                    .map_or(0, |s| s.flags);
                if flags & SKINFLAG_STANDARD != 0 {
                    st.skin_name_input.set("copy_");
                    st.skin_name_input.append(&name);
                } else {
                    st.skin_name_input.set(&name);
                }
            }
        }

        let dummy = self.settings.dummy as usize;
        let cl_dummy = ctx.config().cl_dummy as usize;
        let render_config = crate::components::map_layers::render_config(ctx);
        let render_tools = ctx.media.render_tools.clone();

        // validate skin parts for solo mode
        let (names, uccs, colors) = validated_parts(ctx, dummy, 0);

        let mut own_skin_info = TeeRenderInfo {
            size: 50.0,
            ..TeeRenderInfo::default()
        };
        {
            let skins7 = ctx.comps.skins7();
            for part in 0..NUM_SKINPARTS {
                skins7
                    .find_skin_part_ref(part, &names[part], false)
                    .apply_to(&mut own_skin_info.sixup[cl_dummy]);
                Skins7::apply_color_to(
                    &mut own_skin_info.sixup[cl_dummy],
                    uccs[part] != 0,
                    colors[part],
                    part,
                );
            }
        }

        let buf = format!("{}:", localize("Your skin"));
        ui.do_label(
            &skin_preview,
            &buf,
            14.0,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );

        let idle = AnimState::idle();
        let offset_to_mid =
            RenderTools::render_tee_offset_to_rendered_tee(&render_config, &idle, &own_skin_info);
        {
            // interactive tee: tee looking towards cursor, and it is happy when you touch it
            let tee_position = GVec2::new(
                normal_skin_preview.x + normal_skin_preview.w / 2.0 + offset_to_mid.x,
                normal_skin_preview.y + normal_skin_preview.h / 2.0 + offset_to_mid.y,
            );
            let mouse = ui.ui.mouse_pos();
            let delta_position = GVec2::new(mouse.x - tee_position.x, mouse.y - tee_position.y);
            let distance =
                (delta_position.x * delta_position.x + delta_position.y * delta_position.y).sqrt();
            const INTERACTION_DISTANCE: f32 = 20.0;
            let normalize = |v: GVec2| {
                let l = (v.x * v.x + v.y * v.y).sqrt();
                if l == 0.0 {
                    GVec2::new(0.0, 0.0)
                } else {
                    GVec2::new(v.x / l, v.y / l)
                }
            };
            let tee_direction = if distance < INTERACTION_DISTANCE {
                normalize(GVec2::new(delta_position.x, delta_position.y.max(0.5)))
            } else {
                normalize(delta_position)
            };
            let tee_emote = if distance < INTERACTION_DISTANCE {
                EMOTE_HAPPY
            } else {
                EMOTE_NORMAL
            };
            if let Some(rt) = render_tools.borrow().as_ref() {
                rt.render_tee(
                    ui.gfx,
                    &render_config,
                    &idle,
                    &own_skin_info,
                    tee_emote,
                    tee_direction,
                    tee_position,
                    1.0,
                );
            }
            if distance < INTERACTION_DISTANCE
                && ui.do_button_logic(
                    st.interactive_tee_id,
                    0,
                    &normal_skin_preview,
                    BUTTONFLAG_LEFT,
                ) != 0
            {
                let mut s = ctx.comps.sounds.take().expect("sounds busy");
                s.play(
                    ctx,
                    renet_sound::components::CHN_GUI,
                    renet_protocol::game::SOUND_PLAYER_SPAWN,
                    1.0,
                );
                ctx.comps.sounds = Some(s);
            }
        }

        // validate skin parts for team game mode
        let (names, uccs, colors) = validated_parts(ctx, dummy, GAMEFLAG_TEAMS);

        let mut team_skin_info = TeeRenderInfo {
            size: own_skin_info.size,
            ..TeeRenderInfo::default()
        };
        {
            let skins7 = ctx.comps.skins7();
            for part in 0..NUM_SKINPARTS {
                skins7
                    .find_skin_part_ref(part, &names[part], false)
                    .apply_to(&mut team_skin_info.sixup[cl_dummy]);
                team_skin_info.sixup[cl_dummy].use_custom_colors[part] = uccs[part] != 0;
            }
        }

        for (team, preview, dir) in [
            (TEAM_RED, red_team_skin_preview, 1.0),
            (TEAM_BLUE, blue_team_skin_preview, -1.0),
        ] {
            for part in 0..NUM_SKINPARTS {
                team_skin_info.sixup[cl_dummy].colors[part] =
                    Skins7::get_team_color(uccs[part] != 0, colors[part], team, part as i32);
            }
            if let Some(rt) = render_tools.borrow().as_ref() {
                rt.render_tee(
                    ui.gfx,
                    &render_config,
                    &idle,
                    &team_skin_info,
                    0,
                    GVec2::new(dir, 0.0),
                    GVec2::new(
                        preview.x + preview.w / 2.0 + offset_to_mid.x,
                        preview.y + preview.h / 2.0 + offset_to_mid.y,
                    ),
                    1.0,
                );
            }
        }

        if st.custom_skin_menu {
            self.render_settings_tee_custom7(ui, ctx, &mut st, main_view);
        } else {
            self.render_skin_selection7(ui, ctx, &mut st, main_view);
        }

        if st.custom_skin_menu {
            if self.do_button_menu_simple(
                ui,
                st.save_button,
                &localize("Save"),
                0,
                &save_delete_button,
            ) != 0
            {
                self.popup = POPUP_SAVE_SKIN;
                st.skin_name_input.select_all();
                ui.ui.set_active_item(Some(st.skin_name_input.id()));
            }
        } else if let Some(name) = st.selected_skin.clone()
            && ctx
                .comps
                .skins7()
                .skins()
                .iter()
                .find(|s| s.name == name)
                .is_some_and(|s| s.flags & SKINFLAG_STANDARD == 0)
            && (self.do_button_menu_simple(
                ui,
                st.delete_button,
                &localize("Delete"),
                0,
                &save_delete_button,
            ) != 0
                || ui.ui.consume_hotkey(HOTKEY_DELETE))
        {
            let buf =
                localize("Are you sure that you want to delete '%s'?").replacen("%s", &name, 1);
            self.popup_confirm(
                ui.ui,
                &localize("Delete skin"),
                &buf,
                &localize("Yes"),
                &localize("No"),
                PopupCallback::DeleteSkin7,
                POPUP_NONE,
                PopupCallback::Default,
                POPUP_NONE,
            );
        }

        let filter_input = st.skin_filter_input.clone();
        sync_input(&filter_input, &ctx.config().cl_skin_filter_string);
        let hotkeys = !ui.ui.is_popup_open() && !ctx.comps.game_console().is_active();
        if ui.do_edit_box_search(&filter_input, &quick_search, 14.0, hotkeys) {
            ctx.client.config_mut().cl_skin_filter_string = filter_input.string().to_string();
            // m_SkinList7LastRefreshTime = m_SkinPartsList7LastRefreshTime = std::nullopt:
            // the lists are rebuilt every frame anyway
        }

        if self.do_button_menu_simple(
            ui,
            st.directory_button,
            &localize("Skins directory"),
            0,
            &directory_button,
        ) != 0
        {
            let storage = ctx.client.storage.clone();
            let path = storage.get_complete_path(renet_engine::storage::TYPE_SAVE, "skins7");
            storage.create_folder("skins7", renet_engine::storage::TYPE_SAVE);
            ctx.client.view_file(&path);
        }
        ui.do_tooltip(
            st.directory_button,
            &directory_button,
            &localize("Open the directory to add custom skins"),
            -1.0,
        );

        ui.text.set_font_preset(FontPreset::IconFont);
        ui.text.set_render_flags(ICON_FLAGS);
        if self.do_button_menu_simple(
            ui,
            st.refresh_button,
            renet_ui::font_icon::ARROW_ROTATE_RIGHT,
            0,
            &refresh_button,
        ) != 0
            || (!ui.ui.is_popup_open()
                && !ctx.comps.game_console().is_active()
                && (ui.input.key_press(KEY_F5)
                    || (ui.input.modifier_is_pressed() && ui.input.key_press(KEY_R))))
        {
            // reset render flags for possible loading screen
            ui.text.set_render_flags(0);
            ui.text.set_font_preset(FontPreset::DefaultFont);
            ctx.cmds.push_ctx(|ctx| {
                crate::skins_glue::refresh_skins(ctx, SkinDescriptor::FLAG_SEVEN);
            });
        }
        ui.text.set_render_flags(0);
        ui.text.set_font_preset(FontPreset::DefaultFont);

        self.tee7 = st;
    }

    /// `PopupConfirmDeleteSkin7()`.
    pub(super) fn popup_confirm_delete_skin7(&mut self, ui: &mut renet_ui::Ui, ctx: &mut Ctx<'_>) {
        let name = self
            .tee7
            .selected_skin
            .clone()
            .expect("no skin selected for deletion");

        let storage = ctx.client.storage.clone();
        if !ctx.comps.skins7().remove_skin(&storage, &name) {
            self.popup_message_ex(
                ui,
                &localize("Error"),
                &localize("Unable to delete skin"),
                &localize("Ok"),
                POPUP_NONE,
            );
            return;
        }
        self.tee7.selected_skin = None;
        self.tee7.deleted_skin_index7 = self.tee7.selected_skin_index7;
    }

    /// `RenderSettingsTeeCustom7`.
    fn render_settings_tee_custom7(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        st: &mut Tee7State,
        main_view: UiRect,
    ) {
        let (mut button_bar, main_view) = main_view.h_split_top(20.0);
        main_view.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.25), Corners::B, 5.0);
        let (skin_part_selection, custom_colors) = main_view.v_split_mid(10.0);
        let custom_colors = custom_colors.margin(5.0);
        let (custom_colors_button, mut custom_colors) = custom_colors.h_split_top(20.0);
        let (custom_colors_button, random_skin_button) = custom_colors_button.v_split_right(30.0);
        let (custom_colors_button, _) = custom_colors_button.v_split_right(20.0);

        let button_width = button_bar.w / NUM_SKINPARTS as f32;

        for i in 0..NUM_SKINPARTS {
            let (button, rest) = button_bar.v_split_left(button_width);
            button_bar = rest;
            let corners = if i == 0 {
                Corners::TL
            } else if i == NUM_SKINPARTS - 1 {
                Corners::TR
            } else {
                Corners::NONE
            };
            if self.do_button_menu_tab(
                ui,
                st.skin_part_buttons[i],
                &localize_ctx(SKIN_PART_NAMES_LOCALIZED[i], "skins"),
                st.tee_part_selected == i,
                &button,
                corners,
                None,
                None,
                None,
                None,
                4.0,
            ) != 0
            {
                st.tee_part_selected = i;
            }
        }

        self.render_skin_part_selection7(ui, ctx, st, skin_part_selection);

        let dummy = self.settings.dummy as usize;
        let part = st.tee_part_selected;
        let use_custom_color = *skins7::ucc_var(ctx.client.config_mut(), dummy, part);
        let ucc_id = UiId::of(skins7::ucc_var(ctx.client.config_mut(), dummy, part));
        if self.do_button_checkbox(
            ui,
            ucc_id,
            &localize("Custom colors"),
            use_custom_color != 0,
            &custom_colors_button,
        ) != 0
        {
            *skins7::ucc_var(ctx.client.config_mut(), dummy, part) = (use_custom_color == 0) as i32;
            self.set_need_send_info();
        }

        if use_custom_color != 0 {
            custom_colors = custom_colors.h_split_top(5.0).1;
            let (mut custom_color_scrollbars, _) = custom_colors.h_split_top(95.0);

            let mut color = *skins7::color_var(ctx.client.config_mut(), dummy, part);
            let changed = {
                let id_base: &u32 = skins7::color_var(ctx.client.config_mut(), dummy, part);
                // the ids are the addresses of the variable's bytes; the
                // variable does not move during this call
                let id_base: &u32 = unsafe { &*(id_base as *const u32) };
                self.render_hsla_scrollbars(
                    ui,
                    &mut custom_color_scrollbars,
                    &mut color,
                    part == SKINPART_MARKING,
                    DARKEST_LGT7,
                    id_base,
                )
            };
            if changed {
                *skins7::color_var(ctx.client.config_mut(), dummy, part) = color;
                self.set_need_send_info();
            }
        }

        // Random skin button
        let current_die = *st
            .current_die
            .get_or_insert_with(|| crate::rand::rand() as usize % DICE.len());
        ui.text.set_font_preset(FontPreset::IconFont);
        ui.text.set_render_flags(ICON_FLAGS);
        if self.do_button_menu(
            ui,
            st.random_skin_button,
            DICE[current_die],
            0,
            &random_skin_button,
            BUTTONFLAG_LEFT,
            None,
            Corners::ALL,
            5.0,
            -0.2,
            ColorRgba::new(1.0, 1.0, 1.0, 0.5),
            None,
        ) != 0
        {
            let mut cfg = ctx.config().clone();
            ctx.comps.skins7().randomize_skin(&mut cfg, dummy);
            *ctx.client.config_mut() = cfg;
            self.set_need_send_info();
            st.current_die = Some(crate::rand::rand() as usize % DICE.len());
        }
        ui.text.set_render_flags(0);
        ui.text.set_font_preset(FontPreset::DefaultFont);
        ui.do_tooltip(
            st.random_skin_button,
            &random_skin_button,
            &localize("Create a random skin"),
            -1.0,
        );
    }

    /// `RenderSkinSelection7`.
    fn render_skin_selection7(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        st: &mut Tee7State,
        main_view: UiRect,
    ) {
        let filter = ctx.config().cl_skin_filter_string.clone();
        let dummy = self.settings.dummy as usize;
        let cl_dummy = ctx.config().cl_dummy as usize;

        // the list is rebuilt every frame: upstream compares the refresh
        // time with itself, so it is never cached
        let list: Vec<skins7::Skin> = ctx
            .comps
            .skins7()
            .skins()
            .iter()
            .filter(|s| s.flags & SKINFLAG_SPECIAL == 0)
            .filter(|s| {
                filter.is_empty()
                    || renet_engine::strutil::utf8_find_nocase(s.name.as_bytes(), filter.as_bytes())
                        .is_some()
            })
            .cloned()
            .collect();

        let name_var = skins7::skin_name_var(ctx.client.config_mut(), dummy).clone();
        st.selected_skin = None;
        st.selected_skin_index7 = -1;
        for (i, skin) in list.iter().enumerate() {
            if skin.name == name_var {
                st.selected_skin = Some(skin.name.clone());
                st.selected_skin_index7 = i as i32;
                break;
            }
        }
        st.skin_list_box.do_start(
            ui,
            50.0,
            list.len() as i32,
            4,
            1,
            st.selected_skin_index7,
            Some(&main_view),
            true,
            Corners::ALL,
            false,
        );

        let render_config = crate::components::map_layers::render_config(ctx);
        let render_tools = ctx.media.render_tools.clone();
        let global_time = ctx.client.global_time();
        let item_ids = ids(&mut st.skin_ids, list.len()).to_vec();
        for (i, skin) in list.iter().enumerate() {
            let item = st.skin_list_box.do_next_item(
                ui,
                item_ids[i],
                i as i32 == st.selected_skin_index7,
                5.0,
            );
            if !item.visible {
                continue;
            }

            let (tee_preview, label) = item.rect.v_split_left(60.0);

            let mut info = TeeRenderInfo::default();
            {
                let skins7 = ctx.comps.skins7();
                for part in 0..NUM_SKINPARTS {
                    skins7
                        .part(part, skin.parts[part])
                        .apply_to(&mut info.sixup[cl_dummy]);
                    Skins7::apply_color_to(
                        &mut info.sixup[cl_dummy],
                        skin.use_custom_colors[part] != 0,
                        skin.part_colors[part] as i32,
                        part,
                    );
                }
            }
            info.size = 50.0;

            {
                // interactive tee: tee is happy to be selected
                let tee_emote = if item.selected && st.last_selection_time + 0.75 > global_time {
                    EMOTE_HAPPY
                } else {
                    EMOTE_NORMAL
                };
                if let Some(rt) = render_tools.borrow().as_ref() {
                    rt.render_idle_tee_at_center(
                        ui.gfx,
                        &render_config,
                        &info,
                        GVec2::new(
                            tee_preview.x + tee_preview.w / 2.0,
                            tee_preview.y + tee_preview.h / 2.0,
                        ),
                        tee_emote,
                        GVec2::new(1.0, 0.0),
                        1.0,
                    );
                }
            }

            let props = LabelProperties {
                max_width: label.w - 5.0,
                ..LabelProperties::default()
            };
            ui.do_label(&label, &skin.name, 12.0, TEXTALIGN_ML, &props);
        }

        let mut new_selected = st.skin_list_box.do_end(ui);
        if st.deleted_skin_index7 >= 0 {
            // Select the skin which took the place of the deleted skin, or the last skin
            new_selected = st.deleted_skin_index7.min(list.len() as i32 - 1);
            st.deleted_skin_index7 = -1;
        }
        if new_selected != -1 && new_selected != st.selected_skin_index7 {
            st.last_selection_time = global_time;
            let skin = &list[new_selected as usize];
            st.selected_skin = Some(skin.name.clone());
            let part_names: [String; NUM_SKINPARTS] = {
                let skins7 = ctx.comps.skins7();
                std::array::from_fn(|part| skins7.part(part, skin.parts[part]).name.clone())
            };
            let cfg = ctx.client.config_mut();
            *skins7::skin_name_var(cfg, dummy) = crate::util::str_copy(
                &skin.name,
                renet_protocol::system7::MAX_SKIN_ARRAY_SIZE as usize,
            );
            for part in 0..NUM_SKINPARTS {
                *skins7::skin_part_var(cfg, dummy, part) = crate::util::str_copy(
                    &part_names[part],
                    renet_protocol::system7::MAX_SKIN_ARRAY_SIZE as usize,
                );
                *skins7::ucc_var(cfg, dummy, part) = skin.use_custom_colors[part];
                *skins7::color_var(cfg, dummy, part) = skin.part_colors[part];
            }
            self.set_need_send_info();
        }
    }

    /// `RenderSkinPartSelection7`.
    fn render_skin_part_selection7(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        st: &mut Tee7State,
        main_view: UiRect,
    ) {
        let filter = ctx.config().cl_skin_filter_string.clone();
        let dummy = self.settings.dummy as usize;
        let cl_dummy = ctx.config().cl_dummy as usize;
        let selected_part = st.tee_part_selected;

        let list: Vec<skins7::SkinPart> = ctx
            .comps
            .skins7()
            .skin_parts(selected_part)
            .iter()
            .filter(|p| p.flags & SKINFLAG_SPECIAL == 0)
            .filter(|p| {
                filter.is_empty()
                    || renet_engine::strutil::utf8_find_nocase(p.name.as_bytes(), filter.as_bytes())
                        .is_some()
            })
            .cloned()
            .collect();

        let current = skins7::skin_part_var(ctx.client.config_mut(), dummy, selected_part).clone();
        let mut old_selected = -1;
        for (i, part) in list.iter().enumerate() {
            if part.name == current {
                old_selected = i as i32;
                break;
            }
        }
        st.part_list_box.do_start(
            ui,
            72.0,
            list.len() as i32,
            4,
            1,
            old_selected,
            Some(&main_view),
            false,
            Corners::NONE,
            true,
        );

        let render_config = crate::components::map_layers::render_config(ctx);
        let render_tools = ctx.media.render_tools.clone();
        let global_time = ctx.client.global_time();
        let item_ids = ids(&mut st.part_ids[selected_part], list.len()).to_vec();
        let cfg = ctx.config().clone();
        let mut cfg_mut = cfg.clone();
        for (i, part_item) in list.iter().enumerate() {
            let item =
                st.part_list_box
                    .do_next_item(ui, item_ids[i], i as i32 == old_selected, 5.0);
            if !item.visible {
                continue;
            }

            let rect = item.rect.margin(5.0);
            let (rect, label) = rect.h_split_bottom(12.0);

            let mut info = TeeRenderInfo::default();
            {
                let skins7 = ctx.comps.skins7();
                for part in 0..NUM_SKINPARTS {
                    let preview_part = if selected_part == part {
                        part_item
                    } else {
                        skins7.find_skin_part_ref(
                            part,
                            skins7::skin_part_var(&mut cfg_mut, dummy, part),
                            false,
                        )
                    };
                    preview_part.apply_to(&mut info.sixup[cl_dummy]);
                    Skins7::apply_color_to(
                        &mut info.sixup[cl_dummy],
                        *skins7::ucc_var(&mut cfg_mut, dummy, part) != 0,
                        *skins7::color_var(&mut cfg_mut, dummy, part) as i32,
                        part,
                    );
                }
            }
            info.size = 50.0;

            let mut tee_part_emote = EMOTE_NORMAL;
            if selected_part == SKINPART_EYES {
                tee_part_emote = (global_time * 0.5) as i32 % NUM_EMOTES;
            }
            if let Some(rt) = render_tools.borrow().as_ref() {
                rt.render_idle_tee_at_center(
                    ui.gfx,
                    &render_config,
                    &info,
                    GVec2::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0),
                    tee_part_emote,
                    GVec2::new(1.0, 0.0),
                    1.0,
                );
            }

            ui.do_label(
                &label,
                &part_item.name,
                12.0,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
        }
        let _ = cfg;

        let new_selected = st.part_list_box.do_end(ui);
        if new_selected != -1 && new_selected != old_selected {
            let cfg = ctx.client.config_mut();
            *skins7::skin_part_var(cfg, dummy, selected_part) = crate::util::str_copy(
                &list[new_selected as usize].name,
                renet_protocol::system7::MAX_SKIN_ARRAY_SIZE as usize,
            );
            skins7::skin_name_var(cfg, dummy).clear();
            self.set_need_send_info();
        }
    }

    /// The `POPUP_SAVE_SKIN` part of `RenderPopupFullscreen`.
    pub(super) fn render_popup_save_skin(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        b: UiRect,
    ) {
        let st = &self.tee7;
        let input = st.skin_name_input.clone();
        let (b, _) = b.h_split_bottom(20.0);
        let (b, part) = b.h_split_bottom(24.0);
        let part = part.v_margin(80.0);

        let (no, yes) = part.v_split_mid(0.0);

        let yes = yes.v_margin(20.0);
        let no = no.v_margin(20.0);

        let id_no = self.statics.id("popup_save_skin_no");
        if self.do_button_menu_simple(ui, id_no, &localize("No"), 0, &no) != 0
            || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
        {
            self.popup = POPUP_NONE;
        }

        let id_yes = self.statics.id("popup_save_skin_yes");
        if self.do_button_menu_simple(ui, id_yes, &localize("Yes"), input.is_empty() as i32, &yes)
            != 0
            || ui.ui.consume_hotkey(HOTKEY_ENTER)
        {
            let name = input.string().to_string();
            if !renet_client::util::str_valid_filename(&name) {
                self.popup_message_ex(
                    ui.ui,
                    &localize("Error"),
                    &localize("This name cannot be used for files and folders"),
                    &localize("Ok"),
                    POPUP_SAVE_SKIN,
                );
            } else if Skins7::is_special_skin(&name) {
                self.popup_message_ex(
                    ui.ui,
                    &localize("Error"),
                    &localize("Unable to save the skin with a reserved name"),
                    &localize("Ok"),
                    POPUP_SAVE_SKIN,
                );
            } else {
                let storage = ctx.client.storage.clone();
                let dummy = self.settings.dummy as usize;
                let mut cfg = ctx.config().clone();
                let saved = ctx
                    .comps
                    .skins7()
                    .save_skinfile(&storage, &mut cfg, &name, dummy);
                if !saved {
                    self.popup_message_ex(
                        ui.ui,
                        &localize("Error"),
                        &localize("Unable to save the skin"),
                        &localize("Ok"),
                        POPUP_SAVE_SKIN,
                    );
                } else {
                    self.popup = POPUP_NONE;
                }
            }
        }

        let (b, _) = b.h_split_bottom(60.0);
        let (_, part) = b.h_split_bottom(24.0);

        let label = part.v_margin(60.0);
        let (label, text_box) = label.v_split_left(100.0);
        let text_box = text_box.v_split_left(20.0).1;
        ui.do_label(
            &label,
            &localize("Name"),
            18.0,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );
        ui.do_clearable_edit_box(&input, &text_box, 12.0, Corners::ALL, &[]);
    }
}
