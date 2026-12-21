//! Port of the image and sound management of the editor: `AddImage`,
//! `ReplaceImage`, `AddSound`, `ReplaceSound`, `CallbackSaveImage`,
//! `CallbackSaveSound` (editor.cpp), `PopupImage` and `PopupSound`
//! (popups.cpp) and `LayerSelectImage` (quick_actions.cpp).

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use renet_engine::storage::{IOFLAG_WRITE, TYPE_ALL, TYPE_SAVE};
use renet_map::mapitems::{MAX_MAPIMAGES, MAX_MAPSOUNDS};
use renet_text::TEXTALIGN_ML;
use renet_ui::{
    BUTTONFLAG_LEFT, LineInput, PopupMenuProperties, PopupResult, SelectionPopupContext, UiCtx,
    UiRect,
};

use crate::editor::*;
use crate::file_browser::FileType;
use crate::mapitems::image::EditorImage;
use crate::mapitems::map_io::is_vanilla_image;
use crate::mapitems::sound::EditorSound;
use crate::popups::{editor_popup, sid};

/// `IO_MAX_PATH_LENGTH`: the size of `m_aName`.
const NAME_SIZE: usize = 512;

thread_local! {
    static IMAGE_RENAME_INPUT: LineInput = LineInput::with_size(NAME_SIZE);
    static SOUND_RENAME_INPUT: LineInput = LineInput::with_size(NAME_SIZE);
    static IMAGE_SELECTION_POPUP: Rc<RefCell<SelectionPopupContext>> =
        Rc::new(RefCell::new(SelectionPopupContext::new()));
    static SOUND_SELECTION_POPUP: Rc<RefCell<SelectionPopupContext>> =
        Rc::new(RefCell::new(SelectionPopupContext::new()));
}

/// `fs_split_file_extension(fs_filename(pFilename))`.
fn resource_name(filename: &str) -> String {
    let base = match filename.rfind(['/', '\\']) {
        Some(p) => &filename[p + 1..],
        None => filename,
    };
    let name = match base.rfind('.') {
        Some(p) if p > 0 => &base[..p],
        _ => base,
    };
    renet_console::cstr::copy_trunc_str(name, NAME_SIZE)
}

impl Editor {
    /// `ReplaceImage`.
    pub(crate) fn replace_image(
        &mut self,
        ui: &mut UiCtx<'_>,
        filename: &str,
        storage_type: i32,
        check_duplicate: bool,
    ) -> bool {
        // check if we have that image already
        let name = resource_name(filename);
        if check_duplicate {
            let dup = self
                .map()
                .images
                .iter()
                .find(|i| i.borrow().name == name)
                .map(|i| i.borrow().name.clone());
            if let Some(dup) = dup {
                self.show_file_dialog_error(ui, &format!("Image named '{dup}' was already added."));
                return false;
            }
        }

        let Some(mut info) = ui.gfx.load_png(filename, storage_type) else {
            self.show_file_dialog_error(
                ui,
                &format!("Failed to load image from file '{filename}'."),
            );
            return false;
        };

        let Some(img) = self.map().selected_image() else {
            return false;
        };
        {
            let mut i = img.borrow_mut();
            i.free();
            renet_image::manipulation::convert_to_rgba(&mut info);
            renet_image::manipulation::dilate_image(&mut info);
            i.assign(info);
            i.name = name;
            i.external = is_vanilla_image(&i.name) as i32;

            i.load_automapper();
            let mut flags = ui.gfx.texture_load_flags();
            if i.width % 16 != 0 || i.height % 16 != 0 {
                flags = 0;
            }
            i.texture = ui
                .gfx
                .load_texture_raw(&i.image_info(), flags, Some(filename));
        }

        let m = self.map_mut();
        m.sort_images();
        m.select_image(&img);
        self.on_dialog_close_ui(ui);
        true
    }

    /// `ReplaceImageCallback`.
    pub(crate) fn callback_replace_image(
        ed: &mut Editor,
        ui: &mut UiCtx<'_>,
        filename: &str,
        storage_type: i32,
    ) -> bool {
        ed.replace_image(ui, filename, storage_type, true)
    }

