//! `Bind wheel` subtab inside `Extented` settings (`Binds`, `Behavior`, `Appearance & Animations`, and live interactive preview).

use std::cell::RefCell;
use std::rc::Rc;

use renet_game::vmath::Vec2;
use renet_graphics::{ColorRgba, Corners};
use renet_text::{DEFAULT_TEXT_COLOR, FontPreset, TEXTALIGN_MC, TEXTALIGN_ML};
use renet_ui::{
    BUTTONFLAG_ALL, BUTTONFLAG_LEFT, ButtonContainer, HOTKEY_ESCAPE, LabelProperties, LineInput,
    POPUP_MARGIN, PopupMenu, PopupMenuProperties, PopupResult, ScrollRegion, ScrollRegionParams,
    UiCtx, UiId, UiRect,
};

use super::widgets::{
    COLUMN_GAP, ExtColorPickerState, ExtDropDownState, ExtSliderState, ExtToggleSelectorState,
    ROW_GAP, ROW_HEIGHT, SectionBoxHelp, SectionBoxOptions, ToggleSelectorLayout,
    begin_section_box, ext_checkbox, ext_color_picker, ext_dropdown, ext_slider,
    ext_toggle_selector, next_row,
};
use super::{ExtentedUiHost, ExtentedUiState};
use crate::commands::{
    CMD_BINDWHEEL_ACCENT_ALPHA, CMD_BINDWHEEL_ACCENT_COLOR, CMD_BINDWHEEL_ANIM_MODE,
    CMD_BINDWHEEL_ANIM_MS, CMD_BINDWHEEL_BG_ALPHA, CMD_BINDWHEEL_BG_COLOR,
    CMD_BINDWHEEL_BORDER_ALPHA, CMD_BINDWHEEL_BORDER_COLOR, CMD_BINDWHEEL_COLOR_FX,
    CMD_BINDWHEEL_COLOR_FX_SPEED, CMD_BINDWHEEL_COLOR_PRESET, CMD_BINDWHEEL_DIVIDERS,
    CMD_BINDWHEEL_FONT_SIZE, CMD_BINDWHEEL_HOVER_ANIM_MS, CMD_BINDWHEEL_HOVER_SCALE,
    CMD_BINDWHEEL_INNER_RADIUS, CMD_BINDWHEEL_MODE, CMD_BINDWHEEL_OUTER_RADIUS,
    CMD_BINDWHEEL_RESET_MOUSE, CMD_BINDWHEEL_SECTOR_GAP, CMD_BINDWHEEL_SHOW_COMMAND,
    CMD_BINDWHEEL_SMOOTH_HIGHLIGHT,
};
use crate::config::{
    BindWheelEntry, DEFAULT_BINDWHEEL_ACCENT_COLOR, DEFAULT_BINDWHEEL_BG_COLOR,
    DEFAULT_BINDWHEEL_BORDER_COLOR, ExtentedConfig, MAX_BINDWHEEL_BINDS,
};
use crate::features::{
    BINDWHEEL_ICONS, BindWheelAnimator, hovered_sector_index, render_bind_wheel_visual,
    unpack_hsla_color,
};

struct BindWheelIconPickerState {
    search_input: LineInput,
    scroll: ScrollRegion,
    item_ids: Vec<UiId>,
    picked: Option<&'static str>,
}

impl Default for BindWheelIconPickerState {
    fn default() -> Self {
        let search_input = LineInput::with_size(64);
        search_input.set_empty_text(Some("Search icons..."));
        Self {
            search_input,
            scroll: ScrollRegion::new(),
            item_ids: (0..BINDWHEEL_ICONS.len())
                .map(|_| UiId::new_unique())
                .collect(),
            picked: None,
        }
    }
}

