//! The settings page (`menus_settings.cpp`) and its simpler tabs: language
//! (`menus_settings_language.cpp`), general (`menus_settings_general.cpp`),
//! player (`menus_settings_player.cpp`), sound (`menus_settings_sound.cpp`)
//! and credits (`menus_settings_credits.cpp`).

use renet_client::ClientState;
use renet_console::ColorHSLA;
use renet_graphics::{ColorRgba, Corners, FreeformItem, QuadItem};
use renet_text::{
    DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, TEXT_RENDER_FLAG_ONE_TIME_USE, TEXTALIGN_MC,
    TEXTALIGN_ML, TEXTALIGN_TL, TextContainerIndex, TextCursor,
};
use renet_ui::{
    BUTTONFLAG_LEFT, FONTMOD_HEIGHT, LINEAR_SCROLLBAR_SCALE, LOGARITHMIC_SCROLLBAR_SCALE,
    LabelProperties, LineInput, ListBox, SCROLLBAR_OPTION_DELAYUPDATE, SCROLLBAR_OPTION_INFINITE,
    SCROLLBAR_OPTION_MULTILINE, SCROLLBAR_OPTION_NOCLAMPVALUE, ScrollRegion, ScrollRegionParams,
    UiCtx, UiId, UiRect,
};

use super::*;
use crate::component::Ctx;
use crate::localization::{localize, localize_ctx};

pub const SETTINGS_GENERAL: i32 = 1;
pub const SETTINGS_PLAYER: i32 = 2;
pub const SETTINGS_TEE: i32 = 3;
pub const SETTINGS_APPEARANCE: i32 = 4;
pub const SETTINGS_CONTROLS: i32 = 5;
pub const SETTINGS_GRAPHICS: i32 = 6;
pub const SETTINGS_SOUND: i32 = 7;
pub const SETTINGS_DDNET: i32 = 8;
pub const SETTINGS_EXTENTED: i32 = 9;
pub const SETTINGS_ASSETS: i32 = 10;
pub const SETTINGS_PROFILES: i32 = 11;
pub const SETTINGS_CREDITS: i32 = 12;

/// `CONFIG_FILE`.
const CONFIG_FILE: &str = "settings_ddnet.cfg";
/// `SAVES_FILE`.
const SAVES_FILE: &str = "ddnet-saves.txt";

/// The static widget state of the settings tabs ported here.
pub struct SettingsState {
    tab_ids: [UiId; SETTINGS_LENGTH],
    language_credits_scroll: ScrollRegion,
    theme_list_box: ListBox,
    theme_ids: Vec<UiId>,
    lower_refresh_rate_id: UiId,
    name_input: LineInput,
    clan_input: LineInput,
    flag_filter_input: LineInput,
    flag_list_box: ListBox,
    credits_scroll: ScrollRegion,
    staff_link_id: UiId,
    maps_link_id: UiId,
    teeworlds_link_id: UiId,
    /// `m_Dummy`: the player tabs edit the dummy.
    pub dummy: bool,
    /// `m_NeedRestartUpdate` (no updater in ReNet).
    pub need_restart_update: bool,
    pub(super) graphics: super::settings_graphics::GraphicsState,
    pub(super) ddnet: super::settings_ddnet::DdnetState,
    pub(super) tee: super::settings_tee::TeeState,
    pub(super) appearance: super::settings_appearance::AppearanceState,
    pub(super) controls: super::settings_controls::ControlsState,
    pub(super) assets: super::settings_assets::AssetsState,
    pub(super) profiles: super::settings_profiles::ProfilesState,
    pub(super) extented: renet_extented::ExtentedUiState,
}

impl Default for SettingsState {
    fn default() -> Self {
        SettingsState {
            tab_ids: std::array::from_fn(|_| UiId::new_unique()),
            language_credits_scroll: ScrollRegion::new(),
            theme_list_box: ListBox::new(),
            theme_ids: Vec::new(),
            lower_refresh_rate_id: UiId::new_unique(),
            name_input: LineInput::with_size(16),
            clan_input: LineInput::with_size(12),
            flag_filter_input: LineInput::with_size(25),
            flag_list_box: ListBox::new(),
            credits_scroll: ScrollRegion::new(),
            staff_link_id: UiId::new_unique(),
            maps_link_id: UiId::new_unique(),
            teeworlds_link_id: UiId::new_unique(),
            dummy: false,
            need_restart_update: false,
            graphics: Default::default(),
            ddnet: Default::default(),
            tee: Default::default(),
            appearance: Default::default(),
            controls: Default::default(),
            assets: Default::default(),
            profiles: Default::default(),
            extented: Default::default(),
        }
    }
}

fn label(ui: &mut UiCtx<'_>, rect: &UiRect, text: &str, size: f32, align: i32) {
    ui.do_label(rect, text, size, align, &LabelProperties::default());
}

/// `&((char *)pColor)[i]`: the address of a byte of a packed color option.
pub fn byte_id(value: &u32, i: usize) -> UiId {
    // SAFETY: a `u32` is 4 bytes; the reference stays inside the value.
    let bytes: &[u8; 4] = unsafe { &*(value as *const u32 as *const [u8; 4]) };
    UiId::of(&bytes[i])
}

fn hsla_get(c: &ColorHSLA, i: usize) -> f32 {
    match i {
        0 => c.x,
        1 => c.y,
        2 => c.z,
        _ => c.a,
    }
}

fn hsla_set(c: &mut ColorHSLA, i: usize, v: f32) {
    match i {
        0 => c.x = v,
        1 => c.y = v,
        2 => c.z = v,
        _ => c.a = v,
    }
}

