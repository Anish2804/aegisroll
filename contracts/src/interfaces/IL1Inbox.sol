// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// @title IL1Inbox
/// @notice The L1 -> L2 message queue (docs/specs/l1-contracts.md §1).
interface IL1Inbox {
    /// @notice Emitted for every queued message; `message` is its canonical encoding.
    event MessageEnqueued(uint64 indexed index, bytes32 queueHash, bytes message);

    /// @notice Number of messages ever enqueued.
    function length() external view returns (uint64);

    /// @notice Hash-chain checkpoint after the first `i` messages (`hashAt(0) == 0`).
    function hashAt(uint64 i) external view returns (bytes32);

    /// @notice L1 block number at which message `i` was enqueued.
    function enqueuedAt(uint64 i) external view returns (uint64);

    /// @notice The only address allowed to enqueue deposits.
    function vault() external view returns (address);

    /// @notice Enqueues a deposit (vault only).
    function enqueueDeposit(address l1Sender, address l2Recipient, uint32 asset, uint128 amount)
        external
        returns (uint64 index);

    /// @notice Enqueues a forced L2 transaction; `msg.sender` is recorded as the L1 sender.
    function enqueueForcedTx(bytes calldata rawTx) external returns (uint64 index);
}
