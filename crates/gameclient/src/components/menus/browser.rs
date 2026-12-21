//! The server browser page (`menus_browser.cpp`): the server list, the
//! status box, the filters, the server info with its scoreboard and the
//! friends list.

use std::cell::RefCell;
use std::rc::Rc;

use renet_client::ClientState;
use renet_console::keys::{KEY_F, KEY_F5, KEY_R, KEY_X};
use renet_engine::friends::{FRIEND_CLAN, FRIEND_NO, FRIEND_PLAYER};
use renet_engine::serverbrowser::{
    COMMUNITY_COUNTRY_NONE, COMMUNITY_TYPE_NONE, LAN_PORT_BEGIN, LAN_PORT_END, QUICK_MAPNAME,
    QUICK_PLAYER, QUICK_SERVERNAME, SEARCH_EXCLUDE_TOKEN, SORT_FAVORITES, SORT_GAMETYPE, SORT_MAP,
    SORT_NAME, SORT_NUMFRIENDS, SORT_NUMPLAYERS, SORT_PING, ServerBrowser, TYPE_LAN,
};
use renet_engine::serverinfo::{
    ClientScoreKind, RankState, SERVER_FLAG_PASSWORD, ServerInfo, Tristate as SbTristate,
};
use renet_graphics::{ColorRgba, Corners, Vec2 as GVec2};
use renet_protocol::game::{EMOTE_BLINK, EMOTE_NORMAL};
use renet_text::{
    DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, FontPreset, TEXT_RENDER_FLAG_NO_OVERSIZE,
    TEXT_RENDER_FLAG_NO_X_BEARING, TEXT_RENDER_FLAG_NO_Y_BEARING,
    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH, TEXTALIGN_MC, TEXTALIGN_ML, TEXTALIGN_MR,
    TEXTFLAG_STOP_AT_END, TextCursor,
};
use renet_ui::{
    BUTTONFLAG_ALL, BUTTONFLAG_LEFT, BUTTONFLAG_NONE, FONTMOD_HEIGHT, HOTKEY_ENTER, HOTKEY_TAB,
    LabelProperties, LineInput, ListBox, MenuButtonProperties, PopupMenuProperties, PopupResult,
    ScrollRegion, ScrollRegionParams, UiCtx, UiElement, UiElementRect, UiId, UiRect, font_icon,
};

use super::*;
use crate::component::Ctx;
use crate::localization::{localize, localize_ctx};

const HIGHLIGHTED_TEXT_COLOR: ColorRgba = ColorRgba::new(0.4, 0.4, 1.0, 1.0);

/// `SMALL_TAB_BROWSER_*` (`m_aAnimatorsSmallPage`).
pub const SMALL_TAB_BROWSER_FILTER: usize = 6;
pub const SMALL_TAB_BROWSER_INFO: usize = 7;
pub const SMALL_TAB_BROWSER_FRIENDS: usize = 8;

const UI_TOOLBOX_PAGE_FILTERS: i32 = 0;
const UI_TOOLBOX_PAGE_INFO: i32 = 1;
const UI_TOOLBOX_PAGE_FRIENDS: i32 = 2;
const NUM_UI_TOOLBOX_PAGES: i32 = 3;

const FRIEND_PLAYER_ON: usize = 0;
const FRIEND_CLAN_ON: usize = 1;
const FRIEND_OFF: usize = 2;
const NUM_FRIEND_TYPES: usize = 3;

/// Number of server browser types (`IServerBrowser::NUM_TYPES`).
const NUM_BROWSER_TYPES: usize = 8;

// the columns of the server list
const COL_FLAG_LOCK: i32 = 0;
const COL_FLAG_FAV: i32 = 1;
const COL_COMMUNITY: i32 = 2;
const COL_NAME: i32 = 3;
const COL_GAMETYPE: i32 = 4;
const COL_MAP: i32 = 5;
const COL_FRIENDS: i32 = 6;
const COL_PLAYERS: i32 = 7;
const COL_PING: i32 = 8;

// the cached labels of a server list row
const UI_ELEM_LOCK_ICON: usize = 0;
const UI_ELEM_FAVORITE_ICON: usize = 1;
const UI_ELEM_NAME_1: usize = 2;
const UI_ELEM_NAME_2: usize = 3;
const UI_ELEM_NAME_3: usize = 4;
const UI_ELEM_GAMETYPE: usize = 5;
const UI_ELEM_MAP_1: usize = 6;
const UI_ELEM_MAP_2: usize = 7;
const UI_ELEM_MAP_3: usize = 8;
const UI_ELEM_FINISH_ICON: usize = 9;
const UI_ELEM_PLAYERS: usize = 10;
const UI_ELEM_FRIEND_ICON: usize = 11;
const UI_ELEM_PING: usize = 12;
const UI_ELEM_KEY_ICON: usize = 13;
const NUM_UI_ELEMS: i32 = 14;

const ICON_FLAGS: u32 = TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
    | TEXT_RENDER_FLAG_NO_X_BEARING
    | TEXT_RENDER_FLAG_NO_Y_BEARING
    | renet_text::TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT
    | TEXT_RENDER_FLAG_NO_OVERSIZE;

/// `SColumn`.
#[derive(Clone, Copy)]
struct Column {
    id: i32,
    sort: i32,
    caption: &'static str,
    direction: i32,
    width: f32,
    rect: UiRect,
}

/// The server a friend plays on (`CFriendItem::m_pServerInfo`).
#[derive(Clone)]
struct FriendServer {
    server_index: i32,
    address: String,
    map: String,
    game_type: String,
    /// For the community icon.
    community_id: String,
    latency: i32,
    latency_is_estimated: bool,
    location: i32,
}

/// `CFriendItem`.
#[derive(Clone)]
struct FriendItem {
    name: String,
    clan: String,
    server: Option<FriendServer>,
    friend_state: i32,
    is_afk: bool,
    skin: String,
    custom_skin_colors: bool,
    custom_skin_color_body: i32,
    custom_skin_color_feet: i32,
}

/// The ids of a friend list entry (`ListItemId`, `RemoveButtonId`,
/// `CommunityTooltipId`, `SkinTooltipId`): the original uses the member
/// addresses of the entry, which stay the same for the same position.
#[derive(Clone, Copy)]
struct FriendIds {
    list_item: UiId,
    remove_button: UiId,
    community_tooltip: UiId,
    skin_tooltip: UiId,
}

impl FriendIds {
    fn new() -> Self {
        FriendIds {
            list_item: UiId::new_unique(),
            remove_button: UiId::new_unique(),
            community_tooltip: UiId::new_unique(),
            skin_tooltip: UiId::new_unique(),
        }
    }
}

/// The state of the country selection popup (`SPopupCountrySelectionContext`).
struct CountryPopup {
    flags: crate::components::countryflags::CountryFlags,
    list_box: ListBox,
    item_ids: Vec<UiId>,
    selection: i32,
    new: bool,
    /// The selected country once the popup closes with a selection.
    result: Option<i32>,
}

/// The static widget state of the browser page.
pub struct BrowserState {
    list_box: ListBox,
    ui_elements: [Vec<UiElement>; NUM_BROWSER_TYPES],
    element_ids: [Vec<UiId>; NUM_BROWSER_TYPES],
    pub selected_index: i32,
    pub should_reveal_selection: bool,
    pub filter_input: LineInput,
    exclude_input: LineInput,
    server_address_input: LineInput,
    gametype_input: LineInput,
    filter_server_address_input: LineInput,
    refresh_button: Option<UiElement>,
    connect_button: Option<UiElement>,
    loading_progression_fade_end: f32,
    filter_tab: i32,
    communities_scroll: ScrollRegion,
    communities_item_ids: Vec<UiId>,
    favorite_button_ids: Vec<UiId>,
    countries_scroll: ScrollRegion,
    countries_item_ids: Vec<UiId>,
    types_scroll: ScrollRegion,
    types_item_ids: Vec<UiId>,
    country_popup: Rc<RefCell<CountryPopup>>,
    country_popup_id: UiId,
    scoreboard_list_box: ListBox,
    scoreboard_item_ids: Vec<UiId>,
    scoreboard_skin_ids: Vec<UiId>,
    friends: [Vec<FriendItem>; NUM_FRIEND_TYPES],
    friend_ids: [Vec<FriendIds>; NUM_FRIEND_TYPES],
    list_extended: [bool; NUM_FRIEND_TYPES],
    list_extended_ids: [UiId; NUM_FRIEND_TYPES],
    friends_scroll: ScrollRegion,
    name_input: LineInput,
    clan_input: LineInput,
    /// `m_pRemoveFriend` (its state, name and clan).
    pub remove_friend: Option<(i32, String, String)>,
    /// `m_aNextServer`.
    pub next_server: String,
}

impl Default for BrowserState {
    fn default() -> Self {
        BrowserState {
            list_box: ListBox::new(),
            ui_elements: Default::default(),
            element_ids: Default::default(),
            selected_index: -1,
            should_reveal_selection: false,
            filter_input: LineInput::with_size(128),
            exclude_input: LineInput::with_size(128),
            server_address_input: LineInput::with_size(1024),
            gametype_input: LineInput::with_size(128),
            filter_server_address_input: LineInput::with_size(128),
            refresh_button: None,
            connect_button: None,
            loading_progression_fade_end: 0.0,
            filter_tab: 0,
            communities_scroll: ScrollRegion::new(),
            communities_item_ids: Vec::new(),
            favorite_button_ids: Vec::new(),
            countries_scroll: ScrollRegion::new(),
            countries_item_ids: Vec::new(),
            types_scroll: ScrollRegion::new(),
            types_item_ids: Vec::new(),
            country_popup: Rc::new(RefCell::new(CountryPopup {
                flags: crate::components::countryflags::CountryFlags::default(),
                list_box: ListBox::new(),
                item_ids: Vec::new(),
                selection: 0,
                new: false,
                result: None,
            })),
            country_popup_id: UiId::new_unique(),
            scoreboard_list_box: ListBox::new(),
            scoreboard_item_ids: Vec::new(),
            scoreboard_skin_ids: Vec::new(),
            friends: Default::default(),
            friend_ids: Default::default(),
            list_extended: [true, true, false],
            list_extended_ids: [UiId::new_unique(), UiId::new_unique(), UiId::new_unique()],
            friends_scroll: ScrollRegion::new(),
            name_input: LineInput::with_size(16),
            clan_input: LineInput::with_size(12),
            remove_friend: None,
            next_server: String::new(),
        }
    }
}

/// Grows `ids` to `n` unique ids.
fn ensure_ids(ids: &mut Vec<UiId>, n: usize) {
    while ids.len() < n {
        ids.push(UiId::new_unique());
    }
}

use super::settings::sync_input;

/// `PlayerBackgroundColor`.
fn player_background_color(
    friend: bool,
    clan: bool,
    afk: bool,
    in_selected_server: bool,
    inside: bool,
) -> ColorRgba {
    const COLORS: [ColorRgba; 3] = [
        ColorRgba::new(0.5, 1.0, 0.5, 1.0),
        ColorRgba::new(0.4, 0.4, 1.0, 1.0),
        ColorRgba::new(0.75, 0.75, 0.75, 1.0),
    ];
    const COLORS_AFK: [ColorRgba; 3] = [
        ColorRgba::new(1.0, 1.0, 0.5, 1.0),
        ColorRgba::new(0.4, 0.75, 1.0, 1.0),
        ColorRgba::new(0.6, 0.6, 0.6, 1.0),
    ];
    let i = if friend {
        0
    } else if clan {
        1
    } else {
        2
    };
    let mut c = if afk { COLORS_AFK[i] } else { COLORS[i] };
    c.a = 0.3 + if inside { 0.15 } else { 0.0 } + if in_selected_server { 0.12 } else { 0.0 };
    c
}

/// `FormatServerbrowserPing`.
fn format_serverbrowser_ping(latency: i32, latency_is_estimated: bool, location: i32) -> String {
    if !latency_is_estimated {
        return format!("{latency}");
    }
    const LOCATION_NAMES: [&str; 8] = [
        "",    // LOC_UNKNOWN
        "AFR", // LOC_AFRICA
        "ASI", // LOC_ASIA
        "AUS", // LOC_AUSTRALIA
        "EUR", // LOC_EUROPE
        "NA",  // LOC_NORTH_AMERICA
        "SA",  // LOC_SOUTH_AMERICA
        "CHN", // LOC_CHINA
    ];
    assert!(
        (0..LOCATION_NAMES.len() as i32).contains(&location),
        "location out of range"
    );
    let name = LOCATION_NAMES[location as usize];
    if name.is_empty() {
        String::new()
    } else {
        localize(name)
    }
}

fn info_ping(info: &ServerInfo) -> String {
    format_serverbrowser_ping(info.latency, info.latency_is_estimated, info.location)
}

/// `str_utf8_find_nocase` with its end pointer: the byte range of the match.
pub(crate) fn utf8_find_nocase_range(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    use renet_engine::strutil::{utf8_decode, utf8_tolower_codepoint};
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    let mut start = 0;
    while start < h.len() {
        let mut a = start;
        let mut b = 0;
        let mut a_next = a;
        let mut b_next = b;
        while a < h.len()
            && b < n.len()
            && utf8_tolower_codepoint(utf8_decode(h, &mut a_next))
                == utf8_tolower_codepoint(utf8_decode(n, &mut b_next))
        {
            a = a_next;
            b = b_next;
        }
        if b >= n.len() {
            return Some((start, a));
        }
        utf8_decode(h, &mut start);
    }
    None
}