    /// `AddImage`.
    pub(crate) fn callback_add_image(
        ed: &mut Editor,
        ui: &mut UiCtx<'_>,
        filename: &str,
        storage_type: i32,
    ) -> bool {
        // check if we have that image already
        let name = resource_name(filename);
        let dup = ed
            .map()
            .images
            .iter()
            .find(|i| i.borrow().name == name)
            .map(|i| i.borrow().name.clone());
        if let Some(dup) = dup {
            ed.show_file_dialog_error(ui, &format!("Image named '{dup}' was already added."));
            return false;
        }

        if ed.map().images.len() >= MAX_MAPIMAGES as usize {
            ed.popup_event_type = POPEVENT_IMAGE_MAX;
            ed.popup_event_activated = true;
            return false;
        }

        let Some(mut info) = ui.gfx.load_png(filename, storage_type) else {
            ed.show_file_dialog_error(ui, &format!("Failed to load image from file '{filename}'."));
            return false;
        };

        let mut img = EditorImage::new(&ed.map().shared);
        img.external = is_vanilla_image(&name) as i32;

        renet_image::manipulation::convert_to_rgba(&mut info);
        renet_image::manipulation::dilate_image(&mut info);
        img.assign(info);

        let mut flags = ui.gfx.texture_load_flags();
        if img.width % 16 != 0 || img.height % 16 != 0 {
            flags = 0;
        }
        img.texture = ui
            .gfx
            .load_texture_raw(&img.image_info(), flags, Some(filename));
        img.name = name;
        img.load_automapper();
        let img = img.into_ref();
        let m = ed.map_mut();
        m.images.push(img.clone());
        m.sort_images();
        m.select_image(&img);
        ed.on_dialog_close_ui(ui);
        true
    }

    /// `AddSound`.
    pub(crate) fn callback_add_sound(
        ed: &mut Editor,
        ui: &mut UiCtx<'_>,
        filename: &str,
        storage_type: i32,
    ) -> bool {
        // check if we have that sound already
        let name = resource_name(filename);
        let dup = ed
            .map()
            .sounds
            .iter()
            .find(|s| s.borrow().name == name)
            .map(|s| s.borrow().name.clone());
        if let Some(dup) = dup {
            ed.show_file_dialog_error(ui, &format!("Sound named '{dup}' was already added."));
            return false;
        }

        if ed.map().sounds.len() >= MAX_MAPSOUNDS as usize {
            ed.popup_event_type = POPEVENT_SOUND_MAX;
            ed.popup_event_activated = true;
            return false;
        }

        // load external
        let Some(data) = ed.env.storage.read_file(filename, storage_type) else {
            ed.show_file_dialog_error(ui, &format!("Failed to open sound file '{filename}'."));
            return false;
        };

        // load sound
        let sound_id = ed
            .map()
            .shared
            .sound()
            .map_or(-1, |s| s.load_opus_from_mem(&data, true, filename));
        if sound_id == -1 {
            ed.show_file_dialog_error(ui, &format!("Failed to load sound from file '{filename}'."));
            return false;
        }

        // add sound
        let mut sound = EditorSound::new(&ed.map().shared);
        sound.sound_id = sound_id;
        sound.data = Some(data);
        sound.name = name;
        let sound = sound.into_ref();
        let m = ed.map_mut();
        m.sounds.push(sound.clone());
        m.select_sound(&sound);
        ed.on_dialog_close_ui(ui);
        true
    }

    /// `ReplaceSound`.
    pub(crate) fn replace_sound(
        &mut self,
        ui: &mut UiCtx<'_>,
        filename: &str,
        storage_type: i32,
        check_duplicate: bool,
    ) -> bool {
        // check if we have that sound already
        let name = resource_name(filename);
        if check_duplicate {
            let dup = self
                .map()
                .sounds
                .iter()
                .find(|s| s.borrow().name == name)
                .map(|s| s.borrow().name.clone());
            if let Some(dup) = dup {
                self.show_file_dialog_error(ui, &format!("Sound named '{dup}' was already added."));
                return false;
            }
        }

        // load external
        let Some(data) = self.env.storage.read_file(filename, storage_type) else {
            self.show_file_dialog_error(ui, &format!("Failed to open sound file '{filename}'."));
            return false;
        };

        // load sound
        let sound_id = self
            .map()
            .shared
            .sound()
            .map_or(-1, |s| s.load_opus_from_mem(&data, true, filename));
        if sound_id == -1 {
            self.show_file_dialog_error(
                ui,
                &format!("Failed to load sound from file '{filename}'."),
            );
            return false;
        }

        let Some(sound) = self.map().selected_sound() else {
            return false;
        };

        {
            let mut s = sound.borrow_mut();
            if self.toolbar_preview_sound == s.sound_id {
                self.toolbar_preview_sound = sound_id;
            }

            // unload sample
            if let Some(snd) = s.map.sound() {
                snd.unload_sample(s.sound_id);
            }

            // replace sound
            s.name = name;
            s.sound_id = sound_id;
            s.data = Some(data);
        }

        self.map_mut().select_sound(&sound);
        self.on_dialog_close_ui(ui);
        true
    }

