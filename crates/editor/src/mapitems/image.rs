//! Port of `mapitems/image.{h,cpp}`: `CEditorImage`.

use std::cell::RefCell;
use std::rc::Rc;

use renet_graphics::TextureHandle;
use renet_image::{ImageFormat, ImageInfo};
use renet_map::mapitems::TILEFLAG_OPAQUE;

use crate::env::MapHandle;

pub type ImageRef = Rc<RefCell<EditorImage>>;

/// `CEditorImage`: the image data (`CImageInfo`), its texture and the map
/// item fields.
pub struct EditorImage {
    pub map: MapHandle,
    /// `CImageInfo` part. `None` data is `m_pData == nullptr`.
    pub width: usize,
    pub height: usize,
    pub format: ImageFormat,
    pub data: Option<Vec<u8>>,
    pub texture: TextureHandle,
    pub external: i32,
    /// `char m_aName[IO_MAX_PATH_LENGTH]`.
    pub name: String,
    pub tile_flags: [u8; 256],
    /// `m_Automapper`.
    pub automapper: crate::auto_map::Automapper,
}

impl EditorImage {
    /// `CEditorImage(pMap)`.
    pub fn new(map: &MapHandle) -> Self {
        EditorImage {
            map: map.clone(),
            width: 0,
            height: 0,
            format: ImageFormat::Rgba,
            data: None,
            texture: TextureHandle::default(),
            external: 0,
            name: String::new(),
            tile_flags: [0; 256],
            automapper: Default::default(),
        }
    }

    pub fn into_ref(self) -> ImageRef {
        Rc::new(RefCell::new(self))
    }

    /// `OnAttach`.
    pub fn on_attach(&mut self, map: &MapHandle) {
        self.map = map.clone();
    }

    /// `CImageInfo::DataSize`.
    pub fn data_size(&self) -> usize {
        self.width * self.height * self.format.pixel_size()
    }

    /// The image as a `CImageInfo` (copying its pixels).
    pub fn image_info(&self) -> ImageInfo {
        ImageInfo {
            width: self.width,
            height: self.height,
            format: self.format,
            data: self.data.clone().unwrap_or_default(),
        }
    }

    /// `operator=(CImageInfo &&)`.
    pub fn assign(&mut self, image: ImageInfo) {
        self.width = image.width;
        self.height = image.height;
        self.format = image.format;
        self.data = Some(image.data);
    }

    /// `CImageInfo::DataEquals`.
    pub fn data_equals(&self, other: &EditorImage) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.format == other.format
            && self.data == other.data
    }

    /// `AnalyseTileFlags`.
    pub fn analyse_tile_flags(&mut self) {
        self.tile_flags = [0; 256];

        let tile_width = self.width / 16;
        let tile_height = self.height / 16;
        if tile_width == tile_height && self.format == ImageFormat::Rgba {
            let Some(data) = &self.data else { return };
            let mut tile_id = 0;
            for ty in 0..16 {
                for tx in 0..16 {
                    let mut opaque = true;
                    'outer: for x in 0..tile_width {
                        for y in 0..tile_height {
                            let p = (ty * tile_width + y) * self.width + tx * tile_width + x;
                            if data[p * 4 + 3] < 250 {
                                opaque = false;
                                // the original only leaves the inner loop
                                break;
                            }
                        }
                        if !opaque {
                            // keeps scanning columns but the result stays false
                            continue 'outer;
                        }
                    }
                    if opaque {
                        self.tile_flags[tile_id] |= TILEFLAG_OPAQUE as u8;
                    }
                    tile_id += 1;
                }
            }
        }
    }

    /// `Free`.
    pub fn free(&mut self) {
        self.map.env.unload_texture(&mut self.texture);
        self.width = 0;
        self.height = 0;
        self.data = None;
        self.automapper.unload();
    }

    /// `m_Automapper.Load(m_aName)`.
    pub fn load_automapper(&mut self) {
        let storage = self.map.env.storage.clone();
        let name = self.name.clone();
        self.automapper.load(&storage, &name);
    }
}

impl Drop for EditorImage {
    fn drop(&mut self) {
        self.map.env.unload_texture(&mut self.texture);
    }
}
