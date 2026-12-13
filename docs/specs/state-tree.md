# Authenticated state tree (DRAFT v0; final design by ADR in Phase 1)

## 1. Candidate designs (ADR in Phase 1)
- **(a) Path-compressed sparse Merkle tree** (Jellyfish-style) keyed by 256-bit hashed keys. Native exclusion proofs (needed by the escape hatch), no account-id allocation state, and a deterministic root independent of insertion order. *Current preference.*
- **(b) Indexed incremental Merkle tree** with an address→index map: shallower proofs, but it needs a separate authenticated map for exclusion and has order-dependent indices.

## 2. Key space (one leaf per field, for fine-grained conflicts in Block-STM)
| Leaf | Key | Value (canonical, fixed width) |
|---|---|---|
| Account nonce | `domain_hash(state-key, 0x01 ‖ address)` | `u64` |
| Balance | `domain_hash(state-key, 0x02 ‖ address ‖ assetId)` | `u128` |
| AMM pool | `domain_hash(state-key, 0x03 ‖ poolId)` | `(assetA u32, assetB u32, reserveA u128, reserveB u128, totalShares u128)` |
| Globals | `domain_hash(state-key, 0x04 ‖ id)` | e.g. fee sink balance, withdrawal counter, L1 queue index |

Absent keys equal the zero value. A leaf whose value becomes zero is **deleted**, so the root depends only on the logical state.

## 3. Hashing
- `leafHash = domain_hash(state-leaf, key ‖ value)`
- `nodeHash = domain_hash(state-node, left ‖ right)`
- `EMPTY = 0x00…00` (32 zero bytes) for empty subtrees. Path compression collapses single-leaf subtrees, and the proof format records the compressed depth.

## 4. Operations and proofs
- Batched update `apply(sorted_unique_updates) → newRoot`, sorted by key bytes for determinism.
- Multiproof for a key set: deduplicated sibling hashes plus leaf data, enough for the guest to verify every read against `preStateRoot` and recompute `postStateRoot` after its writes.
- Inclusion and exclusion proofs for single keys, verifiable in Solidity (escape hatch).

## 5. Testing requirements
Differential test against a naive reference (a full 256-level tree over an ordered map): ≥1,000,000 random operations in CI, 0 root mismatches. Proptests for order independence and delete-equals-never-inserted; multiproof soundness (a tampered sibling must fail).