    /// `ReplaceSoundCallback`.
    pub(crate) fn callback_replace_sound(
        ed: &mut Editor,
        ui: &mut UiCtx<'_>,
        filename: &str,
        storage_type: i32,
    ) -> bool {
        ed.replace_sound(ui, filename, storage_type, true)
    }

    /// `CallbackSaveImage`.
    pub(crate) fn callback_save_image(
        ed: &mut Editor,
        ui: &mut UiCtx<'_>,
        filename: &str,
        storage_type: i32,
    ) -> bool {
        assert!(
            storage_type == TYPE_SAVE,
            "Saving only allowed for IStorage::TYPE_SAVE"
        );

        let Some(img) = ed.map().selected_image() else {
            return false;
        };
        let info = img.borrow().image_info();
        let file = ed
            .env
            .storage
            .open_file(filename, IOFLAG_WRITE, storage_type)
            .map(|(f, _)| f);
        if renet_image::png::save_png_file(file, filename, &info).is_ok() {
            ed.on_dialog_close_ui(ui);
            true
        } else {
            ed.show_file_dialog_error(ui, &format!("Failed to write image to file '{filename}'."));
            false
        }
    }

    /// `CallbackSaveSound`.
    pub(crate) fn callback_save_sound(
        ed: &mut Editor,
        ui: &mut UiCtx<'_>,
        filename: &str,
        storage_type: i32,
    ) -> bool {
        assert!(
            storage_type == TYPE_SAVE,
            "Saving only allowed for IStorage::TYPE_SAVE"
        );

        let Some(sound) = ed.map().selected_sound() else {
            return false;
        };
        if let Some((mut file, _)) = ed
            .env
            .storage
            .open_file(filename, IOFLAG_WRITE, storage_type)
        {
            use std::io::Write;
            let s = sound.borrow();
            let _ = file.write_all(s.data.as_deref().unwrap_or(&[]));
            drop(file);
            ed.on_dialog_close_ui(ui);
            return true;
        }
        ed.show_file_dialog_error(ui, &format!("Failed to open file '{filename}'."));
        false
    }

    /// The "Add image" quick action.
    pub(crate) fn show_add_image_dialog(&mut self, ui: &mut UiCtx<'_>) {
        self.show_file_dialog(
            ui,
            TYPE_ALL,
            FileType::Image,
            "Add image",
            "Add",
            "mapres",
            "",
            Self::callback_add_image,
        );
    }

    /// The "Add sound" button of the sounds toolbox.
    pub(crate) fn show_add_sound_dialog(&mut self, ui: &mut UiCtx<'_>) {
        self.show_file_dialog(
            ui,
            TYPE_ALL,
            FileType::Sound,
            "Add sound",
            "Add",
            "mapres",
            "",
            Self::callback_add_sound,
        );
    }

    /// `LayerSelectImage`.
    pub(crate) fn layer_select_image(&mut self, ui: &mut UiCtx<'_>) {
        if !self.is_non_game_tile_layer_selected() {
            return;
        }
        let Some(layer) = self.map().selected_layer(0) else {
            return;
        };
        let image = layer.borrow().tiles().map_or(-1, |t| t.image);

        // `static SLayerPopupContext s_LayerPopupContext = {}`: no layers.
        self.render_layers_state.layer_popup_layers.clear();
        self.render_layers_state.layer_popup_layer_indices.clear();
        let (x, y) = (ui.mouse_x(), ui.mouse_y());
        ui.do_popup_menu(
            sid("s_LayerSelectImagePopupContext"),
            x,
            y,
            150.0,
            300.0,
            editor_popup(Editor::popup_layer),
            PopupMenuProperties::default(),
        );
        self.popup_select_image_invoke(ui, image, x, y);
    }

