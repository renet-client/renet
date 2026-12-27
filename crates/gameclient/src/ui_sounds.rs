//! Extended menu and widget interface sound effects (`re_menu_ui_sounds`).

use renet_console::Config;
use renet_engine::storage::{Storage, TYPE_ALL};
use renet_extented::{ExtentedConfig, UI_SOUND_MAX_INDEX};
use renet_net::time::{time_freq, time_get};
use renet_sound::{STORAGE_TYPE_ALL, Sound};
use renet_ui::UiSoundKind;

const CHN_UI: i32 = 5;
const HOVER_COOLDOWN_MS: i64 = 40;
const ADJUST_COOLDOWN_MS: i64 = 55;

const CLIP_COUNT: usize = 9;

#[derive(Clone, Copy)]
struct SoundAsset {
    rel_path: &'static str,
    bytes: &'static [u8],
    volume: f32,
}

// Indexed by `clip_choice - 1` (0 in ExtentedConfig means "No sound").
const ASSETS: [SoundAsset; CLIP_COUNT] = [
    SoundAsset {
        rel_path: "audio/extented/ui/hover.opus",
        bytes: include_bytes!("../../../data/audio/extented/ui/hover.opus"),
        volume: 0.45,
    },
    SoundAsset {
        rel_path: "audio/extented/ui/activate.opus",
        bytes: include_bytes!("../../../data/audio/extented/ui/activate.opus"),
        volume: 0.70,
    },
    SoundAsset {
        rel_path: "audio/extented/ui/adjust.opus",
        bytes: include_bytes!("../../../data/audio/extented/ui/adjust.opus"),
        volume: 0.50,
    },
    SoundAsset {
        rel_path: "audio/extented/ui/open.opus",
        bytes: include_bytes!("../../../data/audio/extented/ui/open.opus"),
        volume: 0.65,
    },
    SoundAsset {
        rel_path: "audio/extented/ui/close.opus",
        bytes: include_bytes!("../../../data/audio/extented/ui/close.opus"),
        volume: 0.65,
    },
    SoundAsset {
        rel_path: "audio/extented/ui/enable.opus",
        bytes: include_bytes!("../../../data/audio/extented/ui/enable.opus"),
        volume: 0.65,
    },
    SoundAsset {
        rel_path: "audio/extented/ui/disable.opus",
        bytes: include_bytes!("../../../data/audio/extented/ui/disable.opus"),
        volume: 0.65,
    },
    SoundAsset {
        rel_path: "audio/extented/ui/focus.opus",
        bytes: include_bytes!("../../../data/audio/extented/ui/focus.opus"),
        volume: 0.55,
    },
    SoundAsset {
        rel_path: "audio/extented/ui/tab.opus",
        bytes: include_bytes!("../../../data/audio/extented/ui/tab.opus"),
        volume: 0.60,
    },
];

fn clip_choice_for_kind(ext: &ExtentedConfig, kind: UiSoundKind) -> i32 {
    match kind {
        UiSoundKind::Hover => ext.menu_ui_sound_hover,
        UiSoundKind::Activate => ext.menu_ui_sound_button,
        UiSoundKind::Checkbox => ext.menu_ui_sound_checkbox,
        UiSoundKind::Adjust => ext.menu_ui_sound_slider,
        UiSoundKind::Open => ext.menu_ui_sound_open,
        UiSoundKind::Close => ext.menu_ui_sound_close,
        UiSoundKind::Focus => ext.menu_ui_sound_focus,
        UiSoundKind::Tab => ext.menu_ui_sound_tab,
    }
}

fn asset_index_for_choice(choice: i32) -> Option<usize> {
    if !(1..=UI_SOUND_MAX_INDEX).contains(&choice) {
        return None;
    }
    Some((choice - 1) as usize)
}

/// Manages decoded sample handles and rate limits for extended UI SFX.
#[derive(Debug)]
pub struct UiSounds {
    samples: [i32; CLIP_COUNT],
    channel_ready: bool,
    last_hover_tick: i64,
    last_adjust_tick: i64,
}

impl Default for UiSounds {
    fn default() -> Self {
        Self::new()
    }
}

impl UiSounds {
    pub fn new() -> Self {
        Self {
            samples: [-1; CLIP_COUNT],
            channel_ready: false,
            last_hover_tick: 0,
            last_adjust_tick: 0,
        }
    }

    fn ensure_sample(&mut self, sound: &Sound, storage: &Storage, idx: usize) -> i32 {
        if self.samples[idx] != -1 {
            return self.samples[idx];
        }
        let asset = ASSETS[idx];
        let mut id = -1;
        if storage.file_exists(asset.rel_path, TYPE_ALL) {
            id = sound.load_opus(asset.rel_path, STORAGE_TYPE_ALL);
        }
        if id == -1 {
            id = sound.load_opus_from_mem(asset.bytes, false, asset.rel_path);
        }
        self.samples[idx] = id;
        id
    }

