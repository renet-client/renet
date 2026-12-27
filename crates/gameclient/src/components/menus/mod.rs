//! `CMenus` (`components/menus.{h,cpp}` and the `menus_*.cpp` pages): the
//! main menu, the server browser, the settings, the in-game menu and the
//! demo player controls.
//!
//! The original keeps `static CButtonContainer s_X;` (and other static
//! widget state) in its functions; here those live in [`Statics`], keyed by
//! a name, so every one keeps its own identity like the static's address.

use std::any::Any;
use std::collections::HashMap;

use renet_graphics::{ColorRgba, Corners, Graphics, QuadItem, TextureHandle};
use renet_text::{
    FontPreset, TEXT_RENDER_FLAG_NO_OVERSIZE, TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT,
    TEXT_RENDER_FLAG_NO_X_BEARING, TEXT_RENDER_FLAG_NO_Y_BEARING,
    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH, TEXTALIGN_MC, TEXTALIGN_ML,
};
use renet_ui::{
    BUTTONFLAG_LEFT, BUTTONFLAG_RIGHT, FONTMOD_HEIGHT, LabelProperties, LineInput, ListBox, UiCtx,
    UiId, UiRect, font_icon,
};

use crate::component::Ctx;

pub(crate) mod browser;
mod comp;
pub(crate) mod demo;
mod ingame;
mod render;
mod settings;
mod settings_appearance;
mod settings_assets;
mod settings_controls;
mod settings_ddnet;
mod settings_graphics;
mod settings_profiles;
mod settings_tee;
mod settings_tee7;
mod start;
pub(crate) mod touch_editor;
pub(crate) use settings_controls::{apply_extented_binds, sync_extented_binds};

pub const PAGE_NEWS: i32 = 1;
pub const PAGE_GAME: i32 = 2;
pub const PAGE_PLAYERS: i32 = 3;
pub const PAGE_SERVER_INFO: i32 = 4;
pub const PAGE_CALLVOTE: i32 = 5;
pub const PAGE_INTERNET: i32 = 6;
pub const PAGE_LAN: i32 = 7;
pub const PAGE_FAVORITES: i32 = 8;
pub const PAGE_FAVORITE_COMMUNITY_1: i32 = 9;
pub const PAGE_FAVORITE_COMMUNITY_5: i32 = 13;
pub const PAGE_DEMOS: i32 = 14;
pub const PAGE_SETTINGS: i32 = 15;
pub const PAGE_NETWORK: i32 = 16;
pub const PAGE_GHOST: i32 = 17;

pub const SETTINGS_LANGUAGE: usize = 0;
pub const SETTINGS_LENGTH: usize = 13;

pub const BIG_TAB_INTERNET: usize = 1;
pub const BIG_TAB_LAN: usize = 2;
pub const BIG_TAB_FAVORITES: usize = 3;
pub const BIT_TAB_FAVORITE_COMMUNITY_1: usize = 4;
pub const BIG_TAB_LENGTH: usize = 10;

pub const SMALL_TAB_HOME: usize = 0;
pub const SMALL_TAB_QUIT: usize = 1;
pub const SMALL_TAB_SETTINGS: usize = 2;
pub const SMALL_TAB_EDITOR: usize = 3;
pub const SMALL_TAB_DEMOBUTTON: usize = 4;
pub const SMALL_TAB_LENGTH: usize = 9;

pub const POPUP_NONE: i32 = 0;
pub const POPUP_MESSAGE: i32 = 1;
pub const POPUP_CONFIRM: i32 = 2;
pub const POPUP_FIRST_LAUNCH: i32 = 3;
pub const POPUP_JOIN_TUTORIAL: i32 = 4;
pub const POPUP_POINTS: i32 = 5;
pub const POPUP_DISCONNECTED: i32 = 6;
pub const POPUP_LANGUAGE: i32 = 7;
pub const POPUP_RENAME_DEMO: i32 = 8;
pub const POPUP_RENDER_DEMO: i32 = 9;
pub const POPUP_RENDER_DONE: i32 = 10;
pub const POPUP_PASSWORD: i32 = 11;
pub const POPUP_QUIT: i32 = 12;
pub const POPUP_RESTART: i32 = 13;
pub const POPUP_WARNING: i32 = 14;
pub const POPUP_SAVE_SKIN: i32 = 15;

/// Width of the image in `DoButton_Menu`, relative to the button height.
pub const BUTTON_IMAGE_WIDTH_FACTOR: f32 = 4.0;

/// `ms_ButtonHeight`.
pub const BUTTON_HEIGHT: f32 = 25.0;
/// `ms_ListheaderHeight`.
pub const LISTHEADER_HEIGHT: f32 = 17.0;

/// The icon font flags every icon button uses.
pub const ICON_RENDER_FLAGS: u32 = TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
    | TEXT_RENDER_FLAG_NO_X_BEARING
    | TEXT_RENDER_FLAG_NO_Y_BEARING
    | TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT
    | TEXT_RENDER_FLAG_NO_OVERSIZE;

/// `time_get_nanoseconds()`.
pub fn time_get_nanoseconds() -> i64 {
    let t = renet_net::time::time_get() as i128;
    let f = renet_net::time::time_freq() as i128;
    (t * 1_000_000_000 / f) as i64
}

/// `SUIAnimator`.
#[derive(Clone, Copy, Debug, Default)]
pub struct UiAnimator {
    pub active: bool,
    pub scale_label: bool,
    pub reposition_label: bool,
    pub time: i64,
    pub value: f32,
    pub x_offset: f32,
    pub y_offset: f32,
    pub w_offset: f32,
    pub h_offset: f32,
}

/// `TRISTATE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tristate {
    None,
    Some,
    All,
}

/// The function-level `static` widget state of the original, by name.
#[derive(Default)]
pub struct Statics {
    ids: HashMap<&'static str, UiId>,
    objects: HashMap<&'static str, Box<dyn Any>>,
}

impl Statics {
    /// `static CButtonContainer s_<key>;` (its id).
    pub fn id(&mut self, key: &'static str) -> UiId {
        *self.ids.entry(key).or_insert_with(UiId::new_unique)
    }

