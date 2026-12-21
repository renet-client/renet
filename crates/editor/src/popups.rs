//! Port of `popups.cpp`: the editor's popup menus.
//!
//! The C++ popups are static functions that get the editor as their
//! context (`void *pContext`). Here a popup is a closure that reaches the
//! editor through [`with_editor`]: while the editor renders its popup
//! menus (`Ui()->RenderPopupMenus()`), a thread-local pointer to it is set,
//! like the `this` the C++ editor passes.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use renet_graphics::Corners;
use renet_map::mapitems::LAYERTYPE_TILES;
use renet_text::{TEXTALIGN_MC, TEXTALIGN_ML};
use renet_ui::{
    BUTTONFLAG_LEFT, ConfirmPopupContext, ConfirmationResult, HOTKEY_ENTER, LabelProperties,
    LineInputNumber, MessagePopupContext, PopupMenuProperties, PopupResult, UiCtx, UiId, UiRect,
    font_icon,
};

use crate::editor::*;
use crate::editor_ui::{DANGEROUS_ACTION, POSITIVE_ACTION};
use crate::file_browser::FileType;
use crate::quick_actions::QuickAction;
use renet_engine::storage::TYPE_ALL;

thread_local! {
    static EDITOR: Cell<*mut Editor> = const { Cell::new(std::ptr::null_mut()) };
}

/// Runs `f` with the editor that is rendering its popups.
///
/// # Panics
/// Outside of [`render_popup_menus`].
pub(crate) fn with_editor<R>(f: impl FnOnce(&mut Editor) -> R) -> R {
    let p = EDITOR.with(|e| e.get());
    assert!(!p.is_null(), "editor popup rendered outside of the editor");
    // SAFETY: set by `render_popup_menus` from a `&mut Editor` that is not
    // used while the popups render.
    f(unsafe { &mut *p })
}

/// `Ui()->RenderPopupMenus()` + `FreeDynamicPopupMenus()`.
pub(crate) fn render_popup_menus(editor: &mut Editor, ui: &mut UiCtx<'_>) {
    let p: *mut Editor = editor;
    let old = EDITOR.with(|e| e.replace(p));
    ui.render_popup_menus();
    EDITOR.with(|e| e.set(old));

    // `FreeDynamicPopupMenus`
    // SAFETY: the popups no longer use the pointer.
    let editor = unsafe { &mut *p };
    editor
        .popup_message_contexts
        .retain(|_, c| ui.is_popup_open_id(c.borrow().id()));
}

/// A popup whose render function is a method of the editor.
pub(crate) fn editor_popup(
    f: fn(&mut Editor, &mut UiCtx<'_>, UiRect, bool) -> PopupResult,
) -> Rc<RefCell<dyn renet_ui::PopupMenu>> {
    Rc::new(RefCell::new(
        move |ui: &mut UiCtx<'_>, view: UiRect, active: bool| {
            with_editor(|ed| f(ed, ui, view, active))
        },
    ))
}

/// `CEditor::ShowFileDialogError` (the popup part).
pub(crate) fn show_message_popup(editor: &mut Editor, ui: &mut UiCtx<'_>, message: &str) {
    let context = if let Some(c) = editor.popup_message_contexts.get(message) {
        let id = c.borrow().id();
        ui.close_popup_menu(id, false);
        c.clone()
    } else {
        let mut c = MessagePopupContext::new();
        c.error_color();
        c.message = message.to_string();
        let c = Rc::new(RefCell::new(c));
        editor
            .popup_message_contexts
            .insert(message.to_string(), c.clone());
        c
    };
    let (x, y) = (ui.mouse_x(), ui.mouse_y());
    ui.show_popup_message(x, y, &context);
}

/// `PopupEvent` at the given rect.
pub(crate) fn do_popup_event(
    editor: &mut Editor,
    ui: &mut UiCtx<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) {
    let id = editor.ids.popup_event;
    ui.do_popup_menu(
        id,
        x,
        y,
        w,
        h,
        editor_popup(Editor::popup_event),
        PopupMenuProperties::default(),
    );
}

