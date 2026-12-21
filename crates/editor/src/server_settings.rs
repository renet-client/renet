//! Port of `editor_server_settings.{h,cpp}`: the server settings editor
//! (`RenderServerSettingsEditor`, `DoMapSettingsEditBox`, the edit box
//! dropdown, `RenderMapSettingsErrorDialog`), `CMapSettingsBackend` with
//! its parsing contexts, and `CEditorCommandAction`.

use std::collections::BTreeMap;

use renet_console::binds::str_next_token;
use renet_console::cstr;
use renet_graphics::{ColorRgba, Corners};
use renet_text::{DEFAULT_TEXT_COLOR, TEXTALIGN_MC, TEXTALIGN_ML, TextColorSplit};
use renet_ui::{
    BUTTONFLAG_LEFT, LabelProperties, LineInput, ListBox, ScrollRegion, ScrollRegionParams, UiCtx,
    UiId, UiRect,
};

use crate::editor::*;
use crate::history::{EditorAction, HistoryType, display};
use crate::mapitems::map::EditorMapSetting;
use crate::popups::sid;

/// `static const int FONT_SIZE = 12.0f;`
const FONT_SIZE: f32 = 12.0;

/// `IMapSetting::EType` with the data of `SMapSettingInt` and
/// `SMapSettingCommand`.
#[derive(Clone, Debug)]
pub enum MapSettingKind {
    Int { default: i32, min: i32, max: i32 },
    Command { args: &'static str },
}

/// `IMapSetting`.
#[derive(Clone, Debug)]
pub struct MapSetting {
    pub name: &'static str,
    pub help: &'static str,
    pub kind: MapSettingKind,
}

/// `SParsedMapSettingArg`.
#[derive(Clone, Debug)]
pub struct ParsedMapSettingArg {
    /// `char m_aName[32]`.
    pub name: String,
    pub type_: u8,
}

/// `SCurrentSettingArg`.
#[derive(Clone, Debug, Default)]
pub struct CurrentSettingArg {
    /// `char m_aValue[256]`.
    pub value: String,
    pub x: f32,
    pub start: usize,
    pub end: usize,
    pub error: bool,
    pub expected_type: u8,
}

/// `SPossibleValueMatch`.
#[derive(Clone, Debug)]
pub struct PossibleValueMatch {
    pub value: &'static str,
    pub arg_index: i32,
    /// `m_pData`: the setting for a setting name match.
    pub setting: Option<usize>,
}

/// `SCommandParseError::EErrorType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ParseErrorType {
    #[default]
    None,
    TooManyArgs,
    InvalidValue,
    UnknownValue,
    Incomplete,
    OutOfRange,
    Unknown,
}

/// `SCommandParseError`.
#[derive(Clone, Debug, Default)]
pub struct CommandParseError {
    pub message: String,
    pub arg_index: i32,
    pub type_: ParseErrorType,
}

/// `SInvalidSetting::SContext`.
#[derive(Clone, Copy, Debug, Default)]
pub struct InvalidSettingContext {
    pub fixed: bool,
    pub deleted: bool,
    pub chosen: bool,
}

pub const INVALID_SETTING_TYPE_INVALID: i32 = 1 << 0;
pub const INVALID_SETTING_TYPE_DUPLICATE: i32 = 1 << 1;

/// `SInvalidSetting`.
#[derive(Clone, Debug)]
pub struct InvalidSetting {
    pub index: i32,
    pub setting: String,
    pub type_: i32,
    pub colliding_index: i32,
    pub unknown: bool,
    /// Boxed so that the ids of its buttons (`&m_Context.m_Fixed`, ...)
    /// stay put when the list grows.
    pub context: Box<InvalidSettingContext>,
}

/// `EValidationResult`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ValidationResult {
    Valid,
    Error,
    Incomplete,
    Unknown,
    OutOfRange,
}

/// `ECollisionCheckResult`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionCheckResult {
    Error,
    Replace,
    Add,
}

/// `CMapSettingsBackend::EArgConstraint`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgConstraint {
    Default,
    Unique,
    Multiple,
}

/// `SEditBoxDropdownContext`.
#[derive(Default)]
pub struct EditBoxDropdownContext {
    pub visible: bool,
    pub selected: i32,
    pub list_box: ListBox,
    pub shortcut_used: bool,
    pub did_become_visible: bool,
    pub mouse_pressed_inside: bool,
    pub should_hide: bool,
    pub width: i32,
}

/// `CMapSettingsBackend::SLoadedMapSettings`.
#[derive(Default)]
pub struct LoadedMapSettings {
    pub settings_invalid: Vec<InvalidSetting>,
    pub settings_valid: Vec<EditorMapSetting>,
    /// Boxed vectors so that their addresses, the ids of the "Choose"
    /// buttons, stay put.
    pub settings_duplicate: BTreeMap<i32, Box<Vec<i32>>>,
}

impl LoadedMapSettings {
    fn reset(&mut self) {
        self.settings_invalid.clear();
        self.settings_valid.clear();
        self.settings_duplicate.clear();
    }
}

/// `CMapSettingsBackend`.
pub struct MapSettingsBackend {
    pub settings: Vec<MapSetting>,
    /// `m_ParsedCommandArgs`, by setting index.
    parsed_command_args: Vec<Vec<ParsedMapSettingArg>>,
    /// `m_PossibleValuesPerCommand`.
    possible_values_per_command: BTreeMap<String, BTreeMap<i32, Vec<&'static str>>>,
    /// `m_ArgConstraintsPerCommand`.
    arg_constraints_per_command: BTreeMap<String, BTreeMap<i32, ArgConstraint>>,
    pub loaded_map_settings: LoadedMapSettings,
}

impl Default for MapSettingsBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl MapSettingsBackend {
    /// `OnInit`.
    pub fn new() -> Self {
        let mut backend = MapSettingsBackend {
            settings: Vec::new(),
            parsed_command_args: Vec::new(),
            possible_values_per_command: BTreeMap::new(),
            arg_constraints_per_command: BTreeMap::new(),
            loaded_map_settings: LoadedMapSettings::default(),
        };

        // Load settings/commands
        backend.load_all_map_settings();

        // Load and parse static map settings so we can use them here
        for i in 0..backend.settings.len() {
            let args = match backend.settings[i].kind {
                MapSettingKind::Int { .. } => vec![ParsedMapSettingArg {
                    name: "value".to_owned(),
                    type_: b'i',
                }],
                MapSettingKind::Command { args } => Self::parse_setting_command_args(args),
            };
            backend.parsed_command_args.push(args);
            backend.load_possible_values(i);
        }

        // Init constraints
        backend.load_constraints();
        backend
    }

    /// `LoadAllMapSettings`.
    fn load_all_map_settings(&mut self) {
        // Gather all config variables having the flag CFGFLAG_GAME
        for def in renet_console::config::VARIABLES {
            if def.flags & renet_console::flags::CFGFLAG_GAME == 0 {
                continue;
            }
            if let renet_console::config::VarKind::Int {
                default, min, max, ..
            } = def.kind
            {
                self.settings.push(MapSetting {
                    name: def.script_name,
                    help: def.desc,
                    kind: MapSettingKind::Int { default, min, max },
                });
            }
        }

        // Load list of commands
        let mut cmd = |name, args, help| {
            self.settings.push(MapSetting {
                name,
                help,
                kind: MapSettingKind::Command { args },
            });
        };
        cmd(
            "tune",
            "s[tuning] f[value]",
            "Tune variable to value or show current value",
        );
        cmd(
            "tune_zone",
            "i[zone] s[tuning] f[value]",
            "Tune in zone a variable to value",
        );
        cmd(
            "tune_zone_enter",
            "i[zone] r[message]",
            "Which message to display on zone enter; use 0 for normal area",
        );
        cmd(
            "tune_zone_leave",
            "i[zone] r[message]",
            "Which message to display on zone leave; use 0 for normal area",
        );
        cmd(
            "mapbug",
            "s[mapbug]",
            "Enable map compatibility mode using the specified bug (example: grenade-doubleexplosion@ddnet.tw)",
        );
        cmd(
            "switch_open",
            "i[switch]",
            "Whether a switch is deactivated by default (otherwise activated)",
        );
    }

    /// `LoadSettingCommand`: parse a setting into its arguments (name and type).
    fn parse_setting_command_args(args: &str) -> Vec<ParsedMapSettingArg> {
        let s = args.as_bytes();
        let at = |i: usize| s.get(i).copied().unwrap_or(0);
        let mut result = Vec::new();
        let mut i = 0;
        while at(i) != 0 {
            if at(i) == b'?' {
                // Skip optional values as a map setting should not have optional values
                i += 1;
            }

            let type_ = at(i);
            i += 1;
            while at(i) != 0 && at(i) != b'[' {
                i += 1;
            }
            i += 1; // skip '['

            let name_start = i;
            while at(i) != 0 && at(i) != b']' {
                i += 1;
            }
            let len = i - name_start;
            i += 1; // Skip ']'

            assert!(len + 1 < 32, "Length of server setting name exceeds limit.");

            result.push(ParsedMapSettingArg {
                name: String::from_utf8_lossy(&s[name_start..name_start + len]).into_owned(),
                type_,
            });

            i = cstr::skip_whitespaces(s, i);
        }
        result
    }

    /// `LoadPossibleValues` with the value loaders (`InitValueLoaders`).
    fn load_possible_values(&mut self, setting: usize) {
        let name = self.settings[setting].name;
        let builder = self
            .possible_values_per_command
            .entry(name.to_owned())
            .or_default();
        let tune_names = || {
            (0..renet_game::tuning::TuningParams::num())
                .map(renet_game::tuning::TuningParams::name)
                .collect::<Vec<_>>()
        };
        match name {
            // Add available tuning names to argument 0 of setting "tune"
            "tune" => builder.entry(0).or_default().extend(tune_names()),
            // Add available tuning names to argument 1 of setting "tune_zone"
            "tune_zone" => builder.entry(1).or_default().extend(tune_names()),
            // Add available map bugs options
            "mapbug" => builder
                .entry(0)
                .or_default()
                .push("grenade-doubleexplosion@ddnet.tw"),
            _ => {}
        }
    }

    /// `LoadConstraints`.
    fn load_constraints(&mut self) {
        let mut command = |name: &str, arg_count: i32, unique: &[i32]| {
            let c = self
                .arg_constraints_per_command
                .entry(name.to_owned())
                .or_default();
            for i in 0..arg_count {
                c.insert(i, ArgConstraint::Default);
            }
            for &u in unique {
                c.insert(u, ArgConstraint::Unique);
            }
        };
        command("tune", 2, &[0]);
        command("tune_zone", 3, &[1]);
        self.arg_constraints_per_command
            .get_mut("tune_zone")
            .unwrap()
            .insert(0, ArgConstraint::Multiple);
        let mut command = |name: &str, arg_count: i32, unique: &[i32]| {
            let c = self
                .arg_constraints_per_command
                .entry(name.to_owned())
                .or_default();
            for i in 0..arg_count {
                c.insert(i, ArgConstraint::Default);
            }
            for &u in unique {
                c.insert(u, ArgConstraint::Unique);
            }
        };
        command("tune_zone_enter", 2, &[0]);
        command("tune_zone_leave", 2, &[0]);
        command("switch_open", 1, &[0]);
        command("mapbug", 1, &[0]);
    }

    /// `ArgConstraint`.
    fn arg_constraint(&self, setting_name: &str, arg: i32) -> ArgConstraint {
        *self
            .arg_constraints_per_command
            .get(setting_name)
            .and_then(|c| c.get(&arg))
            .expect("map::at")
    }

    /// `ParsedArgs`.
    pub fn parsed_args(&self, setting: usize) -> &[ParsedMapSettingArg] {
        &self.parsed_command_args[setting]
    }

