//! Differential tests for engine/shared/snapshot against the C++ original
//! (compiled through `cpp/snapshot.cpp`).

use renet_parity::Rng;
use renet_snapshot::*;
use std::os::raw::{c_int, c_longlong, c_uint, c_ulonglong, c_void};

unsafe extern "C" {
    fn cpp_snapshot_crc(d: *const u8, size: c_int) -> c_uint;
    fn cpp_snapshot_is_valid(d: *const u8, size: c_int, actual: c_int) -> c_int;
    fn cpp_snapshot_get_item_index(d: *const u8, size: c_int, key: c_int) -> c_int;
    fn cpp_snapshot_get_item_size(d: *const u8, size: c_int, index: c_int) -> c_int;
    fn cpp_snapshot_get_item_type(d: *const u8, size: c_int, index: c_int) -> c_int;
    fn cpp_snapshot_get_external_item_type(d: *const u8, size: c_int, internal: c_int) -> c_int;
    fn cpp_snapshot_find_item(d: *const u8, size: c_int, ty: c_int, id: c_int) -> c_int;
    fn cpp_snapshot_invalidate_item(d: *mut u8, size: c_int, index: c_int);

    fn cpp_snapshot_builder_new() -> *mut c_void;
    fn cpp_snapshot_builder_free(b: *mut c_void);
    fn cpp_snapshot_builder_init(b: *mut c_void, sixup: c_int);
    fn cpp_snapshot_builder_init7(b: *mut c_void, d: *const u8, size: c_int);
    fn cpp_snapshot_builder_new_item(
        b: *mut c_void,
        ty: c_int,
        id: c_int,
        data: *const c_int,
        size: c_int,
    ) -> c_int;
    fn cpp_snapshot_builder_new_item_raw(
        b: *mut c_void,
        ty: c_int,
        id: c_int,
        size: c_int,
        fill: c_int,
    ) -> c_int;
    fn cpp_snapshot_builder_find_item_index_by_key(b: *mut c_void, key: c_int) -> c_int;
    fn cpp_snapshot_builder_get_item_size(b: *mut c_void, index: c_int) -> c_int;
    fn cpp_snapshot_builder_finish(b: *mut c_void, out: *mut u8) -> c_int;
    fn cpp_snapshot_builder_finish_if_no_dropped_items(b: *mut c_void, out: *mut u8) -> c_int;

    fn cpp_snapshot_delta_new() -> *mut c_void;
    fn cpp_snapshot_delta_clone(d: *mut c_void) -> *mut c_void;
    fn cpp_snapshot_delta_free(d: *mut c_void);
    fn cpp_snapshot_delta_set_staticsize(d: *mut c_void, ty: c_int, size: c_int);
    fn cpp_snapshot_delta_get_data_rate(d: *mut c_void, index: c_int) -> c_ulonglong;
    fn cpp_snapshot_delta_get_data_updates(d: *mut c_void, index: c_int) -> c_ulonglong;
    fn cpp_snapshot_delta_empty(d: *mut c_void, out: *mut c_int);
    fn cpp_snapshot_delta_create(
        d: *mut c_void,
        from: *const u8,
        fs: c_int,
        to: *const u8,
        ts: c_int,
        out: *mut u8,
    ) -> c_int;
    fn cpp_snapshot_delta_unpack(
        d: *mut c_void,
        from: *const u8,
        fs: c_int,
        src: *const u8,
        ss: c_int,
        out: *mut u8,
    ) -> c_int;

    fn cpp_snapshot_storage_new() -> *mut c_void;
    fn cpp_snapshot_storage_free(s: *mut c_void);
    fn cpp_snapshot_storage_add(
        s: *mut c_void,
        tick: c_int,
        tagtime: c_longlong,
        size: c_int,
        d: *const u8,
        alt_size: c_int,
        alt: *const u8,
    );
    fn cpp_snapshot_storage_purge_until(s: *mut c_void, tick: c_int);
    fn cpp_snapshot_storage_purge_all(s: *mut c_void);
    fn cpp_snapshot_storage_get(
        s: *mut c_void,
        tick: c_int,
        tagtime: *mut c_longlong,
        out: *mut u8,
        alt_out: *mut u8,
        alt_size: *mut c_int,
    ) -> c_int;
    fn cpp_snapshot_storage_dump(s: *mut c_void, out: *mut c_int, cap: c_int) -> c_int;
}

/// The UUID scheme of `cpp/snapshot.cpp`: every id has a UUID, the first 40
/// extended ids are registered.
struct TestUuids;
const TEST_NUM_UUIDS: i32 = 40;

