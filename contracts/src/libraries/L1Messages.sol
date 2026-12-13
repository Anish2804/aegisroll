// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// @title L1Messages
/// @notice Canonical L1 message encoding, bit-identical to `aegis_types::L1Message::encode`
///         (docs/specs/l1-contracts.md §1). `abi.encodePacked` of `uintN`/`address` is
///         big-endian and fixed width, which is exactly the Rust codec.
library L1Messages {
    uint8 internal constant VERSION = 1;
    uint8 internal constant DEPOSIT = 0x10;
    uint8 internal constant FORCED_TX = 0x11;
    uint256 internal constant MAX_FORCED_TX_BYTES = 1024;

    /// @notice `0x01 · 0x10 · index u64 · l1Sender · l2Recipient · asset u32 · amount u128`.
    function encodeDeposit(
        uint64 index,
        address l1Sender,
        address l2Recipient,
        uint32 asset,
        uint128 amount
    ) internal pure returns (bytes memory) {
        return abi.encodePacked(VERSION, DEPOSIT, index, l1Sender, l2Recipient, asset, amount);
    }

    /// @notice `0x01 · 0x11 · index u64 · l1Sender · len u16 · rawTx`. Caller checks the length.
    function encodeForcedTx(uint64 index, address l1Sender, bytes memory rawTx)
        internal
        pure
        returns (bytes memory)
    {
        // forge-lint: disable-next-line(unsafe-typecast)
        return abi.encodePacked(VERSION, FORCED_TX, index, l1Sender, uint16(rawTx.length), rawTx);
    }
}
