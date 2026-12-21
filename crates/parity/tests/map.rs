//! Differential tests for the `map` module (datafile, map loading, map items,
//! layers, collision, map bugs) against the original C++ (`cpp/map.cpp`).
//!
//! The upstream sources need C++20 (`base/math.h` uses concepts); until
//! `build.rs` uses `.std("c++20")`, run with `CXXFLAGS=-std=c++20`.

use renet_map::collision::{Collision, clamp_vel, through_offset};
use renet_map::datafile::{CompressionLevel, DataFileReader, DataFileWriter};
use renet_map::layers::Layers;
use renet_map::map::Map;
use renet_map::mapbugs::{BUG_GRENADE_DOUBLEEXPLOSION, MapBugUpdate, MapBugs};
use renet_map::mapitems::*;
use renet_map::mapitems_ex::*;
use renet_map::math::{IVec2, Vec2};
use renet_map::uuid::{GLOBAL_UUID_MANAGER, Uuid, calculate_uuid};
use renet_parity::Rng;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};

#[link(name = "z")]
unsafe extern "C" {
    fn cpp_map_uuid_num() -> i32;
    fn cpp_map_uuid_get(id: i32, out: *mut u8);
    fn cpp_map_uuid_name(id: i32) -> *const c_char;
    fn cpp_map_uuid_lookup(uuid: *const u8) -> i32;
    fn cpp_map_mapitemtype_test() -> i32;

    fn cpp_map_df_open(path: *const c_char) -> *mut c_void;
    fn cpp_map_df_close(p: *mut c_void);
    fn cpp_map_df_num_items(p: *mut c_void) -> i32;
    fn cpp_map_df_num_data(p: *mut c_void) -> i32;
    fn cpp_map_df_item_size(p: *mut c_void, index: i32) -> i32;
    fn cpp_map_df_get_item(
        p: *mut c_void,
        index: i32,
        type_: *mut i32,
        id: *mut i32,
        uuid: *mut u8,
    ) -> *const i32;
    fn cpp_map_df_get_type(p: *mut c_void, type_: i32, start: *mut i32, num: *mut i32);
    fn cpp_map_df_find_item_index(p: *mut c_void, type_: i32, id: i32) -> i32;
    fn cpp_map_df_data_size(p: *mut c_void, index: i32) -> i32;
    fn cpp_map_df_get_data(p: *mut c_void, index: i32, swapped: i32) -> *const u8;
    fn cpp_map_df_get_data_string(p: *mut c_void, index: i32) -> *const c_char;
    fn cpp_map_df_unload_data(p: *mut c_void, index: i32);
    fn cpp_map_df_crc(p: *mut c_void) -> u32;
    fn cpp_map_df_size(p: *mut c_void) -> i32;
    fn cpp_map_df_sha256(p: *mut c_void, out: *mut u8);
    fn cpp_map_df_full_name(p: *mut c_void) -> *const c_char;
    fn cpp_map_df_base_name(p: *mut c_void) -> *const c_char;

    fn cpp_map_map_load(path: *const c_char) -> *mut c_void;
    fn cpp_map_map_close(p: *mut c_void);
    fn cpp_map_map_num_items(p: *mut c_void) -> i32;
    fn cpp_map_map_num_data(p: *mut c_void) -> i32;
    fn cpp_map_map_item_size(p: *mut c_void, index: i32) -> i32;
    fn cpp_map_map_get_item(
        p: *mut c_void,
        index: i32,
        type_: *mut i32,
        id: *mut i32,
        uuid: *mut u8,
    ) -> *const i32;
    fn cpp_map_map_get_type(p: *mut c_void, type_: i32, start: *mut i32, num: *mut i32);
    fn cpp_map_map_find_item_index(p: *mut c_void, type_: i32, id: i32) -> i32;
    fn cpp_map_map_data_size(p: *mut c_void, index: i32) -> i32;
    fn cpp_map_map_get_data(p: *mut c_void, index: i32, swapped: i32) -> *const u8;
    fn cpp_map_map_get_data_string(p: *mut c_void, index: i32) -> *const c_char;
    fn cpp_map_map_unload_data(p: *mut c_void, index: i32);
    fn cpp_map_map_crc(p: *mut c_void) -> u32;
    fn cpp_map_map_size(p: *mut c_void) -> i32;
    fn cpp_map_map_sha256(p: *mut c_void, out: *mut u8);
    fn cpp_map_map_full_name(p: *mut c_void) -> *const c_char;
    fn cpp_map_map_base_name(p: *mut c_void) -> *const c_char;

    fn cpp_map_dfw_open(path: *const c_char) -> *mut c_void;
    fn cpp_map_dfw_add_item(
        p: *mut c_void,
        type_: i32,
        id: i32,
        size: i32,
        data: *const c_void,
        uuid: *const u8,
    ) -> i32;
    fn cpp_map_dfw_add_data(p: *mut c_void, size: i32, data: *const c_void, best: i32) -> i32;
    fn cpp_map_dfw_add_data_string(p: *mut c_void, s: *const c_char) -> i32;
    fn cpp_map_dfw_finish(p: *mut c_void);

    fn cpp_map_world_new(map: *mut c_void, game_only: i32, init_skip: i32) -> *mut c_void;
    fn cpp_map_world_free(p: *mut c_void);
    fn cpp_map_world_layer_item(p: *mut c_void, which: i32) -> i32;
    fn cpp_map_world_layers_info(p: *mut c_void, out: *mut i32);
    fn cpp_map_world_layer_get(p: *mut c_void, index: i32) -> i32;
    fn cpp_map_world_group_get(p: *mut c_void, index: i32) -> i32;
    fn cpp_map_world_info(p: *mut c_void, out: *mut i32);
    fn cpp_map_world_set_switch_active(p: *mut c_void, number: i32, active: i32);

    fn cpp_map_col_check_point(p: *mut c_void, x: f32, y: f32) -> i32;
    fn cpp_map_col_get_collision_at(p: *mut c_void, x: f32, y: f32) -> i32;
    fn cpp_map_col_get_front_collision_at(p: *mut c_void, x: f32, y: f32) -> i32;
    fn cpp_map_col_get_tile(p: *mut c_void, x: i32, y: i32) -> i32;
    fn cpp_map_col_get_front_tile(p: *mut c_void, x: i32, y: i32) -> i32;
    fn cpp_map_col_is_solid(p: *mut c_void, x: i32, y: i32) -> i32;
    fn cpp_map_col_is_no_laser(p: *mut c_void, x: i32, y: i32) -> i32;
    fn cpp_map_col_is_front_no_laser(p: *mut c_void, x: i32, y: i32) -> i32;
    fn cpp_map_col_get_index_xy(p: *mut c_void, x: i32, y: i32) -> i32;
    fn cpp_map_col_get_front_index_xy(p: *mut c_void, x: i32, y: i32) -> i32;
    fn cpp_map_col_get_index_vec(p: *mut c_void, px: f32, py: f32, x: f32, y: f32) -> i32;
    fn cpp_map_col_get_pure_map_index(p: *mut c_void, x: f32, y: f32) -> i32;
    fn cpp_map_col_get_map_index(p: *mut c_void, x: f32, y: f32) -> i32;
    fn cpp_map_col_entity(p: *mut c_void, x: i32, y: i32, layer: i32) -> i32;
    fn cpp_map_col_is_through(
        p: *mut c_void,
        x: i32,
        y: i32,
        ox: i32,
        oy: i32,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
    ) -> i32;
    fn cpp_map_col_is_hook_blocker(
        p: *mut c_void,
        x: i32,
        y: i32,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
    ) -> i32;
    fn cpp_map_col_intersect(
        p: *mut c_void,
        which: i32,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        flags: i32,
        out: *mut f32,
        tele: *mut i32,
    ) -> i32;
    fn cpp_map_col_move_point(
        p: *mut c_void,
        pos: *mut f32,
        vel: *mut f32,
        elasticity: f32,
        bounces: *mut i32,
    );
    fn cpp_map_col_move_box(
        p: *mut c_void,
        pos: *mut f32,
        vel: *mut f32,
        sx: f32,
        sy: f32,
        ex: f32,
        ey: f32,
        grounded: *mut i32,
    );
    fn cpp_map_col_test_box(p: *mut c_void, x: f32, y: f32, sx: f32, sy: f32) -> i32;
    fn cpp_map_col_is_on_ground(p: *mut c_void, x: f32, y: f32, size: f32) -> i32;
    fn cpp_map_col_move_restrictions(
        p: *mut c_void,
        use_switch: i32,
        x: f32,
        y: f32,
        distance: f32,
        override_: i32,
    ) -> i32;
    fn cpp_map_col_mover_speed(p: *mut c_void, x: i32, y: i32, out: *mut f32) -> i32;
    fn cpp_map_col_has_hook_tele_ins(p: *mut c_void, old: i32) -> i32;
    fn cpp_map_col_get_map_indices(
        p: *mut c_void,
        px: f32,
        py: f32,
        x: f32,
        y: f32,
        max: u32,
        out: *mut i32,
        cap: i32,
    ) -> i32;
    fn cpp_map_col_get_pos(p: *mut c_void, index: i32, out: *mut f32);
    fn cpp_map_col_get_speedup(p: *mut c_void, index: i32, dir: *mut f32, ints: *mut i32);
    fn cpp_map_col_get_door_tile(p: *mut c_void, index: i32, out: *mut i32);
    fn cpp_map_col_set_collision_at(p: *mut c_void, x: f32, y: f32, index: i32);
    fn cpp_map_col_set_door_collision_at(
        p: *mut c_void,
        x: f32,
        y: f32,
        type_: i32,
        flags: i32,
        number: i32,
    );
    fn cpp_map_col_index_query(p: *mut c_void, which: i32, index: i32) -> i32;
    fn cpp_map_col_tele_list(
        p: *mut c_void,
        kind: i32,
        number: i32,
        out: *mut f32,
        cap: i32,
    ) -> i32;
    fn cpp_map_col_tele_all_get(p: *mut c_void, number: i32, offset: i32, out: *mut f32);
    fn cpp_map_col_tele_all_size(p: *mut c_void, number: i32) -> i32;
    fn cpp_map_col_fill_antibot(p: *mut c_void, out: *mut u8, cap: i32) -> i32;
    fn cpp_map_clamp_vel(restriction: i32, vel: *mut f32);
    fn cpp_map_through_offset(x0: f32, y0: f32, x1: f32, y1: f32, out: *mut i32);

    fn cpp_map_tile_fn(which: i32, index: i32) -> i32;
    fn cpp_map_pack_color(color: *const i32) -> i32;
    fn cpp_map_unpack_color(packed: i32, out: *mut i32);
    fn cpp_map_rotate_points(cx: i32, cy: i32, points: *mut i32, num: i32, rotation: f32);
    fn cpp_map_env_color_value(values: *const i32, out: *mut f32);
    fn cpp_map_env_set_color_value(color: *const f32, out: *mut i32);
    fn cpp_map_fixed_from_seconds(seconds: f32) -> i32;
    fn cpp_map_fixed_as_seconds(fixed: i32) -> f32;
    fn cpp_map_ints_to_str(ints: *const i32, num: i32, out: *mut c_char, out_size: i32) -> i32;
    fn cpp_map_str_to_ints(ints: *mut i32, num: i32, s: *const c_char);
    fn cpp_map_bugs_contains(
        name: *const c_char,
        size: i32,
        sha: *const u8,
        update: *const c_char,
        update_result: *mut i32,
    ) -> i32;
}

