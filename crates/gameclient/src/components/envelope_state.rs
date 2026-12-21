//! `CEnvelopeState` (`components/envelope_state.cpp`): the envelope
//! evaluator of the map layers at the game client's current time. The
//! evaluation itself is renet-render's [`EnvelopeState`]; this module
//! computes `Update()`'s time from the game state.

use renet_client::ClientState;
use renet_render::envelope::EnvelopeState;
use renet_render::interfaces::EnvelopeEval as _;

use crate::component::Ctx;

/// `CEnvelopeState::Update()`: the cached time in nanoseconds.
pub fn envelope_time(ctx: &Ctx<'_>, online_only: bool) -> i64 {
    // offline rendering (like menu background) relies on local time
    if !online_only {
        return (renet_net::time::time_get() as i128 * 1_000_000_000
            / renet_net::time::time_freq() as i128) as i64;
    }
    let Some(gi) = ctx.gs.snap.game_info_obj else {
        return 0;
    };
    let d = ctx.dummy();
    let c = &*ctx.client;
    let (envelope_tick, tick_ratio): (i32, f64) = if c.state() == ClientState::DemoPlayback
        || ctx.config().cl_predict == 0
        || (ctx.gs.snap.spec_info.active
            && ctx.gs.snap.spec_info.spectator_id != renet_protocol::game::SPEC_FREEVIEW)
    {
        let env_tick = c.prev_game_tick(d) - gi.round_start_tick;
        let cur_tick = c.game_tick(d) - gi.round_start_tick;
        // mix<double>(0, CurTick - EnvelopeTick, IntraGameTick)
        (
            env_tick,
            (cur_tick - env_tick) as f64 * c.intra_game_tick(d) as f64,
        )
    } else {
        (
            c.pred_game_tick(d) - 1 - gi.round_start_tick,
            c.pred_intra_game_tick(d) as f64,
        )
    };
    let nanos_per_tick = 1_000_000_000i64 / c.game_tick_speed() as i64;
    (tick_ratio * nanos_per_tick as f64) as i64 + envelope_tick as i64 * nanos_per_tick
}

/// The evaluator `CMapSounds` uses, with `Update()` set from outside.
pub struct MapEnvelopes {
    pub state: EnvelopeState,
    pub next_time: i64,
}

impl renet_sound::components::EnvelopeEval for MapEnvelopes {
    fn update(&mut self) {
        self.state.cached_time = self.next_time;
    }

    fn eval(&mut self, time_offset_millis: i32, env: i32, result: &mut [f32; 4], channels: usize) {
        let mut c = renet_graphics::ColorRgba::new(result[0], result[1], result[2], result[3]);
        self.state
            .envelope_eval(time_offset_millis, env, &mut c, channels);
        *result = [c.r, c.g, c.b, c.a];
    }
}
