//! Command history and tab completion of the in-game console
//! (`CGameConsole::CInstance` in `src/game/client/components/console.cpp`),
//! without the rendering and line-editing widget: the caller passes the
//! input line and cursor and applies the returned line.

use crate::config::ConfigManager;
use crate::console::{CMDLINE_LENGTH, Console};
use crate::cstr;
use crate::keys::{KEY_A, KEY_ESCAPE, KEY_JOY_AXIS_11_RIGHT, KEY_NAMES};
use crate::ringbuffer::{FLAG_RECYCLE, ItemId, RingBuffer};

/// `CStaticRingBuffer<char, 64 * 1024, FLAG_RECYCLE> m_History` plus
/// `m_pHistoryEntry`.
pub struct History {
    ring: RingBuffer<String>,
    entry: Option<ItemId>,
}

impl Default for History {
    fn default() -> Self {
        Self::new()
    }
}

impl History {
    pub fn new() -> Self {
        History {
            ring: RingBuffer::new(64 * 1024, FLAG_RECYCLE),
            entry: None,
        }
    }

    /// The history part of `CInstance::ExecuteLine`: store the line unless
    /// it repeats the last one.
    pub fn add(&mut self, line: &str) {
        let last = self.ring.last().and_then(|l| self.ring.get(l));
        if last.map(String::as_str) != Some(line) {
            self.ring.allocate(line.len() + 1, line.to_string());
        }
    }

    /// `ClearHistory`.
    pub fn clear(&mut self) {
        self.ring.clear();
        self.entry = None;
    }

    /// After Enter executes the input: `m_pHistoryEntry = nullptr`.
    pub fn reset_cursor(&mut self) {
        self.entry = None;
    }

    /// Up arrow: the entry to put into the input, `None` to leave it.
    pub fn up(&mut self) -> Option<String> {
        match self.entry {
            Some(e) => {
                if let Some(p) = self.ring.prev(e) {
                    self.entry = Some(p);
                }
            }
            None => self.entry = self.ring.last(),
        }
        self.current()
    }

    /// Down arrow: `Some(entry)` to put into the input, `None` to clear it.
    pub fn down(&mut self) -> Option<String> {
        if let Some(e) = self.entry {
            self.entry = self.ring.next(e);
        }
        self.current()
    }

    fn current(&self) -> Option<String> {
        self.entry.and_then(|e| self.ring.get(e).cloned())
    }

    /// All entries, oldest first.
    pub fn entries(&self) -> Vec<String> {
        let mut v = Vec::new();
        let mut cur = self.ring.first();
        while let Some(c) = cur {
            if let Some(s) = self.ring.get(c) {
                v.push(s.clone());
            }
            cur = self.ring.next(c);
        }
        v
    }
}

/// `EArgumentCompletionType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgumentCompletionType {
    None,
    Map,
    Tune,
    Setting,
    Key,
    Command,
}

/// `gs_aArgumentCompletionEntries`.
pub const ARGUMENT_COMPLETION_ENTRIES: &[(ArgumentCompletionType, &str, i32)] = &[
    (ArgumentCompletionType::Map, "sv_map", 0),
    (ArgumentCompletionType::Map, "change_map", 0),
    (ArgumentCompletionType::Tune, "tune", 0),
    (ArgumentCompletionType::Tune, "tune_reset", 0),
    (ArgumentCompletionType::Tune, "toggle_tune", 0),
    (ArgumentCompletionType::Tune, "tune_zone", 1),
    (ArgumentCompletionType::Setting, "reset", 0),
    (ArgumentCompletionType::Setting, "toggle", 0),
    (ArgumentCompletionType::Setting, "+toggle", 0),
    (ArgumentCompletionType::Setting, "echo_config", 0),
    (ArgumentCompletionType::Key, "bind", 0),
    (ArgumentCompletionType::Key, "binds", 0),
    (ArgumentCompletionType::Key, "unbind", 0),
    (ArgumentCompletionType::Command, "access_level", 0),
];

