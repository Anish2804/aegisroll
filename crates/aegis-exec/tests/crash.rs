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

use aegis_crypto::B256;
use aegis_exec::{Block, ExecConfig, ExecError, SerialExecutor};
use aegis_state::{EMPTY, Node, NodeSource};
use aegis_storage::{Cf, CrashClock, Kv, KvNodes, MemKv, SimFs, root_at, snapshot};

mod common;
use common::{Rng, genesis, oracle_roots, workload};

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