/// `PrintHighlighted`: the part of `name` the quick search matched, as
/// (start, length) in bytes.
fn print_highlighted(filter_string: &str, name: &str) -> Option<(usize, usize)> {
    use renet_engine::strutil::{utf8_skip_whitespaces, utf8_trim_right};
    let b = filter_string.as_bytes();
    let mut pos = 0;
    while let (tok, Some(next)) =
        renet_console::binds::str_next_token(b, pos, SEARCH_EXCLUDE_TOKEN, 128)
    {
        pos = next;
        let start = utf8_skip_whitespaces(&tok);
        let trimmed = &tok[start..];
        let end = utf8_trim_right(trimmed);
        let trimmed = &trimmed[..end];
        let filter_len = trimmed.len();
        // highlight the parts that matches
        let found = if filter_len > 0 && trimmed[0] == b'"' && trimmed[filter_len - 1] == b'"' {
            let inner = if filter_len >= 2 {
                &trimmed[1..filter_len - 1]
            } else {
                &[][..]
            };
            if name.as_bytes() == inner {
                Some((0, filter_len.saturating_sub(2)))
            } else {
                None
            }
        } else {
            let needle = String::from_utf8_lossy(trimmed);
            utf8_find_nocase_range(name, &needle).map(|(s, e)| (s, e - s))
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// `TextRender()->TextColor` around a label with a color.
fn with_text_color(ui: &mut UiCtx<'_>, color: ColorRgba, f: impl FnOnce(&mut UiCtx<'_>)) {
    ui.text.set_text_color(color);
    f(ui);
    ui.text.set_text_color(DEFAULT_TEXT_COLOR);
}

impl Menus {
    /// `RenderServerbrowser`.
    pub(super) fn render_serverbrowser(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        use crate::components::background::{
            POS_BROWSER_CUSTOM0, POS_BROWSER_FAVORITES, POS_BROWSER_INTERNET, POS_BROWSER_LAN,
        };
        self.update_community_cache(ctx, false);

        let ui_page = ctx.config().ui_page;
        match ui_page {
            PAGE_INTERNET => ctx
                .comps
                .menu_background()
                .change_position(POS_BROWSER_INTERNET),
            PAGE_LAN => {
                ctx.comps.menu_background().change_position(POS_BROWSER_LAN);
                if self.force_refresh_lan_page {
                    self.refresh_browser_tab(ctx, true);
                    self.force_refresh_lan_page = false;
                }
            }
            PAGE_FAVORITES => ctx
                .comps
                .menu_background()
                .change_position(POS_BROWSER_FAVORITES),
            p if (PAGE_FAVORITE_COMMUNITY_1..=PAGE_FAVORITE_COMMUNITY_5).contains(&p) => ctx
                .comps
                .menu_background()
                .change_position(p - PAGE_FAVORITE_COMMUNITY_1 + POS_BROWSER_CUSTOM0),
            p => panic!("ui_page invalid for RenderServerbrowser: {p}"),
        }

        main_view.draw(ui.gfx, self.colors.tabbar_active, Corners::B, 10.0);
        let main_view = main_view.margin(10.0);
        let (server_list, mut tool_box) = main_view.v_split_right(205.0);
        let server_list = server_list.v_split_right(5.0).0;

        let ui_page = ctx.config().ui_page;
        if ui_page == PAGE_INTERNET || ui_page == PAGE_FAVORITES {
            let (community_filter, rest) = tool_box.h_split_top(19.0 + 4.0 * 17.0);
            tool_box = rest.h_split_top(8.0).1;
            self.render_serverbrowser_communities_filter(ui, ctx, community_filter);
        }

        let (tab_bar, tool_box) = tool_box.h_split_top(24.0);
        let (server_list, status_box) = server_list.h_split_bottom(65.0);

        let was_activated = self.render_serverbrowser_server_list(ui, ctx, server_list);
        self.render_serverbrowser_status_box(ui, ctx, status_box, was_activated);

        self.render_serverbrowser_tab_bar(ui, ctx, tab_bar);
        self.render_serverbrowser_tool_box(ui, ctx, tool_box);
    }

    /// `RenderServerbrowserServerList`: returns `WasListboxItemActivated`.
    fn render_serverbrowser_server_list(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        view: UiRect,
    ) -> bool {
        let (headers, view) = view.h_split_top(LISTHEADER_HEIGHT);
        headers.draw(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 0.25), Corners::T, 5.0);
        let mut headers = headers
            .v_split_right(self.browser.list_box.scrollbar_width_max())
            .0;
        view.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.15),
            Corners::NONE,
            0.0,
        );

        const CLICKABLE_ICON_SPACE: f32 = 20.0;
        let z = UiRect::default();
        let mut cols = [
            Column {
                id: -1,
                sort: -1,
                caption: "",
                direction: -1,
                width: 2.0,
                rect: z,
            },
            Column {
                id: COL_FLAG_LOCK,
                sort: -1,
                caption: "",
                direction: -1,
                width: 14.0,
                rect: z,
            },
            Column {
                id: COL_FLAG_FAV,
                sort: SORT_FAVORITES,
                caption: "",
                direction: -1,
                width: CLICKABLE_ICON_SPACE,
                rect: z,
            },
            Column {
                id: COL_COMMUNITY,
                sort: -1,
                caption: "",
                direction: -1,
                width: 28.0,
                rect: z,
            },
            Column {
                id: COL_NAME,
                sort: SORT_NAME,
                caption: "Name",
                direction: 0,
                width: 50.0,
                rect: z,
            },
            Column {
                id: COL_GAMETYPE,
                sort: SORT_GAMETYPE,
                caption: "Type",
                direction: 1,
                width: 50.0,
                rect: z,
            },
            Column {
                id: COL_MAP,
                sort: SORT_MAP,
                caption: "Map",
                direction: 1,
                width: 120.0 + (headers.w - 480.0) / 8.0,
                rect: z,
            },
            Column {
                id: COL_FRIENDS,
                sort: SORT_NUMFRIENDS,
                caption: "",
                direction: 1,
                width: CLICKABLE_ICON_SPACE,
                rect: z,
            },
            Column {
                id: COL_PLAYERS,
                sort: SORT_NUMPLAYERS,
                caption: "Players",
                direction: 1,
                width: 60.0,
                rect: z,
            },
            Column {
                id: -1,
                sort: -1,
                caption: "",
                direction: 1,
                width: 4.0,
                rect: z,
            },
            Column {
                id: COL_PING,
                sort: SORT_PING,
                caption: "Ping",
                direction: 1,
                width: 40.0,
                rect: z,
            },
        ];
        // `static SColumn s_aCols[]`: the column width of the map column is
        // computed once, from the first frame's header width
        if self.browser_map_col_width < 0.0 {
            self.browser_map_col_width = cols[6].width;
        }
        cols[6].width = self.browser_map_col_width;
        let num_cols = cols.len();

        // do layout
        for i in 0..num_cols {
            if cols[i].direction == -1 {
                let (r, rest) = headers.v_split_left(cols[i].width);
                cols[i].rect = r;
                headers = rest;
                if i + 1 < num_cols {
                    headers = headers.v_split_left(2.0).1;
                }
            }
        }
        for i in (0..num_cols).rev() {
            if cols[i].direction == 1 {
                let (rest, r) = headers.v_split_right(cols[i].width);
                cols[i].rect = r;
                headers = rest.v_split_right(2.0).0;
            }
        }
        for col in &mut cols {
            if col.direction == 0 {
                col.rect = headers;
            }
        }

        let br_sort = ctx.config().br_sort;
        let players_or_ping = br_sort == SORT_NUMPLAYERS || br_sort == SORT_PING;

        // do headers
        const HEADER_KEYS: [&str; 11] = [
            "browser_col_0",
            "browser_col_1",
            "browser_col_2",
            "browser_col_3",
            "browser_col_4",
            "browser_col_5",
            "browser_col_6",
            "browser_col_7",
            "browser_col_8",
            "browser_col_9",
            "browser_col_10",
        ];
        for (ci, col) in cols.iter().enumerate() {
            let br_sort = ctx.config().br_sort;
            let br_sort_order = ctx.config().br_sort_order;
            let mut checked = if br_sort == col.sort { 1 } else { 0 };
            if players_or_ping
                && br_sort_order == 2
                && (col.sort == SORT_NUMPLAYERS || col.sort == SORT_PING)
            {
                checked = 2;
            }

            // `&Col.m_Id`: the columns with id -1 share the id's address
            // only in name; each column is a static of its own
            let id = self.statics.id(HEADER_KEYS[ci]);
            let caption = if col.caption.is_empty() {
                String::new()
            } else {
                localize(col.caption)
            };
            if self.do_button_grid_header(ui, id, &caption, checked, &col.rect, TEXTALIGN_ML) != 0
                && col.sort != -1
            {
                let cfg = ctx.client.config_mut();
                if cfg.br_sort == col.sort {
                    cfg.br_sort_order =
                        (cfg.br_sort_order + 1) % if players_or_ping { 3 } else { 2 };
                } else {
                    cfg.br_sort_order = 0;
                }
                cfg.br_sort = col.sort;
            }

            if col.id == COL_FRIENDS || col.id == COL_FLAG_FAV {
                ui.text.set_font_preset(FontPreset::IconFont);
                ui.text.set_render_flags(ICON_FLAGS);
                let icon = if col.id == COL_FRIENDS {
                    font_icon::HEART
                } else {
                    font_icon::STAR
                };
                ui.do_label(
                    &col.rect,
                    icon,
                    14.0,
                    TEXTALIGN_MC,
                    &LabelProperties::default(),
                );
                ui.text.set_render_flags(0);
                ui.text.set_font_preset(FontPreset::DefaultFont);
            }
        }

        let sb_rc = ctx.client.server_browser.clone();
        let num_servers = sb_rc.borrow().num_sorted_servers() as i32;
        let total_servers = sb_rc.borrow().num_servers();

        // display important messages in the middle of the screen so no
        // users misses it
        {
            let (getting, error, current_type) = {
                let sb = sb_rc.borrow();
                (
                    sb.is_getting_serverlist(),
                    sb.is_serverlist_error(),
                    sb.get_current_type(),
                )
            };
            if total_servers == 0 && getting {
                ui.do_label(
                    &view,
                    &localize("Getting server list from master server"),
                    16.0,
                    TEXTALIGN_MC,
                    &LabelProperties::default(),
                );
            } else if total_servers == 0 {
                if current_type == TYPE_LAN {
                    let label = view.h_margin((view.h - (16.0 + 18.0 + 8.0)) / 2.0);
                    let (label, button) = label.h_split_top(16.0);
                    let button = button.h_split_top(8.0).1;
                    let button = button.v_margin((button.w - 320.0) / 2.0);
                    let buf = localize("No local servers found (ports %d-%d)")
                        .replacen("%d", &LAN_PORT_BEGIN.to_string(), 1)
                        .replacen("%d", &LAN_PORT_END.to_string(), 1);
                    ui.do_label(
                        &label,
                        &buf,
                        16.0,
                        TEXTALIGN_MC,
                        &LabelProperties::default(),
                    );
                    let id = self.statics.id("browser_start_local_server");
                    if self.do_button_menu_simple(
                        ui,
                        id,
                        &localize("Start and connect to local server"),
                        0,
                        &button,
                    ) != 0
                    {
                        let was_running = crate::gameclient::with_local_server(ctx, |ls, cx| {
                            ls.is_server_running(cx.client)
                        });
                        if was_running {
                            self.refresh_browser_tab(ctx, true);
                        }
                        if was_running
                            || crate::gameclient::with_local_server(ctx, |ls, cx| {
                                ls.run_server(cx.client, &[])
                            })
                        {
                            ctx.gs.local_server.connect();
                        }
                    }
                } else if error {
                    ui.do_label(
                        &view,
                        &localize("Could not get server list from master server"),
                        16.0,
                        TEXTALIGN_MC,
                        &LabelProperties::default(),
                    );
                } else {
                    ui.do_label(
                        &view,
                        &localize("No servers found"),
                        16.0,
                        TEXTALIGN_MC,
                        &LabelProperties::default(),
                    );
                }
            } else if num_servers == 0 {
                let label = view.h_margin((view.h - (16.0 + 18.0 + 8.0)) / 2.0);
                let (label, reset_button) = label.h_split_top(16.0);
                let reset_button = reset_button.h_split_top(8.0).1;
                let reset_button = reset_button.v_margin((reset_button.w - 200.0) / 2.0);
                ui.do_label(
                    &label,
                    &localize("No servers match your filter criteria"),
                    16.0,
                    TEXTALIGN_MC,
                    &LabelProperties::default(),
                );
                let id = self.statics.id("browser_reset_filter_list");
                if self.do_button_menu_simple(ui, id, &localize("Reset filter"), 0, &reset_button)
                    != 0
                {
                    self.reset_serverbrowser_filters(ctx);
                }
            }
        }

        let mut list_box = std::mem::take(&mut self.browser.list_box);
        list_box.set_active(!ui.ui.is_popup_open());
        list_box.do_start(
            ui,
            LISTHEADER_HEIGHT,
            num_servers,
            1,
            3,
            -1,
            Some(&view),
            false,
            Corners::ALL,
            false,
        );

        if self.browser.should_reveal_selection {
            list_box.scroll_to_selected();
            self.browser.should_reveal_selection = false;
        }
        self.browser.selected_index = -1;

        let current_type = sb_rc.borrow().get_current_type() as usize;
        {
            let els = &mut self.browser.ui_elements[current_type];
            let ids = &mut self.browser.element_ids[current_type];
            ensure_ids(ids, num_servers as usize);
            while els.len() < num_servers as usize {
                els.push(ui.ui.new_ui_element(NUM_UI_ELEMS));
            }
        }

        let cfg = ctx.config().clone();
        let filter_string = cfg.br_filter_string.clone();
        let sb = sb_rc.borrow();
        for i in 0..num_servers as usize {
            let Some(item) = sb.sorted_get(i) else {
                continue;
            };
            let el = self.browser.ui_elements[current_type][i].clone();
            let item_id = self.browser.element_ids[current_type][i];

            let list_item =
                list_box.do_next_item(ui, item_id, item.address == cfg.ui_server_address, 5.0);
            if list_item.selected {
                self.browser.selected_index = i as i32;
            }

            if !list_item.visible {
                // reset active item, if not visible
                if ui.ui.check_active_item(item_id) {
                    ui.ui.set_active_item(None);
                }

                // don't render invisible items
                continue;
            }

            let font_size = 12.0;
            for col in &cols {
                let mut button =
                    UiRect::new(col.rect.x, list_item.rect.y, col.rect.w, list_item.rect.h);

                let id = col.id;
                if id == COL_FLAG_LOCK {
                    if item.flags & SERVER_FLAG_PASSWORD != 0 {
                        render_browser_icons(
                            ui,
                            &el,
                            UI_ELEM_LOCK_ICON,
                            &button,
                            ColorRgba::new(0.75, 0.75, 0.75, 1.0),
                            DEFAULT_TEXT_OUTLINE_COLOR,
                            font_icon::LOCK,
                            TEXTALIGN_MC,
                        );
                    } else if item.requires_login {
                        render_browser_icons(
                            ui,
                            &el,
                            UI_ELEM_KEY_ICON,
                            &button,
                            ColorRgba::new(0.75, 0.75, 0.75, 1.0),
                            DEFAULT_TEXT_OUTLINE_COLOR,
                            font_icon::KEY,
                            TEXTALIGN_MC,
                        );
                    }
                } else if id == COL_FLAG_FAV {
                    if item.favorite != SbTristate::None {
                        render_browser_icons(
                            ui,
                            &el,
                            UI_ELEM_FAVORITE_ICON,
                            &button,
                            ColorRgba::new(1.0, 0.85, 0.3, 1.0),
                            DEFAULT_TEXT_OUTLINE_COLOR,
                            font_icon::STAR,
                            TEXTALIGN_MC,
                        );
                    }
                } else if id == COL_COMMUNITY {
                    if let Some(community) = sb.community(&item.community_id)
                        && let Some(icon) = self.community_icons.find(&community.id)
                    {
                        let community_icon = button.margin(2.0);
                        crate::components::community_icons::CommunityIcons::render(
                            ui.gfx,
                            icon,
                            community_icon,
                            true,
                        );
                        let tip_id = UiId::of(&item.community_id);
                        ui.do_button_logic(tip_id, 0, &community_icon, BUTTONFLAG_NONE);
                        ui.do_tooltip(tip_id, &community_icon, &community.name, -1.0);
                    }
                } else if id == COL_NAME || id == COL_MAP {
                    let (text, hit, e1, e2, e3) = if id == COL_NAME {
                        (
                            &item.name,
                            QUICK_SERVERNAME,
                            UI_ELEM_NAME_1,
                            UI_ELEM_NAME_2,
                            UI_ELEM_NAME_3,
                        )
                    } else {
                        (
                            &item.map,
                            QUICK_MAPNAME,
                            UI_ELEM_MAP_1,
                            UI_ELEM_MAP_2,
                            UI_ELEM_MAP_3,
                        )
                    };
                    if id == COL_MAP {
                        button = button.v_margin(4.0);
                        let (icon, rest) = button.v_split_left(button.h);
                        button = rest;
                        if cfg.br_indicate_finished != 0 && item.has_rank == RankState::Ranked {
                            let icon = icon.margin(2.0);
                            render_browser_icons(
                                ui,
                                &el,
                                UI_ELEM_FINISH_ICON,
                                &icon,
                                DEFAULT_TEXT_COLOR,
                                DEFAULT_TEXT_OUTLINE_COLOR,
                                font_icon::FLAG_CHECKERED,
                                TEXTALIGN_MC,
                            );
                        }
                    }
                    let props = LabelProperties {
                        max_width: button.w,
                        stop_at_end: true,
                        enable_width_check: false,
                        tooltip_id: Some(item_id),
                        ..LabelProperties::default()
                    };
                    let highlighted =
                        if !filter_string.is_empty() && item.quick_search_hit & hit != 0 {
                            print_highlighted(&filter_string, text)
                        } else {
                            None
                        };
                    if let Some((start, len)) = highlighted {
                        streamed_three(
                            ui,
                            &el,
                            [e1, e2, e3],
                            &button,
                            text,
                            start,
                            len,
                            font_size,
                            &props,
                        );
                    } else {
                        el.with_rect(e1, |r| {
                            ui.do_label_streamed(
                                r,
                                &button,
                                text,
                                font_size,
                                TEXTALIGN_ML,
                                &props,
                                None,
                                None,
                            )
                        });
                    }
                } else if id == COL_GAMETYPE {
                    let props = LabelProperties {
                        max_width: button.w,
                        stop_at_end: true,
                        enable_width_check: false,
                        tooltip_id: Some(item_id),
                        ..LabelProperties::default()
                    };
                    if cfg.ui_colorize_gametype != 0 {
                        let c = item.gametype_color;
                        ui.text.set_text_color(ColorRgba::new(c.x, c.y, c.z, c.a));
                    }
                    el.with_rect(UI_ELEM_GAMETYPE, |r| {
                        ui.do_label_streamed(
                            r,
                            &button,
                            &item.game_type,
                            font_size,
                            TEXTALIGN_ML,
                            &props,
                            None,
                            None,
                        )
                    });
                    ui.text.set_text_color(DEFAULT_TEXT_COLOR);
                } else if id == COL_FRIENDS {
                    if item.friend_state != FRIEND_NO {
                        render_browser_icons(
                            ui,
                            &el,
                            UI_ELEM_FRIEND_ICON,
                            &button,
                            ColorRgba::new(0.94, 0.4, 0.4, 1.0),
                            DEFAULT_TEXT_OUTLINE_COLOR,
                            font_icon::HEART,
                            TEXTALIGN_MC,
                        );

                        if item.friend_num > 1 {
                            let temp = format!("{}", item.friend_num);
                            with_text_color(ui, ColorRgba::new(0.94, 0.8, 0.8, 1.0), |ui| {
                                ui.do_label(
                                    &button,
                                    &temp,
                                    9.0,
                                    TEXTALIGN_MC,
                                    &LabelProperties::default(),
                                );
                            });
                        }
                    }
                } else if id == COL_PLAYERS {
                    let temp = format!(
                        "{}/{}",
                        item.num_filtered_players,
                        ServerBrowser::max(&cfg, item)
                    );
                    if !filter_string.is_empty() && item.quick_search_hit & QUICK_PLAYER != 0 {
                        ui.text.set_text_color(HIGHLIGHTED_TEXT_COLOR);
                    }
                    el.with_rect(UI_ELEM_PLAYERS, |r| {
                        ui.do_label_streamed(
                            r,
                            &button,
                            &temp,
                            font_size,
                            TEXTALIGN_MR,
                            &LabelProperties::default(),
                            None,
                            None,
                        )
                    });
                    ui.text.set_text_color(DEFAULT_TEXT_COLOR);
                } else if id == COL_PING {
                    let button = button.v_margin(4.0);
                    let temp = info_ping(item);
                    if cfg.ui_colorize_ping != 0 {
                        ui.text
                            .set_text_color(crate::components::scoreboard::get_ping_text_color(
                                item.latency,
                            ));
                    }
                    el.with_rect(UI_ELEM_PING, |r| {
                        ui.do_label_streamed(
                            r,
                            &button,
                            &temp,
                            font_size,
                            TEXTALIGN_MR,
                            &LabelProperties::default(),
                            None,
                            None,
                        )
                    });
                    ui.text.set_text_color(DEFAULT_TEXT_COLOR);
                }
            }
        }

        let new_selected = list_box.do_end(ui);
        if new_selected != self.browser.selected_index {
            self.browser.selected_index = new_selected;
            if self.browser.selected_index >= 0 {
                // select the new server
                if let Some(item) = sb.sorted_get(new_selected as usize) {
                    ctx.client.config_mut().ui_server_address = item.address.clone();
                    self.browser.should_reveal_selection = true;
                }
            }
        }
        drop(sb);

        let activated = list_box.was_item_activated();
        self.browser.list_box = list_box;
        activated
    }

    /// `RenderServerbrowserStatusBox`.
    fn render_serverbrowser_status_box(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        status_box: UiRect,
        was_listbox_item_activated: bool,
    ) {
        // Render bar that shows the loading progression.
        // The bar is only shown while loading and fades out when it's done.
        let (mut refresh_bar, status_box) = status_box.h_split_top(5.0);
        let (refreshing, progression) = {
            let sb = ctx.client.server_browser.borrow();
            (sb.is_refreshing(), sb.loading_progression())
        };
        let global_time = ctx.client.global_time();
        if refreshing && progression < 100 {
            self.browser.loading_progression_fade_end = global_time + 2.0;
        }
        let diff = self.browser.loading_progression_fade_end - global_time;
        if diff > 0.0 {
            let alpha = diff.min(0.8);
            refresh_bar.h = 2.0;
            refresh_bar.w *= progression as f32 / 100.0;
            refresh_bar.draw(
                ui.gfx,
                ColorRgba::new(1.0, 1.0, 1.0, alpha),
                Corners::NONE,
                0.0,
            );
        }

        ui.text.set_font_preset(FontPreset::IconFont);
        ui.text.set_render_flags(ICON_FLAGS);
        let search_exclude_addr_str_max = 130.0;
        let search_icon_width =
            ui.text
                .text_width(ui.gfx, 16.0, font_icon::MAGNIFYING_GLASS, None, -1.0, 0);
        let exclude_icon_width = ui
            .text
            .text_width(ui.gfx, 16.0, font_icon::BAN, None, -1.0, 0);
        let exclude_search_icon_max = search_icon_width.max(exclude_icon_width);
        ui.text.set_render_flags(0);
        ui.text.set_font_preset(FontPreset::DefaultFont);

        let (mut search_info_and_addr, servers_and_connect) = status_box.v_split_right(135.0);
        if search_info_and_addr.w > 350.0 {
            search_info_and_addr = search_info_and_addr.v_split_left(350.0).0;
        }
        let (search_and_info, server_addr) = search_info_and_addr.h_split_top(40.0);
        let (servers_players_online, connect_buttons) = servers_and_connect.h_split_top(35.0);
        let connect_buttons = connect_buttons.h_split_top(5.0).1;

        let (quick_search, quick_exclude) = search_and_info.h_split_top(20.0);
        let mut quick_search = quick_search.margin(2.0);
        let mut quick_exclude = quick_exclude.margin(2.0);

        // render quick search
        {
            ui.text.set_font_preset(FontPreset::IconFont);
            ui.text.set_render_flags(ICON_FLAGS);
            ui.do_label(
                &quick_search,
                font_icon::MAGNIFYING_GLASS,
                16.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
            ui.text.set_render_flags(0);
            ui.text.set_font_preset(FontPreset::DefaultFont);
            quick_search = quick_search.v_split_left(exclude_search_icon_max).1;
            quick_search = quick_search.v_split_left(5.0).1;

            let buf = format!("{}:", localize("Search"));
            ui.do_label(
                &quick_search,
                &buf,
                14.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
            quick_search = quick_search.v_split_left(search_exclude_addr_str_max).1;
            quick_search = quick_search.v_split_left(5.0).1;

            let input = self.browser.filter_input.clone();
            sync_input(&input, &ctx.config().br_filter_string);
            let tooltip = format!(
                "{}: \"solo; nameless tee; kobra 2\"",
                localize("Example of usage")
            );
            ui.do_tooltip(input.id(), &quick_search, &tooltip, -1.0);
            if !ui.ui.is_popup_open() && ui.input.key_press(KEY_F) && ui.input.modifier_is_pressed()
            {
                ui.ui.set_active_item(Some(input.id()));
                input.select_all();
            }
            if ui.do_clearable_edit_box(&input, &quick_search, 12.0, Corners::ALL, &[]) {
                ctx.client.config_mut().br_filter_string = input.string().to_string();
                ctx.client.server_browser_update();
            }
        }

        // render quick exclude
        {
            ui.text.set_font_preset(FontPreset::IconFont);
            ui.text.set_render_flags(ICON_FLAGS);
            ui.do_label(
                &quick_exclude,
                font_icon::BAN,
                16.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
            ui.text.set_render_flags(0);
            ui.text.set_font_preset(FontPreset::DefaultFont);
            quick_exclude = quick_exclude.v_split_left(exclude_search_icon_max).1;
            quick_exclude = quick_exclude.v_split_left(5.0).1;

            let buf = format!("{}:", localize("Exclude"));
            ui.do_label(
                &quick_exclude,
                &buf,
                14.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
            quick_exclude = quick_exclude.v_split_left(search_exclude_addr_str_max).1;
            quick_exclude = quick_exclude.v_split_left(5.0).1;

            let input = self.browser.exclude_input.clone();
            sync_input(&input, &ctx.config().br_exclude_string);
            let tooltip = format!("{}: \"CHN; [A]\"", localize("Example of usage"));
            // (the original places this tooltip near the search box)
            ui.do_tooltip(input.id(), &quick_search, &tooltip, -1.0);
            if !ui.ui.is_popup_open()
                && ui.input.key_press(KEY_X)
                && ui.input.shift_is_pressed()
                && ui.input.modifier_is_pressed()
            {
                ui.ui.set_active_item(Some(input.id()));
                input.select_all();
            }
            if ui.do_clearable_edit_box(&input, &quick_exclude, 12.0, Corners::ALL, &[]) {
                ctx.client.config_mut().br_exclude_string = input.string().to_string();
                ctx.client.server_browser_update();
            }
        }

        // render status
        {
            let (players_online, servers_online) = servers_players_online.h_split_mid(0.0);

            let (sorted, total, players) = {
                let sb = ctx.client.server_browser.borrow();
                (
                    sb.num_sorted_servers(),
                    sb.num_servers(),
                    sb.num_sorted_players(),
                )
            };
            let fmt = if total != 1 {
                localize("%d of %d servers")
            } else {
                localize("%d of %d server")
            };
            let buf =
                fmt.replacen("%d", &sorted.to_string(), 1)
                    .replacen("%d", &total.to_string(), 1);
            ui.do_label(
                &servers_online,
                &buf,
                12.0,
                TEXTALIGN_MR,
                &LabelProperties::default(),
            );

            let fmt = if players != 1 {
                localize("%d players")
            } else {
                localize("%d player")
            };
            let buf = fmt.replacen("%d", &players.to_string(), 1);
            ui.do_label(
                &players_online,
                &buf,
                12.0,
                TEXTALIGN_MR,
                &LabelProperties::default(),
            );
        }

        // address info
        {
            let server_addr = server_addr.margin(2.0);
            let (server_addr_label, server_addr_edit_box) = server_addr
                .v_split_left(search_exclude_addr_str_max + 5.0 + exclude_search_icon_max + 5.0);

            ui.do_label(
                &server_addr_label,
                &localize("Server address:"),
                14.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
            let input = self.browser.server_address_input.clone();
            sync_input(&input, &ctx.config().ui_server_address);
            if ui.do_clearable_edit_box(&input, &server_addr_edit_box, 12.0, Corners::ALL, &[]) {
                self.browser.should_reveal_selection = true;
            }
            if input.was_changed() || *input.string() != *ctx.config().ui_server_address {
                ctx.client.config_mut().ui_server_address = input.string().to_string();
            }
        }

        // buttons
        {
            let (button_refresh, button_connect) = connect_buttons.v_split_mid(5.0);

            // refresh button
            {
                let (refreshing, getting) = {
                    let sb = ctx.client.server_browser.borrow();
                    (sb.is_refreshing(), sb.is_getting_serverlist())
                };
                let mut label = || {
                    if refreshing || getting {
                        format!("{}{}", font_icon::ARROW_ROTATE_RIGHT, font_icon::ELLIPSIS)
                    } else {
                        font_icon::ARROW_ROTATE_RIGHT.to_string()
                    }
                };

                let props = MenuButtonProperties {
                    hint_requires_string_check: true,
                    use_icon_font: true,
                    ..MenuButtonProperties::default()
                };

                let el = self
                    .browser
                    .refresh_button
                    .get_or_insert_with(|| ui.ui.new_ui_element(-1))
                    .clone();
                let id = self.statics.id("browser_refresh");
                if ui.do_button_menu(&el, id, &mut label, &button_refresh, &props) != 0
                    || (!ui.ui.is_popup_open()
                        && (ui.input.key_press(KEY_F5)
                            || (ui.input.key_press(KEY_R) && ui.input.modifier_is_pressed())))
                {
                    self.refresh_browser_tab(ctx, true);
                }
            }

            // connect button
            {
                let mut label = || font_icon::RIGHT_TO_BRACKET.to_string();

                let props = MenuButtonProperties {
                    use_icon_font: true,
                    color: ColorRgba::new(0.5, 1.0, 0.5, 0.5),
                    ..MenuButtonProperties::default()
                };

                let el = self
                    .browser
                    .connect_button
                    .get_or_insert_with(|| ui.ui.new_ui_element(-1))
                    .clone();
                let id = self.statics.id("browser_connect");
                if ui.do_button_menu(&el, id, &mut label, &button_connect, &props) != 0
                    || was_listbox_item_activated
                    || (!ui.ui.is_popup_open() && ui.ui.consume_hotkey(HOTKEY_ENTER))
                {
                    let addr = ctx.config().ui_server_address.clone();
                    self.connect(ui.ui, ctx, &addr);
                }
            }
        }
    }

    /// `Connect`.
    pub fn connect(&mut self, ui: &mut renet_ui::Ui, ctx: &mut Ctx<'_>, address: &str) {
        let confirm_time = ctx.config().cl_confirm_disconnect_time;
        if ctx.client.state() == ClientState::Online
            && crate::gameclient::current_race_time(ctx) / 60 >= confirm_time
            && confirm_time >= 0
        {
            // The popup is only rendered while the menus are active
            self.set_active_ui(ui, ctx, true);
            self.browser.next_server = address.to_string();
            let (t, m, y, n) = (
                localize("Disconnect"),
                localize(
                    "Are you sure that you want to disconnect and switch to a different server?",
                ),
                localize("Yes"),
                localize("No"),
            );
            self.popup_confirm(
                ui,
                &t,
                &m,
                &y,
                &n,
                PopupCallback::SwitchServer,
                POPUP_NONE,
                PopupCallback::Default,
                POPUP_NONE,
            );
        } else {
            self.pending
                .push(Pending::Connect(address.to_string(), None));
        }
    }

    /// `RenderServerbrowserFilters`.
    fn render_serverbrowser_filters(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        view: UiRect,
    ) {
        let row_height = 18.0;
        let font_size = (row_height - 4.0) * FONTMOD_HEIGHT; // based on DoButton_CheckBox

        let view = view.margin(5.0);
        let (view, reset_button) = view.h_split_bottom(row_height);
        let mut view = view.h_split_bottom(3.0).0;

        macro_rules! checkbox {
            ($field:ident, $label:expr) => {{
                let (button, rest) = view.h_split_top(row_height);
                view = rest;
                let checked = ctx.config().$field != 0;
                let id = UiId::of(&ctx.config().$field);
                if self.do_button_checkbox(ui, id, &localize($label), checked, &button) != 0 {
                    ctx.client.config_mut().$field ^= 1;
                }
            }};
        }

        checkbox!(br_filter_empty, "Has people playing");
        checkbox!(br_filter_spectators, "Count players only");
        checkbox!(br_filter_full, "Server not full");
        checkbox!(br_filter_friends, "Show friends only");
        checkbox!(br_filter_pw, "No password");
        checkbox!(br_filter_login, "No login required");
        checkbox!(br_filter_gametype_strict, "Strict gametype filter");

        view = view.h_split_top(3.0).1;
        let (button, rest) = view.h_split_top(row_height);
        view = rest;
        ui.do_label(
            &button,
            &localize("Game types:"),
            font_size,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );
        let button = button.v_split_right(60.0).1;
        let input = self.browser.gametype_input.clone();
        sync_input(&input, &ctx.config().br_filter_gametype);
        if ui.do_edit_box(&input, &button, font_size, Corners::ALL, &[]) {
            ctx.client.config_mut().br_filter_gametype = input.string().to_string();
            ctx.client.server_browser_update();
        }

        // server address
        view = view.h_split_top(6.0).1;
        let (button, rest) = view.h_split_top(row_height);
        view = rest.h_split_top(6.0).1;
        ui.do_label(
            &button,
            &localize("Server address:"),
            font_size,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );
        let button = button.v_split_right(60.0).1;
        let input = self.browser.filter_server_address_input.clone();
        sync_input(&input, &ctx.config().br_filter_serveraddress);
        if ui.do_edit_box(&input, &button, font_size, Corners::ALL, &[]) {
            ctx.client.config_mut().br_filter_serveraddress = input.string().to_string();
            ctx.client.server_browser_update();
        }

        // player country
        {
            let (button, rest) = view.h_split_top(row_height);
            view = rest;
            let (button, mut flag) = button.v_split_right(60.0);
            let checked = ctx.config().br_filter_country != 0;
            let id = UiId::of(&ctx.config().br_filter_country);
            if self.do_button_checkbox(ui, id, &localize("Player country:"), checked, &button) != 0
            {
                ctx.client.config_mut().br_filter_country ^= 1;
            }

            let old_width = flag.w;
            flag.w = flag.h * 2.0;
            flag.x += (old_width - flag.w) / 2.0;
            let flag_id = UiId::of(&ctx.config().br_filter_country_index);
            let alpha = if ui.ui.hot_item() == Some(flag_id) {
                1.0
            } else if ctx.config().br_filter_country != 0 {
                0.9
            } else {
                0.5
            };
            let country_index = ctx.config().br_filter_country_index;
            ctx.comps.country_flags().render(
                ui.gfx,
                country_index,
                ColorRgba::new(1.0, 1.0, 1.0, alpha),
                flag.x,
                flag.y,
                flag.w,
                flag.h,
            );

            if ui.do_button_logic(flag_id, 0, &flag, BUTTONFLAG_LEFT) != 0 {
                {
                    let mut p = self.browser.country_popup.borrow_mut();
                    p.flags = ctx.comps.country_flags().clone();
                    p.selection = ctx.config().br_filter_country_index;
                    p.new = true;
                    p.result = None;
                }
                let popup = self.browser.country_popup.clone();
                let render = move |ui: &mut UiCtx<'_>, view: UiRect, active: bool| -> PopupResult {
                    popup_country_selection(&mut popup.borrow_mut(), ui, view, active)
                };
                ui.do_popup_menu(
                    self.browser.country_popup_id,
                    flag.x,
                    flag.y + flag.h,
                    490.0,
                    210.0,
                    Rc::new(RefCell::new(render)),
                    PopupMenuProperties::default(),
                );
            }
        }

        checkbox!(br_filter_connecting_players, "Filter connecting players");

        // map finish filters
        let any_ranks = ctx
            .client
            .server_browser
            .borrow()
            .community_cache()
            .any_ranks_available();
        if any_ranks {
            let (button, rest) = view.h_split_top(row_height);
            view = rest;
            let checked = ctx.config().br_indicate_finished != 0;
            let id = UiId::of(&ctx.config().br_indicate_finished);
            if self.do_button_checkbox(ui, id, &localize("Indicate map finish"), checked, &button)
                != 0
            {
                ctx.client.config_mut().br_indicate_finished ^= 1;
                if ctx.config().br_indicate_finished != 0 {
                    let ty = ctx.client.server_browser.borrow().get_current_type();
                    ctx.client.server_browser_refresh(ty, false);
                }
            }

            if ctx.config().br_indicate_finished != 0 {
                checkbox!(br_filter_unfinished_map, "Unfinished map");
            } else {
                ctx.client.config_mut().br_filter_unfinished_map = 0;
            }
        }

        // countries and types filters
        let ct_available = ctx
            .client
            .server_browser
            .borrow()
            .community_cache()
            .countries_types_filter_available();
        if ct_available {
            let color_active = ColorRgba::new(0.0, 0.0, 0.0, 0.3);
            let color_inactive = ColorRgba::new(0.0, 0.0, 0.0, 0.15);

            view = view.h_split_top(6.0).1;
            let (button, rest) = view.h_split_top(19.0);
            view = rest;
            let (tab_contents, _rest) = view.h_split_top((4.0f32 * 22.0).min(view.h));
            let (countries_tab, types_tab) = button.v_split_mid(0.0);
            tab_contents.draw(ui.gfx, color_active, Corners::B, 4.0);

            let id = self.statics.id("browser_countries_tab");
            if self.do_button_menu_tab(
                ui,
                id,
                &localize("Countries"),
                self.browser.filter_tab == 0,
                &countries_tab,
                Corners::TL,
                None,
                Some(color_inactive),
                Some(color_active),
                None,
                4.0,
            ) != 0
            {
                self.browser.filter_tab = 0;
            }

            let id = self.statics.id("browser_types_tab");
            if self.do_button_menu_tab(
                ui,
                id,
                &localize("Types"),
                self.browser.filter_tab == 1,
                &types_tab,
                Corners::TR,
                None,
                Some(color_inactive),
                Some(color_active),
                None,
                4.0,
            ) != 0
            {
                self.browser.filter_tab = 1;
            }

            if self.browser.filter_tab == 0 {
                self.render_serverbrowser_countries_filter(ui, ctx, tab_contents);
            } else {
                self.render_serverbrowser_types_filter(ui, ctx, tab_contents);
            }
        }

        let id = self.statics.id("browser_reset_filter");
        if self.do_button_menu_simple(ui, id, &localize("Reset filter"), 0, &reset_button) != 0 {
            self.reset_serverbrowser_filters(ctx);
        }

        // the country popup's selection (`PopupCountrySelection` sets the
        // config when it closes)
        let result = self.browser.country_popup.borrow_mut().result.take();
        if let Some(code) = result {
            let cfg = ctx.client.config_mut();
            cfg.br_filter_country = 1;
            cfg.br_filter_country_index = code;
            ctx.client.server_browser_update();
        }
    }

    /// `ResetServerbrowserFilters`.
    pub fn reset_serverbrowser_filters(&mut self, ctx: &mut Ctx<'_>) {
        {
            let defaults = renet_console::Config::default();
            let cfg = ctx.client.config_mut();
            cfg.br_filter_string.clear();
            cfg.br_exclude_string.clear();
            cfg.br_filter_full = 0;
            cfg.br_filter_empty = 0;
            cfg.br_filter_spectators = 0;
            cfg.br_filter_friends = 0;
            cfg.br_filter_country = 0;
            cfg.br_filter_country_index = defaults.br_filter_country_index;
            cfg.br_filter_pw = 0;
            cfg.br_filter_gametype.clear();
            cfg.br_filter_gametype_strict = 0;
            cfg.br_filter_connecting_players = 1;
            cfg.br_filter_serveraddress.clear();
            cfg.br_filter_login = 1;
        }

        let ui_page = ctx.config().ui_page;
        if ui_page != PAGE_LAN {
            let any_ranks = ctx
                .client
                .server_browser
                .borrow()
                .community_cache()
                .any_ranks_available();
            if any_ranks {
                ctx.client.config_mut().br_filter_unfinished_map = 0;
            }
            {
                let mut sb = ctx.client.server_browser.borrow_mut();
                if ui_page == PAGE_INTERNET || ui_page == PAGE_FAVORITES {
                    sb.communities_filter_mut().clear();
                }
                sb.countries_filter_clear();
                sb.types_filter_clear();
            }
            self.update_community_cache(ctx, true);
        }

        ctx.client.server_browser_update();
    }

    /// `RenderServerbrowserDDNetFilter`.
    #[allow(clippy::too_many_arguments)]
    fn render_serverbrowser_ddnet_filter(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        mut view: UiRect,
        kind: FilterKind,
        item_height: f32,
        names: &[String],
        items_per_row: i32,
        update_community_cache_on_change: bool,
        render_item: &mut dyn FnMut(
            &mut Menus,
            &mut UiCtx<'_>,
            &mut Ctx<'_>,
            usize,
            UiRect,
            UiId,
            bool,
        ),
    ) {
        let max_items = names.len();
        let (mut scroll, mut ids) = match kind {
            FilterKind::Communities => (
                std::mem::take(&mut self.browser.communities_scroll),
                std::mem::take(&mut self.browser.communities_item_ids),
            ),
            FilterKind::Countries => (
                std::mem::take(&mut self.browser.countries_scroll),
                std::mem::take(&mut self.browser.countries_item_ids),
            ),
            FilterKind::Types => (
                std::mem::take(&mut self.browser.types_scroll),
                std::mem::take(&mut self.browser.types_item_ids),
            ),
        };
        ensure_ids(&mut ids, max_items);

        let params = ScrollRegionParams {
            scrollbar_thickness: 10.0,
            scrollbar_margin: 3.0,
            scroll_unit: 2.0 * item_height,
            ..ScrollRegionParams::default()
        };
        scroll.begin(ui, &mut view, Some(&params));

        let sb_rc = ctx.client.server_browser.clone();
        let filtered = |sb: &ServerBrowser, name: &str| match kind {
            FilterKind::Communities => sb.communities_filter().filtered(name),
            FilterKind::Countries => sb.countries_filter_filtered(name),
            FilterKind::Types => sb.types_filter_filtered(name),
        };
        let empty = |sb: &ServerBrowser| match kind {
            FilterKind::Communities => sb.communities_filter().empty(),
            FilterKind::Countries => sb.countries_filter_empty(),
            FilterKind::Types => sb.types_filter_empty(),
        };
        let add = |sb: &mut ServerBrowser, name: &str| match kind {
            FilterKind::Communities => sb.communities_filter_mut().add(name),
            FilterKind::Countries => sb.countries_filter_add(name),
            FilterKind::Types => sb.types_filter_add(name),
        };
        let remove = |sb: &mut ServerBrowser, name: &str| match kind {
            FilterKind::Communities => sb.communities_filter_mut().remove(name),
            FilterKind::Countries => sb.countries_filter_remove(name),
            FilterKind::Types => sb.types_filter_remove(name),
        };
        let is_none_item = |name: &str| match kind {
            FilterKind::Communities => false,
            FilterKind::Countries => name == COMMUNITY_COUNTRY_NONE,
            FilterKind::Types => name == COMMUNITY_TYPE_NONE,
        };

        let mut row = UiRect::default();
        let mut column_index = 0;
        for item_index in 0..max_items {
            let item;
            if column_index == 0 {
                let (r, rest) = view.h_split_top(item_height);
                row = r;
                view = rest;
            }
            (item, row) = row.v_split_left(view.w / items_per_row as f32);
            column_index = (column_index + 1) % items_per_row;
            if !scroll.add_rect(&item, false) {
                continue;
            }

            let item_id = ids[item_index];
            let name = &names[item_index];
            let active = !filtered(&sb_rc.borrow(), name);

            let click = ui.do_button_logic(item_id, 0, &item, BUTTONFLAG_ALL);
            if click == 1 || click == 2 {
                // left/right click to toggle filter
                let mut sb = sb_rc.borrow_mut();
                if empty(&sb) {
                    if click == 1 {
                        // Left click: when all are active, only activate one and none
                        for (j, n) in names.iter().enumerate() {
                            if j != item_index && !is_none_item(n) {
                                add(&mut sb, n);
                            }
                        }
                    } else if click == 2 {
                        // Right click: when all are active, only deactivate one
                        if max_items >= 2 {
                            add(&mut sb, name);
                        }
                    }
                } else {
                    let mut all_filtered_except_us = true;
                    for (j, n) in names.iter().enumerate() {
                        if j != item_index && !filtered(&sb, n) && !is_none_item(n) {
                            all_filtered_except_us = false;
                            break;
                        }
                    }
                    // When last one is removed, re-enable all currently selectable items.
                    // Don't use Clear, to avoid enabling also currently unselectable items.
                    if all_filtered_except_us && active {
                        for n in names {
                            remove(&mut sb, n);
                        }
                    } else if active {
                        add(&mut sb, name);
                    } else {
                        remove(&mut sb, name);
                    }
                }
                drop(sb);

                ctx.client.server_browser_update();
                if update_community_cache_on_change {
                    self.update_community_cache(ctx, true);
                }
            } else if click == 3 {
                // middle click to reset (re-enable all currently selectable items)
                {
                    let mut sb = sb_rc.borrow_mut();
                    for n in names {
                        remove(&mut sb, n);
                    }
                }
                ctx.client.server_browser_update();
                if update_community_cache_on_change {
                    self.update_community_cache(ctx, true);
                }
            }

            if ui.ui.hot_item() == Some(item_id) && !scroll.animating() {
                item.draw(
                    ui.gfx,
                    ColorRgba::new(1.0, 1.0, 1.0, 0.33),
                    Corners::ALL,
                    2.0,
                );
            }
            render_item(self, ui, ctx, item_index, item, item_id, active);
        }

        scroll.end(ui);

        match kind {
            FilterKind::Communities => {
                self.browser.communities_scroll = scroll;
                self.browser.communities_item_ids = ids;
            }
            FilterKind::Countries => {
                self.browser.countries_scroll = scroll;
                self.browser.countries_item_ids = ids;
            }
            FilterKind::Types => {
                self.browser.types_scroll = scroll;
                self.browser.types_item_ids = ids;
            }
        }
    }

    /// `RenderServerbrowserCommunitiesFilter`.
    fn render_serverbrowser_communities_filter(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        view: UiRect,
    ) {
        let (tab, view) = view.h_split_top(19.0);
        tab.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.3), Corners::T, 4.0);
        ui.do_label(
            &tab,
            &localize("Communities"),
            12.0,
            TEXTALIGN_MC,
            &LabelProperties::default(),
        );
        view.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.15), Corners::B, 4.0);

        let communities: Vec<(String, String, i32)> = ctx
            .client
            .server_browser
            .borrow()
            .communities()
            .iter()
            .map(|c| (c.id.clone(), c.name.clone(), c.num_players))
            .collect();
        let max_entries = communities.len();
        if max_entries == 0 {
            let error_label = view.margin(5.0);
            let mut props = super::render::colored(ColorRgba::new(1.0, 0.0, 0.0, 1.0));
            props.max_width = error_label.w;
            ui.do_label(
                &error_label,
                &localize("Error loading communities"),
                10.0,
                TEXTALIGN_MC,
                &props,
            );
            return;
        }

        let entries_per_row = 1;

        let item_height = 13.0;
        let spacing = 2.0;

        ensure_ids(&mut self.browser.favorite_button_ids, max_entries);
        let names: Vec<String> = communities.iter().map(|c| c.0.clone()).collect();
        let mut render_item = |menus: &mut Menus,
                               ui: &mut UiCtx<'_>,
                               ctx: &mut Ctx<'_>,
                               item_index: usize,
                               item: UiRect,
                               item_id: UiId,
                               active: bool| {
            let (id, name, num_players) = &communities[item_index];
            let alpha = if active { 0.9 } else { 0.2 }
                + if ui.ui.hot_item() == Some(item_id) {
                    0.1
                } else {
                    0.0
                };

            let (item, favorite_button) = item.v_split_right(item.h);
            let item = item.h_margin(spacing);
            let item = item.v_split_left(spacing).1;
            let item = item.v_split_right(1.0).0;
            let (icon, name_label) = item.v_split_left(item.h * 2.0);
            let name_label = name_label.v_split_left(spacing).1;
            let (name_label, player_count_icon) = name_label.v_split_right(8.0);
            let (name_label, player_count_label) = name_label.v_split_right(25.0);

            if let Some(community_icon) = menus.community_icons.find(id) {
                crate::components::community_icons::CommunityIcons::render(
                    ui.gfx,
                    community_icon,
                    icon,
                    active,
                );
            }

            ui.text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, alpha));
            ui.do_label(
                &name_label,
                name,
                name_label.h * FONTMOD_HEIGHT,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
            let num = format!("{num_players}");
            ui.do_label(
                &player_count_label,
                &num,
                7.0,
                TEXTALIGN_MR,
                &LabelProperties::default(),
            );
            ui.text.set_font_preset(FontPreset::IconFont);
            ui.do_label(
                &player_count_icon,
                font_icon::USER,
                7.0,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
            ui.text.set_font_preset(FontPreset::DefaultFont);
            ui.text.set_text_color(DEFAULT_TEXT_COLOR);

            let favorite = ctx
                .client
                .server_browser
                .borrow()
                .favorite_communities_filter()
                .filtered(id);
            let fav_id = menus.browser.favorite_button_ids[item_index];
            if menus.do_button_favorite(ui, fav_id, Some(item_id), favorite, &favorite_button) != 0
            {
                let mut sb = ctx.client.server_browser.borrow_mut();
                if favorite {
                    sb.favorite_communities_filter_mut().remove(id);
                } else {
                    sb.favorite_communities_filter_mut().add(id);
                }
            }
            let tip = if favorite {
                localize("Click to remove this community from your favorites.")
            } else {
                localize("Click to add this community to your favorites.")
            };
            ui.do_tooltip(fav_id, &favorite_button, &tip, -1.0);
        };

        self.render_serverbrowser_ddnet_filter(
            ui,
            ctx,
            view,
            FilterKind::Communities,
            item_height + 2.0 * spacing,
            &names,
            entries_per_row,
            true,
            &mut render_item,
        );
    }

    /// `RenderServerbrowserCountriesFilter`.
    fn render_serverbrowser_countries_filter(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        view: UiRect,
    ) {
        let countries: Vec<(String, i32)> = ctx
            .client
            .server_browser
            .borrow()
            .cache_selectable_countries()
            .iter()
            .map(|c| (c.name.clone(), c.flag_id))
            .collect();
        let max_entries = countries.len();
        let entries_per_row = if max_entries > 8 { 5 } else { 4 };

        let item_height = 18.0;
        let spacing = 2.0;

        let names: Vec<String> = countries.iter().map(|c| c.0.clone()).collect();
        let mut render_item = |_menus: &mut Menus,
                               ui: &mut UiCtx<'_>,
                               ctx: &mut Ctx<'_>,
                               item_index: usize,
                               item: UiRect,
                               item_id: UiId,
                               active: bool| {
            let mut item = item.margin(spacing);
            let old_width = item.w;
            item.w = item.h * 2.0;
            item.x += (old_width - item.w) / 2.0;
            let alpha = if active { 0.9 } else { 0.2 }
                + if ui.ui.hot_item() == Some(item_id) {
                    0.1
                } else {
                    0.0
                };
            ctx.comps.country_flags().render(
                ui.gfx,
                countries[item_index].1,
                ColorRgba::new(1.0, 1.0, 1.0, alpha),
                item.x,
                item.y,
                item.w,
                item.h,
            );
        };

        self.render_serverbrowser_ddnet_filter(
            ui,
            ctx,
            view,
            FilterKind::Countries,
            item_height + 2.0 * spacing,
            &names,
            entries_per_row,
            false,
            &mut render_item,
        );
    }

    /// `RenderServerbrowserTypesFilter`.
    fn render_serverbrowser_types_filter(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        view: UiRect,
    ) {
        let names: Vec<String> = ctx
            .client
            .server_browser
            .borrow()
            .cache_selectable_types()
            .iter()
            .map(|t| t.name.clone())
            .collect();
        let entries_per_row = 3;

        let item_height = 13.0;
        let spacing = 2.0;

        let names2 = names.clone();
        let mut render_item = |_menus: &mut Menus,
                               ui: &mut UiCtx<'_>,
                               _ctx: &mut Ctx<'_>,
                               item_index: usize,
                               item: UiRect,
                               item_id: UiId,
                               active: bool| {
            let item = item.margin(spacing);
            let alpha = if active { 0.9 } else { 0.2 }
                + if ui.ui.hot_item() == Some(item_id) {
                    0.1
                } else {
                    0.0
                };
            ui.text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, alpha));
            ui.do_label(
                &item,
                &names2[item_index],
                item.h * FONTMOD_HEIGHT,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
            ui.text.set_text_color(DEFAULT_TEXT_COLOR);
        };

        self.render_serverbrowser_ddnet_filter(
            ui,
            ctx,
            view,
            FilterKind::Types,
            item_height + 2.0 * spacing,
            &names,
            entries_per_row,
            false,
            &mut render_item,
        );
    }

    /// `RenderServerbrowserInfo`.
    fn render_serverbrowser_info(&mut self, ui: &mut UiCtx<'_>, ctx: &mut Ctx<'_>, view: UiRect) {
        let selected: Option<ServerInfo> = if self.browser.selected_index >= 0 {
            ctx.client
                .server_browser
                .borrow()
                .sorted_get(self.browser.selected_index as usize)
                .cloned()
        } else {
            None
        };

        let row_height = 18.0;
        let font_size = (row_height - 4.0) * FONTMOD_HEIGHT; // based on DoButton_CheckBox

        let (server_details, scoreboard) =
            view.h_split_top(4.0 * 15.0 + row_height + 2.0 * 5.0 + 2.0 * 2.0);

        if let Some(server) = selected {
            let server_details = server_details.margin(5.0);

            // copy info button
            let (server_details, button) = server_details.h_split_bottom(15.0);
            let id = self.statics.id("browser_copy_info");
            if self.do_button_menu_simple(ui, id, &localize("Copy info"), 0, &button) != 0 {
                let info = format!("{}\nAddress: ddnet://{}\n", server.name, server.address);
                let info = renet_console::cstr::copy_trunc_str(&info, 256);
                ui.input.set_clipboard_text(&info);
            }

            // favorite checkbox
            let server_details = server_details.h_split_bottom(2.0).0;
            let (server_details, button_add_fav) = server_details.h_split_bottom(row_height);
            let server_details = server_details.h_split_bottom(2.0).0;
            let (button_add_fav, button_leak_ip) = button_add_fav.v_split_mid(0.0);
            let id = self.statics.id("browser_add_fav");
            if self.do_button_checkbox_tristate(
                ui,
                id,
                &localize("Favorite"),
                sb_tristate(server.favorite),
                &button_add_fav,
            ) != 0
            {
                let addrs = server.addrs().to_vec();
                {
                    let mut fav = ctx.client.favorites.borrow_mut();
                    if server.favorite != SbTristate::None {
                        fav.remove(&addrs);
                    } else {
                        fav.add(&addrs);
                        if ctx.config().ui_page == PAGE_LAN {
                            fav.allow_ping(&addrs, true);
                        }
                    }
                }
                ctx.client.server_browser_update();
            }
            if server.favorite != SbTristate::None {
                let id = self.statics.id("browser_leak_ip");
                if self.do_button_checkbox_tristate(
                    ui,
                    id,
                    &localize("Leak IP"),
                    sb_tristate(server.favorite_allow_ping),
                    &button_leak_ip,
                ) != 0
                {
                    let addrs = server.addrs().to_vec();
                    ctx.client
                        .favorites
                        .borrow_mut()
                        .allow_ping(&addrs, server.favorite_allow_ping == SbTristate::None);
                    ctx.client.server_browser_update();
                }
            }

            let (mut left_column, mut right_column) = server_details.v_split_left(80.0);

            let mut row;
            (row, left_column) = left_column.h_split_top(15.0);
            ui.do_label(
                &row,
                &localize("Version"),
                font_size,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );

            (row, right_column) = right_column.h_split_top(15.0);
            ui.do_label(
                &row,
                &server.version,
                font_size,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );

            (row, left_column) = left_column.h_split_top(15.0);
            ui.do_label(
                &row,
                &localize("Game type"),
                font_size,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );

            let game_type_props = if ctx.config().ui_colorize_gametype != 0 {
                let c = server.gametype_color;
                super::render::colored(ColorRgba::new(c.x, c.y, c.z, c.a))
            } else {
                LabelProperties::default()
            };
            (row, right_column) = right_column.h_split_top(15.0);
            ui.do_label(
                &row,
                &server.game_type,
                font_size,
                TEXTALIGN_ML,
                &game_type_props,
            );

            (row, _) = left_column.h_split_top(15.0);
            ui.do_label(
                &row,
                &localize("Ping"),
                font_size,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );

            let ping_props = if ctx.config().ui_colorize_ping != 0 {
                super::render::colored(crate::components::scoreboard::get_ping_text_color(
                    server.latency,
                ))
            } else {
                LabelProperties::default()
            };
            let ping_label = info_ping(&server);
            (row, _) = right_column.h_split_top(15.0);
            ui.do_label(&row, &ping_label, font_size, TEXTALIGN_ML, &ping_props);

            self.render_serverbrowser_info_scoreboard(ui, ctx, scoreboard, &server);
        } else {
            ui.do_label(
                &server_details,
                &localize("No server selected"),
                font_size,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
        }
    }

    /// `GetTeeRenderInfo`.
    fn get_tee_render_info(
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        size: GVec2,
        skin_name: &str,
        custom_skin_colors: bool,
        body: i32,
        feet: i32,
    ) -> renet_render::render_tools::TeeRenderInfo {
        let cfg = ctx.client.config().clone();
        let skin = ctx.comps.skins().find_load(ui.gfx, &cfg, skin_name);
        let mut tee_info = renet_render::render_tools::TeeRenderInfo::default();
        tee_info.apply(&skin);
        tee_info.apply_colors(custom_skin_colors, body, feet);
        tee_info.size = size.x.min(size.y);
        tee_info
    }

    /// `RenderServerbrowserInfoScoreboard`.
    fn render_serverbrowser_info_scoreboard(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        view: UiRect,
        server: &ServerInfo,
    ) {
        let font_size = 10.0;

        let view = view.v_split_left(5.0).1;
        let mut list_box = std::mem::take(&mut self.browser.scoreboard_list_box);
        list_box.do_auto_spacing(2.0);
        list_box.set_scrollbar_width(16.0);
        list_box.set_scrollbar_margin(5.0);
        list_box.do_start(
            ui,
            25.0,
            server.clients.len() as i32,
            1,
            3,
            -1,
            Some(&view),
            false,
            Corners::NONE,
            true,
        );
        ensure_ids(&mut self.browser.scoreboard_item_ids, server.clients.len());
        ensure_ids(&mut self.browser.scoreboard_skin_ids, server.clients.len());

        let render_config = crate::components::map_layers::render_config(ctx);
        let filter_string = ctx.config().br_filter_string.clone();

        for (i, client) in server.clients.iter().enumerate() {
            let item = list_box.do_next_item(ui, self.browser.scoreboard_item_ids[i], false, 5.0);
            if !item.visible {
                continue;
            }

            let name = item.rect;
            let color = player_background_color(
                client.friend_state == FRIEND_PLAYER,
                client.friend_state == FRIEND_CLAN,
                client.afk,
                false,
                false,
            );
            name.draw(ui.gfx, color, Corners::ALL, 4.0);
            let name = name.v_split_left(1.0).1;
            let (score, name) = name.v_split_left(34.0);
            let (skin, name) = name.v_split_left(18.0);
            let (name, flag) = name.v_split_right(26.0);
            let flag = flag.h_margin(6.0);
            let (name, clan) = name.h_split_top(12.0);

            // score
            let temp = if !client.player {
                "SPEC".to_string()
            } else if server.client_score_kind == ClientScoreKind::Points {
                format!("{}", client.score)
            } else {
                let time = if server.client_score_kind == ClientScoreKind::TimeBackcompat {
                    let temp_time = client.score.abs();
                    if temp_time != 0 && temp_time != 9999 {
                        Some(temp_time)
                    } else {
                        None
                    }
                } else if client.score >= 0 {
                    // CServerInfo::CLIENT_SCORE_KIND_POINTS
                    Some(client.score)
                } else {
                    None
                };
                match time {
                    Some(t) => {
                        crate::util::str_time(t as i64 * 100, crate::util::TimeFormat::Hours)
                    }
                    None => String::new(),
                }
            };

            ui.do_label(
                &score,
                &temp,
                font_size,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );

            // render tee if available
            if !client.skin.is_empty() {
                let tee_info = Self::get_tee_render_info(
                    ui,
                    ctx,
                    GVec2::new(skin.w, skin.h),
                    &client.skin,
                    client.custom_skin_colors,
                    client.custom_skin_color_body,
                    client.custom_skin_color_feet,
                );
                if let Some(rt) = ctx.media.render_tools.borrow().as_ref() {
                    rt.render_idle_tee_at_center(
                        ui.gfx,
                        &render_config,
                        &tee_info,
                        GVec2::new(skin.x + tee_info.size / 2.0, skin.y + skin.h / 2.0),
                        if client.afk {
                            EMOTE_BLINK
                        } else {
                            EMOTE_NORMAL
                        },
                        GVec2::new(1.0, 0.0),
                        1.0,
                    );
                }
                let skin_id = self.browser.scoreboard_skin_ids[i];
                ui.do_button_logic(skin_id, 0, &skin, BUTTONFLAG_NONE);
                ui.do_tooltip(skin_id, &skin, &client.skin, -1.0);
            }
            // (0.7 skins render once the 0.7 skin parts are loaded)

            // name
            let mut name_cursor = TextCursor::default();
            name_cursor.set_position(GVec2::new(
                name.x,
                name.y + (name.h - (font_size - 1.0)) / 2.0,
            ));
            name_cursor.font_size = font_size - 1.0;
            name_cursor.flags |= TEXTFLAG_STOP_AT_END;
            name_cursor.line_width = name.w;
            print_cursor_highlighted(
                ui,
                &mut name_cursor,
                &filter_string,
                &client.name,
                HIGHLIGHTED_TEXT_COLOR,
            );

            // clan
            let mut clan_cursor = TextCursor::default();
            clan_cursor.set_position(GVec2::new(
                clan.x,
                clan.y + (clan.h - (font_size - 2.0)) / 2.0,
            ));
            clan_cursor.font_size = font_size - 2.0;
            clan_cursor.flags |= TEXTFLAG_STOP_AT_END;
            clan_cursor.line_width = clan.w;
            print_cursor_highlighted(
                ui,
                &mut clan_cursor,
                &filter_string,
                &client.clan,
                ColorRgba::new(0.4, 0.4, 1.0, 1.0),
            );

            // flag
            ctx.comps.country_flags().render(
                ui.gfx,
                client.country,
                ColorRgba::new(1.0, 1.0, 1.0, 0.5),
                flag.x,
                flag.y,
                flag.w,
                flag.h,
            );
        }

        let new_selected = list_box.do_end(ui);
        let was_selected = list_box.was_item_selected();
        self.browser.scoreboard_list_box = list_box;
        if was_selected && new_selected >= 0 {
            let selected = &server.clients[new_selected as usize];
            let ignore_clan = ctx.config().cl_friends_ignore_clan != 0;
            {
                let mut friends = ctx.client.friends.borrow_mut();
                if selected.friend_state == FRIEND_PLAYER {
                    friends.remove_friend(&selected.name, &selected.clan, ignore_clan);
                } else {
                    friends.add_friend(&selected.name, &selected.clan, ignore_clan);
                }
            }
            ctx.client.server_browser_update();
        }
    }

    /// `RenderServerbrowserFriends`.
    fn render_serverbrowser_friends(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        view: UiRect,
    ) {
        let font_size = 10.0;
        let spacing_h = 2.0;

        let (list, server_friends) = view.h_split_bottom(70.0);
        let list = list.h_split_top(5.0).1;
        let mut list = list.v_split_left(5.0).1;

        // calculate friends
        // TODO: optimize this
        self.browser.remove_friend = None;
        for v in &mut self.browser.friends {
            v.clear();
        }
        let (num_friends, all_friends) = {
            let f = ctx.client.friends.borrow();
            (f.num_friends(), f.all().to_vec())
        };
        for fi in &all_friends {
            self.browser.friends[FRIEND_OFF].push(FriendItem {
                name: fi.name.clone(),
                clan: fi.clan.clone(),
                server: None,
                friend_state: if fi.name.is_empty() {
                    FRIEND_CLAN
                } else {
                    FRIEND_PLAYER
                },
                is_afk: false,
                skin: String::new(),
                custom_skin_colors: false,
                custom_skin_color_body: 0,
                custom_skin_color_feet: 0,
            });
        }
        let has_friend = self.browser.friends[FRIEND_OFF]
            .iter()
            .any(|f| !f.name.is_empty());
        let has_clan = self.browser.friends[FRIEND_OFF]
            .iter()
            .any(|f| f.name.is_empty());

        let ignore_clan = ctx.config().cl_friends_ignore_clan != 0;
        {
            let sb = ctx.client.server_browser.borrow();
            for server_index in 0..sb.num_servers() {
                let Some(entry) = sb.get(server_index) else {
                    continue;
                };
                if entry.friend_state == FRIEND_NO {
                    continue;
                }

                for client in &entry.clients {
                    if client.friend_state == FRIEND_NO {
                        continue;
                    }

                    let friend_index = if client.friend_state == FRIEND_PLAYER {
                        FRIEND_PLAYER_ON
                    } else {
                        FRIEND_CLAN_ON
                    };
                    self.browser.friends[friend_index].push(FriendItem {
                        name: client.name.clone(),
                        clan: client.clan.clone(),
                        server: Some(FriendServer {
                            server_index: entry.server_index,
                            address: entry.address.clone(),
                            map: entry.map.clone(),
                            game_type: entry.game_type.clone(),
                            community_id: entry.community_id.clone(),
                            latency: entry.latency,
                            latency_is_estimated: entry.latency_is_estimated,
                            location: entry.location,
                        }),
                        friend_state: client.friend_state,
                        is_afk: client.afk,
                        skin: client.skin.clone(),
                        custom_skin_colors: client.custom_skin_colors,
                        custom_skin_color_body: client.custom_skin_color_body,
                        custom_skin_color_feet: client.custom_skin_color_feet,
                    });
                    self.browser.friends[FRIEND_OFF].retain(|f| {
                        !((f.name.is_empty() || f.name == client.name)
                            && ((!f.name.is_empty() && ignore_clan) || f.clan == client.clan))
                    });
                }
            }
        }
        for v in &mut self.browser.friends {
            v.sort_by(|a, b| {
                renet_console::cstr::comp_nocase(a.name.as_bytes(), b.name.as_bytes()).then_with(
                    || renet_console::cstr::comp_nocase(a.clan.as_bytes(), b.clan.as_bytes()),
                )
            });
        }
        for (t, v) in self.browser.friends.iter().enumerate() {
            while self.browser.friend_ids[t].len() < v.len() {
                self.browser.friend_ids[t].push(FriendIds::new());
            }
        }

        // friends list
        let mut scroll = std::mem::take(&mut self.browser.friends_scroll);
        let params = ScrollRegionParams {
            scrollbar_thickness: 16.0,
            scrollbar_margin: 5.0,
            scroll_unit: 80.0,
            force_show_scrollbar: true,
            ..ScrollRegionParams::default()
        };
        scroll.begin(ui, &mut list, Some(&params));

        let render_config = crate::components::map_layers::render_config(ctx);
        let selected_server_index = if self.browser.selected_index >= 0 {
            ctx.client
                .server_browser
                .borrow()
                .sorted_get(self.browser.selected_index as usize)
                .map(|s| s.server_index)
        } else {
            None
        };

        for friend_type in 0..NUM_FRIEND_TYPES {
            // header
            let (header, rest) = list.h_split_top(LISTHEADER_HEIGHT);
            list = rest;
            scroll.add_rect(&header, false);
            let ext_id = self.browser.list_extended_ids[friend_type];
            let hot = ui.ui.hot_item() == Some(ext_id);
            header.draw(
                ui.gfx,
                ColorRgba::new(1.0, 1.0, 1.0, if hot { 0.4 } else { 0.25 }),
                Corners::ALL,
                5.0,
            );
            let (group_icon, group_label) = header.v_split_left(header.h);
            let group_icon = group_icon.margin(2.0);
            ui.text.set_font_preset(FontPreset::IconFont);
            ui.text.set_text_color(if hot {
                DEFAULT_TEXT_COLOR
            } else {
                ColorRgba::new(0.6, 0.6, 0.6, 1.0)
            });
            let icon = if self.browser.list_extended[friend_type] {
                font_icon::SQUARE_MINUS
            } else {
                font_icon::SQUARE_PLUS
            };
            ui.do_label(
                &group_icon,
                icon,
                group_icon.h * FONTMOD_HEIGHT,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
            ui.text.set_text_color(DEFAULT_TEXT_COLOR);
            ui.text.set_font_preset(FontPreset::DefaultFont);
            let count = self.browser.friends[friend_type].len().to_string();
            let buf = match friend_type {
                FRIEND_PLAYER_ON => localize("Online friends (%d)"),
                FRIEND_CLAN_ON => localize("Online clanmates (%d)"),
                _ => localize_ctx("Offline (%d)", "friends (server browser)"),
            }
            .replacen("%d", &count, 1);
            ui.do_label(
                &group_label,
                &buf,
                font_size,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
            if ui.do_button_logic(ext_id, 0, &header, BUTTONFLAG_LEFT) != 0 {
                self.browser.list_extended[friend_type] = !self.browser.list_extended[friend_type];
            }

            // entries
            if self.browser.list_extended[friend_type] {
                for friend_index in 0..self.browser.friends[friend_type].len() {
                    // space
                    {
                        let (space, rest) = list.h_split_top(spacing_h);
                        list = rest;
                        scroll.add_rect(&space, false);
                    }

                    let friend = self.browser.friends[friend_type][friend_index].clone();
                    let ids = self.browser.friend_ids[friend_type][friend_index];
                    let (rect, rest) = list.h_split_top(
                        11.0 + 10.0
                            + 2.0 * 2.0
                            + 1.0
                            + if friend.server.is_none() { 0.0 } else { 10.0 },
                    );
                    list = rest;
                    scroll.add_rect(&rect, false);
                    if scroll.rect_clipped(&rect) {
                        continue;
                    }

                    let hot = ui.ui.hot_item();
                    let inside = hot == Some(ids.list_item)
                        || hot == Some(ids.remove_button)
                        || hot == Some(ids.community_tooltip)
                        || hot == Some(ids.skin_tooltip);
                    let mut button_result =
                        ui.do_button_logic(ids.list_item, 0, &rect, BUTTONFLAG_LEFT);

                    if friend.server.is_some() {
                        ui.do_tooltip(
                            ids.list_item,
                            &rect,
                            &localize("Click to select server. Double click to join your friend."),
                            -1.0,
                        );
                    }

                    // Compare unsorted server id of the friend with the unsorted id of the currently selected server
                    let in_selected_server = selected_server_index.is_some()
                        && friend.server.as_ref().map(|s| s.server_index) == selected_server_index;

                    let color = player_background_color(
                        friend_type == FRIEND_PLAYER_ON,
                        friend_type == FRIEND_CLAN_ON,
                        if friend_type == FRIEND_OFF {
                            true
                        } else {
                            friend.is_afk
                        },
                        in_selected_server,
                        inside,
                    );
                    rect.draw(ui.gfx, color, Corners::ALL, 5.0);
                    let rect = rect.margin(2.0);

                    let remove_button = rect.h_split_top(16.0).0;
                    let remove_button = remove_button.v_split_right(13.0).1;
                    let remove_button =
                        remove_button.h_margin((remove_button.h - remove_button.w) / 2.0);
                    let mut rect = rect.v_split_left(2.0).1;

                    let mut info_label = UiRect::default();
                    if friend.server.is_some() {
                        (rect, info_label) = rect.h_split_bottom(10.0);
                    }
                    let rect = rect.h_split_top(11.0 + 10.0).0;

                    // tee
                    let (skin, rect) = rect.v_split_left(rect.h);
                    let rect = rect.v_split_left(2.0).1;
                    if !friend.skin.is_empty() {
                        let tee_info = Self::get_tee_render_info(
                            ui,
                            ctx,
                            GVec2::new(skin.w, skin.h),
                            &friend.skin,
                            friend.custom_skin_colors,
                            friend.custom_skin_color_body,
                            friend.custom_skin_color_feet,
                        );
                        if let Some(rt) = ctx.media.render_tools.borrow().as_ref() {
                            rt.render_idle_tee_at_center(
                                ui.gfx,
                                &render_config,
                                &tee_info,
                                GVec2::new(skin.x + skin.w / 2.0, skin.y + skin.h * 0.55),
                                if friend.is_afk {
                                    EMOTE_BLINK
                                } else {
                                    EMOTE_NORMAL
                                },
                                GVec2::new(1.0, 0.0),
                                1.0,
                            );
                        }
                        ui.do_button_logic(ids.skin_tooltip, 0, &skin, BUTTONFLAG_NONE);
                        ui.do_tooltip(ids.skin_tooltip, &skin, &friend.skin, -1.0);
                    }
                    let (name_label, clan_label) = rect.h_split_top(11.0);

                    // name
                    ui.do_label(
                        &name_label,
                        &friend.name,
                        font_size - 1.0,
                        TEXTALIGN_ML,
                        &LabelProperties::default(),
                    );

                    // clan
                    ui.do_label(
                        &clan_label,
                        &friend.clan,
                        font_size - 2.0,
                        TEXTALIGN_ML,
                        &LabelProperties::default(),
                    );

                    // server info
                    if let Some(server) = &friend.server {
                        // community icon
                        let community = ctx
                            .client
                            .server_browser
                            .borrow()
                            .community(&server.community_id)
                            .map(|c| (c.id.clone(), c.name.clone()));
                        if let Some((community_id, community_name)) = community
                            && let Some(icon) = self.community_icons.find(&community_id)
                        {
                            let community_icon;
                            (community_icon, info_label) = info_label.v_split_left(21.0);
                            info_label = info_label.v_split_left(2.0).1;
                            crate::components::community_icons::CommunityIcons::render(
                                ui.gfx,
                                icon,
                                community_icon,
                                true,
                            );
                            ui.do_button_logic(
                                ids.community_tooltip,
                                0,
                                &community_icon,
                                BUTTONFLAG_NONE,
                            );
                            ui.do_tooltip(
                                ids.community_tooltip,
                                &community_icon,
                                &community_name,
                                -1.0,
                            );
                        }

                        // server info text
                        let latency = format_serverbrowser_ping(
                            server.latency,
                            server.latency_is_estimated,
                            server.location,
                        );
                        let buf = if !latency.is_empty() {
                            format!("{} | {} | {}", server.map, server.game_type, latency)
                        } else {
                            format!("{} | {}", server.map, server.game_type)
                        };
                        ui.do_label(
                            &info_label,
                            &buf,
                            font_size - 2.0,
                            TEXTALIGN_ML,
                            &LabelProperties::default(),
                        );
                    }

                    // remove button
                    if inside {
                        let hot_remove = ui.ui.hot_item() == Some(ids.remove_button);
                        ui.text.set_text_color(if hot_remove {
                            DEFAULT_TEXT_COLOR
                        } else {
                            ColorRgba::new(0.4, 0.4, 0.4, 1.0)
                        });
                        ui.text.set_font_preset(FontPreset::IconFont);
                        ui.text.set_render_flags(
                            TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                                | TEXT_RENDER_FLAG_NO_X_BEARING
                                | TEXT_RENDER_FLAG_NO_Y_BEARING
                                | TEXT_RENDER_FLAG_NO_OVERSIZE,
                        );
                        ui.do_label(
                            &remove_button,
                            font_icon::TRASH,
                            remove_button.h * FONTMOD_HEIGHT,
                            TEXTALIGN_MC,
                            &LabelProperties::default(),
                        );
                        ui.text.set_render_flags(0);
                        ui.text.set_font_preset(FontPreset::DefaultFont);
                        ui.text.set_text_color(DEFAULT_TEXT_COLOR);
                        if ui.do_button_logic(ids.remove_button, 0, &remove_button, BUTTONFLAG_LEFT)
                            != 0
                        {
                            self.browser.remove_friend = Some((
                                friend.friend_state,
                                friend.name.clone(),
                                friend.clan.clone(),
                            ));
                            button_result = 0;
                        }
                        let tip = if friend.friend_state == FRIEND_PLAYER {
                            localize("Click to remove this player from your friends list.")
                        } else {
                            localize("Click to remove this clan from your friends list.")
                        };
                        ui.do_tooltip(ids.remove_button, &remove_button, &tip, -1.0);
                    }

                    // handle click and double click on item
                    if button_result != 0 {
                        if let Some(server) = &friend.server {
                            ctx.client.config_mut().ui_server_address = server.address.clone();
                            self.browser.should_reveal_selection = true;
                            if button_result == 1 && ui.do_double_click_logic(ids.list_item) {
                                let addr = ctx.config().ui_server_address.clone();
                                self.connect(ui.ui, ctx, &addr);
                            }
                        }
                    }
                }

                // Render empty description
                let text = if friend_type == FRIEND_PLAYER_ON && !has_friend {
                    Some(localize(
                        "Add friends by entering their name below or by clicking their name in the player list.",
                    ))
                } else if friend_type == FRIEND_CLAN_ON && !has_clan {
                    Some(localize(
                        "Add clanmates by entering their clan below and leaving the name blank.",
                    ))
                } else {
                    None
                };
                if let Some(text) = text {
                    let description_margin = 2.0;
                    let bb = ui.text.text_bounding_box(
                        ui.gfx,
                        font_size,
                        &text,
                        None,
                        list.w - 2.0 * description_margin,
                        0.0,
                        0,
                    );
                    let (empty_description, rest) =
                        list.h_split_top(bb.h + 2.0 * description_margin);
                    list = rest;
                    scroll.add_rect(&empty_description, false);
                    let empty_description = empty_description.margin(description_margin);
                    ui.do_label(
                        &empty_description,
                        &text,
                        font_size,
                        TEXTALIGN_ML,
                        &super::render::max_width(empty_description.w),
                    );
                }
            }

            // space
            {
                let (space, rest) = list.h_split_top(spacing_h);
                list = rest;
                scroll.add_rect(&space, false);
            }
        }
        scroll.end(ui);
        self.browser.friends_scroll = scroll;

        if let Some((state, name, clan)) = self.browser.remove_friend.clone() {
            let message = if state == FRIEND_PLAYER {
                localize(
                    "Are you sure that you want to remove the player '%s' from your friends list?",
                )
                .replacen("%s", &name, 1)
            } else {
                localize(
                    "Are you sure that you want to remove the clan '%s' from your friends list?",
                )
                .replacen("%s", &clan, 1)
            };
            let (t, y, n) = (localize("Remove friend"), localize("Yes"), localize("No"));
            self.popup_confirm(
                ui.ui,
                &t,
                &message,
                &y,
                &n,
                PopupCallback::RemoveFriend,
                POPUP_NONE,
                PopupCallback::Default,
                POPUP_NONE,
            );
        }

        // add friend
        if num_friends < renet_engine::friends::MAX_FRIENDS {
            let server_friends = server_friends.margin(5.0);

            let (button, server_friends) = server_friends.h_split_top(18.0);
            let buf = format!("{}:", localize("Name"));
            ui.do_label(
                &button,
                &buf,
                font_size + 2.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
            let button = button.v_split_left(80.0).1;
            let name_input = self.browser.name_input.clone();
            ui.do_edit_box(&name_input, &button, font_size + 2.0, Corners::ALL, &[]);

            let server_friends = server_friends.h_split_top(3.0).1;
            let (button, server_friends) = server_friends.h_split_top(18.0);
            let buf = format!("{}:", localize("Clan"));
            ui.do_label(
                &button,
                &buf,
                font_size + 2.0,
                TEXTALIGN_ML,
                &LabelProperties::default(),
            );
            let button = button.v_split_left(80.0).1;
            let clan_input = self.browser.clan_input.clone();
            ui.do_edit_box(&clan_input, &button, font_size + 2.0, Corners::ALL, &[]);

            let server_friends = server_friends.h_split_top(3.0).1;
            let (button, _) = server_friends.h_split_top(18.0);
            let label = if name_input.is_empty() && !clan_input.is_empty() {
                localize("Add clan")
            } else {
                localize("Add friend")
            };
            let id = self.statics.id("browser_add_friend");
            if self.do_button_menu_simple(ui, id, &label, 0, &button) != 0 {
                let ignore_clan = ctx.config().cl_friends_ignore_clan != 0;
                ctx.client.friends.borrow_mut().add_friend(
                    &name_input.string(),
                    &clan_input.string(),
                    ignore_clan,
                );
                name_input.clear();
                clan_input.clear();
                ctx.client.server_browser_update();
            }
        }
    }

    /// `PopupConfirmRemoveFriend`.
    pub(super) fn popup_confirm_remove_friend(&mut self, ctx: &mut Ctx<'_>) {
        if let Some((state, name, clan)) = self.browser.remove_friend.take() {
            let ignore_clan = ctx.config().cl_friends_ignore_clan != 0;
            ctx.client.friends.borrow_mut().remove_friend(
                if state == FRIEND_PLAYER { &name } else { "" },
                &clan,
                ignore_clan,
            );
            ctx.client.server_browser_update();
        }
    }

    /// `RenderServerbrowserTabBar`.
    fn render_serverbrowser_tab_bar(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        tab_bar: UiRect,
    ) {
        let (filter_tab_button, tab_bar) = tab_bar.v_split_left(tab_bar.w / 3.0);
        let (info_tab_button, friends_tab_button) = tab_bar.v_split_mid(0.0);

        let color_active = ColorRgba::new(0.0, 0.0, 0.0, 0.3);
        let color_inactive = ColorRgba::new(0.0, 0.0, 0.0, 0.15);

        if !ui.ui.is_popup_open() && ui.ui.consume_hotkey(HOTKEY_TAB) {
            let direction = if ui.input.shift_is_pressed() { -1 } else { 1 };
            let cfg = ctx.client.config_mut();
            cfg.ui_toolbox_page =
                (cfg.ui_toolbox_page + NUM_UI_TOOLBOX_PAGES + direction) % NUM_UI_TOOLBOX_PAGES;
        }

        ui.text.set_font_preset(FontPreset::IconFont);
        ui.text.set_render_flags(ICON_FLAGS);

        let page = ctx.config().ui_toolbox_page;
        let tabs = [
            (
                "browser_tab_filter",
                font_icon::LIST_UL,
                UI_TOOLBOX_PAGE_FILTERS,
                filter_tab_button,
                SMALL_TAB_BROWSER_FILTER,
                localize("Server filter"),
            ),
            (
                "browser_tab_info",
                font_icon::INFO,
                UI_TOOLBOX_PAGE_INFO,
                info_tab_button,
                SMALL_TAB_BROWSER_INFO,
                localize("Server info"),
            ),
            (
                "browser_tab_friends",
                font_icon::HEART,
                UI_TOOLBOX_PAGE_FRIENDS,
                friends_tab_button,
                SMALL_TAB_BROWSER_FRIENDS,
                localize("Friends"),
            ),
        ];
        for (key, icon, tab_page, rect, anim_index, tip) in tabs {
            let id = self.statics.id(key);
            let mut anim = self.animators_small_page[anim_index];
            if self.do_button_menu_tab(
                ui,
                id,
                icon,
                page == tab_page,
                &rect,
                Corners::T,
                Some(&mut anim),
                Some(color_inactive),
                Some(color_active),
                None,
                10.0,
            ) != 0
            {
                ctx.client.config_mut().ui_toolbox_page = tab_page;
            }
            self.animators_small_page[anim_index] = anim;
            ui.do_tooltip(id, &rect, &tip, -1.0);
        }

        ui.text.set_render_flags(0);
        ui.text.set_font_preset(FontPreset::DefaultFont);
    }

    /// `RenderServerbrowserToolBox`.
    fn render_serverbrowser_tool_box(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        tool_box: UiRect,
    ) {
        tool_box.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.3), Corners::B, 4.0);

        match ctx.config().ui_toolbox_page {
            UI_TOOLBOX_PAGE_FILTERS => self.render_serverbrowser_filters(ui, ctx, tool_box),
            UI_TOOLBOX_PAGE_INFO => self.render_serverbrowser_info(ui, ctx, tool_box),
            UI_TOOLBOX_PAGE_FRIENDS => self.render_serverbrowser_friends(ui, ctx, tool_box),
            p => panic!("ui_toolbox_page invalid: {p}"),
        }
    }

    /// `DoButton_Favorite`.
    pub fn do_button_favorite(
        &self,
        ui: &mut UiCtx<'_>,
        button_id: UiId,
        parent_id: Option<UiId>,
        checked: bool,
        rect: &UiRect,
    ) -> i32 {
        let hot = ui.ui.hot_item();
        if checked || (parent_id.is_some() && hot == parent_id) || hot == Some(button_id) {
            ui.text.set_font_preset(FontPreset::IconFont);
            ui.text.set_render_flags(ICON_FLAGS);
            let alpha = if hot == Some(button_id) { 0.2 } else { 0.0 };
            ui.text.set_text_color(if checked {
                ColorRgba::new(1.0, 0.85, 0.3, 0.8 + alpha)
            } else {
                ColorRgba::new(0.5, 0.5, 0.5, 0.8 + alpha)
            });
            ui.do_label(
                rect,
                font_icon::STAR,
                12.0,
                TEXTALIGN_MC,
                &super::render::max_width(rect.w),
            );
            ui.text.set_text_color(DEFAULT_TEXT_COLOR);
            ui.text.set_render_flags(0);
            ui.text.set_font_preset(FontPreset::DefaultFont);
        }
        ui.do_button_logic(button_id, 0, rect, BUTTONFLAG_LEFT)
    }

    /// `UpdateCommunityCache`.
    pub fn update_community_cache_impl(&mut self, ctx: &mut Ctx<'_>, force: bool) {
        let ui_page = ctx.config().ui_page;
        let num_fav = ctx
            .client
            .server_browser
            .borrow()
            .favorite_communities()
            .len();
        if (PAGE_FAVORITE_COMMUNITY_1..=PAGE_FAVORITE_COMMUNITY_5).contains(&ui_page)
            && (ui_page - PAGE_FAVORITE_COMMUNITY_1) as usize >= num_fav
        {
            // Reset page to internet when there is no favorite community for this page,
            // i.e. when favorite community is removed via console while the page is open.
            // This also updates the community cache because the page is changed.
            self.set_menu_page(ctx, PAGE_INTERNET);
        } else {
            ctx.client.server_browser_community_cache_update(force);
        }
    }
}

/// Which filter list `RenderServerbrowserDDNetFilter` edits.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FilterKind {
    Communities,
    Countries,
    Types,
}

