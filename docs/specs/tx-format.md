# Transaction format (v1, normative since Phase 1; implemented in `aegis-types`)

## 1. Types
| Tag | Type | Origin | Signed by |
|---|---|---|---|
| 0x01 | `Transfer { to, asset, amount }` | L2 user | EIP-712, sender |
| 0x02 | `Swap { poolId, assetIn, amountIn, minAmountOut }` | L2 user | EIP-712, sender |
| 0x03 | `Withdraw { l1Recipient, asset, amount }` | L2 user | EIP-712, sender |
| 0x10 | `Deposit { l1Sender, l2Recipient, asset, amount, queueIndex }` | L1 queue | none (authenticated by the L1 queue hash chain) |
| 0x11 | `ForcedTx { queueIndex, signedTx }` | L1 queue | contains a user-signed 0x01–0x03 tx |

Common user-tx fields: `version u8`, `type u8`, `nonce u64`, `maxFeePerTx u128`, `priorityFee u128`, `deadline u64` (L2 timestamp, seconds), `signature (r, s, v)`.

## 2. Canonical encoding (user tx, version 1): exactly 155 bytes
| Offset | Size | Field |
|---|---|---|
| 0 | 1 | `version` = 0x01 |
| 1 | 1 | `type` (0x01 Transfer, 0x02 Swap, 0x03 Withdraw) |
| 2 | 8 | `nonce` u64 |
| 10 | 16 | `maxFee` u128 |
| 26 | 16 | `priorityFee` u128 |
| 42 | 8 | `deadline` u64 |
| 50 | 40 | payload: Transfer `to[20] · asset u32 · amount u128`; Swap `pool u32 · assetIn u32 · amountIn u128 · minAmountOut u128`; Withdraw `l1Recipient[20] · asset u32 · amount u128` |
| 90 | 32 | `r` |
| 122 | 32 | `s` |
| 154 | 1 | `v` ∈ {27, 28} |

Decoders MUST reject: unknown version or type, truncation, trailing bytes, a zero `to`/`l1Recipient`, and non-canonical signatures (`v ∉ {27,28}`, `r = 0`, `r ≥ n`, `s = 0`, `s > n/2`). Property test: every accepted encoding re-encodes to the same bytes. `txHash = keccak256(all 155 bytes)`.

L1 messages (version 1): `0x01 · 0x10 · queueIndex u64 · l1Sender[20] · l2Recipient[20] · asset u32 · amount u128` (Deposit), or `0x01 · 0x11 · queueIndex u64 · l1Sender[20] · len u16 · rawTx[len]` with `len ≤ 1024` (ForcedTx). `messageHash = keccak256(encoding)`.

## 3. Signing (EIP-712)
Domain as in protocol.md §4. Type strings (exact):
```
Transfer(uint64 nonce,uint128 maxFee,uint128 priorityFee,uint64 deadline,address to,uint32 asset,uint128 amount)
Swap(uint64 nonce,uint128 maxFee,uint128 priorityFee,uint64 deadline,uint32 pool,uint32 assetIn,uint128 amountIn,uint128 minAmountOut)
Withdraw(uint64 nonce,uint128 maxFee,uint128 priorityFee,uint64 deadline,address l1Recipient,uint32 asset,uint128 amount)
```
The sender is the address recovered from the signature; there is no `from` field. Verified against Foundry (`cast wallet sign --data`) with byte-identical RFC 6979 signatures (test `eip712_signatures_match_foundry`). Signature checks run in the node **and inside the zkVM guest**.

## 4. Fees
`fee = min(maxFeePerTx, baseFee + priorityFee)`, paid in ETH (asset 0). `baseFee` is a per-block header parameter (an adjustment rule is defined in Phase 3). The base fee is burned (credited to an unspendable sink leaf, keeping L2 liabilities accountable for the vault solvency invariant); the priority fee goes to the block's leader.

## 5. Validity and failure rule (deterministic)
1. **Batch-invalid** (the guest panics, so no proof can exist and the sequencer is at fault): undecodable/non-canonical bytes, bad or high-s signature, a nonce ≠ the account nonce, the fee not payable, the deadline passed at block timestamp, or block/batch structural errors.
2. **Included-but-failed** (nonce incremented, fee charged, no other effect, receipt status = failure code): insufficient balance for the amount, swap `minAmountOut` not met, arithmetic overflow in the amount, unknown asset/pool.
3. **L1-queue messages are never batch-invalid**, because the sequencer cannot refuse them. A `ForcedTx` that fails rule 1 checks is consumed with a failure receipt and **no** state change or fee. A `Deposit` to an unknown asset is consumed and credited to a refundable-on-L1 record (refund path specified in Phase 2).

Failure codes: `u16`, enumerated in Phase 1 and shared by the node, guest and UI.

## 6. Mempool limits (spam resistance; parameters in Phase 3)
Max tx size, per-account pending cap, a nonce window, a minimum priority fee, and replacement only with a ≥10% fee bump.