/// `str_comp_nocase_num` (`strncasecmp`).
fn comp_nocase_num(a: &[u8], b: &[u8], num: usize) -> bool {
    let a = cstr::c_bytes(a);
    let b = cstr::c_bytes(b);
    for i in 0..num {
        let ca = a.get(i).copied().unwrap_or(0).to_ascii_lowercase();
        let cb = b.get(i).copied().unwrap_or(0).to_ascii_lowercase();
        if ca != cb {
            return false;
        }
        if ca == 0 {
            return true;
        }
    }
    true
}

/// `ArgumentCompletion`: which argument kind is being typed and where it
/// starts (`-1` for none).
pub fn argument_completion(s: &str) -> (ArgumentCompletionType, i32) {
    let s = s.as_bytes();
    let none = (ArgumentCompletionType::None, -1);
    let command_end = cstr::skip_to_whitespace(s, 0);
    let command_length = command_end;
    if command_length == 0 {
        return none;
    }
    let mut it = cstr::skip_whitespaces(s, command_end);
    if it == command_end {
        return none;
    }
    for &(ty, name, arg_index) in ARGUMENT_COMPLETION_ENTRIES {
        let length = name.len().max(command_length);
        if comp_nocase_num(name.as_bytes(), s, length) {
            let mut current = 0;
            let mut arg_end = None;
            while current < arg_index {
                let arg_start = it;
                it = cstr::skip_to_whitespace(s, it);
                arg_end = Some(it);
                if it >= s.len() || arg_start == it {
                    return none;
                }
                it = cstr::skip_whitespaces(s, it);
                current += 1;
            }
            if Some(it) == arg_end {
                return none;
            }
            return (ty, it as i32);
        }
    }
    none
}

/// `PossibleKeys`, extended with modifier prefixes (`ctrl+`, `shift+`,
/// `alt+`, `gui+`) and key completion after `modifier+`.
pub fn possible_keys(s: &str) -> Vec<String> {
    const MODIFIERS: &[(&str, u8)] = &[
        ("ctrl", 1 << 0),
        ("shift", 1 << 1),
        ("alt", 1 << 2),
        ("gui", 1 << 3),
    ];

    let mut used_mask: u8 = 0;
    let mut prefix = String::new();
    let key_query = match s.rsplit_once('+') {
        Some((raw_mods, tail)) => {
            for part in raw_mods.split('+') {
                let Some(&(name, bit)) = MODIFIERS
                    .iter()
                    .find(|&&(m, _)| part.eq_ignore_ascii_case(m))
                else {
                    return Vec::new();
                };
                if used_mask & bit != 0 {
                    return Vec::new();
                }
                used_mask |= bit;
                prefix.push_str(name);
                prefix.push('+');
            }
            tail
        }
        None => s,
    };

    let matches_query = |candidate: &str| {
        key_query.is_empty()
            || cstr::find_nocase(candidate.as_bytes(), key_query.as_bytes()).is_some()
    };

    let mut out = Vec::new();
    for &(name, bit) in MODIFIERS {
        if used_mask & bit != 0 {
            continue;
        }
        let mod_with_plus = format!("{name}+");
        if matches_query(&mod_with_plus) {
            out.push(format!("{prefix}{mod_with_plus}"));
        }
    }
    for k in KEY_A..KEY_JOY_AXIS_11_RIGHT {
        if k == KEY_ESCAPE {
            continue;
        }
        let name = KEY_NAMES[k as usize];
        if !name.starts_with('&') && matches_query(name) {
            out.push(format!("{prefix}{name}"));
        }
    }
    if !key_query.is_empty() {
        let prefix_len = prefix.len();
        let pos = |item: &str| {
            cstr::find_nocase(item[prefix_len..].as_bytes(), key_query.as_bytes())
                .map_or(usize::MAX, |p| p)
        };
        out.sort_by(|a, b| {
            pos(a)
                .cmp(&pos(b))
                .then(a.len().cmp(&b.len()))
                .then(cstr::comp_nocase(a.as_bytes(), b.as_bytes()))
        });
    }
    out
}

