// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// @title AegisHash
/// @notice Domain-separated Keccak-256, bit-compatible with `aegis_crypto::domain_hash`
///         (docs/specs/protocol.md §2, ADR-0009):
///         domainHash(tag, data) = keccak256(keccak256(tag) ‖ data)
/// @dev Protocol contracts should pass precomputed tag hashes (constants) to `domainHashWithTagHash`
///      to avoid re-hashing the tag string on every call.
library AegisHash {
    /// @notice Domain-separated hash with the tag given as a string.
    function domainHash(string memory tag, bytes memory data) internal pure returns (bytes32) {
        return domainHashWithTagHash(keccak256(bytes(tag)), data);
    }

    /// @notice Domain-separated hash with a precomputed `keccak256(tag)`.
    function domainHashWithTagHash(bytes32 tagHash, bytes memory data)
        internal
        pure
        returns (bytes32)
    {
        return keccak256(abi.encodePacked(tagHash, data));
    }
}
