// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {IL1Inbox} from "../interfaces/IL1Inbox.sol";
import {L1Messages} from "../libraries/L1Messages.sol";

/// @title L1Inbox
/// @notice The L1 -> L2 message queue as a hash chain with a stored checkpoint per message
///         (docs/specs/l1-contracts.md §1):
///         `hashAt(0) = 0`, `hashAt(i+1) = keccak256(keccak256("AEGIS/v1/l1-queue") ‖ hashAt(i) ‖
///         keccak256(message_i))`, the same chain the STF tracks in `L1_QUEUE_HASH`.
/// @dev No owner, no pause: forced transactions must always be enqueueable.
contract L1Inbox is IL1Inbox {
    bytes32 internal constant QUEUE_TAG = keccak256("AEGIS/v1/l1-queue");

    /// @inheritdoc IL1Inbox
    address public immutable vault;

    /// @dev `_hashes[i] == hashAt(i + 1)`.
    bytes32[] private _hashes;
    /// @dev L1 block number of each message (packed 4 per slot), for Phase 6 forced inclusion.
    uint64[] private _enqueuedAt;

    error ZeroAddress();
    error OnlyVault();
    error ForcedTxTooLong(uint256 length);
    error IndexOutOfRange(uint64 index, uint64 length);

    constructor(address vault_) {
        if (vault_ == address(0)) revert ZeroAddress();
        vault = vault_;
    }

    /// @inheritdoc IL1Inbox
    function length() public view returns (uint64) {
        // One storage push per message: the length can never reach 2^64.
        // forge-lint: disable-next-line(unsafe-typecast)
        return uint64(_hashes.length);
    }

    /// @inheritdoc IL1Inbox
    function hashAt(uint64 i) external view returns (bytes32) {
        uint64 len = length();
        if (i > len) revert IndexOutOfRange(i, len);
        return i == 0 ? bytes32(0) : _hashes[i - 1];
    }

    /// @inheritdoc IL1Inbox
    function enqueuedAt(uint64 i) external view returns (uint64) {
        uint64 len = length();
        if (i >= len) revert IndexOutOfRange(i, len);
        return _enqueuedAt[i];
    }

    /// @inheritdoc IL1Inbox
    function enqueueDeposit(address l1Sender, address l2Recipient, uint32 asset, uint128 amount)
        external
        returns (uint64 index)
    {
        if (msg.sender != vault) revert OnlyVault();
        index = length();
        _append(index, L1Messages.encodeDeposit(index, l1Sender, l2Recipient, asset, amount));
    }

    /// @inheritdoc IL1Inbox
    function enqueueForcedTx(bytes calldata rawTx) external returns (uint64 index) {
        if (rawTx.length > L1Messages.MAX_FORCED_TX_BYTES) revert ForcedTxTooLong(rawTx.length);
        index = length();
        _append(index, L1Messages.encodeForcedTx(index, msg.sender, rawTx));
    }

    function _append(uint64 index, bytes memory message) private {
        bytes32 prev = index == 0 ? bytes32(0) : _hashes[index - 1];
        bytes32 next = keccak256(abi.encodePacked(QUEUE_TAG, prev, keccak256(message)));
        _hashes.push(next);
        // forge-lint: disable-next-line(unsafe-typecast) block numbers fit in 64 bits
        _enqueuedAt.push(uint64(block.number));
        emit MessageEnqueued(index, next, message);
    }
}
