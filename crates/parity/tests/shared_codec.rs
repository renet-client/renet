//! Differential tests for huffman, varint and packer against the C++ originals.

use renet_parity::*;
use renet_shared::{compression, huffman::Huffman, packer};
use std::ffi::CString;

#[test]
fn huffman_matches_cpp() {
    let h = Huffman::new();
    let mut rng = Rng::new(1);
    let mut compared = 0;
    for case in 0..3000 {
        let len = rng.below(1400) as usize;
        // Mix random bytes with packet-like low values so both code paths run.
        let data: Vec<u8> = if case % 2 == 0 {
            rng.bytes(len)
        } else {
            (0..len).map(|_| (rng.below(8)) as u8).collect()
        };
        for out_size in [1usize, 16, 64, 2048] {
            let mut a = vec![0u8; out_size];
            let mut b = vec![0u8; out_size];
            let ra = h.compress(&data, &mut a).map(|n| n as i32).unwrap_or(-1);
            let rb = unsafe {
                cpp_huffman_compress(
                    data.as_ptr().cast(),
                    data.len() as i32,
                    b.as_mut_ptr().cast(),
                    out_size as i32,
                )
            };
            assert_eq!(ra, rb, "compress size, case {case} out {out_size}");
            if ra > 0 {
                assert_eq!(
                    a[..ra as usize],
                    b[..rb as usize],
                    "compress bytes, case {case}"
                );
            }
            compared += 1;
        }
        // Decompress both valid and random garbage input.
        let glen = rng.below(300) as usize;
        let garbage = rng.bytes(glen);
        let mut comp = vec![0u8; 4096];
        let n = h.compress(&data, &mut comp).unwrap();
        for input in [&comp[..n], &garbage[..]] {
            for out_size in [1usize, 100, 2048] {
                let mut a = vec![0u8; out_size];
                let mut b = vec![0u8; out_size];
                let ra = h.decompress(input, &mut a).map(|n| n as i32).unwrap_or(-1);
                let rb = unsafe {
                    cpp_huffman_decompress(
                        input.as_ptr().cast(),
                        input.len() as i32,
                        b.as_mut_ptr().cast(),
                        out_size as i32,
                    )
                };
                assert_eq!(ra, rb, "decompress size, case {case}");
                if ra > 0 {
                    assert_eq!(a[..ra as usize], b[..rb as usize]);
                }
                compared += 1;
            }
        }
    }
    eprintln!("huffman: {compared} comparisons, 0 differences");
}

#[test]
fn varint_matches_cpp() {
    let mut rng = Rng::new(2);
    let mut compared = 0;
    for _ in 0..20000 {
        let v = match rng.below(4) {
            0 => rng.next_u64() as i32,
            1 => {
                let x = rng.next_u64() as i32;
                x >> rng.below(31)
            }
            2 => [0, -1, 63, 64, -64, -65, i32::MAX, i32::MIN][rng.below(8) as usize],
            _ => rng.below(200) as i32 - 100,
        };
        for size in 0..=5 {
            let mut a = [0u8; 5];
            let mut b = [0u8; 5];
            let ra = compression::pack(&mut a[..size], v)
                .map(|n| n as i32)
                .unwrap_or(-1);
            let rb = unsafe { cpp_varint_pack(b.as_mut_ptr(), v, size as i32) };
            assert_eq!(ra, rb, "pack {v} size {size}");
            if ra > 0 {
                assert_eq!(a[..ra as usize], b[..ra as usize]);
            }
            compared += 1;
        }
        let rlen = rng.below(6) as usize;
        let raw = rng.bytes(rlen);
        let ra = compression::unpack(&raw);
        let mut out = 0;
        let rb = unsafe { cpp_varint_unpack(raw.as_ptr(), raw.len() as i32, &mut out) };
        match ra {
            Some((val, n)) => assert_eq!((val, n as i32), (out, rb), "unpack {raw:?}"),
            None => assert_eq!(rb, -1, "unpack {raw:?}"),
        }
        compared += 1;
    }
    eprintln!("varint: {compared} comparisons, 0 differences");
}

#[test]
fn packer_matches_cpp() {
    let mut rng = Rng::new(3);
    let samples: &[&[u8]] = &[
        b"hello",
        "приветствую".as_bytes(),
        b"\xff\xfe bad",
        b"tab\there\x01",
        "日本語テキスト".as_bytes(),
        b"",
    ];
    let mut compared = 0;
    for _ in 0..5000 {
        let n = rng.below(10) as usize;
        let ints: Vec<i32> = (0..n)
            .map(|_| {
                let v = rng.next_u64() as i32;
                v >> rng.below(31)
            })
            .collect();
        let mut s = samples[rng.below(samples.len() as u64) as usize].to_vec();
        if rng.below(4) == 0 {
            let slen = rng.below(40) as usize;
            s = rng
                .bytes(slen)
                .into_iter()
                .map(|b| if b == 0 { 1 } else { b })
                .collect();
        }
        let limit = [0, 1, 2, 3, 5, 16, 2000][rng.below(7) as usize];
        let trunc = rng.below(2) == 1;
        let mut p = packer::Packer::new();
        for &i in &ints {
            p.add_int(i);
        }
        p.add_string_ex(&s, limit, trunc);
        let cs = CString::new(s.clone()).unwrap();
        let mut out = vec![0u8; 4096];
        let rb = unsafe {
            cpp_pack_mixed(
                ints.as_ptr(),
                n as i32,
                cs.as_ptr(),
                limit,
                trunc as i32,
                out.as_mut_ptr(),
            )
        };
        if p.error() {
            assert_eq!(rb, -1);
        } else {
            assert_eq!(p.data(), &out[..rb as usize]);
        }
        compared += 1;

        // Unpack: valid packet plus random corruption.
        let mut data = p.data().to_vec();
        if rng.below(3) == 0 && !data.is_empty() {
            let k = rng.below(data.len() as u64) as usize;
            data[k] = rng.next_u64() as u8;
        }
        for sanitize in [0, 1, 2, 4, 5] {
            let mut u = packer::Unpacker::new(&data);
            let ri = u.get_int();
            let rs = u.get_string_ex(sanitize);
            let mut ci = 0;
            let mut cbuf = vec![0 as std::os::raw::c_char; 4096];
            let cerr = unsafe {
                cpp_unpack_int_string(
                    data.as_ptr(),
                    data.len() as i32,
                    sanitize,
                    &mut ci,
                    cbuf.as_mut_ptr(),
                    4096,
                )
            };
            let cstr = unsafe { std::ffi::CStr::from_ptr(cbuf.as_ptr()) }
                .to_bytes()
                .to_vec();
            assert_eq!(
                (ri, rs.as_bytes().to_vec(), u.error()),
                (ci, cstr, cerr != 0),
                "unpack {data:?} sanitize {sanitize}"
            );
            compared += 1;
        }
    }
    eprintln!("packer: {compared} comparisons, 0 differences");
}