impl PopupMenu for BindWheelIconPickerState {
    fn render(&mut self, ui: &mut UiCtx<'_>, view: UiRect, active: bool) -> PopupResult {
        if active && ui.ui.consume_hotkey(HOTKEY_ESCAPE) {
            return PopupResult::CloseCurrent;
        }

        let (search_rect, rest) = view.h_split_top(ROW_HEIGHT);
        let mut list_rect = rest.h_split_top(4.0).1;
        ui.do_edit_box(&self.search_input, &search_rect, 11.5, Corners::ALL, &[]);

        let query = self.search_input.string().trim().to_ascii_lowercase();
        let filtered: Vec<(usize, &crate::features::BindWheelIcon)> = BINDWHEEL_ICONS
            .iter()
            .enumerate()
            .filter(|(_, icon)| query.is_empty() || icon.name.contains(query.as_str()))
            .collect();

        let params = ScrollRegionParams {
            scrollbar_thickness: 10.0,
            scrollbar_margin: POPUP_MARGIN,
            scrollbar_no_outer_margin: true,
            scroll_unit: 48.0,
            ..ScrollRegionParams::default()
        };
        self.scroll.begin(ui, &mut list_rect, Some(&params));

        let col_gap = 4.0;
        let row_h = 22.0;
        let row_gap = 2.0;
        let mut picked_icon = None;

        for pair in filtered.chunks(2) {
            let (row_rect, rest) = list_rect.h_split_top(row_h);
            list_rect = rest.h_split_top(row_gap).1;
            if !self.scroll.add_rect(&row_rect, false) {
                continue;
            }
            let cell_w = ((row_rect.w - col_gap) * 0.5).max(40.0);
            let (left_cell, right_rem) = row_rect.v_split_left(cell_w);
            let right_cell = right_rem.v_split_left(col_gap).1;
            let cells = [left_cell, right_cell];

            for (col_idx, &(icon_idx, icon)) in pair.iter().enumerate() {
                let cell = cells[col_idx];
                let id = self.item_ids[icon_idx];
                let hovered = active && ui.ui.hot_item() == Some(id);
                let bg = if hovered {
                    ColorRgba::new(1.0, 1.0, 1.0, 0.22)
                } else {
                    ColorRgba::new(1.0, 1.0, 1.0, 0.08)
                };
                cell.draw(ui.gfx, bg, Corners::ALL, 3.0);

                let (icon_box, text_box) = cell.v_split_left(row_h);
                ui.text.set_font_preset(FontPreset::IconFont);
                ui.do_label(
                    &icon_box,
                    icon.glyph,
                    12.5,
                    TEXTALIGN_MC,
                    &LabelProperties::default(),
                );
                ui.text.set_font_preset(FontPreset::DefaultFont);

                let label_text = format!(":{}:", icon.name);
                ui.do_label(
                    &text_box,
                    &label_text,
                    11.5,
                    TEXTALIGN_ML,
                    &LabelProperties {
                        max_width: (text_box.w - 3.0).max(10.0),
                        stop_at_end: true,
                        ..LabelProperties::default()
                    },
                );

                if active && ui.do_button_logic(id, 0, &cell, BUTTONFLAG_LEFT) != 0 {
                    picked_icon = Some(icon.name);
                }
            }
        }

        self.scroll.end(ui);

        if let Some(name) = picked_icon {
            self.picked = Some(name);
            PopupResult::CloseCurrent
        } else {
            PopupResult::KeepOpen
        }
    }
}

/// Persistent UI state for the `Bind wheel` settings tab.
pub(super) struct BindWheelUiState {
    pub selected_index: Option<usize>,
    pub name_input: LineInput,
    pub cmd_input: LineInput,
    pub icon_picker_btn: ButtonContainer,
    pub icon_picker_popup_id: UiId,
    icon_picker: Rc<RefCell<BindWheelIconPickerState>>,
    pub custom_color_id: UiId,
    pub custom_color_enabled: i32,
    pub custom_color_value: u32,
    pub custom_color_reset_id: UiId,
    pub custom_color_picker_id: UiId,
    pub hide_command_id: UiId,
    pub hide_command: i32,
    pub binds_help_button: ButtonContainer,
    pub add_btn: ButtonContainer,
    pub update_btn: ButtonContainer,
    pub dup_btn: ButtonContainer,
    pub up_btn: ButtonContainer,
    pub down_btn: ButtonContainer,
    pub remove_btn: ButtonContainer,
    pub clear_btn: ButtonContainer,
    pub preview_wheel_id: UiId,
    pub preview_anim: BindWheelAnimator,
    pub preview_time_s: f32,

    pub mode_toggle: ExtToggleSelectorState,
    pub reset_mouse_id: UiId,
    pub show_command_id: UiId,

    pub anim_help_button: ButtonContainer,
    pub color_preset_dropdown: ExtDropDownState,
    pub color_fx_dropdown: ExtDropDownState,
    pub color_fx_speed: ExtSliderState,
    pub anim_mode_dropdown: ExtDropDownState,
    pub anim_ms: ExtSliderState,
    pub hover_scale_id: UiId,
    pub hover_anim_ms: ExtSliderState,
    pub smooth_highlight_id: UiId,
    pub outer_radius: ExtSliderState,
    pub inner_radius: ExtSliderState,
    pub sector_gap: ExtSliderState,
    pub dividers_id: UiId,
    pub font_size: ExtSliderState,
    pub bg_color: ExtColorPickerState,
    pub bg_alpha: ExtSliderState,
    pub accent_color: ExtColorPickerState,
    pub accent_alpha: ExtSliderState,
    pub border_color: ExtColorPickerState,
    pub border_alpha: ExtSliderState,
}

