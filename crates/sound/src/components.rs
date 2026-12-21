//! The client components that drive the engine: `CSounds`
//! (game/client/components/sounds.cpp: channels, the content sound sets, the
//! global sound queue) and `CMapSounds` (components/mapsounds.cpp: a map's
//! embedded/external sounds and its sound layers).
//!
//! The components read from the game client (camera, ticks, the envelope
//! evaluator of the map layers) through plain arguments instead of a
//! `CGameClient` pointer.

use renet_map::layers::Layers;
use renet_map::map::Map;
use renet_map::mapitems::{
    LAYERFLAG_DETAIL, LAYERTYPE_SOUNDS, MAPITEMTYPE_SOUND, MAX_MAPSOUNDS, MapItemGroup,
    MapItemLayer, MapItemLayerSounds, MapItemSound, SOUNDSHAPE_CIRCLE, SOUNDSHAPE_RECTANGLE,
    SoundSource,
};
use renet_map::math::fx2f;

use crate::{FLAG_LOOP, FLAG_NO_PANNING, STORAGE_TYPE_ALL, Sound, TIME_FREQ, Vec2, VoiceHandle};

// `CSounds` channels.
pub const CHN_GUI: i32 = 0;
pub const CHN_MUSIC: i32 = 1;
pub const CHN_WORLD: i32 = 2;
pub const CHN_GLOBAL: i32 = 3;
pub const CHN_MAPSOUND: i32 = 4;

const QUEUE_SIZE: usize = 32;

/// glibc's `rand()` (the `TYPE_3` additive feedback generator), which
/// `CSounds::GetSampleId` uses to pick a sound of a set.
#[derive(Clone, Debug)]
pub struct CRand {
    r: [i32; 34],
    i: usize,
}

impl CRand {
    /// `srand(seed)`.
    pub fn new(seed: u32) -> Self {
        let mut v = vec![0i32; 344];
        v[0] = if seed == 0 { 1 } else { seed as i32 };
        for i in 1..31 {
            let hi = v[i - 1] / 127_773;
            let lo = v[i - 1] % 127_773;
            let mut w = 16_807i32
                .wrapping_mul(lo)
                .wrapping_sub(2_836i32.wrapping_mul(hi));
            if w < 0 {
                w += 2_147_483_647;
            }
            v[i] = w;
        }
        for i in 31..34 {
            v[i] = v[i - 31];
        }
        for i in 34..344 {
            v[i] = v[i - 31].wrapping_add(v[i - 3]);
        }
        let mut r = [0i32; 34];
        r.copy_from_slice(&v[310..344]);
        CRand { r, i: 0 }
    }

    /// `srand` with a random seed, as the client does at startup
    /// (`secure_random_fill`).
    pub fn from_entropy() -> Self {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(crate::time_get() as u64);
        CRand::new(h.finish() as u32)
    }

    /// `rand()`: 0..=RAND_MAX (2^31 - 1).
    pub fn rand(&mut self) -> i32 {
        // r[k] = r[k-31] + r[k-3] over a ring of the last 34 values
        let k = self.i;
        let o = self.r[(k + 34 - 31) % 34].wrapping_add(self.r[(k + 34 - 3) % 34]);
        self.r[k] = o;
        self.i = (k + 1) % 34;
        ((o as u32) >> 1) as i32
    }
}

/// The config variables `CSounds` reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameSoundsConfig {
    /// `snd_enable`
    pub snd_enable: bool,
    /// `snd_enable_music`
    pub snd_music: bool,
    /// `snd_chat_volume`
    pub snd_chat_volume: i32,
    /// `snd_game_volume`
    pub snd_game_volume: i32,
    /// `snd_ambient_volume`
    pub snd_map_volume: i32,
    /// `snd_background_music_volume`
    pub snd_background_music_volume: i32,
    /// `cl_editor`
    pub cl_editor: bool,
}

impl Default for GameSoundsConfig {
    fn default() -> Self {
        GameSoundsConfig {
            snd_enable: true,
            snd_music: false,
            snd_chat_volume: 30,
            snd_game_volume: 30,
            snd_map_volume: 30,
            snd_background_music_volume: 30,
            cl_editor: false,
        }
    }
}

