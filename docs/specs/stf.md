# State-transition function (v1, normative since Phase 1; implemented in `aegis-stf`)

The STF is one pure function, used unchanged by the node and the SP1 guest:
`execute_block(preState, BlockContext, items) → (receipts, withdrawals, sortedWrites) | BlockInvalid`.
Applying `sortedWrites` to the tree gives the post-state root.

## 1. Inputs
- `BlockContext` (from the block header, batch-format.md): `number`, `timestamp` (the only time source), `baseFee` (per tx, wei), `leader` (receives tips), and the EIP-712 `domain`.
- `items` in order: `Tx(SignedTx)` (sequenced) or `L1(L1Message)` (the next message from the L1 queue).

## 2. User tx (sequenced, or the inner tx of a ForcedTx)
1. **Admission:** all checks happen before any write, and a failure is a *Reject*.
   - The signature recovers a `sender` under the domain (canonical form was enforced at decode).
   - `nonce == state.nonce(sender)`, and `nonce + 1` does not overflow.
   - `timestamp ≤ deadline`.
   - `maxFee ≥ baseFee`.
   - `fee = min(maxFee, baseFee +sat priorityFee)` and `ETH(sender) ≥ fee`.
2. **Charge (persists):**
   - `ETH(sender) −= fee`, `nonce += 1`
   - `FEE_SINK += baseFee` (burn)
   - `ETH(leader) += fee − baseFee`
3. **Effect,** in a scratch layer. On any failure status it is discarded, so only the charge remains.
   - **Transfer:** the asset must be registered; then debit the sender, and credit `to` *after* the debit, so a self-transfer is a no-op.
   - **Swap:** the pool must exist; `amountIn > 0`; `assetIn` must be one of the pool's assets; the sender's balance must cover it. Then `out = swap_out(amountIn, rIn, rOut, 30 bps)`, which must satisfy `out > 0` and `out ≥ minAmountOut`. Reserves update, `rIn` checked.
   - **Withdraw:** the asset must be registered; `amount > 0`; the balance must cover it. The amount is burned on L2 and a `Withdrawal{l1Recipient, asset, amount}` is appended.

A *Reject* of a **sequenced** tx makes the whole block invalid (`InvalidTx(index, reason)`). The sequencer is at fault and no proof can exist.

## 3. L1 messages (never block-invalid, except out of order)
- `queueIndex` MUST equal the global `L1_QUEUE_INDEX`; otherwise the block is invalid (`QueueOrder`).
- **Always** (even if the message then fails): `L1_QUEUE_HASH = domain_hash("AEGIS/v1/l1-queue", L1_QUEUE_HASH ‖ keccak256(message encoding))` and `L1_QUEUE_INDEX += 1`. Both start at zero (absent).
- **Deposit:** if the asset is registered and the credit does not overflow, credit `l2Recipient`. Otherwise the deposit is **refunded**: a `Withdrawal{l1Sender, asset, amount}` is appended (status 32/33), so the L1 sender claims it back through the normal withdrawal path.
- **ForcedTx:** if the raw bytes don't decode to a canonical user tx → status 16. Otherwise it runs as §2, except that a Reject consumes the message with status 17–20 and **no** state change and no fee.

## 4. Receipt status codes (`u16`, shared by node, guest and UI)
| Code | Meaning | State effect |
|---|---|---|
| 0 | Success | full |
| 1 | InsufficientBalance | fee + nonce only |
| 2 | UnknownAsset | fee + nonce only |
| 3 | UnknownPool | fee + nonce only |
| 4 | AssetNotInPool | fee + nonce only |
| 5 | SlippageExceeded (or zero output) | fee + nonce only |
| 6 | Overflow | fee + nonce only |
| 7 | ZeroAmount (swap, withdraw) | fee + nonce only |
| 16 | ForcedDecode | queue advance only |
| 17 | ForcedSignature | queue advance only |
| 18 | ForcedNonce | queue advance only |
| 19 | ForcedFee (below base fee, or unpayable) | queue advance only |
| 20 | ForcedDeadline | queue advance only |
| 32 | DepositUnknownAssetRefunded | queue advance + refund withdrawal |
| 33 | DepositOverflowRefunded | queue advance + refund withdrawal |

## 5. Invariants (tested)
- **Determinism:** same inputs → same outputs and root. A block executed whole gives the same root as its items executed as consecutive single-item blocks with the same context.
- **Conservation, per asset:** L2 holdings (accounts + leader + pool reserves + fee sink for ETH) + withdrawals = genesis + successful deposits.
- **Guest equivalence:** executing over the partial tree from a multiproof of (reads ∪ writes) gives identical receipts, withdrawals and root (`aegis-stf` randomized test). Reads outside the proof fail with `MissingNode`; they never default to zero.
- **AMM:** `reserveIn·reserveOut` never decreases (`math` proptest).
