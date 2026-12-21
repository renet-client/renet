//! `CMenusIngameTouchControls` (menus_ingame_touch_controls.cpp): the touch
//! controls editor shown on the "Game" page of the ingame menu while "Edit
//! touch controls" is checked, and the `CMenus::Popup*` callbacks it uses.
//!
//! The button pointers of the original (`m_pOldSelectedButton`, ...) are
//! indices into the touch controls' button list.

use renet_client::Warning;
use renet_engine::parse_json;
use renet_engine::storage::{TYPE_ALL, TYPE_SAVE};
use renet_engine::strutil::utf8_find_nocase;
use renet_graphics::{ColorRgba, Corners};
use renet_text::{
    FontPreset, TEXT_RENDER_FLAG_NO_X_BEARING, TEXT_RENDER_FLAG_NO_Y_BEARING,
    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH, TEXTALIGN_MC, TEXTALIGN_ML,
};
use renet_ui::{
    BUTTONFLAG_LEFT, ButtonContainer, DropDownState, FONTMOD_HEIGHT, LabelProperties, LineInput,
    LineInputNumber, ListBox, ScrollRegion, ScrollRegionParams, UiCtx, UiId, UiRect, font_icon,
};

use super::{Menus, POPUP_NONE, PopupCallback};
use crate::component::Ctx;
use crate::components::touch_controls::{
    self as tc, BUTTON_SIZE_MAXIMUM, BUTTON_SIZE_MINIMUM, BUTTON_SIZE_SCALE, BehaviorKind,
    BindCommand, ButtonRef, ButtonShape, ButtonVisibility, DirectTouchIngameMode,
    DirectTouchSpectateMode, ISSUE_CACHE_POSITION, ISSUE_CACHE_SETTINGS, ISSUE_SAVE_SETTINGS,
    LabelType, MAX_EXTRA_MENU_NUMBER, PREDEFINED_IDS, PopupParam, PopupType, TouchButton,
    TouchControls, UnitRect, visibility,
};
use crate::localization::{localize, localize_ctx};

const MAINMARGIN: f32 = 10.0;
const SUBMARGIN: f32 = 5.0;
const ROWSIZE: f32 = 25.0;
const ROWGAP: f32 = 5.0;
const TITLESIZE: f32 = 20.0;
const FONTSIZE: f32 = 15.0;

/// `BUTTON_EDITOR_WIDTH`.
pub const BUTTON_EDITOR_WIDTH: f32 = 700.0;

/// `EBehaviorType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorType {
    Bind,
    BindToggle,
    Predefined,
}

impl BehaviorType {
    const ALL: [BehaviorType; 3] = [Self::Bind, Self::BindToggle, Self::Predefined];
}

/// `EPredefinedType::EXTRA_MENU`.
const PREDEFINED_EXTRA_MENU: usize = 1;

/// `EMenuType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuType {
    File,
    Buttons,
    Settings,
    Preview,
}

/// `ESortType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortType {
    Label,
    X,
    Y,
    W,
    H,
}

impl SortType {
    const ALL: [SortType; 5] = [Self::Label, Self::X, Self::Y, Self::W, Self::H];
}

/// `EElementType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementType {
    Layout,
    Visibility,
    Behavior,
}

/// `EVisibilityType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisibilityType {
    Exclude,
    Include,
    Ignore,
}

/// `CBehaviorElements`.
pub struct BehaviorElements {
    input_command: LineInput,
    input_label: LineInput,
    cached_commands: BindCommand,
    bind_toggle_add_buttons: ButtonContainer,
    bind_toggle_delete_buttons: ButtonContainer,
    label_type_radios: [UiId; 3],
}

impl BehaviorElements {
    fn new() -> Self {
        BehaviorElements {
            input_command: LineInput::with_size(1024),
            input_label: LineInput::with_size(1024),
            cached_commands: BindCommand::default(),
            bind_toggle_add_buttons: ButtonContainer::new(),
            bind_toggle_delete_buttons: ButtonContainer::new(),
            label_type_radios: [UiId::new_unique(), UiId::new_unique(), UiId::new_unique()],
        }
    }

    /// `ParseLabel`: makes JSON escapes like `\n` or `\uf3ce` visible.
    fn parse_label(label: &str) -> String {
        let mut s = format!("\"{label}\"").into_bytes();
        s.truncate(1047);
        match parse_json(&s) {
            Ok(renet_engine::serde_json::Value::String(v)) => v,
            _ => label.to_owned(),
        }
    }

    /// `UpdateInputs`.
    fn update_inputs(&mut self) {
        self.input_label
            .set(&Self::parse_label(&self.cached_commands.label));
        self.input_command.set(&self.cached_commands.command);
    }

    /// `UpdateLabel`.
    fn update_label(&mut self) {
        self.cached_commands.label = Self::parse_label(&self.input_label.string());
    }

    /// `UpdateCommand`.
    fn update_command(&mut self) {
        self.cached_commands.command = self.input_command.string().to_owned();
    }

    /// `Reset`.
    fn reset(&mut self) {
        self.cached_commands = BindCommand::default();
        self.input_command.clear();
        self.input_label.clear();
    }
}

/// `CMenusIngameTouchControls`.
pub struct TouchEditor {
    pub current_menu: MenuType,
    sort_type: SortType,
    pub edit_element: ElementType,
    cached_visibilities: [VisibilityType; visibility::NUM_VISIBILITIES],
    old_selected_button: Option<usize>,
    new_selected_button: Option<usize>,
    input_x: LineInputNumber,
    input_y: LineInputNumber,
    input_w: LineInputNumber,
    input_h: LineInputNumber,
    cached_shape: ButtonShape,
    edit_behavior_type: BehaviorType,
    predefined_behavior_type: usize,
    cached_extra_menu_number: i32,
    behavior_elements: Vec<BehaviorElements>,
    color_active: u32,
    color_inactive: u32,
    visibility_ids: [UiId; visibility::NUM_VISIBILITIES],
    sort_header_ids: [UiId; 5],
    edit_element_ids: [UiId; 3],
    first_enter: bool,
    close_menu: bool,
    pub need_update_preview: bool,
    need_sort: bool,
    need_filter: bool,
    /// `m_vpButtons` / `m_vpMutableButtons` as button indices.
    buttons: Vec<usize>,
    mutable_buttons: Vec<usize>,
    filter_input: LineInput,
    selected_preview_button_index: i32,
    list_item_ids: Vec<UiId>,

    // function statics
    ids: std::collections::HashMap<&'static str, UiId>,
    containers: std::collections::HashMap<&'static str, ButtonContainer>,
    shape_drop_down: DropDownState,
    behavior_drop_down: DropDownState,
    predefined_drop_down: DropDownState,
    ingame_drop_down: DropDownState,
    spectate_drop_down: DropDownState,
    bind_toggle_scroll_region: ScrollRegion,
    visibility_scroll_region: ScrollRegion,
    virtual_visibility_scroll_region: ScrollRegion,
    preview_list_box: ListBox,
    help_buttons: Vec<ButtonContainer>,
    visibility_selectors: Vec<[UiId; 3]>,
}

impl Default for TouchEditor {
    fn default() -> Self {
        TouchEditor {
            current_menu: MenuType::File,
            sort_type: SortType::Label,
            edit_element: ElementType::Layout,
            cached_visibilities: [VisibilityType::Exclude; visibility::NUM_VISIBILITIES],
            old_selected_button: None,
            new_selected_button: None,
            input_x: LineInputNumber::new(),
            input_y: LineInputNumber::new(),
            input_w: LineInputNumber::new(),
            input_h: LineInputNumber::new(),
            cached_shape: ButtonShape::Rect,
            edit_behavior_type: BehaviorType::Bind,
            predefined_behavior_type: PREDEFINED_EXTRA_MENU,
            cached_extra_menu_number: 0,
            behavior_elements: Vec::new(),
            color_active: 0,
            color_inactive: 0,
            visibility_ids: std::array::from_fn(|_| UiId::new_unique()),
            sort_header_ids: std::array::from_fn(|_| UiId::new_unique()),
            edit_element_ids: std::array::from_fn(|_| UiId::new_unique()),
            first_enter: true,
            close_menu: false,
            need_update_preview: true,
            need_sort: true,
            need_filter: false,
            buttons: Vec::new(),
            mutable_buttons: Vec::new(),
            filter_input: LineInput::with_size(1024),
            selected_preview_button_index: -1,
            list_item_ids: Vec::new(),
            ids: Default::default(),
            containers: Default::default(),
            shape_drop_down: DropDownState::new(),
            behavior_drop_down: DropDownState::new(),
            predefined_drop_down: DropDownState::new(),
            ingame_drop_down: DropDownState::new(),
            spectate_drop_down: DropDownState::new(),
            bind_toggle_scroll_region: ScrollRegion::new(),
            visibility_scroll_region: ScrollRegion::new(),
            virtual_visibility_scroll_region: ScrollRegion::new(),
            preview_list_box: ListBox::new(),
            help_buttons: (0..visibility::NUM_VISIBILITIES)
                .map(|_| ButtonContainer::new())
                .collect(),
            visibility_selectors: (0..visibility::NUM_VISIBILITIES)
                .map(|_| std::array::from_fn(|_| UiId::new_unique()))
                .collect(),
        }
    }
}

/// `VisibilityNames()`.
fn visibility_names() -> [String; 8] {
    let c = "Touch button visibilities";
    [
        localize_ctx("Ingame", c),
        localize_ctx("Zoom Allowed", c),
        localize_ctx("Vote Active", c),
        localize_ctx("Dummy Allowed", c),
        localize_ctx("Dummy Connected", c),
        localize_ctx("Rcon Authed", c),
        localize_ctx("Demo Player", c),
        localize_ctx("Extra Menu", c),
    ]
}

/// `PredefinedNames()`.
fn predefined_names() -> [String; 11] {
    let c = "Predefined touch button behaviors";
    [
        localize_ctx("Ingame Menu", c),
        localize_ctx("Extra Menu", c),
        localize_ctx("Emoticon", c),
        localize_ctx("Spectate", c),
        localize_ctx("Swap Action", c),
        localize_ctx("Use Action", c),
        localize_ctx("Joystick Action", c),
        localize_ctx("Joystick Aim", c),
        localize_ctx("Joystick Relative Aim", c),
        localize_ctx("Joystick Fire", c),
        localize_ctx("Joystick Hook", c),
    ]
}

/// `CalculatePredefinedType`.
fn calculate_predefined_type(id: &str) -> usize {
    PREDEFINED_IDS
        .iter()
        .position(|p| *p == id)
        .unwrap_or_else(|| panic!("Unknown predefined type {id}."))
}

/// `DetermineTouchButtonCommandLabel`.
fn determine_touch_button_command_label(button: &TouchButton) -> String {
    match &button.behavior.kind {
        BehaviorKind::Bind { command, .. } => command.clone(),
        BehaviorKind::BindToggle {
            commands,
            active_command_index,
        } => commands[*active_command_index].command.clone(),
        kind => {
            let id = kind.predefined_id().expect("predefined");
            let mut command = predefined_names()[calculate_predefined_type(id)].clone();
            if let BehaviorKind::ExtraMenu { number, .. } = kind {
                command.push(' ');
                command.push_str(&(number + 1).to_string());
            }
            command
        }
    }
}

/// `color_cast<ColorHSLA>(Rgba).Pack(true)`.
fn pack_hsla(c: ColorRgba) -> u32 {
    renet_ui::color::rgb_to_hsl(c).pack(true)
}

