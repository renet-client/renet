//! Port of `editor_props.cpp` (`DoProperties`, `DoPropertiesWithState`),
//! the property trackers of `editor_trackers.{h,cpp}` (`CPropTracker` and
//! its subclasses) and the image/sound selection popups of `popups.cpp`.

use std::cell::{Cell, RefCell};

use renet_engine::storage::TYPE_SAVE;
use renet_graphics::{ColorRgba, Corners, LineItem, QuadItem};
use renet_text::{TEXTALIGN_MC, TEXTALIGN_ML};
use renet_ui::{
    BUTTONFLAG_LEFT, EditState, LabelProperties, ListBox, PopupMenuProperties, PopupResult, UiCtx,
    UiId, UiRect, font_icon,
};

use crate::editor::Editor;
use crate::editor_ui::FONT_SIZE_MENU;
use crate::popups::sid;

/// `PROPTYPE_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropType {
    Null,
    Bool,
    Int,
    AngleScroll,
    Color,
    Image,
    Envelope,
    Shift,
    Sound,
    Automapper,
    AutomapperReference,
}

/// `CProperty`. A property without a name ends the list.
#[derive(Clone, Copy, Debug)]
pub struct Property {
    pub name: Option<&'static str>,
    pub value: i32,
    pub type_: PropType,
    pub min: i32,
    pub max: i32,
}

impl Property {
    pub const fn new(name: &'static str, value: i32, type_: PropType, min: i32, max: i32) -> Self {
        Property {
            name: Some(name),
            value,
            type_,
            min,
            max,
        }
    }
}

/// `static int s_aIds[NUM_PROPS]`: the ids of a property list. A property
/// uses up to four ids (`&pIds[i]` and the bytes after it).
pub struct PropIds(Vec<[UiId; 4]>);

impl PropIds {
    pub fn new(n: usize) -> Self {
        PropIds(
            (0..n)
                .map(|_| {
                    [
                        UiId::new_unique(),
                        UiId::new_unique(),
                        UiId::new_unique(),
                        UiId::new_unique(),
                    ]
                })
                .collect(),
        )
    }
}

/// `CEditor::ms_DefaultPropColor`.
const DEFAULT_PROP_COLOR: ColorRgba = ColorRgba::new(1.0, 1.0, 1.0, 0.5);

/// `AUTOMAP_REFERENCE_NAMES`.
pub const AUTOMAP_REFERENCE_NAMES: [&str; 10] = [
    "Game Layer",
    "Hookable",
    "Death",
    "Unhookable",
    "Freeze",
    "Unfreeze",
    "Deep Freeze",
    "Deep Unfreeze",
    "Live Freeze",
    "Live Unfreeze",
];

/// `EShiftDirection`.
pub const SHIFT_LEFT: i32 = 0;
pub const SHIFT_RIGHT: i32 = 1;
pub const SHIFT_UP: i32 = 2;
pub const SHIFT_DOWN: i32 = 3;

thread_local! {
    /// `g_SelectImageSelected`, `g_SelectImageCurrent`.
    static SELECT_IMAGE: Cell<(i32, i32)> = const { Cell::new((-100, -100)) };
    /// `g_SelectSoundSelected`, `g_SelectSoundCurrent`.
    static SELECT_SOUND: Cell<(i32, i32)> = const { Cell::new((-100, -100)) };
    static SELECT_IMAGE_LIST: RefCell<ListBox> = RefCell::new(ListBox::new());
    static SELECT_SOUND_LIST: RefCell<ListBox> = RefCell::new(ListBox::new());
    /// `s_AutomapperConfigSelected`, `s_AutomapperConfigCurrent`.
    static SELECT_AUTOMAPPER_CONFIG: Cell<(i32, i32)> = const { Cell::new((-100, -100)) };
    /// `s_AutomapperReferenceSelected`, `s_AutomapperReferenceCurrent`.
    static SELECT_AUTOMAPPER_REFERENCE: Cell<(i32, i32)> = const { Cell::new((-100, -100)) };
    static SELECT_AUTOMAPPER_CONFIG_LIST: RefCell<ListBox> = RefCell::new(ListBox::new());
    static SELECT_AUTOMAPPER_REFERENCE_LIST: RefCell<ListBox> = RefCell::new(ListBox::new());
}