fn test_uuid(id: i32) -> Uuid {
    std::array::from_fn(|i| {
        (((id as u32).wrapping_mul(2654435761) >> ((i & 3) * 8)) as u8) ^ ((i * 37 + 1) as u8)
    })
}

impl UuidResolver for TestUuids {
    fn get_uuid(&self, id: i32) -> Uuid {
        test_uuid(id)
    }
    fn lookup_uuid(&self, uuid: &Uuid) -> i32 {
        (OFFSET_UUID..OFFSET_UUID + TEST_NUM_UUIDS)
            .find(|&id| test_uuid(id) == *uuid)
            .unwrap_or(UUID_UNKNOWN)
    }
}

struct CppBuilder(*mut c_void);
impl Drop for CppBuilder {
    fn drop(&mut self) {
        unsafe { cpp_snapshot_builder_free(self.0) }
    }
}
struct CppDelta(*mut c_void);
impl Drop for CppDelta {
    fn drop(&mut self) {
        unsafe { cpp_snapshot_delta_free(self.0) }
    }
}
struct CppStorage(*mut c_void);
impl Drop for CppStorage {
    fn drop(&mut self) {
        unsafe { cpp_snapshot_storage_free(self.0) }
    }
}

fn cpp_finish(b: &CppBuilder, if_no_dropped: bool) -> Option<Vec<u8>> {
    let mut out = vec![0u8; MAX_SIZE];
    let n = unsafe {
        if if_no_dropped {
            cpp_snapshot_builder_finish_if_no_dropped_items(b.0, out.as_mut_ptr())
        } else {
            cpp_snapshot_builder_finish(b.0, out.as_mut_ptr())
        }
    };
    (n >= 0).then(|| {
        out.truncate(n as usize);
        out
    })
}

/// Random item parameters with many overlapping keys.
fn random_type(rng: &mut Rng, sixup: bool) -> i32 {
    match rng.below(20) {
        0..=11 => rng.below(24) as i32,
        12 | 13 => OFFSET_UUID + rng.below(TEST_NUM_UUIDS as u64 + 4) as i32,
        14 => rng.below(MAX_TYPE as u64 + 1) as i32,
        15 if sixup => -(rng.below(30) as i32) - 1,
        15 => 0x7fff - rng.below(4) as i32,
        _ => rng.below(64) as i32,
    }
}

fn random_size_ints(rng: &mut Rng, big: bool) -> usize {
    match rng.below(if big { 12 } else { 10 }) {
        0 => 0,
        1..=7 => 1 + rng.below(12) as usize,
        8 | 9 => rng.below(64) as usize,
        _ => rng.below(6000) as usize,
    }
}

fn random_data(rng: &mut Rng, n: usize) -> Vec<i32> {
    (0..n)
        .map(|_| match rng.below(4) {
            0 => 0,
            1 => rng.below(200) as i32 - 100,
            _ => rng.next_u64() as i32 >> rng.below(31),
        })
        .collect()
}

/// Builds the same random snapshot with both builders, comparing every return
/// value. Returns the snapshot (or `None` when finish-if-no-dropped failed).
fn build_both(
    rng: &mut Rng,
    rb: &mut SnapshotBuilder,
    cb: &CppBuilder,
    sixup: bool,
    compared: &mut u64,
) -> Option<Snapshot> {
    rb.init(sixup);
    unsafe { cpp_snapshot_builder_init(cb.0, sixup as c_int) };
    let num = match rng.below(8) {
        0 => 0,
        1 => rng.below(1300) as usize,
        _ => rng.below(60) as usize,
    };
    let big = rng.below(6) == 0;
    let id_range = if rng.below(2) == 0 { 8 } else { 70000 };
    for _ in 0..num {
        let ty = random_type(rng, sixup);
        let id = (rng.below(id_range) as i32).min(MAX_ID);
        let n = random_size_ints(rng, big);
        if rng.below(5) == 0 {
            let fill = rng.next_u64() as i32;
            let ra = rb
                .new_item_raw(ty, id, (n * 4) as i32, &TestUuids)
                .map(|d| {
                    d.iter_mut()
                        .enumerate()
                        .for_each(|(i, v)| *v = fill.wrapping_add(i as i32))
                })
                .is_some();
            let ca =
                unsafe { cpp_snapshot_builder_new_item_raw(cb.0, ty, id, (n * 4) as c_int, fill) }
                    != 0;
            assert_eq!(ra, ca, "new_item_raw type {ty} id {id} size {n}");
        } else {
            let data = random_data(rng, n);
            let ra = rb.new_item(ty, id, &data, &TestUuids);
            let ca = unsafe {
                cpp_snapshot_builder_new_item(cb.0, ty, id, data.as_ptr(), (n * 4) as c_int)
            } != 0;
            assert_eq!(ra, ca, "new_item type {ty} id {id} size {n}");
        }
        *compared += 1;
        if rng.below(16) == 0 && rb.num_items() > 0 {
            let key =
                rb.get_item_key(rng.below(rb.num_items() as u64) as i32) ^ (rng.below(2) as i32);
            let ri = rb.find_item_index_by_key(key).unwrap_or(-1);
            assert_eq!(ri, unsafe {
                cpp_snapshot_builder_find_item_index_by_key(cb.0, key)
            });
            if ri >= 0 {
                assert_eq!(rb.get_item_size(ri), unsafe {
                    cpp_snapshot_builder_get_item_size(cb.0, ri)
                });
            }
            *compared += 1;
        }
    }
    let if_no_dropped = rng.below(3) == 0;
    let rs = if if_no_dropped {
        rb.finish_if_no_dropped_items()
    } else {
        Some(rb.finish())
    };
    let cs = cpp_finish(cb, if_no_dropped);
    assert_eq!(
        rs.as_ref().map(|s| s.as_bytes().to_vec()),
        cs,
        "finished snapshot bytes"
    );
    *compared += 1;
    rs
}