/// `color_cast<ColorRGBA>(ColorHSLA(Packed, true))`.
fn unpack_hsla(v: u32) -> ColorRgba {
    let c = renet_console::ColorHSLA::from_packed(v, true);
    renet_ui::color::hsl_to_rgb(renet_ui::color::ColorHsla::new(c.x, c.y, c.z, c.a))
}

fn label_props(max_width: f32) -> LabelProperties {
    LabelProperties {
        max_width,
        enable_width_check: false,
        ellipsis_at_end: true,
        ..Default::default()
    }
}

fn icon_font_on(ui: &mut UiCtx<'_>) {
    ui.text.set_font_preset(FontPreset::IconFont);
    ui.text.set_render_flags(
        TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
            | TEXT_RENDER_FLAG_NO_X_BEARING
            | TEXT_RENDER_FLAG_NO_Y_BEARING,
    );
}

fn icon_font_off(ui: &mut UiCtx<'_>) {
    ui.text.set_render_flags(0);
    ui.text.set_font_preset(FontPreset::DefaultFont);
}

fn label(ui: &mut UiCtx<'_>, rect: &UiRect, text: &str, size: f32, align: i32) {
    ui.do_label(rect, text, size, align, &LabelProperties::default());
}

impl TouchEditor {
    fn id(&mut self, key: &'static str) -> UiId {
        *self.ids.entry(key).or_insert_with(UiId::new_unique)
    }

    fn container(&mut self, key: &'static str) -> &ButtonContainer {
        self.containers.entry(key).or_default()
    }

    /// `SetPosInputs`.
    pub fn set_pos_inputs(&mut self, r: UnitRect) {
        self.input_x.set_integer(r.x, 10, 6);
        self.input_y.set_integer(r.y, 10, 6);
        self.input_w.set_integer(r.w, 10, 6);
        self.input_h.set_integer(r.h, 10, 6);
    }

    /// `GetPosInputs`.
    fn pos_inputs(&self) -> UnitRect {
        UnitRect::new(
            self.input_x.integer(10),
            self.input_y.integer(10),
            self.input_w.integer(10),
            self.input_h.integer(10),
        )
    }

    /// `InputPosFunction`.
    fn input_pos_function(input: &LineInputNumber, tc: &mut TouchControls) {
        let v = input.integer(10).clamp(0, BUTTON_SIZE_SCALE);
        input.set_integer(v, 10, 6);
        tc.unsaved_changes = true;
    }

    /// `ResetCachedSettings`.
    pub fn reset_cached_settings(&mut self) {
        self.edit_behavior_type = BehaviorType::Bind;
        self.predefined_behavior_type = PREDEFINED_EXTRA_MENU;
        self.cached_extra_menu_number = 0;
        self.behavior_elements.clear();
        self.behavior_elements.push(BehaviorElements::new());
        self.behavior_elements.push(BehaviorElements::new());
        self.cached_visibilities = [VisibilityType::Ignore; visibility::NUM_VISIBILITIES];
        self.cached_visibilities[visibility::DEMO_PLAYER] = VisibilityType::Exclude;
        self.set_pos_inputs(UnitRect::new(
            0,
            0,
            BUTTON_SIZE_MINIMUM,
            BUTTON_SIZE_MINIMUM,
        ));
        self.cached_shape = ButtonShape::Rect;
    }

    /// `CacheAllSettingsFromTarget`.
    pub fn cache_all_settings_from_target(
        &mut self,
        tc: &TouchControls,
        target: Option<ButtonRef>,
    ) {
        self.reset_cached_settings();
        let Some(button) = target.and_then(|r| tc.button(r)) else {
            return;
        };
        self.set_pos_inputs(button.unit_rect);
        self.cached_shape = button.shape;
        for v in &button.visibilities {
            self.cached_visibilities[v.ty] = if v.parity {
                VisibilityType::Include
            } else {
                VisibilityType::Exclude
            };
        }
        match &button.behavior.kind {
            BehaviorKind::Bind { command, .. } => {
                self.edit_behavior_type = BehaviorType::Bind;
                let label = button.behavior.label(&tc.sh);
                self.behavior_elements[0].cached_commands = BindCommand {
                    label: label.label,
                    label_type: label.ty,
                    command: command.clone(),
                };
                self.behavior_elements[0].update_inputs();
            }
            BehaviorKind::BindToggle { commands, .. } => {
                self.edit_behavior_type = BehaviorType::BindToggle;
                let n = commands.len().max(2);
                self.behavior_elements.truncate(n);
                while self.behavior_elements.len() < n {
                    self.behavior_elements.push(BehaviorElements::new());
                }
                for (i, c) in commands.iter().enumerate() {
                    self.behavior_elements[i].cached_commands = c.clone();
                    self.behavior_elements[i].update_inputs();
                }
            }
            kind => {
                self.edit_behavior_type = BehaviorType::Predefined;
                self.predefined_behavior_type = match kind.predefined_id() {
                    None => PREDEFINED_EXTRA_MENU,
                    Some(id) => calculate_predefined_type(id),
                };
                if let BehaviorKind::ExtraMenu { number, .. } = kind {
                    self.cached_extra_menu_number = *number;
                }
            }
        }
    }

    /// `SaveCachedSettingsToTarget`.
    pub fn save_cached_settings_to_target(&self, tc: &mut TouchControls, target: ButtonRef) {
        let screen_size = tc.screen_size();
        let behavior = match self.edit_behavior_type {
            BehaviorType::Bind => {
                let c = &self.behavior_elements[0].cached_commands;
                BehaviorKind::bind(&c.label, c.label_type, &c.command)
            }
            BehaviorType::BindToggle => BehaviorKind::bind_toggle(
                self.behavior_elements
                    .iter()
                    .map(|e| e.cached_commands.clone())
                    .collect(),
            ),
            BehaviorType::Predefined => {
                if self.predefined_behavior_type == PREDEFINED_EXTRA_MENU {
                    BehaviorKind::extra_menu(self.cached_extra_menu_number)
                } else {
                    BehaviorKind::predefined(PREDEFINED_IDS[self.predefined_behavior_type])
                        .expect("predefined")
                }
            }
        };
        let (x, y, w, h) = (
            self.input_x.integer(10),
            self.input_y.integer(10),
            self.input_w.integer(10),
            self.input_h.integer(10),
        );
        let visibilities: Vec<ButtonVisibility> = (0..visibility::NUM_VISIBILITIES)
            .filter(|&i| self.cached_visibilities[i] != VisibilityType::Ignore)
            .map(|i| ButtonVisibility {
                ty: i,
                parity: self.cached_visibilities[i] == VisibilityType::Include,
            })
            .collect();
        let shape = self.cached_shape;
        let b = tc
            .button_mut(target)
            .expect("Target button to receive is nullptr.");
        b.unit_rect.w = w.clamp(BUTTON_SIZE_MINIMUM, BUTTON_SIZE_MAXIMUM);
        b.unit_rect.h = h.clamp(BUTTON_SIZE_MINIMUM, BUTTON_SIZE_MAXIMUM);
        b.unit_rect.x = x.clamp(0, BUTTON_SIZE_SCALE - b.unit_rect.w);
        b.unit_rect.y = y.clamp(0, BUTTON_SIZE_SCALE - b.unit_rect.h);
        b.visibilities = visibilities;
        b.shape = shape;
        b.update_screen_from_unit_rect(screen_size);
        b.behavior = tc::Behavior::new(behavior);
    }

    /// `UpdateSampleButton`.
    pub fn update_sample_button(&self, tc: &mut TouchControls) {
        tc.remake_sample_button();
        self.save_cached_settings_to_target(tc, ButtonRef::Sample);
        tc.shown_rect = tc.sample_button.as_ref().map(|s| s.unit_rect);
    }

    /// `CheckCachedSettings`.
    fn check_cached_settings(
        &self,
        m: &mut Menus,
        ui: &mut renet_ui::Ui,
        tc: &TouchControls,
    ) -> bool {
        let mut errors: Vec<String> = Vec::new();
        let r = self.pos_inputs();
        if r.w < BUTTON_SIZE_MINIMUM
            || r.w > BUTTON_SIZE_MAXIMUM
            || r.h < BUTTON_SIZE_MINIMUM
            || r.h > BUTTON_SIZE_MAXIMUM
        {
            errors.push(
                localize("Width and height are required to be within the range from %d to %d.")
                    .replacen("%d", &BUTTON_SIZE_MINIMUM.to_string(), 1)
                    .replacen("%d", &BUTTON_SIZE_MAXIMUM.to_string(), 1),
            );
        }
        if r.x < 0 || r.y < 0 || r.x + r.w > BUTTON_SIZE_SCALE || r.y + r.h > BUTTON_SIZE_SCALE {
            errors.push(localize("Button position is outside of the screen."));
        }
        if tc.is_rect_overlapping(r, self.cached_shape) {
            errors.push(localize(
                "The selected button is overlapping with other buttons.",
            ));
        }
        if errors.is_empty() {
            return true;
        }
        let message = renet_console::cstr::copy_trunc_str(&errors.join("\n"), 1024);
        m.popup_message_ex(
            ui,
            &localize("Wrong button settings"),
            &message,
            &localize("Ok"),
            POPUP_NONE,
        );
        false
    }

    /// `NewButton`.
    fn new_button(
        &mut self,
        m: &mut Menus,
        ui: &mut renet_ui::Ui,
        tc: &mut TouchControls,
        rect: UnitRect,
        shape: ButtonShape,
    ) -> bool {
        let Some(free) = tc.update_position(rect, shape, true) else {
            m.popup_message_ex(
                ui,
                &localize("No space for button"),
                &localize("There is not enough space available to place another button."),
                &localize("Ok"),
                POPUP_NONE,
            );
            return false;
        };
        let i = tc.new_button();
        self.new_selected_button = Some(i);
        tc.selected_button = Some(i);
        self.set_pos_inputs(free);
        true
    }

    /// `ResolveIssues`.
    fn resolve_issues(&mut self, m: &mut Menus, ui: &mut renet_ui::Ui, tc: &mut TouchControls) {
        if !tc.any_issue_not_resolved() {
            return;
        }
        let issues = tc.issues();
        for (current, issue) in issues.iter().enumerate() {
            if issue.resolved {
                continue;
            }
            match current {
                ISSUE_CACHE_SETTINGS => {
                    self.cache_all_settings_from_target(tc, issue.target_button)
                }
                ISSUE_SAVE_SETTINGS => {
                    if self.check_cached_settings(m, ui, tc)
                        && let Some(t) = issue.target_button
                    {
                        self.save_cached_settings_to_target(tc, t);
                    }
                }
                ISSUE_CACHE_POSITION => {
                    if let Some(b) = issue.target_button.and_then(|t| tc.button(t)) {
                        let r = b.unit_rect;
                        self.set_pos_inputs(r);
                    }
                }
                _ => panic!("Unknown Issue type: {current}"),
            }
        }
    }

