// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {ISP1Verifier} from "../../src/interfaces/ISP1Verifier.sol";

/// @title TestOnlyFakeVerifier
/// @notice TEST ONLY. NOT A PROOF SYSTEM. Accepts `proof == proofFor(vkey, publicValues)`, a
///         plain hash anyone can compute. It exists so the L1 contracts can be exercised before
///         real SP1 proofs land (Phase 4). The constructor refuses every chain but local 31337, so
///         this contract cannot be deployed to Sepolia or any other network.
/// @dev Better than accept-all: a proof is bound to the exact vkey and public-values bytes, so
///      wiring bugs (wrong bytes, wrong vkey) still fail the tests.
contract TestOnlyFakeVerifier is ISP1Verifier {
    bytes4 public constant FAKE_PROOF_MAGIC = 0xfa4efa4e;

    error LocalChainOnly(uint256 chainId);
    error InvalidFakeProof();

    constructor() {
        if (block.chainid != 31_337) revert LocalChainOnly(block.chainid);
    }

    /// @notice The only proof this verifier accepts for `(vkey, publicValues)`.
    function proofFor(bytes32 vkey, bytes memory publicValues) public pure returns (bytes memory) {
        return abi.encodePacked(FAKE_PROOF_MAGIC, keccak256(abi.encode(vkey, publicValues)));
    }

    /// @inheritdoc ISP1Verifier
    function verifyProof(bytes32 vkey, bytes calldata publicValues, bytes calldata proofBytes)
        external
        pure
    {
        if (keccak256(proofBytes) != keccak256(proofFor(vkey, publicValues))) {
            revert InvalidFakeProof();
        }
    }
}