    /// Takes the static object `key` (made with `Default` the first time);
    /// give it back with [`Statics::put`].
    pub fn take<T: Default + 'static>(&mut self, key: &'static str) -> Box<T> {
        match self.objects.remove(key) {
            Some(b) => b.downcast::<T>().unwrap_or_default(),
            None => Box::default(),
        }
    }

    pub fn put<T: 'static>(&mut self, key: &'static str, value: Box<T>) {
        self.objects.insert(key, value);
    }
}

/// `CMenuImage`.
pub struct MenuImage {
    pub name: String,
    pub org_texture: TextureHandle,
    pub grey_texture: TextureHandle,
}

/// What the popup buttons do (`FPopupButtonCallback`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PopupCallback {
    #[default]
    Default,
    /// `PopupConfirmSwitchServer`.
    SwitchServer,
    /// `PopupConfirmRemoveFriend`.
    RemoveFriend,
    /// `ResetSettingsControls`.
    ResetControls,
    /// `PopupConfirmDisconnect`.
    Disconnect,
    /// `PopupConfirmDisconnectDummy`.
    DisconnectDummy,
    /// `PopupConfirmPlayDemo`.
    PlayDemo,
    /// `PopupConfirmDeleteDemo`.
    DeleteDemo,
    /// `PopupConfirmDeleteFolder`.
    DeleteDemoFolder,
    /// `PopupConfirmDemoReplaceVideo`.
    DemoReplaceVideo,
    /// `PopupConfirmDeleteSkin7`.
    DeleteSkin7,
    /// `PopupConfirmDeleteAsset`.
    DeleteAsset,
    /// `PopupConfirmDiscardTouchControlsChanges`.
    TouchDiscardChanges,
    /// `PopupConfirmResetTouchControls`.
    TouchResetControls,
    /// `PopupConfirmImportTouchControlsClipboard`.
    TouchImportClipboard,
    /// `PopupConfirmDeleteButton`.
    TouchDeleteButton,
    /// `PopupCancelDeselectButton`.
    TouchCancelDeselectButton,
    /// `PopupConfirmSelectedNotVisible`.
    TouchSelectedNotVisible,
    /// `PopupConfirmChangeSelectedButton`.
    TouchChangeSelectedButton,
    /// `PopupCancelChangeSelectedButton`.
    TouchCancelChangeSelectedButton,
    /// `PopupConfirmTurnOffEditor`.
    TouchTurnOffEditor,
    /// `PopupConfirmOpenWiki`.
    TouchOpenWiki,
}

#[derive(Clone, Debug, Default)]
struct PopupButton {
    label: String,
    next_popup: i32,
    callback: PopupCallback,
}

/// `CJoinTutorial::EStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TutorialStatus {
    Refreshing,
    ServerListError,
    NoTutorialAvailable,
}

/// `CJoinTutorial::ELocalServerState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LocalServerState {
    NotTried,
    Try,
    WaitingStop,
    WaitingStart,
}

/// `CJoinTutorial`.
struct JoinTutorial {
    queued: bool,
    status: TutorialStatus,
    try_refresh: bool,
    tried_refresh: bool,
    local_server_state: LocalServerState,
    state_change: i64,
}

/// The colours `UpdateColors` computes (`ms_GuiColor`, `ms_ColorTabbar*`).
#[derive(Clone, Copy, Debug)]
pub struct MenuColors {
    pub gui: ColorRgba,
    pub tabbar_inactive_outgame: ColorRgba,
    pub tabbar_active_outgame: ColorRgba,
    pub tabbar_hover_outgame: ColorRgba,
    pub tabbar_inactive_ingame: ColorRgba,
    pub tabbar_active_ingame: ColorRgba,
    pub tabbar_hover_ingame: ColorRgba,
    pub tabbar_inactive: ColorRgba,
    pub tabbar_active: ColorRgba,
    pub tabbar_hover: ColorRgba,
}

impl Default for MenuColors {
    fn default() -> Self {
        let z = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
        MenuColors {
            gui: z,
            tabbar_inactive_outgame: z,
            tabbar_active_outgame: z,
            tabbar_hover_outgame: z,
            tabbar_inactive_ingame: z,
            tabbar_active_ingame: z,
            tabbar_hover_ingame: z,
            tabbar_inactive: z,
            tabbar_active: ColorRgba::new(0.0, 0.0, 0.0, 0.5),
            tabbar_hover: z,
        }
    }
}

/// `CMenus`.
pub struct Menus {
    pub statics: Statics,
    pub(super) ingame: ingame::IngameState,
    /// `m_MenusIngameTouchControls`.
    pub(super) touch_editor: touch_editor::TouchEditor,
    pub(super) info_pages: ingame::InfoPagesState,
    pub(super) control_pages: ingame::ControlPagesState,
    pub(super) ghost_page: ingame::GhostPageState,
    pub demo_browser: demo::DemoBrowserState,
    pub demo_player_ui: demo::DemoPlayerUiState,
    pub(super) tee7: settings_tee7::Tee7State,
    /// The demo that `PopupConfirmPlayDemo` plays.
    pub(super) demo_play_target: Option<(String, i32)>,
    pub last_pause_change: f32,
    pub last_speed_change: f32,
    /// `m_Speed`: the speed index a demo is rendered at.
    pub speed: i32,
    /// `m_StartPaused`
    pub start_paused: bool,
    pub colors: MenuColors,

    pub is_init: bool,
    pub menu_page: i32,
    pub game_page: i32,
    pub popup: i32,
    pub show_start: bool,
    pub menu_active: bool,

    join_tutorial: JoinTutorial,
    create_default_favorite_communities: bool,
    force_refresh_lan_page: bool,

    pub menu_images: Vec<MenuImage>,

    /// `m_LoadingState.m_LastRender` (for `RenderLoadingDirect`).
    loading_last_render: i64,
    loading_current: i32,
    loading_total: i32,

    message_topic: String,
    message_body: String,
    message_button: String,

    popup_title: String,
    popup_message: String,
    popup_buttons: [PopupButton; 2],

    /// `m_ColorPickerPopupContext`.
    color_picker_popup_context: std::rc::Rc<std::cell::RefCell<renet_ui::ColorPickerPopupContext>>,
    /// The id of the color the picker popup edits (`m_pHslaColor`).
    color_picker_target: Option<UiId>,

