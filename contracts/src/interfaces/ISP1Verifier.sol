// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

/// @title SP1 Verifier Interface
/// @notice Copied verbatim from succinctlabs/sp1-contracts v6.1.1
///         (contracts/src/ISP1Verifier.sol, tag commit 2ac7311c). MIT, (c) Succinct Labs.
interface ISP1Verifier {
    /// @notice Verifies a proof with given public values and vkey. Reverts if invalid.
    /// @param programVKey The verification key for the RISC-V program.
    /// @param publicValues The public values encoded as bytes.
    /// @param proofBytes The proof of the program execution the SP1 zkVM encoded as bytes.
    function verifyProof(
        bytes32 programVKey,
        bytes calldata publicValues,
        bytes calldata proofBytes
    ) external view;
}
