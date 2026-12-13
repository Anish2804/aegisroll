# AegisRoll protocol overview (DRAFT v0, Phase 0)

Status: draft. Normative sections become binding when the implementing phase starts, and changes after that require a spec PR plus an ADR. The key words MUST / MUST NOT / SHOULD are used as in RFC 2119.

## 1. Conventions
- **Integers** are encoded big-endian, fixed width. There are no varints in consensus encodings.
- **Amounts** are `u128` integer base units (wei for ETH, the token's smallest unit for ERC-20s). The total ETH supply (~1.2×10²⁶ wei) fits in `u128` (max ≈3.4×10³⁸). Arithmetic MUST be checked; overflow is a deterministic failure, never a wrap. Floats MUST NOT appear in protocol code.
- **Addresses** are 20 bytes (Ethereum-style, derived from secp256k1 public keys).
- **Hashes** are 32-byte Keccak-256 (ADR-0005).
- **Determinism:** consensus code MUST NOT depend on hash-map iteration order, wall-clock time, floating point, platform word size, thread scheduling or locale. Time enters the STF only through block headers.
- **Versioning:** every consensus encoding starts with a 1-byte version. Decoders MUST reject unknown versions and any non-canonical encoding (trailing bytes, non-minimal lengths, out-of-range enum tags).

## 2. Hashing and domain separation
`domain_hash(tag, data) = keccak256(keccak256(tag) ‖ data)` (ADR-0009). Tags are ASCII constants:

| Tag | Use |
|---|---|
| `AEGIS/v1/state-key` | state-tree key derivation |
| `AEGIS/v1/state-leaf` | state-tree leaf hashing |
| `AEGIS/v1/state-node` | state-tree internal nodes |
| `AEGIS/v1/tx-root` | binary Merkle tree over tx hashes |
| `AEGIS/v1/withdrawal` | withdrawal leaf hashing |
| `AEGIS/v1/withdrawal-node` | withdrawals-tree internal nodes (ADR-0023) |
| `AEGIS/v1/l1-queue` | L1 message queue hash chain |
| `AEGIS/v1/block` | L2 block header hash |
| `AEGIS/v1/batch` | batch header hash |
| `AEGIS/v1/zk-hello` | Phase 0 toolchain smoke test only |

User-signed transactions and preconfirmations use EIP-712 (§4), not `domain_hash`.

## 3. Identifiers
- `l1ChainId`: 31337 (Anvil) or 11155111 (Sepolia).
- `rollupId`: a `uint64` fixed at RollupCore deployment; together with the RollupCore address it identifies a rollup instance.
- Assets: `AssetId = u32`; `0` = native ETH; `1..` = allowlisted bridged ERC-20s, registered on L1 through governance.

## 4. EIP-712 domain
```
EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)
name = "AegisRoll", version = "1", chainId = l1ChainId, verifyingContract = RollupCore address
```
Rationale: wallets enforce that the domain `chainId` matches the connected chain. Using the **L1** chain id with the RollupCore address as `verifyingContract` lets users sign L2 transactions while connected to Sepolia, and still separates domains per rollup instance and per L1. Confirmed against Foundry's EIP-712 signer (Phase 1). `rollupId` is not part of the domain: the RollupCore address already identifies the instance.

## 5. Components and the transaction lifecycle
`submitted → mempool admitted → PRECONFIRMED (leader-signed receipt) → soft (in an L2 block, gossiped) → posted (batch data on L1) → proven (proof verified on L1) → FINALIZED (after the safety delay) → withdrawal claimable`.
Only L1-accepted batches define the canonical chain. Soft blocks may be reorged until posted. Posted-but-unproven batches can't be finalized. Each stage's guarantee is spelled out in `preconf.md` and in the UI copy.

## 6. Specs index
`tx-format.md` · `stf.md` · `state-tree.md` · `storage.md` · `batch-format.md` · `public-values.md` · `l1-contracts.md` · `preconf.md` · `p2p.md`
