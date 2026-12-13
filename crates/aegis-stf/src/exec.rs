//! The serial executor (normative: `docs/specs/tx-format.md` §4–5, `docs/specs/stf.md`).
//!
//! Pure and deterministic: inputs are the pre-state, a [`BlockContext`] and the ordered items;
//! no clock, no randomness, no hash-map iteration, checked arithmetic only.

extern crate alloc;
use alloc::vec::Vec;

use aegis_crypto::eip712::Domain;
use aegis_crypto::{Address, B256, DomainTag, domain_hash};
use aegis_state::{NodeSource, Update, UpdateBatch};
use aegis_types::{AssetId, L1Message, NATIVE_ASSET, SignedTx, TxPayload};

use crate::error::{Reject, Status, StfError};
use crate::keys::global;
use crate::math::swap_out;
use crate::state::{Overlay, StateReader, TreeReader};

/// Swap fee in basis points of the input (protocol constant, `docs/specs/stf.md`).
pub const SWAP_FEE_BPS: u16 = 30;
/// L1 queue hash-chain tag.
pub const L1_QUEUE_TAG: DomainTag = DomainTag::new("AEGIS/v1/l1-queue");

/// Per-block parameters that enter the STF (from the block header).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockContext {
    /// L2 block number.
    pub number: u64,
    /// L2 block timestamp (seconds); the only notion of time in the STF.
    pub timestamp: u64,
    /// Base fee per tx (wei), burned to the fee sink.
    pub base_fee: u128,
    /// Block leader; receives priority fees.
    pub leader: Address,
    /// EIP-712 domain for signature recovery.
    pub domain: Domain,
}

/// One ordered block item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockItem {
    /// A sequenced user tx (must be includable, or the block is invalid).
    Tx(SignedTx),
    /// The next L1 queue message (never makes the block invalid).
    L1(L1Message),
}

/// Outcome of one item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt {
    /// Tx hash, or L1 message hash.
    pub item_hash: B256,
    /// Status code.
    pub status: Status,
    /// Fee charged (0 for L1 messages and consumed-invalid forced txs).
    pub fee: u128,
}

/// A value leaving L2 (user withdrawal, or a refunded deposit), to be claimed on L1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Withdrawal {
    /// L1 recipient.
    pub l1_recipient: Address,
    /// Asset.
    pub asset: AssetId,
    /// Amount.
    pub amount: u128,
}

/// Result of executing a block.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockOutput {
    /// One receipt per item, in order.
    pub receipts: Vec<Receipt>,
    /// Withdrawals in order (leaf index assigned at batch level).
    pub withdrawals: Vec<Withdrawal>,
    /// State writes, sorted by key.
    pub updates: Vec<Update>,
}

/// Executes `items` on top of `base`. Errors mean the block is invalid (or the state is
/// unreadable); there is no partial result.
pub fn execute_block<R: StateReader>(
    base: &R,
    ctx: &BlockContext,
    items: &[BlockItem],
) -> Result<BlockOutput, StfError> {
    let mut st = Overlay::new(base);
    let mut out = BlockOutput::default();
    for (i, item) in items.iter().enumerate() {
        let receipt = match item {
            BlockItem::Tx(tx) => exec_user(&mut st, ctx, tx, &mut out.withdrawals)?
                .map_err(|r| StfError::InvalidTx(i, r))?,
            BlockItem::L1(msg) => exec_l1(&mut st, ctx, msg, &mut out.withdrawals)?,
        };
        out.receipts.push(receipt);
    }
    out.updates = st.into_updates()?;
    Ok(out)
}

/// Executes a block against the tree at `root` and computes the post-state.
pub fn apply_block<S: NodeSource>(
    store: &S,
    root: B256,
    ctx: &BlockContext,
    items: &[BlockItem],
) -> Result<(BlockOutput, UpdateBatch), StfError> {
    let out = execute_block(&TreeReader { store, root }, ctx, items)?;
    let batch = aegis_state::apply(store, root, &out.updates)?;
    Ok((out, batch))
}

