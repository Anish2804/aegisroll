//! Storage unit tests.

use std::cell::RefCell;
use std::rc::Rc;

use aegis_crypto::{B256, keccak256};
use aegis_state::{EMPTY, NodeSource, apply};

use crate::fs::{CrashClock, SimFs, StdFs, WalFs};
use crate::kv::{Cf, Kv, MemKv, WriteBatch};
use crate::nodes::{KvNodes, prune, root_at, stage_version};
use crate::snapshot;
use crate::wal::{Wal, WalError};

fn sim() -> SimFs {
    SimFs::new(Rc::new(RefCell::new(CrashClock::default())))
}

fn payload(h: u64) -> Vec<u8> {
    (0..(h % 50) + 1)
        .map(|i| (h as u8).wrapping_mul(31).wrapping_add(i as u8))
        .collect()
}

#[test]
fn wal_roundtrip_and_segments() {
    let fs = sim();
    let (mut wal, rec) = Wal::open(fs.clone(), 200).unwrap();
    assert!(rec.records.is_empty());
    for h in 5..60 {
        wal.append(h, &payload(h)).unwrap();
    }
    assert!(wal.segment_count() > 3);
    assert!(matches!(wal.append(99, b"x"), Err(WalError::Corrupt(_))));
    let (wal2, rec) = Wal::open(fs.clone(), 200).unwrap();
    assert_eq!(rec.torn_bytes, 0);
    assert_eq!(
        rec.records,
        (5..60).map(|h| (h, payload(h))).collect::<Vec<_>>()
    );
    assert_eq!(wal2.next_height(), Some(60));
    // Checkpoint drops whole segments only.
    let mut wal2 = wal2;
    let before = wal2.segment_count();
    wal2.checkpoint(40).unwrap();
    assert!(wal2.segment_count() < before);
    let (_, rec) = Wal::open(fs, 200).unwrap();
    assert!(
        rec.records.first().unwrap().0 <= 41,
        "records after the checkpoint must survive"
    );
    assert_eq!(rec.records.last().unwrap().0, 59);
}

/// Power loss at every byte of the last append: the log reopens with exactly the records that
/// were fully synced, and appending continues at the right height.
#[test]
fn wal_torn_tail_every_offset() {
    let base = sim();
    let (mut wal, _) = Wal::open(base.clone(), 1 << 20).unwrap();
    for h in 0..10 {
        wal.append(h, &payload(h)).unwrap();
    }
    let full = base.read(&base.list().unwrap()[0]).unwrap();
    let synced_len = full.len();
    let last = {
        let fs = sim();
        let (mut w, _) = Wal::open(fs.clone(), 1 << 20).unwrap();
        for h in 0..11 {
            w.append(h, &payload(h)).unwrap();
        }
        fs.read(&fs.list().unwrap()[0]).unwrap()
    };
    for cut in synced_len..last.len() {
        let fs = sim();
        fs.create("wal-00000000000000000000.log").unwrap();
        fs.append("wal-00000000000000000000.log", &last[..cut])
            .unwrap();
        fs.sync("wal-00000000000000000000.log").unwrap();
        let (mut w, rec) = Wal::open(fs.clone(), 1 << 20).unwrap();
        assert_eq!(rec.records.len(), 10, "cut at {cut}");
        assert_eq!(rec.torn_bytes as usize, cut - synced_len);
        w.append(10, &payload(10)).unwrap();
        assert_eq!(Wal::open(fs, 1 << 20).unwrap().1.records.len(), 11);
    }
}

#[test]
fn wal_detects_corruption_in_earlier_segments() {
    let fs = sim();
    let (mut wal, _) = Wal::open(fs.clone(), 100).unwrap();
    for h in 0..30 {
        wal.append(h, &payload(h)).unwrap();
    }
    let first = fs.list().unwrap()[0].clone();
    let mut b = fs.read(&first).unwrap();
    let i = b.len() - 3;
    b[i] ^= 0xff;
    fs.truncate(&first, 0).unwrap();
    fs.append(&first, &b).unwrap();
    assert!(matches!(Wal::open(fs, 100), Err(WalError::Corrupt(_))));
}