    pub need_restart_graphics: bool,
    pub need_restart_sound: bool,
    pub need_sendinfo: bool,
    pub need_send_dummyinfo: bool,

    download_last_check_time: i64,
    download_last_check_size: i32,
    download_speed: f32,

    password_input: LineInput,
    player_name_input: LineInput,

    pub animators_big_page: [UiAnimator; BIG_TAB_LENGTH],
    pub animators_small_page: [UiAnimator; SMALL_TAB_LENGTH],
    pub animators_settings_tab: [UiAnimator; SETTINGS_LENGTH],

    popup_warning_last_time: i64,
    popup_warning_duration: i64,

    texture_blob: TextureHandle,
    direction_quad_container_index: i32,

    /// `static int s_Frame` of `Render`.
    render_frame: i32,
    /// `m_CommunityIcons`.
    pub(crate) community_icons: crate::components::community_icons::CommunityIcons,
    /// `static int s_SelectedLanguage` of `RenderLanguageSelection`.
    selected_language: i32,
    language_list_box: ListBox,
    /// The static widget state of the server browser page.
    browser: browser::BrowserState,
    /// The static widget state of the settings page.
    settings: settings::SettingsState,
    /// `s_aCols[COL_MAP].m_Width` (computed by the first frame).
    browser_map_col_width: f32,
    /// `&Language.m_Name` ids of the language list items.
    language_item_ids: Vec<UiId>,
    /// `m_ControlPageOpening`.
    pub control_page_opening: bool,

    in_settings_page: bool,
    start_menu_alpha: f32,
    start_menu_open_anim: f32,
    was_show_start: bool,
    last_popup: i32,
    popup_open_anim: f32,
    last_settings_page: i32,
    settings_page_anim: f32,

    /// Engine calls queued during the UI pass (they need the engine).
    pending: Vec<Pending>,
}

/// What `Render` asks of the engine or of other components; run once the
/// UI pass is over (the UI holds the input and the graphics meanwhile).
pub enum Pending {
    Quit,
    Restart,
    Disconnect,
    Connect(String, Option<String>),
    MouseModeRelative,
    ToggleLocalConsole,
    LanguageChange,
    RunLocalServer(Vec<String>),
    KillLocalServer,
    ConnectLocalServer,
    CancelConnectLocalServer,
}

impl Default for Menus {
    fn default() -> Self {
        Self::new()
    }
}

impl Menus {
    /// `CMenus()`.
    pub fn new() -> Self {
        let mut animators_settings_tab = [UiAnimator::default(); SETTINGS_LENGTH];
        for a in &mut animators_settings_tab {
            a.y_offset = -2.5;
            a.h_offset = 5.0;
            a.w_offset = 5.0;
            a.reposition_label = true;
        }
        let mut animators_big_page = [UiAnimator::default(); BIG_TAB_LENGTH];
        for a in &mut animators_big_page {
            a.y_offset = -5.0;
            a.h_offset = 5.0;
        }
        let mut animators_small_page = [UiAnimator::default(); SMALL_TAB_LENGTH];
        for a in &mut animators_small_page {
            a.y_offset = -2.5;
            a.h_offset = 2.5;
        }

        let password_input = LineInput::with_size(128);
        password_input.set_hidden(true);

        Menus {
            statics: Statics::default(),
            ingame: Default::default(),
            touch_editor: Default::default(),
            info_pages: Default::default(),
            control_pages: Default::default(),
            ghost_page: Default::default(),
            demo_browser: Default::default(),
            demo_player_ui: Default::default(),
            tee7: Default::default(),
            demo_play_target: None,
            last_pause_change: -1.0,
            last_speed_change: -1.0,
            speed: 4,
            start_paused: false,
            colors: MenuColors::default(),
            is_init: false,
            menu_page: 0,
            game_page: PAGE_GAME,
            popup: POPUP_NONE,
            show_start: true,
            menu_active: true,
            join_tutorial: JoinTutorial {
                queued: false,
                status: TutorialStatus::Refreshing,
                try_refresh: false,
                tried_refresh: false,
                local_server_state: LocalServerState::NotTried,
                state_change: 0,
            },
            create_default_favorite_communities: false,
            force_refresh_lan_page: false,
            menu_images: Vec::new(),
            loading_last_render: 0,
            loading_current: 0,
            loading_total: 0,
            message_topic: String::new(),
            message_body: String::new(),
            message_button: String::new(),
            popup_title: String::new(),
            popup_message: String::new(),
            popup_buttons: Default::default(),
            color_picker_popup_context: Default::default(),
            color_picker_target: None,
            need_restart_graphics: false,
            need_restart_sound: false,
            need_sendinfo: false,
            need_send_dummyinfo: false,
            download_last_check_time: 0,
            download_last_check_size: 0,
            download_speed: 0.0,
            password_input,
            player_name_input: LineInput::with_size(16),
            animators_big_page,
            animators_small_page,
            animators_settings_tab,
            popup_warning_last_time: 0,
            popup_warning_duration: 0,
            texture_blob: TextureHandle::default(),
            direction_quad_container_index: -1,
            render_frame: 0,
            community_icons: Default::default(),
            selected_language: -2,
            language_list_box: ListBox::new(),
            browser: browser::BrowserState::default(),
            settings: settings::SettingsState::default(),
            browser_map_col_width: -1.0,
            language_item_ids: Vec::new(),
            control_page_opening: false,
            in_settings_page: false,
            start_menu_alpha: 1.0,
            start_menu_open_anim: 0.0,
            was_show_start: false,
            last_popup: POPUP_NONE,
            popup_open_anim: 1.0,
            last_settings_page: -1,
            settings_page_anim: 1.0,
            pending: Vec::new(),
        }
    }

    // ---- buttons ---------------------------------------------------------

