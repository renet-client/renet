//! Port of the data parts of `mapitems/layer_group.{h,cpp}`.

use std::cell::RefCell;
use std::rc::Rc;

use crate::env::MapHandle;
use crate::mapitems::layer::LayerRef;

pub type GroupRef = Rc<RefCell<LayerGroup>>;

/// `CLayerGroup`.
pub struct LayerGroup {
    pub map: MapHandle,
    pub layers: Vec<LayerRef>,

    pub offset_x: i32,
    pub offset_y: i32,

    pub parallax_x: i32,
    pub parallax_y: i32,

    pub use_clipping: i32,
    pub clip_x: i32,
    pub clip_y: i32,
    pub clip_w: i32,
    pub clip_h: i32,

    /// `char m_aName[12]`.
    pub name: String,
    pub game_group: bool,
    pub visible: bool,
    pub collapse: bool,
}

impl LayerGroup {
    /// `CLayerGroup(pMap)`.
    pub fn new(map: &MapHandle) -> Self {
        LayerGroup {
            map: map.clone(),
            layers: Vec::new(),
            offset_x: 0,
            offset_y: 0,
            parallax_x: 100,
            parallax_y: 100,
            use_clipping: 0,
            clip_x: 0,
            clip_y: 0,
            clip_w: 0,
            clip_h: 0,
            name: String::new(),
            game_group: false,
            visible: true,
            collapse: false,
        }
    }

    /// The implicit copy constructor `CLayerGroup(const CLayerGroup &)`:
    /// the layers are shared, not copied.
    pub fn duplicate(&self) -> LayerGroup {
        LayerGroup {
            map: self.map.clone(),
            layers: self.layers.clone(),
            offset_x: self.offset_x,
            offset_y: self.offset_y,
            parallax_x: self.parallax_x,
            parallax_y: self.parallax_y,
            use_clipping: self.use_clipping,
            clip_x: self.clip_x,
            clip_y: self.clip_y,
            clip_w: self.clip_w,
            clip_h: self.clip_h,
            name: self.name.clone(),
            game_group: self.game_group,
            visible: self.visible,
            collapse: self.collapse,
        }
    }

    pub fn into_ref(self) -> GroupRef {
        Rc::new(RefCell::new(self))
    }

    /// `OnAttach`.
    pub fn on_attach(&mut self, map: &MapHandle) {
        self.map = map.clone();
        for layer in &self.layers {
            layer.borrow_mut().on_attach(map);
        }
    }

    /// `Convert`.
    pub fn convert(&self, rect: &mut renet_ui::UiRect) {
        rect.x += self.offset_x as f32;
        rect.y += self.offset_y as f32;
    }

    /// `GetSize`.
    pub fn get_size(&self) -> (f32, f32) {
        let (mut w, mut h) = (0.0f32, 0.0f32);
        for layer in &self.layers {
            let (lw, lh) = layer.borrow().get_size();
            w = w.max(lw);
            h = h.max(lh);
        }
        (w, h)
    }

    /// `AddLayer`.
    pub fn add_layer(&mut self, layer: LayerRef) {
        self.map.on_modify();
        self.layers.push(layer);
    }

    /// `DeleteLayer`.
    pub fn delete_layer(&mut self, index: i32) {
        if index < 0 || index >= self.layers.len() as i32 {
            return;
        }
        self.layers.remove(index as usize);
        self.map.on_modify();
    }

    /// `DuplicateLayer`.
    pub fn duplicate_layer(&mut self, index: i32) {
        if index < 0 || index >= self.layers.len() as i32 {
            return;
        }
        let dup = self.layers[index as usize].borrow().duplicate().into_ref();
        self.layers.insert(index as usize + 1, dup);
        self.map.on_modify();
    }

    /// `MoveLayer`.
    pub fn move_layer(&mut self, index_from: i32, index_to: i32) -> i32 {
        let n = self.layers.len() as i32;
        if index_from < 0 || index_from >= n {
            return index_from;
        }
        if index_to < 0 || index_to >= n {
            return index_from;
        }
        if index_from == index_to {
            return index_from;
        }
        self.map.on_modify();
        let moved = self.layers.remove(index_from as usize);
        self.layers.insert(index_to as usize, moved);
        index_to
    }

    /// `IsEmpty`.
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    /// `Clear`.
    pub fn clear(&mut self) {
        self.layers.clear();
    }

    /// `ModifyImageIndex`.
    pub fn modify_image_index(&mut self, f: &mut dyn FnMut(&mut i32)) {
        for layer in &self.layers {
            layer.borrow_mut().modify_image_index(f);
        }
    }

    /// `ModifyEnvelopeIndex`.
    pub fn modify_envelope_index(&mut self, f: &mut dyn FnMut(&mut i32)) {
        for layer in &self.layers {
            layer.borrow_mut().modify_envelope_index(f);
        }
    }

    /// `ModifySoundIndex`.
    pub fn modify_sound_index(&mut self, f: &mut dyn FnMut(&mut i32)) {
        for layer in &self.layers {
            layer.borrow_mut().modify_sound_index(f);
        }
    }
}
