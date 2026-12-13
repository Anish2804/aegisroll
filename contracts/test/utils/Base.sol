// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";

import {L1Inbox} from "../../src/bridge/L1Inbox.sol";
import {L1Vault} from "../../src/bridge/L1Vault.sol";
import {RollupCore} from "../../src/core/RollupCore.sol";
import {IL1Inbox} from "../../src/interfaces/IL1Inbox.sol";
import {IRollupCore} from "../../src/interfaces/IRollupCore.sol";
import {PublicValues} from "../../src/libraries/PublicValues.sol";
import {TestOnlyFakeVerifier} from "../mocks/TestOnlyFakeVerifier.sol";
import {TestOnlyToken} from "../mocks/TestOnlyToken.sol";

/// @notice Deploys Inbox -> RollupCore -> Vault (vault address predicted) with the fake verifier.
abstract contract Base is Test {
    uint64 internal constant ROLLUP_ID = 1;
    uint64 internal constant DELAY = 1 hours;
    bytes32 internal constant VKEY = keccak256("test-vkey");
    bytes32 internal constant GENESIS_ROOT = keccak256("genesis-root");

    address internal owner = makeAddr("owner(timelock)");
    address internal guardian = makeAddr("guardian(council)");
    address internal sequencer = makeAddr("sequencer");
    address internal alice = makeAddr("alice");
    address internal bob = makeAddr("bob");

    L1Inbox internal inbox;
    RollupCore internal rollup;
    L1Vault internal vault;
    TestOnlyFakeVerifier internal verifier;
    TestOnlyToken internal token;

    function setUp() public virtual {
        verifier = new TestOnlyFakeVerifier();
        token = new TestOnlyToken();
        _deploy(GENESIS_ROOT, address(token));
    }

    function _deploy(bytes32 genesisRoot, address token1) internal {
        address predictedVault =
            vm.computeCreateAddress(address(this), vm.getNonce(address(this)) + 2);
        inbox = new L1Inbox(predictedVault);
        address[] memory seqs = new address[](1);
        seqs[0] = sequencer;
        rollup = new RollupCore(
            ROLLUP_ID, inbox, verifier, VKEY, genesisRoot, DELAY, owner, guardian, seqs
        );
        uint32[] memory ids = new uint32[](1);
        ids[0] = 1;
        address[] memory toks = new address[](1);
        toks[0] = token1;
        vault = new L1Vault(inbox, IRollupCore(address(rollup)), owner, guardian, ids, toks);
        assertEq(address(vault), predictedVault);
    }

    // ---------------------------------------------------------------- batch helpers

    function _submit(uint64 start, uint64 end, uint64 queueEnd, bytes32 txRoot, bytes memory data)
        internal
        returns (uint64)
    {
        vm.prank(sequencer, sequencer);
        return rollup.submitBatch(start, end, queueEnd, txRoot, data);
    }

    /// @notice Public values that satisfy every RollupCore check for batch `n`.
    function _pv(uint64 n, bytes32 post, bytes32 wRoot)
        internal
        view
        returns (PublicValues.Values memory v)
    {
        RollupCore.Batch memory prev = rollup.batch(n - 1);
        RollupCore.Batch memory cur = rollup.batch(n);
        v = PublicValues.Values({
            version: 1,
            l1ChainId: uint64(block.chainid),
            rollupId: ROLLUP_ID,
            batchNumber: n,
            prevBatchHash: prev.batchHash,
            preStateRoot: prev.stateRoot,
            postStateRoot: post,
            batchDataCommitment: cur.dataCommitment,
            txRoot: cur.txRoot,
            l2BlockStart: cur.l2BlockStart,
            l2BlockEnd: cur.l2BlockEnd,
            l1QueueIndexStart: prev.l1QueueIndexEnd,
            l1QueueIndexEnd: cur.l1QueueIndexEnd,
            l1QueueHashStart: IL1Inbox(address(inbox)).hashAt(prev.l1QueueIndexEnd),
            l1QueueHashEnd: IL1Inbox(address(inbox)).hashAt(cur.l1QueueIndexEnd),
            withdrawalsRoot: wRoot
        });
    }

    function _prove(PublicValues.Values memory v) internal {
        bytes memory pv = abi.encode(v);
        rollup.proveBatch(pv, verifier.proofFor(VKEY, pv));
    }

    /// @notice Submit + prove + wait + finalize one batch with the given withdrawals root.
    function _finalizeNext(bytes32 wRoot) internal returns (uint64 n) {
        RollupCore.Batch memory last = rollup.batch(rollup.lastSubmitted());
        n = _submit(
            last.l2BlockEnd + 1, last.l2BlockEnd + 1, inbox.length(), keccak256("tx"), hex"01"
        );
        _prove(_pv(n, keccak256(abi.encode("post", n)), wRoot));
        vm.warp(vm.getBlockTimestamp() + DELAY);
        rollup.finalizeBatches(type(uint64).max);
        assertEq(rollup.lastFinalized(), n);
    }
}