/// Admission checks plus fee/nonce charge; then the effect. The outer `Result` is a state error,
/// the inner one a rejection (nothing was written).
fn exec_user<R: StateReader>(
    st: &mut Overlay<'_, R>,
    ctx: &BlockContext,
    tx: &SignedTx,
    withdrawals: &mut Vec<Withdrawal>,
) -> Result<Result<Receipt, Reject>, StfError> {
    let c = &tx.tx.common;
    let sender = match tx.sender(&ctx.domain) {
        Ok(a) => a,
        Err(e) => return Ok(Err(Reject::Signature(e))),
    };
    let nonce = st.nonce(&sender)?;
    let next_nonce = match nonce.checked_add(1) {
        Some(n) if c.nonce == nonce => n,
        _ => {
            return Ok(Err(Reject::Nonce {
                expected: nonce,
                got: c.nonce,
            }));
        }
    };
    if ctx.timestamp > c.deadline {
        return Ok(Err(Reject::DeadlineExpired));
    }
    if c.max_fee < ctx.base_fee {
        return Ok(Err(Reject::FeeBelowBase));
    }
    let fee = c.max_fee.min(ctx.base_fee.saturating_add(c.priority_fee));
    let eth = st.balance(&sender, NATIVE_ASSET)?;
    let Some(eth_after) = eth.checked_sub(fee) else {
        return Ok(Err(Reject::FeeUnpayable));
    };

    // Charge: persists even if the effect fails.
    st.set_balance(&sender, NATIVE_ASSET, eth_after);
    st.set_nonce(&sender, next_nonce);
    let sink = st
        .global_u128(global::FEE_SINK)?
        .checked_add(ctx.base_fee)
        .ok_or(StfError::CorruptState("fee sink overflow"))?;
    st.set_global_u128(global::FEE_SINK, sink);
    let tip = fee
        .checked_sub(ctx.base_fee)
        .ok_or(StfError::Internal("fee below base fee"))?;
    let leader = st
        .balance(&ctx.leader, NATIVE_ASSET)?
        .checked_add(tip)
        .ok_or(StfError::CorruptState("leader balance overflow"))?;
    st.set_balance(&ctx.leader, NATIVE_ASSET, leader);
    st.commit();

    let status = effect(st, &sender, &tx.tx.payload, withdrawals)?;
    if status == Status::Success {
        st.commit();
    } else {
        st.discard();
    }
    Ok(Ok(Receipt {
        item_hash: tx.hash(),
        status,
        fee,
    }))
}

/// The tx's effect, written to the scratch layer. Returns the status; the caller commits only
/// on success. A successful withdrawal is appended to `withdrawals`.
fn effect<R: StateReader>(
    st: &mut Overlay<'_, R>,
    sender: &Address,
    payload: &TxPayload,
    withdrawals: &mut Vec<Withdrawal>,
) -> Result<Status, StfError> {
    match *payload {
        TxPayload::Transfer { to, asset, amount } => {
            if !st.asset_registered(asset)? {
                return Ok(Status::UnknownAsset);
            }
            let Some(from_after) = st.balance(sender, asset)?.checked_sub(amount) else {
                return Ok(Status::InsufficientBalance);
            };
            st.set_balance(sender, asset, from_after);
            // Read after the debit, so a self-transfer is a no-op.
            let Some(to_after) = st.balance(&to, asset)?.checked_add(amount) else {
                return Ok(Status::Overflow);
            };
            st.set_balance(&to, asset, to_after);
            Ok(Status::Success)
        }
        TxPayload::Swap {
            pool: pool_id,
            asset_in,
            amount_in,
            min_amount_out,
        } => {
            let Some(mut pool) = st.pool(pool_id)? else {
                return Ok(Status::UnknownPool);
            };
            if amount_in == 0 {
                return Ok(Status::ZeroAmount);
            }
            let a_to_b = if asset_in == pool.asset_a {
                true
            } else if asset_in == pool.asset_b {
                false
            } else {
                return Ok(Status::AssetNotInPool);
            };
            let (asset_out, r_in, r_out) = if a_to_b {
                (pool.asset_b, pool.reserve_a, pool.reserve_b)
            } else {
                (pool.asset_a, pool.reserve_b, pool.reserve_a)
            };
            let Some(in_after) = st.balance(sender, asset_in)?.checked_sub(amount_in) else {
                return Ok(Status::InsufficientBalance);
            };
            let Some(out) = swap_out(amount_in, r_in, r_out, SWAP_FEE_BPS) else {
                return Ok(Status::Overflow);
            };
            if out == 0 || out < min_amount_out {
                return Ok(Status::SlippageExceeded);
            }
            let (Some(r_in2), Some(r_out2)) = (r_in.checked_add(amount_in), r_out.checked_sub(out))
            else {
                return Ok(Status::Overflow);
            };
            st.set_balance(sender, asset_in, in_after);
            let Some(out_after) = st.balance(sender, asset_out)?.checked_add(out) else {
                return Ok(Status::Overflow);
            };
            st.set_balance(sender, asset_out, out_after);
            if a_to_b {
                (pool.reserve_a, pool.reserve_b) = (r_in2, r_out2);
            } else {
                (pool.reserve_b, pool.reserve_a) = (r_in2, r_out2);
            }
            st.set_pool(pool_id, &pool);
            Ok(Status::Success)
        }
        TxPayload::Withdraw {
            l1_recipient,
            asset,
            amount,
        } => {
            if !st.asset_registered(asset)? {
                return Ok(Status::UnknownAsset);
            }
            if amount == 0 {
                return Ok(Status::ZeroAmount);
            }
            let Some(after) = st.balance(sender, asset)?.checked_sub(amount) else {
                return Ok(Status::InsufficientBalance);
            };
            st.set_balance(sender, asset, after);
            withdrawals.push(Withdrawal {
                l1_recipient,
                asset,
                amount,
            });
            Ok(Status::Success)
        }
    }
}

