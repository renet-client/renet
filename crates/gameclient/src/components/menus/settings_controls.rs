//! `CMenusSettingsControls` (`menus_settings_controls.cpp`): the controls
//! settings tab with the bind options, mouse and controller settings.
//!

use renet_console::binds::{BindSlot, EMPTY_BIND_SLOT, key_modifier as km};
use renet_console::keys::{KEY_FIRST, KEY_LAST, KEY_UNKNOWN, NUM_JOYSTICK_AXES};
use renet_engine::strutil::utf8_find_nocase;
use renet_graphics::{ColorRgba, Corners};
use renet_text::{
    FontPreset, TEXT_RENDER_FLAG_NO_OVERSIZE, TEXT_RENDER_FLAG_NO_X_BEARING,
    TEXT_RENDER_FLAG_NO_Y_BEARING, TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH, TEXTALIGN_MC, TEXTALIGN_ML,
    TEXTALIGN_MR,
};
use renet_ui::{
    BUTTONFLAG_LEFT, BUTTONFLAG_NONE, ButtonContainer, HOTKEY_ENTER, HOTKEY_TAB,
    LOGARITHMIC_SCROLLBAR_SCALE, LabelProperties, LineInput, SCROLLBAR_OPTION_DELAYUPDATE,
    SCROLLBAR_OPTION_NOCLAMPVALUE, ScrollRegion, ScrollRegionParams, UiCtx, UiId, UiRect,
    font_icon,
};

use super::{Menus, PopupCallback};
use crate::component::Ctx;
use crate::localization::localize;
use crate::util::str_utf8_comp_nocase_num;

const HEADER_FONT_SIZE: f32 = 16.0;
const FONT_SIZE: f32 = 13.0;
const MARGIN: f32 = 10.0;
const BUTTON_HEIGHT: f32 = 20.0;
const BUTTON_SPACING: f32 = 2.0;
const BIND_OPTION_SPACING: f32 = 4.0;

/// `EBindOptionGroup`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Movement,
    Weapon,
    Voting,
    Chat,
    Dummy,
    Practice,
    Miscellaneous,
    Custom,
}
const NUM_GROUPS: usize = 8;

/// `str_utf8_comp_nocase`.
fn str_utf8_comp_nocase(a: &str, b: &str) -> i32 {
    str_utf8_comp_nocase_num(a.as_bytes(), b.as_bytes(), usize::MAX)
}

/// `CBindSlotUiElement`.
struct BindSlotUiElement {
    bind: BindSlot,
    key_reader_button: ButtonContainer,
    key_reset_button: ButtonContainer,
    to_be_deleted: bool,
}

impl BindSlotUiElement {
    fn new(bind: BindSlot) -> Self {
        BindSlotUiElement {
            bind,
            key_reader_button: ButtonContainer::new(),
            key_reset_button: ButtonContainer::new(),
            to_be_deleted: false,
        }
    }

    /// `operator<`.
    fn less(&self, other: &BindSlotUiElement) -> bool {
        if self.bind == EMPTY_BIND_SLOT {
            return false;
        }
        if other.bind == EMPTY_BIND_SLOT {
            return true;
        }
        if self.bind.modifier_mask != other.bind.modifier_mask {
            self.bind.modifier_mask < other.bind.modifier_mask
        } else {
            self.bind.key < other.bind.key
        }
    }
}

/// `CBindOption`.
struct BindOption {
    group: Group,
    /// `m_pLabel` (unlocalized; empty for custom options).
    label: &'static str,
    command: String,
    current_binds: Vec<BindSlotUiElement>,
    add_bind_button: ButtonContainer,
    tooltip_button_id: UiId,
    add_new_bind: bool,
    add_new_bind_activate: bool,
    to_be_deleted: bool,
}

impl BindOption {
    fn new(group: Group, label: &'static str, command: &str) -> Self {
        BindOption {
            group,
            label,
            command: command.to_owned(),
            current_binds: Vec::new(),
            add_bind_button: ButtonContainer::new(),
            tooltip_button_id: UiId::new_unique(),
            add_new_bind: false,
            add_new_bind_activate: false,
            to_be_deleted: false,
        }
    }

    /// `GetBindSlotElement`.
    fn bind_slot_element(&self, slot: BindSlot) -> Option<usize> {
        self.current_binds.iter().position(|b| b.bind == slot)
    }

    /// `MatchesSearch`.
    fn matches_search(&self, search: &str) -> bool {
        (self.group != Group::Custom
            && utf8_find_nocase(localize(self.label).as_bytes(), search.as_bytes()).is_some())
            || utf8_find_nocase(self.command.as_bytes(), search.as_bytes()).is_some()
    }
}

/// `CMenusSettingsControls`.
pub struct ControlsState {
    bind_group_expanded: [bool; NUM_GROUPS],
    bind_group_expand_buttons: [ButtonContainer; NUM_GROUPS],
    bind_options: Vec<BindOption>,
    num_predefined_bind_options: usize,
    settings_scroll_region: ScrollRegion,
    reset_to_default_button: ButtonContainer,
    filter_input: LineInput,
    current_search_match: i32,
    search_matches: Vec<i32>,
    search_match_reveal: bool,
    /// `m_vJoystickIngameModeButtonContainers`.
    joystick_ingame_mode_ids: [UiId; 2],
    /// `m_aaJoystickAxisCheckboxIds`.
    joystick_axis_checkbox_ids: [[UiId; 2]; NUM_JOYSTICK_AXES as usize],
    /// `m_JoystickDropDownState`.
    joystick_drop_down_state: renet_ui::DropDownState,
}