// ---------------------------------------------------------------------------
// helpers

fn cstr(s: &str) -> CString {
    CString::new(s).unwrap()
}

unsafe fn from_c(p: *const c_char) -> Option<Vec<u8>> {
    if p.is_null() {
        None
    } else {
        Some(unsafe { CStr::from_ptr(p) }.to_bytes().to_vec())
    }
}

fn vendor() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/ddnet-resources")
}

/// Every `.map` file shipped in the upstream tree.
fn upstream_maps() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "map") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(&vendor().join("data"), &mut out);
    walk(&vendor().join("src"), &mut out);
    out.sort();
    out
}

fn scratch_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("renet-map-parity-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Which accessor set of the C++ shim to use.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Datafile,
    Map,
}

struct CppFile {
    p: *mut c_void,
    kind: Kind,
}

impl CppFile {
    fn open(path: &Path, kind: Kind) -> Option<CppFile> {
        let c = cstr(path.to_str().unwrap());
        let p = unsafe {
            match kind {
                Kind::Datafile => cpp_map_df_open(c.as_ptr()),
                Kind::Map => cpp_map_map_load(c.as_ptr()),
            }
        };
        if p.is_null() {
            None
        } else {
            Some(CppFile { p, kind })
        }
    }
    fn num_items(&self) -> i32 {
        unsafe {
            if self.kind == Kind::Map {
                cpp_map_map_num_items(self.p)
            } else {
                cpp_map_df_num_items(self.p)
            }
        }
    }
    fn num_data(&self) -> i32 {
        unsafe {
            if self.kind == Kind::Map {
                cpp_map_map_num_data(self.p)
            } else {
                cpp_map_df_num_data(self.p)
            }
        }
    }
    fn item(&self, index: i32) -> (i32, i32, [u8; 16], Vec<i32>) {
        let (mut t, mut id, mut uuid) = (0, 0, [0u8; 16]);
        unsafe {
            let (size, ptr) = if self.kind == Kind::Map {
                (
                    cpp_map_map_item_size(self.p, index),
                    cpp_map_map_get_item(self.p, index, &mut t, &mut id, uuid.as_mut_ptr()),
                )
            } else {
                (
                    cpp_map_df_item_size(self.p, index),
                    cpp_map_df_get_item(self.p, index, &mut t, &mut id, uuid.as_mut_ptr()),
                )
            };
            (
                t,
                id,
                uuid,
                std::slice::from_raw_parts(ptr, (size / 4) as usize).to_vec(),
            )
        }
    }
    fn get_type(&self, type_: i32) -> (i32, i32) {
        let (mut s, mut n) = (0, 0);
        unsafe {
            if self.kind == Kind::Map {
                cpp_map_map_get_type(self.p, type_, &mut s, &mut n)
            } else {
                cpp_map_df_get_type(self.p, type_, &mut s, &mut n)
            }
        }
        (s, n)
    }
    fn find_item_index(&self, type_: i32, id: i32) -> i32 {
        unsafe {
            if self.kind == Kind::Map {
                cpp_map_map_find_item_index(self.p, type_, id)
            } else {
                cpp_map_df_find_item_index(self.p, type_, id)
            }
        }
    }
    fn data_size(&self, index: i32) -> i32 {
        unsafe {
            if self.kind == Kind::Map {
                cpp_map_map_data_size(self.p, index)
            } else {
                cpp_map_df_data_size(self.p, index)
            }
        }
    }
    fn data(&self, index: i32, swapped: bool) -> Option<Vec<u8>> {
        unsafe {
            let ptr = if self.kind == Kind::Map {
                cpp_map_map_get_data(self.p, index, swapped as i32)
            } else {
                cpp_map_df_get_data(self.p, index, swapped as i32)
            };
            if ptr.is_null() {
                return None;
            }
            let size = self.data_size(index);
            Some(std::slice::from_raw_parts(ptr, size as usize).to_vec())
        }
    }
    fn data_string(&self, index: i32) -> Option<Vec<u8>> {
        unsafe {
            from_c(if self.kind == Kind::Map {
                cpp_map_map_get_data_string(self.p, index)
            } else {
                cpp_map_df_get_data_string(self.p, index)
            })
        }
    }
    fn unload_data(&self, index: i32) {
        unsafe {
            if self.kind == Kind::Map {
                cpp_map_map_unload_data(self.p, index)
            } else {
                cpp_map_df_unload_data(self.p, index)
            }
        }
    }
    fn crc(&self) -> u32 {
        unsafe {
            if self.kind == Kind::Map {
                cpp_map_map_crc(self.p)
            } else {
                cpp_map_df_crc(self.p)
            }
        }
    }
    fn size(&self) -> i32 {
        unsafe {
            if self.kind == Kind::Map {
                cpp_map_map_size(self.p)
            } else {
                cpp_map_df_size(self.p)
            }
        }
    }
    fn sha256(&self) -> [u8; 32] {
        let mut out = [0u8; 32];
        unsafe {
            if self.kind == Kind::Map {
                cpp_map_map_sha256(self.p, out.as_mut_ptr())
            } else {
                cpp_map_df_sha256(self.p, out.as_mut_ptr())
            }
        }
        out
    }
    fn names(&self) -> (Vec<u8>, Vec<u8>) {
        unsafe {
            if self.kind == Kind::Map {
                (
                    from_c(cpp_map_map_full_name(self.p)).unwrap(),
                    from_c(cpp_map_map_base_name(self.p)).unwrap(),
                )
            } else {
                (
                    from_c(cpp_map_df_full_name(self.p)).unwrap(),
                    from_c(cpp_map_df_base_name(self.p)).unwrap(),
                )
            }
        }
    }
}

impl Drop for CppFile {
    fn drop(&mut self) {
        unsafe {
            match self.kind {
                Kind::Datafile => cpp_map_df_close(self.p),
                Kind::Map => cpp_map_map_close(self.p),
            }
        }
    }
}

/// Rust side behind the same accessor set as [`CppFile`].
enum RustFile {
    Datafile(DataFileReader),
    Map(Map),
}

impl RustFile {
    fn open(path: &Path, kind: Kind) -> Option<RustFile> {
        let path = path.to_str().unwrap();
        match kind {
            Kind::Datafile => DataFileReader::open(path).ok().map(RustFile::Datafile),
            Kind::Map => Map::load(path).ok().map(RustFile::Map),
        }
    }
    fn reader(&self) -> &DataFileReader {
        match self {
            RustFile::Datafile(r) => r,
            RustFile::Map(m) => m.reader(),
        }
    }
    fn data(&mut self, index: i32) -> Option<Vec<u8>> {
        match self {
            RustFile::Datafile(r) => r.data(index).map(<[u8]>::to_vec),
            RustFile::Map(m) => m.data(index).map(<[u8]>::to_vec),
        }
    }
    fn data_string(&mut self, index: i32) -> Option<Vec<u8>> {
        match self {
            RustFile::Datafile(r) => r.data_string(index).map(|s| s.as_bytes().to_vec()),
            RustFile::Map(m) => m.data_string(index).map(|s| s.as_bytes().to_vec()),
        }
    }
    fn unload_data(&mut self, index: i32) {
        match self {
            RustFile::Datafile(r) => r.unload_data(index),
            RustFile::Map(m) => m.unload_data(index),
        }
    }
}

/// Counts comparisons so the report can give denominators.
#[derive(Default)]
struct Tally {
    compared: u64,
}

impl Tally {
    fn eq<T: PartialEq + std::fmt::Debug>(
        &mut self,
        rust: T,
        cpp: T,
        what: impl FnOnce() -> String,
    ) {
        self.compared += 1;
        if rust != cpp {
            panic!("mismatch in {}:\n  rust: {rust:?}\n  cpp:  {cpp:?}", what());
        }
    }
}

fn vbits(v: Vec2) -> (u32, u32) {
    (v.x.to_bits(), v.y.to_bits())
}