#[test]
fn wal_on_real_files() {
    let dir = std::env::temp_dir().join(format!("aegis-wal-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let fs = StdFs::new(&dir).unwrap();
    let (mut wal, _) = Wal::open(fs.clone(), 300).unwrap();
    for h in 1..40 {
        wal.append(h, &payload(h)).unwrap();
    }
    // Tear the last record on disk.
    let names = fs.list().unwrap();
    let last = names.last().unwrap();
    let len = fs.read(last).unwrap().len() as u64;
    fs.truncate(last, len - 3).unwrap();
    let (_, rec) = Wal::open(fs.clone(), 300).unwrap();
    assert_eq!(rec.records.last().unwrap().0, 38);
    assert!(rec.torn_bytes > 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn key(i: u64) -> B256 {
    keccak256(&i.to_be_bytes())
}

/// Commits versions through the KV store and returns roots per version.
fn commit(kv: &MemKv, root: B256, version: u64, ups: &[(B256, Option<Vec<u8>>)]) -> B256 {
    let mut ups = ups.to_vec();
    ups.sort_by_key(|u| u.0);
    let b = apply(&KvNodes { kv: kv.clone() }, root, &ups).unwrap();
    let mut wb = WriteBatch::default();
    stage_version(&mut wb, version, &b);
    kv.write(wb).unwrap();
    b.root
}

fn reachable(kv: &MemKv, root: B256, out: &mut Vec<B256>) {
    if root == EMPTY {
        return;
    }
    out.push(root);
    let src = KvNodes { kv: kv.clone() };
    if let aegis_state::Node::Internal { left, right } = src.get(&root).unwrap().expect("dangling")
    {
        reachable(kv, left, out);
        reachable(kv, right, out);
    }
}

/// The content-addressing hazard: a node goes stale, then the same content is re-created.
/// Pruning the old version must not delete it.
#[test]
fn prune_keeps_reborn_nodes() {
    let kv = MemKv::new();
    let a = (key(1), Some(vec![1]));
    let b = (key(2), Some(vec![2]));
    let r1 = commit(&kv, EMPTY, 1, &[a.clone(), b.clone()]);
    let r2 = commit(&kv, r1, 2, &[(key(1), Some(vec![9]))]); // root/leaf of v1 stale at v2
    let r3 = commit(&kv, r2, 3, &[(key(1), Some(vec![1]))]); // ...and re-created at v3
    assert_eq!(r3, r1);
    prune(&kv, 3, usize::MAX).unwrap();
    let mut live = Vec::new();
    reachable(&kv, r3, &mut live);
    assert_eq!(kv.count(Cf::Nodes).unwrap() as usize, live.len());
    assert_eq!(root_at(&kv, 2).unwrap(), None);
    assert_eq!(root_at(&kv, 3).unwrap(), Some(r3));
}

#[test]
fn snapshot_roundtrip_and_tamper() {
    let kv = MemKv::new();
    let mut root = EMPTY;
    for v in 1..=5u64 {
        let ups: Vec<_> = (0..40)
            .map(|i| (key(v * 100 + i), Some(vec![v as u8, i as u8])))
            .collect();
        root = commit(&kv, root, v, &ups);
    }
    let snap = snapshot::export(&kv, 5, root).unwrap();
    let fresh = MemKv::new();
    assert_eq!(snapshot::import(&fresh, &snap).unwrap(), (5, root));
    let mut live = Vec::new();
    reachable(&fresh, root, &mut live);
    assert_eq!(fresh.count(Cf::Nodes).unwrap() as usize, live.len());
    for i in [9usize, 20, 60, snap.len() / 2, snap.len() - 6] {
        let mut bad = snap.clone();
        bad[i] ^= 1;
        assert!(
            snapshot::import(&MemKv::new(), &bad).is_err(),
            "tamper at {i}"
        );
    }
    assert!(snapshot::import(&MemKv::new(), &snap[..snap.len() - 1]).is_err());
}