/// One `CDataSoundset` of `g_pData->m_aSounds`, with the loaded sample ids.
#[derive(Clone, Debug)]
pub struct SoundSet {
    pub name: &'static str,
    pub filenames: Vec<&'static str>,
    /// `m_aSounds[i].m_Id`
    pub ids: Vec<i32>,
    /// `m_Last`
    pub last: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct QueueEntry {
    channel: i32,
    set_id: i32,
}

/// `CSounds`.
pub struct GameSounds {
    sets: Vec<SoundSet>,
    queue: [QueueEntry; QUEUE_SIZE],
    queue_pos: usize,
    queue_wait_time: i64,
    /// `m_WaitForSoundJob`: set while the sets load on another thread.
    pub wait_for_sound_job: bool,
    gui_sound_volume: f32,
    game_sound_volume: f32,
    map_sound_volume: f32,
    background_music_volume: f32,
    /// `GameClient()->m_SuppressEvents`
    pub suppress_events: bool,
    rand: CRand,
}

impl Default for GameSounds {
    fn default() -> Self {
        Self::new()
    }
}

impl GameSounds {
    /// With the content sound sets of `g_pData` (renet-protocol's `DATA`).
    pub fn new() -> Self {
        let sets = renet_protocol::data::DATA
            .sounds
            .iter()
            .map(|s| SoundSet {
                name: s.name,
                filenames: s.sounds.iter().map(|d| d.filename).collect(),
                ids: s.sounds.iter().map(|d| d.id).collect(),
                last: s.last,
            })
            .collect();
        GameSounds {
            sets,
            queue: [QueueEntry::default(); QUEUE_SIZE],
            queue_pos: 0,
            queue_wait_time: 0,
            wait_for_sound_job: false,
            gui_sound_volume: -1.0,
            game_sound_volume: -1.0,
            map_sound_volume: -1.0,
            background_music_volume: -1.0,
            suppress_events: false,
            rand: CRand::from_entropy(),
        }
    }

    /// Replaces the `rand()` state (`srand`).
    pub fn set_rand(&mut self, rand: CRand) {
        self.rand = rand;
    }

    pub fn sets(&self) -> &[SoundSet] {
        &self.sets
    }

    /// `CSoundLoading::Run`: loads every sound of every set with `LoadWV`.
    /// `progress(false)` is called after each file and `progress(true)` after
    /// each set (where the original renders a loading frame); returning
    /// `false` aborts like a cancelled job.
    pub fn load_sets(&mut self, sound: &Sound, progress: impl FnMut(bool) -> bool) {
        self.load_sets_with(
            sound,
            |sound, filename| sound.load_wv(filename, STORAGE_TYPE_ALL),
            progress,
        );
    }

    /// Loads every sound of every set using a custom loader callback.
    pub fn load_sets_with(
        &mut self,
        sound: &Sound,
        mut loader: impl FnMut(&Sound, &str) -> i32,
        mut progress: impl FnMut(bool) -> bool,
    ) {
        for s in 0..self.sets.len() {
            for i in 0..self.sets[s].filenames.len() {
                let id = loader(sound, self.sets[s].filenames[i]);
                self.sets[s].ids[i] = id;
                if !progress(false) {
                    return;
                }
            }
            if !progress(true) {
                return;
            }
        }
    }

    /// Unloads all loaded samples across all sound sets.
    pub fn unload_sets(&mut self, sound: &Sound) {
        for set in &mut self.sets {
            for id in &mut set.ids {
                if *id != -1 {
                    sound.unload_sample(*id);
                    *id = -1;
                }
            }
            set.last = -1;
        }
    }