/// `SortCompletions`.
pub fn sort_completions(v: &mut [String], search: &str) {
    if search.is_empty() {
        return;
    }
    let pos = |s: &str| cstr::find_nocase(s.as_bytes(), search.as_bytes()).map_or(-1, |p| p as i64);
    v.sort_by(|a, b| {
        pos(a)
            .cmp(&pos(b))
            .then(a.len().cmp(&b.len()))
            .then(cstr::comp_nocase(a.as_bytes(), b.as_bytes()))
    });
}

/// `str_delimiters_around_offset`: `(found, start, end)`.
pub fn delimiters_around_offset(haystack: &[u8], delim: &[u8], offset: i32) -> (bool, i32, i32) {
    let h = cstr::c_bytes(haystack);
    let find = |from: usize| -> Option<usize> {
        if delim.is_empty() {
            return (from < h.len()).then_some(from);
        }
        (from..h.len()).find(|&i| h[i..].starts_with(delim))
    };
    let mut found = true;
    let mut search = 0usize;
    let mut start = 0i32;
    while let Some(f) = find(search) {
        let test = f + delim.len();
        let distance = test as i32;
        if distance > offset {
            break;
        }
        start = distance;
        search = test;
    }
    if search == 0 {
        found = false;
    }
    let end = match find(search) {
        Some(f) => f as i32,
        None => {
            found = false;
            h.len() as i32
        }
    };
    (found, start, end)
}

/// Where argument suggestions come from besides the console itself.
pub struct CompletionSources<'a> {
    pub config: Option<&'a ConfigManager>,
    /// `CGameConsole::PossibleMaps`.
    pub maps: &'a dyn Fn(&str) -> Vec<String>,
    /// `PossibleTunings` (`CTuningParams` names).
    pub tunings: &'a dyn Fn(&str) -> Vec<String>,
}

/// The completion state of one console instance (local or remote).
pub struct Completion {
    pub flag_mask: i32,
    pub completion_buffer: String,
    pub completion_chosen: i32,
    pub completion_buffer_argument: String,
    pub completion_chosen_argument: i32,
    pub completion_argument_position: i32,
    pub completion_command_start: i32,
    pub completion_command_end: i32,
    pub completion_dirty: bool,
    pub queue_reset_animation: bool,
    pub command_suggestions: Vec<String>,
    pub argument_suggestions: Vec<String>,
    /// `m_IsCommand` and the help shown under the input.
    pub is_command: bool,
    pub command_name: String,
    pub command_help: String,
    pub command_params: String,
}

impl Completion {
    /// `CInstance(Type)`: `CFGFLAG_CLIENT` for the local console,
    /// `CFGFLAG_SERVER` for the remote one.
    pub fn new(flag_mask: i32) -> Self {
        Completion {
            flag_mask,
            completion_buffer: String::new(),
            completion_chosen: -1,
            completion_buffer_argument: String::new(),
            completion_chosen_argument: -1,
            completion_argument_position: 0,
            completion_command_start: 0,
            completion_command_end: 0,
            completion_dirty: true,
            queue_reset_animation: false,
            command_suggestions: Vec::new(),
            argument_suggestions: Vec::new(),
            is_command: false,
            command_name: String::new(),
            command_help: String::new(),
            command_params: String::new(),
        }
    }

    /// The completion part of `Reset`.
    pub fn reset(&mut self) {
        self.command_name.clear();
        self.command_help.clear();
        self.command_params.clear();
        self.completion_argument_position = 0;
        self.completion_dirty = true;
    }

