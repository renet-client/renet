//! `CUi` (`game/client/ui.{h,cpp}`): hot/active item tracking, mouse,
//! touch and hotkey state, clipping, labels, buttons, edit boxes, value
//! selectors, scrollbars and the small render helpers.
//!
//! [`Ui`] holds the state that lives across frames. Widgets are drawn
//! through a [`UiCtx`], which borrows the UI together with the graphics
//! frontend, the text renderer, the input and the client clock for a frame
//! (the original reaches them through the kernel).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use renet_graphics::math::PI;
use renet_graphics::{ColorRgba, Corners, FreeformItem, Graphics, Vec2};
use renet_text::{
    DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, FontPreset, TEXT_RENDER_FLAG_NO_OVERSIZE,
    TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT, TEXT_RENDER_FLAG_NO_X_BEARING,
    TEXT_RENDER_FLAG_NO_Y_BEARING, TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH, TEXTALIGN_BOTTOM,
    TEXTALIGN_CENTER, TEXTALIGN_MASK_HORIZONTAL, TEXTALIGN_MASK_VERTICAL, TEXTALIGN_MC,
    TEXTALIGN_MIDDLE, TEXTALIGN_ML, TEXTALIGN_MR, TEXTALIGN_RIGHT, TEXTALIGN_TL,
    TEXTFLAG_ELLIPSIS_AT_END, TEXTFLAG_RENDER, TEXTFLAG_STOP_AT_END, TextColorSplit, TextCursor,
    TextRender,
};

use crate::anim::{UiAnimConfig, UiAnimState};
use crate::color::multiply;
use crate::elements::{CachedText, UiElement, UiElementData, UiElementRect};
use crate::id::UiId;
use crate::input::{CursorType, FLAG_PRESS, FLAG_RELEASE, InputEvent, UiClient, UiInput, keys};
use crate::line_input::{InputPriority, LineInput, LineInputNumber};
use crate::popups::PopupMenuEntry;
use crate::rect::UiRect;
use crate::tooltips::{Tooltip, Tooltips};
use crate::util::{
    absolute, clampf, direction, dot, maxf, minf, normalize, round_to_int, str_time_hours, vmul,
};

/// `TOOLTIP_FONTSIZE`.
pub(crate) const TOOLTIP_FONTSIZE: f32 = 14.0;

/// `CUi::ms_FontmodHeight`.
pub const FONTMOD_HEIGHT: f32 = 0.8;

/// `FontIcon::*` glyphs of the icon font used by the UI.
pub mod font_icon {
    //! `src/engine/font_icons.h` (`FontIcon::*`): Font Awesome code points.
    pub const ARROW_ROTATE_LEFT: &str = "\u{F0E2}";
    pub const ARROW_ROTATE_RIGHT: &str = "\u{F01E}";
    pub const ARROW_UP_RIGHT_FROM_SQUARE: &str = "\u{F08E}";
    pub const ARROWS_LEFT_RIGHT: &str = "\u{F337}";
    pub const ARROWS_ROTATE: &str = "\u{F021}";
    pub const ARROWS_UP_DOWN: &str = "\u{F07D}";
    pub const BACKWARD: &str = "\u{F04A}";
    pub const BACKWARD_FAST: &str = "\u{F049}";
    pub const BACKWARD_STEP: &str = "\u{F048}";
    pub const BAN: &str = "\u{F05E}";
    pub const BOOKMARK: &str = "\u{F02E}";
    pub const BORDER_ALL: &str = "\u{F84C}";
    pub const BRUSH: &str = "\u{F55D}";
    pub const CAMERA: &str = "\u{F030}";
    pub const CHEVRON_DOWN: &str = "\u{F078}";
    pub const CHEVRON_LEFT: &str = "\u{F053}";
    pub const CHEVRON_RIGHT: &str = "\u{F054}";
    pub const CHEVRON_UP: &str = "\u{F077}";
    pub const CIRCLE: &str = "\u{F111}";
    pub const CIRCLE_CHEVRON_DOWN: &str = "\u{F13A}";
    pub const CIRCLE_PLAY: &str = "\u{F144}";
    pub const CLAPPERBOARD: &str = "\u{E131}";
    pub const COMMENT: &str = "\u{F075}";
    pub const COMMENT_SLASH: &str = "\u{F4B3}";
    pub const COPY: &str = "\u{F0C5}";
    pub const DICE_FIVE: &str = "\u{F523}";
    pub const DICE_FOUR: &str = "\u{F524}";
    pub const DICE_ONE: &str = "\u{F525}";
    pub const DICE_SIX: &str = "\u{F526}";
    pub const DICE_THREE: &str = "\u{F527}";
    pub const DICE_TWO: &str = "\u{F528}";
    pub const EARTH_AMERICAS: &str = "\u{F57D}";
    pub const ELLIPSIS: &str = "\u{F141}";
    pub const EYE: &str = "\u{F06E}";
    pub const EYE_DROPPER: &str = "\u{F1FB}";
    pub const EYE_SLASH: &str = "\u{F070}";
    pub const FILE: &str = "\u{F15B}";
    pub const FILM: &str = "\u{F008}";
    pub const FLAG_CHECKERED: &str = "\u{F11E}";
    pub const FOLDER: &str = "\u{F07B}";
    pub const FOLDER_OPEN: &str = "\u{F07C}";
    pub const FOLDER_TREE: &str = "\u{F802}";
    pub const FORWARD: &str = "\u{F04E}";
    pub const FORWARD_FAST: &str = "\u{F050}";
    pub const FORWARD_STEP: &str = "\u{F051}";
    pub const GEAR: &str = "\u{F013}";
    pub const HEART: &str = "\u{F004}";
    pub const HEART_CRACK: &str = "\u{F7A9}";
    pub const HOUSE: &str = "\u{F015}";
    pub const IMAGE: &str = "\u{F03E}";
    pub const INFO: &str = "\u{F129}";
    pub const KEY: &str = "\u{F084}";
    pub const KEYBOARD: &str = "\u{2328}";
    pub const LAYER_GROUP: &str = "\u{F5FD}";
    pub const LIST_UL: &str = "\u{F0CA}";
    pub const LOCK: &str = "\u{F023}";
    pub const MAGNIFYING_GLASS: &str = "\u{F002}";
    pub const MAP: &str = "\u{F279}";
    pub const MUSIC: &str = "\u{F001}";
    pub const NETWORK_WIRED: &str = "\u{F6FF}";
    pub const NEWSPAPER: &str = "\u{F1EA}";
    pub const PAUSE: &str = "\u{F04C}";
    pub const PEN_TO_SQUARE: &str = "\u{F044}";
    pub const PENCIL: &str = "\u{F303}";
    pub const PLAY: &str = "\u{F04B}";
    pub const QUESTION: &str = "?";
    pub const POWER_OFF: &str = "\u{F011}";
    pub const REDO: &str = "\u{F2F9}";
    pub const RIGHT_FROM_BRACKET: &str = "\u{F2F5}";
    pub const RIGHT_TO_BRACKET: &str = "\u{F2F6}";
    pub const SLASH: &str = "\u{F715}";
    pub const SORT_DOWN: &str = "\u{F0DD}";
    pub const SORT_UP: &str = "\u{F0DE}";
    pub const SQUARE_MINUS: &str = "\u{F146}";
    pub const MINUS: &str = "-";
    pub const PLUS: &str = "+";
    pub const SQUARE_PLUS: &str = "\u{F0FE}";
    pub const STAR: &str = "\u{F005}";
    pub const STOP: &str = "\u{F04D}";
    pub const TERMINAL: &str = "\u{F120}";
    pub const TRASH: &str = "\u{F1F8}";
    pub const TRIANGLE_EXCLAMATION: &str = "\u{F071}";
    pub const UNDO: &str = "\u{F2EA}";
    pub const USER: &str = "\u{F007}";
    pub const VIDEO: &str = "\u{F03D}";
    pub const XMARK: &str = "\u{F00D}";
}

/// `EEditState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditState {
    #[default]
    None,
    Start,
    Editing,
    End,
    OneGo,
}

/// `SEditResult<T>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditResult<T> {
    pub state: EditState,
    pub value: T,
}

/// `IScrollbarScale`.
pub trait ScrollbarScale {
    fn to_relative(&self, absolute_value: i32, min: i32, max: i32) -> f32;
    fn to_absolute(&self, relative_value: f32, min: i32, max: i32) -> i32;
}

/// `CLinearScrollbarScale`.
#[derive(Clone, Copy, Debug, Default)]
pub struct LinearScrollbarScale;

impl ScrollbarScale for LinearScrollbarScale {
    fn to_relative(&self, absolute_value: i32, min: i32, max: i32) -> f32 {
        absolute_value.wrapping_sub(min) as f32 / max.wrapping_sub(min) as f32
    }
    fn to_absolute(&self, relative_value: f32, min: i32, max: i32) -> i32 {
        round_to_int(relative_value * max.wrapping_sub(min) as f32 + min as f32 + 0.1)
    }
}

/// `CLogarithmicScrollbarScale`.
#[derive(Clone, Copy, Debug)]
pub struct LogarithmicScrollbarScale {
    min_adjustment: i32,
}

impl LogarithmicScrollbarScale {
    pub const fn new(min_adjustment: i32) -> Self {
        // must be at least 1 to support Min == 0 with logarithm
        LogarithmicScrollbarScale {
            min_adjustment: if min_adjustment < 1 {
                1
            } else {
                min_adjustment
            },
        }
    }
}

impl ScrollbarScale for LogarithmicScrollbarScale {
    fn to_relative(&self, mut absolute_value: i32, mut min: i32, mut max: i32) -> f32 {
        if min < self.min_adjustment {
            absolute_value += self.min_adjustment;
            min += self.min_adjustment;
            max += self.min_adjustment;
        }
        // std::log(int) is the double overload
        let den = ((max as f64).ln() - (min as f64).ln()) as f32;
        (((absolute_value as f64).ln() - (min as f64).ln()) / den as f64) as f32
    }
    fn to_absolute(&self, relative_value: f32, mut min: i32, mut max: i32) -> i32 {
        let mut result_adjustment = 0;
        if min < self.min_adjustment {
            min += self.min_adjustment;
            max += self.min_adjustment;
            result_adjustment = -self.min_adjustment;
        }
        let v = (relative_value as f64 * ((max as f64).ln() - (min as f64).ln())
            + (min as f64).ln())
        .exp();
        round_to_int(v as f32) + result_adjustment
    }
}

/// `CUi::ms_LinearScrollbarScale`.
pub const LINEAR_SCROLLBAR_SCALE: LinearScrollbarScale = LinearScrollbarScale;
/// `CUi::ms_LogarithmicScrollbarScale`.
pub const LOGARITHMIC_SCROLLBAR_SCALE: LogarithmicScrollbarScale =
    LogarithmicScrollbarScale::new(25);

/// `IButtonColorFunction`.
pub trait ButtonColorFunction {
    fn color(&self, active: bool, hovered: bool) -> ColorRgba;
}

/// `CDarkButtonColorFunction`.
#[derive(Clone, Copy, Debug, Default)]
pub struct DarkButtonColorFunction;
impl ButtonColorFunction for DarkButtonColorFunction {
    fn color(&self, active: bool, hovered: bool) -> ColorRgba {
        if active {
            ColorRgba::new(0.15, 0.15, 0.15, 0.25)
        } else if hovered {
            ColorRgba::new(0.5, 0.5, 0.5, 0.25)
        } else {
            ColorRgba::new(0.0, 0.0, 0.0, 0.25)
        }
    }
}

/// `CLightButtonColorFunction`.
#[derive(Clone, Copy, Debug, Default)]
pub struct LightButtonColorFunction;
impl ButtonColorFunction for LightButtonColorFunction {
    fn color(&self, active: bool, hovered: bool) -> ColorRgba {
        if active {
            ColorRgba::new(1.0, 1.0, 1.0, 0.4)
        } else if hovered {
            ColorRgba::new(1.0, 1.0, 1.0, 0.6)
        } else {
            ColorRgba::new(1.0, 1.0, 1.0, 0.5)
        }
    }
}

/// `CScrollBarColorFunction`.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScrollBarColorFunction;
impl ButtonColorFunction for ScrollBarColorFunction {
    fn color(&self, active: bool, hovered: bool) -> ColorRgba {
        if active {
            ColorRgba::new(0.9, 0.9, 0.9, 1.0)
        } else if hovered {
            ColorRgba::new(1.0, 1.0, 1.0, 1.0)
        } else {
            ColorRgba::new(0.8, 0.8, 0.8, 1.0)
        }
    }
}

/// `SLabelProperties`.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelProperties {
    pub max_width: f32,
    pub stop_at_end: bool,
    pub ellipsis_at_end: bool,
    pub enable_width_check: bool,
    pub minimum_font_size: f32,
    pub color_splits: Vec<TextColorSplit>,
    pub tooltip_id: Option<UiId>,
}

impl Default for LabelProperties {
    fn default() -> Self {
        LabelProperties {
            max_width: -1.0,
            stop_at_end: false,
            ellipsis_at_end: false,
            enable_width_check: true,
            minimum_font_size: 5.0,
            color_splits: Vec::new(),
            tooltip_id: None,
        }
    }
}

impl LabelProperties {
    /// `SetColor`: one color split over the whole text.
    pub fn set_color(&mut self, color: ColorRgba) {
        self.color_splits.clear();
        self.color_splits.push(TextColorSplit::new(0, -1, color));
    }
}

/// `CLabelResult`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LabelResult {
    pub truncated: bool,
}

/// `EButtonFlags`.
pub const BUTTONFLAG_NONE: u32 = 0;
pub const BUTTONFLAG_LEFT: u32 = 1 << 0;
pub const BUTTONFLAG_RIGHT: u32 = 1 << 1;
pub const BUTTONFLAG_MIDDLE: u32 = 1 << 2;
pub const BUTTONFLAG_ALL: u32 = BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT | BUTTONFLAG_MIDDLE;

/// `SMenuButtonProperties`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuButtonProperties {
    pub checked: i32,
    pub hint_requires_string_check: bool,
    pub hint_can_change_position_or_size: bool,
    pub use_icon_font: bool,
    pub show_drop_down_icon: bool,
    pub corners: i32,
    pub rounding: f32,
    pub font_factor: f32,
    pub color: ColorRgba,
    pub flags: u32,
}

impl Default for MenuButtonProperties {
    fn default() -> Self {
        MenuButtonProperties {
            checked: 0,
            hint_requires_string_check: false,
            hint_can_change_position_or_size: false,
            use_icon_font: false,
            show_drop_down_icon: false,
            corners: Corners::ALL,
            rounding: 5.0,
            font_factor: 0.0,
            color: ColorRgba::new(1.0, 1.0, 1.0, 0.5),
            flags: BUTTONFLAG_LEFT,
        }
    }
}

