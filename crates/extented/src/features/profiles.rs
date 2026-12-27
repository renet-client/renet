//! Saved tee/player profiles (`Skin`, `Colors`, `Emote`, `Name`, `Clan`, `Flag`).

pub const MAX_PROFILES: usize = 64;

/// Single saved player/tee profile entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileEntry {
    pub body_color: i32,
    pub feet_color: i32,
    pub country_flag: i32,
    pub emote: i32,
    pub skin_name: String,
    pub name: String,
    pub clan: String,
}

/// Mask controlling which fields of a profile are saved or loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileApplyMask {
    pub skin: bool,
    pub colors: bool,
    pub emote: bool,
    pub name: bool,
    pub clan: bool,
    pub flag: bool,
    pub overwrite_clan_with_empty: bool,
}

impl ProfileEntry {
    /// Merges `saved` onto `base` according to `mask` (matching tclient apply rules).
    pub fn merged_with(&self, saved: &Self, mask: ProfileApplyMask) -> Self {
        let mut out = self.clone();
        if mask.skin && !saved.skin_name.is_empty() {
            out.skin_name = saved.skin_name.clone();
        }
        if mask.colors && saved.body_color != -1 && saved.feet_color != -1 {
            out.body_color = saved.body_color;
            out.feet_color = saved.feet_color;
        }
        if mask.emote && saved.emote >= 0 {
            out.emote = saved.emote;
        }
        if mask.name && !saved.name.is_empty() {
            out.name = saved.name.clone();
        }
        if mask.clan && (!saved.clan.is_empty() || mask.overwrite_clan_with_empty) {
            out.clan = saved.clan.clone();
        }
        if mask.flag && saved.country_flag != -2 {
            out.country_flag = saved.country_flag;
        }
        out
    }

    /// Formats `add_profile` config line for persistence in `settings_extented.cfg`.
    pub fn to_cfg_line(&self, escape_fn: impl Fn(&str) -> String) -> String {
        format!(
            "add_profile {} {} {} {} \"{}\" \"{}\" \"{}\"",
            self.body_color,
            self.feet_color,
            self.country_flag,
            self.emote,
            escape_fn(&self.skin_name),
            escape_fn(&self.name),
            escape_fn(&self.clan),
        )
    }
}

/// Parses `add_profile` arguments: `body feet flag emote "skin" "name" "clan"`.
pub fn parse_profile_entry(
    rest: &str,
    parse_token: impl Fn(&str) -> Option<(String, &str)>,
) -> Option<ProfileEntry> {
    let mut rem = rest.trim_start();
    let mut nums = [0i32; 4];
    for slot in &mut nums {
        let (tok, next) = parse_token(rem)?;
        *slot = tok.parse::<i32>().ok()?;
        rem = next;
    }
    let (skin_name, rem) = parse_token(rem)?;
    let (name, rem) = parse_token(rem)?;
    let (clan, _) = parse_token(rem)?;
    Some(ProfileEntry {
        body_color: nums[0],
        feet_color: nums[1],
        country_flag: nums[2],
        emote: nums[3],
        skin_name,
        name,
        clan,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_token(s: &str) -> Option<(String, &str)> {
        let trimmed = s.trim_start();
        if let Some(after) = trimmed.strip_prefix('"') {
            let mut out = String::new();
            let mut chars = after.char_indices();
            while let Some((idx, ch)) = chars.next() {
                if ch == '\\' {
                    if let Some((_, esc)) = chars.next() {
                        out.push(esc);
                    }
                } else if ch == '"' {
                    return Some((out, &after[idx + 1..]));
                } else {
                    out.push(ch);
                }
            }
            return None;
        }
        let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
        (end > 0).then(|| (trimmed[..end].to_owned(), &trimmed[end..]))
    }

    #[test]
    fn profile_round_trips_and_merges_with_mask() {
        let base = ProfileEntry {
            body_color: -1,
            feet_color: -1,
            country_flag: 840,
            emote: 0,
            skin_name: "default".to_owned(),
            name: "Base".to_owned(),
            clan: "OldClan".to_owned(),
        };
        let saved = ProfileEntry {
            body_color: 123_456,
            feet_color: 654_321,
            country_flag: -2,
            emote: 2,
            skin_name: "twinbop".to_owned(),
            name: "Pro".to_owned(),
            clan: "".to_owned(),
        };
        let line = saved.to_cfg_line(|s| s.replace('"', "\\\""));
        let rest = line.strip_prefix("add_profile ").expect("prefix");
        let parsed = parse_profile_entry(rest, test_token).expect("parsed");
        assert_eq!(parsed, saved);

        let merged = base.merged_with(
            &parsed,
            ProfileApplyMask {
                skin: true,
                colors: true,
                emote: true,
                name: false,
                clan: true,
                flag: true,
                overwrite_clan_with_empty: false,
            },
        );
        assert_eq!(merged.skin_name, "twinbop");
        assert_eq!(merged.body_color, 123_456);
        assert_eq!(merged.name, "Base");
        assert_eq!(merged.clan, "OldClan");
        assert_eq!(merged.country_flag, 840);
    }
}