impl Default for BindWheelUiState {
    fn default() -> Self {
        let name_input = LineInput::with_size(128);
        name_input.set_empty_text(Some("Name"));
        let cmd_input = LineInput::with_size(512);
        cmd_input.set_empty_text(Some("Command"));
        Self {
            selected_index: None,
            name_input,
            cmd_input,
            icon_picker_btn: ButtonContainer::new(),
            icon_picker_popup_id: UiId::new_unique(),
            icon_picker: Rc::new(RefCell::new(BindWheelIconPickerState::default())),
            custom_color_id: UiId::new_unique(),
            custom_color_enabled: 0,
            custom_color_value: DEFAULT_BINDWHEEL_ACCENT_COLOR,
            custom_color_reset_id: UiId::new_unique(),
            custom_color_picker_id: UiId::new_unique(),
            hide_command_id: UiId::new_unique(),
            hide_command: 0,
            binds_help_button: ButtonContainer::new(),
            add_btn: ButtonContainer::new(),
            update_btn: ButtonContainer::new(),
            dup_btn: ButtonContainer::new(),
            up_btn: ButtonContainer::new(),
            down_btn: ButtonContainer::new(),
            remove_btn: ButtonContainer::new(),
            clear_btn: ButtonContainer::new(),
            preview_wheel_id: UiId::new_unique(),
            preview_anim: BindWheelAnimator::default(),
            preview_time_s: 0.0,

            mode_toggle: ExtToggleSelectorState::default(),
            reset_mouse_id: UiId::new_unique(),
            show_command_id: UiId::new_unique(),

            anim_help_button: ButtonContainer::new(),
            color_preset_dropdown: ExtDropDownState::default(),
            color_fx_dropdown: ExtDropDownState::default(),
            color_fx_speed: ExtSliderState::default(),
            anim_mode_dropdown: ExtDropDownState::default(),
            anim_ms: ExtSliderState::default(),
            hover_scale_id: UiId::new_unique(),
            hover_anim_ms: ExtSliderState::default(),
            smooth_highlight_id: UiId::new_unique(),
            outer_radius: ExtSliderState::default(),
            inner_radius: ExtSliderState::default(),
            sector_gap: ExtSliderState::default(),
            dividers_id: UiId::new_unique(),
            font_size: ExtSliderState::default(),
            bg_color: ExtColorPickerState::default(),
            bg_alpha: ExtSliderState::default(),
            accent_color: ExtColorPickerState::default(),
            accent_alpha: ExtSliderState::default(),
            border_color: ExtColorPickerState::default(),
            border_alpha: ExtSliderState::default(),
        }
    }
}

impl BindWheelUiState {
    fn load_from_entry(&mut self, idx: usize, entry: &BindWheelEntry) {
        self.selected_index = Some(idx);
        self.name_input.set(&entry.name);
        self.cmd_input.set(&entry.command);
        if let Some(c) = entry.color {
            self.custom_color_enabled = 1;
            self.custom_color_value = c;
        } else {
            self.custom_color_enabled = 0;
            self.custom_color_value = DEFAULT_BINDWHEEL_ACCENT_COLOR;
        }
        self.hide_command = i32::from(entry.hide_command);
    }

    fn clear_selection(&mut self) {
        self.selected_index = None;
        self.name_input.clear();
        self.cmd_input.clear();
        self.custom_color_enabled = 0;
        self.custom_color_value = DEFAULT_BINDWHEEL_ACCENT_COLOR;
        self.hide_command = 0;
    }

    fn build_entry(&self) -> BindWheelEntry {
        let raw_name = self.name_input.string().trim().to_owned();
        let command = self.cmd_input.string().trim().to_owned();
        let name = if raw_name.is_empty() && !command.is_empty() {
            "*".to_owned()
        } else {
            raw_name
        };
        let color = (self.custom_color_enabled != 0).then_some(self.custom_color_value);
        BindWheelEntry {
            name,
            command,
            color,
            hide_command: self.hide_command != 0,
        }
    }
}

pub(super) fn render_bind_wheel_tab(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    content: UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    if let Some(sel) = state.bind_wheel.selected_index
        && sel >= cfg.bindwheel_binds.len()
    {
        state.bind_wheel.clear_selection();
    }

    let left_w = ((content.w - COLUMN_GAP) * 0.49).max(200.0);
    let (mut left, mut right) = content.v_split_left(left_w);
    right = right.v_split_left(COLUMN_GAP).1;

    let mut changed = false;
    changed |= render_bind_editor_box(ui, scroll, &mut left, &mut state.bind_wheel, cfg, host);
    changed |= render_behavior_box(ui, scroll, &mut left, &mut state.bind_wheel, cfg, host);
    changed |= render_appearance_box(ui, scroll, &mut left, &mut state.bind_wheel, cfg, host);
    changed |= render_preview_column(ui, scroll, &mut right, &mut state.bind_wheel, cfg, host);
    changed
}