    /// `DoPopupType`.
    fn do_popup_type(&mut self, m: &mut Menus, ui: &mut renet_ui::Ui, p: PopupParam) {
        self.old_selected_button = p.old_selected_button;
        self.new_selected_button = p.new_selected_button;
        self.close_menu = !p.keep_menu_open;
        match p.popup_type {
            PopupType::ButtonChanged => Self::change_selected_button_while_having_unsaved_changes(m, ui),
            PopupType::NoSpace => m.popup_message_ex(
                ui,
                &localize("No space for button"),
                &localize(
                    "There is not enough space available for the button. Check its visibilities and size.",
                ),
                &localize("Ok"),
                POPUP_NONE,
            ),
            PopupType::ButtonInvisible => {
                self.close_menu = false;
                m.popup_confirm(
                    ui,
                    &localize("Selected button not visible"),
                    &localize(
                        "The selected button is not visible. Do you want to deselect it or edit its visibility?",
                    ),
                    &localize("Deselect"),
                    &localize("Edit"),
                    PopupCallback::TouchSelectedNotVisible,
                    POPUP_NONE,
                    PopupCallback::Default,
                    POPUP_NONE,
                );
            }
            PopupType::NumPopups => panic!("Unknown popup type"),
        }
    }

    /// `ChangeSelectedButtonWhileHavingUnsavedChanges`.
    fn change_selected_button_while_having_unsaved_changes(m: &mut Menus, ui: &mut renet_ui::Ui) {
        m.popup_confirm(
            ui,
            &localize("Unsaved changes"),
            &localize("Save all changes before switching selected button?"),
            &localize("Save"),
            &localize("Discard"),
            PopupCallback::TouchChangeSelectedButton,
            POPUP_NONE,
            PopupCallback::TouchCancelChangeSelectedButton,
            POPUP_NONE,
        );
    }
}

impl Menus {
    /// The touch controls part of `RenderGame` after its checkbox row: the
    /// editor below the button bars (`MainView` is the rest of the page).
    /// Returns after a required popup, like the original.
    pub(super) fn render_touch_controls_editor_page(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        let mut ed = std::mem::take(&mut self.touch_editor);
        let editing = ctx.comps.touch_controls().editing_active;
        let button_editing = ctx.comps.touch_controls().is_button_editing();
        if !editing || ed.current_menu != MenuType::Buttons || button_editing {
            ed.need_update_preview = true;
        }
        if !editing || ed.current_menu != MenuType::Preview {
            ctx.comps.touch_controls().preview_all_buttons = false;
        }
        if editing {
            {
                let tc = ctx
                    .comps
                    .touch_controls
                    .as_deref_mut()
                    .expect("touch_controls");
                ed.resolve_issues(self, ui.ui, tc);
                let p = tc.required_popup();
                if p.popup_type != PopupType::NumPopups {
                    ed.do_popup_type(self, ui.ui, p);
                    self.touch_editor = ed;
                    return;
                }
                if ed.first_enter {
                    ed.cached_visibilities[visibility::DEMO_PLAYER] = VisibilityType::Exclude;
                    ed.color_active = pack_hsla(tc.background_color_active);
                    ed.color_inactive = pack_hsla(tc.background_color_inactive);
                    ed.first_enter = false;
                }
            }
            let main_view = main_view.h_split_top(40.0).1;
            let main_view = main_view.v_margin((main_view.w - BUTTON_EDITOR_WIDTH) / 2.0);
            let (selecting_tab, main_view) = main_view.h_split_top(25.0);
            ed.render_selecting_tab(self, ui, selecting_tab);
            match ed.current_menu {
                MenuType::File => ed.render_touch_controls_editor(self, ui, ctx, main_view),
                MenuType::Buttons => ed.render_touch_button_editor(self, ui, ctx, main_view),
                MenuType::Settings => ed.render_config_settings(self, ui, ctx, main_view),
                MenuType::Preview => ed.render_preview_settings(self, ui, ctx, main_view),
            }
        }
        self.touch_editor = ed;
    }

    /// The "Edit touch controls" checkbox of `RenderGame`.
    pub(super) fn touch_controls_edit_checkbox(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        id: UiId,
        button: &UiRect,
    ) {
        let editing = ctx.comps.touch_controls().editing_active;
        if self.do_button_checkbox(ui, id, &localize("Edit touch controls"), editing, button) == 0 {
            return;
        }
        let tc = ctx.comps.touch_controls();
        if tc.editing_active && tc.unsaved_changes {
            self.touch_editor.old_selected_button = tc.selected_button;
            self.touch_editor.new_selected_button = None;
            self.popup_confirm(
                ui.ui,
                &localize("Unsaved changes"),
                &localize("Save all changes before turning off the editor?"),
                &localize("Save"),
                &localize("Cancel"),
                PopupCallback::TouchTurnOffEditor,
                POPUP_NONE,
                PopupCallback::Default,
                POPUP_NONE,
            );
        } else {
            tc.editing_active = !tc.editing_active;
            if tc.editing_active {
                ctx.with_component(crate::component::ComponentId::TouchControls, |c, cx| {
                    let tc = c.as_any_mut().downcast_mut::<TouchControls>().expect("tc");
                    tc.reset_virtual_visibilities(cx);
                });
                self.touch_editor.edit_element = ElementType::Layout;
            } else {
                tc.reset_button_pointers();
            }
        }
    }

    /// Whether the touch controls editor has changes (`HasEditingChanges()
    /// || UnsavedChanges()`).
    pub(super) fn touch_controls_unsaved(ctx: &mut Ctx<'_>) -> bool {
        let tc = ctx.comps.touch_controls();
        tc.editing_changes || tc.unsaved_changes
    }

    /// The touch controls `CMenus::Popup*` callbacks.
    pub(super) fn run_touch_popup_callback(
        &mut self,
        ui: &mut renet_ui::Ui,
        ctx: &mut Ctx<'_>,
        cb: PopupCallback,
    ) {
        let mut ed = std::mem::take(&mut self.touch_editor);
        match cb {
            PopupCallback::TouchDiscardChanges => {
                let ok =
                    ctx.with_component(crate::component::ComponentId::TouchControls, |c, cx| {
                        let tc = c.as_any_mut().downcast_mut::<TouchControls>().expect("tc");
                        tc.load_configuration_from_file(cx, TYPE_ALL)
                    });
                let tc = ctx.comps.touch_controls();
                if ok {
                    ed.color_active = pack_hsla(tc.background_color_active);
                    ed.color_inactive = pack_hsla(tc.background_color_inactive);
                    tc.editing_changes = false;
                } else {
                    let mut w = Warning::new(
                        &localize("Error loading touch controls"),
                        &localize(
                            "Could not load touch controls from file. See local console for details.",
                        ),
                    );
                    w.auto_hide = false;
                    ctx.client.add_warning(w);
                }
            }
            PopupCallback::TouchResetControls => {
                let num_paths = ctx.client.storage.num_paths();
                let mut success = false;
                for storage_type in TYPE_SAVE + 1..num_paths {
                    let ok = ctx.with_component(
                        crate::component::ComponentId::TouchControls,
                        |c, cx| {
                            let tc = c.as_any_mut().downcast_mut::<TouchControls>().expect("tc");
                            tc.load_configuration_from_file(cx, storage_type)
                        },
                    );
                    if ok {
                        success = true;
                        break;
                    }
                }
                let tc = ctx.comps.touch_controls();
                if success {
                    ed.color_active = pack_hsla(tc.background_color_active);
                    ed.color_inactive = pack_hsla(tc.background_color_inactive);
                    tc.editing_changes = true;
                } else {
                    let mut w = Warning::new(
                        &localize("Error loading touch controls"),
                        &localize(
                            "Could not load default touch controls from file. See local console for details.",
                        ),
                    );
                    w.auto_hide = false;
                    ctx.client.add_warning(w);
                }
            }
            PopupCallback::TouchImportClipboard => {
                let ok =
                    ctx.with_component(crate::component::ComponentId::TouchControls, |c, cx| {
                        let tc = c.as_any_mut().downcast_mut::<TouchControls>().expect("tc");
                        tc.load_configuration_from_clipboard(cx)
                    });
                let tc = ctx.comps.touch_controls();
                if ok {
                    ed.color_active = pack_hsla(tc.background_color_active);
                    ed.color_inactive = pack_hsla(tc.background_color_inactive);
                    tc.editing_changes = true;
                } else {
                    let mut w = Warning::new(
                        &localize("Error loading touch controls"),
                        &localize(
                            "Could not load touch controls from clipboard. See local console for details.",
                        ),
                    );
                    w.auto_hide = false;
                    ctx.client.add_warning(w);
                }
            }
            PopupCallback::TouchDeleteButton => {
                let tc = ctx.comps.touch_controls();
                tc.delete_selected_button();
                ed.reset_cached_settings();
                tc.editing_changes = true;
            }
            PopupCallback::TouchCancelDeselectButton => {
                let tc = ctx.comps.touch_controls();
                tc.reset_button_pointers();
                tc.unsaved_changes = false;
                ed.reset_cached_settings();
            }
            PopupCallback::TouchSelectedNotVisible => {
                let tc = ctx.comps.touch_controls();
                if tc.unsaved_changes {
                    ed.old_selected_button = tc.selected_button;
                    ed.new_selected_button = None;
                    ed.close_menu = true;
                    TouchEditor::change_selected_button_while_having_unsaved_changes(self, ui);
                } else {
                    tc.reset_button_pointers();
                    self.set_active_ui(ui, ctx, false);
                }
            }
            PopupCallback::TouchChangeSelectedButton => {
                let tc = ctx
                    .comps
                    .touch_controls
                    .as_deref_mut()
                    .expect("touch_controls");
                if ed.check_cached_settings(self, ui, tc) {
                    tc.selected_button = ed.new_selected_button;
                    if let Some(old) = ed.old_selected_button {
                        ed.save_cached_settings_to_target(tc, ButtonRef::Index(old));
                    }
                    if ed.new_selected_button.is_some() {
                        ed.new_selected_button = tc.selected_button;
                    }
                    tc.editing_changes = true;
                    tc.unsaved_changes = false;
                    ed.popup_cancel_change_selected_button(self, ui, ctx);
                }
            }
            PopupCallback::TouchCancelChangeSelectedButton => {
                ed.popup_cancel_change_selected_button(self, ui, ctx);
            }
            PopupCallback::TouchTurnOffEditor => {
                let tc = ctx
                    .comps
                    .touch_controls
                    .as_deref_mut()
                    .expect("touch_controls");
                if ed.check_cached_settings(self, ui, tc) {
                    if let Some(old) = ed.old_selected_button {
                        ed.save_cached_settings_to_target(tc, ButtonRef::Index(old));
                    }
                    tc.editing_active = !tc.editing_active;
                    tc.reset_button_pointers();
                }
            }
            PopupCallback::TouchOpenWiki => {
                ctx.client
                    .view_link(&localize("https://wiki.ddnet.org/wiki/Touch_controls"));
            }
            _ => {}
        }
        self.touch_editor = ed;
    }
}

impl TouchEditor {
    /// `PopupCancelChangeSelectedButton`.
    fn popup_cancel_change_selected_button(
        &mut self,
        m: &mut Menus,
        ui: &mut renet_ui::Ui,
        ctx: &mut Ctx<'_>,
    ) {
        let tc = ctx
            .comps
            .touch_controls
            .as_deref_mut()
            .expect("touch_controls");
        tc.selected_button = self.new_selected_button;
        self.cache_all_settings_from_target(tc, self.new_selected_button.map(ButtonRef::Index));
        tc.unsaved_changes = false;
        if self.new_selected_button.is_some() {
            self.update_sample_button(tc);
        } else {
            tc.reset_button_pointers();
        }
        if self.close_menu {
            m.set_active_ui(ui, ctx, false);
        }
    }

