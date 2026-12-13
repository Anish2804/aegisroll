//! STF tests: scenarios for every status/reject path, and randomized properties
//! (determinism, block splitting, per-asset conservation, guest-path equivalence).

extern crate alloc;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use core::cell::RefCell;
use std::println;

use aegis_crypto::eip712::Domain;
use aegis_crypto::secp256k1::address_of_secret;
use aegis_crypto::{Address, B256, keccak256};
use aegis_state::{EMPTY, MemStore, prove, verify};
use aegis_types::{L1Message, SignedTx, TxCommon, TxPayload, UnsignedTx};

use crate::error::{Reject, Status, StfError};
use crate::exec::{BlockContext, BlockItem, apply_block, execute_block};
use crate::genesis::Genesis;
use crate::keys::{Pool, global, pool_key};
use crate::state::{Overlay, StateReader, TreeReader};

const DOMAIN: Domain = Domain {
    l1_chain_id: 31337,
    verifying_contract: [0x11; 20],
};
const LEADER: Address = [0x1e; 20];
const E18: u128 = 1_000_000_000_000_000_000;
const TOKEN_A: u32 = 1;
const TOKEN_B: u32 = 2;

fn sk(i: u64) -> B256 {
    keccak256(&i.to_be_bytes())
}
fn addr(i: u64) -> Address {
    address_of_secret(&sk(i)).unwrap()
}
fn ctx(ts: u64) -> BlockContext {
    BlockContext {
        number: 1,
        timestamp: ts,
        base_fee: 1_000,
        leader: LEADER,
        domain: DOMAIN,
    }
}

fn genesis(n: u64) -> Genesis {
    let mut balances = Vec::new();
    for i in 0..n {
        balances.push((addr(i), 0, 100 * E18));
        balances.push((addr(i), TOKEN_A, 1_000 * E18));
        balances.push((addr(i), TOKEN_B, 1_000 * E18));
    }
    Genesis {
        assets: Vec::from([(TOKEN_A, [0xa1; 20]), (TOKEN_B, [0xb2; 20])]),
        balances,
        pools: Vec::from([
            (
                1,
                Pool {
                    asset_a: TOKEN_A,
                    asset_b: TOKEN_B,
                    reserve_a: 10_000 * E18,
                    reserve_b: 20_000 * E18,
                    total_shares: 1,
                },
            ),
            (
                2,
                Pool {
                    asset_a: 0,
                    asset_b: TOKEN_A,
                    reserve_a: 500 * E18,
                    reserve_b: 50_000 * E18,
                    total_shares: 1,
                },
            ),
        ]),
    }
}

/// Fresh store with genesis applied.
fn setup(n: u64) -> (MemStore, B256) {
    let mut store = MemStore::new();
    let b = aegis_state::apply(&store, EMPTY, &genesis(n).updates().unwrap()).unwrap();
    store.commit(&b);
    (store, b.root)
}

fn tx(i: u64, nonce: u64, payload: TxPayload) -> SignedTx {
    UnsignedTx {
        common: TxCommon {
            nonce,
            max_fee: 10_000,
            priority_fee: 500,
            deadline: 1_000,
        },
        payload,
    }
    .sign(&DOMAIN, &sk(i))
    .unwrap()
}

fn read<'a>(store: &'a MemStore, root: B256) -> Overlay<'a, TreeReader<'a, MemStore>> {
    // Leak a reader so the overlay can borrow it in tests (test-only convenience).
    let r: &'a TreeReader<'a, MemStore> =
        std::boxed::Box::leak(std::boxed::Box::new(TreeReader { store, root }));
    Overlay::new(r)
}

fn run(
    store: &mut MemStore,
    root: B256,
    c: &BlockContext,
    items: &[BlockItem],
) -> Result<(crate::BlockOutput, B256), StfError> {
    let (out, b) = apply_block(store, root, c, items)?;
    store.commit(&b);
    Ok((out, b.root))
}

