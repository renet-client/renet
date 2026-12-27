//! Pure vote queue and failed-vote reason preservation domain state.

const FAILED_VOTE_TIMEOUT_S: f32 = 1.6;
const DISPATCH_DELAY_AFTER_END_S: f32 = 0.20;
pub const DEFAULT_AUTO_VOTE_FAR_TEXT: &str = "far %t race time f4 pls";

/// Parsed server chat notice announcing who started a vote and whether it was an option vote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerVoteNotice {
    pub is_option_vote: bool,
    pub caller_name: Option<String>,
    pub option_desc: Option<String>,
}

fn has_non_option_vote_prefix(description: &str) -> bool {
    let lower = description.trim_start().to_ascii_lowercase();
    lower.starts_with("kick ")
        || lower.starts_with("ban ")
        || lower.starts_with("mute ")
        || lower.starts_with("pause ")
        || lower.starts_with("move ")
}

fn is_vote_header_or_funvote(description: &str) -> bool {
    let lower = description.to_ascii_lowercase();
    lower.contains("change map")
        || lower.contains("no not change map")
        || description.contains('\u{2610}')
        || description.contains('\u{2612}')
        || lower.contains("funvote")
}

/// Parses standard DDNet server chat vote announcements (`'name' called vote to change server option ...`).
pub fn parse_server_vote_chat(msg: &str) -> Option<ServerVoteNotice> {
    const OPTION_MARKER: &str = "' called vote to change server option '";
    const FOR_VOTE_MARKER: &str = "' called for vote to ";
    let trimmed = msg.trim();
    if let Some(after_quote) = trimmed.strip_prefix('\'')
        && let Some((caller, rest)) = after_quote.split_once(OPTION_MARKER)
    {
        let option = if let Some(stripped) = rest.strip_suffix('\'') {
            stripped
        } else if let Some(idx) = rest.rfind("' (")
            && rest.ends_with(')')
        {
            &rest[..idx]
        } else {
            rest
        };
        return Some(ServerVoteNotice {
            is_option_vote: true,
            caller_name: (!caller.is_empty()).then(|| caller.to_owned()),
            option_desc: (!option.is_empty()).then(|| option.to_owned()),
        });
    }
    if let Some(after_quote) = trimmed.strip_prefix('\'')
        && let Some((caller, _)) = after_quote.split_once(FOR_VOTE_MARKER)
    {
        return Some(ServerVoteNotice {
            is_option_vote: false,
            caller_name: (!caller.is_empty()).then(|| caller.to_owned()),
            option_desc: None,
        });
    }
    None
}

/// Returns `true` when `description` represents a map change or random map vote.
pub fn is_map_change_vote(description: &str) -> bool {
    if has_non_option_vote_prefix(description) || is_vote_header_or_funvote(description) {
        return false;
    }
    let lower = description.to_ascii_lowercase();
    let random_map = lower.contains("random");
    let map_vote = !random_map
        && (lower.contains("map:")
            || description.contains('\u{2605}')
            || description.contains('\u{2606}'));
    map_vote || random_map
}

/// Returns `true` when the active vote is a server option change rather than ban/kick/pause/spectate.
pub fn is_option_change_vote(description: &str, notice: Option<&ServerVoteNotice>) -> bool {
    if has_non_option_vote_prefix(description) || is_vote_header_or_funvote(description) {
        return false;
    }
    if let Some(n) = notice {
        let same_vote = n
            .option_desc
            .as_deref()
            .is_none_or(|opt| opt.eq_ignore_ascii_case(description));
        if same_vote {
            return n.is_option_vote;
        }
    }
    is_map_change_vote(description)
}

/// Finds the client id of the player who called the vote by matching `'name'` in `description`.
pub fn find_vote_caller_id<'a>(
    description: &str,
    clients: impl Iterator<Item = (usize, &'a str)>,
) -> Option<usize> {
    let lower_desc = description.to_ascii_lowercase();
    let mut best: Option<(usize, usize)> = None;
    for (cid, name) in clients {
        if name.is_empty() {
            continue;
        }
        let quoted = format!("'{}'", name.to_ascii_lowercase());
        if lower_desc.contains(&quoted)
            && best.is_none_or(|(_, best_len)| name.len() > best_len)
        {
            best = Some((cid, name.len()));
        }
    }
    best.map(|(cid, _)| cid)
}

/// Formats race time in seconds as `hh:mm:ss`.
pub fn format_race_time_hms(race_seconds: i32) -> String {
    let total = race_seconds.max(0);
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let secs = total % 60;
    format!("{hours:02}:{mins:02}:{secs:02}")
}

