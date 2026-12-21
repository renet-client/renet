//! `engine/client/serverbrowser_ping_cache.{h,cpp}`: measured pings per IP
//! address, persisted in `ddnet-cache.sqlite3` (table `server_pings`).

use std::collections::HashMap;

use renet_net::addr::{NETTYPE_TW7, NetAddr, net_addr_from_str, net_addr_str};
use rusqlite::Connection;

use crate::sqlite::{handle_error, sqlite_open};
use crate::storage::Storage;

const SYSTEM: &str = "serverbrowse_ping_cache";

/// Console output of the ping cache (`IConsole::Print`, standard level).
pub type PrintFn = Box<dyn Fn(&str, &str)>;

/// `CServerBrowserPingCache`.
pub struct PingCache {
    disk: Option<Connection>,
    entries: HashMap<NetAddr, i32>,
    print: PrintFn,
}

impl std::fmt::Debug for PingCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PingCache")
            .field("entries", &self.entries.len())
            .finish()
    }
}

fn lookup_key(addr: &NetAddr) -> NetAddr {
    let mut a = *addr;
    a.type_ &= !NETTYPE_TW7;
    a.port = 0;
    a
}

impl PingCache {
    /// `CreateServerBrowserPingCache`: opens (and creates) the database in
    /// the save directory; without one the cache only lives in memory.
    pub fn new(storage: &Storage, print: PrintFn) -> PingCache {
        let mut cache = PingCache {
            disk: None,
            entries: HashMap::new(),
            print,
        };
        let Some(conn) = sqlite_open(storage, "ddnet-cache.sqlite3") else {
            (cache.print)(SYSTEM, "failed to open ddnet-cache.sqlite3");
            return cache;
        };
        const TABLE: &str = "CREATE TABLE IF NOT EXISTS server_pings (ip_address TEXT PRIMARY KEY NOT NULL, ping INTEGER NOT NULL, utc_timestamp TEXT NOT NULL)";
        if handle_error(
            conn.execute_batch(TABLE),
            "sqlite3_exec(pSqlite, TABLE, nullptr, nullptr, nullptr)",
        )
        .is_err()
        {
            (cache.print)(SYSTEM, "failed to create server_pings table");
            return cache;
        }
        cache.disk = Some(conn);
        cache
    }

    /// A cache without a database (what the C++ falls back to when the
    /// database cannot be opened).
    pub fn in_memory(print: PrintFn) -> PingCache {
        PingCache {
            disk: None,
            entries: HashMap::new(),
            print,
        }
    }

    /// `Load`: merges the stored pings into the cache.
    pub fn load(&mut self) {
        let Some(conn) = &self.disk else {
            return;
        };
        let mut new_entries = Vec::new();
        let mut warned = false;
        let result: rusqlite::Result<()> = (|| {
            let mut stmt = handle_error(
                conn.prepare_cached("SELECT ip_address, ping FROM server_pings"),
                "sqlite3_prepare_v2",
            )?;
            let mut rows = handle_error(stmt.query([]), "sqlite3_reset(m_pLoadStmt.get())")?;
            while let Some(row) = handle_error(rows.next(), "sqlite3_step(m_pLoadStmt.get())")? {
                let ip: String = row.get::<_, Option<String>>(0)?.unwrap_or_default();
                let ping: i32 = row.get::<_, Option<i64>>(1)?.unwrap_or(0) as i32;
                match net_addr_from_str(&ip) {
                    Ok(addr) => new_entries.push((addr, ping)),
                    Err(_) => {
                        if !warned {
                            (self.print)(
                                SYSTEM,
                                &crate::strutil::copy_trunc_str(
                                    &format!("invalid address: {ip}"),
                                    64,
                                ),
                            );
                            warned = true;
                        }
                    }
                }
            }
            Ok(())
        })();
        if result.is_err() {
            (self.print)(SYSTEM, "failed to load ping cache");
            return;
        }
        for (addr, ping) in new_entries {
            self.entries.insert(addr, ping);
        }
    }

    /// `NumEntries`.
    pub fn num_entries(&self) -> usize {
        self.entries.len()
    }

    /// `CachePing`: stores the ping under the address without port and
    /// 0.7 flag (in memory and on disk).
    pub fn cache_ping(&mut self, addr: &NetAddr, ping: i32) {
        let stored = lookup_key(addr);
        self.entries.insert(stored, ping);
        if let Some(conn) = &self.disk {
            let addr_str = net_addr_str(&stored, false);
            let r = conn
                .prepare_cached("INSERT OR REPLACE INTO server_pings (ip_address, ping, utc_timestamp) VALUES (?, ?, datetime('now'))")
                .and_then(|mut stmt| stmt.execute(rusqlite::params![addr_str, ping]));
            if handle_error(r, "sqlite3_step(m_pStoreStmt.get())").is_err() {
                (self.print)(SYSTEM, "failed to store ping");
            }
        }
    }

    /// `GetPing`: the lowest cached ping of the addresses, -1 if none.
    pub fn get_ping(&self, addrs: &[NetAddr]) -> i32 {
        let mut ping = -1;
        for a in addrs {
            if let Some(&p) = self.entries.get(&lookup_key(a))
                && (ping == -1 || p < ping)
            {
                ping = p;
            }
        }
        ping
    }
}
