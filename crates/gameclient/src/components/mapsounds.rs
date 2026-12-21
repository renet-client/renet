//! `CMapSounds` (`components/mapsounds.cpp`): the component glue around
//! renet-sound's [`MapSounds`].

use renet_client::{ClientState, Warning};
use renet_game::vmath::Vec2;
use renet_sound::components::{MapSounds, MapSoundsFrame};

use super::envelope_state::{MapEnvelopes, envelope_time};
use super::sounds::sounds_config;
use crate::component::{Component, Ctx};
use crate::localization::localize;

/// `CMapSounds`.
#[derive(Default)]
pub struct MapSoundsComponent {
    pub inner: MapSounds,
    /// The background map layers' envelope evaluator (`m_MapLayersBackground.EnvEvaluator()`).
    pub envelopes: Option<MapEnvelopes>,
}

impl MapSoundsComponent {
    /// `Play(Channel, SoundId)`.
    pub fn play(&mut self, ctx: &mut Ctx<'_>, channel: i32, sound_id: i32) {
        let cfg = sounds_config(ctx.config());
        let snd_game = ctx.config().snd_game != 0;
        let sounds = ctx.comps.sounds.take().expect("sounds busy");
        self.inner.play(
            &ctx.media.sound.borrow(),
            &sounds.inner,
            &cfg,
            snd_game,
            channel,
            sound_id,
        );
        ctx.comps.sounds = Some(sounds);
    }

    /// `PlayAt(Channel, SoundId, Position)`.
    pub fn play_at(&mut self, ctx: &mut Ctx<'_>, channel: i32, sound_id: i32, pos: Vec2) {
        let cfg = sounds_config(ctx.config());
        let snd_game = ctx.config().snd_game != 0;
        let sounds = ctx.comps.sounds.take().expect("sounds busy");
        self.inner.play_at(
            &ctx.media.sound.borrow(),
            &sounds.inner,
            &cfg,
            snd_game,
            channel,
            sound_id,
            [pos.x, pos.y],
        );
        ctx.comps.sounds = Some(sounds);
    }
}

impl Component for MapSoundsComponent {
    crate::component_any!();

    fn on_map_load(&mut self, ctx: &mut Ctx<'_>) {
        let Some(layers) = ctx.gs.layers.as_ref() else {
            return;
        };
        let Some(map) = ctx.client.map_mut().get_mut() else {
            return;
        };
        let show_warning = self
            .inner
            .on_map_load(&ctx.media.sound.borrow(), map, layers);
        self.envelopes = Some(MapEnvelopes {
            state: renet_render::envelope::EnvelopeState::new(map),
            next_time: 0,
        });
        if show_warning {
            ctx.client.add_warning(Warning::new(
                "",
                &localize(
                    "Some map sounds could not be loaded. Check the local console for details.",
                ),
            ));
        }
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let state = ctx.client.state();
        let d = ctx.dummy();
        let cfg = ctx.client.config();
        let frame = MapSoundsFrame {
            online_or_demo: state == ClientState::Online || state == ClientState::DemoPlayback,
            demo_paused: crate::gameclient::is_demo_playback_paused(ctx),
            game_ticks: ctx.gs.snap.game_info_obj.map(|g| {
                (
                    ctx.client.prev_game_tick(d),
                    ctx.client.game_tick(d),
                    g.round_start_tick,
                )
            }),
            game_tick_speed: ctx.client.game_tick_speed(),
            intra_game_tick: ctx.client.intra_game_tick(d),
            snd_enable: cfg.snd_enable != 0,
            snd_game: cfg.snd_game != 0,
            gfx_high_detail: cfg.gfx_high_detail != 0,
            camera_center: {
                let c = ctx.comps.camera().center;
                [c.x, c.y]
            },
        };
        let scfg = sounds_config(ctx.config());
        let time = envelope_time(ctx, true);
        let Some(env) = self.envelopes.as_mut() else {
            return;
        };
        env.next_time = time;
        let sounds = ctx.comps.sounds.take().expect("sounds busy");
        self.inner
            .on_render(&ctx.media.sound.borrow(), &sounds.inner, &scfg, &frame, env);
        ctx.comps.sounds = Some(sounds);
    }

    fn on_state_change(&mut self, ctx: &mut Ctx<'_>, new: ClientState, _old: ClientState) {
        self.inner
            .on_state_change(&ctx.media.sound.borrow(), new < ClientState::Online);
    }
}
