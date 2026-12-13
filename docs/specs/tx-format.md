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
`fee = min(maxFee, baseFee + priorityFee)` (saturating add), paid in ETH (asset 0). `baseFee` is a per-block header parameter (adjustment rule in Phase 3). The base fee is burned into the `FEE_SINK` global (unspendable, which keeps L2 liabilities accountable for the vault solvency invariant). The rest (`fee − baseFee`) goes to the block's leader.

## 5. Validity and failure rules
Normative in [`stf.md`](stf.md) §2–§4: admission rejects (batch-invalid for sequenced txs), included-but-failed statuses 1–7, forced-tx statuses 16–20, and deposit refunds 32–33 via the withdrawals tree.

## 6. Mempool limits (spam resistance; parameters in Phase 3)
Max tx size, per-account pending cap, a nonce window, a minimum priority fee, and replacement only with a ≥10% fee bump.
