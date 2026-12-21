//! Port of `file_browser.{h,cpp}` (`CFileBrowser`) and of the editor's
//! file dialog callbacks (`CallbackOpenMap`, `CallbackSaveMap`, ...).

use renet_console::keys::{KEY_F, KEY_F5, KEY_R};
use renet_engine::storage::{TYPE_ALL, TYPE_SAVE};
use renet_graphics::{ColorRgba, Corners, QuadItem, TextureHandle};
use renet_text::{
    FontPreset, TEXT_RENDER_FLAG_NO_X_BEARING, TEXT_RENDER_FLAG_NO_Y_BEARING,
    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH, TEXTALIGN_MC, TEXTALIGN_ML, TEXTALIGN_MR, TEXTALIGN_TL,
};
use renet_ui::{
    BUTTONFLAG_LEFT, HOTKEY_DELETE, HOTKEY_ENTER, HOTKEY_ESCAPE, LabelProperties, LineInput,
    ListBox, PopupMenuProperties, PopupResult, UiCtx, UiId, UiRect, font_icon,
};

use crate::editor::*;
use crate::editor_ui::DANGEROUS_ACTION;
use crate::popups::editor_popup;

/// `IO_MAX_PATH_LENGTH`.
const IO_MAX_PATH_LENGTH: usize = 512;

/// `CFileBrowser::EFileType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileType {
    Map = 0,
    Image = 1,
    Sound = 2,
}

/// `FILETYPE_EXTENSIONS`.
const FILETYPE_EXTENSIONS: [&str; 3] = [".map", ".png", ".opus"];

/// `FFileDialogOpenCallback`.
pub type FileDialogCallback = fn(&mut Editor, &mut UiCtx<'_>, &str, i32) -> bool;

/// `CFileBrowser::ESortDirection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortDirection {
    Neutral = 0,
    Ascending = 1,
    Descending = 2,
}

/// `CFileBrowser::EPreviewState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PreviewState {
    Unloaded,
    Loaded,
    Error,
}

/// `CFilelistItem`.
#[derive(Clone, Debug)]
struct FilelistItem {
    filename: String,
    display_name: String,
    is_dir: bool,
    is_link: bool,
    storage_type: i32,
    time_modified: i64,
}

/// Which path `m_pCurrentPath` points to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CurrentPath {
    Folder,
    Link,
}

/// `CFileBrowser`.
pub struct FileBrowser {
    storage_type: i32,
    file_type: FileType,
    save_action: bool,
    multiple_storages: bool,
    title: String,
    button_text: String,
    open_callback: Option<FileDialogCallback>,
    showing_root: bool,
    initial_folder: String,
    current_folder: String,
    current_link: String,
    current_path: CurrentPath,
    filename_input: LineInput,
    filter_input: LineInput,
    selected_file_index: i32,
    selected_file_display_name: String,
    complete_file_list: Vec<FilelistItem>,
    /// `m_vpFilteredFileList`: indices into `complete_file_list`.
    filtered_file_list: Vec<usize>,
    sort_by_filename: SortDirection,
    sort_by_time_modified: SortDirection,
    preview_state: PreviewState,
    preview_image: TextureHandle,
    preview_image_width: i32,
    preview_image_height: i32,
    preview_sound: i32,
    list_box: ListBox,
    id: UiId,
    button_sort_time_modified_id: UiId,
    button_sort_filename_id: UiId,
    button_play_pause_id: UiId,
    button_stop_id: UiId,
    seek_bar_id: UiId,
    button_ok_id: UiId,
    button_cancel_id: UiId,
    button_refresh_id: UiId,
    button_show_directory_id: UiId,
    button_delete_id: UiId,
    button_new_folder_id: UiId,
    // CPopupNewFolder
    popup_new_folder_id: UiId,
    new_folder_name_input: LineInput,
    new_folder_cancel_id: UiId,
    new_folder_create_id: UiId,
    // CPopupConfirmDelete
    popup_confirm_delete_id: UiId,
    delete_is_directory: bool,
    delete_path: String,
    confirm_delete_cancel_id: UiId,
    confirm_delete_delete_id: UiId,
    // CPopupConfirmOverwrite
    popup_confirm_overwrite_id: UiId,
    overwrite_path: String,
    confirm_overwrite_cancel_id: UiId,
    confirm_overwrite_overwrite_id: UiId,
}

impl Default for FileBrowser {
    fn default() -> Self {
        let u = UiId::new_unique;
        FileBrowser {
            storage_type: 0,
            file_type: FileType::Map,
            save_action: false,
            multiple_storages: false,
            title: String::new(),
            button_text: String::new(),
            open_callback: None,
            showing_root: false,
            initial_folder: String::new(),
            current_folder: String::new(),
            current_link: String::new(),
            current_path: CurrentPath::Folder,
            filename_input: LineInput::with_size(IO_MAX_PATH_LENGTH),
            filter_input: LineInput::with_size(IO_MAX_PATH_LENGTH),
            selected_file_index: -1,
            selected_file_display_name: String::new(),
            complete_file_list: Vec::new(),
            filtered_file_list: Vec::new(),
            sort_by_filename: SortDirection::Ascending,
            sort_by_time_modified: SortDirection::Neutral,
            preview_state: PreviewState::Unloaded,
            preview_image: TextureHandle::default(),
            preview_image_width: 0,
            preview_image_height: 0,
            preview_sound: -1,
            list_box: ListBox::new(),
            id: u(),
            button_sort_time_modified_id: u(),
            button_sort_filename_id: u(),
            button_play_pause_id: u(),
            button_stop_id: u(),
            seek_bar_id: u(),
            button_ok_id: u(),
            button_cancel_id: u(),
            button_refresh_id: u(),
            button_show_directory_id: u(),
            button_delete_id: u(),
            button_new_folder_id: u(),
            popup_new_folder_id: u(),
            new_folder_name_input: LineInput::with_size(IO_MAX_PATH_LENGTH),
            new_folder_cancel_id: u(),
            new_folder_create_id: u(),
            popup_confirm_delete_id: u(),
            delete_is_directory: false,
            delete_path: String::new(),
            confirm_delete_cancel_id: u(),
            confirm_delete_delete_id: u(),
            popup_confirm_overwrite_id: u(),
            overwrite_path: String::new(),
            confirm_overwrite_cancel_id: u(),
            confirm_overwrite_overwrite_id: u(),
        }
    }
}

