//! Profiles settings tab (`Player` / `Dummy` tee profiles with live before/after preview).

use renet_client::ClientState;
use renet_console::ColorHSLA;
use renet_extented::commands::{
    CMD_PROFILE_CLAN, CMD_PROFILE_COLORS, CMD_PROFILE_EMOTE, CMD_PROFILE_FLAG, CMD_PROFILE_NAME,
    CMD_PROFILE_OVERWRITE_CLAN_EMPTY, CMD_PROFILE_SKIN,
};
use renet_extented::{
    ExtCommandSpec, MAX_PROFILES, ProfileApplyMask, ProfileEntry, format_command_tooltip,
};
use renet_graphics::{ColorRgba, Corners, Vec2 as GVec2};
use renet_protocol::game::{EMOTE_HAPPY, NUM_EMOTES};
use renet_render::render_tools::{AnimState, RenderTools, TeeRenderInfo};
use renet_text::{
    DEFAULT_TEXT_COLOR, FontPreset, TEXTALIGN_MC, TEXTALIGN_ML, TEXTALIGN_MR,
};
use renet_ui::{
    BUTTONFLAG_LEFT, ButtonContainer, LabelProperties, LineInput, ScrollRegion, ScrollRegionParams,
    UiCtx, UiId, UiRect, font_icon,
};

use super::Menus;
use crate::component::Ctx;
use crate::localization::localize;

const CARD_HEIGHT: f32 = 54.0;
const CARD_GAP: f32 = 5.0;
const ROW_H: f32 = 20.0;
const ROW_GAP: f32 = 4.0;

pub(super) struct ProfilesState {
    player_tab_id: UiId,
    dummy_tab_id: UiId,
    custom_colors_id: UiId,
    search_input: LineInput,
    list_scroll: ScrollRegion,
    item_ids: Vec<UiId>,
    selected: Option<usize>,
    last_click_idx: Option<usize>,
    last_click_time_s: f32,
    field_ids: [UiId; 7],
    load_btn: ButtonContainer,
    save_btn: ButtonContainer,
    override_btn: ButtonContainer,
    dup_btn: ButtonContainer,
    up_btn: ButtonContainer,
    down_btn: ButtonContainer,
    delete_btn: ButtonContainer,
    clear_btn: ButtonContainer,
}

impl Default for ProfilesState {
    fn default() -> Self {
        let search_input = LineInput::with_size(64);
        search_input.set_empty_text(Some("Search profiles..."));
        Self {
            player_tab_id: UiId::new_unique(),
            dummy_tab_id: UiId::new_unique(),
            custom_colors_id: UiId::new_unique(),
            search_input,
            list_scroll: ScrollRegion::new(),
            item_ids: Vec::new(),
            selected: None,
            last_click_idx: None,
            last_click_time_s: 0.0,
            field_ids: std::array::from_fn(|_| UiId::new_unique()),
            load_btn: ButtonContainer::new(),
            save_btn: ButtonContainer::new(),
            override_btn: ButtonContainer::new(),
            dup_btn: ButtonContainer::new(),
            up_btn: ButtonContainer::new(),
            down_btn: ButtonContainer::new(),
            delete_btn: ButtonContainer::new(),
            clear_btn: ButtonContainer::new(),
        }
    }
}

fn current_profile(ctx: &Ctx<'_>, dummy: bool) -> ProfileEntry {
    let cfg = ctx.config();
    let use_custom = if dummy {
        cfg.dummy_use_custom_color != 0
    } else {
        cfg.player_use_custom_color != 0
    };
    ProfileEntry {
        body_color: if use_custom {
            if dummy {
                cfg.dummy_color_body as i32
            } else {
                cfg.player_color_body as i32
            }
        } else {
            -1
        },
        feet_color: if use_custom {
            if dummy {
                cfg.dummy_color_feet as i32
            } else {
                cfg.player_color_feet as i32
            }
        } else {
            -1
        },
        country_flag: if dummy {
            cfg.dummy_country
        } else {
            cfg.player_country
        },
        emote: if dummy {
            cfg.dummy_default_eyes
        } else {
            cfg.player_default_eyes
        },
        skin_name: if dummy {
            cfg.dummy_skin.clone()
        } else {
            cfg.player_skin.clone()
        },
        name: if dummy {
            cfg.dummy_name.clone()
        } else {
            cfg.player_name.clone()
        },
        clan: if dummy {
            cfg.dummy_clan.clone()
        } else {
            cfg.player_clan.clone()
        },
    }
}

