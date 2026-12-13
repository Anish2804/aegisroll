//! Crash-injection gate (docs/PLAN.md Phase 1): `AEGIS_CRASH_RUNS` randomized runs (default
//! 100 locally; CI runs ≥ 1,000), each with several power losses at random I/O operations,
//! including during recovery. Unsynced WAL bytes survive as a random prefix (torn writes).
//!
//! Checked on every recovery: no acknowledged block is lost, and the recovered root equals
//! the oracle's root at that height. At the end of each run: same final root as an
//! independent in-memory oracle, no dangling and no leaked nodes after pruning, and a snapshot
//! that round-trips.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::indexing_slicing,
    missing_docs
)]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use aegis_crypto::eip712::Domain;
use aegis_crypto::secp256k1::address_of_secret;
use aegis_crypto::{Address, B256, keccak256};
use aegis_exec::{Block, ExecConfig, ExecError, SerialExecutor};
use aegis_state::{EMPTY, MemStore, Node, NodeSource};
use aegis_stf::{BlockContext, BlockItem, Genesis, Pool, apply_block};
use aegis_storage::{Cf, CrashClock, Kv, KvNodes, MemKv, SimFs, root_at, snapshot};
use aegis_types::{L1Message, TxCommon, TxPayload, UnsignedTx};

const DOMAIN: Domain = Domain {
    l1_chain_id: 31337,
    verifying_contract: [0x11; 20],
};
const E18: u128 = 1_000_000_000_000_000_000;
const ACCOUNTS: u64 = 4;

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
        if n == 0 { 0 } else { self.next() % n }
    }
}

fn sk(i: u64) -> B256 {
    keccak256(&(i + 1000).to_be_bytes())
}
fn addr(i: u64) -> Address {
    address_of_secret(&sk(i)).unwrap()
}

fn genesis() -> Genesis {
    Genesis {
        assets: vec![(1, [0xa1; 20])],
        balances: (0..ACCOUNTS)
            .flat_map(|i| [(addr(i), 0, 100 * E18), (addr(i), 1, 100 * E18)])
            .collect(),
        pools: vec![(
            1,
            Pool {
                asset_a: 0,
                asset_b: 1,
                reserve_a: 1_000 * E18,
                reserve_b: 1_000 * E18,
                total_shares: 1,
            },
        )],
    }
}

fn workload(seed: u64, blocks: u64) -> Vec<Block> {
    let mut rng = Rng(seed);
    let mut nonces = [0u64; ACCOUNTS as usize];
    let mut queue = 0u64;
    (1..=blocks)
        .map(|n| {
            let items = (0..1 + rng.below(6))
                .map(|_| {
                    let i = rng.below(ACCOUNTS);
                    let amount = u128::from(rng.below(1_000)) * E18 / 1_000;
                    let payload = match rng.below(3) {
                        0 => TxPayload::Transfer {
                            to: addr(rng.below(ACCOUNTS + 1)),
                            asset: rng.below(2) as u32,
                            amount,
                        },
                        1 => TxPayload::Swap {
                            pool: 1,
                            asset_in: rng.below(2) as u32,
                            amount_in: amount,
                            min_amount_out: 0,
                        },
                        _ => TxPayload::Withdraw {
                            l1_recipient: [0xee; 20],
                            asset: 1,
                            amount,
                        },
                    };
                    if rng.below(5) == 0 {
                        queue += 1;
                        BlockItem::L1(L1Message::Deposit {
                            queue_index: queue - 1,
                            l1_sender: [0xd0; 20],
                            l2_recipient: addr(i),
                            asset: 1,
                            amount,
                        })
                    } else {
                        nonces[i as usize] += 1;
                        let c = TxCommon {
                            nonce: nonces[i as usize] - 1,
                            max_fee: 10_000,
                            priority_fee: 100,
                            deadline: u64::MAX,
                        };
                        BlockItem::Tx(
                            UnsignedTx { common: c, payload }
                                .sign(&DOMAIN, &sk(i))
                                .unwrap(),
                        )
                    }
                })
                .collect();
            Block {
                ctx: BlockContext {
                    number: n,
                    timestamp: 1_000 + n,
                    base_fee: 1_000,
                    leader: [0x1e; 20],
                    domain: DOMAIN,
                },
                items,
            }
        })
        .collect()
}

/// Independent oracle: pure STF over an in-memory tree (no WAL, no KV, no pruning).
fn oracle_roots(blocks: &[Block]) -> Vec<B256> {
    let mut store = MemStore::new();
    let g = aegis_state::apply(&store, EMPTY, &genesis().updates().unwrap()).unwrap();
    store.commit(&g);
    let mut roots = vec![g.root];
    for b in blocks {
        let (_, batch) = apply_block(&store, *roots.last().unwrap(), &b.ctx, &b.items).unwrap();
        store.commit(&batch);
        roots.push(batch.root);
    }
    roots
}

fn reachable(kv: &MemKv, root: B256, seen: &mut BTreeSet<B256>) {
    let src = KvNodes { kv: kv.clone() };
    let mut stack = vec![root];
    while let Some(h) = stack.pop() {
        if h == EMPTY || !seen.insert(h) {
            continue;
        }
        if let Node::Internal { left, right } = src
            .get(&h)
            .unwrap()
            .expect("dangling node in a retained version")
        {
            stack.push(left);
            stack.push(right);
        }
    }
}

