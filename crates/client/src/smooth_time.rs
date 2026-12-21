//! `engine/client/smooth_time.{h,cpp}`: `CSmoothTime`, the "magic black box"
//! that turns snapshot/input timing feedback into a continuous clock.
//!
//! The C++ reads `time_get()` inside `Init` and `UpdateInt`; here the caller
//! passes `now`. Inside one client frame `time_get()` is cached after
//! `set_new_tick()`, so this is the same value the C++ would read.

use renet_net::time::time_freq;

use crate::graph::Graph;
use renet_console::ColorRGBA;

/// `CSmoothTime::EAdjustDirection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdjustDirection {
    Down = 0,
    Up = 1,
}

/// `CSmoothTime`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SmoothTime {
    snap: i64,
    current: i64,
    target: i64,
    margin: i64,
    spike_counter: i32,
    adjust_speed: [f32; 2],
}

impl SmoothTime {
    /// `Init(Target)` at time `now`.
    pub fn init(&mut self, target: i64, now: i64) {
        self.snap = now;
        self.current = target;
        self.target = target;
        self.margin = 0;
        self.spike_counter = 0;
        self.adjust_speed = [0.3, 0.3];
    }

    /// `SetAdjustSpeed`.
    pub fn set_adjust_speed(&mut self, direction: AdjustDirection, value: f32) {
        self.adjust_speed[direction as usize] = value;
    }

    /// `Get(Now)`.
    pub fn get(&self, now: i64) -> i64 {
        let c = self.current.wrapping_add(now.wrapping_sub(self.snap));
        let t = self.target.wrapping_add(now.wrapping_sub(self.snap));

        // it's faster to adjust upward instead of downward
        let mut adjust_speed = self.adjust_speed[AdjustDirection::Down as usize];
        if t > c {
            adjust_speed = self.adjust_speed[AdjustDirection::Up as usize];
        }

        let mut a = (now.wrapping_sub(self.snap) as f32 / time_freq() as f32) * adjust_speed;
        if a > 1.0 {
            a = 1.0;
        }

        let r = c.wrapping_add((t.wrapping_sub(c) as f32 * a) as i64);
        r.wrapping_add(self.margin)
    }

    /// `UpdateInt(Target)` at time `now`.
    pub fn update_int(&mut self, target: i64, now: i64) {
        self.current = self.get(now).wrapping_sub(self.margin);
        self.snap = now;
        self.target = target;
    }

    /// `Update(pGraph, Target, TimeLeft, AdjustDirection)` at time `now`
    /// (the graph entry gets the same timestamp, as `CGraph::Add` reads
    /// `time_get()`).
    pub fn update(
        &mut self,
        graph: &mut Graph,
        target: i64,
        time_left: i32,
        direction: AdjustDirection,
        now: i64,
    ) {
        let mut update_timer = true;
        let d = direction as usize;

        if time_left < 0 {
            let mut is_spike = false;
            if time_left < -50 {
                is_spike = true;
                self.spike_counter += 5;
                if self.spike_counter > 50 {
                    self.spike_counter = 50;
                }
            }

            if is_spike && self.spike_counter < 15 {
                // ignore this ping spike
                update_timer = false;
                graph.insert_at(now, time_left as f32, ColorRGBA::new(1.0, 1.0, 0.0, 0.75));
            } else {
                graph.insert_at(now, time_left as f32, ColorRGBA::new(1.0, 0.0, 0.0, 0.75));
                if self.adjust_speed[d] < 30.0 {
                    self.adjust_speed[d] *= 2.0;
                }
            }
        } else {
            if self.spike_counter != 0 {
                self.spike_counter -= 1;
            }

            graph.insert_at(now, time_left as f32, ColorRGBA::new(0.0, 1.0, 0.0, 0.75));

            self.adjust_speed[d] *= 0.95;
            if self.adjust_speed[d] < 2.0 {
                self.adjust_speed[d] = 2.0;
            }
        }

        if update_timer {
            self.update_int(target, now);
        }
    }

    /// `UpdateMargin`.
    pub fn update_margin(&mut self, margin: i64) {
        self.margin = margin;
    }

    /// The private state, for the differential tests:
    /// `(snap, current, target, margin, spike_counter, adjust_speed)`.
    #[doc(hidden)]
    pub fn state(&self) -> (i64, i64, i64, i64, i32, [f32; 2]) {
        (
            self.snap,
            self.current,
            self.target,
            self.margin,
            self.spike_counter,
            self.adjust_speed,
        )
    }
}