/// `str_comp_filenames`: numbers compare by value, letters case-insensitive.
fn str_comp_filenames(a: &str, b: &str) -> i32 {
    let a = a.as_bytes();
    let b = b.as_bytes();
    let at = |s: &[u8], i: usize| -> i32 { s.get(i).map_or(0, |&c| c as i8 as i32) };
    let isnum = |c: i32| (b'0' as i32..=b'9' as i32).contains(&c);
    let (mut i, mut j) = (0usize, 0usize);
    while at(a, i) != 0 && at(b, j) != 0 {
        if isnum(at(a, i)) && isnum(at(b, j)) {
            let mut result = 0;
            loop {
                if result == 0 {
                    result = at(a, i) - at(b, j);
                }
                i += 1;
                j += 1;
                if !(isnum(at(a, i)) && isnum(at(b, j))) {
                    break;
                }
            }
            if isnum(at(a, i)) {
                return 1;
            } else if isnum(at(b, j)) {
                return -1;
            } else if result != 0 {
                return result;
            } else if at(a, i) == 0 || at(b, j) == 0 {
                return at(a, i) - at(b, j);
            }
        }
        let lower = |c: i32| (c as u8).to_ascii_lowercase() as i32;
        let result = lower(at(a, i)) - lower(at(b, j));
        if result != 0 {
            return result;
        }
        i += 1;
        j += 1;
    }
    at(a, i) - at(b, j)
}

/// `str_find_nocase` (ASCII case-insensitive).
fn str_find_nocase(haystack: &str, needle: &str) -> bool {
    haystack
        .to_ascii_lowercase()
        .contains(&needle.to_ascii_lowercase())
}

/// `fs_split_file_extension`: the name without its extension.
pub(crate) fn split_file_extension(filename: &str) -> &str {
    match filename.rfind('.') {
        Some(p) if p > 0 => &filename[..p],
        _ => filename,
    }
}

/// `fs_filename`.
pub(crate) fn fs_filename(path: &str) -> &str {
    match path.rfind(['/', '\\']) {
        Some(p) => &path[p + 1..],
        None => path,
    }
}

/// `str_valid_filename`.
fn str_valid_filename(s: &str) -> bool {
    renet_client::util::str_valid_filename(s)
}

/// `str_timestamp_ex(Time, ..., "%d.%m.%Y %H:%M")` in local time.
fn timestamp(time: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(time, 0)
        .single()
        .map(|t| t.format("%d.%m.%Y %H:%M").to_string())
        .unwrap_or_default()
}

/// `CompareCommon`.
fn compare_common(lhs: &FilelistItem, rhs: &FilelistItem) -> Option<bool> {
    if rhs.filename == ".." {
        return Some(false);
    }
    if lhs.filename == ".." {
        return Some(true);
    }
    if lhs.is_link != rhs.is_link {
        return Some(lhs.is_link);
    }
    if lhs.is_dir != rhs.is_dir {
        return Some(lhs.is_dir);
    }
    None
}

/// A strict weak order `less` as a `sort_by` comparator.
fn ordering(
    less: impl Fn(&FilelistItem, &FilelistItem) -> bool,
) -> impl Fn(&FilelistItem, &FilelistItem) -> std::cmp::Ordering {
    move |a, b| {
        if less(a, b) {
            std::cmp::Ordering::Less
        } else if less(b, a) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    }
}

impl FileBrowser {
    fn current_path(&self) -> &str {
        match self.current_path {
            CurrentPath::Folder => &self.current_folder,
            CurrentPath::Link => &self.current_link,
        }
    }

    fn current_path_mut(&mut self) -> &mut String {
        match self.current_path {
            CurrentPath::Folder => &mut self.current_folder,
            CurrentPath::Link => &mut self.current_link,
        }
    }

    fn filtered(&self, i: i32) -> &FilelistItem {
        &self.complete_file_list[self.filtered_file_list[i as usize]]
    }

    /// `IsValidSaveFilename`.
    pub fn is_valid_save_filename(&self) -> bool {
        self.current_path == CurrentPath::Folder
            || (self.current_path == CurrentPath::Link && self.current_link.starts_with("themes"))
    }

    /// `CanPreviewFile`.
    fn can_preview_file(&self) -> bool {
        self.file_type == FileType::Image || self.file_type == FileType::Sound
    }