impl Default for ControlsState {
    /// `OnInterfacesInit`.
    fn default() -> Self {
        use Group::*;
        let predefined: &[(Group, &'static str, &str)] = &[
            (Movement, "Move left", "+left"),
            (Movement, "Move right", "+right"),
            (Movement, "Jump", "+jump"),
            (Movement, "Fire", "+fire"),
            (Movement, "Hook", "+hook"),
            (Movement, "Hook collisions", "+showhookcoll"),
            (Movement, "Pause", "say /pause"),
            (Movement, "Kill", "kill"),
            (Movement, "Zoom in", "zoom+"),
            (Movement, "Zoom out", "zoom-"),
            (Movement, "Default zoom", "zoom"),
            (Movement, "Show others", "say /showothers"),
            (Movement, "Show all", "say /showall"),
            (Movement, "Toggle dyncam", "toggle cl_dyncam 0 1"),
            (Movement, "Toggle ghost", "toggle cl_race_show_ghost 0 1"),
            (Weapon, "Hammer", "+weapon1"),
            (Weapon, "Pistol", "+weapon2"),
            (Weapon, "Shotgun", "+weapon3"),
            (Weapon, "Grenade", "+weapon4"),
            (Weapon, "Laser", "+weapon5"),
            (Weapon, "Next weapon", "+nextweapon"),
            (Weapon, "Prev. weapon", "+prevweapon"),
            (Voting, "Vote yes", "vote yes"),
            (Voting, "Vote no", "vote no"),
            (Chat, "Chat", "+show_chat; chat all"),
            (Chat, "Team chat", "+show_chat; chat team"),
            (Chat, "Converse", "+show_chat; chat all /c "),
            (Chat, "Chat command", "+show_chat; chat all /"),
            (Chat, "Show chat", "+show_chat"),
            (Dummy, "Toggle dummy", "toggle cl_dummy 0 1"),
            (Dummy, "Dummy copy", "toggle cl_dummy_copy_moves 0 1"),
            (Dummy, "Hammerfly dummy", "toggle cl_dummy_hammer 0 1"),
            (Practice, "Teleport to cursor", "tp_to_cursor"),
            (Practice, "Teleport dummy to cursor", "tp_dummy_to_cursor"),
            (Miscellaneous, "Emoticon", "+emote"),
            (Miscellaneous, "Spectator mode", "+spectate"),
            (Miscellaneous, "Spectate next", "spectate_next"),
            (Miscellaneous, "Spectate previous", "spectate_previous"),
            (Miscellaneous, "Console", "toggle_local_console"),
            (Miscellaneous, "Remote console", "toggle_remote_console"),
            (Miscellaneous, "Screenshot", "screenshot"),
            (Miscellaneous, "Scoreboard", "+scoreboard"),
            (
                Miscellaneous,
                "Scoreboard cursor",
                "toggle_scoreboard_cursor",
            ),
            (Miscellaneous, "Statboard", "+statboard"),
            (Miscellaneous, "Lock team", "say /lock"),
            (
                Miscellaneous,
                "Show entities",
                "toggle cl_overlay_entities 0 100",
            ),
            (Miscellaneous, "Show HUD", "toggle cl_showhud 0 1"),
        ];
        let bind_options: Vec<BindOption> = predefined
            .iter()
            .map(|&(g, l, c)| BindOption::new(g, l, c))
            .collect();
        let mut bind_group_expanded = [true; NUM_GROUPS];
        bind_group_expanded[Group::Custom as usize] = false;
        ControlsState {
            bind_group_expanded,
            bind_group_expand_buttons: std::array::from_fn(|_| ButtonContainer::new()),
            num_predefined_bind_options: bind_options.len(),
            bind_options,
            settings_scroll_region: ScrollRegion::new(),
            reset_to_default_button: ButtonContainer::new(),
            filter_input: LineInput::with_size(128),
            current_search_match: 0,
            search_matches: Vec::new(),
            search_match_reveal: false,
            joystick_ingame_mode_ids: std::array::from_fn(|_| UiId::new_unique()),
            joystick_axis_checkbox_ids: std::array::from_fn(|_| {
                std::array::from_fn(|_| UiId::new_unique())
            }),
            joystick_drop_down_state: renet_ui::DropDownState::new(),
        }
    }
}

impl ControlsState {
    /// `UpdateBindOptions`.
    fn update_bind_options(&mut self, ctx: &mut Ctx<'_>) {
        for option in &mut self.bind_options {
            for slot in &mut option.current_binds {
                if slot.bind != EMPTY_BIND_SLOT {
                    slot.to_be_deleted = true;
                }
            }
        }

        let binds = ctx.comps.binds().shared.clone();
        let binds = binds.borrow();
        for modifier in km::NONE..km::COMBINATION_COUNT {
            for key_id in KEY_FIRST..KEY_LAST {
                let bind_slot = BindSlot {
                    key: key_id,
                    modifier_mask: modifier,
                };
                let bind = binds.get(key_id, modifier);
                if bind.is_empty() {
                    continue;
                }

                let existing = match self.bind_options.iter().position(|o| o.command == bind) {
                    Some(i) => i,
                    None => {
                        // Bind option not found for command, add custom bind option.
                        let new_option = BindOption::new(Group::Custom, "", bind);
                        // upper_bound over the custom options
                        let mut index = self.num_predefined_bind_options;
                        while index < self.bind_options.len()
                            && str_utf8_comp_nocase(
                                &new_option.command,
                                &self.bind_options[index].command,
                            ) >= 0
                        {
                            index += 1;
                        }
                        self.bind_options.insert(index, new_option);

                        // Update search matches due to new option being added.
                        if !self.filter_input.is_empty() {
                            let option_index = index as i32;
                            for search_match in &mut self.search_matches {
                                if option_index <= *search_match {
                                    *search_match += 1;
                                }
                            }
                            if self.bind_options[index].matches_search(&self.filter_input.string())
                            {
                                let match_index =
                                    self.search_matches.partition_point(|&m| m <= option_index);
                                self.search_matches.insert(match_index, option_index);
                                if match_index as i32 <= self.current_search_match {
                                    self.current_search_match += 1;
                                }
                            }
                        }
                        index
                    }
                };
                let option = &mut self.bind_options[existing];
                match option.bind_slot_element(bind_slot) {
                    None => {
                        // Remove empty bind slot if one is present because it will be replaced with a bind slot for the new bind.
                        if let Some(empty) = option.bind_slot_element(EMPTY_BIND_SLOT) {
                            option.current_binds.remove(empty);
                        }

                        let element = BindSlotUiElement::new(bind_slot);
                        let pos = option
                            .current_binds
                            .iter()
                            .position(|b| element.less(b))
                            .unwrap_or(option.current_binds.len());
                        option.current_binds.insert(pos, element);
                    }
                    Some(i) => option.current_binds[i].to_be_deleted = false,
                }
            }
        }
        drop(binds);

        // Remove bind slots that are not bound anymore,
        // mark unused custom bind options for removal.
        for option in &mut self.bind_options {
            option.current_binds.retain(|b| !b.to_be_deleted);

            option.to_be_deleted = option.current_binds.is_empty() && option.group == Group::Custom;
            if option.to_be_deleted {
                continue;
            }

            if option.current_binds.is_empty()
                || (option.add_new_bind && option.bind_slot_element(EMPTY_BIND_SLOT).is_none())
            {
                option
                    .current_binds
                    .push(BindSlotUiElement::new(EMPTY_BIND_SLOT));
            }
        }

        // Update search matches when removing bind options.
        for option_index in 0..self.bind_options.len() {
            if !self.bind_options[option_index].to_be_deleted {
                continue;
            }
            let option_index = option_index as i32;
            if let Some(exact) = self.search_matches.iter().position(|&m| m == option_index) {
                self.search_matches.remove(exact);
                if (exact as i32) < self.current_search_match {
                    self.current_search_match -= 1;
                }
            }
            for search_match in &mut self.search_matches {
                if option_index < *search_match {
                    *search_match -= 1;
                }
            }
        }
        if self.search_matches.is_empty() {
            self.current_search_match = 0;
        } else if self.current_search_match >= self.search_matches.len() as i32 {
            self.current_search_match = self.search_matches.len() as i32 - 1;
        }

        // Remove unused bind options.
        let mut index = 0;
        let predefined = self.num_predefined_bind_options;
        self.bind_options.retain(|o| {
            let keep = index < predefined || !o.to_be_deleted;
            index += 1;
            keep
        });
    }