    /// `DoButton_Toggle`.
    pub fn do_button_toggle(
        &self,
        ui: &mut UiCtx<'_>,
        ctx: &Ctx<'_>,
        id: UiId,
        checked: i32,
        rect: &UiRect,
        active: bool,
        flags: u32,
    ) -> i32 {
        let tex = ctx
            .gs
            .image_textures
            .get(renet_protocol::data::IMAGE_GUIBUTTONS as usize)
            .copied()
            .unwrap_or_default();
        ui.gfx.texture_set(tex);
        ui.gfx.quads_begin();
        if !active {
            ui.gfx.set_color(ColorRgba::new(1.0, 1.0, 1.0, 0.5));
        }
        ui.gfx.select_sprite(
            if checked != 0 {
                renet_protocol::data::SPRITE_GUIBUTTON_ON
            } else {
                renet_protocol::data::SPRITE_GUIBUTTON_OFF
            },
            0,
        );
        ui.gfx
            .quads_draw_tl(&[QuadItem::new(rect.x, rect.y, rect.w, rect.h)]);
        if ui.ui.hot_item() == Some(id) && active {
            ui.gfx
                .select_sprite(renet_protocol::data::SPRITE_GUIBUTTON_HOVER, 0);
            ui.gfx
                .quads_draw_tl(&[QuadItem::new(rect.x, rect.y, rect.w, rect.h)]);
        }
        ui.gfx.quads_end();

        if active {
            ui.do_button_logic(id, checked, rect, flags)
        } else {
            0
        }
    }

    /// `DoButton_Menu` with the default arguments after `Flags`.
    pub fn do_button_menu_simple(
        &self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: i32,
        rect: &UiRect,
    ) -> i32 {
        self.do_button_menu(
            ui,
            id,
            text,
            checked,
            rect,
            BUTTONFLAG_LEFT,
            None,
            Corners::ALL,
            5.0,
            0.0,
            ColorRgba::new(1.0, 1.0, 1.0, 0.5),
            None,
        )
    }

    /// `DoButton_Menu`.
    #[allow(clippy::too_many_arguments)]
    pub fn do_button_menu(
        &self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: i32,
        rect: &UiRect,
        flags: u32,
        image_name: Option<&str>,
        corners: i32,
        rounding: f32,
        font_factor: f32,
        mut color: ColorRgba,
        image_hot_id: Option<UiId>,
    ) -> i32 {
        let base_color = if checked != 0 {
            ColorRgba::new(0.6, 0.6, 0.6, 0.5)
        } else {
            color
        };
        let hot = ui.ui.hot_item() == Some(id);
        let active = ui.ui.check_active_item(id);
        let anim_hover = ui.ui.anim_config.menu_anim_hover;
        let anim_other = ui.ui.anim_config.menu_anim_other;
        let (draw_rect, mul, pulse) = if anim_hover {
            let sample = ui.ui.anim.step_button(id, hot, active, checked != 0);
            let m = (1.0 + 0.5 * sample.hover) * (1.0 - sample.press) + 0.5 * sample.press;
            let limit = rect.w.min(rect.h) * 0.04;
            let inset = (sample.press * 1.1 - sample.hover * 0.55).clamp(-limit, limit);
            (rect.margin(inset), m, sample.pulse)
        } else {
            (*rect, ui.ui.button_color_mul(id), 0.0)
        };
        color = base_color;
        color.a = (color.a * mul + if anim_other { 0.25 * pulse } else { 0.0 }).min(0.95);
        color.a *= self.start_menu_alpha;

        draw_rect.draw(ui.gfx, color, corners, rounding);

        let mut text_rect = draw_rect;
        if let Some(image_name) = image_name {
            let (t, image) = draw_rect.v_split_right(draw_rect.h * BUTTON_IMAGE_WIDTH_FACTOR); // always correct ratio for image
            text_rect = t;

            // render image
            if let Some(img) = self.find_menu_image(image_name) {
                let image_hot = hot || (image_hot_id.is_some() && ui.ui.hot_item() == image_hot_id);
                ui.gfx.texture_set(if image_hot {
                    img.org_texture
                } else {
                    img.grey_texture
                });
                ui.gfx.wrap_clamp();
                ui.gfx.quads_begin();
                ui.gfx.set_color(ColorRgba::new(1.0, 1.0, 1.0, self.start_menu_alpha));
                ui.gfx
                    .quads_draw_tl(&[QuadItem::new(image.x, image.y, image.w, image.h)]);
                ui.gfx.quads_end();
                ui.gfx.wrap_normal();
            }
        }

        text_rect = text_rect.h_margin(if draw_rect.h >= 20.0 { 2.0 } else { 1.0 });
        text_rect = text_rect.h_margin((text_rect.h * font_factor) / 2.0);
        if self.start_menu_alpha < 0.999 {
            ui.text
                .set_text_color(ColorRgba::new(1.0, 1.0, 1.0, self.start_menu_alpha));
            ui.text
                .set_text_outline_color(ColorRgba::new(0.0, 0.0, 0.0, 0.5 * self.start_menu_alpha));
        }
        ui.do_label(
            &text_rect,
            text,
            text_rect.h * FONTMOD_HEIGHT,
            TEXTALIGN_MC,
            &LabelProperties::default(),
        );
        if self.start_menu_alpha < 0.999 {
            ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
            ui.text
                .set_text_outline_color(renet_text::DEFAULT_TEXT_OUTLINE_COLOR);
        }

        ui.do_button_logic(id, checked, rect, flags)
    }

    /// `DoButton_MenuTab`.
    #[allow(clippy::too_many_arguments)]
    pub fn do_button_menu_tab(
        &self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: bool,
        rect: &UiRect,
        corners: i32,
        animator: Option<&mut UiAnimator>,
        default_color: Option<ColorRgba>,
        active_color: Option<ColorRgba>,
        hover_color: Option<ColorRgba>,
        edge_rounding: f32,
    ) -> i32 {
        self.do_button_menu_tab_icon(
            ui,
            id,
            text,
            checked,
            rect,
            corners,
            animator,
            default_color,
            active_color,
            hover_color,
            edge_rounding,
            None,
        )
    }

