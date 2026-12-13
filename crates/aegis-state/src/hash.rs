//! Tree hashing (normative: `docs/specs/state-tree.md` §3).

extern crate alloc;
use alloc::vec::Vec;

use aegis_crypto::{B256, DomainTag, domain_hash};

/// Leaf hashing tag.
pub const LEAF_TAG: DomainTag = DomainTag::new("AEGIS/v1/state-leaf");
/// Internal-node hashing tag.
pub const NODE_TAG: DomainTag = DomainTag::new("AEGIS/v1/state-node");
/// Hash of an empty subtree.
pub const EMPTY: B256 = [0u8; 32];
/// Maximum encoded size of a leaf value.
pub const MAX_VALUE_LEN: usize = 256;

/// `domain_hash(state-leaf, key ‖ value)`.
pub fn leaf_hash(key: &B256, value: &[u8]) -> B256 {
    let mut buf = Vec::with_capacity(value.len().saturating_add(32));
    buf.extend_from_slice(key);
    buf.extend_from_slice(value);
    domain_hash(LEAF_TAG, &buf)
}

/// `domain_hash(state-node, left ‖ right)`.
pub fn node_hash(left: &B256, right: &B256) -> B256 {
    let mut buf = [0u8; 64];
    buf[..32].copy_from_slice(left);
    buf[32..].copy_from_slice(right);
    domain_hash(NODE_TAG, &buf)
}

/// Bit `depth` of `key`, most significant bit first (`depth < 256`). `false` = left.
pub fn bit(key: &B256, depth: usize) -> bool {
    key[depth / 8] & (0x80 >> (depth % 8)) != 0
}