    /// `OnMapLoad`: load & validate all map settings. Returns whether the
    /// error dialog has to be shown.
    pub fn on_map_load(&mut self, loaded: &[EditorMapSetting]) -> bool {
        self.loaded_map_settings.reset();

        // Create a local context with no lineinput, only used to parse the commands
        let mut local = MapSettingsContext::new(false);

        // Iterate through map settings
        // Two steps:
        // 1. Save valid and invalid settings
        // 2. Check for duplicates

        let mut settings_invalid: Vec<(i32, bool, EditorMapSetting)> = Vec::new();

        for (i, setting) in loaded.iter().enumerate() {
            // Parse the setting using the context
            local.update_from_string(self, &setting.command, &mut |_, _| 0.0);

            let valid = local.valid(self);
            let (_, result) = local.check_collision_str(
                self,
                &setting.command,
                &self.loaded_map_settings.settings_valid,
            );

            if valid && result == CollisionCheckResult::Add {
                self.loaded_map_settings
                    .settings_valid
                    .push(setting.clone());
            } else {
                settings_invalid.push((i as i32, valid, setting.clone()));
            }

            local.reset();

            // Empty duplicates for this line, might be filled later
            self.loaded_map_settings
                .settings_duplicate
                .entry(i as i32)
                .or_default();
        }

        for (index, valid, setting) in settings_invalid {
            local.update_from_string(self, &setting.command, &mut |_, _| 0.0);

            let (colliding_line_index, result) = local.check_collision_str(
                self,
                &setting.command,
                &self.loaded_map_settings.settings_valid,
            );
            let mut real_colliding_line_index = colliding_line_index;

            if colliding_line_index != -1 {
                let target =
                    &self.loaded_map_settings.settings_valid[colliding_line_index as usize].command;
                real_colliding_line_index = loaded
                    .iter()
                    .position(|s| {
                        cstr::comp_nocase(s.command.as_bytes(), target.as_bytes()).is_eq()
                    })
                    .unwrap_or(loaded.len()) as i32;
            }

            let mut type_ = 0;
            if !valid {
                type_ |= INVALID_SETTING_TYPE_INVALID;
            }
            if result == CollisionCheckResult::Replace {
                type_ |= INVALID_SETTING_TYPE_DUPLICATE;
            }

            let unknown = !valid || !local.command_is_valid();
            self.loaded_map_settings
                .settings_invalid
                .push(InvalidSetting {
                    index,
                    setting: cstr::copy_trunc_str(&setting.command, 256),
                    type_,
                    colliding_index: real_colliding_line_index,
                    unknown,
                    context: Box::default(),
                });
            if type_ & INVALID_SETTING_TYPE_DUPLICATE != 0 {
                let n = self.loaded_map_settings.settings_invalid.len() as i32 - 1;
                self.loaded_map_settings
                    .settings_duplicate
                    .entry(real_colliding_line_index)
                    .or_default()
                    .push(n);
            }

            local.reset();
        }

        !self.loaded_map_settings.settings_invalid.is_empty()
    }
}

const ARGUMENT_STRING_COLOR: ColorRgba = ColorRgba::new(84.0 / 255.0, 1.0, 1.0, 1.0);
const ARGUMENT_NUMBER_COLOR: ColorRgba = ColorRgba::new(0.1, 0.9, 0.05, 1.0);
const ARGUMENT_UNKNOWN_COLOR: ColorRgba = ColorRgba::new(0.6, 0.6, 0.6, 1.0);
const COMMENT_COLOR: ColorRgba = ColorRgba::new(0.5, 0.5, 0.5, 1.0);
const ERROR_COLOR: ColorRgba = ColorRgba::new(240.0 / 255.0, 70.0 / 255.0, 70.0 / 255.0, 1.0);

/// `FormatDisplayValue`.
fn format_display_value(value: &str) -> String {
    const MAX_LENGTH: usize = 32;
    if value.len() > MAX_LENGTH {
        let mut out = cstr::copy_trunc_str(value, MAX_LENGTH);
        out.push_str("...");
        cstr::copy_trunc_str(&out, 256)
    } else {
        cstr::copy_trunc_str(value, 256)
    }
}

/// `str_startswith_nocase(str, prefix) != nullptr`.
fn startswith_nocase(s: &str, prefix: &str) -> bool {
    let (s, p) = (s.as_bytes(), prefix.as_bytes());
    s.len() >= p.len() && s[..p.len()].eq_ignore_ascii_case(p)
}

/// `str_comp_nocase(a, b) == 0`.
fn eq_nocase(a: &str, b: &str) -> bool {
    cstr::comp_nocase(a.as_bytes(), b.as_bytes()).is_eq()
}

/// `CMapSettingsBackend::CContext` and `CContextWithInput`.
pub struct MapSettingsContext {
    pub allow_unknown_commands: bool,
    pub dropdown_context: EditBoxDropdownContext,
    pub current_completion_index: i32,

    /// `m_pCurrentSetting`, by index.
    current_setting: Option<usize>,
    current_args: Vec<CurrentSettingArg>,
    cursor_arg_index: i32,
    possible_matches: Vec<PossibleValueMatch>,
    last_cursor_offset: usize,
    /// `m_pLineInput != nullptr`: the context reads `command_input`.
    has_line_input: bool,
    /// `char m_aCommand[128]`.
    command: String,
    error: CommandParseError,
    comment_offset: i32,
    font_size: f32,

    // CContextWithInput
    pub command_selected_index: i32,
    pub command_input: LineInput,
    pub list_box: ListBox,
}

impl MapSettingsContext {
    /// `NewContextWithInput` (`with_input`) or `NewHeadlessContext`.
    pub fn new(with_input: bool) -> Self {
        let mut ctx = MapSettingsContext {
            allow_unknown_commands: false,
            dropdown_context: EditBoxDropdownContext::default(),
            current_completion_index: -1,
            current_setting: None,
            current_args: Vec::new(),
            cursor_arg_index: -1,
            possible_matches: Vec::new(),
            last_cursor_offset: 0,
            has_line_input: with_input,
            command: String::new(),
            error: CommandParseError::default(),
            comment_offset: -1,
            font_size: 0.0,
            command_selected_index: 0,
            command_input: LineInput::with_size(256),
            list_box: ListBox::new(),
        };
        ctx.reset();
        ctx
    }

