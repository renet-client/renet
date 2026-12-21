//! Loads a map with the editor's map model and saves it again
//! (`CEditorMap::Load` + `CEditorMap::Save`), for comparing with the C++
//! editor's output.
//!
//! Usage: `resave <data dir binary> <save dir> <map path> <output path in save dir>`

use std::sync::Arc;

use renet_editor::env::EditorEnv;
use renet_editor::mapitems::map::EditorMap;
use renet_engine::storage::{Storage, TYPE_ALL_OR_ABSOLUTE};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let storage = Storage::create_temp(&args[2], &[&args[1]]).expect("storage");
    let storage = Arc::new(storage);
    let env = EditorEnv::new(None, None, storage.clone());
    let mut map = EditorMap::new(&env);
    let mut errors = |e: &str| eprintln!("{e}");
    assert!(
        map.load(&args[3], TYPE_ALL_OR_ABSOLUTE, &mut errors),
        "load failed"
    );
    let mut job = map.save(&args[4], &mut errors).expect("save failed");
    job.run(&storage);
    if !job.error_message.is_empty() {
        eprintln!("{}", job.error_message);
        std::process::exit(1);
    }
}
