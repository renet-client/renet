//! Port of `mapitems/map.{h,cpp}`: `CEditorMap`.
//!
//! The parts of `CEditorMap` that its objects reach through `Map()` live in
//! [`MapShared`] (modified state, the physics layer pointers); the rest is
//! here.

use std::rc::Rc;

use renet_map::mapitems::{LAYERTYPE_QUADS, LAYERTYPE_TILES};

use crate::env::{EditorEnv, MapHandle, MapShared};
use crate::mapitems::envelope::EnvelopeRef;
use crate::mapitems::image::ImageRef;
use crate::mapitems::layer::{Layer, LayerRef, str_copy_sized};
use crate::mapitems::layer_group::{GroupRef, LayerGroup};
use crate::mapitems::sound::SoundRef;

/// `FErrorHandler`.
pub type ErrorHandler<'a> = &'a mut dyn FnMut(&str);

/// `CEditorMapSetting`: `char m_aCommand[256]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorMapSetting {
    pub command: String,
}

impl EditorMapSetting {
    pub fn new(command: &str) -> Self {
        EditorMapSetting {
            command: str_copy_sized(command, 256),
        }
    }
}

/// `CEditorMap::CMapInfo`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MapInfo {
    /// `char m_aAuthor[32]`.
    pub author: String,
    /// `char m_aVersion[16]`.
    pub version: String,
    /// `char m_aCredits[128]`.
    pub credits: String,
    /// `char m_aLicense[32]`.
    pub license: String,
}

impl MapInfo {
    /// `Reset`.
    pub fn reset(&mut self) {
        *self = MapInfo::default();
    }

    /// `Copy`.
    pub fn copy(&mut self, source: &MapInfo) {
        self.author = str_copy_sized(&source.author, 32);
        self.version = str_copy_sized(&source.version, 16);
        self.credits = str_copy_sized(&source.credits, 128);
        self.license = str_copy_sized(&source.license, 32);
    }
}

/// `CEditorMap`.
pub struct EditorMap {
    pub shared: MapHandle,

    /// Path and filename including extension within the storage system.
    pub filename: String,
    /// Unique name for displaying.
    pub display_name: String,
    /// Unique name for autosaving.
    pub autosave_name: String,
    pub valid_save_filename: bool,

    pub groups: Vec<GroupRef>,
    pub images: Vec<ImageRef>,
    pub envelopes: Vec<EnvelopeRef>,
    pub sounds: Vec<SoundRef>,
    pub settings: Vec<EditorMapSetting>,

    pub game_group: Option<GroupRef>,

    pub map_info: MapInfo,
    pub map_info_tmp: MapInfo,

    // Selections
    pub selected_group: i32,
    pub selected_layers: Vec<i32>,
    pub selected_quads: Vec<i32>,
    pub selected_quad_points: i32,
    pub selected_quad_envelope: i32,
    pub selected_quad_envelope_point: i32,
    pub current_quad_index: i32,
    pub selected_envelope: i32,
    pub update_env_point_info: bool,
    pub selected_envelope_points: Vec<(i32, i32)>,
    pub selected_tangent_in_point: (i32, i32),
    pub selected_tangent_out_point: (i32, i32),
    pub selected_image: i32,
    pub selected_sound: i32,
    pub selected_sound_source: i32,

    pub shift_by: i32,
    pub show_detail: bool,
    pub preview_zoom: bool,

    /// The editor component states of the map.
    pub ed: crate::map_state::MapEditorState,

    /// `m_EditorHistory`, `m_EnvelopeEditorHistory`, `m_ServerSettingsHistory`
    /// and `m_EditorHistoryUiState`.
    pub history: crate::history::MapHistories,
    /// The property trackers (`m_LayerPropTracker`, ...).
    pub trackers: crate::layer_props::MapTrackers,
}

