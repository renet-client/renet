//! `CSounds` (`components/sounds.cpp`): the component glue around
//! renet-sound's [`GameSounds`].

use renet_client::ClientState;
use renet_engine::storage::{Storage, TYPE_ALL};
use renet_game::vmath::Vec2;
use renet_net::time::time_get;
use renet_protocol::game::NetMsgSvSoundGlobal;
use renet_protocol::system::{MSGFLAG_NOSEND, MSGFLAG_RECORD};
use renet_sound::STORAGE_TYPE_ALL;
use renet_sound::Sound;
use renet_sound::components::{GameSounds, GameSoundsConfig};

use crate::component::{Component, Ctx};
use crate::localization::localize;

/// Returns candidate `(path, is_opus)` pairs for a sound file in `pack`,
/// falling back to `default_filename`.
pub(crate) fn resolve_sound_candidates(pack: &str, default_filename: &str) -> Vec<(String, bool)> {
    if pack.is_empty() || pack.eq_ignore_ascii_case("default") {
        return vec![(default_filename.to_owned(), false)];
    }
    let rel = default_filename
        .strip_prefix("audio/")
        .unwrap_or(default_filename);
    let mut out = Vec::with_capacity(3);
    out.push((format!("assets/audio/{pack}/{rel}"), false));
    if let Some(stem) = rel.strip_suffix(".wv") {
        out.push((format!("assets/audio/{pack}/{stem}.opus"), true));
    }
    out.push((default_filename.to_owned(), false));
    out
}

fn load_pack_sound(sound: &Sound, storage: &Storage, pack: &str, default_filename: &str) -> i32 {
    if !sound.is_sound_enabled() {
        return -1;
    }
    for (path, is_opus) in resolve_sound_candidates(pack, default_filename) {
        if path != default_filename && !storage.file_exists(&path, TYPE_ALL) {
            continue;
        }
        let id = if is_opus {
            sound.load_opus(&path, STORAGE_TYPE_ALL)
        } else {
            sound.load_wv(&path, STORAGE_TYPE_ALL)
        };
        if id != -1 {
            return id;
        }
    }
    -1
}

/// `CSounds`.
#[derive(Default)]
pub struct Sounds {
    pub inner: GameSounds,
}

/// The config the sound component reads.
pub fn sounds_config(cfg: &renet_console::Config) -> GameSoundsConfig {
    GameSoundsConfig {
        snd_enable: cfg.snd_enable != 0,
        snd_music: cfg.snd_enable_music != 0,
        snd_chat_volume: cfg.snd_chat_volume,
        snd_game_volume: cfg.snd_game_volume,
        snd_map_volume: cfg.snd_ambient_volume,
        snd_background_music_volume: cfg.snd_background_music_volume,
        cl_editor: cfg.cl_editor != 0,
    }
}

fn v(p: Vec2) -> [f32; 2] {
    [p.x, p.y]
}

impl Sounds {
    /// `Enqueue(Channel, SetId)`.
    pub fn enqueue(&mut self, ctx: &mut Ctx<'_>, channel: i32, set_id: i32) {
        self.inner.suppress_events = ctx.gs.suppress_events;
        let cfg = sounds_config(ctx.config());
        self.inner.enqueue(&cfg, channel, set_id);
    }

    /// `Play(Channel, SetId, Volume)`.
    pub fn play(&mut self, ctx: &mut Ctx<'_>, channel: i32, set_id: i32, volume: f32) {
        self.inner.suppress_events = ctx.gs.suppress_events;
        let cfg = sounds_config(ctx.config());
        let sound = ctx.media.sound.borrow();
        self.inner.play(&sound, &cfg, channel, set_id, volume);
    }

    /// `PlayAt(Channel, SetId, Volume, Position)`.
    pub fn play_at(
        &mut self,
        ctx: &mut Ctx<'_>,
        channel: i32,
        set_id: i32,
        volume: f32,
        pos: Vec2,
    ) {
        self.inner.suppress_events = ctx.gs.suppress_events;
        let cfg = sounds_config(ctx.config());
        let sound = ctx.media.sound.borrow();
        self.inner
            .play_at(&sound, &cfg, channel, set_id, volume, v(pos));
    }

    /// `PlayAndRecord(Channel, SetId, Volume, Position)`: records a
    /// `Sv_SoundGlobal` in the demo, then plays the sound.
    pub fn play_and_record(
        &mut self,
        ctx: &mut Ctx<'_>,
        channel: i32,
        set_id: i32,
        volume: f32,
        pos: Vec2,
    ) {
        // TODO upstream: volume and position are not recorded
        let msg = NetMsgSvSoundGlobal { sound_id: set_id };
        ctx.client
            .send_pack_msg_active(&msg, MSGFLAG_NOSEND | MSGFLAG_RECORD, false);
        self.play_at(ctx, channel, set_id, volume, pos);
    }

