//! `CMenus::RenderSettingsDDNet` and the background map picker popup
//! (`menus_settings_ddnet.cpp`). ReNet has no updater (`CONF_AUTOUPDATE`
//! off) and is not a Windows build, so neither the updater line nor the
//! "Unregister protocol" button exist, as in such a C++ build.

use std::cell::RefCell;
use std::rc::Rc;

use renet_client::ClientState;
use renet_game::gamecore::{SHOW_OTHERS_OFF, SHOW_OTHERS_ON, SHOW_OTHERS_ONLY_TEAM};
use renet_graphics::{ColorRgba, Corners};
use renet_text::{FontPreset, TEXTALIGN_ML};
use renet_ui::{
    BUTTONFLAG_LEFT, ButtonContainer, LINEAR_SCROLLBAR_SCALE, LabelProperties, LineInput, ListBox,
    PopupMenuProperties, PopupResult, SCROLLBAR_OPTION_DELAYUPDATE, SCROLLBAR_OPTION_NOCLAMPVALUE,
    UiCtx, UiId, UiRect, font_icon,
};

use super::Menus;
use super::settings::sync_input;
use crate::component::Ctx;
use crate::components::background::{Background, CURRENT_MAP};
use crate::localization::{localize, localize_ctx};

/// `CMapListItem`.
#[derive(Clone)]
struct MapListItem {
    filename: String,
    is_directory: bool,
}

/// `CPopupMapPickerContext` plus the popup's static list box. The popup
/// cannot reach the storage or the background component, so it records
/// what it wants and the menus do it on the next frame.
#[derive(Default)]
pub struct MapPicker {
    maps: Vec<MapListItem>,
    current_map_folder: String,
    selection: i32,
    list_box: ListBox,
    item_ids: Vec<UiId>,
    /// The folder changed: `MapListPopulate()`.
    need_populate: bool,
    /// A map was picked: `cl_background_entities` and `LoadBackground()`.
    picked: Option<String>,
}

/// The function statics of `RenderSettingsDDNet`.
pub struct DdnetState {
    show_own_team_id: UiId,
    use_current_map_id: UiId,
    background_entities_input: LineInput,
    run_on_join_input: LineInput,
    background_entities_map_picker: ButtonContainer,
    background_entities_reload: ButtonContainer,
    button_timeout: UiId,
    reset_id1: UiId,
    reset_id2: UiId,
    background_color_id: UiId,
    background_entities_color_id: UiId,
    anti_ping_players_ids: [UiId; 3],
    popup_map_picker_id: UiId,
    map_picker: Rc<RefCell<MapPicker>>,
}

impl Default for DdnetState {
    fn default() -> Self {
        DdnetState {
            show_own_team_id: UiId::new_unique(),
            use_current_map_id: UiId::new_unique(),
            background_entities_input: LineInput::with_size(512),
            run_on_join_input: LineInput::with_size(100),
            background_entities_map_picker: ButtonContainer::new(),
            background_entities_reload: ButtonContainer::new(),
            button_timeout: UiId::new_unique(),
            reset_id1: UiId::new_unique(),
            reset_id2: UiId::new_unique(),
            background_color_id: UiId::new_unique(),
            background_entities_color_id: UiId::new_unique(),
            anti_ping_players_ids: std::array::from_fn(|_| UiId::new_unique()),
            popup_map_picker_id: UiId::new_unique(),
            map_picker: Rc::default(),
        }
    }
}

/// `str_comp_filenames`: numbers compare by value, letters case-insensitive.
pub(super) fn str_comp_filenames(a: &str, b: &str) -> i32 {
    // C `char` is signed on the platforms DDNet ships for
    let a = a.as_bytes();
    let b = b.as_bytes();
    let at = |s: &[u8], i: usize| -> i32 { s.get(i).map_or(0, |&c| c as i8 as i32) };
    let isnum = |c: i32| (b'0' as i32..=b'9' as i32).contains(&c);
    let (mut i, mut j) = (0usize, 0usize);
    while at(a, i) != 0 && at(b, j) != 0 {
        if isnum(at(a, i)) && isnum(at(b, j)) {
            let mut result = 0;
            loop {
                if result == 0 {
                    result = at(a, i) - at(b, j);
                }
                i += 1;
                j += 1;
                if !(isnum(at(a, i)) && isnum(at(b, j))) {
                    break;
                }
            }
            if isnum(at(a, i)) {
                return 1;
            } else if isnum(at(b, j)) {
                return -1;
            } else if result != 0 {
                return result;
            } else if at(a, i) == 0 || at(b, j) == 0 {
                return at(a, i) - at(b, j);
            }
        }
        let lower = |c: i32| (c as u8).to_ascii_lowercase() as i32;
        let result = lower(at(a, i)) - lower(at(b, j));
        if result != 0 {
            return result;
        }
        i += 1;
        j += 1;
    }
    at(a, i) - at(b, j)
}

