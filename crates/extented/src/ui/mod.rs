//! Settings UI for the `Extented` section (`Visuals`, `QoL`, `Network & Input`).

mod bind_wheel;
mod camera;
mod chat_filter;
mod desktop_notify;
mod floating_chat;
mod freeze_hook;
mod gores;
mod info_panel;
mod jump_height;
mod network_input;
mod network_input_latency;
mod notifications;
mod qol;
mod visuals;
mod visuals_bc;
mod visuals_color;
mod visuals_extra;
mod visuals_fx;
mod widgets;

use bind_wheel::BindWheelUiState;
use camera::CameraUiState;
use chat_filter::ChatFilterUiState;
use desktop_notify::QolExtraUiState;
use floating_chat::FloatingChatUiState;
use freeze_hook::FreezeHookUiState;
use info_panel::InfoPanelUiState;
use network_input::NetworkInputUiState;
use notifications::NotificationCenterUiState;
use qol::{AccidentalPressUiState, ChatTranslationUiState, EnhancedChatUiState};
use visuals_bc::VisualsBcUiState;
use visuals_color::VisualsColorUiState;
use visuals_extra::VisualsExtraUiState;
use visuals_fx::VisualsFxUiState;

use renet_graphics::{ColorRgba, Corners};
use renet_ui::{ButtonContainer, ScrollRegion, ScrollRegionParams, UiCtx, UiId, UiRect};

use crate::config::ExtentedConfig;
use crate::features::ChatLanguageOption;
pub use widgets::{
    ExtColorPickerState, ExtDropDownState, ExtEditBoxState, ExtSliderState,
    ExtToggleSelectorState, ROW_HEIGHT, ToggleSelectorLayout, ext_checkbox, ext_color_picker,
    ext_color_picker_alpha, ext_dropdown, ext_edit_box, ext_slider, ext_toggle_selector,
};

const TAB_VISUALS: usize = 0;
const TAB_QOL: usize = 1;
const TAB_BIND_WHEEL: usize = 2;
const TAB_NETWORK_INPUT: usize = 3;
const NUM_TABS: usize = 4;

/// Snapshot of core DDNet Anti-Ping settings exposed inside `Network & Input`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AntiPingUiSettings {
    pub antiping: i32,
    pub players: i32,
    pub grenade: i32,
    pub weapons: i32,
    pub smooth: i32,
    pub gunfire: i32,
    pub preinput: i32,
    pub limit: i32,
    pub percent: i32,
}