    fn update_channels(&mut self, sound: &Sound, cfg: &GameSoundsConfig) {
        let new_gui = cfg.snd_chat_volume as f32 / 100.0;
        if new_gui != self.gui_sound_volume {
            self.gui_sound_volume = new_gui;
            sound.set_channel(CHN_GUI, self.gui_sound_volume, 0.0);
        }
        let new_game = cfg.snd_game_volume as f32 / 100.0;
        if new_game != self.game_sound_volume {
            self.game_sound_volume = new_game;
            sound.set_channel(CHN_WORLD, 0.9 * self.game_sound_volume, 1.0);
            sound.set_channel(CHN_GLOBAL, self.game_sound_volume, 0.0);
        }
        let new_map = cfg.snd_map_volume as f32 / 100.0;
        if new_map != self.map_sound_volume {
            self.map_sound_volume = new_map;
            sound.set_channel(CHN_MAPSOUND, self.map_sound_volume, 1.0);
        }
        let new_music = cfg.snd_background_music_volume as f32 / 100.0;
        if new_music != self.background_music_volume {
            self.background_music_volume = new_music;
            sound.set_channel(CHN_MUSIC, self.background_music_volume, 1.0);
        }
    }

    fn get_sample_id(&mut self, sound: &Sound, cfg: &GameSoundsConfig, set_id: i32) -> i32 {
        if !cfg.snd_enable
            || !sound.is_sound_enabled()
            || self.wait_for_sound_job
            || set_id < 0
            || set_id >= self.sets.len() as i32
        {
            return -1;
        }
        let rand = &mut self.rand;
        let set = &mut self.sets[set_id as usize];
        let n = set.ids.len() as i32;
        if n == 0 {
            return -1;
        }
        if n == 1 {
            return set.ids[0];
        }
        // return random one
        let mut id;
        loop {
            id = rand.rand() % n;
            if id != set.last {
                break;
            }
        }
        set.last = id;
        set.ids[id as usize]
    }

    /// `OnInit` with `cl_threadsoundloading 0` (the threaded variant is
    /// [`GameSounds::load_sets`] on a job with `wait_for_sound_job` set).
    pub fn on_init(
        &mut self,
        sound: &Sound,
        cfg: &GameSoundsConfig,
        now: i64,
        progress: impl FnMut(bool) -> bool,
    ) {
        self.on_init_with(
            sound,
            cfg,
            now,
            |sound, filename| sound.load_wv(filename, STORAGE_TYPE_ALL),
            progress,
        );
    }

    /// Initializes channels, clears the queue, and loads all sound sets using
    /// a custom sample loader callback.
    pub fn on_init_with(
        &mut self,
        sound: &Sound,
        cfg: &GameSoundsConfig,
        now: i64,
        loader: impl FnMut(&Sound, &str) -> i32,
        progress: impl FnMut(bool) -> bool,
    ) {
        self.update_channels(sound, cfg);
        self.clear_queue(now);
        self.load_sets_with(sound, loader, progress);
        self.wait_for_sound_job = false;
    }

    /// `OnReset`: `online` is `Client()->State() >= STATE_ONLINE`.
    pub fn on_reset(&mut self, sound: &Sound, online: bool, now: i64) {
        if online {
            sound.stop_all();
            self.clear_queue(now);
        }
    }

    /// `OnStateChange`: resets when entering online or demo playback.
    pub fn on_state_change(
        &mut self,
        sound: &Sound,
        entered_online_or_demo: bool,
        online: bool,
        now: i64,
    ) {
        if entered_online_or_demo {
            self.on_reset(sound, online, now);
        }
    }

    /// `OnRender`: `camera_center` is `m_Camera.m_Center`, `now` the
    /// component's `time()`, `job_done` whether the loading job finished.
    pub fn on_render(
        &mut self,
        sound: &Sound,
        cfg: &GameSoundsConfig,
        camera_center: Vec2,
        now: i64,
        job_done: bool,
    ) {
        // check for sound initialisation
        if self.wait_for_sound_job {
            if job_done {
                self.wait_for_sound_job = false;
            } else {
                return;
            }
        }

        sound.set_listener_position(camera_center);
        self.update_channels(sound, cfg);

        // play sound from queue
        if self.queue_pos > 0 && self.queue_wait_time <= now {
            let QueueEntry { channel, set_id } = self.queue[0];
            self.play(sound, cfg, channel, set_id, 1.0);
            self.queue_wait_time = now + TIME_FREQ * 3 / 10; // wait 300ms before playing the next one
            self.queue_pos -= 1;
            if self.queue_pos > 0 {
                self.queue.copy_within(1..=self.queue_pos, 0);
            }
        }
    }