#[test]
fn transfer_charges_fee_and_splits_it() {
    let (mut store, root) = setup(2);
    let t = tx(
        0,
        0,
        TxPayload::Transfer {
            to: addr(1),
            asset: 0,
            amount: E18,
        },
    );
    let (out, root) = run(&mut store, root, &ctx(10), &[BlockItem::Tx(t)]).unwrap();
    assert_eq!(out.receipts[0].status, Status::Success);
    assert_eq!(out.receipts[0].fee, 1_500); // min(10_000, 1_000 + 500)
    let s = read(&store, root);
    assert_eq!(s.balance(&addr(0), 0).unwrap(), 99 * E18 - 1_500);
    assert_eq!(s.balance(&addr(1), 0).unwrap(), 101 * E18);
    assert_eq!(s.nonce(&addr(0)).unwrap(), 1);
    assert_eq!(s.global_u128(global::FEE_SINK).unwrap(), 1_000);
    assert_eq!(s.balance(&LEADER, 0).unwrap(), 500);
}

#[test]
fn failed_effect_keeps_only_fee_and_nonce() {
    let (mut store, root) = setup(2);
    let before = read(&store, root).balance(&addr(0), TOKEN_A).unwrap();
    let items = [
        BlockItem::Tx(tx(
            0,
            0,
            TxPayload::Transfer {
                to: addr(1),
                asset: TOKEN_A,
                amount: before + 1,
            },
        )),
        BlockItem::Tx(tx(
            0,
            1,
            TxPayload::Transfer {
                to: addr(1),
                asset: 77,
                amount: 1,
            },
        )),
        BlockItem::Tx(tx(
            0,
            2,
            TxPayload::Withdraw {
                l1_recipient: [9; 20],
                asset: TOKEN_A,
                amount: 0,
            },
        )),
        BlockItem::Tx(tx(
            0,
            3,
            TxPayload::Swap {
                pool: 9,
                asset_in: TOKEN_A,
                amount_in: 1,
                min_amount_out: 0,
            },
        )),
        BlockItem::Tx(tx(
            0,
            4,
            TxPayload::Swap {
                pool: 1,
                asset_in: 0,
                amount_in: 1,
                min_amount_out: 0,
            },
        )),
        BlockItem::Tx(tx(
            0,
            5,
            TxPayload::Swap {
                pool: 1,
                asset_in: TOKEN_A,
                amount_in: E18,
                min_amount_out: E18 * 3,
            },
        )),
    ];
    let (out, root) = run(&mut store, root, &ctx(10), &items).unwrap();
    let statuses: Vec<Status> = out.receipts.iter().map(|r| r.status).collect();
    assert_eq!(
        statuses,
        [
            Status::InsufficientBalance,
            Status::UnknownAsset,
            Status::ZeroAmount,
            Status::UnknownPool,
            Status::AssetNotInPool,
            Status::SlippageExceeded
        ]
    );
    let s = read(&store, root);
    assert_eq!(s.balance(&addr(0), TOKEN_A).unwrap(), before);
    assert_eq!(s.balance(&addr(0), 0).unwrap(), 100 * E18 - 6 * 1_500);
    assert_eq!(s.nonce(&addr(0)).unwrap(), 6);
    assert!(out.withdrawals.is_empty());
}

