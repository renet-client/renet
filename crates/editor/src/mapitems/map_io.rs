//! Port of `mapitems/map_io.cpp`: `CEditorMap::Save`, `Load`, `Append`,
//! `PerformSanityChecks`, `PerformAutosave` and `CDataFileWriterFinishJob`.

use std::collections::HashSet;
use std::rc::Rc;

use renet_engine::storage::{IOFLAG_READ, IOFLAG_WRITE, Storage, TYPE_ALL, TYPE_SAVE};
use renet_image::ImageFormat;
use renet_map::datafile::{CompressionLevel, DataFileWriter};
use renet_map::map::Map;
use renet_map::mapitems::*;
use renet_map::mapitems_ex::{
    AUTOMAPPER_CONFIG_FLAG_AUTOMATIC, MAPITEMTYPE_AUTOMAPPER_CONFIG, MAPITEMTYPE_ENVPOINTS_BEZIER,
    MapItemAutomapperConfig,
};
use renet_map::math::IVec2;
use renet_render::envelope::{EnvelopePointAccess, MapEnvelopePointAccess};

use crate::mapitems::envelope::Envelope;
use crate::mapitems::image::EditorImage;
use crate::mapitems::layer::{Layer, LayerKind, LayerRef, TilesSpecial};
use crate::mapitems::map::{EditorMap, EditorMapSetting, ErrorHandler};
use crate::mapitems::sound::EditorSound;

/// `CSoundSourceDeprecated`: compatibility with old sound layers.
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct SoundSourceDeprecated {
    position: IVec2,
    looped: i32,
    time_delay: i32,
    falloff_distance: i32,
    pos_env: i32,
    pos_env_offset: i32,
    sound_env: i32,
    sound_env_offset: i32,
}

fn ints<T: bytemuck::Pod>(item: &T) -> &[i32] {
    bytemuck::cast_slice(bytemuck::bytes_of(item))
}

/// `CDataFileWriterFinishJob`: finishes the datafile and moves the
/// temporary file to its real name.
pub struct DataFileWriterFinishJob {
    pub real_filename: String,
    pub temp_filename: String,
    pub error_message: String,
    writer: Option<DataFileWriter>,
}

impl DataFileWriterFinishJob {
    /// `Run`.
    pub fn run(&mut self, storage: &Storage) {
        if let Some(writer) = self.writer.take() {
            let _ = writer.finish();
        }

        if !storage.rename_file(&self.temp_filename, &self.real_filename, TYPE_SAVE) {
            self.error_message = format!(
                "Saving failed: Could not move temporary map file '{}' to '{}'.",
                self.temp_filename, self.real_filename
            );
            log::error!(target: "editor/save", "{}", self.error_message);
            return;
        }

        log::trace!(target: "editor/save", "Saved map to '{}'.", self.real_filename);
    }
}