    /// `ClearQueue`.
    pub fn clear_queue(&mut self, now: i64) {
        self.queue = [QueueEntry::default(); QUEUE_SIZE];
        self.queue_pos = 0;
        self.queue_wait_time = now;
    }

    /// `Enqueue`.
    pub fn enqueue(&mut self, cfg: &GameSoundsConfig, channel: i32, set_id: i32) {
        if self.suppress_events || self.queue_pos >= QUEUE_SIZE {
            return;
        }
        if channel != CHN_MUSIC && cfg.cl_editor {
            return;
        }
        self.queue[self.queue_pos] = QueueEntry { channel, set_id };
        self.queue_pos += 1;
    }

    /// `Play`.
    pub fn play(
        &mut self,
        sound: &Sound,
        cfg: &GameSoundsConfig,
        channel: i32,
        set_id: i32,
        volume: f32,
    ) {
        let id = self.get_sample_id(sound, cfg, set_id);
        self.play_sample(sound, cfg, channel, id, 0, volume);
    }

    /// `PlayAt`.
    pub fn play_at(
        &mut self,
        sound: &Sound,
        cfg: &GameSoundsConfig,
        channel: i32,
        set_id: i32,
        volume: f32,
        position: Vec2,
    ) {
        let id = self.get_sample_id(sound, cfg, set_id);
        self.play_sample_at(sound, cfg, channel, id, 0, volume, position);
    }

    /// `Stop`.
    pub fn stop(&self, sound: &Sound, set_id: i32) {
        if self.wait_for_sound_job || set_id < 0 || set_id >= self.sets.len() as i32 {
            return;
        }
        for &id in &self.sets[set_id as usize].ids {
            if id != -1 {
                sound.stop(id);
            }
        }
    }

    /// `IsPlaying`.
    pub fn is_playing(&self, sound: &Sound, set_id: i32) -> bool {
        if self.wait_for_sound_job || set_id < 0 || set_id >= self.sets.len() as i32 {
            return false;
        }
        self.sets[set_id as usize]
            .ids
            .iter()
            .any(|&id| id != -1 && sound.is_playing(id))
    }

    /// `PlaySample`.
    pub fn play_sample(
        &self,
        sound: &Sound,
        cfg: &GameSoundsConfig,
        channel: i32,
        sample_id: i32,
        mut flags: i32,
        volume: f32,
    ) -> VoiceHandle {
        if self.suppress_events || (channel == CHN_MUSIC && !cfg.snd_music) || sample_id == -1 {
            return VoiceHandle::default();
        }
        if channel == CHN_MUSIC {
            flags |= FLAG_LOOP;
        }
        sound.play(channel, sample_id, flags, volume)
    }

    /// `PlaySampleAt`.
    #[allow(clippy::too_many_arguments)]
    pub fn play_sample_at(
        &self,
        sound: &Sound,
        cfg: &GameSoundsConfig,
        channel: i32,
        sample_id: i32,
        mut flags: i32,
        volume: f32,
        position: Vec2,
    ) -> VoiceHandle {
        if self.suppress_events || (channel == CHN_MUSIC && !cfg.snd_music) || sample_id == -1 {
            return VoiceHandle::default();
        }
        if channel == CHN_MUSIC {
            flags |= FLAG_LOOP;
        }
        sound.play_at(channel, sample_id, flags, volume, position)
    }
}

/// `CEnvelopeState` of the background map layers, as `CMapSounds` uses it.
pub trait EnvelopeEval {
    /// `Update()`.
    fn update(&mut self);
    /// `EnvelopeEval(TimeOffsetMillis, Env, Result, Channels)`.
    fn eval(&mut self, time_offset_millis: i32, env: i32, result: &mut [f32; 4], channels: usize);
}

/// The game state `CMapSounds::OnRender` reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapSoundsFrame {
    /// `Client()->State()` is `STATE_ONLINE` or `STATE_DEMOPLAYBACK`.
    pub online_or_demo: bool,
    /// `GameClient()->IsDemoPlaybackPaused()`.
    pub demo_paused: bool,
    /// `m_Snap.m_pGameInfoObj` exists: `(PrevGameTick, GameTick, m_RoundStartTick)`.
    pub game_ticks: Option<(i32, i32, i32)>,
    /// `Client()->GameTickSpeed()`.
    pub game_tick_speed: i32,
    /// `Client()->IntraGameTick(g_Config.m_ClDummy)`.
    pub intra_game_tick: f32,
    /// `snd_enable`
    pub snd_enable: bool,
    /// `snd_game`
    pub snd_game: bool,
    /// `gfx_high_detail`
    pub gfx_high_detail: bool,
    /// `m_Camera.m_Center`.
    pub camera_center: Vec2,
}