/// Compares every `CSnapshot` query on a valid snapshot.
fn check_queries(rng: &mut Rng, s: &Snapshot) -> u64 {
    let b = s.as_bytes();
    let (p, len) = (b.as_ptr(), b.len() as c_int);
    let mut compared = 0;
    assert!(s.is_valid(b.len()));
    assert_eq!(s.crc(), unsafe { cpp_snapshot_crc(p, len) });
    assert_eq!(unsafe { cpp_snapshot_is_valid(p, len, len) }, 1);
    compared += 2;
    for i in 0..s.num_items() {
        assert_eq!(s.get_item_size(i), unsafe {
            cpp_snapshot_get_item_size(p, len, i)
        });
        assert_eq!(
            s.get_item_type(i, &TestUuids),
            unsafe { cpp_snapshot_get_item_type(p, len, i) },
            "item type {i}"
        );
        compared += 2;
    }
    for _ in 0..20 {
        let key = if s.num_items() > 0 && rng.below(2) == 0 {
            s.get_item(rng.below(s.num_items() as u64) as i32).key()
        } else {
            rng.next_u64() as i32 & 0x001f_00ff
        };
        assert_eq!(s.get_item_index(key), unsafe {
            cpp_snapshot_get_item_index(p, len, key)
        });
        let internal = [
            rng.below(0x8000) as i32,
            0x7fff - rng.below(8) as i32,
            -(rng.below(5) as i32),
        ][rng.below(3) as usize];
        assert_eq!(s.get_external_item_type(internal, &TestUuids), unsafe {
            cpp_snapshot_get_external_item_type(p, len, internal)
        });
        let ty = random_type(rng, false);
        let id = rng.below(8) as i32;
        let rf = s.find_item(ty, id, &TestUuids).map_or(-1, |d| {
            (d.as_ptr() as usize - s.as_words().as_ptr() as usize) as i32
        });
        assert_eq!(
            rf,
            unsafe { cpp_snapshot_find_item(p, len, ty, id) },
            "find_item {ty} {id}"
        );
        compared += 3;
    }
    if s.num_items() > 0 {
        let index = rng.below(s.num_items() as u64) as i32;
        let mut rs = s.clone();
        rs.invalidate_item(index);
        let mut cb = b.to_vec();
        unsafe { cpp_snapshot_invalidate_item(cb.as_mut_ptr(), len, index) };
        assert_eq!(rs.as_bytes(), &cb[..]);
        compared += 1;
    }
    compared
}