/// The result of `DoPropertiesWithState`: the edit state, the index of the
/// changed property (-1 for none) and the new value.
#[derive(Clone, Copy, Debug)]
pub struct PropsResult {
    pub state: EditState,
    pub prop: i32,
    pub new_val: i32,
}

impl Editor {
    /// `DoProperties`.
    pub(crate) fn do_properties(
        &mut self,
        ui: &mut UiCtx<'_>,
        tool_box: &mut UiRect,
        props: &[Property],
        ids: &PropIds,
        colors: &[ColorRgba],
    ) -> (i32, i32) {
        let r = self.do_properties_with_state(ui, tool_box, props, ids, colors);
        (r.prop, r.new_val)
    }

    /// `DoPropertiesWithState`.
    pub(crate) fn do_properties_with_state(
        &mut self,
        ui: &mut UiCtx<'_>,
        tool_box: &mut UiRect,
        props: &[Property],
        ids: &PropIds,
        colors: &[ColorRgba],
    ) -> PropsResult {
        let mut change = -1;
        let mut state = EditState::None;
        let mut new_val = 0;

        for (i, prop) in props.iter().enumerate() {
            let Some(name) = prop.name else {
                break;
            };
            let id = ids.0[i];
            let color = colors.get(i).copied().unwrap_or(DEFAULT_PROP_COLOR);

            let slot;
            (slot, *tool_box) = tool_box.h_split_top(13.0);
            let (label, shifter) = slot.v_split_mid(0.0);
            let mut shifter = shifter.h_margin(1.0);
            ui.label(&label, name, 10.0, TEXTALIGN_ML);

            match prop.type_ {
                PropType::Int => {
                    let inc;
                    let dec;
                    (shifter, inc) = shifter.v_split_right(10.0);
                    (dec, shifter) = shifter.v_split_left(10.0);
                    let res = self.ui_do_value_selector(
                        ui,
                        id[0],
                        &shifter,
                        "",
                        prop.value,
                        prop.min,
                        prop.max,
                        1,
                        1.0,
                        Some("Use left mouse button to drag and change the value. Hold shift to be more precise. Right click to edit as text."),
                        false,
                        false,
                        0,
                        Some(color),
                        true,
                    );
                    if res.value != prop.value
                        || (res.state != EditState::None && res.state != EditState::Editing)
                    {
                        new_val = res.value;
                        if res.state != EditState::None {
                            change = i as i32;
                        }
                        state = res.state;
                    }
                    if self.do_button_font_icon(
                        ui,
                        id[1],
                        font_icon::MINUS,
                        0,
                        &dec,
                        BUTTONFLAG_LEFT,
                        Some("Decrease value."),
                        Corners::L,
                        7.0,
                    ) != 0
                    {
                        new_val = (prop.value - 1).clamp(prop.min, prop.max);
                        change = i as i32;
                        state = EditState::OneGo;
                    }
                    if self.do_button_font_icon(
                        ui,
                        id[2],
                        font_icon::PLUS,
                        0,
                        &inc,
                        BUTTONFLAG_LEFT,
                        Some("Increase value."),
                        Corners::R,
                        7.0,
                    ) != 0
                    {
                        new_val = (prop.value + 1).clamp(prop.min, prop.max);
                        change = i as i32;
                        state = EditState::OneGo;
                    }
                }
                PropType::Bool => {
                    let (no, yes) = shifter.v_split_mid(0.0);
                    if self.do_button_ex_default(
                        ui,
                        id[0],
                        "No",
                        i32::from(prop.value == 0),
                        &no,
                        BUTTONFLAG_LEFT,
                        None,
                        Corners::L,
                    ) != 0
                    {
                        new_val = 0;
                        change = i as i32;
                        state = EditState::OneGo;
                    }
                    if self.do_button_ex_default(
                        ui,
                        id[1],
                        "Yes",
                        prop.value,
                        &yes,
                        BUTTONFLAG_LEFT,
                        None,
                        Corners::R,
                    ) != 0
                    {
                        new_val = 1;
                        change = i as i32;
                        state = EditState::OneGo;
                    }
                }
                PropType::AngleScroll => {
                    let inc;
                    let dec;
                    (shifter, inc) = shifter.v_split_right(10.0);
                    (dec, shifter) = shifter.v_split_left(10.0);
                    let shift = ui.input.shift_is_pressed();
                    let step = if shift { 1 } else { 45 };

                    let res = self.ui_do_value_selector(
                        ui,
                        id[0],
                        &shifter,
                        "",
                        prop.value,
                        prop.min,
                        prop.max,
                        step,
                        if shift { 1.0 } else { 10.0 },
                        Some("Use left mouse button to drag and change the value. Hold shift to be more precise. Right click to edit as text."),
                        false,
                        false,
                        0,
                        None,
                        true,
                    );
                    if res.value != prop.value
                        || (res.state != EditState::None && res.state != EditState::Editing)
                    {
                        new_val = res.value;
                        if res.state != EditState::None {
                            change = i as i32;
                        }
                        state = res.state;
                    }
                    if self.do_button_font_icon(
                        ui,
                        id[1],
                        font_icon::MINUS,
                        0,
                        &dec,
                        BUTTONFLAG_LEFT,
                        Some("Decrease value."),
                        Corners::L,
                        7.0,
                    ) != 0
                    {
                        new_val =
                            (((prop.value as f32 / step as f32).ceil() - 1.0) * step as f32) as i32;
                        if new_val < 0 {
                            new_val += 360;
                        }
                        change = i as i32;
                        state = EditState::OneGo;
                    }
                    if self.do_button_font_icon(
                        ui,
                        id[2],
                        font_icon::PLUS,
                        0,
                        &inc,
                        BUTTONFLAG_LEFT,
                        Some("Increase value."),
                        Corners::R,
                        7.0,
                    ) != 0
                    {
                        new_val = (prop.value + step) / step * step % 360;
                        change = i as i32;
                        state = EditState::OneGo;
                    }
                }
                PropType::Color => {
                    let current = renet_ui::color::unpack_alpha_last(prop.value as u32, true);
                    if let Some((new_color, picker_state)) =
                        self.do_color_picker_button(ui, id[0], &shifter, current)
                    {
                        // SetColor
                        let new_value = renet_ui::color::pack_alpha_last(new_color, true) as i32;
                        if new_value != prop.value || picker_state != EditState::Editing {
                            new_val = new_value;
                            if picker_state != EditState::None {
                                change = i as i32;
                            }
                            state = picker_state;
                        }
                    }
                }
                PropType::Image => {
                    let name = if prop.value < 0 {
                        "None".to_owned()
                    } else {
                        self.map().images[prop.value as usize].borrow().name.clone()
                    };

                    if self.do_button_ex_default(
                        ui,
                        id[0],
                        &name,
                        0,
                        &shifter,
                        BUTTONFLAG_LEFT,
                        None,
                        Corners::ALL,
                    ) != 0
                    {
                        let (x, y) = (ui.mouse_x(), ui.mouse_y());
                        self.popup_select_image_invoke(ui, prop.value, x, y);
                    }

                    let result = Self::popup_select_image_result();
                    if result >= -1 {
                        new_val = result;
                        change = i as i32;
                        state = EditState::OneGo;
                    }
                }
                PropType::Shift => {
                    let (left, up) = shifter.v_split_mid(2.0);
                    let (left, s) = left.v_split_left(10.0);
                    let (s, right) = s.v_split_right(10.0);
                    s.draw(
                        ui.gfx,
                        ColorRgba::new(1.0, 1.0, 1.0, 0.5),
                        Corners::NONE,
                        0.0,
                    );
                    ui.label(&s, "X", 10.0, TEXTALIGN_MC);
                    let (up, s) = up.v_split_left(10.0);
                    let (s, down) = s.v_split_right(10.0);
                    s.draw(
                        ui.gfx,
                        ColorRgba::new(1.0, 1.0, 1.0, 0.5),
                        Corners::NONE,
                        0.0,
                    );
                    ui.label(&s, "Y", 10.0, TEXTALIGN_MC);
                    for (k, rect, icon, tooltip, corners, dir) in [
                        (
                            0,
                            left,
                            font_icon::MINUS,
                            "Shift left.",
                            Corners::L,
                            SHIFT_LEFT,
                        ),
                        (
                            3,
                            right,
                            font_icon::PLUS,
                            "Shift right.",
                            Corners::R,
                            SHIFT_RIGHT,
                        ),
                        (1, up, font_icon::MINUS, "Shift up.", Corners::L, SHIFT_UP),
                        (
                            2,
                            down,
                            font_icon::PLUS,
                            "Shift down.",
                            Corners::R,
                            SHIFT_DOWN,
                        ),
                    ] {
                        if self.do_button_font_icon(
                            ui,
                            id[k],
                            icon,
                            0,
                            &rect,
                            BUTTONFLAG_LEFT,
                            Some(tooltip),
                            corners,
                            7.0,
                        ) != 0
                        {
                            new_val = dir;
                            change = i as i32;
                            state = EditState::OneGo;
                        }
                    }
                }
                PropType::Sound => {
                    let name = if prop.value < 0 {
                        "None".to_owned()
                    } else {
                        self.map().sounds[prop.value as usize].borrow().name.clone()
                    };

                    if self.do_button_ex_default(
                        ui,
                        id[0],
                        &name,
                        0,
                        &shifter,
                        BUTTONFLAG_LEFT,
                        None,
                        Corners::ALL,
                    ) != 0
                    {
                        let (x, y) = (ui.mouse_x(), ui.mouse_y());
                        self.popup_select_sound_invoke(ui, prop.value, x, y);
                    }

                    let result = Self::popup_select_sound_result();
                    if result >= -1 {
                        new_val = result;
                        change = i as i32;
                        state = EditState::OneGo;
                    }
                }
                PropType::Automapper => {
                    let name = if prop.value < 0
                        || prop.min < 0
                        || prop.min >= self.map().images.len() as i32
                    {
                        "None".to_owned()
                    } else {
                        self.map().images[prop.min as usize]
                            .borrow()
                            .automapper
                            .config_name(prop.value)
                            .to_owned()
                    };

                    if self.do_button_ex_default(
                        ui,
                        id[0],
                        &name,
                        0,
                        &shifter,
                        BUTTONFLAG_LEFT,
                        None,
                        Corners::ALL,
                    ) != 0
                    {
                        let (x, y) = (ui.mouse_x(), ui.mouse_y());
                        self.popup_select_automapper_config_invoke(ui, prop.value, x, y);
                    }

                    let result = Self::popup_select_automapper_config_result();
                    if result >= -1 {
                        new_val = result;
                        change = i as i32;
                        state = EditState::OneGo;
                    }
                }
                PropType::AutomapperReference => {
                    let name = if prop.value < 0 {
                        "None"
                    } else {
                        AUTOMAP_REFERENCE_NAMES[prop.value as usize]
                    };

                    if self.do_button_ex_default(
                        ui,
                        id[0],
                        name,
                        0,
                        &shifter,
                        BUTTONFLAG_LEFT,
                        None,
                        Corners::ALL,
                    ) != 0
                    {
                        let (x, y) = (ui.mouse_x(), ui.mouse_y());
                        self.popup_select_automapper_reference_invoke(ui, prop.value, x, y);
                    }

                    let result = Self::popup_select_automapper_reference_result();
                    if result >= -1 {
                        new_val = result;
                        change = i as i32;
                        state = EditState::OneGo;
                    }
                }
                PropType::Envelope => {
                    let inc;
                    let dec;
                    (shifter, inc) = shifter.v_split_right(10.0);
                    (dec, shifter) = shifter.v_split_left(10.0);

                    let num_envelopes = self.map().envelopes.len() as i32;
                    let buf = if prop.value <= 0 || prop.value > num_envelopes {
                        "None:".to_owned()
                    } else {
                        let name = self.map().envelopes[(prop.value - 1) as usize]
                            .borrow()
                            .name
                            .clone();
                        if !name.is_empty() {
                            // `char aBuf[8]`
                            let mut b = renet_console::cstr::copy_trunc_str(&format!("{name}:"), 8);
                            if !b.ends_with(':') {
                                b = renet_console::cstr::copy_trunc_str(&b, 7);
                                b.push(':');
                            }
                            b
                        } else {
                            String::new()
                        }
                    };

                    let res = self.ui_do_value_selector(
                        ui,
                        id[0],
                        &shifter,
                        &buf,
                        prop.value,
                        0,
                        num_envelopes,
                        1,
                        1.0,
                        Some("Select envelope."),
                        false,
                        false,
                        Corners::NONE,
                        None,
                        true,
                    );
                    if res.value != prop.value
                        || (res.state != EditState::None && res.state != EditState::Editing)
                    {
                        new_val = res.value;
                        if res.state != EditState::None {
                            change = i as i32;
                        }
                        state = res.state;
                    }
                    if self.do_button_font_icon(
                        ui,
                        id[1],
                        font_icon::MINUS,
                        0,
                        &dec,
                        BUTTONFLAG_LEFT,
                        Some("Select previous envelope."),
                        Corners::L,
                        7.0,
                    ) != 0
                    {
                        new_val = prop.value - 1;
                        change = i as i32;
                        state = EditState::OneGo;
                    }
                    if self.do_button_font_icon(
                        ui,
                        id[2],
                        font_icon::PLUS,
                        0,
                        &inc,
                        BUTTONFLAG_LEFT,
                        Some("Select next envelope."),
                        Corners::R,
                        7.0,
                    ) != 0
                    {
                        new_val = prop.value + 1;
                        change = i as i32;
                        state = EditState::OneGo;
                    }
                }
                PropType::Null => {}
            }
        }

        PropsResult {
            state,
            prop: change,
            new_val,
        }
    }