fn profile_mask(ctx: &Ctx<'_>) -> ProfileApplyMask {
    let ext = &ctx.gs.extented;
    ProfileApplyMask {
        skin: ext.profile_skin != 0,
        colors: ext.profile_colors != 0,
        emote: ext.profile_emote != 0,
        name: ext.profile_name != 0,
        clan: ext.profile_clan != 0,
        flag: ext.profile_flag != 0,
        overwrite_clan_with_empty: ext.profile_overwrite_clan_with_empty != 0,
    }
}

fn capture_masked_profile(ctx: &Ctx<'_>, dummy: bool) -> ProfileEntry {
    let cur = current_profile(ctx, dummy);
    let mask = profile_mask(ctx);
    ProfileEntry {
        body_color: if mask.colors { cur.body_color } else { -1 },
        feet_color: if mask.colors { cur.feet_color } else { -1 },
        country_flag: if mask.flag { cur.country_flag } else { -2 },
        emote: if mask.emote { cur.emote } else { -1 },
        skin_name: if mask.skin { cur.skin_name } else { String::new() },
        name: if mask.name { cur.name } else { String::new() },
        clan: if mask.clan { cur.clan } else { String::new() },
    }
}

fn apply_profile_to_target(ctx: &mut Ctx<'_>, dummy: bool, profile: &ProfileEntry) {
    let mask = profile_mask(ctx);
    let cfg = ctx.client.config_mut();
    if mask.skin && !profile.skin_name.is_empty() {
        if dummy {
            cfg.dummy_skin = profile.skin_name.clone();
        } else {
            cfg.player_skin = profile.skin_name.clone();
        }
    }
    if mask.colors && profile.body_color != -1 && profile.feet_color != -1 {
        if dummy {
            cfg.dummy_use_custom_color = 1;
            cfg.dummy_color_body = profile.body_color as u32;
            cfg.dummy_color_feet = profile.feet_color as u32;
        } else {
            cfg.player_use_custom_color = 1;
            cfg.player_color_body = profile.body_color as u32;
            cfg.player_color_feet = profile.feet_color as u32;
        }
    }
    if mask.emote && profile.emote >= 0 && profile.emote < NUM_EMOTES {
        if dummy {
            cfg.dummy_default_eyes = profile.emote;
        } else {
            cfg.player_default_eyes = profile.emote;
        }
    }
    if mask.name && !profile.name.is_empty() {
        if dummy {
            cfg.dummy_name = profile.name.clone();
        } else {
            cfg.player_name = profile.name.clone();
        }
    }
    if mask.clan && (!profile.clan.is_empty() || mask.overwrite_clan_with_empty) {
        if dummy {
            cfg.dummy_clan = profile.clan.clone();
        } else {
            cfg.player_clan = profile.clan.clone();
        }
    }
    if mask.flag && profile.country_flag != -2 {
        if dummy {
            cfg.dummy_country = profile.country_flag;
        } else {
            cfg.player_country = profile.country_flag;
        }
    }
    let cfg_snap = ctx.config().clone();
    ctx.comps.skins().skin_list(&cfg_snap).force_refresh();
}

fn packed_to_rgba(packed: i32) -> ColorRgba {
    let c = ColorHSLA::from_packed(packed as u32, false)
        .unclamp_lighting(ColorHSLA::DARKEST_LGT)
        .to_rgba();
    ColorRgba::new(c.x, c.y, c.z, 1.0)
}

fn render_muted_icon(ui: &mut UiCtx<'_>, rect: UiRect, icon: &str, max_size: f32) {
    rect.draw(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 0.06), Corners::ALL, 4.0);
    let extent = rect.w.min(rect.h).min(max_size);
    ui.text.set_text_color(ColorRgba::new(0.75, 0.80, 0.88, 0.35));
    ui.text.set_font_preset(FontPreset::IconFont);
    ui.do_label(
        &rect,
        icon,
        extent * 0.72,
        TEXTALIGN_MC,
        &LabelProperties::default(),
    );
    ui.text.set_font_preset(FontPreset::DefaultFont);
    ui.text.set_text_color(DEFAULT_TEXT_COLOR);
}

