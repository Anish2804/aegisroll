# L1 contracts v1 (normative from Phase 2)

Solidity 0.8.28, Foundry, OpenZeppelin v5.7.0. Testnet only: Anvil (31337) and Sepolia (11155111). Contracts are **not upgradeable** (no proxies, ADR-0021). The privileged powers are parameter changes, verifier/vkey rotation, sequencer allowlisting, pausing, and reverting *unfinalized* batches. Each one is listed in `TRUST_MODEL.md`.

| Contract | File | Role |
|---|---|---|
| `L1Inbox` | `src/bridge/L1Inbox.sol` | the L1 → L2 message queue as a hash chain with a checkpoint per message |
| `L1Vault` | `src/bridge/L1Vault.sol` | custody of ETH and allowlisted ERC-20s; deposits; withdrawal claims (claim-once bitmap) |
| `RollupCore` | `src/core/RollupCore.sol` | batch commitments (calldata DA), proof acceptance, finalization |
| governance | OZ `TimelockController` (owner of all three) + a council address (guardian) | ADR-0021 |
| `TestOnlyFakeVerifier` | `test/mocks/` | **test-only** verifier; refuses deployment on any chain except 31337 |

Deployment order (addresses are predictable): `L1Inbox(vault = predicted)` → `RollupCore(inbox, …)` → `L1Vault(inbox, rollup, assets)`. The vault constructor checks `inbox.vault() == address(this)`.

## 1. L1Inbox
- **Message encoding** is bit-identical to `aegis_types::L1Message::encode` (big-endian, fixed width, which is what `abi.encodePacked` produces for `uintN`/`address`):
  - Deposit: `0x01 · 0x10 · queueIndex u64 · l1Sender (20) · l2Recipient (20) · asset u32 · amount u128` (70 bytes)
  - ForcedTx: `0x01 · 0x11 · queueIndex u64 · l1Sender (20) · len u16 · rawTx` (`len ≤ 1024`)
- **Hash chain:** `hashAt(0) = 0`; `hashAt(i+1) = domainHash("AEGIS/v1/l1-queue", hashAt(i) ‖ keccak256(encode(msg_i)))`. This is the same chain the STF keeps in `L1_QUEUE_HASH`. Every checkpoint `hashAt(0..=length)` is stored, so RollupCore can check both ends of any range.
- `enqueuedAt(i)`: the L1 block number of message `i`, stored for Phase 6 forced-inclusion enforcement (not enforced in v1).
- `enqueueDeposit(...)`: only `vault`. `enqueueForcedTx(rawTx)`: anyone, `l1Sender = msg.sender`, `rawTx.length ≤ 1024`. Forced txs can never be paused.
- Event `MessageEnqueued(uint64 indexed index, bytes32 queueHash, bytes message)` carries the full encoding, so derivation (Phase 3) can rebuild the queue from logs alone.

## 2. Withdrawals tree
- Leaf `i` of batch `n`: `domainHash("AEGIS/v1/withdrawal", n u64 ‖ i u64 ‖ l1Recipient (20) ‖ asset u32 ‖ amount u128)`. Withdrawals are numbered in execution order across all blocks of the batch, refunds of failed deposits included.
- Tree: leaves padded with `EMPTY` (= 0) to the next power of two. An internal node is `domainHash("AEGIS/v1/withdrawal-node", left ‖ right)`. The root of zero leaves is `EMPTY`; the root of one leaf is the leaf itself.
- Proof: the siblings from the leaf up. Bit `k` of `i` selects the side at level `k`. A verifier MUST require `i < 2^len(proof)`, so a different proof length can't reuse an index. Leaf and node tags differ, so no node can pass as a leaf.
- Reference implementation: `aegis_types::withdrawal`; cross-language vectors live in `contracts/test/fixtures/vectors.json`.