    /// `PopupSelectImageInvoke`.
    pub(crate) fn popup_select_image_invoke(
        &mut self,
        ui: &mut UiCtx<'_>,
        current: i32,
        x: f32,
        y: f32,
    ) {
        SELECT_IMAGE.with(|s| s.set((-100, current)));
        ui.do_popup_menu(
            sid("s_PopupSelectImageId"),
            x,
            y,
            450.0,
            300.0,
            crate::popups::editor_popup(Editor::popup_select_image),
            PopupMenuProperties::default(),
        );
    }

    /// `PopupSelectImageResult`.
    pub(crate) fn popup_select_image_result() -> i32 {
        SELECT_IMAGE.with(|s| {
            let (selected, _) = s.get();
            if selected == -100 {
                return -100;
            }
            s.set((-100, selected));
            selected
        })
    }

    /// `PopupSelectImage`.
    fn popup_select_image(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        _active: bool,
    ) -> PopupResult {
        let (button_bar, view) = view.v_split_left(150.0);
        let mut image_view = view.margin(10.0);

        let (_, current) = SELECT_IMAGE.with(|s| s.get());
        let mut show_image = current;

        const BUTTON_HEIGHT: f32 = 12.0;
        const BUTTON_MARGIN: f32 = 2.0;

        let n = self.map().images.len();
        let names: Vec<String> = self
            .map()
            .images
            .iter()
            .map(|i| i.borrow().name.clone())
            .collect();
        let item_ids: Vec<UiId> = self.map().images.iter().map(UiId::of).collect();

        let new_selected = SELECT_IMAGE_LIST.with(|lb| {
            let mut lb = lb.borrow_mut();
            lb.do_start(
                ui,
                BUTTON_HEIGHT,
                n as i32 + 1,
                1,
                4,
                current + 1,
                Some(&button_bar),
                false,
                Corners::ALL,
                false,
            );
            lb.do_auto_spacing(BUTTON_MARGIN);

            for i in 0..=n {
                let id = if i == 0 {
                    sid("PopupSelectImage:s_NoneButton")
                } else {
                    item_ids[i - 1]
                };
                let item = lb.do_next_item(ui, id, i as i32 - 1 == current, 3.0);
                if !item.visible {
                    continue;
                }

                if ui.mouse_inside(&item.rect) {
                    show_image = i as i32 - 1;
                }

                let label = item.rect.v_margin(5.0);
                let props = LabelProperties {
                    max_width: label.w,
                    ellipsis_at_end: true,
                    ..Default::default()
                };
                ui.do_label(
                    &label,
                    if i == 0 { "None" } else { &names[i - 1] },
                    FONT_SIZE_MENU,
                    TEXTALIGN_ML,
                    &props,
                );
            }

            lb.do_end(ui) - 1
        });
        if new_selected != current {
            SELECT_IMAGE.with(|s| s.set((new_selected, current)));
        }

        if show_image >= 0 && (show_image as usize) < n {
            if image_view.h < image_view.w {
                image_view.w = image_view.h;
            } else {
                image_view.h = image_view.w;
            }
            let image = self.map().images[show_image as usize].clone();
            let image = image.borrow();
            let max = image.width.max(image.height) as f32;
            image_view.w *= image.width as f32 / max;
            image_view.h *= image.height as f32 / max;
            let gfx = &mut *ui.gfx;
            gfx.texture_set(image.texture);
            gfx.wrap_clamp();
            gfx.quads_begin();
            gfx.quads_draw_tl(&[QuadItem::new(
                image_view.x,
                image_view.y,
                image_view.w,
                image_view.h,
            )]);
            gfx.quads_end();
            gfx.wrap_normal();
        }

        PopupResult::KeepOpen
    }

