//! Domain model, queue lifecycle, and event trackers for the notification center.

use renet_graphics::ColorRgba;
use renet_protocol::system::MAX_CLIENTS;
use renet_ui::font_icon;

use crate::config::ExtentedConfig;

pub const DEFAULT_NOTIFY_BG_COLOR: u32 = 0;
pub const DEFAULT_NOTIFY_TEXT_COLOR: u32 = 255;

pub const NOTIFY_ANIM_SLIDE_FADE: i32 = 0;
pub const NOTIFY_ANIM_FADE: i32 = 1;
pub const NOTIFY_ANIM_POP_SLIDE: i32 = 2;
pub const NOTIFY_ANIM_OFF: i32 = 3;

const ENTER_DURATION_S: f32 = 0.22;
const EXIT_DURATION_S: f32 = 0.24;
const PULSE_DURATION_S: f32 = 0.35;
const PAUSE_REPEAT_INTERVAL_S: f32 = 2.0;
const PAUSE_MOVED_DISTANCE_THRESHOLD: f32 = 1.5;
const PAUSE_MOVED_COOLDOWN_S: f32 = 1.5;
const FRIEND_SEED_DELAY_S: f32 = 0.6;
const MAX_STORED_NOTIFICATIONS: usize = 16;

/// Logical category of a notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationCategory {
    Finish,
    KillDeath,
    FriendJoin,
    FriendLeave,
    FriendDeath,
    PauseMove,
    LastAlive,
    ChatDraft,
}

impl NotificationCategory {
    /// Semantic accent color used for the card strip, badge, and progress bar.
    pub const fn accent_color(self) -> ColorRgba {
        match self {
            Self::Finish => ColorRgba::new(0.24, 0.86, 0.52, 1.0),
            Self::KillDeath => ColorRgba::new(0.92, 0.34, 0.34, 1.0),
            Self::FriendJoin => ColorRgba::new(0.28, 0.78, 0.96, 1.0),
            Self::FriendLeave => ColorRgba::new(0.95, 0.62, 0.24, 1.0),
            Self::FriendDeath => ColorRgba::new(0.96, 0.36, 0.54, 1.0),
            Self::PauseMove => ColorRgba::new(0.96, 0.78, 0.24, 1.0),
            Self::LastAlive => ColorRgba::new(0.98, 0.54, 0.22, 1.0),
            Self::ChatDraft => ColorRgba::new(0.36, 0.72, 0.96, 1.0),
        }
    }

    /// Default font icon glyph when no specific sprite or tee visual is provided.
    pub const fn default_glyph(self) -> &'static str {
        match self {
            Self::Finish => font_icon::FLAG_CHECKERED,
            Self::KillDeath => font_icon::XMARK,
            Self::FriendJoin => font_icon::RIGHT_TO_BRACKET,
            Self::FriendLeave => font_icon::RIGHT_FROM_BRACKET,
            Self::FriendDeath => font_icon::XMARK,
            Self::PauseMove => font_icon::PAUSE,
            Self::LastAlive => font_icon::TRIANGLE_EXCLAMATION,
            Self::ChatDraft => font_icon::PEN_TO_SQUARE,
        }
    }
}

/// Non-tee icon graphics that can be shown in a notification card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationIcon {
    Font(&'static str),
    RaceFlag,
    Weapon(i32),
}

/// Tee descriptor paired with emote and look direction.
#[derive(Clone, Debug)]
pub struct NotificationTee<T> {
    pub payload: T,
    pub emote: i32,
    pub facing_x: f32,
}

/// Visual attachment rendered on the left side of a notification card.
#[derive(Clone, Debug)]
pub enum NotificationVisual<T> {
    None,
    Icon(NotificationIcon),
    Tee {
        tee: NotificationTee<T>,
        badge: Option<NotificationIcon>,
    },
    TeePair {
        left: NotificationTee<T>,
        right: NotificationTee<T>,
        icon: Option<NotificationIcon>,
    },
}

