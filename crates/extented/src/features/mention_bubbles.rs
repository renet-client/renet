//! On-screen mention bubble queue and animation state (`re_mention_bubbles*`).

use std::collections::VecDeque;

const MAX_MENTION_BUBBLES: usize = 4;
const MAX_MENTION_TEXT_CHARS: usize = 48;
const MENTION_ANIM_SECS: f32 = 0.2;

/// Single queued mention bubble entry.
#[derive(Clone, Debug)]
pub struct MentionBubble {
    pub name: String,
    pub text: String,
    pub client_id: i32,
    pub is_team: bool,
    pub is_whisper: bool,
    pub created_at_s: f64,
    pub stack_offset: f32,
}

/// Computed per-frame layout and fade values for rendering one mention bubble.
#[derive(Clone, Debug)]
pub struct MentionBubbleFrame {
    pub name: String,
    pub text: String,
    pub client_id: i32,
    pub is_team: bool,
    pub is_whisper: bool,
    pub y_offset: f32,
    pub alpha: f32,
}

/// Queue of active on-screen mention bubbles.
#[derive(Clone, Debug, Default)]
pub struct MentionBubblesState {
    bubbles: VecDeque<MentionBubble>,
}

/// Returns true when a mention is already clearly visible in a world-space floating chat bubble.
#[allow(clippy::too_many_arguments)]
pub fn should_suppress_mention_for_floating_chat(
    hide_in_floating_chat: bool,
    floating_chat_enabled: bool,
    floating_chat_self: bool,
    is_local: bool,
    has_world_char: bool,
    bubble_alpha: f32,
    bubble_anchor_pos: [f32; 2],
    viewport_min: [f32; 2],
    viewport_max: [f32; 2],
) -> bool {
    if !hide_in_floating_chat || !floating_chat_enabled || !has_world_char {
        return false;
    }
    if is_local && !floating_chat_self {
        return false;
    }
    if bubble_alpha <= 0.05 {
        return false;
    }
    let [ax, ay] = bubble_anchor_pos;
    ax >= viewport_min[0]
        && ax <= viewport_max[0]
        && ay >= viewport_min[1]
        && ay <= viewport_max[1]
}

impl MentionBubblesState {
    pub fn reset(&mut self) {
        self.bubbles.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.bubbles.is_empty()
    }

    /// Appends a mention bubble, truncating `text` to 48 UTF-8 chars and capping queue at 4.
    pub fn push(
        &mut self,
        name: String,
        text: &str,
        client_id: i32,
        is_team: bool,
        is_whisper: bool,
        now_s: f64,
    ) {
        let truncated: String = text.chars().take(MAX_MENTION_TEXT_CHARS).collect();
        self.bubbles.push_back(MentionBubble {
            name,
            text: truncated,
            client_id,
            is_team,
            is_whisper,
            created_at_s: now_s,
            stack_offset: 0.0,
        });
        while self.bubbles.len() > MAX_MENTION_BUBBLES {
            self.bubbles.pop_front();
        }
    }

    /// Prunes expired bubbles, advances stack offsets, and returns frames from newest to oldest.
    pub fn step_and_collect(
        &mut self,
        now_s: f64,
        dt_s: f32,
        duration_s: f32,
        bubble_height: f32,
        gap: f32,
    ) -> Vec<MentionBubbleFrame> {
        let dur = duration_s.max(1.0);
        while let Some(front) = self.bubbles.front() {
            if now_s - front.created_at_s >= dur as f64 {
                self.bubbles.pop_front();
            } else {
                break;
            }
        }

        let dt = dt_s.clamp(0.0, 0.1);
        let lerp_k = (dt * 12.0).min(1.0);
        let mut stack_offset = 0.0f32;
        let mut frames = Vec::with_capacity(self.bubbles.len());

        for b in self.bubbles.iter_mut().rev() {
            let target_offset = stack_offset + bubble_height + gap;
            b.stack_offset += (target_offset - b.stack_offset) * lerp_k;
            let age = (now_s - b.created_at_s).max(0.0) as f32;
            let enter = (age / MENTION_ANIM_SECS).clamp(0.0, 1.0);
            let remaining = ((dur - age) / MENTION_ANIM_SECS).clamp(0.0, 1.0);
            let alpha = enter.min(remaining);
            let y_offset = -b.stack_offset + (1.0 - enter) * 8.0 + (1.0 - remaining) * 6.0;
            stack_offset = target_offset;

            frames.push(MentionBubbleFrame {
                name: b.name.clone(),
                text: b.text.clone(),
                client_id: b.client_id,
                is_team: b.is_team,
                is_whisper: b.is_whisper,
                y_offset,
                alpha,
            });
        }
        frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_truncates_utf8_and_caps_queue_at_four() {
        let mut state = MentionBubblesState::default();
        let long = "а".repeat(60);
        for i in 0..6 {
            state.push(format!("p{i}"), &long, i, false, false, i as f64);
        }
        let frames = state.step_and_collect(5.5, 0.016, 10.0, 18.0, 3.0);
        assert_eq!(frames.len(), 4);
        assert_eq!(frames[0].name, "p5");
        assert_eq!(frames[3].name, "p2");
        assert_eq!(frames[0].text.chars().count(), 48);
    }

    #[test]
    fn step_expires_and_animates_alpha_and_stack() {
        let mut state = MentionBubblesState::default();
        state.push("alice".to_owned(), "hi", 1, false, false, 10.0);
        let early = state.step_and_collect(10.1, 0.1, 4.0, 18.0, 3.0);
        assert_eq!(early.len(), 1);
        assert!((early[0].alpha - 0.5).abs() < 1e-4);

        let mid = state.step_and_collect(11.0, 0.1, 4.0, 18.0, 3.0);
        assert!((mid[0].alpha - 1.0).abs() < 1e-4);

        let fading = state.step_and_collect(13.9, 0.1, 4.0, 18.0, 3.0);
        assert!((fading[0].alpha - 0.5).abs() < 1e-4);

        let expired = state.step_and_collect(14.0, 0.1, 4.0, 18.0, 3.0);
        assert!(expired.is_empty());
    }

    #[test]
    fn suppresses_mention_only_when_floating_chat_bubble_is_visible_on_screen() {
        let vp_min = [0.0, 0.0];
        let vp_max = [1000.0, 600.0];
        assert!(should_suppress_mention_for_floating_chat(
            true,
            true,
            true,
            false,
            true,
            1.0,
            [500.0, 300.0],
            vp_min,
            vp_max
        ));
        // off-screen sender still triggers HUD mention bubble
        assert!(!should_suppress_mention_for_floating_chat(
            true,
            true,
            true,
            false,
            true,
            1.0,
            [1200.0, 300.0],
            vp_min,
            vp_max
        ));
        // disabled setting or disabled floating chat keeps HUD mention bubble
        assert!(!should_suppress_mention_for_floating_chat(
            false,
            true,
            true,
            false,
            true,
            1.0,
            [500.0, 300.0],
            vp_min,
            vp_max
        ));
        assert!(!should_suppress_mention_for_floating_chat(
            true,
            false,
            true,
            false,
            true,
            1.0,
            [500.0, 300.0],
            vp_min,
            vp_max
        ));
        // local sender with floating_chat_self disabled still triggers HUD bubble if highlighted
        assert!(!should_suppress_mention_for_floating_chat(
            true,
            true,
            false,
            true,
            true,
            1.0,
            [500.0, 300.0],
            vp_min,
            vp_max
        ));
    }
}
