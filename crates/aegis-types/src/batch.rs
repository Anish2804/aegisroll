//! Batch header and hash (draft v1; finalized in Phase 3; L1 mirror: `RollupCore`).
//!
//! `batchHash = domain_hash("AEGIS/v1/batch", version u8 ‖ batchNumber u64 ‖ prevBatchHash ‖
//! l2BlockStart u64 ‖ l2BlockEnd u64 ‖ l1QueueIndexEnd u64 ‖ txRoot ‖ dataCommitment)`.
extern crate alloc;
use alloc::vec::Vec;

use aegis_crypto::{B256, DomainTag, domain_hash};

use crate::codec::Writer;

/// Internal-node tag of the batch tx tree.
pub const TX_ROOT_TAG: DomainTag = DomainTag::new("AEGIS/v1/tx-root");

/// `txRoot` over the hashes of all txs executed in the batch, in order (batch-format.md §2).
pub fn tx_root(tx_hashes: &[B256]) -> B256 {
    crate::merkle::root(TX_ROOT_TAG, tx_hashes)
}

/// Batch hash tag.
pub const BATCH_TAG: DomainTag = DomainTag::new("AEGIS/v1/batch");
/// Header version.
pub const BATCH_VERSION: u8 = 1;

/// Batch header as committed on L1 by `RollupCore.submitBatch`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatchHeader {
    /// Batch number (genesis = 0).
    pub batch_number: u64,
    /// Hash of the previous batch (zero for genesis).
    pub prev_batch_hash: B256,
    /// First L2 block.
    pub l2_block_start: u64,
    /// Last L2 block (inclusive).
    pub l2_block_end: u64,
    /// L1 queue index after this batch (exclusive end of consumed messages).
    pub l1_queue_index_end: u64,
    /// Merkle root over tx hashes.
    pub tx_root: B256,
    /// `keccak256(batchData)` as posted.
    pub data_commitment: B256,
}

impl BatchHeader {
    /// Canonical encoding (129 bytes).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(129);
        w.u8(BATCH_VERSION)
            .u64(self.batch_number)
            .bytes(&self.prev_batch_hash)
            .u64(self.l2_block_start)
            .u64(self.l2_block_end)
            .u64(self.l1_queue_index_end)
            .bytes(&self.tx_root)
            .bytes(&self.data_commitment);
        w.finish()
    }

    /// Batch hash.
    pub fn hash(&self) -> B256 {
        domain_hash(BATCH_TAG, &self.encode())
    }
}