    pub fn command_is_valid(&self) -> bool {
        self.current_setting.is_some()
    }
    pub fn current_arg(&self) -> i32 {
        self.cursor_arg_index
    }
    pub fn current_arg_name<'a>(&self, backend: &'a MapSettingsBackend) -> Option<&'a str> {
        let setting = self.current_setting?;
        let args = &backend.parsed_command_args[setting];
        if self.cursor_arg_index < 0 || self.cursor_arg_index >= args.len() as i32 {
            None
        } else {
            Some(&args[self.cursor_arg_index as usize].name)
        }
    }
    pub fn current_arg_pos(&self) -> f32 {
        if self.cursor_arg_index < 0 || self.cursor_arg_index >= self.current_args.len() as i32 {
            0.0
        } else {
            self.current_args[self.cursor_arg_index as usize].x
        }
    }
    pub fn current_arg_offset(&self) -> usize {
        if self.cursor_arg_index == -1 {
            0
        } else {
            self.current_args[self.cursor_arg_index as usize].start
        }
    }
    pub fn current_arg_value(&self) -> &str {
        if self.cursor_arg_index == -1 {
            &self.command
        } else {
            &self.current_args[self.cursor_arg_index as usize].value
        }
    }
    pub fn possible_matches(&self) -> &[PossibleValueMatch] {
        &self.possible_matches
    }
    pub fn has_error(&self) -> bool {
        !self.error.message.is_empty()
    }
    pub fn error_offset(&self) -> usize {
        if self.error.arg_index < 0 {
            0
        } else {
            self.current_args[self.error.arg_index as usize].start
        }
    }
    pub fn error(&self) -> &str {
        &self.error.message
    }
    pub fn arg_count(&self) -> i32 {
        self.current_args.len() as i32
    }
    pub fn set_font_size(&mut self, font_size: f32) {
        self.font_size = font_size;
    }
    pub fn comment_offset(&self) -> i32 {
        self.comment_offset
    }

    /// `CContext::Reset`.
    fn reset_context(&mut self) {
        self.last_cursor_offset = 0;
        self.cursor_arg_index = -1;
        self.current_setting = None;
        self.current_args.clear();
        self.command.clear();
        self.current_completion_index = -1;
        self.dropdown_context.selected = -1;
        self.dropdown_context.shortcut_used = false;
        self.dropdown_context.mouse_pressed_inside = false;
        self.dropdown_context.visible = false;
        self.dropdown_context.should_hide = false;
        self.comment_offset = -1;

        self.clear_error();
    }

    /// `Reset` (`CContextWithInput::Reset` for a context with an input).
    pub fn reset(&mut self) {
        self.reset_context();
        if self.has_line_input {
            self.command_input.clear();
            self.command_selected_index = 0;
        }
    }

    /// `InputString`.
    fn input_string(&self) -> String {
        if self.has_line_input {
            self.command_input.string().to_string()
        } else {
            String::new()
        }
    }

    /// `Update`. `width(text, font_size)` is `TextRender()->TextWidth`.
    pub fn update(
        &mut self,
        backend: &MapSettingsBackend,
        width: &mut dyn FnMut(&[u8], f32) -> f32,
    ) {
        let s = self.input_string();
        self.update_from_string(backend, &s, width);
    }

    /// `UpdateFromString`.
    pub fn update_from_string(
        &mut self,
        backend: &MapSettingsBackend,
        s: &str,
        width: &mut dyn FnMut(&[u8], f32) -> f32,
    ) {
        // This is the main method that does all the argument parsing and validating.
        // It fills pretty much all the context values, the arguments, their position,
        // if they are valid or not, etc.

        self.current_setting = None;
        self.current_args.clear();
        self.comment_offset = -1;

        // Check for comment
        let bytes = s.as_bytes();
        let mut in_string = false;
        let mut is_escaping = false;
        for (i, &c) in bytes.iter().enumerate() {
            if c == 0 {
                break;
            }
            if is_escaping {
                is_escaping = false;
            } else if c == b'"' {
                in_string = !in_string;
            } else if in_string && c == b'\\' {
                // escape sequences
                is_escaping = true;
            }

            if !in_string && c == b'#' {
                // Found comment
                self.comment_offset = i as i32;
                break;
            }
        }

        if self.comment_offset == 0 {
            return;
        }

        // End command at start of comment, if any
        let size = if self.comment_offset != -1 {
            self.comment_offset as usize + 1
        } else {
            256
        };
        let input = cstr::copy_trunc(bytes, size);

        // Get the command/setting
        let mut i = 0;
        while i < input.len() && input[i] != b' ' {
            i += 1;
        }
        self.command =
            String::from_utf8_lossy(&cstr::copy_trunc(&input[..i], (i + 1).min(128))).into_owned();

        // Get the command if it is a recognized one
        self.current_setting = backend
            .settings
            .iter()
            .position(|setting| eq_nocase(&self.command, setting.name));

        // Parse args
        self.parse_args(backend, &input, i, width);
    }

    /// `ParseArgs`.
    fn parse_args(
        &mut self,
        backend: &MapSettingsBackend,
        input: &[u8],
        start: usize,
        width: &mut dyn FnMut(&[u8], f32) -> f32,
    ) {
        // This method parses the arguments of the current command, starting at pStr

        self.clear_error();

        let at = |i: usize| input.get(i).copied().unwrap_or(0);
        let mut it = start;

        if at(it) == 0 {
            return; // No arguments
        }

        // Simple validation of string. Checks that it does not contain unescaped " in the middle of it.
        let validate_str = |s: &[u8]| -> bool {
            let mut is_escape = false;
            for &c in s {
                if c == b'"' && !is_escape {
                    return false;
                }
                if c == b'\\' && !is_escape {
                    is_escape = true;
                } else if is_escape {
                    is_escape = false;
                }
            }
            true
        };

        let command_arg_count = self
            .current_setting
            .map_or(0, |s| backend.parsed_command_args[s].len() as i32);
        let mut arg_index = 0;

        // Also keep track of the visual X position of each argument within the input
        let mut pos_x = 0.0;
        let font_size = self.font_size;
        let ww = if self.has_line_input {
            width(b" ", font_size)
        } else {
            0.0
        };
        if self.has_line_input {
            pos_x += width(self.command.as_bytes(), font_size);
        }

        // Parsing beings
        while at(it) != 0 {
            let mut error = ParseErrorType::None;
            it += 1; // Skip whitespace
            pos_x += ww; // Add whitespace width

            // Insert argument here
            let ch = at(it);
            let arg_start = it;
            // NextArg: get contents and go to next argument position
            let mut length;
            let valid;
            if at(it) == b'"' {
                it += 1;
                let mut v = true;
                let mut is_escape = false;
                loop {
                    if at(it) == b'"' && !is_escape {
                        break;
                    } else if at(it) == 0 {
                        v = false;
                        break;
                    }

                    if at(it) == b'\\' && !is_escape {
                        is_escape = true;
                    } else if is_escape {
                        is_escape = false;
                    }

                    it += 1;
                }
                if at(it) == 0 {
                    // unterminated: the end lies past the terminator
                    length = it + 1 - arg_start;
                    valid = false;
                } else {
                    it += 1;
                    let end = it;
                    it = cstr::skip_to_whitespace(input, it);

                    // Make sure there are no other characters at the end, otherwise the string is invalid.
                    // E.g. "abcd"ef is invalid
                    valid = v && it == end;
                    length = end - arg_start;
                }
            } else {
                it = cstr::skip_to_whitespace(input, it);
                length = it - arg_start;
                valid = true;
            }
            let offset = arg_start;

            // Add new argument, copy the argument contents
            let value_end = (arg_start + length).min(input.len());
            let mut new_arg = CurrentSettingArg {
                // Fill argument value, with a maximum length of 256
                value: String::from_utf8_lossy(&cstr::copy_trunc(
                    &input[arg_start..value_end],
                    256usize.min(length + 1),
                ))
                .into_owned(),
                ..Default::default()
            };

            // Validate argument from the parsed argument of the current setting.
            // If current setting is not valid, then there are no arguments which results in an error.

            let mut type_ = b'u'; // u = unknown
            if arg_index < command_arg_count {
                let arg =
                    &backend.parsed_command_args[self.current_setting.unwrap()][arg_index as usize];
                if arg.type_ == b'r' {
                    // Rest of string, should add all the string if there was no quotes
                    // Otherwise, only get the contents in the quotes, and consider content after that as other arguments
                    if ch != b'"' {
                        while at(it) != 0 {
                            it += 1;
                        }
                        length = it - arg_start;
                        new_arg.value = String::from_utf8_lossy(&input[arg_start..it]).into_owned();
                    }

                    if !valid {
                        error = ParseErrorType::InvalidValue;
                    }
                } else if arg.type_ == b'i' {
                    // Validate int
                    if cstr::str_toint(new_arg.value.as_bytes()).is_none() {
                        error = ParseErrorType::InvalidValue;
                    }
                } else if arg.type_ == b'f' {
                    // Validate float
                    if cstr::str_tofloat(new_arg.value.as_bytes()).is_none() {
                        error = ParseErrorType::InvalidValue;
                    }
                } else if arg.type_ == b's' {
                    // Validate string
                    if !valid || (ch != b'"' && !validate_str(new_arg.value.as_bytes())) {
                        error = ParseErrorType::InvalidValue;
                    }
                }

                // Extended argument validation:
                //   for int settings it checks that the value is in range
                //   for command settings, it checks that the value is one of the possible values if there are any
                let result = self.validate_arg(backend, arg_index, &new_arg.value);
                if length != 0 && error == ParseErrorType::None && result != ValidationResult::Valid
                {
                    error = match result {
                        // Invalid argument value (invalid int, invalid float)
                        ValidationResult::Error => ParseErrorType::InvalidValue,
                        // Unknown argument value
                        ValidationResult::Unknown => ParseErrorType::UnknownValue,
                        // Incomplete argument in case of possible values
                        ValidationResult::Incomplete => ParseErrorType::Incomplete,
                        // Out of range argument value in case of int settings
                        ValidationResult::OutOfRange => ParseErrorType::OutOfRange,
                        ValidationResult::Valid => ParseErrorType::Unknown,
                    };
                }

                type_ = arg.type_;
            } else {
                // Error: too many arguments if no comment after
                if self.comment_offset == -1 {
                    error = ParseErrorType::TooManyArgs;
                } else {
                    // Otherwise, check if there are any arguments left between this argument and the comment
                    let sub = cstr::skip_whitespaces(input, arg_start);
                    if at(sub) != 0 {
                        // If there aren't only spaces between the last argument and the comment, then this is an error
                        error = ParseErrorType::TooManyArgs;
                    } else {
                        // If there are, then just exit the loop to avoid getting an error
                        break;
                    }
                }
            }

            // Fill argument information
            new_arg.x = pos_x;
            new_arg.start = offset;
            new_arg.end = offset + length;
            new_arg.error = error != ParseErrorType::None
                || length == 0
                || self.error.type_ != ParseErrorType::None;
            new_arg.expected_type = type_;
            self.current_args.push(new_arg);

            // Check error and fill the error field with different messages
            match error {
                ParseErrorType::InvalidValue
                | ParseErrorType::UnknownValue
                | ParseErrorType::OutOfRange
                | ParseErrorType::Incomplete => {
                    // Only keep first error
                    if self.error.message.is_empty() {
                        let error_arg_index = self.current_args.len() as i32 - 1;
                        let error_arg = self.current_args.last().unwrap();
                        let setting = self.current_setting.unwrap();
                        let setting_arg = &backend.parsed_command_args[setting][arg_index as usize];
                        let formatted = format_display_value(&error_arg.value);

                        let message = if error == ParseErrorType::OutOfRange {
                            let (min, max) = match backend.settings[setting].kind {
                                MapSettingKind::Int { min, max, .. } => (min, max),
                                MapSettingKind::Command { .. } => (0, 0),
                            };
                            format!(
                                "Invalid argument value: {formatted} at position {} for argument '{}': out of range [{min}, {max}]",
                                error_arg.start as i32, setting_arg.name
                            )
                        } else {
                            let name = match error {
                                ParseErrorType::InvalidValue => "Invalid",
                                ParseErrorType::UnknownValue => "Unknown",
                                _ => "Incomplete",
                            };
                            format!(
                                "{name} argument value: {formatted} at position {} for argument '{}'",
                                error_arg.start as i32, setting_arg.name
                            )
                        };
                        self.error.message = cstr::copy_trunc_str(&message, 256);
                        self.error.arg_index = error_arg_index;
                        self.error.type_ = error;
                    }
                }
                ParseErrorType::TooManyArgs => {
                    // Only keep first error
                    if self.error.message.is_empty() {
                        if self.current_setting.is_some() {
                            self.error.message = "Too many arguments".to_owned();
                            self.error.arg_index = arg_index;
                            break;
                        } else {
                            let formatted = format_display_value(&self.command);
                            self.error.message = cstr::copy_trunc_str(
                                &format!("Unknown server setting: {formatted}"),
                                256,
                            );
                            self.error.arg_index = -1;
                            break;
                        }
                    }
                }
                _ => {}
            }

            // Advance argument position
            if self.has_line_input {
                let end = (arg_start + length).min(input.len());
                pos_x += width(&input[arg_start..end], font_size);
            }
            arg_index += 1;
        }
    }

    /// `ClearError`.
    fn clear_error(&mut self) {
        self.error.message.clear();
        self.error.type_ = ParseErrorType::None;
    }

    /// `UpdateCursor`.
    pub fn update_cursor(&mut self, backend: &MapSettingsBackend, force: bool) -> bool {
        // This method updates the cursor offset in this class from
        // the cursor offset of the line input.
        // It also updates the argument index where the cursor is at
        // and the possible values matches if the argument index changes.
        // Returns true in case the cursor changed position

        if !self.has_line_input {
            return false;
        }

        let offset = self.command_input.cursor_offset();
        if offset == self.last_cursor_offset && !force {
            return false;
        }

        self.last_cursor_offset = offset;
        let new_arg;

        // Update current argument under cursor
        if self.comment_offset != -1 && offset >= self.comment_offset as usize {
            new_arg = self.current_args.len() as i32;
        } else {
            new_arg = self
                .current_args
                .iter()
                .rposition(|a| offset >= a.start)
                .map_or(-1, |i| i as i32);
        }

        let should_update = new_arg != self.cursor_arg_index;
        self.cursor_arg_index = new_arg;

        // Do not show error if current argument is incomplete, as we are editing it
        if offset == self.command_input.len()
            && !self.error.message.is_empty()
            && self.error.arg_index == self.cursor_arg_index
            && self.error.type_ == ParseErrorType::Incomplete
        {
            self.clear_error();
        }

        if self.dropdown_context.selected == -1 || should_update || force {
            // Update possible commands from cursor
            self.update_possible_matches(backend);
        }

        true
    }

    /// `ValidateArg`.
    fn validate_arg(
        &self,
        backend: &MapSettingsBackend,
        index: i32,
        arg: &str,
    ) -> ValidationResult {
        let Some(setting) = self.current_setting else {
            return ValidationResult::Error;
        };

        // Check if this argument is valid against current argument
        match backend.settings[setting].kind {
            MapSettingKind::Int { min, max, .. } => {
                if index > 0 {
                    return ValidationResult::Error;
                }

                // Try parse the integer
                let Some(value) = cstr::str_toint(arg.as_bytes()) else {
                    return ValidationResult::Error;
                };

                if value >= min && value <= max {
                    ValidationResult::Valid
                } else {
                    ValidationResult::OutOfRange
                }
            }
            MapSettingKind::Command { .. } => {
                let args = &backend.parsed_command_args[setting];
                if index < args.len() as i32
                    && let Some(values) = backend
                        .possible_values_per_command
                        .get(backend.settings[setting].name)
                        .and_then(|v| v.get(&index))
                {
                    // This means that we have possible values for this argument for this setting
                    // In order to validate such arg, we have to check if it matches any of the possible values
                    if values.iter().any(|v| eq_nocase(arg, v)) {
                        return ValidationResult::Valid;
                    }

                    // Here we check if argument is incomplete
                    if values.iter().any(|v| startswith_nocase(v, arg)) {
                        return ValidationResult::Incomplete;
                    }

                    return ValidationResult::Unknown;
                }

                // If we get here, it means there are no possible values for that specific argument.
                // The validation for specific types such as int and floats were done earlier so if we get here
                // we know the argument is valid.
                // String and "rest of string" types are valid by default.
                ValidationResult::Valid
            }
        }
    }

    /// `UpdatePossibleMatches`.
    fn update_possible_matches(&mut self, backend: &MapSettingsBackend) {
        self.possible_matches.clear();
        self.dropdown_context.selected = -1;

        if self.comment_offset == 0
            || (self.command.is_empty() && !self.dropdown_context.shortcut_used)
        {
            return;
        }

        // First case: argument index under cursor is -1 => we're on the command/setting name
        if self.cursor_arg_index == -1 {
            // Use a substring from the start of the input to the cursor offset
            let sub = String::from_utf8_lossy(&cstr::copy_trunc(
                self.command.as_bytes(),
                (self.last_cursor_offset + 1).min(128),
            ))
            .into_owned();

            // Iterate through available map settings and find those which the beginning matches with the command/setting name we are writing
            for (i, setting) in backend.settings.iter().enumerate() {
                if startswith_nocase(setting.name, &sub) {
                    self.possible_matches.push(PossibleValueMatch {
                        value: setting.name,
                        arg_index: self.cursor_arg_index,
                        setting: Some(i),
                    });
                }
            }

            // If there are no matches, then the command is unknown
            if self.possible_matches.is_empty() {
                // Fill the error if we do not allow unknown commands
                let formatted = format_display_value(&self.command);
                self.error.message =
                    cstr::copy_trunc_str(&format!("Unknown server setting: {formatted}"), 256);
                self.error.arg_index = -1;
            }
        } else {
            // Second case: we are on an argument
            let Some(setting) = self.current_setting else {
                // If we are on an argument of an unknown setting, we can't handle it => no possible values, ever.
                return;
            };

            if let MapSettingKind::Command { .. } = backend.settings[setting].kind {
                // Get the parsed arguments for the current setting
                let args = &backend.parsed_command_args[setting];
                // Make sure we are not out of bounds
                if self.cursor_arg_index < args.len() as i32
                    && self.cursor_arg_index < self.current_args.len() as i32
                    && let Some(values) = backend
                        .possible_values_per_command
                        .get(backend.settings[setting].name)
                        .and_then(|v| v.get(&self.cursor_arg_index))
                {
                    let current_arg = &self.current_args[self.cursor_arg_index as usize];
                    let substring_length = self.last_cursor_offset.min(current_arg.end)
                        - current_arg
                            .start
                            .min(self.last_cursor_offset.min(current_arg.end));

                    // Substring based on the cursor position inside that argument
                    let sub = String::from_utf8_lossy(&cstr::copy_trunc(
                        current_arg.value.as_bytes(),
                        (substring_length + 1).min(256),
                    ))
                    .into_owned();

                    for &value in values {
                        if startswith_nocase(value, &sub) {
                            self.possible_matches.push(PossibleValueMatch {
                                value,
                                arg_index: self.cursor_arg_index,
                                setting: None,
                            });
                        }
                    }
                }
            }
            // No possible values for int settings.
        }
    }

    /// `ColorArguments`.
    pub fn color_arguments(&self) -> Vec<TextColorSplit> {
        // Get argument color based on its type
        let argument_color = |type_: u8| match type_ {
            b'u' => ARGUMENT_UNKNOWN_COLOR,
            b's' | b'r' => ARGUMENT_STRING_COLOR,
            b'i' | b'f' => ARGUMENT_NUMBER_COLOR,
            _ => ERROR_COLOR, // Invalid arg type
        };

        let mut splits: Vec<TextColorSplit> = self
            .current_args
            .iter()
            .map(|argument| {
                // Color is based on the error flag and the type of the argument
                let color = if argument.error {
                    ERROR_COLOR
                } else {
                    argument_color(argument.expected_type)
                };
                TextColorSplit::new(
                    argument.start as i32,
                    (argument.end - argument.start) as i32,
                    color,
                )
            })
            .collect();

        if self.has_line_input && !self.command_input.is_empty() {
            if !self.command_is_valid() && self.comment_offset != 0 {
                // If command is invalid, override color splits with red, but not comment
                let error_length = if self.comment_offset == -1 {
                    -1
                } else {
                    self.comment_offset
                };
                splits = vec![TextColorSplit::new(0, error_length, ERROR_COLOR)];
            } else if self.has_error() {
                // If there is an error, then color the wrong part of the input, excluding comment
                let error_length = if self.comment_offset == -1 {
                    -1
                } else {
                    self.comment_offset - self.error_offset() as i32
                };
                splits.push(TextColorSplit::new(
                    self.error_offset() as i32,
                    error_length,
                    ERROR_COLOR,
                ));
            }
            if self.comment_offset != -1 {
                // Color comment if there is one
                splits.push(TextColorSplit::new(self.comment_offset, -1, COMMENT_COLOR));
            }
        }

        splits.sort_by_key(|s| s.char_index);
        splits
    }

    /// `CheckCollision(vSettings, Result)`.
    pub fn check_collision(
        &self,
        backend: &MapSettingsBackend,
        settings: &[EditorMapSetting],
    ) -> (i32, CollisionCheckResult) {
        let input = self.input_string();
        self.check_collision_str(backend, &input, settings)
    }

    /// `CheckCollision(pInputString, vSettings, Result)`.
    pub fn check_collision_str(
        &self,
        backend: &MapSettingsBackend,
        input: &str,
        settings: &[EditorMapSetting],
    ) -> (i32, CollisionCheckResult) {
        // Checks for a collision with the current map settings.
        // A collision is when a setting with the same arguments already exists and that it can't be added multiple times.

        if self.comment_offset == 0 || input.is_empty() {
            // Ignore comments
            return (-1, CollisionCheckResult::Add);
        }

        // For now we split each map setting corresponding to the setting we want to add by spaces
        let split_setting = |s: &str| -> Vec<String> {
            let bytes = s.as_bytes();
            let mut args = Vec::new();
            let mut pos = 0;
            loop {
                let (tok, next) = str_next_token(bytes, pos, b' ', 128);
                let Some(next) = next else { break };
                args.push(String::from_utf8_lossy(&tok).into_owned());
                pos = next;
            }
            args
        };

        // First case: the command is not a valid (recognized) command.
        let Some(setting) = self.current_setting else {
            // If we don't allow unknown commands, then we know there is no collision
            // and the check results in an error.
            if !self.allow_unknown_commands {
                return (-1, CollisionCheckResult::Error);
            }

            // If we get here, it means we allow unknown commands.
            // For them, we need to check if a similar exact command exists or not in the settings list.
            // If it does, then we found a collision, and the result is REPLACE.
            if let Some(i) = settings.iter().position(|s| eq_nocase(&s.command, input)) {
                return (i as i32, CollisionCheckResult::Replace);
            }

            // If nothing was found, then we must ensure that the command, although unknown, is somewhat valid
            // by checking if the command contains a space and that there is at least one non-empty argument.
            let result = match input.find(' ') {
                Some(space) if space + 1 < input.len() => CollisionCheckResult::Add,
                _ => CollisionCheckResult::Error,
            };
            return (-1, result); // No collision
        };

        // Second case: the command is valid.
        let name = backend.settings[setting].name;
        match backend.settings[setting].kind {
            MapSettingKind::Int { .. } => {
                // The integer setting cannot be added multiple times, which means if a collision was found, then the only result we
                // can have is REPLACE.
                let found = settings.iter().position(|s| {
                    // Get the first token before the first space
                    let (tok, _) = str_next_token(s.command.as_bytes(), 0, b' ', 256);
                    cstr::comp_nocase(&tok, name.as_bytes()).is_eq()
                });

                match found {
                    // If nothing was found, then there is no collision and we can add that command to the list
                    None => (-1, CollisionCheckResult::Add),
                    // Otherwise, we can only replace it
                    Some(i) => (i as i32, CollisionCheckResult::Replace),
                }
            }
            MapSettingKind::Command { .. } => {
                // Get matching lines for that command
                let mut line_args: Vec<(i32, Vec<String>)> = Vec::new();
                for (i, s) in settings.iter().enumerate() {
                    // Split this setting into its arguments
                    let mut args = split_setting(&s.command);
                    // Only keep settings that match with the current input setting name
                    if !args.is_empty() && eq_nocase(&args[0], name) {
                        args.remove(0);
                        line_args.push((i as i32, args));
                    }
                }

                let line_arg = |line: &(i32, Vec<String>), index: usize| -> String {
                    line.1.get(index).cloned().unwrap_or_default()
                };

                // Here is the simple algorithm to check for collisions according to argument constraints
                let mut error = false;
                let mut colliding_line_index = -1;
                for arg_index in 0..self.arg_count() {
                    let mut collide = false;
                    let value = &self.current_args[arg_index as usize].value;
                    for line in &line_args {
                        // Check first colliding line
                        if eq_nocase(value, &line_arg(line, arg_index as usize)) {
                            collide = true;
                            colliding_line_index = line.0;
                            error =
                                backend.arg_constraint(name, arg_index) == ArgConstraint::Unique;
                        }
                        if error {
                            break;
                        }
                    }

                    // If we did not collide with any of the lines for that argument, we're good to go
                    // (or if we had an error)
                    if !collide || error {
                        break;
                    }

                    // Otherwise, remove non-colliding args from the list
                    line_args.retain(|line| eq_nocase(value, &line_arg(line, arg_index as usize)));
                }

                // The result is either REPLACE when we found a collision, or ADD
                if error {
                    (colliding_line_index, CollisionCheckResult::Replace)
                } else {
                    (-1, CollisionCheckResult::Add)
                }
            }
        }
    }

    /// `Valid`.
    pub fn valid(&self, backend: &MapSettingsBackend) -> bool {
        // We don't need to check whether a command is valid if we allow unknown commands
        if self.allow_unknown_commands {
            return true;
        }

        if self.comment_offset == 0 || self.command.is_empty() {
            return true; // A "comment" setting is considered valid.
        }

        // Check if command is valid
        match self.current_setting {
            Some(setting) => {
                // Check if all arguments are valid
                if self.current_args.iter().any(|a| a.error) {
                    return false;
                }

                // Check that we have the same number of arguments
                self.current_args.len() == backend.parsed_command_args[setting].len()
            }
            None => false,
        }
    }

    /// `GetCommandHelpText`.
    pub fn command_help_text(&self, backend: &MapSettingsBackend) -> Option<&'static str> {
        self.current_setting.map(|s| backend.settings[s].help)
    }
}