    /// `PopupSelectSoundInvoke`.
    pub(crate) fn popup_select_sound_invoke(
        &mut self,
        ui: &mut UiCtx<'_>,
        current: i32,
        x: f32,
        y: f32,
    ) {
        SELECT_SOUND.with(|s| s.set((-100, current)));
        ui.do_popup_menu(
            sid("s_PopupSelectSoundId"),
            x,
            y,
            150.0,
            300.0,
            crate::popups::editor_popup(Editor::popup_select_sound),
            PopupMenuProperties::default(),
        );
    }

    /// `PopupSelectSoundResult`.
    pub(crate) fn popup_select_sound_result() -> i32 {
        SELECT_SOUND.with(|s| {
            let (selected, _) = s.get();
            if selected == -100 {
                return -100;
            }
            s.set((-100, selected));
            selected
        })
    }

    /// `PopupSelectSound`.
    fn popup_select_sound(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        _active: bool,
    ) -> PopupResult {
        const BUTTON_HEIGHT: f32 = 12.0;
        const BUTTON_MARGIN: f32 = 2.0;

        let (_, current) = SELECT_SOUND.with(|s| s.get());
        let n = self.map().sounds.len();
        let names: Vec<String> = self
            .map()
            .sounds
            .iter()
            .map(|s| s.borrow().name.clone())
            .collect();
        let item_ids: Vec<UiId> = self.map().sounds.iter().map(UiId::of).collect();

        let new_selected = SELECT_SOUND_LIST.with(|lb| {
            let mut lb = lb.borrow_mut();
            lb.do_start(
                ui,
                BUTTON_HEIGHT,
                n as i32 + 1,
                1,
                4,
                current + 1,
                Some(&view),
                false,
                Corners::ALL,
                false,
            );
            lb.do_auto_spacing(BUTTON_MARGIN);

            for i in 0..=n {
                let id = if i == 0 {
                    sid("PopupSelectSound:s_NoneButton")
                } else {
                    item_ids[i - 1]
                };
                let item = lb.do_next_item(ui, id, i as i32 - 1 == current, 3.0);
                if !item.visible {
                    continue;
                }

                let label = item.rect.v_margin(5.0);
                let props = LabelProperties {
                    max_width: label.w,
                    ellipsis_at_end: true,
                    ..Default::default()
                };
                ui.do_label(
                    &label,
                    if i == 0 { "None" } else { &names[i - 1] },
                    FONT_SIZE_MENU,
                    TEXTALIGN_ML,
                    &props,
                );
            }

            lb.do_end(ui) - 1
        });
        if new_selected != current {
            SELECT_SOUND.with(|s| s.set((new_selected, current)));
        }

        PopupResult::KeepOpen
    }
}