/// `CompareFilenameAscending`.
fn compare_filename_ascending(lhs: &MapListItem, rhs: &MapListItem) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let less = if rhs.filename == ".." {
        false
    } else if lhs.filename == ".." {
        true
    } else if lhs.is_directory != rhs.is_directory {
        lhs.is_directory
    } else {
        str_comp_filenames(&lhs.filename, &rhs.filename) < 0
    };
    if less {
        Ordering::Less
    } else {
        let greater = if lhs.filename == ".." {
            false
        } else if rhs.filename == ".." {
            true
        } else if lhs.is_directory != rhs.is_directory {
            rhs.is_directory
        } else {
            str_comp_filenames(&rhs.filename, &lhs.filename) < 0
        };
        if greater {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    }
}

/// `MapListPopulate`.
fn map_list_populate(picker: &mut MapPicker, ctx: &Ctx<'_>) {
    picker.maps.clear();
    let path = format!("maps/{}", picker.current_map_folder);
    let folder_empty = picker.current_map_folder.is_empty();
    let maps = &mut picker.maps;
    ctx.client.storage.list_directory_info(
        renet_engine::storage::TYPE_ALL,
        &path,
        &mut |info, is_dir, _storage_type| {
            // `MapListFetchCallback`
            if (!is_dir && !info.name.ends_with(".map"))
                || info.name == "."
                || (info.name == ".." && folder_empty)
            {
                return false;
            }
            maps.push(MapListItem {
                filename: info.name.clone(),
                is_directory: is_dir,
            });
            false
        },
    );
    maps.sort_by(compare_filename_ascending);
    picker.selection = -1;
    if picker.item_ids.len() < picker.maps.len() {
        picker
            .item_ids
            .resize_with(picker.maps.len(), UiId::new_unique);
    }
}

/// `fs_parent_dir`: cuts the last path component; false if there is none.
fn fs_parent_dir(path: &mut String) -> bool {
    match path.rfind(['/', '\\']) {
        Some(i) => {
            path.truncate(i);
            true
        }
        None => false,
    }
}

/// `PopupMapPicker`.
fn popup_map_picker(
    picker: &mut MapPicker,
    ui: &mut UiCtx<'_>,
    view: UiRect,
    active: bool,
) -> PopupResult {
    let mut list_box = std::mem::take(&mut picker.list_box);
    list_box.set_active(active);
    list_box.do_start(
        ui,
        20.0,
        picker.maps.len() as i32,
        1,
        3,
        -1,
        Some(&view),
        false,
        Corners::ALL,
        false,
    );

    for (map_index, map) in picker.maps.iter().enumerate() {
        let item = list_box.do_next_item(
            ui,
            picker.item_ids[map_index],
            map_index as i32 == picker.selection,
            5.0,
        );
        if !item.visible {
            continue;
        }

        let (icon, label) = item.rect.v_split_left(20.0);

        let mut label_text = map.filename.clone();
        if map.is_directory {
            label_text.push('/');
        }

        let icon_type = if !map.is_directory {
            font_icon::MAP
        } else if map.filename == ".." {
            font_icon::FOLDER_TREE
        } else {
            font_icon::FOLDER
        };

        ui.text.set_font_preset(FontPreset::IconFont);
        ui.text.set_render_flags(
            renet_text::TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                | renet_text::TEXT_RENDER_FLAG_NO_X_BEARING
                | renet_text::TEXT_RENDER_FLAG_NO_Y_BEARING,
        );
        ui.do_label(
            &icon,
            icon_type,
            12.0,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );
        ui.text.set_render_flags(0);
        ui.text.set_font_preset(FontPreset::DefaultFont);

        ui.do_label(
            &label,
            &label_text,
            10.0,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );
    }

    let new_selected = list_box.do_end(ui);
    picker.selection = if new_selected >= 0 { new_selected } else { -1 };
    let selected_or_activated = list_box.was_item_selected() || list_box.was_item_activated();
    picker.list_box = list_box;
    if selected_or_activated && picker.selection >= 0 {
        let selected = picker.maps[picker.selection as usize].clone();

        if selected.is_directory {
            if selected.filename == ".." {
                let had_parent = fs_parent_dir(&mut picker.current_map_folder);
                assert!(
                    had_parent,
                    "Parent folder item selected but there is no parent folder"
                );
            } else {
                picker.current_map_folder.push('/');
                picker.current_map_folder.push_str(&selected.filename);
            }
            picker.need_populate = true;
        } else {
            picker.picked = Some(format!(
                "{}/{}",
                picker.current_map_folder, selected.filename
            ));
            return PopupResult::CloseCurrent;
        }
    }

    PopupResult::KeepOpen
}