fn sb_tristate(t: SbTristate) -> Tristate {
    match t {
        SbTristate::None => Tristate::None,
        SbTristate::Some => Tristate::Some,
        SbTristate::All => Tristate::All,
    }
}

/// The `RenderBrowserIcons` lambda.
#[allow(clippy::too_many_arguments)]
fn render_browser_icons(
    ui: &mut UiCtx<'_>,
    el: &UiElement,
    index: usize,
    rect: &UiRect,
    text_color: ColorRgba,
    text_outline_color: ColorRgba,
    text: &str,
    align: i32,
) {
    let font_size = 14.0;
    ui.text.set_font_preset(FontPreset::IconFont);
    ui.text.set_render_flags(ICON_FLAGS);
    ui.text.set_text_color(text_color);
    ui.text.set_text_outline_color(text_outline_color);
    el.with_rect(index, |r: &mut UiElementRect| {
        ui.do_label_streamed(
            r,
            rect,
            text,
            font_size,
            align,
            &LabelProperties::default(),
            None,
            None,
        )
    });
    ui.text.set_text_outline_color(DEFAULT_TEXT_OUTLINE_COLOR);
    ui.text.set_text_color(DEFAULT_TEXT_COLOR);
    ui.text.set_render_flags(0);
    ui.text.set_font_preset(FontPreset::DefaultFont);
}

