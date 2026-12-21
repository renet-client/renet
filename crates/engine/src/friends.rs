//! `engine/friends.h` + `engine/client/friends.cpp` (`CFriends`): the
//! friend list (and, with `foes`, the foe list).
//!
//! `g_Config.m_ClFriendsIgnoreClan` is passed in as `ignore_clan`.

use std::cell::RefCell;
use std::rc::Rc;

use renet_console::config::SharedConfigManager;
use renet_console::{CFGFLAG_CLIENT, ColorHSLA, Console, OUTPUT_LEVEL_STANDARD};

use crate::serverinfo::{MAX_CLAN_LENGTH, MAX_NAME_LENGTH};
use crate::strutil::{copy_trunc_str, quickhash};

pub const FRIEND_NO: i32 = 0;
pub const FRIEND_CLAN: i32 = 1;
pub const FRIEND_PLAYER: i32 = 2;
/// `IFriends::MAX_FRIENDS`.
pub const MAX_FRIENDS: usize = 4096;

/// `CFriendInfo`. An empty name is a whole-clan entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FriendInfo {
    pub name: String,
    pub clan: String,
    pub name_hash: u32,
    pub clan_hash: u32,
}

/// `CFriends`.
#[derive(Clone, Debug, Default)]
pub struct Friends {
    friends: Vec<FriendInfo>,
    foes: bool,
}

impl Friends {
    pub fn new(foes: bool) -> Self {
        Friends {
            friends: Vec::new(),
            foes,
        }
    }

    pub fn is_foes(&self) -> bool {
        self.foes
    }

    /// The foes flag `Init(Foes)` sets (decides the saved command names).
    pub fn set_foes(&mut self, foes: bool) {
        self.foes = foes;
    }

    /// `Init`: registers `add_friend`/`remove_friend`/`friends` (or the
    /// `_foe` variants) and the config save callback.
    pub fn init(
        this: &Rc<RefCell<Friends>>,
        console: &mut Console,
        config: Option<&SharedConfigManager>,
        foes: bool,
    ) {
        this.borrow_mut().foes = foes;
        if let Some(cfg) = config {
            let me = this.clone();
            cfg.borrow_mut()
                .register_callback(Rc::new(move |_console, w| {
                    for line in me.borrow().save_lines() {
                        w.write_line(&line);
                    }
                }));
        }
        let (add, remove, list, add_help, remove_help, list_help) = if foes {
            (
                "add_foe",
                "remove_foe",
                "foes",
                "Add a foe",
                "Remove a foe",
                "List foes",
            )
        } else {
            (
                "add_friend",
                "remove_friend",
                "friends",
                "Add a friend",
                "Remove a friend",
                "List friends",
            )
        };
        let me = this.clone();
        console.register(
            add,
            "s[name] ?s[clan]",
            CFGFLAG_CLIENT,
            Rc::new(move |c, r| {
                let ignore = c.config.cl_friends_ignore_clan != 0;
                me.borrow_mut()
                    .add_friend(r.get_string(0), r.get_string(1), ignore);
            }),
            add_help,
        );
        let me = this.clone();
        console.register(
            remove,
            "s[name] ?s[clan]",
            CFGFLAG_CLIENT,
            Rc::new(move |c, r| {
                let ignore = c.config.cl_friends_ignore_clan != 0;
                me.borrow_mut()
                    .remove_friend(r.get_string(0), r.get_string(1), ignore);
            }),
            remove_help,
        );
        let me = this.clone();
        console.register(
            list,
            "",
            CFGFLAG_CLIENT,
            Rc::new(move |c, _r| {
                for line in me.borrow().list_lines() {
                    let color = ColorHSLA::from_packed(c.config.cl_message_highlight_color, false)
                        .to_rgba();
                    c.print(
                        OUTPUT_LEVEL_STANDARD,
                        if me.borrow().foes { "foes" } else { "friends" },
                        &line,
                        color,
                    );
                }
            }),
            list_help,
        );
    }

    /// `NumFriends`.
    pub fn num_friends(&self) -> usize {
        self.friends.len()
    }

    /// `GetFriend`.
    ///
    /// # Panics
    /// On an invalid index.
    pub fn get_friend(&self, index: usize) -> &FriendInfo {
        assert!(index < self.friends.len(), "Invalid Index: {index}");
        &self.friends[index]
    }

