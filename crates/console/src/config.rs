//! Port of `src/engine/shared/config.{h,cpp}`: the config variables
//! (`CConfig` / `g_Config`), their console commands (`SIntConfigVariable`,
//! `SColorConfigVariable`, `SStringConfigVariable`) and `CConfigManager`.
//!
//! The variable list itself is generated from `config_variables.h`
//! (`tools/gen_config.py`), so names, defaults, limits, flags and help texts
//! are upstream's, per platform.

use std::cell::RefCell;
use std::rc::Rc;

use crate::color::{ColorHSLA, round_to_int};
use crate::console::{CLIENT_ID_GAME, CLIENT_ID_UNSPECIFIED, CMDLINE_LENGTH, ConResult, Console};
use crate::cstr;
use crate::flags::*;

/// Getter/setter pair for one config value.
pub enum VarKind {
    Int {
        default: i32,
        min: i32,
        max: i32,
        get: fn(&Config) -> i32,
        set: fn(&mut Config, i32),
    },
    Color {
        default: u32,
        get: fn(&Config) -> u32,
        set: fn(&mut Config, u32),
    },
    Str {
        default: &'static str,
        len: usize,
        get: fn(&Config) -> &str,
        set: fn(&mut Config, String),
    },
}

/// One `MACRO_CONFIG_*` entry.
pub struct VarDef {
    /// Console name, e.g. `cl_predict`.
    pub script_name: &'static str,
    /// C++ member name without `m_`, e.g. `ClPredict`.
    pub cpp_name: &'static str,
    pub flags: i32,
    pub desc: &'static str,
    pub kind: VarKind,
}

macro_rules! cfg_ty {
    (int) => {
        i32
    };
    (col) => {
        u32
    };
    (str) => {
        String
    };
}

macro_rules! cfg_default {
    (int $d:literal $($rest:literal)*) => {
        $d
    };
    (col $d:literal $($rest:literal)*) => {
        $d
    };
    (str $d:literal $($rest:literal)*) => {
        String::from($d)
    };
}

macro_rules! cfg_def {
    (int $script:ident $cname:ident $d:literal $min:literal $max:literal $flags:literal $desc:literal) => {
        VarDef {
            script_name: stringify!($script),
            cpp_name: stringify!($cname),
            flags: $flags,
            desc: $desc,
            kind: VarKind::Int {
                default: $d,
                min: $min,
                max: $max,
                get: |c| c.$script,
                set: |c, v| c.$script = v,
            },
        }
    };
    (col $script:ident $cname:ident $d:literal $flags:literal $desc:literal) => {
        VarDef {
            script_name: stringify!($script),
            cpp_name: stringify!($cname),
            flags: $flags,
            desc: $desc,
            kind: VarKind::Color {
                default: $d,
                get: |c| c.$script,
                set: |c, v| c.$script = v,
            },
        }
    };
    (str $script:ident $cname:ident $d:literal $len:literal $flags:literal $desc:literal) => {
        VarDef {
            script_name: stringify!($script),
            cpp_name: stringify!($cname),
            flags: $flags,
            desc: $desc,
            kind: VarKind::Str {
                default: $d,
                len: $len,
                get: |c| &c.$script,
                set: |c, v| c.$script = v,
            },
        }
    };
}