/// Compares everything the reader exposes, loading every data blob, then
/// unloading and reloading. Returns the number of comparisons.
fn compare_files(t: &mut Tally, rust: &mut RustFile, cpp: &CppFile, label: &str) {
    let r = rust.reader();
    t.eq(r.num_items(), cpp.num_items(), || {
        format!("{label} num_items")
    });
    t.eq(r.num_data(), cpp.num_data(), || format!("{label} num_data"));
    t.eq(r.crc(), cpp.crc(), || format!("{label} crc"));
    t.eq(r.size(), cpp.size(), || format!("{label} size"));
    t.eq(r.sha256(), cpp.sha256(), || format!("{label} sha256"));
    let (full, base) = cpp.names();
    t.eq(r.full_name().as_bytes().to_vec(), full, || {
        format!("{label} full name")
    });
    t.eq(r.base_name().as_bytes().to_vec(), base, || {
        format!("{label} base name")
    });
    for i in 0..r.num_items() {
        let item = r.item(i);
        let (ct, cid, cuuid, cdata) = cpp.item(i);
        t.eq(
            (item.type_, item.id, item.uuid.0, item.data.to_vec()),
            (ct, cid, cuuid, cdata),
            || format!("{label} item {i}"),
        );
    }
    let mut types: Vec<i32> = (0..10)
        .chain([0x7FFF, 0x8000, 0x8001, 0xFFFE, 0xFFFF, -1])
        .collect();
    types.extend(OFFSET_MAPITEMTYPE_UUID..END_MAPITEMTYPES_UUID);
    types.extend(65536..65536 + 84);
    for &ty in &types {
        t.eq(r.get_type(ty), cpp.get_type(ty), || {
            format!("{label} get_type {ty}")
        });
        for id in [-1, 0, 1, 2, 3, 5, 0x8000, 0xFFFE, 0xFFFF] {
            t.eq(
                r.find_item_index(ty, id),
                cpp.find_item_index(ty, id),
                || format!("{label} find {ty} {id}"),
            );
        }
    }
    let n = r.num_data();
    for i in -2..n + 2 {
        t.eq(rust.reader().data_size(i), cpp.data_size(i), || {
            format!("{label} data size (unloaded) {i}")
        });
    }
    for i in -2..n + 2 {
        let rd = rust.data(i);
        let cd = cpp.data(i, i % 2 == 0);
        t.eq(rd, cd, || format!("{label} data {i}"));
        t.eq(rust.reader().data_size(i), cpp.data_size(i), || {
            format!("{label} data size (loaded) {i}")
        });
    }
    for i in -2..n + 2 {
        t.eq(rust.data_string(i), cpp.data_string(i), || {
            format!("{label} data string {i}")
        });
    }
    for i in (-1..n + 1).step_by(2) {
        rust.unload_data(i);
        cpp.unload_data(i);
        t.eq(rust.reader().data_size(i), cpp.data_size(i), || {
            format!("{label} data size (unloaded again) {i}")
        });
        t.eq(rust.data(i), cpp.data(i, false), || {
            format!("{label} data reloaded {i}")
        });
    }
}

// ---------------------------------------------------------------------------
// uuids and free functions

#[test]
fn uuid_registry_matches_cpp() {
    let mut t = Tally::default();
    let num = unsafe { cpp_map_uuid_num() };
    t.eq(GLOBAL_UUID_MANAGER.num_uuids() as i32, num, || {
        "num uuids".into()
    });
    t.eq(
        MAPITEMTYPE_TEST,
        unsafe { cpp_map_mapitemtype_test() },
        || "MAPITEMTYPE_TEST".into(),
    );
    assert!(mapitem_type_ids_consistent());
    for id in 65536..65536 + num {
        let mut out = [0u8; 16];
        unsafe { cpp_map_uuid_get(id, out.as_mut_ptr()) };
        t.eq(GLOBAL_UUID_MANAGER.get_uuid(id).0, out, || {
            format!("uuid {id}")
        });
        let name = unsafe { from_c(cpp_map_uuid_name(id)) }.unwrap();
        t.eq(
            GLOBAL_UUID_MANAGER.get_name(id).as_bytes().to_vec(),
            name,
            || format!("uuid name {id}"),
        );
        let uuid = GLOBAL_UUID_MANAGER.get_uuid(id);
        t.eq(
            GLOBAL_UUID_MANAGER.lookup_uuid(uuid),
            unsafe { cpp_map_uuid_lookup(uuid.0.as_ptr()) },
            || format!("lookup {id}"),
        );
    }
    let mut rng = Rng::new(11);
    for _ in 0..1000 {
        let mut b = [0u8; 16];
        b.copy_from_slice(&rng.bytes(16));
        t.eq(
            GLOBAL_UUID_MANAGER.lookup_uuid(Uuid(b)),
            unsafe { cpp_map_uuid_lookup(b.as_ptr()) },
            || "random lookup".into(),
        );
    }
    assert_eq!(
        calculate_uuid("mapitemtype-test@ddnet.tw"),
        GLOBAL_UUID_MANAGER.get_uuid(MAPITEMTYPE_TEST)
    );
    eprintln!("uuid registry: {} comparisons, 0 differences", t.compared);
}

#[test]
fn mapitem_functions_match_cpp() {
    let mut t = Tally::default();
    let fns: [fn(i32) -> bool; 16] = [
        is_valid_game_tile,
        is_valid_front_tile,
        is_valid_tele_tile,
        is_tele_tile_checkpoint,
        |i| is_tele_tile_number_used(i, false),
        |i| is_tele_tile_number_used(i, true),
        is_tele_tile_number_used_any,
        is_valid_speedup_tile,
        is_valid_switch_tile,
        is_switch_tile_flags_used,
        is_switch_tile_number_used,
        is_switch_tile_delay_used,
        is_valid_tune_tile,
        is_valid_entity,
        is_rotatable_tile,
        is_credits_tile,
    ];
    for (which, f) in fns.iter().enumerate() {
        for index in -300..700 {
            t.eq(
                f(index) as i32,
                unsafe { cpp_map_tile_fn(which as i32, index) },
                || format!("tile fn {which} index {index}"),
            );
        }
    }
    let mut rng = Rng::new(12);
    for _ in 0..5000 {
        let c = [
            rng.next_u64() as i32,
            rng.next_u64() as i32 % 300,
            rng.below(256) as i32,
            rng.below(512) as i32 - 128,
        ];
        let color = Color::new(c[0], c[1], c[2], c[3]);
        t.eq(
            pack_color(&color),
            unsafe { cpp_map_pack_color(c.as_ptr()) },
            || format!("pack {c:?}"),
        );
        let packed = rng.next_u64() as i32;
        let mut out = [0i32; 4];
        unsafe { cpp_map_unpack_color(packed, out.as_mut_ptr()) };
        let u = unpack_color(packed);
        t.eq([u.r, u.g, u.b, u.a], out, || format!("unpack {packed}"));

        let center = IVec2::new(
            rng.below(20000) as i32 - 10000,
            rng.below(20000) as i32 - 10000,
        );
        let mut points: Vec<IVec2> = (0..5)
            .map(|_| {
                IVec2::new(
                    rng.below(200000) as i32 - 100000,
                    rng.below(200000) as i32 - 100000,
                )
            })
            .collect();
        let mut cpp_points: Vec<i32> = points.iter().flat_map(|p| [p.x, p.y]).collect();
        let rotation = (rng.below(100000) as f32 / 1000.0) - 50.0;
        rotate_points(&center, &mut points, rotation);
        unsafe { cpp_map_rotate_points(center.x, center.y, cpp_points.as_mut_ptr(), 5, rotation) };
        t.eq(
            points.iter().flat_map(|p| [p.x, p.y]).collect::<Vec<_>>(),
            cpp_points,
            || "rotate points".into(),
        );

        let values = [
            rng.next_u64() as i32,
            rng.below(4096) as i32 - 2048,
            rng.below(1025) as i32,
            rng.next_u64() as i32 >> 8,
        ];
        let mut out = [0f32; 4];
        unsafe { cpp_map_env_color_value(values.as_ptr(), out.as_mut_ptr()) };
        let point = EnvPoint {
            values,
            ..EnvPoint::default()
        };
        t.eq(
            point.color_value().map(f32::to_bits),
            out.map(f32::to_bits),
            || "env color value".into(),
        );
        let color = [
            rng.below(3000) as f32 / 1000.0 - 1.0,
            f32::from_bits(rng.next_u64() as u32 & 0x4fffffff),
            0.5,
            -0.5,
        ];
        let mut out = [0i32; 4];
        unsafe { cpp_map_env_set_color_value(color.as_ptr(), out.as_mut_ptr()) };
        let mut point = EnvPoint::default();
        point.set_color_value(color);
        t.eq(point.values, out, || {
            format!("env set color value {color:?}")
        });

        let seconds = (rng.below(2_000_000) as f32 - 1_000_000.0) / 997.0;
        t.eq(
            FixedTime::from_seconds(seconds).0,
            unsafe { cpp_map_fixed_from_seconds(seconds) },
            || format!("from seconds {seconds}"),
        );
        let fixed = rng.next_u64() as i32;
        t.eq(
            FixedTime(fixed).as_seconds().to_bits(),
            unsafe { cpp_map_fixed_as_seconds(fixed) }.to_bits(),
            || "as seconds".into(),
        );

        let restriction = rng.below(16) as i32;
        let mut vel = [rng.below(21) as f32 - 10.0, rng.below(21) as f32 - 10.0];
        let v = clamp_vel(restriction, Vec2::new(vel[0], vel[1]));
        unsafe { cpp_map_clamp_vel(restriction, vel.as_mut_ptr()) };
        t.eq(vbits(v), (vel[0].to_bits(), vel[1].to_bits()), || {
            "clamp vel".into()
        });
        let p: Vec<f32> = (0..4).map(|_| rng.below(200) as f32 - 100.0).collect();
        let mut out = [0i32; 2];
        unsafe { cpp_map_through_offset(p[0], p[1], p[2], p[3], out.as_mut_ptr()) };
        t.eq(
            through_offset(Vec2::new(p[0], p[1]), Vec2::new(p[2], p[3])),
            (out[0], out[1]),
            || "through offset".into(),
        );
    }
    // name packing
    for _ in 0..5000 {
        let n = 1 + rng.below(8) as usize;
        let ints: Vec<i32> = (0..n)
            .map(|_| match rng.below(3) {
                0 => rng.next_u64() as i32,
                1 => {
                    let b = rng.bytes(4);
                    i32::from_be_bytes([
                        b[0] & 0x7f ^ 0x80,
                        b[1] & 0x7f ^ 0x80,
                        b[2] & 0x7f ^ 0x80,
                        b[3] & 0x7f ^ 0x80,
                    ])
                }
                _ => 0x80808080u32 as i32,
            })
            .collect();
        let mut buf = vec![0 as c_char; n * 4];
        let ok = unsafe {
            cpp_map_ints_to_str(ints.as_ptr(), n as i32, buf.as_mut_ptr(), (n * 4) as i32)
        };
        let cpp_str = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_bytes().to_vec();
        let rust = ints_to_str(&ints);
        t.eq(rust.is_some(), ok != 0, || {
            format!("ints_to_str ok {ints:?}")
        });
        t.eq(rust.unwrap_or_default(), cpp_str, || {
            format!("ints_to_str {ints:?}")
        });
        let len = rng.below((n * 4) as u64) as usize;
        let s: Vec<u8> = (0..len).map(|_| 1 + rng.below(255) as u8).collect();
        let mut a = vec![0i32; n];
        let mut b = vec![0i32; n];
        str_to_ints(&mut a, &s);
        let cs = CString::new(s.clone()).unwrap();
        unsafe { cpp_map_str_to_ints(b.as_mut_ptr(), n as i32, cs.as_ptr()) };
        t.eq(a, b, || format!("str_to_ints {s:?}"));
    }
    eprintln!(
        "mapitem functions: {} comparisons, 0 differences",
        t.compared
    );
}

