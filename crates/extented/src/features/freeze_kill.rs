//! Edge-triggered auto-kill when the local tee touches freeze.

const FREEZE_KILL_COOLDOWN_S: f32 = 0.6;

/// Tracks freeze transitions so `/kill` fires once per freeze event without spamming.
#[derive(Clone, Debug, Default)]
pub struct FreezeKillTracker {
    triggered_this_freeze: bool,
    cooldown_s: f32,
}

impl FreezeKillTracker {
    pub fn reset(&mut self) {
        self.triggered_this_freeze = false;
        self.cooldown_s = 0.0;
    }

    /// Returns `true` on the frame an automatic `/kill` should be sent.
    pub fn update(
        &mut self,
        dt_s: f32,
        enabled: bool,
        only_on_ground: bool,
        active_alive: bool,
        is_frozen: bool,
        is_on_ground: bool,
    ) -> bool {
        let dt = dt_s.clamp(0.0, 0.25);
        self.cooldown_s = (self.cooldown_s - dt).max(0.0);

        if !enabled || !active_alive {
            self.triggered_this_freeze = false;
            return false;
        }
        if !is_frozen {
            self.triggered_this_freeze = false;
            return false;
        }
        if self.triggered_this_freeze || self.cooldown_s > 0.0 {
            return false;
        }
        if only_on_ground && !is_on_ground {
            return false;
        }

        self.triggered_this_freeze = true;
        self.cooldown_s = FREEZE_KILL_COOLDOWN_S;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fires_once_on_freeze_and_rearms_after_unfreeze() {
        let mut tracker = FreezeKillTracker::default();
        assert!(!tracker.update(0.016, true, false, true, false, true));
        assert!(tracker.update(0.016, true, false, true, true, false));
        // stays armed without refiring while still frozen
        assert!(!tracker.update(0.5, true, false, true, true, true));
        assert!(!tracker.update(0.5, true, false, true, true, true));
        // unfreezes then waits past cooldown and refires on next freeze
        assert!(!tracker.update(0.25, true, false, true, false, false));
        assert!(!tracker.update(0.25, true, false, true, false, false));
        assert!(!tracker.update(0.25, true, false, true, false, false));
        assert!(tracker.update(0.016, true, false, true, true, false));
    }

    #[test]
    fn only_on_ground_waits_until_landing() {
        let mut tracker = FreezeKillTracker::default();
        assert!(!tracker.update(0.016, true, true, true, true, false));
        assert!(!tracker.update(0.016, true, true, true, true, false));
        assert!(tracker.update(0.016, true, true, true, true, true));
        assert!(!tracker.update(0.8, true, true, true, true, true));
    }
}