impl EditorMap {
    /// `Save`: writes the map to a temporary file. The returned job finishes
    /// the file and renames it (the editor runs it on a worker thread).
    pub fn save(
        &mut self,
        filename: &str,
        error_handler: ErrorHandler<'_>,
    ) -> Option<DataFileWriterFinishJob> {
        let filename_tmp = Storage::format_tmp_path(filename);

        log::info!(target: "editor/save", "Saving map to '{filename_tmp}'...");

        if !self.perform_pre_save_sanity_checks(error_handler) {
            return None;
        }

        let storage = self.env().storage.clone();
        let Some((file, _)) = storage.open_file(&filename_tmp, IOFLAG_WRITE, TYPE_SAVE) else {
            error_handler(&format!(
                "Error: Failed to open file '{filename_tmp}' for writing."
            ));
            return None;
        };
        let mut writer = DataFileWriter::from_file(file);

        // save version
        {
            let item = MapItemVersion { version: 1 };
            writer.add_item(MAPITEMTYPE_VERSION, 0, ints(&item), None);
        }

        // save map info
        {
            let mut item = MapItemInfoSettings {
                version: 1,
                ..Default::default()
            };
            item.author = writer.add_data_string(&self.map_info.author);
            item.map_version = writer.add_data_string(&self.map_info.version);
            item.credits = writer.add_data_string(&self.map_info.credits);
            item.license = writer.add_data_string(&self.map_info.license);

            item.settings = -1;
            if !self.settings.is_empty() {
                let mut settings = Vec::new();
                for setting in &self.settings {
                    settings.extend_from_slice(setting.command.as_bytes());
                    settings.push(0);
                }
                item.settings = writer.add_data(&settings, CompressionLevel::Default);
            }

            writer.add_item(MAPITEMTYPE_INFO, 0, ints(&item), None);
        }

        // save images
        for (i, image) in self.images.iter().enumerate() {
            let mut img = image.borrow_mut();

            // analyse the image for when saving (should be done when we load the image)
            img.analyse_tile_flags();

            let mut item = MapItemImage {
                version: 1,
                width: img.width as i32,
                height: img.height as i32,
                external: img.external,
                ..Default::default()
            };
            item.image_name = writer.add_data_string(&img.name);
            if img.external != 0 {
                item.image_data = -1;
            } else {
                assert!(
                    img.format == ImageFormat::Rgba,
                    "Embedded images must be in RGBA format"
                );
                let size = img.data_size();
                let data = img.data.as_deref().unwrap_or(&[]);
                item.image_data = writer.add_data(&data[..size], CompressionLevel::Default);
            }
            writer.add_item(MAPITEMTYPE_IMAGE, i as i32, ints(&item), None);
        }

        // save sounds
        for (i, sound) in self.sounds.iter().enumerate() {
            let sound = sound.borrow();
            let mut item = MapItemSound {
                version: 1,
                external: 0,
                ..Default::default()
            };
            item.sound_name = writer.add_data_string(&sound.name);
            item.sound_data = writer.add_data(
                sound.data.as_deref().unwrap_or(&[]),
                CompressionLevel::Default,
            );
            // Value is not read in new versions, but we still need to write it for compatibility with old versions.
            item.sound_data_size = sound.data_size() as i32;

            writer.add_item(MAPITEMTYPE_SOUND, i as i32, ints(&item), None);
        }

        // save layers
        let mut layer_count = 0;
        let mut automapper_count = 0;
        for (group_count, group) in self.groups.iter().enumerate() {
            log::trace!(target: "editor/save", "Saving group");
            let group = group.borrow();

            let mut gitem = MapItemGroup {
                version: 3,
                parallax_x: group.parallax_x,
                parallax_y: group.parallax_y,
                offset_x: group.offset_x,
                offset_y: group.offset_y,
                use_clipping: group.use_clipping,
                clip_x: group.clip_x,
                clip_y: group.clip_y,
                clip_w: group.clip_w,
                clip_h: group.clip_h,
                start_layer: layer_count,
                num_layers: 0,
                ..Default::default()
            };

            // save group name
            str_to_ints(&mut gitem.name, group.name.as_bytes());

            for layer in &group.layers {
                let type_ = layer.borrow().type_;
                if type_ == LAYERTYPE_TILES {
                    log::trace!(target: "editor/save", "Saving tiles layer");
                    self.prepare_for_save(layer);
                    let layer = layer.borrow();
                    let tiles = layer.tiles().unwrap();

                    let mut item = MapItemLayerTilemap {
                        version: 3,
                        ..Default::default()
                    };
                    item.layer.version = 0; // was previously uninitialized, do not rely on it being 0
                    item.layer.flags = layer.flags;
                    item.layer.type_ = layer.type_;

                    item.color = tiles.color;
                    item.color_env = tiles.color_env;
                    item.color_env_offset = tiles.color_env_offset;

                    item.width = tiles.width;
                    item.height = tiles.height;

                    item.flags = if tiles.has_tele {
                        TILESLAYERFLAG_TELE
                    } else if tiles.has_speedup {
                        TILESLAYERFLAG_SPEEDUP
                    } else if tiles.has_front {
                        TILESLAYERFLAG_FRONT
                    } else if tiles.has_switch {
                        TILESLAYERFLAG_SWITCH
                    } else if tiles.has_tune {
                        TILESLAYERFLAG_TUNE
                    } else if tiles.has_game {
                        TILESLAYERFLAG_GAME
                    } else {
                        0
                    };

                    item.image = tiles.image;

                    // the following values were previously uninitialized, do not rely on them being -1 when unused
                    item.tele = -1;
                    item.speedup = -1;
                    item.front = -1;
                    item.switch = -1;
                    item.tune = -1;

                    let tile_bytes: &[u8] = bytemuck::cast_slice(&tiles.tiles);
                    if item.flags != 0 && !tiles.has_game {
                        let empty = vec![0u8; tile_bytes.len()];
                        item.data = writer.add_data(&empty, CompressionLevel::Default);

                        if tiles.has_tele {
                            let TilesSpecial::Tele(t) = &tiles.special else {
                                unreachable!("tele flag on a non-tele layer")
                            };
                            item.tele = writer.add_data(
                                bytemuck::cast_slice(&t.tele_tiles),
                                CompressionLevel::Default,
                            );
                        } else if tiles.has_speedup {
                            let TilesSpecial::Speedup(t) = &tiles.special else {
                                unreachable!("speedup flag on a non-speedup layer")
                            };
                            item.speedup = writer.add_data(
                                bytemuck::cast_slice(&t.speedup_tiles),
                                CompressionLevel::Default,
                            );
                        } else if tiles.has_front {
                            item.front = writer.add_data(tile_bytes, CompressionLevel::Default);
                        } else if tiles.has_switch {
                            let TilesSpecial::Switch(t) = &tiles.special else {
                                unreachable!("switch flag on a non-switch layer")
                            };
                            item.switch = writer.add_data(
                                bytemuck::cast_slice(&t.switch_tiles),
                                CompressionLevel::Default,
                            );
                        } else if tiles.has_tune {
                            let TilesSpecial::Tune(t) = &tiles.special else {
                                unreachable!("tune flag on a non-tune layer")
                            };
                            item.tune = writer.add_data(
                                bytemuck::cast_slice(&t.tune_tiles),
                                CompressionLevel::Default,
                            );
                        }
                    } else {
                        item.data = writer.add_data(tile_bytes, CompressionLevel::Default);
                    }

                    // save layer name
                    str_to_ints(&mut item.name, layer.name.as_bytes());

                    // save item
                    writer.add_item(MAPITEMTYPE_LAYER, layer_count, ints(&item), None);

                    // save auto mapper of each tile layer (not physics layer)
                    if item.flags == 0 {
                        let mut automapper = MapItemAutomapperConfig {
                            version: 1,
                            group_id: group_count as i32,
                            layer_id: gitem.num_layers,
                            automapper_config: tiles.automapper_config,
                            automapper_seed: tiles.seed,
                            flags: 0,
                        };
                        if tiles.auto_automapper {
                            automapper.flags |= AUTOMAPPER_CONFIG_FLAG_AUTOMATIC;
                        }
                        writer.add_item(
                            MAPITEMTYPE_AUTOMAPPER_CONFIG,
                            automapper_count,
                            ints(&automapper),
                            None,
                        );
                        automapper_count += 1;
                    }
                } else if type_ == LAYERTYPE_QUADS {
                    log::trace!(target: "editor/save", "Saving quads layer");
                    let layer = layer.borrow();
                    let quads = layer.quads().unwrap();
                    let mut item = MapItemLayerQuads {
                        version: 2,
                        ..Default::default()
                    };
                    item.layer.version = 0; // was previously uninitialized, do not rely on it being 0
                    item.layer.flags = layer.flags;
                    item.layer.type_ = layer.type_;
                    item.image = quads.image;

                    item.num_quads = 0;
                    item.data = -1;
                    if !quads.quads.is_empty() {
                        // add the data
                        item.num_quads = quads.quads.len() as i32;
                        item.data = writer.add_data_swapped(bytemuck::cast_slice(&quads.quads));
                    } else {
                        // add dummy data for backwards compatibility
                        // this allows the layer to be loaded with an empty array since m_NumQuads is 0 while saving
                        let dummy = Quad::default();
                        item.data = writer.add_data_swapped(ints(&dummy));
                    }

                    // save layer name
                    str_to_ints(&mut item.name, layer.name.as_bytes());

                    // save item
                    writer.add_item(MAPITEMTYPE_LAYER, layer_count, ints(&item), None);
                } else if type_ == LAYERTYPE_SOUNDS {
                    log::trace!(target: "editor/save", "Saving sounds layer");
                    let layer = layer.borrow();
                    let sounds = layer.sounds().unwrap();
                    let mut item = MapItemLayerSounds {
                        version: 2,
                        ..Default::default()
                    };
                    item.layer.version = 0; // was previously uninitialized, do not rely on it being 0
                    item.layer.flags = layer.flags;
                    item.layer.type_ = layer.type_;
                    item.sound = sounds.sound;

                    item.num_sources = 0;
                    if !sounds.sources.is_empty() {
                        // add the data
                        item.num_sources = sounds.sources.len() as i32;
                        item.data = writer.add_data_swapped(bytemuck::cast_slice(&sounds.sources));
                    } else {
                        // add dummy data for backwards compatibility
                        // this allows the layer to be loaded with an empty array since m_NumSources is 0 while saving
                        let dummy = SoundSource::default();
                        item.data = writer.add_data_swapped(ints(&dummy));
                    }

                    // save layer name
                    str_to_ints(&mut item.name, layer.name.as_bytes());

                    // save item
                    writer.add_item(MAPITEMTYPE_LAYER, layer_count, ints(&item), None);
                }

                gitem.num_layers += 1;
                layer_count += 1;
            }

            writer.add_item(MAPITEMTYPE_GROUP, group_count as i32, ints(&gitem), None);
        }

        // save envelopes
        log::trace!(target: "editor/save", "Saving envelopes");
        let mut point_count = 0;
        for (e, envelope) in self.envelopes.iter().enumerate() {
            let envelope = envelope.borrow();
            let mut item = MapItemEnvelope {
                version: 2,
                channels: envelope.get_channels(),
                start_point: point_count,
                num_points: envelope.points.len() as i32,
                synchronized: envelope.synchronized as i32,
                ..Default::default()
            };
            str_to_ints(&mut item.name, envelope.name.as_bytes());

            writer.add_item(MAPITEMTYPE_ENVELOPE, e as i32, ints(&item), None);
            point_count += item.num_points;
        }

        // save points
        log::trace!(target: "editor/save", "Saving envelope points");
        let bezier_used = self.envelopes.iter().any(|e| {
            e.borrow()
                .points
                .iter()
                .any(|p| p.point.curvetype == CURVETYPE_BEZIER)
        });

        let mut points: Vec<EnvPoint> = Vec::with_capacity(point_count.max(1) as usize);
        let mut points_bezier: Vec<EnvPointBezier> = Vec::new();
        for envelope in &self.envelopes {
            let envelope = envelope.borrow();
            let mut prev: Option<&EnvPointRuntime> = None;
            for point in &envelope.points {
                points.push(point.point);
                if bezier_used {
                    let mut bezier = EnvPointBezier::default();
                    if point.point.curvetype == CURVETYPE_BEZIER {
                        bezier.out_tangent_delta_x = point.bezier.out_tangent_delta_x;
                        bezier.out_tangent_delta_y = point.bezier.out_tangent_delta_y;
                    }
                    if let Some(prev) = prev
                        && prev.point.curvetype == CURVETYPE_BEZIER
                    {
                        bezier.in_tangent_delta_x = point.bezier.in_tangent_delta_x;
                        bezier.in_tangent_delta_y = point.bezier.in_tangent_delta_y;
                    }
                    points_bezier.push(bezier);
                }
                prev = Some(point);
            }
        }

        writer.add_item(
            MAPITEMTYPE_ENVPOINTS,
            0,
            bytemuck::cast_slice(&points),
            None,
        );

        if bezier_used {
            writer.add_item(
                MAPITEMTYPE_ENVPOINTS_BEZIER,
                0,
                bytemuck::cast_slice(&points_bezier),
                None,
            );
        }

        // finish the data file
        Some(DataFileWriterFinishJob {
            real_filename: filename.to_string(),
            temp_filename: filename_tmp,
            error_message: String::new(),
            writer: Some(writer),
        })
    }