## 3. L1Vault
- `depositETH(l2Recipient)` (payable) and `depositERC20(asset, l2Recipient, amount)`. Rules: `l2Recipient ≠ 0`, amount > 0, amount ≤ `type(uint128).max`, the asset is registered, and deposits are not paused. For ERC-20s the credited amount is the **balance delta actually received** (fee-on-transfer safe; rebasing tokens are unsupported). The vault then calls `inbox.enqueueDeposit(msg.sender, l2Recipient, asset, received)`.
- **Asset registry:** fixed at construction and identical to the L2 genesis registry (`0` = ETH is implicit). There is no runtime registration in v1: the L2 registry is genesis-only, and a deposit of an asset unknown on L2 is refunded (STF status 32).
- `claimWithdrawal(batch, index, recipient, asset, amount, proof)`: permissionless (relayable; funds always go to `recipient`). It requires `batch ≤ rollup.lastFinalized()`, a valid proof against `rollup.withdrawalsRoot(batch)`, and the `(batch, index)` bit unset. The bit is set **before** the transfer (CEI, plus a reentrancy guard). Claims cannot be paused.

## 4. RollupCore
**Batch header** (draft, finalized in Phase 3):
`version u8 (=1) · batchNumber u64 · prevBatchHash B256 · l2BlockStart u64 · l2BlockEnd u64 · l1QueueIndexEnd u64 · txRoot B256 · dataCommitment B256`, `batchHash = domainHash("AEGIS/v1/batch", packed header)`.
Genesis (batch 0): all fields zero except `version`; `stateRoot = genesisStateRoot` (constructor). Batch 0 is proven and finalized at deployment.

**`submitBatch(l2BlockStart, l2BlockEnd, l1QueueIndexEnd, txRoot, batchData)`**, allowlisted sequencer:
- `msg.sender == tx.origin`, so `batchData` is part of the L1 transaction's calldata (calldata DA). A contract caller could pass bytes that never appear in any transaction input.
- `batchNumber = lastSubmitted + 1`; `prevBatchHash = batchHash(lastSubmitted)`; `l2BlockStart == prev.l2BlockEnd + 1`; `l2BlockEnd ≥ l2BlockStart`; `prev.l1QueueIndexEnd ≤ l1QueueIndexEnd ≤ inbox.length()`; `batchData` non-empty; `dataCommitment = keccak256(batchData)`.
- It stores the header fields and `batchHash`, and emits `BatchSubmitted(batchNumber, batchHash, dataCommitment)`.

**`proveBatch(publicValues, proof)`**, permissionless: it decodes `PublicValues` (public-values.md) and requires:
`version == 1`, `l1ChainId == block.chainid`, `rollupId == rollupId`, `batchNumber == lastProven + 1 ≤ lastSubmitted`, `prevBatchHash == batchHash(n−1)`, `preStateRoot == stateRoot(n−1)`, `batchDataCommitment`, `txRoot`, `l2BlockStart`, `l2BlockEnd` and `l1QueueIndexEnd` equal to the values committed at submit, `l1QueueIndexStart == l1QueueIndexEnd(n−1)`, `l1QueueHashStart == inbox.hashAt(start)`, `l1QueueHashEnd == inbox.hashAt(end)`.
It then calls `verifier.verifyProof(programVKey, publicValues, proof)` (reverts on failure), stores `postStateRoot`, `withdrawalsRoot` and `provenAt = block.timestamp`, and emits `BatchProven`.

**`finalizeBatches(maxCount)`**, permissionless: advances `lastFinalized` over proven batches whose `provenAt + finalizationDelay ≤ block.timestamp`. It reverts while finalization is paused.

**Governance:**
- owner (timelock): `setVerifier`, `setProgramVKey`, `setSequencer`, `setFinalizationDelay` (≤ 7 days), `setGuardian`, `revertBatches(toBatch)` (only `toBatch ≥ lastFinalized`; drops unfinalized submitted/proven batches above it)
- guardian (council): `setFinalizationPaused`

The finalization delay is the window in which the guardian can stop a wrongly proven root (a soundness bug) from becoming claimable, and the timelock can then revert it.

## 5. Not in v1
Forced-inclusion deadline enforcement, the escape hatch and sequencer staking/rotation (Phase 6); the bit-exact public-values commitment and the real SP1 verifier address (Phase 4, ADR-0007); blob DA (stretch).
