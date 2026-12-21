//! `CMenus::RenderSettingsTee` (`menus_settings_tee.cpp`).

use renet_client::ClientState;
use renet_console::keys::{KEY_F5, KEY_R};
use renet_graphics::{ColorRgba, Corners, Vec2 as GVec2};
use renet_protocol::game::{EMOTE_HAPPY, NUM_EMOTES};
use renet_render::render_tools::{AnimState, RenderTools, TeeRenderInfo};
use renet_text::{
    FontPreset, TEXT_RENDER_FLAG_NO_OVERSIZE, TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT,
    TEXT_RENDER_FLAG_NO_X_BEARING, TEXT_RENDER_FLAG_NO_Y_BEARING,
    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH, TEXTALIGN_MC, TEXTALIGN_ML, TEXTALIGN_MR,
};
use renet_ui::{
    BUTTONFLAG_LEFT, BUTTONFLAG_NONE, ButtonContainer, LabelProperties, LineInput, ListBox,
    ProgressSpinnerProperties, UiCtx, UiId, UiRect, font_icon,
};

use super::Menus;
use super::settings::sync_input;
use crate::component::Ctx;
use crate::components::skins::SkinState;
use crate::localization::localize;

const ICON_FLAGS: u32 = TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
    | TEXT_RENDER_FLAG_NO_X_BEARING
    | TEXT_RENDER_FLAG_NO_Y_BEARING
    | TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT
    | TEXT_RENDER_FLAG_NO_OVERSIZE;

/// `ColorHSLA::DARKEST_LGT`.
const DARKEST_LGT: f32 = 0.5;

const DICE: [&str; 6] = [
    font_icon::DICE_ONE,
    font_icon::DICE_TWO,
    font_icon::DICE_THREE,
    font_icon::DICE_FOUR,
    font_icon::DICE_FIVE,
    font_icon::DICE_SIX,
];

/// The function statics of `RenderSettingsTee` and `m_SkinListScrollToSelected`.
pub struct TeeState {
    pub skin_list_scroll_to_selected: bool,
    player_tab_button: UiId,
    dummy_tab_button: UiId,
    prefix_input: LineInput,
    prefix_buttons: [UiId; 2],
    status_tooltip_id: UiId,
    skin_input: LineInput,
    random_skin_button: UiId,
    current_die: Option<usize>,
    eye_buttons: [UiId; NUM_EMOTES as usize],
    list_box: ListBox,
    reset_button: UiId,
    skin_filter_input: LineInput,
    skin_database_button: UiId,
    directory_button: UiId,
    skin_refresh_button: UiId,
    favorite_containers: Vec<ButtonContainer>,
}

impl Default for TeeState {
    fn default() -> Self {
        TeeState {
            skin_list_scroll_to_selected: false,
            player_tab_button: UiId::new_unique(),
            dummy_tab_button: UiId::new_unique(),
            prefix_input: LineInput::with_size(12),
            prefix_buttons: std::array::from_fn(|_| UiId::new_unique()),
            status_tooltip_id: UiId::new_unique(),
            skin_input: LineInput::with_size(24),
            random_skin_button: UiId::new_unique(),
            current_die: None,
            eye_buttons: std::array::from_fn(|_| UiId::new_unique()),
            list_box: ListBox::new(),
            reset_button: UiId::new_unique(),
            skin_filter_input: LineInput::with_size(25),
            skin_database_button: UiId::new_unique(),
            directory_button: UiId::new_unique(),
            skin_refresh_button: UiId::new_unique(),
            favorite_containers: Vec::new(),
        }
    }
}

/// The parts of a skin container the status icon needs.
#[derive(Clone, Copy)]
struct ContainerStatus {
    state: SkinState,
}

impl Menus {
    /// `RenderSettingsTee`.
    pub(super) fn render_settings_tee(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        let mut st = std::mem::take(&mut self.settings.tee);
        self.render_settings_tee_impl(ui, ctx, main_view, &mut st);
        self.settings.tee = st;
    }