fn action_button(
    ui: &mut UiCtx<'_>,
    btn: &ButtonContainer,
    rect: &UiRect,
    label: &str,
    enabled: bool,
    tint: Option<ColorRgba>,
) -> bool {
    let base = tint.unwrap_or(ColorRgba::new(1.0, 1.0, 1.0, 0.25));
    let mul = if enabled {
        ui.ui.button_color_mul(btn.id())
    } else {
        0.35
    };
    rect.draw(
        ui.gfx,
        ColorRgba::new(base.r, base.g, base.b, base.a * mul),
        Corners::ALL,
        4.0,
    );
    let old_color = ui.text.text_color();
    if !enabled {
        ui.text.set_text_color(ColorRgba::new(0.65, 0.65, 0.65, 0.65));
    }
    ui.do_label(rect, label, 12.0, TEXTALIGN_MC, &LabelProperties::default());
    ui.text.set_text_color(old_color);
    enabled && ui.do_button_logic(btn.id(), 0, rect, BUTTONFLAG_LEFT) != 0
}

fn render_bind_editor_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    st: &mut BindWheelUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let custom_col_on = st.custom_color_enabled != 0;
    let rows = 6 + usize::from(custom_col_on);
    let binds_help = host.localize(
        "Manage bind wheel sectors. Keys to open or toggle the bind wheel are configured in Settings -> Controls -> ReNet Extented (LMB executes the hovered bind).",
    );
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Binds"),
        rows,
        SectionBoxOptions {
            help: Some(SectionBoxHelp {
                button: &st.binds_help_button,
                text: &binds_help,
            }),
            ..SectionBoxOptions::default()
        },
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;

    let name_row = next_row(&mut area);
    let (name_lbl, name_area) = name_row.v_split_left(120.0);
    let (name_edit_gap, add_icon_rect) = name_area.v_split_right(ROW_HEIGHT);
    let name_edit = name_edit_gap.v_split_right(4.0).0;
    ui.do_label(
        &name_lbl,
        &host.localize("Name"),
        13.0,
        TEXTALIGN_ML,
        &LabelProperties::default(),
    );
    st.name_input.set_empty_text(Some(&host.localize("Name")));
    ui.do_edit_box(&st.name_input, &name_edit, 13.0, Corners::ALL, &[]);
    if action_button(ui, &st.icon_picker_btn, &add_icon_rect, "+", true, None) {
        let mut picker = st.icon_picker.borrow_mut();
        picker.picked = None;
        picker
            .search_input
            .set_empty_text(Some(&host.localize("Search icons...")));
        drop(picker);
        ui.do_popup_menu(
            st.icon_picker_popup_id,
            add_icon_rect.x,
            add_icon_rect.y + add_icon_rect.h + 2.0,
            310.0,
            244.0,
            st.icon_picker.clone(),
            PopupMenuProperties::default(),
        );
    }
    ui.do_tooltip(
        st.icon_picker_btn.id(),
        &add_icon_rect,
        &host.localize("Insert icon (:name:)"),
        -1.0,
    );

    if let Some(icon_name) = st.icon_picker.borrow_mut().picked.take() {
        let token = format!(":{icon_name}:");
        let cur = st.name_input.cursor_offset();
        st.name_input.insert(&token, cur);
        st.name_input.set_cursor_offset(cur + token.len());
    }

    let cmd_row = next_row(&mut area);
    let (cmd_lbl, cmd_edit) = cmd_row.v_split_left(120.0);
    ui.do_label(
        &cmd_lbl,
        &host.localize("Command"),
        13.0,
        TEXTALIGN_ML,
        &LabelProperties::default(),
    );
    st.cmd_input
        .set_empty_text(Some(&host.localize("Command")));
    ui.do_edit_box(&st.cmd_input, &cmd_edit, 13.0, Corners::ALL, &[]);

    let mut hide_cmd_row = next_row(&mut area);
    if host.checkbox(
        ui,
        st.hide_command_id,
        &host.localize("Hide command"),
        &mut st.hide_command,
        &mut hide_cmd_row,
        ROW_HEIGHT,
    ) && let Some(sel) = st.selected_index
        && let Some(entry) = cfg.bindwheel_binds.get_mut(sel)
    {
        entry.hide_command = st.hide_command != 0;
        changed = true;
    }

    let mut color_toggle_row = next_row(&mut area);
    if host.checkbox(
        ui,
        st.custom_color_id,
        &host.localize("Custom sector color"),
        &mut st.custom_color_enabled,
        &mut color_toggle_row,
        ROW_HEIGHT,
    ) && let Some(sel) = st.selected_index
        && let Some(entry) = cfg.bindwheel_binds.get_mut(sel)
    {
        entry.color = (st.custom_color_enabled != 0).then_some(st.custom_color_value);
        changed = true;
    }

    if st.custom_color_enabled != 0 {
        let color_row = next_row(&mut area);
        let prev = st.custom_color_value;
        host.color_picker_line(
            ui,
            st.custom_color_reset_id,
            st.custom_color_picker_id,
            &color_row,
            &host.localize("Sector color"),
            &mut st.custom_color_value,
            unpack_hsla_color(DEFAULT_BINDWHEEL_ACCENT_COLOR, 1.0),
            false,
        );
        if st.custom_color_value != prev
            && let Some(sel) = st.selected_index
            && let Some(entry) = cfg.bindwheel_binds.get_mut(sel)
        {
            entry.color = Some(st.custom_color_value);
            changed = true;
        }
    }

    let has_sel = st
        .selected_index
        .is_some_and(|i| i < cfg.bindwheel_binds.len());
    let has_input = !st.name_input.string().trim().is_empty()
        || !st.cmd_input.string().trim().is_empty();
    let can_add = has_input && cfg.bindwheel_binds.len() < MAX_BINDWHEEL_BINDS;

    let act1 = next_row(&mut area);
    let gap = 4.0;
    let btn3_w = ((act1.w - gap * 2.0) / 3.0).max(20.0);
    let (b_add, rem1) = act1.v_split_left(btn3_w);
    let (b_upd, b_dup) = rem1.v_split_left(gap).1.v_split_left(btn3_w);
    let b_dup = b_dup.v_split_left(gap).1;

    if action_button(
        ui,
        &st.add_btn,
        &b_add,
        &host.localize("Add Bind"),
        can_add,
        Some(ColorRgba::new(0.25, 0.72, 0.42, 0.42)),
    ) {
        let entry = st.build_entry();
        cfg.bindwheel_binds.push(entry);
        let idx = cfg.bindwheel_binds.len() - 1;
        let saved = cfg.bindwheel_binds[idx].clone();
        st.load_from_entry(idx, &saved);
        changed = true;
    }
    if action_button(
        ui,
        &st.update_btn,
        &b_upd,
        &host.localize("Update selected"),
        has_sel && has_input,
        None,
    ) && let Some(sel) = st.selected_index
    {
        cfg.bindwheel_binds[sel] = st.build_entry();
        changed = true;
    }
    if action_button(
        ui,
        &st.dup_btn,
        &b_dup,
        &host.localize("Duplicate"),
        has_sel && cfg.bindwheel_binds.len() < MAX_BINDWHEEL_BINDS,
        None,
    ) && let Some(sel) = st.selected_index
    {
        let copy = cfg.bindwheel_binds[sel].clone();
        let insert_at = sel + 1;
        cfg.bindwheel_binds.insert(insert_at, copy);
        let saved = cfg.bindwheel_binds[insert_at].clone();
        st.load_from_entry(insert_at, &saved);
        changed = true;
    }

    let act2 = next_row(&mut area);
    let btn4_w = ((act2.w - gap * 3.0) / 4.0).max(20.0);
    let (b_up, rem2) = act2.v_split_left(btn4_w);
    let (b_down, rem2) = rem2.v_split_left(gap).1.v_split_left(btn4_w);
    let (b_del, b_clr) = rem2.v_split_left(gap).1.v_split_left(btn4_w);
    let b_clr = b_clr.v_split_left(gap).1;

    let count = cfg.bindwheel_binds.len();
    if action_button(
        ui,
        &st.up_btn,
        &b_up,
        &host.localize("Move prev"),
        has_sel && count > 1,
        None,
    ) && let Some(sel) = st.selected_index
    {
        let prev = if sel == 0 { count - 1 } else { sel - 1 };
        cfg.bindwheel_binds.swap(sel, prev);
        st.selected_index = Some(prev);
        changed = true;
    }
    if action_button(
        ui,
        &st.down_btn,
        &b_down,
        &host.localize("Move next"),
        has_sel && count > 1,
        None,
    ) && let Some(sel) = st.selected_index
    {
        let next = (sel + 1) % count;
        cfg.bindwheel_binds.swap(sel, next);
        st.selected_index = Some(next);
        changed = true;
    }
    if action_button(
        ui,
        &st.remove_btn,
        &b_del,
        &host.localize("Remove Bind"),
        has_sel,
        Some(ColorRgba::new(0.85, 0.28, 0.28, 0.42)),
    ) && let Some(sel) = st.selected_index
    {
        cfg.bindwheel_binds.remove(sel);
        st.clear_selection();
        changed = true;
    }
    if action_button(
        ui,
        &st.clear_btn,
        &b_clr,
        &host.localize("Clear"),
        !cfg.bindwheel_binds.is_empty(),
        Some(ColorRgba::new(0.75, 0.22, 0.22, 0.35)),
    ) {
        cfg.bindwheel_binds.clear();
        st.clear_selection();
        changed = true;
    }

    changed
}

