// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {CommonBase} from "forge-std/Base.sol";
import {StdCheats} from "forge-std/StdCheats.sol";
import {StdUtils} from "forge-std/StdUtils.sol";

import {L1Inbox} from "../../src/bridge/L1Inbox.sol";
import {L1Vault} from "../../src/bridge/L1Vault.sol";
import {RollupCore} from "../../src/core/RollupCore.sol";
import {L1Messages} from "../../src/libraries/L1Messages.sol";
import {PublicValues} from "../../src/libraries/PublicValues.sol";
import {Withdrawals} from "../../src/libraries/Withdrawals.sol";
import {TestOnlyFakeVerifier} from "../mocks/TestOnlyFakeVerifier.sol";
import {TestOnlyToken} from "../mocks/TestOnlyToken.sol";
import {Base} from "../utils/Base.sol";
import {MerkleBuilder} from "../utils/MerkleBuilder.sol";

/// @notice Drives the system the way the STF would: withdrawals never exceed what was deposited
///         and not yet withdrawn (L2 conservation). Every withdrawal is claimable; forged and
///         repeated claims must always fail.
contract BridgeHandler is CommonBase, StdCheats, StdUtils {
    bytes32 internal constant QUEUE_TAG = keccak256("AEGIS/v1/l1-queue");

    struct W {
        address recipient;
        uint32 asset;
        uint128 amount;
    }

    L1Inbox internal immutable inbox;
    L1Vault internal immutable vault;
    RollupCore internal immutable rollup;
    TestOnlyFakeVerifier internal immutable verifier;
    TestOnlyToken internal immutable token;
    address internal immutable sequencer;
    address internal immutable owner;
    bytes32 internal immutable vkey;

    address[] internal actors;
    /// L2 funds not yet committed to a withdrawal, per asset (0 ETH, 1 token).
    uint256[2] public available;
    /// ghost queue hash chain
    bytes32 public ghostQueueHash;
    /// withdrawals per batch number
    mapping(uint64 => W[]) internal ws;
    mapping(uint64 => bytes32) public rootAtFinalization;
    uint64 public finalizedSeen;

    uint256 public doubleClaimSuccesses;
    uint256 public forgedClaimSuccesses;
    uint256 public claims;
    uint256 public reverts;

    constructor(
        L1Inbox inbox_,
        L1Vault vault_,
        RollupCore rollup_,
        TestOnlyFakeVerifier verifier_,
        TestOnlyToken token_,
        address sequencer_,
        address owner_,
        bytes32 vkey_
    ) {
        (inbox, vault, rollup, verifier, token, sequencer, owner, vkey) =
        (inbox_, vault_, rollup_, verifier_, token_, sequencer_, owner_, vkey_);
        for (uint256 i; i < 4; ++i) actors.push(address(uint160(0xa11ce + i)));
    }

    function _actor(uint256 s) internal view returns (address) {
        return actors[s % actors.length];
    }

    function _chain(bytes memory m) internal {
        ghostQueueHash = keccak256(abi.encodePacked(QUEUE_TAG, ghostQueueHash, keccak256(m)));
    }

    // ------------------------------------------------------------ L1 -> L2

    function depositETH(uint256 actorSeed, uint256 amount) external {
        address a = _actor(actorSeed);
        amount = bound(amount, 1, 1000 ether);
        vm.deal(a, amount);
        uint64 i = inbox.length();
        vm.prank(a);
        vault.depositETH{value: amount}(a);
        _chain(L1Messages.encodeDeposit(i, a, a, 0, uint128(amount)));
        available[0] += amount;
    }

    function depositToken(uint256 actorSeed, uint256 amount) external {
        address a = _actor(actorSeed);
        amount = bound(amount, 1, 1e30);
        token.mint(a, amount);
        uint64 i = inbox.length();
        vm.startPrank(a);
        token.approve(address(vault), amount);
        vault.depositERC20(1, a, amount);
        vm.stopPrank();
        _chain(L1Messages.encodeDeposit(i, a, a, 1, uint128(amount)));
        available[1] += amount;
    }

    function forcedTx(uint256 actorSeed, uint256 len) external {
        address a = _actor(actorSeed);
        bytes memory raw = new bytes(bound(len, 0, 200));
        uint64 i = inbox.length();
        vm.prank(a);
        inbox.enqueueForcedTx(raw);
        _chain(L1Messages.encodeForcedTx(i, a, raw));
    }

    // ------------------------------------------------------------ batches

    /// Submits and proves the next batch with up to 6 withdrawals funded from `available`.
    function submitAndProve(uint256 seed, uint8 count) external {
        uint64 n = rollup.lastSubmitted() + 1;
        if (rollup.lastProven() != rollup.lastSubmitted()) return; // keep it simple: prove in order
        uint256 k = bound(count, 0, 6);
        bytes32[] memory leaves = new bytes32[](k);
        for (uint256 i; i < k; ++i) {
            seed = uint256(keccak256(abi.encode(seed, i)));
            uint32 asset = uint32(seed & 1);
            uint256 amt = available[asset] == 0 ? 0 : bound(seed >> 8, 1, available[asset]);
            if (amt == 0) {
                asset = 1 - asset;
                amt = available[asset] == 0 ? 0 : bound(seed >> 8, 1, available[asset]);
            }
            if (amt == 0) {
                k = i;
                break;
            }
            available[asset] -= amt;
            W memory w = W(_actor(seed >> 3), asset, uint128(amt));
            ws[n].push(w);
            leaves[i] = Withdrawals.leaf(n, uint64(i), w.recipient, w.asset, w.amount);
        }
        assembly {
            mstore(leaves, k)
        }
        RollupCore.Batch memory last = rollup.batch(n - 1);
        uint64 queueEnd = inbox.length(); // evaluated before the prank (a call would consume it)
        vm.prank(sequencer, sequencer);
        rollup.submitBatch(
            last.l2BlockEnd + 1, last.l2BlockEnd + 1, queueEnd, bytes32(seed), hex"01"
        );

        RollupCore.Batch memory cur = rollup.batch(n);
        bytes memory pv = abi.encode(
            PublicValues.Values({
                version: 1,
                l1ChainId: uint64(block.chainid),
                rollupId: rollup.rollupId(),
                batchNumber: n,
                prevBatchHash: last.batchHash,
                preStateRoot: last.stateRoot,
                postStateRoot: keccak256(abi.encode(n, seed)),
                batchDataCommitment: cur.dataCommitment,
                txRoot: cur.txRoot,
                l2BlockStart: cur.l2BlockStart,
                l2BlockEnd: cur.l2BlockEnd,
                l1QueueIndexStart: last.l1QueueIndexEnd,
                l1QueueIndexEnd: cur.l1QueueIndexEnd,
                l1QueueHashStart: inbox.hashAt(last.l1QueueIndexEnd),
                l1QueueHashEnd: inbox.hashAt(cur.l1QueueIndexEnd),
                withdrawalsRoot: MerkleBuilder.root(Withdrawals.NODE_TAG, leaves)
            })
        );
        rollup.proveBatch(pv, verifier.proofFor(vkey, pv));
    }

    function warpAndFinalize(uint256 dt) external {
        vm.warp(vm.getBlockTimestamp() + bound(dt, 0, 2 hours));
        rollup.finalizeBatches(type(uint64).max);
        for (uint64 n = finalizedSeen + 1; n <= rollup.lastFinalized(); ++n) {
            rootAtFinalization[n] = rollup.withdrawalsRoot(n);
        }
        finalizedSeen = rollup.lastFinalized();
    }

    /// Owner drops unfinalized batches; their withdrawals return to L2 (as the STF would replay).
    function revertUnfinalized() external {
        uint64 f = rollup.lastFinalized();
        uint64 s = rollup.lastSubmitted();
        if (s == f) return;
        vm.prank(owner);
        rollup.revertBatches(f);
        for (uint64 n = f + 1; n <= s; ++n) {
            for (uint256 i; i < ws[n].length; ++i) available[ws[n][i].asset] += ws[n][i].amount;
            delete ws[n];
        }
        ++reverts;
    }

    // ------------------------------------------------------------ claims

    function _leaves(uint64 n) internal view returns (bytes32[] memory l) {
        l = new bytes32[](ws[n].length);
        for (uint256 i; i < l.length; ++i) {
            W memory w = ws[n][i];
            l[i] = Withdrawals.leaf(n, uint64(i), w.recipient, w.asset, w.amount);
        }
    }

    function claim(uint256 batchSeed, uint256 indexSeed) external {
        uint64 f = rollup.lastFinalized();
        if (f == 0) return;
        uint64 n = uint64(bound(batchSeed, 1, f));
        if (ws[n].length == 0) return;
        uint64 i = uint64(bound(indexSeed, 0, ws[n].length - 1));
        W memory w = ws[n][i];
        bytes32[] memory p = MerkleBuilder.proof(Withdrawals.NODE_TAG, _leaves(n), i);
        bool was = vault.isClaimed(n, i);
        try vault.claimWithdrawal(n, i, w.recipient, w.asset, w.amount, p) {
            if (was) ++doubleClaimSuccesses;
            else ++claims;
        } catch {
            // a fresh, valid claim must always succeed
            if (!was) ++forgedClaimSuccesses; // counted as a violation: honest claim failed
        }
    }

    function forgedClaim(uint256 batchSeed, uint256 indexSeed, uint128 bump) external {
        uint64 f = rollup.lastFinalized();
        if (f == 0) return;
        uint64 n = uint64(bound(batchSeed, 1, f));
        if (ws[n].length == 0) return;
        uint64 i = uint64(bound(indexSeed, 0, ws[n].length - 1));
        W memory w = ws[n][i];
        bytes32[] memory p = MerkleBuilder.proof(Withdrawals.NODE_TAG, _leaves(n), i);
        uint128 amt = w.amount + uint128(bound(bump, 1, 1 ether));
        try vault.claimWithdrawal(n, i, w.recipient, w.asset, amt, p) {
            ++forgedClaimSuccesses;
        } catch {}
    }
}

