# Blocks and batches (DRAFT v0, finalized in Phase 3)

## 1. L2 block header
`version u8 · number u64 · parentHash B256 · timestamp u64 · preStateRoot B256 · postStateRoot B256 · txRoot B256 · l1QueueConsumedTo u64 · baseFee u128 · leader address · leaderSignature (EIP-712 "BlockHeader")`.
`blockHash = domain_hash(block, canonical header without signature)`. Default block time is 1 s (configurable down to 250 ms).

## 2. Batch
A contiguous range of L2 blocks `[l2BlockStart, l2BlockEnd]`.
Header: `version u8 · batchNumber u64 · prevBatchHash B256 · l2BlockStart u64 · l2BlockEnd u64 · txRoot B256 · dataCommitment B256`.
- `txRoot`: a binary Merkle tree (`domain_hash(tx-root, …)`) over the tx hashes of all txs in the batch in execution order, padded with `EMPTY` to a power of two. Positional preconf promises are checked against it (preconf.md).
- `batchHash = domain_hash(batch, canonical header)`.

## 3. Data availability
- **v1 (calldata):** `batchData = canonical encoding of all blocks (headers + txs)`; `dataCommitment = keccak256(batchData as posted)`. L1 computes it from calldata in `submitBatch` and stores it. The guest recomputes it from its input, so the proof is bound to the exact posted bytes.
- **Compression:** candidates are none, zstd, brotli and lz4, chosen in Phase 3 by an ADR that weighs L1 calldata gas saved against guest decompression cycles (the guest must decompress what was posted). Until then, v1 is uncompressed.
- **Stretch (EIP-4844 blobs):** commitment via versioned hash plus a point-evaluation binding; blobs expire after about 18 days, so derivation needs archival. Separate ADR.

## 4. Withdrawals
Each successful `Withdraw` appends a leaf `domain_hash(withdrawal, batchNumber ‖ index ‖ l1Recipient ‖ asset ‖ amount)` to the batch's withdrawals tree; its root goes into the public values. L1Vault claims require a Merkle proof against a finalized batch's `withdrawalsRoot`, with each `(batchNumber, index)` claimable once.
