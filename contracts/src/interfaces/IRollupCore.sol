// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// @title IRollupCore
/// @notice The parts of RollupCore that L1Vault depends on.
interface IRollupCore {
    /// @notice Highest finalized batch number.
    function lastFinalized() external view returns (uint64);

    /// @notice Withdrawals root of a finalized batch; reverts if `batch` is not finalized.
    function withdrawalsRoot(uint64 batch) external view returns (bytes32);
}