#[test]
fn rejects_make_the_block_invalid() {
    let (store, root) = setup(2);
    let r = TreeReader {
        store: &store,
        root,
    };
    let pay = TxPayload::Transfer {
        to: addr(1),
        asset: 0,
        amount: 1,
    };
    let cases = [
        (
            tx(0, 1, pay),
            Reject::Nonce {
                expected: 0,
                got: 1,
            },
        ),
        (
            UnsignedTx {
                common: TxCommon {
                    nonce: 0,
                    max_fee: 999,
                    priority_fee: 0,
                    deadline: 1_000,
                },
                payload: pay,
            }
            .sign(&DOMAIN, &sk(0))
            .unwrap(),
            Reject::FeeBelowBase,
        ),
        (
            UnsignedTx {
                common: TxCommon {
                    nonce: 0,
                    max_fee: 10_000,
                    priority_fee: 0,
                    deadline: 9,
                },
                payload: pay,
            }
            .sign(&DOMAIN, &sk(0))
            .unwrap(),
            Reject::DeadlineExpired,
        ),
        (tx(5, 0, pay), Reject::FeeUnpayable), // account 5 has no ETH
    ];
    for (t, want) in cases {
        let err = execute_block(&r, &ctx(10), &[BlockItem::Tx(t)]).unwrap_err();
        assert_eq!(err, StfError::InvalidTx(0, want));
    }
    // Signed under another domain: recovers some other address, whose nonce/fee then fails.
    let foreign = UnsignedTx {
        common: TxCommon {
            nonce: 0,
            max_fee: 10_000,
            priority_fee: 0,
            deadline: 1_000,
        },
        payload: pay,
    }
    .sign(
        &Domain {
            l1_chain_id: 1,
            ..DOMAIN
        },
        &sk(0),
    )
    .unwrap();
    assert!(execute_block(&r, &ctx(10), &[BlockItem::Tx(foreign)]).is_err());
    // Replay of an included tx fails the nonce check.
    let t = tx(0, 0, pay);
    let (out, b) = apply_block(&store, root, &ctx(10), &[BlockItem::Tx(t)]).unwrap();
    assert_eq!(out.receipts[0].status, Status::Success);
    let mut s2 = store.clone();
    s2.commit(&b);
    assert_eq!(
        execute_block(
            &TreeReader {
                store: &s2,
                root: b.root
            },
            &ctx(10),
            &[BlockItem::Tx(t)]
        )
        .unwrap_err(),
        StfError::InvalidTx(
            0,
            Reject::Nonce {
                expected: 1,
                got: 0
            }
        )
    );
}

#[test]
fn swap_moves_exact_amounts() {
    let (mut store, root) = setup(1);
    let t = tx(
        0,
        0,
        TxPayload::Swap {
            pool: 1,
            asset_in: TOKEN_A,
            amount_in: E18,
            min_amount_out: 1,
        },
    );
    let (out, root) = run(&mut store, root, &ctx(10), &[BlockItem::Tx(t)]).unwrap();
    assert_eq!(out.receipts[0].status, Status::Success);
    let expected_out =
        crate::math::swap_out(E18, 10_000 * E18, 20_000 * E18, crate::SWAP_FEE_BPS).unwrap();
    let s = read(&store, root);
    assert_eq!(s.balance(&addr(0), TOKEN_A).unwrap(), 999 * E18);
    assert_eq!(
        s.balance(&addr(0), TOKEN_B).unwrap(),
        1_000 * E18 + expected_out
    );
    let p = s.pool(1).unwrap().unwrap();
    assert_eq!(
        (p.reserve_a, p.reserve_b),
        (10_001 * E18, 20_000 * E18 - expected_out)
    );
}