#[test]
fn mapbugs_match_cpp() {
    let mut t = Tally::default();
    let binary_sha: [u8; 32] = std::array::from_fn(|i| {
        u8::from_str_radix(
            &"65b410e197fd2298ec270e89a84b762f6739d1d18089529f8ef6cf2104d3d600"[i * 2..i * 2 + 2],
            16,
        )
        .unwrap()
    });
    let mut other_sha = binary_sha;
    other_sha[31] ^= 1;
    for name in ["Binary", "binary", "dm1"] {
        for size in [2022597, 2022598, 0] {
            for sha in [binary_sha, other_sha] {
                for update in [
                    None,
                    Some("grenade-doubleexplosion@ddnet.tw"),
                    Some("unknown"),
                    Some(""),
                ] {
                    let mut bugs = MapBugs::create(name, size, sha);
                    let mut result = 0;
                    let cu = update.map(cstr);
                    let cname = cstr(name);
                    let contains = unsafe {
                        cpp_map_bugs_contains(
                            cname.as_ptr(),
                            size,
                            sha.as_ptr(),
                            cu.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                            &mut result,
                        )
                    };
                    let rust_result = match update.map(|u| bugs.update(u)) {
                        None => -1,
                        Some(MapBugUpdate::Ok) => 0,
                        Some(MapBugUpdate::NotFound) => 1,
                        Some(MapBugUpdate::Overridden) => 2,
                    };
                    t.eq(rust_result, result, || {
                        format!("mapbugs update {name} {size} {update:?}")
                    });
                    t.eq(
                        bugs.contains(BUG_GRENADE_DOUBLEEXPLOSION) as i32,
                        contains,
                        || format!("mapbugs contains {name} {size} {update:?}"),
                    );
                }
            }
        }
    }
    eprintln!("mapbugs: {} comparisons, 0 differences", t.compared);
}

// ---------------------------------------------------------------------------
// synthetic datafiles and maps

/// A datafile as a list of writer calls, so both writers can produce it.
#[derive(Clone, Default)]
struct Spec {
    items: Vec<(i32, i32, Vec<i32>, Option<Uuid>)>,
    datas: Vec<(Vec<u8>, bool)>,
    strings: Vec<String>,
}

impl Spec {
    fn add_data(&mut self, data: Vec<u8>, best: bool) -> i32 {
        self.datas.push((data, best));
        self.datas.len() as i32 - 1
    }
    fn write_rust(&self, path: &Path) {
        let mut w = DataFileWriter::create(path.to_str().unwrap()).unwrap();
        for (t, id, data, uuid) in &self.items {
            w.add_item(*t, *id, data, uuid.as_ref());
        }
        for (d, best) in &self.datas {
            w.add_data(
                d,
                if *best {
                    CompressionLevel::Best
                } else {
                    CompressionLevel::Default
                },
            );
        }
        for s in &self.strings {
            w.add_data_string(s);
        }
        w.finish().unwrap();
    }
    fn write_cpp(&self, path: &Path) {
        let c = cstr(path.to_str().unwrap());
        unsafe {
            let w = cpp_map_dfw_open(c.as_ptr());
            assert!(!w.is_null());
            for (t, id, data, uuid) in &self.items {
                cpp_map_dfw_add_item(
                    w,
                    *t,
                    *id,
                    (data.len() * 4) as i32,
                    data.as_ptr().cast(),
                    uuid.as_ref().map_or(std::ptr::null(), |u| u.0.as_ptr()),
                );
            }
            for (d, best) in &self.datas {
                cpp_map_dfw_add_data(w, d.len() as i32, d.as_ptr().cast(), *best as i32);
            }
            for s in &self.strings {
                let cs = cstr(s);
                cpp_map_dfw_add_data_string(w, cs.as_ptr());
            }
            cpp_map_dfw_finish(w);
        }
    }
}

fn pick<T: Copy>(rng: &mut Rng, items: &[T]) -> T {
    items[rng.below(items.len() as u64) as usize]
}

const ROTATIONS: [u8; 8] = [0, 8, 3, 11, 2, 10, 1, 9];