    /// `UpdateSearchMatches`.
    fn update_search_matches(&mut self) {
        self.search_matches.clear();

        if !self.filter_input.is_empty() {
            let search = self.filter_input.string().to_owned();
            for (i, option) in self.bind_options.iter().enumerate() {
                if !option.matches_search(&search) {
                    continue;
                }

                self.bind_group_expanded[option.group as usize] = true;
                self.search_matches.push(i as i32);
            }
        }

        if self.search_matches.is_empty() {
            self.current_search_match = 0;
        } else if self.current_search_match >= self.search_matches.len() as i32 {
            self.current_search_match = self.search_matches.len() as i32 - 1;
        }
    }

    /// `RenderSettingsBlock` up to the content: returns the content rect
    /// when the content is to be rendered.
    fn settings_block(
        &mut self,
        ui: &mut UiCtx<'_>,
        height: f32,
        parent: &mut UiRect,
        title: Option<&str>,
        expand: Option<Group>,
    ) -> Option<UiRect> {
        let was_expanded = expand.is_none_or(|g| self.bind_group_expanded[g as usize]);
        let mut full_height = if was_expanded { height } else { 0.0 }; // Content
        full_height += if title.is_none() {
            0.0
        } else {
            HEADER_FONT_SIZE + if was_expanded { MARGIN } else { 0.0 }
        }; // Title and spacing
        full_height += 2.0 * MARGIN; // Margin

        let (mut settings_block, rest) = parent.h_split_top(full_height);
        *parent = rest.h_split_top(MARGIN).1;
        if !(self.settings_scroll_region.add_rect(&settings_block, false)
            || self.search_match_reveal)
        {
            return None;
        }
        let expand_button = expand.map(|g| self.bind_group_expand_buttons[g as usize].id());
        let hot = expand_button.is_some() && ui.ui.hot_item() == expand_button;
        settings_block.draw(
            ui.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, if hot { 0.3 } else { 0.25 }),
            Corners::ALL,
            10.0,
        );
        settings_block = settings_block.margin(MARGIN);