// ---------------------------------------------------------------------------
// CEditorCommandAction

/// `CEditorCommandAction::EType`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CommandActionType {
    Delete,
    Add,
    Edit,
    MoveUp,
    MoveDown,
}

/// `CEditorCommandAction`. Its `m_pSelectedCommandIndex` is always the
/// map's command context's selected index.
pub struct EditorCommandAction {
    type_: CommandActionType,
    command_index: i32,
    previous_command: String,
    current_command: String,
    display_text: String,
}

impl EditorCommandAction {
    pub fn new(
        type_: CommandActionType,
        command_index: i32,
        previous_command: Option<&str>,
        current_command: Option<&str>,
    ) -> Self {
        let display_text = match type_ {
            CommandActionType::Add => "Add command".to_owned(),
            CommandActionType::Edit => format!("Edit command {command_index}"),
            CommandActionType::Delete => format!("Delete command {command_index}"),
            CommandActionType::MoveUp => format!("Move command {command_index} up"),
            CommandActionType::MoveDown => format!("Move command {command_index} down"),
        };
        EditorCommandAction {
            type_,
            command_index,
            previous_command: previous_command.unwrap_or_default().to_owned(),
            current_command: current_command.unwrap_or_default().to_owned(),
            display_text: display(display_text),
        }
    }
}

impl EditorAction for EditorCommandAction {
    fn undo(&mut self, ed: &mut Editor) {
        let m = ed.map_mut();
        let i = self.command_index as usize;
        let selected = match self.type_ {
            CommandActionType::Delete => {
                m.settings
                    .insert(i, EditorMapSetting::new(&self.previous_command));
                self.command_index
            }
            CommandActionType::Add => {
                m.settings.remove(i);
                m.settings.len() as i32 - 1
            }
            CommandActionType::Edit => {
                m.settings[i].command = cstr::copy_trunc_str(&self.previous_command, 256);
                self.command_index
            }
            CommandActionType::MoveDown => {
                m.settings.swap(i, i + 1);
                self.command_index
            }
            CommandActionType::MoveUp => {
                m.settings.swap(i, i - 1);
                self.command_index
            }
        };
        m.ed.map_settings_context.command_selected_index = selected;
    }
    fn redo(&mut self, ed: &mut Editor) {
        let m = ed.map_mut();
        let i = self.command_index as usize;
        let selected = match self.type_ {
            CommandActionType::Delete => {
                m.settings.remove(i);
                m.settings.len() as i32 - 1
            }
            CommandActionType::Add => {
                m.settings
                    .insert(i, EditorMapSetting::new(&self.previous_command));
                self.command_index
            }
            CommandActionType::Edit => {
                m.settings[i].command = cstr::copy_trunc_str(&self.current_command, 256);
                self.command_index
            }
            CommandActionType::MoveDown => {
                m.settings.swap(i, i + 1);
                self.command_index
            }
            CommandActionType::MoveUp => {
                m.settings.swap(i, i - 1);
                self.command_index
            }
        };
        m.ed.map_settings_context.command_selected_index = selected;
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

// ---------------------------------------------------------------------------
// UI

/// Which context `DoMapSettingsEditBox` works on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsContextKind {
    /// `Map()->m_MapSettingsCommandContext`.
    Map,
    /// The `static s_Context` of `RenderMapSettingsErrorDialog`.
    ErrorDialog,
}

/// The statics of `RenderMapSettingsErrorDialog`.
pub struct MapSettingsErrorDialogState {
    pub context: MapSettingsContext,
    pub scroll_region: ScrollRegion,
    pub fixing_command_index: i32,
}

impl Default for MapSettingsErrorDialogState {
    fn default() -> Self {
        MapSettingsErrorDialogState {
            context: MapSettingsContext::new(true),
            scroll_region: ScrollRegion::default(),
            fixing_command_index: -1,
        }
    }
}

fn text_width(ui: &mut UiCtx<'_>, size: f32, text: &[u8]) -> f32 {
    let s = String::from_utf8_lossy(text);
    ui.text.text_width(ui.gfx, size, &s, None, -1.0, 0)
}

impl Editor {
    /// The context and the backend.
    fn settings_ctx(
        &mut self,
        kind: SettingsContextKind,
    ) -> (&mut MapSettingsContext, &MapSettingsBackend) {
        let ctx = match kind {
            SettingsContextKind::Map => &mut self.maps[self.selected_map].ed.map_settings_context,
            SettingsContextKind::ErrorDialog => &mut self.map_settings_error.context,
        };
        (ctx, &self.map_settings_backend)
    }

    /// `Context.Update()`.
    fn settings_ctx_update(&mut self, ui: &mut UiCtx<'_>, kind: SettingsContextKind) {
        let (ctx, backend) = self.settings_ctx(kind);
        ctx.update(backend, &mut |t, size| text_width(ui, size, t));
    }

    /// `Context.UpdateCursor(Force)`.
    fn settings_ctx_update_cursor(&mut self, kind: SettingsContextKind, force: bool) -> bool {
        let (ctx, backend) = self.settings_ctx(kind);
        ctx.update_cursor(backend, force)
    }

    /// `CMapSettingsBackend::OnMapLoad`.
    pub(crate) fn map_settings_backend_on_map_load(&mut self) {
        let settings = self.map().settings.clone();
        if self.map_settings_backend.on_map_load(&settings) {
            self.dialog = DIALOG_MAPSETTINGS_ERROR;
        }
    }