impl EditorMap {
    /// `CEditorMap(pEditor)`.
    pub fn new(env: &Rc<EditorEnv>) -> Self {
        EditorMap {
            shared: MapShared::new(env.clone()),
            filename: String::new(),
            display_name: String::new(),
            autosave_name: String::new(),
            valid_save_filename: false,
            groups: Vec::new(),
            images: Vec::new(),
            envelopes: Vec::new(),
            sounds: Vec::new(),
            settings: Vec::new(),
            game_group: None,
            map_info: MapInfo::default(),
            map_info_tmp: MapInfo::default(),
            selected_group: 0,
            selected_layers: Vec::new(),
            selected_quads: Vec::new(),
            selected_quad_points: 0,
            selected_quad_envelope: -1,
            selected_quad_envelope_point: -1,
            current_quad_index: -1,
            selected_envelope: 0,
            update_env_point_info: false,
            selected_envelope_points: Vec::new(),
            selected_tangent_in_point: (-1, -1),
            selected_tangent_out_point: (-1, -1),
            selected_image: 0,
            selected_sound: 0,
            selected_sound_source: -1,
            shift_by: 1,
            show_detail: true,
            preview_zoom: false,
            ed: crate::map_state::MapEditorState::default(),
            history: Default::default(),
            trackers: Default::default(),
        }
    }

    pub fn env(&self) -> &Rc<EditorEnv> {
        &self.shared.env
    }

    /// `OnModify`.
    pub fn on_modify(&self) {
        self.shared.on_modify();
    }

    /// `ResetModifiedState`.
    pub fn reset_modified_state(&self) {
        self.shared.reset_modified_state();
    }

    pub fn modified(&self) -> bool {
        self.shared.modified.get()
    }

    pub fn game_layer(&self) -> Option<LayerRef> {
        self.shared.game_layer.borrow().clone()
    }
    pub fn tele_layer(&self) -> Option<LayerRef> {
        self.shared.tele_layer.borrow().clone()
    }
    pub fn speedup_layer(&self) -> Option<LayerRef> {
        self.shared.speedup_layer.borrow().clone()
    }
    pub fn front_layer(&self) -> Option<LayerRef> {
        self.shared.front_layer.borrow().clone()
    }
    pub fn switch_layer(&self) -> Option<LayerRef> {
        self.shared.switch_layer.borrow().clone()
    }
    pub fn tune_layer(&self) -> Option<LayerRef> {
        self.shared.tune_layer.borrow().clone()
    }

    /// `CreateDefault`.
    pub fn create_default(&mut self) {
        // Add default background group, quad layer and quad
        let group = self.new_group();
        {
            let mut g = group.borrow_mut();
            g.parallax_x = 0;
            g.parallax_y = 0;
        }
        let mut layer = Layer::new_quads(&self.shared);
        {
            let quads = layer.quads_mut().unwrap();
            self.shared.on_modify();
            let quad = quads.new_quad(0, 0, 1600, 1200);
            quad.colors[0].r = 94;
            quad.colors[1].r = 94;
            quad.colors[0].g = 132;
            quad.colors[1].g = 132;
            quad.colors[0].b = 174;
            quad.colors[1].b = 174;
            quad.colors[2].r = 204;
            quad.colors[3].r = 204;
            quad.colors[2].g = 232;
            quad.colors[3].g = 232;
            quad.colors[2].b = 255;
            quad.colors[3].b = 255;
        }
        group.borrow_mut().add_layer(layer.into_ref());

        // Add game group and layer
        let game_group = self.new_group();
        self.make_game_group(game_group);
        self.make_game_layer(Layer::new_game(&self.shared, 50, 50).into_ref());
        let game_layer = self.game_layer().unwrap();
        self.game_group
            .as_ref()
            .unwrap()
            .borrow_mut()
            .add_layer(game_layer);

        self.reset_modified_state();
        self.check_integrity();
        self.select_game_layer();
    }