fn exec_l1<R: StateReader>(
    st: &mut Overlay<'_, R>,
    ctx: &BlockContext,
    msg: &L1Message,
    withdrawals: &mut Vec<Withdrawal>,
) -> Result<Receipt, StfError> {
    let expected = st.global_u64(global::L1_QUEUE_INDEX)?;
    if msg.queue_index() != expected {
        return Err(StfError::QueueOrder {
            expected,
            got: msg.queue_index(),
        });
    }
    let msg_hash = msg.hash();
    let mut chain = [0u8; 64];
    chain[..32].copy_from_slice(&st.global_b256(global::L1_QUEUE_HASH)?);
    chain[32..].copy_from_slice(&msg_hash);
    st.set_global_b256(global::L1_QUEUE_HASH, &domain_hash(L1_QUEUE_TAG, &chain));
    st.set_global_u64(
        global::L1_QUEUE_INDEX,
        expected
            .checked_add(1)
            .ok_or(StfError::CorruptState("queue index overflow"))?,
    );
    st.commit();

    match msg {
        L1Message::Deposit {
            l1_sender,
            l2_recipient,
            asset,
            amount,
            ..
        } => {
            let mut refund = |status| {
                withdrawals.push(Withdrawal {
                    l1_recipient: *l1_sender,
                    asset: *asset,
                    amount: *amount,
                });
                Receipt {
                    item_hash: msg_hash,
                    status,
                    fee: 0,
                }
            };
            if !st.asset_registered(*asset)? {
                return Ok(refund(Status::DepositUnknownAssetRefunded));
            }
            let Some(after) = st.balance(l2_recipient, *asset)?.checked_add(*amount) else {
                return Ok(refund(Status::DepositOverflowRefunded));
            };
            st.set_balance(l2_recipient, *asset, after);
            st.commit();
            Ok(Receipt {
                item_hash: msg_hash,
                status: Status::Success,
                fee: 0,
            })
        }
        L1Message::ForcedTx { raw_tx, .. } => {
            let tx = match SignedTx::decode(raw_tx) {
                Ok(tx) => tx,
                Err(_) => {
                    return Ok(Receipt {
                        item_hash: msg_hash,
                        status: Status::ForcedDecode,
                        fee: 0,
                    });
                }
            };
            match exec_user(st, ctx, &tx, withdrawals)? {
                Ok(r) => Ok(Receipt {
                    item_hash: msg_hash,
                    status: r.status,
                    fee: r.fee,
                }),
                Err(reject) => Ok(Receipt {
                    item_hash: msg_hash,
                    status: reject.forced_status(),
                    fee: 0,
                }),
            }
        }
    }
}