    pub fn all(&self) -> &[FriendInfo] {
        &self.friends
    }

    fn clan_matches(f: &FriendInfo, clan_hash: u32, clan: &str, ignore_clan: bool) -> bool {
        (ignore_clan && !f.name.is_empty()) || (f.clan_hash == clan_hash && f.clan == clan)
    }

    /// `GetFriendState`.
    pub fn get_friend_state(&self, name: &str, clan: &str, ignore_clan: bool) -> i32 {
        let mut result = FRIEND_NO;
        let name_hash = quickhash(name.as_bytes());
        let clan_hash = quickhash(clan.as_bytes());
        for f in &self.friends {
            if Self::clan_matches(f, clan_hash, clan, ignore_clan) {
                if f.name.is_empty() {
                    result = FRIEND_CLAN;
                } else if f.name_hash == name_hash && f.name == name {
                    result = FRIEND_PLAYER;
                    break;
                }
            }
        }
        result
    }

    /// `IsFriend`.
    pub fn is_friend(&self, name: &str, clan: &str, players_only: bool, ignore_clan: bool) -> bool {
        let name_hash = quickhash(name.as_bytes());
        let clan_hash = quickhash(clan.as_bytes());
        self.friends.iter().any(|f| {
            Self::clan_matches(f, clan_hash, clan, ignore_clan)
                && ((!players_only && f.name.is_empty())
                    || (f.name_hash == name_hash && f.name == name))
        })
    }

    /// `AddFriend`.
    pub fn add_friend(&mut self, name: &str, clan: &str, ignore_clan: bool) {
        if self.friends.len() == MAX_FRIENDS || (name.is_empty() && clan.is_empty()) {
            return;
        }
        let name_hash = quickhash(name.as_bytes());
        let clan_hash = quickhash(clan.as_bytes());
        if self.friends.iter().any(|f| {
            (f.name_hash == name_hash && f.name == name)
                && Self::clan_matches(f, clan_hash, clan, ignore_clan)
        }) {
            return;
        }
        self.friends.push(FriendInfo {
            name: copy_trunc_str(name, MAX_NAME_LENGTH),
            clan: copy_trunc_str(clan, MAX_CLAN_LENGTH),
            name_hash,
            clan_hash,
        });
    }

    /// `RemoveFriend(name, clan)`.
    pub fn remove_friend(&mut self, name: &str, clan: &str, ignore_clan: bool) {
        let name_hash = quickhash(name.as_bytes());
        let clan_hash = quickhash(clan.as_bytes());
        if let Some(i) = self.friends.iter().position(|f| {
            (f.name_hash == name_hash && f.name == name)
                && Self::clan_matches(f, clan_hash, clan, ignore_clan)
        }) {
            self.remove_friend_index(i);
        }
    }

    /// `RemoveFriend(Index)`.
    pub fn remove_friend_index(&mut self, index: usize) {
        assert!(index < self.friends.len(), "Invalid Index: {index}");
        self.friends.remove(index);
    }

    /// The lines `friends`/`foes` prints (`Name: %s, Clan: %s`).
    pub fn list_lines(&self) -> Vec<String> {
        self.friends
            .iter()
            .map(|f| copy_trunc_str(&format!("Name: {}, Clan: {}", f.name, f.clan), 128))
            .collect()
    }

    /// The lines `ConfigSaveCallback` writes.
    pub fn save_lines(&self) -> Vec<String> {
        const BUF: usize = 128;
        const END: usize = BUF - 4;
        let escape = |line: &mut Vec<u8>, s: &str| {
            let room = END.saturating_sub(line.len());
            let e = renet_console::cstr::escape(s.as_bytes(), room);
            line.extend_from_slice(&e);
        };
        let append = |line: &mut Vec<u8>, s: &[u8]| {
            let room = BUF - 1 - line.len().min(BUF - 1);
            line.extend_from_slice(&s[..s.len().min(room)]);
        };
        self.friends
            .iter()
            .map(|f| {
                let mut line: Vec<u8> = if self.foes {
                    b"add_foe ".to_vec()
                } else {
                    b"add_friend ".to_vec()
                };
                append(&mut line, b"\"");
                escape(&mut line, &f.name);
                append(&mut line, b"\" \"");
                escape(&mut line, &f.clan);
                append(&mut line, b"\"");
                String::from_utf8_lossy(&line).into_owned()
            })
            .collect()
    }
}
