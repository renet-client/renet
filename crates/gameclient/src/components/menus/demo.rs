//! `menus_demo.cpp`: the demo browser (and, below it, the demo player).
//!
//! With the video recorder (`CONF_VIDEORECORDER`, see `renet-video`) the
//! render button, the render popups and "Render cut to video" exist. The
//! "Loading demo files" screen after 500 ms of listing is not drawn.

use renet_demo::{DemoHeader, MapInfo, TimelineMarkers};
use renet_engine::storage::{TYPE_ALL, TYPE_SAVE};
use renet_graphics::{ColorRgba, Corners};
use renet_text::{
    FontPreset, TEXT_RENDER_FLAG_NO_OVERSIZE, TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT,
    TEXT_RENDER_FLAG_NO_X_BEARING, TEXT_RENDER_FLAG_NO_Y_BEARING,
    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH, TEXTALIGN_MC, TEXTALIGN_ML, TEXTALIGN_MR,
};
use renet_ui::{
    HOTKEY_DELETE, HOTKEY_ENTER, HOTKEY_ESCAPE, LabelProperties, LineInput, ListBox, UiCtx, UiId,
    UiRect, font_icon,
};

use super::*;
use crate::component::Ctx;
use crate::localization::{localize, localize_ctx};

const SORT_DEMONAME: i32 = 0;
const SORT_MARKERS: i32 = 1;
const SORT_LENGTH: i32 = 2;
const SORT_DATE: i32 = 3;

const MAX_TIMELINE_MARKERS: i32 = 64;

/// `CDemoItem`.
#[derive(Clone)]
pub struct DemoItem {
    pub filename: String,
    pub name: String,
    pub is_dir: bool,
    pub is_link: bool,
    pub storage_type: i32,
    pub date: i64,
    pub size: i64,
    pub infos_loaded: bool,
    pub valid: bool,
    pub info: DemoHeader,
    pub timeline_markers: TimelineMarkers,
    pub map_info: MapInfo,
    /// The list box item and tooltip id (the item's address).
    pub id: UiId,
}

impl Default for DemoItem {
    fn default() -> Self {
        DemoItem {
            filename: String::new(),
            name: String::new(),
            is_dir: false,
            is_link: false,
            storage_type: 0,
            date: 0,
            size: 0,
            infos_loaded: false,
            valid: false,
            info: zero_header(),
            timeline_markers: TimelineMarkers::default(),
            map_info: MapInfo::default(),
            id: UiId::new_unique(),
        }
    }
}

impl DemoItem {
    pub fn num_markers(&self) -> i32 {
        (u32::from_be_bytes(self.timeline_markers.num_timeline_markers) as i32)
            .clamp(0, MAX_TIMELINE_MARKERS)
    }

    pub fn length(&self) -> i32 {
        u32::from_be_bytes(self.info.length) as i32
    }

    pub fn map_size(&self) -> u32 {
        u32::from_be_bytes(self.info.map_size)
    }

    /// `operator<`.
    fn less(&self, other: &DemoItem, sort: i32, order: bool) -> bool {
        if other.filename == ".." {
            return false;
        }
        if self.filename == ".." {
            return true;
        }
        if self.is_dir && !other.is_dir {
            return true;
        }
        if !self.is_dir && other.is_dir {
            return false;
        }

        let (left, right) = if order { (other, self) } else { (self, other) };

        if sort == SORT_DEMONAME {
            return super::settings_ddnet::str_comp_filenames(&left.filename, &right.filename) < 0;
        }
        if sort == SORT_DATE {
            return left.date < right.date;
        }

        if !other.infos_loaded {
            return self.infos_loaded;
        }
        if !self.infos_loaded {
            return !other.infos_loaded;
        }

        if sort == SORT_MARKERS {
            return left.num_markers() < right.num_markers();
        }
        if sort == SORT_LENGTH {
            return left.length() < right.length();
        }

        // Unknown sort
        true
    }
}

fn zero_header() -> DemoHeader {
    DemoHeader {
        marker: [0; 7],
        version: 0,
        netversion: [0; 64],
        map_name: [0; 64],
        map_size: [0; 4],
        map_crc: [0; 4],
        type_: [0; 8],
        length: [0; 4],
        timestamp: [0; 20],
    }
}

/// C string of a fixed header field.
fn cstr(b: &[u8]) -> String {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..n]).into_owned()
}

