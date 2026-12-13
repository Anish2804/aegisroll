//! Padded binary Merkle tree shared by the withdrawals tree and the batch `txRoot`.
//!
//! Leaves are padded with `EMPTY` to the next power of two; an internal node is
//! `domain_hash(node_tag, left ‖ right)`. The root of no leaves is `EMPTY`, of one leaf the leaf
//! itself. A proof is the sibling path bottom-first; bit `k` of the index selects the side at
//! level `k`, and verification requires `index < 2^len(proof)`.
extern crate alloc;
use alloc::vec::Vec;

use aegis_crypto::{B256, DomainTag, domain_hash};

/// Padding value and root of an empty tree.
pub const EMPTY: B256 = [0u8; 32];

fn node(tag: DomainTag, left: &B256, right: &B256) -> B256 {
    let mut b = [0u8; 64];
    b[..32].copy_from_slice(left);
    b[32..].copy_from_slice(right);
    domain_hash(tag, &b)
}

/// Padded levels, bottom first; the last level holds only the root.
fn levels(tag: DomainTag, leaves: &[B256]) -> Vec<Vec<B256>> {
    let mut level: Vec<B256> = leaves.to_vec();
    level.resize(level.len().next_power_of_two(), EMPTY);
    let mut out = Vec::from([level]);
    while out.last().map_or(0, Vec::len) > 1 {
        let prev = out.last().map(Vec::as_slice).unwrap_or_default();
        let next = prev
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[l, r]| node(tag, l, r))
            .collect();
        out.push(next);
    }
    out
}

/// Root over `leaves`.
pub fn root(tag: DomainTag, leaves: &[B256]) -> B256 {
    if leaves.is_empty() {
        return EMPTY;
    }
    levels(tag, leaves)
        .last()
        .and_then(|l| l.first().copied())
        .unwrap_or(EMPTY)
}

/// Sibling path for leaf `index`, bottom first; `None` if out of range.
pub fn proof(tag: DomainTag, leaves: &[B256], index: usize) -> Option<Vec<B256>> {
    if index >= leaves.len() {
        return None;
    }
    let lv = levels(tag, leaves);
    let mut i = index;
    let mut path = Vec::new();
    for level in &lv[..lv.len().saturating_sub(1)] {
        path.push(*level.get(i ^ 1)?);
        i >>= 1;
    }
    Some(path)
}

/// Verifies `leaf` at `index` against `root`.
pub fn verify(tag: DomainTag, root: &B256, leaf: &B256, index: u64, proof: &[B256]) -> bool {
    if proof.len() >= 64 || (index >> proof.len()) != 0 {
        return false;
    }
    let mut h = *leaf;
    for (k, sib) in proof.iter().enumerate() {
        h = if (index >> k) & 1 == 0 {
            node(tag, &h, sib)
        } else {
            node(tag, sib, &h)
        };
    }
    h == *root
}
