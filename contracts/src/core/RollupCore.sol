// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Ownable, Ownable2Step} from "@openzeppelin/contracts/access/Ownable2Step.sol";

import {IL1Inbox} from "../interfaces/IL1Inbox.sol";
import {IRollupCore} from "../interfaces/IRollupCore.sol";
import {ISP1Verifier} from "../interfaces/ISP1Verifier.sol";
import {BatchHeaders} from "../libraries/BatchHeaders.sol";
import {PublicValues} from "../libraries/PublicValues.sol";

/// @title RollupCore
/// @notice Batch commitments with calldata DA, validity-proof acceptance and delayed finalization
///         (docs/specs/l1-contracts.md §4). Batch 0 is the genesis batch, proven and finalized at
///         deployment.
/// @dev Owner = TimelockController. Guardian = council (can only pause finalization).
contract RollupCore is IRollupCore, Ownable2Step {
    struct Batch {
        bytes32 batchHash;
        bytes32 dataCommitment;
        bytes32 txRoot;
        bytes32 stateRoot; // post-state root, set when proven
        bytes32 withdrawalsRoot; // set when proven
        uint64 l2BlockStart;
        uint64 l2BlockEnd;
        uint64 l1QueueIndexEnd;
        uint64 provenAt; // L1 timestamp; 0 = not proven
    }

    /// @notice Upper bound for `finalizationDelay`.
    uint64 public constant MAX_FINALIZATION_DELAY = 7 days;

    uint64 public immutable rollupId;
    IL1Inbox public immutable inbox;

    ISP1Verifier public verifier;
    bytes32 public programVKey;
    address public guardian;
    bool public finalizationPaused;
    uint64 public finalizationDelay;

    uint64 public lastSubmitted;
    uint64 public lastProven;
    /// @inheritdoc IRollupCore
    uint64 public lastFinalized;

    mapping(address => bool) public isSequencer;
    mapping(uint64 => Batch) private _batches;

    event BatchSubmitted(uint64 indexed batchNumber, bytes32 batchHash, bytes32 dataCommitment);
    event BatchProven(uint64 indexed batchNumber, bytes32 postStateRoot, bytes32 withdrawalsRoot);
    event BatchesFinalized(uint64 lastFinalized);
    event BatchesReverted(uint64 toBatch);
    event VerifierSet(address verifier);
    event ProgramVKeySet(bytes32 programVKey);
    event SequencerSet(address sequencer, bool allowed);
    event FinalizationDelaySet(uint64 delay);
    event FinalizationPausedSet(bool paused);
    event GuardianSet(address guardian);

    error ZeroValue();
    error NotSequencer();
    error SenderNotEOA();
    error EmptyBatchData();
    error BadBlockRange();
    error BadQueueRange();
    error BadPublicValue(string field);
    error NothingToProve();
    error FinalizationIsPaused();
    error BatchNotFinalized(uint64 batch);
    error DelayTooLong();
    error OnlyGuardian();
    error BadRevertTarget();

    constructor(
        uint64 rollupId_,
        IL1Inbox inbox_,
        ISP1Verifier verifier_,
        bytes32 programVKey_,
        bytes32 genesisStateRoot,
        uint64 finalizationDelay_,
        address owner_,
        address guardian_,
        address[] memory sequencers
    ) Ownable(owner_) {
        if (
            address(inbox_) == address(0) || address(verifier_) == address(0)
                || programVKey_ == bytes32(0) || genesisStateRoot == bytes32(0)
                || guardian_ == address(0)
        ) revert ZeroValue();
        if (finalizationDelay_ > MAX_FINALIZATION_DELAY) revert DelayTooLong();
        rollupId = rollupId_;
        inbox = inbox_;
        verifier = verifier_;
        programVKey = programVKey_;
        guardian = guardian_;
        finalizationDelay = finalizationDelay_;
        for (uint256 i; i < sequencers.length; ++i) {
            isSequencer[sequencers[i]] = true;
            emit SequencerSet(sequencers[i], true);
        }
        _batches[0] = Batch({
            batchHash: BatchHeaders.hash(0, 0, 0, 0, 0, 0, 0),
            dataCommitment: 0,
            txRoot: 0,
            stateRoot: genesisStateRoot,
            withdrawalsRoot: 0,
            l2BlockStart: 0,
            l2BlockEnd: 0,
            l1QueueIndexEnd: 0,
            // forge-lint: disable-next-line(unsafe-typecast) timestamps fit in 64 bits
            provenAt: uint64(block.timestamp)
        });
        emit VerifierSet(address(verifier_));
        emit ProgramVKeySet(programVKey_);
        emit GuardianSet(guardian_);
        emit FinalizationDelaySet(finalizationDelay_);
    }

    // ------------------------------------------------------------------ batches

    /// @notice Commits the next batch; `batchData` is the DA payload (calldata of this tx).
    function submitBatch(
        uint64 l2BlockStart,
        uint64 l2BlockEnd,
        uint64 l1QueueIndexEnd,
        bytes32 txRoot,
        bytes calldata batchData
    ) external returns (uint64 n) {
        if (!isSequencer[msg.sender]) revert NotSequencer();
        // Not authorization (that is `isSequencer`): only a top-level call guarantees that
        // `batchData` is part of the L1 transaction's input, i.e. available to everyone.
        // forge-lint: disable-next-line(tx-origin)
        if (msg.sender != tx.origin) revert SenderNotEOA();
        if (batchData.length == 0) revert EmptyBatchData();
        Batch storage prev = _batches[lastSubmitted];
        if (l2BlockStart != prev.l2BlockEnd + 1 || l2BlockEnd < l2BlockStart) {
            revert BadBlockRange();
        }
        if (l1QueueIndexEnd < prev.l1QueueIndexEnd || l1QueueIndexEnd > inbox.length()) {
            revert BadQueueRange();
        }
        n = lastSubmitted + 1;
        bytes32 dataCommitment = keccak256(batchData);
        bytes32 batchHash = BatchHeaders.hash(
            n, prev.batchHash, l2BlockStart, l2BlockEnd, l1QueueIndexEnd, txRoot, dataCommitment
        );
        _batches[n] = Batch({
            batchHash: batchHash,
            dataCommitment: dataCommitment,
            txRoot: txRoot,
            stateRoot: 0,
            withdrawalsRoot: 0,
            l2BlockStart: l2BlockStart,
            l2BlockEnd: l2BlockEnd,
            l1QueueIndexEnd: l1QueueIndexEnd,
            provenAt: 0
        });
        lastSubmitted = n;
        emit BatchSubmitted(n, batchHash, dataCommitment);
    }

    /// @notice Accepts a validity proof for batch `lastProven + 1`. Permissionless.
    function proveBatch(bytes calldata publicValues, bytes calldata proof) external {
        PublicValues.Values memory v = PublicValues.decode(publicValues);
        uint64 n = lastProven + 1;
        if (n > lastSubmitted) revert NothingToProve();
        Batch storage prev = _batches[n - 1];
        Batch storage cur = _batches[n];

        if (v.version != PublicValues.VERSION) revert BadPublicValue("version");
        if (v.l1ChainId != block.chainid) revert BadPublicValue("l1ChainId");
        if (v.rollupId != rollupId) revert BadPublicValue("rollupId");
        if (v.batchNumber != n) revert BadPublicValue("batchNumber");
        if (v.prevBatchHash != prev.batchHash) revert BadPublicValue("prevBatchHash");
        if (v.preStateRoot != prev.stateRoot) revert BadPublicValue("preStateRoot");
        if (v.batchDataCommitment != cur.dataCommitment) {
            revert BadPublicValue("batchDataCommitment");
        }
        if (v.txRoot != cur.txRoot) revert BadPublicValue("txRoot");
        if (v.l2BlockStart != cur.l2BlockStart) revert BadPublicValue("l2BlockStart");
        if (v.l2BlockEnd != cur.l2BlockEnd) revert BadPublicValue("l2BlockEnd");
        if (v.l1QueueIndexStart != prev.l1QueueIndexEnd) {
            revert BadPublicValue("l1QueueIndexStart");
        }
        if (v.l1QueueIndexEnd != cur.l1QueueIndexEnd) revert BadPublicValue("l1QueueIndexEnd");
        if (v.l1QueueHashStart != inbox.hashAt(v.l1QueueIndexStart)) {
            revert BadPublicValue("l1QueueHashStart");
        }
        if (v.l1QueueHashEnd != inbox.hashAt(v.l1QueueIndexEnd)) {
            revert BadPublicValue("l1QueueHashEnd");
        }
        if (v.postStateRoot == bytes32(0)) revert BadPublicValue("postStateRoot");

        verifier.verifyProof(programVKey, publicValues, proof); // reverts if invalid

        cur.stateRoot = v.postStateRoot;
        cur.withdrawalsRoot = v.withdrawalsRoot;
        // forge-lint: disable-next-line(unsafe-typecast) timestamps fit in 64 bits
        cur.provenAt = uint64(block.timestamp);
        lastProven = n;
        emit BatchProven(n, v.postStateRoot, v.withdrawalsRoot);
    }

    /// @notice Finalizes up to `maxCount` proven batches whose delay has elapsed. Permissionless.
    function finalizeBatches(uint64 maxCount) external returns (uint64 f) {
        if (finalizationPaused) revert FinalizationIsPaused();
        f = lastFinalized;
        uint64 end = lastProven;
        for (uint64 i = 0; i < maxCount && f < end; ++i) {
            // Delays are hours to days; seconds of proposer skew don't matter.
            // forge-lint: disable-next-line(block-timestamp)
            if (_batches[f + 1].provenAt + finalizationDelay > block.timestamp) break;
            ++f;
        }
        if (f != lastFinalized) {
            lastFinalized = f;
            emit BatchesFinalized(f);
        }
    }

    // ------------------------------------------------------------------ views

    /// @inheritdoc IRollupCore
    function withdrawalsRoot(uint64 n) external view returns (bytes32) {
        if (n > lastFinalized) revert BatchNotFinalized(n);
        return _batches[n].withdrawalsRoot;
    }

    /// @notice Stored data of batch `n` (zeroed if never submitted or reverted).
    function batch(uint64 n) external view returns (Batch memory) {
        return _batches[n];
    }

    /// @notice State root of the latest finalized batch.
    function finalizedStateRoot() external view returns (bytes32) {
        return _batches[lastFinalized].stateRoot;
    }

    // ------------------------------------------------------------------ governance

    function setVerifier(ISP1Verifier verifier_) external onlyOwner {
        if (address(verifier_) == address(0)) revert ZeroValue();
        verifier = verifier_;
        emit VerifierSet(address(verifier_));
    }

    function setProgramVKey(bytes32 vkey) external onlyOwner {
        if (vkey == bytes32(0)) revert ZeroValue();
        programVKey = vkey;
        emit ProgramVKeySet(vkey);
    }

    function setSequencer(address sequencer, bool allowed) external onlyOwner {
        // SequencerSet is emitted right below.
        // forge-lint: disable-next-line(missing-events-access-control)
        isSequencer[sequencer] = allowed;
        emit SequencerSet(sequencer, allowed);
    }

    function setFinalizationDelay(uint64 delay) external onlyOwner {
        if (delay > MAX_FINALIZATION_DELAY) revert DelayTooLong();
        finalizationDelay = delay;
        emit FinalizationDelaySet(delay);
    }

    function setGuardian(address guardian_) external onlyOwner {
        if (guardian_ == address(0)) revert ZeroValue();
        guardian = guardian_;
        emit GuardianSet(guardian_);
    }

    /// @notice Drops every unfinalized batch above `toBatch` (submitted or proven).
    function revertBatches(uint64 toBatch) external onlyOwner {
        if (toBatch < lastFinalized || toBatch >= lastSubmitted) revert BadRevertTarget();
        for (uint64 n = lastSubmitted; n > toBatch; --n) {
            delete _batches[n];
        }
        lastSubmitted = toBatch;
        if (lastProven > toBatch) lastProven = toBatch;
        emit BatchesReverted(toBatch);
    }

    /// @notice Stops (or resumes) finalization. Guardian only; already finalized batches stay
    ///         claimable.
    function setFinalizationPaused(bool paused) external {
        if (msg.sender != guardian) revert OnlyGuardian();
        finalizationPaused = paused;
        emit FinalizationPausedSet(paused);
    }
}