impl Editor {
    /// `PopupSelectAutomapperConfig`.
    fn popup_select_automapper_config(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        _active: bool,
    ) -> PopupResult {
        let Some(layer) = self.map().selected_layer(0) else {
            return PopupResult::CloseCurrent;
        };
        let image = layer.borrow().tiles().map_or(-1, |t| t.image);
        let Some(img) = self.map().images.get(image as usize).cloned() else {
            return PopupResult::CloseCurrent;
        };

        const BUTTON_HEIGHT: f32 = 12.0;
        const BUTTON_MARGIN: f32 = 2.0;

        let (mut view, button) = view.h_split_bottom(BUTTON_HEIGHT);
        if self.do_button_menu_item(
            ui,
            sid("PopupSelectAutomapperConfig:s_ShowDirectoryButton"),
            "Show directory",
            0,
            &button,
            BUTTONFLAG_LEFT,
            Some("Open the directory for automapper rules in the file browser."),
        ) != 0
        {
            let storage = self.map().shared.env.storage.clone();
            let path = storage.get_complete_path(TYPE_SAVE, "editor/automap");
            storage.create_folder("editor", TYPE_SAVE);
            storage.create_folder("editor/automap", TYPE_SAVE);
            self.client().view_file(&path);
        }

        let button;
        (view, button) = view.h_split_bottom(5.0);
        ui.gfx.texture_clear();
        ui.gfx.lines_begin();
        ui.gfx.lines_draw(&[LineItem::new(
            button.x,
            button.y + button.h / 2.0,
            button.x + button.w,
            button.y + button.h / 2.0,
        )]);
        ui.gfx.lines_end();

        let (_, current) = SELECT_AUTOMAPPER_CONFIG.with(|s| s.get());
        let img = img.borrow();
        let automapper = &img.automapper;
        let n = automapper.config_names_num();

        let new_selected = SELECT_AUTOMAPPER_CONFIG_LIST.with(|lb| {
            let mut lb = lb.borrow_mut();
            lb.do_start(
                ui,
                BUTTON_HEIGHT,
                n + 1,
                1,
                4,
                current + 1,
                Some(&view),
                false,
                Corners::ALL,
                false,
            );
            lb.set_scrollbar_width(15.0);
            lb.do_auto_spacing(BUTTON_MARGIN);

            for i in 0..n + 1 {
                let id = if i == 0 {
                    sid("PopupSelectAutomapperConfig:s_NoneButton")
                } else {
                    UiId::of(automapper.config_name_ref(i as usize - 1))
                };
                let item = lb.do_next_item(ui, id, i - 1 == current, 3.0);
                if !item.visible {
                    continue;
                }

                let label = item.rect.v_margin(5.0);
                let props = LabelProperties {
                    max_width: label.w,
                    ellipsis_at_end: true,
                    ..Default::default()
                };
                ui.do_label(
                    &label,
                    if i == 0 {
                        "None"
                    } else {
                        automapper.config_name(i - 1)
                    },
                    FONT_SIZE_MENU,
                    TEXTALIGN_ML,
                    &props,
                );
            }

            lb.do_end(ui) - 1
        });
        if new_selected != current {
            SELECT_AUTOMAPPER_CONFIG.with(|s| s.set((new_selected, current)));
        }

        PopupResult::KeepOpen
    }