/// `SValueSelectorProperties`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValueSelectorProperties {
    pub use_scroll: bool,
    pub step: i64,
    pub scale: f32,
    pub is_hex: bool,
    pub hex_prefix: i32,
    pub color: ColorRgba,
}

impl Default for ValueSelectorProperties {
    fn default() -> Self {
        ValueSelectorProperties {
            use_scroll: true,
            step: 1,
            scale: 1.0,
            is_hex: false,
            hex_prefix: 6,
            color: ColorRgba::new(0.0, 0.0, 0.0, 0.4),
        }
    }
}

/// Semantic UI sound effect event emitted during a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiSoundKind {
    Hover,
    Activate,
    Checkbox,
    Adjust,
    Open,
    Close,
    Focus,
    Tab,
}

/// `SProgressSpinnerProperties`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProgressSpinnerProperties {
    /// Between 0 and 1, or negative for indeterminate progress.
    pub progress: f32,
    pub color: ColorRgba,
    pub segments: i32,
}

impl Default for ProgressSpinnerProperties {
    fn default() -> Self {
        ProgressSpinnerProperties {
            progress: -1.0,
            color: ColorRgba::new(1.0, 1.0, 1.0, 1.0),
            segments: 64,
        }
    }
}

/// `CUi::EHotkey`.
pub const HOTKEY_ENTER: u32 = 1 << 0;
pub const HOTKEY_ESCAPE: u32 = 1 << 1;
pub const HOTKEY_UP: u32 = 1 << 2;
pub const HOTKEY_DOWN: u32 = 1 << 3;
pub const HOTKEY_LEFT: u32 = 1 << 4;
pub const HOTKEY_RIGHT: u32 = 1 << 5;
pub const HOTKEY_DELETE: u32 = 1 << 6;
pub const HOTKEY_TAB: u32 = 1 << 7;
pub const HOTKEY_SCROLL_UP: u32 = 1 << 8;
pub const HOTKEY_SCROLL_DOWN: u32 = 1 << 9;
pub const HOTKEY_PAGE_UP: u32 = 1 << 10;
pub const HOTKEY_PAGE_DOWN: u32 = 1 << 11;
pub const HOTKEY_HOME: u32 = 1 << 12;
pub const HOTKEY_END: u32 = 1 << 13;

/// `CUi::SCROLLBAR_OPTION_*`.
pub const SCROLLBAR_OPTION_INFINITE: u32 = 1 << 0;
pub const SCROLLBAR_OPTION_NOCLAMPVALUE: u32 = 1 << 1;
pub const SCROLLBAR_OPTION_MULTILINE: u32 = 1 << 2;
pub const SCROLLBAR_OPTION_DELAYUPDATE: u32 = 1 << 3;

/// The config variables the UI reads and writes (`g_Config.m_Ui*`,
/// `m_ClBackButton*`); the client keeps them in sync with its config.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiConfig {
    pub ui_mousesens: i32,
    pub ui_controller_sens: i32,
    pub ui_smooth_scroll_time: i32,
    pub cl_back_button: i32,
    pub cl_back_button_x: i32,
    pub cl_back_button_y: i32,
}

impl Default for UiConfig {
    fn default() -> Self {
        UiConfig {
            ui_mousesens: 200,
            ui_controller_sens: 100,
            ui_smooth_scroll_time: 500,
            cl_back_button: if cfg!(target_os = "ios") { 1 } else { 0 },
            cl_back_button_x: 5000,
            cl_back_button_y: 5000,
        }
    }
}

/// `CUi::CTouchState`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchState {
    secondary_pressed_next: bool,
    secondary_activation_time: f32,
    secondary_activation_delta: Vec2,
    pub any_pressed: bool,
    pub primary_pressed: bool,
    pub secondary_pressed: bool,
    pub primary_position: Vec2,
    pub primary_delta: Vec2,
    pub scroll_amount: Vec2,
}

impl Default for TouchState {
    fn default() -> Self {
        TouchState {
            secondary_pressed_next: false,
            secondary_activation_time: 0.0,
            secondary_activation_delta: Vec2::new(0.0, 0.0),
            any_pressed: false,
            primary_pressed: false,
            secondary_pressed: false,
            primary_position: Vec2::new(-1.0, -1.0),
            primary_delta: Vec2::new(0.0, 0.0),
            scroll_amount: Vec2::new(0.0, 0.0),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct DoubleClickState {
    last_clicked_id: Option<UiId>,
    last_click_time: f32,
    last_click_pos: Vec2,
}

struct ValueSelectorState {
    button: i32,
    did_scroll: bool,
    scroll_value: f32,
    number_input: LineInputNumber,
    last_text_id: Option<UiId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BackButtonOp {
    None,
    Clicked,
    Dragging,
}

/// The localization function (`Localize`); the identity by default.
pub type LocalizeFn = Box<dyn Fn(&str) -> String>;
/// `SetDispatchInputCallback`'s function (it cannot reach the UI; queue
/// the events).
pub type DispatchInputFn = Box<dyn FnMut(&InputEvent)>;
/// A nanosecond-style clock (`time_get`) with its frequency (`time_freq`).
pub type TimeFn = Box<dyn Fn() -> i64>;

/// `CUi`: the UI state that lives across frames.
pub struct Ui {
    enabled: bool,

    hot_item: Option<UiId>,
    active_item: Option<UiId>,
    last_active_item: Option<UiId>,
    becoming_hot_item: Option<UiId>,
    hot_scroll_region: Option<UiId>,
    becoming_hot_scroll_region: Option<UiId>,
    active_item_valid: bool,

    active_button_logic_button: i32,
    active_draggable_button_logic_button: i32,
    double_click: DoubleClickState,
    pub(crate) last_editing_item: Option<UiId>,
    last_active_scrollbar: Option<UiId>,
    scrollbar_value: i32,
    active_scrollbar_offset: f32,
    progress_spinner_offset: f32,
    value_selector: ValueSelectorState,

    updated_mouse_pos: Vec2,
    updated_mouse_delta: Vec2,
    mouse_pos: Vec2,
    mouse_delta: Vec2,
    updated_mouse_buttons: u32,
    mouse_buttons: u32,
    last_mouse_buttons: u32,
    touch_state: TouchState,
    pub(crate) mouse_slow: bool,
    mouse_lock: bool,
    mouse_lock_id: Option<UiId>,

    hotkeys_pressed: u32,

    back_button_op: BackButtonOp,
    back_button_drag_offset: Vec2,
    back_button_initial_mouse: Vec2,
    back_button_rect: UiRect,
    back_button_id: UiId,
    dispatch_input: Option<DispatchInputFn>,
    on_back_button_pressed: Option<Box<dyn FnMut()>>,

    screen: UiRect,
    clips: Vec<UiRect>,

    pub(crate) popup_menus: Vec<PopupMenuEntry>,

    ui_elements: Vec<Weak<RefCell<UiElementData>>>,
    pub(crate) tooltips: Tooltips,

    /// Touch scrolling of the hot scroll region requested by
    /// [`UiCtx::update`] (`ScrollRelativeDirect` upstream), applied when that
    /// region next begins.
    pub(crate) pending_touch_scroll: Option<(UiId, Vec2)>,

    /// The config variables the UI uses.
    pub config: UiConfig,
    /// UI animation flags synced from `ExtentedConfig`.
    pub anim_config: UiAnimConfig,
    /// Persistent per-widget animation state.
    pub anim: UiAnimState,
    /// Whether UI sound events should be recorded for this frame.
    pub ui_sounds_enabled: bool,
    sound_events: Vec<UiSoundKind>,
    sound_previews: Vec<i32>,
    last_sound_hot_item: Option<UiId>,
    suppress_hover_sound_frames: u8,
    scrollbar_reset_ids: HashMap<UiId, UiId>,
    localize: LocalizeFn,
    clock: TimeFn,
    time_freq: i64,
}

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}

/// `CUi::CalcAlignedCursorPos`.
pub fn calc_aligned_cursor_pos(
    rect: &UiRect,
    text_size: Vec2,
    align: i32,
    biggest_char_height: Option<f32>,
) -> Vec2 {
    let mut cursor = Vec2::new(rect.x, rect.y);

    let horizontal = align & TEXTALIGN_MASK_HORIZONTAL;
    if horizontal == TEXTALIGN_CENTER {
        cursor.x += (rect.w - text_size.x) / 2.0;
    } else if horizontal == TEXTALIGN_RIGHT {
        cursor.x += rect.w - text_size.x;
    }

    let vertical = align & TEXTALIGN_MASK_VERTICAL;
    if vertical == TEXTALIGN_MIDDLE {
        cursor.y += match biggest_char_height {
            Some(b) => (rect.h - b) / 2.0 - (text_size.y - b),
            None => (rect.h - text_size.y) / 2.0,
        };
    } else if vertical == TEXTALIGN_BOTTOM {
        cursor.y += rect.h - text_size.y;
    }
    cursor
}

impl Ui {
    /// `CUi()` + `Init`: a UI with the default clock (nanoseconds since the
    /// UI was created) and no localization.
    pub fn new() -> Self {
        let start = std::time::Instant::now();
        Self::with_clock(
            Box::new(move || start.elapsed().as_nanos() as i64),
            1_000_000_000,
        )
    }

    /// A UI whose tooltips read `clock` (`time_get`) ticking `freq` per second.
    pub fn with_clock(clock: TimeFn, freq: i64) -> Self {
        Ui {
            enabled: true,
            hot_item: None,
            active_item: None,
            last_active_item: None,
            becoming_hot_item: None,
            hot_scroll_region: None,
            becoming_hot_scroll_region: None,
            active_item_valid: false,
            active_button_logic_button: -1,
            active_draggable_button_logic_button: -1,
            double_click: DoubleClickState {
                last_clicked_id: None,
                last_click_time: -1.0,
                last_click_pos: Vec2::new(-1.0, -1.0),
            },
            last_editing_item: None,
            last_active_scrollbar: None,
            scrollbar_value: 0,
            active_scrollbar_offset: 0.0,
            progress_spinner_offset: 0.0,
            value_selector: ValueSelectorState {
                button: -1,
                did_scroll: false,
                scroll_value: 0.0,
                number_input: LineInputNumber::new(),
                last_text_id: None,
            },
            updated_mouse_pos: Vec2::new(0.0, 0.0),
            updated_mouse_delta: Vec2::new(0.0, 0.0),
            mouse_pos: Vec2::new(0.0, 0.0),
            mouse_delta: Vec2::new(0.0, 0.0),
            updated_mouse_buttons: 0,
            mouse_buttons: 0,
            last_mouse_buttons: 0,
            touch_state: TouchState::default(),
            mouse_slow: false,
            mouse_lock: false,
            mouse_lock_id: None,
            hotkeys_pressed: 0,
            back_button_op: BackButtonOp::None,
            back_button_drag_offset: Vec2::new(0.0, 0.0),
            back_button_initial_mouse: Vec2::new(0.0, 0.0),
            back_button_rect: UiRect::default(),
            back_button_id: UiId::new_unique(),
            dispatch_input: None,
            on_back_button_pressed: None,
            screen: UiRect::default(),
            clips: Vec::new(),
            popup_menus: Vec::new(),
            ui_elements: Vec::new(),
            tooltips: Tooltips::new(),
            pending_touch_scroll: None,
            config: UiConfig::default(),
            anim_config: UiAnimConfig::default(),
            anim: UiAnimState::default(),
            ui_sounds_enabled: false,
            sound_events: Vec::new(),
            sound_previews: Vec::new(),
            last_sound_hot_item: None,
            suppress_hover_sound_frames: 0,
            scrollbar_reset_ids: HashMap::new(),
            localize: Box::new(str::to_owned),
            clock,
            time_freq: freq,
        }
    }

    /// Sets the `Localize` function.
    pub fn set_localize(&mut self, f: LocalizeFn) {
        self.localize = f;
    }

    pub(crate) fn localize(&self, s: &str) -> String {
        (self.localize)(s)
    }

    pub(crate) fn time_get(&self) -> i64 {
        (self.clock)()
    }

    pub(crate) fn time_freq(&self) -> i64 {
        self.time_freq
    }

    /// Borrows the UI with the engine pieces for drawing a frame.
    pub fn ctx<'a>(
        &'a mut self,
        gfx: &'a mut Graphics,
        text: &'a mut TextRender,
        input: &'a mut dyn UiInput,
        client: &'a dyn UiClient,
    ) -> UiCtx<'a> {
        UiCtx {
            ui: self,
            gfx,
            text,
            input,
            client,
        }
    }

    // ---- UI elements ----

    /// `CUi::GetNewUIElement` / `CUIElement(pUI, RequestedRectCount)`: a
    /// registered element (reset on window resize).
    pub fn new_ui_element(&mut self, requested_rect_count: i32) -> UiElement {
        let el = UiElement::new();
        self.add_ui_element(&el);
        if requested_rect_count > 0 {
            el.init_rects(requested_rect_count as usize);
        }
        el
    }

    /// `AddUIElement` (`CUIElement::Init`).
    pub fn add_ui_element(&mut self, element: &UiElement) {
        self.ui_elements.push(Rc::downgrade(&element.0));
    }

    // ---- state ----

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn mouse_pos(&self) -> Vec2 {
        self.mouse_pos
    }
    pub fn mouse_x(&self) -> f32 {
        self.mouse_pos.x
    }
    pub fn mouse_y(&self) -> f32 {
        self.mouse_pos.y
    }
    pub fn mouse_delta(&self) -> Vec2 {
        self.mouse_delta
    }
    pub fn mouse_delta_x(&self) -> f32 {
        self.mouse_delta.x
    }
    pub fn mouse_delta_y(&self) -> f32 {
        self.mouse_delta.y
    }
    pub fn updated_mouse_pos(&self) -> Vec2 {
        self.updated_mouse_pos
    }
    pub fn updated_mouse_delta(&self) -> Vec2 {
        self.updated_mouse_delta
    }
    /// `MouseButton`.
    pub fn mouse_button(&self, index: i32) -> bool {
        (self.mouse_buttons >> index) & 1 != 0
    }
    /// `MouseButtonClicked`.
    pub fn mouse_button_clicked(&self, index: i32) -> bool {
        self.mouse_button(index) && (self.last_mouse_buttons >> index) & 1 == 0
    }
    /// `CheckMouseLock`.
    pub fn check_mouse_lock(&mut self) -> bool {
        if self.mouse_lock && self.active_item != self.mouse_lock_id {
            self.disable_mouse_lock();
        }
        self.mouse_lock
    }
    pub fn enable_mouse_lock(&mut self, id: UiId) {
        self.mouse_lock = true;
        self.mouse_lock_id = Some(id);
    }
    pub fn disable_mouse_lock(&mut self) {
        self.mouse_lock = false;
    }

    /// `SetHotItem`.
    pub fn set_hot_item(&mut self, id: Option<UiId>) {
        self.becoming_hot_item = id;
    }
    /// `SetActiveItem`.
    pub fn set_active_item(&mut self, id: Option<UiId>) {
        self.active_item_valid = true;
        self.active_item = id;
        if id.is_some() {
            self.last_active_item = id;
        }
    }
    /// `CheckActiveItem`.
    pub fn check_active_item(&mut self, id: UiId) -> bool {
        if self.active_item == Some(id) {
            self.active_item_valid = true;
            return true;
        }
        false
    }
    /// `CheckActiveItem(nullptr)`.
    pub fn check_active_item_none(&mut self) -> bool {
        if self.active_item.is_none() {
            self.active_item_valid = true;
            return true;
        }
        false
    }
    /// `SetHotScrollRegion`.
    pub fn set_hot_scroll_region(&mut self, id: Option<UiId>) {
        self.becoming_hot_scroll_region = id;
    }
    pub fn hot_item(&self) -> Option<UiId> {
        self.hot_item
    }
    pub fn next_hot_item(&self) -> Option<UiId> {
        self.becoming_hot_item
    }
    pub fn active_item(&self) -> Option<UiId> {
        self.active_item
    }
    /// `m_pLastActiveItem` (used to track the active line input).
    pub fn last_active_item(&self) -> Option<UiId> {
        self.last_active_item
    }
    pub fn hot_scroll_region(&self) -> Option<UiId> {
        self.hot_scroll_region
    }

    pub fn start_check(&mut self) {
        self.active_item_valid = false;
    }
    pub fn finish_check(&mut self) {
        if !self.active_item_valid && self.active_item.is_some() {
            self.set_active_item(None);
            self.hot_item = None;
            self.becoming_hot_item = None;
        }
    }

    /// `MouseInside`.
    pub fn mouse_inside(&self, rect: &UiRect) -> bool {
        rect.inside(self.mouse_pos)
    }
    /// `MouseInsideClip`.
    pub fn mouse_inside_clip(&self) -> bool {
        !self.is_clipped() || self.mouse_inside(self.clip_area())
    }
    /// `MouseHovered`.
    pub fn mouse_hovered(&self, rect: &UiRect) -> bool {
        self.mouse_inside(rect) && self.mouse_inside_clip()
    }

    /// `ConvertMouseMove`.
    ///
    /// # Panics
    /// For [`CursorType::None`], like the original's assertion.
    pub fn convert_mouse_move(&self, x: &mut f32, y: &mut f32, cursor_type: CursorType) {
        let mut factor = match cursor_type {
            CursorType::Mouse => self.config.ui_mousesens as f32 / 100.0,
            CursorType::Joystick => self.config.ui_controller_sens as f32 / 100.0,
            CursorType::None => panic!("CUi::ConvertMouseMove CursorType {}", 0),
        };
        if self.mouse_slow {
            factor *= 0.05;
        }
        *x *= factor;
        *y *= factor;
    }

    pub fn set_mouse_slow(&mut self, slow: bool) {
        self.mouse_slow = slow;
    }
    pub fn touch_state(&self) -> &TouchState {
        &self.touch_state
    }

    /// `ConsumeHotkey`.
    pub fn consume_hotkey(&mut self, hotkey: u32) -> bool {
        let pressed = self.hotkeys_pressed & hotkey != 0;
        self.hotkeys_pressed &= !hotkey;
        pressed
    }
    /// `ClearHotkeys`.
    pub fn clear_hotkeys(&mut self) {
        self.hotkeys_pressed = 0;
    }

    pub const fn button_color_mul_active(&self) -> f32 {
        0.5
    }
    pub const fn button_color_mul_hot(&self) -> f32 {
        1.5
    }
    pub const fn button_color_mul_default(&self) -> f32 {
        1.0
    }
    /// `ButtonColorMul`.
    pub fn button_color_mul(&mut self, id: UiId) -> f32 {
        let active = self.check_active_item(id);
        let hot = self.hot_item == Some(id);
        if self.anim_config.menu_anim_hover {
            return self.anim.button_color_mul(id, hot, active);
        }
        if active {
            self.button_color_mul_active()
        } else if hot {
            self.button_color_mul_hot()
        } else {
            self.button_color_mul_default()
        }
    }

    /// Returns a stable reset-button [`UiId`] paired with `slider_id`.
    pub fn scrollbar_reset_id(&mut self, slider_id: UiId) -> UiId {
        *self
            .scrollbar_reset_ids
            .entry(slider_id)
            .or_insert_with(UiId::new_unique)
    }

    /// `Screen`: 600 units high, as wide as the aspect ratio says.
    pub fn screen(&mut self, gfx: &Graphics) -> UiRect {
        self.screen.h = 600.0;
        self.screen.w = gfx.screen_aspect() * self.screen.h;
        self.screen
    }

    /// `ClipArea`.
    ///
    /// # Panics
    /// When nothing is clipped.
    pub fn clip_area(&self) -> &UiRect {
        self.clips.last().expect("no clip region")
    }
    pub fn is_clipped(&self) -> bool {
        !self.clips.is_empty()
    }

    // ---- popups (state only) ----

    /// `IsPopupOpen()`.
    pub fn is_popup_open(&self) -> bool {
        self.popup_menus.iter().any(|p| !p.closing)
    }
    /// `IsPopupOpen(pId)`.
    pub fn is_popup_open_id(&self, id: UiId) -> bool {
        self.popup_menus.iter().any(|p| !p.closing && p.id == id)
    }
    /// `IsPopupHovered`.
    pub fn is_popup_hovered(&self) -> bool {
        self.popup_menus
            .iter()
            .any(|p| !p.closing && self.mouse_hovered(&p.rect))
    }
    /// `ClosePopupMenu`.
    pub fn close_popup_menu(&mut self, id: UiId, include_descendants: bool) {
        let animate = self.anim_config.menu_anim_other;
        if let Some(i) = self
            .popup_menus
            .iter()
            .position(|p| !p.closing && p.id == id)
        {
            if animate {
                self.popup_menus[i].closing = true;
                if include_descendants {
                    for p in &mut self.popup_menus[i + 1..] {
                        p.closing = true;
                    }
                }
            } else if include_descendants {
                self.popup_menus.truncate(i);
            } else {
                self.popup_menus.remove(i);
            }
            self.set_active_item(None);
            self.emit_sound(UiSoundKind::Close);
        }
    }
    /// `ClosePopupMenus`.
    pub fn close_popup_menus(&mut self) {
        if self.popup_menus.is_empty() {
            return;
        }
        let had_open = self.popup_menus.iter().any(|p| !p.closing);
        self.popup_menus.clear();
        self.set_active_item(None);
        if had_open {
            self.emit_sound(UiSoundKind::Close);
        }
    }

    /// `SetDispatchInputCallback` (the back button sends Escape through it).
    pub fn set_dispatch_input_callback(&mut self, f: Option<DispatchInputFn>) {
        self.dispatch_input = f;
    }
    /// `SetOnBackButtonPressedCallback`.
    pub fn set_on_back_button_pressed_callback(&mut self, f: Option<Box<dyn FnMut()>>) {
        self.on_back_button_pressed = f;
    }

    /// Suppresses hover SFX for the next two frames (used after menu/popup open).
    pub fn suppress_hover_sound(&mut self) {
        self.suppress_hover_sound_frames = self.suppress_hover_sound_frames.max(2);
    }

    /// Records a UI sound event when `ui_sounds_enabled` is true.
    pub fn emit_sound(&mut self, kind: UiSoundKind) {
        if !self.ui_sounds_enabled {
            return;
        }
        // Specific semantic actions override the generic click sound from do_button_logic.
        let overrides_activate = matches!(
            kind,
            UiSoundKind::Tab
                | UiSoundKind::Checkbox
                | UiSoundKind::Adjust
                | UiSoundKind::Focus
                | UiSoundKind::Open
                | UiSoundKind::Close
        );
        if overrides_activate && self.sound_events.last() == Some(&UiSoundKind::Activate) {
            self.sound_events.pop();
        }
        if matches!(kind, UiSoundKind::Open | UiSoundKind::Close) {
            self.suppress_hover_sound();
        }
        self.sound_events.push(kind);
    }

    /// Queues an immediate sound clip preview index (from UI sound selector dropdowns).
    pub fn preview_sound_clip(&mut self, clip_choice: i32) {
        self.sound_previews.push(clip_choice);
    }

    /// Drains all UI sound events queued during the current UI pass.
    pub fn take_sound_events(&mut self) -> Vec<UiSoundKind> {
        std::mem::take(&mut self.sound_events)
    }

    /// Drains all clip preview requests queued during the current UI pass.
    pub fn take_sound_previews(&mut self) -> Vec<i32> {
        std::mem::take(&mut self.sound_previews)
    }

    /// `OnReset` (tooltips).
    pub fn on_reset(&mut self) {
        self.tooltips.on_reset();
    }

    /// The id of the virtual back button.
    pub fn back_button_id(&self) -> UiId {
        self.back_button_id
    }

    /// `m_MouseSlow`.
    pub fn mouse_slow(&self) -> bool {
        self.mouse_slow
    }

    /// The line input the value selector edits (for tests and debugging).
    pub fn value_selector_input(&self) -> &LineInputNumber {
        &self.value_selector.number_input
    }
}

/// A frame's view of the UI: [`Ui`] plus the engine pieces it draws with.
pub struct UiCtx<'a> {
    pub ui: &'a mut Ui,
    pub gfx: &'a mut Graphics,
    pub text: &'a mut TextRender,
    pub input: &'a mut dyn UiInput,
    pub client: &'a dyn UiClient,
}