    /// `CheckIntegrity`: the asserts on the game group and the physics layers.
    pub fn check_integrity(&self) {
        let in_map = |m: &MapHandle, what: &str| {
            assert!(Rc::ptr_eq(m, &self.shared), "{what} does not belong to map");
        };
        let game_group = self.game_group.as_ref().expect("Game group missing in map");
        in_map(&game_group.borrow().map, "Game group");
        assert!(
            game_group.borrow().game_group,
            "Game group not marked as such"
        );
        let game_layer = self.game_layer().expect("Game layer missing in map");
        in_map(&game_layer.borrow().map, "Game layer");
        assert!(
            game_layer.borrow().tiles().unwrap().has_game,
            "Game layer not marked as such"
        );
        type Check = (Option<LayerRef>, &'static str, fn(&Layer) -> bool);
        let specials: [Check; 5] = [
            (self.front_layer(), "Front", |l| {
                l.tiles().unwrap().has_front
            }),
            (self.tele_layer(), "Tele", |l| l.tiles().unwrap().has_tele),
            (self.speedup_layer(), "Speedup", |l| {
                l.tiles().unwrap().has_speedup
            }),
            (self.switch_layer(), "Switch", |l| {
                l.tiles().unwrap().has_switch
            }),
            (self.tune_layer(), "Tune", |l| l.tiles().unwrap().has_tune),
        ];
        for (layer, name, marked) in &specials {
            if let Some(layer) = layer {
                in_map(&layer.borrow().map, name);
                assert!(marked(&layer.borrow()), "{name} layer not marked as such");
            }
        }
        let mut game_group_missing = true;
        for group in &self.groups {
            in_map(&group.borrow().map, "Group");
            for layer in &group.borrow().layers {
                in_map(&layer.borrow().map, "Layer");
            }
            if Rc::ptr_eq(group, game_group) {
                game_group_missing = false;
                let g = group.borrow();
                let contains = |l: &LayerRef| g.layers.iter().any(|x| Rc::ptr_eq(x, l));
                assert!(contains(&game_layer), "Game layer missing in game group");
                for (layer, name, _) in &specials {
                    if let Some(layer) = layer {
                        assert!(contains(layer), "{name} layer missing in game group");
                    }
                }
            }
        }
        assert!(!game_group_missing, "Game group missing in list of groups");
        for image in &self.images {
            in_map(&image.borrow().map, "Image");
        }
        for sound in &self.sounds {
            in_map(&sound.borrow().map, "Sound");
        }
    }

    /// `ModifyImageIndex`.
    pub fn modify_image_index(&mut self, f: &mut dyn FnMut(&mut i32)) {
        self.on_modify();
        for group in &self.groups {
            group.borrow_mut().modify_image_index(f);
        }
    }

    /// `ModifyEnvelopeIndex`.
    pub fn modify_envelope_index(&mut self, f: &mut dyn FnMut(&mut i32)) {
        self.on_modify();
        for group in &self.groups {
            group.borrow_mut().modify_envelope_index(f);
        }
    }

    /// `ModifySoundIndex`.
    pub fn modify_sound_index(&mut self, f: &mut dyn FnMut(&mut i32)) {
        self.on_modify();
        for group in &self.groups {
            group.borrow_mut().modify_sound_index(f);
        }
    }

    /// `SelectedGroup`.
    pub fn selected_group(&self) -> Option<GroupRef> {
        if self.selected_group >= 0 && (self.selected_group as usize) < self.groups.len() {
            return Some(self.groups[self.selected_group as usize].clone());
        }
        None
    }

    /// `NewGroup`.
    pub fn new_group(&mut self) -> GroupRef {
        self.on_modify();
        let group = LayerGroup::new(&self.shared).into_ref();
        self.groups.push(group.clone());
        group
    }

    /// `MoveGroup`.
    pub fn move_group(&mut self, index_from: i32, index_to: i32) -> i32 {
        let n = self.groups.len() as i32;
        if index_from < 0 || index_from >= n {
            return index_from;
        }
        if index_to < 0 || index_to >= n {
            return index_from;
        }
        if index_from == index_to {
            return index_from;
        }
        self.on_modify();
        let moved = self.groups.remove(index_from as usize);
        self.groups.insert(index_to as usize, moved);
        index_to
    }

    /// `DeleteGroup`.
    pub fn delete_group(&mut self, index: i32) {
        if index < 0 || index >= self.groups.len() as i32 {
            return;
        }
        self.on_modify();
        self.groups.remove(index as usize);
    }

    /// `MakeGameGroup`.
    pub fn make_game_group(&mut self, group: GroupRef) {
        {
            let mut g = group.borrow_mut();
            g.game_group = true;
            g.name = "Game".to_string();
        }
        self.game_group = Some(group);
    }

    /// `SelectedLayer`.
    pub fn selected_layer(&self, index: i32) -> Option<LayerRef> {
        let group = self.selected_group()?;
        if index < 0 || index >= self.selected_layers.len() as i32 {
            return None;
        }
        let layer_index = self.selected_layers[index as usize];
        let g = group.borrow();
        if layer_index >= 0 && (layer_index as usize) < g.layers.len() {
            return Some(g.layers[layer_index as usize].clone());
        }
        None
    }

    /// `SelectedLayerType`.
    pub fn selected_layer_type(&self, index: i32, type_: i32) -> Option<LayerRef> {
        let layer = self.selected_layer(index)?;
        if layer.borrow().type_ == type_ {
            return Some(layer);
        }
        None
    }

    /// `SelectLayer`.
    pub fn select_layer(&mut self, layer_index: i32, group_index: i32) {
        if group_index != -1 {
            self.selected_group = group_index;
        }
        self.selected_layers.clear();
        self.deselect_quads();
        self.deselect_quad_points();
        self.add_selected_layer(layer_index);
    }

    /// `AddSelectedLayer`.
    pub fn add_selected_layer(&mut self, layer_index: i32) {
        self.selected_layers.push(layer_index);
        self.ed.quad_knife.reset();
    }

    /// `SelectNextLayer`.
    pub fn select_next_layer(&mut self) {
        let mut current_layer = 0;
        for &selected in &self.selected_layers {
            current_layer = selected.max(current_layer);
        }
        self.select_layer(current_layer, -1);

        let group_layers = self.groups[self.selected_group as usize]
            .borrow()
            .layers
            .len() as i32;
        if self.selected_layers[0] < group_layers - 1 {
            self.select_layer(self.selected_layers[0] + 1, -1);
        } else {
            for group in (self.selected_group as usize + 1)..self.groups.len() {
                if !self.groups[group].borrow().layers.is_empty() {
                    self.select_layer(0, group as i32);
                    break;
                }
            }
        }
    }

    /// `SelectPreviousLayer`.
    pub fn select_previous_layer(&mut self) {
        let mut current_layer = i32::MAX;
        for &selected in &self.selected_layers {
            current_layer = selected.min(current_layer);
        }
        self.select_layer(current_layer, -1);

        if self.selected_layers[0] > 0 {
            self.select_layer(self.selected_layers[0] - 1, -1);
        } else {
            for group in (0..self.selected_group).rev() {
                let n = self.groups[group as usize].borrow().layers.len() as i32;
                if n > 0 {
                    self.select_layer(n - 1, group);
                    break;
                }
            }
        }
    }

    /// `SelectGameLayer`.
    pub fn select_game_layer(&mut self) {
        let Some(game_layer) = self.game_layer() else {
            return;
        };
        for g in 0..self.groups.len() {
            let found = self.groups[g]
                .borrow()
                .layers
                .iter()
                .position(|l| Rc::ptr_eq(l, &game_layer));
            if let Some(i) = found {
                self.select_layer(i as i32, g as i32);
                return;
            }
        }
    }

    /// `MakeGameLayer`.
    pub fn make_game_layer(&mut self, layer: LayerRef) {
        *self.shared.game_layer.borrow_mut() = Some(layer);
    }
    /// `MakeTeleLayer`.
    pub fn make_tele_layer(&mut self, layer: LayerRef) {
        *self.shared.tele_layer.borrow_mut() = Some(layer);
    }
    /// `MakeSpeedupLayer`.
    pub fn make_speedup_layer(&mut self, layer: LayerRef) {
        *self.shared.speedup_layer.borrow_mut() = Some(layer);
    }
    /// `MakeFrontLayer`.
    pub fn make_front_layer(&mut self, layer: LayerRef) {
        *self.shared.front_layer.borrow_mut() = Some(layer);
    }
    /// `MakeSwitchLayer`.
    pub fn make_switch_layer(&mut self, layer: LayerRef) {
        *self.shared.switch_layer.borrow_mut() = Some(layer);
    }
    /// `MakeTuneLayer`.
    pub fn make_tune_layer(&mut self, layer: LayerRef) {
        *self.shared.tune_layer.borrow_mut() = Some(layer);
    }

    /// `IsQuadSelected`.
    pub fn is_quad_selected(&self, index: i32) -> bool {
        self.find_selected_quad_index(index) >= 0
    }

    /// `FindSelectedQuadIndex`.
    pub fn find_selected_quad_index(&self, index: i32) -> i32 {
        self.selected_quads
            .iter()
            .position(|&q| q == index)
            .map_or(-1, |i| i as i32)
    }

    /// `SelectQuad`.
    pub fn select_quad(&mut self, index: i32) {
        self.selected_quads.clear();
        self.selected_quads.push(index);
    }

    /// `ToggleSelectQuad`.
    pub fn toggle_select_quad(&mut self, index: i32) {
        let list_index = self.find_selected_quad_index(index);
        if list_index < 0 {
            self.selected_quads.push(index);
        } else {
            self.selected_quads.remove(list_index as usize);
        }
    }

    /// `DeselectQuads`.
    pub fn deselect_quads(&mut self) {
        self.selected_quads.clear();
    }

    /// `IsQuadCornerSelected`.
    pub fn is_quad_corner_selected(&self, index: i32) -> bool {
        self.selected_quad_points & (1 << index) != 0
    }

    /// `IsQuadPointSelected`.
    pub fn is_quad_point_selected(&self, quad_index: i32, index: i32) -> bool {
        self.is_quad_selected(quad_index) && self.is_quad_corner_selected(index)
    }

    /// `SelectQuadPoint`.
    pub fn select_quad_point(&mut self, quad_index: i32, index: i32) {
        self.select_quad(quad_index);
        self.selected_quad_points = 1 << index;
    }

    /// `ToggleSelectQuadPoint`.
    pub fn toggle_select_quad_point(&mut self, quad_index: i32, index: i32) {
        if self.is_quad_point_selected(quad_index, index) {
            self.selected_quad_points ^= 1 << index;
        } else {
            if !self.is_quad_selected(quad_index) {
                self.toggle_select_quad(quad_index);
            }

            if self.selected_quad_points & (1 << index) == 0 {
                self.selected_quad_points ^= 1 << index;
            }
        }
    }

    /// `DeselectQuadPoints`.
    pub fn deselect_quad_points(&mut self) {
        self.selected_quad_points = 0;
    }

    /// `SelectedQuadLayer`: the first selected layer if it is a quads layer.
    pub fn selected_quads_layer(&self) -> Option<LayerRef> {
        self.selected_layer_type(0, LAYERTYPE_QUADS)
    }

    /// `SelectedTilesLayer`.
    pub fn selected_tiles_layer(&self) -> Option<LayerRef> {
        self.selected_layer_type(0, LAYERTYPE_TILES)
    }

    /// `IsEnvelopeUsed`.
    pub fn is_envelope_used(&self, envelope_index: i32) -> bool {
        self.groups.iter().any(|g| {
            g.borrow()
                .layers
                .iter()
                .any(|l| l.borrow().is_envelope_used(envelope_index))
        })
    }

    /// `IsImageUsed`.
    pub fn is_image_used(&self, image_index: i32) -> bool {
        self.groups.iter().any(|g| {
            g.borrow()
                .layers
                .iter()
                .any(|l| l.borrow().is_image_used(image_index))
        })
    }

    /// `IsSoundUsed`.
    pub fn is_sound_used(&self, sound_index: i32) -> bool {
        self.groups.iter().any(|g| {
            g.borrow()
                .layers
                .iter()
                .any(|l| l.borrow().is_sound_used(sound_index))
        })
    }

    /// `SelectedImage`.
    pub fn selected_image(&self) -> Option<ImageRef> {
        if self.selected_image < 0 || self.selected_image as usize >= self.images.len() {
            return None;
        }
        Some(self.images[self.selected_image as usize].clone())
    }

    /// `SelectImage`.
    pub fn select_image(&mut self, image: &ImageRef) {
        if let Some(i) = self.images.iter().position(|x| Rc::ptr_eq(x, image)) {
            self.selected_image = i as i32;
        }
    }

    /// `SelectedSound`.
    pub fn selected_sound(&self) -> Option<SoundRef> {
        if self.selected_sound < 0 || self.selected_sound as usize >= self.sounds.len() {
            return None;
        }
        Some(self.sounds[self.selected_sound as usize].clone())
    }

    /// `SelectSound`.
    pub fn select_sound(&mut self, sound: &SoundRef) {
        if let Some(i) = self.sounds.iter().position(|x| Rc::ptr_eq(x, sound)) {
            self.selected_sound = i as i32;
        }
    }

    /// `SortImages`: sorts the images by name and remaps the layers' image
    /// indices. Returns the new index of every old index, or an empty vector
    /// if the images were sorted already.
    pub fn sort_images(&mut self) -> Vec<i32> {
        let less =
            |a: &ImageRef, b: &ImageRef| a.borrow().name.as_bytes() < b.borrow().name.as_bytes();
        if self.images.windows(2).all(|w| !less(&w[1], &w[0])) {
            return Vec::new();
        }

        let temp = self.images.clone();
        let mut sorted_index = vec![0i32; temp.len()];

        // `std::sort` with `str_comp(...) < 0`
        self.images
            .sort_by(|a, b| a.borrow().name.as_bytes().cmp(b.borrow().name.as_bytes()));
        for (old_index, old) in temp.iter().enumerate() {
            for (new_index, new) in self.images.iter().enumerate() {
                if Rc::ptr_eq(old, new) {
                    sorted_index[old_index] = new_index as i32;
                    break;
                }
            }
        }
        let map = sorted_index.clone();
        self.modify_image_index(&mut |index| {
            if *index >= 0 {
                *index = map[*index as usize];
            }
        });
        sorted_index
    }

    /// `SelectNextImage`.
    pub fn select_next_image(&mut self) {
        let old = self.selected_image;
        self.selected_image = self.selected_image.clamp(0, self.images.len() as i32 - 1);
        let ext = |m: &Self, i: usize| m.images[i].borrow().external;
        let cur = self.selected_image as usize;
        for i in cur + 1..self.images.len() {
            if ext(self, i) == ext(self, cur) {
                self.selected_image = i as i32;
                break;
            }
        }
        if self.selected_image == old && ext(self, self.selected_image as usize) == 0 {
            for i in 0..self.images.len() {
                if ext(self, i) != 0 {
                    self.selected_image = i as i32;
                    break;
                }
            }
        }
    }

    /// `SelectPreviousImage`.
    pub fn select_previous_image(&mut self) {
        let old = self.selected_image;
        self.selected_image = self.selected_image.clamp(0, self.images.len() as i32 - 1);
        let ext = |m: &Self, i: usize| m.images[i].borrow().external;
        let cur = self.selected_image as usize;
        for i in (0..cur).rev() {
            if ext(self, i) == ext(self, cur) {
                self.selected_image = i as i32;
                break;
            }
        }
        if self.selected_image == old && ext(self, self.selected_image as usize) != 0 {
            for i in (0..self.images.len()).rev() {
                if ext(self, i) == 0 {
                    self.selected_image = i as i32;
                    break;
                }
            }
        }
    }

    /// `SelectNextSound`.
    pub fn select_next_sound(&mut self) {
        self.selected_sound = (self.selected_sound + 1) % self.sounds.len() as i32;
    }

    /// `SelectPreviousSound`.
    pub fn select_previous_sound(&mut self) {
        let n = self.sounds.len() as i32;
        self.selected_sound = (self.selected_sound + n - 1) % n;
    }
}