/// `str_timestamp_ex(Time, ..., SPACE)` in local time.
pub(super) fn timestamp_space(time: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(time, 0)
        .single()
        .map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

/// The demo browser members of `CMenus` and the statics of its functions.
pub struct DemoBrowserState {
    pub demos: Vec<DemoItem>,
    /// `m_vpFilteredDemos`: indices into `demos`.
    pub filtered: Vec<usize>,
    pub current_demo_folder: String,
    pub current_demo_selection_name: String,
    pub rename_input: LineInput,
    pub slice_input: LineInput,
    /// `m_DemoRenderInput`
    pub render_input: LineInput,
    pub search_input: LineInput,
    pub selected_index: i32,
    pub selected_reveal: bool,
    pub storage_type: i32,
    pub multiple_storages: bool,
    pub list_initialized: bool,
    list_box: ListBox,
    col_ids: [UiId; 11],
    refresh_button: UiId,
    demos_directory_button: UiId,
    play_button: UiId,
    rename_button: UiId,
    render_button: UiId,
    render_abort: UiId,
    render_ok: UiId,
    render_show_chat: UiId,
    render_use_sounds: UiId,
    render_show_hud: UiId,
    render_slow_down: renet_ui::ButtonContainer,
    render_paused: renet_ui::ButtonContainer,
    render_fast_forward: renet_ui::ButtonContainer,
    render_done_folder: UiId,
    render_done_ok: UiId,
    delete_button: UiId,
    rename_abort: UiId,
    rename_ok: UiId,
}

impl Default for DemoBrowserState {
    fn default() -> Self {
        DemoBrowserState {
            demos: Vec::new(),
            filtered: Vec::new(),
            current_demo_folder: "demos".to_owned(),
            current_demo_selection_name: String::new(),
            rename_input: LineInput::with_size(512),
            slice_input: LineInput::with_size(512),
            render_input: LineInput::with_size(512),
            search_input: LineInput::with_size(512),
            selected_index: 0,
            selected_reveal: false,
            storage_type: TYPE_ALL,
            multiple_storages: false,
            list_initialized: false,
            list_box: ListBox::default(),
            col_ids: std::array::from_fn(|_| UiId::new_unique()),
            refresh_button: UiId::new_unique(),
            demos_directory_button: UiId::new_unique(),
            play_button: UiId::new_unique(),
            rename_button: UiId::new_unique(),
            render_button: UiId::new_unique(),
            render_abort: UiId::new_unique(),
            render_ok: UiId::new_unique(),
            render_show_chat: UiId::new_unique(),
            render_use_sounds: UiId::new_unique(),
            render_show_hud: UiId::new_unique(),
            render_slow_down: renet_ui::ButtonContainer::new(),
            render_paused: renet_ui::ButtonContainer::new(),
            render_fast_forward: renet_ui::ButtonContainer::new(),
            render_done_folder: UiId::new_unique(),
            render_done_ok: UiId::new_unique(),
            delete_button: UiId::new_unique(),
            rename_abort: UiId::new_unique(),
            rename_ok: UiId::new_unique(),
        }
    }
}

impl DemoBrowserState {
    fn selected(&self) -> Option<&DemoItem> {
        (self.selected_index >= 0).then(|| &self.demos[self.filtered[self.selected_index as usize]])
    }

    /// `std::stable_sort(m_vDemos)` (the filtered list is rebuilt after).
    fn sort(&mut self, ctx: &Ctx<'_>) {
        let sort = ctx.config().br_demo_sort;
        let order = ctx.config().br_demo_sort_order != 0;
        self.demos.sort_by(|a, b| {
            if a.less(b, sort, order) {
                std::cmp::Ordering::Less
            } else if b.less(a, sort, order) {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        });
    }

    /// `FetchHeader(Item)`.
    fn fetch_header(&mut self, ctx: &Ctx<'_>, index: usize) -> bool {
        let item = &mut self.demos[index];
        if !item.infos_loaded {
            let path = format!("{}/{}", self.current_demo_folder, item.filename);
            let storage = ctx.client.demo_storage();
            match renet_demo::DemoPlayer::get_demo_info(&*storage, &path, item.storage_type) {
                Ok(info) => {
                    item.info = info.header;
                    item.timeline_markers = info.timeline_markers;
                    item.map_info = info.map_info;
                    item.valid = true;
                    use std::io::Seek;
                    let mut file = info.file;
                    item.size = file
                        .seek(std::io::SeekFrom::End(0))
                        .map_or(-1, |l| l as i64);
                }
                Err(_) => {
                    item.valid = false;
                }
            }
            item.infos_loaded = true;
        }
        item.valid
    }

    /// `FetchAllHeaders()`.
    fn fetch_all_headers(&mut self, ctx: &Ctx<'_>) {
        for i in 0..self.demos.len() {
            self.fetch_header(ctx, i);
        }
        self.sort(ctx);
    }

    /// `DemolistPopulate()`.
    pub fn populate(&mut self, ctx: &Ctx<'_>) {
        self.demos.clear();

        let storage = ctx.client.storage.clone();
        let mut num_storages_with_demos = 0;
        for storage_type in TYPE_SAVE..storage.num_paths() {
            if storage.folder_exists("demos", storage_type) {
                num_storages_with_demos += 1;
            }
        }
        self.multiple_storages = num_storages_with_demos > 1;

        if self.current_demo_folder.is_empty() {
            self.demos.push(DemoItem {
                filename: "demos".to_owned(),
                name: localize("All combined"),
                is_dir: true,
                is_link: true,
                storage_type: TYPE_ALL,
                ..DemoItem::default()
            });

            for storage_type in TYPE_SAVE..storage.num_paths() {
                if storage.folder_exists("demos", storage_type) {
                    let name = format!("{}/", storage.get_complete_path(storage_type, "demos"));
                    self.demos.push(DemoItem {
                        filename: "demos".to_owned(),
                        name,
                        is_dir: true,
                        is_link: true,
                        storage_type,
                        ..DemoItem::default()
                    });
                }
            }
        } else {
            let folder = self.current_demo_folder.clone();
            let multiple = self.multiple_storages;
            let mut items = Vec::new();
            storage.list_directory_info(self.storage_type, &folder, &mut |info, is_dir, ty| {
                let name = info.name.as_str();
                if name == "."
                    || (name == ".." && (folder.is_empty() || (!multiple && folder == "demos")))
                    || (!is_dir && !name.ends_with(".demo"))
                {
                    return false;
                }

                let mut item = DemoItem {
                    filename: name.to_owned(),
                    is_dir,
                    storage_type: ty,
                    ..DemoItem::default()
                };
                if is_dir {
                    item.name = format!("{name}/");
                    item.date = 0;
                } else {
                    item.name = name[..name.len() - ".demo".len()].to_owned();
                    item.date = info.time_modified;
                }
                items.push(item);
                false
            });
            self.demos = items;

            // Make sure there is a demo item to navigate back to the parent folder, if the folder contents could not be enumerated.
            if self.demos.is_empty() {
                self.demos.push(DemoItem {
                    filename: "..".to_owned(),
                    name: "../".to_owned(),
                    is_dir: true,
                    storage_type: self.storage_type,
                    ..DemoItem::default()
                });
            }

            if ctx.config().br_demo_fetch_info != 0 {
                self.fetch_all_headers(ctx);
            }

            self.sort(ctx);
        }
        self.refresh_filtered();
    }

    /// `RefreshFilteredDemos()`.
    fn refresh_filtered(&mut self) {
        let search = self.search_input.string().to_owned();
        self.filtered = (0..self.demos.len())
            .filter(|&i| crate::util::str_find_nocase(&self.demos[i].filename, &search))
            .collect();
    }

    /// `DemolistOnUpdate(Reset)`.
    pub fn on_update(&mut self, reset: bool) {
        if reset {
            if self.filtered.is_empty() {
                self.selected_index = -1;
                self.current_demo_selection_name.clear();
            } else {
                self.selected_index = 0;
                self.current_demo_selection_name = self.demos[self.filtered[0]].name.clone();
            }
        } else {
            self.refresh_filtered();

            // search for selected index
            self.selected_index = -1;
            for (i, &d) in self.filtered.iter().enumerate() {
                if self.current_demo_selection_name == self.demos[d].name {
                    self.selected_index = i as i32;
                    break;
                }
            }
        }

        if self.selected_index >= 0 {
            self.selected_reveal = true;
        }
    }

    /// `DemolistSelectNeighbor()`.
    fn select_neighbor(&mut self) {
        let neighbor = if self.selected_index + 1 < self.filtered.len() as i32 {
            self.selected_index + 1
        } else {
            self.selected_index - 1
        };
        self.current_demo_selection_name = if neighbor >= 0 {
            self.demos[self.filtered[neighbor as usize]].name.clone()
        } else {
            String::new()
        };
    }

    fn selected_path(&self) -> (String, i32) {
        let item = self.selected().expect("demo selected");
        (
            format!("{}/{}", self.current_demo_folder, item.filename),
            item.storage_type,
        )
    }
}

impl Menus {
    fn set_icon_mode(ui: &mut UiCtx<'_>, enable: bool) {
        if enable {
            ui.text.set_font_preset(FontPreset::IconFont);
            ui.text.set_render_flags(
                TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                    | TEXT_RENDER_FLAG_NO_X_BEARING
                    | TEXT_RENDER_FLAG_NO_Y_BEARING
                    | TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT
                    | TEXT_RENDER_FLAG_NO_OVERSIZE,
            );
        } else {
            ui.text.set_render_flags(0);
            ui.text.set_font_preset(FontPreset::DefaultFont);
        }
    }

    /// `RenderDemoBrowser`.
    pub(super) fn render_demo_browser(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        ctx.comps
            .menu_background()
            .change_position(crate::components::background::POS_DEMOS);

        main_view.draw(ui.gfx, self.colors.tabbar_active, Corners::B, 10.0);
        let main_view = main_view.margin(10.0);
        let (list_view, buttons_view) = main_view.h_split_bottom(22.0 * 2.0 + 5.0);
        let (list_view, details_view) = list_view.v_split_right(205.0);
        let list_view = list_view.v_split_right(5.0).0;

        let mut st = std::mem::take(&mut self.demo_browser);
        let was_activated = self.render_demo_browser_list(ui, ctx, &mut st, list_view);
        self.render_demo_browser_details(ui, ctx, &mut st, details_view);
        self.render_demo_browser_buttons(ui, ctx, &mut st, buttons_view, was_activated);
        self.demo_browser = st;
    }

    /// `RenderDemoBrowserList`: whether the list box item was activated.
    fn render_demo_browser_list(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        st: &mut DemoBrowserState,
        list_view: UiRect,
    ) -> bool {
        if !st.list_initialized {
            st.populate(ctx);
            st.on_update(true);
            st.list_initialized = true;
        }

        if renet_video::AVAILABLE && !st.render_input.is_empty() {
            if ctx.client.demo_player().error_message().is_empty() {
                self.popup = POPUP_RENDER_DONE;
            } else {
                st.render_input.clear();
            }
        }

        const COL_ICON: i32 = 0;
        const COL_DEMONAME: i32 = 1;
        const COL_MARKERS: i32 = 2;
        const COL_LENGTH: i32 = 3;
        const COL_DATE: i32 = 4;

        // (id, sort, caption, direction, font icon, width, tooltip)
        let cols: [(i32, i32, &str, i32, bool, f32, Option<&str>); 11] = [
            (-1, -1, "", -1, false, 2.0, None),
            (COL_ICON, -1, "", -1, false, LISTHEADER_HEIGHT, None),
            (-1, -1, "", -1, false, 2.0, None),
            (COL_DEMONAME, SORT_DEMONAME, "Demo", 0, false, 0.0, None),
            (-1, -1, "", 1, false, 2.0, None),
            (
                COL_MARKERS,
                SORT_MARKERS,
                font_icon::BOOKMARK,
                1,
                true,
                30.0,
                Some("Markers"),
            ),
            (-1, -1, "", 1, false, 2.0, None),
            (COL_LENGTH, SORT_LENGTH, "Length", 1, false, 75.0, None),
            (-1, -1, "", 1, false, 2.0, None),
            (COL_DATE, SORT_DATE, "Date", 1, false, 150.0, None),
            (
                -1,
                -1,
                "",
                1,
                false,
                st.list_box.scrollbar_width_max(),
                None,
            ),
        ];

        let (mut headers, list_box) = list_view.h_split_top(LISTHEADER_HEIGHT);
        headers.draw(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 0.25), Corners::T, 5.0);
        list_box.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.15), Corners::B, 5.0);

        let mut rects = [UiRect::default(); 11];
        for (i, col) in cols.iter().enumerate() {
            if col.3 == -1 {
                let (r, h) = headers.v_split_left(col.5);
                rects[i] = r;
                headers = h;
            }
        }

        for i in (0..cols.len()).rev() {
            if cols[i].3 == 1 {
                let (h, r) = headers.v_split_right(cols[i].5);
                rects[i] = r;
                headers = h;
            }
        }

        for (i, col) in cols.iter().enumerate() {
            if col.3 == 0 {
                rects[i] = headers;
            }
        }

        for (i, col) in cols.iter().enumerate() {
            if !col.2.is_empty() && col.1 != -1 {
                if col.4 {
                    ui.text.set_font_preset(FontPreset::IconFont);
                    ui.text.set_render_flags(
                        TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                            | TEXT_RENDER_FLAG_NO_X_BEARING
                            | TEXT_RENDER_FLAG_NO_Y_BEARING,
                    );
                }
                let caption = if col.4 {
                    col.2.to_owned()
                } else {
                    localize(col.2)
                };
                // `&Col.m_Id`
                let id = st.col_ids[i];
                let pressed = self.do_button_grid_header(
                    ui,
                    id,
                    &caption,
                    (ctx.config().br_demo_sort == col.1) as i32,
                    &rects[i],
                    if col.4 { TEXTALIGN_MC } else { TEXTALIGN_ML },
                );
                if let Some(tooltip) = col.6 {
                    ui.do_tooltip(id, &rects[i], &localize(tooltip), -1.0);
                }
                if col.4 {
                    ui.text.set_render_flags(0);
                    ui.text.set_font_preset(FontPreset::DefaultFont);
                }
                if pressed != 0 {
                    let cfg = ctx.client.config_mut();
                    if cfg.br_demo_sort == col.1 {
                        cfg.br_demo_sort_order ^= 1;
                    } else {
                        cfg.br_demo_sort_order = 0;
                    }
                    cfg.br_demo_sort = col.1;
                    // Don't rescan in order to keep fetched headers, just resort
                    st.sort(ctx);
                    st.on_update(false);
                }
            }
        }

        if st.selected_reveal {
            st.list_box.scroll_to_selected();
            st.selected_reveal = false;
        }

        st.list_box.do_start(
            ui,
            LISTHEADER_HEIGHT,
            st.filtered.len() as i32,
            1,
            3,
            st.selected_index,
            Some(&list_box),
            false,
            Corners::ALL,
            true,
        );

        for item_index in 0..st.filtered.len() {
            let item = st.demos[st.filtered[item_index]].clone();

            let list_item =
                st.list_box
                    .do_next_item(ui, item.id, item_index as i32 == st.selected_index, 5.0);
            if !list_item.visible {
                continue;
            }

            for (i, col) in cols.iter().enumerate() {
                let button = UiRect {
                    x: rects[i].x,
                    y: list_item.rect.y,
                    h: list_item.rect.h,
                    w: rects[i].w,
                };

                if col.0 == COL_ICON {
                    let button = button.margin(1.0);

                    let icon_type = if item.is_link || item.filename == ".." {
                        font_icon::FOLDER_TREE
                    } else if item.is_dir {
                        font_icon::FOLDER
                    } else {
                        font_icon::FILM
                    };

                    let icon_color = if !item.is_dir && (!item.infos_loaded || !item.valid) {
                        ColorRgba::new(0.6, 0.6, 0.6, 1.0) // not loaded
                    } else {
                        ColorRgba::new(1.0, 1.0, 1.0, 1.0)
                    };

                    ui.text.set_font_preset(FontPreset::IconFont);
                    ui.text.set_text_color(icon_color);
                    ui.text.set_render_flags(
                        TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                            | TEXT_RENDER_FLAG_NO_X_BEARING
                            | TEXT_RENDER_FLAG_NO_Y_BEARING,
                    );
                    ui.do_label(
                        &button,
                        icon_type,
                        12.0,
                        TEXTALIGN_ML,
                        &LabelProperties::default(),
                    );
                    ui.text.set_render_flags(0);
                    ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
                    ui.text.set_font_preset(FontPreset::DefaultFont);
                } else if col.0 == COL_DEMONAME {
                    let props = LabelProperties {
                        max_width: button.w,
                        ellipsis_at_end: true,
                        enable_width_check: false,
                        tooltip_id: Some(item.id),
                        ..LabelProperties::default()
                    };
                    ui.do_label(&button, &item.name, 12.0, TEXTALIGN_ML, &props);
                } else if col.0 == COL_MARKERS && !item.is_dir && item.valid {
                    let buf = item.num_markers().to_string();
                    let button = button.v_margin(4.0);
                    ui.do_label(
                        &button,
                        &buf,
                        12.0,
                        TEXTALIGN_MR,
                        &LabelProperties::default(),
                    );
                } else if col.0 == COL_LENGTH && !item.is_dir && item.valid {
                    let buf = crate::util::str_time(
                        item.length() as i64 * 100,
                        crate::util::TimeFormat::Hours,
                    );
                    let button = button.v_margin(4.0);
                    ui.do_label(
                        &button,
                        &buf,
                        12.0,
                        TEXTALIGN_MR,
                        &LabelProperties::default(),
                    );
                } else if col.0 == COL_DATE && !item.is_dir {
                    let buf = timestamp_space(item.date);
                    let button = button.v_margin(4.0);
                    ui.do_label(
                        &button,
                        &buf,
                        12.0,
                        TEXTALIGN_MR,
                        &LabelProperties::default(),
                    );
                }
            }
        }

        let new_selected = st.list_box.do_end(ui);
        if new_selected != st.selected_index {
            st.selected_index = new_selected;
            if st.selected_index >= 0 {
                st.current_demo_selection_name = st.demos[st.filtered[st.selected_index as usize]]
                    .name
                    .clone();
            }
            st.on_update(false);
        }

        st.list_box.was_item_activated()
    }

    /// `RenderDemoBrowserDetails`.
    fn render_demo_browser_details(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        st: &mut DemoBrowserState,
        details_view: UiRect,
    ) {
        let label = |ui: &mut UiCtx<'_>, r: &UiRect, t: &str, size: f32| {
            ui.do_label(r, t, size, TEXTALIGN_ML, &LabelProperties::default());
        };
        let (header, contents) = details_view.h_split_top(LISTHEADER_HEIGHT);
        contents.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.15), Corners::B, 5.0);
        let mut contents = contents.margin(5.0);

        let font_size = 12.0;
        let item_index = (st.selected_index >= 0).then(|| st.filtered[st.selected_index as usize]);

        header.draw(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 0.25), Corners::T, 5.0);
        let header_label = match item_index {
            None => localize("No demo selected"),
            Some(i) if st.demos[i].filename == ".." => localize("Parent Folder"),
            Some(i) if st.demos[i].is_link => localize("Folder Link"),
            Some(i) if st.demos[i].is_dir => localize("Folder"),
            Some(i) if !st.fetch_header(ctx, i) => localize("Invalid Demo"),
            Some(_) => localize("Demo"),
        };
        ui.do_label(
            &header,
            &header_label,
            font_size + 2.0,
            TEXTALIGN_MC,
            &LabelProperties::default(),
        );

        let Some(item_index) = item_index else {
            return;
        };
        let item = st.demos[item_index].clone();
        if item.is_dir {
            return;
        }

        let row = |contents: &mut UiRect| -> (UiRect, UiRect) {
            let (left, rest) = contents.h_split_top(18.0);
            *contents = rest;
            left.v_split_left(contents.w / 2.0 + 30.0)
        };

        let (left, right) = row(&mut contents);
        label(ui, &left, &localize("Created"), font_size);
        if item.valid {
            label(ui, &right, &localize("Size"), font_size);
        }
        let buf = timestamp_space(item.date);
        let (left, right) = row(&mut contents);
        label(ui, &left, &buf, font_size - 1.0);

        if !item.valid {
            return;
        }

        let demo_size = item.size as f32 / 1024.0;
        let buf = if demo_size > 1024.0 {
            localize("%.2f MiB").replacen("%.2f", &format!("{:.2}", demo_size / 1024.0), 1)
        } else {
            localize("%.2f KiB").replacen("%.2f", &format!("{demo_size:.2}"), 1)
        };
        label(ui, &right, &buf, font_size - 1.0);
        contents = contents.h_split_top(4.0).1;

        let (left, right) = row(&mut contents);
        label(ui, &left, &localize("Type"), font_size);
        label(ui, &right, &localize("Version"), font_size);
        let (left, right) = row(&mut contents);
        label(ui, &left, &cstr(&item.info.type_), font_size - 1.0);
        label(ui, &right, &item.info.version.to_string(), font_size - 1.0);
        contents = contents.h_split_top(4.0).1;

        let (left, right) = row(&mut contents);
        label(ui, &left, &localize("Length"), font_size);
        label(ui, &right, &localize("Markers"), font_size);
        let (left, right) = row(&mut contents);
        let buf = crate::util::str_time(item.length() as i64 * 100, crate::util::TimeFormat::Hours);
        label(ui, &left, &buf, font_size - 1.0);
        label(ui, &right, &item.num_markers().to_string(), font_size - 1.0);
        contents = contents.h_split_top(4.0).1;

        let single = |contents: &mut UiRect| -> UiRect {
            let (left, rest) = contents.h_split_top(18.0);
            *contents = rest;
            left
        };

        let left = single(&mut contents);
        label(ui, &left, &localize("Netversion"), font_size);
        let left = single(&mut contents);
        label(ui, &left, &cstr(&item.info.netversion), font_size - 1.0);
        contents = contents.h_split_top(16.0).1;

        let left = single(&mut contents);
        label(ui, &left, &localize("Map"), font_size);
        let left = single(&mut contents);
        label(ui, &left, &cstr(&item.info.map_name), font_size - 1.0);
        contents = contents.h_split_top(4.0).1;

        let left = single(&mut contents);
        label(ui, &left, &localize("Map size"), font_size);
        let left = single(&mut contents);
        let map_size = item.map_size() as f32 / 1024.0;
        let buf = if map_size == 0.0 {
            localize_ctx("map not included", "Demo details")
        } else if map_size > 1024.0 {
            localize("%.2f MiB").replacen("%.2f", &format!("{:.2}", map_size / 1024.0), 1)
        } else {
            localize("%.2f KiB").replacen("%.2f", &format!("{map_size:.2}"), 1)
        };
        label(ui, &left, &buf, font_size - 1.0);
        contents = contents.h_split_top(4.0).1;

        let left = single(&mut contents);
        if let Some(sha) = item.map_info.sha256 {
            label(ui, &left, "SHA256", font_size);
            let left = single(&mut contents);
            let sha = renet_client::util::sha256_str(&sha);
            let props = LabelProperties {
                max_width: left.w,
                ellipsis_at_end: true,
                enable_width_check: false,
                ..LabelProperties::default()
            };
            ui.do_label(&left, &sha, font_size - 1.0, TEXTALIGN_ML, &props);
        } else {
            label(ui, &left, "CRC32", font_size);
            let left = single(&mut contents);
            label(
                ui,
                &left,
                &format!("{:08x}", item.map_info.crc),
                font_size - 1.0,
            );
        }
    }

    /// `RenderDemoBrowserButtons`.
    fn render_demo_browser_buttons(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        st: &mut DemoBrowserState,
        buttons_view: UiRect,
        was_listbox_item_activated: bool,
    ) {
        use renet_console::keys::{KEY_D, KEY_F5, KEY_P, KEY_R};

        let buttons_view = buttons_view.h_split_top(5.0).1;
        let (button_bar_top, mut button_bar_bottom) = buttons_view.h_split_mid(5.0);

        // quick search
        {
            let (demo_search, _) = button_bar_top.v_split_left(button_bar_bottom.h * 21.0);
            let hotkey_enabled = !ui.ui.is_popup_open() && !ctx.comps.game_console().is_active();
            if ui.do_edit_box_search(&st.search_input, &demo_search, 14.0, hotkey_enabled) {
                st.refresh_filtered();
                st.on_update(false);
            }
        }

        // refresh button
        {
            let (refresh_button, b) = button_bar_bottom.v_split_left(button_bar_bottom.h * 3.0);
            button_bar_bottom = b.v_split_left(b.h / 2.0).1;
            Self::set_icon_mode(ui, true);
            if self.do_button_menu_simple(
                ui,
                st.refresh_button,
                font_icon::ARROW_ROTATE_RIGHT,
                0,
                &refresh_button,
            ) != 0
                || ui.input.key_press(KEY_F5)
                || (ui.input.key_press(KEY_R) && ui.input.modifier_is_pressed())
            {
                Self::set_icon_mode(ui, false);
                st.populate(ctx);
                st.on_update(false);
            }
            Self::set_icon_mode(ui, false);
            ui.do_tooltip(
                st.refresh_button,
                &refresh_button,
                &localize("Refresh the demo list"),
                -1.0,
            );
        }

        // fetch info checkbox
        {
            let (fetch_info, b) = button_bar_bottom.v_split_left(button_bar_bottom.h * 7.0);
            button_bar_bottom = b.v_split_left(b.h / 2.0).1;
            let checked = ctx.config().br_demo_fetch_info != 0;
            if self.do_button_checkbox(
                ui,
                UiId::of(&ctx.config().br_demo_fetch_info),
                &localize("Fetch Info"),
                checked,
                &fetch_info,
            ) != 0
            {
                ctx.client.config_mut().br_demo_fetch_info ^= 1;
                if ctx.config().br_demo_fetch_info != 0 {
                    st.fetch_all_headers(ctx);
                }
            }
        }

        // demos directory button
        if st.selected().is_some_and(|i| i.storage_type != TYPE_ALL) {
            let (button, b) = button_bar_bottom.v_split_left(button_bar_bottom.h * 10.0);
            button_bar_bottom = b.v_split_left(b.h / 2.0).1;
            if self.do_button_menu_simple(
                ui,
                st.demos_directory_button,
                &localize("Demos directory"),
                0,
                &button,
            ) != 0
            {
                let ty = st.selected().map_or(TYPE_SAVE, |i| i.storage_type);
                let folder = if st.current_demo_folder.is_empty() {
                    "demos".to_owned()
                } else {
                    st.current_demo_folder.clone()
                };
                let path = ctx.client.storage.get_complete_path(ty, &folder);
                ctx.client.view_file(&path);
            }
            ui.do_tooltip(
                st.demos_directory_button,
                &button,
                &localize("Open the directory that contains the demo files"),
                -1.0,
            );
        }

        // play/open button
        if st.selected_index >= 0 {
            let (b, play_button) = button_bar_bottom.v_split_right(button_bar_bottom.h * 3.0);
            button_bar_bottom = b.v_split_right(b.h).0;
            Self::set_icon_mode(ui, true);
            let is_dir = st.selected().is_some_and(|i| i.is_dir);
            let activate_selected_item = self.do_button_menu_simple(
                ui,
                st.play_button,
                if is_dir {
                    font_icon::FOLDER_OPEN
                } else {
                    font_icon::PLAY
                },
                0,
                &play_button,
            ) != 0
                || was_listbox_item_activated
                || ui.ui.consume_hotkey(HOTKEY_ENTER)
                || (ui.input.key_press(KEY_P)
                    && !ctx.comps.game_console().is_active()
                    && !st.search_input.is_active());
            Self::set_icon_mode(ui, false);
            let tooltip = if is_dir {
                localize("Open the selected folder")
            } else {
                localize("Play the selected demo")
            };
            ui.do_tooltip(st.play_button, &play_button, &tooltip, -1.0);

            if activate_selected_item {
                if is_dir {
                    // folder
                    st.search_input.clear();
                    let selected = st.selected().expect("selected").clone();
                    let parent_folder = selected.filename == "..";
                    if parent_folder {
                        // parent folder
                        st.current_demo_selection_name = format!(
                            "{}/",
                            renet_client::util::fs_filename(&st.current_demo_folder)
                        );
                        match st.current_demo_folder.rfind(['/', '\\']) {
                            Some(p) => st.current_demo_folder.truncate(p),
                            None => {
                                st.current_demo_folder.clear();
                                if st.storage_type == TYPE_ALL {
                                    // will select first list item
                                    st.current_demo_selection_name.clear();
                                } else {
                                    st.current_demo_selection_name = format!(
                                        "{}/",
                                        ctx.client
                                            .storage
                                            .get_complete_path(st.storage_type, "demos")
                                    );
                                }
                            }
                        }
                    } else {
                        // sub folder
                        if !st.current_demo_folder.is_empty() {
                            st.current_demo_folder.push('/');
                        } else {
                            st.storage_type = selected.storage_type;
                        }
                        st.current_demo_folder.push_str(&selected.filename);
                    }
                    st.populate(ctx);
                    st.on_update(!parent_folder);
                } else {
                    // file
                    let race_minutes = crate::gameclient::current_race_time(ctx) / 60;
                    let confirm_time = ctx.config().cl_confirm_disconnect_time;
                    let (path, ty) = st.selected_path();
                    self.demo_play_target = Some((path, ty));
                    if race_minutes >= confirm_time && confirm_time >= 0 {
                        self.popup_confirm(
                            ui.ui,
                            &localize("Disconnect"),
                            &localize(
                                "Are you sure that you want to disconnect and play this demo?",
                            ),
                            &localize("Yes"),
                            &localize("No"),
                            PopupCallback::PlayDemo,
                            POPUP_NONE,
                            PopupCallback::Default,
                            POPUP_NONE,
                        );
                    } else {
                        self.popup_confirm_play_demo(ctx);
                    }
                    return;
                }
            }
        }

        // Check again if a demo is selected, because it is possible that no demo is selected when the
        // list is refreshed after navigating to the parent folder of a folder that has been deleted.
        if st.selected_index >= 0
            && !st.current_demo_folder.is_empty()
            && let Some(selected) = st.selected().cloned()
        {
            if selected.filename != ".." && selected.storage_type == TYPE_SAVE {
                // rename button
                let (b, rename_button) = button_bar_bottom.v_split_right(button_bar_bottom.h * 3.0);
                button_bar_bottom = b.v_split_right(b.h / 2.0).0;
                Self::set_icon_mode(ui, true);
                if self.do_button_menu_simple(
                    ui,
                    st.rename_button,
                    font_icon::PENCIL,
                    0,
                    &rename_button,
                ) != 0
                {
                    Self::set_icon_mode(ui, false);
                    self.popup = POPUP_RENAME_DEMO;
                    if selected.is_dir {
                        st.rename_input.set(&selected.filename);
                    } else {
                        let (name, _) = split_file_extension(&selected.filename);
                        st.rename_input.set(name);
                    }
                    ui.ui.set_active_item(Some(st.rename_input.id()));
                    return;
                }
                let tooltip = if selected.is_dir {
                    localize("Rename folder")
                } else {
                    localize("Rename demo")
                };
                ui.do_tooltip(st.rename_button, &rename_button, &tooltip, -1.0);

                // delete button
                let (_, delete_button) = button_bar_bottom.v_split_right(button_bar_bottom.h * 3.0);
                if self.do_button_menu_simple(
                    ui,
                    st.delete_button,
                    font_icon::TRASH,
                    0,
                    &delete_button,
                ) != 0
                    || ui.ui.consume_hotkey(HOTKEY_DELETE)
                    || (ui.input.key_press(KEY_D)
                        && !ctx.comps.game_console().is_active()
                        && !st.search_input.is_active())
                {
                    Self::set_icon_mode(ui, false);
                    let msg = if selected.is_dir {
                        localize("Are you sure that you want to delete the folder '%s'?")
                    } else {
                        localize("Are you sure that you want to delete the demo '%s'?")
                    }
                    .replacen("%s", &selected.filename, 1);
                    self.popup_confirm(
                        ui.ui,
                        &if selected.is_dir {
                            localize("Delete folder")
                        } else {
                            localize("Delete demo")
                        },
                        &msg,
                        &localize("Yes"),
                        &localize("No"),
                        if selected.is_dir {
                            PopupCallback::DeleteDemoFolder
                        } else {
                            PopupCallback::DeleteDemo
                        },
                        POPUP_NONE,
                        PopupCallback::Default,
                        POPUP_NONE,
                    );
                    return;
                }
                let tooltip = if selected.is_dir {
                    localize("Delete folder")
                } else {
                    localize("Delete demo")
                };
                ui.do_tooltip(st.delete_button, &delete_button, &tooltip, -1.0);
                Self::set_icon_mode(ui, false);
            }

            // render demo button
            if renet_video::AVAILABLE && !selected.is_dir {
                let (_, render_button) = button_bar_top.v_split_right(button_bar_bottom.h * 3.0);
                Self::set_icon_mode(ui, true);
                if self.do_button_menu_simple(
                    ui,
                    st.render_button,
                    font_icon::VIDEO,
                    0,
                    &render_button,
                ) != 0
                    || (ui.input.key_press(KEY_R)
                        && !ctx.comps.game_console().is_active()
                        && !st.search_input.is_active())
                {
                    Self::set_icon_mode(ui, false);
                    self.popup = POPUP_RENDER_DEMO;
                    self.start_paused = false;
                    let (name, _) = split_file_extension(&selected.filename);
                    st.render_input.set(name);
                    ui.ui.set_active_item(Some(st.render_input.id()));
                    return;
                }
                Self::set_icon_mode(ui, false);
                ui.do_tooltip(
                    st.render_button,
                    &render_button,
                    &localize("Render demo"),
                    -1.0,
                );
            }
        }
    }

    /// `PopupConfirmDemoReplaceVideo()`.
    pub(super) fn popup_confirm_demo_replace_video(&mut self, ctx: &mut Ctx<'_>) {
        let st = &self.demo_browser;
        let path = format!(
            "{}/{}.demo",
            st.current_demo_folder, st.current_demo_selection_name
        );
        let ty = st.storage_type;
        let video_name = st.render_input.string().to_owned();
        let speed = self.speed;
        let start_paused = self.start_paused;
        self.speed = renet_demo::DEMO_SPEED_INDEX_DEFAULT as i32;
        self.start_paused = false;
        self.last_pause_change = -1.0;
        self.last_speed_change = -1.0;
        ctx.cmds.push_top(move |gc, client| {
            let result = client.demo_player_render(gc, &path, ty, &video_name, speed, start_paused);
            let mut ui = gc.media.ui.borrow_mut();
            let menus = gc.comps.menus();
            let Some(m) = menus.as_any_mut().downcast_mut::<Menus>() else {
                return;
            };
            if let Err(e) = result {
                m.demo_browser.render_input.clear();
                m.popup_message_ex(
                    &mut ui,
                    &localize("Error loading demo"),
                    &e,
                    &localize("Ok"),
                    POPUP_NONE,
                );
            }
        });
    }

    /// The `POPUP_RENDER_DEMO` part of `RenderPopupFullscreen`.
    pub(super) fn render_popup_render_demo(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        b: UiRect,
    ) {
        let mut st = std::mem::take(&mut self.demo_browser);
        let b = b.v_margin(60.0);
        let b = b.h_margin(20.0);
        let (b, row) = b.h_split_bottom(24.0);
        let (b, _) = b.h_split_bottom(40.0);
        let row = row.v_margin(40.0);
        let (abort, ok) = row.v_split_mid(40.0);

        if self.do_button_menu_simple(ui, st.render_abort, &localize("Abort"), 0, &abort) != 0
            || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
        {
            st.render_input.clear();
            self.popup = POPUP_NONE;
        }

        if self.do_button_menu_simple(ui, st.render_ok, &localize("Ok"), 0, &ok) != 0
            || ui.ui.consume_hotkey(HOTKEY_ENTER)
        {
            self.popup = POPUP_NONE;
            // render video
            let mut video_path = format!("videos/{}", st.render_input.string());
            if !video_path.ends_with(".mp4") {
                video_path.push_str(".mp4");
            }
            let storage = ctx.client.storage.clone();
            if !renet_client::util::str_valid_filename(&st.render_input.string()) {
                self.popup_message_ex(
                    ui.ui,
                    &localize("Error"),
                    &localize("This name cannot be used for files and folders"),
                    &localize("Ok"),
                    POPUP_RENDER_DEMO,
                );
            } else if storage.folder_exists(&video_path, TYPE_SAVE) {
                self.popup_message_ex(
                    ui.ui,
                    &localize("Error"),
                    &localize("A folder with this name already exists"),
                    &localize("Ok"),
                    POPUP_RENDER_DEMO,
                );
            } else if storage.file_exists(&video_path, TYPE_SAVE) {
                let message = localize("File '%s' already exists, do you want to overwrite it?")
                    .replacen("%s", &st.render_input.string(), 1);
                self.popup_confirm(
                    ui.ui,
                    &localize("Replace video"),
                    &message,
                    &localize("Yes"),
                    &localize("No"),
                    PopupCallback::DemoReplaceVideo,
                    POPUP_NONE,
                    PopupCallback::Default,
                    POPUP_RENDER_DEMO,
                );
            } else {
                self.demo_browser = std::mem::take(&mut st);
                self.popup_confirm_demo_replace_video(ctx);
                st = std::mem::take(&mut self.demo_browser);
            }
        }

        let (b, row) = b.h_split_bottom(20.0);
        let (b, _) = b.h_split_bottom(10.0);
        let (show_chat_checkbox, use_sounds_checkbox) = row.v_split_mid(20.0);

        let show_chat = ctx.config().cl_video_showchat != 0;
        if self.do_button_checkbox(
            ui,
            st.render_show_chat,
            &localize("Show chat"),
            show_chat,
            &show_chat_checkbox,
        ) != 0
        {
            ctx.client.config_mut().cl_video_showchat ^= 1;
        }
        let use_sounds = ctx.config().cl_video_sound_enable != 0;
        if self.do_button_checkbox(
            ui,
            st.render_use_sounds,
            &localize("Use sounds"),
            use_sounds,
            &use_sounds_checkbox,
        ) != 0
        {
            ctx.client.config_mut().cl_video_sound_enable ^= 1;
        }

        let (b, row) = b.h_split_bottom(20.0);
        let (mut row, show_hud_button) = row.v_split_mid(20.0);

        let show_hud = ctx.config().cl_video_showhud != 0;
        if self.do_button_checkbox(
            ui,
            st.render_show_hud,
            &localize("Show ingame HUD"),
            show_hud,
            &show_hud_button,
        ) != 0
        {
            ctx.client.config_mut().cl_video_showhud ^= 1;
        }

        let max_speed = renet_demo::DEMO_SPEEDS.len() as i32 - 1;
        let left = renet_ui::BUTTONFLAG_LEFT;
        // slowdown
        let (slow_down_button, r) = row.v_split_left(20.0);
        row = r.v_split_left(5.0).1;
        if ui.do_button_font_icon(
            &st.render_slow_down,
            font_icon::BACKWARD,
            0,
            &slow_down_button,
            left,
            Corners::ALL,
            true,
            None,
        ) != 0
        {
            self.speed = (self.speed - 1).clamp(0, max_speed);
        }

        // paused
        let (paused_button, r) = row.v_split_left(20.0);
        row = r.v_split_left(5.0).1;
        if ui.do_button_font_icon(
            &st.render_paused,
            font_icon::PAUSE,
            0,
            &paused_button,
            left,
            Corners::ALL,
            true,
            None,
        ) != 0
        {
            self.start_paused ^= true;
        }

        // fastforward
        let (fast_forward_button, r) = row.v_split_left(20.0);
        row = r.v_split_left(8.0).1;
        if ui.do_button_font_icon(
            &st.render_fast_forward,
            font_icon::FORWARD,
            0,
            &fast_forward_button,
            left,
            Corners::ALL,
            true,
            None,
        ) != 0
        {
            self.speed = (self.speed + 1).clamp(0, max_speed);
        }

        // speed meter
        let paused = if self.start_paused {
            localize("(paused)")
        } else {
            String::new()
        };
        let buffer = format!(
            "{}: ×{} {}",
            localize("Speed"),
            format_g(renet_demo::DEMO_SPEEDS[self.speed as usize] as f32),
            paused
        );
        ui.do_label(
            &row,
            &buffer,
            12.8,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );
        let (b, _) = b.h_split_bottom(16.0);
        let (b, row) = b.h_split_bottom(24.0);

        let (label, text_box) = row.v_split_left(110.0);
        let text_box = text_box.v_split_left(10.0).1;
        ui.do_label(
            &label,
            &localize("Video name:"),
            12.8,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );
        ui.do_edit_box(&st.render_input, &text_box, 12.8, Corners::ALL, &[]);

        // Warn about disconnect if online
        if ctx.client.state() == renet_client::ClientState::Online {
            let (b, _) = b.h_split_bottom(10.0);
            let (_, row) = b.h_split_bottom(20.0);
            ui.do_label(
                &row,
                &localize("You will be disconnected from the server."),
                12.8,
                TEXTALIGN_MC,
                &super::render::colored(ColorRgba::new(1.0, 0.0, 0.0, 1.0)),
            );
        }
        self.demo_browser = st;
    }

    /// The `POPUP_RENDER_DONE` part of `RenderPopupFullscreen`.
    pub(super) fn render_popup_render_done(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        b: UiRect,
    ) {
        let storage = ctx.client.storage.clone();
        let save_folder = storage.get_complete_path(TYPE_SAVE, "videos");
        let file_path = format!(
            "{}/{}.mp4",
            save_folder,
            self.demo_browser.render_input.string()
        );

        let (b, _) = b.h_split_bottom(20.0);
        let (b, part) = b.h_split_bottom(24.0);
        let part = part.v_margin(80.0);

        let (open_folder, ok) = part.v_split_mid(0.0);

        let ok = ok.v_margin(20.0);
        let open_folder = open_folder.v_margin(20.0);

        if self.do_button_menu_simple(
            ui,
            self.demo_browser.render_done_folder,
            &localize("Videos directory"),
            0,
            &open_folder,
        ) != 0
        {
            ctx.client.view_file(&save_folder);
        }

        if self.do_button_menu_simple(
            ui,
            self.demo_browser.render_done_ok,
            &localize("Ok"),
            0,
            &ok,
        ) != 0
            || ui.ui.consume_hotkey(HOTKEY_ENTER)
        {
            self.popup = POPUP_NONE;
            self.demo_browser.render_input.clear();
        }

        let (_, part) = b.h_split_bottom(160.0);
        let part = part.v_margin(20.0);

        let buf = localize("Video was saved to '%s'").replacen("%s", &file_path, 1);
        ui.do_label(
            &part,
            &buf,
            18.0,
            renet_text::TEXTALIGN_TL,
            &super::render::max_width(part.w),
        );
    }

    /// `PopupConfirmPlayDemo()`.
    pub(super) fn popup_confirm_play_demo(&mut self, ctx: &mut Ctx<'_>) {
        let Some((path, ty)) = self.demo_play_target.take() else {
            return;
        };
        self.last_pause_change = -1.0;
        self.last_speed_change = -1.0;
        ctx.cmds.push_top(move |gc, client| {
            let result = client.demo_player_play(gc, &path, ty);
            let mut ui = gc.media.ui.borrow_mut();
            let menus = gc.comps.menus();
            let Some(m) = menus.as_any_mut().downcast_mut::<Menus>() else {
                return;
            };
            match result {
                Err(e) => m.popup_message_ex(
                    &mut ui,
                    &localize("Error loading demo"),
                    &e,
                    &localize("Ok"),
                    POPUP_NONE,
                ),
                Ok(()) => ui.set_active_item(None),
            }
        });
    }

    /// `PopupConfirmDeleteDemo()` and `PopupConfirmDeleteFolder()`.
    pub(super) fn popup_confirm_delete_demo(
        &mut self,
        ui: &mut renet_ui::Ui,
        ctx: &mut Ctx<'_>,
        folder: bool,
    ) {
        let mut st = std::mem::take(&mut self.demo_browser);
        if st.selected_index >= 0 {
            let (path, ty) = st.selected_path();
            let filename = st.selected().expect("selected").filename.clone();
            let ok = if folder {
                ctx.client.storage.remove_folder(&path, ty)
            } else {
                ctx.client.storage.remove_file(&path, ty)
            };
            if ok {
                st.select_neighbor();
                st.populate(ctx);
                st.on_update(false);
            } else {
                let error = if folder {
                    localize("Unable to delete the folder '%s'. Make sure it's empty first.")
                } else {
                    localize("Unable to delete the demo '%s'")
                }
                .replacen("%s", &filename, 1);
                self.popup_message_ex(ui, &localize("Error"), &error, &localize("Ok"), POPUP_NONE);
            }
        }
        self.demo_browser = st;
    }

    /// The `POPUP_RENAME_DEMO` title of `RenderPopupFullscreen`.
    pub(super) fn rename_demo_popup_title(&self) -> String {
        let st = &self.demo_browser;
        assert!(
            st.selected_index >= 0,
            "m_DemolistSelectedIndex invalid for POPUP_RENAME_DEMO"
        );
        if st.selected().is_some_and(|i| i.is_dir) {
            localize("Rename folder")
        } else {
            localize("Rename demo")
        }
    }

    /// The `POPUP_RENAME_DEMO` part of `RenderPopupFullscreen`.
    pub(super) fn render_popup_rename_demo(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        b: UiRect,
    ) {
        let mut st = std::mem::take(&mut self.demo_browser);
        let (b, _) = b.h_split_bottom(20.0);
        let (b, part) = b.h_split_bottom(24.0);
        let part = part.v_margin(80.0);

        let (abort, ok) = part.v_split_mid(0.0);

        let ok = ok.v_margin(20.0);
        let abort = abort.v_margin(20.0);

        if self.do_button_menu_simple(ui, st.rename_abort, &localize("Abort"), 0, &abort) != 0
            || ui.ui.consume_hotkey(HOTKEY_ESCAPE)
        {
            self.popup = POPUP_NONE;
        }

        if self.do_button_menu_simple(ui, st.rename_ok, &localize("Ok"), 0, &ok) != 0
            || ui.ui.consume_hotkey(HOTKEY_ENTER)
        {
            self.popup = POPUP_NONE;
            // rename demo
            let selected = st.selected().expect("selected").clone();
            let new_name = st.rename_input.string().to_owned();
            let buf_old = format!("{}/{}", st.current_demo_folder, selected.filename);
            let mut buf_new = format!("{}/{}", st.current_demo_folder, new_name);
            if !selected.is_dir && !buf_new.ends_with(".demo") {
                buf_new.push_str(".demo");
            }

            let storage = ctx.client.storage.clone();
            if buf_old == buf_new {
                // Nothing to rename, also same capitalization
            } else if !renet_client::util::str_valid_filename(&new_name) {
                self.popup_message_ex(
                    ui.ui,
                    &localize("Error"),
                    &localize("This name cannot be used for files and folders"),
                    &localize("Ok"),
                    POPUP_RENAME_DEMO,
                );
            } else if crate::util::str_utf8_comp_nocase_num(
                buf_old.as_bytes(),
                buf_new.as_bytes(),
                usize::MAX,
            ) != 0
                // Allow renaming if it only changes capitalization to support case-insensitive filesystems
                && storage.file_exists(&buf_new, selected.storage_type)
            {
                self.popup_message_ex(
                    ui.ui,
                    &localize("Error"),
                    &localize("A demo with this name already exists"),
                    &localize("Ok"),
                    POPUP_RENAME_DEMO,
                );
            } else if storage.folder_exists(&buf_new, selected.storage_type) {
                self.popup_message_ex(
                    ui.ui,
                    &localize("Error"),
                    &localize("A folder with this name already exists"),
                    &localize("Ok"),
                    POPUP_RENAME_DEMO,
                );
            } else if storage.rename_file(&buf_old, &buf_new, selected.storage_type) {
                st.current_demo_selection_name = if selected.is_dir {
                    new_name.clone()
                } else {
                    split_file_extension(&new_name).0.to_owned()
                };
                st.populate(ctx);
                st.on_update(false);
            } else {
                self.popup_message_ex(
                    ui.ui,
                    &localize("Error"),
                    &if selected.is_dir {
                        localize("Unable to rename the folder")
                    } else {
                        localize("Unable to rename the demo")
                    },
                    &localize("Ok"),
                    POPUP_RENAME_DEMO,
                );
            }
        }

        let (b, _) = b.h_split_bottom(60.0);
        let (_, part) = b.h_split_bottom(24.0);

        let label = part.v_split_left(60.0).1;
        let text_box = label.v_split_left(120.0).1;
        let text_box = text_box.v_split_left(20.0).1;
        let text_box = text_box.v_split_right(60.0).0;
        ui.do_label(
            &label,
            &localize("New name:"),
            18.0,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );
        ui.do_edit_box(&st.rename_input, &text_box, 12.0, Corners::ALL, &[]);
        self.demo_browser = st;
    }
}

