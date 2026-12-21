//! ReNet engine services: the parts of DDNet's `src/engine` the client
//! uses besides graphics, sound, input and `client.cpp`:
//! storage, the job pool, HTTP, JSON, server info, the server browser
//! (with its HTTP master list, ping cache, communities and filters),
//! friends and favorites.
//!
//! Source of truth: `vendor/ddnet` at commit 81a2cb13.

pub mod favorites;
pub mod friends;
pub mod http;
pub mod jobs;
pub mod serverbrowser;
pub mod serverinfo;
pub mod sqlite;
pub mod storage;
pub mod strutil;
mod tolower_data;

pub use serde_json;

/// The console crate whose `Config` (`g_Config`) the engine reads.
pub use renet_console;

/// Parses UTF-8 JSON bytes up to the first NUL byte, stripping an optional UTF-8 BOM.
pub fn parse_json(data: &[u8]) -> Result<serde_json::Value, serde_json::Error> {
    let trimmed = strutil::cstr(data);
    let body = trimmed.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(trimmed);
    serde_json::from_slice(body)
}