/// Input request used to push a new notification into [`NotificationCenter`].
#[derive(Clone, Debug)]
pub struct NotificationRequest<T> {
    pub category: NotificationCategory,
    pub title: String,
    pub body: String,
    pub visual: NotificationVisual<T>,
    pub accent_override: Option<ColorRgba>,
    pub dedup_key: Option<String>,
    pub duration_ms_override: Option<i32>,
}

/// Active notification item managed by [`NotificationCenter`].
#[derive(Clone, Debug)]
pub struct NotificationItem<T> {
    pub id: u64,
    pub category: NotificationCategory,
    pub title: String,
    pub body: String,
    pub visual: NotificationVisual<T>,
    pub accent: ColorRgba,
    pub age_s: f32,
    pub duration_s: f32,
    pub pulse_s: f32,
    pub dedup_key: Option<String>,
    pub anim_y: f32,
    pub anim_y_init: bool,
}

impl<T> NotificationItem<T> {
    /// Returns `(enter_factor, exit_factor, pulse_factor)` in `0.0..=1.0`.
    pub fn animation_factors(&self, anim_style: i32) -> (f32, f32, f32) {
        let pulse = (self.pulse_s / PULSE_DURATION_S).clamp(0.0, 1.0);
        if anim_style == NOTIFY_ANIM_OFF {
            let alive = f32::from(self.age_s < self.duration_s);
            return (alive, alive, 0.0);
        }
        let enter_raw = (self.age_s / ENTER_DURATION_S).clamp(0.0, 1.0);
        let enter = 1.0 - (1.0 - enter_raw).powi(3);
        let remaining = (self.duration_s - self.age_s).max(0.0);
        let exit_raw = (remaining / EXIT_DURATION_S).clamp(0.0, 1.0);
        let exit = exit_raw * exit_raw * (3.0 - 2.0 * exit_raw);
        (enter, exit, pulse)
    }

    /// Remaining lifetime ratio in `0.0..=1.0`.
    pub fn remaining_ratio(&self) -> f32 {
        if self.duration_s <= 0.0 {
            return 0.0;
        }
        (1.0 - self.age_s / self.duration_s).clamp(0.0, 1.0)
    }

    /// True once the exit animation has completed.
    pub fn is_expired(&self) -> bool {
        self.age_s >= self.duration_s
    }
}

/// Returns true when the notification center replaces default finish messages.
pub fn notifications_override_finish(cfg: &ExtentedConfig) -> bool {
    cfg.notify_center != 0 && cfg.notify_finish != 0
}

/// Returns true when the notification center replaces default kill/death messages.
pub fn notifications_override_kill(cfg: &ExtentedConfig) -> bool {
    cfg.notify_center != 0 && cfg.notify_kill != 0
}

/// Returns true when friend deaths should be hidden from the default kill feed.
pub fn notifications_override_friend_death(cfg: &ExtentedConfig) -> bool {
    cfg.notify_center != 0 && cfg.notify_friend_death != 0
}

/// Routing decision for an incoming kill/death event in `InfoMessages`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillNotificationRoute {
    DefaultFeed,
    StandardNotification,
    FriendNotification,
}

/// Routes a kill/death event according to `re_notify_kill` and `re_notify_friend_death`.
pub fn route_kill_notification(
    cfg: &ExtentedConfig,
    victim_is_friend: bool,
) -> KillNotificationRoute {
    if cfg.notify_center == 0 {
        return KillNotificationRoute::DefaultFeed;
    }
    if victim_is_friend && cfg.notify_friend_death != 0 {
        return KillNotificationRoute::FriendNotification;
    }
    if cfg.notify_kill != 0 {
        return KillNotificationRoute::StandardNotification;
    }
    KillNotificationRoute::DefaultFeed
}

/// Tracks continuous movement attempts during local pause and enforces a 2 s repeat interval.
#[derive(Clone, Debug, Default)]
pub struct PauseMoveTracker {
    hold_s: f32,
    cooldown_s: f32,
    notified_this_hold: bool,
}

impl PauseMoveTracker {
    pub fn reset(&mut self) {
        self.hold_s = 0.0;
        self.cooldown_s = 0.0;
        self.notified_this_hold = false;
    }