    /// `DoButton_MenuTab` with its `pCommunityIcon`.
    #[allow(clippy::too_many_arguments)]
    pub fn do_button_menu_tab_icon(
        &self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: bool,
        rect: &UiRect,
        corners: i32,
        animator: Option<&mut UiAnimator>,
        default_color: Option<ColorRgba>,
        active_color: Option<ColorRgba>,
        hover_color: Option<ColorRgba>,
        edge_rounding: f32,
        community_icon: Option<&crate::components::community_icons::CommunityIcon>,
    ) -> i32 {
        let mouse_inside = ui.ui.hot_item() == Some(id);
        let pressed = ui.ui.check_active_item(id);
        let animate_tab = if self.in_settings_page {
            ui.ui.anim_config.menu_anim_settings
        } else {
            ui.ui.anim_config.menu_anim_hover
        };

        let mut r = *rect;
        let has_animator = animator.is_some();
        let mut reposition_label = false;
        let mut scale_label = false;

        let sample = if animate_tab {
            Some(ui.ui.anim.step_button(id, mouse_inside, pressed, checked))
        } else {
            None
        };

        if let Some(a) = animator {
            if let Some(s) = sample {
                let target = if checked || mouse_inside { 1.0 } else { 0.0 };
                let amount = s.active.max(s.hover);
                a.active = checked || mouse_inside;
                a.value = if amount > 0.001 || target > 0.0 {
                    amount
                } else {
                    0.0
                };
                a.time = time_get_nanoseconds();
            } else {
                let time = time_get_nanoseconds();

                if a.time + 100_000_000 < time {
                    a.value = if a.active { 1.0 } else { 0.0 };
                    a.time = time;
                }

                a.active = checked || mouse_inside;

                let step = ((time - a.time) as f64 / 100_000_000.0) as f32;
                if a.active {
                    a.value = (a.value + step).clamp(0.0, 1.0);
                } else {
                    a.value = (a.value - step).clamp(0.0, 1.0);
                }
                a.time = time;
            }

            r.w += a.value * a.w_offset;
            r.h += a.value * a.h_offset;
            r.x += a.value * a.x_offset;
            r.y += a.value * a.y_offset;

            reposition_label = a.reposition_label;
            scale_label = a.scale_label;
        }

        let draw_color = if let Some(s) = sample {
            let def_c = default_color.unwrap_or(self.colors.tabbar_inactive);
            let hov_c = hover_color.unwrap_or(self.colors.tabbar_hover);
            let act_c = active_color.unwrap_or(self.colors.tabbar_active);
            let lerp_c = |a: ColorRgba, b: ColorRgba, t: f32| ColorRgba::new(
                a.r + (b.r - a.r) * t,
                a.g + (b.g - a.g) * t,
                a.b + (b.b - a.b) * t,
                a.a + (b.a - a.a) * t,
            );
            let base = lerp_c(def_c, hov_c, s.hover);
            let mut blended = lerp_c(base, act_c, s.active);
            let press_dim = 1.0 - 0.18 * s.press;
            blended.r *= press_dim;
            blended.g *= press_dim;
            blended.b *= press_dim;
            if s.press > 0.01 {
                r = r.margin(s.press * 0.7);
            }
            blended
        } else if checked {
            active_color.unwrap_or(self.colors.tabbar_active)
        } else if mouse_inside {
            hover_color.unwrap_or(self.colors.tabbar_hover)
        } else {
            default_color.unwrap_or(self.colors.tabbar_inactive)
        };
        r.draw(ui.gfx, draw_color, corners, edge_rounding);

        if has_animator {
            if reposition_label {
                r.x += r.w - rect.w + r.x - rect.x;
                r.y += r.h - rect.h + r.y - rect.y;
            }

            if !scale_label {
                r.w = rect.w;
                r.h = rect.h;
            }
        }

        if let Some(icon) = community_icon {
            let community_icon = r.margin(2.0);
            crate::components::community_icons::CommunityIcons::render(
                ui.gfx,
                icon,
                community_icon,
                true,
            );
        } else {
            let label = r.h_margin(2.0);
            ui.do_label(
                &label,
                text,
                label.h * FONTMOD_HEIGHT,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
        }

        let ret = ui.do_button_logic(id, if checked { 1 } else { 0 }, rect, BUTTONFLAG_LEFT);
        if ret != 0 && !checked {
            ui.ui.emit_sound(renet_ui::UiSoundKind::Tab);
        }
        ret
    }

    /// `DoButton_GridHeader`.
    pub fn do_button_grid_header(
        &self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: i32,
        rect: &UiRect,
        align: i32,
    ) -> i32 {
        if checked == 2 {
            rect.draw(
                ui.gfx,
                ColorRgba::new(1.0, 0.98, 0.5, 0.55),
                Corners::T,
                5.0,
            );
        } else if checked != 0 {
            rect.draw(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 0.5), Corners::T, 5.0);
        }

        let temp = rect.v_margin(5.0);
        ui.do_label(
            &temp,
            text,
            rect.h * FONTMOD_HEIGHT,
            align,
            &LabelProperties::default(),
        );
        ui.do_button_logic(id, checked, rect, BUTTONFLAG_LEFT)
    }

    /// `DoButton_CheckBox_Common`.
    pub fn do_button_checkbox_common(
        &self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        box_text: &str,
        rect: &UiRect,
        flags: u32,
    ) -> i32 {
        let (b, label) = rect.v_split_left(rect.h);
        let (_, label) = label.v_split_left(5.0);

        let b_base = b.margin(2.0);
        let checkable = box_text.starts_with('X');
        let anim_other = ui.ui.anim_config.menu_anim_other;
        let (b, mul, check_anim) = if anim_other {
            let checked_target = if checkable { 1.0 } else { 0.0 };
            let hot = ui.ui.hot_item() == Some(id);
            let pressed = ui.ui.check_active_item(id);
            let sample = ui.ui.anim.step_checkbox(id, checked_target, hot, pressed);
            let m = (1.0 + 0.5 * sample.hover) * (1.0 - sample.press) + 0.5 * sample.press;
            (b_base.margin(sample.press * 0.9), m, sample.checked)
        } else {
            (
                b_base,
                ui.ui.button_color_mul(id),
                if checkable { 1.0 } else { 0.0 },
            )
        };

        b.draw(
            ui.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.25 * mul),
            Corners::ALL,
            3.0,
        );