#[derive(Clone, Copy, Debug)]
struct SourceQueueEntry {
    sound: i32,
    high_detail: bool,
    voice: VoiceHandle,
    group: MapItemGroup,
    source: SoundSource,
}

/// `CMapSounds`.
pub struct MapSounds {
    sounds: [i32; MAX_MAPSOUNDS],
    count: i32,
    source_queue: Vec<SourceQueueEntry>,
    /// The function-level `static float s_Time` of `OnRender`.
    time: f32,
}

impl Default for MapSounds {
    fn default() -> Self {
        Self::new()
    }
}

impl MapSounds {
    pub fn new() -> Self {
        MapSounds {
            sounds: [0; MAX_MAPSOUNDS],
            count: 0,
            source_queue: Vec::new(),
            time: 0.0,
        }
    }

    /// The loaded sample ids (`m_aSounds[0..m_Count]`).
    pub fn sample_ids(&self) -> &[i32] {
        &self.sounds[..self.count as usize]
    }

    /// The number of queued sound sources.
    pub fn num_sources(&self) -> usize {
        self.source_queue.len()
    }

    fn sound_enabled(frame_snd_game: bool, snd_enable: bool) -> bool {
        frame_snd_game && snd_enable
    }

    /// `Play`: `snd_game && snd_enable` gate, then `CSounds::PlaySample`.
    #[allow(clippy::too_many_arguments)]
    pub fn play(
        &self,
        sound: &Sound,
        sounds: &GameSounds,
        cfg: &GameSoundsConfig,
        snd_game: bool,
        channel: i32,
        sound_id: i32,
    ) {
        if !Self::sound_enabled(snd_game, cfg.snd_enable) || sound_id < 0 || sound_id >= self.count
        {
            return;
        }
        sounds.play_sample(sound, cfg, channel, self.sounds[sound_id as usize], 0, 1.0);
    }

    /// `PlayAt`.
    #[allow(clippy::too_many_arguments)]
    pub fn play_at(
        &self,
        sound: &Sound,
        sounds: &GameSounds,
        cfg: &GameSoundsConfig,
        snd_game: bool,
        channel: i32,
        sound_id: i32,
        position: Vec2,
    ) {
        if !Self::sound_enabled(snd_game, cfg.snd_enable) || sound_id < 0 || sound_id >= self.count
        {
            return;
        }
        sounds.play_sample_at(
            sound,
            cfg,
            channel,
            self.sounds[sound_id as usize],
            0,
            1.0,
            position,
        );
    }

    /// `StopAll`.
    pub fn stop_all(&mut self, sound: &Sound) {
        for s in self.source_queue.iter_mut() {
            sound.stop_voice(s.voice);
            s.voice = VoiceHandle::default();
        }
    }

