// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// @title MerkleTree
/// @notice Verifier for the padded binary Merkle tree of `aegis_types::merkle`: an internal node
///         is `keccak256(keccak256(nodeTag) ‖ left ‖ right)`; bit `k` of `index` selects the side
///         at level `k`; `index < 2^proof.length` is required, so a proof of a different length
///         can't reuse an index.
library MerkleTree {
    function verify(
        bytes32 nodeTagHash,
        bytes32 root,
        bytes32 leaf,
        uint256 index,
        bytes32[] calldata proof
    ) internal pure returns (bool) {
        uint256 len = proof.length;
        if (len >= 64 || (index >> len) != 0) return false;
        bytes32 h = leaf;
        for (uint256 k; k < len; ++k) {
            h = (index >> k) & 1 == 0
                ? keccak256(abi.encodePacked(nodeTagHash, h, proof[k]))
                : keccak256(abi.encodePacked(nodeTagHash, proof[k], h));
        }
        return h == root;
    }
}