contract BridgeInvariantTest is Base {
    BridgeHandler internal handler;

    function setUp() public override {
        super.setUp();
        handler = new BridgeHandler(inbox, vault, rollup, verifier, token, sequencer, owner, VKEY);
        targetContract(address(handler));
    }

    /// Custody equals deposits minus claims, to the wei (no donations in this model).
    function invariant_vaultSolvent() public view {
        assertEq(address(vault).balance, vault.totalDeposited(0) - vault.totalClaimed(0));
        assertEq(token.balanceOf(address(vault)), vault.totalDeposited(1) - vault.totalClaimed(1));
    }

    function invariant_claimsNeverExceedDeposits() public view {
        assertLe(vault.totalClaimed(0), vault.totalDeposited(0));
        assertLe(vault.totalClaimed(1), vault.totalDeposited(1));
    }

    function invariant_noDoubleOrForgedClaims() public view {
        assertEq(handler.doubleClaimSuccesses(), 0);
        assertEq(handler.forgedClaimSuccesses(), 0);
    }

    function invariant_queueMatchesGhostChain() public view {
        assertEq(inbox.hashAt(inbox.length()), handler.ghostQueueHash());
    }

    function invariant_batchCountersOrdered() public view {
        assertLe(rollup.lastFinalized(), rollup.lastProven());
        assertLe(rollup.lastProven(), rollup.lastSubmitted());
    }

    function invariant_finalizedRootsImmutable() public view {
        for (uint64 n = 1; n <= handler.finalizedSeen(); ++n) {
            assertEq(rollup.withdrawalsRoot(n), handler.rootAtFinalization(n));
        }
    }
}

/// Non-vacuity: the handler paths the invariants rely on really execute.
contract BridgeHandlerSmokeTest is Base {
    function test_handlerPathsExecute() public {
        BridgeHandler h =
            new BridgeHandler(inbox, vault, rollup, verifier, token, sequencer, owner, VKEY);
        h.depositETH(1, 5 ether);
        h.depositToken(2, 7 ether);
        h.submitAndProve(7, 3);
        assertEq(rollup.lastProven(), 1);
        h.warpAndFinalize(2 hours);
        assertEq(rollup.lastFinalized(), 1);
        h.claim(1, 0);
        assertEq(h.claims(), 1);
        h.claim(1, 0); // again: must fail inside the handler
        h.forgedClaim(1, 1, 5);
        assertEq(h.doubleClaimSuccesses() + h.forgedClaimSuccesses(), 0);
        h.submitAndProve(8, 2);
        h.revertUnfinalized();
        assertEq(h.reverts(), 1);
        assertEq(rollup.lastSubmitted(), 1);
    }
}