        if let Some(title) = title {
            let (mut label, rest) = settings_block.h_split_top(HEADER_FONT_SIZE);
            settings_block = rest;
            if was_expanded {
                settings_block = settings_block.h_split_top(MARGIN).1;
            }

            if let (Some(group), Some(expand_id)) = (expand, expand_button) {
                let button_area = label.margin(-MARGIN);
                if ui.do_button_logic(expand_id, 0, &button_area, BUTTONFLAG_LEFT) != 0 {
                    let e = &mut self.bind_group_expanded[group as usize];
                    *e = !*e;
                }

                let (l, expand_rect) = label.v_split_right(20.0);
                label = l.v_split_right(BUTTON_SPACING).0;
                if self.settings_scroll_region.add_rect(&expand_rect, false) {
                    let mut props = LabelProperties::default();
                    props.set_color(ColorRgba::new(
                        1.0,
                        1.0,
                        1.0,
                        0.65 * ui.ui.button_color_mul(expand_id),
                    ));
                    props.enable_width_check = false;
                    ui.text.set_font_preset(FontPreset::IconFont);
                    ui.text.set_render_flags(
                        TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                            | TEXT_RENDER_FLAG_NO_X_BEARING
                            | TEXT_RENDER_FLAG_NO_Y_BEARING
                            | TEXT_RENDER_FLAG_NO_OVERSIZE,
                    );
                    let icon = if self.bind_group_expanded[group as usize] {
                        font_icon::CHEVRON_UP
                    } else {
                        font_icon::CHEVRON_DOWN
                    };
                    ui.do_label(&expand_rect, icon, HEADER_FONT_SIZE, TEXTALIGN_MR, &props);
                    ui.text.set_render_flags(0);
                    ui.text.set_font_preset(FontPreset::DefaultFont);
                }
            }

            if self.settings_scroll_region.add_rect(&label, false) {
                ui.do_label(
                    &label,
                    title,
                    HEADER_FONT_SIZE,
                    TEXTALIGN_ML,
                    &LabelProperties::default(),
                );
            }
        }

        was_expanded.then_some(settings_block)
    }

    /// `MeasureSettingsBindsHeight`.
    fn measure_settings_binds_height(&self, group: Group) -> f32 {
        let mut height = 0.0;
        for option in &self.bind_options {
            if option.group != group {
                continue;
            }
            if height > 0.0 {
                height += BIND_OPTION_SPACING;
            }
            let n = option.current_binds.len() as f32;
            height += BUTTON_HEIGHT * n + BUTTON_SPACING * (n - 1.0) + BIND_OPTION_SPACING;
        }
        height
    }

    /// `MeasureSettingsMouseHeight`.
    fn measure_settings_mouse_height(&self) -> f32 {
        2.0 * BUTTON_HEIGHT + BUTTON_SPACING
    }

    /// `MeasureSettingsJoystickHeight`.
    fn measure_settings_joystick_height(&self, ctx: &Ctx<'_>) -> f32 {
        let mut num_options = 1; // expandable header
        if ctx.config().inp_controller_enable != 0 {
            num_options += 1; // message or joystick name/selection
            if ctx.client.input.num_joysticks() > 0 {
                num_options += 3; // mode, ui sens, tolerance
                if ctx.config().inp_controller_absolute == 0 {
                    num_options += 1; // ingame sens
                }
                let num_axes = ctx.client.input.active_joystick().map_or(0, |j| j.num_axes);
                num_options += num_axes + 1; // axis selection + header
            }
        }
        num_options as f32 * (BUTTON_HEIGHT + BUTTON_SPACING)
            + if num_options == 1 {
                0.0
            } else {
                BUTTON_SPACING
            }
    }
}

impl Menus {
    /// `CMenusSettingsControls::Render`.
    pub(super) fn render_settings_controls(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        let mut st = std::mem::take(&mut self.settings.controls);
        self.render_settings_controls_impl(ui, ctx, main_view, &mut st);
        self.settings.controls = st;
    }