/// The File, Tools and Settings menus of the menu bar.
pub(crate) fn open_popup_menu(
    editor: &mut Editor,
    ui: &mut UiCtx<'_>,
    index: usize,
    x: f32,
    y: f32,
    props: PopupMenuProperties,
) {
    let (id, w, h, f): (
        _,
        f32,
        f32,
        fn(&mut Editor, &mut UiCtx<'_>, UiRect, bool) -> PopupResult,
    ) = match index {
        0 => (
            editor.ids.popup_menu_file,
            120.0,
            210.0,
            Editor::popup_menu_file,
        ),
        1 => (
            editor.ids.popup_menu_tools,
            200.0,
            78.0,
            Editor::popup_menu_tools,
        ),
        _ => (
            editor.ids.popup_menu_settings,
            280.0,
            148.0,
            Editor::popup_menu_settings,
        ),
    };
    ui.do_popup_menu(id, x, y, w, h, editor_popup(f), props);
}

/// `m_PopupMapTab`: `DoPopupMenu(&m_PopupMapTab, ..., CPopupMapTab::Render)`.
pub(crate) fn open_popup_map_tab(editor: &mut Editor, ui: &mut UiCtx<'_>, index: usize) {
    editor.popup_map_tab_selected_map = index;
    let (x, y) = (ui.mouse_x(), ui.mouse_y());
    ui.do_popup_menu(
        editor.ids.popup_map_tab,
        x,
        y,
        120.0,
        80.0,
        editor_popup(Editor::popup_map_tab),
        PopupMenuProperties::default(),
    );
}

impl Editor {
    /// `CPopupMapTab::Render`.
    fn popup_map_tab(&mut self, ui: &mut UiCtx<'_>, view: UiRect, _active: bool) -> PopupResult {
        let selected_map_index = self.popup_map_tab_selected_map;
        let Some(filename) = self
            .maps
            .get(selected_map_index)
            .map(|m| m.filename.clone())
        else {
            return PopupResult::CloseCurrent;
        };
        let saving = self.is_saving(&filename);
        let saved = !filename.is_empty();

        let (slot, view) = view.h_split_top(12.0);
        if self.do_button_menu_item(
            ui,
            sid("CPopupMapTab:m_CloseButtonId"),
            "Close",
            if saving { -1 } else { 0 },
            &slot,
            BUTTONFLAG_LEFT,
            Some("Close this map."),
        ) != 0
        {
            self.close_map(ui, selected_map_index, true);
            return PopupResult::CloseCurrent;
        }

        let (_, view) = view.h_split_top(10.0);
        let (slot, view) = view.h_split_top(12.0);
        if self.do_button_menu_item(
            ui,
            sid("CPopupMapTab:m_CopyNameButtonId"),
            "Copy name",
            if saved { 0 } else { -1 },
            &slot,
            BUTTONFLAG_LEFT,
            Some("Copy the name of this map to the clipboard."),
        ) != 0
        {
            let name = crate::file_browser::split_file_extension(crate::file_browser::fs_filename(
                &filename,
            ))
            .to_string();
            ui.input.set_clipboard_text(&name);
            return PopupResult::CloseCurrent;
        }

        let (_, view) = view.h_split_top(2.0);
        let (slot, view) = view.h_split_top(12.0);
        if self.do_button_menu_item(
            ui,
            sid("CPopupMapTab:m_CopyPathButtonId"),
            "Copy path",
            if saved { 0 } else { -1 },
            &slot,
            BUTTONFLAG_LEFT,
            Some("Copy the path of this map to the clipboard."),
        ) != 0
        {
            ui.input.set_clipboard_text(&filename);
            return PopupResult::CloseCurrent;
        }

        let (_, view) = view.h_split_top(10.0);
        let (slot, _) = view.h_split_top(12.0);
        if self.do_button_menu_item(
            ui,
            sid("CPopupMapTab:m_ShowFileButtonId"),
            "Show file",
            if saved { 0 } else { -1 },
            &slot,
            BUTTONFLAG_LEFT,
            Some("Show this map in the file browser."),
        ) != 0
        {
            let storage = self.env.storage.clone();
            let mut found_map = false;
            for check_storage_type in renet_engine::storage::TYPE_SAVE..storage.num_paths() {
                if storage.file_exists(&filename, check_storage_type) {
                    // TODO: Select the map file directly instead of opening the parent folder. See https://github.com/ddnet/ddnet/issues/11334
                    let Some(parent_directory) = renet_engine::storage::fs_parent_dir(&filename)
                    else {
                        self.show_file_dialog_error(
                            ui,
                            &format!(
                                "Failed to determine parent folder for map file '{filename}'."
                            ),
                        );
                        found_map = true;
                        break;
                    };
                    let complete_path =
                        storage.get_complete_path(check_storage_type, &parent_directory);
                    if !self.client().view_file(&complete_path) {
                        self.show_file_dialog_error(
                            ui,
                            &format!("Failed to open the folder '{complete_path}'."),
                        );
                    }
                    found_map = true;
                    break;
                }
            }
            if !found_map {
                self.show_file_dialog_error(
                    ui,
                    &format!("The map file '{filename}' could not be found."),
                );
            }
            return PopupResult::CloseCurrent;
        }

        PopupResult::KeepOpen
    }
}

pub(crate) fn open_popup_animate_settings(editor: &mut Editor, ui: &mut UiCtx<'_>, x: f32, y: f32) {
    let id = editor.ids.popup_animate_settings;
    ui.do_popup_menu(
        id,
        x,
        y,
        150.0,
        37.0,
        editor_popup(Editor::popup_animate_settings),
        PopupMenuProperties::default(),
    );
}

pub(crate) fn open_popup_proof_mode(editor: &mut Editor, ui: &mut UiCtx<'_>, x: f32, y: f32) {
    let id = editor.ids.popup_proof_mode;
    ui.do_popup_menu(
        id,
        x,
        y,
        60.0,
        36.0,
        editor_popup(Editor::popup_proof_mode),
        PopupMenuProperties::default(),
    );
}

pub(crate) fn open_popup_grid_settings(editor: &mut Editor, ui: &mut UiCtx<'_>, x: f32, y: f32) {
    editor.map_grid_do_settings_popup(ui, renet_graphics::Vec2::new(x, y));
}

pub(crate) fn open_popup_group(editor: &mut Editor, ui: &mut UiCtx<'_>) {
    let id = editor.render_layers_state.popup_group_id;
    let (x, y) = (ui.mouse_x(), ui.mouse_y());
    ui.do_popup_menu(
        id,
        x,
        y,
        145.0,
        256.0,
        editor_popup(Editor::popup_group),
        PopupMenuProperties::default(),
    );
}

pub(crate) fn open_popup_layer(editor: &mut Editor, ui: &mut UiCtx<'_>) {
    let id = editor.render_layers_state.layer_popup_id;
    let (x, y) = (ui.mouse_x(), ui.mouse_y());
    ui.do_popup_menu(
        id,
        x,
        y,
        150.0,
        300.0,
        editor_popup(Editor::popup_layer),
        PopupMenuProperties::default(),
    );
}

thread_local! {
    /// The `static int s_*Button` ids of the popups.
    static STATIC_IDS: RefCell<std::collections::HashMap<String, UiId>> =
        RefCell::new(std::collections::HashMap::new());
    /// `static CUi::SConfirmPopupContext s_ConfirmPopupContext` of the tools menu.
    static TOOLS_CONFIRM: Rc<RefCell<ConfirmPopupContext>> =
        Rc::new(RefCell::new(ConfirmPopupContext::new()));
    /// `static CLineInputNumber s_SpeedInput` of the animation settings.
    static SPEED_INPUT: LineInputNumber = LineInputNumber::new();
}

/// The address of a popup's `static` button (one id per name).
pub(crate) fn sid(name: &str) -> UiId {
    STATIC_IDS.with(|m| {
        *m.borrow_mut()
            .entry(name.to_owned())
            .or_insert_with(UiId::new_unique)
    })
}

/// `static SPopupMenuId s_PopupEntitiesId`.
fn open_popup_entities(editor: &mut Editor, ui: &mut UiCtx<'_>, x: f32, y: f32) {
    let h = editor.select_entities_files.len() as f32 * 14.0 + 10.0;
    ui.do_popup_menu(
        sid("s_PopupEntitiesId"),
        x,
        y,
        250.0,
        h,
        editor_popup(Editor::popup_entities),
        PopupMenuProperties::default(),
    );
}

impl Editor {
    /// One `DoButton_MenuItem` row of the File menu calling a quick action.
    fn menu_file_item(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: &mut UiRect,
        gap: f32,
        qa: QuickAction,
        label: Option<&str>,
        checked: i32,
    ) -> bool {
        if gap > 0.0 {
            (_, *view) = view.h_split_top(gap);
        }
        let slot;
        (slot, *view) = view.h_split_top(12.0);
        if self.do_button_menu_item(
            ui,
            self.qa.id(qa),
            label.unwrap_or(qa.label()),
            checked,
            &slot,
            BUTTONFLAG_LEFT,
            Some(qa.description()),
        ) != 0
        {
            self.qa_call(ui, qa);
            return true;
        }
        false
    }

    /// `PopupMenuFile`.
    fn popup_menu_file(&mut self, ui: &mut UiCtx<'_>, view: UiRect, _active: bool) -> PopupResult {
        use QuickAction as Q;
        let mut view = view;
        let load_ingame_disabled = if self.qa_disabled(Q::LoadIngameMap) {
            -1
        } else {
            0
        };
        let items: [(f32, QuickAction, Option<&str>, i32); 11] = [
            (0.0, Q::NewMap, Some("New"), 0),
            (10.0, Q::LoadMap, Some("Load"), 0),
            (2.0, Q::LoadIngameMap, None, load_ingame_disabled),
            (10.0, Q::AppendMap, Some("Append"), 0),
            (10.0, Q::Save, None, 0),
            (2.0, Q::SaveAs, None, 0),
            (2.0, Q::SaveCopy, None, 0),
            (10.0, Q::MapDetails, None, 0),
            (2.0, Q::TestMapLocally, None, 0),
            (10.0, Q::CloseMap, None, 0),
            (10.0, Q::Exit, None, 0),
        ];
        for (gap, qa, label, checked) in items {
            if self.menu_file_item(ui, &mut view, gap, qa, label, checked) {
                return PopupResult::CloseCurrent;
            }
        }
        PopupResult::KeepOpen
    }

    /// `PopupMenuTools`.
    fn popup_menu_tools(&mut self, ui: &mut UiCtx<'_>, view: UiRect, _active: bool) -> PopupResult {
        let mut view = view;
        let mut slot;
        (slot, view) = view.h_split_top(12.0);
        let confirm = TOOLS_CONFIRM.with(|c| c.clone());
        if self.do_button_menu_item(
            ui,
            sid("s_RemoveUnusedEnvelopesButton"),
            "Remove unused envelopes",
            0,
            &slot,
            BUTTONFLAG_LEFT,
            Some("Remove all unused envelopes from the map."),
        ) != 0
        {
            {
                let mut c = confirm.borrow_mut();
                c.reset();
                c.yes_no_buttons(|s| (self.localize)(s));
                c.message =
                    "Are you sure that you want to remove all unused envelopes from this map?"
                        .to_owned();
            }
            ui.show_popup_confirm(slot.x + slot.w, slot.y, &confirm);
        }
        let result = confirm.borrow().result;
        if result == ConfirmationResult::Confirmed {
            self.remove_unused_envelopes();
        }
        if result != ConfirmationResult::Unset {
            confirm.borrow_mut().reset();
            return PopupResult::CloseCurrent;
        }

        (_, view) = view.h_split_top(2.0);
        (slot, view) = view.h_split_top(12.0);
        if self.do_button_menu_item(
            ui,
            sid("s_BorderButton"),
            "Place border",
            0,
            &slot,
            BUTTONFLAG_LEFT,
            Some("Place tiles in a 2-tile wide border at the edges of the selected tile layer."),
        ) != 0
        {
            let ok = self
                .map()
                .selected_layer_type(0, LAYERTYPE_TILES)
                .is_some_and(|l| {
                    let l = l.borrow();
                    let t = l.tiles().unwrap();
                    !t.has_tele && !t.has_speedup && !t.has_switch && !t.has_front && !t.has_tune
                });
            if ok {
                self.popup_event_type = POPEVENT_PLACE_BORDER_TILES;
                self.popup_event_activated = true;
            } else {
                self.show_file_dialog_error(ui, "No tile layer selected");
            }
        }

        (_, view) = view.h_split_top(2.0);
        (slot, view) = view.h_split_top(12.0);
        let qa = QuickAction::GotoPosition;
        if self.do_button_menu_item(
            ui,
            self.qa.id(qa),
            qa.label(),
            0,
            &slot,
            BUTTONFLAG_LEFT,
            Some(qa.description()),
        ) != 0
        {
            self.qa_call(ui, qa);
        }

        (_, view) = view.h_split_top(2.0);
        (slot, view) = view.h_split_top(12.0);
        if self.do_button_menu_item(
            ui,
            sid("s_TileArtButton"),
            "Add tile art",
            0,
            &slot,
            BUTTONFLAG_LEFT,
            Some("Generate tile art from image."),
        ) != 0
        {
            self.show_file_dialog(
                ui,
                TYPE_ALL,
                FileType::Image,
                "Add tile art",
                "Open",
                "mapres",
                "",
                Editor::callback_add_tile_art,
            );
            return PopupResult::CloseCurrent;
        }

        (_, view) = view.h_split_top(2.0);
        (slot, _) = view.h_split_top(12.0);
        if self.do_button_menu_item(
            ui,
            sid("s_QuadArtButton"),
            "Add quad art",
            0,
            &slot,
            BUTTONFLAG_LEFT,
            Some("Generate quad art from image."),
        ) != 0
        {
            self.show_file_dialog(
                ui,
                TYPE_ALL,
                FileType::Image,
                "Add quad art",
                "Open",
                "mapres",
                "",
                Editor::callback_add_quad_art,
            );
            return PopupResult::CloseCurrent;
        }

        PopupResult::KeepOpen
    }

    /// A "Label  [No|Yes]" row of the settings menu; returns the new value
    /// when a button was pressed.
    #[allow(clippy::too_many_arguments)]
    fn settings_no_yes(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: &mut UiRect,
        label: &str,
        value: bool,
        tooltip_no: &str,
        tooltip_yes: &str,
        show_buttons: bool,
    ) -> Option<bool> {
        (_, *view) = view.h_split_top(2.0);
        let slot;
        (slot, *view) = view.h_split_top(12.0);
        let slot = slot.v_margin(5.0);
        let (label_rect, selector) = slot.v_split_mid(0.0);
        let (no, yes) = selector.v_split_mid(0.0);
        ui.label(&label_rect, label, 10.0, TEXTALIGN_ML);
        if !show_buttons {
            return None;
        }
        let mut result = None;
        if self.do_button_ex_default(
            ui,
            sid(&format!("settings:{label}:no")),
            "No",
            i32::from(!value),
            &no,
            BUTTONFLAG_LEFT,
            Some(tooltip_no),
            Corners::L,
        ) != 0
        {
            result = Some(false);
        }
        if self.do_button_ex_default(
            ui,
            sid(&format!("settings:{label}:yes")),
            "Yes",
            i32::from(value),
            &yes,
            BUTTONFLAG_LEFT,
            Some(tooltip_yes),
            Corners::R,
        ) != 0
        {
            result = Some(true);
        }
        result
    }

    /// `PopupMenuSettings`.
    fn popup_menu_settings(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        _active: bool,
    ) -> PopupResult {
        let mut view = view;
        let slot;
        (slot, view) = view.h_split_top(12.0);
        let button_text = renet_console::cstr::copy_trunc_str(
            &format!("Entities: {}", self.select_entities_image),
            64,
        );
        if self.do_button_menu_item(
            ui,
            sid("s_EntitiesButtonId"),
            &button_text,
            0,
            &slot,
            BUTTONFLAG_LEFT,
            Some("Choose game layer entities image for different gametypes."),
        ) != 0
        {
            let mut files = Vec::new();
            self.env.storage.list_directory(
                renet_engine::storage::TYPE_ALL,
                "editor/entities",
                &mut |name, is_dir, _| {
                    if !is_dir && name.ends_with(".png") {
                        files.push(name[..name.len() - 4].to_owned());
                    }
                    false
                },
            );
            files.sort();
            files.push("Custom…".to_owned());
            self.select_entities_files = files;
            open_popup_entities(self, ui, slot.x, slot.y + slot.h);
        }

        if let Some(v) = self.settings_no_yes(
            ui,
            &mut view,
            "Brush coloring",
            self.brush_color_enabled,
            "Disable brush coloring.",
            "Enable brush coloring.",
            true,
        ) {
            self.brush_color_enabled = v;
        }

        {
            let show = self.allow_place_unused_tiles != UnusedEntities::AllowedImplicit;
            // the buttons are checked by the explicit states
            (_, view) = view.h_split_top(2.0);
            let slot;
            (slot, view) = view.h_split_top(12.0);
            let slot = slot.v_margin(5.0);
            let (label_rect, selector) = slot.v_split_mid(0.0);
            let (no, yes) = selector.v_split_mid(0.0);
            ui.label(&label_rect, "Allow unused", 10.0, TEXTALIGN_ML);
            if show {
                if self.do_button_ex_default(
                    ui,
                    sid("settings:Allow unused:no"),
                    "No",
                    i32::from(self.allow_place_unused_tiles == UnusedEntities::NotAllowed),
                    &no,
                    BUTTONFLAG_LEFT,
                    Some("[Ctrl+U] Disallow placing unused tiles."),
                    Corners::L,
                ) != 0
                {
                    self.allow_place_unused_tiles = UnusedEntities::NotAllowed;
                }
                if self.do_button_ex_default(
                    ui,
                    sid("settings:Allow unused:yes"),
                    "Yes",
                    i32::from(self.allow_place_unused_tiles == UnusedEntities::AllowedExplicit),
                    &yes,
                    BUTTONFLAG_LEFT,
                    Some("[Ctrl+U] Allow placing unused tiles."),
                    Corners::R,
                ) != 0
                {
                    self.allow_place_unused_tiles = UnusedEntities::AllowedExplicit;
                }
            }
        }

        {
            (_, view) = view.h_split_top(2.0);
            let slot;
            (slot, view) = view.h_split_top(12.0);
            let slot = slot.v_margin(5.0);
            let (label_rect, selector) = slot.v_split_mid(0.0);
            let (off, selector) = selector.v_split_left(selector.w / 3.0);
            let (dec, hex) = selector.v_split_mid(0.0);
            ui.label(&label_rect, "Show info", 10.0, TEXTALIGN_ML);
            for (name, qa, rect, corners) in [
                ("s_ButtonOff", QuickAction::ShowInfoOff, off, Corners::L),
                ("s_ButtonDec", QuickAction::ShowInfoDec, dec, Corners::NONE),
                ("s_ButtonHex", QuickAction::ShowInfoHex, hex, Corners::R),
            ] {
                if self.do_button_ex_default(
                    ui,
                    sid(&format!("settings:showinfo:{name}")),
                    qa.label_short(),
                    i32::from(self.qa_active(qa)),
                    &rect,
                    BUTTONFLAG_LEFT,
                    Some(qa.description()),
                    corners,
                ) != 0
                {
                    self.qa_call(ui, qa);
                }
            }
        }

        if let Some(v) = self.settings_no_yes(
            ui,
            &mut view,
            "Preview quad envelopes",
            self.show_envelope_preview,
            "Do not preview the paths of quads with a position envelope when a quad layer is selected.",
            "Preview the paths of quads with a position envelope when a quad layer is selected.",
            true,
        ) {
            self.show_envelope_preview = v;
            self.active_envelope_preview = EnvelopePreview::None;
        }

        let rows: [(&str, fn(&mut renet_console::Config) -> &mut i32, &str, &str); 5] = [
            (
                "Align quads",
                |c| &mut c.ed_align_quads,
                "Do not perform quad alignment to other quads/points when moving quads.",
                "Allow quad alignment to other quads/points when moving quads.",
            ),
            (
                "Show quads bounds",
                |c| &mut c.ed_show_quads_rect,
                "Do not show quad bounds when moving quads.",
                "Show quad bounds when moving quads.",
            ),
            (
                "Auto map reload",
                |c| &mut c.ed_auto_map_reload,
                "Do not run 'hot_reload' on the local server while rcon authed on map save.",
                "Run 'hot_reload' on the local server while rcon authed on map save.",
            ),
            (
                "Select layers by tile",
                |c| &mut c.ed_layer_selector,
                "Do not select layers when ctrl+right clicking on a tile.",
                "Select layers when ctrl+right clicking on a tile.",
            ),
            (
                "Show ingame entities",
                |c| &mut c.ed_show_ingame_entities,
                "Do not show how weapons, shields, snowflakes and flags appear ingame.",
                "Show how weapons, shields, snowflakes and flags appear ingame.",
            ),
        ];
        for (label, field, no, yes) in rows {
            let value = *field(self.config_mut()) != 0;
            if let Some(v) = self.settings_no_yes(ui, &mut view, label, value, no, yes, true) {
                *field(self.config_mut()) = i32::from(v);
            }
        }

        PopupResult::KeepOpen
    }

    /// `CallbackCustomEntities`.
    pub(crate) fn callback_custom_entities(
        ed: &mut Editor,
        ui: &mut UiCtx<'_>,
        filename: &str,
        storage_type: i32,
    ) -> bool {
        let name =
            crate::file_browser::split_file_extension(crate::file_browser::fs_filename(filename))
                .to_owned();

        if ed.select_entities_files.iter().any(|f| *f == name) {
            ed.show_file_dialog_error(
                ui,
                "Custom entities cannot have the same name as default entities.",
            );
            return false;
        }

        let Some(info) = ui.gfx.load_png(filename, storage_type) else {
            ed.show_file_dialog_error(ui, &format!("Failed to load image from file '{filename}'."));
            return false;
        };

        ed.select_entities_image = name;
        ed.allow_place_unused_tiles = UnusedEntities::AllowedImplicit;
        ed.prevent_unused_tiles_was_warned = false;

        let mut tex = ed.entities_texture.get();
        ui.gfx.unload_texture(&mut tex);
        let flags = ui.gfx.texture_load_flags();
        let tex = ui.gfx.load_texture_raw_move(info, flags, None);
        ed.entities_texture.set(tex);

        ed.on_dialog_close_ui(ui);
        true
    }

    /// `PopupEntities`.
    fn popup_entities(&mut self, ui: &mut UiCtx<'_>, view: UiRect, _active: bool) -> PopupResult {
        let mut view = view;
        let n = self.select_entities_files.len();
        for i in 0..n {
            let button;
            (button, view) = view.h_split_top(14.0);

            let name = self.select_entities_files[i].clone();
            if self.do_button_menu_item(
                ui,
                sid(&format!("entities:{name}")),
                &name,
                i32::from(name == self.select_entities_image),
                &button,
                BUTTONFLAG_LEFT,
                None,
            ) != 0
                && name != self.select_entities_image
            {
                if i == n - 1 {
                    self.show_file_dialog(
                        ui,
                        TYPE_ALL,
                        FileType::Image,
                        "Load custom entities",
                        "Load",
                        "assets/entities",
                        "",
                        Editor::callback_custom_entities,
                    );
                    return PopupResult::CloseCurrent;
                }

                self.select_entities_image = name.clone();
                self.allow_place_unused_tiles = if self.select_entities_image == "DDNet" {
                    UnusedEntities::NotAllowed
                } else {
                    UnusedEntities::AllowedImplicit
                };
                self.prevent_unused_tiles_was_warned = false;

                let mut tex = self.entities_texture.get();
                ui.gfx.unload_texture(&mut tex);
                let path = format!("editor/entities/{name}.png");
                let flags = ui.gfx.texture_load_flags();
                let tex = ui
                    .gfx
                    .load_texture(&path, renet_engine::storage::TYPE_ALL, flags);
                self.entities_texture.set(tex);
                return PopupResult::CloseCurrent;
            }
        }

        PopupResult::KeepOpen
    }

    /// `PopupEvent`.
    fn popup_event(&mut self, ui: &mut UiCtx<'_>, view: UiRect, active: bool) -> PopupResult {
        let t = self.popup_event_type;
        let message_buf;
        let (title, message): (&str, &str) = match t {
            POPEVENT_EXIT => (
                "Exit the editor",
                "The map contains unsaved data, you might want to save it before you exit the editor.\n\nContinue anyway?",
            ),
            POPEVENT_CLOSE_MAP => {
                message_buf = renet_console::cstr::copy_trunc_str(
                    &format!(
                        "Do you want to save your changes to '{}'?\n\nYour changes will be lost if you do not save them.",
                        self.map().display_name
                    ),
                    128 + 512,
                );
                ("Save changes?", &message_buf)
            }
            POPEVENT_LARGELAYER => (
                "Large layer",
                "You are trying to set the height or width of a layer to more than 1000 tiles. This is actually possible, but only rarely necessary. It may cause the editor to work slower and will result in a larger file size as well as higher memory usage for client and server.",
            ),
            POPEVENT_PREVENTUNUSEDTILES => (
                "Unused tiles disabled",
                "Unused tiles can't be placed by default because they could get a use later and then destroy your map.\n\nActivate the 'Allow unused' setting to be able to place every tile.",
            ),
            POPEVENT_IMAGEDIV16 => (
                "Image width/height",
                "The width or height of this image is not divisible by 16. This is required for images used in tile layers.",
            ),
            POPEVENT_IMAGE_MAX => {
                message_buf = format!(
                    "The client only allows a maximum of {} images.",
                    renet_map::mapitems::MAX_MAPIMAGES
                );
                ("Max images", &message_buf)
            }
            POPEVENT_SOUND_MAX => {
                message_buf = format!(
                    "The client only allows a maximum of {} sounds.",
                    renet_map::mapitems::MAX_MAPSOUNDS
                );
                ("Max sounds", &message_buf)
            }
            POPEVENT_PLACE_BORDER_TILES => (
                "Place border tiles",
                "This is going to overwrite any existing tiles around the edges of the layer.\n\nContinue?",
            ),
            POPEVENT_TILE_ART_BIG_IMAGE => (
                "Big image",
                "The selected image is big. Converting it to tile art may take some time.\n\nContinue anyway?",
            ),
            POPEVENT_TILE_ART_MANY_COLORS => (
                "Many colors",
                "The selected image contains many colors, which will lead to a big mapfile. You may want to consider reducing the number of colors.\n\nContinue anyway?",
            ),
            POPEVENT_TILE_ART_TOO_MANY_COLORS => (
                "Too many colors",
                "The client only supports 64 images but more would be needed to add the selected image as tile art.",
            ),
            POPEVENT_QUAD_ART_BIG_IMAGE => (
                "Big image",
                "The selected image is really big. Expect performance issues!\n\nContinue anyway?",
            ),
            POPEVENT_REMOVE_USED_IMAGE => (
                "Remove image",
                "This image is used in the map. Removing it will reset all layers that use this image to their default.\n\nRemove anyway?",
            ),
            POPEVENT_REMOVE_USED_SOUND => (
                "Remove sound",
                "This sound is used in the map. Removing it will reset all layers that use this sound to their default.\n\nRemove anyway?",
            ),
            POPEVENT_RESTART_SERVER => (
                "Restart server",
                "You have a local server running, but you are not authorized or connected.\n\nDo you want to restart the server and reconnect?",
            ),
            POPEVENT_RESTARTING_SERVER => {
                if !self.local_server_is_running() {
                    self.test_map_locally(ui);
                    return PopupResult::CloseCurrent;
                }
                (
                    "Restarting server",
                    "Local server is restarting. Please wait…",
                )
            }
            _ => panic!("m_PopupEventType invalid"),
        };

        let view = view.margin(10.0);
        let (mut view, mut button_bar) = view.h_split_bottom(20.0);

        // title
        let label;
        (label, view) = view.h_split_top(20.0);
        ui.label(&label, title, 20.0, TEXTALIGN_MC);

        // message
        let props = LabelProperties {
            max_width: view.w,
            ..Default::default()
        };
        ui.do_label(&view, message, 10.0, TEXTALIGN_ML, &props);

        // button bar
        let mut button;
        (button, button_bar) = button_bar.v_split_left(110.0);
        if t != POPEVENT_LARGELAYER
            && t != POPEVENT_PREVENTUNUSEDTILES
            && t != POPEVENT_IMAGEDIV16
            && t != POPEVENT_IMAGE_MAX
            && t != POPEVENT_SOUND_MAX
            && t != POPEVENT_TILE_ART_TOO_MANY_COLORS
            && self.do_button_editor(
                ui,
                sid("PopupEvent:s_CancelButton"),
                "Cancel",
                0,
                &button,
                BUTTONFLAG_LEFT,
                None,
            ) != 0
        {
            if t == POPEVENT_TILE_ART_BIG_IMAGE || t == POPEVENT_TILE_ART_MANY_COLORS {
                self.art.tile_art_image_info = None;
            } else if t == POPEVENT_QUAD_ART_BIG_IMAGE {
                self.art.quad_art_image_info = None;
            }
            return PopupResult::CloseCurrent;
        }

        if t == POPEVENT_RESTARTING_SERVER {
            return PopupResult::KeepOpen;
        }

        (button_bar, button) = button_bar.v_split_right(110.0);
        let confirm_label = if t == POPEVENT_CLOSE_MAP {
            "Save changes"
        } else {
            "Confirm"
        };
        let confirm_checked = if t == POPEVENT_CLOSE_MAP {
            POSITIVE_ACTION
        } else {
            0
        };
        if self.do_button_editor(
            ui,
            sid("PopupEvent:s_ConfirmButton"),
            confirm_label,
            confirm_checked,
            &button,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
            || (active && ui.consume_hotkey(HOTKEY_ENTER))
        {
            match t {
                POPEVENT_EXIT => {
                    self.on_close();
                    self.config_mut().cl_editor = 0;
                }
                POPEVENT_CLOSE_MAP => {
                    self.close_map_after_save = true;
                    self.qa_call(ui, QuickAction::Save);
                }
                POPEVENT_PLACE_BORDER_TILES => self.place_border_tiles(),
                POPEVENT_TILE_ART_BIG_IMAGE => self.tile_art_check_colors(ui),
                POPEVENT_TILE_ART_MANY_COLORS => {
                    self.add_tile_art_from_state();
                    self.on_dialog_close_ui(ui);
                }
                POPEVENT_QUAD_ART_BIG_IMAGE => {
                    self.add_quad_art_from_state();
                    self.on_dialog_close_ui(ui);
                }
                POPEVENT_REMOVE_USED_IMAGE => {
                    let m = self.map_mut();
                    let selected = m.selected_image;
                    m.images.remove(selected as usize);
                    m.modify_image_index(&mut |i| modify_index_deleted(i, selected));
                }
                POPEVENT_REMOVE_USED_SOUND => {
                    let m = self.map_mut();
                    let selected = m.selected_sound;
                    m.sounds.remove(selected as usize);
                    m.modify_sound_index(&mut |i| modify_index_deleted(i, selected));
                    self.toolbar_preview_sound = -1;
                }
                POPEVENT_RESTART_SERVER => {
                    self.local_server_kill();
                    self.popup_event_type = POPEVENT_RESTARTING_SERVER;
                    self.popup_event_activated = true;
                }
                _ => {}
            }
            return PopupResult::CloseCurrent;
        }

        if t == POPEVENT_CLOSE_MAP {
            let button = button_bar.v_margin((button_bar.w - 110.0) / 2.0);
            if self.do_button_editor(
                ui,
                sid("PopupEvent:s_DiscardButton"),
                "Discard changes",
                DANGEROUS_ACTION,
                &button,
                BUTTONFLAG_LEFT,
                None,
            ) != 0
            {
                let selected = self.selected_map;
                self.close_map(ui, selected, false);
            }
        }

        PopupResult::KeepOpen
    }

    /// `CEditorMap::PlaceBorderTiles`.
    pub(crate) fn place_border_tiles(&mut self) {
        let layer = self
            .map()
            .selected_layer_type(0, LAYERTYPE_TILES)
            .expect("tile layer");
        let (w, h) = {
            let l = layer.borrow();
            let t = l.tiles().unwrap();
            (t.width, t.height)
        };
        for i in 0..w * h {
            if i % w < 2 || i % w > w - 3 || i < w * 2 || i > w * (h - 2) {
                let x = i % w;
                let y = i / w;
                let mut current = layer.borrow().tiles().unwrap().tiles[i as usize];
                current.index = 1;
                self.tiles_set_tile(&layer, x, y, current);
            }
        }

        let action = crate::history::BrushDrawAction::new(self.map(), self.map().selected_group);
        self.record_action_display(
            crate::history::HistoryType::Editor,
            Box::new(action),
            Some("Tool 'Make borders'"),
        );

        self.map().on_modify();
    }

    /// `PopupAnimateSettings`.
    fn popup_animate_settings(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        _active: bool,
    ) -> PopupResult {
        const MIN_ANIM_SPEED: f32 = 0.001;
        const MAX_ANIM_SPEED: f32 = 1_000_000.0;

        let (row, view) = view.h_split_top(13.0);
        let (label, row) = row.v_split_mid(0.0);
        let row = row.h_margin(1.0);
        let (button_decrease, row) = row.v_split_left(10.0);
        let (edit_box, button_increase) = row.v_split_right(10.0);
        let (_, button_reset) = view.h_split_bottom(12.0);
        ui.label(&label, "Speed", 10.0, TEXTALIGN_ML);

        let old_animate_speed = self.map().ed.envelope_evaluator.animate_speed;

        if self.do_button_font_icon(
            ui,
            sid("PopupAnimateSettings:s_DecreaseButton"),
            font_icon::MINUS,
            0,
            &button_decrease,
            BUTTONFLAG_LEFT,
            Some("Decrease animation speed."),
            Corners::L,
            7.0,
        ) != 0
        {
            let e = &mut self.map_mut().ed.envelope_evaluator;
            e.animate_speed -= if e.animate_speed <= 1.0 { 0.1 } else { 0.5 };
            e.animate_speed = e.animate_speed.max(MIN_ANIM_SPEED);
            e.animate_update_popup = true;
        }

        if self.do_button_font_icon(
            ui,
            sid("PopupAnimateSettings:s_IncreaseButton"),
            font_icon::PLUS,
            0,
            &button_increase,
            BUTTONFLAG_LEFT,
            Some("Increase animation speed."),
            Corners::R,
            7.0,
        ) != 0
        {
            let e = &mut self.map_mut().ed.envelope_evaluator;
            if e.animate_speed < 0.1 {
                e.animate_speed = 0.1;
            } else {
                e.animate_speed += if e.animate_speed < 1.0 { 0.1 } else { 0.5 };
            }
            e.animate_speed = e.animate_speed.min(MAX_ANIM_SPEED);
            e.animate_update_popup = true;
        }

        if self.do_button_ex_default(
            ui,
            sid("PopupAnimateSettings:s_DefaultButton"),
            "Default",
            0,
            &button_reset,
            BUTTONFLAG_LEFT,
            Some("Reset to normal animation speed."),
            Corners::ALL,
        ) != 0
        {
            let e = &mut self.map_mut().ed.envelope_evaluator;
            e.animate_speed = 1.0;
            e.animate_update_popup = true;
        }

        let speed_input = SPEED_INPUT.with(|s| s.clone());
        if self.map().ed.envelope_evaluator.animate_update_popup {
            speed_input.set_float(self.map().ed.envelope_evaluator.animate_speed);
            self.map_mut().ed.envelope_evaluator.animate_update_popup = false;
        }

        if self.do_edit_box(
            ui,
            &speed_input.0,
            &edit_box,
            10.0,
            Corners::NONE,
            Some("The animation speed."),
            &[],
        ) {
            self.map_mut().ed.envelope_evaluator.animate_speed =
                speed_input.float().clamp(MIN_ANIM_SPEED, MAX_ANIM_SPEED);
        }

        // adjust start time to avoid jumps in animation
        let time = self.global_time();
        let e = &mut self.map_mut().ed.envelope_evaluator;
        let animate_speed_ratio = old_animate_speed / e.animate_speed;
        e.animate_start = time + (e.animate_start - time) * animate_speed_ratio;
        if !e.animate {
            e.animate_time *= animate_speed_ratio;
        }

        PopupResult::KeepOpen
    }

    /// `PopupProofMode`.
    fn popup_proof_mode(&mut self, ui: &mut UiCtx<'_>, view: UiRect, _active: bool) -> PopupResult {
        let (button, view) = view.h_split_top(12.0);
        if self.do_button_menu_item(
            ui,
            sid("PopupProofMode:s_ButtonIngame"),
            "Ingame",
            i32::from(self.proof_mode_is_ingame()),
            &button,
            BUTTONFLAG_LEFT,
            Some("These borders represent what a player maximum can see."),
        ) != 0
        {
            self.proof_mode_set_ingame();
            return PopupResult::CloseCurrent;
        }

        let (_, view) = view.h_split_top(2.0);
        let (button, _) = view.h_split_top(12.0);
        if self.do_button_menu_item(
            ui,
            sid("PopupProofMode:s_ButtonMenu"),
            "Menu",
            i32::from(self.proof_mode_is_menu()),
            &button,
            BUTTONFLAG_LEFT,
            Some("These borders represent what will be shown in the menu."),
        ) != 0
        {
            self.proof_mode_set_menu();
            return PopupResult::CloseCurrent;
        }

        PopupResult::KeepOpen
    }
}

/// `gs_ModifyIndexDeleted(DeletedIndex)`.
pub(crate) fn modify_index_deleted(index: &mut i32, deleted_index: i32) {
    if *index == deleted_index {
        *index = -1;
    } else if *index > deleted_index {
        *index -= 1;
    }
}
