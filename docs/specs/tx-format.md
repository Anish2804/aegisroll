# Transaction format (DRAFT v0, finalized at the start of Phase 1)

## 1. Types
| Tag | Type | Origin | Signed by |
|---|---|---|---|
| 0x01 | `Transfer { to, asset, amount }` | L2 user | EIP-712, sender |
| 0x02 | `Swap { poolId, assetIn, amountIn, minAmountOut }` | L2 user | EIP-712, sender |
| 0x03 | `Withdraw { l1Recipient, asset, amount }` | L2 user | EIP-712, sender |
| 0x10 | `Deposit { l1Sender, l2Recipient, asset, amount, queueIndex }` | L1 queue | none (authenticated by the L1 queue hash chain) |
| 0x11 | `ForcedTx { queueIndex, signedTx }` | L1 queue | contains a user-signed 0x01–0x03 tx |

Common user-tx fields: `version u8`, `type u8`, `nonce u64`, `maxFeePerTx u128`, `priorityFee u128`, `deadline u64` (L2 timestamp, seconds), `signature (r, s, v)`.

## 2. Canonical encoding
Fixed-layout, big-endian, version-prefixed (protocol.md §1). Amounts are 16 bytes and addresses 20 bytes. A decoder MUST reject: unknown version/type, wrong length, trailing bytes, `s > secp256k1n/2` (low-s rule), `v ∉ {27, 28}`, and a zero `to`/`l1Recipient` where the type forbids it. `txHash = keccak256(canonical_bytes_including_signature)`.

## 3. Signing (EIP-712)
Typed structs `Transfer`, `Swap`, `Withdraw` under the domain in protocol.md §4. The sender is the address recovered from the signature (no `from` field, so it can't contradict the signature). Signature verification happens in the node **and inside the zkVM guest**.

## 4. Fees
`fee = min(maxFeePerTx, baseFee + priorityFee)`, paid in ETH (asset 0). `baseFee` is a per-block header parameter (an adjustment rule is defined in Phase 3). The base fee is burned (credited to an unspendable sink leaf, keeping L2 liabilities accountable for the vault solvency invariant); the priority fee goes to the block's leader.

## 5. Validity and failure rule (deterministic)
1. **Batch-invalid** (the guest panics, so no proof can exist and the sequencer is at fault): undecodable/non-canonical bytes, bad or high-s signature, a nonce ≠ the account nonce, the fee not payable, the deadline passed at block timestamp, or block/batch structural errors.
2. **Included-but-failed** (nonce incremented, fee charged, no other effect, receipt status = failure code): insufficient balance for the amount, swap `minAmountOut` not met, arithmetic overflow in the amount, unknown asset/pool.
3. **L1-queue messages are never batch-invalid**, because the sequencer cannot refuse them. A `ForcedTx` that fails rule 1 checks is consumed with a failure receipt and **no** state change or fee. A `Deposit` to an unknown asset is consumed and credited to a refundable-on-L1 record (refund path specified in Phase 2).

Failure codes: `u16`, enumerated in Phase 1 and shared by the node, guest and UI.

## 6. Mempool limits (spam resistance; parameters in Phase 3)
Max tx size, per-account pending cap, a nonce window, a minimum priority fee, and replacement only with a ≥10% fee bump.
