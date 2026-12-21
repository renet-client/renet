//! `engine/sqlite.h` + `engine/client/sqlite.cpp`: opening the client's
//! SQLite databases (bundled SQLite through `rusqlite`).

use rusqlite::Connection;

use crate::storage::{Storage, TYPE_SAVE};

/// `SqliteHandleError`: logs `<message> at <context>` for errors.
pub fn handle_error<T>(r: rusqlite::Result<T>, context: &str) -> rusqlite::Result<T> {
    if let Err(e) = &r {
        log::error!(target: "sqlite3", "{e} at {context}");
    }
    r
}

/// `SqliteOpen`: opens `path` in the save directory with
/// `journal_mode = WAL` and `synchronous = NORMAL`.
pub fn sqlite_open(storage: &Storage, path: &str) -> Option<Connection> {
    let full = storage.get_complete_path(TYPE_SAVE, path);
    let conn = handle_error(Connection::open(&full), "sqlite3_open(aFullPath, &pSqlite)").ok()?;
    handle_error(
        conn.execute_batch("PRAGMA journal_mode = WAL"),
        "sqlite3_exec(pSqlite, \"PRAGMA journal_mode = WAL\", nullptr, nullptr, nullptr)",
    )
    .ok()?;
    handle_error(
        conn.execute_batch("PRAGMA synchronous = NORMAL"),
        "sqlite3_exec(pSqlite, \"PRAGMA synchronous = NORMAL\", nullptr, nullptr, nullptr)",
    )
    .ok()?;
    Some(conn)
}
