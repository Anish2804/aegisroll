//! Withdrawals tree (normative: `docs/specs/l1-contracts.md` §2).
//!
//! Leaves are numbered in execution order across a batch. The tree is padded with `EMPTY` to a
//! power of two; leaves and internal nodes use different domain tags, so a node can never be
//! presented as a leaf. Mirrored bit-for-bit by `contracts/src/libraries/WithdrawalTree.sol`.
extern crate alloc;
use alloc::vec::Vec;

use aegis_crypto::{Address, B256, DomainTag, domain_hash};

use crate::codec::Writer;
use crate::merkle;
use crate::tx::{Amount, AssetId};

/// Leaf tag.
pub const WITHDRAWAL_TAG: DomainTag = DomainTag::new("AEGIS/v1/withdrawal");
/// Internal-node tag.
pub const WITHDRAWAL_NODE_TAG: DomainTag = DomainTag::new("AEGIS/v1/withdrawal-node");
pub use crate::merkle::EMPTY;

/// Leaf hash of withdrawal `index` in batch `batch`.
pub fn leaf(
    batch: u64,
    index: u64,
    l1_recipient: &Address,
    asset: AssetId,
    amount: Amount,
) -> B256 {
    let mut w = Writer::with_capacity(60);
    w.u64(batch)
        .u64(index)
        .bytes(l1_recipient)
        .u32(asset)
        .u128(amount);
    domain_hash(WITHDRAWAL_TAG, &w.finish())
}

/// Root over withdrawal leaves.
pub fn root(leaves: &[B256]) -> B256 {
    merkle::root(WITHDRAWAL_NODE_TAG, leaves)
}

/// Sibling path for leaf `index`.
pub fn proof(leaves: &[B256], index: usize) -> Option<Vec<B256>> {
    merkle::proof(WITHDRAWAL_NODE_TAG, leaves, index)
}

/// Verifies a withdrawal leaf against `root`.
pub fn verify(root_hash: &B256, leaf_hash: &B256, index: u64, proof: &[B256]) -> bool {
    merkle::verify(WITHDRAWAL_NODE_TAG, root_hash, leaf_hash, index, proof)
}
