//! Streamer / identity hiding helpers (alias replacement, default skin, own-message hiding).

use crate::config::ExtentedConfig;

pub const DEFAULT_IDENTITY_HIDE_ALIAS: &str = "Player";

/// Returns the configured replacement alias, falling back to [`DEFAULT_IDENTITY_HIDE_ALIAS`].
pub fn resolve_identity_alias(cfg: &ExtentedConfig) -> &str {
    let trimmed = cfg.identity_hide_alias.trim();
    if trimmed.is_empty() {
        DEFAULT_IDENTITY_HIDE_ALIAS
    } else {
        trimmed
    }
}

/// Returns `true` when `client_id` is local (or dummy if `identity_hide_dummy` is set).
pub fn is_identity_hidden_client(
    cfg: &ExtentedConfig,
    client_id: i32,
    local_ids: [i32; 2],
    active_dummy: usize,
) -> bool {
    if cfg.identity_hide == 0 || client_id < 0 {
        return false;
    }
    let main_id = local_ids[active_dummy.min(1)];
    let dummy_id = local_ids[1 - active_dummy.min(1)];
    client_id == main_id || (cfg.identity_hide_dummy != 0 && client_id == dummy_id)
}

/// Replaces all case-insensitive occurrences of the hidden local/dummy nicknames in `text`.
pub fn mask_identity_text(
    text: &str,
    cfg: &ExtentedConfig,
    local_name: &str,
    dummy_name: &str,
) -> String {
    if cfg.identity_hide == 0 || cfg.identity_hide_name == 0 || text.is_empty() {
        return text.to_owned();
    }
    let alias = resolve_identity_alias(cfg);
    let mut targets: Vec<&str> = Vec::with_capacity(2);
    if !local_name.is_empty() {
        targets.push(local_name);
    }
    if cfg.identity_hide_dummy != 0 && !dummy_name.is_empty() && dummy_name != local_name {
        targets.push(dummy_name);
    }
    if targets.is_empty() {
        return text.to_owned();
    }
    // match longer name first when one is a prefix of the other
    targets.sort_by(|a, b| b.len().cmp(&a.len()));

    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    while pos < text.len() {
        let rest = &text[pos..];
        let matched = targets.iter().find(|&&name| starts_with_nocase(rest, name));
        if let Some(&name) = matched {
            out.push_str(alias);
            pos += name.len();
            continue;
        }
        let ch = rest.chars().next().expect("non-empty rest");
        out.push(ch);
        pos += ch.len_utf8();
    }
    out
}

fn starts_with_nocase(haystack: &str, needle: &str) -> bool {
    let mut h_chars = haystack.chars();
    for n_ch in needle.chars() {
        let Some(h_ch) = h_chars.next() else {
            return false;
        };
        if !h_ch.to_lowercase().eq(n_ch.to_lowercase()) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_main_and_dummy_names_case_insensitively() {
        let mut cfg = ExtentedConfig::default();
        cfg.identity_hide = 1;
        cfg.identity_hide_name = 1;
        cfg.identity_hide_dummy = 1;
        cfg.identity_hide_alias = "Hidden".to_owned();

        assert_eq!(
            mask_identity_text("hello ALICE and alice_2!", &cfg, "Alice", "alice_2"),
            "hello Hidden and Hidden!"
        );
    }

    #[test]
    fn skips_dummy_when_apply_to_dummy_is_off() {
        let mut cfg = ExtentedConfig::default();
        cfg.identity_hide = 1;
        cfg.identity_hide_name = 1;
        cfg.identity_hide_dummy = 0;
        cfg.identity_hide_alias = "Anon".to_owned();

        assert_eq!(
            mask_identity_text("Alice & Bob", &cfg, "Alice", "Bob"),
            "Anon & Bob"
        );
    }
}