const CFG: ExecConfig = ExecConfig {
    retain_versions: 4,
    segment_limit: 600,
    checkpoint_every: 3,
};

#[test]
fn crash_injection_runs() {
    let runs: u64 = std::env::var("AEGIS_CRASH_RUNS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(100);
    let base_seed: u64 = std::env::var("AEGIS_CRASH_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0xc4a5);
    let blocks_per_run = 24u64;
    let (mut total_crashes, mut total_replayed, mut total_torn) = (0u64, 0u64, 0u64);
    // A few workloads, each reused for many crash schedules (signing dominates the cost).
    // Each workload also gets its crash-free I/O op count, so crash points cover the whole run.
    let workloads: Vec<(Vec<Block>, Vec<B256>, u64)> = (0..8)
        .map(|w| {
            let b = workload(base_seed ^ (w * 7919), blocks_per_run);
            let r = oracle_roots(&b);
            let clock = Rc::new(RefCell::new(CrashClock::default()));
            let (mut ex, _) = SerialExecutor::open(
                MemKv::with_clock(clock.clone()),
                SimFs::new(clock.clone()),
                &genesis(),
                CFG,
            )
            .unwrap();
            for blk in &b {
                ex.execute(blk).unwrap();
            }
            let ops = clock.borrow().ops();
            (b, r, ops)
        })
        .collect();

    for run in 0..runs {
        let mut rng = Rng(base_seed.wrapping_add(run.wrapping_mul(0x1000_0001)));
        let (blocks, oracle, total_ops) = &workloads[(run % workloads.len() as u64) as usize];
        let clock = Rc::new(RefCell::new(CrashClock::default()));
        let fs = SimFs::new(clock.clone());
        let kv = MemKv::with_clock(clock.clone());
        // The first crash point lies within a clean run's ops, so it always fires; later ones
        // (1–3 more) land anywhere, including inside recovery.
        let mut crashes_left = 1 + rng.below(4);
        clock.borrow_mut().arm(Some(1 + rng.below(*total_ops)));
        let mut acked = 0u64;
        let final_head = loop {
            let opened = SerialExecutor::open(kv.clone(), fs.clone(), &genesis(), CFG);
            let (mut ex, rep) = match opened {
                Ok(x) => x,
                Err(ExecError::Io(_) | ExecError::Wal(_)) if clock.borrow().crashed() => {
                    total_crashes += 1;
                    fs.reboot(|n| rng.below(n as u64 + 1) as usize);
                    crashes_left = crashes_left.saturating_sub(1);
                    clock.borrow_mut().arm(if crashes_left > 0 {
                        Some(1 + rng.below(*total_ops))
                    } else {
                        None
                    });
                    continue;
                }
                Err(e) => panic!("run {run}: open failed without a crash: {e}"),
            };
            total_replayed += rep.replayed;
            total_torn += rep.torn_bytes;
            let head = ex.head();
            assert!(
                head.height >= acked,
                "run {run}: acknowledged block {acked} lost (head {})",
                head.height
            );
            assert_eq!(
                head.root, oracle[head.height as usize],
                "run {run}: root diverged at height {}",
                head.height
            );
            let mut crashed = false;
            for b in &blocks[head.height as usize..] {
                match ex.execute(b) {
                    Ok(_) => acked = b.ctx.number,
                    Err(ExecError::Io(_) | ExecError::Wal(_)) if clock.borrow().crashed() => {
                        crashed = true;
                        break;
                    }
                    Err(e) => panic!(
                        "run {run}: block {} failed without a crash: {e}",
                        b.ctx.number
                    ),
                }
            }
            if !crashed {
                break ex.head();
            }
            total_crashes += 1;
            drop(ex);
            fs.reboot(|n| rng.below(n as u64 + 1) as usize);
            crashes_left = crashes_left.saturating_sub(1);
            clock.borrow_mut().arm(if crashes_left > 0 {
                Some(1 + rng.below(*total_ops))
            } else {
                None
            });
        };
        assert_eq!(final_head.height, blocks_per_run, "run {run}");
        assert_eq!(
            final_head.root, oracle[blocks_per_run as usize],
            "run {run}: final root diverged"
        );

        // Hygiene: nodes stored == nodes reachable from retained versions (no dangling, no leak).
        let oldest = blocks_per_run + 1 - CFG.retain_versions;
        let mut live = BTreeSet::new();
        for v in oldest..=blocks_per_run {
            let r = root_at(&kv, v)
                .unwrap()
                .unwrap_or_else(|| panic!("run {run}: retained root {v} missing"));
            assert_eq!(r, oracle[v as usize]);
            reachable(&kv, r, &mut live);
        }
        assert_eq!(
            root_at(&kv, oldest - 1).unwrap(),
            None,
            "run {run}: pruned root still present"
        );
        assert_eq!(
            kv.count(Cf::Nodes).unwrap() as usize,
            live.len(),
            "run {run}: leaked nodes"
        );

        if run % 50 == 0 {
            let snap = snapshot::export(&kv, final_head.height, final_head.root).unwrap();
            let fresh = MemKv::new();
            assert_eq!(
                snapshot::import(&fresh, &snap).unwrap(),
                (final_head.height, final_head.root)
            );
        }
    }
    println!(
        "crash injection: runs={runs} seed={base_seed} crashes={total_crashes} replayed_blocks={total_replayed} torn_bytes={total_torn} divergences=0"
    );
    assert!(total_crashes >= runs, "too few crashes were injected");
}