    /// `RenderSelectingTab`.
    fn render_selecting_tab(&mut self, m: &mut Menus, ui: &mut UiCtx<'_>, tab: UiRect) {
        let (left, tab) = tab.v_split_left(tab.w / 4.0);
        let id = self.id("file_tab");
        if m.do_button_menu_tab(
            ui,
            id,
            &localize("File"),
            self.current_menu == MenuType::File,
            &left,
            Corners::TL,
            None,
            None,
            None,
            None,
            10.0,
        ) != 0
        {
            self.current_menu = MenuType::File;
        }
        let (left, tab) = tab.v_split_left(tab.w / 3.0);
        let id = self.id("button_tab");
        if m.do_button_menu_tab(
            ui,
            id,
            &localize("Buttons"),
            self.current_menu == MenuType::Buttons,
            &left,
            Corners::NONE,
            None,
            None,
            None,
            None,
            10.0,
        ) != 0
        {
            self.current_menu = MenuType::Buttons;
        }
        let (left, tab) = tab.v_split_left(tab.w / 2.0);
        let id = self.id("settings_tab");
        if m.do_button_menu_tab(
            ui,
            id,
            &localize("Settings"),
            self.current_menu == MenuType::Settings,
            &left,
            Corners::NONE,
            None,
            None,
            None,
            None,
            10.0,
        ) != 0
        {
            self.current_menu = MenuType::Settings;
        }
        let (left, _) = tab.v_split_left(tab.w / 1.0);
        let id = self.id("preview_tab");
        if m.do_button_menu_tab(
            ui,
            id,
            &localize("Preview"),
            self.current_menu == MenuType::Preview,
            &left,
            Corners::TR,
            None,
            None,
            None,
            None,
            10.0,
        ) != 0
        {
            self.current_menu = MenuType::Preview;
        }
    }

    fn button_menu(
        m: &Menus,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: i32,
        rect: &UiRect,
        corners: i32,
    ) -> bool {
        m.do_button_menu(
            ui,
            id,
            text,
            checked,
            rect,
            BUTTONFLAG_LEFT,
            None,
            corners,
            5.0,
            0.0,
            ColorRgba::new(1.0, 1.0, 1.0, 0.5),
            None,
        ) != 0
    }

    fn font_icon_button(
        ui: &mut UiCtx<'_>,
        bc: &ButtonContainer,
        icon: &str,
        rect: &UiRect,
    ) -> bool {
        ui.do_button_font_icon(bc, icon, 0, rect, BUTTONFLAG_LEFT, Corners::ALL, true, None) != 0
    }

    /// `RenderTouchControlsEditor` (the "File" tab).
    fn render_touch_controls_editor(
        &mut self,
        m: &mut Menus,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        mut main_view: UiRect,
    ) {
        main_view.h = 2.0 * MAINMARGIN + 4.0 * ROWSIZE + 3.0 * ROWGAP;
        main_view.draw(ui.gfx, m.colors.tabbar_active, Corners::B, 10.0);
        let main_view = main_view.margin(MAINMARGIN);

        let (row, main_view) = main_view.h_split_top(ROWSIZE);
        let main_view = main_view.h_split_top(ROWGAP).1;
        let row = row.v_split_left(row.h).1;
        let (row, button) = row.v_split_right(row.h);
        let label_rect = row.v_margin(5.0);
        label(
            ui,
            &label_rect,
            &localize("Edit touch controls"),
            TITLESIZE,
            TEXTALIGN_MC,
        );

        let help = self.container("file_help");
        if Self::font_icon_button(ui, help, font_icon::QUESTION, &button) {
            m.popup_confirm(
                ui.ui,
                &localize("Info"),
                &localize(
                    "You can manage your touch controls settings on this page. Only changes that are saved will be available after restarting the client. You can share your touch controls with others by exporting them to the clipboard.\n\nYou can find more detailed information about the touch controls on the DDNet Wiki.",
                ),
                &localize("Open DDNet Wiki"),
                &localize("Ok"),
                PopupCallback::TouchOpenWiki,
                POPUP_NONE,
                PopupCallback::Default,
                POPUP_NONE,
            );
        }

        let (row, main_view) = main_view.h_split_top(ROWSIZE);
        let main_view = main_view.h_split_top(ROWGAP).1;
        let (button, row) = row.v_split_left((row.w - SUBMARGIN) / 2.0);
        let has_changes = ctx.comps.touch_controls().editing_changes;
        let id = self.id("save_configuration");
        if Self::button_menu(
            m,
            ui,
            id,
            &localize("Save changes"),
            if has_changes { 0 } else { 1 },
            &button,
            Corners::ALL,
        ) {
            let saved =
                ctx.with_component(crate::component::ComponentId::TouchControls, |c, cx| {
                    let tc = c.as_any_mut().downcast_mut::<TouchControls>().expect("tc");
                    tc.save_configuration_to_file(cx)
                });
            if saved {
                ctx.comps.touch_controls().editing_changes = false;
            } else {
                let mut w = Warning::new(
                    &localize("Error saving touch controls"),
                    &localize(
                        "Could not save touch controls to file. See local console for details.",
                    ),
                );
                w.auto_hide = false;
                ctx.client.add_warning(w);
            }
        }
        let button = row.v_split_left(SUBMARGIN).1;
        if ctx.comps.touch_controls().editing_changes {
            ui.text.set_text_color(ColorRgba::new(1.0, 0.0, 0.0, 1.0));
            label(
                ui,
                &button,
                &localize("Unsaved changes"),
                14.0,
                TEXTALIGN_MC,
            );
            ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
        }

        let (row, main_view) = main_view.h_split_top(ROWSIZE);
        let main_view = main_view.h_split_top(ROWGAP).1;
        let (button, row) = row.v_split_left((row.w - SUBMARGIN) / 2.0);
        let has_changes = ctx.comps.touch_controls().editing_changes;
        let id = self.id("discard_changes");
        if Self::button_menu(
            m,
            ui,
            id,
            &localize("Discard changes"),
            if has_changes { 0 } else { 1 },
            &button,
            Corners::ALL,
        ) {
            m.popup_confirm(
                ui.ui,
                &localize("Discard changes"),
                &localize(
                    "Are you sure that you want to discard the current changes to the touch controls?",
                ),
                &localize("Yes"),
                &localize("No"),
                PopupCallback::TouchDiscardChanges,
                POPUP_NONE,
                PopupCallback::Default,
                POPUP_NONE,
            );
        }
        let button = row.v_split_left(SUBMARGIN).1;
        let id = self.id("reset_defaults");
        if Self::button_menu(
            m,
            ui,
            id,
            &localize("Reset to defaults"),
            0,
            &button,
            Corners::ALL,
        ) {
            m.popup_confirm(
                ui.ui,
                &localize("Reset to defaults"),
                &localize("Are you sure that you want to reset the touch controls to default?"),
                &localize("Yes"),
                &localize("No"),
                PopupCallback::TouchResetControls,
                POPUP_NONE,
                PopupCallback::Default,
                POPUP_NONE,
            );
        }

        let (row, _) = main_view.h_split_top(ROWSIZE);
        let (button, row) = row.v_split_left((row.w - SUBMARGIN) / 2.0);
        let id = self.id("clipboard_import");
        if Self::button_menu(
            m,
            ui,
            id,
            &localize("Import from clipboard"),
            0,
            &button,
            Corners::ALL,
        ) {
            m.popup_confirm(
                ui.ui,
                &localize("Import from clipboard"),
                &localize(
                    "Are you sure that you want to import the touch controls from the clipboard? This will overwrite your current touch controls.",
                ),
                &localize("Yes"),
                &localize("No"),
                PopupCallback::TouchImportClipboard,
                POPUP_NONE,
                PopupCallback::Default,
                POPUP_NONE,
            );
        }
        let button = row.v_split_left(SUBMARGIN).1;
        let id = self.id("clipboard_export");
        if Self::button_menu(
            m,
            ui,
            id,
            &localize("Export to clipboard"),
            0,
            &button,
            Corners::ALL,
        ) {
            ctx.with_component(crate::component::ComponentId::TouchControls, |c, cx| {
                let tc = c.as_any_mut().downcast_mut::<TouchControls>().expect("tc");
                tc.save_configuration_to_clipboard(cx);
            });
        }
    }

    /// `RenderConfigSettings` (the "Settings" tab).
    fn render_config_settings(
        &mut self,
        m: &mut Menus,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        mut main_view: UiRect,
    ) {
        main_view.h = 2.0 * MAINMARGIN + 4.0 * ROWSIZE + 3.0 * ROWGAP;
        main_view.draw(ui.gfx, m.colors.tabbar_active, Corners::B, 10.0);
        let main_view = main_view.v_margin(MAINMARGIN);
        let main_view = main_view.h_split_top(MAINMARGIN).1;
        let (mut edit_box, main_view) = main_view.h_split_top(ROWSIZE);
        let reset_id = self.id("active_color_picker");
        let value_id = self.id("active_color_value");
        let default_active = tc::DEFAULT_BACKGROUND_COLOR_ACTIVE;
        let mut v = self.color_active;
        let test = m.do_line_color_picker(
            ui,
            reset_id,
            ROWSIZE,
            FONTSIZE,
            5.0,
            &mut edit_box,
            &localize("Active color"),
            &mut v,
            value_id,
            default_active,
            false,
            None,
            true,
        );
        self.color_active = v;
        {
            let tc = ctx.comps.touch_controls();
            tc.background_color_active = unpack_hsla(self.color_active);
            if renet_ui::color::hsl_to_rgb(test) != tc.background_color_active {
                tc.editing_changes = true;
            }
        }

        let main_view = main_view.h_split_top(ROWGAP).1;
        let (mut edit_box, main_view) = main_view.h_split_top(ROWSIZE);
        let reset_id = self.id("inactive_color_picker");
        let value_id = self.id("inactive_color_value");
        let mut v = self.color_inactive;
        let test = m.do_line_color_picker(
            ui,
            reset_id,
            ROWSIZE,
            FONTSIZE,
            5.0,
            &mut edit_box,
            &localize("Inactive color"),
            &mut v,
            value_id,
            tc::DEFAULT_BACKGROUND_COLOR_INACTIVE,
            false,
            None,
            true,
        );
        self.color_inactive = v;
        {
            let tc = ctx.comps.touch_controls();
            tc.background_color_inactive = unpack_hsla(self.color_inactive);
            if renet_ui::color::hsl_to_rgb(test) != tc.background_color_inactive {
                tc.editing_changes = true;
            }
        }

        let main_view = main_view.h_split_top(ROWGAP).1;
        let (row, main_view) = main_view.h_split_top(ROWSIZE);
        let (label_rect, button) = row.v_split_mid(0.0);
        label(
            ui,
            &label_rect,
            &localize("Direct touch input while ingame"),
            FONTSIZE,
            TEXTALIGN_ML,
        );
        let c = "Direct touch input";
        let modes = [
            localize_ctx("Disabled", c),
            localize_ctx("Active action", c),
            localize_ctx("Aim", c),
            localize_ctx("Relative aim", c),
            localize_ctx("Fire", c),
            localize_ctx("Hook", c),
        ];
        let refs: Vec<&str> = modes.iter().map(String::as_str).collect();
        let old = ctx.comps.touch_controls().direct_touch_ingame;
        let new = ui.do_drop_down(&button, old as i32, &refs, &mut self.ingame_drop_down);
        if new != old as i32 {
            ctx.comps
                .touch_controls()
                .set_direct_touch_ingame(DirectTouchIngameMode::ALL[new as usize]);
        }

        let main_view = main_view.h_split_top(ROWGAP).1;
        let (row, _) = main_view.h_split_top(ROWSIZE);
        let (label_rect, button) = row.v_split_mid(0.0);
        label(
            ui,
            &label_rect,
            &localize("Direct touch input while spectating"),
            FONTSIZE,
            TEXTALIGN_ML,
        );
        let modes = [localize_ctx("Disabled", c), localize_ctx("Aim", c)];
        let refs: Vec<&str> = modes.iter().map(String::as_str).collect();
        let old = ctx.comps.touch_controls().direct_touch_spectate;
        let new = ui.do_drop_down(&button, old as i32, &refs, &mut self.spectate_drop_down);
        if new != old as i32 {
            ctx.comps
                .touch_controls()
                .set_direct_touch_spectate(DirectTouchSpectateMode::ALL[new as usize]);
        }
    }