    /// `RenderServerSettingsEditor`.
    pub(crate) fn render_server_settings_editor(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        show_server_settings_editor_last: bool,
    ) {
        use SettingsContextKind::Map as K;
        let mut view = view;

        {
            let active = {
                let ctx = &self.map().ed.map_settings_context;
                !ctx.dropdown_context.list_box.active()
            } && self.dialog == DIALOG_NONE
                && !ui.is_popup_open();
            self.map_mut()
                .ed
                .map_settings_context
                .list_box
                .set_active(active);
        }

        let got_selection = |ed: &Editor| {
            let ctx = &ed.map().ed.map_settings_context;
            ctx.list_box.active()
                && ctx.command_selected_index >= 0
                && (ctx.command_selected_index as usize) < ed.map().settings.len()
        };
        let mut got = got_selection(self);
        // Use the context to validate the input
        let current_input_valid = {
            let (ctx, backend) = self.settings_ctx(K);
            ctx.valid(backend)
        };

        let (mut drag_bar, _) = view.h_split_top(22.0);
        drag_bar.y -= 2.0;
        drag_bar.w += 2.0;
        drag_bar.h += 4.0;
        let mut split = self.extra_editor_splits[ExtraEditor::ServerSettings as usize];
        self.do_editor_drag_bar(ui, view, &drag_bar, DragSide::Top, &mut split, 100.0, 400.0);
        self.extra_editor_splits[ExtraEditor::ServerSettings as usize] = split;
        let tool_bar;
        (tool_bar, view) = view.h_split_top(20.0);
        let (_, list) = view.h_split_top(2.0);
        let mut tool_bar = tool_bar.h_margin(2.0);
        let mut button;

        let input = self.map().ed.map_settings_context.command_input.clone();
        let selected = |ed: &Editor| ed.map().ed.map_settings_context.command_selected_index;

        // delete button
        (tool_bar, button) = tool_bar.v_split_right(25.0);
        (tool_bar, _) = tool_bar.v_split_right(5.0);
        if self.do_button_font_icon(
            ui,
            sid("RenderServerSettingsEditor::s_DeleteButton"),
            renet_ui::font_icon::TRASH,
            if got { 0 } else { -1 },
            &button,
            BUTTONFLAG_LEFT,
            Some("[Delete] Delete the selected command from the command list."),
            Corners::ALL,
            9.0,
        ) != 0
            || (got
                && LineInput::active_input().is_none()
                && self.dialog == DIALOG_NONE
                && ui.consume_hotkey(renet_ui::HOTKEY_DELETE))
        {
            let sel = selected(self);
            let command = self.map().settings[sel as usize].command.clone();
            self.record_action(
                HistoryType::ServerSettings,
                Box::new(EditorCommandAction::new(
                    CommandActionType::Delete,
                    sel,
                    Some(&command),
                    None,
                )),
            );

            let m = self.map_mut();
            m.settings.remove(sel as usize);
            let ctx = &mut m.ed.map_settings_context;
            if ctx.command_selected_index >= m.settings.len() as i32 {
                ctx.command_selected_index = m.settings.len() as i32 - 1;
            }
            if ctx.command_selected_index >= 0 {
                ctx.command_input
                    .set(&m.settings[ctx.command_selected_index as usize].command);
            } else {
                ctx.command_input.clear();
            }
            m.on_modify();
            self.settings_ctx_update(ui, K);
            self.map_mut()
                .ed
                .map_settings_context
                .list_box
                .scroll_to_selected();
        }

        // move down button
        (tool_bar, button) = tool_bar.v_split_right(25.0);
        let can_move_down = got && selected(self) < self.map().settings.len() as i32 - 1;
        if self.do_button_font_icon(
            ui,
            sid("RenderServerSettingsEditor::s_DownButton"),
            renet_ui::font_icon::SORT_DOWN,
            if can_move_down { 0 } else { -1 },
            &button,
            BUTTONFLAG_LEFT,
            Some("[Alt+Down] Move the selected command down."),
            Corners::R,
            11.0,
        ) != 0
            || (can_move_down
                && ui.input.alt_is_pressed()
                && ui.consume_hotkey(renet_ui::HOTKEY_DOWN))
        {
            let sel = selected(self);
            self.record_action(
                HistoryType::ServerSettings,
                Box::new(EditorCommandAction::new(
                    CommandActionType::MoveDown,
                    sel,
                    None,
                    None,
                )),
            );

            let m = self.map_mut();
            m.settings.swap(sel as usize, sel as usize + 1);
            m.ed.map_settings_context.command_selected_index += 1;
            m.on_modify();
            m.ed.map_settings_context.list_box.scroll_to_selected();
        }

        // move up button
        (tool_bar, button) = tool_bar.v_split_right(25.0);
        (tool_bar, _) = tool_bar.v_split_right(5.0);
        let can_move_up = got && selected(self) > 0;
        if self.do_button_font_icon(
            ui,
            sid("RenderServerSettingsEditor::s_UpButton"),
            renet_ui::font_icon::SORT_UP,
            if can_move_up { 0 } else { -1 },
            &button,
            BUTTONFLAG_LEFT,
            Some("[Alt+Up] Move the selected command up."),
            Corners::L,
            11.0,
        ) != 0
            || (can_move_up && ui.input.alt_is_pressed() && ui.consume_hotkey(renet_ui::HOTKEY_UP))
        {
            let sel = selected(self);
            self.record_action(
                HistoryType::ServerSettings,
                Box::new(EditorCommandAction::new(
                    CommandActionType::MoveUp,
                    sel,
                    None,
                    None,
                )),
            );

            let m = self.map_mut();
            m.settings.swap(sel as usize, sel as usize - 1);
            m.ed.map_settings_context.command_selected_index -= 1;
            m.on_modify();
            m.ed.map_settings_context.list_box.scroll_to_selected();
        }

        // redo button
        (tool_bar, button) = tool_bar.v_split_right(25.0);
        let can_redo = self.map().history.server_settings.can_redo();
        if self.do_button_font_icon(
            ui,
            sid("RenderServerSettingsEditor::s_RedoButton"),
            renet_ui::font_icon::REDO,
            if can_redo { 0 } else { -1 },
            &button,
            BUTTONFLAG_LEFT,
            Some("[Ctrl+Y] Redo the last command edit."),
            Corners::R,
            11.0,
        ) != 0
        {
            self.history_redo(HistoryType::ServerSettings);
        }

        // undo button
        (tool_bar, button) = tool_bar.v_split_right(25.0);
        (tool_bar, _) = tool_bar.v_split_right(5.0);
        let can_undo = self.map().history.server_settings.can_undo();
        if self.do_button_font_icon(
            ui,
            sid("RenderServerSettingsEditor::s_UndoButton"),
            renet_ui::font_icon::UNDO,
            if can_undo { 0 } else { -1 },
            &button,
            BUTTONFLAG_LEFT,
            Some("[Ctrl+Z] Undo the last command edit."),
            Corners::L,
            11.0,
        ) != 0
        {
            self.history_undo(HistoryType::ServerSettings);
        }

        got = got_selection(self);

        let mut colliding_command_index = -1;
        let mut check_result = CollisionCheckResult::Error;
        if current_input_valid {
            let settings = self.map().settings.clone();
            let (ctx, backend) = self.settings_ctx(K);
            (colliding_command_index, check_result) = ctx.check_collision(backend, &settings);
        }

        // update button
        (tool_bar, button) = tool_bar.v_split_right(25.0);
        let can_add = check_result == CollisionCheckResult::Add;
        let can_replace = check_result == CollisionCheckResult::Replace;

        let can_update = got
            && current_input_valid
            && self.map().settings[selected(self) as usize].command != *input.string();

        if self.do_button_font_icon(
            ui,
            sid("RenderServerSettingsEditor::s_UpdateButton"),
            renet_ui::font_icon::PENCIL,
            if can_update { 0 } else { -1 },
            &button,
            BUTTONFLAG_LEFT,
            Some("[Alt+Enter] Update the selected command based on the entered value."),
            Corners::R,
            9.0,
        ) != 0
            || (can_update
                && ui.input.alt_is_pressed()
                && self.dialog == DIALOG_NONE
                && input.is_active()
                && ui.consume_hotkey(renet_ui::HOTKEY_ENTER))
        {
            let input_str = input.string().to_string();
            let sel = selected(self);
            if colliding_command_index == -1 {
                let found = self
                    .map()
                    .settings
                    .iter()
                    .enumerate()
                    .position(|(i, s)| i as i32 != sel && s.command == input_str);
                if let Some(i) = found {
                    let command = self.map().settings[sel as usize].command.clone();
                    self.record_action(
                        HistoryType::ServerSettings,
                        Box::new(EditorCommandAction::new(
                            CommandActionType::Delete,
                            sel,
                            Some(&command),
                            None,
                        )),
                    );
                    let m = self.map_mut();
                    m.settings.remove(sel as usize);
                    m.ed.map_settings_context.command_selected_index = if i as i32 > sel {
                        i as i32 - 1
                    } else {
                        i as i32
                    };
                } else {
                    self.edit_selected_command(&input_str);
                }
            } else if sel == colliding_command_index {
                // If we are editing the currently collinding line, then we can just call EDIT on it
                self.edit_selected_command(&input_str);
            } else {
                // If not, then editing the current selected line will result in the deletion of the colliding line, and the editing of the selected line
                let text = format!("Delete command {colliding_command_index}; Edit command {sel}");

                self.begin_bulk(HistoryType::ServerSettings);
                // Delete the colliding command
                let command = self.map().settings[colliding_command_index as usize]
                    .command
                    .clone();
                self.record_action(
                    HistoryType::ServerSettings,
                    Box::new(EditorCommandAction::new(
                        CommandActionType::Delete,
                        colliding_command_index,
                        Some(&command),
                        None,
                    )),
                );
                let m = self.map_mut();
                m.settings.remove(colliding_command_index as usize);
                // Edit the selected command
                let ctx = &mut m.ed.map_settings_context;
                if ctx.command_selected_index > colliding_command_index {
                    ctx.command_selected_index -= 1;
                }
                self.edit_selected_command(&input_str);

                self.end_bulk(HistoryType::ServerSettings, Some(&text));
            }

            self.after_settings_commit(ui, &input);
        }

        // add button
        (tool_bar, button) = tool_bar.v_split_right(25.0);
        (tool_bar, _) = tool_bar.v_split_right(100.0);

        if self.do_button_font_icon(
            ui,
            sid("RenderServerSettingsEditor::s_AddButton"),
            if can_replace {
                renet_ui::font_icon::ARROWS_ROTATE
            } else {
                renet_ui::font_icon::PLUS
            },
            if can_add || can_replace { 0 } else { -1 },
            &button,
            BUTTONFLAG_LEFT,
            Some(if can_replace {
                "[Enter] Replace the corresponding command in the command list."
            } else {
                "[Enter] Add a command to the command list."
            }),
            Corners::L,
            10.0,
        ) != 0
            || ((can_add || can_replace)
                && !ui.input.alt_is_pressed()
                && self.dialog == DIALOG_NONE
                && input.is_active()
                && ui.consume_hotkey(renet_ui::HOTKEY_ENTER))
        {
            let input_str = input.string().to_string();
            if can_replace {
                assert!(colliding_command_index != -1, "Could not replace command");
                self.map_mut()
                    .ed
                    .map_settings_context
                    .command_selected_index = colliding_command_index;
                self.edit_selected_command(&input_str);
            } else if can_add {
                let m = self.map_mut();
                m.settings.push(EditorMapSetting::new(&input_str));
                let sel = m.settings.len() as i32 - 1;
                m.ed.map_settings_context.command_selected_index = sel;
                let command = m.settings[sel as usize].command.clone();
                self.record_action(
                    HistoryType::ServerSettings,
                    Box::new(EditorCommandAction::new(
                        CommandActionType::Add,
                        sel,
                        Some(&command),
                        None,
                    )),
                );
            }

            self.after_settings_commit(ui, &input);
        }

        // command input (use remaining toolbar width)
        if !show_server_settings_editor_last {
            // Just activated
            ui.set_active_item(Some(input.id()));
        }
        input.set_empty_text(Some("Command"));

        ui.text.set_text_color(DEFAULT_TEXT_COLOR);

        // command list
        {
            let m = &mut self.maps[self.selected_map];
            let settings = &m.settings;
            let ctx = &mut m.ed.map_settings_context;
            let sel = ctx.command_selected_index;
            ctx.list_box.do_start(
                ui,
                15.0,
                settings.len() as i32,
                1,
                3,
                sel,
                Some(&list),
                true,
                Corners::ALL,
                false,
            );

            for (i, setting) in settings.iter().enumerate() {
                let item = ctx.list_box.do_next_item(
                    ui,
                    UiId::of(setting),
                    sel >= 0 && sel as usize == i,
                    5.0,
                );
                if !item.visible {
                    continue;
                }

                let label = item.rect.v_margin(5.0);
                let props = LabelProperties {
                    max_width: label.w,
                    ellipsis_at_end: true,
                    ..Default::default()
                };
                ui.do_label(&label, &setting.command, 10.0, TEXTALIGN_ML, &props);
            }
        }

        let new_selected = self.map_mut().ed.map_settings_context.list_box.do_end(ui);
        let (sel, was_selected) = {
            let ctx = &self.map().ed.map_settings_context;
            (ctx.command_selected_index, ctx.list_box.was_item_selected())
        };
        if sel != new_selected || was_selected {
            self.map_mut()
                .ed
                .map_settings_context
                .command_selected_index = new_selected;
            // Allow ctrl+click to only change selection
            if input.is_empty() || !ui.input.modifier_is_pressed() {
                let command = self.map().settings[new_selected as usize].command.clone();
                input.set(&command);
                self.settings_ctx_update(ui, K);
                self.settings_ctx_update_cursor(K, true);
            }
            self.map_mut()
                .ed
                .map_settings_context
                .dropdown_context
                .should_hide = true;
            ui.set_active_item(Some(input.id()));
        }

        // Map setting input
        self.do_map_settings_edit_box(ui, K, &tool_bar, FONT_SIZE, list.h);
    }