    /// `PopupSelectAutomapperConfigInvoke`.
    pub(crate) fn popup_select_automapper_config_invoke(
        &mut self,
        ui: &mut UiCtx<'_>,
        current: i32,
        x: f32,
        y: f32,
    ) {
        SELECT_AUTOMAPPER_CONFIG.with(|s| s.set((-100, current)));
        let image = self
            .map()
            .selected_layer(0)
            .and_then(|l| l.borrow().tiles().map(|t| t.image))
            .unwrap_or(-1);
        let num = self
            .map()
            .images
            .get(image as usize)
            .map_or(0, |i| i.borrow().automapper.config_names_num());
        let item_count = (num + 1).min(10) as f32; // +1 for None-entry
        // Width for buttons is 120, 15 is the scrollbar width, 2 is the margin between both.
        ui.do_popup_menu(
            sid("s_PopupSelectAutomapperConfigId"),
            x,
            y,
            120.0 + 15.0 + 2.0,
            10.0 + 12.0 * item_count + 2.0 * (item_count - 1.0) + 5.0 + 12.0,
            crate::popups::editor_popup(Editor::popup_select_automapper_config),
            PopupMenuProperties::default(),
        );
    }

    /// `PopupSelectAutomapperConfigResult`.
    pub(crate) fn popup_select_automapper_config_result() -> i32 {
        SELECT_AUTOMAPPER_CONFIG.with(|s| {
            let (selected, _) = s.get();
            if selected == -100 {
                return -100;
            }
            s.set((-100, selected));
            selected
        })
    }