#[test]
fn builder_and_queries_match_cpp() {
    let mut rng = Rng::new(0x5eed_0001);
    let mut compared = 0;
    let mut snapshots = 0;
    for round in 0..60 {
        // A builder lives for several snapshots so extended types carry over.
        let mut rb = SnapshotBuilder::new();
        let cb = CppBuilder(unsafe { cpp_snapshot_builder_new() });
        let sixup = round % 4 == 3;
        for _ in 0..12 {
            if let Some(s) = build_both(&mut rng, &mut rb, &cb, sixup, &mut compared) {
                compared += check_queries(&mut rng, &s);
                snapshots += 1;
                // Init7 on top of it, then a few more items.
                if !sixup && rng.below(3) == 0 {
                    rb.init7(&s);
                    unsafe {
                        cpp_snapshot_builder_init7(cb.0, s.as_bytes().as_ptr(), s.size() as c_int)
                    };
                    for _ in 0..rng.below(10) {
                        let (ty, id) = (random_type(&mut rng, false), rng.below(8) as i32);
                        let n = rng.below(8) as usize;
                        let data = random_data(&mut rng, n);
                        assert_eq!(
                            rb.new_item(ty, id, &data, &TestUuids),
                            unsafe {
                                cpp_snapshot_builder_new_item(
                                    cb.0,
                                    ty,
                                    id,
                                    data.as_ptr(),
                                    data.len() as c_int * 4,
                                )
                            } != 0
                        );
                        compared += 1;
                    }
                    assert_eq!(
                        Some(rb.finish().as_bytes().to_vec()),
                        cpp_finish(&cb, false)
                    );
                    compared += 1;
                }
            }
        }
    }
    eprintln!(
        "snapshot builder/queries: {snapshots} snapshots, {compared} comparisons, 0 differences"
    );
}

#[test]
fn is_valid_matches_cpp_on_garbage() {
    let mut rng = Rng::new(0x5eed_0002);
    let mut compared = 0;
    let mut valid = 0;
    let mut rb = SnapshotBuilder::new();
    let cb = CppBuilder(unsafe { cpp_snapshot_builder_new() });
    let mut c = 0;
    let base = build_both(&mut rng, &mut rb, &cb, false, &mut c);
    let base = base.unwrap_or_default();
    for case in 0..20000 {
        let mut bytes: Vec<u8> = match case % 4 {
            // pure garbage
            0 => {
                let n = rng.below(80) as usize;
                rng.bytes(n)
            }
            // plausible header and offsets
            1 | 2 => {
                let num = rng.below(6) as i32 - (rng.below(10) == 0) as i32;
                let data_size = rng.below(40) as i32 - 2;
                let mut w = vec![data_size, num];
                for _ in 0..num.max(0) {
                    w.push(match rng.below(3) {
                        0 => rng.below(10) as i32 * 4,
                        1 => rng.below(48) as i32 - 4,
                        _ => rng.next_u64() as i32,
                    });
                }
                w.extend((0..(data_size.max(0) + 3) / 4).map(|_| rng.next_u64() as i32));
                let mut b: Vec<u8> = w.iter().flat_map(|v| v.to_ne_bytes()).collect();
                b.truncate((8 + 4 * num.max(0) + data_size.max(0)) as usize);
                b
            }
            // a valid snapshot with one int changed
            _ => {
                let mut b = base.as_bytes().to_vec();
                if b.len() >= 4 {
                    let i = rng.below((b.len() / 4).min(80) as u64) as usize * 4;
                    let v = rng.below(64) as i32 - 8;
                    b[i..i + 4].copy_from_slice(&v.to_ne_bytes());
                }
                b
            }
        };
        if rng.below(20) == 0 {
            bytes.truncate(rng.below(bytes.len() as u64 + 1) as usize);
        }
        let actual = match rng.below(10) {
            0 => rng.below(200) as usize,
            1 => MAX_SIZE + 4,
            _ => bytes.len(),
        };
        let rs = Snapshot::from_bytes(&bytes);
        let r = rs.is_valid(actual);
        let cv =
            unsafe { cpp_snapshot_is_valid(bytes.as_ptr(), bytes.len() as c_int, actual as c_int) }
                != 0;
        assert_eq!(r, cv, "is_valid case {case} {bytes:?} actual {actual}");
        compared += 1;
        if r {
            valid += 1;
            if actual == bytes.len() {
                assert_eq!(rs.crc(), unsafe {
                    cpp_snapshot_crc(bytes.as_ptr(), bytes.len() as c_int)
                });
                compared += 1;
            }
        }
    }
    eprintln!("snapshot is_valid: {compared} comparisons ({valid} valid inputs), 0 differences");
}

