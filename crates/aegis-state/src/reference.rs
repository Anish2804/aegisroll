//! Naive reference: the root computed directly from its recursive definition
//! (`docs/specs/state-tree.md` §1). Used only for differential testing.
//!
//! `root(S, d)` = `EMPTY` if `S` is empty; `leaf_hash(k, v)` if `S = {(k, v)}`;
//! otherwise `node_hash(root(S_left, d+1), root(S_right, d+1))` where the split is on bit `d`.

extern crate alloc;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use aegis_crypto::B256;

use crate::hash::{EMPTY, bit, leaf_hash, node_hash};

/// Root of a key-value set.
pub fn root(state: &BTreeMap<B256, Vec<u8>>) -> B256 {
    let entries: Vec<(&B256, &Vec<u8>)> = state.iter().collect();
    root_of(&entries, 0)
}

fn root_of(entries: &[(&B256, &Vec<u8>)], depth: usize) -> B256 {
    match entries {
        [] => EMPTY,
        [(k, v)] => leaf_hash(k, v),
        _ => {
            // Sorted keys: everything with bit `depth` = 0 comes first.
            let split = entries.partition_point(|(k, _)| !bit(k, depth));
            let (l, r) = entries.split_at(split);
            let d = depth.saturating_add(1);
            node_hash(&root_of(l, d), &root_of(r, d))
        }
    }
}