fn random_game_tile(rng: &mut Rng, front: bool) -> (u8, u8) {
    let r = rng.below(100);
    let index: u8 = if r < 45 {
        0
    } else if r < 60 {
        if front { pick(rng, &[0u8, 2, 4]) } else { 1 }
    } else if r < 66 {
        pick(rng, &[3u8, 2, 4])
    } else if r < 74 {
        pick(rng, &[5u8, 6, 66, 67])
    } else if r < 82 {
        pick(rng, &[60u8, 61, 62])
    } else if r < 88 {
        pick(rng, &[9u8, 11, 12, 13, 16, 144, 145, 7, 33, 34])
    } else if r < 92 {
        pick(rng, &[64u8, 65])
    } else if r < 95 {
        (35 + rng.below(25)) as u8
    } else {
        rng.below(256) as u8
    };
    let flags = if rng.below(4) == 0 {
        rng.below(16) as u8
    } else {
        pick(rng, &ROTATIONS)
    };
    (index, flags)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TileItemFormat {
    Latest,
    V3Short(usize),
    V2Legacy(usize),
    V4Skip,
}

struct LayerGen {
    flags: i32,
    format: TileItemFormat,
    width: i32,
    height: i32,
}

/// Builds a map with a game group holding all physics layers plus decoration
/// layers. `mutation` (0 = none) injects one specific defect.
fn gen_map(rng: &mut Rng, mutation: u32) -> Spec {
    let mut spec = Spec::default();
    let w = 4 + rng.below(60) as i32;
    let h = 4 + rng.below(40) as i32;
    match mutation {
        1 => {}
        2 => spec.items.push((MAPITEMTYPE_VERSION, 0, vec![2], None)),
        3 => {
            spec.items.push((MAPITEMTYPE_VERSION, 0, vec![1], None));
            spec.items.push((MAPITEMTYPE_VERSION, 1, vec![1], None));
        }
        4 => spec.items.push((MAPITEMTYPE_VERSION, 0, vec![], None)),
        _ => spec.items.push((MAPITEMTYPE_VERSION, 0, vec![1], None)),
    }
    spec.items
        .push((MAPITEMTYPE_INFO, 0, vec![1, -1, -1, -1, -1], None));

    let mut layers: Vec<LayerGen> = Vec::new();
    let physics = [
        TILESLAYERFLAG_GAME,
        TILESLAYERFLAG_FRONT,
        TILESLAYERFLAG_TELE,
        TILESLAYERFLAG_SPEEDUP,
        TILESLAYERFLAG_SWITCH,
        TILESLAYERFLAG_TUNE,
    ];
    for &flags in &physics {
        if flags != TILESLAYERFLAG_GAME && rng.below(5) == 0 {
            continue;
        }
        let format = match rng.below(10) {
            0..=5 => TileItemFormat::Latest,
            6 => TileItemFormat::V3Short(18 + rng.below(5) as usize),
            7 => TileItemFormat::V2Legacy(15 + rng.below(6) as usize),
            8 if flags == TILESLAYERFLAG_GAME => TileItemFormat::V4Skip,
            _ => TileItemFormat::Latest,
        };
        let (lw, lh) = if flags != TILESLAYERFLAG_GAME && rng.below(6) == 0 {
            (w + rng.below(3) as i32, h + rng.below(3) as i32)
        } else {
            (w, h)
        };
        layers.push(LayerGen {
            flags,
            format,
            width: lw,
            height: lh,
        });
    }
    // decoration tiles layer
    if rng.below(2) == 0 {
        let format = pick(
            rng,
            &[
                TileItemFormat::Latest,
                TileItemFormat::V4Skip,
                TileItemFormat::V2Legacy(15),
                TileItemFormat::V3Short(18),
            ],
        );
        layers.push(LayerGen {
            flags: 0,
            format,
            width: 2 + rng.below(30) as i32,
            height: 2 + rng.below(30) as i32,
        });
    }
    if rng.below(3) == 0 {
        layers.push(LayerGen {
            flags: TILESLAYERFLAG_GAME,
            format: TileItemFormat::Latest,
            width: w,
            height: h,
        });
    }

    // the defects that live in tile layers
    let target = rng.below(layers.len() as u64) as usize;
    let mut items: Vec<Vec<i32>> = Vec::new();
    for (li, l) in layers.iter_mut().enumerate() {
        let hit = li == target;
        if hit && mutation == 10 {
            l.width = 1;
        }
        if hit && mutation == 11 {
            l.height = rng.below(2) as i32 - 1;
        }
        if hit && mutation == 30 {
            l.width = 70000;
            l.height = 70000;
        }
        if hit && mutation == 31 && l.flags != TILESLAYERFLAG_GAME && l.flags != 0 {
            l.width = w - 1;
        }
        let count = (l.width.max(0) as usize) * (l.height.max(0) as usize);
        let count = if count > 1 << 20 { 16 } else { count };
        let tile_size = match l.flags {
            f if f == TILESLAYERFLAG_TELE || f == TILESLAYERFLAG_TUNE => 2,
            f if f == TILESLAYERFLAG_SPEEDUP => 6,
            _ => 4,
        };
        let mut data: Vec<u8> = Vec::with_capacity(count * tile_size);
        for _ in 0..count {
            match l.flags {
                f if f == TILESLAYERFLAG_TELE => {
                    let ty = if rng.below(3) == 0 {
                        0
                    } else {
                        {
                            let r = rng.below(256) as u8;
                            pick(rng, &[10u8, 14, 15, 26, 27, 29, 30, 31, 63, 26, 27, 0, r])
                        }
                    };
                    data.extend([
                        if rng.below(8) == 0 {
                            0
                        } else {
                            rng.below(6) as u8
                        },
                        ty,
                    ]);
                }
                f if f == TILESLAYERFLAG_SPEEDUP => {
                    let force = if rng.below(2) == 0 {
                        0
                    } else {
                        rng.below(60) as u8
                    };
                    let angle = (rng.below(1440) as i32 - 720) as i16;
                    data.extend([force, rng.below(30) as u8, pick(rng, &[0u8, 28, 29]), 0]);
                    data.extend(angle.to_le_bytes());
                }
                f if f == TILESLAYERFLAG_SWITCH => {
                    let ty = if rng.below(2) == 0 {
                        0
                    } else {
                        {
                            let r = rng.below(256) as u8;
                            pick(
                                rng,
                                &[
                                    7u8, 9, 12, 13, 19, 20, 22, 23, 24, 25, 79, 95, 98, 99, 144,
                                    145, 200, 100, 106, 107, 108, r,
                                ],
                            )
                        }
                    };
                    data.extend([
                        rng.below(12) as u8,
                        ty,
                        pick(rng, &ROTATIONS),
                        rng.below(10) as u8,
                    ]);
                }
                f if f == TILESLAYERFLAG_TUNE => {
                    data.extend([
                        rng.below(5) as u8,
                        if rng.below(2) == 0 {
                            0
                        } else {
                            pick(rng, &[68u8, 1, 200])
                        },
                    ]);
                }
                f => {
                    let (i, fl) = random_game_tile(rng, f == TILESLAYERFLAG_FRONT);
                    data.extend([i, fl, 0, 0]);
                }
            }
        }
        if l.format == TileItemFormat::V4Skip {
            // pack runs
            let tiles: Vec<[u8; 4]> = data.chunks_exact(4).map(|c| [c[0], c[1], 0, 0]).collect();
            let mut packed: Vec<u8> = Vec::new();
            let mut i = 0;
            while i < tiles.len() {
                let mut run = 1;
                while i + run < tiles.len() && run < 256 && tiles[i + run] == tiles[i] {
                    run += 1;
                }
                packed.extend([tiles[i][0], tiles[i][1], (run - 1) as u8, 0]);
                i += run;
            }
            data = packed;
            if hit && mutation == 32 {
                data.truncate(data.len().saturating_sub(4));
            }
            if hit && mutation == 33 {
                data.extend([1, 0, 0, 0]);
            }
        }
        if hit && mutation == 12 && !data.is_empty() && tile_size == 4 {
            let at = rng.below((data.len() / 4) as u64) as usize * 4;
            data[at + 2 + rng.below(2) as usize] = 1 + rng.below(255) as u8;
        }
        if hit && mutation == 13 {
            data.truncate(data.len() - tile_size.min(data.len()));
        }
        if hit && mutation == 14 && tile_size == 6 && !data.is_empty() {
            data[3] = 7;
        }
        if hit && mutation == 34 {
            let n = 1 + rng.below(9) as usize;
            data.extend(rng.bytes(n));
        }
        let data_index = if data.is_empty() {
            spec.add_data(vec![0], false)
        } else {
            spec.add_data(data, rng.below(3) == 0)
        };

        let name: &[u8] = match l.flags {
            f if f == TILESLAYERFLAG_GAME => b"Game",
            f if f == TILESLAYERFLAG_FRONT => b"Front",
            f if f == TILESLAYERFLAG_TELE => b"Tele",
            f if f == TILESLAYERFLAG_SPEEDUP => b"Speedup",
            f if f == TILESLAYERFLAG_SWITCH => b"Switch",
            f if f == TILESLAYERFLAG_TUNE => b"Tune",
            _ => b"deco",
        };
        let name: &[u8] = if rng.below(4) == 0 {
            pick(rng, &[&b"x"[..], b"", b"Game", b"Front layer"])
        } else {
            name
        };
        let mut name_ints = [0i32; 3];
        str_to_ints(&mut name_ints, name);
        if hit && mutation == 15 {
            name_ints[0] = 0x7F7F7F7F; // bytes 0xFF: invalid UTF-8
        }
        let color = if hit && mutation == 16 {
            [256, 0, 0, 255]
        } else if rng.below(5) == 0 {
            [10, 20, 30, 40]
        } else {
            [255, 255, 255, 255]
        };
        let layer_flags = if rng.below(4) == 0 {
            LAYERFLAG_DETAIL
        } else {
            0
        };
        let mut tm_flags = l.flags;
        if hit && mutation == 17 {
            tm_flags |= TILESLAYERFLAG_TELE | TILESLAYERFLAG_FRONT;
        }
        let version = match l.format {
            TileItemFormat::V2Legacy(_) => 2,
            TileItemFormat::V4Skip => 4,
            // version 4 without packed data: valid for tiles/game, rejected for other physics
            _ => {
                if rng.below(20) == 0 {
                    4
                } else {
                    3
                }
            }
        };
        let version = if hit && mutation == 18 {
            pick(rng, &[1, 5, -1])
        } else {
            version
        };
        let layer_version = if rng.below(5) == 0 { 7 } else { 0 };
        let mut base = vec![
            layer_version,
            LAYERTYPE_TILES,
            layer_flags,
            version,
            l.width,
            l.height,
            tm_flags,
            color[0],
            color[1],
            color[2],
            color[3],
            -1,
            0,
            -1,
        ];
        // m_Data: for physics layers other than game it is unused
        let is_other_physics = l.flags & !TILESLAYERFLAG_GAME != 0 && l.flags != 0;
        let mut indices = [-1i32; 5]; // tele speedup front switch tune
        let main_data = if is_other_physics {
            if rng.below(2) == 0 { -1 } else { data_index }
        } else {
            data_index
        };
        base.push(main_data);
        let slot = [
            TILESLAYERFLAG_TELE,
            TILESLAYERFLAG_SPEEDUP,
            TILESLAYERFLAG_FRONT,
            TILESLAYERFLAG_SWITCH,
            TILESLAYERFLAG_TUNE,
        ]
        .iter()
        .position(|f| *f == l.flags);
        if let Some(s) = slot {
            indices[s] = data_index;
        }
        if rng.below(6) == 0 {
            let other = rng.below(5) as usize;
            if Some(other) != slot {
                indices[other] = rng.below(4) as i32; // unused index that gets reset
            }
        }
        if hit && mutation == 19 {
            let s = slot.unwrap_or(0);
            if slot.is_some() {
                indices[s] = pick(rng, &[-1, 1000, -5]);
            } else {
                *base.last_mut().unwrap() = pick(rng, &[-1, 1000]);
            }
        }
        if hit && mutation == 20 {
            // share data with another layer
            if let Some(s) = slot {
                indices[s] = 0;
            } else {
                *base.last_mut().unwrap() = 0;
            }
        }
        let item = match l.format {
            TileItemFormat::Latest | TileItemFormat::V4Skip => {
                let mut v = base.clone();
                v.extend(name_ints);
                v.extend(indices);
                if rng.below(8) == 0 {
                    v.extend([5, 6]); // trailing garbage
                }
                v
            }
            TileItemFormat::V3Short(n) => {
                let mut v = base.clone();
                v.extend(name_ints);
                v.extend(indices);
                v.truncate(n.max(slot.map_or(0, |s| 19 + s)).min(v.len()));
                if hit && mutation == 21 {
                    v.truncate(15 + rng.below(3) as usize);
                }
                v
            }
            TileItemFormat::V2Legacy(n) => {
                let mut v = base.clone();
                v.extend(indices);
                v.truncate(if hit && mutation == 21 {
                    n
                } else {
                    n.max(slot.map_or(0, |s| 16 + s))
                });
                v
            }
        };
        let item = if hit && mutation == 22 {
            item[..10 + rng.below(5) as usize].to_vec()
        } else {
            item
        };
        items.push(item);
    }
    // a quads layer and a sounds layer
    let quads_data = spec.add_data(vec![0u8; size_of::<Quad>()], false);
    items.push(vec![0, LAYERTYPE_QUADS, 0, 2, 1, quads_data, -1, 0, 0, 0]);
    items.push(vec![0, LAYERTYPE_SOUNDS, 0, 2, 0, -1, -1, 0, 0, 0]);
    if mutation == 23 {
        items.push(vec![0, 1]); // truncated layer
    }

    let num_layers = items.len() as i32;
    for (i, it) in items.into_iter().enumerate() {
        spec.items.push((MAPITEMTYPE_LAYER, i as i32, it, None));
    }
    // groups: background group with nothing, game group with all layers
    let group_v1 = |start: i32, num: i32| vec![1, 0, 0, 100, 100, start, num];
    let mut groups: Vec<Vec<i32>> = vec![group_v1(0, 0)];
    let mut game_group = vec![3, 5, 6, 50, 70, 0, num_layers, 1, 2, 3, 4, 5, 0, 0, 0];
    match mutation {
        24 => game_group[6] = num_layers + 1,
        25 => game_group[5] = -1,
        26 => groups.push(group_v1(0, 1)),
        27 => game_group.truncate(6),
        _ => {}
    }
    if rng.below(3) == 0 {
        game_group.truncate(7); // version 1 group layout
        game_group[0] = rng.below(3) as i32;
    }
    groups.push(game_group);
    if mutation == 28 {
        // no game layer
        let l = spec
            .items
            .iter()
            .position(|i| i.0 == MAPITEMTYPE_LAYER)
            .unwrap();
        for it in spec.items.iter_mut().skip(l) {
            if it.0 == MAPITEMTYPE_LAYER && it.2.len() > 6 && it.2[1] == LAYERTYPE_TILES {
                it.2[6] &= !TILESLAYERFLAG_GAME;
            }
        }
    }
    for (i, g) in groups.into_iter().enumerate() {
        spec.items.push((MAPITEMTYPE_GROUP, i as i32, g, None));
    }
    // UUID items
    if rng.below(2) == 0 {
        spec.items
            .push((MAPITEMTYPE_TEST, 0, vec![1, 2, 3, 4, 5], None));
    }
    if rng.below(2) == 0 {
        spec.items.push((
            MAPITEMTYPE_AUTOMAPPER_CONFIG,
            rng.below(3) as i32,
            vec![1, 0, 0, -1, 0, 0],
            None,
        ));
    }
    if rng.below(3) == 0 {
        let mut b = [0u8; 16];
        b.copy_from_slice(&rng.bytes(16));
        spec.items.push((-1, 0, vec![9, 9], Some(Uuid(b))));
    }
    if mutation == 29 {
        // game layer data missing (empty processor result)
        for d in spec.datas.iter_mut().take(1) {
            d.0 = vec![1, 2, 3];
        }
    }
    spec.strings.push("author".into());
    spec.strings.push(String::new());
    spec
}

const NUM_MUTATIONS: u32 = 35;

#[test]
fn datafile_writer_matches_cpp() {
    let dir = scratch_dir();
    let mut rng = Rng::new(21);
    let mut compared = 0;
    for case in 0..300 {
        let spec = if case % 3 == 0 {
            // generic items: random types, ids, uuids and data
            let mut s = Spec::default();
            for _ in 0..rng.below(40) {
                let ty = match rng.below(5) {
                    0 => rng.below(0x10000) as i32,
                    1 => rng.below(10) as i32,
                    2 => pick(
                        &mut rng,
                        &[
                            MAPITEMTYPE_TEST,
                            MAPITEMTYPE_AUTOMAPPER_CONFIG,
                            MAPITEMTYPE_ENVPOINTS_BEZIER,
                            65536,
                            65537,
                        ],
                    ),
                    3 => -1,
                    _ => 0x7FFF,
                };
                let uuid = if ty == -1 {
                    let mut b = [0u8; 16];
                    b.copy_from_slice(&rng.bytes(16));
                    if rng.below(2) == 0 {
                        b = [7; 16];
                    }
                    Some(Uuid(b))
                } else {
                    None
                };
                let len = rng.below(20) as usize;
                s.items.push((
                    ty,
                    rng.below(0x10000) as i32,
                    (0..len).map(|_| rng.next_u64() as i32).collect(),
                    uuid,
                ));
            }
            for _ in 0..rng.below(6) {
                let len = 1 + rng.below(5000) as usize;
                let data = if rng.below(2) == 0 {
                    rng.bytes(len)
                } else {
                    (0..len).map(|i| (i % 7) as u8).collect()
                };
                s.datas.push((data, rng.below(2) == 0));
            }
            s.strings
                .push(["", "a", "hello world"][case % 3].to_string());
            s
        } else {
            gen_map(&mut rng, 0)
        };
        let a = dir.join(format!("w{case}_rust.map"));
        let b = dir.join(format!("w{case}_cpp.map"));
        spec.write_rust(&a);
        spec.write_cpp(&b);
        let ra = std::fs::read(&a).unwrap();
        let rb = std::fs::read(&b).unwrap();
        assert!(ra == rb, "writer output differs in case {case}");
        compared += 1;
        let _ = std::fs::remove_file(&a);
        let _ = std::fs::remove_file(&b);
    }
    eprintln!("datafile writer: {compared}/{compared} files byte-identical");
}

/// The corpus: upstream maps plus generated ones (with and without defects).
fn corpus(dir: &Path, generated: usize) -> Vec<PathBuf> {
    let mut paths = upstream_maps();
    let mut rng = Rng::new(31);
    for i in 0..generated {
        let mutation = if i % 3 == 0 {
            0
        } else {
            1 + (i as u32 / 3) % (NUM_MUTATIONS - 1)
        };
        let spec = gen_map(&mut rng, mutation);
        let p = dir.join(format!("gen{i}_m{mutation}.map"));
        spec.write_rust(&p);
        paths.push(p);
    }
    paths
}

#[test]
fn datafile_reader_matches_cpp() {
    let dir = scratch_dir().join("reader");
    std::fs::create_dir_all(&dir).unwrap();
    let mut t = Tally::default();
    let paths = corpus(&dir, 150);
    let mut opened = 0;
    for p in &paths {
        let label = p.display().to_string();
        let rust = RustFile::open(p, Kind::Datafile);
        let cpp = CppFile::open(p, Kind::Datafile);
        t.eq(rust.is_some(), cpp.is_some(), || format!("{label} open"));
        if let (Some(mut rust), Some(cpp)) = (rust, cpp) {
            compare_files(&mut t, &mut rust, &cpp, &label);
            opened += 1;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    eprintln!(
        "datafile reader: {} files ({opened} opened), {} comparisons, 0 differences",
        paths.len(),
        t.compared
    );
}

/// Copies `bytes` with one corruption applied.
fn corrupt(rng: &mut Rng, bytes: &[u8], kind: u64) -> Vec<u8> {
    let mut b = bytes.to_vec();
    let int_at = |b: &[u8], i: usize| i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    let set_int =
        |b: &mut Vec<u8>, i: usize, v: i32| b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    match kind {
        0 => b.truncate(rng.below(b.len() as u64 + 1) as usize),
        1 => b.truncate(rng.below(40) as usize),
        2 => {
            // flip bytes in the header and info region
            let region = (36 + 4 * 64).min(b.len());
            for _ in 0..1 + rng.below(3) {
                let at = rng.below(region as u64) as usize;
                b[at] ^= 1 << rng.below(8);
            }
        }
        3 => {
            // overwrite a header int with a boundary value
            let field = 1 + rng.below(8) as usize;
            let v = pick(
                rng,
                &[
                    0,
                    -1,
                    1,
                    2,
                    3,
                    4,
                    5,
                    i32::MAX,
                    i32::MIN,
                    0x10000,
                    0x10001,
                    int_at(&b, field) + 4,
                    int_at(&b, field) - 4,
                ],
            );
            set_int(&mut b, field, v);
        }
        4 => {
            // old v4 maps whose size/swaplen do not count the data sizes
            let num_data = int_at(&b, 6);
            let which = rng.below(3);
            if which != 1 {
                let v = int_at(&b, 2) - num_data * 4;
                set_int(&mut b, 2, v);
            }
            if which != 0 {
                let v = int_at(&b, 3) - num_data * 4 + pick(rng, &[0, 0, 0, 1, 2]);
                set_int(&mut b, 3, v);
            }
        }
        5 => {
            // corrupt data blobs (end of file)
            let n = b.len();
            for _ in 0..1 + rng.below(8) {
                let at = n - 1 - rng.below((n / 3).max(1) as u64) as usize;
                b[at] = rng.next_u64() as u8;
            }
        }
        6 => {
            // corrupt the info region (types/offsets/sizes/items)
            let n = b.len();
            let at = 36 + rng.below((n - 36).min(2000) as u64) as usize;
            let at = at - at % 4;
            if at + 4 <= n {
                let r = rng.next_u64() as i32;
                let v = pick(rng, &[0, -1, 1, 4, 8, 0xFFFF, 0x10000, i32::MIN, r]);
                set_int(&mut b, at / 4, v);
            }
        }
        7 => {
            b[..4].copy_from_slice(pick(rng, &[b"ATAD", b"DATA", b"DATB", b"\0\0\0\0"]));
            set_int(&mut b, 1, pick(rng, &[3, 4, 3, 1]));
        }
        _ => {
            let n = 1 + rng.below(16) as usize;
            b.extend(rng.bytes(n))
        }
    }
    b
}

#[test]
fn corrupted_files_match_cpp() {
    let dir = scratch_dir().join("corrupt");
    std::fs::create_dir_all(&dir).unwrap();
    let mut t = Tally::default();
    let sources = corpus(&dir, 30);
    let mut rng = Rng::new(41);
    let (mut files, mut df_opened, mut maps_loaded) = (0, 0, 0);
    for (si, src) in sources.iter().enumerate() {
        let bytes = std::fs::read(src).unwrap();
        if bytes.len() < 36 {
            continue;
        }
        for k in 0..27u64 {
            let data = corrupt(&mut rng, &bytes, k % 9);
            let p = dir.join(format!("c{si}_{k}.map"));
            std::fs::write(&p, &data).unwrap();
            let label = format!("{} corruption {k}", src.display());
            files += 1;
            for kind in [Kind::Datafile, Kind::Map] {
                let rust = RustFile::open(&p, kind);
                let cpp = CppFile::open(&p, kind);
                t.eq(rust.is_some(), cpp.is_some(), || {
                    format!(
                        "{label} open ({})",
                        if kind == Kind::Map { "map" } else { "datafile" }
                    )
                });
                if let (Some(mut rust), Some(cpp)) = (rust, cpp) {
                    compare_files(&mut t, &mut rust, &cpp, &label);
                    if kind == Kind::Map {
                        maps_loaded += 1
                    } else {
                        df_opened += 1
                    }
                }
            }
            let _ = std::fs::remove_file(&p);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    eprintln!(
        "corrupted files: {files} files ({df_opened} opened as datafile, {maps_loaded} loaded as map), {} comparisons, 0 differences",
        t.compared
    );
}

#[test]
fn map_load_matches_cpp() {
    let dir = scratch_dir().join("maps");
    std::fs::create_dir_all(&dir).unwrap();
    let mut t = Tally::default();
    let paths = corpus(&dir, 300);
    let (mut loaded, mut rejected) = (0, 0);
    for p in &paths {
        let label = p.display().to_string();
        let rust = RustFile::open(p, Kind::Map);
        let cpp = CppFile::open(p, Kind::Map);
        t.eq(rust.is_some(), cpp.is_some(), || format!("{label} load"));
        match (rust, cpp) {
            (Some(mut rust), Some(cpp)) => {
                compare_files(&mut t, &mut rust, &cpp, &label);
                loaded += 1;
            }
            _ => rejected += 1,
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    eprintln!(
        "map load: {} files ({loaded} loaded, {rejected} rejected by both), {} comparisons, 0 differences",
        paths.len(),
        t.compared
    );
}

// ---------------------------------------------------------------------------
// layers and collision

struct CppWorld {
    p: *mut c_void,
}

impl Drop for CppWorld {
    fn drop(&mut self) {
        unsafe { cpp_map_world_free(self.p) }
    }
}

fn rand_coord(rng: &mut Rng, tiles: i32) -> f32 {
    let span = tiles * 32 + 200;
    match rng.below(6) {
        0 => (rng.below(span as u64) as i32 - 100) as f32,
        1 => (rng.below(span as u64) as i32 - 100) as f32 + 0.5,
        2 => {
            (rng.below(tiles as u64) as i32 * 32) as f32
                + pick(rng, &[-0.5f32, 0.49999997, 31.5, 15.999, 16.0])
        }
        _ => (rng.below(span as u64 * 1000) as f32 / 1000.0) - 100.0,
    }
}

fn rand_pos(rng: &mut Rng, w: i32, h: i32) -> Vec2 {
    Vec2::new(rand_coord(rng, w), rand_coord(rng, h))
}

fn rand_vel(rng: &mut Rng) -> Vec2 {
    let scale = pick(rng, &[0.0001f32, 1.0, 10.0, 40.0, 300.0]);
    Vec2::new(
        (rng.below(2001) as f32 / 1000.0 - 1.0) * scale,
        (rng.below(2001) as f32 / 1000.0 - 1.0) * scale,
    )
}

fn compare_world(
    t: &mut Tally,
    rng: &mut Rng,
    rust_map: &mut Map,
    cpp_map: &CppFile,
    label: &str,
    game_only: bool,
    init_skip: bool,
) {
    let layers = Layers::new(rust_map, game_only, init_skip);
    let mut col = Collision::new(rust_map, &layers);
    let world = CppWorld {
        p: unsafe { cpp_map_world_new(cpp_map.p, game_only as i32, init_skip as i32) },
    };
    let wp = world.p;

    // layer discovery
    let which = [
        layers.game_group_index(),
        layers.game_layer_index(),
        layers.tele_layer_index(),
        layers.speedup_layer_index(),
        layers.front_layer_index(),
        layers.switch_layer_index(),
        layers.tune_layer_index(),
    ];
    for (i, idx) in which.iter().enumerate() {
        t.eq(
            idx.unwrap_or(-1),
            unsafe { cpp_map_world_layer_item(wp, i as i32) },
            || format!("{label} layer item {i}"),
        );
    }
    let mut info = [0i32; 9];
    unsafe { cpp_map_world_layers_info(wp, info.as_mut_ptr()) };
    t.eq(
        (layers.num_groups(), layers.num_layers()),
        (info[0], info[1]),
        || format!("{label} layers info"),
    );
    for i in 0..layers.num_groups() {
        t.eq(
            layers.group_item_index(i),
            unsafe { cpp_map_world_group_get(wp, i) },
            || format!("{label} group {i}"),
        );
    }
    for i in 0..layers.num_layers() {
        t.eq(
            layers.layer_item_index(i),
            unsafe { cpp_map_world_layer_get(wp, i) },
            || format!("{label} layer {i}"),
        );
    }
    unsafe { cpp_map_world_info(wp, info.as_mut_ptr()) };
    let rinfo = [
        col.width(),
        col.height(),
        col.highest_switch_number,
        col.game_layer().is_some() as i32,
        col.tele_layer().is_some() as i32,
        col.speedup_layer().is_some() as i32,
        col.front_layer().is_some() as i32,
        col.switch_layer().is_some() as i32,
        col.tune_layer().is_some() as i32,
    ];
    t.eq(rinfo, info, || format!("{label} collision info"));
    // the map's items and data after Init (game group reset, tile skip, switch types)
    for i in 0..rust_map.num_items() {
        t.eq(rust_map.item(i).data.to_vec(), cpp_map.item(i).3, || {
            format!("{label} item {i} after init")
        });
    }
    for i in 0..rust_map.num_data() {
        t.eq(
            rust_map.data(i).map(<[u8]>::to_vec),
            cpp_map.data(i, false),
            || format!("{label} data {i} after init"),
        );
    }

    let (w, h) = (col.width(), col.height());
    let count = w * h;
    let has_front = info[6] != 0;
    let has_tele = info[4] != 0;
    let has_speedup = info[5] != 0;
    let has_switch = info[7] != 0;
    let has_tune = info[8] != 0;

    if col.game_layer().is_some() {
        let mut out = vec![0u8; count as usize];
        let n = unsafe { cpp_map_col_fill_antibot(wp, out.as_mut_ptr(), count) };
        t.eq((col.antibot_tiles(), n), (out, count), || {
            format!("{label} antibot tiles")
        });
    }

    // HasHookTeleIns first: the original's TeleIns() inserts into the map it reads.
    for old in [false, true] {
        col.config.old_teleport_hook = old;
        t.eq(
            col.has_hook_tele_ins() as i32,
            unsafe { cpp_map_col_has_hook_tele_ins(wp, old as i32) },
            || format!("{label} has hook tele ins"),
        );
    }
    let mut buf = vec![0f32; 2 << 20];
    for number in -1..257 {
        for (kind, list) in [
            col.tele_ins(number),
            col.tele_outs(number),
            col.tele_check_outs(number),
            col.tele_others(number),
        ]
        .iter()
        .enumerate()
        {
            let n = unsafe {
                cpp_map_col_tele_list(wp, kind as i32, number, buf.as_mut_ptr(), 1 << 20)
            };
            let cpp: Vec<(u32, u32)> = (0..n as usize)
                .map(|i| (buf[2 * i].to_bits(), buf[2 * i + 1].to_bits()))
                .collect();
            t.eq(
                list.iter().map(|v| vbits(*v)).collect::<Vec<_>>(),
                cpp,
                || format!("{label} tele list {kind} {number}"),
            );
        }
        t.eq(
            col.tele_all_size(number) as i32,
            unsafe { cpp_map_col_tele_all_size(wp, number) },
            || format!("{label} tele all size"),
        );
        for offset in 0..4 {
            let mut out = [0f32; 2];
            unsafe { cpp_map_col_tele_all_get(wp, number, offset, out.as_mut_ptr()) };
            t.eq(
                vbits(col.tele_all_get(number, offset as usize)),
                (out[0].to_bits(), out[1].to_bits()),
                || format!("{label} tele all get"),
            );
        }
    }

    let mut switch_active = [false; 256];
    for _ in 0..4000 {
        let q = rng.below(30);
        let p = rand_pos(rng, w, h);
        let p1 = rand_pos(rng, w, h);
        let ix = rng.below((w * 32 + 200) as u64) as i32 - 100;
        let iy = rng.below((h * 32 + 200) as u64) as i32 - 100;
        let index = rng.below(count as u64 + 2) as i32 - 2;
        match q {
            0 => {
                t.eq(
                    col.check_point(p.x, p.y) as i32,
                    unsafe { cpp_map_col_check_point(wp, p.x, p.y) },
                    || format!("{label} check point {p:?}"),
                );
                t.eq(
                    col.get_collision_at(p.x, p.y),
                    unsafe { cpp_map_col_get_collision_at(wp, p.x, p.y) },
                    || format!("{label} collision at"),
                );
                t.eq(
                    col.get_front_collision_at(p.x, p.y),
                    unsafe { cpp_map_col_get_front_collision_at(wp, p.x, p.y) },
                    || format!("{label} front collision at"),
                );
                t.eq(
                    col.get_pure_map_index(p.x, p.y),
                    unsafe { cpp_map_col_get_pure_map_index(wp, p.x, p.y) },
                    || format!("{label} pure index"),
                );
                t.eq(
                    col.get_map_index(p),
                    unsafe { cpp_map_col_get_map_index(wp, p.x, p.y) },
                    || format!("{label} map index {p:?}"),
                );
            }
            1 => {
                t.eq(
                    col.get_tile(ix, iy),
                    unsafe { cpp_map_col_get_tile(wp, ix, iy) },
                    || format!("{label} get tile"),
                );
                t.eq(
                    col.get_front_tile(ix, iy),
                    unsafe { cpp_map_col_get_front_tile(wp, ix, iy) },
                    || format!("{label} front tile"),
                );
                t.eq(
                    col.is_solid(ix, iy),
                    unsafe { cpp_map_col_is_solid(wp, ix, iy) },
                    || format!("{label} is solid"),
                );
                t.eq(
                    col.is_no_laser(ix, iy),
                    unsafe { cpp_map_col_is_no_laser(wp, ix, iy) },
                    || format!("{label} no laser"),
                );
                t.eq(
                    col.is_front_no_laser(ix, iy),
                    unsafe { cpp_map_col_is_front_no_laser(wp, ix, iy) },
                    || format!("{label} front no laser"),
                );
                let mut out = [0f32; 2];
                let r = unsafe { cpp_map_col_mover_speed(wp, ix, iy, out.as_mut_ptr()) };
                let rr = col
                    .mover_speed(ix, iy)
                    .map_or((0, (out[0].to_bits(), out[1].to_bits())), |(i, v)| {
                        (i, vbits(v))
                    });
                t.eq(rr, (r, (out[0].to_bits(), out[1].to_bits())), || {
                    format!("{label} mover speed")
                });
            }
            2 => {
                let (nx, ny) = (rng.below(w as u64) as i32, rng.below(h as u64) as i32);
                t.eq(
                    col.get_index(nx, ny),
                    unsafe { cpp_map_col_get_index_xy(wp, nx, ny) },
                    || format!("{label} get index"),
                );
                t.eq(
                    col.get_front_index(nx, ny),
                    unsafe { cpp_map_col_get_front_index_xy(wp, nx, ny) },
                    || format!("{label} front index"),
                );
                let (ex, ey) = (
                    rng.below(w as u64 + 4) as i32 - 2,
                    rng.below(h as u64 + 4) as i32 - 2,
                );
                for (layer, present) in [
                    (LAYER_GAME, true),
                    (LAYER_FRONT, has_front),
                    (LAYER_TELE, has_tele),
                    (LAYER_SPEEDUP, has_speedup),
                    (LAYER_SWITCH, has_switch),
                    (LAYER_TUNE, has_tune),
                ] {
                    if present && col.game_layer().is_some() {
                        t.eq(
                            col.entity(ex, ey, layer),
                            unsafe { cpp_map_col_entity(wp, ex, ey, layer) },
                            || format!("{label} entity {layer}"),
                        );
                    }
                }
            }
            3..=8 => {
                let which = (q - 3) as i32;
                let p0 = if rng.below(10) == 0 { p1 } else { p };
                for flags in [4, 5, 7, 0] {
                    let mut out = [0f32; 4];
                    let mut tele = -77;
                    let cr = unsafe {
                        cpp_map_col_intersect(
                            wp,
                            which,
                            p0.x,
                            p0.y,
                            p1.x,
                            p1.y,
                            flags,
                            out.as_mut_ptr(),
                            &mut tele,
                        )
                    };
                    col.config.old_teleport_hook = flags & 2 != 0;
                    col.config.old_teleport_weapons = flags & 2 != 0;
                    let want_tele = flags & 1 != 0;
                    let (r, rt) = match which {
                        0 => (col.intersect_line(p0, p1), None),
                        1 => col.intersect_line_tele_hook(p0, p1, want_tele),
                        2 => col.intersect_line_tele_weapon(p0, p1, want_tele),
                        3 => (col.intersect_no_laser(p0, p1), None),
                        4 => (col.intersect_no_laser_no_walls(p0, p1), None),
                        _ => (col.intersect_air(p0, p1), None),
                    };
                    t.eq(r.tile, cr, || {
                        format!("{label} intersect {which} {p0:?} {p1:?} tile")
                    });
                    if flags & 4 != 0 {
                        t.eq(
                            (vbits(r.collision), vbits(r.before_collision)),
                            (
                                (out[0].to_bits(), out[1].to_bits()),
                                (out[2].to_bits(), out[3].to_bits()),
                            ),
                            || format!("{label} intersect {which} {p0:?} {p1:?} positions"),
                        );
                    }
                    if want_tele && (which == 1 || which == 2) {
                        t.eq(rt.unwrap_or(-77), tele, || {
                            format!("{label} intersect {which} tele nr")
                        });
                    }
                }
            }
            9 | 10 => {
                let mut pos = p;
                let mut vel = rand_vel(rng);
                let e = pick(rng, &[0.0f32, 0.5, 1.0, -0.3, 2.0]);
                let (mut cpos, mut cvel) = ([pos.x, pos.y], [vel.x, vel.y]);
                let mut bounces = -1;
                unsafe {
                    cpp_map_col_move_point(
                        wp,
                        cpos.as_mut_ptr(),
                        cvel.as_mut_ptr(),
                        e,
                        &mut bounces,
                    )
                };
                let rb = col.move_point(&mut pos, &mut vel, e);
                t.eq(
                    (vbits(pos), vbits(vel), rb),
                    (
                        (cpos[0].to_bits(), cpos[1].to_bits()),
                        (cvel[0].to_bits(), cvel[1].to_bits()),
                        bounces,
                    ),
                    || format!("{label} move point"),
                );
            }
            11..=14 => {
                let mut pos = p;
                let mut vel = rand_vel(rng);
                let size = if rng.below(3) == 0 {
                    Vec2::new(rng.below(64) as f32 + 0.5, rng.below(64) as f32)
                } else {
                    Vec2::new(28.0, 28.0)
                };
                let e = Vec2::new(
                    pick(rng, &[0.0f32, 0.5, 1.0, -0.5, 1.5, -2.0]),
                    pick(rng, &[0.0f32, 0.5, 1.0, -0.5, 1.5, -2.0]),
                );
                let (mut cpos, mut cvel) = ([pos.x, pos.y], [vel.x, vel.y]);
                let use_grounded = rng.below(2) == 0;
                let mut cg = 0;
                unsafe {
                    cpp_map_col_move_box(
                        wp,
                        cpos.as_mut_ptr(),
                        cvel.as_mut_ptr(),
                        size.x,
                        size.y,
                        e.x,
                        e.y,
                        if use_grounded {
                            &mut cg
                        } else {
                            std::ptr::null_mut()
                        },
                    )
                };
                let mut g = false;
                col.move_box(
                    &mut pos,
                    &mut vel,
                    size,
                    e,
                    if use_grounded { Some(&mut g) } else { None },
                );
                t.eq(
                    (vbits(pos), vbits(vel), g as i32),
                    (
                        (cpos[0].to_bits(), cpos[1].to_bits()),
                        (cvel[0].to_bits(), cvel[1].to_bits()),
                        cg,
                    ),
                    || format!("{label} move box {p:?} {size:?} {e:?}"),
                );
                t.eq(
                    col.test_box(p, size) as i32,
                    unsafe { cpp_map_col_test_box(wp, p.x, p.y, size.x, size.y) },
                    || format!("{label} test box"),
                );
                t.eq(
                    col.is_on_ground(p, size.x) as i32,
                    unsafe { cpp_map_col_is_on_ground(wp, p.x, p.y, size.x) },
                    || format!("{label} on ground"),
                );
            }
            15 | 16 => {
                let distance = pick(rng, &[18.0f32, 0.0, 32.0, 5.5, 16.0]);
                let override_ = if rng.below(4) == 0 {
                    rng.below(count as u64) as i32
                } else {
                    -1
                };
                for use_switch in [false, true] {
                    let active = |n: u8| switch_active[n as usize];
                    let r = col.get_move_restrictions(
                        if use_switch { Some(&active) } else { None },
                        p,
                        distance,
                        override_,
                    );
                    let c = unsafe {
                        cpp_map_col_move_restrictions(
                            wp,
                            use_switch as i32,
                            p.x,
                            p.y,
                            distance,
                            override_,
                        )
                    };
                    t.eq(r, c, || format!("{label} move restrictions"));
                }
            }
            17 => {
                let max = rng.below(5) as u32;
                let mut out = vec![0i32; 1 << 16];
                let p0 = if rng.below(5) == 0 { p1 } else { p };
                let n = unsafe {
                    cpp_map_col_get_map_indices(
                        wp,
                        p0.x,
                        p0.y,
                        p1.x,
                        p1.y,
                        max,
                        out.as_mut_ptr(),
                        1 << 16,
                    )
                };
                out.truncate(n as usize);
                t.eq(col.get_map_indices(p0, p1, max), out, || {
                    format!("{label} map indices")
                });
                t.eq(
                    col.get_index_between(p0, p1),
                    unsafe { cpp_map_col_get_index_vec(wp, p0.x, p0.y, p1.x, p1.y) },
                    || format!("{label} index between"),
                );
            }
            18..=21 => {
                for which in 0..21 {
                    if which == 13 && index < 0 {
                        continue;
                    }
                    let r = match which {
                        0 => col.tile_exists(index) as i32,
                        1 => col.tile_exists_next(index) as i32,
                        2 => col.get_tile_index(index),
                        3 => col.get_front_tile_index(index),
                        4 => col.get_tile_flags(index),
                        5 => col.get_front_tile_flags(index),
                        6 => col.is_teleport(index),
                        7 => col.is_evil_teleport(index),
                        8 => col.is_check_teleport(index) as i32,
                        9 => col.is_check_evil_teleport(index) as i32,
                        10 => col.is_teleport_weapon(index),
                        11 => col.is_teleport_hook(index),
                        12 => col.is_tele_checkpoint(index),
                        13 => col.is_speedup(index) as i32,
                        14 => col.is_tune(index),
                        15 => col.get_switch_type(index),
                        16 => col.get_switch_number(index),
                        17 => col.get_switch_delay(index),
                        18 => col.is_wall_jump(index),
                        19 => col.is_time_checkpoint(index),
                        _ => col.is_front_time_checkpoint(index),
                    };
                    t.eq(
                        r,
                        unsafe { cpp_map_col_index_query(wp, which, index) },
                        || format!("{label} index query {which} {index}"),
                    );
                }
                let mut out = [0f32; 2];
                unsafe { cpp_map_col_get_pos(wp, index, out.as_mut_ptr()) };
                t.eq(
                    vbits(col.get_pos(index)),
                    (out[0].to_bits(), out[1].to_bits()),
                    || format!("{label} get pos"),
                );
                let (mut dir, mut ints) = ([0f32; 2], [0i32; 3]);
                unsafe { cpp_map_col_get_speedup(wp, index, dir.as_mut_ptr(), ints.as_mut_ptr()) };
                let r = col.get_speedup(index).map_or(
                    ((dir[0].to_bits(), dir[1].to_bits()), ints),
                    |(d, f, m, ty)| (vbits(d), [f, m, ty]),
                );
                t.eq(r, ((dir[0].to_bits(), dir[1].to_bits()), ints), || {
                    format!("{label} get speedup")
                });
                let mut door = [0i32; 3];
                unsafe { cpp_map_col_get_door_tile(wp, index, door.as_mut_ptr()) };
                let d = col.get_door_tile(index);
                t.eq(
                    [d.index as i32, d.flags as i32, d.number as i32],
                    door,
                    || format!("{label} door tile"),
                );
            }
            22 => {
                let (x, y) = (
                    rng.below((w * 32 + 64) as u64) as i32 - 32,
                    rng.below((h * 32 + 64) as u64) as i32 - 32,
                );
                let (ox, oy) = pick(rng, &[(32, 0), (-32, 0), (0, 32), (0, -32)]);
                t.eq(
                    col.is_through(x, y, ox, oy, p, p1) as i32,
                    unsafe { cpp_map_col_is_through(wp, x, y, ox, oy, p.x, p.y, p1.x, p1.y) },
                    || format!("{label} is through"),
                );
                t.eq(
                    col.is_hook_blocker(x, y, p, p1) as i32,
                    unsafe { cpp_map_col_is_hook_blocker(wp, x, y, p.x, p.y, p1.x, p1.y) },
                    || format!("{label} hook blocker"),
                );
            }
            23 if rng.below(8) == 0 => {
                // doors and switches change state
                let ty = pick(
                    rng,
                    &[TILE_STOPA as u8, TILE_STOP as u8, TILE_STOPS as u8, 0],
                );
                let fl = pick(rng, &ROTATIONS);
                let number = rng.below(12) as u8;
                col.set_door_collision_at(p.x, p.y, ty, fl, number);
                unsafe {
                    cpp_map_col_set_door_collision_at(
                        wp,
                        p.x,
                        p.y,
                        ty as i32,
                        fl as i32,
                        number as i32,
                    )
                };
                let n = rng.below(256) as usize;
                switch_active[n] = !switch_active[n];
                unsafe { cpp_map_world_set_switch_active(wp, n as i32, switch_active[n] as i32) };
                for (k, active) in switch_active.iter_mut().enumerate().take(12) {
                    if rng.below(2) == 0 {
                        *active = !*active;
                        unsafe { cpp_map_world_set_switch_active(wp, k as i32, *active as i32) };
                    }
                }
            }
            24 if rng.below(20) == 0 => {
                let tile = pick(
                    rng,
                    &[TILE_SOLID, TILE_AIR, TILE_NOHOOK, TILE_THROUGH, TILE_STOP],
                );
                col.set_collision_at(p.x, p.y, tile);
                unsafe { cpp_map_col_set_collision_at(wp, p.x, p.y, tile) };
            }
            _ => {}
        }
    }
    drop(world);
}

#[test]
fn collision_matches_cpp() {
    let dir = scratch_dir().join("collision");
    std::fs::create_dir_all(&dir).unwrap();
    let mut t = Tally::default();
    let mut rng = Rng::new(51);
    let mut worlds = 0;
    let paths = corpus(&dir, 90);
    for (i, p) in paths.iter().enumerate() {
        let label = p.display().to_string();
        let (Ok(mut rust_map), Some(cpp_map)) =
            (Map::load(p.to_str().unwrap()), CppFile::open(p, Kind::Map))
        else {
            continue;
        };
        let (game_only, init_skip) = match i % 4 {
            0 => (false, true),
            1 => (false, false),
            2 => (true, true),
            _ => (false, true),
        };
        compare_world(
            &mut t,
            &mut rng,
            &mut rust_map,
            &cpp_map,
            &label,
            game_only,
            init_skip,
        );
        worlds += 1;
    }
    let _ = std::fs::remove_dir_all(&dir);
    eprintln!(
        "collision: {worlds} maps, {} comparisons, 0 differences",
        t.compared
    );
}
