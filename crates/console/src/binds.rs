//! The console side of `src/game/client/components/binds.{h,cpp}` (`CBinds`):
//! the bind table, bind-string parsing (`shift+ctrl+a`), the `bind`,
//! `binds`, `unbind` and `unbindall` commands, the lines saved to the
//! config, the default binds and the press/release logic that runs them.
//!
//! Input state the component reads from the game client (pressed modifier
//! keys, whether chat/console/menus are open) is passed in by the caller.

use std::cell::RefCell;
use std::rc::Rc;

use crate::config::{ConfigWriter, SharedConfigManager};
use crate::console::{CLIENT_ID_UNSPECIFIED, ConResult, Console, LogLevel};
use crate::cstr;
use crate::flags::CFGFLAG_CLIENT;
use crate::keys::*;

/// `KeyModifier`.
pub mod key_modifier {
    pub const NONE: i32 = 0;
    pub const CTRL: i32 = 1;
    pub const ALT: i32 = 2;
    pub const SHIFT: i32 = 3;
    pub const GUI: i32 = 4;
    pub const COUNT: i32 = 5;
    pub const COMBINATION_COUNT: i32 = 1 << COUNT;
}
use key_modifier as km;

/// `BIND_PRINT_COLOR`.
pub const BIND_PRINT_COLOR: [u8; 3] = [255, 255, 204];

/// `CBindSlot`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BindSlot {
    pub key: i32,
    pub modifier_mask: i32,
}

/// `EMPTY_BIND_SLOT`.
pub const EMPTY_BIND_SLOT: BindSlot = BindSlot {
    key: KEY_UNKNOWN,
    modifier_mask: km::NONE,
};

/// `str_next_token(str, delim, buffer, buffer_size)` with its quirk of
/// skipping only one delimiter when several lead. Returns the token
/// (truncated to `buffer_size - 1` bytes, not UTF-8 aware) and the index
/// after it, or `None`.
pub fn str_next_token(
    s: &[u8],
    start: usize,
    delim: u8,
    buffer_size: usize,
) -> (Vec<u8>, Option<usize>) {
    let at = |i: usize| s.get(i).copied().unwrap_or(0);
    let mut lead = 0;
    while at(start + lead) == delim && at(start + lead) != 0 {
        lead += 1;
    }
    let tok = if lead > 1 { start + 1 } else { start + lead };
    if at(tok) == 0 {
        return (Vec::new(), None);
    }
    let mut len = 0;
    while at(tok + len) != 0 && at(tok + len) != delim {
        len += 1;
    }
    let len = if buffer_size > len {
        len
    } else {
        buffer_size - 1
    };
    (s[tok..tok + len].to_vec(), Some(tok + len))
}

/// `CBinds::GetBindSlot`.
pub fn get_bind_slot(bind: &str) -> BindSlot {
    get_bind_slot_ex(bind).0
}

/// [`get_bind_slot`], also telling whether upstream would read past the end
/// of the string (e.g. `ctrl+alt++a`: the key name is taken from one byte
/// after the terminating NUL). Here that name reads as empty.
#[doc(hidden)]
pub fn get_bind_slot_ex(bind: &str) -> (BindSlot, bool) {
    let s = cstr::c_bytes(bind.as_bytes());
    let at = |i: usize| s.get(i).copied().unwrap_or(0);
    let has_plus = |from: usize| s.get(from..).is_some_and(|r| r.contains(&b'+'));
    let mut mask = km::NONE;
    let (mut amod, mut pkey) = str_next_token(s, 0, b'+', 32);
    while !amod.is_empty() && pkey.is_some_and(|k| at(k) != 0) {
        let m = &amod;
        if cstr::comp_nocase(m, b"shift").is_eq() {
            mask |= 1 << km::SHIFT;
        } else if cstr::comp_nocase(m, b"ctrl").is_eq() {
            mask |= 1 << km::CTRL;
        } else if cstr::comp_nocase(m, b"alt").is_eq() {
            mask |= 1 << km::ALT;
        } else if cstr::comp_nocase(m, b"gui").is_eq() {
            mask |= 1 << km::GUI;
        } else {
            return (EMPTY_BIND_SLOT, false);
        }
        let k = pkey.unwrap();
        if has_plus(k + 1) {
            let (m2, k2) = str_next_token(s, k + 1, b'+', 32);
            amod = m2;
            pkey = k2;
            if pkey.is_none() {
                return (EMPTY_BIND_SLOT, false);
            }
        } else {
            break;
        }
    }
    let mut past_end = false;
    let name: Vec<u8> = if mask == km::NONE {
        amod
    } else {
        let k = pkey.unwrap() + 1;
        past_end = k > s.len();
        s.get(k..).unwrap_or(b"").to_vec()
    };
    let mut key = find_key_by_name(&name);
    if key == KEY_ESCAPE {
        key = KEY_UNKNOWN;
    }
    (
        BindSlot {
            key,
            modifier_mask: mask,
        },
        past_end,
    )
}

