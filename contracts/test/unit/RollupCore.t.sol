// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Ownable} from "@openzeppelin/contracts/access/Ownable.sol";

import {RollupCore} from "../../src/core/RollupCore.sol";
import {ISP1Verifier} from "../../src/interfaces/ISP1Verifier.sol";
import {BatchHeaders} from "../../src/libraries/BatchHeaders.sol";
import {PublicValues} from "../../src/libraries/PublicValues.sol";
import {TestOnlyFakeVerifier} from "../mocks/TestOnlyFakeVerifier.sol";
import {Base} from "../utils/Base.sol";

contract RollupCoreTest is Base {
    bytes internal constant DATA = hex"c0ffee";

    // ------------------------------------------------------------ constructor / genesis

    function test_genesis() public view {
        RollupCore.Batch memory g = rollup.batch(0);
        assertEq(g.batchHash, BatchHeaders.hash(0, 0, 0, 0, 0, 0, 0));
        assertEq(g.stateRoot, GENESIS_ROOT);
        assertEq(rollup.finalizedStateRoot(), GENESIS_ROOT);
        assertEq(rollup.lastSubmitted() + rollup.lastProven() + rollup.lastFinalized(), 0);
        assertTrue(rollup.isSequencer(sequencer));
        assertEq(rollup.withdrawalsRoot(0), bytes32(0));
    }

    function test_constructor_rejectsBadParams() public {
        address[] memory s = new address[](0);
        vm.expectRevert(RollupCore.ZeroValue.selector);
        new RollupCore(
            1, inbox, ISP1Verifier(address(0)), VKEY, GENESIS_ROOT, DELAY, owner, guardian, s
        );
        vm.expectRevert(RollupCore.ZeroValue.selector);
        new RollupCore(1, inbox, verifier, 0, GENESIS_ROOT, DELAY, owner, guardian, s);
        vm.expectRevert(RollupCore.ZeroValue.selector);
        new RollupCore(1, inbox, verifier, VKEY, 0, DELAY, owner, guardian, s);
        vm.expectRevert(RollupCore.ZeroValue.selector);
        new RollupCore(1, inbox, verifier, VKEY, GENESIS_ROOT, DELAY, owner, address(0), s);
        vm.expectRevert(RollupCore.DelayTooLong.selector);
        new RollupCore(1, inbox, verifier, VKEY, GENESIS_ROOT, 7 days + 1, owner, guardian, s);
    }

    function test_fakeVerifier_refusesNonLocalChains() public {
        vm.chainId(11_155_111);
        vm.expectRevert(
            abi.encodeWithSelector(TestOnlyFakeVerifier.LocalChainOnly.selector, 11_155_111)
        );
        new TestOnlyFakeVerifier();
    }

    // ------------------------------------------------------------ submit

    function test_submit_storesCommitment() public {
        inbox.enqueueForcedTx(hex"01");
        vm.expectEmit(address(rollup));
        bytes32 h = BatchHeaders.hash(
            1, rollup.batch(0).batchHash, 1, 5, 1, keccak256("t"), keccak256(DATA)
        );
        emit RollupCore.BatchSubmitted(1, h, keccak256(DATA));
        assertEq(_submit(1, 5, 1, keccak256("t"), DATA), 1);
        RollupCore.Batch memory b = rollup.batch(1);
        assertEq(b.batchHash, h);
        assertEq(b.l2BlockEnd, 5);
        assertEq(b.l1QueueIndexEnd, 1);
        assertEq(b.provenAt, 0);
        // next batch chains onto it
        _submit(6, 6, 1, 0, DATA);
        assertEq(rollup.lastSubmitted(), 2);
    }

    function test_submit_rejections() public {
        vm.expectRevert(RollupCore.NotSequencer.selector);
        rollup.submitBatch(1, 1, 0, 0, DATA);

        vm.prank(sequencer); // origin != sender: data might not be in the tx input
        vm.expectRevert(RollupCore.SenderNotEOA.selector);
        rollup.submitBatch(1, 1, 0, 0, DATA);

        vm.startPrank(sequencer, sequencer);
        vm.expectRevert(RollupCore.EmptyBatchData.selector);
        rollup.submitBatch(1, 1, 0, 0, "");
        vm.expectRevert(RollupCore.BadBlockRange.selector);
        rollup.submitBatch(2, 2, 0, 0, DATA); // gap
        vm.expectRevert(RollupCore.BadBlockRange.selector);
        rollup.submitBatch(0, 0, 0, 0, DATA); // overlaps genesis
        vm.expectRevert(RollupCore.BadBlockRange.selector);
        rollup.submitBatch(1, 0, 0, 0, DATA); // end < start
        vm.expectRevert(RollupCore.BadQueueRange.selector);
        rollup.submitBatch(1, 1, 1, 0, DATA); // beyond inbox length
        vm.stopPrank();

        inbox.enqueueForcedTx(hex"01");
        _submit(1, 1, 1, 0, DATA);
        vm.prank(sequencer, sequencer);
        vm.expectRevert(RollupCore.BadQueueRange.selector);
        rollup.submitBatch(2, 2, 0, 0, DATA); // queue goes backwards
    }

    // ------------------------------------------------------------ prove

    function _ready() internal returns (PublicValues.Values memory v) {
        inbox.enqueueForcedTx(hex"aa");
        inbox.enqueueForcedTx(hex"bb");
        _submit(1, 3, 2, keccak256("txroot"), DATA);
        v = _pv(1, keccak256("post"), keccak256("wroot"));
    }

    function test_prove_acceptsAndStores() public {
        PublicValues.Values memory v = _ready();
        vm.expectEmit(address(rollup));
        emit RollupCore.BatchProven(1, v.postStateRoot, v.withdrawalsRoot);
        vm.prank(alice); // permissionless
        _prove(v);
        assertEq(rollup.lastProven(), 1);
        assertEq(rollup.batch(1).stateRoot, v.postStateRoot);
        assertEq(rollup.batch(1).provenAt, block.timestamp);
    }

    function _expectBad(PublicValues.Values memory v, string memory field) internal {
        bytes memory pv = abi.encode(v);
        bytes memory proof = verifier.proofFor(VKEY, pv);
        vm.expectRevert(abi.encodeWithSelector(RollupCore.BadPublicValue.selector, field));
        rollup.proveBatch(pv, proof);
    }

    /// Changing any single bound field is rejected, naming the field.
    function test_prove_everyFieldIsChecked() public {
        PublicValues.Values memory ok = _ready();
        PublicValues.Values memory v;
        v = _copy(ok);
        v.version = 2;
        _expectBad(v, "version");
        v = _copy(ok);
        v.l1ChainId = 1;
        _expectBad(v, "l1ChainId");
        v = _copy(ok);
        v.rollupId = 2;
        _expectBad(v, "rollupId");
        v = _copy(ok);
        v.batchNumber = 2;
        _expectBad(v, "batchNumber");
        v = _copy(ok);
        v.prevBatchHash = keccak256("x");
        _expectBad(v, "prevBatchHash");
        v = _copy(ok);
        v.preStateRoot = keccak256("x");
        _expectBad(v, "preStateRoot");
        v = _copy(ok);
        v.batchDataCommitment = keccak256("x");
        _expectBad(v, "batchDataCommitment");
        v = _copy(ok);
        v.txRoot = keccak256("x");
        _expectBad(v, "txRoot");
        v = _copy(ok);
        v.l2BlockStart = 2;
        _expectBad(v, "l2BlockStart");
        v = _copy(ok);
        v.l2BlockEnd = 4;
        _expectBad(v, "l2BlockEnd");
        v = _copy(ok);
        v.l1QueueIndexStart = 1;
        _expectBad(v, "l1QueueIndexStart");
        v = _copy(ok);
        v.l1QueueIndexEnd = 1;
        _expectBad(v, "l1QueueIndexEnd");
        v = _copy(ok);
        v.l1QueueHashStart = keccak256("x");
        _expectBad(v, "l1QueueHashStart");
        v = _copy(ok);
        v.l1QueueHashEnd = keccak256("x");
        _expectBad(v, "l1QueueHashEnd");
        v = _copy(ok);
        v.postStateRoot = 0;
        _expectBad(v, "postStateRoot");
        // withdrawalsRoot is the one unconstrained output: anything the proof attests is stored
        _prove(ok);
    }

    function _copy(PublicValues.Values memory a)
        internal
        pure
        returns (PublicValues.Values memory)
    {
        return abi.decode(abi.encode(a), (PublicValues.Values));
    }

    function test_prove_rejections() public {
        PublicValues.Values memory v;
        vm.expectRevert(RollupCore.NothingToProve.selector);
        rollup.proveBatch(abi.encode(v), "");

        v = _ready();
        bytes memory pv = abi.encode(v);
        vm.expectRevert(TestOnlyFakeVerifier.InvalidFakeProof.selector);
        rollup.proveBatch(pv, hex"00");
        // a proof for other public values does not transfer
        PublicValues.Values memory w = _copy(v);
        w.withdrawalsRoot = keccak256("other");
        // (proofs are computed first: expectRevert applies to the next external call)
        bytes memory otherPvProof = verifier.proofFor(VKEY, abi.encode(w));
        vm.expectRevert(TestOnlyFakeVerifier.InvalidFakeProof.selector);
        rollup.proveBatch(pv, otherPvProof);
        // nor does one for another vkey
        bytes memory otherVkeyProof = verifier.proofFor(keccak256("other-vkey"), pv);
        vm.expectRevert(TestOnlyFakeVerifier.InvalidFakeProof.selector);
        rollup.proveBatch(pv, otherVkeyProof);
        bytes memory good = verifier.proofFor(VKEY, pv);
        vm.expectRevert(PublicValues.NonCanonicalPublicValues.selector);
        rollup.proveBatch(bytes.concat(pv, hex"00"), good);

        rollup.proveBatch(pv, good);
        vm.expectRevert(RollupCore.NothingToProve.selector);
        rollup.proveBatch(pv, good); // replay
    }

    function test_prove_chainsPreStateRoot() public {
        _ready();
        _prove(_pv(1, keccak256("post1"), 0));
        _submit(4, 4, 2, 0, DATA);
        PublicValues.Values memory v = _pv(2, keccak256("post2"), 0);
        assertEq(v.preStateRoot, keccak256("post1"));
        assertEq(v.l1QueueIndexStart, 2);
        _prove(v);
    }

    // ------------------------------------------------------------ finalize

    function test_finalize_afterDelayOnly_inOrder() public {
        _ready();
        uint256 t0 = vm.getBlockTimestamp();
        _prove(_pv(1, keccak256("p1"), 0));
        vm.warp(t0 + 10);
        _submit(4, 4, 2, 0, DATA);
        _prove(_pv(2, keccak256("p2"), 0));

        assertEq(rollup.finalizeBatches(10), 0);
        vm.warp(t0 + DELAY);
        assertEq(rollup.finalizeBatches(10), 1); // batch 2 is 10s younger
        vm.expectRevert(abi.encodeWithSelector(RollupCore.BatchNotFinalized.selector, 2));
        rollup.withdrawalsRoot(2);
        vm.warp(t0 + DELAY + 10);
        assertEq(rollup.finalizeBatches(0), 1); // maxCount respected
        assertEq(rollup.finalizeBatches(1), 2);
        assertEq(rollup.finalizedStateRoot(), keccak256("p2"));
    }

    function test_finalize_pausedByGuardianOnly() public {
        _ready();
        _prove(_pv(1, keccak256("p1"), 0));
        vm.warp(vm.getBlockTimestamp() + DELAY);
        vm.expectRevert(RollupCore.OnlyGuardian.selector);
        rollup.setFinalizationPaused(true);
        vm.prank(guardian);
        rollup.setFinalizationPaused(true);
        vm.expectRevert(RollupCore.FinalizationIsPaused.selector);
        rollup.finalizeBatches(1);
        vm.prank(guardian);
        rollup.setFinalizationPaused(false);
        assertEq(rollup.finalizeBatches(1), 1);
    }

    // ------------------------------------------------------------ governance

    function test_governance_onlyOwner() public {
        bytes memory unauthorized =
            abi.encodeWithSelector(Ownable.OwnableUnauthorizedAccount.selector, alice);
        vm.startPrank(alice);
        vm.expectRevert(unauthorized);
        rollup.setVerifier(ISP1Verifier(address(1)));
        vm.expectRevert(unauthorized);
        rollup.setProgramVKey(keccak256("k"));
        vm.expectRevert(unauthorized);
        rollup.setSequencer(alice, true);
        vm.expectRevert(unauthorized);
        rollup.setFinalizationDelay(0);
        vm.expectRevert(unauthorized);
        rollup.setGuardian(alice);
        vm.expectRevert(unauthorized);
        rollup.revertBatches(0);
        vm.stopPrank();
    }

    function test_governance_setters() public {
        vm.startPrank(owner);
        vm.expectRevert(RollupCore.ZeroValue.selector);
        rollup.setVerifier(ISP1Verifier(address(0)));
        vm.expectRevert(RollupCore.ZeroValue.selector);
        rollup.setProgramVKey(0);
        vm.expectRevert(RollupCore.ZeroValue.selector);
        rollup.setGuardian(address(0));
        vm.expectRevert(RollupCore.DelayTooLong.selector);
        rollup.setFinalizationDelay(7 days + 1);

        rollup.setVerifier(ISP1Verifier(address(7)));
        rollup.setProgramVKey(keccak256("k2"));
        rollup.setSequencer(sequencer, false);
        rollup.setFinalizationDelay(7 days);
        rollup.setGuardian(bob);
        vm.stopPrank();
        assertEq(address(rollup.verifier()), address(7));
        assertEq(rollup.programVKey(), keccak256("k2"));
        assertFalse(rollup.isSequencer(sequencer));
        assertEq(rollup.finalizationDelay(), 7 days);
        assertEq(rollup.guardian(), bob);
    }

    function test_ownership_isTwoStep() public {
        vm.prank(owner);
        rollup.transferOwnership(alice);
        assertEq(rollup.owner(), owner);
        vm.prank(alice);
        rollup.acceptOwnership();
        assertEq(rollup.owner(), alice);
    }

    function test_revertBatches_dropsOnlyUnfinalized() public {
        _ready();
        _prove(_pv(1, keccak256("p1"), 0));
        vm.warp(vm.getBlockTimestamp() + DELAY);
        rollup.finalizeBatches(1);
        _submit(4, 4, 2, 0, DATA);
        _prove(_pv(2, keccak256("p2"), 0));
        _submit(5, 5, 2, 0, DATA);

        vm.startPrank(owner);
        vm.expectRevert(RollupCore.BadRevertTarget.selector);
        rollup.revertBatches(0); // below finalized
        vm.expectRevert(RollupCore.BadRevertTarget.selector);
        rollup.revertBatches(3); // nothing above
        rollup.revertBatches(1);
        vm.stopPrank();

        assertEq(rollup.lastSubmitted(), 1);
        assertEq(rollup.lastProven(), 1);
        assertEq(rollup.batch(2).batchHash, bytes32(0));
        assertEq(rollup.batch(3).batchHash, bytes32(0));
        // the chain continues from batch 1
        _submit(4, 4, 2, 0, hex"0bad");
        _prove(_pv(2, keccak256("p2'"), 0));
    }
}