    /// Right click on an image of the images toolbox.
    pub(crate) fn open_popup_image(&mut self, ui: &mut UiCtx<'_>) {
        let external = self
            .map()
            .selected_image()
            .is_some_and(|i| i.borrow().external != 0);
        let height = if external { 73.0 } else { 107.0 };
        let (x, y) = (ui.mouse_x(), ui.mouse_y());
        ui.do_popup_menu(
            sid("s_PopupImageId"),
            x,
            y,
            140.0,
            height,
            editor_popup(Editor::popup_image),
            PopupMenuProperties::default(),
        );
    }

    /// Right click on a sound of the sounds toolbox.
    pub(crate) fn open_popup_sound(&mut self, ui: &mut UiCtx<'_>) {
        let (x, y) = (ui.mouse_x(), ui.mouse_y());
        ui.do_popup_menu(
            sid("s_PopupSoundId"),
            x,
            y,
            140.0,
            90.0,
            editor_popup(Editor::popup_sound),
            PopupMenuProperties::default(),
        );
    }

    /// The re-import part of `PopupImage`/`PopupSound`: finds the file in
    /// the mapres folder and selects it or asks which one to use.
    fn reimport_find(
        &mut self,
        ui: &mut UiCtx<'_>,
        context: &Rc<RefCell<SelectionPopupContext>>,
        filename: &str,
        kind: &str,
    ) {
        let mut entries = BTreeSet::new();
        self.env
            .storage
            .find_files(filename, "mapres", TYPE_ALL, &mut entries);
        let n = {
            let mut c = context.borrow_mut();
            c.reset();
            c.entries.extend(entries);
            c.entries.len()
        };
        if n == 0 {
            self.show_file_dialog_error(
                ui,
                &format!("Error: could not find {kind} '{filename}' in the mapres folder."),
            );
        } else if n == 1 {
            context.borrow_mut().selection = Some(0);
        } else {
            context.borrow_mut().message = format!("Select the wanted {kind}:");
            let (x, y) = (ui.mouse_x(), ui.mouse_y());
            ui.show_popup_selection(x, y, context);
        }
    }