    /// `RenderPreviewSettings` (the "Preview" tab).
    fn render_preview_settings(
        &mut self,
        m: &mut Menus,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        mut main_view: UiRect,
    ) {
        main_view.h = 600.0 - 40.0 - main_view.y;
        main_view.draw(ui.gfx, m.colors.tabbar_active, Corners::B, 10.0);
        let main_view = main_view.margin(MAINMARGIN);
        let (edit_box, main_view) = main_view.h_split_top(ROWSIZE);
        let main_view = main_view.h_split_top(ROWGAP).1;
        let edit_box = edit_box.v_split_left(edit_box.h).1;
        let (edit_box, button) = edit_box.v_split_right(edit_box.h);
        let edit_box = edit_box.v_margin(5.0);
        label(
            ui,
            &edit_box,
            &localize("Preview visibilities"),
            TITLESIZE,
            TEXTALIGN_MC,
        );
        let help = self.container("preview_help");
        if Self::font_icon_button(ui, help, font_icon::QUESTION, &button) {
            m.popup_message_ex(
                ui.ui,
                &localize("Info"),
                &localize("Preview button visibility while the editor is active."),
                &localize("Ok"),
                POPUP_NONE,
            );
        }

        let (main_view, edit_box) = main_view.h_split_bottom(ROWSIZE);
        let main_view = main_view.h_split_bottom(ROWGAP).0;
        let edit_box = edit_box.v_split_left(MAINMARGIN).1;
        let preview = ctx.comps.touch_controls().preview_all_buttons;
        let id = self.id("preview_all");
        if m.do_button_checkbox(ui, id, &localize("Show all buttons"), preview, &edit_box) != 0 {
            ctx.comps.touch_controls().preview_all_buttons = !preview;
        }
        main_view.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.15),
            Corners::ALL,
            10.0,
        );
        let main_view = main_view.v_margin(MAINMARGIN);
        let mut main_view = main_view.h_margin(ROWGAP);
        let params = ScrollRegionParams {
            scroll_unit: 90.0,
            ..Default::default()
        };
        let mut region = std::mem::take(&mut self.virtual_visibility_scroll_region);
        region.begin(ui, &mut main_view, Some(&params));
        let virtual_visibilities = ctx.comps.touch_controls().virtual_visibilities;
        let names = visibility_names();
        for current in 0..visibility::NUM_VISIBILITIES {
            let (edit_box, rest) = main_view.h_split_top(ROWSIZE + ROWGAP);
            main_view = rest;
            if region.add_rect(&edit_box, false) {
                let edit_box = edit_box.h_split_top(ROWGAP).1;
                let text = if current < visibility::EXTRA_MENU_1 {
                    names[current].clone()
                } else {
                    format!(
                        "{} {}",
                        names[visibility::EXTRA_MENU_1],
                        current - visibility::EXTRA_MENU_1 + 1
                    )
                };
                if m.do_button_checkbox(
                    ui,
                    self.visibility_ids[current],
                    &text,
                    virtual_visibilities[current],
                    &edit_box,
                ) != 0
                {
                    ctx.comps
                        .touch_controls()
                        .reverse_virtual_visibilities(current);
                }
            }
        }
        region.end(ui);
        self.virtual_visibility_scroll_region = region;
    }

    /// `RenderTouchButtonEditor` (the "Buttons" tab).
    fn render_touch_button_editor(
        &mut self,
        m: &mut Menus,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        mut main_view: UiRect,
    ) {
        if !ctx.comps.touch_controls().is_button_editing() {
            self.render_touch_button_browser(m, ui, ctx, main_view);
            return;
        }
        let mut changed = false;
        main_view.h = 600.0 - 40.0 - main_view.y;
        main_view.draw(ui.gfx, m.colors.tabbar_active, Corners::B, 10.0);
        let main_view = main_view.v_margin(MAINMARGIN);
        let main_view = main_view.h_split_top(MAINMARGIN).1;
        let (edit_box, main_view) = main_view.h_split_top(ROWSIZE);
        let (block, functional) =
            main_view.h_split_bottom(2.0 * ROWSIZE + 2.0 * ROWGAP + MAINMARGIN);
        let functional = functional.h_split_top(ROWGAP).1;
        let functional = functional.h_split_bottom(MAINMARGIN).0;

        let (right_button, edit_box) = edit_box.v_split_left(edit_box.w / 3.0);
        let (left_button, middle_button) = edit_box.v_split_mid(0.0);
        let tabs = [
            (ElementType::Layout, "Layout", right_button, Corners::TL),
            (
                ElementType::Visibility,
                "Visibility",
                left_button,
                Corners::NONE,
            ),
            (
                ElementType::Behavior,
                "Behavior",
                middle_button,
                Corners::TR,
            ),
        ];
        for (i, (element, text, rect, corners)) in tabs.into_iter().enumerate() {
            if m.do_button_menu_tab(
                ui,
                self.edit_element_ids[i],
                &localize(text),
                self.edit_element == element,
                &rect,
                corners,
                None,
                None,
                None,
                None,
                5.0,
            ) != 0
            {
                self.edit_element = element;
            }
        }

        block.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.15), Corners::B, 5.0);
        let block = block.h_split_top(ROWGAP).1;
        let block = block.v_margin(SUBMARGIN);
        match self.edit_element {
            ElementType::Layout => changed |= self.render_layout_setting_block(ui, ctx, block),
            ElementType::Visibility => {
                changed |= self.render_visibility_setting_block(m, ui, ctx, block)
            }
            ElementType::Behavior => {
                changed |= self.render_behavior_setting_block(m, ui, ctx, block)
            }
        }

        // Save & Cancel & Hint.
        let (edit_box, functional) = functional.h_split_top(ROWSIZE);
        let button_width = (edit_box.w - SUBMARGIN * 2.0) / 3.0;
        let (left_button, edit_box) = edit_box.v_split_left(button_width);
        let edit_box = edit_box.v_split_left(SUBMARGIN).1;
        let unsaved = ctx.comps.touch_controls().unsaved_changes;
        let id = self.id("confirm");
        if Self::button_menu(
            m,
            ui,
            id,
            &localize("Save changes"),
            if unsaved { 0 } else { 1 },
            &left_button,
            Corners::ALL,
        ) && ctx.comps.touch_controls().unsaved_changes
        {
            let tc = ctx
                .comps
                .touch_controls
                .as_deref_mut()
                .expect("touch_controls");
            self.old_selected_button = tc.selected_button;
            if self.check_cached_settings(m, ui.ui, tc) {
                if let Some(old) = self.old_selected_button {
                    self.save_cached_settings_to_target(tc, ButtonRef::Index(old));
                }
                tc.selected_button = self.old_selected_button;
                tc.editing_changes = true;
                tc.unsaved_changes = false;
            }
        }
        let (left_button, edit_box) = edit_box.v_split_left(button_width);
        let middle_button = edit_box.v_split_left(SUBMARGIN).1;
        if ctx.comps.touch_controls().unsaved_changes {
            ui.text.set_text_color(ColorRgba::new(1.0, 0.0, 0.0, 1.0));
            label(
                ui,
                &left_button,
                &localize("Unsaved changes"),
                14.0,
                TEXTALIGN_MC,
            );
            ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
        }

        let unsaved = ctx.comps.touch_controls().unsaved_changes;
        let id = self.id("cancel");
        if Self::button_menu(
            m,
            ui,
            id,
            &localize("Discard changes"),
            if unsaved { 0 } else { 1 },
            &middle_button,
            Corners::ALL,
        ) && ctx.comps.touch_controls().unsaved_changes
        {
            let tc = ctx
                .comps
                .touch_controls
                .as_deref_mut()
                .expect("touch_controls");
            let sel = tc.selected_button.map(ButtonRef::Index);
            self.cache_all_settings_from_target(tc, sel);
            changed = true;
            tc.unsaved_changes = false;
        }

        // Functional Buttons.
        let functional = functional.h_split_top(ROWGAP).1;
        let (edit_box, _) = functional.h_split_top(ROWSIZE);
        let (left_button, edit_box) = edit_box.v_split_left(button_width);
        let edit_box = edit_box.v_split_left(SUBMARGIN).1;
        let id = self.id("remove");
        if Self::button_menu(
            m,
            ui,
            id,
            &localize("Delete"),
            0,
            &left_button,
            Corners::ALL,
        ) {
            m.popup_confirm(
                ui.ui,
                &localize("Delete button"),
                &localize("Are you sure that you want to delete this button?"),
                &localize("Delete"),
                &localize("Cancel"),
                PopupCallback::TouchDeleteButton,
                POPUP_NONE,
                PopupCallback::Default,
                POPUP_NONE,
            );
        }

        let (left_button, edit_box) = edit_box.v_split_left(button_width);
        let middle_button = edit_box.v_split_left(SUBMARGIN).1;
        let checked = ctx.comps.touch_controls().unsaved_changes;
        let id = self.id("duplicate");
        if Self::button_menu(
            m,
            ui,
            id,
            &localize("Duplicate"),
            if checked { 1 } else { 0 },
            &left_button,
            Corners::ALL,
        ) {
            if checked {
                m.popup_message_ex(
                    ui.ui,
                    &localize("Unsaved changes"),
                    &localize("Please save your changes before duplicating a button."),
                    &localize("Ok"),
                    POPUP_NONE,
                );
            } else {
                let tc = ctx
                    .comps
                    .touch_controls
                    .as_deref_mut()
                    .expect("touch_controls");
                let shown = tc.shown_rect.expect("shown rect");
                let shape = self.cached_shape;
                if self.new_button(m, ui.ui, tc, shown, shape) {
                    self.new_selected_button = tc.selected_button;
                    if let Some(n) = self.new_selected_button {
                        self.save_cached_settings_to_target(tc, ButtonRef::Index(n));
                    }
                    self.update_sample_button(tc);
                    tc.editing_changes = true;
                }
            }
        }

        let id = self.id("deselect");
        if Self::button_menu(
            m,
            ui,
            id,
            &localize("Deselect"),
            0,
            &middle_button,
            Corners::ALL,
        ) {
            let tc = ctx.comps.touch_controls();
            self.old_selected_button = tc.selected_button;
            self.new_selected_button = None;
            if tc.unsaved_changes {
                m.popup_confirm(
                    ui.ui,
                    &localize("Unsaved changes"),
                    &localize("You'll lose unsaved changes after deselecting."),
                    &localize("Deselect"),
                    &localize("Cancel"),
                    PopupCallback::TouchCancelDeselectButton,
                    POPUP_NONE,
                    PopupCallback::Default,
                    POPUP_NONE,
                );
            } else {
                tc.reset_button_pointers();
                tc.unsaved_changes = false;
                self.reset_cached_settings();
            }
        }

        if changed {
            let tc = ctx.comps.touch_controls();
            self.update_sample_button(tc);
        }
    }

    /// `RenderLayoutSettingBlock`.
    fn render_layout_setting_block(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        block: UiRect,
    ) -> bool {
        let mut changed = false;
        let mut block = block;
        let mut pos_rects = [UiRect::default(); 4];
        let inputs = [&self.input_x, &self.input_y, &self.input_w, &self.input_h];
        for (i, input) in inputs.into_iter().enumerate() {
            let (edit_box, rest) = block.h_split_top(ROWSIZE);
            block = rest.h_split_top(ROWGAP).1;
            let (pos, edit_box) = edit_box.v_split_mid(0.0);
            pos_rects[i] = pos;
            if ui.do_clearable_edit_box(&input.0, &edit_box, FONTSIZE, Corners::ALL, &[]) {
                Self::input_pos_function(input, ctx.comps.touch_controls());
                changed = true;
            }
        }
        let r = self.pos_inputs();
        let validated = |ui: &mut UiCtx<'_>, rect: &UiRect, text: &str, valid: bool| {
            if !valid {
                ui.text.set_text_color(ColorRgba::new(1.0, 0.0, 0.0, 1.0));
            }
            label(ui, rect, text, FONTSIZE, TEXTALIGN_ML);
            if !valid {
                ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
            }
        };
        validated(
            ui,
            &pos_rects[0],
            "X:",
            0 <= r.x && r.x + r.w <= BUTTON_SIZE_SCALE,
        );
        validated(
            ui,
            &pos_rects[1],
            "Y:",
            0 <= r.y && r.y + r.h <= BUTTON_SIZE_SCALE,
        );
        validated(
            ui,
            &pos_rects[2],
            &format!("{}:", localize("Width")),
            (BUTTON_SIZE_MINIMUM..=BUTTON_SIZE_MAXIMUM).contains(&r.w),
        );
        validated(
            ui,
            &pos_rects[3],
            &format!("{}:", localize("Height")),
            (BUTTON_SIZE_MINIMUM..=BUTTON_SIZE_MAXIMUM).contains(&r.h),
        );

        let (edit_box, _) = block.h_split_top(ROWSIZE);
        let (left_button, right_button) = edit_box.v_split_mid(0.0);
        let shapes = [
            localize_ctx("Rectangle", "Touch button shape"),
            localize_ctx("Circle", "Touch button shape"),
        ];
        label(
            ui,
            &left_button,
            &format!("{}:", localize("Shape")),
            FONTSIZE,
            TEXTALIGN_ML,
        );
        let refs: Vec<&str> = shapes.iter().map(String::as_str).collect();
        let new_shape = ui.do_drop_down(
            &right_button,
            self.cached_shape as i32,
            &refs,
            &mut self.shape_drop_down,
        );
        if new_shape != self.cached_shape as i32 {
            self.cached_shape = ButtonShape::ALL[new_shape as usize];
            ctx.comps.touch_controls().unsaved_changes = true;
            changed = true;
        }
        changed
    }

    fn label_type_radios(
        m: &Menus,
        ui: &mut UiCtx<'_>,
        ids: [UiId; 3],
        current: LabelType,
        rect: UiRect,
    ) -> LabelType {
        let c = "Touch button label type";
        let names = [
            localize_ctx("Plain", c),
            localize_ctx("Localized", c),
            localize_ctx("Icon", c),
        ];
        let (left, middle) = rect.v_split_left(rect.w / 3.0);
        let (middle, right) = middle.v_split_mid(0.0);
        let mut new = current;
        let rects = [
            (left, Corners::L),
            (middle, Corners::NONE),
            (right, Corners::R),
        ];
        for (i, (r, corners)) in rects.into_iter().enumerate() {
            if Self::button_menu(
                m,
                ui,
                ids[i],
                &names[i],
                (new == LabelType::ALL[i]) as i32,
                &r,
                corners,
            ) {
                new = LabelType::ALL[i];
            }
        }
        new
    }

    /// `RenderBehaviorSettingBlock`.
    fn render_behavior_setting_block(
        &mut self,
        m: &mut Menus,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        block: UiRect,
    ) -> bool {
        let mut changed = false;
        let (edit_box, block) = block.h_split_top(ROWSIZE);
        let mut block = block.h_split_top(ROWGAP).1;
        let (left_button, middle_button) = edit_box.v_split_mid(0.0);
        let (middle_button, right_button) = middle_button.v_split_right(middle_button.h);
        let middle_button = middle_button.v_split_right(ROWGAP).0;
        label(
            ui,
            &left_button,
            &format!("{}:", localize("Behavior type")),
            FONTSIZE,
            TEXTALIGN_ML,
        );
        let c = "Touch button behavior";
        let behaviors = [
            localize_ctx("Bind", c),
            localize_ctx("Bind Toggle", c),
            localize_ctx("Predefined", c),
        ];
        let refs: Vec<&str> = behaviors.iter().map(String::as_str).collect();
        let new = ui.do_drop_down(
            &middle_button,
            self.edit_behavior_type as i32,
            &refs,
            &mut self.behavior_drop_down,
        );
        if new != self.edit_behavior_type as i32 {
            self.edit_behavior_type = BehaviorType::ALL[new as usize];
            if self.edit_behavior_type == BehaviorType::Bind {
                self.behavior_elements[0].update_inputs();
            }
            ctx.comps.touch_controls().unsaved_changes = true;
            changed = true;
        }
        let help = self.container("behavior_help");
        if Self::font_icon_button(ui, help, font_icon::QUESTION, &right_button) {
            let msg = match self.edit_behavior_type {
                BehaviorType::Bind => localize(
                    "Buttons with this behavior execute console commands like regular key binds.",
                ),
                BehaviorType::BindToggle => localize(
                    "Buttons with this behavior cycle between executing one of two or more specified commands.",
                ),
                BehaviorType::Predefined => {
                    localize("Buttons with this behavior execute some predefined actions.")
                }
            };
            m.popup_message_ex(ui.ui, &localize("Info"), &msg, &localize("Ok"), POPUP_NONE);
        }

        match self.edit_behavior_type {
            BehaviorType::Bind => {
                let (edit_box, rest) = block.h_split_top(ROWSIZE);
                block = rest.h_split_top(ROWGAP).1;
                let (left_button, middle_button) = edit_box.v_split_mid(0.0);
                label(
                    ui,
                    &left_button,
                    &format!("{}:", localize("Command")),
                    FONTSIZE,
                    TEXTALIGN_ML,
                );
                if ui.do_clearable_edit_box(
                    &self.behavior_elements[0].input_command,
                    &middle_button,
                    10.0,
                    Corners::ALL,
                    &[],
                ) {
                    self.behavior_elements[0].update_command();
                    ctx.comps.touch_controls().unsaved_changes = true;
                    changed = true;
                }

                let (edit_box, rest) = block.h_split_top(ROWSIZE);
                block = rest.h_split_top(ROWGAP).1;
                let (left_button, middle_button) = edit_box.v_split_mid(0.0);
                label(
                    ui,
                    &left_button,
                    &format!("{}:", localize("Label")),
                    FONTSIZE,
                    TEXTALIGN_ML,
                );
                if ui.do_clearable_edit_box(
                    &self.behavior_elements[0].input_label,
                    &middle_button,
                    10.0,
                    Corners::ALL,
                    &[],
                ) {
                    self.behavior_elements[0].update_label();
                    ctx.comps.touch_controls().unsaved_changes = true;
                    changed = true;
                }

                let (edit_box, _) = block.h_split_top(ROWSIZE);
                let (left_button, middle_button) = edit_box.v_split_mid(0.0);
                label(
                    ui,
                    &left_button,
                    &format!("{}:", localize("Label type")),
                    FONTSIZE,
                    TEXTALIGN_ML,
                );
                let e = &self.behavior_elements[0];
                let new = Self::label_type_radios(
                    m,
                    ui,
                    e.label_type_radios,
                    e.cached_commands.label_type,
                    middle_button,
                );
                if new != self.behavior_elements[0].cached_commands.label_type {
                    changed = true;
                    ctx.comps.touch_controls().unsaved_changes = true;
                    self.behavior_elements[0].cached_commands.label_type = new;
                }
            }
            BehaviorType::Predefined => {
                let (edit_box, rest) = block.h_split_top(ROWSIZE);
                block = rest.h_split_top(ROWGAP).1;
                let (left_button, middle_button) = edit_box.v_split_mid(0.0);
                let (middle_button, right_button) = middle_button.v_split_right(middle_button.h);
                let middle_button = middle_button.v_split_right(ROWGAP).0;
                label(
                    ui,
                    &left_button,
                    &format!("{}:", localize("Type")),
                    FONTSIZE,
                    TEXTALIGN_ML,
                );
                let names = predefined_names();
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                let new = ui.do_drop_down(
                    &middle_button,
                    self.predefined_behavior_type as i32,
                    &refs,
                    &mut self.predefined_drop_down,
                );
                if new != self.predefined_behavior_type as i32 {
                    self.predefined_behavior_type = new as usize;
                    ctx.comps.touch_controls().unsaved_changes = true;
                    changed = true;
                }
                let help = self.container("predefined_help");
                if Self::font_icon_button(ui, help, font_icon::QUESTION, &right_button) {
                    let msg = match self.predefined_behavior_type {
                        0 => localize("Opens the ingame menu immediately when released."),
                        1 => localize(
                            "The extra menu button which toggles visibility of buttons with \"Extra Menu\" visibilities. Also opens the ingame menu on long press.",
                        ),
                        2 => {
                            localize("Opens the emoticon selector (this does not work with binds).")
                        }
                        3 => localize("Opens the spectator menu (this does not work with binds)."),
                        4 => localize(
                            "Swaps the active action (fire and hook) for direct touch input and virtual joysticks.",
                        ),
                        5 => localize("Uses the active action with the current aiming position."),
                        6 => localize("Virtual joystick which uses the active action."),
                        7 => localize("Virtual joystick which only aims without using an action."),
                        8 => localize(
                            "Virtual joystick which only aims and moves the mouse pointer relatively.",
                        ),
                        9 => localize("Virtual joystick which always uses fire."),
                        _ => localize("Virtual joystick which always uses hook."),
                    };
                    m.popup_message_ex(ui.ui, &localize("Info"), &msg, &localize("Ok"), POPUP_NONE);
                }

                if self.predefined_behavior_type != PREDEFINED_EXTRA_MENU {
                    return changed;
                }

                let (edit_box, _) = block.h_split_top(ROWSIZE);
                let (left_button, middle_button) = edit_box.v_split_left(ROWSIZE);
                let dec = self.container("extra_menu_decrease");
                if Self::font_icon_button(ui, dec, font_icon::MINUS, &left_button)
                    && self.cached_extra_menu_number > 0
                {
                    self.cached_extra_menu_number -= 1;
                    ctx.comps.touch_controls().unsaved_changes = true;
                    changed = true;
                }
                let (left_button, middle_button) = middle_button.v_split_right(ROWSIZE);
                label(
                    ui,
                    &left_button,
                    &(self.cached_extra_menu_number + 1).to_string(),
                    FONTSIZE,
                    TEXTALIGN_MC,
                );
                let inc = self.container("extra_menu_increase");
                if Self::font_icon_button(ui, inc, font_icon::PLUS, &middle_button)
                    && self.cached_extra_menu_number < MAX_EXTRA_MENU_NUMBER - 1
                {
                    self.cached_extra_menu_number += 1;
                    ctx.comps.touch_controls().unsaved_changes = true;
                    changed = true;
                }
            }
            BehaviorType::BindToggle => {
                let params = ScrollRegionParams {
                    scroll_unit: 90.0,
                    ..Default::default()
                };
                let thickness = params.scrollbar_thickness;
                let mut region = std::mem::take(&mut self.bind_toggle_scroll_region);
                region.begin(ui, &mut block, Some(&params));
                let gap_color = ColorRgba::new(0.0, 0.0, 0.0, 0.15);
                let mut command_index = 0usize;
                while command_index < self.behavior_elements.len() {
                    let (edit_box, rest) = block.h_split_top(ROWSIZE);
                    block = rest;
                    let mut erased = false;
                    if region.add_rect(&edit_box, false) {
                        edit_box.draw(ui.gfx, gap_color, Corners::T, 5.0);
                        let (edit_box, right_button) = edit_box.v_split_mid(0.0);
                        let right_button = right_button.v_split_left(thickness / 2.0).1;
                        let (middle_button, edit_box) = edit_box.v_split_left(ROWSIZE);
                        let left_button = edit_box.v_split_left(SUBMARGIN).1;
                        label(
                            ui,
                            &left_button,
                            &localize("Add command"),
                            FONTSIZE,
                            TEXTALIGN_ML,
                        );
                        let add = &self.behavior_elements[command_index].bind_toggle_add_buttons;
                        if Self::font_icon_button(ui, add, font_icon::PLUS, &middle_button) {
                            let mut e = BehaviorElements::new();
                            e.update_inputs();
                            self.behavior_elements.insert(command_index, e);
                            changed = true;
                            ctx.comps.touch_controls().unsaved_changes = true;
                        }
                        let (middle_button, right_button) = right_button.v_split_left(ROWSIZE);
                        let left_button = right_button.v_split_left(SUBMARGIN).1;
                        label(
                            ui,
                            &left_button,
                            &localize("Delete command"),
                            FONTSIZE,
                            TEXTALIGN_ML,
                        );
                        let del = &self.behavior_elements[command_index].bind_toggle_delete_buttons;
                        if Self::font_icon_button(ui, del, font_icon::TRASH, &middle_button) {
                            if self.behavior_elements.len() > 2 {
                                let e = &self.behavior_elements[command_index];
                                if ui.ui.check_active_item(e.input_command.id())
                                    || ui.ui.check_active_item(e.input_label.id())
                                {
                                    ui.ui.set_active_item(None);
                                }
                                self.behavior_elements.remove(command_index);
                                erased = true;
                            } else {
                                self.behavior_elements[command_index].reset();
                                ctx.comps.touch_controls().unsaved_changes = true;
                                changed = true;
                            }
                        }
                    }
                    if erased {
                        // `continue` without the rest of the loop body
                        continue;
                    }
                    let (edit_box, rest) = block.h_split_top(ROWGAP);
                    block = rest;
                    if region.add_rect(&edit_box, false) {
                        edit_box.draw(ui.gfx, gap_color, Corners::NONE, 0.0);
                    }
                    let (edit_box, rest) = block.h_split_top(ROWSIZE);
                    block = rest;
                    if region.add_rect(&edit_box, false) {
                        edit_box.draw(ui.gfx, gap_color, Corners::NONE, 0.0);
                        let (left_button, middle_button) = edit_box.v_split_mid(0.0);
                        let middle_button = middle_button.v_split_left(thickness / 2.0).1;
                        label(
                            ui,
                            &left_button,
                            &format!("{}:", localize("Command")),
                            FONTSIZE,
                            TEXTALIGN_ML,
                        );
                        if ui.do_clearable_edit_box(
                            &self.behavior_elements[command_index].input_command,
                            &middle_button,
                            10.0,
                            Corners::ALL,
                            &[],
                        ) {
                            self.behavior_elements[command_index].update_command();
                            ctx.comps.touch_controls().unsaved_changes = true;
                            changed = true;
                        }
                    }
                    let (edit_box, rest) = block.h_split_top(ROWGAP);
                    block = rest;
                    if region.add_rect(&edit_box, false) {
                        edit_box.draw(ui.gfx, gap_color, Corners::NONE, 0.0);
                    }
                    let (edit_box, rest) = block.h_split_top(ROWSIZE);
                    block = rest;
                    if region.add_rect(&edit_box, false) {
                        edit_box.draw(ui.gfx, gap_color, Corners::NONE, 0.0);
                        let (left_button, middle_button) = edit_box.v_split_mid(0.0);
                        let middle_button = middle_button.v_split_left(thickness / 2.0).1;
                        label(
                            ui,
                            &left_button,
                            &format!("{}:", localize("Label")),
                            FONTSIZE,
                            TEXTALIGN_ML,
                        );
                        if ui.do_clearable_edit_box(
                            &self.behavior_elements[command_index].input_label,
                            &middle_button,
                            10.0,
                            Corners::ALL,
                            &[],
                        ) {
                            self.behavior_elements[command_index].update_label();
                            ctx.comps.touch_controls().unsaved_changes = true;
                            changed = true;
                        }
                    }
                    let (edit_box, rest) = block.h_split_top(ROWGAP);
                    block = rest;
                    if region.add_rect(&edit_box, false) {
                        edit_box.draw(ui.gfx, gap_color, Corners::NONE, 0.0);
                    }
                    let (edit_box, rest) = block.h_split_top(ROWSIZE);
                    block = rest;
                    if region.add_rect(&edit_box, false) {
                        edit_box.draw(ui.gfx, gap_color, Corners::B, 5.0);
                        let (left_button, middle_button) = edit_box.v_split_mid(0.0);
                        let middle_button = middle_button.v_split_left(thickness / 2.0).1;
                        label(
                            ui,
                            &left_button,
                            &format!("{}:", localize("Label type")),
                            FONTSIZE,
                            TEXTALIGN_ML,
                        );
                        let e = &self.behavior_elements[command_index];
                        let new = Self::label_type_radios(
                            m,
                            ui,
                            e.label_type_radios,
                            e.cached_commands.label_type,
                            middle_button,
                        );
                        if new
                            != self.behavior_elements[command_index]
                                .cached_commands
                                .label_type
                        {
                            changed = true;
                            ctx.comps.touch_controls().unsaved_changes = true;
                            self.behavior_elements[command_index]
                                .cached_commands
                                .label_type = new;
                        }
                    }
                    block = block.h_split_top(ROWGAP).1;
                    command_index += 1;
                }
                let (edit_box, _) = block.h_split_top(ROWSIZE);
                if region.add_rect(&edit_box, false) {
                    let (middle_button, edit_box) = edit_box.v_split_left(ROWSIZE);
                    let left_button = edit_box.v_split_left(SUBMARGIN).1;
                    label(
                        ui,
                        &left_button,
                        &localize("Add command"),
                        FONTSIZE,
                        TEXTALIGN_ML,
                    );
                    let add = self.container("final_add");
                    if Self::font_icon_button(ui, add, font_icon::PLUS, &middle_button) {
                        self.behavior_elements.push(BehaviorElements::new());
                        changed = true;
                        ctx.comps.touch_controls().unsaved_changes = true;
                    }
                }
                region.end(ui);
                self.bind_toggle_scroll_region = region;
            }
        }
        changed
    }

    /// `RenderVisibilitySettingBlock`.
    fn render_visibility_setting_block(
        &mut self,
        m: &mut Menus,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        mut block: UiRect,
    ) -> bool {
        let mut changed = false;
        let params = ScrollRegionParams {
            scroll_unit: 90.0,
            ..Default::default()
        };
        let thickness = params.scrollbar_thickness;
        let mut region = std::mem::take(&mut self.visibility_scroll_region);
        region.begin(ui, &mut block, Some(&params));
        let names = visibility_names();
        let help_messages = [
            "Player is ingame, i.e. not spectating.",
            "Zoom is allowed on this server.",
            "A vote is currently active.",
            "Dummy is allowed on this server.",
            "Dummy is currently connected.",
            "Player is currently authed in rcon.",
            "Demo player is currently active.",
            "The extra menu with the given number is activated.",
        ];
        let vc = "Touch button visibility preview";
        for current in 0..visibility::NUM_VISIBILITIES {
            let (edit_box, rest) = block.h_split_top(ROWSIZE);
            block = rest.h_split_top(ROWGAP).1;
            if !region.add_rect(&edit_box, false) {
                continue;
            }
            let (label_rect, middle_button) =
                edit_box.v_split_right(edit_box.w / 2.0 + ROWGAP + ROWSIZE);
            let middle_button = middle_button.v_split_left(thickness / 2.0).1;
            let (help_button, middle_button) = middle_button.v_split_left(ROWSIZE);
            let middle_button = middle_button.v_split_left(ROWGAP).1;
            if current <= visibility::EXTRA_MENU_1 {
                let help = localize(help_messages[current]);
                let bc = &self.help_buttons[current];
                if Self::font_icon_button(ui, bc, font_icon::QUESTION, &help_button) {
                    m.popup_message_ex(
                        ui.ui,
                        &localize("Info"),
                        &help,
                        &localize("Ok"),
                        POPUP_NONE,
                    );
                }
            }
            if current < visibility::EXTRA_MENU_1 {
                label(ui, &label_rect, &names[current], FONTSIZE, TEXTALIGN_ML);
            } else {
                let n = current - visibility::EXTRA_MENU_1 + 1;
                label(
                    ui,
                    &label_rect,
                    &format!("{} {n}", names[visibility::EXTRA_MENU_1]),
                    FONTSIZE,
                    TEXTALIGN_ML,
                );
            }
            let (left_button, middle_button) = middle_button.v_split_left(middle_button.w / 3.0);
            let (middle_button, right_button) = middle_button.v_split_mid(0.0);
            let sel = self.visibility_selectors[current];
            let entries = [
                (VisibilityType::Include, "Included", left_button, Corners::L),
                (
                    VisibilityType::Exclude,
                    "Excluded",
                    middle_button,
                    Corners::NONE,
                ),
                (VisibilityType::Ignore, "Ignore", right_button, Corners::R),
            ];
            for (ty, text, rect, corners) in entries {
                if Self::button_menu(
                    m,
                    ui,
                    sel[ty as usize],
                    &localize_ctx(text, vc),
                    (self.cached_visibilities[current] == ty) as i32,
                    &rect,
                    corners,
                ) {
                    self.cached_visibilities[current] = ty;
                    ctx.comps.touch_controls().unsaved_changes = true;
                    changed = true;
                }
            }
        }
        region.end(ui);
        self.visibility_scroll_region = region;
        changed
    }

    /// `RenderTouchButtonBrowser`.
    fn render_touch_button_browser(
        &mut self,
        m: &mut Menus,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        mut main_view: UiRect,
    ) {
        main_view.h = 600.0 - 40.0 - main_view.y;
        main_view.draw(ui.gfx, m.colors.tabbar_active, Corners::B, 10.0);
        let main_view = main_view.margin(MAINMARGIN);
        let (row, main_view) = main_view.h_split_top(ROWSIZE);
        let row = row.v_split_left(row.h).1;
        let (row, right_button) = row.v_split_right(row.h);
        let row = row.v_margin(5.0);
        label(
            ui,
            &row,
            &localize("Button browser"),
            TITLESIZE,
            TEXTALIGN_MC,
        );
        let help = self.container("browser_help");
        if Self::font_icon_button(ui, help, font_icon::QUESTION, &right_button) {
            m.popup_message_ex(
                ui.ui,
                &localize("Info"),
                &localize(
                    "You can select buttons directly in the list below, or long press on a touch button on the screen to select it. You can also move and resize buttons by touch.",
                ),
                &localize("Ok"),
                POPUP_NONE,
            );
        }

        let main_view = main_view.h_split_top(ROWGAP).1;
        let (edit_box, main_view) = main_view.h_split_top(ROWSIZE);
        let (left_button, edit_box) = edit_box.v_split_left((edit_box.w - SUBMARGIN) / 2.0);
        let id = self.id("new_button");
        if Self::button_menu(
            m,
            ui,
            id,
            &localize("New button"),
            0,
            &left_button,
            Corners::ALL,
        ) {
            let tc = ctx
                .comps
                .touch_controls
                .as_deref_mut()
                .expect("touch_controls");
            if self.new_button(
                m,
                ui.ui,
                tc,
                UnitRect::new(0, 0, BUTTON_SIZE_MINIMUM, BUTTON_SIZE_MINIMUM),
                ButtonShape::Rect,
            ) {
                let rect = self.pos_inputs();
                self.reset_cached_settings();
                self.set_pos_inputs(rect);
                if let Some(sel) = tc.selected_button {
                    self.save_cached_settings_to_target(tc, ButtonRef::Index(sel));
                }
                self.update_sample_button(tc);
                self.need_update_preview = true;
                tc.editing_changes = true;
            }
        }
        let middle_button = edit_box.v_split_left(SUBMARGIN).1;
        let id = self.id("select_by_touch");
        if Self::button_menu(
            m,
            ui,
            id,
            &localize("Select button by touch"),
            0,
            &middle_button,
            Corners::ALL,
        ) {
            m.set_active_ui(ui.ui, ctx, false);
        }

        let (main_view, edit_box) = main_view.h_split_bottom(ROWSIZE);
        let main_view = main_view.h_split_bottom(ROWGAP).0;
        let (left_button, edit_box) = edit_box.v_split_left(ROWSIZE);
        icon_font_on(ui);
        label(
            ui,
            &left_button,
            font_icon::MAGNIFYING_GLASS,
            FONTSIZE,
            TEXTALIGN_ML,
        );
        icon_font_off(ui);
        let edit_box = edit_box.v_split_left(SUBMARGIN).1;
        let (left_button, edit_box) = edit_box.v_split_left(edit_box.w / 3.0);
        label(
            ui,
            &left_button,
            &format!("{}:", localize("Search")),
            FONTSIZE,
            TEXTALIGN_ML,
        );
        if ui.do_clearable_edit_box(&self.filter_input, &edit_box, FONTSIZE, Corners::ALL, &[]) {
            self.need_filter = true;
        }

        let main_view = main_view.h_split_top(ROWGAP).1;
        let (edit_box, main_view) = main_view.h_split_top(FONTSIZE / FONTMOD_HEIGHT);
        edit_box.draw(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 0.25), Corners::T, 5.0);
        let edit_box = edit_box
            .v_split_right(self.preview_list_box.scrollbar_width_max())
            .0;
        let edit_box = edit_box.v_split_left(ROWSIZE).1;
        let mut pos_width = edit_box.w * 4.0 / 9.0;
        let button_width = (edit_box.w - pos_width - SUBMARGIN) / 2.0;
        pos_width = (pos_width - SUBMARGIN * 4.0) / 4.0;
        let (label_rect, edit_box) = edit_box.v_split_left(button_width);
        let edit_box = edit_box.v_split_left(SUBMARGIN).1;
        let (command_rect, edit_box) = edit_box.v_split_left(button_width);
        let edit_box = edit_box.v_split_left(SUBMARGIN).1;
        let (right_button, _) = edit_box.v_split_left(button_width);
        let (x, right_button) = right_button.v_split_left(pos_width);
        let right_button = right_button.v_split_left(SUBMARGIN).1;
        let (y, right_button) = right_button.v_split_left(pos_width);
        let right_button = right_button.v_split_left(SUBMARGIN).1;
        let (w, right_button) = right_button.v_split_left(pos_width);
        let right_button = right_button.v_split_left(SUBMARGIN).1;
        let (h, _) = right_button.v_split_left(pos_width);
        let headers = [
            (label_rect, localize("Label")),
            (x, "X".to_owned()),
            (y, "Y".to_owned()),
            (w, localize("Width")),
            (h, localize("Height")),
        ];
        for (index, (rect, text)) in headers.iter().enumerate() {
            if m.do_button_grid_header(
                ui,
                self.sort_header_ids[index],
                "",
                (self.sort_type == SortType::ALL[index]) as i32,
                rect,
                TEXTALIGN_ML,
            ) != 0
                && self.sort_type != SortType::ALL[index]
            {
                self.need_sort = true;
                self.sort_type = SortType::ALL[index];
            }
            label(ui, rect, text, FONTSIZE, TEXTALIGN_ML);
        }
        label(
            ui,
            &command_rect,
            &localize("Command"),
            FONTSIZE,
            TEXTALIGN_ML,
        );

        let tc = ctx
            .comps
            .touch_controls
            .as_deref_mut()
            .expect("touch_controls");
        if self.need_update_preview {
            self.need_update_preview = false;
            tc.update_buttons_visibility_editor();
            self.buttons = (0..tc.touch_buttons.len()).collect();
            self.need_sort = true;
            self.need_filter = true;
        }

        if self.need_filter || self.need_sort {
            if self.need_sort {
                self.need_sort = false;
                self.need_filter = true;
                let buttons = &tc.touch_buttons;
                let sh = &tc.sh;
                let sort_type = self.sort_type;
                let less = |l: &usize, r: &usize| -> bool {
                    let (a, b) = (&buttons[*l], &buttons[*r]);
                    if a.visibility_cached == b.visibility_cached {
                        match sort_type {
                            SortType::Label => {
                                a.behavior.label(sh).label.as_bytes()
                                    < b.behavior.label(sh).label.as_bytes()
                            }
                            SortType::X => a.unit_rect.x < b.unit_rect.x,
                            SortType::Y => a.unit_rect.y < b.unit_rect.y,
                            SortType::W => a.unit_rect.w < b.unit_rect.w,
                            SortType::H => a.unit_rect.h < b.unit_rect.h,
                        }
                    } else {
                        a.visibility_cached
                    }
                };
                self.buttons.sort_by(|l, r| {
                    if less(l, r) {
                        std::cmp::Ordering::Less
                    } else if less(r, l) {
                        std::cmp::Ordering::Greater
                    } else {
                        std::cmp::Ordering::Equal
                    }
                });
            }
            self.mutable_buttons = self.buttons.clone();
            if self.need_filter && !self.filter_input.is_empty() {
                let filter = self.filter_input.string().to_owned();
                self.mutable_buttons.retain(|&i| {
                    let b = &tc.touch_buttons[i];
                    if utf8_find_nocase(
                        b.behavior.label(&tc.sh).label.as_bytes(),
                        filter.as_bytes(),
                    )
                    .is_some()
                    {
                        return true;
                    }
                    let command = determine_touch_button_command_label(b);
                    utf8_find_nocase(command.as_bytes(), filter.as_bytes()).is_some()
                });
            }
            self.need_filter = false;
        }

        if !self.mutable_buttons.is_empty() {
            let n = self.mutable_buttons.len();
            while self.list_item_ids.len() < n {
                self.list_item_ids.push(UiId::new_unique());
            }
            let mut list_box = std::mem::take(&mut self.preview_list_box);
            list_box.set_active(true);
            list_box.do_start(
                ui,
                ROWSIZE,
                n as i32,
                1,
                4,
                self.selected_preview_button_index,
                Some(&main_view),
                true,
                Corners::B,
                false,
            );
            for index in 0..n {
                let b = tc.touch_buttons[self.mutable_buttons[index]].clone();
                let item = list_box.do_next_item(
                    ui,
                    self.list_item_ids[index],
                    self.selected_preview_button_index == index as i32,
                    5.0,
                );
                if !item.visible {
                    continue;
                }
                let edit_box = item.rect;
                let (left_button, edit_box) = edit_box.v_split_left(ROWSIZE);
                icon_font_on(ui);
                label(
                    ui,
                    &left_button,
                    if b.visibility_cached {
                        font_icon::EYE
                    } else {
                        font_icon::EYE_SLASH
                    },
                    FONTSIZE,
                    TEXTALIGN_ML,
                );
                icon_font_off(ui);
                let (left_button, edit_box) = edit_box.v_split_left(label_rect.w);
                let l = b.behavior.label(&tc.sh);
                let props = label_props(left_button.w);
                match l.ty {
                    LabelType::Plain => {
                        ui.do_label(&left_button, &l.label, FONTSIZE, TEXTALIGN_ML, &props);
                    }
                    LabelType::Localized => {
                        ui.do_label(
                            &left_button,
                            &localize(&l.label),
                            FONTSIZE,
                            TEXTALIGN_ML,
                            &props,
                        );
                    }
                    LabelType::Icon => {
                        icon_font_on(ui);
                        ui.do_label(&left_button, &l.label, FONTSIZE, TEXTALIGN_ML, &props);
                        icon_font_off(ui);
                    }
                }
                let edit_box = edit_box.v_split_left(SUBMARGIN).1;
                let (left_button, edit_box) = edit_box.v_split_left(command_rect.w);
                let command = determine_touch_button_command_label(&b);
                ui.do_label(
                    &left_button,
                    &command,
                    FONTSIZE,
                    TEXTALIGN_ML,
                    &label_props(left_button.w),
                );
                let mut edit_box = edit_box;
                for (value, width) in [
                    (b.unit_rect.x, x.w),
                    (b.unit_rect.y, y.w),
                    (b.unit_rect.w, w.w),
                    (b.unit_rect.h, h.w),
                ] {
                    edit_box = edit_box.v_split_left(SUBMARGIN).1;
                    let (left_button, rest) = edit_box.v_split_left(width);
                    edit_box = rest;
                    label(ui, &left_button, &value.to_string(), FONTSIZE, TEXTALIGN_ML);
                }
            }
            self.selected_preview_button_index = list_box.do_end(ui);
            if list_box.was_item_activated() {
                let i = self.mutable_buttons[self.selected_preview_button_index as usize];
                tc.selected_button = Some(i);
                self.cache_all_settings_from_target(tc, Some(ButtonRef::Index(i)));
                tc.unsaved_changes = false;
                self.update_sample_button(tc);
            }
            self.preview_list_box = list_box;
        } else {
            let left_button = main_view.h_margin((main_view.h - (16.0 + 18.0 + 8.0)) / 2.0);
            let (left_button, middle_button) = left_button.h_split_top(16.0);
            let middle_button = middle_button.h_split_top(8.0).1;
            let middle_button = middle_button.v_margin((middle_button.w - 200.0) / 2.0);
            label(
                ui,
                &left_button,
                &localize("No buttons match your filter criteria"),
                16.0,
                TEXTALIGN_MC,
            );
            let id = self.id("reset_filter");
            if Self::button_menu(
                m,
                ui,
                id,
                &localize("Reset filter"),
                0,
                &middle_button,
                Corners::ALL,
            ) {
                self.filter_input.clear();
                self.need_update_preview = true;
            }
        }
    }
}