    /// Advances timers and returns true when a pause-movement notification should fire.
    pub fn update(&mut self, dt_s: f32, locally_paused: bool, moving: bool, delay_ms: i32) -> bool {
        let dt = dt_s.clamp(0.0, 0.25);
        self.cooldown_s = (self.cooldown_s - dt).max(0.0);
        if !locally_paused || !moving {
            self.hold_s = 0.0;
            self.notified_this_hold = false;
            return false;
        }

        self.hold_s += dt;
        let threshold_s = delay_ms.clamp(0, 2000) as f32 / 1000.0;
        if !self.notified_this_hold {
            if self.hold_s >= threshold_s && self.cooldown_s <= 0.0 {
                self.notified_this_hold = true;
                self.cooldown_s = PAUSE_REPEAT_INTERVAL_S;
                return true;
            }
            return false;
        }

        if self.cooldown_s <= 0.0 {
            self.cooldown_s = PAUSE_REPEAT_INTERVAL_S;
            return true;
        }
        false
    }
}

/// Tracks authoritative tee coordinates during pause or spec to detect external movement.
#[derive(Clone, Debug, Default)]
pub struct PauseMovedTracker {
    baseline_pos: Option<[f32; 2]>,
    cooldown_s: f32,
}

impl PauseMovedTracker {
    pub fn reset(&mut self) {
        self.baseline_pos = None;
        self.cooldown_s = 0.0;
    }

    /// Updates position state and returns true when coordinates shift beyond jitter.
    pub fn update(&mut self, dt_s: f32, paused_or_spec: bool, pos: Option<[f32; 2]>) -> bool {
        let dt = dt_s.clamp(0.0, 0.25);
        self.cooldown_s = (self.cooldown_s - dt).max(0.0);
        if !paused_or_spec {
            self.baseline_pos = None;
            return false;
        }
        let Some(cur) = pos else {
            self.baseline_pos = None;
            return false;
        };
        let Some(prev) = self.baseline_pos else {
            self.baseline_pos = Some(cur);
            return false;
        };
        let dx = cur[0] - prev[0];
        let dy = cur[1] - prev[1];
        if dx * dx + dy * dy <= PAUSE_MOVED_DISTANCE_THRESHOLD * PAUSE_MOVED_DISTANCE_THRESHOLD {
            return false;
        }
        // overwrite baseline on every move so subsequent pushes compare against the latest spot
        self.baseline_pos = Some(cur);
        if self.cooldown_s <= 0.0 {
            self.cooldown_s = PAUSE_MOVED_COOLDOWN_S;
            return true;
        }
        false
    }
}

/// Snapshot of a connected client used to detect friend join/leave transitions.
#[derive(Clone, Debug)]
pub struct TrackedClientSnapshot<T> {
    pub active: bool,
    pub is_local: bool,
    pub is_friend: bool,
    pub name: String,
    pub tee: T,
}

/// Event emitted when a friend joins or leaves the active server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FriendPresenceEvent<T> {
    pub joined: bool,
    pub name: String,
    pub tee: T,
}

#[derive(Clone, Debug)]
struct CachedFriendSlot<T> {
    name: String,
    is_friend: bool,
    tee: T,
}

/// Tracks active players across snapshots to emit friend join/leave events with preserved skins.
#[derive(Clone, Debug)]
pub struct FriendPresenceTracker<T> {
    seeded: bool,
    seed_elapsed_s: f32,
    slots: Vec<Option<CachedFriendSlot<T>>>,
}

impl<T> Default for FriendPresenceTracker<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> FriendPresenceTracker<T> {
    pub fn new() -> Self {
        let mut slots = Vec::with_capacity(MAX_CLIENTS as usize);
        slots.resize_with(MAX_CLIENTS as usize, || None);
        Self {
            seeded: false,
            seed_elapsed_s: 0.0,
            slots,
        }
    }

    pub fn reset(&mut self) {
        self.seeded = false;
        self.seed_elapsed_s = 0.0;
        for slot in &mut self.slots {
            *slot = None;
        }
    }
}

