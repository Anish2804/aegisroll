// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Withdrawals} from "../../src/libraries/Withdrawals.sol";
import {Base} from "../utils/Base.sol";
import {MerkleBuilder} from "../utils/MerkleBuilder.sol";

/// @notice Named gas snapshots of the user-facing operations (snapshots/GasTest.json, checked in
///         CI with FORGE_SNAPSHOT_CHECK). EVM gas is deterministic, so this is not a timing claim.
///         `proveBatch` here excludes real proof verification (TestOnlyFakeVerifier); the SP1
///         verifier's cost is measured in Phase 4.
contract GasTest is Base {
    function test_gas_userOperations() public {
        vm.deal(alice, 10 ether);
        token.mint(alice, 100 ether);
        vm.startPrank(alice);
        token.approve(address(vault), type(uint256).max);
        vault.depositETH{value: 1 ether}(alice); // warm the queue (first message pays the array init)
        vault.depositETH{value: 1 ether}(bob);
        vm.snapshotGasLastFrame("L1Vault.depositETH");
        vault.depositERC20(1, bob, 5 ether);
        vm.snapshotGasLastFrame("L1Vault.depositERC20");
        vm.stopPrank();
        inbox.enqueueForcedTx(new bytes(155));
        vm.snapshotGasLastFrame("L1Inbox.enqueueForcedTx(155 bytes)");

        bytes memory data = new bytes(4096);
        uint64 queueEnd = inbox.length();
        vm.prank(sequencer, sequencer);
        rollup.submitBatch(1, 10, queueEnd, keccak256("t"), data);
        vm.snapshotGasLastFrame("RollupCore.submitBatch(4 KiB)");

        bytes32[] memory leaves = new bytes32[](8);
        for (uint256 i; i < 8; ++i) leaves[i] = Withdrawals.leaf(1, uint64(i), bob, 0, 0.1 ether);
        bytes memory pv =
            abi.encode(_pv(1, keccak256("post"), MerkleBuilder.root(Withdrawals.NODE_TAG, leaves)));
        bytes memory proof = verifier.proofFor(VKEY, pv);
        rollup.proveBatch(pv, proof);
        vm.snapshotGasLastFrame("RollupCore.proveBatch(checks only, fake verifier)");

        vm.warp(vm.getBlockTimestamp() + DELAY);
        rollup.finalizeBatches(1);
        vm.snapshotGasLastFrame("RollupCore.finalizeBatches(1)");

        bytes32[] memory p = MerkleBuilder.proof(Withdrawals.NODE_TAG, leaves, 3);
        vault.claimWithdrawal(1, 3, bob, 0, 0.1 ether, p);
        vm.snapshotGasLastFrame("L1Vault.claimWithdrawal(ETH, 8-leaf tree)");
    }
}
