//! Port of `src/engine/console.h` + `src/engine/shared/console.{h,cpp}`
//! (`IConsole` / `CConsole`): the command interpreter.
//!
//! The command list is the same singly linked, name-sorted list as upstream
//! (kept in an arena with indices) so that ordering, lookup and the known
//! quirks of `AddCommandSorted`/`DeregisterTemp` behave identically.

use std::rc::Rc;

use crate::color::{ColorHSLA, ColorRGBA, console_color_parse};
use crate::config::Config;
use crate::cstr::{self, c_bytes};
use crate::flags::*;
use crate::linereader::LineReader;

pub const OUTPUT_LEVEL_STANDARD: i32 = 0;
pub const OUTPUT_LEVEL_ADDINFO: i32 = 1;
pub const OUTPUT_LEVEL_DEBUG: i32 = 2;

pub const TEMPCMD_NAME_LENGTH: usize = 64;
pub const TEMPCMD_HELP_LENGTH: usize = 192;
pub const TEMPCMD_PARAMS_LENGTH: usize = 96;
pub const CMDLINE_LENGTH: usize = 512;

pub const CLIENT_ID_UNSPECIFIED: i32 = -1;
pub const CLIENT_ID_GAME: i32 = -2;
pub const CLIENT_ID_NO_GAME: i32 = -3;

pub const FILE_RECURSION_LIMIT: i32 = 16;

pub const MAX_CLIENTS: i32 = 128;

const CONSOLE_MAX_STR_LENGTH: usize = 8192;

/// `IStorage::TYPE_*` values passed through to [`ConsoleStorage`].
pub const STORAGE_TYPE_SAVE: i32 = 0;
pub const STORAGE_TYPE_ALL: i32 = -1;
pub const STORAGE_TYPE_ABSOLUTE: i32 = -2;

/// `IConsole::EAccessLevel`. The order matters (`>=` comparisons).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum AccessLevel {
    #[default]
    Admin,
    Moderator,
    Helper,
    User,
}

impl AccessLevel {
    /// `CConsole::AccessLevelToEnum`.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "0" | "admin" => AccessLevel::Admin,
            "1" | "moderator" => AccessLevel::Moderator,
            "2" | "helper" => AccessLevel::Helper,
            "3" | "all" => AccessLevel::User,
            _ => return None,
        })
    }

    /// `CConsole::AccessLevelToString`.
    pub fn as_str(self) -> &'static str {
        match self {
            AccessLevel::Admin => "admin",
            AccessLevel::Moderator => "moderator",
            AccessLevel::Helper => "helper",
            AccessLevel::User => "all",
        }
    }
}

/// `LEVEL` from `base/log.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Error = 0,
    Warn = 1,
    Info = 2,
    Debug = 3,
    Trace = 4,
}

/// `IConsole::ToLogLevel`.
pub fn to_log_level(console_level: i32) -> LogLevel {
    match console_level {
        OUTPUT_LEVEL_STANDARD => LogLevel::Info,
        OUTPUT_LEVEL_ADDINFO => LogLevel::Debug,
        OUTPUT_LEVEL_DEBUG => LogLevel::Trace,
        _ => panic!("Invalid log level: {console_level}"),
    }
}

/// `IConsole::ToLogLevelFilter`.
pub fn to_log_level_filter(console_level: i32) -> i32 {
    assert!(
        (-3..=2).contains(&console_level),
        "Invalid log level filter: {console_level}"
    );
    console_level + 2
}

/// One message the console logs (`log_log` / `log_log_color`).
#[derive(Clone, Debug, PartialEq)]
pub struct LogMessage {
    pub level: LogLevel,
    pub system: String,
    pub line: String,
    /// `LOG_COLOR` when the message was printed with a non-default colour and
    /// `console_enable_colors` is on.
    pub color: Option<[u8; 3]>,
}

/// Where the console writes its output; the host decides how to show it.
pub type LogSink = Rc<dyn Fn(&LogMessage)>;

/// The file system access the console needs for `exec` (`IStorage::OpenFile`
/// followed by reading the whole file).
pub trait ConsoleStorage {
    fn read_file(&self, filename: &str, storage_type: i32) -> Option<Vec<u8>>;
}

/// `FCommandCallback`.
pub type CommandFn = Rc<dyn Fn(&mut Console, &mut ConResult)>;
/// `FChainCommandCallback`: gets the chained-over callback as `next`.
pub type ChainFn = Rc<dyn Fn(&mut Console, &mut ConResult, &dyn Fn(&mut Console, &mut ConResult))>;
/// `FGetVictimsCommandCallback`.
pub type GetVictimsFn = Rc<dyn Fn(i32, &str) -> Option<Vec<i32>>>;
/// `FTeeHistorianCommandCallback`.
pub type TeeHistorianFn = Rc<dyn Fn(i32, i32, &str, &ConResult)>;
/// `FUnknownCommandCallback`: returns true if it handled the line.
pub type UnknownCommandFn = Rc<dyn Fn(&mut Console, &str) -> bool>;
/// `FCanUseCommandCallback`.
pub type CanUseCommandFn = Rc<dyn Fn(i32, &CommandInfo) -> bool>;

/// A command's callback; `Chain` is what `CConsole::Chain` installs
/// (`Con_Chain` + `CChain`).
#[derive(Clone)]
pub enum Callback {
    /// Temporary commands have no callback (upstream: `nullptr`).
    None,
    Plain(CommandFn),
    Chain(ChainFn, Rc<Callback>),
}

impl Callback {
    pub fn invoke(&self, console: &mut Console, result: &mut ConResult) {
        match self {
            // Upstream would call a null function pointer here.
            Callback::None => {}
            Callback::Plain(f) => f(console, result),
            Callback::Chain(chain, inner) => {
                let inner = inner.clone();
                chain(console, result, &move |c, r| inner.invoke(c, r))
            }
        }
    }