/// Host callbacks implemented by `gameclient` so `renet-extented` stays
/// decoupled from `gameclient` internals.
pub trait ExtentedUiHost {
    fn localize(&self, key: &str) -> String;
    fn tab_button(
        &self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: bool,
        rect: &UiRect,
        corners: i32,
    ) -> bool;
    fn checkbox(
        &self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        value: &mut i32,
        rect: &mut UiRect,
        line_size: f32,
    ) -> bool;
    fn show_message(&mut self, ui: &mut UiCtx<'_>, title: &str, message: &str, button: &str);
    fn on_font_changed(&mut self, ui: &mut UiCtx<'_>, font_name: &str);
    fn on_font_size_changed(&mut self, ui: &mut UiCtx<'_>, font_size_pct: i32);
    fn open_fonts_dir(&self);
    fn banned_words_path(&self) -> String {
        String::new()
    }
    fn banned_words_status(&self) -> (bool, usize) {
        (false, 0)
    }
    fn open_save_dir(&self) {}
    fn reload_banned_words(&mut self) {}
    fn bind_key_reader(
        &mut self,
        _ui: &mut UiCtx<'_>,
        _rect: &UiRect,
        _command: &str,
        _reader_btn: &ButtonContainer,
        _clear_btn: &ButtonContainer,
    ) -> bool {
        false
    }
    fn save_config(&self, cfg: &ExtentedConfig);
    fn prediction_margin(&self) -> i32;
    fn set_prediction_margin(&mut self, value: i32);
    fn sub_tick_aiming(&self) -> i32;
    fn set_sub_tick_aiming(&mut self, value: i32);
    fn antiping_settings(&self) -> AntiPingUiSettings {
        AntiPingUiSettings::default()
    }
    fn set_antiping_settings(&mut self, _settings: AntiPingUiSettings) {}
    fn color_picker_line(
        &mut self,
        ui: &mut UiCtx<'_>,
        reset_id: UiId,
        value_id: UiId,
        rect: &UiRect,
        label: &str,
        value: &mut u32,
        default_color: ColorRgba,
        alpha: bool,
    );
    fn clear_cursor_draw(&mut self);
    fn render_weapon_laser_preview(
        &mut self,
        _ui: &mut UiCtx<'_>,
        _rect: &UiRect,
        _cfg: &ExtentedConfig,
        _is_shotgun: bool,
    ) {
    }
    fn translation_languages(&self) -> Vec<ChatLanguageOption> {
        Vec::new()
    }
    fn active_language_preview(&self) -> (String, String) {
        (
            String::from("English"),
            crate::features::font_preview_sample("en", "The quick brown fox jumps over the lazy dog"),
        )
    }
}

/// Persistent widget IDs and scroll/dropdown states for the `Extented` tab.
pub struct ExtentedUiState {
    pub(super) cur_tab: usize,
    pub(super) tab_ids: [UiId; NUM_TABS],
    pub(super) scroll: ScrollRegion,
    pub(super) font_drop_down: ExtDropDownState,
    pub(super) font_dir_btn: ButtonContainer,
    pub(super) font_size: ExtSliderState,
    pub(super) hammer_drop_down: ExtDropDownState,
    pub(super) white_feet_id: UiId,
    pub(super) jump_height_id: UiId,
    pub(super) jump_height_help_button: ButtonContainer,
    pub(super) jump_height_color: ExtColorPickerState,
    pub(super) jump_height_size: ExtSliderState,
    pub(super) jump_height_alpha: ExtSliderState,
    pub(super) jump_height_ceiling_stop_id: UiId,
    pub(super) jump_height_hide_no_jump_id: UiId,
    pub(super) ping_circle_id: UiId,
    pub(super) ping_position_toggle: ExtToggleSelectorState,
    pub(super) ping_style_drop_down: ExtDropDownState,
    pub(super) ping_hide_ms_id: UiId,
    pub(super) country_flag_id: UiId,
    pub(super) nameplate_finish_flag_id: UiId,
    pub(super) nameplate_spec_dim_id: UiId,
    pub(super) nameplate_menu_icon_id: UiId,
    pub(super) hide_menu_status_id: UiId,
    pub(super) menu_tee_cursor_id: UiId,
    pub(super) menu_anim_hover_id: UiId,
    pub(super) menu_anim_settings_id: UiId,
    pub(super) menu_anim_other_id: UiId,
    pub(super) menu_ui_sounds_id: UiId,
    pub(super) menu_ui_sound_dropdowns: [ExtDropDownState; 8],
    pub(super) tab_switch_anim: f32,
    pub(super) prev_tab: usize,
    pub(super) camera: CameraUiState,
    pub(super) emote_wheel_anim: ExtSliderState,
    pub(super) emote_wheel_anim_mode_toggle: ExtToggleSelectorState,
    pub(super) emote_wheel_hover_scale_id: UiId,
    pub(super) emote_wheel_hover_anim: ExtSliderState,
    pub(super) hud_weapon_anim_drop_down: ExtDropDownState,
    pub(super) hud_last_notify_id: UiId,
    pub(super) hud_last_notify_others_id: UiId,
    pub(super) hud_last_notify_team_only_id: UiId,
    pub(super) hud_last_notify_ignore_dummy_id: UiId,
    pub(super) hud_last_notify_text: ExtEditBoxState,
    pub(super) hud_last_notify_size: ExtSliderState,
    pub(super) hud_last_notify_text_color: ExtColorPickerState,
    pub(super) hud_last_notify_bg_color: ExtColorPickerState,
    pub(super) hud_last_notify_bg_alpha: ExtSliderState,
    pub(super) hud_last_notify_offset_x: ExtSliderState,
    pub(super) hud_last_notify_offset_y: ExtSliderState,
    visuals_extra: VisualsExtraUiState,
    visuals_bc: VisualsBcUiState,
    visuals_color: VisualsColorUiState,
    visuals_fx: VisualsFxUiState,
    floating_chat: FloatingChatUiState,
    freeze_hook: FreezeHookUiState,
    pub(super) mention_bubbles_id: UiId,
    pub(super) mention_bubbles_hide_in_floating_id: UiId,
    pub(super) mention_bubbles_size: ExtSliderState,
    pub(super) mention_bubbles_x: ExtSliderState,
    pub(super) mention_bubbles_y: ExtSliderState,
    pub(super) mention_bubbles_duration: ExtSliderState,
    pub(super) hide_join_motd_id: UiId,
    pub(super) scoreboard_always_cursor_id: UiId,
    pub(super) scoreboard_show_muted_id: UiId,
    pub(super) chat_log_muted_id: UiId,
    pub(super) auto_select_hammer_id: UiId,
    pub(super) hide_chat_status_id: UiId,
    pub(super) hide_chat_status_commands_only_id: UiId,
    pub(super) unpause_on_move_id: UiId,
    pub(super) unpause_on_move_only_frozen_id: UiId,
    pub(super) close_chat_on_move_id: UiId,
    pub(super) close_chat_on_move_only_frozen_id: UiId,
    pub(super) close_menu_on_move_id: UiId,
    pub(super) close_menu_on_move_only_frozen_id: UiId,
    pub(super) freeze_kill_id: UiId,
    pub(super) freeze_kill_on_ground_id: UiId,
    accidental_press: AccidentalPressUiState,
    enhanced_chat: EnhancedChatUiState,
    chat_translation: ChatTranslationUiState,
    info_panel: InfoPanelUiState,
    notifications: NotificationCenterUiState,
    qol_extra: QolExtraUiState,
    chat_filter: ChatFilterUiState,
    bind_wheel: BindWheelUiState,
    pub(super) gores_mode_id: UiId,
    pub(super) gores_help_button: ButtonContainer,
    pub(super) gores_return_delay_ms: ExtSliderState,
    pub(super) gores_buffer_id: UiId,
    pub(super) gores_hud_hammer_id: UiId,
    pub(super) gores_notify_hammer_id: UiId,
    pub(super) gores_notify_hammer_ms: ExtSliderState,
    network_input: NetworkInputUiState,
}

impl Default for ExtentedUiState {
    fn default() -> Self {
        Self {
            cur_tab: TAB_VISUALS,
            tab_ids: std::array::from_fn(|_| UiId::new_unique()),
            scroll: ScrollRegion::new(),
            font_drop_down: ExtDropDownState::default(),
            font_dir_btn: ButtonContainer::new(),
            font_size: ExtSliderState::default(),
            hammer_drop_down: ExtDropDownState::default(),
            white_feet_id: UiId::new_unique(),
            jump_height_id: UiId::new_unique(),
            jump_height_help_button: ButtonContainer::new(),
            jump_height_color: ExtColorPickerState::default(),
            jump_height_size: ExtSliderState::default(),
            jump_height_alpha: ExtSliderState::default(),
            jump_height_ceiling_stop_id: UiId::new_unique(),
            jump_height_hide_no_jump_id: UiId::new_unique(),
            ping_circle_id: UiId::new_unique(),
            ping_position_toggle: ExtToggleSelectorState::default(),
            ping_style_drop_down: ExtDropDownState::default(),
            ping_hide_ms_id: UiId::new_unique(),
            country_flag_id: UiId::new_unique(),
            nameplate_finish_flag_id: UiId::new_unique(),
            nameplate_spec_dim_id: UiId::new_unique(),
            nameplate_menu_icon_id: UiId::new_unique(),
            hide_menu_status_id: UiId::new_unique(),
            menu_tee_cursor_id: UiId::new_unique(),
            menu_anim_hover_id: UiId::new_unique(),
            menu_anim_settings_id: UiId::new_unique(),
            menu_anim_other_id: UiId::new_unique(),
            menu_ui_sounds_id: UiId::new_unique(),
            menu_ui_sound_dropdowns: std::array::from_fn(|_| ExtDropDownState::default()),
            tab_switch_anim: 1.0,
            prev_tab: TAB_VISUALS,
            camera: CameraUiState::default(),
            emote_wheel_anim: ExtSliderState::default(),
            emote_wheel_anim_mode_toggle: ExtToggleSelectorState::default(),
            emote_wheel_hover_scale_id: UiId::new_unique(),
            emote_wheel_hover_anim: ExtSliderState::default(),
            hud_weapon_anim_drop_down: ExtDropDownState::default(),
            hud_last_notify_id: UiId::new_unique(),
            hud_last_notify_others_id: UiId::new_unique(),
            hud_last_notify_team_only_id: UiId::new_unique(),
            hud_last_notify_ignore_dummy_id: UiId::new_unique(),
            hud_last_notify_text: {
                let s = ExtEditBoxState::default();
                s.input.set_empty_text(Some(crate::features::DEFAULT_LAST_NOTIFY_TEXT));
                s
            },
            hud_last_notify_size: ExtSliderState::default(),
            hud_last_notify_text_color: ExtColorPickerState::default(),
            hud_last_notify_bg_color: ExtColorPickerState::default(),
            hud_last_notify_bg_alpha: ExtSliderState::default(),
            hud_last_notify_offset_x: ExtSliderState::default(),
            hud_last_notify_offset_y: ExtSliderState::default(),
            visuals_extra: VisualsExtraUiState::default(),
            visuals_bc: VisualsBcUiState::default(),
            visuals_color: VisualsColorUiState::default(),
            visuals_fx: VisualsFxUiState::default(),
            floating_chat: FloatingChatUiState::default(),
            freeze_hook: FreezeHookUiState::default(),
            mention_bubbles_id: UiId::new_unique(),
            mention_bubbles_hide_in_floating_id: UiId::new_unique(),
            mention_bubbles_size: ExtSliderState::default(),
            mention_bubbles_x: ExtSliderState::default(),
            mention_bubbles_y: ExtSliderState::default(),
            mention_bubbles_duration: ExtSliderState::default(),
            hide_join_motd_id: UiId::new_unique(),
            scoreboard_always_cursor_id: UiId::new_unique(),
            scoreboard_show_muted_id: UiId::new_unique(),
            chat_log_muted_id: UiId::new_unique(),
            auto_select_hammer_id: UiId::new_unique(),
            hide_chat_status_id: UiId::new_unique(),
            hide_chat_status_commands_only_id: UiId::new_unique(),
            unpause_on_move_id: UiId::new_unique(),
            unpause_on_move_only_frozen_id: UiId::new_unique(),
            close_chat_on_move_id: UiId::new_unique(),
            close_chat_on_move_only_frozen_id: UiId::new_unique(),
            close_menu_on_move_id: UiId::new_unique(),
            close_menu_on_move_only_frozen_id: UiId::new_unique(),
            freeze_kill_id: UiId::new_unique(),
            freeze_kill_on_ground_id: UiId::new_unique(),
            accidental_press: AccidentalPressUiState::default(),
            enhanced_chat: EnhancedChatUiState::default(),
            chat_translation: ChatTranslationUiState::default(),
            info_panel: InfoPanelUiState::default(),
            notifications: NotificationCenterUiState::default(),
            qol_extra: QolExtraUiState::default(),
            chat_filter: ChatFilterUiState::default(),
            bind_wheel: BindWheelUiState::default(),
            gores_mode_id: UiId::new_unique(),
            gores_help_button: ButtonContainer::new(),
            gores_return_delay_ms: ExtSliderState::default(),
            gores_buffer_id: UiId::new_unique(),
            gores_hud_hammer_id: UiId::new_unique(),
            gores_notify_hammer_id: UiId::new_unique(),
            gores_notify_hammer_ms: ExtSliderState::default(),
            network_input: NetworkInputUiState::default(),
        }
    }
}

/// Renders the `Extented` settings page with top subtabs and TClient-style blocks.
pub fn render_settings_extented(
    ui: &mut UiCtx<'_>,
    main_view: UiRect,
    state: &mut ExtentedUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) {
    let (mut tab_bar, mut content) = main_view.h_split_top(20.0);
    let tab_names = [
        host.localize("Visuals"),
        host.localize("QoL"),
        host.localize("Bind wheel"),
        host.localize("Network & Input"),
    ];
    let tab_width = tab_bar.w / NUM_TABS as f32;
    for (idx, name) in tab_names.iter().enumerate() {
        let (button, rest) = tab_bar.v_split_left(tab_width);
        tab_bar = rest;
        let corners = if NUM_TABS == 1 {
            Corners::ALL
        } else if idx == 0 {
            Corners::L
        } else if idx + 1 == NUM_TABS {
            Corners::R
        } else {
            Corners::NONE
        };
        if host.tab_button(
            ui,
            state.tab_ids[idx],
            name,
            state.cur_tab == idx,
            &button,
            corners,
        ) {
            state.cur_tab = idx;
        }
    }

    content = content.h_split_top(10.0).1;
    if state.cur_tab != state.prev_tab {
        state.prev_tab = state.cur_tab;
        state.tab_switch_anim = if ui.ui.anim_config.menu_anim_settings {
            0.0
        } else {
            1.0
        };
    }
    if ui.ui.anim_config.menu_anim_settings && state.tab_switch_anim < 1.0 {
        state.tab_switch_anim = (state.tab_switch_anim + ui.ui.anim.dt() * 8.0).min(1.0);
        let ease = renet_ui::anim::ease_out_cubic(state.tab_switch_anim);
        content.y += (1.0 - ease) * 8.0;
    } else {
        state.tab_switch_anim = 1.0;
    }
    let mut scroll = std::mem::take(&mut state.scroll);
    let params = ScrollRegionParams {
        scroll_unit: 3.0 * ROW_HEIGHT,
        scrollbar_margin: 5.0,
        ..ScrollRegionParams::default()
    };
    scroll.begin(ui, &mut content, Some(&params));
    content = content.v_margin(5.0);

    let mut changed = false;
    if state.cur_tab == TAB_VISUALS {
        changed = visuals::render_visuals_tab(ui, &mut scroll, content, state, cfg, host);
    } else if state.cur_tab == TAB_QOL {
        changed = qol::render_qol_tab(ui, &mut scroll, content, state, cfg, host);
    } else if state.cur_tab == TAB_BIND_WHEEL {
        changed = bind_wheel::render_bind_wheel_tab(ui, &mut scroll, content, state, cfg, host);
    } else if state.cur_tab == TAB_NETWORK_INPUT {
        changed = network_input::render_network_input_tab(ui, &mut scroll, content, state, cfg, host);
    }

    scroll.end(ui);
    state.scroll = scroll;

    if changed {
        host.save_config(cfg);
    }
}