    fn play_asset_idx(
        &mut self,
        sound: &Sound,
        storage: &Storage,
        cfg: &Config,
        ext: &ExtentedConfig,
        idx: usize,
    ) {
        if ext.menu_ui_sounds == 0 || cfg.snd_enable == 0 || !sound.is_sound_enabled() {
            return;
        }
        if !self.channel_ready {
            sound.set_channel(CHN_UI, 1.0, 0.0);
            self.channel_ready = true;
        }
        let sample = self.ensure_sample(sound, storage, idx);
        if sample != -1 {
            sound.play(CHN_UI, sample, 0, ASSETS[idx].volume);
        }
    }

    /// Plays a batch of UI sound events using configured per-interaction sound mappings.
    pub fn play_events(
        &mut self,
        sound: &Sound,
        storage: &Storage,
        cfg: &Config,
        ext: &ExtentedConfig,
        events: &[UiSoundKind],
    ) {
        if events.is_empty() {
            return;
        }
        for &kind in events {
            self.play_one(sound, storage, cfg, ext, kind);
        }
    }

    /// Plays a single UI sound effect if enabled, mapped, and past cooldown.
    pub fn play_one(
        &mut self,
        sound: &Sound,
        storage: &Storage,
        cfg: &Config,
        ext: &ExtentedConfig,
        kind: UiSoundKind,
    ) {
        if ext.menu_ui_sounds == 0 || cfg.snd_enable == 0 || !sound.is_sound_enabled() {
            return;
        }
        let Some(idx) = asset_index_for_choice(clip_choice_for_kind(ext, kind)) else {
            return;
        };

        let now = time_get();
        let freq = time_freq();
        if kind == UiSoundKind::Hover {
            let cooldown = freq * HOVER_COOLDOWN_MS / 1000;
            if self.last_hover_tick != 0 && now - self.last_hover_tick < cooldown {
                return;
            }
            self.last_hover_tick = now;
        } else if kind == UiSoundKind::Adjust {
            let cooldown = freq * ADJUST_COOLDOWN_MS / 1000;
            if self.last_adjust_tick != 0 && now - self.last_adjust_tick < cooldown {
                return;
            }
            self.last_adjust_tick = now;
        }

        self.play_asset_idx(sound, storage, cfg, ext, idx);
    }

    /// Plays an immediate clip preview when picking a sound in the settings dropdown.
    pub fn play_preview(
        &mut self,
        sound: &Sound,
        storage: &Storage,
        cfg: &Config,
        ext: &ExtentedConfig,
        clip_choice: i32,
    ) {
        let Some(idx) = asset_index_for_choice(clip_choice) else {
            return;
        };
        self.play_asset_idx(sound, storage, cfg, ext, idx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use renet_extented::{
        UI_SOUND_ACTIVATE, UI_SOUND_ADJUST, UI_SOUND_CLOSE, UI_SOUND_DISABLE, UI_SOUND_ENABLE,
        UI_SOUND_FOCUS, UI_SOUND_HOVER, UI_SOUND_NONE, UI_SOUND_OPEN, UI_SOUND_TAB,
    };

    #[test]
    fn all_embedded_ui_sounds_have_opus_magic_headers() {
        for asset in ASSETS {
            assert!(
                asset.bytes.starts_with(b"OggS"),
                "expected Ogg Opus payload for {}",
                asset.rel_path
            );
        }
    }

    #[test]
    fn default_mapping_uses_activate_for_checkboxes_and_handles_no_sound() {
        let mut ext = ExtentedConfig::default();
        assert_eq!(
            clip_choice_for_kind(&ext, UiSoundKind::Hover),
            UI_SOUND_HOVER
        );
        assert_eq!(
            clip_choice_for_kind(&ext, UiSoundKind::Activate),
            UI_SOUND_ACTIVATE
        );
        assert_eq!(
            clip_choice_for_kind(&ext, UiSoundKind::Checkbox),
            UI_SOUND_ACTIVATE
        );
        assert_eq!(
            clip_choice_for_kind(&ext, UiSoundKind::Adjust),
            UI_SOUND_ADJUST
        );
        assert_eq!(
            clip_choice_for_kind(&ext, UiSoundKind::Open),
            UI_SOUND_OPEN
        );
        assert_eq!(
            clip_choice_for_kind(&ext, UiSoundKind::Close),
            UI_SOUND_CLOSE
        );
        assert_eq!(
            clip_choice_for_kind(&ext, UiSoundKind::Focus),
            UI_SOUND_FOCUS
        );
        assert_eq!(clip_choice_for_kind(&ext, UiSoundKind::Tab), UI_SOUND_TAB);

        assert_eq!(asset_index_for_choice(UI_SOUND_NONE), None);
        assert_eq!(asset_index_for_choice(UI_SOUND_ENABLE), Some(5));
        assert_eq!(asset_index_for_choice(UI_SOUND_DISABLE), Some(6));
        ext.menu_ui_sound_checkbox = UI_SOUND_NONE;
        assert_eq!(
            asset_index_for_choice(clip_choice_for_kind(&ext, UiSoundKind::Checkbox)),
            None
        );
    }
}