    /// `CLayerTiles::PrepareForSave`: keeps the flip and rotate flags and
    /// adds the opaque flags of the layer's image.
    fn prepare_for_save(&self, layer: &LayerRef) {
        let mut layer = layer.borrow_mut();
        let tiles = layer.tiles_mut().unwrap();
        for tile in tiles.tiles.iter_mut() {
            tile.flags &= (TILEFLAG_XFLIP | TILEFLAG_YFLIP | TILEFLAG_ROTATE) as u8;
        }

        if tiles.image != -1 && tiles.color.a == 255 {
            let image = self.images[tiles.image as usize].borrow();
            for tile in tiles.tiles.iter_mut() {
                tile.flags |= image.tile_flags[tile.index as usize];
            }
        }
    }

    /// `PerformPreSaveSanityChecks`.
    pub fn perform_pre_save_sanity_checks(&self, error_handler: ErrorHandler<'_>) -> bool {
        let mut success = true;

        for image in &self.images {
            let image = image.borrow();
            if image.external == 0 && image.data.is_none() {
                error_handler(&format!(
                    "Error: Saving is not possible because the image '{}' could not be loaded. Remove or replace this image.",
                    image.name
                ));
                success = false;
            }
        }

        for sound in &self.sounds {
            let sound = sound.borrow();
            if sound.data.is_none() {
                error_handler(&format!(
                    "Error: Saving is not possible because the sound '{}' could not be loaded. Remove or replace this sound.",
                    sound.name
                ));
                success = false;
            }
        }

        success
    }

