//! Port of `CEditorMap::Append` (`mapitems/map_io.cpp`) and
//! `CEditorActionAppendMap` (`editor_actions.cpp`).

use std::collections::HashMap;
use std::rc::Rc;

use renet_engine::storage::TYPE_ALL;

use crate::editor::Editor;
use crate::history::{EditorAction, HistoryType, display};
use crate::mapitems::map::{EditorMap, ErrorHandler};

/// `CEditorActionAppendMap::SPrevInfo`.
#[derive(Clone, Copy, Debug)]
pub struct AppendPrevInfo {
    pub groups: i32,
    pub images: i32,
    pub sounds: i32,
    pub envelopes: i32,
}

impl Editor {
    /// `Map()->Append(pFilename, StorageType, IgnoreHistory, ErrorHandler)`.
    pub(crate) fn map_append(
        &mut self,
        filename: &str,
        storage_type: i32,
        ignore_history: bool,
        error_handler: ErrorHandler<'_>,
    ) -> bool {
        let mut new_map = EditorMap::new(&self.env);
        if !new_map.load(filename, storage_type, error_handler) {
            return false;
        }

        let map = self.map_mut();
        let info = AppendPrevInfo {
            groups: map.groups.len() as i32,
            images: map.images.len() as i32,
            sounds: map.sounds.len() as i32,
            envelopes: map.envelopes.len() as i32,
        };

        // Keep a map to check if specific indices have already been replaced to prevent
        // replacing those indices again when transferring images
        let mut replaced_indices: HashMap<*const i32, bool> = HashMap::new();
        let mut replace_index = |new_map: &mut EditorMap, to_replace: i32, replace_with: i32| {
            new_map.modify_image_index(&mut |index: &mut i32| {
                let key = index as *const i32;
                if *index == to_replace && !replaced_indices.get(&key).copied().unwrap_or(false) {
                    *index = replace_with;
                    replaced_indices.insert(key, true);
                }
            });
        };

        // Transfer non-duplicate images
        let new_images = new_map.images.clone();
        for (index_to_replace, new_image) in new_images.iter().enumerate() {
            let index_to_replace = index_to_replace as i32;
            let name = new_image.borrow().name.clone();
            let match_in_current = map.images.iter().position(|i| i.borrow().name == name);

            if let Some(m) = match_in_current {
                // Check for image data
                let image_data_equals = map.images[m].borrow().data_equals(&new_image.borrow());

                if image_data_equals {
                    log::info!(target: "editor", "map already contains image {name} with the same data, removing duplicate");

                    // In the new map, replace the index of the duplicate image to the index of the same in the current map.
                    replace_index(&mut new_map, index_to_replace, m as i32);
                } else {
                    // Rename image and add it
                    let mut renamed = name.clone();
                    let mut duplicate_count = 1;
                    while map.images.iter().any(|i| i.borrow().name == renamed) {
                        // Rename to "image_name (%d)"
                        renamed = crate::mapitems::layer::str_copy_sized(
                            &format!("{name} ({duplicate_count})"),
                            512,
                        );
                        duplicate_count += 1;
                    }
                    new_image.borrow_mut().name = renamed.clone();

                    log::info!(target: "editor", "map already contains image {} but contents of appended image is different. Renaming to {renamed}", map.images[m].borrow().name);

                    replace_index(&mut new_map, index_to_replace, map.images.len() as i32);
                    new_image.borrow_mut().on_attach(&map.shared);
                    map.images.push(new_image.clone());
                }
            } else {
                replace_index(&mut new_map, index_to_replace, map.images.len() as i32);
                new_image.borrow_mut().on_attach(&map.shared);
                map.images.push(new_image.clone());
            }
        }
        new_map.images.clear();

        // modify indices
        let add_sounds = map.sounds.len() as i32;
        new_map.modify_sound_index(&mut |index: &mut i32| {
            if *index >= 0 {
                *index += add_sounds;
            }
        });
        let add_envelopes = map.envelopes.len() as i32;
        new_map.modify_envelope_index(&mut |index: &mut i32| {
            if *index >= 0 {
                *index += add_envelopes;
            }
        });

        // transfer sounds
        for sound in new_map.sounds.drain(..) {
            sound.borrow_mut().on_attach(&map.shared);
            map.sounds.push(sound);
        }

        // transfer envelopes
        map.envelopes.append(&mut new_map.envelopes);

        // transfer groups
        for group in new_map.groups.drain(..) {
            let is_game_group = new_map
                .game_group
                .as_ref()
                .is_some_and(|g| Rc::ptr_eq(g, &group));
            if !is_game_group {
                group.borrow_mut().on_attach(&map.shared);
                map.groups.push(group);
            }
        }

        // transfer server settings
        for setting in new_map.settings.drain(..) {
            // Check if setting already exists
            let already_exists = map.settings.iter().any(|s| s.command == setting.command);
            if !already_exists {
                map.settings.push(setting);
            }
        }

        let index_map = map.sort_images();

        if !ignore_history {
            let action = ActionAppendMap::new(filename, info, index_map);
            self.record_action(HistoryType::Editor, Box::new(action));
        }

        let map = self.map_mut();
        map.check_integrity();
        map.on_modify();

        // all done \o/
        true
    }
}

