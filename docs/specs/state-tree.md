# Authenticated state tree (v1, normative since Phase 1; implemented in `aegis-state`, ADR-0017)

## 1. Definition
A path-compressed sparse Merkle tree over 256-bit keys (bit 0 = most significant bit of byte 0; 0 = left). For a key-value set `S` at depth `d`:
- `root(∅, d) = EMPTY`
- `root({(k, v)}, d) = leafHash(k, v)`: a lone key sits at the shallowest depth where it is alone, so a leaf's hash does not depend on its depth.
- otherwise `nodeHash(root(S₀, d+1), root(S₁, d+1))`, split on bit `d`.

The root therefore depends only on the set, not on insertion order or batching (property-tested). An internal node never has two empty children, nor an empty child next to a leaf (that pair collapses to the leaf). Values are 1–256 bytes. A logical zero value is a **deletion**.

## 2. Key space (one leaf per field, for fine-grained conflicts in Block-STM)
| Leaf | Key | Value (canonical, fixed width) |
|---|---|---|
| Account nonce | `domain_hash(state-key, 0x01 ‖ address)` | `u64` (all integers big-endian, fixed width) |
| Balance | `domain_hash(state-key, 0x02 ‖ address ‖ assetId u32)` | `u128` |
| AMM pool | `domain_hash(state-key, 0x03 ‖ poolId u32)` | `assetA u32 · assetB u32 · reserveA u128 · reserveB u128 · totalShares u128` (56 bytes, `assetA < assetB`) |
| Globals | `domain_hash(state-key, 0x04 ‖ id u32)` | 1 = fee sink `u128`, 2 = next L1 queue index `u64`, 3 = L1 queue hash `B256` |
| Asset registry | `domain_hash(state-key, 0x05 ‖ assetId)` | L1 token address (20 bytes); ETH (0) is implicit |

Absent keys equal the zero value. A leaf whose value becomes zero is **deleted**, so the root depends only on the logical state.

## 3. Hashing
- `leafHash = domain_hash("AEGIS/v1/state-leaf", key ‖ value)`
- `nodeHash = domain_hash("AEGIS/v1/state-node", left ‖ right)`
- `EMPTY = 0x00…00`

Nodes are stored content-addressed (`hash → node`). Because every node hash commits to all keys below it, a hash occurs at most once in any single version.

## 4. Operations and proofs
- **Batched update** `apply(root, updates) → (newRoot, newNodes, staleNodes)`. Updates must be strictly ascending by key, which also rules out duplicates. Only touched paths are rewritten. One implementation serves both the node (full store) and the zkVM guest (partial store from a multiproof).
- **Multiproof** for a sorted key set: the pre-order walk restricted to those keys' paths. Items:
  - `Branch`: an internal node on a proven path.
  - `Empty`.
  - `Leaf{key,value}`.
  - `Node{left,right}`: an off-path internal node, expanded one level.

  Off-path children are always given as preimages (`Empty`/`Leaf`/`Node`), never as a bare hash. That lets a deletion collapse `(empty, sibling)` without trusting the prover about what the sibling is, at a cost of 64 instead of 32 bytes per off-path sibling. Every item is a hash preimage, so a proof that reproduces the root is the real tree, up to Keccak collisions. The verifier also rejects trailing items, a branch below depth 256, a branch with two empty children, and a keyed leaf off its path.
- **Guest equivalence:** `verify` yields the read values and a partial store. `apply` over that store gives the same root as over the full store; writes outside the revealed paths fail with `MissingNode`, they never guess. Tested on every 4th batch of the differential run.
- **Single-key inclusion/exclusion** is a multiproof with one key. A Solidity verifier (escape hatch) follows in Phase 2/7, and a canonical byte encoding of proofs in Phase 4 (guest input).
- **Pruning:** `staleNodes` lists the replaced nodes. Removing them and then inserting `newNodes` keeps exactly the reachable set (asserted in tests). Persisted multi-version retention (snapshots, pruning windows) is decided in Phase 1 step 4: a node can reappear in a later version, so deletion needs version-aware bookkeeping, not "delete stale".

## 5. Testing (implemented)
- **Differential** against `reference::root` (the recursive definition in §1 over a `BTreeMap`). CI runs 1,000,000 operations per run (fresh seed = run id, logged), batches of up to 256, and compares the root after **every** batch. Keys come from a bounded universe: 70% uniform, 30% derived by a one-bit flip (shared prefixes, occasionally 200+-deep chains). Also checked: guest-path equivalence, store hygiene (reachable nodes == stored nodes) and point reads.
- **Proptest:** history independence (batching and junk inserted then deleted → same root as one batch and as the reference).
- **Proof soundness:** every single-item tamper or drop is rejected, as are trailing items, a wrong key set and a wrong root. Unproven writes fail or match the full-store result.
- **Edge:** two keys differing only in bit 255 (a 256-node chain); deletion collapses it from the proof alone.