    fn load_png(&self, path: &str) -> Option<renet_image::ImageInfo> {
        if let Some(mut g) = self.shared.graphics() {
            return g.load_png(path, TYPE_ALL);
        }
        let file = self
            .env()
            .storage
            .open_file(path, IOFLAG_READ, TYPE_ALL)
            .map(|(f, _)| f);
        renet_image::png::load_png_file(file, path)
            .ok()
            .map(|l| l.image)
    }

    fn load_texture(&self, img: &mut EditorImage, name: &str) {
        if let Some(mut g) = self.shared.graphics() {
            let mut flags = g.texture_load_flags();
            if img.width % 16 != 0 || img.height % 16 != 0 {
                flags = 0;
            }
            img.texture = g.load_texture_raw(&img.image_info(), flags, Some(name));
        }
    }

    /// `Load`.
    pub fn load(
        &mut self,
        filename: &str,
        storage_type: i32,
        error_handler: ErrorHandler<'_>,
    ) -> bool {
        let storage = self.env().storage.clone();
        let loaded = storage
            .open_file(filename, IOFLAG_READ, storage_type)
            .and_then(|(file, _)| Map::load_file(filename, filename, file).ok());
        let Some(mut map) = loaded else {
            error_handler("Error: Failed to open map file. See local console for details.");
            return false;
        };

        // load map info
        {
            let (start, num) = map.get_type(MAPITEMTYPE_INFO);
            for i in start..start + num {
                let item_size = map.item_size(i);
                let it = map.item(i);
                let item_id = it.id;
                if it.data.is_empty() || item_id != 0 {
                    continue;
                }
                let item: MapItemInfoSettings = map.item_as(i);

                let mut read_string_info =
                    |map: &mut Map, index: i32, size: usize, context: &str| match map
                        .data_string(index)
                    {
                        None => {
                            error_handler(&format!(
                                "Error: Failed to read {context} from map info."
                            ));
                            String::new()
                        }
                        Some(s) => crate::mapitems::layer::str_copy_sized(s, size),
                    };

                self.map_info.author = read_string_info(&mut map, item.author, 32, "author");
                self.map_info.version = read_string_info(&mut map, item.map_version, 16, "version");
                self.map_info.credits = read_string_info(&mut map, item.credits, 128, "credits");
                self.map_info.license = read_string_info(&mut map, item.license, 32, "license");

                if item.version != 1 || item_size < size_of::<MapItemInfoSettings>() as i32 {
                    break;
                }

                if item.settings <= -1 {
                    break;
                }

                let size = map.data_size(item.settings).max(0) as usize;
                if let Some(settings) = map.data(item.settings) {
                    let settings = &settings[..size.min(settings.len())];
                    let mut next = 0;
                    while next < settings.len() {
                        let len = settings[next..]
                            .iter()
                            .position(|&b| b == 0)
                            .unwrap_or(settings.len() - next);
                        let s = String::from_utf8_lossy(&settings[next..next + len]);
                        self.settings.push(EditorMapSetting::new(&s));
                        next += len + 1;
                    }
                }
            }
        }

        // load images
        {
            let (start, num) = map.get_type(MAPITEMTYPE_IMAGE);
            for i in 0..num {
                let item: MapItemImageV2 = map.item_as(start + i);

                // copy base info
                let mut img = EditorImage::new(&self.shared);
                img.external = item.external;

                match map.data_string(item.image_name) {
                    Some(name) if !name.is_empty() => {
                        img.name = crate::mapitems::layer::str_copy_sized(name, 512);
                    }
                    _ => error_handler(&format!("Error: Failed to read name of image {i}.")),
                }

                if item.version > 1 && item.must_be_1 != 1 {
                    error_handler(&format!(
                        "Error: Unsupported image type of image {i} '{}'.",
                        img.name
                    ));
                }

                if img.external != 0 || (item.version > 1 && item.must_be_1 != 1) {
                    let path = format!("mapres/{}.png", img.name);

                    // load external
                    if let Some(mut image) = self.load_png(&path) {
                        renet_image::manipulation::convert_to_rgba(&mut image);
                        img.assign(image);
                        img.external = 1;
                        self.load_texture(&mut img, &path);
                    } else {
                        error_handler(&format!(
                            "Error: Failed to load external image '{}'.",
                            img.name
                        ));
                    }
                } else {
                    img.width = item.width.max(0) as usize;
                    img.height = item.height.max(0) as usize;
                    img.format = ImageFormat::Rgba;

                    let data_size = map.data_size(item.image_data);
                    let data = map.data(item.image_data);
                    if item.width <= 0
                        || item.height <= 0
                        || data.is_none()
                        || (data_size.max(0) as usize) < img.data_size()
                    {
                        img.width = 0;
                        img.height = 0;
                        error_handler(&format!(
                            "Error: Failed to load data of image {i} '{}'.",
                            img.name
                        ));
                    } else {
                        // copy image data
                        let size = img.data_size();
                        img.data = Some(data.unwrap()[..size].to_vec());
                        let name = img.name.clone();
                        self.load_texture(&mut img, &name);
                    }
                }

                // load auto mapper file
                img.load_automapper();

                self.images.push(img.into_ref());

                // unload image
                map.unload_data(item.image_data);
                map.unload_data(item.image_name);
            }
        }

        // load sounds
        {
            let (start, num) = map.get_type(MAPITEMTYPE_SOUND);
            for i in 0..num {
                let item: MapItemSound = map.item_as(start + i);

                // copy base info
                let mut sound = EditorSound::new(&self.shared);

                match map.data_string(item.sound_name) {
                    Some(name) if !name.is_empty() => {
                        sound.name = crate::mapitems::layer::str_copy_sized(name, 512);
                    }
                    _ => error_handler(&format!("Error: Failed to read name of sound {i}.")),
                }

                if item.external != 0 {
                    let path = format!("mapres/{}.opus", sound.name);

                    // load external
                    if let Some(data) = storage.read_file(&path, TYPE_ALL) {
                        if let Some(s) = self.shared.sound() {
                            sound.sound_id = s.load_opus_from_mem(&data, true, &sound.name);
                        }
                        sound.data = Some(data);
                    } else {
                        error_handler(&format!(
                            "Error: Failed to load external sound '{}'.",
                            sound.name
                        ));
                    }
                } else {
                    let size = map.data_size(item.sound_data).max(0) as usize;
                    let data = map
                        .data(item.sound_data)
                        .map(|d| d[..size.min(d.len())].to_vec())
                        .unwrap_or_default();
                    if let Some(s) = self.shared.sound() {
                        sound.sound_id = s.load_opus_from_mem(&data, true, &sound.name);
                    }
                    sound.data = Some(data);
                }

                self.sounds.push(sound.into_ref());

                // unload sound
                map.unload_data(item.sound_data);
                map.unload_data(item.sound_name);
            }
        }

        // load groups
        {
            let (layers_start, _layers_num) = map.get_type(MAPITEMTYPE_LAYER);
            let (start, num) = map.get_type(MAPITEMTYPE_GROUP);

            for g in 0..num {
                let gitem: MapItemGroup = map.item_as(start + g);

                if gitem.version < 1 || gitem.version > 3 {
                    continue;
                }

                let group_ref = self.new_group();
                {
                    let mut group = group_ref.borrow_mut();
                    group.parallax_x = gitem.parallax_x;
                    group.parallax_y = gitem.parallax_y;
                    group.offset_x = gitem.offset_x;
                    group.offset_y = gitem.offset_y;

                    if gitem.version >= 2 {
                        group.use_clipping = gitem.use_clipping;
                        group.clip_x = gitem.clip_x;
                        group.clip_y = gitem.clip_y;
                        group.clip_w = gitem.clip_w;
                        group.clip_h = gitem.clip_h;
                    }

                    // load group name
                    if gitem.version >= 3 {
                        group.name = ints_to_name(&gitem.name, 12);
                    }
                }

                for l in 0..gitem.num_layers {
                    let index = layers_start + gitem.start_layer + l;
                    if index < 0 || index >= map.num_items() || map.item(index).data.is_empty() {
                        continue;
                    }
                    let layer_item: MapItemLayer = map.item_as(index);

                    if layer_item.type_ == LAYERTYPE_TILES {
                        let tilemap: MapItemLayerTilemap = map.item_as(index);
                        let (w, h) = (tilemap.width, tilemap.height);

                        let layer = if tilemap.flags & TILESLAYERFLAG_GAME != 0 {
                            let layer = Layer::new_game(&self.shared, w, h).into_ref();
                            self.make_game_layer(layer.clone());
                            self.make_game_group(group_ref.clone());
                            layer
                        } else if tilemap.flags & TILESLAYERFLAG_TELE != 0 {
                            let layer = Layer::new_tele(&self.shared, w, h).into_ref();
                            self.make_tele_layer(layer.clone());
                            layer
                        } else if tilemap.flags & TILESLAYERFLAG_SPEEDUP != 0 {
                            let layer = Layer::new_speedup(&self.shared, w, h).into_ref();
                            self.make_speedup_layer(layer.clone());
                            layer
                        } else if tilemap.flags & TILESLAYERFLAG_FRONT != 0 {
                            let layer = Layer::new_front(&self.shared, w, h).into_ref();
                            self.make_front_layer(layer.clone());
                            layer
                        } else if tilemap.flags & TILESLAYERFLAG_SWITCH != 0 {
                            let layer = Layer::new_switch(&self.shared, w, h).into_ref();
                            self.make_switch_layer(layer.clone());
                            layer
                        } else if tilemap.flags & TILESLAYERFLAG_TUNE != 0 {
                            let layer = Layer::new_tune(&self.shared, w, h).into_ref();
                            self.make_tune_layer(layer.clone());
                            layer
                        } else {
                            let mut layer = Layer::new_tiles(&self.shared, w, h);
                            let t = layer.tiles_mut().unwrap();
                            t.color = tilemap.color;
                            t.color_env = tilemap.color_env;
                            t.color_env_offset = tilemap.color_env_offset;
                            layer.into_ref()
                        };

                        layer.borrow_mut().flags = layer_item.flags;

                        group_ref.borrow_mut().add_layer(layer.clone());
                        let mut l_mut = layer.borrow_mut();
                        let num_images = self.images.len() as i32;
                        let name = ints_to_name(&tilemap.name, 12);
                        l_mut.name = name;
                        let tiles = l_mut.tiles_mut().unwrap();
                        tiles.image = tilemap.image;

                        // validate image index
                        if tiles.image < -1 || tiles.image >= num_images {
                            tiles.image = -1;
                        }

                        let area = tiles.tiles.len();
                        if tiles.has_tele {
                            if let Some(data) = map.data(tilemap.tele) {
                                let TilesSpecial::Tele(t) = &mut tiles.special else {
                                    unreachable!()
                                };
                                copy_pod(&mut t.tele_tiles, data);
                                for i in 0..area {
                                    tiles.tiles[i].index =
                                        if is_valid_tele_tile(t.tele_tiles[i].type_ as i32) {
                                            t.tele_tiles[i].type_
                                        } else {
                                            0
                                        };
                                }
                            }
                            map.unload_data(tilemap.tele);
                        } else if tiles.has_speedup {
                            if let Some(data) = map.data(tilemap.speedup) {
                                let TilesSpecial::Speedup(t) = &mut tiles.special else {
                                    unreachable!()
                                };
                                copy_pod(&mut t.speedup_tiles, data);
                                for i in 0..area {
                                    let s = t.speedup_tiles[i];
                                    tiles.tiles[i].index =
                                        if is_valid_speedup_tile(s.type_ as i32) && s.force > 0 {
                                            s.type_
                                        } else {
                                            0
                                        };
                                }
                            }
                            map.unload_data(tilemap.speedup);
                        } else if tiles.has_front {
                            if let Some(data) = map.data(tilemap.front) {
                                copy_pod(&mut tiles.tiles, data);
                            }
                            map.unload_data(tilemap.front);
                        } else if tiles.has_switch {
                            if let Some(data) = map.data(tilemap.switch) {
                                let TilesSpecial::Switch(t) = &mut tiles.special else {
                                    unreachable!()
                                };
                                copy_pod(&mut t.switch_tiles, data);
                                for i in 0..area {
                                    let s = t.switch_tiles[i];
                                    let ty = s.type_ as i32;
                                    if (ty > ENTITY_CRAZY_SHOTGUN + ENTITY_OFFSET
                                        && ty < ENTITY_DRAGGER_WEAK + ENTITY_OFFSET)
                                        || ty == ENTITY_LASER_O_FAST + 1 + ENTITY_OFFSET
                                    {
                                        continue;
                                    } else if ty >= ENTITY_ARMOR_1 + ENTITY_OFFSET
                                        && ty <= ENTITY_DOOR + ENTITY_OFFSET
                                    {
                                        tiles.tiles[i].index = s.type_;
                                        tiles.tiles[i].flags = s.flags;
                                        continue;
                                    }

                                    if is_valid_switch_tile(ty) {
                                        tiles.tiles[i].index = s.type_;
                                        tiles.tiles[i].flags = s.flags;
                                    }
                                }
                            }
                            map.unload_data(tilemap.switch);
                        } else if tiles.has_tune {
                            if let Some(data) = map.data(tilemap.tune) {
                                let TilesSpecial::Tune(t) = &mut tiles.special else {
                                    unreachable!()
                                };
                                copy_pod(&mut t.tune_tiles, data);
                                for i in 0..area {
                                    tiles.tiles[i].index =
                                        if is_valid_tune_tile(t.tune_tiles[i].type_ as i32) {
                                            t.tune_tiles[i].type_
                                        } else {
                                            0
                                        };
                                }
                            }
                            map.unload_data(tilemap.tune);
                        } else {
                            // regular tile layer or game layer
                            if let Some(data) = map.data(tilemap.data) {
                                copy_pod(&mut tiles.tiles, data);
                            }
                            map.unload_data(tilemap.data);
                        }
                    } else if layer_item.type_ == LAYERTYPE_QUADS {
                        let qitem: MapItemLayerQuads = map.item_as(index);

                        let mut layer = Layer::new_quads(&self.shared);
                        layer.flags = layer_item.flags;
                        let num_images = self.images.len() as i32;
                        {
                            let quads = layer.quads_mut().unwrap();
                            quads.image = qitem.image;

                            // validate image index
                            if quads.image < -1 || quads.image >= num_images {
                                quads.image = -1;
                            }
                        }

                        // load layer name
                        if qitem.version >= 2 {
                            layer.name = ints_to_name(&qitem.name, 12);
                        }

                        if qitem.num_quads > 0 {
                            let need = size_of::<Quad>() * qitem.num_quads as usize;
                            let size = map.data_size(qitem.data);
                            match map.data(qitem.data) {
                                Some(data) if (size.max(0) as usize) >= need => {
                                    let quads = layer.quads_mut().unwrap();
                                    quads.quads = vec![Quad::default(); qitem.num_quads as usize];
                                    copy_pod(&mut quads.quads, &data[..need]);
                                }
                                _ => error_handler(&format!(
                                    "Error: Failed to read quads of layer {l}."
                                )),
                            }
                            map.unload_data(qitem.data);
                        }

                        group_ref.borrow_mut().add_layer(layer.into_ref());
                    } else if layer_item.type_ == LAYERTYPE_SOUNDS
                        || layer_item.type_ == LAYERTYPE_SOUNDS_DEPRECATED
                    {
                        let sitem: MapItemLayerSounds = map.item_as(index);
                        if sitem.version < 1 || sitem.version > 2 {
                            continue;
                        }
                        let deprecated = layer_item.type_ == LAYERTYPE_SOUNDS_DEPRECATED;

                        let mut layer = Layer::new_sounds(&self.shared);
                        layer.flags = layer_item.flags;
                        let num_sounds = self.sounds.len() as i32;
                        {
                            let sounds = layer.sounds_mut().unwrap();
                            sounds.sound = sitem.sound;

                            // validate sound index
                            if sounds.sound < -1 || sounds.sound >= num_sounds {
                                sounds.sound = -1;
                            }
                        }

                        // load layer name
                        layer.name = ints_to_name(&sitem.name, 12);

                        if sitem.num_sources > 0 {
                            let n = sitem.num_sources as usize;
                            let size = map.data_size(sitem.data).max(0) as usize;
                            let data = map.data(sitem.data);
                            if !deprecated {
                                let need = size_of::<SoundSource>() * n;
                                match data {
                                    Some(data) if size >= need => {
                                        let sounds = layer.sounds_mut().unwrap();
                                        sounds.sources = vec![SoundSource::default(); n];
                                        copy_pod(&mut sounds.sources, &data[..need]);
                                    }
                                    _ => error_handler(&format!(
                                        "Error: Failed to read sound sources of layer {l}."
                                    )),
                                }
                            } else {
                                // compatibility with old sound layers
                                let need = size_of::<SoundSourceDeprecated>() * n;
                                match data {
                                    Some(data) if size >= need => {
                                        let mut old = vec![SoundSourceDeprecated::default(); n];
                                        copy_pod(&mut old, &data[..need]);
                                        let sounds = layer.sounds_mut().unwrap();
                                        sounds.sources = vec![SoundSource::default(); n];
                                        for (source, old) in sounds.sources.iter_mut().zip(&old) {
                                            source.position = old.position;
                                            source.looped = old.looped;
                                            source.pan = 1;
                                            source.time_delay = old.time_delay;
                                            source.falloff = 0;

                                            source.pos_env = old.pos_env;
                                            source.pos_env_offset = old.pos_env_offset;
                                            source.sound_env = old.sound_env;
                                            source.sound_env_offset = old.sound_env_offset;

                                            source.shape.type_ = SOUNDSHAPE_CIRCLE;
                                            source.shape.data[0] = old.falloff_distance;
                                        }
                                    }
                                    _ => error_handler(&format!(
                                        "Error: Failed to read sound sources of layer {l}."
                                    )),
                                }
                            }
                            map.unload_data(sitem.data);
                        }

                        group_ref.borrow_mut().add_layer(layer.into_ref());
                    }
                }
            }
        }

        // load envelopes
        {
            let points = MapEnvelopePointAccess::new(&map);
            for (envelope_index, item) in points.envelopes().iter().enumerate() {
                let mut channels = item.channels;
                if channels <= 0 || channels == 2 || channels > ENVPOINT_MAX_CHANNELS as i32 {
                    // Fall back to showing all channels if the number of channels is unsupported
                    channels = ENVPOINT_MAX_CHANNELS as i32;
                }
                if channels != item.channels {
                    error_handler(&format!(
                        "Error: Envelope {envelope_index} had an invalid number of channels, {}, which was changed to {channels}.",
                        item.channels
                    ));
                }

                let mut envelope = Envelope::with_channels(channels);
                envelope.points = vec![EnvPointRuntime::default(); item.num_points.max(0) as usize];
                for point_index in 0..item.num_points.max(0) {
                    let p = &mut envelope.points[point_index as usize];
                    if let Some(point) = points.point(item.start_point + point_index) {
                        p.point = *point;
                    }
                    if let Some(bezier) = points.bezier(item.start_point + point_index) {
                        p.bezier = *bezier;
                    }
                }
                if item.name[0] != -1 {
                    // compatibility with old maps
                    envelope.name = ints_to_name(&item.name, 32);
                }
                if item.version >= 2 {
                    envelope.synchronized = item.synchronized != 0;
                }
                self.envelopes.push(envelope.into_ref());
            }
        }

        // load automapper configurations
        {
            let (start, num) = map.get_type(MAPITEMTYPE_AUTOMAPPER_CONFIG);
            for i in 0..num {
                let item: MapItemAutomapperConfig = map.item_as(start + i);
                if item.version == 1
                    && item.group_id >= 0
                    && (item.group_id as usize) < self.groups.len()
                {
                    let group = self.groups[item.group_id as usize].borrow();
                    if item.layer_id >= 0 && (item.layer_id as usize) < group.layers.len() {
                        let mut layer = group.layers[item.layer_id as usize].borrow_mut();
                        if layer.type_ == LAYERTYPE_TILES {
                            let tiles = layer.tiles_mut().unwrap();
                            // only load auto mappers for tile layers (not physics layers)
                            if !tiles.is_physics() {
                                tiles.automapper_config = item.automapper_config;
                                tiles.seed = item.automapper_seed;
                                tiles.auto_automapper =
                                    item.flags & AUTOMAPPER_CONFIG_FLAG_AUTOMATIC != 0;
                            }
                        }
                    }
                }
            }
        }

        self.filename = crate::mapitems::layer::str_copy_sized(filename, 512);

        self.check_integrity();
        self.perform_sanity_checks(error_handler);

        self.sort_images();
        self.select_game_layer();

        self.reset_modified_state();
        true
    }