/// The three streamed labels of a highlighted name or map.
#[allow(clippy::too_many_arguments)]
fn streamed_three(
    ui: &mut UiCtx<'_>,
    el: &UiElement,
    elems: [usize; 3],
    button: &UiRect,
    text: &str,
    start: usize,
    len: usize,
    font_size: f32,
    props: &LabelProperties,
) {
    el.with_rect(elems[0], |r| {
        ui.do_label_streamed(
            r,
            button,
            text,
            font_size,
            TEXTALIGN_ML,
            props,
            Some(start),
            None,
        )
    });
    let c1 = el.with_rect(elems[0], |r| r.cursor.clone());
    ui.text.set_text_color(HIGHLIGHTED_TEXT_COLOR);
    el.with_rect(elems[1], |r| {
        ui.do_label_streamed(
            r,
            button,
            &text[start..],
            font_size,
            TEXTALIGN_ML,
            props,
            Some(len),
            Some(&c1),
        )
    });
    ui.text.set_text_color(DEFAULT_TEXT_COLOR);
    let c2 = el.with_rect(elems[1], |r| r.cursor.clone());
    el.with_rect(elems[2], |r| {
        ui.do_label_streamed(
            r,
            button,
            &text[start + len..],
            font_size,
            TEXTALIGN_ML,
            props,
            None,
            Some(&c2),
        )
    });
}