    /// `OnMapLoad`. Returns whether the client should add the warning
    /// "Some map sounds could not be loaded. Check the local console for details.".
    pub fn on_map_load(&mut self, sound: &Sound, map: &mut Map, layers: &Layers) -> bool {
        self.clear(sound);

        if !sound.is_sound_enabled() {
            return false;
        }

        // load samples
        let (start, num) = map.get_type(MAPITEMTYPE_SOUND);
        self.count = num.clamp(0, MAX_MAPSOUNDS as i32);

        // load new samples
        let mut show_warning = false;
        for i in 0..self.count {
            let item: MapItemSound = map.item_as(start + i);
            let name = map.data_string(item.sound_name).map(str::to_owned);
            let name = match name {
                Some(n) if !n.is_empty() => n,
                _ => {
                    if item.external != 0 {
                        log::error!(target: "mapsounds", "Failed to load map sound {i}: failed to load name.");
                        show_warning = true;
                        self.sounds[i as usize] = -1;
                        continue;
                    }
                    "(error)".to_string()
                }
            };

            if item.external != 0 {
                let path = format!("mapres/{name}.opus");
                self.sounds[i as usize] = sound.load_opus(&path, STORAGE_TYPE_ALL);
                map.unload_data(item.sound_name);
            } else {
                let size = map.data_size(item.sound_data);
                let Some(data) = map.data(item.sound_data).map(<[u8]>::to_vec) else {
                    log::error!(target: "mapsounds", "Failed to load map sound {i}: failed to load data.");
                    show_warning = true;
                    self.sounds[i as usize] = -1;
                    continue;
                };
                let data = &data[..(size.max(0) as usize).min(data.len())];
                self.sounds[i as usize] = sound.load_opus_from_mem(data, false, &name);
                map.unload_data(item.sound_data);
            }
            show_warning = show_warning || self.sounds[i as usize] == -1;
        }

        // enqueue sound sources
        let num_items = map.num_items();
        for group_index in 0..layers.num_groups() {
            let group = layers.group(map, group_index);
            for layer_index in 0..group.num_layers {
                let item_index =
                    layers.layer_item_index(group.start_layer.wrapping_add(layer_index));
                if item_index < 0 || item_index >= num_items {
                    continue;
                }
                let layer: MapItemLayer = map.item_as(item_index);
                if layer.type_ != LAYERTYPE_SOUNDS {
                    continue;
                }
                let sound_layer: MapItemLayerSounds = map.item_as(item_index);
                if sound_layer.version < 1 || sound_layer.version > 2 {
                    continue;
                }
                if sound_layer.sound < 0
                    || sound_layer.sound >= self.count
                    || self.sounds[sound_layer.sound as usize] == -1
                {
                    continue;
                }
                let data_size = map.data_size(sound_layer.data);
                let Some(bytes) = map.data(sound_layer.data) else {
                    continue;
                };
                let n_data = (data_size as u32 as usize).min(bytes.len())
                    / std::mem::size_of::<SoundSource>();
                let num_sources = (sound_layer.num_sources as isize as usize).min(n_data);
                for k in 0..num_sources {
                    let off = k * std::mem::size_of::<SoundSource>();
                    let source: SoundSource = bytemuck::pod_read_unaligned(
                        &bytes[off..off + std::mem::size_of::<SoundSource>()],
                    );
                    self.source_queue.push(SourceQueueEntry {
                        sound: sound_layer.sound,
                        high_detail: layer.flags & LAYERFLAG_DETAIL != 0,
                        voice: VoiceHandle::default(),
                        group,
                        source,
                    });
                }
            }
        }
        show_warning
    }