/// `CBinds::GetModifierName`.
pub fn modifier_name(modifier: i32) -> &'static str {
    match modifier {
        km::SHIFT => "shift",
        km::CTRL => "ctrl",
        km::ALT => "alt",
        km::GUI => "gui",
        _ => panic!("Modifier invalid: {modifier}"),
    }
}

/// `CBinds::GetModifierMaskOfKey`.
pub fn modifier_mask_of_key(key: i32) -> i32 {
    match key {
        KEY_LSHIFT | KEY_RSHIFT => 1 << km::SHIFT,
        KEY_LCTRL | KEY_RCTRL => 1 << km::CTRL,
        KEY_LALT | KEY_RALT => 1 << km::ALT,
        KEY_LGUI | KEY_RGUI => 1 << km::GUI,
        _ => km::NONE,
    }
}

/// `CBinds::GetModifierMask`: `pressed` says whether a key is held.
pub fn modifier_mask(pressed: impl Fn(i32) -> bool) -> i32 {
    let mut mask = 0;
    for key in [
        KEY_LSHIFT, KEY_RSHIFT, KEY_LCTRL, KEY_RCTRL, KEY_LALT, KEY_RALT, KEY_LGUI, KEY_RGUI,
    ] {
        if pressed(key) {
            mask |= modifier_mask_of_key(key);
        }
    }
    mask
}

/// `CBinds::GetKeyBindName` (buffer of `size` bytes).
pub fn key_bind_name(key: i32, modifier_mask: i32, size: usize) -> String {
    let mut buf = Vec::new();
    let mut append = |s: &[u8]| {
        for &c in s {
            if buf.len() >= size - 1 {
                break;
            }
            buf.push(c);
        }
        cstr::utf8_fix_truncation(&mut buf);
    };
    for modifier in km::CTRL..km::COUNT {
        if modifier_mask & (1 << modifier) != 0 {
            append(modifier_name(modifier).as_bytes());
            append(b"+");
        }
    }
    append(key_name(key).as_bytes());
    String::from_utf8_lossy(&buf).into_owned()
}

/// Input event flags (`IInput::FLAG_*`).
pub const FLAG_PRESS: i32 = 1 << 0;
pub const FLAG_RELEASE: i32 = 1 << 1;

/// `CBinds`.
pub struct Binds {
    bindings: Vec<Option<String>>,
    active: Vec<BindSlot>,
    /// `m_HandlingNewBind`.
    pub handling_new_bind: bool,
}

pub type SharedBinds = Rc<RefCell<Binds>>;

fn slot(key: i32, modifier: i32) -> usize {
    assert!((KEY_FIRST..KEY_LAST).contains(&key), "KeyId invalid");
    assert!(
        (km::NONE..km::COMBINATION_COUNT).contains(&modifier),
        "ModifierCombination invalid"
    );
    (modifier * KEY_LAST + key) as usize
}

impl Default for Binds {
    fn default() -> Self {
        Self::new()
    }
}

impl Binds {
    pub fn new() -> Self {
        Binds {
            bindings: vec![None; (km::COMBINATION_COUNT * KEY_LAST) as usize],
            active: Vec::new(),
            handling_new_bind: false,
        }
    }

    /// `Bind` (an empty string unbinds).
    pub fn bind(&mut self, console: &Console, key: i32, s: &str, free_only: bool, modifier: i32) {
        let i = slot(key, modifier);
        if free_only && self.bindings[i].is_some() {
            return;
        }
        self.bindings[i] = None;
        let name = key_bind_name(key, modifier, 128);
        if s.is_empty() {
            console.log_color(
                LogLevel::Info,
                BIND_PRINT_COLOR,
                "binds",
                &format!("unbound {name}"),
            );
        } else {
            self.bindings[i] = Some(s.to_string());
            console.log_color(
                LogLevel::Info,
                BIND_PRINT_COLOR,
                "binds",
                &format!("bound {name} = {s}"),
            );
        }
    }

    /// `UnbindAll`.
    pub fn unbind_all(&mut self) {
        self.bindings.iter_mut().for_each(|b| *b = None);
    }