    /// `PopupSelectAutomapperReference`.
    fn popup_select_automapper_reference(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        _active: bool,
    ) -> PopupResult {
        const BUTTON_HEIGHT: f32 = 12.0;
        const BUTTON_MARGIN: f32 = 2.0;

        let (_, current) = SELECT_AUTOMAPPER_REFERENCE.with(|s| s.get());
        let n = AUTOMAP_REFERENCE_NAMES.len() as i32;

        let new_selected = SELECT_AUTOMAPPER_REFERENCE_LIST.with(|lb| {
            let mut lb = lb.borrow_mut();
            lb.do_start(
                ui,
                BUTTON_HEIGHT,
                n + 1,
                1,
                4,
                current + 1,
                Some(&view),
                false,
                Corners::ALL,
                false,
            );
            lb.do_auto_spacing(BUTTON_MARGIN);

            for i in 0..n + 1 {
                let id = if i == 0 {
                    sid("PopupSelectAutomapperReference:s_NoneButton")
                } else {
                    UiId::of(&AUTOMAP_REFERENCE_NAMES[i as usize - 1])
                };
                let item = lb.do_next_item(ui, id, i - 1 == current, 3.0);
                if !item.visible {
                    continue;
                }

                let label = item.rect.v_margin(5.0);
                let props = LabelProperties {
                    max_width: label.w,
                    ellipsis_at_end: true,
                    ..Default::default()
                };
                ui.do_label(
                    &label,
                    if i == 0 {
                        "None"
                    } else {
                        AUTOMAP_REFERENCE_NAMES[i as usize - 1]
                    },
                    FONT_SIZE_MENU,
                    TEXTALIGN_ML,
                    &props,
                );
            }

            lb.do_end(ui) - 1
        });
        if new_selected != current {
            SELECT_AUTOMAPPER_REFERENCE.with(|s| s.set((new_selected, current)));
        }

        PopupResult::KeepOpen
    }

