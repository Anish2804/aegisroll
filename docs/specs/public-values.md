# Public values: the L1 ↔ guest interface (L1 side implemented in Phase 2; guest side bit-exact in Phase 4)

The guest commits `abi.encode(PublicValues)`; RollupCore decodes the same struct, and the SP1 verifier checks the proof against `sha256(publicValuesBytes)`-style digests per SP1's verifier interface (confirmed in Phase 4).

```solidity
struct PublicValues {
    uint32  version;              // = 1
    uint64  l1ChainId;            // L1 checks: == block.chainid
    uint64  rollupId;             // L1 checks: == RollupCore.rollupId
    uint64  batchNumber;          // L1 checks: == lastProven + 1, batch was submitted
    bytes32 prevBatchHash;        // L1 checks: == stored hash of batch N-1
    bytes32 preStateRoot;         // L1 checks: == finalized/proven root of batch N-1
    bytes32 postStateRoot;        // new root; stored by L1
    bytes32 batchDataCommitment;  // L1 checks: == commitment stored at submitBatch
    bytes32 txRoot;               // L1 checks: == header.txRoot stored at submitBatch (preconf slashing)
    uint64  l2BlockStart;         // L1 checks: == previous batch's l2BlockEnd + 1
    uint64  l2BlockEnd;           // L1 checks: == value committed at submitBatch
    uint64  l1QueueIndexStart;    // L1 checks: == previous batch's l1QueueIndexEnd
    uint64  l1QueueIndexEnd;      // L1 checks: == value committed at submitBatch (<= L1Inbox.length there)
    bytes32 l1QueueHashStart;     // L1 checks: == L1Inbox.hashAt(l1QueueIndexStart)
    bytes32 l1QueueHashEnd;       // L1 checks: == L1Inbox.hashAt(l1QueueIndexEnd)
    bytes32 withdrawalsRoot;      // stored for L1Vault claims (tree: l1-contracts.md §2)
}
```

Rules:
1. RollupCore MUST check every field marked "L1 checks" and MUST NOT trust any unbound field.
2. The program verification key is pinned in RollupCore and changes only through the timelock (TRUST_MODEL.md).
3. The L1 queue hash chain is `h_{i+1} = domain_hash(l1-queue, h_i ‖ messageHash_i)` with `h_0 = EMPTY`. L1Inbox stores the `h_i` checkpoints so that L1 can check both ends.
4. Forced-inclusion enforcement (Phase 6): checked at `submitBatch`, which fixes `l1QueueIndexEnd` (ADR-0022). If the queue holds a message enqueued more than `FORCED_INCLUSION_DELAY` L1 blocks earlier (`L1Inbox.enqueuedAt`), the batch's `l1QueueIndexEnd` MUST be beyond it.
5. The encoding is `abi.encode` of the struct: exactly 16 words (512 bytes). RollupCore rejects any other length.
6. `postStateRoot` MUST be non-zero.