    /// `Get` ("" when unbound).
    pub fn get(&self, key: i32, modifier: i32) -> &str {
        self.bindings[slot(key, modifier)].as_deref().unwrap_or("")
    }

    /// `GetKey`: the name of the first key bound to exactly `bind`.
    pub fn get_key(&self, bind: &str, size: usize) -> String {
        for modifier in km::NONE..km::COMBINATION_COUNT {
            for key in KEY_FIRST..KEY_LAST {
                let b = self.get(key, modifier);
                if !b.is_empty() && b == bind {
                    return key_bind_name(key, modifier, size);
                }
            }
        }
        String::new()
    }

    /// `GetKeyBindCommand`: `bind <name> "<escaped command>"`.
    pub fn key_bind_command(&self, modifier: i32, key: i32) -> String {
        let name = key_bind_name(key, modifier, 128);
        let cmd = self.bindings[slot(key, modifier)].as_deref().unwrap_or("");
        let size = cmd.len() * 2 + name.len() + 16;
        let mut buf = cstr::copy_trunc(format!("bind {name} \"").as_bytes(), size);
        let room = size - buf.len();
        buf.extend_from_slice(&cstr::escape(cmd.as_bytes(), room));
        for &c in b"\"" {
            if buf.len() < size - 1 {
                buf.push(c);
            }
        }
        cstr::utf8_fix_truncation(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    }

    /// `ConfigSaveCallback`.
    pub fn save(&self, w: &mut ConfigWriter) {
        w.write_line("unbindall");
        for modifier in km::NONE..km::COMBINATION_COUNT {
            for key in KEY_FIRST..KEY_LAST {
                if self.bindings[slot(key, modifier)].is_some() {
                    w.write_line(&self.key_bind_command(modifier, key));
                }
            }
        }
    }

    /// `SetDefaults`.
    pub fn set_defaults(&mut self, console: &mut Console) {
        self.unbind_all();
        let defaults: &[(i32, &str)] = &[
            (KEY_F1, "toggle_local_console"),
            (KEY_F2, "toggle_remote_console"),
            (KEY_TAB, "+scoreboard"),
            (KEY_EQUALS, "+statboard"),
            (KEY_F10, "screenshot"),
            (KEY_A, "+left"),
            (KEY_D, "+right"),
            (KEY_SPACE, "+jump"),
            (KEY_MOUSE_1, "+fire"),
            (KEY_MOUSE_2, "+hook"),
            (KEY_LSHIFT, "+emote"),
            (KEY_RETURN, "+show_chat; chat all"),
            (KEY_RIGHT, "spectate_next"),
            (KEY_LEFT, "spectate_previous"),
            (KEY_RSHIFT, "+spectate"),
            (KEY_1, "+weapon1"),
            (KEY_2, "+weapon2"),
            (KEY_3, "+weapon3"),
            (KEY_4, "+weapon4"),
            (KEY_5, "+weapon5"),
            (KEY_MOUSE_WHEEL_UP, "+prevweapon"),
            (KEY_MOUSE_WHEEL_DOWN, "+nextweapon"),
            (KEY_T, "+show_chat; chat all"),
            (KEY_Y, "+show_chat; chat team"),
            (KEY_U, "+show_chat"),
            (KEY_I, "+show_chat; chat all /c "),
            (KEY_F3, "vote yes"),
            (KEY_F4, "vote no"),
            (KEY_K, "kill"),
            (KEY_Q, "say /spec"),
            (KEY_P, "say /pause"),
        ];
        for &(k, s) in defaults {
            self.bind(console, k, s, false, km::NONE);
        }
        console.config.cl_race_binds_set = 0;
        self.set_ddrace_binds(console, false);
    }

    /// `SetDDRaceBinds`.
    pub fn set_ddrace_binds(&mut self, console: &mut Console, free_only: bool) {
        if console.config.cl_race_binds_set < 1 {
            let binds: &[(i32, &str)] = &[
                (KEY_KP_PLUS, "zoom+"),
                (KEY_KP_MINUS, "zoom-"),
                (KEY_KP_MULTIPLY, "zoom"),
                (KEY_PAUSE, "say /pause"),
                (KEY_UP, "+jump"),
                (KEY_LEFT, "+left"),
                (KEY_RIGHT, "+right"),
                (KEY_LEFTBRACKET, "+prevweapon"),
                (KEY_RIGHTBRACKET, "+nextweapon"),
                (KEY_C, "say /rank"),
                (KEY_V, "say /info"),
                (KEY_B, "say /top5"),
                (KEY_S, "+showhookcoll"),
                (KEY_X, "toggle cl_dummy 0 1"),
                (KEY_H, "toggle cl_dummy_hammer 0 1"),
                (KEY_SLASH, "+show_chat; chat all /"),
                (KEY_KP_0, "say /emote normal 999999"),
                (KEY_KP_1, "say /emote happy 999999"),
                (KEY_KP_2, "say /emote angry 999999"),
                (KEY_KP_3, "say /emote pain 999999"),
                (KEY_KP_4, "say /emote surprise 999999"),
                (KEY_KP_5, "say /emote blink 999999"),
                (KEY_MINUS, "spectate_previous"),
                (KEY_EQUALS, "spectate_next"),
            ];
            for &(k, s) in binds {
                self.bind(console, k, s, free_only, km::NONE);
            }
        }
        if console.config.cl_race_binds_set < 2 {
            let dont_modify_spectate = free_only && self.get(KEY_MOUSE_3, km::NONE) != "+spectate";
            self.bind(
                console,
                KEY_MOUSE_3,
                "toggle_scoreboard_cursor; +spectate",
                dont_modify_spectate,
                km::NONE,
            );
            self.bind(
                console,
                KEY_LALT,
                "toggle_scoreboard_cursor",
                free_only,
                km::NONE,
            );
        }
        if console.config.cl_race_binds_set < 3 {
            self.bind(console, KEY_W, "+jump", free_only, km::NONE);
        }
        console.config.cl_race_binds_set = 3;
    }

    /// `OnConsoleInit`: registers the save callback and the commands, then
    /// applies the defaults.
    pub fn register(this: &SharedBinds, console: &mut Console, config: &SharedConfigManager) {
        let b = this.clone();
        config.borrow_mut().register_callback(Rc::new(
            move |_c: &Console, w: &mut ConfigWriter| b.borrow().save(w),
        ));
        let b = this.clone();
        console.register(
            "bind",
            "s[key] ?r[command]",
            CFGFLAG_CLIENT,
            Rc::new(move |c: &mut Console, r: &mut ConResult| con_bind(&b, c, r)),
            "Bind key to execute a command or view keybindings",
        );
        let b = this.clone();
        console.register(
            "binds",
            "?s[key]",
            CFGFLAG_CLIENT,
            Rc::new(move |c: &mut Console, r: &mut ConResult| con_binds(&b, c, r)),
            "Print command executed by this keybinding or all binds",
        );
        let b = this.clone();
        console.register(
            "unbind",
            "s[key]",
            CFGFLAG_CLIENT,
            Rc::new(move |c: &mut Console, r: &mut ConResult| {
                let name = r.get_string(0).to_string();
                let s = get_bind_slot(&name);
                if s.key == 0 {
                    c.log_color(
                        LogLevel::Info,
                        BIND_PRINT_COLOR,
                        "binds",
                        &format!("key {name} not found"),
                    );
                    return;
                }
                b.borrow_mut().bind(c, s.key, "", false, s.modifier_mask);
            }),
            "Unbind key",
        );
        let b = this.clone();
        console.register(
            "unbindall",
            "",
            CFGFLAG_CLIENT,
            Rc::new(move |_c: &mut Console, _r: &mut ConResult| b.borrow_mut().unbind_all()),
            "Unbind all keys",
        );
        this.borrow_mut().set_defaults(console);
    }
}

fn con_bind(b: &SharedBinds, c: &mut Console, r: &mut ConResult) {
    let name = r.get_string(0).to_string();
    let s = get_bind_slot(&name);
    if s.key == 0 {
        c.log_color(
            LogLevel::Info,
            BIND_PRINT_COLOR,
            "binds",
            &format!("key {name} not found"),
        );
        return;
    }
    if r.num_arguments() == 1 {
        con_binds(b, c, r);
        return;
    }
    let cmd = r.get_string(1).to_string();
    b.borrow_mut().bind(c, s.key, &cmd, false, s.modifier_mask);
}

fn con_binds(b: &SharedBinds, c: &mut Console, r: &mut ConResult) {
    let binds = b.borrow();
    if r.num_arguments() == 1 {
        let name = r.get_string(0).to_string();
        let s = get_bind_slot(&name);
        if s.key == 0 {
            c.log_color(
                LogLevel::Info,
                BIND_PRINT_COLOR,
                "binds",
                &format!("key '{name}' not found"),
            );
        } else if binds.bindings[slot(s.key, s.modifier_mask)].is_none() {
            c.log_color(
                LogLevel::Info,
                BIND_PRINT_COLOR,
                "binds",
                &format!("{name} is not bound"),
            );
        } else {
            c.log_color(
                LogLevel::Info,
                BIND_PRINT_COLOR,
                "binds",
                &binds.key_bind_command(s.modifier_mask, s.key),
            );
        }
    } else {
        for modifier in km::NONE..km::COMBINATION_COUNT {
            for key in KEY_FIRST..KEY_LAST {
                if binds.bindings[slot(key, modifier)].is_some() {
                    c.log_color(
                        LogLevel::Info,
                        BIND_PRINT_COLOR,
                        "binds",
                        &binds.key_bind_command(modifier, key),
                    );
                }
            }
        }
    }
}

/// `CBinds::OnInput`. `pressed_modifiers` is [`modifier_mask`] of the
/// current keyboard state; `ui_active` is true while chat, console or menus
/// are open (binds are then not released).
pub fn on_input(
    this: &SharedBinds,
    console: &mut Console,
    key: i32,
    flags: i32,
    pressed_modifiers: i32,
    ui_active: bool,
) -> bool {
    if flags & (FLAG_PRESS | FLAG_RELEASE) == 0 {
        return false;
    }
    let key_modifier_mask = modifier_mask_of_key(key);
    let mask = pressed_modifiers & !key_modifier_mask;
    let mut handled = false;
    let get = |m: i32, k: i32| this.borrow().bindings[slot(k, m)].clone();

    if flags & FLAG_PRESS != 0 {
        let active = this.borrow().active.iter().find(|b| b.key == key).copied();
        match active {
            None => {
                this.borrow_mut().handling_new_bind = true;
                let press = |m: i32, console: &mut Console| {
                    let copy = get(m, key).unwrap_or_default();
                    console.execute_line_stroked(true, &copy, CLIENT_ID_UNSPECIFIED, true);
                    this.borrow_mut().active.push(BindSlot {
                        key,
                        modifier_mask: m,
                    });
                };
                if get(mask, key).is_some() {
                    press(mask, console);
                    handled = true;
                } else if get(km::NONE, key).is_some()
                    && mask != ((1 << km::CTRL) | (1 << km::SHIFT))
                    && mask != ((1 << km::GUI) | (1 << km::SHIFT))
                {
                    press(km::NONE, console);
                    handled = true;
                }
                this.borrow_mut().handling_new_bind = false;
            }
            Some(a) => {
                if let Some(copy) = get(a.modifier_mask, a.key) {
                    console.execute_line_stroked(true, &copy, CLIENT_ID_UNSPECIFIED, true);
                }
                handled = true;
            }
        }
    }

    if flags & FLAG_RELEASE != 0 {
        let release = |b: BindSlot, console: &mut Console| {
            if ui_active {
                return;
            }
            if let Some(copy) = get(b.modifier_mask, b.key) {
                console.execute_line_stroked(false, &copy, CLIENT_ID_UNSPECIFIED, true);
            }
        };
        let pos = this.borrow().active.iter().position(|b| b.key == key);
        if let Some(p) = pos {
            let b = this.borrow().active[p];
            release(b, console);
            // the executed line may have changed the list; upstream erases
            // through the iterator it found before executing
            let mut me = this.borrow_mut();
            if p < me.active.len() {
                me.active.remove(p);
            }
            handled = true;
        }
        if key_modifier_mask != km::NONE {
            loop {
                let pos = this
                    .borrow()
                    .active
                    .iter()
                    .position(|b| b.modifier_mask & key_modifier_mask != 0);
                let Some(p) = pos else { break };
                let b = this.borrow().active[p];
                release(b, console);
                let mut me = this.borrow_mut();
                if p < me.active.len() {
                    me.active.remove(p);
                }
                handled = true;
            }
        }
    }
    handled
}

/// `CBindsSpecial::OnInput`: only F-keys (not F5 while the menu is open).
pub fn special_on_input(
    this: &SharedBinds,
    console: &mut Console,
    key: i32,
    flags: i32,
    pressed_modifiers: i32,
    ui_active: bool,
    menus_active: bool,
) -> bool {
    if flags & (FLAG_PRESS | FLAG_RELEASE) == 0 {
        return false;
    }
    if ((KEY_F1..=KEY_F12).contains(&key) || (KEY_F13..=KEY_F24).contains(&key))
        && (key != KEY_F5 || !menus_active)
    {
        return on_input(this, console, key, flags, pressed_modifiers, ui_active);
    }
    false
}