    /// `PopupImage`.
    pub(crate) fn popup_image(
        &mut self,
        ui: &mut UiCtx<'_>,
        mut view: UiRect,
        _active: bool,
    ) -> PopupResult {
        let row_height = 12.0;

        let mut slot;
        (slot, view) = view.h_split_top(row_height);
        let Some(img) = self.map().selected_image() else {
            return PopupResult::CloseCurrent;
        };

        if img.borrow().external == 0 {
            let input = IMAGE_RENAME_INPUT.with(|i| i.clone());

            slot = slot.v_margin(5.0);
            let label;
            (label, slot) = slot.v_split_left(35.0);
            let (_, edit_box) = slot.v_split_left(row_height - 2.0);
            ui.label(&label, "Name:", row_height - 2.0, TEXTALIGN_ML);

            let name = img.borrow().name.clone();
            if *input.string() != *name {
                input.set(&name);
            }
            if self.do_edit_box(
                ui,
                &input,
                &edit_box,
                row_height - 2.0,
                renet_graphics::Corners::ALL,
                None,
                &[],
            ) {
                img.borrow_mut().name = input.string().to_owned();
                self.map().on_modify();
            }

            (_, view) = view.h_split_top(5.0);
            (slot, view) = view.h_split_top(row_height);
        }

        let external = img.borrow().external != 0;
        let vanilla = is_vanilla_image(&img.borrow().name);
        if external {
            if self.do_button_menu_item(
                ui,
                sid("PopupImage::s_ExternalButton"),
                "Embed",
                0,
                &slot,
                BUTTONFLAG_LEFT,
                Some("Embed the image into the map file."),
            ) != 0
            {
                if img.borrow().data.is_none() {
                    self.show_file_dialog_error(
                        ui,
                        "Embedding is not possible because the image could not be loaded.",
                    );
                    return PopupResult::KeepOpen;
                }
                img.borrow_mut().external = 0;
                return PopupResult::CloseCurrent;
            }
            (_, view) = view.h_split_top(5.0);
            (slot, view) = view.h_split_top(row_height);
        } else if vanilla {
            if self.do_button_menu_item(
                ui,
                sid("PopupImage::s_ExternalButton"),
                "Make external",
                0,
                &slot,
                BUTTONFLAG_LEFT,
                Some("Remove the image from the map file."),
            ) != 0
            {
                img.borrow_mut().external = 1;
                return PopupResult::CloseCurrent;
            }
            (_, view) = view.h_split_top(5.0);
            (slot, view) = view.h_split_top(row_height);
        }

        let context = IMAGE_SELECTION_POPUP.with(|c| c.clone());
        if self.do_button_menu_item(
            ui,
            sid("PopupImage::s_ReimportButton"),
            "Re-import",
            0,
            &slot,
            BUTTONFLAG_LEFT,
            Some("Re-import the image from the mapres folder."),
        ) != 0
        {
            let filename = format!("{}.png", img.borrow().name);
            self.reimport_find(ui, &context, &filename, "image");
        }
        let selection = context.borrow().selected().map(str::to_owned);
        if let Some(selection) = selection {
            let was_external = img.borrow().external;
            let result = self.replace_image(ui, &selection, TYPE_ALL, false);
            img.borrow_mut().external = was_external;
            context.borrow_mut().reset();
            return if result {
                PopupResult::CloseCurrent
            } else {
                PopupResult::KeepOpen
            };
        }

        (_, view) = view.h_split_top(5.0);
        (slot, view) = view.h_split_top(row_height);
        if self.do_button_menu_item(
            ui,
            sid("PopupImage::s_ReplaceButton"),
            "Replace",
            0,
            &slot,
            BUTTONFLAG_LEFT,
            Some("Replace the image with a new one."),
        ) != 0
        {
            self.show_file_dialog(
                ui,
                TYPE_ALL,
                FileType::Image,
                "Replace image",
                "Replace",
                "mapres",
                "",
                Self::callback_replace_image,
            );
            return PopupResult::CloseCurrent;
        }

        (_, view) = view.h_split_top(5.0);
        (slot, view) = view.h_split_top(row_height);
        if self.do_button_menu_item(
            ui,
            sid("PopupImage::s_RemoveButton"),
            "Remove",
            0,
            &slot,
            BUTTONFLAG_LEFT,
            Some("Remove the image from the map."),
        ) != 0
        {
            let selected = self.map().selected_image;
            if self.map().is_image_used(selected) {
                self.popup_event_type = POPEVENT_REMOVE_USED_IMAGE;
                self.popup_event_activated = true;
            } else {
                let m = self.map_mut();
                m.images.remove(selected as usize);
                m.modify_image_index(&mut |i| crate::popups::modify_index_deleted(i, selected));
            }
            return PopupResult::CloseCurrent;
        }

        if img.borrow().external == 0 {
            (_, view) = view.h_split_top(5.0);
            (slot, _) = view.h_split_top(row_height);
            if self.do_button_menu_item(
                ui,
                sid("PopupImage::s_ExportButton"),
                "Export",
                0,
                &slot,
                BUTTONFLAG_LEFT,
                Some("Export the image to a separate file."),
            ) != 0
            {
                if img.borrow().data.is_none() {
                    self.show_file_dialog_error(
                        ui,
                        "Exporting is not possible because the image could not be loaded.",
                    );
                    return PopupResult::KeepOpen;
                }
                let name = img.borrow().name.clone();
                self.show_file_dialog(
                    ui,
                    TYPE_SAVE,
                    FileType::Image,
                    "Save image",
                    "Save",
                    "mapres",
                    &name,
                    Self::callback_save_image,
                );
                return PopupResult::CloseCurrent;
            }
        }

        PopupResult::KeepOpen
    }

