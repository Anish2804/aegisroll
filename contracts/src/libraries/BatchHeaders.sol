// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// @title BatchHeaders
/// @notice Batch hash, mirroring `aegis_types::BatchHeader::hash` (docs/specs/l1-contracts.md §4):
///         `domainHash("AEGIS/v1/batch", version u8 ‖ batchNumber u64 ‖ prevBatchHash ‖
///          l2BlockStart u64 ‖ l2BlockEnd u64 ‖ l1QueueIndexEnd u64 ‖ txRoot ‖ dataCommitment)`.
library BatchHeaders {
    bytes32 internal constant TAG = keccak256("AEGIS/v1/batch");
    uint8 internal constant VERSION = 1;

    function hash(
        uint64 batchNumber,
        bytes32 prevBatchHash,
        uint64 l2BlockStart,
        uint64 l2BlockEnd,
        uint64 l1QueueIndexEnd,
        bytes32 txRoot,
        bytes32 dataCommitment
    ) internal pure returns (bytes32) {
        return keccak256(
            abi.encodePacked(
                TAG,
                VERSION,
                batchNumber,
                prevBatchHash,
                l2BlockStart,
                l2BlockEnd,
                l1QueueIndexEnd,
                txRoot,
                dataCommitment
            )
        );
    }
}