fn render_color_socket(ui: &mut UiCtx<'_>, rect: UiRect, color: i32) {
    if color >= 0 {
        rect.draw(ui.gfx, packed_to_rgba(color), Corners::ALL, 3.0);
    } else {
        rect.draw(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 0.08), Corners::ALL, 3.0);
        let dot = rect.margin(3.0);
        dot.draw(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 0.20), Corners::ALL, 1.5);
    }
}

fn render_profile_tee(
    ui: &mut UiCtx<'_>,
    ctx: &mut Ctx<'_>,
    skin_rect: UiRect,
    profile: &ProfileEntry,
    interactive: bool,
) {
    if !interactive && profile.skin_name.is_empty() {
        render_muted_icon(ui, skin_rect, font_icon::USER, 22.0);
        return;
    }
    let cfg = ctx.config().clone();
    let lookup = if profile.skin_name.is_empty() {
        "default"
    } else {
        profile.skin_name.as_str()
    };
    let skin = ctx.comps.skins().find(&cfg, lookup);
    let mut tee = TeeRenderInfo::default();
    tee.apply(&skin);
    let has_colors = profile.body_color >= 0 && profile.feet_color >= 0;
    tee.apply_colors(has_colors, profile.body_color, profile.feet_color);
    tee.size = skin_rect.h.min(skin_rect.w) * 0.95;

    let idle = AnimState::idle();
    let render_cfg = crate::components::map_layers::render_config(ctx);
    let offset = RenderTools::render_tee_offset_to_rendered_tee(&render_cfg, &idle, &tee);
    let center = skin_rect.center();
    let pos = GVec2::new(center.x, center.y + offset.y);

    let (dir, emote) = if interactive {
        let mouse = ui.ui.mouse_pos();
        let dx = mouse.x - center.x;
        let dy = mouse.y - center.y;
        let dist = (dx * dx + dy * dy).sqrt();
        let dir = if dist > 1e-4 {
            GVec2::new(dx / dist, dy / dist)
        } else {
            GVec2::new(1.0, 0.0)
        };
        let emote = if dist < 24.0 {
            EMOTE_HAPPY
        } else {
            profile.emote.max(0)
        };
        (dir, emote)
    } else {
        (GVec2::new(1.0, 0.0), profile.emote.max(0))
    };

    if let Some(rt) = ctx.media.render_tools.borrow().as_ref() {
        rt.render_tee(ui.gfx, &render_cfg, &idle, &tee, emote, dir, pos, 1.0);
    }
}