/// A mutated copy of `from` for delta tests: data changes, deletions,
/// additions, the odd size change and duplicate keys.
fn mutate(rng: &mut Rng, from: &Snapshot, rb: &mut SnapshotBuilder, cb: &CppBuilder) -> Snapshot {
    rb.init(false);
    unsafe { cpp_snapshot_builder_init(cb.0, 0) };
    let mut add = |ty: i32, id: i32, data: &[i32]| {
        let r = rb.new_item(ty, id, data, &TestUuids);
        assert_eq!(
            r,
            unsafe {
                cpp_snapshot_builder_new_item(cb.0, ty, id, data.as_ptr(), data.len() as c_int * 4)
            } != 0
        );
    };
    let change = rng.below(4);
    for i in 0..from.num_items() {
        let item = from.get_item(i);
        if rng.below(10) == 0 {
            continue; // deleted
        }
        let mut data = item.data().to_vec();
        if change > 0 {
            for v in data.iter_mut() {
                if rng.below(4) == 0 {
                    *v = v.wrapping_add(rng.next_u64() as i32 >> rng.below(31));
                }
            }
        }
        if rng.below(40) == 0 {
            data.resize(rng.below(16) as usize, 7); // size change
        }
        add(item.internal_type(), item.id(), &data);
    }
    for _ in 0..rng.below(6) {
        let (ty, id) = (rng.below(24) as i32, rng.below(8) as i32);
        let n = 1 + rng.below(10) as usize;
        let data = random_data(rng, n);
        add(ty, id, &data);
    }
    let s = rb.finish();
    assert_eq!(Some(s.as_bytes().to_vec()), cpp_finish(cb, false));
    s
}

fn cpp_create(cd: &CppDelta, from: &Snapshot, to: &Snapshot) -> Vec<u8> {
    let mut out = vec![0u8; MAX_DELTA_SIZE];
    let n = unsafe {
        cpp_snapshot_delta_create(
            cd.0,
            from.as_bytes().as_ptr(),
            from.size() as c_int,
            to.as_bytes().as_ptr(),
            to.size() as c_int,
            out.as_mut_ptr(),
        )
    };
    out.truncate(n as usize);
    out
}

fn cpp_unpack(cd: &CppDelta, from: &Snapshot, delta: &[u8]) -> Result<Vec<u8>, i32> {
    let mut out = vec![0u8; MAX_SIZE];
    let n = unsafe {
        cpp_snapshot_delta_unpack(
            cd.0,
            from.as_bytes().as_ptr(),
            from.size() as c_int,
            delta.as_ptr(),
            delta.len() as c_int,
            out.as_mut_ptr(),
        )
    };
    if n < 0 {
        return Err(n);
    }
    out.truncate(n as usize);
    Ok(out)
}

fn words_to_bytes(w: &[i32]) -> Vec<u8> {
    w.iter().flat_map(|v| v.to_ne_bytes()).collect()
}

/// Unpacks with both and compares the result code and the snapshot bytes.
///
/// Where the C++ would hit `dbg_assert` (an item over 64 KiB, which aborts the
/// process) the Rust port panics with the same message; such inputs are counted
/// under code 1 and not sent to the C++.
fn unpack_both(
    rd: &mut SnapshotDelta,
    cd: &CppDelta,
    from: &Snapshot,
    delta: &[u8],
    codes: &mut std::collections::BTreeMap<i32, u64>,
) {
    let saved = rd.clone();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rd.unpack_delta_bytes(from, delta)
            .map(|s| s.as_bytes().to_vec())
            .map_err(UnpackDeltaError::code)
    }));
    let r = match r {
        Ok(r) => r,
        Err(e) => {
            let msg = e.downcast_ref::<String>().cloned().unwrap_or_default();
            assert!(
                msg.starts_with("Invalid snap item Size"),
                "unexpected panic: {msg}"
            );
            *rd = saved;
            *codes.entry(1).or_default() += 1;
            return;
        }
    };
    let c = cpp_unpack(cd, from, delta);
    assert_eq!(r, c, "unpack of {} byte delta", delta.len());
    if delta.len() % 4 == 0 {
        let ints: Vec<i32> = delta
            .chunks_exact(4)
            .map(|c| i32::from_ne_bytes(c.try_into().unwrap()))
            .collect();
        let mut rd2 = saved;
        let r2 = rd2
            .unpack_delta(from, &ints)
            .map(|s| s.as_bytes().to_vec())
            .map_err(UnpackDeltaError::code);
        assert_eq!(r2, c, "int unpack");
    }
    *codes
        .entry(c.as_ref().map_or_else(|&e| e, |_| 0))
        .or_default() += 1;
}

fn compare_stats(rd: &SnapshotDelta, cd: &CppDelta) -> u64 {
    for t in 0..=MAX_TYPE {
        assert_eq!(
            rd.get_data_rate(t as usize),
            unsafe { cpp_snapshot_delta_get_data_rate(cd.0, t) },
            "data rate {t}"
        );
        assert_eq!(
            rd.get_data_updates(t as usize),
            unsafe { cpp_snapshot_delta_get_data_updates(cd.0, t) },
            "data updates {t}"
        );
    }
    2 * (MAX_TYPE as u64 + 1)
}

