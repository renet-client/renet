//! Port of the DDNet map editor (`src/game/editor`).
//!
//! The editor's objects point back at their map and editor in C++
//! (`CMapObject::m_pMap`, `CEditorMap::m_pEditor`). Here every map object
//! holds an [`env::MapShared`] handle: the part of the map that layers,
//! groups, images and sounds reach through `Map()` (modified state, the
//! special physics layers) plus the editor services (`Graphics()`,
//! `Sound()`, `Storage()`, `Client()->GlobalTime()`).

pub mod append_map;
pub mod art;
pub mod auto_map;
pub mod brush;
pub mod editor;
pub mod editor_ui;
pub mod env;
pub mod envelope_editor;
pub mod explanations;
pub mod file_browser;
pub mod font_typer;
pub mod history;
pub mod ingame_entities;
pub mod input;
pub mod layer_props;
pub mod layer_selector;
pub mod layers_list;
pub mod local_server;
pub mod map_state;
pub mod map_view;
pub mod mapitems;
pub mod popups;
pub mod prompt;
pub mod props;
pub mod quads;
pub mod quick_actions;
pub mod resources;
pub mod server_settings;
pub mod smooth_value;
pub mod special_tiles;
pub mod toolbar;

pub use editor::Editor;