fn render_profile_card_content(
    ui: &mut UiCtx<'_>,
    ctx: &mut Ctx<'_>,
    rect: UiRect,
    profile: &ProfileEntry,
    compare_against: Option<&ProfileEntry>,
    interactive: bool,
) {
    let inner = rect.margin(6.0);
    let (tee_rect, rest) = inner.v_split_left(inner.h.max(40.0));
    render_profile_tee(ui, ctx, tee_rect, profile, interactive);

    let rest = rest.v_split_left(6.0).1;
    let (colors_rect, rest) = rest.v_split_left(14.0);
    let c_center = colors_rect.center();
    let body_box = UiRect::new(c_center.x - 5.0, c_center.y - 11.0, 10.0, 10.0);
    let feet_box = UiRect::new(c_center.x - 5.0, c_center.y + 1.0, 10.0, 10.0);
    let has_colors = profile.body_color >= 0 && profile.feet_color >= 0;
    render_color_socket(ui, body_box, if has_colors { profile.body_color } else { -1 });
    render_color_socket(ui, feet_box, if has_colors { profile.feet_color } else { -1 });

    let rest = rest.v_split_left(6.0).1;
    let (text_rect, flag_area) = rest.v_split_right(48.0);
    let text_rect = text_rect.v_split_right(6.0).0;
    let flag_rect = UiRect::new(
        flag_area.x,
        flag_area.y + (flag_area.h - 24.0) * 0.5,
        flag_area.w,
        24.0,
    );
    if profile.country_flag == -2 {
        render_muted_icon(ui, flag_rect, font_icon::EARTH_AMERICAS, 16.0);
    } else {
        ctx.comps.country_flags().render(
            ui.gfx,
            profile.country_flag,
            ColorRgba::new(1.0, 1.0, 1.0, 1.0),
            flag_rect.x,
            flag_rect.y,
            flag_rect.w,
            flag_rect.h,
        );
    }

    let line_h = text_rect.h / 3.0;
    let name_r = UiRect::new(text_rect.x, text_rect.y, text_rect.w, line_h);
    let clan_r = UiRect::new(text_rect.x, text_rect.y + line_h, text_rect.w, line_h);
    let skin_r = UiRect::new(text_rect.x, text_rect.y + line_h * 2.0, text_rect.w, line_h);

    let draw_line = |ui: &mut UiCtx<'_>, r: UiRect, text: &str, changed: bool, muted: bool| {
        let color = if changed {
            ColorRgba::new(0.45, 0.88, 1.0, 1.0)
        } else if muted {
            ColorRgba::new(0.68, 0.72, 0.78, 0.85)
        } else {
            DEFAULT_TEXT_COLOR
        };
        ui.text.set_text_color(color);
        ui.do_label(
            &r,
            text,
            11.5,
            TEXTALIGN_ML,
            &LabelProperties {
                max_width: r.w,
                ellipsis_at_end: true,
                ..LabelProperties::default()
            },
        );
        ui.text.set_text_color(DEFAULT_TEXT_COLOR);
    };

    let name_lbl = if profile.name.is_empty() {
        format!("<{}>", localize("Keep name"))
    } else {
        profile.name.clone()
    };
    let clan_lbl = if profile.clan.is_empty() {
        format!("{}: -", localize("Clan"))
    } else {
        format!("{}: {}", localize("Clan"), profile.clan)
    };
    let skin_lbl = if profile.skin_name.is_empty() {
        format!("{}: -", localize("Skin"))
    } else {
        format!("{}: {}", localize("Skin"), profile.skin_name)
    };
    draw_line(
        ui,
        name_r,
        &name_lbl,
        compare_against.is_some_and(|b| b.name != profile.name),
        profile.name.is_empty(),
    );
    draw_line(
        ui,
        clan_r,
        &clan_lbl,
        compare_against.is_some_and(|b| b.clan != profile.clan),
        profile.clan.is_empty(),
    );
    draw_line(
        ui,
        skin_r,
        &skin_lbl,
        compare_against.is_some_and(|b| b.skin_name != profile.skin_name),
        profile.skin_name.is_empty(),
    );
}

fn action_btn(
    ui: &mut UiCtx<'_>,
    btn: &ButtonContainer,
    rect: UiRect,
    label: &str,
    enabled: bool,
    base: ColorRgba,
) -> bool {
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
    let old = ui.text.text_color();
    if !enabled {
        ui.text.set_text_color(ColorRgba::new(0.65, 0.65, 0.65, 0.65));
    }
    ui.do_label(&rect, label, 12.0, TEXTALIGN_MC, &LabelProperties::default());
    ui.text.set_text_color(old);
    enabled && ui.do_button_logic(btn.id(), 0, &rect, BUTTONFLAG_LEFT) != 0
}

fn profile_checkbox(
    menus: &Menus,
    ui: &mut UiCtx<'_>,
    id: UiId,
    label: &str,
    val: &mut i32,
    rect: UiRect,
    spec: &'static ExtCommandSpec,
) -> bool {
    let mut r = rect;
    let changed = menus.do_button_checkbox_auto_vmargin_and_set(ui, id, label, val, &mut r, ROW_H) != 0;
    let tip = format_command_tooltip(spec.into(), localize);
    ui.do_tooltip(id, &rect, &tip, -1.0);
    changed
}

impl Menus {
    pub(super) fn render_settings_profiles(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        let mut st = std::mem::take(&mut self.settings.profiles);
        self.render_settings_profiles_impl(ui, ctx, main_view, &mut st);
        self.settings.profiles = st;
    }