/// `CEditorActionAppendMap`.
pub struct ActionAppendMap {
    /// `char m_aMapName[IO_MAX_PATH_LENGTH]`.
    map_name: String,
    prev_info: AppendPrevInfo,
    image_index_map: Vec<i32>,
    display_text: String,
}

impl ActionAppendMap {
    pub fn new(map_name: &str, prev_info: AppendPrevInfo, image_index_map: Vec<i32>) -> Self {
        let map_name = crate::mapitems::layer::str_copy_sized(map_name, 512);
        ActionAppendMap {
            display_text: display(format!("Append {map_name}")),
            map_name,
            prev_info,
            image_index_map,
        }
    }
}

impl EditorAction for ActionAppendMap {
    fn undo(&mut self, ed: &mut Editor) {
        // Undo append:
        // - delete added groups
        // - delete added envelopes
        // - delete added images
        // - delete added sounds
        let map = ed.map_mut();

        // Delete added groups
        map.groups.truncate(self.prev_info.groups.max(0) as usize);

        // Delete added envelopes
        map.envelopes
            .truncate(self.prev_info.envelopes.max(0) as usize);

        // Delete added sounds
        map.sounds.truncate(self.prev_info.sounds.max(0) as usize);

        // Delete added images
        // Images are sorted when appending, so we need to revert sorting before deleting the images
        if !self.image_index_map.is_empty() {
            let mut reverse_index_map = vec![0i32; self.image_index_map.len()];
            for (k, &v) in self.image_index_map.iter().enumerate() {
                reverse_index_map[v as usize] = k as i32;
            }

            let mut reverted = map.images.clone();
            for (k, &v) in reverse_index_map.iter().enumerate() {
                reverted[v as usize] = map.images[k].clone();
            }
            map.images = reverted;

            map.modify_image_index(&mut |index: &mut i32| {
                if *index >= 0 {
                    *index = reverse_index_map[*index as usize];
                }
            });
        }

        map.images.truncate(self.prev_info.images.max(0) as usize);

        map.on_modify();
    }

    fn redo(&mut self, ed: &mut Editor) {
        // Redo is just re-appending the same map
        let mut errors = Vec::new();
        let name = self.map_name.clone();
        ed.map_append(&name, TYPE_ALL, true, &mut |e: &str| {
            errors.push(e.to_string())
        });
        for e in errors {
            log::error!(target: "editor/append", "{e}");
            ed.pending_file_dialog_errors.push(e);
        }
    }

    fn display_text(&self) -> &str {
        &self.display_text
    }
}
