//! `engine/favorites.h` + `engine/client/favorites.cpp` (`CFavorites`):
//! favorite servers, each a group of up to `MAX_SERVER_ADDRESSES`
//! addresses, with a per-group "allow ping" flag.

use std::collections::HashMap;

use renet_net::addr::{NetAddr, net_addr_url_str};

use crate::serverinfo::{MAX_SERVER_ADDRESSES, Tristate};

/// `IFavorites::CEntry`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FavoriteEntry {
    pub addrs: Vec<NetAddr>,
    pub allow_ping: bool,
}

/// `CFavorites`.
#[derive(Clone, Debug, Default)]
pub struct Favorites {
    entries: Vec<FavoriteEntry>,
    by_addr: HashMap<NetAddr, usize>,
}

impl Favorites {
    pub fn new() -> Self {
        Self::default()
    }

    fn entry(&self, addr: &NetAddr) -> Option<&FavoriteEntry> {
        self.by_addr.get(addr).map(|&i| &self.entries[i])
    }

    /// `IsFavorite`: `All` also when no address is passed.
    pub fn is_favorite(&self, addrs: &[NetAddr]) -> Tristate {
        let mut all = true;
        let mut none = true;
        for a in addrs {
            if !(all || none) {
                break;
            }
            if self.entry(a).is_some() {
                none = false;
            } else {
                all = false;
            }
        }
        tristate(all, none)
    }

    /// `IsPingAllowed`: only the addresses that are favorites count.
    pub fn is_ping_allowed(&self, addrs: &[NetAddr]) -> Tristate {
        let mut all = true;
        let mut none = true;
        for a in addrs {
            if !(all || none) {
                break;
            }
            let Some(e) = self.entry(a) else {
                continue;
            };
            if e.allow_ping {
                none = false;
            } else {
                all = false;
            }
        }
        tristate(all, none)
    }

    /// `Add`: a new group; the addresses are first removed from other groups
    /// (a group left empty is removed).
    pub fn add(&mut self, addrs: &[NetAddr]) {
        if addrs.is_empty() {
            log::error!(target: "client", "discarding empty favorite group");
            return;
        }
        for a in addrs {
            let Some(&index) = self.by_addr.get(a) else {
                continue;
            };
            let e = &mut self.entries[index];
            if let Some(j) = e.addrs.iter().position(|x| x == a) {
                self.by_addr.remove(a);
                e.addrs.swap_remove(j);
            }
            if e.addrs.is_empty() {
                self.remove_entry(index);
            }
        }
        let n = addrs.len().min(MAX_SERVER_ADDRESSES);
        let new_index = self.entries.len();
        for a in &addrs[..n] {
            self.by_addr.insert(*a, new_index);
        }
        self.entries.push(FavoriteEntry {
            addrs: addrs[..n].to_vec(),
            allow_ping: false,
        });
    }

    /// `AllowPing`.
    pub fn allow_ping(&mut self, addrs: &[NetAddr], allow_ping: bool) {
        for a in addrs {
            if let Some(&i) = self.by_addr.get(a) {
                self.entries[i].allow_ping = allow_ping;
            }
        }
    }

    /// `Remove`: removes every group one of the addresses belongs to.
    pub fn remove(&mut self, addrs: &[NetAddr]) {
        for a in addrs {
            let Some(&index) = self.by_addr.get(a) else {
                continue;
            };
            for x in self.entries[index].addrs.clone() {
                self.by_addr.remove(&x);
            }
            self.remove_entry(index);
        }
    }

    /// `AllEntries`.
    pub fn all_entries(&self) -> &[FavoriteEntry] {
        &self.entries
    }

    /// `RemoveEntry`: the last entry takes the place of the removed one.
    fn remove_entry(&mut self, index: usize) {
        let last = self.entries.pop().expect("entry exists");
        if index != self.entries.len() {
            self.entries[index] = last;
            for a in &self.entries[index].addrs {
                *self.by_addr.get_mut(a).expect("m_ByAddr.at") = index;
            }
        }
    }

    /// The lines `OnConfigSave` writes.
    pub fn save_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for e in &self.entries {
            if e.addrs.len() > 1 {
                lines.push("begin_favorite_group".to_string());
            }
            for a in &e.addrs {
                let addr = net_addr_url_str(a, true);
                let line = if !e.allow_ping {
                    format!("add_favorite {addr}")
                } else {
                    format!("add_favorite \"{addr}\" allow_ping")
                };
                lines.push(crate::strutil::copy_trunc_str(&line, 128));
            }
            if e.addrs.len() > 1 {
                lines.push("end_favorite_group".to_string());
            }
        }
        lines
    }

    /// `IFavorites::ConfigSaveCallback`.
    pub fn register_save_callback(
        this: &std::rc::Rc<std::cell::RefCell<Favorites>>,
        config: &renet_console::config::SharedConfigManager,
    ) {
        let me = this.clone();
        config
            .borrow_mut()
            .register_callback(std::rc::Rc::new(move |_c, w| {
                for line in me.borrow().save_lines() {
                    w.write_line(&line);
                }
            }));
    }
}

fn tristate(all: bool, none: bool) -> Tristate {
    if all {
        Tristate::All
    } else if none {
        Tristate::None
    } else {
        Tristate::Some
    }
}