    /// `PopupSelectAutomapperReferenceInvoke`.
    pub(crate) fn popup_select_automapper_reference_invoke(
        &mut self,
        ui: &mut UiCtx<'_>,
        current: i32,
        x: f32,
        y: f32,
    ) {
        SELECT_AUTOMAPPER_REFERENCE.with(|s| s.set((-100, current)));
        // Width for buttons is 120, 15 is the scrollbar width, 2 is the margin between both.
        ui.do_popup_menu(
            sid("s_PopupSelectAutomapperReferenceId"),
            x,
            y,
            120.0 + 15.0 + 2.0,
            26.0 + 14.0 * AUTOMAP_REFERENCE_NAMES.len() as f32 + 1.0,
            crate::popups::editor_popup(Editor::popup_select_automapper_reference),
            PopupMenuProperties::default(),
        );
    }

    /// `PopupSelectAutomapperReferenceResult`.
    pub(crate) fn popup_select_automapper_reference_result() -> i32 {
        SELECT_AUTOMAPPER_REFERENCE.with(|s| {
            let (selected, _) = s.get();
            if selected == -100 {
                return -100;
            }
            s.set((-100, selected));
            selected
        })
    }
}

// ---------------------------------------------------------------------------
// Trackers

/// The state of `CPropTracker<T, E>`; `T` (the tracked object, `m_pObject`)
/// is kept by the users of the tracker.
#[derive(Clone, Copy, Debug)]
pub struct PropTracker {
    pub original_value: i32,
    pub original_layer_index: i32,
    pub original_group_index: i32,
    pub current_layer_index: i32,
    pub current_group_index: i32,
    pub tracking: bool,
}

impl Default for PropTracker {
    fn default() -> Self {
        PropTracker {
            original_value: 0,
            original_layer_index: -1,
            original_group_index: -1,
            current_layer_index: -1,
            current_group_index: -1,
            tracking: false,
        }
    }
}

impl PropTracker {
    /// `Begin`: returns whether tracking started (`OnStart` is due).
    /// `group`/`layer` are the default indices when the caller passes -1
    /// (`CPropTrackerHelper`); `value` is `PropToValue(Prop)`, evaluated after
    /// the indices are set.
    pub fn begin(
        &mut self,
        prop: i32,
        state: EditState,
        group: i32,
        layer: i32,
        value: impl FnOnce(&PropTracker) -> i32,
    ) -> bool {
        if self.tracking || prop == -1 {
            return false;
        }
        self.original_group_index = group;
        self.original_layer_index = layer;
        self.current_group_index = self.original_group_index;
        self.current_layer_index = self.original_layer_index;

        let v = value(self);
        if state == EditState::Start || state == EditState::OneGo {
            self.tracking = true;
            self.original_value = v;
            return true;
        }
        false
    }

    /// `End`: returns the value for `OnEnd` when it is due. `end_checker`
    /// is `EndChecker(Prop, Value)` (defaults to `Value != m_OriginalValue`).
    pub fn end(
        &mut self,
        prop: i32,
        state: EditState,
        group: i32,
        layer: i32,
        value: impl FnOnce(&PropTracker) -> i32,
        end_checker: impl FnOnce(&PropTracker, i32) -> bool,
    ) -> Option<i32> {
        if !self.tracking || prop == -1 {
            return None;
        }
        self.current_group_index = group;
        self.current_layer_index = layer;

        if state == EditState::End || state == EditState::OneGo {
            self.tracking = false;
            let v = value(self);
            if end_checker(self, v) {
                return Some(v);
            }
        }
        None
    }
}