#[test]
fn delta_matches_cpp() {
    let mut rng = Rng::new(0x5eed_0003);
    let mut rd = SnapshotDelta::new();
    let cd = CppDelta(unsafe { cpp_snapshot_delta_new() });
    let mut empty = [1; 3];
    unsafe { cpp_snapshot_delta_empty(cd.0, empty.as_mut_ptr()) };
    assert_eq!(rd.empty_delta(), &empty);

    let mut rb = SnapshotBuilder::new();
    let cb = CppBuilder(unsafe { cpp_snapshot_builder_new() });
    let (mut deltas, mut unpacks, mut stat_cmp, mut c) = (0u64, 0u64, 0u64, 0u64);
    let mut codes = std::collections::BTreeMap::new();
    let mut statics = [0usize; 64];
    for round in 0..400 {
        if round % 20 == 0 {
            // New random static sizes (multiples of 4, the C++ asserts on others
            // when it builds the item), some deliberately wrong.
            for t in 0..64 {
                let size = if rng.below(2) == 0 {
                    0
                } else {
                    [4, 8, 12, 16, 20, 40, 64][rng.below(7) as usize]
                };
                rd.set_staticsize(t, size);
                statics[t as usize] = size;
                unsafe { cpp_snapshot_delta_set_staticsize(cd.0, t, size as c_int) };
            }
        }
        let from = if rng.below(8) == 0 {
            Some(Snapshot::empty())
        } else {
            build_both(&mut rng, &mut rb, &cb, false, &mut c)
        };
        let Some(from) = from else { continue };
        let to = if rng.below(10) == 0 {
            build_both(&mut rng, &mut rb, &cb, false, &mut c).unwrap_or_default()
        } else {
            mutate(&mut rng, &from, &mut rb, &cb)
        };

        let rdelta = words_to_bytes(&rd.create_delta(&from, &to));
        let cdelta = cpp_create(&cd, &from, &to);
        assert_eq!(rdelta, cdelta, "create_delta round {round}");
        deltas += 1;
        let delta = if cdelta.is_empty() {
            words_to_bytes(&SnapshotDelta::EMPTY_DELTA)
        } else {
            cdelta
        };

        // the valid delta, against the right and against a wrong base
        unpack_both(&mut rd, &cd, &from, &delta, &mut codes);
        unpack_both(&mut rd, &cd, &to, &delta, &mut codes);
        unpacks += 2;

        // an item that is deleted and updated with another size (-207)
        if from.num_items() > 0 {
            let item = from.get_item(rng.below(from.num_items() as u64) as i32);
            let n = item.data().len() as i32 + 1 + rng.below(2) as i32;
            let mut crafted = vec![1, 1, 0, item.key(), item.internal_type(), item.id()];
            if (item.internal_type() as usize) >= 64 || statics[item.internal_type() as usize] == 0
            {
                crafted.push(n);
            }
            crafted.extend(random_data(&mut rng, n as usize));
            unpack_both(&mut rd, &cd, &from, &words_to_bytes(&crafted), &mut codes);
            unpacks += 1;
        }

        // corrupted deltas (kept small: the C++ asserts on items over 64 KiB)
        let delta = &delta[..delta.len().min(16000)];
        for _ in 0..12 {
            let mut d = delta.to_vec();
            match rng.below(6) {
                0 => d.truncate(rng.below(d.len() as u64 + 1) as usize),
                1 => {
                    let k = rng.below(4) as usize + 1;
                    for _ in 0..k {
                        let i = rng.below((d.len() / 4).max(1) as u64) as usize * 4;
                        if i + 4 <= d.len() {
                            let v = [
                                rng.below(70) as i32 - 3,
                                rng.next_u64() as i32,
                                -1,
                                0x7fff,
                                0x8000,
                                0xffff,
                                0x10000,
                            ][rng.below(7) as usize];
                            d[i..i + 4].copy_from_slice(&v.to_ne_bytes());
                        }
                    }
                }
                2 => {
                    // header counts
                    let i = rng.below(2) as usize * 4;
                    if i + 4 <= d.len() {
                        let v = rng.below(40) as i32 - 5;
                        d[i..i + 4].copy_from_slice(&v.to_ne_bytes());
                    }
                }
                3 => {
                    let n = rng.below(48) as usize;
                    d = words_to_bytes(
                        &(0..n).map(|_| rng.below(24) as i32 - 2).collect::<Vec<_>>(),
                    );
                }
                4 => {
                    let n = rng.below(300) as usize;
                    d = rng.bytes(n);
                }
                _ => {
                    // append garbage
                    let n = rng.below(20) as usize;
                    d.extend(rng.bytes(n));
                }
            }
            unpack_both(&mut rd, &cd, &from, &d, &mut codes);
            unpacks += 1;
        }
        if round % 50 == 49 {
            stat_cmp += compare_stats(&rd, &cd);
            // the copy constructor keeps the statistics
            let rclone = rd.clone();
            let cclone = CppDelta(unsafe { cpp_snapshot_delta_clone(cd.0) });
            stat_cmp += compare_stats(&rclone, &cclone);
        }
    }
    stat_cmp += compare_stats(&rd, &cd);
    eprintln!(
        "snapshot delta: {deltas} create_delta, {unpacks} unpack_delta, {stat_cmp} statistics comparisons, 0 differences; result codes {codes:?}"
    );
    for code in [
        0, -101, -102, -103, -201, -202, -203, -204, -205, -206, -207,
    ] {
        assert!(
            codes.contains_key(&code),
            "code {code} never hit: {codes:?}"
        );
    }
}