    /// `PerformSanityChecks`.
    pub fn perform_sanity_checks(&mut self, error_handler: ErrorHandler<'_>) {
        // Check if there are any images with a width or height that is not divisible by 16 which are
        // used in tile layers. Reset the image for these layers, to prevent crashes with some drivers.
        for (image_index, image) in self.images.iter().enumerate() {
            let image = image.borrow();
            if image.width % 16 != 0 || image.height % 16 != 0 {
                for (group_index, group) in self.groups.iter().enumerate() {
                    let group = group.borrow();
                    for (layer_index, layer) in group.layers.iter().enumerate() {
                        let mut layer = layer.borrow_mut();
                        let name = layer.name.clone();
                        if let LayerKind::Tiles(tiles) = &mut layer.kind
                            && tiles.image >= 0
                            && tiles.image as usize == image_index
                        {
                            tiles.image = -1;
                            error_handler(&format!(
                                "Error: The image '{}' (size {}x{}) has a width or height that is not divisible by 16 and therefore cannot be used for tile layers. The image of layer #{layer_index} '{name}' in group #{group_index} '{}' has been unset.",
                                image.name, image.width, image.height, group.name
                            ));
                        }
                    }
                }
            }
        }
    }

    /// `Append`: the map's images (minus duplicates), sounds, envelopes,
    /// groups (minus the game group) and new settings. Recording the history
    /// action is the editor's job; this returns the previous counts and the
    /// image index map it needs.
    pub fn append(
        &mut self,
        filename: &str,
        storage_type: i32,
        error_handler: ErrorHandler<'_>,
    ) -> Option<AppendInfo> {
        let mut new_map = EditorMap::new(self.env());
        if !new_map.load(filename, storage_type, error_handler) {
            return None;
        }

        let info = AppendInfo {
            groups: self.groups.len() as i32,
            images: self.images.len() as i32,
            sounds: self.sounds.len() as i32,
            envelopes: self.envelopes.len() as i32,
            index_map: Vec::new(),
        };

        // Keep a map to check if specific indices have already been replaced to prevent
        // replacing those indices again when transferring images
        let mut replaced: HashSet<usize> = HashSet::new();

        let new_images = std::mem::take(&mut new_map.images);
        for (index_to_replace, new_image) in new_images.iter().enumerate() {
            let matching = self
                .images
                .iter()
                .position(|img| img.borrow().name == new_image.borrow().name);
            let index_to_replace = index_to_replace as i32;
            let mut replace_index = |new_map: &mut EditorMap, with: i32| {
                new_map.modify_image_index(&mut |index| {
                    let key = index as *mut i32 as usize;
                    if *index == index_to_replace && !replaced.contains(&key) {
                        *index = with;
                        replaced.insert(key);
                    }
                });
            };

            if let Some(matching) = matching {
                // Check for image data
                let equals = self.images[matching]
                    .borrow()
                    .data_equals(&new_image.borrow());
                if equals {
                    log::info!(
                        target: "editor",
                        "map already contains image {} with the same data, removing duplicate",
                        new_image.borrow().name
                    );

                    // In the new map, replace the index of the duplicate image to the index of the same in the current map.
                    replace_index(&mut new_map, matching as i32);
                } else {
                    // Rename image and add it
                    let original = new_image.borrow().name.clone();
                    let mut renamed = original.clone();
                    let mut duplicate_count = 1;
                    while self.images.iter().any(|img| img.borrow().name == renamed) {
                        renamed = crate::mapitems::layer::str_copy_sized(
                            &format!("{original} ({duplicate_count})"),
                            512,
                        );
                        duplicate_count += 1;
                    }
                    new_image.borrow_mut().name = renamed;

                    log::info!(
                        target: "editor",
                        "map already contains image {} but contents of appended image is different. Renaming to {}",
                        self.images[matching].borrow().name,
                        new_image.borrow().name
                    );

                    replace_index(&mut new_map, self.images.len() as i32);
                    new_image.borrow_mut().on_attach(&self.shared);
                    self.images.push(new_image.clone());
                }
            } else {
                replace_index(&mut new_map, self.images.len() as i32);
                new_image.borrow_mut().on_attach(&self.shared);
                self.images.push(new_image.clone());
            }
        }
        drop(new_images);

        // modify indices
        let add_sounds = self.sounds.len() as i32;
        new_map.modify_sound_index(&mut |index| {
            if *index >= 0 {
                *index += add_sounds;
            }
        });
        let add_envelopes = self.envelopes.len() as i32;
        new_map.modify_envelope_index(&mut |index| {
            if *index >= 0 {
                *index += add_envelopes;
            }
        });

        // transfer sounds
        for sound in std::mem::take(&mut new_map.sounds) {
            sound.borrow_mut().on_attach(&self.shared);
            self.sounds.push(sound);
        }

        // transfer envelopes
        self.envelopes.append(&mut new_map.envelopes);

        // transfer groups
        let new_game_group = new_map.game_group.clone();
        for group in std::mem::take(&mut new_map.groups) {
            if !new_game_group
                .as_ref()
                .is_some_and(|g| Rc::ptr_eq(g, &group))
            {
                group.borrow_mut().on_attach(&self.shared);
                self.groups.push(group);
            }
        }

        // transfer server settings
        for setting in std::mem::take(&mut new_map.settings) {
            // Check if setting already exists
            if !self.settings.iter().any(|s| s.command == setting.command) {
                self.settings.push(setting);
            }
        }

        let index_map = self.sort_images();

        self.check_integrity();
        self.on_modify();

        Some(AppendInfo { index_map, ..info })
    }
}