    fn render_settings_controls_impl(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
        st: &mut ControlsState,
    ) {
        st.update_bind_options(ctx);

        let (main_view, quick_search) = main_view.h_split_bottom(BUTTON_HEIGHT);
        let (quick_search, reset_to_default) = quick_search.v_split_right(200.0);
        let quick_search = quick_search.v_split_right(MARGIN).0;
        let (quick_search, search_matches) = quick_search.v_split_right(150.0);
        let quick_search = quick_search.v_split_right(MARGIN).0;
        let mut main_view = main_view.h_split_bottom(MARGIN).0;

        // Quick search
        let hotkey_enabled = !ui.ui.is_popup_open()
            && !ctx.comps.game_console().is_active()
            && !ctx.comps.key_binder().is_active();
        if ui.do_edit_box_search(&st.filter_input, &quick_search, FONT_SIZE, hotkey_enabled) {
            st.current_search_match = 0;
            st.update_search_matches();
            st.search_match_reveal = true;
        } else if !st.search_matches.is_empty()
            && (ui.ui.consume_hotkey(HOTKEY_ENTER) || ui.ui.consume_hotkey(HOTKEY_TAB))
        {
            st.update_search_matches();
            st.current_search_match += if ui.input.shift_is_pressed() { -1 } else { 1 };
            if st.current_search_match >= st.search_matches.len() as i32 {
                st.current_search_match = 0;
            }
            if st.current_search_match < 0 {
                st.current_search_match = st.search_matches.len() as i32 - 1;
            }
            st.search_match_reveal = true;
        }

        if !st.filter_input.is_empty() {
            let text = if !st.search_matches.is_empty() {
                localize("Match %d of %d")
                    .replacen("%d", &(st.current_search_match + 1).to_string(), 1)
                    .replacen("%d", &st.search_matches.len().to_string(), 1)
            } else {
                localize("No results")
            };
            ui.do_label(
                &search_matches,
                &text,
                FONT_SIZE,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
        }

        // Reset to default button
        if self.do_button_menu_simple(
            ui,
            st.reset_to_default_button.id(),
            &localize("Reset to defaults"),
            0,
            &reset_to_default,
        ) != 0
        {
            self.popup_confirm(
                ui.ui,
                &localize("Reset controls"),
                &localize("Are you sure that you want to reset the controls to their defaults?"),
                &localize("Reset"),
                &localize("Cancel"),
                PopupCallback::ResetControls,
                super::POPUP_NONE,
                PopupCallback::Default,
                super::POPUP_NONE,
            );
        }

        let params = ScrollRegionParams {
            scroll_unit: 6.0 * BUTTON_HEIGHT,
            force_show_scrollbar: true,
            ..ScrollRegionParams::default()
        };
        st.settings_scroll_region
            .begin(ui, &mut main_view, Some(&params));

        let (mut left_column, mut right_column) = main_view.v_split_mid(MARGIN);

        // Left column
        let h = st.measure_settings_mouse_height();
        if let Some(r) = st.settings_block(ui, h, &mut left_column, Some(&localize("Mouse")), None)
        {
            self.render_settings_mouse(ui, ctx, r);
        }
        let h = st.measure_settings_joystick_height(ctx);
        if let Some(r) =
            st.settings_block(ui, h, &mut left_column, Some(&localize("Controller")), None)
        {
            self.render_settings_joystick(ui, ctx, st, r);
        }
        self.render_settings_binds_block(
            ui,
            ctx,
            st,
            Group::Movement,
            &mut left_column,
            "Movement",
        );
        self.render_settings_binds_block(ui, ctx, st, Group::Weapon, &mut left_column, "Weapon");

        // Right column
        self.render_settings_binds_block(ui, ctx, st, Group::Voting, &mut right_column, "Voting");
        self.render_settings_binds_block(ui, ctx, st, Group::Chat, &mut right_column, "Chat");
        self.render_settings_binds_block(ui, ctx, st, Group::Dummy, &mut right_column, "Dummy");
        self.render_settings_binds_block(
            ui,
            ctx,
            st,
            Group::Practice,
            &mut right_column,
            "Practice",
        );
        self.render_settings_binds_block(
            ui,
            ctx,
            st,
            Group::Miscellaneous,
            &mut right_column,
            "Miscellaneous",
        );
        if st.bind_options.iter().any(|o| o.group == Group::Custom) {
            self.render_settings_binds_block(
                ui,
                ctx,
                st,
                Group::Custom,
                &mut right_column,
                "Custom",
            );
        }

        st.settings_scroll_region.end(ui);
    }

    /// `RenderSettingsBindsBlock`.
    fn render_settings_binds_block(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        st: &mut ControlsState,
        group: Group,
        parent: &mut UiRect,
        title: &str,
    ) {
        let h = st.measure_settings_binds_height(group);
        if let Some(r) = st.settings_block(ui, h, parent, Some(&localize(title)), Some(group)) {
            self.render_settings_binds(ui, ctx, st, group, r);
        }
    }

    /// `RenderSettingsBinds`.
    fn render_settings_binds(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        st: &mut ControlsState,
        group: Group,
        mut view: UiRect,
    ) {
        for option_index in 0..st.bind_options.len() {
            if st.bind_options[option_index].group != group {
                continue;
            }

            let n = st.bind_options[option_index].current_binds.len() as f32;
            let (key_readers, rest) =
                view.h_split_top(BUTTON_HEIGHT * n + BUTTON_SPACING * (n - 1.0) + 4.0);
            view = rest.h_split_top(BIND_OPTION_SPACING).1;
            if !st.settings_scroll_region.add_rect(&key_readers, false) && !st.search_match_reveal {
                continue;
            }
            key_readers.draw(
                ui.gfx,
                ColorRgba::new(0.0, 0.0, 0.0, 0.1),
                Corners::ALL,
                5.0,
            );
            let key_readers = key_readers.margin(2.0);

            let (label, key_readers) = key_readers.v_split_left(key_readers.w / 3.0);
            let key_readers = key_readers.v_split_left(5.0).1;
            let (add_button, key_readers) = key_readers.v_split_left(BUTTON_HEIGHT);
            let add_button = add_button.h_split_top(BUTTON_HEIGHT).0;
            let mut key_readers = key_readers.v_split_left(2.0).1;
            let label = label.h_split_top(BUTTON_HEIGHT).0;

            let search_match = st
                .search_matches
                .iter()
                .position(|&m| m == option_index as i32);
            let search_match_selected =
                search_match.is_some_and(|i| st.current_search_match == i as i32);
            if search_match_selected && st.search_match_reveal {
                st.search_match_reveal = false;
                // Scroll to reveal search match
                let scroll_target = label.h_margin(-MARGIN);
                st.settings_scroll_region.add_rect(&scroll_target, true);
            }
            let option = &mut st.bind_options[option_index];
            let custom = option.group == Group::Custom;
            let mut label_props = LabelProperties {
                max_width: label.w,
                ellipsis_at_end: custom,
                minimum_font_size: 9.0,
                ..LabelProperties::default()
            };
            if search_match_selected {
                label_props.set_color(ColorRgba::new(0.1, 0.1, 1.0, 1.0));
            } else if search_match.is_some() {
                label_props.set_color(ColorRgba::new(0.4, 0.4, 0.9, 1.0));
            }
            label_props.tooltip_id = custom.then_some(option.tooltip_button_id);
            let text = if custom {
                option.command.clone()
            } else {
                localize(option.label)
            };
            let label_result = ui.do_label(&label, &text, FONT_SIZE, TEXTALIGN_ML, &label_props);
            if !custom || label_result.truncated {
                ui.do_button_logic(option.tooltip_button_id, 0, &label, BUTTONFLAG_NONE);
                if !custom {
                    ui.do_tooltip(option.tooltip_button_id, &label, &option.command, -1.0);
                }
            }

            let num_binds = option.current_binds.len();
            for bind_index in 0..num_binds {
                let option = &mut st.bind_options[option_index];
                let (key_reader, rest) = key_readers.h_split_top(BUTTON_HEIGHT);
                key_readers = rest.h_split_top(BUTTON_SPACING).1;
                let current = &option.current_binds[bind_index];
                let activate_key_reader =
                    option.add_new_bind_activate && current.bind == EMPTY_BIND_SLOT;
                let current_bind = current.bind;
                let result = ctx.comps.key_binder().do_key_reader(
                    ui,
                    &current.key_reader_button,
                    &current.key_reset_button,
                    &key_reader,
                    current_bind,
                    activate_key_reader,
                );
                if activate_key_reader {
                    option.add_new_bind_activate = false;
                    // Scroll to reveal activated key reader
                    let scroll_target = key_reader.h_margin(-MARGIN);
                    st.settings_scroll_region.add_rect(&scroll_target, true);
                }
                let option = &mut st.bind_options[option_index];
                if result.aborted {
                    option.add_new_bind = false;
                    if current_bind == EMPTY_BIND_SLOT && bind_index > 0 {
                        option.current_binds[bind_index].to_be_deleted = true;
                    }
                } else if result.bind != current_bind {
                    option.add_new_bind = false;
                    let shared = ctx.comps.binds().shared.clone();
                    let mut binds = shared.borrow_mut();
                    if current_bind.key != KEY_UNKNOWN || result.bind.key == KEY_UNKNOWN {
                        binds.bind(
                            &ctx.client.console,
                            current_bind.key,
                            "",
                            false,
                            current_bind.modifier_mask,
                        );
                    }
                    if result.bind.key != KEY_UNKNOWN {
                        binds.bind(
                            &ctx.client.console,
                            result.bind.key,
                            &option.command,
                            false,
                            result.bind.modifier_mask,
                        );
                    }
                }
            }

            let option = &mut st.bind_options[option_index];
            if ui.do_button_font_icon(
                &option.add_bind_button,
                font_icon::PLUS,
                if option.add_new_bind { 1 } else { 0 },
                &add_button,
                BUTTONFLAG_LEFT,
                Corners::ALL,
                true,
                None,
            ) != 0
            {
                option.add_new_bind = true;
                option.add_new_bind_activate = true;
            }
        }
    }

    /// `RenderSettingsMouse`.
    fn render_settings_mouse(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, view: UiRect) {
        let (button, view) = view.h_split_top(BUTTON_HEIGHT);
        let mut v = ctx.config().inp_mousesens;
        if ui.do_scrollbar_option(
            UiId::of(&ctx.config().inp_mousesens),
            &mut v,
            &button,
            &localize("Ingame mouse sens."),
            1,
            500,
            &LOGARITHMIC_SCROLLBAR_SCALE,
            SCROLLBAR_OPTION_NOCLAMPVALUE,
            "",
        ) {
            ctx.client.config_mut().inp_mousesens = v;
        }

        let view = view.h_split_top(BUTTON_SPACING).1;

        let (button, _) = view.h_split_top(BUTTON_HEIGHT);
        let mut v = ctx.config().ui_mousesens;
        if ui.do_scrollbar_option(
            UiId::of(&ctx.config().ui_mousesens),
            &mut v,
            &button,
            &localize("UI mouse sens."),
            1,
            500,
            &LOGARITHMIC_SCROLLBAR_SCALE,
            SCROLLBAR_OPTION_NOCLAMPVALUE | SCROLLBAR_OPTION_DELAYUPDATE,
            "",
        ) {
            ctx.client.config_mut().ui_mousesens = v;
        }
    }

    /// `RenderSettingsJoystick`.
    fn render_settings_joystick(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        st: &mut ControlsState,
        view: UiRect,
    ) {
        let view = view.h_split_top(BUTTON_SPACING).1;
        let (button, mut view) = view.h_split_top(BUTTON_HEIGHT);
        let was_joystick_enabled = ctx.config().inp_controller_enable != 0;
        if self.do_button_checkbox(
            ui,
            UiId::of(&ctx.config().inp_controller_enable),
            &localize("Enable controller"),
            was_joystick_enabled,
            &button,
        ) != 0
        {
            ctx.client.config_mut().inp_controller_enable ^= 1;
        }
        if !was_joystick_enabled {
            // Use old value because this was used to allocate the available height
            return;
        }

        let num_joysticks = ctx.client.input.num_joysticks();
        if num_joysticks > 0 {
            // show joystick device selection if more than one available or just the joystick name if there is only one
            {
                view = view.h_split_top(BUTTON_SPACING).1;
                let joystick_drop_down;
                (joystick_drop_down, view) = view.h_split_top(BUTTON_HEIGHT);
                if num_joysticks > 1 {
                    let names: Vec<String> = (0..num_joysticks)
                        .map(|i| {
                            let name = ctx
                                .client
                                .input
                                .joystick(i)
                                .map(|j| j.name)
                                .unwrap_or_default();
                            renet_console::cstr::copy_trunc_str(
                                &format!("{} {i}: {name}", localize("Controller")),
                                256,
                            )
                        })
                        .collect();
                    let refs: Vec<&str> = names.iter().map(String::as_str).collect();

                    let current_joystick =
                        ctx.client.input.active_joystick().map_or(0, |j| j.index);
                    let new_joystick = ui.do_drop_down(
                        &joystick_drop_down,
                        current_joystick,
                        &refs,
                        &mut st.joystick_drop_down_state,
                    );
                    if new_joystick != current_joystick
                        && let Some(guid) =
                            ctx.client.input.set_active_joystick(new_joystick as usize)
                    {
                        ctx.client.config_mut().inp_controller_guid = guid;
                    }
                } else {
                    let name = ctx
                        .client
                        .input
                        .joystick(0)
                        .map(|j| j.name)
                        .unwrap_or_default();
                    let buf = renet_console::cstr::copy_trunc_str(
                        &format!("{} 0: {name}", localize("Controller")),
                        256,
                    );
                    ui.do_label(
                        &joystick_drop_down,
                        &buf,
                        FONT_SIZE,
                        TEXTALIGN_ML,
                        &LabelProperties::default(),
                    );
                }
            }

            let was_absolute = ctx.config().inp_controller_absolute != 0;
            let mut absolute = ctx.config().inp_controller_absolute;
            self.do_line_radio_menu(
                ui,
                &mut view,
                &localize("Ingame controller mode"),
                &st.joystick_ingame_mode_ids,
                &[
                    crate::localization::localize_ctx("Relative", "Ingame controller mode"),
                    crate::localization::localize_ctx("Absolute", "Ingame controller mode"),
                ],
                &[0, 1],
                &mut absolute,
            );
            ctx.client.config_mut().inp_controller_absolute = absolute;

            if !was_absolute {
                // Use old value because this was used to allocate the available height
                view = view.h_split_top(BUTTON_SPACING).1;
                let button;
                (button, view) = view.h_split_top(BUTTON_HEIGHT);
                let mut v = ctx.config().inp_controller_sens;
                if ui.do_scrollbar_option(
                    UiId::of(&ctx.config().inp_controller_sens),
                    &mut v,
                    &button,
                    &localize("Ingame controller sens."),
                    1,
                    500,
                    &LOGARITHMIC_SCROLLBAR_SCALE,
                    SCROLLBAR_OPTION_NOCLAMPVALUE,
                    "",
                ) {
                    ctx.client.config_mut().inp_controller_sens = v;
                }
            }

            view = view.h_split_top(BUTTON_SPACING).1;
            let button;
            (button, view) = view.h_split_top(BUTTON_HEIGHT);
            let mut v = ctx.config().ui_controller_sens;
            if ui.do_scrollbar_option(
                UiId::of(&ctx.config().ui_controller_sens),
                &mut v,
                &button,
                &localize("UI controller sens."),
                1,
                500,
                &LOGARITHMIC_SCROLLBAR_SCALE,
                SCROLLBAR_OPTION_NOCLAMPVALUE,
                "",
            ) {
                ctx.client.config_mut().ui_controller_sens = v;
            }

            view = view.h_split_top(BUTTON_SPACING).1;
            let button;
            (button, view) = view.h_split_top(BUTTON_HEIGHT);
            let mut v = ctx.config().inp_controller_tolerance;
            if ui.do_scrollbar_option(
                UiId::of(&ctx.config().inp_controller_tolerance),
                &mut v,
                &button,
                &localize("Controller jitter tolerance"),
                0,
                50,
                &renet_ui::LINEAR_SCROLLBAR_SCALE,
                0,
                "",
            ) {
                ctx.client.config_mut().inp_controller_tolerance = v;
            }

            view = view.h_split_top(BUTTON_SPACING).1;
            if st.settings_scroll_region.add_rect(&view, false) {
                view.draw(
                    ui.gfx,
                    ColorRgba::new(0.0, 0.0, 0.0, 0.1),
                    Corners::ALL,
                    5.0,
                );
                self.render_joystick_axis_picker(ui, ctx, st, view);
            }
        } else {
            let view = view.h_split_top(view.h - BUTTON_HEIGHT).1;
            let (button, _) = view.h_split_top(BUTTON_HEIGHT);
            ui.do_label(
                &button,
                &localize("No controller found. Plug in a controller."),
                FONT_SIZE,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
        }
    }

    /// `RenderJoystickAxisPicker`.
    fn render_joystick_axis_picker(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        st: &mut ControlsState,
        view: UiRect,
    ) {
        let axis_width = 0.2 * view.w;
        let status_width = 0.4 * view.w;
        let aim_bind_width = 90.0;
        let spacing_v = (view.w - axis_width - status_width - aim_bind_width) / 2.0;

        let mut view = view.h_split_top(BUTTON_SPACING).1;
        let row;
        (row, view) = view.h_split_top(BUTTON_HEIGHT);
        let (axis, row) = row.v_split_left(axis_width);
        let row = row.v_split_left(spacing_v).1;
        let (status, row) = row.v_split_left(status_width);
        let row = row.v_split_left(spacing_v).1;
        let (aim_bind, _) = row.v_split_left(aim_bind_width);

        let props = LabelProperties::default();
        ui.do_label(&axis, &localize("Axis"), FONT_SIZE, TEXTALIGN_MC, &props);
        ui.do_label(
            &status,
            &localize("Status"),
            FONT_SIZE,
            TEXTALIGN_MC,
            &props,
        );
        ui.do_label(
            &aim_bind,
            &localize("Aim bind"),
            FONT_SIZE,
            TEXTALIGN_MC,
            &props,
        );

        let num_axes = ctx.client.input.active_joystick().map_or(0, |j| j.num_axes);
        for i in 0..num_axes.min(NUM_JOYSTICK_AXES) {
            view = view.h_split_top(BUTTON_SPACING).1;
            let row;
            (row, view) = view.h_split_top(BUTTON_HEIGHT);
            if !st.settings_scroll_region.add_rect(&row, false) {
                continue;
            }
            row.draw(
                ui.gfx,
                ColorRgba::new(0.0, 0.0, 0.0, 0.1),
                Corners::ALL,
                5.0,
            );
            let (axis, row) = row.v_split_left(axis_width);
            let row = row.v_split_left(spacing_v).1;
            let (status, row) = row.v_split_left(status_width);
            let row = row.v_split_left(spacing_v).1;
            let (aim_bind, _) = row.v_split_left(aim_bind_width);

            let cfg = ctx.config();
            let active = cfg.inp_controller_x == i || cfg.inp_controller_y == i;

            // Axis label
            let label = format!("{}", i + 1);
            let label_props = if active {
                LabelProperties::default()
            } else {
                super::render::colored(ColorRgba::new(0.7, 0.7, 0.7, 1.0))
            };
            ui.do_label(&axis, &label, FONT_SIZE, TEXTALIGN_MC, &label_props);

            // Axis status
            let status = status.h_margin(7.0);
            let value = ctx.client.input.active_joystick_axis_value(i);
            let tolerance = ctx.config().inp_controller_tolerance as f32 / 50.0;
            render_joystick_bar(ui, &status, (value + 1.0) / 2.0, tolerance, active);

            // Bind to X/Y
            let (aim_bind_x, aim_bind_y) = aim_bind.v_split_mid(0.0);
            let x_checked = ctx.config().inp_controller_x == i;
            if self.do_button_checkbox(
                ui,
                st.joystick_axis_checkbox_ids[i as usize][0],
                "X",
                x_checked,
                &aim_bind_x,
            ) != 0
            {
                let cfg = ctx.client.config_mut();
                if cfg.inp_controller_y == i {
                    cfg.inp_controller_y = cfg.inp_controller_x;
                }
                cfg.inp_controller_x = i;
            }
            let y_checked = ctx.config().inp_controller_y == i;
            if self.do_button_checkbox(
                ui,
                st.joystick_axis_checkbox_ids[i as usize][1],
                "Y",
                y_checked,
                &aim_bind_y,
            ) != 0
            {
                let cfg = ctx.client.config_mut();
                if cfg.inp_controller_x == i {
                    cfg.inp_controller_x = cfg.inp_controller_y;
                }
                cfg.inp_controller_y = i;
            }
        }
    }

    /// `ResetSettingsControls`.
    pub(super) fn reset_settings_controls(&mut self, ctx: &mut Ctx<'_>) {
        let shared = ctx.comps.binds().shared.clone();
        shared.borrow_mut().set_defaults(&mut ctx.client.console);

        let config = ctx.client.config_mut();
        config.inp_mousesens = 200;
        config.ui_mousesens = 200;

        config.inp_controller_enable = 0;
        config.inp_controller_guid.clear();
        config.inp_controller_absolute = 0;
        config.inp_controller_sens = 100;
        config.inp_controller_x = 0;
        config.inp_controller_y = 1;
        config.inp_controller_tolerance = 5;
        config.ui_controller_sens = 100;
    }
}

/// `RenderJoystickBar`.
fn render_joystick_bar(
    ui: &mut UiCtx<'_>,
    rect: &UiRect,
    current: f32,
    tolerance: f32,
    active: bool,
) {
    let (mut handle, _) = rect.v_split_left(rect.h); // Slider size
    handle.x += (rect.w - handle.w) * current;

    rect.draw(
        ui.gfx,
        ColorRgba::new(1.0, 1.0, 1.0, if active { 0.25 } else { 0.125 }),
        Corners::ALL,
        rect.h / 2.0,
    );

    let mut tolerance_area = *rect;
    tolerance_area.w *= tolerance;
    tolerance_area.x += (rect.w - tolerance_area.w) / 2.0;
    let tolerance_color = if active {
        ColorRgba::new(0.8, 0.35, 0.35, 1.0)
    } else {
        ColorRgba::new(0.7, 0.5, 0.5, 1.0)
    };
    tolerance_area.draw(
        ui.gfx,
        tolerance_color,
        Corners::ALL,
        tolerance_area.h / 2.0,
    );

    let slider_color = if active {
        ColorRgba::new(0.95, 0.95, 0.95, 1.0)
    } else {
        ColorRgba::new(0.8, 0.8, 0.8, 1.0)
    };
    handle.draw(ui.gfx, slider_color, Corners::ALL, handle.h / 2.0);
}