    /// `DetermineFileFontIcon`.
    fn determine_file_font_icon(&self, item: &FilelistItem) -> &'static str {
        if !item.is_dir {
            match self.file_type {
                FileType::Map => font_icon::MAP,
                FileType::Image => font_icon::IMAGE,
                FileType::Sound => font_icon::MUSIC,
            }
        } else if item.is_link || item.filename == ".." {
            font_icon::FOLDER_TREE
        } else {
            font_icon::FOLDER
        }
    }

    /// `UpdateFilenameInput`.
    fn update_filename_input(&mut self) {
        if self.selected_file_index >= 0 && !self.filtered(self.selected_file_index).is_dir {
            let name =
                split_file_extension(&self.filtered(self.selected_file_index).filename).to_owned();
            self.filename_input.set(&name);
        } else {
            self.filename_input.clear();
        }
    }

    /// `UpdateSelectedIndex`.
    fn update_selected_index(&mut self, display_name: &str) {
        self.selected_file_index = -1;
        self.selected_file_display_name.clear();
        for i in 0..self.filtered_file_list.len() {
            if self
                .filtered(i as i32)
                .display_name
                .eq_ignore_ascii_case(display_name)
            {
                self.selected_file_index = i as i32;
                self.selected_file_display_name = self.filtered(i as i32).display_name.clone();
                break;
            }
        }
        if self.selected_file_index >= 0 {
            self.list_box.scroll_to_selected();
        }
    }

    /// `SortFilteredFileList`.
    fn sort_filtered_file_list(&mut self) {
        let list = &self.complete_file_list;
        if self.sort_by_filename == SortDirection::Ascending {
            let cmp = ordering(|l, r| {
                compare_common(l, r)
                    .unwrap_or_else(|| str_comp_filenames(&l.display_name, &r.display_name) < 0)
            });
            self.filtered_file_list
                .sort_by(|&a, &b| cmp(&list[a], &list[b]));
        } else {
            let cmp = ordering(|l, r| {
                compare_common(l, r)
                    .unwrap_or_else(|| str_comp_filenames(&l.display_name, &r.display_name) > 0)
            });
            self.filtered_file_list
                .sort_by(|&a, &b| cmp(&list[a], &list[b]));
        }

        if self.sort_by_time_modified == SortDirection::Ascending {
            let cmp =
                ordering(|l, r| compare_common(l, r).unwrap_or(l.time_modified < r.time_modified));
            self.filtered_file_list
                .sort_by(|&a, &b| cmp(&list[a], &list[b]));
        } else if self.sort_by_time_modified == SortDirection::Descending {
            let cmp =
                ordering(|l, r| compare_common(l, r).unwrap_or(l.time_modified > r.time_modified));
            self.filtered_file_list
                .sort_by(|&a, &b| cmp(&list[a], &list[b]));
        }
    }

    /// `RefreshFilteredFileList`.
    fn refresh_filtered_file_list(&mut self) {
        self.filtered_file_list.clear();
        let filter = self.filter_input.string().to_owned();
        for (i, item) in self.complete_file_list.iter().enumerate() {
            if filter.is_empty() || str_find_nocase(&item.display_name, &filter) {
                self.filtered_file_list.push(i);
            }
        }
        if !self.showing_root {
            self.sort_filtered_file_list();
        }
        if !self.filtered_file_list.is_empty() {
            if !self.selected_file_display_name.is_empty() {
                for i in 0..self.filtered_file_list.len() {
                    if self.filtered(i as i32).display_name == self.selected_file_display_name {
                        self.selected_file_index = i as i32;
                        break;
                    }
                }
            }
            self.selected_file_index = self
                .selected_file_index
                .clamp(0, self.filtered_file_list.len() as i32 - 1);
            self.selected_file_display_name =
                self.filtered(self.selected_file_index).display_name.clone();
        } else {
            self.selected_file_index = -1;
            self.selected_file_display_name.clear();
        }
    }

    /// `FilelistPopulate`.
    fn filelist_populate(
        &mut self,
        storage: &renet_engine::storage::Storage,
        storage_type: i32,
        keep_selection: bool,
    ) {
        self.complete_file_list.clear();
        let current_path = self.current_path().to_owned();
        if self.showing_root {
            self.complete_file_list.push(FilelistItem {
                filename: current_path.clone(),
                display_name: "All combined".to_owned(),
                is_dir: true,
                is_link: true,
                storage_type: TYPE_ALL,
                time_modified: 0,
            });

            for check_storage_type in TYPE_SAVE..storage.num_paths() {
                if storage.folder_exists(&current_path, check_storage_type) {
                    let mut display_name =
                        storage.get_complete_path(check_storage_type, &current_path);
                    display_name.push('/');
                    self.complete_file_list.push(FilelistItem {
                        filename: current_path.clone(),
                        display_name,
                        is_dir: true,
                        is_link: true,
                        storage_type: check_storage_type,
                        time_modified: 0,
                    });
                }
            }
        } else {
            // Add links for downloadedmaps and themes
            if current_path == "maps" {
                if !self.save_action && storage.folder_exists("downloadedmaps", storage_type) {
                    self.complete_file_list.push(FilelistItem {
                        filename: "downloadedmaps".to_owned(),
                        display_name: "downloadedmaps/".to_owned(),
                        is_dir: true,
                        is_link: true,
                        storage_type,
                        time_modified: 0,
                    });
                }

                if storage.folder_exists("themes", storage_type) {
                    self.complete_file_list.push(FilelistItem {
                        filename: "themes".to_owned(),
                        display_name: "themes/".to_owned(),
                        is_dir: true,
                        is_link: true,
                        storage_type,
                        time_modified: 0,
                    });
                }
            }
            let mut items = Vec::new();
            let multiple = self.multiple_storages;
            let initial = self.initial_folder.clone();
            let ext = FILETYPE_EXTENSIONS[self.file_type as usize];
            storage.list_directory_info(storage_type, &current_path, &mut |info, is_dir, st| {
                // `DirectoryListingCallback`
                if is_dir {
                    if info.name == "." {
                        return false;
                    }
                    if info.name == ".." && !multiple && initial == current_path {
                        return false;
                    }
                } else if !info.name.ends_with(ext) {
                    return false;
                }

                items.push(FilelistItem {
                    filename: info.name.clone(),
                    display_name: if is_dir {
                        format!("{}/", info.name)
                    } else {
                        split_file_extension(&info.name).to_owned()
                    },
                    is_dir,
                    is_link: false,
                    storage_type: st,
                    time_modified: info.time_modified,
                });
                false
            });
            self.complete_file_list.extend(items);
        }
        self.refresh_filtered_file_list();
        if !keep_selection {
            self.selected_file_index = if self.filtered_file_list.is_empty() {
                -1
            } else {
                0
            };
            self.selected_file_display_name = if self.selected_file_index >= 0 {
                self.filtered(self.selected_file_index).display_name.clone()
            } else {
                String::new()
            };
        }
        self.preview_state = PreviewState::Unloaded;
    }
}