/// The name and clan of the server info scoreboard, with the quick search
/// match highlighted.
fn print_cursor_highlighted(
    ui: &mut UiCtx<'_>,
    cursor: &mut TextCursor,
    filter_string: &str,
    text: &str,
    color: ColorRgba,
) {
    let highlighted = if filter_string.is_empty() {
        None
    } else {
        print_highlighted(filter_string, text)
    };
    match highlighted {
        Some((start, len)) => {
            ui.text.text_ex(ui.gfx, cursor, text, Some(start));
            ui.text.set_text_color(color);
            ui.text.text_ex(ui.gfx, cursor, &text[start..], Some(len));
            ui.text.set_text_color(DEFAULT_TEXT_COLOR);
            ui.text.text_ex(ui.gfx, cursor, &text[start + len..], None);
        }
        None => ui.text.text_ex(ui.gfx, cursor, text, None),
    }
}

/// `PopupCountrySelection`.
fn popup_country_selection(
    p: &mut CountryPopup,
    ui: &mut UiCtx<'_>,
    view: UiRect,
    active: bool,
) -> PopupResult {
    let num = p.flags.num();
    ensure_ids(&mut p.item_ids, num);
    p.list_box.set_active(active);
    p.list_box.do_start(
        ui,
        50.0,
        num as i32,
        8,
        1,
        -1,
        Some(&view),
        false,
        Corners::ALL,
        false,
    );

    if p.new {
        p.new = false;
        p.list_box.scroll_to_selected();
    }

    for i in 0..num {
        let entry = p.flags.get_by_index(i).clone();

        let item =
            p.list_box
                .do_next_item(ui, p.item_ids[i], entry.country_code == p.selection, 5.0);
        if !item.visible {
            continue;
        }

        let flag_rect = item.rect.margin(5.0);
        let (mut flag_rect, label) = flag_rect.h_split_bottom(12.0);
        let label = label.h_split_top(2.0).1;
        let old_width = flag_rect.w;
        flag_rect.w = flag_rect.h * 2.0;
        flag_rect.x += (old_width - flag_rect.w) / 2.0;
        p.flags.render(
            ui.gfx,
            entry.country_code,
            ColorRgba::new(1.0, 1.0, 1.0, 1.0),
            flag_rect.x,
            flag_rect.y,
            flag_rect.w,
            flag_rect.h,
        );

        ui.do_label(
            &label,
            &entry.country_code_string,
            10.0,
            TEXTALIGN_MC,
            &LabelProperties::default(),
        );
    }

    let new_selected = p.list_box.do_end(ui);
    p.selection = if new_selected >= 0 {
        p.flags.get_by_index(new_selected as usize).country_code
    } else {
        renet_protocol::system::country_code::DEFAULT
    };
    if p.list_box.was_item_selected() || p.list_box.was_item_activated() {
        p.result = Some(p.selection);
        return PopupResult::CloseCurrent;
    }

    PopupResult::KeepOpen
}
