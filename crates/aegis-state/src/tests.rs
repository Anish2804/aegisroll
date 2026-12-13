//! State-tree tests: differential against the naive reference, store hygiene, multiproof
//! soundness, guest-path equivalence (apply over a proof's partial store).

extern crate alloc;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use std::println;

use aegis_crypto::{B256, keccak256};
use proptest::prelude::*;

use crate::hash::{EMPTY, leaf_hash};
use crate::node::{MemStore, Node, NodeSource, TreeError};
use crate::proof::{MultiProof, ProofItem, prove, verify};
use crate::reference;
use crate::tree::{Update, apply, get};

/// SplitMix64: tiny deterministic PRNG so failures reproduce from the printed seed.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn bytes32(&mut self) -> B256 {
        let mut out = [0u8; 32];
        for c in out.chunks_mut(8) {
            c.copy_from_slice(&self.next().to_le_bytes());
        }
        out
    }
}

type Ref = BTreeMap<B256, Vec<u8>>;

/// A fixed key universe, so the live set (and the reference's per-batch recomputation) stays
/// bounded however many operations run. 70% of keys are uniform (like real Keccak-derived keys).
/// 30% copy an earlier key with one bit flipped, mostly at depth < 24 (shared prefixes) and
/// occasionally anywhere in 0..256 (deep internal chains, the worst case for path compression).
fn universe(rng: &mut Rng, size: usize) -> Vec<B256> {
    let mut keys: Vec<B256> = Vec::with_capacity(size);
    while keys.len() < size {
        let k = if keys.is_empty() || rng.below(10) < 7 {
            rng.bytes32()
        } else {
            let mut k = keys[rng.below(keys.len() as u64) as usize];
            let d = if rng.below(20) == 0 {
                rng.below(256)
            } else {
                rng.below(24)
            } as usize;
            k[d / 8] ^= 0x80 >> (d % 8);
            k
        };
        keys.push(k);
    }
    keys
}

/// A batch of up to `max` distinct updates over `keys`; 30% deletions.
fn random_batch(rng: &mut Rng, keys: &[B256], max: u64) -> Vec<Update> {
    let mut m: BTreeMap<B256, Option<Vec<u8>>> = BTreeMap::new();
    for _ in 0..=rng.below(max) {
        let k = keys[rng.below(keys.len() as u64) as usize];
        let v = if rng.below(10) < 3 {
            None
        } else {
            let len = 1 + rng.below(64) as usize;
            Some((0..len).map(|_| rng.next() as u8).collect())
        };
        m.insert(k, v);
    }
    m.into_iter().collect()
}

fn apply_ref(r: &mut Ref, ups: &[Update]) {
    for (k, v) in ups {
        match v {
            Some(v) => r.insert(*k, v.clone()),
            None => r.remove(k),
        };
    }
}

/// Number of nodes reachable from `root`; fails on a dangling reference.
fn reachable(store: &MemStore, root: B256) -> usize {
    if root == EMPTY {
        return 0;
    }
    match store.get(&root).unwrap().expect("dangling node reference") {
        Node::Leaf { .. } => 1,
        Node::Internal { left, right } => 1 + reachable(store, left) + reachable(store, right),
    }
}

#[test]
fn empty_and_single_leaf_roots() {
    let store = MemStore::new();
    let b = apply(&store, EMPTY, &[]).unwrap();
    assert_eq!(b.root, EMPTY);
    let k = keccak256(b"k");
    let b = apply(&store, EMPTY, &[(k, Some(vec![1]))]).unwrap();
    assert_eq!(b.root, leaf_hash(&k, &[1]));
    let mut s = MemStore::new();
    s.commit(&b);
    let d = apply(&s, b.root, &[(k, None)]).unwrap();
    assert_eq!(d.root, EMPTY);
}

#[test]
fn rejects_unsorted_and_bad_values() {
    let s = MemStore::new();
    let (a, b) = ([1u8; 32], [2u8; 32]);
    assert_eq!(
        apply(&s, EMPTY, &[(b, None), (a, None)]),
        Err(TreeError::UnsortedUpdates)
    );
    assert_eq!(
        apply(&s, EMPTY, &[(a, None), (a, None)]),
        Err(TreeError::UnsortedUpdates)
    );
    assert_eq!(
        apply(&s, EMPTY, &[(a, Some(vec![]))]),
        Err(TreeError::InvalidValue)
    );
    assert_eq!(
        apply(&s, EMPTY, &[(a, Some(vec![0; 257]))]),
        Err(TreeError::InvalidValue)
    );
}