/// -301 / -302: unpacking into a snapshot that overflows.
#[test]
fn delta_capacity_errors_match_cpp() {
    let mut rng = Rng::new(0x5eed_0004);
    let mut rd = SnapshotDelta::new();
    let cd = CppDelta(unsafe { cpp_snapshot_delta_new() });
    let mut codes = std::collections::BTreeMap::new();
    let mut n = 0;
    for case in 0..40 {
        let mut rb = SnapshotBuilder::new();
        let cb = CppBuilder(unsafe { cpp_snapshot_builder_new() });
        rb.init(false);
        unsafe { cpp_snapshot_builder_init(cb.0, 0) };
        // a nearly full base: many items or much data
        let (count, ints) = if case % 2 == 0 {
            (1000 + rng.below(24) as i32, 0)
        } else {
            (15, 1000 + rng.below(80) as usize)
        };
        for i in 0..count {
            let data = random_data(&mut rng, ints);
            assert!(rb.new_item(1, i, &data, &TestUuids));
            assert_eq!(
                unsafe {
                    cpp_snapshot_builder_new_item(
                        cb.0,
                        1,
                        i,
                        data.as_ptr(),
                        data.len() as c_int * 4,
                    )
                },
                1
            );
        }
        let from = rb.finish();
        assert_eq!(Some(from.as_bytes().to_vec()), cpp_finish(&cb, false));
        // updates that add new items
        let mut delta = vec![0, 0, 0];
        let num = 1 + rng.below(40) as i32;
        for k in 0..num {
            delta.extend([2, k, ints as i32 / 2 + 1]);
            delta.extend(random_data(&mut rng, ints / 2 + 1));
        }
        delta[1] = num;
        let bytes = words_to_bytes(&delta);
        unpack_both(&mut rd, &cd, &from, &bytes, &mut codes);
        n += 1;
    }
    eprintln!("snapshot delta capacity: {n} unpacks, 0 differences; codes {codes:?}");
    assert!(codes.contains_key(&-302), "{codes:?}");
}

#[test]
fn storage_matches_cpp() {
    let mut rng = Rng::new(0x5eed_0005);
    let mut compared = 0;
    for _ in 0..50 {
        let mut rs = SnapshotStorage::new();
        let cs = CppStorage(unsafe { cpp_snapshot_storage_new() });
        let mut tick = rng.below(100) as i32 - 50;
        for _ in 0..300 {
            match rng.below(10) {
                0..=4 => {
                    tick += 1 + rng.below(3) as i32;
                    let tagtime = rng.next_u64() as i64;
                    let len = rng.below(120) as usize;
                    let data = rng.bytes(len);
                    let alt_len = if rng.below(3) == 0 {
                        0
                    } else {
                        rng.below(120) as usize
                    };
                    let alt = rng.bytes(alt_len);
                    rs.add(
                        tick,
                        tagtime,
                        Snapshot::from_bytes(&data),
                        Some(Snapshot::from_bytes(&alt)),
                    );
                    unsafe {
                        cpp_snapshot_storage_add(
                            cs.0,
                            tick,
                            tagtime,
                            len as c_int,
                            data.as_ptr(),
                            alt_len as c_int,
                            alt.as_ptr(),
                        )
                    };
                }
                5 => {
                    let t = tick - rng.below(12) as i32 + 2;
                    rs.purge_until(t);
                    unsafe { cpp_snapshot_storage_purge_until(cs.0, t) };
                }
                6 if rng.below(8) == 0 => {
                    rs.purge_all();
                    unsafe { cpp_snapshot_storage_purge_all(cs.0) };
                }
                _ => {
                    let t = tick - rng.below(15) as i32 + 1;
                    let (mut tagtime, mut alt_size) = (0, 0);
                    let (mut out, mut alt_out) = (vec![0u8; 200], vec![0u8; 200]);
                    let n = unsafe {
                        cpp_snapshot_storage_get(
                            cs.0,
                            t,
                            &mut tagtime,
                            out.as_mut_ptr(),
                            alt_out.as_mut_ptr(),
                            &mut alt_size,
                        )
                    };
                    match rs.get(t) {
                        Some(h) => {
                            assert_eq!(n as usize, h.snap_size());
                            assert_eq!(tagtime, h.tagtime);
                            assert_eq!(h.snap.as_bytes(), &out[..n as usize]);
                            match &h.alt_snap {
                                Some(a) => assert_eq!(a.as_bytes(), &alt_out[..alt_size as usize]),
                                None => assert_eq!(alt_size, -1),
                            }
                        }
                        None => assert_eq!(n, -1),
                    }
                }
            }
            let mut dump = vec![0; 3 * 400];
            let n = unsafe { cpp_snapshot_storage_dump(cs.0, dump.as_mut_ptr(), 400) };
            assert!(n >= 0);
            let rdump: Vec<i32> = rs
                .iter()
                .flat_map(|h| [h.tick, h.snap_size() as i32, h.alt_snap_size() as i32])
                .collect();
            assert_eq!(rdump, dump[..3 * n as usize]);
            assert_eq!(rs.first().map(|h| h.tick), rdump.first().copied());
            if let Some(first) = rs.first() {
                assert_eq!(
                    rs.next_after(first.tick).map(|h| h.tick),
                    rdump.get(3).copied()
                );
            }
            compared += 1;
        }
    }
    eprintln!("snapshot storage: {compared} scripted steps compared, 0 differences");
}