    /// `PopupSound`.
    pub(crate) fn popup_sound(
        &mut self,
        ui: &mut UiCtx<'_>,
        mut view: UiRect,
        _active: bool,
    ) -> PopupResult {
        let row_height = 12.0;

        let mut slot;
        (slot, view) = view.h_split_top(row_height);
        let Some(sound) = self.map().selected_sound() else {
            return PopupResult::CloseCurrent;
        };

        let context = SOUND_SELECTION_POPUP.with(|c| c.clone());

        let input = SOUND_RENAME_INPUT.with(|i| i.clone());
        slot = slot.v_margin(5.0);
        let label;
        (label, slot) = slot.v_split_left(35.0);
        let (_, edit_box) = slot.v_split_left(row_height - 2.0);
        ui.label(&label, "Name:", row_height - 2.0, TEXTALIGN_ML);

        let name = sound.borrow().name.clone();
        if *input.string() != *name {
            input.set(&name);
        }
        if self.do_edit_box(
            ui,
            &input,
            &edit_box,
            row_height - 2.0,
            renet_graphics::Corners::ALL,
            None,
            &[],
        ) {
            sound.borrow_mut().name = input.string().to_owned();
            self.map().on_modify();
        }

        (_, view) = view.h_split_top(5.0);
        (slot, view) = view.h_split_top(row_height);

        if self.do_button_menu_item(
            ui,
            sid("PopupSound::s_ReimportButton"),
            "Re-import",
            0,
            &slot,
            BUTTONFLAG_LEFT,
            Some("Re-import the sound from the mapres folder."),
        ) != 0
        {
            let filename = format!("{}.opus", sound.borrow().name);
            self.reimport_find(ui, &context, &filename, "sound");
        }
        let selection = context.borrow().selected().map(str::to_owned);
        if let Some(selection) = selection {
            let result = self.replace_sound(ui, &selection, TYPE_ALL, false);
            context.borrow_mut().reset();
            return if result {
                PopupResult::CloseCurrent
            } else {
                PopupResult::KeepOpen
            };
        }

        (_, view) = view.h_split_top(5.0);
        (slot, view) = view.h_split_top(row_height);
        if self.do_button_menu_item(
            ui,
            sid("PopupSound::s_ReplaceButton"),
            "Replace",
            0,
            &slot,
            BUTTONFLAG_LEFT,
            Some("Replace the sound with a new one."),
        ) != 0
        {
            self.show_file_dialog(
                ui,
                TYPE_ALL,
                FileType::Sound,
                "Replace sound",
                "Replace",
                "mapres",
                "",
                Self::callback_replace_sound,
            );
            return PopupResult::CloseCurrent;
        }

        (_, view) = view.h_split_top(5.0);
        (slot, view) = view.h_split_top(row_height);
        if self.do_button_menu_item(
            ui,
            sid("PopupSound::s_RemoveButton"),
            "Remove",
            0,
            &slot,
            BUTTONFLAG_LEFT,
            Some("Remove the sound from the map."),
        ) != 0
        {
            let selected = self.map().selected_sound;
            if self.map().is_sound_used(selected) {
                self.popup_event_type = POPEVENT_REMOVE_USED_SOUND;
                self.popup_event_activated = true;
            } else {
                let m = self.map_mut();
                m.sounds.remove(selected as usize);
                m.modify_sound_index(&mut |i| crate::popups::modify_index_deleted(i, selected));
                self.toolbar_preview_sound = -1;
            }
            return PopupResult::CloseCurrent;
        }

        (_, view) = view.h_split_top(5.0);
        (slot, _) = view.h_split_top(row_height);
        if self.do_button_menu_item(
            ui,
            sid("PopupSound::s_ExportButton"),
            "Export",
            0,
            &slot,
            BUTTONFLAG_LEFT,
            Some("Export the sound to a separate file."),
        ) != 0
        {
            if sound.borrow().data.is_none() {
                self.show_file_dialog_error(
                    ui,
                    "Exporting is not possible because the sound could not be loaded.",
                );
                return PopupResult::KeepOpen;
            }
            let name = sound.borrow().name.clone();
            self.show_file_dialog(
                ui,
                TYPE_SAVE,
                FileType::Sound,
                "Save sound",
                "Save",
                "mapres",
                &name,
                Self::callback_save_sound,
            );
            return PopupResult::CloseCurrent;
        }

        PopupResult::KeepOpen
    }
}