/// `fs_split_file_extension`: the name without its last extension, and
/// the extension.
fn split_file_extension(filename: &str) -> (&str, &str) {
    match filename.rfind('.') {
        Some(p) if p > 0 => (&filename[..p], &filename[p + 1..]),
        _ => (filename, ""),
    }
}

// ---------------------------------------------------------------------------
// The demo player (`RenderDemoPlayer`, `RenderDemoPlayerSliceSavePopup`).

pub const DEMOPLAYER_NONE: i32 = 0;
pub const DEMOPLAYER_SLICE_SAVE: i32 = 1;

const DEFAULT_SKIP_DURATION_INDEX: i32 = 3;
const SKIP_DURATIONS_SECONDS: [f32; 9] = [
    0.1,
    0.5,
    1.0,
    5.0,
    10.0,
    30.0,
    60.0,
    5.0 * 60.0,
    10.0 * 60.0,
];
const SKIP_DURATIONS_STRINGS: [&str; 9] = ["0.1", "0.5", "1", "5", "10", "30", "1", "5", "10"];

/// The demo player members of `CMenus` and the statics of its functions.
pub struct DemoPlayerUiState {
    pub demo_player_state: i32,
    pub demo_controls_position_offset: renet_graphics::Vec2,
    paused_before_seeking: bool,
    prev_seek_amount: f32,
    pub skip_duration_index: i32,
    drag_operation: i32,
    drag_initial_mouse: renet_graphics::Vec2,
    drag_id: UiId,
    live_button_id: UiId,
    seek_bar_id: UiId,
    play_pause_button: renet_ui::ButtonContainer,
    reset_button: renet_ui::ButtonContainer,
    time_back_button: renet_ui::ButtonContainer,
    skip_duration_drop_down: renet_ui::DropDownState,
    time_forward_button: renet_ui::ButtonContainer,
    one_tick_back_button: renet_ui::ButtonContainer,
    one_tick_forward_button: renet_ui::ButtonContainer,
    one_marker_back_button: renet_ui::ButtonContainer,
    one_marker_forward_button: renet_ui::ButtonContainer,
    slow_down_button: renet_ui::ButtonContainer,
    speed_up_button: renet_ui::ButtonContainer,
    slice_begin_button: renet_ui::ButtonContainer,
    slice_end_button: renet_ui::ButtonContainer,
    slice_save_button: renet_ui::ButtonContainer,
    exit_button: renet_ui::ButtonContainer,
    keyboard_shortcuts_button: renet_ui::ButtonContainer,
    auto_camera_button: renet_ui::ButtonContainer,
    // RenderDemoPlayerSliceSavePopup
    remove_chat: i32,
    remove_chat_id: UiId,
    /// `s_RenderCut`
    render_cut: i32,
    render_cut_id: UiId,
    slice_abort: UiId,
    slice_ok: UiId,
    message_popup: std::rc::Rc<std::cell::RefCell<renet_ui::MessagePopupContext>>,
    confirm_popup: std::rc::Rc<std::cell::RefCell<renet_ui::ConfirmPopupContext>>,
}