/// `CEditorActionAppendMap::SPrevInfo` and the image index map of an append.
#[derive(Clone, Debug, Default)]
pub struct AppendInfo {
    pub groups: i32,
    pub images: i32,
    pub sounds: i32,
    pub envelopes: i32,
    pub index_map: Vec<i32>,
}

/// `IntsToStr` into a `char[size]` (empty on invalid UTF-8).
fn ints_to_name(ints: &[i32], size: usize) -> String {
    let bytes = ints_to_str(ints).unwrap_or_default();
    crate::mapitems::layer::str_copy_sized(&String::from_utf8_lossy(&bytes), size)
}

/// `mem_copy` of map data into a slice of POD values (as much as both hold).
fn copy_pod<T: bytemuck::Pod>(dst: &mut [T], src: &[u8]) {
    let dst_bytes: &mut [u8] = bytemuck::cast_slice_mut(dst);
    let n = dst_bytes.len().min(src.len());
    dst_bytes[..n].copy_from_slice(&src[..n]);
}

impl EditorMap {
    /// `PerformAutosave`: saves to `maps/auto/<name>_<date>.map` and keeps at
    /// most `autosave_max` autosaves of the map. Returns the job that
    /// finishes the file.
    pub fn perform_autosave(
        &mut self,
        autosave_max: i32,
        error_handler: ErrorHandler<'_>,
    ) -> Option<DataFileWriterFinishJob> {
        let date = renet_client::util::str_timestamp();
        let autosave_path = format!("maps/auto/{}_{}.map", self.autosave_name, date);

        self.shared.last_save_time.set(self.env().global_time());
        if let Some(job) = self.save(&autosave_path, error_handler) {
            self.shared.modified_auto.set(false);
            // Clean up autosaves
            if autosave_max != 0 {
                renet_client::run::file_collection_cleanup(
                    &self.env().storage,
                    "maps/auto",
                    &self.autosave_name,
                    ".map",
                    autosave_max,
                );
            }
            Some(job)
        } else {
            error_handler(&format!(
                "Failed to automatically save map to file '{autosave_path}'."
            ));
            None
        }
    }
}

/// `VANILLA_IMAGES`.
const VANILLA_IMAGES: &[&str] = &[
    "bg_cloud1",
    "bg_cloud2",
    "bg_cloud3",
    "desert_doodads",
    "desert_main",
    "desert_mountains",
    "desert_mountains2",
    "desert_sun",
    "generic_deathtiles",
    "generic_unhookable",
    "grass_doodads",
    "grass_main",
    "jungle_background",
    "jungle_deathtiles",
    "jungle_doodads",
    "jungle_main",
    "jungle_midground",
    "jungle_unhookables",
    "moon",
    "mountains",
    "snow",
    "stars",
    "sun",
    "winter_doodads",
    "winter_main",
    "winter_mountains",
    "winter_mountains2",
    "winter_mountains3",
];

/// `CEditor::IsVanillaImage`.
pub fn is_vanilla_image(image: &str) -> bool {
    VANILLA_IMAGES.contains(&image)
}