/// `GameClient()->m_Background.LoadBackground()`, after the UI pass.
fn load_background(ctx: &mut Ctx<'_>) {
    ctx.cmds.push_ctx(|ctx| {
        crate::with_slot!(ctx, background, |b, cx| {
            if let Some(bg) = b.as_any_mut().downcast_mut::<Background>() {
                bg.load_background(cx);
            }
        });
    });
}

impl Menus {
    /// `RenderSettingsDDNet`.
    pub(super) fn render_settings_ddnet(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        let mut st = std::mem::take(&mut self.settings.ddnet);
        self.render_settings_ddnet_impl(ui, ctx, main_view, &mut st);
        self.settings.ddnet = st;
    }

    fn render_settings_ddnet_impl(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
        st: &mut DdnetState,
    ) {
        // the map picker's requests from the last frame
        {
            let mut picker = st.map_picker.borrow_mut();
            if picker.need_populate {
                picker.need_populate = false;
                map_list_populate(&mut picker, ctx);
            }
            if let Some(path) = picker.picked.take() {
                ctx.client.config_mut().cl_background_entities = path;
                load_background(ctx);
            }
        }

        macro_rules! checkbox {
            ($rect:expr, $field:ident, $label:expr) => {{
                let checked = ctx.config().$field != 0;
                self.do_button_checkbox(ui, UiId::of(&ctx.config().$field), $label, checked, $rect)
                    != 0
            }};
        }
        macro_rules! scrollbar {
            ($rect:expr, $field:ident, $label:expr, $min:expr, $max:expr, $flags:expr, $suffix:expr) => {{
                let mut v = ctx.config().$field;
                let changed = ui.do_scrollbar_option(
                    UiId::of(&ctx.config().$field),
                    &mut v,
                    $rect,
                    $label,
                    $min,
                    $max,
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
        macro_rules! tooltip {
            ($field:ident, $rect:expr, $text:expr) => {
                ui.do_tooltip(UiId::of(&ctx.config().$field), $rect, $text, -1.0)
            };
        }
        let label = |ui: &mut UiCtx<'_>, r: &UiRect, t: &str, size: f32| {
            ui.do_label(r, t, size, TEXTALIGN_ML, &LabelProperties::default());
        };

        let mut main_view = main_view;

        // demo
        let (demo, rest) = main_view.h_split_top(110.0);
        main_view = rest;
        let (lbl, demo) = demo.h_split_top(30.0);
        label(ui, &lbl, &localize("Demo"), 20.0);
        let lbl = lbl.v_split_mid(20.0).1;
        label(ui, &lbl, &localize("Ghost"), 20.0);

        let demo = demo.h_split_top(5.0).1;
        let (mut left, mut right) = demo.v_split_mid(20.0);

        let (button, rest) = left.h_split_top(20.0);
        left = rest;
        if checkbox!(
            &button,
            cl_auto_race_record,
            &localize("Save the best demo of each race")
        ) {
            ctx.client.config_mut().cl_auto_race_record ^= 1;
        }

        let (button, rest) = left.h_split_top(20.0);
        left = rest;
        if checkbox!(&button, cl_replays, &localize("Enable replays")) {
            ctx.client.config_mut().cl_replays ^= 1;
            if ctx.client.state() == ClientState::Online {
                ctx.client.demo_recorder_update_replay_recorder();
            }
        }

        let (button, _) = left.h_split_top(20.0);
        if ctx.config().cl_replays != 0 {
            scrollbar!(
                &button,
                cl_replay_length,
                &localize("Default length"),
                10,
                600,
                SCROLLBAR_OPTION_NOCLAMPVALUE,
                ""
            );
        }

        let (button, rest) = right.h_split_top(20.0);
        right = rest;
        if checkbox!(&button, cl_race_ghost, &localize("Enable ghost")) {
            ctx.client.config_mut().cl_race_ghost ^= 1;
        }
        tooltip!(
            cl_race_ghost,
            &button,
            &localize(
                "When you cross the start line, show a ghost tee replicating the movements of your best time"
            )
        );

        if ctx.config().cl_race_ghost != 0 {
            let (button, rest) = right.h_split_top(20.0);
            right = rest;
            let (left_left, button) = button.v_split_mid(0.0);
            if checkbox!(&left_left, cl_race_show_ghost, &localize("Show ghost")) {
                ctx.client.config_mut().cl_race_show_ghost ^= 1;
            }
            scrollbar!(
                &button,
                cl_race_ghost_alpha,
                &localize("Opacity"),
                0,
                100,
                0,
                "%"
            );

            let (button, rest) = right.h_split_top(20.0);
            right = rest;
            if checkbox!(&button, cl_race_save_ghost, &localize("Save ghost")) {
                ctx.client.config_mut().cl_race_save_ghost ^= 1;
            }

            if ctx.config().cl_race_save_ghost != 0 {
                let (button, _) = right.h_split_top(20.0);
                if checkbox!(
                    &button,
                    cl_race_ghost_save_best,
                    &localize("Only save improvements")
                ) {
                    ctx.client.config_mut().cl_race_ghost_save_best ^= 1;
                }
            }
        }

        // gameplay
        let (gameplay, rest) = main_view.h_split_top(190.0);
        main_view = rest;
        let (lbl, gameplay) = gameplay.h_split_top(30.0);
        label(ui, &lbl, &localize("Gameplay"), 20.0);
        let gameplay = gameplay.h_split_top(5.0).1;
        let (mut left, mut right) = gameplay.v_split_mid(20.0);

        let (button, rest) = left.h_split_top(20.0);
        left = rest;
        scrollbar!(
            &button,
            cl_overlay_entities,
            &localize("Overlay entities"),
            0,
            100,
            0,
            ""
        );

        let (button, rest) = left.h_split_top(20.0);
        left = rest;
        let (left_left, button) = button.v_split_mid(0.0);

        if checkbox!(
            &left_left,
            cl_text_entities,
            &localize("Show text entities")
        ) {
            ctx.client.config_mut().cl_text_entities ^= 1;
        }

        if ctx.config().cl_text_entities != 0 {
            // `m_MapImages.SetTextureScale` runs when map images see the
            // changed `cl_text_entities_size` before the next render
            scrollbar!(
                &button,
                cl_text_entities_size,
                &localize("Size"),
                20,
                100,
                SCROLLBAR_OPTION_DELAYUPDATE,
                ""
            );
        }

        let (button, rest) = left.h_split_top(20.0);
        left = rest;
        let (left_left, button) = button.v_split_mid(0.0);

        let show_others = ctx.config().cl_show_others;
        if self.do_button_checkbox(
            ui,
            UiId::of(&ctx.config().cl_show_others),
            &localize("Show others"),
            show_others == SHOW_OTHERS_ON,
            &left_left,
        ) != 0
        {
            ctx.client.config_mut().cl_show_others = if show_others != SHOW_OTHERS_ON {
                SHOW_OTHERS_ON
            } else {
                SHOW_OTHERS_OFF
            };
        }

        scrollbar!(
            &button,
            cl_show_others_alpha,
            &localize("Opacity"),
            0,
            100,
            0,
            "%"
        );

        tooltip!(
            cl_show_others_alpha,
            &button,
            &localize(
                "Adjust the opacity of entities belonging to other teams, such as tees and name plates"
            )
        );

        let (button, rest) = left.h_split_top(20.0);
        left = rest;
        let show_others = ctx.config().cl_show_others;
        if self.do_button_checkbox(
            ui,
            st.show_own_team_id,
            &localize("Show others (own team only)"),
            show_others == SHOW_OTHERS_ONLY_TEAM,
            &button,
        ) != 0
        {
            ctx.client.config_mut().cl_show_others = if show_others != SHOW_OTHERS_ONLY_TEAM {
                SHOW_OTHERS_ONLY_TEAM
            } else {
                SHOW_OTHERS_OFF
            };
        }

        let (button, rest) = left.h_split_top(20.0);
        left = rest;
        if checkbox!(&button, cl_showquads, &localize("Show background quads")) {
            ctx.client.config_mut().cl_showquads ^= 1;
        }
        tooltip!(
            cl_showquads,
            &button,
            &localize("Quads are used for background decoration")
        );

        let (button, _) = left.h_split_top(20.0);
        if scrollbar!(
            &button,
            cl_default_zoom,
            &localize("Default zoom"),
            0,
            20,
            0,
            ""
        ) {
            ctx.cmds.push_ctx(|ctx| {
                let target = crate::components::camera::Camera::zoom_steps_to_value(
                    (ctx.config().cl_default_zoom - 10) as f32,
                );
                let smoothness = ctx.config().cl_smooth_zoom_time;
                let env = crate::components::camera::CameraEnv::from_ctx(ctx);
                let cfg = ctx.config().clone();
                ctx.comps
                    .camera()
                    .set_zoom(&cfg, &env, target, smoothness, true);
            });
        }

        let (button, rest) = right.h_split_top(20.0);
        right = rest;
        scrollbar!(
            &button,
            cl_prediction_margin,
            &localize("Prediction margin"),
            1,
            300,
            0,
            ""
        );

        let (button, rest) = right.h_split_top(20.0);
        right = rest;
        if checkbox!(
            &button,
            cl_predict_events,
            &localize("Predict events (experimental)")
        ) {
            ctx.client.config_mut().cl_predict_events ^= 1;
        }

        let (button, rest) = right.h_split_top(20.0);
        right = rest;
        if checkbox!(&button, cl_antiping, &localize("AntiPing")) {
            ctx.client.config_mut().cl_antiping ^= 1;
        }
        tooltip!(
            cl_antiping,
            &button,
            &localize("Tries to predict other entities to give a feel of low latency")
        );

        if ctx.config().cl_antiping != 0 {
            // AntiPing: players
            {
                // Base state
                {
                    let mut pressed = ctx.config().cl_antiping_players.min(2);
                    let prev = pressed;
                    let ctx_s = "AntiPing: predict other players";
                    let labels = [
                        localize_ctx("Off", ctx_s),
                        localize_ctx("All", ctx_s),
                        localize_ctx("Interact", ctx_s),
                    ];
                    self.do_line_radio_menu(
                        ui,
                        &mut right,
                        &localize("AntiPing: predict other players"),
                        &st.anti_ping_players_ids,
                        &labels,
                        &[0, 1, 2],
                        &mut pressed,
                    );
                    if pressed != prev {
                        ctx.client.config_mut().cl_antiping_players = pressed;
                    }
                }

                // Interaction state
                if ctx.config().cl_antiping_players >= 2 {
                    let prev_checked = ctx.config().cl_antiping_players == 3;
                    let (button, rest) = right.h_split_top(20.0);
                    right = rest;
                    if self.do_button_checkbox(
                        ui,
                        UiId::of(&ctx.config().cl_antiping_players),
                        &localize("Always predict frozen players"),
                        prev_checked,
                        &button,
                    ) != 0
                    {
                        ctx.client.config_mut().cl_antiping_players =
                            if prev_checked { 2 } else { 3 };
                    }
                }
            }

            let (button, rest) = right.h_split_top(20.0);
            right = rest;
            if checkbox!(
                &button,
                cl_antiping_weapons,
                &localize("AntiPing: predict weapons")
            ) {
                ctx.client.config_mut().cl_antiping_weapons ^= 1;
            }

            let (button, _) = right.h_split_top(20.0);
            if checkbox!(
                &button,
                cl_antiping_grenade,
                &localize("AntiPing: predict grenade paths")
            ) {
                ctx.client.config_mut().cl_antiping_grenade ^= 1;
            }
        }

        let (mut background, mut miscellaneous) = main_view.v_split_mid(20.0);

        // background
        let (lbl, rest) = background.h_split_top(30.0);
        background = rest.h_split_top(5.0).1;
        label(ui, &lbl, &localize("Background"), 20.0);

        let grey_default = ColorRgba::new(0.5, 0.5, 0.5, 1.0);

        let mut v = ctx.config().cl_background_color;
        self.do_line_color_picker(
            ui,
            st.reset_id1,
            25.0,
            13.0,
            5.0,
            &mut background,
            &localize("Regular background color"),
            &mut v,
            st.background_color_id,
            grey_default,
            false,
            None,
            false,
        );
        if v != ctx.config().cl_background_color {
            ctx.client.config_mut().cl_background_color = v;
        }

        let mut v = ctx.config().cl_background_entities_color;
        self.do_line_color_picker(
            ui,
            st.reset_id2,
            25.0,
            13.0,
            5.0,
            &mut background,
            &localize("Entities background color"),
            &mut v,
            st.background_entities_color_id,
            grey_default,
            false,
            None,
            false,
        );
        if v != ctx.config().cl_background_entities_color {
            ctx.client.config_mut().cl_background_entities_color = v;
        }

        let (lbl, rest) = background.h_split_top(20.0);
        background = rest.h_split_top(2.0).1;
        let (lbl, edit_box) = lbl.v_split_left(100.0);
        let (edit_box, button) = edit_box.v_split_right(60.0);
        let (reload_button, button) = button.v_split_mid(5.0);
        let (edit_box, _) = edit_box.v_split_right(5.0);

        label(ui, &lbl, &localize("Map"), 14.0);

        let input = st.background_entities_input.clone();
        sync_input(&input, &ctx.config().cl_background_entities);
        if ui.do_edit_box(&input, &edit_box, 14.0, Corners::ALL, &[]) {
            ctx.client.config_mut().cl_background_entities = input.string().to_string();
        }

        if ui.do_button_font_icon(
            &st.background_entities_reload,
            font_icon::ARROW_ROTATE_RIGHT,
            0,
            &reload_button,
            BUTTONFLAG_LEFT,
            Corners::ALL,
            true,
            None,
        ) != 0
        {
            load_background(ctx);
        }

        if ui.do_button_font_icon(
            &st.background_entities_map_picker,
            font_icon::FOLDER,
            0,
            &button,
            BUTTONFLAG_LEFT,
            Corners::ALL,
            true,
            None,
        ) != 0
        {
            map_list_populate(&mut st.map_picker.borrow_mut(), ctx);
            let picker = st.map_picker.clone();
            let render = move |ui: &mut UiCtx<'_>, view: UiRect, active: bool| -> PopupResult {
                popup_map_picker(&mut picker.borrow_mut(), ui, view, active)
            };
            let (x, y) = (ui.ui.mouse_x(), ui.ui.mouse_y());
            ui.do_popup_menu(
                st.popup_map_picker_id,
                x,
                y,
                300.0,
                250.0,
                Rc::new(RefCell::new(render)),
                PopupMenuProperties::default(),
            );
        }

        let (button, rest) = background.h_split_top(20.0);
        background = rest;
        let use_current_map = ctx.config().cl_background_entities == CURRENT_MAP;
        if self.do_button_checkbox(
            ui,
            st.use_current_map_id,
            &localize("Use current map as background"),
            use_current_map,
            &button,
        ) != 0
        {
            ctx.client.config_mut().cl_background_entities = if use_current_map {
                String::new()
            } else {
                CURRENT_MAP.to_owned()
            };
            load_background(ctx);
        }

        let (button, _) = background.h_split_top(20.0);
        if checkbox!(
            &button,
            cl_background_show_tiles_layers,
            &localize("Show tiles layers from BG map")
        ) {
            ctx.client.config_mut().cl_background_show_tiles_layers ^= 1;
        }

        // miscellaneous
        let (lbl, rest) = miscellaneous.h_split_top(30.0);
        miscellaneous = rest.h_split_top(5.0).1;

        label(ui, &lbl, &localize("Miscellaneous"), 20.0);

        let (button, rest) = miscellaneous.h_split_top(20.0);
        miscellaneous = rest;
        if self.do_button_menu_simple(
            ui,
            st.button_timeout,
            &localize("New random timeout code"),
            0,
            &button,
        ) != 0
        {
            ctx.client.generate_timeout_seed();
        }

        miscellaneous = miscellaneous.h_split_top(5.0).1;
        let (lbl, rest) = miscellaneous.h_split_top(20.0);
        miscellaneous = rest.h_split_top(2.0).1;
        label(ui, &lbl, &localize("Run on join"), 14.0);
        let (button, _) = miscellaneous.h_split_top(20.0);
        let input = st.run_on_join_input.clone();
        sync_input(&input, &ctx.config().cl_run_on_join);
        input.set_empty_text(Some(&localize("Chat command (e.g. showall 1)")));
        if ui.do_edit_box(&input, &button, 14.0, Corners::ALL, &[]) {
            ctx.client.config_mut().cl_run_on_join = input.string().to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::str_comp_filenames;

    #[test]
    fn comp_filenames() {
        assert!(str_comp_filenames("a2", "a10") < 0);
        assert!(str_comp_filenames("A", "b") < 0);
        assert!(str_comp_filenames("abc", "ABC") == 0);
        assert!(str_comp_filenames("a", "ab") < 0);
        assert_eq!(str_comp_filenames("x02", "x2"), 1);
        assert!(str_comp_filenames("map1.map", "map1.map") == 0);
    }
}