/// More than `HASHLIST_BUCKET_SIZE` (64) keys in one hash bucket: the C++
/// silently leaves the extra keys out of the hash, so they diff as deleted and
/// re-added.
#[test]
fn delta_hash_bucket_overflow_matches_cpp() {
    fn calc_hash_id(key: i32) -> u32 {
        let mut hash: u32 = 5381;
        for shift in 0..4 {
            hash = (hash << 5)
                .wrapping_add(hash)
                .wrapping_add(((key >> (shift * 8)) & 0xff) as u32);
        }
        hash % 256
    }
    let mut rng = Rng::new(0x5eed_0006);
    let rd = SnapshotDelta::new();
    let cd = CppDelta(unsafe { cpp_snapshot_delta_new() });
    let mut rdu = SnapshotDelta::new();
    let mut codes = std::collections::BTreeMap::new();
    let mut compared = 0;
    for bucket in [0u32, 17, 200] {
        let keys: Vec<i32> = (0..(4 << 16))
            .filter(|&k| calc_hash_id(k) == bucket)
            .take(100 + rng.below(30) as usize)
            .collect();
        let mut rb = SnapshotBuilder::new();
        let cb = CppBuilder(unsafe { cpp_snapshot_builder_new() });
        let mut snaps = Vec::new();
        for _ in 0..2 {
            rb.init(false);
            unsafe { cpp_snapshot_builder_init(cb.0, 0) };
            for &k in &keys {
                if rng.below(8) == 0 {
                    continue;
                }
                let data = random_data(&mut rng, 2);
                assert!(rb.new_item(k >> 16, k & 0xffff, &data, &TestUuids));
                assert_eq!(
                    unsafe {
                        cpp_snapshot_builder_new_item(cb.0, k >> 16, k & 0xffff, data.as_ptr(), 8)
                    },
                    1
                );
            }
            let s = rb.finish();
            assert_eq!(Some(s.as_bytes().to_vec()), cpp_finish(&cb, false));
            snaps.push(s);
        }
        for (from, to) in [
            (&snaps[0], &snaps[1]),
            (&snaps[1], &snaps[0]),
            (&snaps[0], &snaps[0]),
        ] {
            let rdelta = words_to_bytes(&rd.create_delta(from, to));
            let cdelta = cpp_create(&cd, from, to);
            assert_eq!(rdelta, cdelta);
            if std::ptr::eq(from, to) {
                // identical snapshots still give a delta: the overflowed keys
                assert!(!cdelta.is_empty());
            }
            let delta = if cdelta.is_empty() {
                words_to_bytes(&SnapshotDelta::EMPTY_DELTA)
            } else {
                cdelta
            };
            unpack_both(&mut rdu, &cd, from, &delta, &mut codes);
            compared += 2;
        }
    }
    eprintln!(
        "snapshot delta bucket overflow: {compared} comparisons, 0 differences; codes {codes:?}"
    );
}
