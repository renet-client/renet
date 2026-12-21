//! Port of `mapitems/sound.{h,cpp}`: `CEditorSound`.

use std::cell::RefCell;
use std::rc::Rc;

use crate::env::MapHandle;

pub type SoundRef = Rc<RefCell<EditorSound>>;

/// `CEditorSound`.
pub struct EditorSound {
    pub map: MapHandle,
    pub sound_id: i32,
    pub name: String,
    /// `m_pData`/`m_DataSize`; `None` is a null pointer.
    pub data: Option<Vec<u8>>,
}

impl EditorSound {
    pub fn new(map: &MapHandle) -> Self {
        EditorSound {
            map: map.clone(),
            sound_id: -1,
            name: String::new(),
            data: None,
        }
    }

    pub fn into_ref(self) -> SoundRef {
        Rc::new(RefCell::new(self))
    }

    pub fn on_attach(&mut self, map: &MapHandle) {
        self.map = map.clone();
    }

    pub fn data_size(&self) -> usize {
        self.data.as_ref().map_or(0, Vec::len)
    }
}

impl Drop for EditorSound {
    fn drop(&mut self) {
        if let Some(s) = self.map.sound() {
            s.unload_sample(self.sound_id);
        }
    }
}