    /// The `EDIT` of the selected command with the input.
    fn edit_selected_command(&mut self, command: &str) {
        let sel = self.map().ed.map_settings_context.command_selected_index;
        let previous = self.map().settings[sel as usize].command.clone();
        self.record_action(
            HistoryType::ServerSettings,
            Box::new(EditorCommandAction::new(
                CommandActionType::Edit,
                sel,
                Some(&previous),
                Some(command),
            )),
        );
        self.map_mut().settings[sel as usize].command = cstr::copy_trunc_str(command, 256);
    }

    /// The end of the update and add buttons.
    fn after_settings_commit(&mut self, ui: &mut UiCtx<'_>, input: &LineInput) {
        let m = self.map_mut();
        m.on_modify();
        let ctx = &mut m.ed.map_settings_context;
        ctx.list_box.scroll_to_selected();
        ctx.command_input.clear();
        ctx.reset(); // Reset context
        ui.set_active_item(Some(input.id()));
    }

    /// `DoMapSettingsEditBox`.
    pub(crate) fn do_map_settings_edit_box(
        &mut self,
        ui: &mut UiCtx<'_>,
        kind: SettingsContextKind,
        rect: &UiRect,
        font_size: f32,
        dropdown_max_height: f32,
    ) {
        // Main method to do the full featured map settings edit box
        let line_input = self.settings_ctx(kind).0.command_input.clone();
        self.settings_ctx(kind).0.set_font_size(font_size);

        // Small utility to render a floating part above the input rect.
        // Use to display either the error or the current argument name
        const PART_MARGIN: f32 = 4.0;
        let render_floating_part = |ui: &mut UiCtx<'_>, input_rect: &UiRect, x: f32, s: &str| {
            let background = UiRect::new(
                x - PART_MARGIN,
                input_rect.y - input_rect.h - 6.0,
                text_width(ui, font_size, s.as_bytes()) + 2.0 * PART_MARGIN,
                input_rect.h,
            );
            background.draw(
                ui.gfx,
                ColorRgba::new(0.0, 0.0, 0.0, 0.9),
                Corners::ALL,
                3.0,
            );

            let (_, label) = background.v_split_left(PART_MARGIN);
            ui.text.set_text_color(ColorRgba::new(0.8, 0.8, 0.8, 1.0));
            ui.label(&label, s, font_size, TEXTALIGN_ML);
            ui.text.set_text_color(DEFAULT_TEXT_COLOR);
        };

        // If we have a valid command, display the help in the tooltip
        if self.settings_ctx(kind).0.command_is_valid()
            && line_input.is_active()
            && ui.hot_item().is_none()
        {
            let (ctx, backend) = self.settings_ctx(kind);
            let help = ctx.command_help_text(backend).unwrap_or_default();
            self.tooltip = cstr::copy_trunc_str(help, 256);
            self.tooltip.push('.');
            self.tooltip = cstr::copy_trunc_str(&self.tooltip, 256);
        }

        let (tool_bar, button) = rect.v_split_right(rect.h);

        // Do the unknown command toggle button
        let allow_unknown = self.settings_ctx(kind).0.allow_unknown_commands;
        let toggle_id = UiId::of(&self.settings_ctx(kind).0.allow_unknown_commands);
        if self.do_button_font_icon(
            ui,
            toggle_id,
            renet_ui::font_icon::QUESTION,
            i32::from(allow_unknown),
            &button,
            BUTTONFLAG_LEFT,
            Some("Disallow/allow unknown or invalid commands."),
            Corners::R,
            10.0,
        ) != 0
        {
            let ctx = self.settings_ctx(kind).0;
            ctx.allow_unknown_commands = !ctx.allow_unknown_commands;
            self.settings_ctx_update(ui, kind);
        }

        // Color the arguments
        let color_splits = self.settings_ctx(kind).0.color_arguments();

        // Do and render clearable edit box with the colors
        if self.do_clearable_edit_box(
            ui,
            &line_input,
            &tool_bar,
            font_size,
            Corners::L,
            Some("Enter a server setting. Press ctrl+space to show available settings."),
            &color_splits,
        ) {
            // Update the context when contents change
            self.settings_ctx_update(ui, kind);
            self.settings_ctx(kind).0.dropdown_context.should_hide = false;
        }

        // Update/track the cursor
        if self.settings_ctx_update_cursor(kind, false) {
            self.settings_ctx(kind).0.dropdown_context.should_hide = false;
        }

        // Calculate x position of the dropdown and the floating part
        let mut x =
            tool_bar.x + self.settings_ctx(kind).0.current_arg_pos() - line_input.scroll_offset();
        x = crate::smooth_value::std_clamp(x, tool_bar.x + PART_MARGIN, tool_bar.x + tool_bar.w);

        if line_input.is_active() {
            // If line input is active, let's display a floating part for either the current argument name
            // or for the error, if any. The error is only displayed when the cursor is at the end of the input.
            let (ctx, backend) = self.settings_ctx(kind);
            let end = if ctx.comment_offset() != -1 {
                ctx.comment_offset() as usize
            } else {
                line_input.len()
            };
            let is_at_end = line_input.cursor_offset() >= end;

            let arg_name = ctx.current_arg_name(backend).map(str::to_owned);
            let has_error = ctx.has_error();
            let error = ctx.error().to_owned();
            if let Some(name) = arg_name.filter(|_| !has_error || !is_at_end) {
                // Render argument name
                render_floating_part(ui, &tool_bar, x, &name);
            } else if has_error && is_at_end {
                // Render error
                render_floating_part(ui, &tool_bar, tool_bar.x + PART_MARGIN, &error);
            }
        }

        // If we have possible matches for the current argument, let's display an editbox suggestions dropdown
        let auto_width = self.settings_ctx(kind).0.current_arg() >= 0;
        let selected = self.do_edit_box_dropdown(
            ui,
            kind,
            &line_input,
            &tool_bar,
            (x - PART_MARGIN) as i32,
            dropdown_max_height,
            auto_width,
        );

        // If the dropdown just became visible, update the context
        // This is needed when input loses focus and then we click a command in the map settings list
        if self
            .settings_ctx(kind)
            .0
            .dropdown_context
            .did_become_visible
        {
            self.settings_ctx_update(ui, kind);
            self.settings_ctx_update_cursor(kind, true);
        }

        let ctx = self.settings_ctx(kind).0;
        if !ctx.possible_matches.is_empty() {
            // Check if the completion index has changed
            if selected != ctx.current_completion_index {
                // If so, we should autocomplete the selected option
                if selected != -1 {
                    let s = ctx.possible_matches[selected as usize].value;
                    let len = if ctx.current_completion_index == -1 {
                        ctx.current_arg_value().len()
                    } else if ctx.current_completion_index < ctx.possible_matches.len() as i32 {
                        ctx.possible_matches[ctx.current_completion_index as usize]
                            .value
                            .len()
                    } else {
                        0
                    };
                    let start = ctx.current_arg_offset();
                    let end = start + len;
                    line_input.set_range(s, start, end);
                }

                ctx.current_completion_index = selected;
            }
        } else {
            ctx.dropdown_context.list_box.set_active(false);
        }
    }

    /// `DoEditBoxDropdown<SPossibleValueMatch>`.
    #[allow(clippy::too_many_arguments)]
    fn do_edit_box_dropdown(
        &mut self,
        ui: &mut UiCtx<'_>,
        kind: SettingsContextKind,
        line_input: &LineInput,
        edit_box_rect: &UiRect,
        x: i32,
        max_height: f32,
        auto_width: bool,
    ) -> i32 {
        // Do an edit box with a possible dropdown
        // This is a generic method which can display any data we want

        let n = self.settings_ctx(kind).0.possible_matches.len() as i32;
        {
            let dropdown = &mut self.settings_ctx(kind).0.dropdown_context;
            dropdown.selected = dropdown.selected.clamp(-1, (n - 1).max(-1));
        }

        if ui.input.key_press(renet_console::keys::KEY_SPACE) && ui.input.modifier_is_pressed() {
            // Handle Ctrl+Space to show available options
            self.settings_ctx(kind).0.dropdown_context.shortcut_used = true;
            // Remove inserted space
            let cursor = line_input.cursor_offset();
            line_input.set_range("", cursor.saturating_sub(1), cursor);
        }

        let show = {
            let dropdown = &self.settings_ctx(kind).0.dropdown_context;
            (!dropdown.should_hide
                && !line_input.is_empty()
                && (line_input.is_active() || dropdown.mouse_pressed_inside))
                || dropdown.shortcut_used
        };
        if show {
            let current_selected;
            {
                let dropdown = &mut self.settings_ctx(kind).0.dropdown_context;
                if !dropdown.visible {
                    dropdown.did_become_visible = true;
                    dropdown.visible = true;
                } else if dropdown.did_become_visible {
                    dropdown.did_become_visible = false;
                }

                if !line_input.is_empty() || !line_input.is_active() {
                    dropdown.shortcut_used = false;
                }

                current_selected = dropdown.selected;
            }

            // Use tab to navigate through entries
            if ui.consume_hotkey(renet_ui::HOTKEY_TAB) && n > 0 {
                let direction = if ui.input.shift_is_pressed() { -1 } else { 1 };

                let dropdown = &mut self.settings_ctx(kind).0.dropdown_context;
                dropdown.selected += direction;
                if dropdown.selected < 0 {
                    dropdown.selected = n - 1;
                }
                dropdown.selected %= n;
            }

            let selected = self.render_edit_box_dropdown(
                ui,
                kind,
                *edit_box_rect,
                line_input,
                x,
                max_height,
                auto_width,
            );
            let dropdown = &mut self.settings_ctx(kind).0.dropdown_context;
            if selected != -1 {
                dropdown.selected = selected;
            }

            if current_selected != dropdown.selected {
                dropdown.list_box.scroll_to_selected();
            }

            return dropdown.selected;
        }

        let dropdown = &mut self.settings_ctx(kind).0.dropdown_context;
        dropdown.shortcut_used = false;
        dropdown.visible = false;
        dropdown.list_box.set_active(false);
        dropdown.selected = -1;

        -1
    }

    /// `RenderEditBoxDropdown<SPossibleValueMatch>`.
    #[allow(clippy::too_many_arguments)]
    fn render_edit_box_dropdown(
        &mut self,
        ui: &mut UiCtx<'_>,
        kind: SettingsContextKind,
        view: UiRect,
        line_input: &LineInput,
        x: i32,
        max_height: f32,
        auto_width: bool,
    ) -> i32 {
        // Render a dropdown tied to an edit box/line input
        let dialog_none = self.dialog == DIALOG_NONE;
        let popup_open = ui.is_popup_open();
        let (ctx, backend) = self.settings_ctx(kind);
        let matches: Vec<(UiId, PossibleValueMatch)> = ctx
            .possible_matches
            .iter()
            .map(|m| (UiId::of(m), m.clone()))
            .collect();
        let dropdown = &mut ctx.dropdown_context;
        let list_box = &mut dropdown.list_box;

        list_box.set_active(dialog_none && !popup_open && line_input.is_active());
        list_box.set_scrollbar_width(15.0);

        let num_entries = matches.len() as i32;

        // Setup the rect
        let mut commands_dropdown = view;
        commands_dropdown.y += view.h + 0.1;
        commands_dropdown.x = x as f32;
        if auto_width {
            commands_dropdown.w = dropdown.width as f32 + list_box.scrollbar_width();
        }

        list_box.set_active(num_entries > 0);
        if num_entries > 0 {
            // Draw the background
            commands_dropdown.h = (num_entries as f32 * 15.0 + 1.0).min(max_height);
            commands_dropdown.draw(
                ui.gfx,
                ColorRgba::new(0.1, 0.1, 0.1, 0.9),
                Corners::ALL,
                3.0,
            );

            if ui.mouse_button(0) && ui.mouse_inside(&commands_dropdown) {
                dropdown.mouse_pressed_inside = true;
            }

            // Do the list box
            let selected = dropdown.selected;
            dropdown.list_box.do_start(
                ui,
                15.0,
                num_entries,
                1,
                3,
                selected,
                Some(&commands_dropdown),
                true,
                Corners::ALL,
                false,
            );

            let mut new_index = selected;
            let mut largest_width = 0.0f32;
            for (i, (id, m)) in matches.iter().enumerate() {
                let item = dropdown
                    .list_box
                    .do_next_item(ui, *id, selected == i as i32, 5.0);

                let label = item.rect.v_margin(4.0);

                // Call the callback to fill the current line string
                let (text, color_splits) = map_settings_dropdown_render_callback(backend, m);
                let props = LabelProperties {
                    max_width: label.w,
                    ellipsis_at_end: true,
                    color_splits,
                    ..Default::default()
                };

                largest_width = largest_width.max(text_width(ui, 12.0, text.as_bytes()) + 10.0);
                if !item.visible {
                    continue;
                }

                ui.do_label(&label, &text, 12.0, TEXTALIGN_ML, &props);

                if ui.active_item() == Some(*id) {
                    // If we selected an item (by clicking on it for example), then set the active item back to the
                    // line input so we don't loose focus
                    new_index = i as i32;
                    ui.set_active_item(Some(line_input.id()));
                }
            }

            dropdown.width = largest_width as i32;

            let end_index = dropdown.list_box.do_end(ui);
            if new_index == selected {
                new_index = end_index;
            }

            if dropdown.mouse_pressed_inside && !ui.mouse_button(0) {
                ui.set_active_item(Some(line_input.id()));
                dropdown.mouse_pressed_inside = false;
            }

            if new_index != selected {
                ui.set_active_item(Some(line_input.id()));
                return new_index;
            }
        }
        -1
    }
}