    /// `RenderSkinStatus`.
    fn render_skin_status(
        ui: &mut UiCtx<'_>,
        parent: UiRect,
        status: Option<ContainerStatus>,
        status_tooltip_id: UiId,
    ) {
        if let Some(s) = status
            && s.state == SkinState::Loaded
        {
            return;
        }

        let (status_icon, _) = parent.h_split_top(20.0);
        let (status_icon, _) = status_icon.v_split_left(20.0);

        if let Some(s) = status
            && matches!(
                s.state,
                SkinState::Unloaded | SkinState::Pending | SkinState::Loading
            )
        {
            ui.render_progress_spinner(
                status_icon.center(),
                5.0,
                &ProgressSpinnerProperties::default(),
            );
        } else {
            ui.text.set_text_color(ColorRgba::new(1.0, 0.0, 0.0, 1.0));
            ui.text.set_font_preset(FontPreset::IconFont);
            ui.text.set_render_flags(ICON_FLAGS);
            let icon = if status.is_none_or(|s| s.state == SkinState::Error) {
                font_icon::TRIANGLE_EXCLAMATION
            } else {
                font_icon::QUESTION
            };
            ui.do_label(
                &status_icon,
                icon,
                12.0,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
            ui.text.set_render_flags(0);
            ui.text.set_font_preset(FontPreset::DefaultFont);
            ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
            ui.do_button_logic(status_tooltip_id, 0, &status_icon, BUTTONFLAG_NONE);
            let error_tooltip = match status {
                None => localize("This skin name cannot be used."),
                Some(s) if s.state == SkinState::Error => localize(
                    "Skin could not be loaded due to an error. Check the local console for details.",
                ),
                Some(_) => localize("Skin could not be found."),
            };
            ui.do_tooltip(status_tooltip_id, &status_icon, &error_tooltip, -1.0);
        }
    }

    fn render_settings_tee_impl(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
        st: &mut TeeState,
    ) {
        let (tab_bar, main_view) = main_view.h_split_top(20.0);
        let (tab_bar, change_info) = tab_bar.v_split_mid(20.0);
        let (player_tab, dummy_tab) = tab_bar.v_split_mid(0.0);
        let mut main_view = main_view.h_split_top(10.0).1;

        if self.do_button_menu_tab(
            ui,
            st.player_tab_button,
            &localize("Player"),
            !self.settings.dummy,
            &player_tab,
            Corners::L,
            None,
            None,
            None,
            None,
            4.0,
        ) != 0
        {
            self.settings.dummy = false;
            st.skin_list_scroll_to_selected = true;
        }

        if self.do_button_menu_tab(
            ui,
            st.dummy_tab_button,
            &localize("Dummy"),
            self.settings.dummy,
            &dummy_tab,
            Corners::R,
            None,
            None,
            None,
            None,
            4.0,
        ) != 0
        {
            self.settings.dummy = true;
            st.skin_list_scroll_to_selected = true;
        }

        let dummy = self.settings.dummy;
        let d = dummy as usize;
        if ctx.client.state() == ClientState::Online
            && ctx.gs.next_change_info[d] > ctx.client.game_tick(d)
        {
            let speed = ctx.client.game_tick_speed();
            let left = (ctx.gs.next_change_info[d] - ctx.client.game_tick(d) + speed - 1) / speed;
            let time_left = localize("%ds left").replacen("%d", &left.to_string(), 1);
            let buf = format!("{}: {}", localize("Player info change cooldown"), time_left);
            ui.do_label(
                &change_info,
                &buf,
                10.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
        }

        if ctx.config().debug != 0 {
            let s = ctx.comps.skins().loading_stats();
            let stats = format!(
                "unloaded: {}, pending: {}, loading: {},\nloaded: {}, error: {}, notfound: {}",
                s.num_unloaded,
                s.num_pending,
                s.num_loading,
                s.num_loaded,
                s.num_error,
                s.num_not_found
            );
            ui.do_label(
                &change_info,
                &stats,
                9.0,
                TEXTALIGN_MR,
                &LabelProperties::default(),
            );
        }

        // the config variables of the player or the dummy
        macro_rules! cfg_field {
            ($player:ident, $dummy:ident) => {
                if !dummy {
                    ctx.config().$player.clone()
                } else {
                    ctx.config().$dummy.clone()
                }
            };
        }
        macro_rules! set_cfg_field {
            ($player:ident, $dummy:ident, $v:expr) => {{
                let v = $v;
                if !dummy {
                    ctx.client.config_mut().$player = v;
                } else {
                    ctx.client.config_mut().$dummy = v;
                }
            }};
        }
        macro_rules! cfg_id {
            ($player:ident, $dummy:ident) => {
                if !dummy {
                    UiId::of(&ctx.config().$player)
                } else {
                    UiId::of(&ctx.config().$dummy)
                }
            };
        }
        let skin_name: String = cfg_field!(player_skin, dummy_skin);
        let use_custom_color: i32 = cfg_field!(player_use_custom_color, dummy_use_custom_color);
        let color_body: u32 = cfg_field!(player_color_body, dummy_color_body);
        let color_feet: u32 = cfg_field!(player_color_feet, dummy_color_feet);
        let emote: i32 = cfg_field!(player_default_eyes, dummy_default_eyes);

        const EYE_BUTTON_SIZE: f32 = 40.0;
        let render_eyes_below = main_view.w < 750.0;
        let (mut your_skin, rest) = main_view.h_split_top(90.0);
        main_view = rest;
        let (mut checkboxes, mut skin_prefix, mut eyes);
        if render_eyes_below {
            let (ys, cb) = your_skin.v_split_left(main_view.w * 0.45);
            your_skin = ys;
            let (cb, sp) = cb.v_split_left(main_view.w * 0.35);
            checkboxes = cb;
            skin_prefix = sp;
            main_view = main_view.h_split_top(5.0).1;
            let (e, rest) = main_view.h_split_top(EYE_BUTTON_SIZE);
            main_view = rest;
            eyes = e
                .v_split_right(EYE_BUTTON_SIZE * NUM_EMOTES as f32 + 5.0 * (NUM_EMOTES - 1) as f32)
                .1;
        } else {
            let (ys, e) = your_skin.v_split_right(3.0 * EYE_BUTTON_SIZE + 2.0 * 5.0);
            eyes = e;
            let remainder_width = ys.w;
            let (ys, cb) = ys.v_split_left(remainder_width * 0.4);
            your_skin = ys;
            let (cb, sp) = cb.v_split_left(remainder_width * 0.35);
            checkboxes = cb;
            skin_prefix = sp.v_split_right(20.0).0;
        }
        your_skin = your_skin.v_split_right(20.0).0;
        checkboxes = checkboxes.v_split_right(20.0).0;

        // Checkboxes
        let mut should_refresh = false;
        macro_rules! checkbox {
            ($field:ident, $label:expr) => {{
                let (button, rest) = checkboxes.h_split_top(20.0);
                checkboxes = rest;
                let checked = ctx.config().$field != 0;
                self.do_button_checkbox(
                    ui,
                    UiId::of(&ctx.config().$field),
                    $label,
                    checked,
                    &button,
                ) != 0
            }};
        }
        if checkbox!(cl_download_skins, &localize("Download skins")) {
            ctx.client.config_mut().cl_download_skins ^= 1;
            should_refresh = true;
        }
        if checkbox!(
            cl_download_community_skins,
            &localize("Download community skins")
        ) {
            ctx.client.config_mut().cl_download_community_skins ^= 1;
            should_refresh = true;
        }
        if checkbox!(cl_vanilla_skins_only, &localize("Vanilla skins only")) {
            ctx.client.config_mut().cl_vanilla_skins_only ^= 1;
            should_refresh = true;
        }
        if checkbox!(cl_fat_skins, &localize("Fat skins (DDFat)")) {
            ctx.client.config_mut().cl_fat_skins ^= 1;
        }
        let _ = checkboxes;

        // Skin prefix
        {
            let (label, rest) = skin_prefix.h_split_top(20.0);
            skin_prefix = rest;
            ui.do_label(
                &label,
                &localize("Skin prefix"),
                14.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );

            let (button, rest) = skin_prefix.h_split_top(20.0);
            skin_prefix = rest;
            let input = st.prefix_input.clone();
            sync_input(&input, &ctx.config().cl_skin_prefix);
            if ui.do_clearable_edit_box(&input, &button, 14.0, Corners::ALL, &[]) {
                ctx.client.config_mut().cl_skin_prefix = input.string().to_string();
                should_refresh = true;
            }

            skin_prefix = skin_prefix.h_split_top(2.0).1;

            const SKIN_PREFIXES: [&str; 2] = ["kitty", "santa"];
            for (i, prefix) in SKIN_PREFIXES.iter().enumerate() {
                let (button, rest) = skin_prefix.h_split_top(20.0);
                skin_prefix = rest;
                let button = button.h_margin(2.0);
                if self.do_button_menu_simple(ui, st.prefix_buttons[i], prefix, 0, &button) != 0 {
                    ctx.client.config_mut().cl_skin_prefix = (*prefix).to_owned();
                    should_refresh = true;
                }
            }
        }

        // Player skin area
        let (label, rest) = your_skin.h_split_top(20.0);
        let (rest, custom_colors_button) = rest.h_split_bottom(20.0);
        let (custom_colors_button, random_skin_button) = custom_colors_button.v_split_right(30.0);
        let (custom_colors_button, _) = custom_colors_button.v_split_right(20.0);
        let (your_skin, button) = rest.v_split_left(65.0);
        let button = button.v_split_left(5.0).1;
        let button = button.h_margin((button.h - 20.0) / 2.0);

        let buf = format!("{}:", localize("Your skin"));
        ui.do_label(
            &label,
            &buf,
            14.0,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );

        let cfg = ctx.config().clone();
        let (default_skin, own_skin_status, own_skin) = {
            let skins = ctx.comps.skins();
            let default_skin = skins.find(&cfg, "default");
            let lookup = if skin_name.is_empty() {
                "default"
            } else {
                skin_name.as_str()
            };
            let mut own = skins
                .find_container_or_none(&cfg, lookup)
                .and_then(|n| skins.container(&n));
            if own.is_some_and(|c| c.is_special()) {
                own = None; // Special skins cannot be selected, show as missing due to invalid name
            }
            let status = own.map(|c| ContainerStatus { state: c.state() });
            let skin = own.and_then(|c| c.skin().copied());
            (default_skin, status, skin)
        };

        let mut own_skin_info = TeeRenderInfo::default();
        own_skin_info.apply(own_skin.as_ref().unwrap_or(&default_skin));
        own_skin_info.apply_colors(use_custom_color != 0, color_body as i32, color_feet as i32);
        own_skin_info.size = 50.0;

        let render_config = crate::components::map_layers::render_config(ctx);
        let render_tools = ctx.media.render_tools.clone();

        // Tee
        {
            let idle = AnimState::idle();
            let offset_to_mid = RenderTools::render_tee_offset_to_rendered_tee(
                &render_config,
                &idle,
                &own_skin_info,
            );
            let tee_render_pos = GVec2::new(
                your_skin.x + your_skin.w / 2.0,
                your_skin.y + your_skin.h / 2.0 + offset_to_mid.y,
            );
            // tee looking towards cursor, and it is happy when you touch it
            let mouse = ui.ui.mouse_pos();
            let delta_position = GVec2::new(mouse.x - tee_render_pos.x, mouse.y - tee_render_pos.y);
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
                emote
            };
            if let Some(rt) = render_tools.borrow().as_ref() {
                rt.render_tee(
                    ui.gfx,
                    &render_config,
                    &idle,
                    &own_skin_info,
                    tee_emote,
                    tee_direction,
                    tee_render_pos,
                    1.0,
                );
            }
        }

        Self::render_skin_status(ui, your_skin, own_skin_status, st.status_tooltip_id);

        // Skin name
        let skin_input = st.skin_input.clone();
        sync_input(&skin_input, &skin_name);
        skin_input.set_empty_text(Some("default"));
        if ui.do_clearable_edit_box(&skin_input, &button, 14.0, Corners::ALL, &[]) {
            set_cfg_field!(player_skin, dummy_skin, skin_input.string().to_string());
            self.set_need_send_info();
            st.skin_list_scroll_to_selected = true;
            let cfg = ctx.config().clone();
            ctx.comps.skins().skin_list(&cfg).force_refresh();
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
            ctx.comps.skins().randomize_skin(&mut cfg, dummy);
            let c = ctx.client.config_mut();
            c.player_skin = cfg.player_skin;
            c.dummy_skin = cfg.dummy_skin;
            c.player_color_body = cfg.player_color_body;
            c.player_color_feet = cfg.player_color_feet;
            c.dummy_color_body = cfg.dummy_color_body;
            c.dummy_color_feet = cfg.dummy_color_feet;
            self.set_need_send_info();
            st.skin_list_scroll_to_selected = true;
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

        // Custom colors button
        if self.do_button_checkbox(
            ui,
            cfg_id!(player_use_custom_color, dummy_use_custom_color),
            &localize("Custom colors"),
            use_custom_color != 0,
            &custom_colors_button,
        ) != 0
        {
            set_cfg_field!(
                player_use_custom_color,
                dummy_use_custom_color,
                if use_custom_color != 0 { 0 } else { 1 }
            );
            self.set_need_send_info();
        }

        // Default eyes
        {
            let mut eye_skin_info = own_skin_info.clone();
            eye_skin_info.size = EYE_BUTTON_SIZE;
            let idle = AnimState::idle();
            let offset_to_mid = RenderTools::render_tee_offset_to_rendered_tee(
                &render_config,
                &idle,
                &eye_skin_info,
            );

            let (mut eyes_row, rest) = eyes.h_split_top(EYE_BUTTON_SIZE);
            eyes = rest;
            for current_eye_emote in 0..NUM_EMOTES {
                let (button, rest) = eyes_row.v_split_left(EYE_BUTTON_SIZE);
                eyes_row = rest.v_split_left(5.0).1;
                if !render_eyes_below && (current_eye_emote + 1) % 3 == 0 {
                    eyes = eyes.h_split_top(5.0).1;
                    let (row, rest) = eyes.h_split_top(EYE_BUTTON_SIZE);
                    eyes_row = row;
                    eyes = rest;
                }

                let eye_button_color = ColorRgba::new(
                    1.0,
                    1.0,
                    1.0,
                    0.25 + if emote == current_eye_emote {
                        0.25
                    } else {
                        0.0
                    },
                );
                let id = st.eye_buttons[current_eye_emote as usize];
                if self.do_button_menu(
                    ui,
                    id,
                    "",
                    0,
                    &button,
                    BUTTONFLAG_LEFT,
                    None,
                    Corners::ALL,
                    5.0,
                    0.0,
                    eye_button_color,
                    None,
                ) != 0
                {
                    set_cfg_field!(player_default_eyes, dummy_default_eyes, current_eye_emote);
                    if ctx.gs.game_info.allow_eye_wheel && d == ctx.dummy() {
                        ctx.cmds.push_ctx(move |ctx| {
                            crate::components::emoticon::Emoticon::eye_emote(ctx, current_eye_emote)
                        });
                    }
                }
                ui.do_tooltip(
                    id,
                    &button,
                    &localize("Choose default eyes when joining a server"),
                    -1.0,
                );
                if let Some(rt) = render_tools.borrow().as_ref() {
                    rt.render_tee(
                        ui.gfx,
                        &render_config,
                        &idle,
                        &eye_skin_info,
                        current_eye_emote,
                        GVec2::new(1.0, 0.0),
                        GVec2::new(
                            button.x + button.w / 2.0,
                            button.y + button.h / 2.0 + offset_to_mid.y,
                        ),
                        1.0,
                    );
                }
            }
        }

        // Custom color pickers
        main_view = main_view.h_split_top(5.0).1;
        if use_custom_color != 0 {
            let (custom_colors, rest) = main_view.h_split_top(95.0);
            main_view = rest;
            let (r0, r1) = custom_colors.v_split_mid(20.0);
            let mut rects = [r0, r1];

            let parts = [localize("Body"), localize("Feet")];
            for i in 0..2 {
                let (label, rest) = rects[i].h_split_top(20.0);
                rects[i] = rest;
                ui.do_label(
                    &label,
                    &parts[i],
                    14.0,
                    TEXTALIGN_ML,
                    &LabelProperties::default(),
                );
                let mut color = if i == 0 { color_body } else { color_feet };
                let changed = {
                    let c = ctx.client.config();
                    let id_base = match (i, dummy) {
                        (0, false) => &c.player_color_body,
                        (0, true) => &c.dummy_color_body,
                        (_, false) => &c.player_color_feet,
                        (_, true) => &c.dummy_color_feet,
                    };
                    self.render_hsla_scrollbars(
                        ui,
                        &mut rects[i],
                        &mut color,
                        false,
                        DARKEST_LGT,
                        id_base,
                    )
                };
                if changed {
                    if i == 0 {
                        set_cfg_field!(player_color_body, dummy_color_body, color);
                    } else {
                        set_cfg_field!(player_color_feet, dummy_color_feet, color);
                    }
                    self.set_need_send_info();
                }
            }
        }
        main_view = main_view.h_split_top(5.0).1;

        // Layout bottom controls and use remainder for skin selector
        let (mv, quick_search) = main_view.h_split_bottom(20.0);
        let main_view = mv.h_split_bottom(5.0).0;
        let (quick_search, database_button) = quick_search.v_split_left(220.0);
        let database_button = database_button.v_split_left(10.0).1;
        let (database_button, directory_button) = database_button.v_split_left(150.0);
        let directory_button = directory_button.v_split_right(175.0).1;
        let (directory_button, refresh_button) = directory_button.v_split_right(25.0);
        let directory_button = directory_button.v_split_right(10.0).0;

        // Skin selector
        let cfg = ctx.config().clone();
        let entries: Vec<_> = ctx.comps.skins().skin_list(&cfg).skins().to_vec();
        let unfiltered_count = ctx.comps.skins().skin_list(&cfg).unfiltered_count();
        let mut old_selected = -1;
        st.list_box.do_start(
            ui,
            50.0,
            entries.len() as i32,
            4,
            2,
            old_selected,
            Some(&main_view),
            true,
            Corners::ALL,
            false,
        );
        if st.favorite_containers.len() < entries.len() {
            st.favorite_containers
                .resize_with(entries.len(), ButtonContainer::new);
        }
        let mut favorite_changes: Vec<(String, bool)> = Vec::new();
        for (i, entry) in entries.iter().enumerate() {
            let selected = if !dummy {
                entry.is_selected_main()
            } else {
                entry.is_selected_dummy()
            };
            if selected {
                old_selected = i as i32;
                if st.skin_list_scroll_to_selected {
                    st.list_box.scroll_to_selected();
                    st.skin_list_scroll_to_selected = false;
                }
            }

            let item = st.list_box.do_next_item(
                ui,
                entry.list_item_id(),
                old_selected >= 0 && old_selected as usize == i,
                5.0,
            );
            if !item.visible {
                continue;
            }

            let (status, skin) = {
                let skins = ctx.comps.skins();
                skins.request_load_entry(entry.name());
                let c = skins.container(entry.name());
                let state = c.map_or(SkinState::Error, |c| c.state());
                let skin = c.and_then(|c| {
                    (c.state() == SkinState::Loaded)
                        .then(|| c.skin().copied())
                        .flatten()
                });
                (ContainerStatus { state }, skin.unwrap_or(default_skin))
            };

            let (button, label) = item.rect.v_split_left(60.0);

            {
                let mut info = own_skin_info.clone();
                info.apply(&skin);
                if let Some(rt) = render_tools.borrow().as_ref() {
                    rt.render_idle_tee_at_center(
                        ui.gfx,
                        &render_config,
                        &info,
                        GVec2::new(button.x + button.w / 2.0, button.y + button.h / 2.0),
                        emote,
                        GVec2::new(1.0, 0.0),
                        1.0,
                    );
                }
            }

            {
                let mut props = LabelProperties {
                    max_width: label.w - 5.0,
                    ..LabelProperties::default()
                };
                if let Some((start, len)) = entry.name_match() {
                    props.color_splits.push(renet_text::TextColorSplit::new(
                        start as i32,
                        len as i32,
                        ColorRgba::new(0.4, 0.4, 1.0, 1.0),
                    ));
                }
                ui.do_label(&label, entry.name(), 12.0, TEXTALIGN_ML, &props);
            }

            if cfg.debug != 0 {
                ui.gfx.texture_clear();
                ui.gfx.quads_begin();
                let color = if use_custom_color != 0 {
                    let c = renet_console::ColorHSLA::from_packed(color_body, false);
                    let l = DARKEST_LGT + c.z * (1.0 - DARKEST_LGT);
                    let rgb = renet_ui::color::hsl_to_rgb(renet_ui::color::ColorHsla::new(
                        c.x, c.y, l, c.a,
                    ));
                    rgb
                } else {
                    skin.blood_color
                };
                ui.gfx.set_color(color);
                ui.gfx
                    .quads_draw_tl(&[renet_graphics::QuadItem::new(label.x, label.y, 12.0, 12.0)]);
                ui.gfx.quads_end();
            }

            // render skin favorite icon
            {
                let (fav_icon, _) = item.rect.h_split_top(20.0);
                let fav_icon = fav_icon.v_split_right(20.0).1;
                if self.do_button_favorite(
                    ui,
                    entry.favorite_button_id(),
                    Some(entry.list_item_id()),
                    entry.is_favorite(),
                    &fav_icon,
                ) != 0
                {
                    favorite_changes.push((entry.name().to_owned(), entry.is_favorite()));
                }
            }

            Self::render_skin_status(ui, item.rect, Some(status), entry.error_tooltip_id());
        }

        let new_selected = st.list_box.do_end(ui);
        for (name, was_favorite) in favorite_changes {
            if was_favorite {
                ctx.comps.skins().remove_favorite(&name);
            } else {
                ctx.comps.skins().add_favorite(&name);
            }
        }
        if old_selected != new_selected && new_selected >= 0 {
            let name = entries[new_selected as usize].name().to_owned();
            set_cfg_field!(
                player_skin,
                dummy_skin,
                renet_console::cstr::copy_trunc_str(
                    &name,
                    crate::components::skins::SKIN_NAME_SIZE
                )
            );
            let cfg = ctx.config().clone();
            ctx.comps.skins().skin_list(&cfg).force_refresh();
            self.set_need_send_info();
        }

        let filter_input = st.skin_filter_input.clone();
        sync_input(&filter_input, &ctx.config().cl_skin_filter_string);
        if unfiltered_count > 0 && entries.is_empty() {
            let filter_label = main_view.h_margin((main_view.h - (16.0 + 18.0 + 8.0)) / 2.0);
            let (filter_label, reset_button) = filter_label.h_split_top(16.0);
            let reset_button = reset_button.h_split_top(8.0).1;
            let reset_button = reset_button.v_margin((reset_button.w - 200.0) / 2.0);
            ui.do_label(
                &filter_label,
                &localize("No skins match your filter criteria"),
                16.0,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
            if self.do_button_menu_simple(
                ui,
                st.reset_button,
                &localize("Reset filter"),
                0,
                &reset_button,
            ) != 0
            {
                filter_input.clear();
                ctx.client.config_mut().cl_skin_filter_string.clear();
                let cfg = ctx.config().clone();
                ctx.comps.skins().skin_list(&cfg).force_refresh();
            }
        }

        let hotkey = !ui.ui.is_popup_open() && !ctx.comps.game_console().is_active();
        if ui.do_edit_box_search(&filter_input, &quick_search, 14.0, hotkey) {
            ctx.client.config_mut().cl_skin_filter_string = filter_input.string().to_string();
            let cfg = ctx.config().clone();
            ctx.comps.skins().skin_list(&cfg).force_refresh();
        }

        if self.do_button_menu_simple(
            ui,
            st.skin_database_button,
            &localize("Skin Database"),
            0,
            &database_button,
        ) != 0
        {
            ctx.client.view_link("https://ddnet.org/skins/");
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
            let path = storage.get_complete_path(renet_engine::storage::TYPE_SAVE, "skins");
            storage.create_folder("skins", renet_engine::storage::TYPE_SAVE);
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
            st.skin_refresh_button,
            font_icon::ARROW_ROTATE_RIGHT,
            0,
            &refresh_button,
        ) != 0
            || ui.input.key_press(KEY_F5)
            || (ui.input.key_press(KEY_R) && ui.input.modifier_is_pressed())
        {
            should_refresh = true;
        }
        ui.text.set_render_flags(0);
        ui.text.set_font_preset(FontPreset::DefaultFont);

        if should_refresh {
            ctx.cmds.push_ctx(|ctx| {
                crate::skins_glue::refresh_skins(
                    ctx,
                    renet_render::render_tools::SkinDescriptor::FLAG_SIX,
                );
            });
        }
    }
}