impl<T: Clone> FriendPresenceTracker<T> {
    /// Diffs the current player table against the cached table and returns join/leave events.
    pub fn update(
        &mut self,
        dt_s: f32,
        online: bool,
        local_ready: bool,
        clients: &[TrackedClientSnapshot<T>],
    ) -> Vec<FriendPresenceEvent<T>> {
        if !online {
            self.reset();
            return Vec::new();
        }
        if !local_ready {
            return Vec::new();
        }

        if !self.seeded {
            self.seed_elapsed_s += dt_s.clamp(0.0, 1.0);
            self.store_current_slots(clients);
            // wait briefly after connect so initial server roster never triggers join spam
            if self.seed_elapsed_s >= FRIEND_SEED_DELAY_S {
                self.seeded = true;
            }
            return Vec::new();
        }

        let mut events = Vec::new();
        let count = clients.len().min(self.slots.len());
        for (idx, cur) in clients.iter().take(count).enumerate() {
            let prev = self.slots[idx].take();
            let cur_valid = cur.active && !cur.is_local && !cur.name.is_empty();
            if let Some(prev_slot) = &prev
                && prev_slot.is_friend
            {
                let left = !cur_valid || prev_slot.name != cur.name;
                if left {
                    events.push(FriendPresenceEvent {
                        joined: false,
                        name: prev_slot.name.clone(),
                        tee: prev_slot.tee.clone(),
                    });
                }
            }
            if cur_valid && cur.is_friend {
                let is_new_join = match &prev {
                    None => true,
                    Some(prev_slot) => !prev_slot.is_friend || prev_slot.name != cur.name,
                };
                if is_new_join {
                    events.push(FriendPresenceEvent {
                        joined: true,
                        name: cur.name.clone(),
                        tee: cur.tee.clone(),
                    });
                }
            }
            self.slots[idx] = cur_valid.then(|| CachedFriendSlot {
                name: cur.name.clone(),
                is_friend: cur.is_friend,
                tee: cur.tee.clone(),
            });
        }
        events
    }

    fn store_current_slots(&mut self, clients: &[TrackedClientSnapshot<T>]) {
        let count = clients.len().min(self.slots.len());
        for (idx, cur) in clients.iter().take(count).enumerate() {
            let cur_valid = cur.active && !cur.is_local && !cur.name.is_empty();
            self.slots[idx] = cur_valid.then(|| CachedFriendSlot {
                name: cur.name.clone(),
                is_friend: cur.is_friend,
                tee: cur.tee.clone(),
            });
        }
    }
}

/// Screen-space HUD bounding box occupied by a rendered notification card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NotificationOccupiedRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Emits a one-shot client ID whenever a team transitions into having one unfrozen player.
#[derive(Clone, Debug, Default)]
pub struct LastAliveTracker {
    seeded: bool,
    prev_last_id: Option<usize>,
}

impl LastAliveTracker {
    pub fn reset(&mut self) {
        self.seeded = false;
        self.prev_last_id = None;
    }

    /// Returns `Some(client_id)` on transition into a new sole-unfrozen state.
    pub fn update(&mut self, active: bool, last_unfrozen_id: Option<usize>) -> Option<usize> {
        if !active {
            self.reset();
            return None;
        }
        if !self.seeded {
            self.seeded = true;
            self.prev_last_id = last_unfrozen_id;
            return None;
        }
        if last_unfrozen_id != self.prev_last_id {
            self.prev_last_id = last_unfrozen_id;
            return last_unfrozen_id;
        }
        None
    }
}

/// Manages active top-right notifications, pause-move tracking, and friend presence tracking.
#[derive(Clone, Debug)]
pub struct NotificationCenter<T = ()> {
    next_id: u64,
    items: Vec<NotificationItem<T>>,
    occupied_rects: Vec<NotificationOccupiedRect>,
    pub pause_tracker: PauseMoveTracker,
    pub pause_pushed_tracker: PauseMovedTracker,
    pub friend_tracker: FriendPresenceTracker<T>,
    pub last_alive_tracker: LastAliveTracker,
}