/// `MapSettingsDropdownRenderCallback`.
fn map_settings_dropdown_render_callback(
    backend: &MapSettingsBackend,
    m: &PossibleValueMatch,
) -> (String, Vec<TextColorSplit>) {
    // Check the match argument index.
    // If it's -1, we're displaying the list of available map settings names
    // If its >= 0, we're displaying the list of possible values matches for that argument
    if m.arg_index == -1 {
        let info = &backend.settings[m.setting.unwrap()];
        let splits = vec![TextColorSplit::new(
            info.name.len() as i32 + 1,
            -1,
            ColorRgba::new(0.6, 0.6, 0.6, 1.0),
        )]; // Darker arguments

        let text = match info.kind {
            MapSettingKind::Int { .. } => format!("{} i[value]", info.name),
            MapSettingKind::Command { args } => format!("{} {}", info.name, args),
        };
        (cstr::copy_trunc_str(&text, 128), splits)
    } else {
        (cstr::copy_trunc_str(m.value, 128), Vec::new())
    }
}

impl Editor {
    /// `RenderMapSettingsErrorDialog`.
    pub(crate) fn render_map_settings_error_dialog(&mut self, ui: &mut UiCtx<'_>) {
        use SettingsContextKind::ErrorDialog as K;

        ui.map_screen();
        let overlay = ui.screen();

        overlay.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.33),
            Corners::NONE,
            0.0,
        );
        let background = overlay.v_margin(150.0).h_margin(50.0);
        background.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.80),
            Corners::ALL,
            5.0,
        );

        let mut view = background.margin(10.0);

        let title;
        let button_bar;
        (title, view) = view.h_split_top(18.0);
        (_, view) = view.h_split_top(5.0); // some spacing
        (view, button_bar) = view.h_split_bottom(18.0);
        (view, _) = view.h_split_bottom(10.0); // some spacing

        // title bar
        title.draw(
            ui.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.25),
            Corners::ALL,
            4.0,
        );
        let title = title.v_margin(10.0);
        ui.label(&title, "Map settings error", 12.0, TEXTALIGN_ML);

        // Render body
        {
            // Some text
            let text;
            (text, view) = view.h_split_top(30.0);
            let props = LabelProperties {
                max_width: text.w,
                ..Default::default()
            };
            ui.do_label(
                &text,
                "Below is a report of the invalid map settings found when loading the map. Please fix them before proceeding further.",
                10.0,
                TEXTALIGN_MC,
                &props,
            );

            // Mixed list
            let mut list = view;
            view.draw(
                ui.gfx,
                ColorRgba::new(1.0, 1.0, 1.0, 0.25),
                Corners::ALL,
                3.0,
            );

            const ROW_HEIGHT: f32 = 18.0;
            let end_y = list.y + list.h;
            let params = ScrollRegionParams {
                scroll_unit: 120.0,
                ..Default::default()
            };
            let mut scroll = std::mem::take(&mut self.map_settings_error.scroll_region);
            scroll.begin(ui, &mut list, Some(&params));

            (_, list) = list.h_split_top(20.0);

            let set_input = |ed: &mut Editor, ui: &mut UiCtx<'_>, s: &str| {
                let input = ed.map_settings_error.context.command_input.clone();
                input.set(s);
                ed.settings_ctx_update(ui, K);
                ed.settings_ctx_update_cursor(K, true);
                ui.set_active_item(Some(input.id()));
            };

            let mut fix_input = UiRect::default();
            let mut display_fix_input = false;
            let mut dropdown_height = 110.0f32;

            let num_settings = self.map().settings.len();
            for i in 0..num_settings as i32 {
                let mut slot;

                let invalid_pos = self
                    .map_settings_backend
                    .loaded_map_settings
                    .settings_invalid
                    .iter()
                    .position(|s| s.index == i);
                if let Some(invalid_pos) = invalid_pos {
                    // This setting is invalid, only display it if its not a duplicate
                    let invalid = self
                        .map_settings_backend
                        .loaded_map_settings
                        .settings_invalid[invalid_pos]
                        .clone();
                    if invalid.type_ & INVALID_SETTING_TYPE_DUPLICATE != 0 {
                        // nothing to show, the slot is empty
                        slot = UiRect::default();
                        scroll.add_rect(&slot, false);
                        continue;
                    }
                    // the ids of the buttons are the addresses in the boxed context
                    let (deleted_id, fixed_id) = {
                        let c = &self
                            .map_settings_backend
                            .loaded_map_settings
                            .settings_invalid[invalid_pos]
                            .context;
                        (UiId::of(&c.deleted), UiId::of(&c.fixed))
                    };

                    let is_fixing = self.map_settings_error.fixing_command_index == i;
                    (slot, list) = list.h_split_top(ROW_HEIGHT);

                    // Draw a reddish background if setting is marked as deleted
                    if invalid.context.deleted {
                        slot.draw(
                            ui.gfx,
                            ColorRgba::new(0.85, 0.0, 0.0, 0.15),
                            Corners::ALL,
                            3.0,
                        );
                    }

                    let mut s = slot.v_margin(5.0).h_margin(1.0);

                    if !is_fixing && !invalid.context.fixed {
                        // Display "Fix" and "delete" buttons if we're not fixing the command and the command has not been fixed
                        let (rest, del_btn) = s.v_split_right(30.0);
                        let (rest, _) = rest.v_split_right(5.0);
                        let del_btn = del_btn.h_margin(1.0);

                        let (rest, fix_btn) = rest.v_split_right(30.0);
                        let (rest, _) = rest.v_split_right(10.0);
                        let fix_btn = fix_btn.h_margin(1.0);
                        s = rest;

                        // Delete button
                        if self.do_button_font_icon(
                            ui,
                            deleted_id,
                            renet_ui::font_icon::TRASH,
                            i32::from(invalid.context.deleted),
                            &del_btn,
                            BUTTONFLAG_LEFT,
                            Some("Delete this command."),
                            Corners::ALL,
                            10.0,
                        ) != 0
                        {
                            let c = &mut self
                                .map_settings_backend
                                .loaded_map_settings
                                .settings_invalid[invalid_pos]
                                .context;
                            c.deleted = !c.deleted;
                        }

                        // Fix button
                        let fixing = self.map_settings_error.fixing_command_index;
                        let checked = if !invalid.context.deleted {
                            if fixing == -1 {
                                0
                            } else if is_fixing {
                                1
                            } else {
                                -1
                            }
                        } else {
                            -1
                        };
                        if self.do_button_editor(
                            ui,
                            fixed_id,
                            "Fix",
                            checked,
                            &fix_btn,
                            BUTTONFLAG_LEFT,
                            Some("Fix this command."),
                        ) != 0
                        {
                            self.map_settings_error.fixing_command_index = i;
                            set_input(self, ui, &invalid.setting);
                        }
                    } else if is_fixing {
                        // If we're fixing this command, then display "Done" and "Cancel" buttons
                        // Also setup the input rect
                        let (rest, cancel_btn) = s.v_split_right(50.0);
                        let (rest, _) = rest.v_split_right(5.0);
                        let cancel_btn = cancel_btn.h_margin(1.0);

                        let (rest, ok_btn) = rest.v_split_right(30.0);
                        let (rest, _) = rest.v_split_right(10.0);
                        let ok_btn = ok_btn.h_margin(1.0);
                        s = rest;

                        // Buttons
                        if self.do_button_editor(
                            ui,
                            sid("RenderMapSettingsErrorDialog::s_Cancel"),
                            "Cancel",
                            0,
                            &cancel_btn,
                            BUTTONFLAG_LEFT,
                            Some("Cancel fixing this command."),
                        ) != 0
                            || ui.consume_hotkey(renet_ui::HOTKEY_ESCAPE)
                        {
                            self.map_settings_error.fixing_command_index = -1;
                            self.map_settings_error.context.command_input.clear();
                        }

                        // "Done" button only enabled if the fixed setting is valid
                        // For that we use a local CContext s_Context and use it to check
                        // that the setting is valid and that it is not a duplicate
                        let valid = {
                            let backend = &self.map_settings_backend;
                            let ctx = &self.map_settings_error.context;
                            let (_, res) = ctx.check_collision(
                                backend,
                                &backend.loaded_map_settings.settings_valid,
                            );
                            ctx.valid(backend) && res == CollisionCheckResult::Add
                        };

                        let input = self.map_settings_error.context.command_input.clone();
                        if self.do_button_editor(
                            ui,
                            sid("RenderMapSettingsErrorDialog::s_Ok"),
                            "Done",
                            if valid { 0 } else { -1 },
                            &ok_btn,
                            BUTTONFLAG_LEFT,
                            Some("Confirm editing of this command."),
                        ) != 0
                            || (input.is_active()
                                && valid
                                && ui.consume_hotkey(renet_ui::HOTKEY_ENTER))
                        {
                            let text = input.string().to_string();
                            let lms = &mut self.map_settings_backend.loaded_map_settings;
                            // Mark the setting is being fixed
                            let entry = &mut lms.settings_invalid[invalid_pos];
                            entry.context.fixed = true;
                            entry.setting = cstr::copy_trunc_str(&text, 256);
                            // Add it to the list for future collision checks
                            lms.settings_valid.push(EditorMapSetting::new(&text));

                            // Clear the input & fixing command index
                            self.map_settings_error.fixing_command_index = -1;
                            input.clear();
                        }
                    }

                    let label = s;
                    let props = LabelProperties {
                        ellipsis_at_end: true,
                        max_width: label.w,
                        ..Default::default()
                    };

                    if is_fixing {
                        // Setup input rect, which will be used to draw the map settings input later
                        fix_input = label.h_margin(1.0);
                        display_fix_input = true;
                        dropdown_height = dropdown_height.min(end_y - fix_input.y - 16.0);
                    } else {
                        // Draw label in case we're not fixing this setting.
                        // Deleted settings are shown in gray with a red line through them
                        // Fixed settings are shown in green
                        // Invalid settings are shown in red
                        let entry = &self
                            .map_settings_backend
                            .loaded_map_settings
                            .settings_invalid[invalid_pos];
                        let (setting, fixed, deleted) = (
                            entry.setting.clone(),
                            entry.context.fixed,
                            entry.context.deleted,
                        );
                        if !deleted {
                            if fixed {
                                ui.text.set_text_color(ColorRgba::new(0.0, 1.0, 0.0, 1.0));
                            } else {
                                ui.text.set_text_color(ColorRgba::new(1.0, 0.0, 0.0, 1.0));
                            }
                            ui.do_label(&label, &setting, 10.0, TEXTALIGN_ML, &props);
                        } else {
                            ui.text.set_text_color(ColorRgba::new(0.3, 0.3, 0.3, 1.0));
                            ui.do_label(&label, &setting, 10.0, TEXTALIGN_ML, &props);

                            let mut line = label;
                            line.y = label.y + label.h / 2.0;
                            line.h = 1.0;
                            line.draw(
                                ui.gfx,
                                ColorRgba::new(1.0, 0.0, 0.0, 1.0),
                                Corners::NONE,
                                0.0,
                            );
                        }
                    }
                    ui.text.set_text_color(DEFAULT_TEXT_COLOR);
                } else {
                    // This setting is valid
                    // Check for duplicates
                    let lms = &self.map_settings_backend.loaded_map_settings;
                    let duplicates: Vec<i32> =
                        lms.settings_duplicate.get(&i).expect("map::at").to_vec();
                    let duplicates_id = UiId::of(&**lms.settings_duplicate.get(&i).unwrap());
                    // This is the chosen duplicate setting. -1 means the first valid setting that was found which was not a duplicate
                    let mut chosen = duplicates
                        .iter()
                        .position(|&d| lms.settings_invalid[d as usize].context.chosen)
                        .map_or(-1, |d| d as i32);

                    (slot, list) =
                        list.h_split_top(ROW_HEIGHT * (duplicates.len() + 1) as f32 + 2.0);
                    slot = slot.h_margin(1.0);

                    // Draw a background to highlight group of duplicates
                    if !duplicates.is_empty() {
                        slot.draw(
                            ui.gfx,
                            ColorRgba::new(1.0, 1.0, 1.0, 0.15),
                            Corners::ALL,
                            3.0,
                        );
                    }

                    let mut s = slot.v_margin(5.0);
                    let mut label;
                    (label, s) = s.h_split_top(ROW_HEIGHT);
                    label = label.h_margin(1.0);

                    // Draw a "choose" button next to the label in case we have duplicates for this line
                    if !duplicates.is_empty() {
                        let choose_btn;
                        (label, choose_btn) = label.v_split_right(50.0);
                        (label, _) = label.v_split_right(5.0);
                        let choose_btn = choose_btn.h_margin(1.0);
                        if self.do_button_editor(
                            ui,
                            duplicates_id,
                            "Choose",
                            i32::from(chosen == -1),
                            &choose_btn,
                            BUTTONFLAG_LEFT,
                            Some("Choose this command."),
                        ) != 0
                        {
                            if chosen != -1 {
                                self.map_settings_backend
                                    .loaded_map_settings
                                    .settings_invalid
                                    [duplicates[chosen as usize] as usize]
                                    .context
                                    .chosen = false;
                            }
                            chosen = -1; // Choosing this means that we do not choose any of the duplicates
                        }
                    }

                    // Draw the label
                    let props = LabelProperties {
                        max_width: label.w,
                        ellipsis_at_end: true,
                        ..Default::default()
                    };
                    let command = self.map().settings[i as usize].command.clone();
                    ui.do_label(&label, &command, 10.0, TEXTALIGN_ML, &props);

                    // Draw the list of duplicates, with a "Choose" button for each duplicate
                    // In case a duplicate is also invalid, then we draw a "Fix" button which behaves like the fix button above
                    // Duplicate settings name are shown in light blue, or in purple if they are also invalid
                    (_, s) = s.v_split_left(10.0);
                    for (duplicate_index, &dup) in duplicates.iter().enumerate() {
                        let (
                            dup_index,
                            dup_type,
                            dup_fixed,
                            dup_chosen,
                            dup_setting,
                            chosen_id,
                            fixed_id,
                        ) = {
                            let d = &self
                                .map_settings_backend
                                .loaded_map_settings
                                .settings_invalid[dup as usize];
                            (
                                d.index,
                                d.type_,
                                d.context.fixed,
                                d.context.chosen,
                                d.setting.clone(),
                                UiId::of(&d.context.chosen),
                                UiId::of(&d.context.fixed),
                            )
                        };
                        let is_fixing = self.map_settings_error.fixing_command_index == dup_index;
                        let is_invalid = dup_type & INVALID_SETTING_TYPE_INVALID != 0;

                        let mut color = ColorRgba::new(0.329, 0.714, 0.859, 1.0);
                        let mut sub_slot;
                        (sub_slot, s) = s.h_split_top(ROW_HEIGHT);
                        sub_slot = sub_slot.h_margin(1.0);

                        if !is_fixing {
                            // If not fixing, then display "Choose" and maybe "Fix" buttons.

                            let choose_btn;
                            (sub_slot, choose_btn) = sub_slot.v_split_right(50.0);
                            (sub_slot, _) = sub_slot.v_split_right(5.0);
                            let choose_btn = choose_btn.h_margin(1.0);
                            if self.do_button_editor(
                                ui,
                                chosen_id,
                                "Choose",
                                if is_invalid && !dup_fixed {
                                    -1
                                } else {
                                    i32::from(dup_chosen)
                                },
                                &choose_btn,
                                BUTTONFLAG_LEFT,
                                Some("Override with this command."),
                            ) != 0
                            {
                                let lms = &mut self.map_settings_backend.loaded_map_settings;
                                let c = &mut lms.settings_invalid[dup as usize].context;
                                c.chosen = !c.chosen;
                                if chosen != -1 && chosen != duplicate_index as i32 {
                                    lms.settings_invalid[duplicates[chosen as usize] as usize]
                                        .context
                                        .chosen = false;
                                }
                                chosen = duplicate_index as i32;
                            }

                            if is_invalid {
                                if !dup_fixed {
                                    color = ColorRgba::new(1.0, 0.0, 1.0, 1.0);
                                    let fix_btn;
                                    (sub_slot, fix_btn) = sub_slot.v_split_right(30.0);
                                    (sub_slot, _) = sub_slot.v_split_right(10.0);
                                    let fix_btn = fix_btn.h_margin(1.0);
                                    let fixing = self.map_settings_error.fixing_command_index;
                                    if self.do_button_editor(
                                        ui,
                                        fixed_id,
                                        "Fix",
                                        if fixing == -1 {
                                            0
                                        } else if is_fixing {
                                            1
                                        } else {
                                            -1
                                        },
                                        &fix_btn,
                                        BUTTONFLAG_LEFT,
                                        Some("Fix this command (needed before it can be chosen)."),
                                    ) != 0
                                    {
                                        self.map_settings_error.fixing_command_index = dup_index;
                                        set_input(self, ui, &dup_setting);
                                    }
                                } else {
                                    color = ColorRgba::new(0.329, 0.714, 0.859, 1.0);
                                }
                            }
                        } else {
                            // If we're fixing, display "Done" and "Cancel" buttons
                            let cancel_btn;
                            (sub_slot, cancel_btn) = sub_slot.v_split_right(50.0);
                            (sub_slot, _) = sub_slot.v_split_right(5.0);
                            let cancel_btn = cancel_btn.h_margin(1.0);

                            let ok_btn;
                            (sub_slot, ok_btn) = sub_slot.v_split_right(30.0);
                            (sub_slot, _) = sub_slot.v_split_right(10.0);
                            let ok_btn = ok_btn.h_margin(1.0);

                            if self.do_button_editor(
                                ui,
                                sid("RenderMapSettingsErrorDialog::s_Cancel2"),
                                "Cancel",
                                0,
                                &cancel_btn,
                                BUTTONFLAG_LEFT,
                                Some("Cancel fixing this command."),
                            ) != 0
                                || ui.consume_hotkey(renet_ui::HOTKEY_ESCAPE)
                            {
                                self.map_settings_error.fixing_command_index = -1;
                                self.map_settings_error.context.command_input.clear();
                            }

                            // Use the local CContext s_Context to validate the input
                            // We also need to make sure the fixed setting matches the initial duplicate setting
                            let valid = {
                                let backend = &self.map_settings_backend;
                                let ctx = &self.map_settings_error.context;
                                let line =
                                    [self.maps[self.selected_map].settings[i as usize].clone()];
                                let (_, res) = ctx.check_collision(backend, &line);
                                ctx.valid(backend) && res == CollisionCheckResult::Replace
                            };

                            let input = self.map_settings_error.context.command_input.clone();
                            if (self.do_button_editor(
                                ui,
                                sid("RenderMapSettingsErrorDialog::s_Ok2"),
                                "Done",
                                if valid { 0 } else { -1 },
                                &ok_btn,
                                BUTTONFLAG_LEFT,
                                Some("Confirm editing of this command."),
                            ) != 0
                                || (input.is_active()
                                    && valid
                                    && ui.consume_hotkey(renet_ui::HOTKEY_ENTER)))
                                && valid
                            {
                                // Mark the setting as fixed
                                let d = &mut self
                                    .map_settings_backend
                                    .loaded_map_settings
                                    .settings_invalid[dup as usize];
                                d.context.fixed = true;
                                d.setting = cstr::copy_trunc_str(&input.string(), 256);

                                self.map_settings_error.fixing_command_index = -1;
                                input.clear();
                            }
                        }

                        let label = sub_slot;
                        let props = LabelProperties {
                            max_width: label.w,
                            ellipsis_at_end: true,
                            ..Default::default()
                        };

                        if is_fixing {
                            // Setup input rect in case we are fixing the setting
                            fix_input = label.h_margin(1.0);
                            display_fix_input = true;
                            dropdown_height = dropdown_height.min(end_y - fix_input.y - 16.0);
                        } else {
                            // Otherwise, render the setting label
                            let setting = self
                                .map_settings_backend
                                .loaded_map_settings
                                .settings_invalid[dup as usize]
                                .setting
                                .clone();
                            ui.text.set_text_color(color);
                            ui.do_label(&label, &setting, 10.0, TEXTALIGN_ML, &props);
                            ui.text.set_text_color(DEFAULT_TEXT_COLOR);
                        }
                    }
                }

                // Finally, add the slot to the scroll region
                scroll.add_rect(&slot, false);
            }

            // Add some padding to the bottom so the dropdown can actually display some values in case we
            // fix an invalid setting at the bottom of the list
            let padding_bottom;
            (padding_bottom, _) = list.h_split_top(30.0);
            scroll.add_rect(&padding_bottom, false);

            // Display the map settings edit box after having rendered all the lines, so the dropdown shows in
            // front of everything, but is still being clipped by the scroll region.
            if display_fix_input {
                self.do_map_settings_edit_box(ui, K, &fix_input, 10.0, dropdown_height.max(30.0));
            }

            scroll.end(ui);
            self.map_settings_error.scroll_region = scroll;
        }

        // Confirm button
        let (cancel_button, rest) = button_bar.v_split_left(110.0);
        let (rest, confirm_button) = rest.v_split_right(110.0);
        let (rest, _) = rest.v_split_right(5.0);
        let (_, fix_all_unknown_button) = rest.v_split_right(150.0);

        let mut can_confirm = true;
        let mut can_fix_all_unknown = false;
        for invalid in &self
            .map_settings_backend
            .loaded_map_settings
            .settings_invalid
        {
            if !invalid.context.fixed
                && !invalid.context.deleted
                && invalid.type_ & INVALID_SETTING_TYPE_DUPLICATE == 0
            {
                can_confirm = false;
                if invalid.unknown {
                    can_fix_all_unknown = true;
                }
                break;
            }
        }

        // Fix all unknown settings
        if self.do_button_editor(
            ui,
            sid("RenderMapSettingsErrorDialog::s_FixAllButton"),
            "Allow all unknown settings",
            if can_fix_all_unknown { 0 } else { -1 },
            &fix_all_unknown_button,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
        {
            // Mark unknown settings as fixed
            for invalid in &mut self
                .map_settings_backend
                .loaded_map_settings
                .settings_invalid
            {
                if !invalid.context.fixed
                    && !invalid.context.deleted
                    && invalid.type_ & INVALID_SETTING_TYPE_DUPLICATE == 0
                    && invalid.unknown
                {
                    invalid.context.fixed = true;
                }
            }
        }

        // Confirm - execute the fixes
        if self.do_button_editor(
            ui,
            sid("RenderMapSettingsErrorDialog::s_ConfirmButton"),
            "Confirm",
            if can_confirm { 0 } else { -1 },
            &confirm_button,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
            || (can_confirm && ui.consume_hotkey(renet_ui::HOTKEY_ENTER))
        {
            self.map_settings_error_execute();
            self.on_dialog_close();
        }

        // Cancel - close the map currently being loaded
        if self.do_button_editor(
            ui,
            sid("RenderMapSettingsErrorDialog::s_CancelButton"),
            "Cancel",
            0,
            &cancel_button,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
            || ui.consume_hotkey(renet_ui::HOTKEY_ESCAPE)
        {
            let selected = self.selected_map;
            self.close_map(ui, selected, false);
            self.on_dialog_close();
        }
    }

    /// The `Execute` lambda of `RenderMapSettingsErrorDialog`: modify the
    /// actual map settings according to the fixes made within the dialog.
    fn map_settings_error_execute(&mut self) {
        let invalid = self
            .map_settings_backend
            .loaded_map_settings
            .settings_invalid
            .clone();
        let m = self.map_mut();

        // Fix fixed settings, erase deleted settings
        for fixed in &invalid {
            if fixed.context.fixed {
                m.settings[fixed.index as usize].command = fixed.setting.clone();
            }
        }

        // Choose chosen settings
        // => Erase settings that don't match
        // => Erase settings that were not chosen
        let mut to_erase: Vec<String> = Vec::new();
        for setting in &invalid {
            if setting.type_ & INVALID_SETTING_TYPE_DUPLICATE != 0 {
                if !setting.context.chosen {
                    to_erase.push(setting.setting.clone());
                } else {
                    to_erase.push(m.settings[setting.colliding_index as usize].command.clone());
                }
            }
        }

        // Erase deleted settings
        for deleted in &invalid {
            if deleted.context.deleted {
                m.settings
                    .retain(|s| !eq_nocase(&s.command, &deleted.setting));
            }
        }

        // Erase settings to erase
        for setting in &to_erase {
            m.settings.retain(|s| !eq_nocase(&s.command, setting));
        }

        m.on_modify();
    }
}
