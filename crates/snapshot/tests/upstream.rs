//! The cases of upstream `src/test/snapshot_test.cpp`, plus a delta round trip.

use renet_snapshot::*;

struct NoUuids;
impl UuidResolver for NoUuids {
    fn get_uuid(&self, _id: i32) -> Uuid {
        [0; 16]
    }
    fn lookup_uuid(&self, _uuid: &Uuid) -> i32 {
        UUID_UNKNOWN
    }
}

/// `NETOBJTYPE_FLAG` in the generated protocol.
const NETOBJTYPE_FLAG: i32 = 5;

fn flag_crc(x: i32, y: i32, team: i32) -> u32 {
    let mut b = SnapshotBuilder::new();
    b.init(false);
    assert!(b.new_item(NETOBJTYPE_FLAG, 0, &[x, y, team], &NoUuids));
    b.finish().crc()
}

#[test]
fn crc() {
    assert_eq!(flag_crc(4, 0, 0), 4); // CrcOneInt
    assert_eq!(flag_crc(1, 1, 0), 2); // CrcTwoInts
    assert_eq!(flag_crc(99999999, 1, 1), 100000001); // CrcBiggerInts
    assert_eq!(flag_crc(0xFFFFFFFFu32 as i32, 1, 1), 1); // CrcOverflow
}

#[test]
fn storage_get() {
    let mut storage = SnapshotStorage::new();
    let data = [0u8; 8];
    for (i, tick) in [10, 20, 30, 40].into_iter().enumerate() {
        storage.add(
            tick,
            tick as i64 * 100,
            Snapshot::from_bytes(&data[..i + 1]),
            None,
        );
    }
    for (tick, size) in [(40, 4), (10, 1), (30, 3)] {
        let h = storage.get(tick).unwrap();
        assert_eq!((h.snap_size(), h.tagtime), (size, tick as i64 * 100));
    }
    for tick in [50, 5, 25] {
        assert!(storage.get(tick).is_none());
    }
}

#[test]
fn delta_round_trip() {
    let mut b = SnapshotBuilder::new();
    b.init(false);
    assert!(b.new_item(1, 0, &[1, 2, 3], &NoUuids));
    assert!(b.new_item(2, 7, &[4], &NoUuids));
    let from = b.finish();
    b.init(false);
    assert!(b.new_item(1, 0, &[1, 5, 3], &NoUuids));
    assert!(b.new_item(3, 1, &[], &NoUuids));
    let to = b.finish();

    let mut d = SnapshotDelta::new();
    d.set_staticsize(1, 12);
    let delta = d.create_delta(&from, &to);
    assert_eq!(delta, [1, 2, 0, (2 << 16) | 7, 1, 0, 0, 3, 0, 3, 1, 0]);
    assert_eq!(d.unpack_delta(&from, &delta).unwrap(), to);
    assert!(d.create_delta(&to, &to).is_empty());
    assert_eq!(d.unpack_delta(&to, d.empty_delta()).unwrap(), to);
    assert_eq!(d.unpack_delta(&from, &delta[..5]).unwrap_err().code(), -102);
}
