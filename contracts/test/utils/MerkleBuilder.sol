// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// @notice Test helper: builds the padded binary Merkle tree of `aegis_types::merkle` in Solidity
///         (roots and proofs), cross-checked against the Rust vectors in Libraries.t.sol.
library MerkleBuilder {
    function root(bytes32 tag, bytes32[] memory leaves) internal pure returns (bytes32) {
        if (leaves.length == 0) return 0;
        bytes32[] memory level = _pad(leaves);
        while (level.length > 1) level = _up(tag, level);
        return level[0];
    }

    function proof(bytes32 tag, bytes32[] memory leaves, uint256 index)
        internal
        pure
        returns (bytes32[] memory path)
    {
        bytes32[] memory level = _pad(leaves);
        uint256 depth;
        for (uint256 w = level.length; w > 1; w >>= 1) ++depth;
        path = new bytes32[](depth);
        for (uint256 k; k < depth; ++k) {
            path[k] = level[index ^ 1];
            level = _up(tag, level);
            index >>= 1;
        }
    }

    function _pad(bytes32[] memory leaves) private pure returns (bytes32[] memory out) {
        uint256 w = 1;
        while (w < leaves.length) w <<= 1;
        out = new bytes32[](w);
        for (uint256 i; i < leaves.length; ++i) out[i] = leaves[i];
    }

    function _up(bytes32 tag, bytes32[] memory level) private pure returns (bytes32[] memory next) {
        next = new bytes32[](level.length / 2);
        for (uint256 i; i < next.length; ++i) {
            next[i] = keccak256(abi.encodePacked(tag, level[2 * i], level[2 * i + 1]));
        }
    }
}