/// Formats the chat message sent on an automatic F4 vote.
pub fn format_auto_vote_far_message(
    template: &str,
    race_seconds: i32,
    caller_name: Option<&str>,
    tag_caller: bool,
) -> Option<String> {
    let trimmed = template.trim();
    if trimmed.is_empty() {
        return None;
    }
    let race_time = format_race_time_hms(race_seconds);
    let body = trimmed.replace("%t", &race_time);
    if tag_caller
        && let Some(caller) = caller_name.filter(|s| !s.is_empty())
    {
        return Some(format!("{caller}: {body}"));
    }
    Some(body)
}

/// Kind of queued player vote call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoteCallKind {
    Option,
    Kick,
    Spectate,
}

/// Queued vote waiting for the active vote to conclude.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuedVote {
    pub kind: VoteCallKind,
    pub value: String,
    pub reason: String,
    pub display_label: String,
}

#[derive(Clone, Debug, PartialEq)]
struct PendingVoteAttempt {
    reason: String,
    elapsed_s: f32,
}

/// Tracks queued votes and recovers rejected vote reasons when the server declines a vote.
#[derive(Clone, Debug, Default)]
pub struct VoteExtTracker {
    pub queued: Option<QueuedVote>,
    dispatch_cooldown_s: f32,
    pending_attempt: Option<PendingVoteAttempt>,
    pub restored_reason: Option<String>,
    last_server_vote: Option<ServerVoteNotice>,
}

impl VoteExtTracker {
    pub fn reset(&mut self) {
        self.queued = None;
        self.dispatch_cooldown_s = 0.0;
        self.pending_attempt = None;
        self.restored_reason = None;
        self.last_server_vote = None;
    }

    /// Consumes the latest server chat vote announcement observed before `SvVoteSet`.
    pub fn take_server_vote_notice(&mut self) -> Option<ServerVoteNotice> {
        self.last_server_vote.take()
    }

    /// Replaces any pending queued vote with `vote` and sets a short post-vote dispatch delay.
    pub fn enqueue(&mut self, vote: QueuedVote) {
        self.queued = Some(vote);
        self.dispatch_cooldown_s = DISPATCH_DELAY_AFTER_END_S;
    }

    /// Cancels the queued vote and returns true when one was active.
    pub fn cancel(&mut self) -> bool {
        self.queued.take().is_some()
    }

    /// Starts tracking a vote call with a non-empty reason in case the server rejects it.
    pub fn record_call_attempt(&mut self, reason: &str) {
        if reason.is_empty() {
            self.pending_attempt = None;
            return;
        }
        self.pending_attempt = Some(PendingVoteAttempt {
            reason: reason.to_owned(),
            elapsed_s: 0.0,
        });
    }

    /// Confirms the last vote call succeeded once `SvVoteSet` announces it.
    pub fn on_vote_started(&mut self) {
        self.pending_attempt = None;
        self.restored_reason = None;
    }

    /// Immediately restores the pending reason when the server sends a rejection system message.
    pub fn on_server_message(&mut self, msg: &str, keep_failed_reason: bool) {
        if let Some(notice) = parse_server_vote_chat(msg) {
            self.last_server_vote = Some(notice);
        }
        if !keep_failed_reason {
            return;
        }
        if let Some(pending) = &self.pending_attempt
            && looks_like_vote_rejection(msg)
        {
            self.restored_reason = Some(pending.reason.clone());
            self.pending_attempt = None;
        }
    }

    /// Advances failure timeout and returns a due queued vote once the current vote ends.
    pub fn update(
        &mut self,
        dt_s: f32,
        voting_active: bool,
        keep_failed_reason: bool,
        queue_enabled: bool,
    ) -> Option<QueuedVote> {
        let dt = dt_s.clamp(0.0, 0.25);

        if let Some(pending) = &mut self.pending_attempt {
            pending.elapsed_s += dt;
            if pending.elapsed_s >= FAILED_VOTE_TIMEOUT_S {
                if keep_failed_reason {
                    self.restored_reason = Some(pending.reason.clone());
                }
                self.pending_attempt = None;
            }
        } else if !keep_failed_reason {
            self.restored_reason = None;
        }

        if !queue_enabled {
            self.queued = None;
            self.dispatch_cooldown_s = DISPATCH_DELAY_AFTER_END_S;
            return None;
        }

        if voting_active {
            self.dispatch_cooldown_s = DISPATCH_DELAY_AFTER_END_S;
            return None;
        }

        if self.queued.is_some() {
            self.dispatch_cooldown_s = (self.dispatch_cooldown_s - dt).max(0.0);
            if self.dispatch_cooldown_s <= 0.0 {
                return self.queued.take();
            }
        }
        None
    }
}