fn rgba(c: renet_console::ColorRGBA) -> ColorRgba {
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

fn hsla(h: f32, s: f32, l: f32, a: f32) -> ColorHSLA {
    ColorHSLA {
        x: h,
        y: s,
        z: l,
        a,
    }
}

/// A horizontal gradient freeform over `rect` (left color to right color).
fn gradient(ui: &mut UiCtx<'_>, x: f32, y: f32, w: f32, h: f32, left: ColorRgba, right: ColorRgba) {
    ui.gfx.set_color4(left, right, right, left);
    ui.gfx
        .quads_draw_freeform(&[FreeformItem::new(x, y, x + w, y, x, y + h, x + w, y + h)]);
}

impl Menus {
    /// `SetNeedSendInfo`.
    pub fn set_need_send_info(&mut self) {
        if self.settings.dummy {
            self.need_send_dummyinfo = true;
        } else {
            self.need_sendinfo = true;
        }
    }

    /// `RenderSettings`.
    pub(super) fn render_settings(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        use crate::components::background::*;
        self.in_settings_page = true;
        // render background
        let (main_view, tab_bar) = main_view.v_split_right(120.0);
        main_view.draw(ui.gfx, self.colors.tabbar_active, Corners::B, 10.0);
        let mut main_view = main_view.margin(20.0);

        let need_restart = self.need_restart_graphics
            || self.need_restart_sound
            || self.settings.need_restart_update;
        let mut restart_bar = UiRect::default();
        if need_restart {
            (main_view, restart_bar) = main_view.h_split_bottom(20.0);
            main_view = main_view.h_split_bottom(10.0).0;
        }

        let (button, mut tab_bar) = tab_bar.h_split_top(50.0);
        button.draw(ui.gfx, self.colors.tabbar_active, Corners::BR, 10.0);

        let tabs = [
            localize("Language"),
            localize("General"),
            localize("Player"),
            if ctx.client.is_sixup() {
                "Tee 0.7".to_string()
            } else {
                localize("Tee")
            },
            localize("Appearance"),
            localize("Controls"),
            localize("Graphics"),
            localize("Sound"),
            localize("DDNet"),
            localize("Extented"),
            localize("Assets"),
            localize("Profiles"),
            localize("Credits"),
        ];

        for (i, tab) in tabs.iter().enumerate() {
            tab_bar = tab_bar.h_split_top(10.0).1;
            let (button, rest) = tab_bar.h_split_top(26.0);
            tab_bar = rest;
            let mut anim = self.animators_settings_tab[i];
            let id = self.settings.tab_ids[i];
            let checked = ctx.config().ui_settings_page == i as i32;
            if self.do_button_menu_tab(
                ui,
                id,
                tab,
                checked,
                &button,
                Corners::R,
                Some(&mut anim),
                None,
                None,
                None,
                10.0,
            ) != 0
            {
                ctx.client.config_mut().ui_settings_page = i as i32;
            }
            self.animators_settings_tab[i] = anim;
        }

        let page = ctx.config().ui_settings_page;
        if page != self.last_settings_page {
            self.last_settings_page = page;
            self.settings_page_anim = if ui.ui.anim_config.menu_anim_settings {
                0.0
            } else {
                1.0
            };
        }
        if ui.ui.anim_config.menu_anim_settings && self.settings_page_anim < 1.0 {
            self.settings_page_anim =
                (self.settings_page_anim + ui.ui.anim.dt() * 7.5).min(1.0);
            let ease = renet_ui::anim::ease_out_cubic(self.settings_page_anim);
            main_view.y += (1.0 - ease) * 8.0;
        } else {
            self.settings_page_anim = 1.0;
        }
        let pos = match page {
            0 => POS_SETTINGS_LANGUAGE,
            SETTINGS_GENERAL => POS_SETTINGS_GENERAL,
            SETTINGS_PLAYER => POS_SETTINGS_PLAYER,
            SETTINGS_TEE => POS_SETTINGS_TEE,
            SETTINGS_APPEARANCE => POS_SETTINGS_APPEARANCE,
            SETTINGS_CONTROLS => POS_SETTINGS_CONTROLS,
            SETTINGS_GRAPHICS => POS_SETTINGS_GRAPHICS,
            SETTINGS_SOUND => POS_SETTINGS_SOUND,
            SETTINGS_DDNET => POS_SETTINGS_DDNET,
            SETTINGS_ASSETS => POS_SETTINGS_ASSETS,
            SETTINGS_PROFILES => POS_SETTINGS_TEE,
            SETTINGS_EXTENTED => POS_SETTINGS_EXTENTED,
            SETTINGS_CREDITS => POS_SETTINGS_CREDITS,
            _ => panic!("ui_settings_page invalid"),
        };
        ctx.comps.menu_background().change_position(pos);
        match page {
            0 => self.render_language_settings(ui, ctx, main_view),
            SETTINGS_GENERAL => self.render_settings_general(ui, ctx, main_view),
            SETTINGS_PLAYER => self.render_settings_player(ui, ctx, main_view),
            SETTINGS_GRAPHICS => self.render_settings_graphics(ui, ctx, main_view),
            SETTINGS_SOUND => self.render_settings_sound(ui, ctx, main_view),
            SETTINGS_TEE => {
                if ctx.client.is_sixup() {
                    self.render_settings_tee7(ui, ctx, main_view)
                } else {
                    self.render_settings_tee(ui, ctx, main_view)
                }
            }
            SETTINGS_APPEARANCE => self.render_settings_appearance(ui, ctx, main_view),
            SETTINGS_CONTROLS => self.render_settings_controls(ui, ctx, main_view),
            SETTINGS_ASSETS => self.render_settings_assets(ui, ctx, main_view),
            SETTINGS_PROFILES => self.render_settings_profiles(ui, ctx, main_view),
            SETTINGS_DDNET => self.render_settings_ddnet(ui, ctx, main_view),
            SETTINGS_EXTENTED => self.render_settings_extented(ui, ctx, main_view),
            SETTINGS_CREDITS => self.render_settings_credits(ui, ctx, main_view),
            // the remaining tabs are ported with their own files
            _ => {}
        }

        if need_restart {
            let (restart_warning, restart_button) = restart_bar.v_split_right(125.0);
            let restart_warning = restart_warning.v_split_right(10.0).0;
            if self.settings.need_restart_update {
                ui.text.set_text_color(ColorRgba::new(1.0, 0.4, 0.4, 1.0));
                label(
                    ui,
                    &restart_warning,
                    &localize("DDNet Client needs to be restarted to complete update!"),
                    14.0,
                    TEXTALIGN_ML,
                );
                ui.text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
            } else {
                label(
                    ui,
                    &restart_warning,
                    &localize("You must restart the game for all settings to take effect."),
                    14.0,
                    TEXTALIGN_ML,
                );
            }

            let id = self.statics.id("settings_restart");
            if self.do_button_menu_simple(ui, id, &localize("Restart"), 0, &restart_button) != 0 {
                if ctx.client.state() == ClientState::Online {
                    self.popup = POPUP_RESTART;
                } else {
                    self.pending.push(Pending::Restart);
                }
            }
        }
        self.in_settings_page = false;
    }

    /// `RenderHslaScrollbars`: returns whether the packed color changed.
    pub fn render_hsla_scrollbars(
        &mut self,
        ui: &mut UiCtx<'_>,
        rect: &mut UiRect,
        color: &mut u32,
        alpha: bool,
        darkest_light: f32,
        id_base: &u32,
    ) -> bool {
        let prev_packed_color = *color;
        let mut c = ColorHSLA::from_packed(*color, alpha);
        let original_color = c;
        let labels = [
            localize("Hue"),
            localize("Sat."),
            localize("Lht."),
            localize("Alpha"),
        ];
        let size_per_entry = 20.0;
        let margin_per_entry = 5.0;
        let preview_margin = 2.5;
        let preview_height = 40.0 + 2.0 * preview_margin;
        let off_y = (size_per_entry + margin_per_entry) * (3 + if alpha { 1 } else { 0 }) as f32
            - preview_height;

        let (preview, rest) = rect.v_split_left(preview_height);
        *rect = rest;
        let preview = preview.h_split_top(off_y / 2.0).1;
        let preview = preview.h_split_top(preview_height).0;

        preview.draw(
            ui.gfx,
            ColorRgba::new(0.15, 0.15, 0.15, 1.0),
            Corners::ALL,
            4.0 + preview_margin,
        );
        let preview = preview.margin(preview_margin);
        preview.draw(
            ui.gfx,
            rgba(c.unclamp_lighting(darkest_light).to_rgba()),
            Corners::ALL,
            4.0 + preview_margin,
        );

        let count = 3 + if alpha { 1 } else { 0 };
        for i in 0..count {
            let (button, rest) = rect.h_split_top(size_per_entry);
            *rect = rest.h_split_top(margin_per_entry).1;
            let (lbl, button) = button.v_split_left(140.0);
            let lbl = lbl.v_margin(10.0);

            button.draw(
                ui.gfx,
                ColorRgba::new(0.15, 0.15, 0.15, 1.0),
                Corners::ALL,
                1.0,
            );

            let rail = button.margin(2.0);

            let v = hsla_get(&c, i);
            let buf = if i == 0 {
                // Hue
                format!(
                    "{}: {:.1}° ({:03})",
                    labels[i],
                    v * 360.0,
                    renet_console::color::round_to_int(v * 255.0)
                )
            } else if i == 2 {
                // handle internal light clamping, see `UnclampLighting`
                let lht = darkest_light + v * (1.0 - darkest_light);
                format!(
                    "{}: {:.1}% ({:03})",
                    labels[i],
                    lht * 100.0,
                    renet_console::color::round_to_int(v * 255.0)
                )
            } else {
                // Sat and Alpha
                format!(
                    "{}: {:.1}% ({:03})",
                    labels[i],
                    v * 100.0,
                    renet_console::color::round_to_int(v * 255.0)
                )
            };
            let buf = renet_console::cstr::copy_trunc_str(&buf, 32);
            label(ui, &lbl, &buf, 12.0, TEXTALIGN_ML);

            let handle_color;
            ui.gfx.texture_clear();
            ui.gfx.triangles_begin();
            if i == 0 {
                // the hue rainbow
                let size_color = rail.w / 6.0;
                let stops = [
                    ColorRgba::new(1.0, 0.0, 0.0, 1.0),
                    ColorRgba::new(1.0, 1.0, 0.0, 1.0),
                    ColorRgba::new(0.0, 1.0, 0.0, 1.0),
                    ColorRgba::new(0.0, 1.0, 1.0, 1.0),
                    ColorRgba::new(0.0, 0.0, 1.0, 1.0),
                    ColorRgba::new(1.0, 0.0, 1.0, 1.0),
                    ColorRgba::new(1.0, 0.0, 0.0, 1.0),
                ];
                let mut cur_x_off = rail.x;
                for s in 0..6 {
                    gradient(
                        ui,
                        cur_x_off,
                        rail.y,
                        size_color,
                        rail.h,
                        stops[s],
                        stops[s + 1],
                    );
                    cur_x_off += size_color;
                }
                handle_color = rgba(hsla(c.x, 1.0, 0.5, 1.0).to_rgba());
            } else if i == 1 {
                let cur = hsla(c.x, 1.0, 0.5, 1.0).to_rgba();
                let mut left = cur.to_hsla();
                let mut right = cur.to_hsla();
                left.y = 0.0;
                right.y = 1.0;
                gradient(
                    ui,
                    rail.x,
                    rail.y,
                    rail.w,
                    rail.h,
                    rgba(left.to_rgba()),
                    rgba(right.to_rgba()),
                );
                handle_color = rgba(hsla(c.x, c.y, 0.5, 1.0).to_rgba());
            } else if i == 2 {
                let cur = hsla(c.x, c.y, 0.5, 1.0).to_rgba();
                let mut left = cur.to_hsla();
                let mut right = cur.to_hsla();
                left.z = darkest_light;
                right.z = 1.0;
                gradient(
                    ui,
                    rail.x,
                    rail.y,
                    rail.w,
                    rail.h,
                    rgba(left.to_rgba()),
                    rgba(right.to_rgba()),
                );
                handle_color = rgba(
                    hsla(c.x, c.y, c.z, 1.0)
                        .unclamp_lighting(darkest_light)
                        .to_rgba(),
                );
            } else {
                let full = hsla(c.x, c.y, c.z, 1.0)
                    .unclamp_lighting(darkest_light)
                    .to_rgba();
                let mut left = full.to_hsla();
                left.a = 0.0;
                let mut right = full.to_hsla();
                right.a = 1.0;
                gradient(
                    ui,
                    rail.x,
                    rail.y,
                    rail.w,
                    rail.h,
                    rgba(left.to_rgba()),
                    rgba(right.to_rgba()),
                );
                handle_color = rgba(c.unclamp_lighting(darkest_light).to_rgba());
            }
            ui.gfx.triangles_end();

            let new_v = ui.do_scrollbar_h(
                byte_id(id_base, i),
                &button,
                hsla_get(&c, i),
                Some(handle_color),
            );
            hsla_set(&mut c, i, new_v);
        }

        if original_color != c {
            *color = c.pack(alpha);
        }
        prev_packed_color != *color
    }

    /// `RenderLanguageSettings`.
    fn render_language_settings(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        let credits_font_size = 14.0;
        let credits_margin = 10.0;

        let (list, credits_scroll) =
            main_view.h_split_bottom(4.0 * credits_font_size + 2.0 * credits_margin);
        let list = list.h_split_bottom(5.0).0;

        self.render_language_selection(ui, ctx, list);

        credits_scroll.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.25),
            Corners::ALL,
            5.0,
        );

        let mut scroll = std::mem::take(&mut self.settings.language_credits_scroll);
        let params = ScrollRegionParams {
            scroll_unit: credits_font_size,
            ..ScrollRegionParams::default()
        };
        let mut credits_scroll = credits_scroll;
        scroll.begin(ui, &mut credits_scroll, Some(&params));

        let mut cursor = TextCursor {
            font_size: credits_font_size,
            line_width: credits_scroll.w - 2.0 * credits_margin,
            ..TextCursor::default()
        };

        let old_render_flags = ui.text.render_flags();
        ui.text
            .set_render_flags(old_render_flags | TEXT_RENDER_FLAG_ONE_TIME_USE);
        let mut container = TextContainerIndex::default();
        let text = localize_ctx(
            "English translation by the DDNet Team",
            "Translation credits: Add your own name here when you update translations",
        );
        ui.text
            .create_text_container(ui.gfx, &mut container, &mut cursor, &text, None);
        ui.text.set_render_flags(old_render_flags);
        if container.valid() {
            let h = ui.text.bounding_box_text_container(&container).h;
            let (credits_label, _) = credits_scroll.h_split_top(h + 2.0 * credits_margin);
            scroll.add_rect(&credits_label, false);
            let credits_label = credits_label.margin(credits_margin);
            ui.text.render_text_container_at(
                ui.gfx,
                &container,
                DEFAULT_TEXT_COLOR,
                DEFAULT_TEXT_OUTLINE_COLOR,
                credits_label.x,
                credits_label.y,
            );
            ui.text.delete_text_container(ui.gfx, &mut container);
        }

        scroll.end(ui);
        self.settings.language_credits_scroll = scroll;
    }

    /// `RenderSettingsGeneral`.
    fn render_settings_general(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        let (game, client_settings) = main_view.h_split_top(150.0);

        macro_rules! checkbox {
            ($rect:expr, $field:ident, $label:expr) => {{
                let checked = ctx.config().$field != 0;
                let id = UiId::of(&ctx.config().$field);
                if self.do_button_checkbox(ui, id, &$label, checked, &$rect) != 0 {
                    ctx.client.config_mut().$field ^= 1;
                }
            }};
        }

        // game
        {
            // headline
            let (lbl, game) = game.h_split_top(30.0);
            label(ui, &lbl, &localize("Game"), 20.0, TEXTALIGN_ML);
            let game = game.h_split_top(5.0).1;
            let (mut left, _) = game.v_split_mid(20.0);

            // dynamic camera
            let (button, rest) = left.h_split_top(20.0);
            left = rest;
            let is_dyncam = ctx.config().cl_dyncam != 0 || ctx.config().cl_mouse_followfactor > 0;
            let id = UiId::of(&ctx.config().cl_dyncam);
            if self.do_button_checkbox(ui, id, &localize("Dynamic Camera"), is_dyncam, &button) != 0
            {
                let cfg = ctx.client.config_mut();
                if is_dyncam {
                    cfg.cl_dyncam = 0;
                    cfg.cl_mouse_followfactor = 0;
                } else {
                    cfg.cl_dyncam = 1;
                }
            }

            // smooth dynamic camera
            left = left.h_split_top(5.0).1;
            let (button, rest) = left.h_split_top(20.0);
            left = rest;
            if ctx.config().cl_dyncam != 0 {
                let checked = ctx.config().cl_dyncam_smoothness != 0;
                let id = UiId::of(&ctx.config().cl_dyncam_smoothness);
                if self.do_button_checkbox(
                    ui,
                    id,
                    &localize("Smooth Dynamic Camera"),
                    checked,
                    &button,
                ) != 0
                {
                    let cfg = ctx.client.config_mut();
                    if cfg.cl_dyncam_smoothness != 0 {
                        cfg.cl_dyncam_smoothness = 0;
                    } else {
                        cfg.cl_dyncam_smoothness = 50;
                        cfg.cl_dyncam_stabilizing = 50;
                    }
                }
            }

            // weapon pickup
            left = left.h_split_top(5.0).1;
            let (button, rest) = left.h_split_top(20.0);
            left = rest;
            checkbox!(
                button,
                cl_autoswitch_weapons,
                localize("Switch weapon on pickup")
            );

            // weapon out of ammo autoswitch
            left = left.h_split_top(5.0).1;
            let (button, _) = left.h_split_top(20.0);
            checkbox!(
                button,
                cl_autoswitch_weapons_out_of_ammo,
                localize("Switch weapon when out of ammo")
            );
        }

        // client
        {
            // headline
            let (lbl, client_settings) = client_settings.h_split_top(30.0);
            label(ui, &lbl, &localize("Client"), 20.0, TEXTALIGN_ML);
            let client_settings = client_settings.h_split_top(5.0).1;
            let (mut left, mut right) = client_settings.v_split_mid(20.0);

            // skip main menu
            let (button, rest) = left.h_split_top(20.0);
            left = rest;
            checkbox!(button, cl_skip_start_menu, localize("Skip the main menu"));

            left = left.h_split_top(10.0).1;
            let (button, rest) = left.h_split_top(20.0);
            left = rest;
            let suffix = format!(" {}", localize_ctx("Hz", "Hertz"));
            let id = UiId::of(&ctx.config().cl_refresh_rate);
            let mut v = ctx.config().cl_refresh_rate;
            if ui.do_scrollbar_option_with_reset(
                id,
                &mut v,
                &button,
                &localize("Update Rate"),
                10,
                1000,
                renet_console::Config::default().cl_refresh_rate,
                &LINEAR_SCROLLBAR_SCALE,
                SCROLLBAR_OPTION_INFINITE
                    | SCROLLBAR_OPTION_NOCLAMPVALUE
                    | SCROLLBAR_OPTION_DELAYUPDATE,
                &suffix,
            ) {
                ctx.client.config_mut().cl_refresh_rate = v;
            }
            left = left.h_split_top(5.0).1;
            let (button, rest) = left.h_split_top(20.0);
            left = rest;
            let rr = ctx.config().cl_refresh_rate;
            if self.do_button_checkbox(
                ui,
                self.settings.lower_refresh_rate_id,
                &localize("Save power by lowering update rate (higher input latency)"),
                rr <= 480 && rr != 0,
                &button,
            ) != 0
            {
                ctx.client.config_mut().cl_refresh_rate = if rr > 480 || rr == 0 { 480 } else { 0 };
            }

            let buttons: [(&'static str, String, String, &str); 4] = [
                (
                    "settings_file",
                    localize("Settings file"),
                    localize("Open the settings file"),
                    CONFIG_FILE,
                ),
                (
                    "settings_saves_file",
                    localize("Saves file"),
                    localize("Open the saves file"),
                    SAVES_FILE,
                ),
                (
                    "settings_config_dir",
                    localize("Config directory"),
                    localize("Open the directory that contains the configuration and user files"),
                    "",
                ),
                (
                    "settings_themes_dir",
                    localize("Themes directory"),
                    localize("Open the directory to add custom themes"),
                    "themes",
                ),
            ];
            for (key, text, tip, path) in buttons {
                let (rest, button) = left.h_split_bottom(20.0);
                left = rest.h_split_bottom(5.0).0;
                let id = self.statics.id(key);
                if self.do_button_menu_simple(ui, id, &text, 0, &button) != 0 {
                    let complete = ctx
                        .client
                        .storage
                        .get_complete_path(renet_engine::storage::TYPE_SAVE, path);
                    if key == "settings_themes_dir" {
                        ctx.client
                            .storage
                            .create_folder("themes", renet_engine::storage::TYPE_SAVE);
                    }
                    ctx.client.view_file(&complete);
                }
                ui.do_tooltip(id, &button, &tip, -1.0);
            }

            left = left.h_split_top(20.0).1;
            self.render_theme_selection(ui, ctx, left);

            // auto demo settings
            {
                right = right.h_split_top(40.0).1;
                let (button, rest) = right.h_split_top(20.0);
                right = rest;
                checkbox!(
                    button,
                    cl_auto_demo_record,
                    localize("Automatically record demos")
                );

                let (button, rest) = right.h_split_top(2.0 * 20.0);
                right = rest;
                if ctx.config().cl_auto_demo_record != 0 {
                    self.int_scrollbar_option(
                        ui,
                        ctx,
                        Field::AutoDemoMax,
                        &button,
                        &localize("Max demos"),
                    );
                }

                right = right.h_split_top(10.0).1;
                let (button, rest) = right.h_split_top(20.0);
                right = rest;
                checkbox!(
                    button,
                    cl_auto_screenshot,
                    localize("Automatically take game over screenshot")
                );

                let (button, rest) = right.h_split_top(2.0 * 20.0);
                right = rest;
                if ctx.config().cl_auto_screenshot != 0 {
                    self.int_scrollbar_option(
                        ui,
                        ctx,
                        Field::AutoScreenshotMax,
                        &button,
                        &localize("Max Screenshots"),
                    );
                }
            }

            // auto statboard screenshot
            {
                right = right.h_split_top(10.0).1;
                let (button, rest) = right.h_split_top(20.0);
                right = rest;
                checkbox!(
                    button,
                    cl_auto_statboard_screenshot,
                    localize("Automatically take statboard screenshot")
                );

                let (button, rest) = right.h_split_top(2.0 * 20.0);
                right = rest;
                if ctx.config().cl_auto_statboard_screenshot != 0 {
                    self.int_scrollbar_option(
                        ui,
                        ctx,
                        Field::AutoStatboardScreenshotMax,
                        &button,
                        &localize("Max Screenshots"),
                    );
                }
            }

            // auto statboard csv
            {
                right = right.h_split_top(10.0).1;
                let (button, rest) = right.h_split_top(20.0);
                right = rest;
                checkbox!(
                    button,
                    cl_auto_csv,
                    localize("Automatically create statboard csv")
                );

                let (button, _) = right.h_split_top(2.0 * 20.0);
                if ctx.config().cl_auto_csv != 0 {
                    self.int_scrollbar_option(
                        ui,
                        ctx,
                        Field::AutoCsvMax,
                        &button,
                        &localize("Max CSVs"),
                    );
                }
            }
        }
    }

    /// The `DoScrollbarOption(..., 1, 1000, INFINITE | MULTILINE)` of the
    /// auto record limits.
    fn int_scrollbar_option(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        field: Field,
        rect: &UiRect,
        text: &str,
    ) {
        let cfg = ctx.client.config_mut();
        let defaults = renet_console::Config::default();
        let (value, default_val) = match field {
            Field::AutoDemoMax => (&mut cfg.cl_auto_demo_max, defaults.cl_auto_demo_max),
            Field::AutoScreenshotMax => (
                &mut cfg.cl_auto_screenshot_max,
                defaults.cl_auto_screenshot_max,
            ),
            Field::AutoStatboardScreenshotMax => (
                &mut cfg.cl_auto_statboard_screenshot_max,
                defaults.cl_auto_statboard_screenshot_max,
            ),
            Field::AutoCsvMax => (&mut cfg.cl_auto_csv_max, defaults.cl_auto_csv_max),
        };
        let id = UiId::of(&*value);
        let mut v = *value;
        if ui.do_scrollbar_option_with_reset(
            id,
            &mut v,
            rect,
            text,
            1,
            1000,
            default_val,
            &LINEAR_SCROLLBAR_SCALE,
            SCROLLBAR_OPTION_INFINITE | SCROLLBAR_OPTION_MULTILINE,
            "",
        ) {
            *value = v;
        }
    }

    /// `RenderThemeSelection`.
    fn render_theme_selection(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, main_view: UiRect) {
        let themes: Vec<crate::components::background::Theme> = {
            let mut mb = ctx
                .comps
                .menu_background
                .take()
                .expect("menu background busy");
            let t = mb.get_themes_gfx(ctx, Some(&mut *ui.gfx)).to_vec();
            ctx.comps.menu_background = Some(mb);
            t
        };

        let menu_map = ctx.config().cl_menu_map.clone();
        let mut selected_theme = themes
            .iter()
            .position(|t| t.name == menu_map)
            .map_or(-1, |i| i as i32);
        let old_selected = selected_theme;

        ensure_ids(&mut self.settings.theme_ids, themes.len());
        let mut list_box = std::mem::take(&mut self.settings.theme_list_box);
        list_box.do_header(ui, &main_view, &localize("Theme"), 20.0, 2.0);
        list_box.do_start(
            ui,
            20.0,
            themes.len() as i32,
            1,
            3,
            selected_theme,
            None,
            true,
            Corners::ALL,
            false,
        );

        for (i, theme) in themes.iter().enumerate() {
            let item = list_box.do_next_item(
                ui,
                self.settings.theme_ids[i],
                i as i32 == selected_theme,
                5.0,
            );

            if !item.visible {
                continue;
            }

            let (icon, lbl) = item.rect.v_split_left(item.rect.h * 2.0);

            // draw icon if it exists
            if theme.icon_texture.is_valid() {
                let icon = icon.v_margin(6.0).h_margin(3.0);
                ui.gfx.texture_set(theme.icon_texture);
                ui.gfx.quads_begin();
                ui.gfx.set_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
                ui.gfx
                    .quads_draw_tl(&[QuadItem::new(icon.x, icon.y, icon.w, icon.h)]);
                ui.gfx.quads_end();
            }

            let name = if theme.name.is_empty() {
                "(none)".to_string()
            } else if theme.name == "auto" {
                "(seasons)".to_string()
            } else if theme.name == "rand" {
                "(random)".to_string()
            } else if theme.has_day && theme.has_night {
                theme.name.clone()
            } else if theme.has_day && !theme.has_night {
                format!("{} (day)", theme.name)
            } else if !theme.has_day && theme.has_night {
                format!("{} (night)", theme.name)
            } else {
                // generic
                theme.name.clone()
            };
            let name = renet_console::cstr::copy_trunc_str(&name, 128);

            label(ui, &lbl, &name, 16.0 * FONTMOD_HEIGHT, TEXTALIGN_ML);
        }

        selected_theme = list_box.do_end(ui);
        self.settings.theme_list_box = list_box;

        if old_selected != selected_theme && selected_theme >= 0 {
            let theme = themes[selected_theme as usize].clone();
            ctx.client.config_mut().cl_menu_map = theme.name.clone();
            // the map loads once the UI pass gives the graphics back
            ctx.cmds.push_ctx(move |ctx| {
                crate::with_slot!(ctx, menu_background, |mb, cx| mb.load_menu_background_hint(
                    cx,
                    theme.has_day,
                    theme.has_night
                ));
            });
        }
    }

    /// `RenderSettingsPlayer`.
    fn render_settings_player(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, main_view: UiRect) {
        let (tab_bar, main_view) = main_view.h_split_top(20.0);
        let (tab_bar, change_info) = tab_bar.v_split_mid(20.0);
        let (player_tab, dummy_tab) = tab_bar.v_split_mid(0.0);
        let mut main_view = main_view.h_split_top(10.0).1;

        let id = self.statics.id("settings_player_tab");
        if self.do_button_menu_tab(
            ui,
            id,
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
        }

        let id = self.statics.id("settings_dummy_tab");
        if self.do_button_menu_tab(
            ui,
            id,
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
        }

        let dummy = self.settings.dummy as usize;
        if ctx.client.state() == ClientState::Online
            && ctx.gs.next_change_info[dummy] > ctx.client.game_tick(dummy)
        {
            let speed = ctx.client.game_tick_speed();
            let left =
                (ctx.gs.next_change_info[dummy] - ctx.client.game_tick(dummy) + speed - 1) / speed;
            let time_left = localize("%ds left").replacen("%d", &left.to_string(), 1);
            let buf = format!("{}: {}", localize("Player info change cooldown"), time_left);
            label(ui, &change_info, &buf, 10.0, TEXTALIGN_ML);
        }

        let name_input = self.settings.name_input.clone();
        let clan_input = self.settings.clan_input.clone();
        if !self.settings.dummy {
            sync_input(&name_input, &ctx.config().player_name);
            let empty = ctx.client.player_name().to_string();
            name_input.set_empty_text(Some(&empty));
            sync_input(&clan_input, &ctx.config().player_clan);
        } else {
            sync_input(&name_input, &ctx.config().dummy_name);
            let empty = ctx.client.dummy_name().to_string();
            name_input.set_empty_text(Some(&empty));
            sync_input(&clan_input, &ctx.config().dummy_clan);
        }

        // player name
        let (button, rest) = main_view.h_split_top(20.0);
        main_view = rest;
        let (lbl, button) = button.v_split_left(80.0);
        let button = button.v_split_left(150.0).0;
        label(
            ui,
            &lbl,
            &format!("{}:", localize("Name")),
            14.0,
            TEXTALIGN_ML,
        );
        if ui.do_edit_box(&name_input, &button, 14.0, Corners::ALL, &[]) {
            let v = name_input.string().to_string();
            if self.settings.dummy {
                ctx.client.config_mut().dummy_name = v;
            } else {
                ctx.client.config_mut().player_name = v;
            }
            self.set_need_send_info();
        }

        // player clan
        main_view = main_view.h_split_top(5.0).1;
        let (button, rest) = main_view.h_split_top(20.0);
        main_view = rest;
        let (lbl, button) = button.v_split_left(80.0);
        let button = button.v_split_left(150.0).0;
        label(
            ui,
            &lbl,
            &format!("{}:", localize("Clan")),
            14.0,
            TEXTALIGN_ML,
        );
        if ui.do_edit_box(&clan_input, &button, 14.0, Corners::ALL, &[]) {
            let v = clan_input.string().to_string();
            if self.settings.dummy {
                ctx.client.config_mut().dummy_clan = v;
            } else {
                ctx.client.config_mut().player_clan = v;
            }
            self.set_need_send_info();
        }

        // country flag selector
        let filter_input = self.settings.flag_filter_input.clone();
        let filter = filter_input.string().to_string();
        let flags = ctx.comps.country_flags().flags.clone();
        let filtered: Vec<(
            crate::components::countryflags::CountryFlag,
            Option<(usize, usize)>,
        )> = flags
            .iter()
            .filter_map(|entry| {
                if !filter.is_empty() {
                    super::browser::utf8_find_nocase_range(&entry.country_code_string, &filter)
                        .map(|(s, e)| (entry.clone(), Some((s, e - s))))
                } else {
                    Some((entry.clone(), None))
                }
            })
            .collect();

        main_view = main_view.h_split_top(10.0).1;
        let (rest, quick_search) = main_view.h_split_bottom(20.0);
        main_view = rest.h_split_bottom(5.0).0;
        let quick_search = quick_search.v_split_left(220.0).0;

        let country = if self.settings.dummy {
            ctx.config().dummy_country
        } else {
            ctx.config().player_country
        };
        let mut old_selected = -1;
        let mut list_box = std::mem::take(&mut self.settings.flag_list_box);
        list_box.do_start(
            ui,
            48.0,
            filtered.len() as i32,
            10,
            3,
            old_selected,
            Some(&main_view),
            true,
            Corners::ALL,
            false,
        );

        for (i, (flag, name_match)) in filtered.iter().enumerate() {
            if flag.country_code == country {
                old_selected = i as i32;
            }

            // `&Entry.m_pFlag->m_CountryCode`: the address of the flag entry
            let id = UiId::of(
                &ctx.comps.country_flags().flags[flags
                    .iter()
                    .position(|f| f.country_code == flag.country_code)
                    .unwrap_or(0)]
                .country_code,
            );
            let item =
                list_box.do_next_item(ui, id, old_selected >= 0 && old_selected as usize == i, 5.0);
            if !item.visible {
                continue;
            }

            let flag_rect = item.rect.margin(5.0);
            let (mut flag_rect, lbl) = flag_rect.h_split_bottom(12.0);
            let lbl = lbl.h_split_top(2.0).1;
            let old_width = flag_rect.w;
            flag_rect.w = flag_rect.h * 2.0;
            flag_rect.x += (old_width - flag_rect.w) / 2.0;
            ctx.comps.country_flags().render(
                ui.gfx,
                flag.country_code,
                ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                flag_rect.x,
                flag_rect.y,
                flag_rect.w,
                flag_rect.h,
            );

            if flag.texture.is_valid()
                || flag.country_code == renet_protocol::system::country_code::DEFAULT
            {
                let mut props = LabelProperties {
                    max_width: lbl.w - 5.0,
                    ..LabelProperties::default()
                };
                if let Some((start, len)) = name_match {
                    props.color_splits.push(renet_text::TextColorSplit::new(
                        *start as i32,
                        *len as i32,
                        ColorRgba::new(0.4, 0.4, 1.0, 1.0),
                    ));
                }
                ui.do_label(&lbl, &flag.country_code_string, 10.0, TEXTALIGN_MC, &props);
            }
        }

        let new_selected = list_box.do_end(ui);
        self.settings.flag_list_box = list_box;
        if old_selected != new_selected && new_selected >= 0 {
            let code = filtered[new_selected as usize].0.country_code;
            if self.settings.dummy {
                ctx.client.config_mut().dummy_country = code;
            } else {
                ctx.client.config_mut().player_country = code;
            }
            self.set_need_send_info();
        }

        if !flags.is_empty() && filtered.is_empty() {
            let filter_label = main_view.h_margin((main_view.h - (16.0 + 18.0 + 8.0)) / 2.0);
            let (filter_label, reset_button) = filter_label.h_split_top(16.0);
            let reset_button = reset_button.h_split_top(8.0).1;
            let reset_button = reset_button.v_margin((reset_button.w - 200.0) / 2.0);
            label(
                ui,
                &filter_label,
                &localize("No country flags match your filter criteria"),
                16.0,
                TEXTALIGN_MC,
            );
            let id = self.statics.id("settings_player_reset_filter");
            if self.do_button_menu_simple(ui, id, &localize("Reset filter"), 0, &reset_button) != 0
            {
                filter_input.clear();
            }
        }

        let hotkey = !ui.ui.is_popup_open() && !ctx.comps.game_console().is_active();
        ui.do_edit_box_search(&filter_input, &quick_search, 14.0, hotkey);
    }

    /// `RenderSettingsSound`.
    fn render_settings_sound(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, main_view: UiRect) {
        let mut main_view = main_view;

        let (button, rest) = main_view.h_split_top(20.0);
        main_view = rest;
        let checked = ctx.config().snd_enable != 0;
        if self.do_button_checkbox(
            ui,
            UiId::of(&ctx.config().snd_enable),
            &localize("Use sounds"),
            checked,
            &button,
        ) != 0
        {
            ctx.client.config_mut().snd_enable ^= 1;
            self.update_music_state(ctx);
        }

        let sound_enabled = ctx.media.sound.borrow().is_sound_enabled();
        self.need_restart_sound = ctx.config().snd_enable != 0 && !sound_enabled;

        if ctx.config().snd_enable == 0 {
            return;
        }

        let (button, rest) = main_view.h_split_top(20.0);
        main_view = rest;
        let checked = ctx.config().snd_enable_music != 0;
        if self.do_button_checkbox(
            ui,
            UiId::of(&ctx.config().snd_enable_music),
            &localize("Play background music"),
            checked,
            &button,
        ) != 0
        {
            ctx.client.config_mut().snd_enable_music ^= 1;
            self.update_music_state(ctx);
        }

        macro_rules! checkbox {
            ($field:ident, $label:expr) => {{
                let (button, rest) = main_view.h_split_top(20.0);
                main_view = rest;
                let checked = ctx.config().$field != 0;
                let id = UiId::of(&ctx.config().$field);
                if self.do_button_checkbox(ui, id, &localize($label), checked, &button) != 0 {
                    ctx.client.config_mut().$field ^= 1;
                }
            }};
        }

        checkbox!(snd_nonactive_mute, "Mute when not active");
        checkbox!(snd_game, "Enable game sounds");
        checkbox!(snd_gun, "Enable gun sound");
        checkbox!(
            snd_long_pain,
            "Enable long pain sound (used when shooting in freeze)"
        );
        checkbox!(snd_servermessage, "Enable server message sound");
        checkbox!(snd_chat, "Enable regular chat sound");
        checkbox!(snd_team_chat, "Enable team chat sound");
        checkbox!(snd_highlight, "Enable highlighted chat sound");

        macro_rules! volume {
            ($field:ident, $label:expr) => {{
                main_view = main_view.h_split_top(5.0).1;
                let (button, rest) = main_view.h_split_top(20.0);
                main_view = rest;
                let id = UiId::of(&ctx.config().$field);
                let mut v = ctx.config().$field;
                if ui.do_scrollbar_option_with_reset(
                    id,
                    &mut v,
                    &button,
                    &localize($label),
                    0,
                    100,
                    renet_console::Config::default().$field,
                    &LOGARITHMIC_SCROLLBAR_SCALE,
                    0,
                    "%",
                ) {
                    ctx.client.config_mut().$field = v;
                }
            }};
        }

        volume!(snd_volume, "Sound volume");
        volume!(snd_game_volume, "Game sound volume");
        volume!(snd_chat_volume, "Chat sound volume");
        volume!(snd_ambient_volume, "Map sound volume");
        volume!(snd_background_music_volume, "Background music volume");
        let _ = main_view;
    }

    /// `RenderSettingsCredits`.
    fn render_settings_credits(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        const RENET_CREDITS: &str =
            "ReNet Extented: Extented client by shareui based on ReNet\nReNet: DDNet client rewritten in Rust by shareui and vcvkk.\n\n";
        const CREDITS: &str = "\n\
Help and code by eeeee, HMH, east, CookieMichal, Learath2, \
Savander, laxa, Tobii, BeaR, Wohoo, nuborn, timakro, Shiki, \
trml, Soreu, hi_leute_gll, Lady Saavik, Chairn, heinrich5991, \
swick, oy, necropotame, Ryozuki, Redix, d3fault, marcelherd, \
BannZay, ACTom, SiuFuWong, PathosEthosLogos, TsFreddie, \
Jupeyy, noby, ChillerDragon, ZombieToad, weez15, z6zzz, \
Piepow, QingGo, RafaelFF, sctt, jao, daverck, fokkonaut, \
Bojidar, FallenKN, ardadem, archimede67, sirius1242, Aerll, \
trafilaw, Zwelf, Patiga, Konsti, ElXreno, MikiGamer, \
Fireball, Banana090, axblk, yangfl, Kaffeine, Zodiac, \
c0d3d3v, GiuCcc, Ravie, Robyt3, simpygirl, Tater, Cellegen, \
srdante, Nouaa, Voxel, luk51, Vy0x2, Avolicious, louis, \
Marmare314, hus3h, ArijanJ, tarunsamanta2k20, Possseidon, \
+KZ, Teero, furo, dobrykafe, Moiman, JSaurusRex, \
Steinchen, ewancg, gerdoe-jr, melon, KebsCS, bencie, \
DynamoFox, MilkeeyCat, iMilchshake, SchrodingerZhu, \
catseyenebulous, Rei-Tw, Matodor, Emilcha, art0007i, SollyBunny, \
0xfaulty, AssassinTee, Pioooooo, ASKLL-STAR, K1nop1c0, \
Bamcane, qxdFox, ZerolAcqua, swarfeya, Scrumplex, 12944qwerty, \
Pointer31, ProfSapphire, 0xpixty, GlimmeR, horoni & others\n\
\n\
Based on DDRace by the DDRace developers,";
        let font_size = 16.0;

        let mut scroll = std::mem::take(&mut self.settings.credits_scroll);
        let params = ScrollRegionParams {
            scroll_unit: 3.0 * font_size,
            ..ScrollRegionParams::default()
        };
        let mut main_view = main_view;
        scroll.begin(ui, &mut main_view, Some(&params));

        let render_text_block = |ui: &mut UiCtx<'_>,
                                 scroll: &mut ScrollRegion,
                                 main_view: &mut UiRect,
                                 text: &str| {
            let mut cursor = TextCursor {
                font_size,
                line_width: main_view.w,
                ..TextCursor::default()
            };
            let old_render_flags = ui.text.render_flags();
            ui.text
                .set_render_flags(old_render_flags | TEXT_RENDER_FLAG_ONE_TIME_USE);
            let mut container = TextContainerIndex::default();
            ui.text
                .create_text_container(ui.gfx, &mut container, &mut cursor, text, None);
            ui.text.set_render_flags(old_render_flags);
            if container.valid() {
                let h = ui.text.bounding_box_text_container(&container).h;
                let (credits_label, rest) = main_view.h_split_top(h);
                *main_view = rest;
                scroll.add_rect(&credits_label, false);
                ui.text.render_text_container_at(
                    ui.gfx,
                    &container,
                    DEFAULT_TEXT_COLOR,
                    DEFAULT_TEXT_OUTLINE_COLOR,
                    credits_label.x,
                    credits_label.y,
                );
                ui.text.delete_text_container(ui.gfx, &mut container);
            }
        };

        render_text_block(ui, &mut scroll, &mut main_view, RENET_CREDITS);

        let staff_id = self.settings.staff_link_id;
        let maps_id = self.settings.maps_link_id;
        let teeworlds_id = self.settings.teeworlds_link_id;
        let render_credits_link = |ui: &mut UiCtx<'_>,
                                   ctx: &mut Ctx<'_>,
                                   scroll: &mut ScrollRegion,
                                   main_view: &mut UiRect,
                                   link_id: UiId,
                                   prefix: &str,
                                   link: &str,
                                   suffix: &str,
                                   url: &str| {
            let line_height = ui
                .text
                .text_bounding_box(ui.gfx, font_size, link, None, -1.0, 0.0, 0)
                .h;
            let prefix_width = ui.text.text_width(ui.gfx, font_size, prefix, None, -1.0, 0);
            let prefix_own_line = prefix_width
                + ui.text.text_width(ui.gfx, font_size, link, None, -1.0, 0)
                + ui.text.text_width(ui.gfx, font_size, suffix, None, -1.0, 0)
                > main_view.w;

            let (mut line, rest) = main_view.h_split_top(line_height);
            *main_view = rest;
            scroll.add_rect(&line, false);
            if prefix_own_line {
                label(ui, &line, prefix, font_size, TEXTALIGN_TL);
                let (l, rest) = main_view.h_split_top(line_height);
                line = l;
                *main_view = rest;
                scroll.add_rect(&line, false);
            } else {
                let (prefix_rect, rest) = line.v_split_left(prefix_width);
                line = rest;
                label(ui, &prefix_rect, prefix, font_size, TEXTALIGN_TL);
            }

            let link_width = ui.text.text_width(ui.gfx, font_size, link, None, -1.0, 0);
            let (link_rect, rest) = line.v_split_left(link_width);
            line = rest;
            let link_color = if ui.ui.hot_item() == Some(link_id) {
                ColorRgba::new(1.0, 1.0, 1.0, 1.0)
            } else {
                ColorRgba::new(0.4, 0.7, 1.0, 1.0)
            };
            ui.text.set_text_color(link_color);
            label(ui, &link_rect, link, font_size, TEXTALIGN_TL);
            ui.text.set_text_color(DEFAULT_TEXT_COLOR);

            let underline = link_rect.h_split_bottom(1.0).1;
            underline.draw(ui.gfx, link_color, Corners::NONE, 0.0);

            if ui.do_button_logic(link_id, 0, &link_rect, BUTTONFLAG_LEFT) != 0 {
                ctx.client.view_link(url);
            }

            label(ui, &line, suffix, font_size, TEXTALIGN_TL);
        };

        render_credits_link(
            ui,
            ctx,
            &mut scroll,
            &mut main_view,
            staff_id,
            "DDNet is run by the ",
            "DDNet staff",
            ".",
            "https://ddnet.org/staff",
        );
        render_credits_link(
            ui,
            ctx,
            &mut scroll,
            &mut main_view,
            maps_id,
            "",
            "Great maps",
            " and many ideas from the community.",
            "https://ddnet.org/releases/",
        );

        render_text_block(ui, &mut scroll, &mut main_view, CREDITS);

        render_credits_link(
            ui,
            ctx,
            &mut scroll,
            &mut main_view,
            teeworlds_id,
            "which is a mod of ",
            "Teeworlds",
            " by the Teeworlds developers.",
            "https://teeworlds.com/",
        );

        scroll.end(ui);
        self.settings.credits_scroll = scroll;
    }

    fn render_settings_extented(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        struct Host<'a, 'b> {
            menus: &'a mut Menus,
            ctx: &'a mut Ctx<'b>,
            font_changed: bool,
        }

        impl renet_extented::ExtentedUiHost for Host<'_, '_> {
            fn localize(&self, key: &str) -> String {
                localize(key)
            }

            fn tab_button(
                &self,
                ui: &mut UiCtx<'_>,
                id: UiId,
                text: &str,
                checked: bool,
                rect: &UiRect,
                corners: i32,
            ) -> bool {
                self.menus.do_button_menu_tab(
                    ui, id, text, checked, rect, corners, None, None, None, None, 4.0,
                ) != 0
            }

            fn checkbox(
                &self,
                ui: &mut UiCtx<'_>,
                id: UiId,
                text: &str,
                value: &mut i32,
                rect: &mut UiRect,
                line_size: f32,
            ) -> bool {
                self.menus
                    .do_button_checkbox_auto_vmargin_and_set(ui, id, text, value, rect, line_size)
                    != 0
            }

            fn show_message(
                &mut self,
                ui: &mut UiCtx<'_>,
                title: &str,
                message: &str,
                button: &str,
            ) {
                self.menus
                    .popup_message_ex(ui.ui, title, message, button, POPUP_NONE);
            }

            fn on_font_changed(&mut self, ui: &mut UiCtx<'_>, font_name: &str) {
                ui.text.set_custom_face(ui.gfx, font_name);
                self.font_changed = true;
            }

            fn on_font_size_changed(&mut self, ui: &mut UiCtx<'_>, font_size_pct: i32) {
                ui.text.set_font_scale(ui.gfx, font_size_pct as f32 / 100.0);
                self.font_changed = true;
            }

            fn open_fonts_dir(&self) {
                self.ctx
                    .client
                    .storage
                    .create_folder("fonts", renet_engine::storage::TYPE_SAVE);
                let path = self
                    .ctx
                    .client
                    .storage
                    .get_complete_path(renet_engine::storage::TYPE_SAVE, "fonts");
                if !path.is_empty() {
                    self.ctx.client.view_file(&path);
                }
            }

            fn banned_words_path(&self) -> String {
                self.ctx.client.storage.get_complete_path(
                    renet_engine::storage::TYPE_SAVE,
                    renet_extented::CHAT_FILTER_FILENAME,
                )
            }

            fn banned_words_status(&self) -> (bool, usize) {
                self.ctx.gs.chat_filter.status()
            }

            fn open_save_dir(&self) {
                let path = self
                    .ctx
                    .client
                    .storage
                    .get_complete_path(renet_engine::storage::TYPE_SAVE, "");
                if !path.is_empty() {
                    self.ctx.client.view_file(&path);
                }
            }

            fn reload_banned_words(&mut self) {
                self.ctx.gs.chat_filter.reload(&self.ctx.client.storage);
            }

            fn bind_key_reader(
                &mut self,
                ui: &mut UiCtx<'_>,
                rect: &UiRect,
                command: &str,
                reader_btn: &renet_ui::ButtonContainer,
                clear_btn: &renet_ui::ButtonContainer,
            ) -> bool {
                use renet_console::binds::{BindSlot, key_modifier as km};
                use renet_console::keys::{KEY_FIRST, KEY_LAST, KEY_UNKNOWN};
                let empty = BindSlot {
                    key: KEY_UNKNOWN,
                    modifier_mask: km::NONE,
                };
                let current = {
                    let binds = self.ctx.comps.binds().shared.clone();
                    let binds = binds.borrow();
                    let mut found = empty;
                    'outer: for modifier in km::NONE..km::COMBINATION_COUNT {
                        for key_id in KEY_FIRST..KEY_LAST {
                            if binds.get(key_id, modifier) == command {
                                found = BindSlot {
                                    key: key_id,
                                    modifier_mask: modifier,
                                };
                                break 'outer;
                            }
                        }
                    }
                    found
                };
                let result = self.ctx.comps.key_binder().do_key_reader(
                    ui,
                    reader_btn,
                    clear_btn,
                    rect,
                    current,
                    false,
                );
                if result.aborted || result.bind == current {
                    return false;
                }
                let shared = self.ctx.comps.binds().shared.clone();
                let mut binds = shared.borrow_mut();
                if current.key != KEY_UNKNOWN || result.bind.key == KEY_UNKNOWN {
                    binds.bind(
                        &self.ctx.client.console,
                        current.key,
                        "",
                        false,
                        current.modifier_mask,
                    );
                }
                if result.bind.key != KEY_UNKNOWN {
                    binds.bind(
                        &self.ctx.client.console,
                        result.bind.key,
                        command,
                        false,
                        result.bind.modifier_mask,
                    );
                }
                drop(binds);
                crate::components::menus::sync_extented_binds(self.ctx);
                true
            }

            fn save_config(&self, cfg: &renet_extented::ExtentedConfig) {
                cfg.save(&self.ctx.client.storage);
            }

            fn prediction_margin(&self) -> i32 {
                self.ctx.config().cl_prediction_margin
            }

            fn set_prediction_margin(&mut self, value: i32) {
                self.ctx.client.config_mut().cl_prediction_margin = value;
            }

            fn sub_tick_aiming(&self) -> i32 {
                self.ctx.config().cl_sub_tick_aiming
            }

            fn set_sub_tick_aiming(&mut self, value: i32) {
                self.ctx.client.config_mut().cl_sub_tick_aiming = value;
            }

            fn antiping_settings(&self) -> renet_extented::AntiPingUiSettings {
                let c = self.ctx.config();
                renet_extented::AntiPingUiSettings {
                    antiping: c.cl_antiping,
                    players: c.cl_antiping_players,
                    grenade: c.cl_antiping_grenade,
                    weapons: c.cl_antiping_weapons,
                    smooth: c.cl_antiping_smooth,
                    gunfire: c.cl_antiping_gunfire,
                    preinput: c.cl_antiping_preinput,
                    limit: c.cl_antiping_limit,
                    percent: c.cl_antiping_percent,
                }
            }

            fn set_antiping_settings(&mut self, s: renet_extented::AntiPingUiSettings) {
                let c = self.ctx.client.config_mut();
                c.cl_antiping = s.antiping;
                c.cl_antiping_players = s.players;
                c.cl_antiping_grenade = s.grenade;
                c.cl_antiping_weapons = s.weapons;
                c.cl_antiping_smooth = s.smooth;
                c.cl_antiping_gunfire = s.gunfire;
                c.cl_antiping_preinput = s.preinput;
                c.cl_antiping_limit = s.limit;
                c.cl_antiping_percent = s.percent;
            }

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
            ) {
                let mut r = *rect;
                self.menus.do_line_color_picker(
                    ui,
                    reset_id,
                    rect.h,
                    13.0,
                    0.0,
                    &mut r,
                    label,
                    value,
                    value_id,
                    default_color,
                    false,
                    None,
                    alpha,
                );
            }

            fn clear_cursor_draw(&mut self) {
                self.ctx.gs.cursor_draw.reset();
            }

            fn render_weapon_laser_preview(
                &mut self,
                ui: &mut UiCtx<'_>,
                rect: &UiRect,
                cfg: &renet_extented::ExtentedConfig,
                is_shotgun: bool,
            ) {
                let c = self.ctx.config();
                let (packed_out, packed_in, laser_type) = if is_shotgun {
                    (
                        c.cl_laser_sg_outline_color,
                        c.cl_laser_sg_inner_color,
                        renet_protocol::game::LASERTYPE_SHOTGUN,
                    )
                } else {
                    (
                        c.cl_laser_rifle_outline_color,
                        c.cl_laser_rifle_inner_color,
                        renet_protocol::game::LASERTYPE_RIFLE,
                    )
                };
                let to_ui_hsla = |packed: u32| {
                    let h = ColorHSLA::from_packed(packed, false);
                    renet_ui::color::ColorHsla::new(h.x, h.y, h.z, h.a)
                };
                let prev = std::mem::replace(&mut self.ctx.gs.extented, cfg.clone());
                self.menus.do_laser_preview(
                    ui,
                    self.ctx,
                    rect,
                    to_ui_hsla(packed_out),
                    to_ui_hsla(packed_in),
                    laser_type,
                );
                self.ctx.gs.extented = prev;
            }

            fn translation_languages(&self) -> Vec<renet_extented::ChatLanguageOption> {
                crate::localization::with_localization(|db| {
                    db.languages()
                        .iter()
                        .filter_map(|l| {
                            l.language_codes
                                .first()
                                .map(|code| renet_extented::ChatLanguageOption {
                                    label: l.name.clone(),
                                    code: code.clone(),
                                })
                        })
                        .collect()
                })
            }

            fn active_language_preview(&self) -> (String, String) {
                let target_file = crate::localization::normalize_language_filename(
                    &self.ctx.config().cl_languagefile,
                );
                let (name, code) = crate::localization::with_localization(|db| {
                    db.languages()
                        .iter()
                        .find(|l| l.filename == target_file)
                        .or_else(|| db.languages().iter().find(|l| l.filename.is_empty()))
                        .map(|l| {
                            let c = l
                                .language_codes
                                .first()
                                .cloned()
                                .unwrap_or_else(|| "en".to_owned());
                            (l.name.clone(), c)
                        })
                        .unwrap_or_else(|| ("English".to_owned(), "en".to_owned()))
                });
                let fallback = localize("The quick brown fox jumps over the lazy dog");
                let sample = renet_extented::font_preview_sample(&code, &fallback);
                (name, sample)
            }
        }

        let mut st = std::mem::take(&mut self.settings.extented);
        let prev_identity = (
            ctx.gs.extented.identity_hide,
            ctx.gs.extented.identity_hide_dummy,
            ctx.gs.extented.identity_hide_name,
            ctx.gs.extented.identity_hide_alias.clone(),
            ctx.gs.extented.identity_hide_skin,
            ctx.gs.extented.identity_hide_messages,
            ctx.gs.extented.identity_hide_extras,
        );
        let mut ext_cfg = std::mem::take(&mut ctx.gs.extented);
        let mut host = Host {
            menus: self,
            ctx,
            font_changed: false,
        };
        renet_extented::render_settings_extented(ui, main_view, &mut st, &mut ext_cfg, &mut host);
        let identity_changed = (
            ext_cfg.identity_hide,
            ext_cfg.identity_hide_dummy,
            ext_cfg.identity_hide_name,
            ext_cfg.identity_hide_alias.clone(),
            ext_cfg.identity_hide_skin,
            ext_cfg.identity_hide_messages,
            ext_cfg.identity_hide_extras,
        ) != prev_identity;
        let font_changed = host.font_changed;
        host.ctx.gs.extented = ext_cfg;
        if font_changed || identity_changed {
            if font_changed {
                ui.on_window_resize();
            }
            host.ctx
                .cmds
                .push_top(|gc, client| client.on_window_resize(gc));
        }
        self.settings.extented = st;
    }
}

/// The auto record limits that `int_scrollbar_option` edits.
#[derive(Clone, Copy)]
enum Field {
    AutoDemoMax,
    AutoScreenshotMax,
    AutoStatboardScreenshotMax,
    AutoCsvMax,
}

/// Grows `ids` to `n` unique ids.
fn ensure_ids(ids: &mut Vec<UiId>, n: usize) {
    while ids.len() < n {
        ids.push(UiId::new_unique());
    }
}

/// `CLineInput(g_Config.m_X, ...)`: the input edits the config string.
pub(super) fn sync_input(input: &LineInput, value: &str) {
    // avoid clobbering unconsumed user edits before do_edit_box reads was_changed
    if !input.is_changed() && *input.string() != *value {
        input.set(value);
    }
}