#[test]
fn l1_messages_deposits_refunds_forced() {
    let (mut store, root) = setup(2);
    let dep = |qi, asset, amount| L1Message::Deposit {
        queue_index: qi,
        l1_sender: [0xd0; 20],
        l2_recipient: addr(1),
        asset,
        amount,
    };
    let good_forced = tx(
        0,
        0,
        TxPayload::Withdraw {
            l1_recipient: [0xee; 20],
            asset: TOKEN_A,
            amount: 5,
        },
    );
    let items = [
        BlockItem::L1(dep(0, TOKEN_A, 7)),
        BlockItem::L1(dep(1, 99, 8)),
        BlockItem::L1(dep(2, TOKEN_A, u128::MAX)),
        BlockItem::L1(L1Message::ForcedTx {
            queue_index: 3,
            l1_sender: [1; 20],
            raw_tx: Vec::from([1, 2, 3]),
        }),
        BlockItem::L1(L1Message::ForcedTx {
            queue_index: 4,
            l1_sender: [1; 20],
            raw_tx: tx(
                0,
                9,
                TxPayload::Transfer {
                    to: addr(1),
                    asset: 0,
                    amount: 1,
                },
            )
            .encode(),
        }),
        BlockItem::L1(L1Message::ForcedTx {
            queue_index: 5,
            l1_sender: [1; 20],
            raw_tx: good_forced.encode(),
        }),
    ];
    let (out, root) = run(&mut store, root, &ctx(10), &items).unwrap();
    let statuses: Vec<Status> = out.receipts.iter().map(|r| r.status).collect();
    assert_eq!(
        statuses,
        [
            Status::Success,
            Status::DepositUnknownAssetRefunded,
            Status::DepositOverflowRefunded,
            Status::ForcedDecode,
            Status::ForcedNonce,
            Status::Success
        ]
    );
    // Refunds go to the L1 sender; the forced withdrawal goes to its recipient.
    let w: Vec<(Address, u32, u128)> = out
        .withdrawals
        .iter()
        .map(|w| (w.l1_recipient, w.asset, w.amount))
        .collect();
    assert_eq!(
        w,
        [
            ([0xd0; 20], 99, 8),
            ([0xd0; 20], TOKEN_A, u128::MAX),
            ([0xee; 20], TOKEN_A, 5)
        ]
    );
    let s = read(&store, root);
    assert_eq!(s.balance(&addr(1), TOKEN_A).unwrap(), 1_000 * E18 + 7);
    assert_eq!(s.nonce(&addr(0)).unwrap(), 1);
    assert_eq!(s.global_u64(global::L1_QUEUE_INDEX).unwrap(), 6);
    // Hash chain recomputed independently.
    let mut h = [0u8; 32];
    for it in &items {
        let BlockItem::L1(m) = it else { unreachable!() };
        h = aegis_crypto::domain_hash(
            crate::exec::L1_QUEUE_TAG,
            &[h.as_slice(), m.hash().as_slice()].concat(),
        );
    }
    assert_eq!(s.global_b256(global::L1_QUEUE_HASH).unwrap(), h);
    // Out-of-order message: block invalid.
    let err = execute_block(
        &TreeReader {
            store: &store,
            root,
        },
        &ctx(10),
        &[BlockItem::L1(dep(7, 0, 1))],
    )
    .unwrap_err();
    assert_eq!(
        err,
        StfError::QueueOrder {
            expected: 6,
            got: 7
        }
    );
}

#[test]
fn genesis_validation() {
    let ok = genesis(1);
    assert!(ok.updates().is_ok());
    let mut g = ok.clone();
    g.assets.push((0, [1; 20]));
    assert!(g.updates().is_err());
    let mut g = ok.clone();
    g.balances.push((addr(0), 0, 1));
    assert!(g.updates().is_err());
    let mut g = ok.clone();
    g.balances.push((addr(0), 42, 1));
    assert!(g.updates().is_err());
    let mut g = ok;
    g.pools[0].1.asset_a = TOKEN_B;
    assert!(g.updates().is_err());
}

// ---------- randomized properties ----------

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const ACCOUNTS: u64 = 6;

/// A random but includable block: nonces tracked; ETH balances are large relative to fees, and
/// ETH transfers are capped so no account runs out of fee money within a run.
fn random_items(rng: &mut Rng, nonces: &mut [u64], queue: &mut u64, n: usize) -> Vec<BlockItem> {
    let mut items = Vec::new();
    for _ in 0..n {
        let i = rng.below(ACCOUNTS);
        let amount = match rng.below(4) {
            0 => 0,
            1 => rng.below(1_000) as u128,
            2 => (rng.below(50) as u128) * E18 / 10,
            _ => 2_000 * E18, // usually more than the balance: InsufficientBalance
        };
        let asset = rng.below(4) as u32; // 3 = unknown asset
        let payload = match rng.below(3) {
            0 => TxPayload::Transfer {
                to: addr(rng.below(ACCOUNTS + 2)),
                asset,
                amount: if asset == 0 { amount.min(E18) } else { amount },
            },
            1 => TxPayload::Swap {
                pool: 1 + rng.below(3) as u32,
                asset_in: asset,
                amount_in: amount.min(E18),
                min_amount_out: if rng.below(4) == 0 { u128::MAX } else { 0 },
            },
            _ => TxPayload::Withdraw {
                l1_recipient: [0xee; 20],
                asset,
                amount: amount.min(E18),
            },
        };
        match rng.below(8) {
            0 => {
                items.push(BlockItem::L1(L1Message::Deposit {
                    queue_index: *queue,
                    l1_sender: [0xd0; 20],
                    l2_recipient: addr(i),
                    asset,
                    amount,
                }));
                *queue += 1;
            }
            1 => {
                // Forced tx: half valid, half with a stale nonce.
                let valid = rng.below(2) == 0;
                let n = if valid {
                    nonces[i as usize]
                } else {
                    nonces[i as usize] + 1
                };
                let t = UnsignedTx {
                    common: TxCommon {
                        nonce: n,
                        max_fee: 5_000,
                        priority_fee: rng.below(3_000) as u128,
                        deadline: 10_000,
                    },
                    payload,
                }
                .sign(&DOMAIN, &sk(i))
                .unwrap();
                if valid {
                    nonces[i as usize] += 1;
                }
                items.push(BlockItem::L1(L1Message::ForcedTx {
                    queue_index: *queue,
                    l1_sender: [1; 20],
                    raw_tx: t.encode(),
                }));
                *queue += 1;
            }
            _ => {
                let t = UnsignedTx {
                    common: TxCommon {
                        nonce: nonces[i as usize],
                        max_fee: 5_000,
                        priority_fee: rng.below(3_000) as u128,
                        deadline: 10_000,
                    },
                    payload,
                }
                .sign(&DOMAIN, &sk(i))
                .unwrap();
                nonces[i as usize] += 1;
                items.push(BlockItem::Tx(t));
            }
        }
    }
    items
}