fn looks_like_vote_rejection(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("vote")
        && (lower.contains("wait")
            || lower.contains("already")
            || lower.contains("allowed")
            || lower.contains("cannot")
            || lower.contains("can't")
            || lower.contains("fail")
            || lower.contains("disabled")
            || lower.contains("spectator"))
        || msg.contains("голосован")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_waits_for_active_vote_then_dispatches_after_delay() {
        let mut tracker = VoteExtTracker::default();
        tracker.enqueue(QueuedVote {
            kind: VoteCallKind::Option,
            value: "Restart".to_owned(),
            reason: "stuck".to_owned(),
            display_label: "Restart".to_owned(),
        });

        assert_eq!(tracker.update(0.25, true, true, true), None);
        assert!(tracker.queued.is_some());

        // still cooling down briefly right after vote closes
        assert_eq!(tracker.update(0.1, false, true, true), None);
        let due = tracker.update(0.15, false, true, true);
        assert!(due.is_some());
        assert_eq!(due.unwrap().value, "Restart");
        assert!(tracker.queued.is_none());
    }

    #[test]
    fn restores_reason_on_rejection_or_timeout_and_clears_on_success() {
        let mut tracker = VoteExtTracker::default();
        tracker.record_call_attempt("griefing");
        tracker.on_server_message("There's already a vote in progress", true);
        assert_eq!(tracker.restored_reason.as_deref(), Some("griefing"));

        tracker.record_call_attempt("afk");
        tracker.on_vote_started();
        assert_eq!(tracker.restored_reason, None);
        for _ in 0..8 {
            tracker.update(0.25, false, true, true);
        }
        assert_eq!(tracker.restored_reason, None);

        tracker.record_call_attempt("lag");
        for _ in 0..8 {
            tracker.update(0.25, false, true, true);
        }
        assert_eq!(tracker.restored_reason.as_deref(), Some("lag"));
    }

    #[test]
    fn classifies_option_votes_ignores_ban_pause_and_extracts_caller() {
        assert!(is_map_change_vote("'Foo' called vote 'Map: Multimap'"));
        assert!(is_map_change_vote("'Foo' called vote '★ Random Map'"));
        assert!(!is_map_change_vote("Kick Bar"));
        assert!(!is_map_change_vote("Ban Random"));
        assert!(!is_map_change_vote("Pause Map: x"));
        assert!(!is_map_change_vote("Move ★ to spectators"));
        assert!(!is_map_change_vote("Mute Random"));

        let opt_notice = parse_server_vote_chat(
            "'Alice' called vote to change server option 'Restart map' (far)",
        )
        .expect("expected option notice");
        assert!(opt_notice.is_option_vote);
        assert_eq!(opt_notice.caller_name.as_deref(), Some("Alice"));
        assert_eq!(opt_notice.option_desc.as_deref(), Some("Restart map"));
        assert!(is_option_change_vote("Restart map", Some(&opt_notice)));

        let kick_notice = parse_server_vote_chat("'Bob' called for vote to kick 'Alice' (afk)")
            .expect("expected non-option notice");
        assert!(!kick_notice.is_option_vote);
        assert!(!is_option_change_vote("Ban 'Alice'", Some(&kick_notice)));
        assert!(!is_option_change_vote("Move 'Random' to spectators", Some(&kick_notice)));

        let caller = find_vote_caller_id(
            "'Alice' called vote 'Map: Kobra'",
            [(0, "Bob"), (1, "Alice")].into_iter(),
        );
        assert_eq!(caller, Some(1));

        assert_eq!(format_race_time_hms(-5), "00:00:00");
        assert_eq!(format_race_time_hms(725), "00:12:05");
        assert_eq!(format_race_time_hms(3661), "01:01:01");

        assert_eq!(
            format_auto_vote_far_message(DEFAULT_AUTO_VOTE_FAR_TEXT, 725, Some("Alice"), true)
                .as_deref(),
            Some("Alice: far 00:12:05 race time f4 pls"),
        );
        assert_eq!(
            format_auto_vote_far_message(DEFAULT_AUTO_VOTE_FAR_TEXT, 3661, Some("Alice"), false)
                .as_deref(),
            Some("far 01:01:01 race time f4 pls"),
        );
    }
}