        let is_toggle_box = checkable || box_text.is_empty();
        if is_toggle_box && check_anim > 0.02 {
            let scale = 0.40 + 0.60 * check_anim;
            let mark_rect = b.margin((b.h * (1.0 - scale)) * 0.5);
            ui.text.set_render_flags(
                TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                    | TEXT_RENDER_FLAG_NO_X_BEARING
                    | TEXT_RENDER_FLAG_NO_Y_BEARING
                    | TEXT_RENDER_FLAG_NO_OVERSIZE
                    | TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT,
            );
            ui.text.set_font_preset(FontPreset::IconFont);
            ui.text
                .set_text_color(ColorRgba::new(1.0, 1.0, 1.0, check_anim));
            ui.text
                .set_text_outline_color(ColorRgba::new(0.0, 0.0, 0.0, 0.5 * check_anim));
            ui.do_label(
                &mark_rect,
                font_icon::XMARK,
                mark_rect.h * FONTMOD_HEIGHT,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
            ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
            ui.text
                .set_text_outline_color(renet_text::DEFAULT_TEXT_OUTLINE_COLOR);
            ui.text.set_font_preset(FontPreset::DefaultFont);
        } else if !is_toggle_box {
            ui.do_label(
                &b,
                box_text,
                b.h * FONTMOD_HEIGHT,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
        }

        ui.text.set_render_flags(0);
        ui.do_label(
            &label,
            text,
            b_base.h * FONTMOD_HEIGHT,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );

        let ret = ui.do_button_logic(id, 0, rect, flags);
        if ret != 0 {
            ui.ui.emit_sound(renet_ui::UiSoundKind::Checkbox);
        }
        ret
    }

    /// `DoLine_ColorPicker`: `value` is the packed HSLA config variable,
    /// `value_id` its address.
    #[allow(clippy::too_many_arguments)]
    pub fn do_line_color_picker(
        &mut self,
        ui: &mut UiCtx<'_>,
        reset_id: UiId,
        line_size: f32,
        label_size: f32,
        bottom_margin: f32,
        main_rect: &mut UiRect,
        text: &str,
        value: &mut u32,
        value_id: UiId,
        default_color: ColorRgba,
        check_box_spacing: bool,
        check_box: Option<(UiId, &mut i32)>,
        alpha: bool,
    ) -> renet_ui::color::ColorHsla {
        let (section, rest) = main_rect.h_split_top(line_size);
        *main_rect = rest.h_split_top(bottom_margin).1;

        let (section, reset_button) = section.v_split_right(60.0);
        let (section, _) = section.v_split_right(8.0);
        let (section, color_picker_button) = section.v_split_right(section.h);
        let (mut label, _) = section.v_split_right(8.0);

        let has_check_box = check_box.is_some();
        if let Some((id, v)) = check_box {
            label = label.margin(2.0);
            if self.do_button_checkbox(ui, id, text, *v != 0, &label) != 0 {
                *v ^= 1;
            }
        } else if check_box_spacing {
            label = label.v_split_left(label.h + 5.0).1;
        }
        if !has_check_box {
            ui.do_label(
                &label,
                text,
                label_size,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
        }

        let picked = self.do_button_color_picker(ui, &color_picker_button, value, value_id, alpha);

        let reset_button = reset_button.h_margin(2.0);
        if self.do_button_menu(
            ui,
            reset_id,
            &crate::localization::localize("Reset"),
            0,
            &reset_button,
            BUTTONFLAG_LEFT,
            None,
            Corners::ALL,
            4.0,
            0.1,
            ColorRgba::new(1.0, 1.0, 1.0, 0.25),
            None,
        ) != 0
        {
            *value = renet_ui::color::rgb_to_hsl(default_color).pack(alpha);
            if ui.ui.anim_config.menu_anim_other {
                ui.ui.anim.trigger_pulse(reset_id);
            }
        }

        picked
    }

    /// `DoButton_ColorPicker`.
    pub fn do_button_color_picker(
        &mut self,
        ui: &mut UiCtx<'_>,
        rect: &UiRect,
        value: &mut u32,
        value_id: UiId,
        alpha: bool,
    ) -> renet_ui::color::ColorHsla {
        use renet_ui::color::{ColorHsla, hsl_to_hsv, hsl_to_rgb, hsv_to_hsl, hsv_to_rgb};

        // the popup writes through `m_pHslaColor` every frame
        let popup_id = self.color_picker_popup_context.borrow().id();
        if self.color_picker_target == Some(value_id) {
            if let Some(v) = self.color_picker_popup_context.borrow().hsla_color {
                *value = v;
            }
            if !ui.ui.is_popup_open_id(popup_id) {
                self.color_picker_target = None;
            }
        }

        let c = renet_console::ColorHSLA::from_packed(*value, alpha);
        let mut hsla_color = ColorHsla::new(c.x, c.y, c.z, c.a);

        let mut outline = ColorRgba::new(1.0, 1.0, 1.0, 0.25);
        outline.a *= ui.ui.button_color_mul(value_id);

        let inner = rect.margin(3.0);
        rect.draw(ui.gfx, outline, Corners::ALL, 4.0);
        inner.draw(ui.gfx, hsl_to_rgb(hsla_color), Corners::ALL, 4.0);

        if ui.do_button_logic(value_id, 0, rect, BUTTONFLAG_LEFT) != 0 {
            {
                let mut ctx = self.color_picker_popup_context.borrow_mut();
                ctx.hsla_color = Some(*value);
                ctx.hsla_color_value = hsla_color;
                ctx.hsva_color = hsl_to_hsv(hsla_color);
                ctx.rgba_color = hsv_to_rgb(ctx.hsva_color);
                ctx.alpha = alpha;
            }
            self.color_picker_target = Some(value_id);
            let (x, y) = (ui.ui.mouse_x(), ui.ui.mouse_y());
            let context = self.color_picker_popup_context.clone();
            ui.show_popup_color_picker(x, y, &context);
        } else if ui.ui.is_popup_open_id(popup_id) && self.color_picker_target == Some(value_id) {
            hsla_color = hsv_to_hsl(self.color_picker_popup_context.borrow().hsva_color);
        }

        hsla_color
    }

    /// `DoButton_CheckBox`.
    pub fn do_button_checkbox(
        &self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: bool,
        rect: &UiRect,
    ) -> i32 {
        self.do_button_checkbox_common(
            ui,
            id,
            text,
            if checked { "X" } else { "" },
            rect,
            BUTTONFLAG_LEFT,
        )
    }

    /// `DoButton_CheckBox_Number`.
    pub fn do_button_checkbox_number(
        &self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: i32,
        rect: &UiRect,
    ) -> i32 {
        let buf = checked.to_string();
        self.do_button_checkbox_common(ui, id, text, &buf, rect, BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT)
    }

    /// `DoButton_CheckBox_Tristate`.
    pub fn do_button_checkbox_tristate(
        &self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: Tristate,
        rect: &UiRect,
    ) -> i32 {
        let b = match checked {
            Tristate::None => "",
            Tristate::Some => "O",
            Tristate::All => "X",
        };
        self.do_button_checkbox_common(ui, id, text, b, rect, BUTTONFLAG_LEFT)
    }

    /// `DoButton_CheckBoxAutoVMarginAndSet`.
    pub fn do_button_checkbox_auto_vmargin_and_set(
        &self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        value: &mut i32,
        rect: &mut UiRect,
        vmargin: f32,
    ) -> i32 {
        let (checkbox_rect, rest) = rect.h_split_top(vmargin);
        *rect = rest;
        let logic = self.do_button_checkbox_common(
            ui,
            id,
            text,
            if *value != 0 { "X" } else { "" },
            &checkbox_rect,
            BUTTONFLAG_LEFT,
        );
        if logic != 0 {
            *value ^= 1;
        }
        logic
    }

    /// `DoLine_RadioMenu`.
    pub fn do_line_radio_menu(
        &self,
        ui: &mut UiCtx<'_>,
        view: &mut UiRect,
        label_text: &str,
        ids: &[UiId],
        labels: &[String],
        values: &[i32],
        value: &mut i32,
    ) -> bool {
        assert_eq!(
            ids.len(),
            values.len(),
            "vButtonContainers and vValues must have the same size"
        );
        assert_eq!(
            ids.len(),
            labels.len(),
            "vButtonContainers and vLabels must have the same size"
        );
        let n = ids.len();
        let spacing = 2.0;
        let button_height = 20.0;
        let (_, v) = view.h_split_top(spacing);
        let (buttons, v) = v.h_split_top(button_height);
        *view = v;
        let (label, buttons) = buttons.v_split_mid(10.0);
        let mut buttons = buttons.h_margin(2.0);
        ui.do_label(
            &label,
            label_text,
            13.0,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );
        let w = buttons.w / n as f32;
        let mut pressed = false;
        for i in 0..n {
            let (button, rest) = buttons.v_split_left(w);
            buttons = rest;
            let mut corner = Corners::NONE;
            if i == 0 {
                corner = Corners::L;
            }
            if i == n - 1 {
                corner = Corners::R;
            }
            if self.do_button_menu(
                ui,
                ids[i],
                &labels[i],
                if values[i] == *value { 1 } else { 0 },
                &button,
                BUTTONFLAG_LEFT,
                None,
                corner,
                5.0,
                0.0,
                ColorRgba::new(1.0, 1.0, 1.0, 0.5),
                None,
            ) != 0
            {
                pressed = true;
                *value = values[i];
            }
        }
        pressed
    }

    /// `FindMenuImage`.
    pub fn find_menu_image(&self, name: &str) -> Option<&MenuImage> {
        self.menu_images.iter().find(|i| i.name == name)
    }

    // ---- popups ----------------------------------------------------------

    /// `PopupMessage`.
    pub fn popup_message_ex(
        &mut self,
        ui: &mut renet_ui::Ui,
        title: &str,
        message: &str,
        button_label: &str,
        next_popup: i32,
    ) {
        // reset active item
        ui.set_active_item(None);

        self.popup_title = renet_console::cstr::copy_trunc_str(title, 128);
        self.popup_message = renet_console::cstr::copy_trunc_str(message, 4096 + 256);
        self.popup_buttons[0] = PopupButton {
            label: renet_console::cstr::copy_trunc_str(button_label, 64),
            next_popup,
            callback: PopupCallback::Default,
        };
        self.popup = POPUP_MESSAGE;
    }

    /// `PopupConfirm`.
    #[allow(clippy::too_many_arguments)]
    pub fn popup_confirm(
        &mut self,
        ui: &mut renet_ui::Ui,
        title: &str,
        message: &str,
        confirm_button_label: &str,
        cancel_button_label: &str,
        confirm_callback: PopupCallback,
        confirm_next_popup: i32,
        cancel_callback: PopupCallback,
        cancel_next_popup: i32,
    ) {
        // reset active item
        ui.set_active_item(None);

        self.popup_title = renet_console::cstr::copy_trunc_str(title, 128);
        self.popup_message = renet_console::cstr::copy_trunc_str(message, 4096 + 256);
        self.popup_buttons[0] = PopupButton {
            label: renet_console::cstr::copy_trunc_str(confirm_button_label, 64),
            next_popup: confirm_next_popup,
            callback: confirm_callback,
        };
        self.popup_buttons[1] = PopupButton {
            label: renet_console::cstr::copy_trunc_str(cancel_button_label, 64),
            next_popup: cancel_next_popup,
            callback: cancel_callback,
        };
        self.popup = POPUP_CONFIRM;
    }

    fn run_popup_callback(&mut self, ui: &mut renet_ui::Ui, ctx: &mut Ctx<'_>, cb: PopupCallback) {
        match cb {
            PopupCallback::Default => {}
            PopupCallback::SwitchServer => {
                let addr = self.browser.next_server.clone();
                self.pending.push(Pending::Connect(addr, None));
            }
            PopupCallback::RemoveFriend => self.popup_confirm_remove_friend(ctx),
            PopupCallback::ResetControls => self.reset_settings_controls(ctx),
            PopupCallback::Disconnect => self.popup_confirm_disconnect(),
            PopupCallback::DisconnectDummy => self.popup_confirm_disconnect_dummy(ctx),
            PopupCallback::PlayDemo => self.popup_confirm_play_demo(ctx),
            PopupCallback::DeleteDemo => self.popup_confirm_delete_demo(ui, ctx, false),
            PopupCallback::DeleteDemoFolder => self.popup_confirm_delete_demo(ui, ctx, true),
            PopupCallback::DemoReplaceVideo => self.popup_confirm_demo_replace_video(ctx),
            PopupCallback::DeleteSkin7 => self.popup_confirm_delete_skin7(ui, ctx),
            PopupCallback::DeleteAsset => self.popup_confirm_delete_asset(ui, ctx),
            cb => self.run_touch_popup_callback(ui, ctx, cb),
        }
    }

    /// `SetMenuPage`.
    pub fn set_menu_page(&mut self, ctx: &mut Ctx<'_>, new_page: i32) {
        let old_page = self.menu_page;
        self.menu_page = new_page;
        if (PAGE_INTERNET..=PAGE_FAVORITE_COMMUNITY_5).contains(&new_page) {
            ctx.client.config_mut().ui_page = new_page;
            let mut force_refresh = false;
            if self.force_refresh_lan_page && new_page == PAGE_LAN {
                force_refresh = true;
                self.force_refresh_lan_page = false;
            }
            if old_page != new_page || force_refresh {
                self.refresh_browser_tab(ctx, force_refresh);
            }
        }
    }

    /// `RefreshBrowserTab`.
    pub fn refresh_browser_tab(&mut self, ctx: &mut Ctx<'_>, force: bool) {
        use renet_engine::serverbrowser::{
            TYPE_FAVORITE_COMMUNITY_1, TYPE_FAVORITES, TYPE_INTERNET, TYPE_LAN,
        };
        let ui_page = ctx.config().ui_page;
        let current = ctx.client.server_browser.borrow().get_current_type();
        let browser_type = if ui_page == PAGE_INTERNET {
            TYPE_INTERNET
        } else if ui_page == PAGE_LAN {
            TYPE_LAN
        } else if ui_page == PAGE_FAVORITES {
            TYPE_FAVORITES
        } else if (PAGE_FAVORITE_COMMUNITY_1..=PAGE_FAVORITE_COMMUNITY_5).contains(&ui_page) {
            ui_page - PAGE_FAVORITE_COMMUNITY_1 + TYPE_FAVORITE_COMMUNITY_1
        } else {
            return;
        };
        if force || current != browser_type {
            if browser_type != TYPE_LAN && (force || current == TYPE_LAN) {
                ctx.client.request_ddnet_info();
            }
            ctx.client.server_browser_refresh(browser_type, false);
            self.update_community_cache(ctx, true);
        }
    }

    /// `UpdateCommunityCache` (the browser page caches its community
    /// filters; done with the browser page).
    pub fn update_community_cache(&mut self, ctx: &mut Ctx<'_>, force: bool) {
        self.update_community_cache_impl(ctx, force);
    }

    /// `JoinTutorial`.
    pub fn join_tutorial(&mut self) {
        self.join_tutorial.queued = true;
        self.join_tutorial.status = TutorialStatus::Refreshing;
        self.join_tutorial.try_refresh = false;
        self.join_tutorial.tried_refresh = false;
        self.join_tutorial.local_server_state = LocalServerState::NotTried;
        self.join_tutorial.state_change = time_get_nanoseconds();
    }

    /// `UpdateColors`.
    fn update_colors(&mut self, ctx: &Ctx<'_>) {
        let gui = hsla_alpha(ctx.config().ui_color);
        let c = &mut self.colors;
        c.gui = gui;
        c.tabbar_inactive_outgame = ColorRgba::new(0.0, 0.0, 0.0, 0.25);
        c.tabbar_active_outgame = ColorRgba::new(0.0, 0.0, 0.0, 0.5);
        c.tabbar_hover_outgame = ColorRgba::new(1.0, 1.0, 1.0, 0.25);

        let scale_i = 0.5;
        let scale_a = 0.2;

        c.tabbar_inactive_ingame = ColorRgba::new(
            gui.r * scale_i,
            gui.g * scale_i,
            gui.b * scale_i,
            gui.a * 0.8,
        );
        c.tabbar_active_ingame =
            ColorRgba::new(gui.r * scale_a, gui.g * scale_a, gui.b * scale_a, gui.a);
        c.tabbar_hover_ingame = ColorRgba::new(1.0, 1.0, 1.0, 0.75);
    }

    /// `RenderBackground`.
    pub fn render_background(&self, gfx: &mut Graphics, global_time: f32) {
        let screen_height = 300.0;
        let screen_width = screen_height * gfx.screen_aspect();
        gfx.map_screen_to_size(screen_width, screen_height);

        // render background color
        gfx.texture_clear();
        gfx.quads_begin();
        let mut c = self.colors.gui;
        c.a = 1.0;
        gfx.set_color(c);
        gfx.quads_draw_tl(&[QuadItem::new(0.0, 0.0, screen_width, screen_height)]);
        gfx.quads_end();

        // render the tiles
        gfx.texture_clear();
        gfx.quads_begin();
        gfx.set_color(ColorRgba::new(0.0, 0.0, 0.0, 0.045));
        let size = 15.0f32;
        let offset_time = (global_time * 0.15) % 2.0;
        let mut items: Vec<QuadItem> = Vec::with_capacity(64);
        let num_items_width = (screen_width / size).ceil() as i32;
        let num_items_height = (screen_height / size).ceil() as i32;
        for y in -2..num_items_height {
            let mut x = 0;
            while x < num_items_width + 4 {
                items.push(QuadItem::new(
                    (x as f32 - 2.0 * offset_time + (y & 1) as f32) * size,
                    (y as f32 + offset_time) * size,
                    size,
                    size,
                ));
                if items.len() == 64 {
                    gfx.quads_draw_tl(&items);
                    items.clear();
                }
                x += 2;
            }
        }
        if !items.is_empty() {
            gfx.quads_draw_tl(&items);
        }
        gfx.quads_end();

        // render border fade
        gfx.texture_set(self.texture_blob);
        gfx.quads_begin();
        gfx.set_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
        gfx.quads_draw_tl(&[QuadItem::new(
            -100.0,
            -100.0,
            screen_width + 200.0,
            screen_height + 200.0,
        )]);
        gfx.quads_end();
    }
}

/// `ms_GuiColor = color_cast<ColorRGBA>(ColorHSLA(g_Config.m_UiColor, true))`.
pub(super) fn hsla_alpha(packed: u32) -> ColorRgba {
    let c = renet_console::ColorHSLA::from_packed(packed, true).to_rgba();
    ColorRgba::new(c.x, c.y, c.z, c.a)
}