impl std::ops::Deref for UiCtx<'_> {
    type Target = Ui;
    fn deref(&self) -> &Ui {
        self.ui
    }
}

impl std::ops::DerefMut for UiCtx<'_> {
    fn deref_mut(&mut self) -> &mut Ui {
        self.ui
    }
}

struct CursorAndBoundingBox {
    text_size: Vec2,
    biggest_character_height: f32,
    line_count: i32,
}

fn flags_for_label_properties(props: &LabelProperties, read_cursor: Option<&TextCursor>) -> i32 {
    if let Some(c) = read_cursor {
        return c.flags & !TEXTFLAG_RENDER;
    }
    let mut flags = 0;
    if props.stop_at_end {
        flags |= TEXTFLAG_STOP_AT_END;
    }
    if props.ellipsis_at_end {
        flags |= TEXTFLAG_ELLIPSIS_AT_END;
    }
    flags
}

impl UiCtx<'_> {
    /// `Screen`.
    pub fn screen(&mut self) -> UiRect {
        self.ui.screen(self.gfx)
    }

    /// `MapScreen`.
    pub fn map_screen(&mut self) {
        let s = self.screen();
        self.gfx.map_screen_to_size(s.w, s.h);
    }

    /// `PixelSize`.
    pub fn pixel_size(&mut self) -> f32 {
        self.screen().w / self.gfx.screen_width() as f32
    }

    /// `ResetUIElement`.
    pub fn reset_ui_element(&mut self, element: &UiElement) {
        let mut el = element.0.borrow_mut();
        for rect in &mut el.rects {
            self.gfx.delete_quad_container(&mut rect.quad_container);
            self.text
                .delete_text_container(self.gfx, &mut rect.text_container);
            rect.reset();
        }
    }

    /// `OnElementsReset`.
    pub fn on_elements_reset(&mut self) {
        self.ui.ui_elements.retain(|w| w.strong_count() > 0);
        let elements: Vec<_> = self
            .ui
            .ui_elements
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        for el in elements {
            self.reset_ui_element(&UiElement(el));
        }
    }

    /// `OnWindowResize`.
    pub fn on_window_resize(&mut self) {
        self.on_elements_reset();
    }

    /// `OnCursorMove`.
    pub fn on_cursor_move(&mut self, x: f32, y: f32) {
        if !self.ui.check_mouse_lock() {
            let w = self.gfx.window_width() as f32;
            let h = self.gfx.window_height() as f32;
            self.ui.updated_mouse_pos.x = clampf(self.ui.updated_mouse_pos.x + x, 0.0, w - 1.0);
            self.ui.updated_mouse_pos.y = clampf(self.ui.updated_mouse_pos.y + y, 0.0, h - 1.0);
        }
        self.ui.updated_mouse_delta += Vec2::new(x, y);
    }

    /// `Update`: latches mouse and touch state and the hot item for the frame.
    pub fn update(&mut self) {
        let window_size = Vec2::new(
            self.gfx.window_width() as f32,
            self.gfx.window_height() as f32,
        );
        let screen = self.screen();

        let mut updated_mouse_buttons_next = 0;
        if self.ui.enabled {
            for mouse_key in keys::KEY_MOUSE_1..=keys::KEY_MOUSE_3 {
                if self.input.key_is_pressed(mouse_key) {
                    self.ui.updated_mouse_buttons |= 1 << (mouse_key - keys::KEY_MOUSE_1);
                }
            }

            let mut touch = self.ui.touch_state;
            self.update_touch_state(&mut touch);
            self.ui.touch_state = touch;
            if self.ui.touch_state.any_pressed {
                if !self.ui.check_mouse_lock() {
                    let mut p = vmul(self.ui.touch_state.primary_position, window_size);
                    p.x = clampf(p.x, 0.0, window_size.x - 1.0);
                    p.y = clampf(p.y, 0.0, window_size.y - 1.0);
                    self.ui.updated_mouse_pos = p;
                }
                self.ui.updated_mouse_delta += vmul(self.ui.touch_state.primary_delta, window_size);

                let scroll = self.ui.touch_state.scroll_amount;
                if scroll != Vec2::new(0.0, 0.0) {
                    if let Some(region) = self.ui.hot_scroll_region {
                        let amount = vmul(Vec2::new(-scroll.x, -scroll.y), screen.size());
                        self.ui.pending_touch_scroll = Some((region, amount));
                    }
                    self.ui.touch_state.scroll_amount = Vec2::new(0.0, 0.0);
                }

                if self.ui.touch_state.primary_pressed {
                    updated_mouse_buttons_next |= 1;
                }
                if self.ui.touch_state.secondary_pressed {
                    updated_mouse_buttons_next |= 2;
                }
            }
        }

        let ui = &mut *self.ui;
        ui.mouse_pos = vmul(ui.updated_mouse_pos, Vec2::new(screen.w, screen.h)) / window_size;
        ui.mouse_delta = ui.updated_mouse_delta;
        ui.updated_mouse_delta = Vec2::new(0.0, 0.0);
        ui.last_mouse_buttons = ui.mouse_buttons;
        ui.mouse_buttons = ui.updated_mouse_buttons;
        ui.updated_mouse_buttons = updated_mouse_buttons_next;

        ui.hot_item = ui.becoming_hot_item;
        if ui.active_item.is_some() {
            ui.hot_item = ui.active_item;
        }
        ui.becoming_hot_item = None;
        ui.hot_scroll_region = ui.becoming_hot_scroll_region;
        ui.becoming_hot_scroll_region = None;

        let hovered_popup_bg = ui
            .hot_item
            .is_some_and(|hot| ui.popup_menus.iter().any(|p| p.id == hot));
        if ui.suppress_hover_sound_frames > 0 {
            ui.suppress_hover_sound_frames -= 1;
            ui.last_sound_hot_item = ui.hot_item;
        } else {
            let moved = ui.mouse_delta.x.abs() > 0.01 || ui.mouse_delta.y.abs() > 0.01;
            if ui.enabled
                && ui.active_item.is_none()
                && ui.mouse_buttons == 0
                && ui.hot_item != ui.last_sound_hot_item
                && ui.hot_item.is_some()
                && !hovered_popup_bg
                && moved
            {
                ui.emit_sound(UiSoundKind::Hover);
            }
            ui.last_sound_hot_item = ui.hot_item;
        }

        if ui.enabled {
            let last = ui.last_active_item;
            if LineInput::active_priority() == InputPriority::Ui
                && let Some(active) =
                    LineInput::active_input().filter(|a| last.is_some() && Some(a.id()) != last)
            {
                active.deactivate(self.input);
            }
        } else {
            ui.hot_item = None;
            ui.active_item = None;
            ui.hot_scroll_region = None;
        }

        let frame_time = self.client.render_frame_time();
        let ui = &mut *self.ui;
        ui.anim.advance_frame(frame_time);
        ui.progress_spinner_offset += frame_time * 1.5;
        ui.progress_spinner_offset %= 1.0;
    }

    /// `DebugRender`.
    pub fn debug_render(&mut self, x: f32, y: f32) {
        self.map_screen();
        let fmt = |id: Option<UiId>| match id {
            Some(id) => format!("{:#x}", id.get()),
            None => "(nil)".to_owned(),
        };
        let s = format!(
            "hot={} nexthot={} active={} lastactive={}",
            fmt(self.ui.hot_item),
            fmt(self.ui.becoming_hot_item),
            fmt(self.ui.active_item),
            fmt(self.ui.last_active_item)
        );
        let s = crate::util::truncate_c(&s, 128).to_owned();
        self.text.text(self.gfx, x, y, 10.0, &s, -1.0);
    }

    /// `UpdateTouchState`.
    pub fn update_touch_state(&self, state: &mut TouchState) {
        let fingers = self.input.touch_finger_states();

        let was_any_pressed = state.any_pressed;
        state.any_pressed = !fingers.is_empty();
        if state.any_pressed {
            let primary = fingers[0];
            state.primary_position = primary.position;
            state.primary_delta = primary.delta;
        }

        if state.secondary_pressed_next {
            state.secondary_pressed_next = false;
            state.secondary_pressed = true;
        } else if fingers.len() != 1 {
            state.primary_pressed = false;
            state.secondary_pressed = false;
        } else if !was_any_pressed {
            state.primary_pressed = true;
            state.secondary_activation_time = self.client.global_time();
            state.secondary_activation_delta = Vec2::new(0.0, 0.0);
        } else if state.primary_pressed {
            const SECONDARY_ACTIVATION_DELAY: f32 = 0.5;
            const SECONDARY_ACTIVATION_MAX_DISTANCE: f32 = 0.001;
            state.secondary_activation_delta += state.primary_delta;
            if self.client.global_time() - state.secondary_activation_time
                >= SECONDARY_ACTIVATION_DELAY
                && state.secondary_activation_delta.length() <= SECONDARY_ACTIVATION_MAX_DISTANCE
            {
                state.primary_pressed = false;
                state.secondary_pressed_next = true;
            }
        }

        if fingers.len() == 2 {
            let delta0 = fingers[0].delta;
            let delta1 = fingers[1].delta;
            let similarity = dot(normalize(delta0), normalize(delta1));
            const SIMILARITY_THRESHOLD: f32 = 0.8;
            if similarity > SIMILARITY_THRESHOLD {
                const DIRECTION_THRESHOLD: f32 = 3.0;
                if absolute(delta0.y) > DIRECTION_THRESHOLD * absolute(delta0.x)
                    && absolute(delta1.y) > DIRECTION_THRESHOLD * absolute(delta1.x)
                    && delta0.y * delta1.y > 0.0
                {
                    state.scroll_amount.y += (delta0.y + delta1.y) / 2.0;
                } else if absolute(delta0.x) > DIRECTION_THRESHOLD * absolute(delta0.y)
                    && absolute(delta1.x) > DIRECTION_THRESHOLD * absolute(delta1.y)
                    && delta0.x * delta1.x > 0.0
                {
                    state.scroll_amount.x += (delta0.x + delta1.x) / 2.0;
                }
            }
        } else {
            state.scroll_amount = Vec2::new(0.0, 0.0);
        }
    }

    /// `OnInput`: gives the event to the active line input, then records
    /// hotkeys. Returns whether the event was used.
    pub fn on_input(&mut self, event: &InputEvent) -> bool {
        if !self.ui.enabled {
            return false;
        }
        if LineInput::active_input().is_some_and(|active| active.process_input(self.input, event)) {
            return true;
        }

        if event.flags & FLAG_PRESS != 0 {
            let last = self.ui.hotkeys_pressed;
            let k = event.key;
            let h = &mut self.ui.hotkeys_pressed;
            if k == keys::KEY_RETURN || k == keys::KEY_KP_ENTER {
                *h |= HOTKEY_ENTER;
            } else if k == keys::KEY_ESCAPE {
                *h |= HOTKEY_ESCAPE;
            } else if k == keys::KEY_TAB && !self.input.alt_is_pressed() {
                *h |= HOTKEY_TAB;
            } else if k == keys::KEY_DELETE {
                *h |= HOTKEY_DELETE;
            } else if k == keys::KEY_UP {
                *h |= HOTKEY_UP;
            } else if k == keys::KEY_DOWN {
                *h |= HOTKEY_DOWN;
            } else if k == keys::KEY_LEFT {
                *h |= HOTKEY_LEFT;
            } else if k == keys::KEY_RIGHT {
                *h |= HOTKEY_RIGHT;
            } else if k == keys::KEY_MOUSE_WHEEL_UP {
                *h |= HOTKEY_SCROLL_UP;
            } else if k == keys::KEY_MOUSE_WHEEL_DOWN {
                *h |= HOTKEY_SCROLL_DOWN;
            } else if k == keys::KEY_PAGEUP {
                *h |= HOTKEY_PAGE_UP;
            } else if k == keys::KEY_PAGEDOWN {
                *h |= HOTKEY_PAGE_DOWN;
            } else if k == keys::KEY_HOME {
                *h |= HOTKEY_HOME;
            } else if k == keys::KEY_END {
                *h |= HOTKEY_END;
            }
            return last != self.ui.hotkeys_pressed;
        }
        false
    }

    // ---- clipping ----

    /// `ClipEnable`: clips to `rect` intersected with the current clip.
    pub fn clip_enable(&mut self, rect: &UiRect) {
        if self.ui.is_clipped() {
            let old = *self.ui.clip_area();
            let x = maxf(rect.x, old.x);
            let y = maxf(rect.y, old.y);
            let intersection = UiRect::new(
                x,
                y,
                minf(rect.x + rect.w, old.x + old.w) - x,
                minf(rect.y + rect.h, old.y + old.h) - y,
            );
            self.ui.clips.push(intersection);
        } else {
            self.ui.clips.push(*rect);
        }
        self.update_clipping();
    }

    /// `ClipDisable`.
    ///
    /// # Panics
    /// When nothing is clipped.
    pub fn clip_disable(&mut self) {
        assert!(self.ui.is_clipped(), "no clip region");
        self.ui.clips.pop();
        self.update_clipping();
    }

    fn update_clipping(&mut self) {
        if self.ui.is_clipped() {
            let rect = *self.ui.clip_area();
            let screen = self.screen();
            let x_scale = self.gfx.screen_width() as f32 / screen.w;
            let y_scale = self.gfx.screen_height() as f32 / screen.h;
            let scaled_x = rect.x * x_scale;
            let scaled_y = rect.y * y_scale;
            let round_x = scaled_x.round();
            let round_y = scaled_y.round();
            self.gfx.clip_enable(
                round_x as i32,
                round_y as i32,
                (rect.w * x_scale + (scaled_x - round_x)).round() as i32,
                (rect.h * y_scale + (scaled_y - round_y)).round() as i32,
            );
        } else {
            self.gfx.clip_disable();
        }
    }

    // ---- button logic ----

    /// `DoButtonLogic`: returns `1 + button` on the release of a press that
    /// started on this item, while inside; `0` otherwise.
    ///
    /// # Panics
    /// When the item is active but no button is recorded (an assertion
    /// upstream).
    pub fn do_button_logic(&mut self, id: UiId, checked: i32, rect: &UiRect, flags: u32) -> i32 {
        let ui = &mut *self.ui;
        let mut ret = 0;
        let inside = ui.mouse_hovered(rect);

        if ui.check_active_item(id) {
            assert!(
                ui.active_button_logic_button >= 0,
                "m_ActiveButtonLogicButton invalid"
            );
            if !ui.mouse_button(ui.active_button_logic_button) {
                if inside && checked >= 0 {
                    ret = 1 + ui.active_button_logic_button;
                    ui.emit_sound(UiSoundKind::Activate);
                }
                ui.set_active_item(None);
                ui.active_button_logic_button = -1;
            }
        }

        let mut no_relevant_buttons_pressed = true;
        for button in 0..3 {
            if flags & (BUTTONFLAG_LEFT << button) != 0 && ui.mouse_button(button) {
                no_relevant_buttons_pressed = false;
                if ui.hot_item == Some(id) {
                    ui.set_active_item(Some(id));
                    ui.active_button_logic_button = button;
                }
            }
        }

        if inside && no_relevant_buttons_pressed {
            ui.set_hot_item(Some(id));
        }
        ret
    }

    /// `DoDraggableButtonLogic`: `(result, clicked, abrupted)`.
    ///
    /// # Panics
    /// When the item is active but no button is recorded.
    pub fn do_draggable_button_logic(
        &mut self,
        id: UiId,
        checked: i32,
        rect: &UiRect,
    ) -> (i32, bool, bool) {
        let ui = &mut *self.ui;
        let mut ret = 0;
        let inside = ui.mouse_hovered(rect);
        let mut clicked = false;
        let mut abrupted = false;

        if ui.check_active_item(id) {
            assert!(
                ui.active_draggable_button_logic_button >= 0,
                "m_ActiveDraggableButtonLogicButton invalid"
            );
            if ui.active_draggable_button_logic_button == 0 {
                if checked >= 0 {
                    ret = 1 + ui.active_draggable_button_logic_button;
                }
                if !ui.mouse_button(ui.active_draggable_button_logic_button) {
                    clicked = true;
                    ui.set_active_item(None);
                    ui.active_draggable_button_logic_button = -1;
                }
                if ui.mouse_button(1) {
                    abrupted = true;
                    ui.set_active_item(None);
                    ui.active_draggable_button_logic_button = -1;
                }
            } else if !ui.mouse_button(ui.active_draggable_button_logic_button) {
                if inside && checked >= 0 {
                    ret = 1 + ui.active_draggable_button_logic_button;
                }
                clicked = true;
                ui.set_active_item(None);
                ui.active_draggable_button_logic_button = -1;
            }
        } else if ui.hot_item == Some(id) {
            for i in 0..3 {
                if ui.mouse_button(i) {
                    ui.set_active_item(Some(id));
                    ui.active_draggable_button_logic_button = i;
                }
            }
        }

        if inside && !ui.mouse_button(0) && !ui.mouse_button(1) && !ui.mouse_button(2) {
            ui.set_hot_item(Some(id));
        }
        (ret, clicked, abrupted)
    }

    /// `DoDoubleClickLogic`.
    pub fn do_double_click_logic(&mut self, id: UiId) -> bool {
        let screen_h = self.screen().h;
        let gfx_h = self.gfx.screen_height() as f32;
        let now = self.client.global_time();
        let ui = &mut *self.ui;
        let dc = &mut ui.double_click;
        if dc.last_clicked_id == Some(id)
            && now - dc.last_click_time < 0.5
            && (dc.last_click_pos - ui.mouse_pos).length() <= 32.0 * screen_h / gfx_h
        {
            dc.last_clicked_id = None;
            return true;
        }
        dc.last_clicked_id = Some(id);
        dc.last_click_time = now;
        dc.last_click_pos = ui.mouse_pos;
        false
    }

    /// `DoPickerLogic`: the edit state and the mouse position inside `rect`
    /// (clamped; only meaningful when the state is not `None`).
    pub fn do_picker_logic(&mut self, id: UiId, rect: &UiRect) -> (EditState, Vec2) {
        let shift = self.input.shift_is_pressed();
        let ui = &mut *self.ui;
        if ui.mouse_hovered(rect) {
            ui.set_hot_item(Some(id));
        }

        let mut res = EditState::Editing;

        if ui.hot_item == Some(id) && ui.mouse_button_clicked(0) {
            ui.set_active_item(Some(id));
            if ui.last_editing_item.is_none() {
                ui.last_editing_item = Some(id);
                res = EditState::Start;
            }
        }

        if ui.check_active_item(id) && !ui.mouse_button(0) {
            ui.set_active_item(None);
            if ui.last_editing_item == Some(id) {
                ui.last_editing_item = None;
                res = EditState::End;
            }
        }

        if !ui.check_active_item(id) && res == EditState::Editing {
            return (EditState::None, Vec2::new(0.0, 0.0));
        }

        if shift {
            ui.mouse_slow = true;
        }

        let x = clampf(ui.mouse_x() - rect.x, 0.0, rect.w);
        let y = clampf(ui.mouse_y() - rect.y, 0.0, rect.h);
        (res, Vec2::new(x, y))
    }

    /// `DoSmoothScrollLogic`.
    pub fn do_smooth_scroll_logic(
        &self,
        scroll_offset: &mut f32,
        scroll_offset_change: &mut f32,
        view_port_size: f32,
        total_size: f32,
        smooth_clamp: bool,
        scroll_speed: f32,
    ) {
        if total_size < view_port_size {
            *scroll_offset_change = -*scroll_offset;
        }

        if absolute(*scroll_offset_change) > 2.0 * view_port_size {
            *scroll_offset += *scroll_offset_change;
            *scroll_offset_change = 0.0;
        }

        if *scroll_offset_change != 0.0 {
            let delta = *scroll_offset_change
                * clampf(self.client.render_frame_time() * scroll_speed, 0.0, 1.0);
            *scroll_offset += delta;
            *scroll_offset_change -= delta;
        }

        if *scroll_offset < 0.0 {
            if smooth_clamp && *scroll_offset < -0.1 {
                *scroll_offset_change = -*scroll_offset;
            } else {
                *scroll_offset = 0.0;
                *scroll_offset_change = 0.0;
            }
        }

        if total_size > view_port_size && *scroll_offset > total_size - view_port_size {
            if smooth_clamp && *scroll_offset - (total_size - view_port_size) > 0.1 {
                *scroll_offset_change = (total_size - view_port_size) - *scroll_offset;
            } else {
                *scroll_offset = total_size - view_port_size;
                *scroll_offset_change = 0.0;
            }
        }
    }

    // ---- labels ----

    fn calc_font_size_cursor_height_and_bounding_box(
        &mut self,
        text: &str,
        flags: i32,
        size: &mut f32,
        max_width: f32,
        props: &LabelProperties,
    ) -> CursorAndBoundingBox {
        let max_text_width = if props.max_width != -1.0 {
            props.max_width
        } else {
            max_width
        };
        let flags_without_stop = flags & !(TEXTFLAG_STOP_AT_END | TEXTFLAG_ELLIPSIS_AT_END);
        let max_text_width_without_stop = if flags == flags_without_stop {
            props.max_width
        } else {
            -1.0
        };

        let ts = loop {
            *size = maxf(*size, props.minimum_font_size);
            let ts = if (*size == props.minimum_font_size || !props.enable_width_check)
                && flags != flags_without_stop
            {
                self.text
                    .text_size(self.gfx, *size, text, None, props.max_width, flags)
            } else {
                self.text.text_size(
                    self.gfx,
                    *size,
                    text,
                    None,
                    max_text_width_without_stop,
                    flags_without_stop,
                )
            };
            if ts.width <= max_text_width + 0.001
                || !props.enable_width_check
                || *size == props.minimum_font_size
            {
                break ts;
            }
            *size -= 1.0;
        };

        CursorAndBoundingBox {
            text_size: Vec2::new(ts.width, ts.height),
            biggest_character_height: ts.max_character_height_in_line,
            line_count: ts.line_count,
        }
    }

    /// `DoLabel`: draws `text` aligned in `rect`, shrinking the font size
    /// down to the minimum to fit the width.
    pub fn do_label(
        &mut self,
        rect: &UiRect,
        text: &str,
        mut size: f32,
        align: i32,
        props: &LabelProperties,
    ) -> LabelResult {
        let flags = flags_for_label_properties(props, None);
        let bounds = self
            .calc_font_size_cursor_height_and_bounding_box(text, flags, &mut size, rect.w, props);
        let cursor_pos = calc_aligned_cursor_pos(
            rect,
            bounds.text_size,
            align,
            if bounds.line_count == 1 {
                Some(bounds.biggest_character_height)
            } else {
                None
            },
        );

        let mut cursor = TextCursor::default();
        cursor.set_position(cursor_pos);
        cursor.font_size = size;
        cursor.flags |= flags;
        cursor.color_splits = props.color_splits.clone();
        cursor.line_width = props.max_width;
        self.text.text_ex(self.gfx, &mut cursor, text, None);
        if let Some(tooltip_id) = props.tooltip_id.filter(|_| cursor.truncated) {
            self.do_tooltip_ex(Tooltip::new(tooltip_id, *rect, text, -1.0, size, true));
        }
        LabelResult {
            truncated: cursor.truncated,
        }
    }

    /// `DoLabel` with the default properties.
    pub fn label(&mut self, rect: &UiRect, text: &str, size: f32, align: i32) -> LabelResult {
        self.do_label(rect, text, size, align, &LabelProperties::default())
    }

    /// `DoLabel_AutoLineSize`: takes a line of `line_size` off the top of
    /// `rect` and draws the label there (the properties are not used, like
    /// upstream).
    pub fn do_label_auto_line_size(
        &mut self,
        text: &str,
        font_size: f32,
        align: i32,
        rect: &mut UiRect,
        line_size: f32,
        _props: &LabelProperties,
    ) -> LabelResult {
        let (label_rect, rest) = rect.h_split_top(line_size);
        *rect = rest;
        self.do_label(
            &label_rect,
            text,
            font_size,
            align,
            &LabelProperties::default(),
        )
    }

    /// `DoLabel(SUIElementRect &RectEl, ...)`: lays the label out into the
    /// element rect's text container.
    #[allow(clippy::too_many_arguments)]
    pub fn do_label_el(
        &mut self,
        rect_el: &mut UiElementRect,
        rect: &UiRect,
        text: &str,
        mut size: f32,
        align: i32,
        props: &LabelProperties,
        str_len: Option<usize>,
        read_cursor: Option<&TextCursor>,
    ) {
        let flags = flags_for_label_properties(props, read_cursor);
        let bounds = self
            .calc_font_size_cursor_height_and_bounding_box(text, flags, &mut size, rect.w, props);

        let mut cursor = match read_cursor {
            Some(c) => c.clone(),
            None => {
                let mut c = TextCursor::default();
                c.set_position(calc_aligned_cursor_pos(rect, bounds.text_size, align, None));
                c.font_size = size;
                c.flags |= flags;
                c
            }
        };
        cursor.line_width = props.max_width;

        rect_el.text_color = self.text.text_color();
        rect_el.text_outline_color = self.text.text_outline_color();
        self.text.set_text_color(DEFAULT_TEXT_COLOR);
        self.text.set_text_outline_color(DEFAULT_TEXT_OUTLINE_COLOR);
        self.text.create_text_container(
            self.gfx,
            &mut rect_el.text_container,
            &mut cursor,
            text,
            str_len,
        );
        self.text.set_text_color(rect_el.text_color);
        self.text.set_text_outline_color(rect_el.text_outline_color);
        rect_el.cursor = cursor;
    }

    /// `DoLabelStreamed`: like [`Self::do_label_el`], but only rebuilds the
    /// container when the text, size or colors change, and draws it.
    #[allow(clippy::too_many_arguments)]
    pub fn do_label_streamed(
        &mut self,
        rect_el: &mut UiElementRect,
        rect: &UiRect,
        text: &str,
        size: f32,
        align: i32,
        props: &LabelProperties,
        str_len: Option<usize>,
        read_cursor: Option<&TextCursor>,
    ) {
        let read_cursor_glyph_count = read_cursor.map_or(-1, |c| c.glyph_count);
        let mut needs_recreate = false;
        let color_changed = rect_el.text_color != self.text.text_color()
            || rect_el.text_outline_color != self.text.text_outline_color();
        let bytes = text.as_bytes();
        if (!rect_el.text_container.valid()
            && !bytes.is_empty()
            && bytes[0] != 0
            && str_len != Some(0))
            || rect_el.width != rect.w
            || rect_el.height != rect.h
            || color_changed
            || rect_el.read_cursor_glyph_count != read_cursor_glyph_count
        {
            needs_recreate = true;
        } else {
            match str_len {
                None => {
                    if crate::util::c_str(rect_el.text.as_bytes()) != crate::util::c_str(bytes) {
                        needs_recreate = true;
                    }
                }
                Some(n) => {
                    let a = rect_el.text.as_bytes();
                    if n != a.len() || str_comp_num(a, bytes, n) {
                        needs_recreate = true;
                    }
                }
            }
        }
        rect_el.x = rect.x;
        rect_el.y = rect.y;
        if needs_recreate {
            self.text
                .delete_text_container(self.gfx, &mut rect_el.text_container);
            rect_el.width = rect.w;
            rect_el.height = rect.h;
            rect_el.text = match str_len {
                Some(n) if n > 0 => {
                    String::from_utf8_lossy(&bytes[..n.min(bytes.len())]).into_owned()
                }
                None => crate::util::c_str(bytes).to_owned(),
                _ => String::new(),
            };
            rect_el.read_cursor_glyph_count = read_cursor_glyph_count;
            let tmp = UiRect::new(0.0, 0.0, rect.w, rect.h);
            self.do_label_el(
                rect_el,
                &tmp,
                text,
                size,
                TEXTALIGN_TL,
                props,
                str_len,
                read_cursor,
            );
        }

        if rect_el.text_container.valid() {
            let cursor_pos = calc_aligned_cursor_pos(
                rect,
                Vec2::new(rect_el.cursor.longest_line_width, rect_el.cursor.height()),
                align,
                None,
            );
            self.text.render_text_container_at(
                self.gfx,
                &rect_el.text_container,
                rect_el.text_color,
                rect_el.text_outline_color,
                cursor_pos.x,
                cursor_pos.y,
            );
            if let Some(tooltip_id) = props.tooltip_id.filter(|_| rect_el.cursor.truncated) {
                self.do_tooltip_ex(Tooltip::new(tooltip_id, *rect, text, -1.0, size, true));
            }
        }
    }

    // ---- edit boxes ----

    /// `DoEditBox`: returns whether the input's text changed since the last
    /// call.
    pub fn do_edit_box(
        &mut self,
        line_input: &LineInput,
        rect: &UiRect,
        font_size: f32,
        corners: i32,
        color_splits: &[TextColorSplit],
    ) -> bool {
        let id = line_input.id();
        let inside = self.ui.mouse_hovered(rect);
        let active = self.ui.last_active_item == Some(id);
        let changed = line_input.was_changed();
        let cursor_changed = line_input.was_cursor_changed();

        const V_SPACING: f32 = 2.0;
        let mut textbox = rect.v_margin(V_SPACING);

        let mut just_got_active = false;
        if self.ui.check_active_item(id) {
            if self.ui.mouse_button(0) {
                if line_input.is_active()
                    && (self.input.has_composition() || self.input.candidate_count() != 0)
                {
                    // Clear IME composition/candidates on mouse press
                    self.input.stop_text_input();
                    self.input.start_text_input();
                }
            } else {
                self.ui.set_active_item(None);
            }
        } else if self.ui.hot_item == Some(id) && self.ui.mouse_button(0) {
            if !active {
                just_got_active = true;
                self.ui.emit_sound(UiSoundKind::Focus);
            }
            self.ui.set_active_item(Some(id));
        }

        if inside && !self.ui.mouse_button(0) {
            self.ui.set_hot_item(Some(id));
        }

        if self.ui.enabled && active && !just_got_active {
            line_input.activate(self.input, InputPriority::Ui);
        } else {
            line_input.deactivate(self.input);
        }

        let mut scroll_offset = line_input.scroll_offset();
        let mut scroll_offset_change = line_input.scroll_offset_change();

        // Update mouse selection information
        let mut sel = line_input.mouse_selection();
        if inside && !sel.selecting && self.ui.mouse_button_clicked(0) {
            sel.selecting = true;
            sel.press_mouse = self.ui.mouse_pos;
            sel.offset.x = scroll_offset;
        }
        if sel.selecting {
            sel.release_mouse = self.ui.mouse_pos;
            if !self.ui.mouse_button(0) {
                sel.selecting = false;
                if active {
                    self.input.ensure_screen_keyboard_shown();
                }
            }
        }
        if scroll_offset != sel.offset.x {
            sel.press_mouse.x -= scroll_offset - sel.offset.x;
            sel.offset.x = scroll_offset;
        }
        line_input.set_mouse_selection(sel);

        // Render
        let hot = self.ui.hot_item == Some(id);
        let anim_other = self.ui.anim_config.menu_anim_other;
        let use_smooth_caret = anim_other
            && active
            && !line_input.has_selection()
            && !self.input.has_composition();
        let (focus_anim, hover_anim, _type_pulse) = if anim_other {
            let text_len = line_input.string().len();
            self.ui
                .anim
                .step_input_box(id, active, hot, text_len, None)
        } else {
            (if active { 1.0 } else { 0.0 }, if hot { 1.0 } else { 0.0 }, 0.0)
        };
        let box_color = if anim_other {
            let idle_hot_a = 0.50 + 0.10 * hover_anim;
            let a = idle_hot_a * (1.0 - focus_anim) + 0.40 * focus_anim;
            ColorRgba::new(1.0, 1.0, 1.0, a)
        } else {
            LightButtonColorFunction.color(active, hot)
        };
        rect.draw(self.gfx, box_color, corners, 3.0);
        if anim_other && focus_anim > 0.01 {
            let border = UiRect::new(
                rect.x,
                rect.y + rect.h - 1.5,
                rect.w * (0.2 + 0.8 * focus_anim),
                1.5,
            );
            border.draw(
                self.gfx,
                ColorRgba::new(1.0, 1.0, 1.0, 0.45 * focus_anim),
                Corners::NONE,
                0.0,
            );
        }
        self.clip_enable(rect);
        textbox.x -= scroll_offset;
        let bounding_box = line_input.render_with_caret(
            self.gfx,
            self.text,
            self.input,
            &textbox,
            font_size,
            TEXTALIGN_ML,
            changed || cursor_changed,
            -1.0,
            0.0,
            color_splits,
            !use_smooth_caret,
        );
        if anim_other {
            let caret_target = line_input.caret_position();
            let caret_sample = self
                .ui
                .anim
                .step_input_caret(id, caret_target, use_smooth_caret);
            if caret_sample.caret_ready && focus_anim > 0.05 {
                let moving = (caret_sample.caret.x - caret_target.x).abs() > 0.35;
                let blink_on = moving
                    || changed
                    || cursor_changed
                    || caret_sample.type_pulse > 0.02
                    || (self.client.global_time().rem_euclid(1.0)) < 0.55;
                if blink_on {
                    let h = line_input.caret_line_height().max(font_size * 0.9);
                    let caret_rect =
                        UiRect::new(caret_sample.caret.x, caret_sample.caret.y, 1.6, h);
                    caret_rect.draw(
                        self.gfx,
                        ColorRgba::new(1.0, 1.0, 1.0, 0.92 * focus_anim),
                        Corners::NONE,
                        0.0,
                    );
                }
            }
        }
        self.clip_disable();

        // Scroll left or right if necessary
        if active && !just_got_active && (changed || cursor_changed || self.input.has_composition())
        {
            let caret_x =
                line_input.caret_position().x - textbox.x - scroll_offset - scroll_offset_change;
            if caret_x > textbox.w {
                scroll_offset_change += caret_x - textbox.w;
            } else if caret_x < 0.0 {
                scroll_offset_change += caret_x;
            }
        }

        self.do_smooth_scroll_logic(
            &mut scroll_offset,
            &mut scroll_offset_change,
            textbox.w,
            bounding_box.w,
            true,
            10.0,
        );

        line_input.set_scroll_offset(scroll_offset);
        line_input.set_scroll_offset_change(scroll_offset_change);

        changed
    }

    /// `DoClearableEditBox`: an edit box with a clear (×) button.
    pub fn do_clearable_edit_box(
        &mut self,
        line_input: &LineInput,
        rect: &UiRect,
        font_size: f32,
        corners: i32,
        color_splits: &[TextColorSplit],
    ) -> bool {
        let (edit_box, clear_button) = rect.v_split_right(rect.h);

        let mut ret = self.do_edit_box(
            line_input,
            &edit_box,
            font_size,
            corners & !Corners::R,
            color_splits,
        );

        let clear_id = line_input.clear_button_id();
        let mul = self.ui.button_color_mul(clear_id);
        clear_button.draw(
            self.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.33 * mul),
            corners & !Corners::L,
            3.0,
        );
        self.text.set_render_flags(
            TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                | TEXT_RENDER_FLAG_NO_X_BEARING
                | TEXT_RENDER_FLAG_NO_Y_BEARING
                | TEXT_RENDER_FLAG_NO_OVERSIZE,
        );
        self.label(
            &clear_button,
            "×",
            clear_button.h * FONTMOD_HEIGHT * 0.8,
            TEXTALIGN_MC,
        );
        self.text.set_render_flags(0);
        if self.do_button_logic(clear_id, 0, &clear_button, BUTTONFLAG_LEFT) != 0 {
            line_input.clear();
            self.ui.set_active_item(Some(line_input.id()));
            ret = true;
        }
        ret
    }

    /// `DoEditBox_Search`: a clearable edit box with a search icon and the
    /// Ctrl+F hotkey.
    pub fn do_edit_box_search(
        &mut self,
        line_input: &LineInput,
        rect: &UiRect,
        font_size: f32,
        hotkey_enabled: bool,
    ) -> bool {
        let quick_search = *rect;
        self.text.set_font_preset(FontPreset::IconFont);
        self.text.set_render_flags(
            TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                | TEXT_RENDER_FLAG_NO_X_BEARING
                | TEXT_RENDER_FLAG_NO_Y_BEARING
                | TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT
                | TEXT_RENDER_FLAG_NO_OVERSIZE,
        );
        self.label(
            &quick_search,
            font_icon::MAGNIFYING_GLASS,
            font_size,
            TEXTALIGN_ML,
        );
        let search_width = self.text.text_width(
            self.gfx,
            font_size,
            font_icon::MAGNIFYING_GLASS,
            None,
            -1.0,
            0,
        );
        self.text.set_render_flags(0);
        self.text.set_font_preset(FontPreset::DefaultFont);
        let (_, quick_search) = quick_search.v_split_left(search_width + 5.0);
        if hotkey_enabled && self.input.modifier_is_pressed() && self.input.key_press(keys::KEY_F) {
            self.ui.set_active_item(Some(line_input.id()));
            line_input.select_all();
        }
        let empty = self.ui.localize("Search");
        line_input.set_empty_text(Some(&empty));
        self.do_clearable_edit_box(line_input, &quick_search, font_size, Corners::ALL, &[])
    }

    // ---- buttons ----

    /// `DoButton_Menu`: a menu button whose three backgrounds (active, hot,
    /// default) and label are cached in `element`.
    pub fn do_button_menu(
        &mut self,
        element: &UiElement,
        id: UiId,
        get_text: &mut dyn FnMut() -> String,
        rect: &UiRect,
        props: &MenuButtonProperties,
    ) -> i32 {
        let mut text_rect = rect.h_margin(if rect.h >= 20.0 { 2.0 } else { 1.0 });
        text_rect = text_rect.h_margin((text_rect.h * props.font_factor) / 2.0);
        let mut drop_down_icon = UiRect::default();
        if props.show_drop_down_icon {
            text_rect = text_rect.v_split_right(rect.h * 0.25).0;
            let (t, d) = text_rect.v_split_right(rect.h * 0.75);
            text_rect = t;
            drop_down_icon = d;
        }

        let rects_init = element.are_rects_init();
        let text_valid = rects_init && element.0.borrow().rects[0].text_container.valid();
        if !rects_init
            || props.hint_requires_string_check
            || props.hint_can_change_position_or_size
            || !text_valid
        {
            let mut needs_recalc = !rects_init || !text_valid;
            if props.hint_can_change_position_or_size && rects_init {
                let el = element.0.borrow();
                let r0 = &el.rects[0];
                if r0.x != rect.x
                    || r0.y != rect.y
                    || r0.width != rect.w
                    || r0.height != rect.h
                    || r0.rounding != props.rounding
                    || r0.corners != props.corners
                {
                    needs_recalc = true;
                }
            }
            let mut text: Option<String> = None;
            if props.hint_requires_string_check && rects_init {
                let t = get_text();
                if crate::util::c_str(element.0.borrow().rects[0].text.as_bytes())
                    != crate::util::c_str(t.as_bytes())
                {
                    needs_recalc = true;
                }
                text = Some(t);
            }
            if needs_recalc {
                if !element.are_rects_init() {
                    element.init_rects(3);
                }
                self.reset_ui_element(element);

                for i in 0..3 {
                    let mut color = props.color;
                    if i == 0 {
                        color.a *= self.ui.button_color_mul_active();
                    } else if i == 1 {
                        color.a *= self.ui.button_color_mul_hot();
                    } else if i == 2 {
                        color.a *= self.ui.button_color_mul_default();
                    }
                    self.gfx.set_color(color);

                    let mut el = element.0.borrow_mut();
                    let new_rect = &mut el.rects[i];
                    new_rect.quad_container = self.gfx.create_rect_quad_container(
                        rect.x,
                        rect.y,
                        rect.w,
                        rect.h,
                        props.rounding,
                        props.corners,
                    );
                    new_rect.x = rect.x;
                    new_rect.y = rect.y;
                    new_rect.width = rect.w;
                    new_rect.height = rect.h;
                    new_rect.rounding = props.rounding;
                    new_rect.corners = props.corners;
                    if i == 0 {
                        let t = match text.take() {
                            Some(t) => t,
                            None => get_text(),
                        };
                        new_rect.text = t.clone();
                        if props.use_icon_font {
                            self.text.set_font_preset(FontPreset::IconFont);
                        }
                        self.do_label_el(
                            new_rect,
                            &text_rect,
                            &t,
                            text_rect.h * FONTMOD_HEIGHT,
                            TEXTALIGN_MC,
                            &LabelProperties::default(),
                            None,
                            None,
                        );
                        if props.use_icon_font {
                            self.text.set_font_preset(FontPreset::DefaultFont);
                        }
                    }
                }
                self.gfx.set_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
            }
        }
        // render
        self.gfx.texture_clear();
        if self.ui.anim_config.menu_anim_hover {
            let active = self.ui.check_active_item(id);
            let hot = self.ui.hot_item == Some(id);
            let sample = self.ui.anim.step_button(id, hot, active, false);
            let mul = (1.0 + 0.5 * sample.hover) * (1.0 - sample.press) + 0.5 * sample.press;
            let mut color = props.color;
            color.a *= mul;
            let inset = sample.press * 0.9 - sample.hover * 0.4;
            let anim_rect = rect.margin(inset);
            anim_rect.draw(self.gfx, color, props.corners, props.rounding);
        } else {
            let index = if self.ui.check_active_item(id) {
                0
            } else if self.ui.hot_item == Some(id) {
                1
            } else {
                2
            };
            let quad_container = element.0.borrow().rects[index].quad_container;
            self.gfx.render_quad_container_all(quad_container, -1);
        }
        if props.show_drop_down_icon {
            self.text.set_font_preset(FontPreset::IconFont);
            self.text.set_render_flags(
                TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                    | TEXT_RENDER_FLAG_NO_X_BEARING
                    | TEXT_RENDER_FLAG_NO_Y_BEARING
                    | TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT
                    | TEXT_RENDER_FLAG_NO_OVERSIZE,
            );
            self.label(
                &drop_down_icon,
                font_icon::CIRCLE_CHEVRON_DOWN,
                drop_down_icon.h * FONTMOD_HEIGHT,
                TEXTALIGN_MR,
            );
            self.text.set_render_flags(0);
            self.text.set_font_preset(FontPreset::DefaultFont);
        }
        let el = element.0.borrow();
        if el.rects[0].text_container.valid() {
            self.text.render_text_container(
                self.gfx,
                &el.rects[0].text_container,
                DEFAULT_TEXT_COLOR,
                DEFAULT_TEXT_OUTLINE_COLOR,
            );
        }
        drop(el);
        self.do_button_logic(id, props.checked, rect, props.flags)
    }

    /// `DrawButton_FontIcon`.
    pub fn draw_button_font_icon(
        &mut self,
        text: &str,
        rect: &UiRect,
        color: ColorRgba,
        corners: i32,
        enabled: bool,
    ) {
        rect.draw(self.gfx, color, corners, 5.0);

        self.text.set_font_preset(FontPreset::IconFont);
        self.text.set_render_flags(
            TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                | TEXT_RENDER_FLAG_NO_X_BEARING
                | TEXT_RENDER_FLAG_NO_Y_BEARING,
        );
        self.text.set_text_outline_color(DEFAULT_TEXT_OUTLINE_COLOR);
        self.text.set_text_color(DEFAULT_TEXT_COLOR);

        let label = rect.h_margin(2.0);
        self.label(&label, text, label.h * FONTMOD_HEIGHT, TEXTALIGN_MC);

        if !enabled {
            self.text.set_text_color(ColorRgba::new(1.0, 0.0, 0.0, 1.0));
            self.text
                .set_text_outline_color(ColorRgba::new(0.0, 0.0, 0.0, 0.0));
            self.label(
                &label,
                font_icon::SLASH,
                label.h * FONTMOD_HEIGHT,
                TEXTALIGN_MC,
            );
            self.text.set_text_outline_color(DEFAULT_TEXT_OUTLINE_COLOR);
            self.text.set_text_color(DEFAULT_TEXT_COLOR);
        }

        self.text.set_render_flags(0);
        self.text.set_font_preset(FontPreset::DefaultFont);
    }

    /// `DoButton_FontIcon`.
    #[allow(clippy::too_many_arguments)]
    pub fn do_button_font_icon(
        &mut self,
        button: &crate::ButtonContainer,
        text: &str,
        checked: i32,
        rect: &UiRect,
        flags: u32,
        corners: i32,
        enabled: bool,
        button_color: Option<ColorRgba>,
    ) -> i32 {
        let color = match button_color {
            Some(c) => c,
            None => {
                let mul = self.ui.button_color_mul(button.id());
                ColorRgba::new(1.0, 1.0, 1.0, (if checked != 0 { 0.1 } else { 0.5 }) * mul)
            }
        };
        self.draw_button_font_icon(text, rect, color, corners, enabled);
        self.do_button_logic(button.id(), checked, rect, flags)
    }

    /// `DoButton_PopupMenu`.
    #[allow(clippy::too_many_arguments)]
    pub fn do_button_popup_menu(
        &mut self,
        button: &crate::ButtonContainer,
        text: &str,
        rect: &UiRect,
        size: f32,
        align: i32,
        padding: f32,
        transparent_inactive: bool,
        enabled: bool,
        button_color: Option<ColorRgba>,
    ) -> i32 {
        let id = button.id();
        if !transparent_inactive || self.ui.check_active_item(id) || self.ui.hot_item == Some(id) {
            let color = match button_color {
                Some(c) => c,
                None if enabled => {
                    let mul = self.ui.button_color_mul(id);
                    ColorRgba::new(1.0, 1.0, 1.0, 0.5 * mul)
                }
                None => ColorRgba::new(0.0, 0.0, 0.0, 0.4),
            };
            rect.draw(self.gfx, color, Corners::ALL, 3.0);
        }

        let label = rect.margin(padding);
        self.label(&label, text, size, align);

        if enabled {
            self.do_button_logic(id, 0, rect, BUTTONFLAG_LEFT)
        } else {
            0
        }
    }

    // ---- value selector ----

    /// `DoValueSelector`.
    #[allow(clippy::too_many_arguments)]
    pub fn do_value_selector(
        &mut self,
        id: UiId,
        rect: &UiRect,
        label: &str,
        current: i64,
        min: i64,
        max: i64,
        props: &ValueSelectorProperties,
    ) -> i64 {
        self.do_value_selector_with_state(id, rect, label, current, min, max, props)
            .value
    }

    /// `DoValueSelectorWithState`: a number that can be dragged (left
    /// button), or typed after a double click or a right click.
    ///
    /// # Panics
    /// When the item is active without a recorded button (an assertion
    /// upstream).
    #[allow(clippy::too_many_arguments)]
    pub fn do_value_selector_with_state(
        &mut self,
        id: UiId,
        rect: &UiRect,
        label: &str,
        mut current: i64,
        min: i64,
        max: i64,
        props: &ValueSelectorProperties,
    ) -> EditResult<i64> {
        let inside = self.ui.mouse_inside(rect);
        let base = if props.is_hex { 16 } else { 10 };

        if self.ui.hot_item == Some(id)
            && self.ui.value_selector.button >= 0
            && !self.ui.mouse_button(self.ui.value_selector.button)
        {
            self.ui.disable_mouse_lock();
            if self.ui.check_active_item(id) {
                self.ui.set_active_item(None);
            }
            let vs_button = self.ui.value_selector.button;
            let did_scroll = self.ui.value_selector.did_scroll;
            if inside
                && ((vs_button == 0 && !did_scroll && self.do_double_click_logic(id))
                    || vs_button == 1)
            {
                self.ui.value_selector.last_text_id = Some(id);
                self.ui.emit_sound(UiSoundKind::Focus);
                let input = self.ui.value_selector.number_input.clone();
                input.set_integer64(current, base, props.hex_prefix);
                input.select_all();
            }
            self.ui.value_selector.button = -1;
        }

        if self.ui.value_selector.last_text_id == Some(id) {
            let input = self.ui.value_selector.number_input.clone();
            self.ui.set_active_item(Some(input.id()));
            self.do_edit_box(&input, rect, 10.0, Corners::ALL, &[]);

            if self.ui.consume_hotkey(HOTKEY_ENTER)
                || ((self.ui.mouse_button_clicked(1) || self.ui.mouse_button_clicked(0)) && !inside)
            {
                current = input.integer64(base).clamp(min, max);
                self.ui.disable_mouse_lock();
                self.ui.set_active_item(None);
                self.ui.value_selector.last_text_id = None;
            }

            if self.ui.consume_hotkey(HOTKEY_ESCAPE) {
                self.ui.disable_mouse_lock();
                self.ui.set_active_item(None);
                self.ui.value_selector.last_text_id = None;
            }
        } else {
            if self.ui.check_active_item(id) {
                assert!(
                    self.ui.value_selector.button >= 0,
                    "m_ActiveValueSelectorState.m_Button invalid"
                );
                if props.use_scroll && self.ui.value_selector.button == 0 && self.ui.mouse_button(0)
                {
                    let factor = if self.input.shift_is_pressed() {
                        0.05
                    } else {
                        1.0
                    };
                    let delta = self.ui.mouse_delta_x();
                    let vs = &mut self.ui.value_selector;
                    vs.scroll_value += delta * factor;

                    if absolute(vs.scroll_value) > props.scale {
                        let prev = current;
                        let count = (vs.scroll_value / props.scale) as i64;
                        vs.scroll_value %= props.scale;
                        current = current.wrapping_add(props.step.wrapping_mul(count));
                        current = current.clamp(min, max);
                        vs.did_scroll = true;

                        // Constrain to discrete steps
                        if count > 0 {
                            current = current / props.step * props.step;
                        } else {
                            current = ((current as f32 / props.step as f32).ceil()
                                * props.step as f32) as i64;
                        }
                        if current != prev {
                            self.ui.emit_sound(UiSoundKind::Adjust);
                        }
                    }
                }
            } else if self.ui.hot_item == Some(id) {
                if self.ui.mouse_button(0) {
                    let vs = &mut self.ui.value_selector;
                    vs.button = 0;
                    vs.did_scroll = false;
                    vs.scroll_value = 0.0;
                    self.ui.set_active_item(Some(id));
                    if props.use_scroll {
                        self.ui.enable_mouse_lock(id);
                    }
                } else if self.ui.mouse_button(1) {
                    self.ui.value_selector.button = 1;
                    self.ui.set_active_item(Some(id));
                }
            }

            // render
            let text = if !label.is_empty() {
                if props.is_hex {
                    format!(
                        "{label} #{:0w$X}",
                        current as u64,
                        w = props.hex_prefix.max(0) as usize
                    )
                } else {
                    format!("{label} {current}")
                }
            } else if props.is_hex {
                format!(
                    "#{:0w$X}",
                    current as u64,
                    w = props.hex_prefix.max(0) as usize
                )
            } else {
                format!("{current}")
            };
            let text = crate::util::truncate_c(&text, 128).to_owned();
            rect.draw(self.gfx, props.color, Corners::ALL, 3.0);
            self.label(rect, &text, 10.0, TEXTALIGN_MC);
        }

        if inside && !self.ui.mouse_button(0) && !self.ui.mouse_button(1) {
            self.ui.set_hot_item(Some(id));
        }

        let mut state = EditState::None;
        if self.ui.last_editing_item == Some(id) {
            state = EditState::Editing;
        }
        let active_and_locked = self.ui.check_active_item(id) && self.ui.check_mouse_lock();
        if (active_and_locked || self.ui.value_selector.last_text_id == Some(id))
            && self.ui.last_editing_item != Some(id)
        {
            state = EditState::Start;
            self.ui.last_editing_item = Some(id);
        }
        if !self.ui.check_mouse_lock()
            && self.ui.value_selector.last_text_id != Some(id)
            && self.ui.last_editing_item == Some(id)
        {
            state = EditState::End;
            self.ui.last_editing_item = None;
        }

        EditResult {
            state,
            value: current,
        }
    }

    // ---- scrollbars ----

    /// `DoScrollbarV`: a vertical scrollbar; returns the new value in 0..=1.
    pub fn do_scrollbar_v(&mut self, id: UiId, rect: &UiRect, current: f32) -> f32 {
        let current = clampf(current, 0.0, 1.0);

        // layout
        let rail = rect.margin(5.0);
        let (mut handle, _) = rail.h_split_top(clampf(33.0, rail.w, rail.h / 3.0));
        handle.y = rail.y + (rail.h - handle.h) * current;

        // logic
        let inside_rail = self.ui.mouse_hovered(&rail);
        let inside_handle = self.ui.mouse_hovered(&handle);
        let mut grabbed = false;

        if self.ui.check_active_item(id) {
            if self.ui.mouse_button(0) {
                grabbed = true;
                if self.input.shift_is_pressed() {
                    self.ui.mouse_slow = true;
                }
            } else {
                self.ui.set_active_item(None);
            }
        } else if self.ui.hot_item == Some(id) {
            if inside_handle {
                if self.ui.mouse_button(0) {
                    self.ui.set_active_item(Some(id));
                    self.ui.active_scrollbar_offset = self.ui.mouse_y() - handle.y;
                    grabbed = true;
                }
            } else if self.ui.mouse_button_clicked(0) {
                self.ui.set_active_item(Some(id));
                self.ui.active_scrollbar_offset = handle.h / 2.0;
                grabbed = true;
            }
        }

        if inside_rail && !self.ui.mouse_button(0) {
            self.ui.set_hot_item(Some(id));
        }

        let mut ret = current;
        if grabbed {
            let min = rail.y;
            let max = rail.h - handle.h;
            let cur = self.ui.mouse_y() - self.ui.active_scrollbar_offset;
            ret = clampf((cur - min) / max, 0.0, 1.0);

            let text = self.ui.localize("Hold Shift to be more precise.");
            self.do_tooltip_ex(Tooltip::new(
                id,
                handle,
                &text,
                -1.0,
                TOOLTIP_FONTSIZE,
                false,
            ));
        }

        // render
        rail.draw(
            self.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.25),
            Corners::ALL,
            rail.w / 2.0,
        );
        let active = self.ui.check_active_item(id);
        let hot = self.ui.hot_item == Some(id);
        handle.draw(
            self.gfx,
            ScrollBarColorFunction.color(active, hot),
            Corners::ALL,
            handle.w / 2.0,
        );

        ret
    }

    /// `DoScrollbarH`: a horizontal scrollbar, or with `color_inner` a color
    /// slider; returns the new value in 0..=1.
    pub fn do_scrollbar_h(
        &mut self,
        id: UiId,
        rect: &UiRect,
        current: f32,
        color_inner: Option<ColorRgba>,
    ) -> f32 {
        let current = clampf(current, 0.0, 1.0);

        // layout
        let rail = if color_inner.is_some() {
            *rect
        } else {
            rect.h_margin(5.0)
        };
        let handle_w = if color_inner.is_some() {
            8.0
        } else {
            clampf(33.0, rail.h, rail.w / 3.0)
        };
        let (base_handle, _) = rail.v_split_left(handle_w);
        let mut handle = base_handle;
        handle.x += (rail.w - handle.w) * current;

        let mut handle_area = handle;
        if color_inner.is_none() {
            handle_area.h = rect.h * 0.9;
            handle_area.y = rect.y + rect.h * 0.05;
            handle_area.w += 6.0;
            handle_area.x -= 3.0;
        }

        // logic
        let inside_rail = self.ui.mouse_hovered(&rail);
        let inside_handle = self.ui.mouse_hovered(&handle_area);
        let mut grabbed = false;

        if self.ui.check_active_item(id) {
            if self.ui.mouse_button(0) {
                grabbed = true;
                if self.input.shift_is_pressed() {
                    self.ui.mouse_slow = true;
                }
            } else {
                self.ui.set_active_item(None);
            }
        } else if self.ui.hot_item == Some(id) {
            if inside_handle {
                if self.ui.mouse_button(0) {
                    self.ui.set_active_item(Some(id));
                    self.ui.last_active_scrollbar = Some(id);
                    self.ui.active_scrollbar_offset = self.ui.mouse_x() - handle.x;
                    grabbed = true;
                }
            } else if self.ui.mouse_button_clicked(0) {
                self.ui.set_active_item(Some(id));
                self.ui.last_active_scrollbar = Some(id);
                self.ui.active_scrollbar_offset = handle.w / 2.0;
                grabbed = true;
            }
        }

        let grow_static = color_inner.is_none()
            && (inside_handle || grabbed)
            && (self.ui.check_active_item(id) || self.ui.hot_item == Some(id));

        if inside_rail && !self.ui.mouse_button(0) {
            self.ui.set_hot_item(Some(id));
        }

        let mut ret = current;
        if grabbed {
            let min = rail.x;
            let max = rail.w - handle.w;
            let cur = self.ui.mouse_x() - self.ui.active_scrollbar_offset;
            ret = clampf((cur - min) / max, 0.0, 1.0);
            if color_inner.is_some() && (ret - current).abs() > 0.002 {
                self.ui.emit_sound(UiSoundKind::Adjust);
            }

            let text = self.ui.localize("Hold Shift to be more precise.");
            self.do_tooltip_ex(Tooltip::new(
                id,
                handle,
                &text,
                -1.0,
                TOOLTIP_FONTSIZE,
                false,
            ));
        }

        // render
        let active = self.ui.check_active_item(id);
        let hot = self.ui.hot_item == Some(id);
        let mut render_handle = handle;
        let handle_color = if self.ui.anim_config.menu_anim_other && color_inner.is_none() {
            let (smooth_pos, hover_anim, active_anim) =
                self.ui.anim.step_scrollbar(id, ret, hot, active, grabbed);
            render_handle.x = base_handle.x + (rail.w - base_handle.w) * smooth_pos;
            let grow = 3.0 * hover_anim.max(active_anim);
            render_handle.h += grow;
            render_handle.y -= grow * 0.5;
            let b = 0.8 + 0.2 * hover_anim - 0.1 * active_anim;
            ColorRgba::new(b, b, b, 1.0)
        } else {
            if grow_static {
                render_handle.h += 3.0;
                render_handle.y -= 1.5;
            }
            ScrollBarColorFunction.color(active, hot)
        };
        if let Some(inner) = color_inner {
            let mut slider = render_handle.v_margin(-2.0);
            slider = slider.h_margin(-3.0);
            slider.draw(
                self.gfx,
                multiply(ColorRgba::new(0.15, 0.15, 0.15, 1.0), handle_color),
                Corners::ALL,
                5.0,
            );
            slider = slider.margin(2.0);
            slider.draw(self.gfx, multiply(inner, handle_color), Corners::ALL, 3.0);
        } else {
            rail.draw(
                self.gfx,
                ColorRgba::new(1.0, 1.0, 1.0, 0.25),
                Corners::ALL,
                rail.h / 2.0,
            );
            render_handle.draw(self.gfx, handle_color, Corners::ALL, rail.h / 2.0);
        }

        ret
    }

    /// `DoScrollbarOption`: a labeled horizontal scrollbar for an integer
    /// option; returns whether `option` changed.
    #[allow(clippy::too_many_arguments)]
    pub fn do_scrollbar_option(
        &mut self,
        id: UiId,
        option: &mut i32,
        rect: &UiRect,
        label: &str,
        min: i32,
        max: i32,
        scale: &dyn ScrollbarScale,
        flags: u32,
        suffix: &str,
    ) -> bool {
        self.do_scrollbar_option_inner(id, option, rect, label, min, max, scale, flags, suffix, None)
    }

    /// `DoScrollbarOption` with a built-in right-hand reset icon button.
    #[allow(clippy::too_many_arguments)]
    pub fn do_scrollbar_option_with_reset(
        &mut self,
        id: UiId,
        option: &mut i32,
        rect: &UiRect,
        label: &str,
        min: i32,
        max: i32,
        default_value: i32,
        scale: &dyn ScrollbarScale,
        flags: u32,
        suffix: &str,
    ) -> bool {
        self.do_scrollbar_option_inner(
            id,
            option,
            rect,
            label,
            min,
            max,
            scale,
            flags,
            suffix,
            Some(default_value),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn do_scrollbar_option_inner(
        &mut self,
        id: UiId,
        option: &mut i32,
        rect: &UiRect,
        label: &str,
        min: i32,
        mut max: i32,
        scale: &dyn ScrollbarScale,
        flags: u32,
        suffix: &str,
        reset_default: Option<i32>,
    ) -> bool {
        let infinite = flags & SCROLLBAR_OPTION_INFINITE != 0;
        let no_clamp_value = flags & SCROLLBAR_OPTION_NOCLAMPVALUE != 0;
        let multi_line = flags & SCROLLBAR_OPTION_MULTILINE != 0;
        let delay_update = flags & SCROLLBAR_OPTION_DELAYUPDATE != 0;

        let delayed = delay_update
            && self.ui.last_active_scrollbar == Some(id)
            && self.ui.check_active_item(id);
        let prev_value = if delayed {
            self.ui.scrollbar_value
        } else {
            *option
        };
        let mut value = prev_value;
        if infinite {
            max += 1;
            if value == 0 {
                value = max;
            }
        }

        let text = if !infinite || value != max {
            format!("{label}: {value}{suffix}")
        } else {
            format!("{label}: ∞")
        };
        let text = crate::util::truncate_c(&text, 256).to_owned();

        if no_clamp_value {
            value = value.clamp(min, max);
        }

        let (label_rect, scroll_bar) = if multi_line {
            rect.h_split_mid(0.0)
        } else {
            rect.v_split_mid(minf(10.0, rect.w * 0.05))
        };

        let font_size = label_rect.h * FONTMOD_HEIGHT * 0.8;
        self.label(&label_rect, &text, font_size, TEXTALIGN_ML);

        let scroll_bar = if let Some(default_val) = reset_default {
            let v_pad = minf(2.0, scroll_bar.h * 0.12);
            let reset_h = clampf(scroll_bar.h - 2.0 * v_pad, 14.0, 18.0);
            let (track_and_gap, reset_slot) = scroll_bar.v_split_right(reset_h);
            let reset_rect = reset_slot.h_margin(v_pad);
            let track = track_and_gap.v_split_right(4.0).0;
            if self.do_slider_reset_button(id, &reset_rect, *option == default_val, option, default_val)
            {
                return true;
            }
            track
        } else {
            scroll_bar
        };

        let relative = scale.to_relative(value, min, max);
        value = scale.to_absolute(
            self.do_scrollbar_h(id, &scroll_bar, relative, None),
            min,
            max,
        );
        if no_clamp_value
            && ((value == min && prev_value < min) || (value == max && prev_value > max))
        {
            value = prev_value; // use previous out of range value instead if the scrollbar is at the edge
        } else if infinite && value == max {
            value = 0;
        }

        if delay_update
            && self.ui.last_active_scrollbar == Some(id)
            && self.ui.check_active_item(id)
        {
            self.ui.scrollbar_value = value;
            return false;
        }

        if *option != value {
            *option = value;
            self.ui.emit_sound(UiSoundKind::Adjust);
            return true;
        }
        false
    }

    fn do_slider_reset_button(
        &mut self,
        slider_id: UiId,
        rect: &UiRect,
        at_default: bool,
        option: &mut i32,
        default_value: i32,
    ) -> bool {
        let reset_id = self.ui.scrollbar_reset_id(slider_id);
        let active = self.ui.check_active_item(reset_id);
        let hot = self.ui.hot_item == Some(reset_id);
        let animate_other = self.ui.anim_config.menu_anim_other;
        let animate_hover = self.ui.anim_config.menu_anim_hover || animate_other;

        let sample = if animate_hover {
            self.ui.anim.step_button(reset_id, hot, active, false)
        } else {
            crate::anim::ButtonAnimSample {
                hover: if hot { 1.0 } else { 0.0 },
                press: if active { 1.0 } else { 0.0 },
                active: 0.0,
                pulse: 0.0,
            }
        };

        let bg_alpha = if at_default {
            0.12 + 0.08 * sample.hover
        } else {
            let mul = (1.0 + 0.5 * sample.hover) * (1.0 - sample.press) + 0.5 * sample.press;
            (0.32 * mul + 0.25 * sample.pulse).min(0.85)
        };
        let draw_rect = if animate_other {
            rect.margin(sample.press * 0.8)
        } else {
            *rect
        };
        draw_rect.draw(
            self.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, bg_alpha),
            Corners::ALL,
            4.0,
        );

        let icon_alpha = if at_default { 0.40 + 0.20 * sample.hover } else { 1.0 };
        self.text.set_font_preset(FontPreset::IconFont);
        self.text.set_render_flags(
            TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                | TEXT_RENDER_FLAG_NO_X_BEARING
                | TEXT_RENDER_FLAG_NO_Y_BEARING,
        );
        self.text
            .set_text_color(ColorRgba::new(1.0, 1.0, 1.0, icon_alpha));
        self.text.set_text_outline_color(ColorRgba::new(
            0.0,
            0.0,
            0.0,
            0.5 * icon_alpha,
        ));
        let label = draw_rect.h_margin(2.0);
        self.label(
            &label,
            font_icon::ARROW_ROTATE_LEFT,
            label.h * FONTMOD_HEIGHT * 0.85,
            TEXTALIGN_MC,
        );
        self.text.set_text_color(DEFAULT_TEXT_COLOR);
        self.text.set_text_outline_color(DEFAULT_TEXT_OUTLINE_COLOR);
        self.text.set_render_flags(0);
        self.text.set_font_preset(FontPreset::DefaultFont);

        let tip = self.ui.localize("Reset");
        self.do_tooltip(reset_id, rect, &tip, -1.0);

        if self.do_button_logic(reset_id, if at_default { -1 } else { 0 }, rect, BUTTONFLAG_LEFT)
            != 0
            && !at_default
        {
            *option = default_value;
            self.ui.emit_sound(UiSoundKind::Adjust);
            if animate_other {
                self.ui.anim.trigger_pulse(reset_id);
            }
            return true;
        }
        false
    }

    // ---- render helpers ----

    /// `RenderProgressBar`.
    pub fn render_progress_bar(&mut self, mut progress_bar: UiRect, progress: f32) {
        let rounding = minf(5.0, progress_bar.h / 2.0);
        progress_bar.draw(
            self.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.25),
            Corners::ALL,
            rounding,
        );
        progress_bar.w = maxf(progress_bar.w * progress, 2.0 * rounding);
        progress_bar.draw(
            self.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.5),
            Corners::ALL,
            rounding,
        );
    }

    /// `RenderTime`: a time right-aligned in `time_rect`, with smaller
    /// hundredths or thousandths under an hour.
    #[allow(clippy::too_many_arguments)]
    pub fn render_time(
        &mut self,
        time_rect: UiRect,
        font_size: f32,
        seconds: i32,
        not_finished: bool,
        mut millis: i32,
        true_milliseconds: bool,
        seconds_text: &mut CachedText,
        millis_text: &mut CachedText,
        color: ColorRgba,
    ) {
        if not_finished {
            return;
        }

        let buf = str_time_hours((seconds as i64).abs() * 100);
        seconds_text.update(self.gfx, self.text, &buf, font_size, -1.0, TEXTFLAG_RENDER);

        let mut cursor = time_rect.top_left();
        let seconds_width = minf(seconds_text.width(), time_rect.w);
        cursor.x += time_rect.w - seconds_width;
        cursor.y += (time_rect.h - seconds_text.max_character_height()) / 2.0
            - (font_size - seconds_text.max_character_height());

        if millis >= 0 && seconds < 60 * 60 {
            const RATIO: f32 = 0.7;
            let centisecond_font_size = font_size * RATIO;

            millis %= 1000;
            let s = if !true_milliseconds {
                format!(".{:02}", millis / 10)
            } else {
                format!(".{millis:03}")
            };
            let s = crate::util::truncate_c(&s, 5).to_owned();
            millis_text.update(
                self.gfx,
                self.text,
                &s,
                centisecond_font_size,
                -1.0,
                TEXTFLAG_RENDER,
            );

            let millis_width = millis_text.width();

            const FRACTION_KERN: f32 = 0.35;
            let dot_width = millis_width / if true_milliseconds { 4.0 } else { 3.0 };
            let kern = dot_width * FRACTION_KERN;
            cursor.x -= millis_width - kern;

            let mut cursor_millis = time_rect.top_left();
            cursor_millis.x += time_rect.w - millis_width;
            cursor_millis.y =
                cursor.y + (seconds_text.aligned_font_size() - millis_text.aligned_font_size());

            seconds_text.render(self.gfx, self.text, cursor, color);
            millis_text.render(self.gfx, self.text, cursor_millis, color);
        } else {
            seconds_text.render(self.gfx, self.text, cursor, color);
        }
    }

    /// `RenderProgressSpinner`.
    pub fn render_progress_spinner(
        &mut self,
        center: Vec2,
        outer_radius: f32,
        props: &ProgressSpinnerProperties,
    ) {
        self.gfx.texture_clear();
        self.gfx.quads_begin();

        let segments_angle = 2.0 * PI / props.segments as f32;
        let inner_radius = outer_radius * 0.75;
        let angle_offset = -0.5 * PI;
        self.gfx
            .set_color(crate::color::with_multiplied_alpha(props.color, 0.5));
        for i in 0..props.segments {
            let dir1 = direction(angle_offset + i as f32 * segments_angle);
            let dir2 = direction(angle_offset + (i + 1) as f32 * segments_angle);
            let a = center + dir1 * inner_radius;
            let b = center + dir2 * inner_radius;
            let c = center + dir1 * outer_radius;
            let d = center + dir2 * outer_radius;
            self.gfx
                .quads_draw_freeform(&[FreeformItem::new(a.x, a.y, b.x, b.y, c.x, c.y, d.x, d.y)]);
        }

        let filled_ratio = if props.progress < 0.0 {
            0.333
        } else {
            props.progress
        };
        let filled_segment_offset = if props.progress < 0.0 {
            round_to_int(self.ui.progress_spinner_offset * props.segments as f32)
        } else {
            0
        };
        let filled_num_segments = ((props.segments as f32 * filled_ratio) as i32
            + if props.progress < 0.0 { 0 } else { 1 })
        .min(props.segments);
        self.gfx.set_color(props.color);
        for i in 0..filled_num_segments {
            let angle1 = angle_offset + (i + filled_segment_offset) as f32 * segments_angle;
            let angle2 = angle_offset
                + if i + 1 == filled_num_segments && props.progress >= 0.0 {
                    2.0 * PI * props.progress
                } else {
                    (i + filled_segment_offset + 1) as f32 * segments_angle
                };
            self.gfx.quads_draw_freeform(&[FreeformItem::new(
                center.x + angle1.cos() * inner_radius,
                center.y + angle1.sin() * inner_radius,
                center.x + angle2.cos() * inner_radius,
                center.y + angle2.sin() * inner_radius,
                center.x + angle1.cos() * outer_radius,
                center.y + angle1.sin() * outer_radius,
                center.x + angle2.cos() * outer_radius,
                center.y + angle2.sin() * outer_radius,
            )]);
        }

        self.gfx.quads_end();
    }

    // ---- virtual back button ----

    /// `DoBackButton`: the draggable virtual back button's logic (sends
    /// Escape through the dispatch callback when clicked).
    pub fn do_back_button(&mut self) {
        if self.ui.config.cl_back_button == 0 {
            return;
        }

        self.map_screen();
        let screen = self.screen();
        let size = screen.h * 0.1;
        const POSITION_SCALE: f32 = 1_000_000.0;
        let clamp_pos = |p: Vec2| {
            Vec2::new(
                clampf(p.x, 0.0, screen.w - size),
                clampf(p.y, 0.0, screen.h - size),
            )
        };

        let mut button_pos = clamp_pos(Vec2::new(
            self.ui.config.cl_back_button_x as f32 / POSITION_SCALE * screen.w,
            self.ui.config.cl_back_button_y as f32 / POSITION_SCALE * screen.h,
        ));
        let mut button_rect = UiRect::new(button_pos.x, button_pos.y, size, size);

        let back_id = self.ui.back_button_id;
        let (result, clicked, abrupted) = self.do_draggable_button_logic(back_id, 0, &button_rect);

        let ui = &mut *self.ui;
        if ui.back_button_op == BackButtonOp::None && ui.check_active_item(back_id) {
            ui.back_button_initial_mouse = ui.mouse_pos;
            ui.back_button_drag_offset = button_pos - ui.mouse_pos;
            ui.back_button_op = BackButtonOp::Clicked;
            if let Some(f) = ui.on_back_button_pressed.as_mut() {
                f();
            }
        }

        if ui.back_button_op == BackButtonOp::Clicked
            && (ui.mouse_pos - ui.back_button_initial_mouse).length() > 5.0
        {
            ui.back_button_op = BackButtonOp::Dragging;
        }

        if ui.back_button_op == BackButtonOp::Dragging {
            button_pos = clamp_pos(ui.mouse_pos + ui.back_button_drag_offset);
            ui.config.cl_back_button_x = round_to_int(button_pos.x / screen.w * POSITION_SCALE);
            ui.config.cl_back_button_y = round_to_int(button_pos.y / screen.h * POSITION_SCALE);
            button_rect.x = button_pos.x;
            button_rect.y = button_pos.y;
        }

        if clicked || abrupted {
            let dispatch = result != 0 && clicked && ui.back_button_op == BackButtonOp::Clicked;
            if let Some(f) = ui.dispatch_input.as_mut().filter(|_| dispatch) {
                let mut event = InputEvent {
                    flags: FLAG_PRESS,
                    key: keys::KEY_ESCAPE,
                    input_count: 0,
                    text: String::new(),
                };
                f(&event);
                event.flags = FLAG_RELEASE;
                f(&event);
            }
            ui.back_button_op = BackButtonOp::None;
        }

        ui.back_button_rect = button_rect;
    }

    /// `RenderBackButton`.
    pub fn render_back_button(&mut self) {
        if self.ui.config.cl_back_button == 0 {
            return;
        }

        self.map_screen();

        let back_id = self.ui.back_button_id;
        let ui = &mut *self.ui;
        if ui.back_button_op != BackButtonOp::None {
            ui.set_active_item(Some(back_id));
        } else if ui.mouse_hovered(&ui.back_button_rect)
            && !ui.mouse_button(0)
            && !ui.mouse_button(1)
            && !ui.mouse_button(2)
        {
            ui.set_hot_item(Some(back_id));
        }

        let pressed = ui.back_button_op != BackButtonOp::None;
        let hovered = !pressed && ui.hot_item == Some(back_id);
        let alpha = if pressed {
            0.9
        } else if hovered {
            0.35
        } else {
            0.5
        };
        let rect = ui.back_button_rect;
        rect.draw(
            self.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, alpha),
            Corners::ALL,
            12.0,
        );

        self.text.set_font_preset(FontPreset::IconFont);
        self.text.set_render_flags(
            TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                | TEXT_RENDER_FLAG_NO_X_BEARING
                | TEXT_RENDER_FLAG_NO_Y_BEARING,
        );
        self.label(&rect, font_icon::CHEVRON_LEFT, rect.w * 0.5, TEXTALIGN_MC);
        self.text.set_render_flags(0);
        self.text.set_font_preset(FontPreset::DefaultFont);
    }

    // ---- tooltips ----

    /// `DoToolTip(pId, pNearRect, pText, WidthHint)`.
    pub fn do_tooltip(&mut self, id: UiId, near_rect: &UiRect, text: &str, width_hint: f32) {
        self.do_tooltip_ex(Tooltip::new(
            id,
            *near_rect,
            text,
            width_hint,
            TOOLTIP_FONTSIZE,
            false,
        ));
    }

    /// `DoToolTip(const CTooltip &)`.
    pub fn do_tooltip_ex(&mut self, tooltip: Tooltip) {
        let hot = self.ui.hot_item;
        self.ui.tooltips.do_tooltip(tooltip, hot);
    }

    /// `OnRenderTooltip`.
    pub fn on_render_tooltip(&mut self) {
        let mut tooltips = std::mem::take(&mut self.ui.tooltips);
        tooltips.on_render(self);
        self.ui.tooltips = tooltips;
    }
}

/// `str_comp_num(a, b, n) != 0`.
fn str_comp_num(a: &[u8], b: &[u8], n: usize) -> bool {
    for i in 0..n {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return true;
        }
        if x == 0 {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_sound_queue_respects_toggle_and_semantic_overrides() {
        let mut ui = Ui::new();
        ui.emit_sound(UiSoundKind::Activate);
        assert!(ui.take_sound_events().is_empty());

        ui.ui_sounds_enabled = true;
        ui.emit_sound(UiSoundKind::Hover);
        ui.emit_sound(UiSoundKind::Activate);
        ui.emit_sound(UiSoundKind::Tab);
        ui.emit_sound(UiSoundKind::Activate);
        ui.emit_sound(UiSoundKind::Checkbox);
        assert_eq!(
            ui.take_sound_events(),
            vec![UiSoundKind::Hover, UiSoundKind::Tab, UiSoundKind::Checkbox]
        );
        assert!(ui.take_sound_events().is_empty());

        ui.preview_sound_clip(2);
        assert_eq!(ui.take_sound_previews(), vec![2]);
        assert!(ui.take_sound_previews().is_empty());
    }
}