impl Default for DemoPlayerUiState {
    fn default() -> Self {
        let b = renet_ui::ButtonContainer::new;
        DemoPlayerUiState {
            demo_player_state: DEMOPLAYER_NONE,
            demo_controls_position_offset: renet_graphics::Vec2 { x: 0.0, y: 0.0 },
            paused_before_seeking: false,
            prev_seek_amount: 0.0,
            skip_duration_index: DEFAULT_SKIP_DURATION_INDEX,
            drag_operation: 0,
            drag_initial_mouse: renet_graphics::Vec2 { x: 0.0, y: 0.0 },
            drag_id: UiId::new_unique(),
            live_button_id: UiId::new_unique(),
            seek_bar_id: UiId::new_unique(),
            play_pause_button: b(),
            reset_button: b(),
            time_back_button: b(),
            skip_duration_drop_down: renet_ui::DropDownState::new(),
            time_forward_button: b(),
            one_tick_back_button: b(),
            one_tick_forward_button: b(),
            one_marker_back_button: b(),
            one_marker_forward_button: b(),
            slow_down_button: b(),
            speed_up_button: b(),
            slice_begin_button: b(),
            slice_end_button: b(),
            slice_save_button: b(),
            exit_button: b(),
            keyboard_shortcuts_button: b(),
            auto_camera_button: b(),
            remove_chat: 0,
            remove_chat_id: UiId::new_unique(),
            render_cut: 0,
            render_cut_id: UiId::new_unique(),
            slice_abort: UiId::new_unique(),
            slice_ok: UiId::new_unique(),
            message_popup: Default::default(),
            confirm_popup: Default::default(),
        }
    }
}