fn render_behavior_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    st: &mut BindWheelUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Behavior"),
        3,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let hold_lbl = host.localize("Hold");
    let toggle_lbl = host.localize("Toggle");
    let mode_lbl = host.localize("Activation mode");
    let r1 = next_row(&mut area);
    changed |= ext_toggle_selector(
        ui,
        host,
        &mut st.mode_toggle,
        &r1,
        &mode_lbl,
        &mut cfg.bindwheel_mode,
        [&hold_lbl, &toggle_lbl],
        ToggleSelectorLayout::Horizontal,
        &CMD_BINDWHEEL_MODE,
    );

    let r2 = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        st.reset_mouse_id,
        &host.localize("Reset position of mouse when opening bindwheel"),
        &mut cfg.bindwheel_reset_mouse,
        &r2,
        ROW_HEIGHT,
        &CMD_BINDWHEEL_RESET_MOUSE,
    );

    let r3 = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        st.show_command_id,
        &host.localize("Show command in center"),
        &mut cfg.bindwheel_show_command,
        &r3,
        ROW_HEIGHT,
        &CMD_BINDWHEEL_SHOW_COMMAND,
    );

    changed
}

fn render_appearance_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    st: &mut BindWheelUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let hover_on = cfg.bindwheel_hover_scale != 0;
    let fx_on = cfg.bindwheel_color_fx != 0;
    let rows = 17 + usize::from(hover_on) + usize::from(fx_on);
    let help = host.localize(
        "Customize bind wheel opening animations, sector layout, automatic palettes, dynamic color effects, and colors.",
    );
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Appearance & Animations"),
        rows,
        SectionBoxOptions {
            help: Some(SectionBoxHelp {
                button: &st.anim_help_button,
                text: &help,
            }),
            ..SectionBoxOptions::default()
        },
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;

    let preset_labels = [
        host.localize("Off"),
        host.localize("Rainbow"),
        host.localize("Pastel"),
        host.localize("Ocean"),
        host.localize("Sunset"),
        host.localize("Neon"),
    ];
    let preset_refs: Vec<&str> = preset_labels.iter().map(String::as_str).collect();
    let r_preset = next_row(&mut area);
    let cur_preset = cfg.bindwheel_color_preset.clamp(0, 5);
    let next_preset = ext_dropdown(
        ui,
        host,
        &mut st.color_preset_dropdown,
        &r_preset,
        &host.localize("Color palette"),
        cur_preset,
        &preset_refs,
        &CMD_BINDWHEEL_COLOR_PRESET,
    );
    if next_preset != cur_preset {
        cfg.bindwheel_color_preset = next_preset.clamp(0, 5);
        changed = true;
    }

    let fx_labels = [
        host.localize("Off"),
        host.localize("Shifting rainbow"),
        host.localize("Wave"),
        host.localize("Pulse"),
    ];
    let fx_refs: Vec<&str> = fx_labels.iter().map(String::as_str).collect();
    let r_fx = next_row(&mut area);
    let cur_fx = cfg.bindwheel_color_fx.clamp(0, 3);
    let next_fx = ext_dropdown(
        ui,
        host,
        &mut st.color_fx_dropdown,
        &r_fx,
        &host.localize("Color effect"),
        cur_fx,
        &fx_refs,
        &CMD_BINDWHEEL_COLOR_FX,
    );
    if next_fx != cur_fx {
        cfg.bindwheel_color_fx = next_fx.clamp(0, 3);
        changed = true;
    }

    if fx_on {
        let r_fxs = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &st.color_fx_speed,
            &mut cfg.bindwheel_color_fx_speed,
            &r_fxs,
            &host.localize("Color effect speed"),
            10,
            300,
            0,
            "%",
            &CMD_BINDWHEEL_COLOR_FX_SPEED,
        );
    }

    let anim_labels = [
        host.localize("Standard"),
        host.localize("One by one"),
        host.localize("Expand"),
        host.localize("Elastic"),
    ];
    let anim_refs: Vec<&str> = anim_labels.iter().map(String::as_str).collect();
    let r_anim = next_row(&mut area);
    let cur_anim = cfg.bindwheel_anim_mode.clamp(0, 3);
    let next_anim = ext_dropdown(
        ui,
        host,
        &mut st.anim_mode_dropdown,
        &r_anim,
        &host.localize("Animation"),
        cur_anim,
        &anim_refs,
        &CMD_BINDWHEEL_ANIM_MODE,
    );
    if next_anim != cur_anim {
        cfg.bindwheel_anim_mode = next_anim.clamp(0, 3);
        changed = true;
    }

    let r_anim_ms = next_row(&mut area);
    let anim_suffix = if cfg.bindwheel_anim_ms > 0 {
        " ms"
    } else {
        " ms (off)"
    };
    changed |= ext_slider(
        ui,
        host,
        &st.anim_ms,
        &mut cfg.bindwheel_anim_ms,
        &r_anim_ms,
        &host.localize("Animation speed"),
        0,
        1000,
        0,
        anim_suffix,
        &CMD_BINDWHEEL_ANIM_MS,
    );

    let r_hover = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        st.hover_scale_id,
        &host.localize("Enlarge on hover"),
        &mut cfg.bindwheel_hover_scale,
        &r_hover,
        ROW_HEIGHT,
        &CMD_BINDWHEEL_HOVER_SCALE,
    );

    if hover_on {
        let r_hms = next_row(&mut area);
        let h_suffix = if cfg.bindwheel_hover_anim_ms > 0 {
            " ms"
        } else {
            " ms (off)"
        };
        changed |= ext_slider(
            ui,
            host,
            &st.hover_anim_ms,
            &mut cfg.bindwheel_hover_anim_ms,
            &r_hms,
            &host.localize("Hover animation speed"),
            0,
            1000,
            0,
            h_suffix,
            &CMD_BINDWHEEL_HOVER_ANIM_MS,
        );
    }

    let r_smooth = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        st.smooth_highlight_id,
        &host.localize("Smooth sector highlight"),
        &mut cfg.bindwheel_smooth_highlight,
        &r_smooth,
        ROW_HEIGHT,
        &CMD_BINDWHEEL_SMOOTH_HIGHLIGHT,
    );

    let r_outer = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &st.outer_radius,
        &mut cfg.bindwheel_outer_radius,
        &r_outer,
        &host.localize("Outer radius"),
        130,
        280,
        0,
        "",
        &CMD_BINDWHEEL_OUTER_RADIUS,
    );

    let r_inner = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &st.inner_radius,
        &mut cfg.bindwheel_inner_radius,
        &r_inner,
        &host.localize("Inner deadzone"),
        35,
        140,
        0,
        "",
        &CMD_BINDWHEEL_INNER_RADIUS,
    );

    let r_gap = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &st.sector_gap,
        &mut cfg.bindwheel_sector_gap,
        &r_gap,
        &host.localize("Sector gap"),
        0,
        12,
        0,
        "",
        &CMD_BINDWHEEL_SECTOR_GAP,
    );

    let r_div = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        st.dividers_id,
        &host.localize("Sector dividers"),
        &mut cfg.bindwheel_dividers,
        &r_div,
        ROW_HEIGHT,
        &CMD_BINDWHEEL_DIVIDERS,
    );

    let r_font = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &st.font_size,
        &mut cfg.bindwheel_font_size,
        &r_font,
        &host.localize("Font size"),
        8,
        24,
        0,
        "",
        &CMD_BINDWHEEL_FONT_SIZE,
    );

    let r_bg_col = next_row(&mut area);
    let bg_lbl = host.localize("Background color");
    changed |= ext_color_picker(
        ui,
        host,
        &st.bg_color,
        &r_bg_col,
        &bg_lbl,
        &mut cfg.bindwheel_bg_color,
        unpack_hsla_color(DEFAULT_BINDWHEEL_BG_COLOR, 1.0),
        &CMD_BINDWHEEL_BG_COLOR,
    );

    let r_bg_a = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &st.bg_alpha,
        &mut cfg.bindwheel_bg_alpha,
        &r_bg_a,
        &host.localize("Background opacity"),
        0,
        100,
        0,
        "%",
        &CMD_BINDWHEEL_BG_ALPHA,
    );

    let r_acc_col = next_row(&mut area);
    let acc_lbl = host.localize("Accent color");
    changed |= ext_color_picker(
        ui,
        host,
        &st.accent_color,
        &r_acc_col,
        &acc_lbl,
        &mut cfg.bindwheel_accent_color,
        unpack_hsla_color(DEFAULT_BINDWHEEL_ACCENT_COLOR, 1.0),
        &CMD_BINDWHEEL_ACCENT_COLOR,
    );

    let r_acc_a = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &st.accent_alpha,
        &mut cfg.bindwheel_accent_alpha,
        &r_acc_a,
        &host.localize("Accent opacity"),
        0,
        100,
        0,
        "%",
        &CMD_BINDWHEEL_ACCENT_ALPHA,
    );

    let r_brd_col = next_row(&mut area);
    let brd_lbl = host.localize("Border color");
    changed |= ext_color_picker(
        ui,
        host,
        &st.border_color,
        &r_brd_col,
        &brd_lbl,
        &mut cfg.bindwheel_border_color,
        unpack_hsla_color(DEFAULT_BINDWHEEL_BORDER_COLOR, 1.0),
        &CMD_BINDWHEEL_BORDER_COLOR,
    );

    let r_brd_a = next_row(&mut area);
    changed |= ext_slider(
        ui,
        host,
        &st.border_alpha,
        &mut cfg.bindwheel_border_alpha,
        &r_brd_a,
        &host.localize("Border opacity"),
        0,
        100,
        0,
        "%",
        &CMD_BINDWHEEL_BORDER_ALPHA,
    );

    changed
}