impl<T> Default for NotificationCenter<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> NotificationCenter<T> {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            items: Vec::new(),
            occupied_rects: Vec::new(),
            pause_tracker: PauseMoveTracker::default(),
            pause_pushed_tracker: PauseMovedTracker::default(),
            friend_tracker: FriendPresenceTracker::new(),
            last_alive_tracker: LastAliveTracker::default(),
        }
    }

    pub fn reset(&mut self) {
        self.items.clear();
        self.occupied_rects.clear();
        self.pause_tracker.reset();
        self.pause_pushed_tracker.reset();
        self.friend_tracker.reset();
        self.last_alive_tracker.reset();
    }

    pub fn clear_occupied_rects(&mut self) {
        self.occupied_rects.clear();
    }

    pub fn push_occupied_rect(&mut self, rect: NotificationOccupiedRect) {
        self.occupied_rects.push(rect);
    }

    /// Returns the leftmost X edge of any rendered notification overlapping `[top_y, bottom_y]`.
    pub fn occupied_left_edge_for_band(&self, top_y: f32, bottom_y: f32) -> Option<f32> {
        if bottom_y <= top_y {
            return None;
        }
        self.occupied_rects
            .iter()
            .filter(|r| r.y < bottom_y && (r.y + r.h) > top_y)
            .map(|r| r.x)
            .reduce(f32::min)
    }

    pub fn items(&self) -> &[NotificationItem<T>] {
        &self.items
    }

    pub fn items_mut(&mut self) -> &mut [NotificationItem<T>] {
        &mut self.items
    }

    /// Advances active item lifetimes and removes expired cards.
    pub fn update(&mut self, dt_s: f32) {
        let dt = dt_s.clamp(0.0, 0.25);
        for item in &mut self.items {
            item.age_s += dt;
            item.pulse_s = (item.pulse_s - dt).max(0.0);
        }
        self.items.retain(|item| !item.is_expired());
        if self.items.is_empty() {
            self.occupied_rects.clear();
        }
    }

    /// Adds a new notification or refreshes a matching deduplicated card.
    pub fn push(&mut self, cfg: &ExtentedConfig, req: NotificationRequest<T>) {
        if cfg.notify_center == 0 {
            return;
        }
        let duration_ms = req.duration_ms_override.unwrap_or(cfg.notify_duration_ms);
        let duration_s = duration_ms.clamp(1500, 10000) as f32 / 1000.0;
        let accent = req
            .accent_override
            .unwrap_or_else(|| req.category.accent_color());

        if let Some(key) = &req.dedup_key
            && let Some(existing) = self
                .items
                .iter_mut()
                .find(|item| item.dedup_key.as_deref() == Some(key.as_str()))
        {
            existing.title = req.title;
            existing.body = req.body;
            existing.visual = req.visual;
            existing.accent = accent;
            existing.duration_s = duration_s;
            existing.age_s = existing.age_s.min(ENTER_DURATION_S);
            existing.pulse_s = PULSE_DURATION_S;
            return;
        }

        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.items.push(NotificationItem {
            id,
            category: req.category,
            title: req.title,
            body: req.body,
            visual: req.visual,
            accent,
            age_s: 0.0,
            duration_s,
            pulse_s: PULSE_DURATION_S,
            dedup_key: req.dedup_key,
            anim_y: 0.0,
            anim_y_init: false,
        });

        let max_keep = (cfg.notify_max_visible.clamp(1, 8) as usize + 2).min(MAX_STORED_NOTIFICATIONS);
        while self.items.len() > max_keep {
            self.items.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_client(name: &str, is_friend: bool) -> TrackedClientSnapshot<i32> {
        TrackedClientSnapshot {
            active: true,
            is_local: false,
            is_friend,
            name: name.to_owned(),
            tee: 42,
        }
    }

    #[test]
    fn pause_tracker_respects_threshold_and_two_second_repeat() {
        let mut tracker = PauseMoveTracker::default();
        assert!(!tracker.update(0.25, true, true, 500));
        assert!(tracker.update(0.25, true, true, 500));
        for _ in 0..7 {
            assert!(!tracker.update(0.25, true, true, 500));
        }
        assert!(!tracker.update(0.15, true, true, 500));
        assert!(tracker.update(0.15, true, true, 500));

        // releasing movement resets hold threshold while preserving anti-spam cooldown
        assert!(!tracker.update(0.1, true, false, 500));
        assert!(!tracker.update(0.25, true, true, 500));
        assert!(!tracker.update(0.25, true, true, 500));
        for _ in 0..5 {
            assert!(!tracker.update(0.25, true, true, 500));
        }
        assert!(tracker.update(0.25, true, true, 500));
    }

    #[test]
    fn pause_moved_tracker_records_baseline_triggers_and_overwrites_coords() {
        let mut tracker = PauseMovedTracker::default();
        // entry records baseline without firing
        assert!(!tracker.update(0.1, true, Some([100.0, 200.0])));
        // jitter within threshold does not trigger
        assert!(!tracker.update(0.1, true, Some([101.0, 200.5])));
        // displacement triggers and overwrites saved coordinates
        assert!(tracker.update(0.1, true, Some([110.0, 200.0])));
        // continued movement within cooldown suppresses spam while keeping baseline updated
        for _ in 0..4 {
            assert!(!tracker.update(0.25, true, Some([140.0, 200.0])));
        }
        // once cooldown expires, moving from the overwritten coordinates triggers again
        assert!(!tracker.update(0.25, true, Some([140.0, 200.0])));
        assert!(!tracker.update(0.25, true, Some([140.0, 200.0])));
        assert!(tracker.update(0.1, true, Some([100.0, 200.0])));
        // leaving pause/spec resets baseline
        assert!(!tracker.update(0.1, false, Some([100.0, 200.0])));
        assert!(!tracker.update(2.0, true, Some([100.0, 200.0])));
    }

    #[test]
    fn friend_tracker_seeds_quietly_then_detects_join_and_leave_with_cached_tee() {
        let mut tracker = FriendPresenceTracker::new();
        let initial = vec![TrackedClientSnapshot {
            active: true,
            is_local: false,
            is_friend: true,
            name: "OldFriend".to_owned(),
            tee: 7,
        }];
        assert!(tracker.update(0.3, true, true, &initial).is_empty());
        assert!(tracker.update(0.35, true, true, &initial).is_empty());

        let with_new = vec![
            initial[0].clone(),
            mk_client("NewFriend", true),
            mk_client("Stranger", false),
        ];
        let joined = tracker.update(0.05, true, true, &with_new);
        assert_eq!(
            joined,
            vec![FriendPresenceEvent {
                joined: true,
                name: "NewFriend".to_owned(),
                tee: 42,
            }]
        );

        let after_leave = vec![
            initial[0].clone(),
            TrackedClientSnapshot {
                active: false,
                is_local: false,
                is_friend: false,
                name: String::new(),
                tee: 0,
            },
            mk_client("Stranger", false),
        ];
        let left = tracker.update(0.05, true, true, &after_leave);
        assert_eq!(
            left,
            vec![FriendPresenceEvent {
                joined: false,
                name: "NewFriend".to_owned(),
                tee: 42,
            }]
        );
    }

    #[test]
    fn center_dedup_refreshes_existing_card_and_expires_items() {
        let mut cfg = ExtentedConfig::default();
        cfg.notify_center = 1;
        cfg.notify_duration_ms = 2000;
        let mut center = NotificationCenter::<()>::new();

        center.push(
            &cfg,
            NotificationRequest {
                category: NotificationCategory::PauseMove,
                title: "Paused".to_owned(),
                body: "First".to_owned(),
                visual: NotificationVisual::None,
                accent_override: None,
                dedup_key: Some("pause_move".to_owned()),
                duration_ms_override: None,
            },
        );
        center.update(1.2);
        center.push(
            &cfg,
            NotificationRequest {
                category: NotificationCategory::PauseMove,
                title: "Paused".to_owned(),
                body: "Updated".to_owned(),
                visual: NotificationVisual::None,
                accent_override: None,
                dedup_key: Some("pause_move".to_owned()),
                duration_ms_override: None,
            },
        );
        assert_eq!(center.items().len(), 1);
        assert_eq!(center.items()[0].body, "Updated");
        assert!(center.items()[0].age_s < 0.3);

        center.update(0.25);
        center.update(0.25);
        center.update(0.25);
        center.update(0.25);
        center.update(0.25);
        center.update(0.25);
        center.update(0.25);
        center.update(0.25);
        assert!(center.items().is_empty());
    }

    #[test]
    fn override_predicates_follow_center_and_feature_flags() {
        let mut cfg = ExtentedConfig::default();
        assert!(!notifications_override_finish(&cfg));
        assert!(!notifications_override_kill(&cfg));

        cfg.notify_center = 1;
        assert!(notifications_override_finish(&cfg));
        assert!(notifications_override_kill(&cfg));

        cfg.notify_kill = 0;
        assert!(!notifications_override_kill(&cfg));
        assert!(!notifications_override_friend_death(&cfg));
        cfg.notify_friend_death = 1;
        assert!(notifications_override_friend_death(&cfg));
    }

    #[test]
    fn route_kill_notification_handles_friend_and_other_combinations() {
        let mut cfg = ExtentedConfig {
            notify_center: 1,
            notify_kill: 0,
            notify_friend_death: 0,
            ..ExtentedConfig::default()
        };
        // Both off -> everything in default feed.
        assert_eq!(route_kill_notification(&cfg, true), KillNotificationRoute::DefaultFeed);
        assert_eq!(route_kill_notification(&cfg, false), KillNotificationRoute::DefaultFeed);

        // Only FriendDeath on -> hides friend from default feed & sends FriendNotification; others stay default.
        cfg.notify_friend_death = 1;
        assert_eq!(
            route_kill_notification(&cfg, true),
            KillNotificationRoute::FriendNotification
        );
        assert_eq!(route_kill_notification(&cfg, false), KillNotificationRoute::DefaultFeed);

        // Both on -> friends routed only to FriendNotification (never duplicate KillDeath); others to StandardNotification.
        cfg.notify_kill = 1;
        assert_eq!(
            route_kill_notification(&cfg, true),
            KillNotificationRoute::FriendNotification
        );
        assert_eq!(
            route_kill_notification(&cfg, false),
            KillNotificationRoute::StandardNotification
        );

        // FriendDeath off + KillDeath on -> friends shown like normal players in StandardNotification.
        cfg.notify_friend_death = 0;
        assert_eq!(
            route_kill_notification(&cfg, true),
            KillNotificationRoute::StandardNotification
        );
        assert_eq!(
            route_kill_notification(&cfg, false),
            KillNotificationRoute::StandardNotification
        );
    }

    #[test]
    fn occupied_left_edge_detects_vertical_overlap_only() {
        let mut center = NotificationCenter::<()>::new();
        center.push_occupied_rect(NotificationOccupiedRect {
            x: 400.0,
            y: 20.0,
            w: 124.0,
            h: 22.0,
        });
        center.push_occupied_rect(NotificationOccupiedRect {
            x: 380.0,
            y: 45.0,
            w: 144.0,
            h: 20.0,
        });

        assert_eq!(center.occupied_left_edge_for_band(5.0, 18.0), None);
        assert_eq!(center.occupied_left_edge_for_band(5.0, 25.0), Some(400.0));
        assert_eq!(center.occupied_left_edge_for_band(22.0, 50.0), Some(380.0));
        assert_eq!(center.occupied_left_edge_for_band(70.0, 80.0), None);
    }

    #[test]
    fn last_alive_tracker_fires_once_per_transition_and_resets_when_inactive() {
        let mut tracker = LastAliveTracker::default();
        // first active tick seeds state without firing
        assert_eq!(tracker.update(true, Some(2)), None);
        assert_eq!(tracker.update(true, Some(2)), None);
        // unfreezing another player clears state, then freezing again fires
        assert_eq!(tracker.update(true, None), None);
        assert_eq!(tracker.update(true, Some(1)), Some(1));
        assert_eq!(tracker.update(true, Some(1)), None);
        // inactive resets seeding
        assert_eq!(tracker.update(false, None), None);
        assert_eq!(tracker.update(true, None), None);
        assert_eq!(tracker.update(true, Some(0)), Some(0));
    }
}
