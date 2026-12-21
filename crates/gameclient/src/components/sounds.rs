//! `CSounds` (`components/sounds.cpp`): the component glue around
//! renet-sound's [`GameSounds`].

use renet_client::ClientState;
use renet_game::vmath::Vec2;
use renet_net::time::time_get;
use renet_protocol::game::NetMsgSvSoundGlobal;
use renet_protocol::system::{MSGFLAG_NOSEND, MSGFLAG_RECORD};
use renet_sound::components::{GameSounds, GameSoundsConfig};

use crate::component::{Component, Ctx};
use crate::localization::localize;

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
}

impl Component for Sounds {
    crate::component_any!();

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        let cfg = sounds_config(ctx.config());
        let threaded = ctx.config().cl_threadsoundloading != 0;
        let sound_rc = ctx.media.sound.clone();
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
            self.inner.on_init(&sound, &cfg, time_get(), |_| true);
        } else {
            let mut steps = Vec::new();
            {
                let sound = sound_rc.borrow();
                self.inner.on_init(&sound, &cfg, time_get(), |set_done| {
                    steps.push(set_done);
                    true
                });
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