fn render_preview_column(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    st: &mut BindWheelUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let preview_rows = 16usize;
    let (area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Preview"),
        preview_rows,
        SectionBoxOptions::default(),
        host,
    );
    if clipped {
        return false;
    }

    let legend_h = 4.0 * ROW_HEIGHT + 3.0 * ROW_GAP;
    let (legend_area, wheel_area) = {
        let split_h = (area.h - legend_h - ROW_GAP).max(150.0);
        let (top, bot) = area.h_split_top(split_h);
        (bot.h_split_top(ROW_GAP).1, top)
    };
    let wheel_size = wheel_area.w.min(wheel_area.h).max(120.0);
    let outer_r = (wheel_size * 0.45).max(56.0);
    let cfg_outer = cfg.bindwheel_outer_radius.clamp(130, 280) as f32;
    let cfg_inner = (cfg.bindwheel_inner_radius.clamp(35, 140) as f32).min(cfg_outer - 35.0);
    let inner_r = outer_r * (cfg_inner / cfg_outer);
    let c = wheel_area.center();
    let center = Vec2::new(c.x, c.y);

    let mouse = ui.ui.mouse_pos();
    let dx = mouse.x - center.x;
    let dy = mouse.y - center.y;
    let hovered = if wheel_area.inside(mouse) {
        hovered_sector_index(
            dx,
            dy,
            inner_r,
            Some(outer_r + 12.0),
            cfg.bindwheel_binds.len(),
        )
    } else {
        None
    };

    let mut changed = false;
    let click = ui.do_button_logic(st.preview_wheel_id, 0, &wheel_area, BUTTONFLAG_ALL);
    if click != 0 {
        let dist = (dx * dx + dy * dy).sqrt();
        if let Some(h_idx) = hovered {
            if click == 1 {
                let entry = cfg.bindwheel_binds[h_idx].clone();
                st.load_from_entry(h_idx, &entry);
            } else if click == 2
                && let Some(sel) = st.selected_index
                && sel < cfg.bindwheel_binds.len()
                && sel != h_idx
            {
                cfg.bindwheel_binds.swap(sel, h_idx);
                st.selected_index = Some(h_idx);
                changed = true;
            } else if click == 3 {
                st.selected_index = Some(h_idx);
            }
        } else if dist <= inner_r && click == 1 {
            st.clear_selection();
        }
    }

    let dt = ui.client.render_frame_time();
    st.preview_time_s = (st.preview_time_s + dt.clamp(0.0, 0.1)) % 3600.0;
    let cursor_delta = wheel_area.inside(mouse).then_some((dx, dy));
    if let Some(frame) = st.preview_anim.step(
        true,
        dt,
        cfg,
        cfg.bindwheel_binds.len(),
        hovered,
        cursor_delta,
    ) {
        let scale = outer_r / cfg_outer;
        let font_size = (cfg.bindwheel_font_size.clamp(8, 24) as f32 * scale).max(8.0);
        let empty_lbl = host.localize("No binds configured");
        let cancel_lbl = host.localize("Cancel");
        let unnamed_lbl = host.localize("Empty");
        render_bind_wheel_visual(
            ui.gfx,
            ui.text,
            cfg,
            &cfg.bindwheel_binds,
            center,
            inner_r,
            outer_r,
            hovered,
            st.selected_index,
            &frame,
            st.preview_time_s,
            font_size,
            &empty_lbl,
            &cancel_lbl,
            &unnamed_lbl,
        );
    }

    let mut leg = legend_area;
    let hints = [
        "The command is ran in console not chat",
        "Use left mouse to select",
        "Use right mouse to swap with selected",
        "Use middle mouse select without copy",
    ];
    ui.text
        .set_text_color(ColorRgba::new(0.84, 0.84, 0.84, 0.9));
    for hint in hints {
        let row = next_row(&mut leg);
        ui.do_label(
            &row,
            &host.localize(hint),
            11.5,
            TEXTALIGN_ML,
            &LabelProperties {
                max_width: row.w,
                ..LabelProperties::default()
            },
        );
    }
    ui.text.set_text_color(DEFAULT_TEXT_COLOR);

    changed
}