impl Editor {
    /// `CFileBrowser::ShowFileDialog`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn show_file_dialog(
        &mut self,
        ui: &mut UiCtx<'_>,
        storage_type: i32,
        file_type: FileType,
        title: &str,
        button_text: &str,
        initial_path: &str,
        initial_filename: &str,
        open_callback: FileDialogCallback,
    ) {
        let storage = self.env.storage.clone();
        let fb = &mut self.file_browser;
        fb.storage_type = storage_type;
        fb.file_type = file_type;
        if fb.storage_type == TYPE_ALL {
            let mut num_storages_with_folder = 0;
            for check_storage_type in TYPE_SAVE..storage.num_paths() {
                if storage.folder_exists(initial_path, check_storage_type) {
                    num_storages_with_folder += 1;
                }
            }
            fb.multiple_storages = num_storages_with_folder > 1;
        } else {
            fb.multiple_storages = false;
        }
        fb.save_action = fb.storage_type == TYPE_SAVE;

        ui.close_popup_menus();
        fb.title = renet_console::cstr::copy_trunc_str(title, 128);
        fb.button_text = renet_console::cstr::copy_trunc_str(button_text, 64);
        fb.open_callback = Some(open_callback);
        fb.showing_root = false;
        fb.initial_folder = renet_console::cstr::copy_trunc_str(initial_path, IO_MAX_PATH_LENGTH);
        fb.current_folder = fb.initial_folder.clone();
        fb.current_link.clear();
        fb.current_path = CurrentPath::Folder;
        fb.filename_input.set(initial_filename);
        fb.filter_input.clear();
        assert!(
            fb.preview_state == PreviewState::Unloaded,
            "Preview was not unloaded before showing file dialog"
        );
        fb.list_box.reset();

        let st = fb.storage_type;
        fb.filelist_populate(&storage, st, false);

        if fb.save_action {
            ui.set_active_item(Some(fb.filename_input.id()));
            if !fb.filename_input.is_empty() {
                let name = fb.filename_input.string().to_owned();
                fb.update_selected_index(&name);
            }
        } else {
            ui.set_active_item(Some(fb.filter_input.id()));
            fb.update_filename_input();
        }

        self.dialog = DIALOG_FILE;
    }

    /// `CFileBrowser::OnEditorClose`.
    pub(crate) fn file_browser_on_editor_close(&mut self) {
        let s = self.sound.borrow();
        let ps = self.file_browser.preview_sound;
        if ps >= 0 && s.is_playing(ps) {
            s.pause(ps);
        }
    }

    /// `CFileBrowser::OnDialogClose`.
    pub(crate) fn file_browser_on_dialog_close(&mut self, gfx: &mut renet_graphics::Graphics) {
        let fb = &mut self.file_browser;
        fb.preview_state = PreviewState::Unloaded;
        gfx.unload_texture(&mut fb.preview_image);
        fb.preview_image_width = -1;
        fb.preview_image_height = -1;
        self.sound.borrow().unload_sample(fb.preview_sound);
        fb.preview_sound = -1;
    }

    /// `CFileBrowser::UpdateFilePreview`.
    fn file_browser_update_preview(&mut self, ui: &mut UiCtx<'_>) {
        let fb = &mut self.file_browser;
        let item = fb.filtered(fb.selected_file_index).clone();
        if fb.preview_state != PreviewState::Unloaded
            || !item
                .filename
                .ends_with(FILETYPE_EXTENSIONS[fb.file_type as usize])
        {
            return;
        }

        let path = format!("{}/{}", fb.current_path(), item.filename);
        if fb.file_type == FileType::Image {
            if let Some(info) = ui.gfx.load_png(&path, item.storage_type) {
                ui.gfx.unload_texture(&mut fb.preview_image);
                fb.preview_image_width = info.width as i32;
                fb.preview_image_height = info.height as i32;
                fb.preview_image = ui.gfx.load_texture_raw_move(info, 0, Some(&path));
                fb.preview_state = PreviewState::Loaded;
            } else {
                fb.preview_state = PreviewState::Error;
            }
        } else if fb.file_type == FileType::Sound {
            let s = self.sound.borrow();
            s.unload_sample(fb.preview_sound);
            fb.preview_sound = s.load_opus(&path, item.storage_type);
            fb.preview_state = if fb.preview_sound == -1 {
                PreviewState::Error
            } else {
                PreviewState::Loaded
            };
        }
    }

    /// `CFileBrowser::RenderFilePreview`.
    fn file_browser_render_preview(&mut self, ui: &mut UiCtx<'_>, preview: UiRect) {
        let fb = &self.file_browser;
        if fb.file_type == FileType::Image {
            if fb.preview_state == PreviewState::Loaded {
                let (preview_label, preview_image) = preview.h_split_top(20.0);

                let size_label = format!(
                    "Size: {} × {}",
                    fb.preview_image_width, fb.preview_image_height
                );
                ui.label(&preview_label, &size_label, 12.0, TEXTALIGN_ML);

                let mut width = fb.preview_image_width;
                let mut height = fb.preview_image_height;
                if fb.preview_image_width as f32 > preview_image.w {
                    height = (fb.preview_image_height as f32 * preview_image.w
                        / fb.preview_image_width as f32) as i32;
                    width = preview_image.w as i32;
                }
                if height as f32 > preview_image.h {
                    width = (width as f32 * preview_image.h / height as f32) as i32;
                    height = preview_image.h as i32;
                }

                ui.gfx.texture_set(fb.preview_image);
                ui.gfx.quads_begin();
                ui.gfx.quads_draw_tl(&[QuadItem::new(
                    preview_image.x,
                    preview_image.y,
                    width as f32,
                    height as f32,
                )]);
                ui.gfx.quads_end();
            } else if fb.preview_state == PreviewState::Error {
                let props = LabelProperties {
                    max_width: preview.w,
                    ..Default::default()
                };
                ui.do_label(
                    &preview,
                    "Failed to load the image (check the local console for details).",
                    12.0,
                    TEXTALIGN_TL,
                    &props,
                );
            }
        } else if fb.file_type == FileType::Sound {
            if fb.preview_state == PreviewState::Loaded {
                let (preview, _) = preview.h_split_top(20.0);
                let (_, preview) = preview.v_split_left(preview.h / 4.0);
                let (pp, st, sb, s) = (
                    fb.button_play_pause_id,
                    fb.button_stop_id,
                    fb.seek_bar_id,
                    fb.preview_sound,
                );
                self.do_audio_preview(ui, preview, pp, st, sb, s);
            } else if fb.preview_state == PreviewState::Error {
                let props = LabelProperties {
                    max_width: preview.w,
                    ..Default::default()
                };
                ui.do_label(
                    &preview,
                    "Failed to load the sound (check the local console for details). Make sure you enabled sounds in the settings.",
                    12.0,
                    TEXTALIGN_TL,
                    &props,
                );
            }
        }
    }

    /// `CFileBrowser::Render`.
    pub(crate) fn render_file_browser(&mut self, ui: &mut UiCtx<'_>) {
        if self.dialog != DIALOG_FILE {
            return;
        }
        let storage = self.env.storage.clone();

        ui.map_screen();
        let mut view = ui.screen();
        let mut preview = UiRect::default();
        let original_width = view.w;
        let original_height = view.h;

        // Prevent UI elements below the file browser from being activated.
        ui.set_hot_item(Some(self.file_browser.id));

        view.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.25),
            Corners::NONE,
            0.0,
        );
        view = view.v_margin(150.0);
        view = view.h_margin(50.0);
        view.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.75),
            Corners::ALL,
            5.0,
        );
        view = view.margin(10.0);

        let mut title;
        let mut button_bar;
        let path_box;
        let mut file_box;
        (title, view) = view.h_split_top(20.0);
        (_, view) = view.h_split_top(5.0);
        (view, button_bar) = view.h_split_bottom(20.0);
        (view, _) = view.h_split_bottom(5.0);
        (view, path_box) = view.h_split_bottom(15.0);
        (view, _) = view.h_split_bottom(5.0);
        (view, file_box) = view.h_split_bottom(15.0);
        let file_box_label;
        (file_box_label, file_box) = file_box.v_split_left(55.0);
        (view, _) = view.h_split_bottom(5.0);
        if self.file_browser.can_preview_file() {
            (view, preview) = view.v_split_mid(0.0);
        }

        // Title bar sort buttons
        if !self.file_browser.showing_root {
            let button_time_modified;
            let button_filename;
            (title, _) = title.v_split_right(self.file_browser.list_box.scrollbar_width_max());
            (title, button_time_modified) = title.v_split_right(90.0);
            (title, _) = title.v_split_right(5.0);
            (title, button_filename) = title.v_split_right(90.0);
            (title, _) = title.v_split_right(5.0);

            const SORT_INDICATORS: [&str; 3] = ["", "▲", "▼"];

            let label = format!(
                "Time modified {}",
                SORT_INDICATORS[self.file_browser.sort_by_time_modified as usize]
            );
            if self.do_button_editor(
                ui,
                self.file_browser.button_sort_time_modified_id,
                &label,
                0,
                &button_time_modified,
                BUTTONFLAG_LEFT,
                Some("Sort by time modified."),
            ) != 0
            {
                let fb = &mut self.file_browser;
                fb.sort_by_time_modified = match fb.sort_by_time_modified {
                    SortDirection::Ascending => SortDirection::Descending,
                    SortDirection::Descending => SortDirection::Neutral,
                    SortDirection::Neutral => SortDirection::Ascending,
                };
                fb.refresh_filtered_file_list();
            }

            let label = format!(
                "Filename {}",
                SORT_INDICATORS[self.file_browser.sort_by_filename as usize]
            );
            if self.do_button_editor(
                ui,
                self.file_browser.button_sort_filename_id,
                &label,
                0,
                &button_filename,
                BUTTONFLAG_LEFT,
                Some("Sort by filename."),
            ) != 0
            {
                let fb = &mut self.file_browser;
                if fb.sort_by_filename == SortDirection::Descending {
                    fb.sort_by_filename = SortDirection::Ascending;
                } else {
                    fb.sort_by_filename = SortDirection::Descending;
                }
                fb.sort_by_time_modified = SortDirection::Neutral;
                fb.refresh_filtered_file_list();
            }
        }

        // Title
        title.draw(
            ui.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.25),
            Corners::ALL,
            5.0,
        );
        let title = title.v_margin(10.0);
        let t = self.file_browser.title.clone();
        ui.label(&title, &t, 12.0, TEXTALIGN_ML);

        // Current path
        {
            let fb = &self.file_browser;
            if fb.selected_file_index >= 0
                && fb.filtered(fb.selected_file_index).storage_type >= TYPE_SAVE
            {
                let path = storage.get_complete_path(
                    fb.filtered(fb.selected_file_index).storage_type,
                    fb.current_path(),
                );
                let path_label = format!("Current path: {path}");
                let props = LabelProperties {
                    max_width: path_box.w,
                    ellipsis_at_end: true,
                    ..Default::default()
                };
                ui.do_label(&path_box, &path_label, 10.0, TEXTALIGN_ML, &props);
            }
        }

        let popup_open = ui.is_popup_open();
        self.file_browser.list_box.set_active(!popup_open);

        // Filename/filter input
        if self.file_browser.save_action {
            // Filename input when saving
            ui.label(&file_box_label, "Filename:", 10.0, TEXTALIGN_ML);
            let input = self.file_browser.filename_input.clone();
            if ui.do_edit_box(&input, &file_box, 10.0, Corners::ALL, &[]) {
                let name = input.string().to_owned();
                self.file_browser.update_selected_index(&name);
            }
        } else {
            // Filter input when loading
            ui.label(&file_box_label, "Search:", 10.0, TEXTALIGN_ML);
            let input = self.file_browser.filter_input.clone();
            if ui.input.key_press(KEY_F) && ui.input.modifier_is_pressed() {
                ui.set_active_item(Some(input.id()));
                input.select_all();
            }
            if ui.do_clearable_edit_box(&input, &file_box, 10.0, Corners::ALL, &[]) {
                let fb = &mut self.file_browser;
                fb.refresh_filtered_file_list();
                let filter = input.string().to_owned();
                if fb.filtered_file_list.is_empty() {
                    fb.selected_file_index = -1;
                } else if fb.selected_file_index == -1
                    || (!filter.is_empty()
                        && !str_find_nocase(
                            &fb.filtered(fb.selected_file_index).display_name,
                            &filter,
                        ))
                {
                    fb.selected_file_index = -1;
                    for i in 0..fb.filtered_file_list.len() {
                        if str_find_nocase(&fb.filtered(i as i32).display_name, &filter) {
                            fb.selected_file_index = i as i32;
                            break;
                        }
                    }
                    if fb.selected_file_index == -1 {
                        fb.selected_file_index = 0;
                    }
                }
                fb.selected_file_display_name = if fb.selected_file_index >= 0 {
                    fb.filtered(fb.selected_file_index).display_name.clone()
                } else {
                    String::new()
                };
                fb.update_filename_input();
                fb.list_box.scroll_to_selected();
                fb.preview_state = PreviewState::Unloaded;
            }
        }

        // File preview
        if self.file_browser.selected_file_index >= 0 && self.file_browser.can_preview_file() {
            self.file_browser_update_preview(ui);
            let preview = preview.margin(10.0);
            self.file_browser_render_preview(ui, preview);
        }

        // File list
        let mut list_box = std::mem::replace(&mut self.file_browser.list_box, ListBox::new());
        {
            let fb = &self.file_browser;
            list_box.do_start(
                ui,
                15.0,
                fb.filtered_file_list.len() as i32,
                1,
                5,
                fb.selected_file_index,
                Some(&view),
                false,
                Corners::ALL,
                true,
            );

            for i in 0..fb.filtered_file_list.len() {
                let item_ref = &fb.complete_file_list[fb.filtered_file_list[i]];
                let item = list_box.do_next_item(
                    ui,
                    UiId::of(item_ref),
                    fb.selected_file_index >= 0 && fb.selected_file_index as usize == i,
                    5.0,
                );
                if !item.visible {
                    continue;
                }

                let button = item.rect.v_margin(2.0);
                let (file_icon, button) = button.v_split_left(button.h);
                let (_, button) = button.v_split_left(5.0);
                let (button, time_modified) = button.v_split_right(100.0);
                let (button, _) = button.v_split_right(5.0);

                ui.text.set_font_preset(FontPreset::IconFont);
                ui.text.set_render_flags(
                    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                        | TEXT_RENDER_FLAG_NO_X_BEARING
                        | TEXT_RENDER_FLAG_NO_Y_BEARING,
                );
                ui.label(
                    &file_icon,
                    fb.determine_file_font_icon(item_ref),
                    12.0,
                    TEXTALIGN_ML,
                );
                ui.text.set_render_flags(0);
                ui.text.set_font_preset(FontPreset::DefaultFont);

                let props = LabelProperties {
                    max_width: button.w,
                    ellipsis_at_end: true,
                    ..Default::default()
                };
                ui.do_label(&button, &item_ref.display_name, 10.0, TEXTALIGN_ML, &props);

                if !item_ref.is_link && item_ref.filename != ".." {
                    let label = timestamp(item_ref.time_modified);
                    ui.label(&time_modified, &label, 10.0, TEXTALIGN_MR);
                }
            }
        }

        let new_selection = list_box.do_end(ui);
        let item_activated = list_box.was_item_activated();
        let list_active = list_box.active();
        self.file_browser.list_box = list_box;
        if new_selection != self.file_browser.selected_file_index {
            let fb = &mut self.file_browser;
            fb.selected_file_index = new_selection;
            fb.selected_file_display_name = if fb.selected_file_index >= 0 {
                fb.filtered(fb.selected_file_index).display_name.clone()
            } else {
                String::new()
            };
            let was_changed = fb.filename_input.was_changed();
            fb.update_filename_input();
            if !was_changed {
                // ensure that changed flag is not set if it wasn't previously set, as this would reset the selection after DoEditBox is called
                fb.filename_input.was_changed(); // this clears the changed flag
            }
            fb.preview_state = PreviewState::Unloaded;
        }

        // Buttons
        let button_spacing = if button_bar.w > 600.0 { 40.0 } else { 10.0 };

        let mut button;
        (button_bar, button) = button_bar.v_split_right(50.0);
        let is_dir = {
            let fb = &self.file_browser;
            fb.selected_file_index >= 0 && fb.filtered(fb.selected_file_index).is_dir
        };
        let open_tooltip = if is_dir {
            "Open the selected folder."
        } else if self.file_browser.save_action {
            "Save file with the specified name."
        } else {
            "Open the selected file."
        };
        let ok_label = if is_dir {
            "Open".to_owned()
        } else {
            self.file_browser.button_text.clone()
        };
        if self.do_button_editor(
            ui,
            self.file_browser.button_ok_id,
            &ok_label,
            0,
            &button,
            BUTTONFLAG_LEFT,
            Some(open_tooltip),
        ) != 0
            || item_activated
            || (list_active && ui.consume_hotkey(HOTKEY_ENTER))
        {
            if is_dir {
                let fb = &mut self.file_browser;
                fb.filter_input.clear();
                ui.set_active_item(Some(fb.filter_input.id()));
                let selected = fb.filtered(fb.selected_file_index).clone();
                let parent_folder = selected.filename == "..";
                if parent_folder {
                    fb.selected_file_display_name = format!("{}/", fs_filename(fb.current_path()));
                    match renet_engine::storage::fs_parent_dir(fb.current_path()) {
                        Some(parent) => *fb.current_path_mut() = parent,
                        None => {
                            if fb.current_path() == fb.current_folder.as_str() {
                                fb.showing_root = true;
                                if fb.storage_type == TYPE_ALL {
                                    fb.selected_file_display_name.clear(); // will select first list item
                                } else {
                                    let mut p = storage
                                        .get_complete_path(fb.storage_type, fb.current_path());
                                    p.push('/');
                                    fb.selected_file_display_name = p;
                                }
                            } else {
                                fb.current_path = CurrentPath::Folder; // leave the link
                                fb.selected_file_display_name = format!("{}/", fb.current_link);
                            }
                        }
                    }
                } else {
                    // sub folder
                    if selected.is_link {
                        fb.current_path = CurrentPath::Link; // follow the link
                        fb.current_link = selected.filename.clone();
                    } else {
                        let p = fb.current_path_mut();
                        p.push('/');
                        p.push_str(&selected.filename);
                        *p = renet_console::cstr::copy_trunc_str(p, IO_MAX_PATH_LENGTH);
                    }
                    if fb.showing_root {
                        fb.storage_type = selected.storage_type;
                    }
                    fb.showing_root = false;
                }
                let st = fb.storage_type;
                fb.filelist_populate(&storage, st, parent_folder);
                fb.update_filename_input();
            } else {
                // file
                let (storage_type, save_file_path, filename) = {
                    let fb = &self.file_browser;
                    let storage_type = if fb.selected_file_index >= 0 {
                        fb.filtered(fb.selected_file_index).storage_type
                    } else {
                        fb.storage_type
                    };
                    let mut filename = fb.filename_input.string().to_owned();
                    let ext = FILETYPE_EXTENSIONS[fb.file_type as usize];
                    if !filename.ends_with(ext) {
                        filename.push_str(ext);
                        filename =
                            renet_console::cstr::copy_trunc_str(&filename, IO_MAX_PATH_LENGTH);
                    }
                    let path = renet_console::cstr::copy_trunc_str(
                        &format!("{}/{}", fb.current_path(), filename),
                        IO_MAX_PATH_LENGTH,
                    );
                    (storage_type, path, filename)
                };

                let save_action = self.file_browser.save_action;
                if save_action && !str_valid_filename(&filename) {
                    self.show_file_dialog_error(
                        ui,
                        "This name cannot be used for files and folders.",
                    );
                } else if save_action && storage.file_exists(&save_file_path, storage_type) {
                    self.file_browser.overwrite_path = save_file_path;
                    const POPUP_WIDTH: f32 = 400.0;
                    const POPUP_HEIGHT: f32 = 150.0;
                    ui.do_popup_menu(
                        self.file_browser.popup_confirm_overwrite_id,
                        original_width / 2.0 - POPUP_WIDTH / 2.0,
                        original_height / 2.0 - POPUP_HEIGHT / 2.0,
                        POPUP_WIDTH,
                        POPUP_HEIGHT,
                        editor_popup(Editor::popup_confirm_overwrite),
                        PopupMenuProperties::default(),
                    );
                } else if let Some(cb) = self.file_browser.open_callback
                    && (save_action || self.file_browser.selected_file_index >= 0)
                {
                    cb(self, ui, &save_file_path, storage_type);
                }
            }
        }

        (button_bar, _) = button_bar.v_split_right(button_spacing);
        (button_bar, button) = button_bar.v_split_right(50.0);
        if self.do_button_editor(
            ui,
            self.file_browser.button_cancel_id,
            "Cancel",
            0,
            &button,
            BUTTONFLAG_LEFT,
            Some("Close this dialog."),
        ) != 0
            || (list_active && ui.consume_hotkey(HOTKEY_ESCAPE))
        {
            self.on_dialog_close_ui(ui);
        }

        (button_bar, _) = button_bar.v_split_right(button_spacing);
        (button_bar, button) = button_bar.v_split_right(50.0);
        if self.do_button_editor(
            ui,
            self.file_browser.button_refresh_id,
            "Refresh",
            0,
            &button,
            BUTTONFLAG_LEFT,
            Some("Refresh the list of files."),
        ) != 0
            || (list_active
                && (ui.input.key_press(KEY_F5)
                    || (ui.input.modifier_is_pressed() && ui.input.key_press(KEY_R))))
        {
            let fb = &mut self.file_browser;
            let st = fb.storage_type;
            fb.filelist_populate(&storage, st, true);
        }

        let sel_storage = {
            let fb = &self.file_browser;
            (fb.selected_file_index >= 0).then(|| fb.filtered(fb.selected_file_index).clone())
        };
        if let Some(sel) = &sel_storage
            && sel.storage_type != TYPE_ALL
        {
            (button_bar, _) = button_bar.v_split_right(button_spacing);
            (button_bar, button) = button_bar.v_split_right(90.0);
            if self.do_button_editor(
                ui,
                self.file_browser.button_show_directory_id,
                "Show directory",
                0,
                &button,
                BUTTONFLAG_LEFT,
                Some("Open the current directory in the file browser."),
            ) != 0
            {
                let open_path =
                    storage.get_complete_path(sel.storage_type, self.file_browser.current_path());
                if !self.client().view_file(&open_path) {
                    self.show_file_dialog_error(
                        ui,
                        &format!("Failed to open the directory '{open_path}'."),
                    );
                }
            }
        }

        (button_bar, _) = button_bar.v_split_right(button_spacing);
        (button_bar, button) = button_bar.v_split_right(50.0);
        if let Some(sel) = &sel_storage
            && sel.storage_type == TYPE_SAVE
            && !sel.is_link
            && sel.filename != ".."
            && (self.do_button_editor(
                ui,
                self.file_browser.button_delete_id,
                "Delete",
                0,
                &button,
                BUTTONFLAG_LEFT,
                Some(if is_dir {
                    "Delete the selected folder."
                } else {
                    "Delete the selected file."
                }),
            ) != 0
                || (list_active && ui.consume_hotkey(HOTKEY_DELETE)))
        {
            let fb = &mut self.file_browser;
            fb.delete_is_directory = is_dir;
            fb.delete_path = renet_console::cstr::copy_trunc_str(
                &format!("{}/{}", fb.current_path(), sel.filename),
                IO_MAX_PATH_LENGTH,
            );
            const POPUP_WIDTH: f32 = 400.0;
            const POPUP_HEIGHT: f32 = 150.0;
            ui.do_popup_menu(
                fb.popup_confirm_delete_id,
                original_width / 2.0 - POPUP_WIDTH / 2.0,
                original_height / 2.0 - POPUP_HEIGHT / 2.0,
                POPUP_WIDTH,
                POPUP_HEIGHT,
                editor_popup(Editor::popup_confirm_delete),
                PopupMenuProperties::default(),
            );
        }

        if !self.file_browser.showing_root && self.file_browser.storage_type == TYPE_SAVE {
            (button, _) = button_bar.v_split_left(70.0);
            if self.do_button_editor(
                ui,
                self.file_browser.button_new_folder_id,
                "New folder",
                0,
                &button,
                BUTTONFLAG_LEFT,
                Some("Create a new folder."),
            ) != 0
            {
                let fb = &mut self.file_browser;
                fb.new_folder_name_input.clear();
                const POPUP_WIDTH: f32 = 400.0;
                const POPUP_HEIGHT: f32 = 110.0;
                ui.do_popup_menu(
                    fb.popup_new_folder_id,
                    original_width / 2.0 - POPUP_WIDTH / 2.0,
                    original_height / 2.0 - POPUP_HEIGHT / 2.0,
                    POPUP_WIDTH,
                    POPUP_HEIGHT,
                    editor_popup(Editor::popup_new_folder),
                    PopupMenuProperties::default(),
                );
                ui.set_active_item(Some(fb.new_folder_name_input.id()));
            }
        }
    }

    /// `CPopupNewFolder::Render`.
    fn popup_new_folder(&mut self, ui: &mut UiCtx<'_>, view: UiRect, active: bool) -> PopupResult {
        let view = view.margin(10.0);
        let (mut view, button_bar) = view.h_split_bottom(20.0);
        let (button_cancel, button_bar) = button_bar.v_split_left(110.0);
        let (_, button_create) = button_bar.v_split_right(110.0);

        let mut label;
        (label, view) = view.h_split_top(20.0);
        ui.label(&label, "Create new folder", 20.0, TEXTALIGN_MC);
        (_, view) = view.h_split_top(10.0);

        (label, _) = view.h_split_top(20.0);
        ui.label(&label, "Name:", 10.0, TEXTALIGN_ML);
        let (_, folder_name) = label.v_split_left(50.0);
        let folder_name = folder_name.h_margin(2.0);
        let input = self.file_browser.new_folder_name_input.clone();
        self.do_edit_box(ui, &input, &folder_name, 12.0, Corners::ALL, None, &[]);

        if self.do_button_editor(
            ui,
            self.file_browser.new_folder_cancel_id,
            "Cancel",
            0,
            &button_cancel,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
        {
            return PopupResult::CloseCurrent;
        }

        if self.do_button_editor(
            ui,
            self.file_browser.new_folder_create_id,
            "Create",
            0,
            &button_create,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
            || (active && ui.consume_hotkey(HOTKEY_ENTER))
        {
            let name = input.string().to_owned();
            let folder_path = renet_console::cstr::copy_trunc_str(
                &format!("{}/{}", self.file_browser.current_path(), name),
                IO_MAX_PATH_LENGTH,
            );
            let storage = self.env.storage.clone();
            if !str_valid_filename(&name) {
                self.show_file_dialog_error(ui, "This name cannot be used for files and folders.");
            } else if !storage.create_folder(&folder_path, self.file_browser.storage_type) {
                self.show_file_dialog_error(
                    ui,
                    &format!("Failed to create the folder '{folder_path}'."),
                );
            } else {
                let display_name = format!("{name}/");
                let fb = &mut self.file_browser;
                let st = fb.storage_type;
                fb.filelist_populate(&storage, st, false);
                fb.update_selected_index(&display_name);
                return PopupResult::CloseCurrent;
            }
        }

        PopupResult::KeepOpen
    }

    /// `CPopupConfirmDelete::Render`.
    fn popup_confirm_delete(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        active: bool,
    ) -> PopupResult {
        let view = view.margin(10.0);
        let (view, button_bar) = view.h_split_bottom(20.0);
        let (label, view) = view.h_split_top(20.0);
        let (button_cancel, button_bar) = button_bar.v_split_left(110.0);
        let (_, button_delete) = button_bar.v_split_right(110.0);

        ui.label(&label, "Confirm delete", 20.0, TEXTALIGN_MC);

        let message = format!(
            "Are you sure that you want to delete the {} '{}'?",
            if self.file_browser.delete_is_directory {
                "folder"
            } else {
                "file"
            },
            self.file_browser.delete_path
        );
        let props = LabelProperties {
            max_width: view.w,
            ..Default::default()
        };
        ui.do_label(&view, &message, 10.0, TEXTALIGN_ML, &props);

        if self.do_button_editor(
            ui,
            self.file_browser.confirm_delete_cancel_id,
            "Cancel",
            0,
            &button_cancel,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
        {
            return PopupResult::CloseCurrent;
        }

        if self.do_button_editor(
            ui,
            self.file_browser.confirm_delete_delete_id,
            "Delete",
            DANGEROUS_ACTION,
            &button_delete,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
            || (active && ui.consume_hotkey(HOTKEY_ENTER))
        {
            let storage = self.env.storage.clone();
            let path = self.file_browser.delete_path.clone();
            let st = self.file_browser.storage_type;
            if self.file_browser.delete_is_directory {
                if storage.remove_folder(&path, TYPE_SAVE) {
                    self.file_browser.filelist_populate(&storage, st, true);
                } else {
                    self.show_file_dialog_error(
                        ui,
                        &format!(
                            "Failed to delete folder '{path}'. Make sure it's empty first. Check the local console for details."
                        ),
                    );
                }
            } else if storage.remove_file(&path, TYPE_SAVE) {
                self.file_browser.filelist_populate(&storage, st, true);
            } else {
                self.show_file_dialog_error(
                    ui,
                    &format!(
                        "Failed to delete file '{path}'. Check the local console for details."
                    ),
                );
            }
            self.file_browser.update_filename_input();
            return PopupResult::CloseCurrent;
        }

        PopupResult::KeepOpen
    }

    /// `CPopupConfirmOverwrite::Render`.
    fn popup_confirm_overwrite(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        active: bool,
    ) -> PopupResult {
        let view = view.margin(10.0);
        let (view, button_bar) = view.h_split_bottom(20.0);
        let (label, view) = view.h_split_top(20.0);
        let (button_cancel, button_bar) = button_bar.v_split_left(110.0);
        let (_, button_override) = button_bar.v_split_right(110.0);

        ui.label(&label, "Confirm overwrite", 20.0, TEXTALIGN_MC);

        let message = format!(
            "The file '{}' already exists.\n\nAre you sure that you want to overwrite it?",
            self.file_browser.overwrite_path
        );
        let props = LabelProperties {
            max_width: view.w,
            ..Default::default()
        };
        ui.do_label(&view, &message, 10.0, TEXTALIGN_ML, &props);

        if self.do_button_editor(
            ui,
            self.file_browser.confirm_overwrite_cancel_id,
            "Cancel",
            0,
            &button_cancel,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
        {
            return PopupResult::CloseCurrent;
        }

        if self.do_button_editor(
            ui,
            self.file_browser.confirm_overwrite_overwrite_id,
            "Overwrite",
            DANGEROUS_ACTION,
            &button_override,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
            || (active && ui.consume_hotkey(HOTKEY_ENTER))
        {
            let path = self.file_browser.overwrite_path.clone();
            if let Some(cb) = self.file_browser.open_callback {
                cb(self, ui, &path, TYPE_SAVE);
            }
            return PopupResult::CloseCurrent;
        }

        PopupResult::KeepOpen
    }

    /// `OnDialogClose` with the file browser's cleanup.
    pub(crate) fn on_dialog_close_ui(&mut self, ui: &mut UiCtx<'_>) {
        self.on_dialog_close();
        self.file_browser_on_dialog_close(ui.gfx);
    }

    // -----------------------------------------------------------------------
    // The callbacks of the editor's file dialogs.

    /// `CallbackOpenMap`.
    pub(crate) fn callback_open_map(
        ed: &mut Editor,
        ui: &mut UiCtx<'_>,
        filename: &str,
        storage_type: i32,
    ) -> bool {
        if ed.load(ui, filename, storage_type) {
            let valid = storage_type == TYPE_SAVE && ed.file_browser.is_valid_save_filename();
            ed.map_mut().valid_save_filename = valid;
            if ed.dialog == DIALOG_FILE {
                ed.on_dialog_close_ui(ui);
            }
            true
        } else {
            ed.show_file_dialog_error(ui, &format!("Failed to load map from file '{filename}'."));
            false
        }
    }

    /// `CallbackAppendMap`.
    pub(crate) fn callback_append_map(
        ed: &mut Editor,
        ui: &mut UiCtx<'_>,
        filename: &str,
        storage_type: i32,
    ) -> bool {
        let mut errors = Vec::new();
        let ok = ed.map_append(filename, storage_type, false, &mut |e: &str| {
            errors.push(e.to_string())
        });
        for e in &errors {
            ed.show_file_dialog_error(ui, e);
            log::error!(target: "editor/append", "{e}");
        }
        if ok {
            ed.on_dialog_close_ui(ui);
            true
        } else {
            ed.show_file_dialog_error(ui, &format!("Failed to load map from file '{filename}'."));
            false
        }
    }

    /// `CallbackSaveMap`.
    pub(crate) fn callback_save_map(
        ed: &mut Editor,
        ui: &mut UiCtx<'_>,
        filename: &str,
        storage_type: i32,
    ) -> bool {
        assert!(
            storage_type == TYPE_SAVE,
            "Saving only allowed for IStorage::TYPE_SAVE"
        );

        let close_after_save = ed.close_map_after_save;
        ed.close_map_after_save = false;

        // Save map to specified file
        if ed.save(ui, filename) {
            let m = ed.map_mut();
            if m.filename != filename {
                m.filename = renet_console::cstr::copy_trunc_str(filename, IO_MAX_PATH_LENGTH);
            }
            m.valid_save_filename = true;
            m.shared.modified.set(false);
            ed.update_map_display_names();
            ed.map().shared.close_on_save.set(close_after_save);
        } else {
            ed.show_file_dialog_error(ui, &format!("Failed to save map to file '{filename}'."));
            return false;
        }

        // Also update autosave if it's older than half the configured autosave interval, so we also have periodic backups.
        let time = ed.global_time();
        let interval = ed.config().ed_autosave_interval;
        let last_save_time = ed.map().shared.last_save_time.get();
        if interval > 0 && last_save_time < time && time - last_save_time > 30.0 * interval as f32 {
            let mut errors = Vec::new();
            let autosave_max = ed.config().ed_autosave_max;
            let job = ed
                .map_mut()
                .perform_autosave(autosave_max, &mut |e: &str| errors.push(e.to_owned()));
            let ok = job.is_some();
            if let Some(job) = job {
                ed.start_writer_finish_job(job);
            }
            for e in &errors {
                ed.show_file_dialog_error(ui, e);
                log::error!(target: "editor/autosave", "{e}");
            }
            if !ok {
                return false;
            }
        }

        ed.on_dialog_close_ui(ui);
        true
    }

    /// `CallbackSaveCopyMap`.
    pub(crate) fn callback_save_copy_map(
        ed: &mut Editor,
        ui: &mut UiCtx<'_>,
        filename: &str,
        storage_type: i32,
    ) -> bool {
        assert!(
            storage_type == TYPE_SAVE,
            "Saving only allowed for IStorage::TYPE_SAVE"
        );

        if ed.save(ui, filename) {
            ed.on_dialog_close_ui(ui);
            true
        } else {
            ed.show_file_dialog_error(ui, &format!("Failed to save map to file '{filename}'."));
            false
        }
    }
}