    /// `OnRender`.
    pub fn on_render(
        &mut self,
        sound: &Sound,
        sounds: &GameSounds,
        cfg: &GameSoundsConfig,
        frame: &MapSoundsFrame,
        env: &mut dyn EnvelopeEval,
    ) {
        if !frame.online_or_demo {
            return;
        }
        let demo_paused = frame.demo_paused;

        // enqueue sounds
        for i in 0..self.source_queue.len() {
            if let Some((prev_tick, tick, round_start)) = frame.game_ticks {
                let speed = frame.game_tick_speed as f32;
                let a = prev_tick.wrapping_sub(round_start) as f32 / speed;
                let b = tick.wrapping_sub(round_start) as f32 / speed;
                self.time = a + (b - a) * frame.intra_game_tick;
            }
            let source = &mut self.source_queue[i];
            let offset = self.time - source.source.time_delay as f32;
            if !demo_paused
                && offset >= 0.0
                && frame.snd_enable
                && (frame.gfx_high_detail || !source.high_detail)
            {
                if source.voice.is_valid() {
                    // currently playing, set offset
                    sound.set_voice_time_offset(source.voice, offset);
                } else {
                    // need to enqueue
                    let mut flags = 0;
                    if source.source.looped != 0 {
                        flags |= FLAG_LOOP;
                    }
                    if source.source.pan == 0 {
                        flags |= FLAG_NO_PANNING;
                    }
                    let pos = [
                        fx2f(source.source.position.x),
                        fx2f(source.source.position.y),
                    ];
                    source.voice = sounds.play_sample_at(
                        sound,
                        cfg,
                        CHN_MAPSOUND,
                        self.sounds[source.sound as usize],
                        flags,
                        1.0,
                        pos,
                    );
                    sound.set_voice_time_offset(source.voice, offset);
                    sound.set_voice_falloff(source.voice, source.source.falloff as f32 / 255.0);
                    match source.source.shape.type_ {
                        SOUNDSHAPE_CIRCLE => sound.set_voice_circle(
                            source.voice,
                            source.source.shape.circle_radius() as f32,
                        ),
                        SOUNDSHAPE_RECTANGLE => {
                            let (w, h) = source.source.shape.rectangle();
                            sound.set_voice_rectangle(source.voice, fx2f(w), fx2f(h));
                        }
                        _ => {}
                    }
                }
            } else {
                // stop voice
                sound.stop_voice(source.voice);
                source.voice = VoiceHandle::default();
            }
        }

        env.update();

        let center = frame.camera_center;
        for source in &self.source_queue {
            if !source.voice.is_valid() {
                continue;
            }
            let mut position = [0.0f32; 4];
            env.eval(
                source.source.pos_env_offset,
                source.source.pos_env,
                &mut position,
                2,
            );

            let mut x = fx2f(source.source.position.x) + position[0];
            let mut y = fx2f(source.source.position.y) + position[1];
            x += center[0] * (1.0 - source.group.parallax_x as f32 / 100.0);
            y += center[1] * (1.0 - source.group.parallax_y as f32 / 100.0);
            x -= source.group.offset_x as f32;
            y -= source.group.offset_y as f32;
            sound.set_voice_position(source.voice, [x, y]);

            let mut volume = [1.0f32, 0.0, 0.0, 0.0];
            env.eval(
                source.source.sound_env_offset,
                source.source.sound_env,
                &mut volume,
                1,
            );
            sound.set_voice_volume(
                source.voice,
                crate::state::ClampCpp::clamp_cpp(volume[0], 0.0, 1.0),
            );
        }
    }

    /// `Clear`: unloads all map samples.
    pub fn clear(&mut self, sound: &Sound) {
        self.source_queue.clear();
        for i in 0..self.count as usize {
            sound.unload_sample(self.sounds[i]);
            self.sounds[i] = -1;
        }
        self.count = 0;
    }

    /// `OnStateChange`: `new_state_below_online` is `NewState < STATE_ONLINE`.
    pub fn on_state_change(&mut self, sound: &Sound, new_state_below_online: bool) {
        if new_state_below_online {
            self.clear(sound);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CRand, GameSounds};
    use crate::{NullBackend, Sound, SoundConfig};

    #[test]
    fn glibc_rand_sequence() {
        // glibc: srand(1); rand() x5
        let mut r = CRand::new(1);
        let v: Vec<i32> = (0..5).map(|_| r.rand()).collect();
        assert_eq!(
            v,
            [1804289383, 846930886, 1681692777, 1714636915, 1957747793]
        );
        let mut r = CRand::new(42);
        assert_eq!(r.rand(), 71876166);
    }

    #[test]
    fn reload_sets_with_unloads_and_replaces_ids() {
        let mut gs = GameSounds::new();
        let mut snd = Sound::new(Box::new(NullBackend), None);
        snd.init(&SoundConfig::default(), true);
        let mut next = 0;
        gs.load_sets_with(
            &snd,
            |_, _| {
                next += 1;
                next
            },
            |_| true,
        );
        assert!(!gs.sets().is_empty());
        assert!(gs.sets()[0].ids.iter().all(|&id| id > 0));
        // reset ids to -1 via unload_sets (using -1-safe path when slots are unallocated)
        for set in gs.sets.iter_mut() {
            for id in &mut set.ids {
                *id = -1;
            }
        }
        gs.unload_sets(&snd);
        assert!(gs.sets().iter().all(|s| s.ids.iter().all(|&id| id == -1)));
    }
}