    fn render_settings_profiles_impl(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
        st: &mut ProfilesState,
    ) {
        let (tab_bar, rest) = main_view.h_split_top(22.0);
        let (target_tabs, status_bar) = rest_split_header(tab_bar);
        let (player_tab, dummy_tab) = target_tabs.v_split_mid(0.0);
        if self.do_button_menu_tab(
            ui,
            st.player_tab_id,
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
        if self.do_button_menu_tab(
            ui,
            st.dummy_tab_id,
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

        let dummy = self.settings.dummy;
        let d_idx = usize::from(dummy);
        self.render_profile_header_controls(ui, ctx, status_bar, st, dummy, d_idx);

        let mut body = rest.h_split_top(8.0).1;
        let (preview_strip, rest_body) = body.h_split_top(84.0);
        body = rest_body.h_split_top(10.0).1;

        let cur = current_profile(ctx, dummy);
        let selected_idx = st
            .selected
            .filter(|&i| i < ctx.gs.extented.profiles.len());
        st.selected = selected_idx;
        let after_load = selected_idx.map(|i| cur.merged_with(&ctx.gs.extented.profiles[i], profile_mask(ctx)));
        self.render_profile_previews(ui, ctx, preview_strip, &cur, after_load.as_ref());

        let left_w = ((body.w - 10.0) * 0.55).max(200.0);
        let (left_col, right_rem) = body.v_split_left(left_w);
        let right_col = right_rem.v_split_left(10.0).1;

        let mut ext_changed = false;
        if let Some(load_idx) = self.render_profile_list_column(ui, ctx, left_col, st) {
            let entry = ctx.gs.extented.profiles[load_idx].clone();
            apply_profile_to_target(ctx, dummy, &entry);
            self.set_need_send_info();
        }
        ext_changed |= self.render_profile_right_column(ui, ctx, right_col, st, dummy);

        if ext_changed {
            ctx.gs.extented.save(&ctx.client.storage);
        }
    }

    fn render_profile_header_controls(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        status_bar: UiRect,
        st: &ProfilesState,
        dummy: bool,
        d_idx: usize,
    ) {
        let (custom_rect, cooldown_rect) = status_bar.v_split_left(150.0);
        let mut custom_val = if dummy {
            ctx.config().dummy_use_custom_color
        } else {
            ctx.config().player_use_custom_color
        };
        let mut cr = custom_rect;
        if self.do_button_checkbox_auto_vmargin_and_set(
            ui,
            st.custom_colors_id,
            &localize("Custom colors"),
            &mut custom_val,
            &mut cr,
            20.0,
        ) != 0
        {
            if dummy {
                ctx.client.config_mut().dummy_use_custom_color = custom_val;
            } else {
                ctx.client.config_mut().player_use_custom_color = custom_val;
            }
            self.set_need_send_info();
        }

        if ctx.client.state() == ClientState::Online
            && ctx.gs.next_change_info[d_idx] > ctx.client.game_tick(d_idx)
        {
            let speed = ctx.client.game_tick_speed().max(1);
            let left = (ctx.gs.next_change_info[d_idx] - ctx.client.game_tick(d_idx) + speed - 1)
                / speed;
            let time_left = localize("%ds left").replacen("%d", &left.to_string(), 1);
            let buf = format!("{}: {}", localize("Player info change cooldown"), time_left);
            ui.text.set_text_color(ColorRgba::new(1.0, 0.78, 0.35, 1.0));
            ui.do_label(
                &cooldown_rect,
                &buf,
                11.0,
                TEXTALIGN_MR,
                &LabelProperties::default(),
            );
            ui.text.set_text_color(DEFAULT_TEXT_COLOR);
        }
    }

    fn render_profile_previews(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        strip: UiRect,
        cur: &ProfileEntry,
        after: Option<&ProfileEntry>,
    ) {
        let (left_card, right_card) = strip.v_split_mid(10.0);
        for (rect, title, profile_opt, compare) in [
            (left_card, localize("Your profile"), Some(cur), None),
            (right_card, localize("After Load"), after, Some(cur)),
        ] {
            rect.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.25), Corners::ALL, 6.0);
            let inner = rect.margin(6.0);
            let (hdr, card_body) = inner.h_split_top(16.0);
            ui.text.set_text_color(ColorRgba::new(0.78, 0.84, 0.92, 0.95));
            ui.do_label(&hdr, &title, 11.5, TEXTALIGN_ML, &LabelProperties::default());
            ui.text.set_text_color(DEFAULT_TEXT_COLOR);
            if let Some(p) = profile_opt {
                render_profile_card_content(ui, ctx, card_body, p, compare, true);
            } else {
                ui.text.set_text_color(ColorRgba::new(0.65, 0.68, 0.74, 0.75));
                ui.do_label(
                    &card_body,
                    &localize("Select a profile to preview"),
                    11.5,
                    TEXTALIGN_MC,
                    &LabelProperties::default(),
                );
                ui.text.set_text_color(DEFAULT_TEXT_COLOR);
            }
        }
    }