macro_rules! config_variables {
    ($($(#[$m:meta])* $kind:ident $script:ident $cname:ident $($v:literal)* ;)*) => {
        /// `CConfig`: the current value of every config variable. Strings
        /// never exceed their upstream buffer (`len - 1` bytes).
        #[derive(Clone, Debug, PartialEq)]
        pub struct Config {
            $($(#[$m])* pub $script: cfg_ty!($kind),)*
        }

        impl Default for Config {
            fn default() -> Self {
                Config { $($(#[$m])* $script: cfg_default!($kind $($v)*),)* }
            }
        }

        /// Every config variable in `config_variables.h` order (which is
        /// also the order they are registered and saved in).
        pub static VARIABLES: &[VarDef] = &[$($(#[$m])* cfg_def!($kind $script $cname $($v)*),)*];
    };
}

include!("generated/config_variables.rs");

/// `CONFIG_FILE`.
pub const CONFIG_FILE: &str = "settings_ddnet.cfg";
pub const AUTOEXEC_FILE: &str = "autoexec.cfg";
pub const AUTOEXEC_CLIENT_FILE: &str = "autoexec_client.cfg";
pub const AUTOEXEC_SERVER_FILE: &str = "autoexec_server.cfg";

impl VarDef {
    /// `SColorConfigVariable::m_DarkestLighting`.
    pub fn darkest_lighting(&self) -> f32 {
        if self.flags & CFGFLAG_COLLIGHT != 0 {
            ColorHSLA::DARKEST_LGT
        } else if self.flags & CFGFLAG_COLLIGHT7 != 0 {
            ColorHSLA::DARKEST_LGT7
        } else {
            0.0
        }
    }

    /// `SColorConfigVariable::m_Alpha`.
    pub fn alpha(&self) -> bool {
        self.flags & CFGFLAG_COLALPHA != 0
    }

    /// The help text `CConfigManager::Init` registers the command with.
    pub fn help(&self) -> String {
        let s = match self.kind {
            VarKind::Int {
                default, min, max, ..
            } => {
                if min == 0 && max == 0 {
                    format!("{} (default: {default})", self.desc)
                } else if max == 0 {
                    format!("{} (default: {default}, min: {min})", self.desc)
                } else {
                    format!("{} (default: {default}, min: {min}, max: {max})", self.desc)
                }
            }
            VarKind::Color { default, .. } => {
                let alpha = self.alpha();
                let packed = ColorHSLA::from_packed(default, alpha).to_rgba().pack(alpha);
                format!(
                    "{} (default: ${:0w$X})",
                    self.desc,
                    packed,
                    w = if alpha { 8 } else { 6 }
                )
            }
            VarKind::Str { default, len, .. } => format!(
                "{} (default: \"{default}\", max length: {})",
                self.desc,
                len - 1
            ),
        };
        cstr::copy_trunc_str(&s, 512)
    }

    /// `Serialize(pOut, Size)`: the line that sets the current value.
    pub fn serialize(&self, config: &Config, size: usize) -> Vec<u8> {
        match self.kind {
            VarKind::Int { get, .. } => self.serialize_int(get(config), size),
            VarKind::Color { get, .. } => self.serialize_color(get(config), size),
            VarKind::Str { get, .. } => self.serialize_str(get(config).as_bytes(), size),
        }
    }

    fn serialize_int(&self, value: i32, size: usize) -> Vec<u8> {
        cstr::copy_trunc(format!("{} {}", self.script_name, value).as_bytes(), size)
    }

    fn serialize_color(&self, value: u32, size: usize) -> Vec<u8> {
        cstr::copy_trunc(format!("{} {}", self.script_name, value).as_bytes(), size)
    }

    /// `SStringConfigVariable::Serialize`: `name "escaped"`; the escape is
    /// not UTF-8 aware, like upstream.
    fn serialize_str(&self, value: &[u8], size: usize) -> Vec<u8> {
        let mut out = cstr::copy_trunc(self.script_name.as_bytes(), size);
        append(&mut out, b" \"", size);
        let room = size - out.len() - 1;
        let escaped = cstr::escape(value, room);
        out.extend_from_slice(&escaped);
        append(&mut out, b"\"", size);
        out
    }

    /// `SerializeHumanReadable`.
    pub fn serialize_human_readable(&self, config: &Config, size: usize) -> Vec<u8> {
        match self.kind {
            VarKind::Color { get, .. } => {
                let alpha = self.alpha();
                let rgba = ColorHSLA::from_packed(get(config), alpha)
                    .unclamp_lighting(self.darkest_lighting())
                    .to_rgba();
                let s = format!(
                    "{} ${:0w$X}",
                    self.script_name,
                    rgba.pack_alpha_last(alpha),
                    w = if alpha { 8 } else { 6 }
                );
                cstr::copy_trunc(s.as_bytes(), size)
            }
            _ => self.serialize(config, size),
        }
    }

    /// `IsDefault`.
    pub fn is_default(&self, config: &Config) -> bool {
        match self.kind {
            VarKind::Int { default, get, .. } => get(config) == default,
            VarKind::Color { default, get, .. } => get(config) == default,
            VarKind::Str { default, get, .. } => get(config) == default,
        }
    }
}

/// `str_append(dst, src, dst_size)`.
fn append(dst: &mut Vec<u8>, src: &[u8], size: usize) {
    for &c in src {
        if dst.len() >= size - 1 {
            break;
        }
        dst.push(c);
    }
    cstr::utf8_fix_truncation(dst);
}

/// Per-variable runtime state (`m_OldValue`, `m_ReadOnly`).
#[derive(Clone, Debug)]
enum OldValue {
    Int(i32),
    Color(u32),
    Str(String),
}

struct VarState {
    def: &'static VarDef,
    read_only: bool,
    old: OldValue,
}

/// Lines written while saving (`IConfigManager::WriteLine`).
#[derive(Default, Debug)]
pub struct ConfigWriter {
    pub lines: Vec<String>,
}

impl ConfigWriter {
    pub fn write_line(&mut self, line: &str) {
        self.lines.push(line.to_string());
    }
}

/// `SAVECALLBACKFUNC`.
pub type SaveCallback = Rc<dyn Fn(&Console, &mut ConfigWriter)>;

/// What [`ConfigManager::save`] needs from the storage (`IStorage` with
/// `TYPE_SAVE`).
pub trait ConfigStorage {
    /// Write a whole file; false on any open/write/sync/close failure.
    fn write_file(&self, filename: &str, data: &[u8]) -> bool;
    fn rename_file(&self, old: &str, new: &str) -> bool;
}

/// `CConfigManager`. Shared (`Rc<RefCell<_>>`) because the variable
/// commands it registers on the console call back into it.
pub struct ConfigManager {
    vars: Vec<VarState>,
    game_vars: Vec<usize>,
    unknown_commands: Vec<String>,
    callbacks: Vec<SaveCallback>,
}

pub type SharedConfigManager = Rc<RefCell<ConfigManager>>;

fn index_of(vars: &[VarState], name: &str) -> Option<usize> {
    vars.iter().position(|v| v.def.script_name == name)
}

impl ConfigManager {
    /// `CConfigManager::Init`: resets every value to its default and
    /// registers one command per variable plus `reset`, `toggle` and
    /// `+toggle` on `console`.
    pub fn init(console: &mut Console) -> SharedConfigManager {
        let mgr = Rc::new(RefCell::new(ConfigManager {
            vars: Vec::new(),
            game_vars: Vec::new(),
            unknown_commands: Vec::new(),
            callbacks: Vec::new(),
        }));
        for (i, def) in VARIABLES.iter().enumerate() {
            let old = match def.kind {
                VarKind::Int {
                    default,
                    min,
                    max,
                    set,
                    ..
                } => {
                    assert!(
                        min == 0 || max == 0 || min < max,
                        "MACRO_CONFIG_INT({}): minimum ({min}) must be less than maximum ({max})",
                        def.script_name
                    );
                    set(&mut console.config, default);
                    OldValue::Int(default)
                }
                VarKind::Color { default, set, .. } => {
                    set(&mut console.config, default);
                    OldValue::Color(default)
                }
                VarKind::Str {
                    default, len, set, ..
                } => {
                    let v = cstr::copy_trunc_str(default, len);
                    set(&mut console.config, v.clone());
                    OldValue::Str(v)
                }
            };
            {
                let mut m = mgr.borrow_mut();
                m.vars.push(VarState {
                    def,
                    read_only: false,
                    old,
                });
                if def.flags & CFGFLAG_GAME != 0 {
                    m.game_vars.push(i);
                }
            }
            let params = match def.kind {
                VarKind::Int { .. } => "?i",
                VarKind::Color { .. } => "?c",
                VarKind::Str { .. } => "?r",
            };
            let m2 = mgr.clone();
            console.register(
                def.script_name,
                params,
                def.flags,
                Rc::new(move |c, r| var_command(&m2, i, c, r)),
                &def.help(),
            );
        }
        let m2 = mgr.clone();
        console.register(
            "reset",
            "s[config]",
            CFGFLAG_SERVER | CFGFLAG_CLIENT,
            Rc::new(move |c, r| {
                let name = r.get_string(0).to_string();
                ConfigManager::reset(&m2, c, &name);
            }),
            "Reset a config to its default value",
        );
        let m2 = mgr.clone();
        console.register(
            "toggle",
            "s[config] s[value 1] s[value 2]",
            CFGFLAG_SERVER | CFGFLAG_CLIENT,
            Rc::new(move |c, r| con_toggle(&m2, c, r)),
            "Toggle config value",
        );
        let m2 = mgr.clone();
        console.register(
            "+toggle",
            "s[config] s[value 1] s[value 2]",
            CFGFLAG_CLIENT,
            Rc::new(move |c, r| con_toggle_stroke(&m2, c, r)),
            "Toggle config value via keypress",
        );
        mgr
    }

    /// `Reset`.
    pub fn reset(this: &SharedConfigManager, console: &mut Console, name: &str) {
        let found = {
            let m = this.borrow();
            m.vars
                .iter()
                .position(|v| v.def.flags & console.flag_mask() != 0 && v.def.script_name == name)
        };
        match found {
            Some(i) => reset_to_default(this, console, i),
            None => console.log_error("config", &format!("Invalid config variable: '{name}'")),
        }
    }

    /// `ResetGameSettings`: game variables go back to their last value set
    /// from outside a map.
    pub fn reset_game_settings(&self, console: &mut Console) {
        for &i in &self.game_vars {
            let v = &self.vars[i];
            match (&v.def.kind, &v.old) {
                (VarKind::Int { set, .. }, OldValue::Int(o)) => set(&mut console.config, *o),
                (VarKind::Color { set, .. }, OldValue::Color(o)) => set(&mut console.config, *o),
                (VarKind::Str { set, len, .. }, OldValue::Str(o)) => {
                    set(&mut console.config, cstr::copy_trunc_str(o, *len))
                }
                _ => unreachable!(),
            }
        }
    }

    /// `SetReadOnly`.
    pub fn set_read_only(&mut self, name: &str, read_only: bool) {
        let i = index_of(&self.vars, name)
            .unwrap_or_else(|| panic!("Invalid config variable for SetReadOnly: '{name}'"));
        self.vars[i].read_only = read_only;
    }

    /// `SetGameSettingsReadOnly`.
    pub fn set_game_settings_read_only(&mut self, read_only: bool) {
        for &i in &self.game_vars {
            self.vars[i].read_only = read_only;
        }
    }

    /// `RegisterCallback`.
    pub fn register_callback(&mut self, f: SaveCallback) {
        self.callbacks.push(f);
    }

    /// `StoreUnknownCommand`.
    pub fn store_unknown_command(&mut self, command: &str) {
        self.unknown_commands.push(command.to_string());
    }

    /// `PossibleConfigVariables`.
    pub fn possible_config_variables(&self, s: &str, flag_mask: i32) -> Vec<&'static VarDef> {
        self.vars
            .iter()
            .filter(|v| {
                v.def.flags & flag_mask != 0
                    && cstr::find_nocase(v.def.script_name.as_bytes(), s.as_bytes()).is_some()
            })
            .map(|v| v.def)
            .collect()
    }

    /// `FindVariable`.
    pub fn find_variable(&self, name: &str) -> Option<&'static VarDef> {
        index_of(&self.vars, name).map(|i| self.vars[i].def)
    }

    /// The lines `Save` writes: changed savable variables, then the save
    /// callbacks (binds, ...), then the unknown commands kept from loading.
    pub fn save_lines(&self, console: &Console) -> Vec<String> {
        let mut w = ConfigWriter::default();
        for v in &self.vars {
            if v.def.flags & CFGFLAG_SAVE != 0 && !v.def.is_default(&console.config) {
                w.lines.push(
                    String::from_utf8_lossy(&v.def.serialize(&console.config, 2048)).into_owned(),
                );
            }
        }
        for cb in &self.callbacks {
            cb(console, &mut w);
        }
        w.lines.extend(self.unknown_commands.iter().cloned());
        w.lines
    }

    /// `Save`: writes `settings_ddnet.cfg` through a temporary file.
    /// `pid` names the temporary file like `IStorage::FormatTmpPath`.
    pub fn save(&self, console: &Console, storage: &dyn ConfigStorage, pid: u32) -> bool {
        if console.config.cl_save_settings == 0 {
            return true;
        }
        let tmp = format!("{CONFIG_FILE}.{pid}.tmp");
        let newline = if cfg!(windows) { "\r\n" } else { "\n" };
        let mut data = String::new();
        for l in self.save_lines(console) {
            data.push_str(&l);
            data.push_str(newline);
        }
        if !storage.write_file(&tmp, data.as_bytes()) {
            console.log_error("config", &format!("ERROR: writing to {tmp} failed"));
            return false;
        }
        if !storage.rename_file(&tmp, CONFIG_FILE) {
            console.log_error(
                "config",
                &format!("ERROR: renaming {tmp} to {CONFIG_FILE} failed"),
            );
            return false;
        }
        console.log_info("config", &format!("saved to {CONFIG_FILE}"));
        true
    }
}

/// `CheckReadOnly`.
fn check_read_only(this: &SharedConfigManager, console: &Console, i: usize) -> bool {
    let m = this.borrow();
    if !m.vars[i].read_only {
        return false;
    }
    console.log_error(
        "config",
        &format!(
            "The config variable '{}' cannot be changed right now.",
            m.vars[i].def.script_name
        ),
    );
    true
}

/// The variable's own console command (`*ConfigVariable::CommandCallback`).
fn var_command(this: &SharedConfigManager, i: usize, console: &mut Console, r: &mut ConResult) {
    let def = this.borrow().vars[i].def;
    if r.num_arguments() == 0 {
        match def.kind {
            VarKind::Int { get, .. } => {
                console.log_info("config", &format!("Value: {}", get(&console.config)))
            }
            VarKind::Str { get, .. } => {
                console.log_info("config", &format!("Value: {}", get(&console.config)))
            }
            VarKind::Color { get, .. } => {
                let v = get(&console.config);
                console.log_info("config", &format!("Value: {v}"));
                let hsla = ColorHSLA::from_packed(v, true).unclamp_lighting(def.darkest_lighting());
                console.log_info(
                    "config",
                    &format!(
                        "H: {}°, S: {}%, L: {}%",
                        round_to_int(hsla.x * 360.0),
                        round_to_int(hsla.y * 100.0),
                        round_to_int(hsla.z * 100.0)
                    ),
                );
                let rgba = hsla.to_rgba();
                console.log_info(
                    "config",
                    &format!(
                        "R: {}, G: {}, B: {}, #{:06X}",
                        round_to_int(rgba.x * 255.0),
                        round_to_int(rgba.y * 255.0),
                        round_to_int(rgba.z * 255.0),
                        rgba.pack(false)
                    ),
                );
                if def.alpha() {
                    console.log_info("config", &format!("A: {}%", round_to_int(hsla.a * 100.0)));
                }
            }
        }
        return;
    }
    if check_read_only(this, console, i) {
        return;
    }
    let keep_old = r.client_id != CLIENT_ID_GAME;
    let old = match def.kind {
        VarKind::Int { min, max, set, .. } => {
            let mut value = r.get_integer(0);
            if min != max {
                if value < min {
                    value = min;
                }
                if max != 0 && value > max {
                    value = max;
                }
            }
            set(&mut console.config, value);
            OldValue::Int(value)
        }
        VarKind::Color { set, .. } => {
            let darkest = def.darkest_lighting();
            let value = r.get_color(0, darkest).pack_lighting(darkest, def.alpha());
            set(&mut console.config, value);
            OldValue::Color(value)
        }
        VarKind::Str { len, set, .. } => {
            let value =
                String::from_utf8_lossy(&cstr::copy_trunc(r.get_bytes(0), len)).into_owned();
            set(&mut console.config, value.clone());
            OldValue::Str(value)
        }
    };
    if keep_old {
        this.borrow_mut().vars[i].old = old;
    }
}

/// `SConfigVariable::ExecuteLine` used by `SetValue`.
fn execute_var_line(console: &mut Console, def: &VarDef, line: &[u8]) {
    let client = if def.flags & CFGFLAG_GAME != 0 {
        CLIENT_ID_GAME
    } else {
        CLIENT_ID_UNSPECIFIED
    };
    let line = String::from_utf8_lossy(line).into_owned();
    console.execute_line(&line, client, true);
}

/// `SIntConfigVariable::SetValue` etc.
fn set_value(this: &SharedConfigManager, console: &mut Console, i: usize, value: SetTo) {
    if check_read_only(this, console, i) {
        return;
    }
    let def = this.borrow().vars[i].def;
    let line = match value {
        SetTo::Int(v) => def.serialize_int(v, CMDLINE_LENGTH),
        SetTo::Color(v) => def.serialize_color(v, CMDLINE_LENGTH),
        SetTo::Str(v) => def.serialize_str(&v, 2048),
    };
    execute_var_line(console, def, &line);
}

enum SetTo {
    Int(i32),
    Color(u32),
    Str(Vec<u8>),
}

/// `ResetToDefault`.
fn reset_to_default(this: &SharedConfigManager, console: &mut Console, i: usize) {
    let def = this.borrow().vars[i].def;
    let v = match def.kind {
        VarKind::Int { default, .. } => SetTo::Int(default),
        VarKind::Color { default, .. } => SetTo::Color(default),
        VarKind::Str { default, .. } => SetTo::Str(default.as_bytes().to_vec()),
    };
    set_value(this, console, i, v);
}

/// Public `SetValue` for client code (`SIntConfigVariable::SetValue`, ...).
pub fn set_int(this: &SharedConfigManager, console: &mut Console, name: &str, value: i32) {
    let i = index_of(&this.borrow().vars, name);
    if let Some(i) = i {
        set_value(this, console, i, SetTo::Int(value));
    }
}

pub fn set_color(this: &SharedConfigManager, console: &mut Console, name: &str, value: u32) {
    let i = index_of(&this.borrow().vars, name);
    if let Some(i) = i {
        set_value(this, console, i, SetTo::Color(value));
    }
}

pub fn set_string(this: &SharedConfigManager, console: &mut Console, name: &str, value: &str) {
    let i = index_of(&this.borrow().vars, name);
    if let Some(i) = i {
        set_value(this, console, i, SetTo::Str(value.as_bytes().to_vec()));
    }
}

/// `Con_Toggle`.
fn con_toggle(this: &SharedConfigManager, console: &mut Console, r: &mut ConResult) {
    let name = r.get_string(0).to_string();
    let found = {
        let m = this.borrow();
        m.vars
            .iter()
            .position(|v| v.def.flags & console.flag_mask() != 0 && v.def.script_name == name)
    };
    let Some(i) = found else {
        console.log_error("config", &format!("Invalid config variable: '{name}'"));
        return;
    };
    let def = this.borrow().vars[i].def;
    let v = match def.kind {
        VarKind::Int { get, .. } => {
            let eq = get(&console.config) == r.get_integer(1);
            SetTo::Int(r.get_integer(if eq { 2 } else { 1 }))
        }
        VarKind::Color { get, .. } => {
            let d = def.darkest_lighting();
            let a = def.alpha();
            let eq = get(&console.config) == r.get_color(1, d).pack_lighting(d, a);
            SetTo::Color(r.get_color(if eq { 2 } else { 1 }, d).pack_lighting(d, a))
        }
        VarKind::Str { get, .. } => {
            let eq = get(&console.config).as_bytes() == r.get_bytes(1);
            SetTo::Str(r.get_bytes(if eq { 2 } else { 1 }).to_vec())
        }
    };
    set_value(this, console, i, v);
}

/// `Con_ToggleStroke`.
fn con_toggle_stroke(this: &SharedConfigManager, console: &mut Console, r: &mut ConResult) {
    let name = r.get_string(1).to_string();
    let found = {
        let m = this.borrow();
        m.vars.iter().position(|v| {
            v.def.flags & console.flag_mask() != 0
                && matches!(v.def.kind, VarKind::Int { .. })
                && v.def.script_name == name
        })
    };
    let Some(i) = found else {
        console.log_error("config", &format!("Invalid config variable: '{name}'"));
        return;
    };
    let value = if r.get_integer(0) == 0 {
        r.get_integer(3)
    } else {
        r.get_integer(2)
    };
    set_value(this, console, i, SetTo::Int(value));
}
