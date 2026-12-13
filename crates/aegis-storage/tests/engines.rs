//! `Kv` conformance: the same randomized operation sequence on MemKv (the model) and on each
//! enabled engine must give identical `get`/`range`/`count` results, also after reopening.
#![allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    missing_docs
)]
#![cfg(any(feature = "rocksdb", feature = "mdbx"))]

use std::path::PathBuf;

use aegis_storage::{Cf, Kv, MemKv, WriteBatch};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

fn tmp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("aegis-kv-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    p
}

fn key(rng: &mut Rng) -> Vec<u8> {
    // Small key space with shared prefixes, so overwrites, deletes and ranges interact.
    let n = rng.next() % 300;
    let mut k = n.to_be_bytes().to_vec();
    k.truncate(1 + (rng.next() % 8) as usize);
    k
}

fn check_same(model: &MemKv, kv: &impl Kv, rng: &mut Rng) {
    for cf in Cf::ALL {
        assert_eq!(
            model.count(cf).unwrap(),
            kv.count(cf).unwrap(),
            "{cf:?} count"
        );
        let (a, b) = (key(rng), key(rng));
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let limit = (rng.next() % 50) as usize;
        assert_eq!(
            model.range(cf, &lo, &hi, limit).unwrap(),
            kv.range(cf, &lo, &hi, limit).unwrap(),
            "{cf:?} range"
        );
        assert_eq!(
            model.range(cf, &[], &[0xff; 9], usize::MAX).unwrap(),
            kv.range(cf, &[], &[0xff; 9], usize::MAX).unwrap()
        );
        for _ in 0..20 {
            let k = key(rng);
            assert_eq!(model.get(cf, &k).unwrap(), kv.get(cf, &k).unwrap());
        }
    }
}

fn conformance<K: Kv>(open: impl Fn() -> K) {
    let model = MemKv::new();
    let mut rng = Rng(42);
    let mut kv = open();
    for round in 0u8..=255 {
        let mut wb = WriteBatch::default();
        for _ in 0..1 + rng.next() % 40 {
            let cf = Cf::ALL[(rng.next() % 4) as usize];
            if rng.next().is_multiple_of(3) {
                wb.delete(cf, key(&mut rng));
            } else {
                let len = (rng.next() % 64) as usize;
                wb.put(
                    cf,
                    key(&mut rng),
                    (0..len).map(|i| i as u8 ^ round).collect::<Vec<u8>>(),
                );
            }
        }
        model.write(wb.clone()).unwrap();
        kv.write(wb).unwrap();
        if round % 25 == 0 {
            check_same(&model, &kv, &mut rng);
        }
        if round % 100 == 99 {
            drop(kv);
            kv = open(); // durability across reopen
            check_same(&model, &kv, &mut rng);
        }
    }
}

#[cfg(feature = "rocksdb")]
#[test]
fn rocksdb_conforms() {
    let dir = tmp("rocks");
    conformance(|| aegis_storage::RocksKv::open(&dir).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(feature = "mdbx")]
#[test]
fn mdbx_conforms() {
    let dir = tmp("mdbx");
    conformance(|| aegis_storage::MdbxKv::open(&dir).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
}