    fn render_profile_list_column(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        col: UiRect,
        st: &mut ProfilesState,
    ) -> Option<usize> {
        col.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.22), Corners::ALL, 6.0);
        let inner = col.margin(8.0);
        let (top_bar, rest) = inner.h_split_top(ROW_H);
        let (search_rect, count_rect) = top_bar.v_split_right(54.0);
        let search_rect = search_rect.v_split_right(6.0).0;
        st.search_input
            .set_empty_text(Some(&localize("Search profiles...")));
        ui.do_clearable_edit_box(&st.search_input, &search_rect, 12.0, Corners::ALL, &[]);

        let total = ctx.gs.extented.profiles.len();
        let count_text = format!("{total}/{MAX_PROFILES}");
        ui.text.set_text_color(ColorRgba::new(0.75, 0.80, 0.88, 0.85));
        ui.do_label(
            &count_rect,
            &count_text,
            11.5,
            TEXTALIGN_MR,
            &LabelProperties::default(),
        );
        ui.text.set_text_color(DEFAULT_TEXT_COLOR);

        let mut list_rect = rest.h_split_top(6.0).1;
        while st.item_ids.len() < total {
            st.item_ids.push(UiId::new_unique());
        }

        let query = st.search_input.string().trim().to_ascii_lowercase();
        let filtered: Vec<usize> = ctx
            .gs
            .extented
            .profiles
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                query.is_empty()
                    || p.name.to_ascii_lowercase().contains(&query)
                    || p.clan.to_ascii_lowercase().contains(&query)
                    || p.skin_name.to_ascii_lowercase().contains(&query)
            })
            .map(|(i, _)| i)
            .collect();

        if filtered.is_empty() {
            let msg = if total == 0 {
                localize("No saved profiles yet. Click Save to add your current setup.")
            } else {
                localize("No matching profiles")
            };
            ui.text.set_text_color(ColorRgba::new(0.65, 0.68, 0.74, 0.8));
            ui.do_label(
                &list_rect,
                &msg,
                12.0,
                TEXTALIGN_MC,
                &LabelProperties {
                    max_width: list_rect.w - 16.0,
                    ..LabelProperties::default()
                },
            );
            ui.text.set_text_color(DEFAULT_TEXT_COLOR);
            return None;
        }

        let params = ScrollRegionParams {
            scrollbar_margin: 4.0,
            scroll_unit: CARD_HEIGHT + CARD_GAP,
            ..ScrollRegionParams::default()
        };
        st.list_scroll.begin(ui, &mut list_rect, Some(&params));
        let mut double_clicked = None;
        let now_s = ctx.client.local_time();

        for idx in filtered {
            let (row_rect, next_list) = list_rect.h_split_top(CARD_HEIGHT);
            list_rect = next_list.h_split_top(CARD_GAP).1;
            if !st.list_scroll.add_rect(&row_rect, false) {
                continue;
            }
            let id = st.item_ids[idx];
            let selected = st.selected == Some(idx);
            let hovered = ui.ui.hot_item() == Some(id);
            let bg = if selected {
                ColorRgba::new(0.28, 0.56, 0.88, 0.35)
            } else if hovered {
                ColorRgba::new(1.0, 1.0, 1.0, 0.14)
            } else {
                ColorRgba::new(1.0, 1.0, 1.0, 0.06)
            };
            row_rect.draw(ui.gfx, bg, Corners::ALL, 5.0);
            let profile = ctx.gs.extented.profiles[idx].clone();
            render_profile_card_content(ui, ctx, row_rect, &profile, None, false);

            if ui.do_button_logic(id, 0, &row_rect, BUTTONFLAG_LEFT) != 0 {
                let is_double =
                    st.last_click_idx == Some(idx) && (now_s - st.last_click_time_s) < 0.35;
                st.selected = Some(idx);
                st.last_click_idx = Some(idx);
                st.last_click_time_s = now_s;
                if is_double {
                    double_clicked = Some(idx);
                }
            }
        }
        st.list_scroll.end(ui);
        double_clicked
    }

    fn render_profile_right_column(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        col: UiRect,
        st: &mut ProfilesState,
        dummy: bool,
    ) -> bool {
        let mut changed = false;
        let fields_h = 26.0 + 4.0 * (ROW_H + ROW_GAP) + 8.0;
        let (fields_box, actions_rem) = col.h_split_top(fields_h);
        let actions_box = actions_rem.h_split_top(8.0).1;

        fields_box.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.22), Corners::ALL, 6.0);
        let mut f_area = fields_box.margin(8.0);
        let (f_hdr, f_rest) = f_area.h_split_top(18.0);
        f_area = f_rest.h_split_top(6.0).1;
        ui.do_label(
            &f_hdr,
            &localize("Save / Load fields"),
            12.5,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );

        let pairs = [
            (
                0,
                localize("Skin"),
                &CMD_PROFILE_SKIN,
                1,
                localize("Colors"),
                &CMD_PROFILE_COLORS,
            ),
            (
                2,
                localize("Emote"),
                &CMD_PROFILE_EMOTE,
                3,
                localize("Name"),
                &CMD_PROFILE_NAME,
            ),
            (
                4,
                localize("Clan"),
                &CMD_PROFILE_CLAN,
                5,
                localize("Flag"),
                &CMD_PROFILE_FLAG,
            ),
        ];
        for (i0, l0, s0, i1, l1, s1) in pairs {
            let (row, rest) = f_area.h_split_top(ROW_H);
            f_area = rest.h_split_top(ROW_GAP).1;
            let (left_r, right_r) = row.v_split_mid(6.0);
            let mut ext = ctx.gs.extented.clone();
            let (v0, v1) = match i0 {
                0 => (&mut ext.profile_skin, &mut ext.profile_colors),
                2 => (&mut ext.profile_emote, &mut ext.profile_name),
                _ => (&mut ext.profile_clan, &mut ext.profile_flag),
            };
            let c0 = profile_checkbox(self, ui, st.field_ids[i0], &l0, v0, left_r, s0);
            let c1 = profile_checkbox(self, ui, st.field_ids[i1], &l1, v1, right_r, s1);
            if c0 || c1 {
                ctx.gs.extented = ext;
                changed = true;
            }
        }
        let (empty_clan_r, _) = f_area.h_split_top(ROW_H);
        let mut ow = ctx.gs.extented.profile_overwrite_clan_with_empty;
        if profile_checkbox(
            self,
            ui,
            st.field_ids[6],
            &localize("Overwrite clan with empty"),
            &mut ow,
            empty_clan_r,
            &CMD_PROFILE_OVERWRITE_CLAN_EMPTY,
        ) {
            ctx.gs.extented.profile_overwrite_clan_with_empty = ow;
            changed = true;
        }

        actions_box.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.22), Corners::ALL, 6.0);
        let mut a_area = actions_box.margin(8.0);
        let (a_hdr, a_rest) = a_area.h_split_top(18.0);
        a_area = a_rest.h_split_top(6.0).1;
        ui.do_label(
            &a_hdr,
            &localize("Actions"),
            12.5,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );

        let has_sel = st.selected.is_some_and(|i| i < ctx.gs.extented.profiles.len());
        let can_add = ctx.gs.extented.profiles.len() < MAX_PROFILES;

        let (primary_row, a_rest) = a_area.h_split_top(26.0);
        a_area = a_rest.h_split_top(6.0).1;
        let (load_r, save_r) = primary_row.v_split_mid(6.0);
        if action_btn(
            ui,
            &st.load_btn,
            load_r,
            &localize("Load"),
            has_sel,
            ColorRgba::new(0.24, 0.56, 0.88, 0.65),
        ) && let Some(idx) = st.selected
        {
            let entry = ctx.gs.extented.profiles[idx].clone();
            apply_profile_to_target(ctx, dummy, &entry);
            self.set_need_send_info();
        }
        if action_btn(
            ui,
            &st.save_btn,
            save_r,
            &localize("Save new"),
            can_add,
            ColorRgba::new(0.24, 0.65, 0.38, 0.60),
        ) {
            let entry = capture_masked_profile(ctx, dummy);
            ctx.gs.extented.profiles.push(entry);
            st.selected = Some(ctx.gs.extented.profiles.len() - 1);
            changed = true;
        }

        let (sec_row, a_rest) = a_area.h_split_top(24.0);
        a_area = a_rest.h_split_top(6.0).1;
        let (override_r, dup_r) = sec_row.v_split_mid(6.0);
        if action_btn(
            ui,
            &st.override_btn,
            override_r,
            &localize("Override"),
            has_sel,
            ColorRgba::new(1.0, 1.0, 1.0, 0.22),
        ) && let Some(idx) = st.selected
        {
            ctx.gs.extented.profiles[idx] = capture_masked_profile(ctx, dummy);
            changed = true;
        }
        if action_btn(
            ui,
            &st.dup_btn,
            dup_r,
            &localize("Duplicate"),
            has_sel && can_add,
            ColorRgba::new(1.0, 1.0, 1.0, 0.22),
        ) && let Some(idx) = st.selected
        {
            let copy = ctx.gs.extented.profiles[idx].clone();
            ctx.gs.extented.profiles.insert(idx + 1, copy);
            st.selected = Some(idx + 1);
            changed = true;
        }

        let (order_row, _) = a_area.h_split_top(24.0);
        let (move_grp, del_grp) = order_row.v_split_mid(6.0);
        let (up_r, down_r) = move_grp.v_split_mid(4.0);
        let (del_r, clear_r) = del_grp.v_split_mid(4.0);
        let can_up = st.selected.is_some_and(|i| i > 0);
        let can_down = st
            .selected
            .is_some_and(|i| i + 1 < ctx.gs.extented.profiles.len());
        if action_btn(
            ui,
            &st.up_btn,
            up_r,
            &localize("Up"),
            can_up,
            ColorRgba::new(1.0, 1.0, 1.0, 0.20),
        ) && let Some(idx) = st.selected
        {
            ctx.gs.extented.profiles.swap(idx, idx - 1);
            st.selected = Some(idx - 1);
            changed = true;
        }
        if action_btn(
            ui,
            &st.down_btn,
            down_r,
            &localize("Down"),
            can_down,
            ColorRgba::new(1.0, 1.0, 1.0, 0.20),
        ) && let Some(idx) = st.selected
        {
            ctx.gs.extented.profiles.swap(idx, idx + 1);
            st.selected = Some(idx + 1);
            changed = true;
        }
        if action_btn(
            ui,
            &st.delete_btn,
            del_r,
            &localize("Delete"),
            has_sel,
            ColorRgba::new(0.85, 0.25, 0.25, 0.50),
        ) && let Some(idx) = st.selected
        {
            ctx.gs.extented.profiles.remove(idx);
            let len = ctx.gs.extented.profiles.len();
            st.selected = if len == 0 {
                None
            } else {
                Some(idx.min(len - 1))
            };
            changed = true;
        }
        if action_btn(
            ui,
            &st.clear_btn,
            clear_r,
            &localize("Clear"),
            !ctx.gs.extented.profiles.is_empty(),
            ColorRgba::new(0.85, 0.25, 0.25, 0.35),
        ) {
            ctx.gs.extented.profiles.clear();
            st.selected = None;
            changed = true;
        }

        changed
    }
}

fn rest_split_header(tab_bar: UiRect) -> (UiRect, UiRect) {
    let (tabs, right) = tab_bar.v_split_left(240.0);
    let right = right.v_split_left(10.0).1;
    (tabs, right)
}
