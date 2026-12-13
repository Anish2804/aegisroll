# Preconfirmations, leader schedule and slashing (DRAFT v0, Phase 6)

## 1. Leader schedule
- Epochs of `E` slots; slot length = block time. The schedule for epoch `e+2` is derived at the start of epoch `e` from the SequencerRegistry's active set (stake-weighted) and a seed. *Proposed seed:* `block.prevrandao` sampled at the epoch boundary on L1. **Limit:** L1 proposers can bias it (withhold a block), as recorded in assumption A2; impact is limited to schedule skew among already-staked sequencers.
- The schedule is published (L1 event + RPC) so wallets and relayers know the leaders `N` slots ahead and can route transactions to them.

## 2. Preconfirmation
EIP-712 struct signed by the leader's registered key (ADR-0012: a per-epoch session key authorized by the identity key):
`Preconf(bytes32 txHash, uint64 slot, uint64 l2BlockNumber, uint32 txIndex, uint64 rollupId)`.
Meaning: "the tx with this hash will be at position `txIndex` of L2 block `l2BlockNumber` in slot `slot`". It promises **position**, not execution success.

## 3. Objectively L1-verifiable violations (slashable)
1. **Equivocation:** two valid signatures by the same leader for the same `(slot, l2BlockNumber, txIndex)` with different `txHash`, or two different signed block headers for the same `(slot, number)`.
2. **Broken positional promise:** a valid preconf for `(l2BlockNumber, txIndex)` plus a Merkle proof that the posted batch containing `l2BlockNumber` has a different tx at that position (verified against `txRoot` stored at `submitBatch`).

Evidence expires after `EVIDENCE_WINDOW` L1 blocks. Each `(leader, slot, position)` can be slashed at most once. The reporter gets a fraction of the slashed stake.

## 4. Not slashable (handled by rotation and reputation)
Lateness, missed slots, liveness failures, censorship, and refusing to preconfirm. Users have forced inclusion and the escape hatch for these.

## 5. Honest-leader protection
A leader that signs at most one preconf per position, and posts exactly what it promised, cannot be slashed: evidence must carry the leader's own signatures over conflicting data. The node enforces this with a **persisted signing guard**: an fsync'd record of `(slot, position) → txHash` written *before* the signature is released, so a crash and restart can't lead to accidental equivocation. Property test: ≥100,000 randomized forged-evidence attempts, 0 slashes of an honest leader.
