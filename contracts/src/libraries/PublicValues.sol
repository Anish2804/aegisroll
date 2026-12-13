// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// @title PublicValues
/// @notice The L1 <-> guest interface (docs/specs/public-values.md). The guest commits
///         `abi.encode(PublicValues)`, a static tuple of exactly 16 words.
library PublicValues {
    struct Values {
        uint32 version;
        uint64 l1ChainId;
        uint64 rollupId;
        uint64 batchNumber;
        bytes32 prevBatchHash;
        bytes32 preStateRoot;
        bytes32 postStateRoot;
        bytes32 batchDataCommitment;
        bytes32 txRoot;
        uint64 l2BlockStart;
        uint64 l2BlockEnd;
        uint64 l1QueueIndexStart;
        uint64 l1QueueIndexEnd;
        bytes32 l1QueueHashStart;
        bytes32 l1QueueHashEnd;
        bytes32 withdrawalsRoot;
    }

    uint32 internal constant VERSION = 1;
    uint256 internal constant ENCODED_LENGTH = 16 * 32;

    error NonCanonicalPublicValues();

    /// @notice Decodes; rejects any length other than 512 (abi.decode alone ignores trailing
    ///         bytes) and, via the ABI decoder, dirty high bits in narrow integers.
    function decode(bytes calldata data) internal pure returns (Values memory v) {
        if (data.length != ENCODED_LENGTH) revert NonCanonicalPublicValues();
        v = abi.decode(data, (Values));
    }
}