/// The differential gate (docs/PLAN.md Phase 1): `AEGIS_DIFF_OPS` operations (default 20,000;
/// CI runs 1,000,000 in release) over `AEGIS_DIFF_KEYS` keys (default 4,096), in batches of up
/// to `AEGIS_DIFF_BATCH` (default 64). The root is compared with the reference after **every**
/// batch.
#[test]
fn differential_against_reference() {
    let ops: u64 = std::env::var("AEGIS_DIFF_OPS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20_000);
    let seed: u64 = std::env::var("AEGIS_DIFF_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0xae915);
    let env = |name: &str, default: u64| {
        std::env::var(name)
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(default)
    };
    let (key_count, batch_max) = (
        env("AEGIS_DIFF_KEYS", 4_096) as usize,
        env("AEGIS_DIFF_BATCH", 64),
    );
    let mut rng = Rng(seed);
    let keys_u = universe(&mut rng, key_count);
    let (mut store, mut root, mut r) = (MemStore::new(), EMPTY, Ref::new());
    let (mut done, mut batches, mut mismatches, mut proof_checks) = (0u64, 0u64, 0u64, 0u64);
    while done < ops {
        let ups = random_batch(&mut rng, &keys_u, batch_max);
        done += ups.len() as u64;
        batches += 1;

        // Guest path: prove the touched keys, verify, apply over the partial store.
        let keys: Vec<B256> = ups.iter().map(|(k, _)| *k).collect();
        let partial_root = if batches % 4 == 0 {
            let proof = prove(&store, root, &keys).unwrap();
            let v = verify(&root, &keys, &proof).unwrap();
            for (k, val) in keys.iter().zip(&v.values) {
                assert_eq!(
                    val.as_ref(),
                    r.get(k),
                    "seed {seed} batch {batches}: proven value"
                );
            }
            proof_checks += 1;
            Some(apply(&v.store, root, &ups).unwrap().root)
        } else {
            None
        };

        let b = apply(&store, root, &ups).unwrap();
        store.commit(&b);
        root = b.root;
        apply_ref(&mut r, &ups);
        if root != reference::root(&r) {
            mismatches += 1;
        }
        if let Some(p) = partial_root {
            assert_eq!(
                p, root,
                "seed {seed} batch {batches}: partial-store root differs"
            );
        }
        if batches % 64 == 0 {
            assert_eq!(
                reachable(&store, root),
                store.len(),
                "seed {seed} batch {batches}: store leak"
            );
            for _ in 0..16 {
                let k = keys_u[rng.below(keys_u.len() as u64) as usize];
                assert_eq!(get(&store, root, &k).unwrap().as_ref(), r.get(&k));
            }
        }
    }
    println!(
        "differential: seed={seed} ops={done} batches={batches} proof_checks={proof_checks} final_keys={} mismatches={mismatches}",
        r.len()
    );
    assert_eq!(mismatches, 0, "seed {seed}");
}

fn tree_with(n: u64, seed: u64) -> (MemStore, B256, Ref) {
    let mut rng = Rng(seed);
    let keys = universe(&mut rng, (n as usize).saturating_mul(2));
    let (mut store, mut root, mut r) = (MemStore::new(), EMPTY, Ref::new());
    while (r.len() as u64) < n {
        let ups: Vec<Update> = random_batch(&mut rng, &keys, 32)
            .into_iter()
            .map(|(k, v)| (k, v.or(Some(vec![7]))))
            .collect();
        let b = apply(&store, root, &ups).unwrap();
        store.commit(&b);
        root = b.root;
        apply_ref(&mut r, &ups);
    }
    (store, root, r)
}

#[test]
fn every_single_item_tamper_is_rejected() {
    let (store, root, r) = tree_with(300, 1);
    let mut keys: Vec<B256> = r.keys().step_by(37).copied().collect();
    keys.push([0xee; 32]); // absent key
    keys.sort();
    let proof = prove(&store, root, &keys).unwrap();
    assert!(verify(&root, &keys, &proof).is_ok());
    for i in 0..proof.items.len() {
        let mut bad = proof.clone();
        match &mut bad.items[i] {
            ProofItem::Leaf { key, value } => {
                if i % 2 == 0 {
                    key[31] ^= 1
                } else {
                    value[0] ^= 1
                }
            }
            ProofItem::Node { left, .. } => left[0] ^= 1,
            ProofItem::Branch => bad.items[i] = ProofItem::Empty,
            ProofItem::Empty => {
                bad.items[i] = ProofItem::Leaf {
                    key: [0x55; 32],
                    value: vec![1],
                }
            }
        }
        assert!(
            verify(&root, &keys, &bad).is_err(),
            "tamper at item {i} accepted"
        );
        let mut dropped = proof.clone();
        dropped.items.remove(i);
        assert!(
            verify(&root, &keys, &dropped).is_err(),
            "drop at item {i} accepted"
        );
    }
    let mut extra = proof.clone();
    extra.items.push(ProofItem::Empty);
    assert_eq!(
        verify(&root, &keys, &extra).err(),
        Some(TreeError::InvalidProof("trailing items"))
    );
    // Same proof, different key set, or another root: rejected.
    assert!(verify(&root, &keys[1..], &proof).is_err());
    assert!(verify(&[1; 32], &keys, &proof).is_err());
}

#[test]
fn deletion_collapse_works_from_proof_alone() {
    // Two keys differing only in the last bit: a 255-deep chain; deleting one must collapse the
    // other to the root, using only the proof of the deleted key.
    let a = [0u8; 32];
    let mut b = [0u8; 32];
    b[31] = 1;
    let s = MemStore::new();
    let ins = apply(&s, EMPTY, &[(a, Some(vec![1])), (b, Some(vec![2]))]).unwrap();
    let mut store = MemStore::new();
    store.commit(&ins);
    assert_eq!(store.len(), 258); // internal nodes at depths 0..=255, plus 2 leaves
    let proof = prove(&store, ins.root, &[a]).unwrap();
    let v = verify(&ins.root, &[a], &proof).unwrap();
    let del = apply(&v.store, ins.root, &[(a, None)]).unwrap();
    assert_eq!(del.root, leaf_hash(&b, &[2]));
}

#[test]
fn writes_outside_proof_fail_or_match() {
    let (store, root, _) = tree_with(500, 2);
    let mut rng = Rng(99);
    let mut outcomes = [0u32; 2];
    for _ in 0..200 {
        let proven = [rng.bytes32()];
        let proof = prove(&store, root, &proven).unwrap();
        let v = verify(&root, &proven, &proof).unwrap();
        let ups = vec![(rng.bytes32(), Some(vec![9]))];
        match apply(&v.store, root, &ups) {
            Ok(b) => {
                assert_eq!(b.root, apply(&store, root, &ups).unwrap().root);
                outcomes[0] += 1;
            }
            Err(TreeError::MissingNode(_)) => outcomes[1] += 1,
            Err(e) => panic!("unexpected {e}"),
        }
    }
    assert!(
        outcomes[1] > 0,
        "an unproven write must hit an unrevealed node"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// The root depends only on the final key-value set: any batching gives the same root,
    /// and deleting a key equals never inserting it.
    #[test]
    fn root_is_history_independent(entries in prop::collection::btree_map(prop::array::uniform32(any::<u8>()), prop::collection::vec(any::<u8>(), 1..8), 0..60),
                                   junk in prop::collection::btree_set(prop::array::uniform32(any::<u8>()), 0..20),
                                   chunk in 1usize..16) {
        let target: Ref = entries.clone();
        // History 1: one batch.
        let s = MemStore::new();
        let one = apply(&s, EMPTY, &target.iter().map(|(k, v)| (*k, Some(v.clone()))).collect::<Vec<_>>()).unwrap().root;
        // History 2: insert junk too, in chunks; then delete the junk.
        let mut all: BTreeMap<B256, Vec<u8>> = target.clone();
        for j in &junk { all.entry(*j).or_insert_with(|| vec![0xff]); }
        let (mut store, mut root) = (MemStore::new(), EMPTY);
        let items: Vec<Update> = all.iter().map(|(k, v)| (*k, Some(v.clone()))).collect();
        for c in items.chunks(chunk) {
            let b = apply(&store, root, c).unwrap();
            store.commit(&b);
            root = b.root;
        }
        let dels: Vec<Update> = junk.iter().filter(|j| !target.contains_key(*j)).map(|j| (*j, None)).collect();
        let b = apply(&store, root, &dels).unwrap();
        store.commit(&b);
        prop_assert_eq!(b.root, one);
        prop_assert_eq!(one, reference::root(&target));
        prop_assert_eq!(reachable(&store, b.root), store.len());
    }
}

#[test]
fn multiproof_is_smaller_than_separate_proofs() {
    let (store, root, r) = tree_with(2_000, 3);
    let keys: Vec<B256> = r.keys().step_by(20).copied().collect();
    let multi = prove(&store, root, &keys).unwrap().items.len();
    let single: usize = keys
        .iter()
        .map(|k| prove(&store, root, &[*k]).unwrap().items.len())
        .sum();
    println!(
        "proof items: multiproof={multi} separate={single} keys={}",
        keys.len()
    );
    assert!(multi < single);
    let _ = MultiProof::default();
}