    /// `GetCommand`: the `;`/`"`-delimited command around `cursor`.
    pub fn get_command(&mut self, input: &str, cursor: i32) -> String {
        let mut a = cstr::copy_trunc(input.as_bytes(), CMDLINE_LENGTH);
        self.completion_command_start = 0;
        self.completion_command_end = 0;
        for sep in [b";", b"\""] {
            let st = self.completion_command_start as usize;
            let (_, start, end) = delimiters_around_offset(
                &a[st.min(a.len())..],
                sep,
                cursor - self.completion_command_start,
            );
            self.completion_command_start += start;
            self.completion_command_end = self.completion_command_start + (end - start);
            let e = self.completion_command_end as usize;
            if e < a.len() {
                a.truncate(e);
            }
        }
        self.completion_command_start =
            cstr::skip_whitespaces(&a, self.completion_command_start as usize) as i32;
        let st = (self.completion_command_start as usize).min(a.len());
        String::from_utf8_lossy(&a[st..]).into_owned()
    }

    /// `UpdateCompletionSuggestions`. `input` is the current line, `cursor`
    /// its cursor byte offset.
    pub fn update_suggestions(
        &mut self,
        console: &Console,
        input: &str,
        cursor: i32,
        use_temp: bool,
        sources: &CompletionSources,
    ) {
        if !self.completion_dirty {
            return;
        }
        let old_command = (self.completion_chosen >= 0)
            .then(|| {
                self.command_suggestions
                    .get(self.completion_chosen as usize)
                    .cloned()
            })
            .flatten()
            .unwrap_or_default();
        let old_argument = (self.completion_chosen_argument >= 0)
            .then(|| {
                self.argument_suggestions
                    .get(self.completion_chosen_argument as usize)
                    .cloned()
            })
            .flatten()
            .unwrap_or_default();
        let buffer = self.completion_buffer.clone();
        let search = self.get_command(&buffer, cursor);
        self.command_suggestions = console.possible_commands(&search, self.flag_mask, use_temp);
        sort_completions(&mut self.command_suggestions, &search);

        let (ty, _) = argument_completion(input);
        if ty != ArgumentCompletionType::None {
            let arg = self.completion_buffer_argument.clone();
            self.argument_suggestions = match ty {
                ArgumentCompletionType::Map => (sources.maps)(&arg),
                ArgumentCompletionType::Tune => (sources.tunings)(&arg),
                ArgumentCompletionType::Setting => sources
                    .config
                    .map(|c| {
                        c.possible_config_variables(&arg, self.flag_mask)
                            .iter()
                            .map(|v| v.script_name.to_string())
                            .collect()
                    })
                    .unwrap_or_default(),
                ArgumentCompletionType::Key => possible_keys(&arg),
                ArgumentCompletionType::Command => {
                    console.possible_commands(&arg, self.flag_mask, use_temp)
                }
                ArgumentCompletionType::None => Vec::new(),
            };
            if ty != ArgumentCompletionType::Key {
                sort_completions(&mut self.argument_suggestions, &arg);
            }
        } else {
            self.argument_suggestions.clear();
        }

        let restore = |chosen: &mut i32, list: &[String], old: &str, queue: &mut bool| {
            if *chosen != -1
                && (*chosen as usize) < list.len()
                && !old.is_empty()
                && list[*chosen as usize] != old
                && let Some(i) = list.iter().position(|s| s == old)
            {
                *chosen = i as i32;
                *queue = true;
            }
        };
        restore(
            &mut self.completion_chosen,
            &self.command_suggestions,
            &old_command,
            &mut self.queue_reset_animation,
        );
        restore(
            &mut self.completion_chosen_argument,
            &self.argument_suggestions,
            &old_argument,
            &mut self.queue_reset_animation,
        );
        self.completion_dirty = false;
    }