/// `DemoFilterChat`: whether the message is a chat message to drop.
fn demo_filter_chat(data: &[u8], do_filter_chat: bool) -> bool {
    if !do_filter_chat {
        return false;
    }
    let mut unpacker = renet_shared::packer::Unpacker::new(data);
    let msg = unpacker.get_int();
    let sys = msg & 1;
    let msg = msg >> 1;
    !unpacker.error() && sys == 0 && msg == renet_protocol::game::NETMSGTYPE_SV_CHAT
}

/// `%g` of a demo speed.
fn format_g(v: f32) -> String {
    let d = v as f64;
    let s = format!("{:.5e}", d);
    // six significant digits, trailing zeros removed
    let (mant, exp) = s.split_once('e').expect("exponent");
    let exp: i32 = exp.parse().expect("exponent");
    if (-5..6).contains(&exp) {
        let decimals = (5 - exp).max(0) as usize;
        let t = format!("{d:.decimals$}");
        if t.contains('.') {
            t.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            t
        }
    } else {
        let m = mant.trim_end_matches('0').trim_end_matches('.');
        format!("{m}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
    }
}

/// `CMenus::HandleDemoSeeking` and `DemoSeekTick`, run with the game client.
enum DemoSeek {
    Position(f32, f32),
    Tick(renet_demo::TickOffset),
}

fn demo_seek(ctx: &mut Ctx<'_>, seek: DemoSeek) {
    ctx.cmds.push_top(move |gc, client| {
        if let DemoSeek::Position(..) = seek {
            let mut ctx = gc.ctx(client);
            use crate::component::ComponentId as C;
            ctx.with_component(C::Chat, |c, ctx| {
                if let Some(chat) = c
                    .as_any_mut()
                    .downcast_mut::<crate::components::chat::Chat>()
                {
                    chat.reset(ctx);
                }
            });
            for id in [
                C::DamageInd,
                C::InfoMessages,
                C::Particles,
                C::Sounds,
                C::Scoreboard,
                C::Statboard,
            ] {
                ctx.with_component(id, |c, ctx| c.on_reset(ctx));
            }
        }
        gc.gs.suppress_events = true;
        match seek {
            DemoSeek::Position(position, time) => {
                if time != 0.0 {
                    client.demo_player_mut().seek_time(time);
                } else {
                    client.demo_player_mut().seek_percent(position);
                }
            }
            DemoSeek::Tick(offset) => {
                client.demo_player_mut().seek_tick(offset);
            }
        }
        client.process_demo_events(gc);
        gc.gs.suppress_events = false;
        match seek {
            DemoSeek::Position(position, _) => {
                let info = *client.demo_player().base_info();
                if !info.paused && !info.live_demo && position == 1.0 {
                    client.demo_player_mut().pause();
                }
            }
            DemoSeek::Tick(_) => client.demo_player_mut().pause(),
        }
    });
}

/// `HandleDemoSeeking(PositionToSeek, TimeToSeek)`.
fn handle_demo_seeking(ctx: &mut Ctx<'_>, position_to_seek: f32, time_to_seek: f32) {
    if (0.0..=1.0).contains(&position_to_seek) || time_to_seek != 0.0 {
        demo_seek(ctx, DemoSeek::Position(position_to_seek, time_to_seek));
    }
}

impl Menus {
    /// `RenderDemoPlayer`.
    pub(super) fn render_demo_player(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        use renet_console::keys::*;
        use renet_graphics::QuadItem;

        let mut st = std::mem::take(&mut self.demo_player_ui);
        let info = *ctx.client.demo_player().base_info();
        let current_tick = info.current_tick - info.first_tick;
        let total_ticks = info.last_tick - info.first_tick;

        // When rendering a demo and starting paused, render the pause indicator permanently.
        let video_rendering = renet_video::is_current();
        let initial_video_pause = video_rendering && self.last_pause_change < 0.0 && info.paused;

        let global_time = ctx.client.global_time();
        let update_last_pause_change = |m: &mut Menus| {
            // Immediately hide the pause indicator when unpausing the initial pause when rendering a demo.
            m.last_pause_change = global_time;
        };
        let update_last_speed_change = |m: &mut Menus| {
            m.last_speed_change = global_time;
        };

        // threshold value, accounts for slight inaccuracy when setting demo position
        const THRESHOLD: i32 = 10;
        let find_previous_marker_position = || {
            for i in (0..info.num_timeline_markers).rev() {
                let m = info.timeline_markers[i as usize] - info.first_tick;
                if m < current_tick && (m - current_tick).abs() > THRESHOLD {
                    return m as f32 / total_ticks as f32;
                }
            }
            0.0
        };
        let find_next_marker_position = || {
            for i in 0..info.num_timeline_markers {
                let m = info.timeline_markers[i as usize] - info.first_tick;
                if m > current_tick && (m - current_tick).abs() > THRESHOLD {
                    return m as f32 / total_ticks as f32;
                }
            }
            1.0
        };

        let tick_speed = ctx.client.game_tick_speed();
        let demo_length_seconds = total_ticks as f32 / tick_speed as f32;
        let mut num_duration_labels = 0;
        for (i, &d) in SKIP_DURATIONS_SECONDS.iter().enumerate() {
            if d >= demo_length_seconds {
                break;
            }
            num_duration_labels = i as i32 + 1;
        }
        if num_duration_labels < 2 {
            st.skip_duration_index = 0;
        } else if st.skip_duration_index >= num_duration_labels {
            st.skip_duration_index = num_duration_labels - 1;
        }

        // handle keyboard shortcuts independent of active menu
        let mut position_to_seek = -1.0f32;
        let mut time_to_seek = 0.0f32;
        let mut seek_tick: Option<renet_demo::TickOffset> = None;
        if !ctx.comps.game_console().is_active()
            && st.demo_player_state == DEMOPLAYER_NONE
            && ctx.config().cl_demo_keyboard_shortcuts != 0
            && !ui.ui.is_popup_open()
        {
            // increase/decrease speed
            if !ui.input.modifier_is_pressed()
                && !ui.input.shift_is_pressed()
                && !ui.input.alt_is_pressed()
            {
                if ui.input.key_press(KEY_UP)
                    || (self.menu_active && ui.input.key_press(KEY_MOUSE_WHEEL_UP))
                {
                    ctx.client.demo_player_mut().adjust_speed_index(1);
                    update_last_speed_change(self);
                } else if ui.input.key_press(KEY_DOWN)
                    || (self.menu_active && ui.input.key_press(KEY_MOUSE_WHEEL_DOWN))
                {
                    ctx.client.demo_player_mut().adjust_speed_index(-1);
                    update_last_speed_change(self);
                }
            }

            // pause/unpause
            if ui.input.key_press(KEY_SPACE)
                || ui.input.key_press(KEY_RETURN)
                || ui.input.key_press(KEY_KP_ENTER)
                || ui.input.key_press(KEY_K)
            {
                if info.paused {
                    ctx.client.demo_player_mut().unpause();
                } else {
                    ctx.client.demo_player_mut().pause();
                }
                update_last_pause_change(self);
            }

            // seek backward/forward configured time
            if ui.input.key_press(KEY_LEFT) || ui.input.key_press(KEY_J) {
                if ui.input.modifier_is_pressed() {
                    position_to_seek = find_previous_marker_position();
                } else if ui.input.shift_is_pressed() {
                    if st.skip_duration_index > 0 {
                        st.skip_duration_index -= 1;
                    }
                } else {
                    time_to_seek = -SKIP_DURATIONS_SECONDS[st.skip_duration_index as usize];
                }
            } else if ui.input.key_press(KEY_RIGHT) || ui.input.key_press(KEY_L) {
                if ui.input.modifier_is_pressed() {
                    position_to_seek = find_next_marker_position();
                } else if ui.input.shift_is_pressed() {
                    if st.skip_duration_index < num_duration_labels - 1 {
                        st.skip_duration_index += 1;
                    }
                } else {
                    time_to_seek = SKIP_DURATIONS_SECONDS[st.skip_duration_index as usize];
                }
            }

            // seek to 0-90%
            let seek_percent_keys = [
                KEY_0, KEY_1, KEY_2, KEY_3, KEY_4, KEY_5, KEY_6, KEY_7, KEY_8, KEY_9,
            ];
            for (i, &k) in seek_percent_keys.iter().enumerate() {
                if ui.input.key_press(k) {
                    position_to_seek = i as f32 * 0.1;
                    break;
                }
            }

            // seek to the beginning/end
            if ui.input.key_press(KEY_HOME) {
                position_to_seek = 0.0;
            } else if ui.input.key_press(KEY_END) {
                position_to_seek = 1.0;
            }

            // Advance single frame forward/backward with period/comma key
            if ui.input.key_press(KEY_PERIOD) {
                seek_tick = Some(renet_demo::TickOffset::Next);
            } else if ui.input.key_press(KEY_COMMA) {
                seek_tick = Some(renet_demo::TickOffset::Previous);
            }
        }
        if let Some(t) = seek_tick {
            demo_seek(ctx, DemoSeek::Tick(t));
        }

        const SEEK_BAR_HEIGHT: f32 = 15.0;
        const BUTTONBAR_HEIGHT: f32 = 20.0;
        const NAME_BAR_HEIGHT: f32 = 20.0;
        const MARGINS: f32 = 5.0;
        const TOTAL_HEIGHT: f32 =
            SEEK_BAR_HEIGHT + BUTTONBAR_HEIGHT + NAME_BAR_HEIGHT + MARGINS * 3.0;

        if !self.menu_active {
            // Render pause indicator
            if ctx.config().cl_demo_show_pause != 0
                && (initial_video_pause
                    || (!video_rendering && global_time - self.last_pause_change < 0.5))
            {
                let time = if initial_video_pause {
                    0.5
                } else {
                    (global_time - self.last_pause_change) / 0.5
                };
                let alpha = (if time < 0.5 { time } else { 1.0 - time }) * 2.0;
                if alpha > 0.0 {
                    let mul = |c: ColorRgba| ColorRgba::new(c.r, c.g, c.b, c.a * alpha);
                    ui.text.set_text_color(mul(renet_text::DEFAULT_TEXT_COLOR));
                    ui.text
                        .set_text_outline_color(mul(renet_text::DEFAULT_TEXT_OUTLINE_COLOR));
                    ui.text.set_font_preset(FontPreset::IconFont);
                    ui.text.set_render_flags(
                        TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                            | TEXT_RENDER_FLAG_NO_X_BEARING
                            | TEXT_RENDER_FLAG_NO_Y_BEARING,
                    );
                    let screen = ui.screen();
                    ui.do_label(
                        &screen,
                        if info.paused {
                            font_icon::PAUSE
                        } else {
                            font_icon::PLAY
                        },
                        36.0 + time * 12.0,
                        TEXTALIGN_MC,
                        &LabelProperties::default(),
                    );
                    ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
                    ui.text
                        .set_text_outline_color(renet_text::DEFAULT_TEXT_OUTLINE_COLOR);
                    ui.text.set_font_preset(FontPreset::DefaultFont);
                    ui.text.set_render_flags(0);
                }
            }

            // Render speed info
            if ctx.config().cl_demo_show_speed != 0 && global_time - self.last_speed_change < 1.0 {
                let screen = ui.screen();
                let speed_buf = format!("×{:.2}", info.speed);
                ui.text.text(
                    ui.gfx,
                    120.0,
                    screen.y + screen.h - 120.0 - TOTAL_HEIGHT,
                    60.0,
                    &speed_buf,
                    -1.0,
                );
            }
        } else {
            if self.last_pause_change > 0.0 {
                self.last_pause_change = 0.0;
            }
            if self.last_speed_change > 0.0 {
                self.last_speed_change = 0.0;
            }
        }

        if current_tick == total_ticks {
            ctx.client.demo_player_mut().pause();
            position_to_seek = 0.0;
            update_last_pause_change(self);
        }

        if !self.menu_active {
            handle_demo_seeking(ctx, position_to_seek, time_to_seek);
            self.demo_player_ui = st;
            return;
        }

        let demo_controls = main_view.h_split_bottom(TOTAL_HEIGHT).1;
        let demo_controls = demo_controls.v_split_left(50.0).1;
        let mut demo_controls = demo_controls.v_split_left(600.0).0;
        let demo_controls_original = demo_controls;
        demo_controls.x += st.demo_controls_position_offset.x;
        demo_controls.y += st.demo_controls_position_offset.y;
        let mut corners = Corners::NONE;
        if demo_controls.x > 0.0 && demo_controls.y > 0.0 {
            corners |= Corners::TL;
        }
        if demo_controls.x < main_view.w - demo_controls.w && demo_controls.y > 0.0 {
            corners |= Corners::TR;
        }
        if demo_controls.x > 0.0 && demo_controls.y < main_view.h - demo_controls.h {
            corners |= Corners::BL;
        }
        if demo_controls.x < main_view.w - demo_controls.w
            && demo_controls.y < main_view.h - demo_controls.h
        {
            corners |= Corners::BR;
        }
        demo_controls.draw(ui.gfx, self.colors.tabbar_active, corners, 10.0);
        let demo_controls_drag_rect = demo_controls;

        let demo_controls = demo_controls.margin(5.0);
        let (mut seek_bar, button_bar) = demo_controls.h_split_top(SEEK_BAR_HEIGHT);
        let button_bar = button_bar.h_split_top(MARGINS).1;
        let (mut button_bar, name_bar) = button_bar.h_split_bottom(NAME_BAR_HEIGHT);
        let name_bar = name_bar.h_split_top(4.0).1;

        // handle draggable demo controls
        {
            const OP_NONE: i32 = 0;
            const OP_DRAGGING: i32 = 1;
            const OP_CLICKED: i32 = 2;

            let (result, clicked, abrupted) =
                ui.do_draggable_button_logic(st.drag_id, 8, &demo_controls_drag_rect);
            if result != 0 {
                if st.drag_operation == OP_NONE && result == 1 {
                    st.drag_initial_mouse = ui.ui.mouse_pos();
                    st.drag_operation = OP_CLICKED;
                }

                if clicked || abrupted {
                    st.drag_operation = OP_NONE;
                }

                if st.drag_operation == OP_CLICKED
                    && (ui.ui.mouse_pos() - st.drag_initial_mouse).length() > 5.0
                {
                    st.drag_operation = OP_DRAGGING;
                    st.drag_initial_mouse -= st.demo_controls_position_offset;
                }

                if st.drag_operation == OP_DRAGGING {
                    let mut off = ui.ui.mouse_pos() - st.drag_initial_mouse;
                    off.x = off.x.clamp(
                        -demo_controls_original.x,
                        main_view.w - demo_controls_drag_rect.w - demo_controls_original.x,
                    );
                    off.y = off.y.clamp(
                        -demo_controls_original.y,
                        main_view.h - demo_controls_drag_rect.h - demo_controls_original.y,
                    );
                    st.demo_controls_position_offset = off;
                }
            }
        }

        // Live button
        if info.live_demo {
            let (sb, live_button) = seek_bar.v_split_right(seek_bar.h);
            seek_bar = sb.v_split_right(2.0).0;
            Self::set_icon_mode(ui, true);
            ui.text.set_text_color(if info.live_playback {
                ColorRgba::new(1.0, 0.0, 0.0, 1.0)
            } else {
                ColorRgba::new(0.6, 0.6, 0.6, 1.0)
            });
            ui.do_label(
                &live_button,
                font_icon::CIRCLE,
                24.0,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
            ui.text.set_font_preset(FontPreset::DefaultFont);
            ui.text.set_render_flags(0);
            ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
            if ui.ui.hot_item() == Some(st.live_button_id) {
                live_button.draw(
                    ui.gfx,
                    ColorRgba::new(1.0, 1.0, 1.0, 0.25),
                    Corners::ALL,
                    3.0,
                );
            }
            if ui.do_button_logic(
                st.live_button_id,
                0,
                &live_button,
                renet_ui::BUTTONFLAG_LEFT,
            ) != 0
            {
                position_to_seek = 1.0;
                ctx.client
                    .demo_player_mut()
                    .set_speed_index(renet_demo::DEMO_SPEED_INDEX_DEFAULT as i32);
                update_last_speed_change(self);
            }
            ui.do_tooltip(
                st.live_button_id,
                &live_button,
                &if info.live_playback {
                    localize_ctx("Live", "Demo playback")
                } else {
                    localize_ctx("Go to Live", "Demo playback")
                },
                -1.0,
            );
        }

        // do seekbar
        {
            // draw seek bar
            const ROUNDING: f32 = 5.0;
            seek_bar.draw(
                ui.gfx,
                ColorRgba::new(0.0, 0.0, 0.0, 0.5),
                Corners::ALL,
                ROUNDING,
            );

            // draw filled bar
            let amount = current_tick as f32 / total_ticks as f32;
            let mut filled_bar = seek_bar;
            filled_bar.w = 2.0 * ROUNDING + (filled_bar.w - 2.0 * ROUNDING) * amount;
            filled_bar.draw(
                ui.gfx,
                ColorRgba::new(1.0, 1.0, 1.0, 0.5),
                Corners::ALL,
                ROUNDING,
            );

            let slice_begin = ctx.config().cl_demo_slice_begin;
            let slice_end = ctx.config().cl_demo_slice_end;
            let quad = |ui: &mut UiCtx<'_>, color: ColorRgba, x: f32, w: f32| {
                ui.gfx.texture_clear();
                ui.gfx.quads_begin();
                ui.gfx.set_color(color);
                ui.gfx
                    .quads_draw_tl(&[QuadItem::new(x, seek_bar.y, w, seek_bar.h)]);
                ui.gfx.quads_end();
            };

            // draw highlighting
            if slice_begin != -1 && slice_end != -1 {
                let ratio_begin = (slice_begin - info.first_tick) as f32 / total_ticks as f32;
                let ratio_end = (slice_end - info.first_tick) as f32 / total_ticks as f32;
                let span = ((seek_bar.w - 2.0 * ROUNDING) * ratio_end)
                    - ((seek_bar.w - 2.0 * ROUNDING) * ratio_begin);
                quad(
                    ui,
                    ColorRgba::new(1.0, 0.0, 0.0, 0.25),
                    2.0 * ROUNDING + seek_bar.x + (seek_bar.w - 2.0 * ROUNDING) * ratio_begin,
                    span,
                );
            }

            // draw markers
            for i in 0..info.num_timeline_markers {
                let ratio = (info.timeline_markers[i as usize] - info.first_tick) as f32
                    / total_ticks as f32;
                let px = ui.pixel_size();
                quad(
                    ui,
                    ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                    2.0 * ROUNDING + seek_bar.x + (seek_bar.w - 2.0 * ROUNDING) * ratio,
                    px,
                );
            }

            // draw slice markers
            for tick in [slice_begin, slice_end] {
                if tick != -1 {
                    let ratio = (tick - info.first_tick) as f32 / total_ticks as f32;
                    let px = ui.pixel_size();
                    quad(
                        ui,
                        ColorRgba::new(1.0, 0.0, 0.0, 1.0),
                        2.0 * ROUNDING + seek_bar.x + (seek_bar.w - 2.0 * ROUNDING) * ratio,
                        px,
                    );
                }
            }

            // draw time
            let current_time = crate::util::str_time(
                current_tick as i64 / tick_speed as i64 * 100,
                crate::util::TimeFormat::Hours,
            );
            let total_time = crate::util::str_time(
                total_ticks as i64 / tick_speed as i64 * 100,
                crate::util::TimeFormat::Hours,
            );
            let seek_bar_label = format!("{current_time} / {total_time}");
            ui.do_label(
                &seek_bar,
                &seek_bar_label,
                seek_bar.h * 0.70,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );

            // do the logic
            let seek_bar_id = st.seek_bar_id;
            if ui.ui.check_active_item(seek_bar_id) {
                if !ui.ui.mouse_button(0) {
                    if !st.paused_before_seeking {
                        ctx.client.demo_player_mut().unpause();
                    }
                    ui.ui.set_active_item(None);
                } else {
                    let seek_amount = ((ui.ui.mouse_x() - seek_bar.x - ROUNDING)
                        / (seek_bar.w - 2.0 * ROUNDING))
                        .clamp(0.0, 1.0);
                    if ui.input.shift_is_pressed() {
                        ui.ui.set_mouse_slow(true);
                    }
                    if (st.prev_seek_amount - seek_amount).abs() >= 0.0001 {
                        st.prev_seek_amount = seek_amount;
                        position_to_seek = seek_amount;
                    }
                }
            } else if ui.ui.hot_item() == Some(seek_bar_id) && ui.ui.mouse_button(0) {
                st.prev_seek_amount = -1.0;
                st.paused_before_seeking = info.paused;
                if !info.paused {
                    ctx.client.demo_player_mut().pause();
                }
                ui.ui.set_active_item(Some(seek_bar_id));
            }

            if ui.ui.mouse_inside(&seek_bar) && !ui.ui.mouse_button(0) {
                ui.ui.set_hot_item(Some(seek_bar_id));
            }

            if ui.ui.hot_item() == Some(seek_bar_id) {
                let hovered_tick = (((ui.ui.mouse_x() - seek_bar.x - ROUNDING)
                    / (seek_bar.w - 2.0 * ROUNDING))
                    .clamp(0.0, 1.0)
                    * total_ticks as f32) as i32;
                let hovered_time = crate::util::str_time(
                    hovered_tick as i64 / tick_speed as i64 * 100,
                    crate::util::TimeFormat::Hours,
                );
                ui.do_tooltip(seek_bar_id, &seek_bar, &hovered_time, -1.0);
            }
        }

        let mut increase_demo_speed = false;
        let mut decrease_demo_speed = false;
        let left = renet_ui::BUTTONFLAG_LEFT;

        let next_button = |button_bar: &mut UiRect, margin: f32| -> UiRect {
            if margin > 0.0 {
                *button_bar = button_bar.v_split_left(margin).1;
            }
            let (button, rest) = button_bar.v_split_left(BUTTONBAR_HEIGHT);
            *button_bar = rest;
            button
        };

        // combined play and pause button
        let button = next_button(&mut button_bar, 0.0);
        if ui.do_button_font_icon(
            &st.play_pause_button,
            if info.paused {
                font_icon::PLAY
            } else {
                font_icon::PAUSE
            },
            0,
            &button,
            left,
            Corners::ALL,
            true,
            None,
        ) != 0
        {
            if info.paused {
                ctx.client.demo_player_mut().unpause();
            } else {
                ctx.client.demo_player_mut().pause();
            }
            update_last_pause_change(self);
        }
        ui.do_tooltip(
            st.play_pause_button.id(),
            &button,
            &if info.paused {
                localize("Play the current demo")
            } else {
                localize("Pause the current demo")
            },
            -1.0,
        );

        macro_rules! icon_button {
            ($bc:expr, $icon:expr, $margin:expr, $tooltip:expr) => {{
                let button = next_button(&mut button_bar, $margin);
                let pressed =
                    ui.do_button_font_icon(&$bc, $icon, 0, &button, left, Corners::ALL, true, None)
                        != 0;
                ui.do_tooltip($bc.id(), &button, &localize($tooltip), -1.0);
                pressed
            }};
        }

        // stop button
        if icon_button!(
            st.reset_button,
            font_icon::STOP,
            MARGINS,
            "Stop the current demo"
        ) {
            ctx.client.demo_player_mut().pause();
            position_to_seek = 0.0;
        }

        // skip time back
        if icon_button!(
            st.time_back_button,
            font_icon::BACKWARD,
            MARGINS + 10.0,
            "Go back the specified duration"
        ) {
            time_to_seek = -SKIP_DURATIONS_SECONDS[st.skip_duration_index as usize];
        }

        // skip time dropdown
        if num_duration_labels >= 2 {
            button_bar = button_bar.v_split_left(MARGINS).1;
            let (button, rest) = button_bar.v_split_left(4.0 * BUTTONBAR_HEIGHT);
            button_bar = rest;

            let duration_names: Vec<String> = (0..num_duration_labels as usize)
                .map(|i| {
                    if SKIP_DURATIONS_SECONDS[i] >= 60.0 {
                        localize_ctx("%s min.", "Demo player duration")
                    } else {
                        localize_ctx("%s sec.", "Demo player duration")
                    }
                    .replacen("%s", SKIP_DURATIONS_STRINGS[i], 1)
                })
                .collect();
            let names: Vec<&str> = duration_names.iter().map(String::as_str).collect();
            st.skip_duration_index = ui.do_drop_down(
                &button,
                st.skip_duration_index,
                &names,
                &mut st.skip_duration_drop_down,
            );
            ui.do_tooltip(
                st.skip_duration_drop_down.button_container.id(),
                &button,
                &localize("Change the skip duration"),
                -1.0,
            );
        }

        // skip time forward
        if icon_button!(
            st.time_forward_button,
            font_icon::FORWARD,
            MARGINS,
            "Go forward the specified duration"
        ) {
            time_to_seek = SKIP_DURATIONS_SECONDS[st.skip_duration_index as usize];
        }

        // one tick back
        if icon_button!(
            st.one_tick_back_button,
            font_icon::BACKWARD_STEP,
            MARGINS + 10.0,
            "Go back one tick"
        ) {
            demo_seek(ctx, DemoSeek::Tick(renet_demo::TickOffset::Previous));
        }

        // one tick forward
        if icon_button!(
            st.one_tick_forward_button,
            font_icon::FORWARD_STEP,
            MARGINS,
            "Go forward one tick"
        ) {
            demo_seek(ctx, DemoSeek::Tick(renet_demo::TickOffset::Next));
        }

        // one marker back
        if icon_button!(
            st.one_marker_back_button,
            font_icon::BACKWARD_FAST,
            MARGINS + 10.0,
            "Go back one marker"
        ) {
            position_to_seek = find_previous_marker_position();
        }

        // one marker forward
        if icon_button!(
            st.one_marker_forward_button,
            font_icon::FORWARD_FAST,
            MARGINS,
            "Go forward one marker"
        ) {
            position_to_seek = find_next_marker_position();
        }

        // slowdown
        if icon_button!(
            st.slow_down_button,
            font_icon::CHEVRON_DOWN,
            MARGINS + 10.0,
            "Slow down the demo"
        ) {
            decrease_demo_speed = true;
        }

        // fastforward
        if icon_button!(
            st.speed_up_button,
            font_icon::CHEVRON_UP,
            MARGINS,
            "Speed up the demo"
        ) {
            increase_demo_speed = true;
        }
        let button_h = BUTTONBAR_HEIGHT;

        // speed meter
        let (speed_bar, rest) = button_bar.v_split_left(MARGINS * 12.0);
        button_bar = rest;
        let buffer = format!("×{}", format_g(info.speed));
        ui.do_label(
            &speed_bar,
            &buffer,
            button_h * 0.7,
            TEXTALIGN_MC,
            &LabelProperties::default(),
        );

        let left_right = renet_ui::BUTTONFLAG_LEFT | renet_ui::BUTTONFLAG_RIGHT;

        // slice begin button
        let button = next_button(&mut button_bar, 0.0);
        let slice_begin_button_result = ui.do_button_font_icon(
            &st.slice_begin_button,
            font_icon::RIGHT_FROM_BRACKET,
            0,
            &button,
            left_right,
            Corners::ALL,
            true,
            None,
        );
        if slice_begin_button_result == 1 {
            ctx.client.demo_slice_begin();
            if current_tick > ctx.config().cl_demo_slice_end - info.first_tick {
                ctx.client.config_mut().cl_demo_slice_end = -1;
            }
        } else if slice_begin_button_result == 2 {
            ctx.client.config_mut().cl_demo_slice_begin = -1;
        }
        ui.do_tooltip(
            st.slice_begin_button.id(),
            &button,
            &localize("Mark the beginning of a cut (right click to reset)"),
            -1.0,
        );

        // slice end button
        let button = next_button(&mut button_bar, MARGINS);
        let slice_end_button_result = ui.do_button_font_icon(
            &st.slice_end_button,
            font_icon::RIGHT_TO_BRACKET,
            0,
            &button,
            left_right,
            Corners::ALL,
            true,
            None,
        );
        if slice_end_button_result == 1 {
            ctx.client.demo_slice_end();
            if current_tick < ctx.config().cl_demo_slice_begin - info.first_tick {
                ctx.client.config_mut().cl_demo_slice_begin = -1;
            }
        } else if slice_end_button_result == 2 {
            ctx.client.config_mut().cl_demo_slice_end = -1;
        }
        ui.do_tooltip(
            st.slice_end_button.id(),
            &button,
            &localize("Mark the end of a cut (right click to reset)"),
            -1.0,
        );

        // slice save button
        let slice_enabled = !renet_video::is_current();
        let button = next_button(&mut button_bar, MARGINS);
        if ui.do_button_font_icon(
            &st.slice_save_button,
            font_icon::ARROW_UP_RIGHT_FROM_SQUARE,
            0,
            &button,
            left,
            Corners::ALL,
            slice_enabled,
            None,
        ) != 0
            && slice_enabled
        {
            let demo_name = ctx.client.demo_player().get_demo_name();
            self.demo_browser.slice_input.set(&demo_name);
            ui.ui
                .set_active_item(Some(self.demo_browser.slice_input.id()));
            st.demo_player_state = DEMOPLAYER_SLICE_SAVE;
        }
        ui.do_tooltip(
            st.slice_save_button.id(),
            &button,
            &localize("Export cut as a separate demo"),
            -1.0,
        );

        // close button
        let (bb, button) = button_bar.v_split_right(BUTTONBAR_HEIGHT);
        button_bar = bb;
        if ui.do_button_font_icon(
            &st.exit_button,
            font_icon::XMARK,
            0,
            &button,
            left,
            Corners::ALL,
            true,
            None,
        ) != 0
            || (ui.input.key_press(KEY_C)
                && !ctx.comps.game_console().is_active()
                && st.demo_player_state == DEMOPLAYER_NONE)
        {
            self.pending.push(Pending::Disconnect);
            self.set_menu_page(ctx, PAGE_DEMOS);
            self.demo_browser.on_update(false);
        }
        ui.do_tooltip(
            st.exit_button.id(),
            &button,
            &localize("Close the demo player"),
            -1.0,
        );

        // toggle keyboard shortcuts button
        button_bar = button_bar.v_split_right(MARGINS).0;
        let (bb, button) = button_bar.v_split_right(BUTTONBAR_HEIGHT);
        button_bar = bb;
        if ui.do_button_font_icon(
            &st.keyboard_shortcuts_button,
            font_icon::KEYBOARD,
            0,
            &button,
            left,
            Corners::ALL,
            ctx.config().cl_demo_keyboard_shortcuts != 0,
            None,
        ) != 0
        {
            ctx.client.config_mut().cl_demo_keyboard_shortcuts ^= 1;
        }
        ui.do_tooltip(
            st.keyboard_shortcuts_button.id(),
            &button,
            &localize("Toggle keyboard shortcuts"),
            -1.0,
        );

        // auto camera button (only available when it is possible to use)
        let env = crate::components::camera::CameraEnv::from_ctx_with_tile_buffering(
            ctx,
            ui.gfx.is_tile_buffering_enabled(),
        );
        let cfg = ctx.config().clone();
        if ctx.comps.camera().can_use_auto_spec_camera(&cfg, &env) {
            button_bar = button_bar.v_split_right(MARGINS).0;
            let (_bb, button) = button_bar.v_split_right(BUTTONBAR_HEIGHT);
            let auto = ctx.comps.camera().auto_spec_camera;
            if ui.do_button_font_icon(
                &st.auto_camera_button,
                font_icon::CAMERA,
                0,
                &button,
                left,
                Corners::ALL,
                auto,
                None,
            ) != 0
            {
                let camera = ctx.comps.camera();
                camera.auto_spec_camera = !camera.auto_spec_camera;
            }
            ui.do_tooltip(
                st.auto_camera_button.id(),
                &button,
                &localize("Toggle auto camera"),
                -1.0,
            );
        }

        // demo name
        let demo_name = ctx.client.demo_player().get_demo_name();
        let buf = localize("Demofile: %s").replacen("%s", &demo_name, 1);
        let props = LabelProperties {
            max_width: name_bar.w,
            ellipsis_at_end: true,
            enable_width_check: false,
            ..LabelProperties::default()
        };
        ui.do_label(&name_bar, &buf, button_h * 0.5, TEXTALIGN_ML, &props);

        if increase_demo_speed {
            ctx.client.demo_player_mut().adjust_speed_index(1);
            update_last_speed_change(self);
        } else if decrease_demo_speed {
            ctx.client.demo_player_mut().adjust_speed_index(-1);
            update_last_speed_change(self);
        }

        handle_demo_seeking(ctx, position_to_seek, time_to_seek);

        // render popups
        if st.demo_player_state != DEMOPLAYER_NONE {
            // prevent element under the active popup from being activated
            ui.ui.set_hot_item(None);
        }
        if st.demo_player_state == DEMOPLAYER_SLICE_SAVE {
            self.render_demo_player_slice_save_popup(ui, ctx, &mut st, main_view);
        }
        self.demo_player_ui = st;
    }

    /// `RenderDemoPlayerSliceSavePopup`.
    fn render_demo_player_slice_save_popup(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        st: &mut DemoPlayerUiState,
        main_view: UiRect,
    ) {
        use renet_ui::ConfirmationResult;

        let info = *ctx.client.demo_player().base_info();
        let tick_speed = ctx.client.game_tick_speed() as i64;

        let b = main_view.margin(150.0);

        // background
        b.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.5),
            Corners::ALL,
            15.0,
        );
        let b = b.margin(24.0);

        // title
        let (title, b) = b.h_split_top(24.0);
        let b = b.h_split_top(20.0).1;
        ui.do_label(
            &title,
            &localize("Export demo cut"),
            24.0,
            TEXTALIGN_MC,
            &LabelProperties::default(),
        );

        // slice times
        let (slice_times_bar, b) = b.h_split_top(24.0);
        let (slice_interval, slice_length) = slice_times_bar.v_split_mid(40.0);
        let b = b.h_split_top(20.0).1;
        let slice_begin = ctx.config().cl_demo_slice_begin;
        let slice_end = ctx.config().cl_demo_slice_end;
        let real_slice_begin: i64 = if slice_begin == -1 {
            0
        } else {
            (slice_begin - info.first_tick) as i64
        };
        let real_slice_end: i64 = (if slice_end == -1 {
            info.last_tick
        } else {
            slice_end
        } - info.first_tick) as i64;
        let fmt =
            |t: i64| crate::util::str_time(t / tick_speed * 100, crate::util::TimeFormat::Hours);
        let buf = format!(
            "{}: {} – {}",
            localize("Cut interval"),
            fmt(real_slice_begin),
            fmt(real_slice_end)
        );
        ui.do_label(
            &slice_interval,
            &buf,
            18.0,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );
        let buf = format!(
            "{}: {}",
            localize("Cut length"),
            fmt(real_slice_end - real_slice_begin)
        );
        ui.do_label(
            &slice_length,
            &buf,
            18.0,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );

        // file name
        let (name_label, b) = b.h_split_top(24.0);
        let b = b.h_split_top(20.0).1;
        let (name_label, name_box) = name_label.v_split_left(150.0);
        let name_box = name_box.v_split_left(20.0).1;
        ui.do_label(
            &name_label,
            &localize("New name:"),
            18.0,
            TEXTALIGN_ML,
            &LabelProperties::default(),
        );
        ui.do_edit_box(
            &self.demo_browser.slice_input,
            &name_box,
            12.0,
            Corners::ALL,
            &[],
        );

        // remove chat checkbox
        let (check_box_bar, b) = b.h_split_top(24.0);
        let b = b.h_split_top(20.0).1;
        let (remove_chat_check_box, render_cut_check_box) = check_box_bar.v_split_mid(40.0);
        if self.do_button_checkbox(
            ui,
            st.remove_chat_id,
            &localize("Remove chat"),
            st.remove_chat != 0,
            &remove_chat_check_box,
        ) != 0
        {
            st.remove_chat ^= 1;
        }
        if renet_video::AVAILABLE
            && self.do_button_checkbox(
                ui,
                st.render_cut_id,
                &localize("Render cut to video"),
                st.render_cut != 0,
                &render_cut_check_box,
            ) != 0
        {
            st.render_cut ^= 1;
        }

        // buttons
        let (_, button_bar) = b.h_split_bottom(24.0);
        let (abort_button, ok_button) = button_bar.v_split_mid(40.0);

        if self.do_button_menu_simple(ui, st.slice_abort, &localize("Abort"), 0, &abort_button) != 0
            || (!ui.ui.is_popup_open() && ui.ui.consume_hotkey(HOTKEY_ESCAPE))
        {
            st.demo_player_state = DEMOPLAYER_NONE;
        }

        if self.do_button_menu_simple(ui, st.slice_ok, &localize("Ok"), 0, &ok_button) != 0
            || (!ui.ui.is_popup_open() && ui.ui.consume_hotkey(HOTKEY_ENTER))
        {
            let current = self.demo_browser.slice_input.string().to_owned();
            if current.ends_with(".demo") {
                let name = split_file_extension(&current).0.to_owned();
                self.demo_browser.slice_input.set(&name);
            }

            let demo_name = ctx.client.demo_player().get_demo_name();
            let slice_name = self.demo_browser.slice_input.string().to_owned();
            let mouse_x = ui.ui.mouse_x();
            if demo_name == slice_name {
                {
                    let mut m = st.message_popup.borrow_mut();
                    m.error_color();
                    m.message = localize("Please use a different filename");
                }
                ui.show_popup_message(mouse_x, ok_button.y + ok_button.h + 5.0, &st.message_popup);
            } else if !renet_client::util::str_valid_filename(&slice_name) {
                {
                    let mut m = st.message_popup.borrow_mut();
                    m.error_color();
                    m.message = localize("This name cannot be used for files and folders");
                }
                ui.show_popup_message(mouse_x, ok_button.y + ok_button.h + 5.0, &st.message_popup);
            } else {
                let path = format!(
                    "{}/{}.demo",
                    self.demo_browser.current_demo_folder, slice_name
                );
                if ctx.client.storage.file_exists(&path, TYPE_SAVE) {
                    {
                        let mut c = st.confirm_popup.borrow_mut();
                        c.reset();
                        c.yes_no_buttons(localize);
                        c.message = localize("File already exists, do you want to overwrite it?");
                    }
                    ui.show_popup_confirm(
                        mouse_x,
                        ok_button.y + ok_button.h + 5.0,
                        &st.confirm_popup,
                    );
                } else {
                    st.confirm_popup.borrow_mut().result = ConfirmationResult::Confirmed;
                }
            }
        }

        let result = st.confirm_popup.borrow().result;
        if result == ConfirmationResult::Confirmed {
            let slice_name = self.demo_browser.slice_input.string().to_owned();
            let path = format!(
                "{}/{}.demo",
                self.demo_browser.current_demo_folder, slice_name
            );
            let mut sel = slice_name.clone();
            if sel.ends_with(".demo") {
                sel.truncate(sel.len() - ".demo".len());
            }
            self.demo_browser.current_demo_selection_name = sel;

            let remove_chat = st.remove_chat != 0;
            ctx.client.demo_slice(
                &path,
                Some(Box::new(move |data: &[u8]| {
                    demo_filter_chat(data, remove_chat)
                })),
            );
            let mut browser = std::mem::take(&mut self.demo_browser);
            browser.populate(ctx);
            browser.on_update(false);
            self.demo_browser = browser;
            st.demo_player_state = DEMOPLAYER_NONE;
            if renet_video::AVAILABLE && st.render_cut != 0 {
                self.popup = POPUP_RENDER_DEMO;
                self.start_paused = false;
                let name = self.demo_browser.current_demo_selection_name.clone();
                self.demo_browser.render_input.set(&name);
                ui.ui
                    .set_active_item(Some(self.demo_browser.render_input.id()));
                let ty = self.demo_browser.storage_type;
                if ty != TYPE_ALL && ty != TYPE_SAVE {
                    // Select a storage type containing the sliced demo
                    self.demo_browser.storage_type = TYPE_ALL;
                }
            }
        }
        if result != ConfirmationResult::Unset {
            st.confirm_popup.borrow_mut().reset();
        }
    }
}

/// `ConchainDemoPlay` and `ConchainDemoSpeed`.
pub(super) fn register_demo_chains(ctx: &mut Ctx<'_>) {
    fn menus(ctx: &mut Ctx<'_>, f: impl FnOnce(&mut Menus, f32)) {
        let time = ctx.client.global_time();
        if let Some(m) = ctx.comps.menus().as_any_mut().downcast_mut::<Menus>() {
            f(m, time);
        }
    }
    ctx.chain_before("demo_play", |_c, _r| {
        Some(Box::new(|ctx: &mut Ctx<'_>| {
            menus(ctx, |m, time| m.last_pause_change = time)
        }))
    });
    ctx.chain_before("demo_speed", |_c, r| {
        (r.num_arguments() == 1).then(|| {
            Box::new(|ctx: &mut Ctx<'_>| menus(ctx, |m, time| m.last_speed_change = time))
                as Box<dyn FnOnce(&mut Ctx<'_>)>
        })
    });
}