    /// `TraverseChain`: the innermost callback.
    pub fn innermost(&self) -> &Callback {
        let mut cb = self;
        while let Callback::Chain(_, inner) = cb {
            cb = inner;
        }
        cb
    }
}

/// `ICommandInfo` (a snapshot of one command's metadata).
#[derive(Clone, Debug, PartialEq)]
pub struct CommandInfo {
    pub name: String,
    pub help: String,
    pub params: String,
    pub flags: i32,
    pub access_level: AccessLevel,
    pub temp: bool,
}

impl CommandInfo {
    /// `CCommand::TakesClientId`.
    pub fn takes_client_id(&self) -> bool {
        takes_client_id(self.params.as_bytes())
    }
}

fn takes_client_id(params: &[u8]) -> bool {
    let mut pos = 0;
    let mut param = params.first().copied().unwrap_or(0);
    while param != 0 {
        if param == b'v' {
            return true;
        }
        param = next_param(params, &mut pos);
    }
    false
}

struct Command {
    name: String,
    help: String,
    params: String,
    flags: i32,
    temp: bool,
    callback: Callback,
    access_level: AccessLevel,
    next: Option<usize>,
}

impl Command {
    fn info(&self) -> CommandInfo {
        CommandInfo {
            name: self.name.clone(),
            help: self.help.clone(),
            params: self.params.clone(),
            flags: self.flags,
            access_level: self.access_level,
            temp: self.temp,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum ArgRef {
    At(usize),
    Static(&'static [u8]),
}

/// `CResult::CVictim`.
#[derive(Clone, Debug, Default)]
struct Victim {
    special: Vec<u8>,
    id: Option<i32>,
}

const MAX_VICTIM_LENGTH: usize = 16;

/// `IConsole::IResult` / `CConsole::CResult`: the parsed arguments a
/// callback receives.
#[derive(Clone)]
pub struct ConResult {
    storage: Vec<u8>,
    args_start: usize,
    command: usize,
    args: Vec<ArgRef>,
    victims: Vec<Victim>,
    pub client_id: i32,
}

const PARSEARGS_OK: i32 = 0;
const PARSEARGS_MISSING_VALUE: i32 = 1;
const PARSEARGS_INVALID_INTEGER: i32 = 2;
const PARSEARGS_INVALID_COLOR: i32 = 3;
const PARSEARGS_INVALID_FLOAT: i32 = 4;

fn cstr_at(buf: &[u8], at: usize) -> &[u8] {
    c_bytes(&buf[at.min(buf.len())..])
}

fn as_str(b: &[u8]) -> &str {
    match std::str::from_utf8(b) {
        Ok(s) => s,
        Err(e) => std::str::from_utf8(&b[..e.valid_up_to()]).unwrap(),
    }
}

impl ConResult {
    /// `CResult(int ClientId)`.
    pub fn new(client_id: i32) -> Self {
        ConResult {
            storage: vec![0; CONSOLE_MAX_STR_LENGTH + 1],
            args_start: 0,
            command: 0,
            args: Vec::new(),
            victims: Vec::new(),
            client_id,
        }
    }

    /// `NumArguments`.
    pub fn num_arguments(&self) -> i32 {
        self.args.len() as i32
    }

    /// The command name as typed (`m_pCommand`).
    pub fn command(&self) -> &str {
        as_str(cstr_at(&self.storage, self.command))
    }

    fn arg_bytes(&self, index: usize) -> &[u8] {
        match self.args[index] {
            ArgRef::At(at) => cstr_at(&self.storage, at),
            ArgRef::Static(s) => s,
        }
    }

    /// `GetString`, as raw bytes.
    pub fn get_bytes(&self, index: u32) -> &[u8] {
        if index as usize >= self.args.len() {
            return b"";
        }
        self.arg_bytes(index as usize)
    }

    /// `GetString`.
    pub fn get_string(&self, index: u32) -> &str {
        as_str(self.get_bytes(index))
    }

    /// `GetInteger`.
    pub fn get_integer(&self, index: u32) -> i32 {
        if index as usize >= self.args.len() {
            return 0;
        }
        cstr::str_toint(self.arg_bytes(index as usize)).unwrap_or(0)
    }

    /// `GetFloat`.
    pub fn get_float(&self, index: u32) -> f32 {
        if index as usize >= self.args.len() {
            return 0.0;
        }
        cstr::str_tofloat(self.arg_bytes(index as usize)).unwrap_or(0.0)
    }

    /// `GetColor`.
    pub fn get_color(&self, index: u32, darkest_lighting: f32) -> ColorHSLA {
        if index as usize >= self.args.len() {
            return ColorHSLA::rgb(0.0, 0.0, 0.0);
        }
        console_color_parse(self.arg_bytes(index as usize), darkest_lighting)
            .unwrap_or(ColorHSLA::rgb(0.0, 0.0, 0.0))
    }

    /// `RemoveArgument`.
    pub fn remove_argument(&mut self, index: u32) {
        assert!((index as usize) < self.args.len(), "invalid argument index");
        self.args.remove(index as usize);
    }

    /// `GetVictim`.
    pub fn get_victim(&self, slot: u32) -> i32 {
        let v = self
            .victims
            .get(slot as usize)
            .unwrap_or_else(|| panic!("victim slot {slot} out of range"));
        v.id.unwrap_or_else(|| panic!("victim {slot} has no value"))
    }

    /// Number of victim slots (`m_vVictims.size()`).
    pub fn num_victims(&self) -> usize {
        self.victims.len()
    }

    fn set_victim(&mut self, slot: usize, victim: i32) {
        assert!(slot < self.victims.len(), "victim slot {slot} out of range");
        assert!(
            (0..MAX_CLIENTS).contains(&victim),
            "Victim ID {victim} out of range [0, {}]",
            MAX_CLIENTS - 1
        );
        self.victims[slot].id = Some(victim);
    }

    fn add_victim(&mut self, victim: &[u8]) {
        let mut v = Victim::default();
        match cstr::str_toint(victim) {
            Some(value) if (0..MAX_CLIENTS).contains(&value) => v.id = Some(value),
            _ => v.special = cstr::copy_trunc(victim, MAX_VICTIM_LENGTH),
        }
        self.victims.push(v);
    }

    fn add_argument(&mut self, arg: ArgRef) {
        self.args.push(arg);
    }

    fn last_arg(&self) -> &[u8] {
        // GetString(NumArguments() - 1) with unsigned wrap-around → ""
        self.get_bytes((self.num_arguments() as u32).wrapping_sub(1))
    }
}

/// `CConsole::NextParam`.
fn next_param(format: &[u8], pos: &mut usize) -> u8 {
    let at = |i: usize| format.get(i).copied().unwrap_or(0);
    if at(*pos) != 0 {
        *pos += 1;
        if at(*pos) == b'[' {
            while at(*pos) != b']' {
                if at(*pos) == 0 {
                    return 0;
                }
                *pos += 1;
            }
            *pos += 1;
            if at(*pos) == b' ' {
                *pos += 1;
            }
        }
    }
    at(*pos)
}

/// `CParsedCommand`: one `;`-separated part of a line.
struct ParsedCommand {
    start: usize,
    end: usize,
    next_part: Option<usize>,
}

impl ParsedCommand {
    fn new(s: &[u8], start: usize, interpret_semicolons: bool) -> Self {
        let mut end = start;
        let mut in_string = false;
        let mut escaping = false;
        let mut next_part = None;
        while end < s.len() && s[end] != 0 {
            let c = s[end];
            if escaping {
                escaping = false;
            } else if c == b'"' {
                in_string = !in_string;
            } else if in_string && c == b'\\' {
                escaping = true;
            }
            if !in_string && interpret_semicolons {
                if c == b';' {
                    next_part = Some(end + 1);
                    break;
                } else if c == b'#' {
                    break;
                }
            }
            end += 1;
        }
        ParsedCommand {
            start,
            end,
            next_part,
        }
    }

    fn length(&self) -> usize {
        self.end - self.start + 1
    }
}

struct ExecutionQueueEntry {
    command: usize,
    result: ConResult,
}

/// `CConsole`.
pub struct Console {
    flag_mask: i32,
    store_commands: bool,
    commands: Vec<Option<Command>>,
    free_slots: Vec<usize>,
    first_command: Option<usize>,
    recycle_list: Option<usize>,
    exec_stack: Vec<String>,
    storage: Option<Rc<dyn ConsoleStorage>>,
    execution_queue: Vec<ExecutionQueueEntry>,
    get_victims: Option<GetVictimsFn>,
    tee_historian: Option<TeeHistorianFn>,
    unknown_command: Option<UnknownCommandFn>,
    can_use_command: Option<CanUseCommandFn>,
    cheated: bool,
    sink: LogSink,
    /// The config values (`g_Config`). The console reads
    /// `console_enable_colors`, `sv_test_cmds` and `sv_map` from it; the
    /// config variables registered by [`crate::ConfigManager`] write it.
    pub config: Config,
}

/// Handle to a registered command (stable until a temporary command is
/// removed by `deregister_temp_all`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandId(usize);

impl Console {
    /// `CConsole(int FlagMask)` / `CreateConsole`. Registers `echo`, `exec`,
    /// `access_level`, `access_status` and `cmdlist` like upstream.
    pub fn new(flag_mask: i32) -> Self {
        let mut c = Console {
            flag_mask,
            store_commands: true,
            commands: Vec::new(),
            free_slots: Vec::new(),
            first_command: None,
            recycle_list: None,
            exec_stack: Vec::new(),
            storage: None,
            execution_queue: Vec::new(),
            get_victims: None,
            tee_historian: None,
            unknown_command: None,
            can_use_command: None,
            cheated: false,
            sink: Rc::new(|_: &LogMessage| {}),
            config: Config::default(),
        };
        c.register(
            "echo",
            "r[text]",
            CFGFLAG_SERVER,
            Rc::new(con_echo),
            "Echo the text",
        );
        c.register(
            "exec",
            "r[file]",
            CFGFLAG_SERVER | CFGFLAG_CLIENT,
            Rc::new(con_exec),
            "Execute the specified file",
        );
        c.register(
            "access_level",
            "s[command] ?s['admin'|'moderator'|'helper'|'all']",
            CFGFLAG_SERVER,
            Rc::new(con_command_access),
            "Specify command accessibility for given access level",
        );
        c.register(
            "access_status",
            "s['admin'|'moderator'|'helper'|'all']",
            CFGFLAG_SERVER,
            Rc::new(con_command_status),
            "List all commands which are accessible for given access level",
        );
        c.register(
            "cmdlist",
            "",
            CFGFLAG_SERVER | CFGFLAG_CHAT,
            Rc::new(|c: &mut Console, _: &mut ConResult| {
                c.print_command_list(AccessLevel::User, CMDFLAG_PRACTICE)
            }),
            "List all commands which are accessible for users",
        );
        c
    }

    /// `Init`: gives the console its storage.
    pub fn set_storage(&mut self, storage: Rc<dyn ConsoleStorage>) {
        self.storage = Some(storage);
    }

    /// Where log output goes (the C++ writes to the global logger).
    pub fn set_log_sink(&mut self, sink: LogSink) {
        self.sink = sink;
    }

    /// `log_log` from inside the console and its callbacks.
    pub fn log(&self, level: LogLevel, system: &str, line: &str) {
        (self.sink)(&LogMessage {
            level,
            system: system.to_string(),
            line: line.to_string(),
            color: None,
        });
    }

    /// `log_log_color`: always carries the colour.
    pub fn log_color(&self, level: LogLevel, color: [u8; 3], system: &str, line: &str) {
        (self.sink)(&LogMessage {
            level,
            system: system.to_string(),
            line: line.to_string(),
            color: Some(color),
        });
    }

    pub fn log_info(&self, system: &str, line: &str) {
        self.log(LogLevel::Info, system, line);
    }

    pub fn log_error(&self, system: &str, line: &str) {
        self.log(LogLevel::Error, system, line);
    }

    /// `Print`.
    pub fn print(&self, level: i32, from: &str, s: &str, color: ColorRGBA) {
        let log_level = to_log_level(level);
        let color = if self.config.console_enable_colors != 0 && color != CONSOLE_DEFAULT_COLOR {
            Some([
                (color.x * 255.0 + 0.5) as u8,
                (color.y * 255.0 + 0.5) as u8,
                (color.z * 255.0 + 0.5) as u8,
            ])
        } else {
            None
        };
        (self.sink)(&LogMessage {
            level: log_level,
            system: from.to_string(),
            line: s.to_string(),
            color,
        });
    }

    fn print_std(&self, from: &str, s: &str) {
        self.print(OUTPUT_LEVEL_STANDARD, from, s, CONSOLE_DEFAULT_COLOR);
    }

    pub fn flag_mask(&self) -> i32 {
        self.flag_mask
    }

    pub fn set_flag_mask(&mut self, flag_mask: i32) {
        self.flag_mask = flag_mask;
    }

    pub fn cheated(&self) -> bool {
        self.cheated
    }

    pub fn set_get_victims_command_callback(&mut self, f: Option<GetVictimsFn>) {
        self.get_victims = f;
    }

    pub fn set_tee_historian_command_callback(&mut self, f: Option<TeeHistorianFn>) {
        self.tee_historian = f;
    }

    /// `SetUnknownCommandCallback`; `None` is `EmptyUnknownCommandCallback`.
    pub fn set_unknown_command_callback(&mut self, f: Option<UnknownCommandFn>) {
        self.unknown_command = f;
    }

    pub fn set_can_use_command_callback(&mut self, f: Option<CanUseCommandFn>) {
        self.can_use_command = f;
    }

    fn alloc(&mut self, temp: bool) -> usize {
        let c = Command {
            name: String::new(),
            help: String::new(),
            params: String::new(),
            flags: 0,
            temp,
            callback: Callback::None,
            access_level: AccessLevel::Admin,
            next: None,
        };
        match self.free_slots.pop() {
            Some(i) => {
                self.commands[i] = Some(c);
                i
            }
            None => {
                self.commands.push(Some(c));
                self.commands.len() - 1
            }
        }
    }

    fn cmd(&self, i: usize) -> &Command {
        self.commands[i].as_ref().expect("dangling command")
    }

    fn cmd_mut(&mut self, i: usize) -> &mut Command {
        self.commands[i].as_mut().expect("dangling command")
    }

    fn iter_list(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.first_command, move |&i| self.cmd(i).next)
    }

    /// Every command in list order (sorted by name, upstream quirks included).
    pub fn command_list(&self) -> Vec<CommandInfo> {
        self.iter_list().map(|i| self.cmd(i).info()).collect()
    }

    /// Metadata of a command by handle.
    pub fn command_info(&self, id: CommandId) -> CommandInfo {
        self.cmd(id.0).info()
    }

    /// `FirstCommandInfo` + `NextCommandInfo` as an iterator.
    pub fn command_infos(&self, client_id: i32, flag_mask: i32) -> Vec<CommandId> {
        self.iter_list()
            .filter(|&i| {
                self.cmd(i).flags & flag_mask != 0
                    && self.can_use_command(client_id, &self.cmd(i).info())
            })
            .map(CommandId)
            .collect()
    }

    /// `GetCommandInfo`.
    pub fn get_command_info(&self, name: &str, flag_mask: i32, temp: bool) -> Option<CommandInfo> {
        self.iter_list()
            .map(|i| self.cmd(i))
            .find(|c| {
                c.flags & flag_mask != 0
                    && c.temp == temp
                    && cstr::comp_nocase(c.name.as_bytes(), name.as_bytes()).is_eq()
            })
            .map(|c| c.info())
    }

    /// `PossibleCommands`: names containing `s` (ASCII case-insensitive) in
    /// list order.
    pub fn possible_commands(&self, s: &str, flag_mask: i32, temp: bool) -> Vec<String> {
        self.iter_list()
            .map(|i| self.cmd(i))
            .filter(|c| {
                c.flags & flag_mask != 0
                    && c.temp == temp
                    && cstr::find_nocase(c.name.as_bytes(), s.as_bytes()).is_some()
            })
            .map(|c| c.name.clone())
            .collect()
    }

    fn find_command(&self, name: &[u8], flag_mask: i32) -> Option<usize> {
        self.iter_list().find(|&i| {
            let c = self.cmd(i);
            c.flags & flag_mask != 0 && cstr::comp_nocase(c.name.as_bytes(), name).is_eq()
        })
    }

    /// Handle of the command `FindCommand` would return.
    pub fn find(&self, name: &str, flag_mask: i32) -> Option<CommandId> {
        self.find_command(name.as_bytes(), flag_mask).map(CommandId)
    }

    fn can_use_command(&self, client_id: i32, info: &CommandInfo) -> bool {
        if client_id == CLIENT_ID_UNSPECIFIED
            || client_id == CLIENT_ID_GAME
            || client_id == CLIENT_ID_NO_GAME
        {
            return true;
        }
        assert!(client_id >= 0, "Invalid ClientId: {client_id}");
        match &self.can_use_command {
            None => true,
            Some(f) => f(client_id, info),
        }
    }

    /// `AddCommandSorted`, including the upstream quirk: inserting in front
    /// of a single-element list drops that element from the list.
    fn add_command_sorted(&mut self, idx: usize) {
        let name = self.cmd(idx).name.clone();
        match self.first_command {
            Some(first) if cstr::comp(name.as_bytes(), self.cmd(first).name.as_bytes()).is_gt() => {
                let mut p = first;
                loop {
                    let next = self.cmd(p).next;
                    if next.is_none()
                        || cstr::comp(name.as_bytes(), self.cmd(next.unwrap()).name.as_bytes())
                            .is_le()
                    {
                        self.cmd_mut(idx).next = next;
                        self.cmd_mut(p).next = Some(idx);
                        break;
                    }
                    p = next.unwrap();
                }
            }
            first => {
                let keep = first.filter(|&f| self.cmd(f).next.is_some());
                self.cmd_mut(idx).next = keep;
                self.first_command = Some(idx);
            }
        }
    }

    /// `Register`.
    pub fn register(
        &mut self,
        name: &str,
        params: &str,
        flags: i32,
        callback: CommandFn,
        help: &str,
    ) -> CommandId {
        let (idx, add) = match self.find_command(name.as_bytes(), flags) {
            Some(i) => (i, false),
            None => (self.alloc(false), true),
        };
        let c = self.cmd_mut(idx);
        c.callback = Callback::Plain(callback);
        c.name = name.to_string();
        c.help = help.to_string();
        c.params = params.to_string();
        c.flags = flags;
        c.temp = false;
        if add {
            self.add_command_sorted(idx);
        }
        if flags & CFGFLAG_CHAT != 0 {
            self.cmd_mut(idx).access_level = AccessLevel::User;
        }
        CommandId(idx)
    }

    /// `RegisterTemp`.
    pub fn register_temp(&mut self, name: &str, params: &str, flags: i32, help: &str) {
        let idx = match self.recycle_list {
            Some(r) => {
                self.recycle_list = self.cmd(r).next;
                r
            }
            None => self.alloc(true),
        };
        let c = self.cmd_mut(idx);
        c.name = cstr::copy_trunc_str(name, TEMPCMD_NAME_LENGTH);
        c.help = cstr::copy_trunc_str(help, TEMPCMD_HELP_LENGTH);
        c.params = cstr::copy_trunc_str(params, TEMPCMD_PARAMS_LENGTH);
        c.callback = Callback::None;
        c.flags = flags;
        c.temp = true;
        self.add_command_sorted(idx);
    }

    /// `DeregisterTemp` (exact, case-sensitive name).
    pub fn deregister_temp(&mut self, name: &str) {
        let Some(first) = self.first_command else {
            return;
        };
        let mut removed = None;
        if self.cmd(first).temp && self.cmd(first).name == name {
            removed = Some(first);
            self.first_command = self.cmd(first).next;
        } else {
            let mut p = first;
            while let Some(n) = self.cmd(p).next {
                if self.cmd(n).temp && self.cmd(n).name == name {
                    removed = Some(n);
                    self.cmd_mut(p).next = self.cmd(n).next;
                    break;
                }
                p = n;
            }
        }
        if let Some(r) = removed {
            self.cmd_mut(r).next = self.recycle_list;
            self.recycle_list = Some(r);
        }
    }

    /// `DeregisterTempAll`.
    pub fn deregister_temp_all(&mut self) {
        while let Some(f) = self.first_command {
            if !self.cmd(f).temp {
                break;
            }
            self.first_command = self.cmd(f).next;
        }
        let mut cur = self.first_command;
        while let Some(p) = cur {
            let Some(n) = self.cmd(p).next else { break };
            if self.cmd(n).temp {
                let mut nn = Some(n);
                while let Some(x) = nn {
                    if !self.cmd(x).temp {
                        break;
                    }
                    nn = self.cmd(x).next;
                }
                self.cmd_mut(p).next = nn;
            }
            cur = self.cmd(p).next;
        }
        // m_TempCommands.Reset(): every temporary command is gone.
        for (i, slot) in self.commands.iter_mut().enumerate() {
            if slot.as_ref().is_some_and(|c| c.temp) {
                *slot = None;
                self.free_slots.push(i);
            }
        }
        self.recycle_list = None;
    }

    /// `Chain`.
    pub fn chain(&mut self, name: &str, chain: ChainFn) {
        let idx = self
            .find_command(name.as_bytes(), self.flag_mask)
            .unwrap_or_else(|| panic!("Invalid command to chain: '{name}'"));
        let c = self.cmd_mut(idx);
        let inner = std::mem::replace(&mut c.callback, Callback::None);
        c.callback = Callback::Chain(chain, Rc::new(inner));
    }

    /// `StoreCommands`.
    pub fn store_commands(&mut self, store: bool) {
        if !store {
            let queue = std::mem::take(&mut self.execution_queue);
            for mut entry in queue {
                let cb = match self.commands.get(entry.command).and_then(|c| c.as_ref()) {
                    Some(c) => c.callback.clone(),
                    None => continue,
                };
                cb.invoke(self, &mut entry.result);
            }
        }
        self.store_commands = store;
    }

    /// `ParseStart`.
    fn parse_start(result: &mut ConResult, s: &[u8], length: usize) {
        let len = length.min(result.storage.len());
        let copied = cstr::copy_trunc(s, len);
        result.storage[..copied.len()].copy_from_slice(&copied);
        result.storage[copied.len()] = 0;
        let st = &mut result.storage;
        let mut p = cstr::skip_whitespaces(st, 0);
        result.command = p;
        p = cstr::skip_to_whitespace(st, p);
        if st[p] != 0 {
            st[p] = 0;
            p += 1;
        }
        result.args_start = p;
    }

    /// `ParseArgs`.
    fn parse_args(result: &mut ConResult, format: &[u8]) -> i32 {
        let at = |b: &Vec<u8>, i: usize| b.get(i).copied().unwrap_or(0);
        let mut p = result.args_start;
        let mut optional = false;
        result.victims.clear();
        let mut fpos = 0;
        let mut command = format.first().copied().unwrap_or(0);
        while command != 0 {
            if command == b'?' {
                optional = true;
                command = next_param(format, &mut fpos);
                continue;
            }
            p = cstr::skip_whitespaces(&result.storage, p);
            if at(&result.storage, p) == 0 {
                if !optional {
                    return PARSEARGS_MISSING_VALUE;
                }
                while command != 0 {
                    if command == b'v' {
                        result.add_victim(b"me");
                        break;
                    }
                    command = next_param(format, &mut fpos);
                }
                return PARSEARGS_OK;
            }
            if result.storage[p] == b'"' {
                p += 1;
                result.add_argument(ArgRef::At(p));
                let mut dst = p;
                while at(&result.storage, p) != b'"' {
                    if result.storage[p] == b'\\' {
                        let n = at(&result.storage, p + 1);
                        if n == b'\\' || n == b'"' {
                            p += 1;
                        }
                    } else if result.storage[p] == 0 {
                        return PARSEARGS_MISSING_VALUE;
                    }
                    result.storage[dst] = result.storage[p];
                    dst += 1;
                    p += 1;
                }
                result.storage[dst] = 0;
                p += 1;
            } else {
                result.add_argument(ArgRef::At(p));
                if command == b'r' {
                    return PARSEARGS_OK;
                }
                p = cstr::skip_to_whitespace(&result.storage, p);
                if at(&result.storage, p) != 0 {
                    result.storage[p] = 0;
                    p += 1;
                }
            }

            match command {
                b'v' => {
                    let victim = result.last_arg().to_vec();
                    if victim.is_empty() {
                        return PARSEARGS_MISSING_VALUE;
                    }
                    result.add_victim(&victim);
                }
                b'i' => match cstr::str_toint(result.last_arg()) {
                    Some(v) if v != i32::MAX && v != i32::MIN => {}
                    _ => return PARSEARGS_INVALID_INTEGER,
                },
                b'c' => {
                    if console_color_parse(result.last_arg(), 0.0).is_none() {
                        return PARSEARGS_INVALID_COLOR;
                    }
                }
                b'f' => match cstr::str_tofloat(result.last_arg()) {
                    Some(v) if v != f32::MAX && v != f32::MIN_POSITIVE => {}
                    _ => return PARSEARGS_INVALID_FLOAT,
                },
                _ => {}
            }
            command = next_param(format, &mut fpos);
        }
        PARSEARGS_OK
    }

    /// `LineIsValid`.
    pub fn line_is_valid(&self, line: &str) -> bool {
        let s = c_bytes(line.as_bytes());
        if s.is_empty() {
            return false;
        }
        let mut pos = Some(0);
        while let Some(start) = pos {
            let mut result = ConResult::new(CLIENT_ID_UNSPECIFIED);
            let parsed = ParsedCommand::new(s, start, true);
            Self::parse_start(&mut result, &s[parsed.start..], parsed.length());
            let cmd_name = cstr_at(&result.storage, result.command).to_vec();
            let Some(idx) = self.find_command(&cmd_name, self.flag_mask) else {
                return false;
            };
            let params = self.cmd(idx).params.clone();
            if Self::parse_args(&mut result, params.as_bytes()) != 0 {
                return false;
            }
            pos = parsed.next_part.filter(|&n| n < s.len());
        }
        true
    }

    /// `ExecuteLine`: press, then release.
    pub fn execute_line(&mut self, line: &str, client_id: i32, interpret_semicolons: bool) {
        self.execute_line_stroked(true, line, client_id, interpret_semicolons);
        self.execute_line_stroked(false, line, client_id, interpret_semicolons);
    }

    /// `ExecuteLine(pStr)` with the default arguments.
    pub fn exec(&mut self, line: &str) {
        self.execute_line(line, CLIENT_ID_UNSPECIFIED, true);
    }

    /// `ExecuteLineFlag`.
    pub fn execute_line_flag(
        &mut self,
        line: &str,
        flag_mask: i32,
        client_id: i32,
        interpret_semicolons: bool,
    ) {
        let temp = self.flag_mask;
        self.flag_mask = flag_mask;
        self.execute_line(line, client_id, interpret_semicolons);
        self.flag_mask = temp;
    }

    /// `ExecuteLineStroked`.
    pub fn execute_line_stroked(
        &mut self,
        stroke: bool,
        line: &str,
        client_id: i32,
        mut interpret_semicolons: bool,
    ) {
        let mut s = c_bytes(line.as_bytes());
        if let Some(rest) = s.strip_prefix(b"mc;") {
            interpret_semicolons = true;
            s = rest;
        }
        let mut pos = (!s.is_empty()).then_some(0usize);
        while let Some(start) = pos {
            let mut result = ConResult::new(client_id);
            let parsed = ParsedCommand::new(s, start, interpret_semicolons);
            Self::parse_start(&mut result, &s[parsed.start..], parsed.length());
            let next = parsed.next_part.filter(|&n| n < s.len());
            if result.storage[result.command] == 0 {
                if parsed.next_part.is_some() {
                    pos = next;
                    continue;
                }
                return;
            }
            let cmd_name = cstr_at(&result.storage, result.command).to_vec();
            let mask = if client_id == CLIENT_ID_GAME {
                self.flag_mask | CFGFLAG_GAME
            } else {
                self.flag_mask
            };
            let Some(idx) = self.find_command(&cmd_name, mask) else {
                if stroke {
                    let handled = match self.unknown_command.clone() {
                        Some(f) => f(self, as_str(&s[start..])),
                        None => false,
                    };
                    if !handled {
                        let msg = if self.flag_mask & CFGFLAG_CHAT != 0 {
                            format!(
                                "No such command: {}. Use /cmdlist for a list of all commands.",
                                as_str(&cmd_name)
                            )
                        } else {
                            format!("No such command: {}.", as_str(&cmd_name))
                        };
                        self.print_std("chatresp", &trunc_fmt(&msg, CMDLINE_LENGTH + 32));
                    }
                }
                pos = next;
                continue;
            };
            if !self.execute_command(stroke, idx, &mut result) {
                return;
            }
            pos = next;
        }
    }

    /// `ExecuteCommand`.
    fn execute_command(&mut self, stroke: bool, idx: usize, result: &mut ConResult) -> bool {
        let flags = self.cmd(idx).flags;
        let cmd_name = result.command().to_string();
        if result.client_id == CLIENT_ID_GAME && flags & CFGFLAG_GAME == 0 {
            if !stroke {
                return true;
            }
            self.print_std(
                "console",
                &trunc_fmt(
                    &format!("Command '{cmd_name}' cannot be executed from a map."),
                    CMDLINE_LENGTH + 64,
                ),
            );
        } else if result.client_id == CLIENT_ID_NO_GAME && flags & CFGFLAG_GAME != 0 {
            if !stroke {
                return true;
            }
            self.print_std(
                "console",
                &trunc_fmt(
                    &format!("Command '{cmd_name}' cannot be executed from a non-map config file."),
                    CMDLINE_LENGTH + 64,
                ),
            );
            let map = self.config.sv_map.clone();
            self.print_std(
                "console",
                &trunc_fmt(
                    &format!("Hint: Put the command in '{map}.cfg' instead of '{map}.map.cfg' "),
                    CMDLINE_LENGTH + 64,
                ),
            );
        } else if self.can_use_command(result.client_id, &self.cmd(idx).info()) {
            let mut is_stroke_command = false;
            if result.storage[result.command] == b'+' {
                result.add_argument(ArgRef::Static(if stroke { b"1" } else { b"0" }));
                is_stroke_command = true;
            }
            if !stroke && !is_stroke_command {
                return true;
            }
            let params = self.cmd(idx).params.clone();
            let error = Self::parse_args(result, params.as_bytes());
            if error != 0 {
                let last = as_str(result.last_arg()).to_string();
                let msg = match error {
                    PARSEARGS_INVALID_INTEGER => format!("{last} is not a valid integer."),
                    PARSEARGS_INVALID_COLOR => format!("{last} is not a valid color."),
                    PARSEARGS_INVALID_FLOAT => format!("{last} is not a valid decimal number."),
                    _ => format!(
                        "Invalid arguments. Usage: {} {}",
                        self.cmd(idx).name,
                        params
                    ),
                };
                self.print_std("chatresp", &trunc_fmt(&msg, CMDLINE_LENGTH + 64));
            } else if self.store_commands && flags & CFGFLAG_STORE != 0 {
                self.execution_queue.push(ExecutionQueueEntry {
                    command: idx,
                    result: result.clone(),
                });
            } else if flags & CMDFLAG_TEST != 0 && self.config.sv_test_cmds == 0 {
                self.print_std("console", "Test commands aren't allowed, enable them with 'sv_test_cmds 1' in your initial config.");
                return false;
            } else {
                if let Some(th) = self.tee_historian.clone()
                    && flags & CFGFLAG_NONTEEHISTORIC == 0
                {
                    let name = self.cmd(idx).name.clone();
                    th(result.client_id, self.flag_mask, &name, result);
                }
                let mut fan_out_slot: Option<usize> = None;
                let mut fan_out_ids = Vec::new();
                for slot in 0..result.victims.len() {
                    if result.victims[slot].special.is_empty() {
                        continue;
                    }
                    let special = as_str(&result.victims[slot].special).to_string();
                    let victims = self
                        .get_victims
                        .as_ref()
                        .and_then(|f| f(result.client_id, &special));
                    let Some(victims) = victims else {
                        self.log_error("console", &format!("Invalid victim '{special}'"));
                        return false;
                    };
                    if victims.len() != 1 && fan_out_slot.is_some() {
                        self.log_error("console", "Only one parameter may target multiple clients");
                        return false;
                    }
                    if victims.len() == 1 {
                        result.set_victim(slot, victims[0]);
                    } else {
                        fan_out_slot = Some(slot);
                        fan_out_ids = victims;
                    }
                }
                let cb = self.cmd(idx).callback.clone();
                match fan_out_slot {
                    None => cb.invoke(self, result),
                    Some(slot) => {
                        for id in fan_out_ids {
                            result.set_victim(slot, id);
                            cb.invoke(self, result);
                        }
                    }
                }
                // the command may have been replaced meanwhile; upstream reads
                // the flags through the same pointer again
                let flags_now = self
                    .commands
                    .get(idx)
                    .and_then(|c| c.as_ref())
                    .map_or(flags, |c| c.flags);
                if flags_now & CMDFLAG_TEST != 0 {
                    self.cheated = true;
                }
            }
        } else if stroke {
            self.print_std(
                "console",
                &trunc_fmt(
                    &format!("Access for command {cmd_name} denied."),
                    CMDLINE_LENGTH + 32,
                ),
            );
        }
        true
    }

    /// `ExecuteFile`.
    pub fn execute_file(
        &mut self,
        filename: &str,
        client_id: i32,
        log_failure: bool,
        storage_type: i32,
    ) -> bool {
        let mut count = 0;
        for cur in self.exec_stack.iter().rev() {
            count += 1;
            if cur == filename || count > FILE_RECURSION_LIMIT {
                return false;
            }
        }
        let Some(storage) = self.storage.clone() else {
            self.log_error("console", "Storage is not initialized");
            return false;
        };
        self.exec_stack.push(filename.to_string());
        let mut success = false;
        match storage
            .read_file(filename, storage_type)
            .and_then(LineReader::open)
        {
            Some(mut reader) => {
                self.log_info("console", &format!("executing '{filename}'"));
                while let Some(line) = reader.next() {
                    let line = as_str(line).to_string();
                    self.execute_line(&line, client_id, true);
                }
                success = true;
            }
            None => {
                if log_failure {
                    self.log_error("console", &format!("failed to open '{filename}'"));
                }
            }
        }
        self.exec_stack.pop();
        success
    }

    /// `ParseArguments`: command line arguments.
    pub fn parse_arguments(&mut self, args: &[&str]) {
        let mut i = 0;
        while i < args.len() {
            let a = args[i];
            if a == "-f" {
                if args.len() - i > 1 {
                    self.execute_file(
                        args[i + 1],
                        CLIENT_ID_UNSPECIFIED,
                        true,
                        STORAGE_TYPE_ABSOLUTE,
                    );
                }
                i += 1;
            } else if a == "-s" || a == "--silent" {
                // skip silent param
            } else {
                self.execute_line(a, CLIENT_ID_UNSPECIFIED, true);
            }
            i += 1;
        }
    }

    /// `PrintCommandList`.
    fn print_command_list(&mut self, min_access_level: AccessLevel, exclude_flag_mask: i32) {
        let mut buf = String::new();
        let mut used = 0usize;
        let mut lines = Vec::new();
        for i in self.iter_list() {
            let c = self.cmd(i);
            if c.flags & self.flag_mask != 0
                && c.flags & exclude_flag_mask == 0
                && c.access_level >= min_access_level
            {
                let length = c.name.len();
                if used + length + 2 < 240 {
                    if used > 0 {
                        used += 2;
                        buf.push_str(", ");
                    }
                    buf.push_str(&c.name);
                    used += length;
                } else {
                    lines.push(std::mem::take(&mut buf));
                    buf = cstr::copy_trunc_str(&c.name, 240);
                    used = length;
                }
            }
        }
        if used > 0 {
            lines.push(buf);
        }
        for l in lines {
            self.print_std("chatresp", &l);
        }
    }

    /// The `int` values of `InitChecksum`'s command entries: the first two
    /// name bytes plus 12 bits identifying the innermost callback. Upstream
    /// takes those bits from the function's address; here they come from
    /// the callback's `Rc` address. Returns `(m_NumCommands, entries)`.
    pub fn checksum_commands(&self, max: usize) -> (i32, Vec<i32>) {
        let mut out = Vec::new();
        let mut n = 0;
        for i in self.iter_list() {
            if out.len() < max {
                let c = self.cmd(i);
                let bits = match c.callback.innermost() {
                    Callback::Plain(f) => (Rc::as_ptr(f) as *const u8 as usize & 0xfff) as i32,
                    _ => 0,
                };
                let b = c.name.as_bytes();
                let b0 = b.first().copied().unwrap_or(0) as i32;
                let b1 = b.get(1).copied().unwrap_or(0) as i32;
                out.push(b0 | (b1 << 8) | (bits << 16));
            }
            n += 1;
        }
        (n, out)
    }

    fn set_access_level(&mut self, idx: usize, level: AccessLevel) {
        self.cmd_mut(idx).access_level = level;
    }
}

/// `CONSOLE_DEFAULT_COLOR`.
pub const CONSOLE_DEFAULT_COLOR: ColorRGBA = ColorRGBA::new(1.0, 1.0, 1.0, 1.0);

/// `str_format` into a buffer of `size` bytes (truncating UTF-8 safely).
pub(crate) fn trunc_fmt(s: &str, size: usize) -> String {
    cstr::copy_trunc_str(s, size)
}

fn con_echo(c: &mut Console, r: &mut ConResult) {
    let s = r.get_string(0).to_string();
    c.log_info("console", &s);
}

fn con_exec(c: &mut Console, r: &mut ConResult) {
    let f = r.get_string(0).to_string();
    c.execute_file(&f, r.client_id, true, STORAGE_TYPE_ALL);
}

fn con_command_access(c: &mut Console, r: &mut ConResult) {
    let name = r.get_string(0).to_string();
    let size = CMDLINE_LENGTH + 64;
    let Some(idx) = c.find_command(name.as_bytes(), CFGFLAG_SERVER) else {
        c.print_std(
            "console",
            &trunc_fmt(&format!("No such command: '{name}'."), size),
        );
        return;
    };
    let en = |b: bool| if b { "enabled" } else { "disabled" };
    let is = if r.num_arguments() == 2 {
        let Some(level) = AccessLevel::parse(r.get_string(1)) else {
            c.log_error(
                "console",
                &format!("Invalid access level '{}'. Allowed values are admin, moderator, helper and all.", r.get_string(1)),
            );
            return;
        };
        c.set_access_level(idx, level);
        "is now"
    } else {
        "is"
    };
    let lvl = c.cmd(idx).access_level;
    c.print_std(
        "console",
        &trunc_fmt(
            &format!(
                "moderator access for '{name}' {is} {}",
                en(lvl >= AccessLevel::Moderator)
            ),
            size,
        ),
    );
    c.print_std(
        "console",
        &trunc_fmt(
            &format!(
                "helper access for '{name}' {is} {}",
                en(lvl >= AccessLevel::Helper)
            ),
            size,
        ),
    );
    c.print_std(
        "console",
        &trunc_fmt(
            &format!(
                "user access for '{name}' {is} {}",
                en(lvl >= AccessLevel::User)
            ),
            size,
        ),
    );
}

fn con_command_status(c: &mut Console, r: &mut ConResult) {
    match AccessLevel::parse(r.get_string(0)) {
        None => c.log_error(
            "console",
            &format!(
                "Invalid access level '{}'. Allowed values are admin, moderator, helper and all.",
                r.get_string(0)
            ),
        ),
        Some(level) => c.print_command_list(level, 0),
    }
}
