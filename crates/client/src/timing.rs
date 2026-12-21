//! The tick arithmetic of `client.cpp` as pure functions (prediction time
//! and tick, smooth tick, intra ticks), so they can be compared with the
//! C++ on their own.

use renet_net::time::time_freq;
use renet_protocol::system::SERVER_TICK_SPEED;

const TICK_SPEED: i64 = SERVER_TICK_SPEED as i64;

/// `GetPredictionTime()`: `(PredictedTime - GameTime) * 1000 / (float)time_freq()`.
pub fn prediction_time(predicted_time: i64, game_time: i64) -> i32 {
    (predicted_time.wrapping_sub(game_time).wrapping_mul(1000) as f32 / time_freq() as f32) as i32
}

/// `GetPredictionTick()`.
pub fn prediction_tick(
    prediction_time_ms: i32,
    antiping_limit: i32,
    antiping_percent: i32,
    pred_game_tick: i32,
    game_tick: i32,
) -> i32 {
    let mut prediction_tick =
        (prediction_time_ms.wrapping_mul(SERVER_TICK_SPEED) as f32 / 1000.0) as i32;
    let mut prediction_min =
        (antiping_limit.wrapping_mul(SERVER_TICK_SPEED) as f32 / 1000.0) as i32;
    if antiping_limit == 0 {
        let percentage = 1.0 - antiping_percent as f32 / 100.0;
        prediction_min = (prediction_tick as f32 * percentage).floor() as i32;
    }
    if prediction_min > prediction_tick - 1 {
        prediction_min = prediction_tick - 1;
    }
    if prediction_min <= 0 {
        return pred_game_tick;
    }
    prediction_tick = pred_game_tick - prediction_min;
    if prediction_tick < game_tick + 1 {
        prediction_tick = game_tick + 1;
    }
    prediction_tick
}

/// `GetSmoothTick(...)`: `(SmoothTick, SmoothIntraTick)`.
pub fn smooth_tick(game_time: i64, pred_time: i64, mix_amount: f32) -> (i32, f32) {
    let mixed =
        game_time.wrapping_add((mix_amount * pred_time.wrapping_sub(game_time) as f32) as i64);
    // std::clamp(v, lo, hi) with lo > hi is UB; GameTime <= PredTime in practice.
    let smooth_time = if mixed < game_time {
        game_time
    } else if pred_time < mixed {
        pred_time
    } else {
        mixed
    };
    let tick = (smooth_time * TICK_SPEED / time_freq()) as i32 + 1;
    let intra = (smooth_time - (tick as i64 - 1) * time_freq() / TICK_SPEED) as f32
        / (time_freq() / TICK_SPEED) as f32;
    (tick, intra)
}

/// The intra tick values `Update()` computes for the active connection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntraTicks {
    pub game_intra_tick: f32,
    pub game_tick_time: f32,
    pub game_intra_tick_since_prev: f32,
    pub pred_intra_tick: f32,
    /// `NewPredTick`.
    pub new_pred_tick: i32,
}

/// The snapshot interpolation block of `Update()`: `now` is the smoothed
/// game time, `pred_now` the predicted time.
pub fn intra_ticks(cur_tick: i32, prev_tick: i32, now: i64, pred_now: i64) -> IntraTicks {
    let cur_tick_start = cur_tick as i64 * time_freq() / TICK_SPEED;
    let prev_tick_start = prev_tick as i64 * time_freq() / TICK_SPEED;
    let prev_pred_tick = (pred_now * TICK_SPEED / time_freq()) as i32;
    let new_pred_tick = prev_pred_tick + 1;

    let game_intra_tick =
        (now - prev_tick_start) as f32 / (cur_tick_start - prev_tick_start) as f32;
    let game_tick_time = (now - prev_tick_start) as f32 / time_freq() as f32;
    let game_intra_tick_since_prev =
        (now - prev_tick_start) as f32 / (time_freq() / TICK_SPEED) as f32;

    let cur_pred_tick_start = new_pred_tick as i64 * time_freq() / TICK_SPEED;
    let prev_pred_tick_start = prev_pred_tick as i64 * time_freq() / TICK_SPEED;
    let pred_intra_tick = (pred_now - prev_pred_tick_start) as f32
        / (cur_pred_tick_start - prev_pred_tick_start) as f32;
    IntraTicks {
        game_intra_tick,
        game_tick_time,
        game_intra_tick_since_prev,
        pred_intra_tick,
        new_pred_tick,
    }
}

/// `TimeLeft` of the game-time adjustment after a snapshot:
/// `(TickStart - Now) * 1000 / time_freq()`.
pub fn snapshot_time_left(game_tick: i32, game_time_now: i64) -> i64 {
    let tick_start = game_tick as i64 * time_freq() / TICK_SPEED;
    (tick_start - game_time_now) * 1000 / time_freq()
}

/// The prediction target of `NETMSG_INPUTTIMING`:
/// `PredictedTime + (Now - Time) - (int64_t)((TimeLeft / 1000.0f) * time_freq())`.
pub fn input_timing_target(predicted_time: i64, now: i64, time: i64, time_left: i32) -> i64 {
    let target = predicted_time + (now - time);
    target - ((time_left as f32 / 1000.0) * time_freq() as f32) as i64
}
