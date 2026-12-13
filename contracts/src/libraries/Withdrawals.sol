// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {MerkleTree} from "./MerkleTree.sol";

/// @title Withdrawals
/// @notice Withdrawals tree of a batch (docs/specs/l1-contracts.md §2), mirroring
///         `aegis_types::withdrawal`.
library Withdrawals {
    bytes32 internal constant LEAF_TAG = keccak256("AEGIS/v1/withdrawal");
    bytes32 internal constant NODE_TAG = keccak256("AEGIS/v1/withdrawal-node");

    /// @notice `domainHash(withdrawal, batch u64 ‖ index u64 ‖ recipient ‖ asset u32 ‖ amount u128)`.
    function leaf(uint64 batch, uint64 index, address recipient, uint32 asset, uint128 amount)
        internal
        pure
        returns (bytes32)
    {
        return keccak256(abi.encodePacked(LEAF_TAG, batch, index, recipient, asset, amount));
    }

    function verify(bytes32 root, bytes32 leafHash, uint64 index, bytes32[] calldata proof)
        internal
        pure
        returns (bool)
    {
        return MerkleTree.verify(NODE_TAG, root, leafHash, index, proof);
    }
}