    /// Tab / Shift+Tab (`direction` 1 / -1). `can_complete_commands` is
    /// "local console or rcon authed". Returns the new input line and cursor
    /// if the input changed.
    #[allow(clippy::too_many_arguments)]
    pub fn tab(
        &mut self,
        console: &Console,
        direction: i32,
        input: &str,
        cursor: i32,
        can_complete_commands: bool,
        use_temp: bool,
        sources: &CompletionSources,
    ) -> Option<(String, i32)> {
        self.update_suggestions(console, input, cursor, use_temp, sources);
        let mut cur = input.to_string();
        let mut cur_cursor = cursor;
        let mut changed = false;
        let n = self.command_suggestions.len() as i32;
        if can_complete_commands {
            if n > 0 {
                if self.completion_chosen == -1 && direction < 0 {
                    self.completion_chosen = 0;
                }
                self.completion_chosen = (self.completion_chosen + direction + n) % n;
                self.completion_argument_position = 0;
                let buf = self.completion_buffer.as_bytes();
                let before = cstr::copy_trunc(
                    buf,
                    (self.completion_command_start as usize + 1).min(CMDLINE_LENGTH),
                );
                let after = buf
                    .get(self.completion_command_end as usize..)
                    .unwrap_or(b"");
                let chosen = &self.command_suggestions[self.completion_chosen as usize];
                let mut line = before;
                line.extend_from_slice(chosen.as_bytes());
                line.extend_from_slice(cstr::c_bytes(after));
                let line = cstr::copy_trunc(&line, CMDLINE_LENGTH);
                cur = String::from_utf8_lossy(&line).into_owned();
                cur_cursor =
                    ((chosen.len() as i32) + self.completion_command_start).min(cur.len() as i32);
                changed = true;
            } else if self.completion_chosen != -1 {
                self.completion_chosen = -1;
                self.reset();
            }
        }
        let (_, pos) = argument_completion(&cur);
        let na = self.argument_suggestions.len() as i32;
        if na > 0 {
            if self.completion_chosen_argument == -1 && direction < 0 {
                self.completion_chosen_argument = 0;
            }
            self.completion_chosen_argument =
                (self.completion_chosen_argument + direction + na) % na;
            self.completion_argument_position = pos;
            let mut line = cstr::copy_trunc(
                cur.as_bytes(),
                (self.completion_argument_position.max(0) as usize).min(CMDLINE_LENGTH),
            );
            line.push(b' ');
            line.extend_from_slice(
                self.argument_suggestions[self.completion_chosen_argument as usize].as_bytes(),
            );
            let line = cstr::copy_trunc(&line, CMDLINE_LENGTH);
            cur = String::from_utf8_lossy(&line).into_owned();
            cur_cursor = cur.len() as i32;
            changed = true;
        } else if self.completion_chosen_argument != -1 {
            self.completion_chosen_argument = -1;
            self.reset();
        }
        changed.then_some((cur, cur_cursor))
    }

    /// After any key press or text input other than Tab/Shift: the
    /// completion buffers follow the input, then the command under the
    /// cursor is looked up for the help line.
    pub fn on_input_changed(
        &mut self,
        console: &Console,
        input: &str,
        cursor: i32,
        key_is_tab_or_shift: bool,
        use_temp: bool,
    ) {
        if !key_is_tab_or_shift {
            self.completion_chosen = -1;
            self.completion_buffer = cstr::copy_trunc_str(input, CMDLINE_LENGTH);
            let (ty, pos) = argument_completion(input);
            if ty != ArgumentCompletionType::None {
                for &(t, name, _) in ARGUMENT_COMPLETION_ENTRIES {
                    if t != ty {
                        continue;
                    }
                    let len = name.len();
                    let b = input.as_bytes();
                    if comp_nocase_num(b, name.as_bytes(), len)
                        && b.get(len).is_some_and(|&c| cstr::is_space(c))
                    {
                        self.completion_chosen_argument = -1;
                        self.completion_buffer_argument = String::from_utf8_lossy(
                            &cstr::copy_trunc(&b[pos as usize..], CMDLINE_LENGTH),
                        )
                        .into_owned();
                    }
                }
            }
            self.reset();
        }
        let cmd = self.get_command(input, cursor);
        // StrCopyUntilSpace
        let until = cmd.find(' ').map_or(0, |p| p);
        let name = &cmd[..until];
        match console.get_command_info(name, self.flag_mask, use_temp) {
            Some(info) => {
                self.is_command = true;
                self.command_name = info.name;
                self.command_help = info.help;
                self.command_params = info.params;
            }
            None => self.is_command = false,
        }
    }
}