/// Per-asset total held on L2 (accounts + leader + pools + fee sink for ETH).
fn holdings<R: StateReader>(s: &Overlay<'_, R>) -> [u128; 3] {
    let mut h = [0u128; 3];
    let holders: Vec<Address> = (0..ACCOUNTS + 2).map(addr).chain([LEADER]).collect();
    for (a, slot) in h.iter_mut().enumerate() {
        for who in &holders {
            *slot += s.balance(who, a as u32).unwrap();
        }
        for pid in [1, 2] {
            let p = s.pool(pid).unwrap().unwrap();
            if p.asset_a == a as u32 {
                *slot += p.reserve_a;
            }
            if p.asset_b == a as u32 {
                *slot += p.reserve_b;
            }
        }
    }
    h[0] += s.global_u128(global::FEE_SINK).unwrap();
    h
}

/// Records every key the STF reads (the guest's multiproof must cover these).
struct Recording<'a, R> {
    inner: &'a R,
    reads: RefCell<BTreeSet<B256>>,
}
impl<R: StateReader> StateReader for Recording<'_, R> {
    fn read(&self, key: &B256) -> Result<Option<Vec<u8>>, StfError> {
        self.reads.borrow_mut().insert(*key);
        self.inner.read(key)
    }
}

#[test]
fn randomized_properties() {
    let blocks: u64 = std::env::var("AEGIS_STF_BLOCKS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(40);
    let mut rng = Rng(0x5eed);
    let (mut store, mut root) = setup(ACCOUNTS);
    let (mut twin, mut twin_root) = setup(ACCOUNTS);
    let initial = holdings(&read(&store, root));
    let (mut nonces, mut queue) = ([0u64; ACCOUNTS as usize], 0u64);
    let (mut deposited, mut withdrawn) = ([0u128; 3], [0u128; 3]);
    let mut status_counts: BTreeMap<u16, u32> = BTreeMap::new();
    for b in 0..blocks {
        let n = 1 + rng.below(24) as usize;
        let items = random_items(&mut rng, &mut nonces, &mut queue, n);
        let c = BlockContext {
            number: b + 1,
            timestamp: 100 + b,
            ..ctx(0)
        };

        // Guest path: record reads, prove reads ∪ writes, re-execute over the partial store.
        let rec = Recording {
            inner: &TreeReader {
                store: &store,
                root,
            },
            reads: RefCell::new(BTreeSet::new()),
        };
        let out = execute_block(&rec, &c, &items).unwrap();
        let mut keys = rec.reads.into_inner();
        keys.extend(out.updates.iter().map(|(k, _)| *k));
        let keys: Vec<B256> = keys.into_iter().collect();
        let proof = prove(&store, root, &keys).unwrap();
        let partial = verify(&root, &keys, &proof).unwrap().store;
        let (g_out, g_batch) = apply_block(&partial, root, &c, &items).unwrap();
        assert_eq!(g_out, out, "block {b}: guest output differs");

        // Node path, and determinism: a twin store executes the same block item by item.
        let (n_out, new_root) = run(&mut store, root, &c, &items).unwrap();
        assert_eq!(n_out, out);
        assert_eq!(g_batch.root, new_root, "block {b}: guest root differs");
        for it in &items {
            let (_, r) = run(&mut twin, twin_root, &c, core::slice::from_ref(it)).unwrap();
            twin_root = r;
        }
        assert_eq!(twin_root, new_root, "block {b}: split execution differs");
        root = new_root;

        for (it, r) in items.iter().zip(&out.receipts) {
            *status_counts.entry(r.status.code()).or_default() += 1;
            if let (BlockItem::L1(L1Message::Deposit { asset, amount, .. }), Status::Success) =
                (it, r.status)
            {
                deposited[*asset as usize] += amount;
            }
        }
        for w in &out.withdrawals {
            if (w.asset as usize) < 3 {
                withdrawn[w.asset as usize] += w.amount;
            }
        }
        // Conservation: what is on L2 = genesis + deposits − withdrawals (fees included).
        let now = holdings(&read(&store, root));
        for a in 0..3 {
            assert_eq!(
                now[a] + withdrawn[a],
                initial[a] + deposited[a],
                "block {b}: asset {a} not conserved"
            );
        }
    }
    println!("stf randomized: blocks={blocks} statuses={status_counts:?}");
    // The workload must actually exercise success and failure paths.
    for code in [0u16, 1, 2, 3, 4, 5, 7, 18, 32] {
        assert!(
            status_counts.contains_key(&code),
            "status {code} never produced"
        );
    }
    let _ = pool_key(0);
}

#[test]
fn forced_reject_codes_and_overflow() {
    let mut g = genesis(2);
    g.balances.push((addr(7), TOKEN_A, u128::MAX - 1)); // recipient near the u128 limit
    let mut store = MemStore::new();
    let b = aegis_state::apply(&store, EMPTY, &g.updates().unwrap()).unwrap();
    store.commit(&b);
    let pay = TxPayload::Transfer {
        to: addr(1),
        asset: 0,
        amount: 1,
    };
    let signed = |max_fee, deadline| {
        UnsignedTx {
            common: TxCommon {
                nonce: 0,
                max_fee,
                priority_fee: 0,
                deadline,
            },
            payload: pay,
        }
        .sign(&DOMAIN, &sk(0))
        .unwrap()
    };
    // A canonical encoding whose (r, s) recovers no key: bump r until recovery fails.
    let mut bad_sig = signed(10_000, 1_000);
    while bad_sig.sender(&DOMAIN).is_ok() {
        bad_sig.sig.r[31] = bad_sig.sig.r[31].wrapping_add(1);
    }
    let forced = |qi, t: SignedTx| {
        BlockItem::L1(L1Message::ForcedTx {
            queue_index: qi,
            l1_sender: [1; 20],
            raw_tx: t.encode(),
        })
    };
    let items = [
        forced(0, bad_sig),
        forced(1, signed(999, 1_000)), // max fee below base fee
        forced(2, signed(10_000, 5)),  // deadline before the block timestamp
        BlockItem::Tx(tx(
            0,
            0,
            TxPayload::Transfer {
                to: addr(7),
                asset: TOKEN_A,
                amount: 2,
            },
        )), // credit overflows
    ];
    let (out, root) = run(&mut store, b.root, &ctx(10), &items).unwrap();
    let statuses: Vec<Status> = out.receipts.iter().map(|r| r.status).collect();
    assert_eq!(
        statuses,
        [
            Status::ForcedSignature,
            Status::ForcedFee,
            Status::ForcedDeadline,
            Status::Overflow
        ]
    );
    assert_eq!(
        out.receipts.iter().map(|r| r.fee).collect::<Vec<_>>(),
        [0, 0, 0, 1_500]
    );
    let s = read(&store, root);
    assert_eq!(s.balance(&addr(7), TOKEN_A).unwrap(), u128::MAX - 1);
    assert_eq!(s.balance(&addr(0), TOKEN_A).unwrap(), 1_000 * E18);
    assert_eq!(s.nonce(&addr(0)).unwrap(), 1); // only the sequenced tx charged
}