    /// `Stop(SetId)`.
    pub fn stop(&self, ctx: &Ctx<'_>, set_id: i32) {
        self.inner.stop(&ctx.media.sound.borrow(), set_id);
    }

    /// `IsPlaying(SetId)`.
    pub fn is_playing(&self, ctx: &Ctx<'_>, set_id: i32) -> bool {
        self.inner.is_playing(&ctx.media.sound.borrow(), set_id)
    }

    /// Unloads all game sound samples and reloads them from the active audio
    /// asset pack (`assets/audio/<name>/`, falling back per-file to default).
    pub fn reload(&mut self, ctx: &mut Ctx<'_>) {
        let sound = ctx.media.sound.borrow();
        let storage = ctx.client.storage.clone();
        let pack = ctx.gs.asset_audio.clone();
        self.inner.unload_sets(&sound);
        self.inner.clear_queue(time_get());
        self.inner.load_sets_with(
            &sound,
            |s, filename| load_pack_sound(s, &storage, &pack, filename),
            |_| true,
        );
    }
}

impl Component for Sounds {
    crate::component_any!();

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        let cfg = sounds_config(ctx.config());
        let threaded = ctx.config().cl_threadsoundloading != 0;
        let sound_rc = ctx.media.sound.clone();
        let storage = ctx.client.storage.clone();
        let pack = ctx.gs.asset_audio.clone();
        let caption = localize("Loading DDNet Client");
        let content = localize("Loading sound files");
        // The threaded variant (`cl_threadsoundloading 1`) loads on a job in
        // the original; here the sets load right away (the sound device is
        // not shared with other threads) and only the one loading frame of
        // the threaded path is drawn.
        if threaded {
            crate::with_slot!(ctx, menus, |m, cx| m
                .render_loading(cx, &caption, &content, 0));
            let sound = sound_rc.borrow();
            self.inner.on_init_with(
                &sound,
                &cfg,
                time_get(),
                |s, filename| load_pack_sound(s, &storage, &pack, filename),
                |_| true,
            );
        } else {
            let mut steps = Vec::new();
            {
                let sound = sound_rc.borrow();
                self.inner.on_init_with(
                    &sound,
                    &cfg,
                    time_get(),
                    |s, filename| load_pack_sound(s, &storage, &pack, filename),
                    |set_done| {
                        steps.push(set_done);
                        true
                    },
                );
            }
            for set_done in steps {
                crate::with_slot!(ctx, menus, |m, cx| m.render_loading(
                    cx,
                    &caption,
                    &content,
                    set_done as i32
                ));
            }
        }
    }

    fn on_reset(&mut self, ctx: &mut Ctx<'_>) {
        let online = ctx.client.state() >= ClientState::Online;
        self.inner
            .on_reset(&ctx.media.sound.borrow(), online, time_get());
    }

    fn on_state_change(&mut self, ctx: &mut Ctx<'_>, new: ClientState, _old: ClientState) {
        if new == ClientState::Online || new == ClientState::DemoPlayback {
            self.on_reset(ctx);
        }
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let cfg = sounds_config(ctx.config());
        let center = ctx.comps.camera().center;
        self.inner.suppress_events = ctx.gs.suppress_events;
        self.inner
            .on_render(&ctx.media.sound.borrow(), &cfg, v(center), time_get(), true);
    }
}

#[cfg(test)]
mod tests {
    use super::resolve_sound_candidates;

    #[test]
    fn custom_audio_candidates_fallback_to_default() {
        assert_eq!(
            resolve_sound_candidates("default", "audio/wp_gun_fire-01.wv"),
            vec![("audio/wp_gun_fire-01.wv".to_owned(), false)]
        );
        assert_eq!(
            resolve_sound_candidates("Default", "audio/wp_gun_fire-01.wv"),
            vec![("audio/wp_gun_fire-01.wv".to_owned(), false)]
        );
        assert_eq!(
            resolve_sound_candidates("mypack", "audio/wp_gun_fire-01.wv"),
            vec![
                ("assets/audio/mypack/wp_gun_fire-01.wv".to_owned(), false),
                ("assets/audio/mypack/wp_gun_fire-01.opus".to_owned(), true),
                ("audio/wp_gun_fire-01.wv".to_owned(), false),
            ]
        );
    }
}
