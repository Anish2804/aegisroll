//! Real-engine crash tests: a child process runs the durable executor on a real KV engine and
//! real WAL files and is SIGKILLed at random moments; the parent then reopens the same
//! directories. Checked after every kill: no acknowledged block is lost and the root equals
//! the oracle at the recovered height; at the end, the final root equals the oracle.
//!
//! SIGKILL loses the process, not the OS page cache, so this checks process-crash recovery
//! of the real engines. Power-loss semantics (torn, unsynced writes) are covered by the
//! deterministic simulation in `crash.rs` (ADR-0020).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    missing_docs
)]
#![cfg(any(feature = "rocksdb", feature = "mdbx"))]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use aegis_exec::{ExecConfig, SerialExecutor};
use aegis_storage::{Kv, StdFs};

mod common;
use common::{Rng, genesis, oracle_roots, workload};

const BLOCKS: u64 = 200;
const SEED: u64 = 0x6b11;
const CFG: ExecConfig = ExecConfig {
    retain_versions: 8,
    segment_limit: 4096,
    checkpoint_every: 5,
};

/// Runs the executor until the workload is done, printing `ACK <height>` after each durable
/// block. Generic over the engine.
fn drive<K: Kv>(kv: K, dir: &Path, report: &mut dyn Write) -> u64 {
    let fs = StdFs::new(dir.join("wal")).unwrap();
    let (mut ex, _) = SerialExecutor::open(kv, fs, &genesis(), CFG).unwrap();
    let blocks = workload(SEED, BLOCKS);
    writeln!(report, "HEAD {}", ex.head().height).unwrap();
    report.flush().unwrap();
    for b in &blocks[ex.head().height as usize..] {
        ex.execute(b).unwrap();
        writeln!(report, "ACK {}", b.ctx.number).unwrap();
        report.flush().unwrap();
    }
    ex.head().height
}

/// Child entry point: only runs when spawned by the parent.
#[test]
#[ignore = "child process for kill tests"]
fn kill_child() {
    let (Ok(dir), Ok(engine)) = (
        std::env::var("AEGIS_KILL_DIR"),
        std::env::var("AEGIS_KILL_ENGINE"),
    ) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let mut out = std::io::stdout();
    match engine.as_str() {
        #[cfg(feature = "rocksdb")]
        "rocksdb" => {
            drive(
                aegis_storage::RocksKv::open(dir.join("kv")).unwrap(),
                &dir,
                &mut out,
            );
        }
        #[cfg(feature = "mdbx")]
        "mdbx" => {
            drive(
                aegis_storage::MdbxKv::open(dir.join("kv")).unwrap(),
                &dir,
                &mut out,
            );
        }
        other => panic!("unknown engine {other}"),
    }
}

/// Recovers in-process and returns (height, root).
fn recover(engine: &str, dir: &Path) -> (u64, aegis_crypto::B256) {
    let fs = StdFs::new(dir.join("wal")).unwrap();
    match engine {
        #[cfg(feature = "rocksdb")]
        "rocksdb" => {
            let (ex, _) = SerialExecutor::open(
                aegis_storage::RocksKv::open(dir.join("kv")).unwrap(),
                fs,
                &genesis(),
                CFG,
            )
            .unwrap();
            (ex.head().height, ex.head().root)
        }
        #[cfg(feature = "mdbx")]
        "mdbx" => {
            let (ex, _) = SerialExecutor::open(
                aegis_storage::MdbxKv::open(dir.join("kv")).unwrap(),
                fs,
                &genesis(),
                CFG,
            )
            .unwrap();
            (ex.head().height, ex.head().root)
        }
        other => panic!("unknown engine {other}"),
    }
}

fn kill_loop(engine: &str) {
    let kills: u64 = std::env::var("AEGIS_KILLS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let dir = std::env::temp_dir().join(format!("aegis-kill-{engine}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let oracle = oracle_roots(&workload(SEED, BLOCKS));
    let mut rng = Rng(SEED ^ 0xdead);
    let mut acked = 0u64;
    let mut cur = 0u64; // recovered height
    let mut done_kills = 0u64;
    let mut heights = Vec::new();
    // Each kill is triggered by a random target ACK height (not wall time), so kills land
    // mid-execution on fast and slow machines alike; then one final run must finish.
    for _ in 0..kills * 3 + 5 {
        let kill_now = done_kills < kills;
        if kill_now && cur + 10 >= BLOCKS {
            std::fs::remove_dir_all(&dir).unwrap();
            std::fs::create_dir_all(&dir).unwrap();
            (cur, acked) = (0, 0);
        }
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "kill_child",
                "--ignored",
                "--nocapture",
                "--test-threads",
                "1",
            ])
            .env("AEGIS_KILL_DIR", &dir)
            .env("AEGIS_KILL_ENGINE", engine)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let last_ack = Arc::new(AtomicU64::new(0));
        let reader = {
            let last_ack = last_ack.clone();
            let stdout = child.stdout.take().unwrap();
            std::thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if let Some(h) = line.strip_prefix("ACK ") {
                        last_ack.store(h.trim().parse().unwrap(), Ordering::SeqCst);
                    }
                }
            })
        };
        if kill_now {
            let target = cur + 1 + rng.below(BLOCKS - 10 - cur); // <= BLOCKS - 10
            while last_ack.load(Ordering::SeqCst) < target && child.try_wait().unwrap().is_none() {
                std::thread::sleep(Duration::from_micros(200));
            }
            std::thread::sleep(Duration::from_micros(rng.below(1_000)));
            let _ = child.kill(); // SIGKILL on Unix
        }
        let status = child.wait().unwrap();
        reader.join().unwrap();
        let child_acks = last_ack.load(Ordering::SeqCst);
        acked = acked.max(child_acks);
        let (height, root) = recover(engine, &dir);
        assert!(
            height >= acked,
            "{engine}: acknowledged block {acked} lost (recovered head {height})"
        );
        assert_eq!(
            root, oracle[height as usize],
            "{engine}: root diverged at {height}"
        );
        cur = height;
        if kill_now {
            // Only a kill that interrupted block execution counts toward the requested number.
            if !status.success() && child_acks > 0 && height < BLOCKS {
                done_kills += 1;
                heights.push(height);
            }
        } else {
            assert_eq!(
                height, BLOCKS,
                "{engine}: final uninterrupted run did not finish"
            );
            break;
        }
    }
    assert_eq!(
        done_kills, kills,
        "{engine}: only {done_kills}/{kills} kills interrupted block execution"
    );
    assert_eq!(cur, BLOCKS, "{engine}: workload never completed");
    let _ = std::fs::remove_dir_all(&dir);
    println!(
        "kill test: engine={engine} kills={done_kills} recovered_heights={heights:?} blocks={BLOCKS} lost_acks=0 divergences=0"
    );
}

#[cfg(feature = "rocksdb")]
#[test]
fn rocksdb_survives_sigkill() {
    kill_loop("rocksdb");
}

#[cfg(feature = "mdbx")]
#[test]
fn mdbx_survives_sigkill() {
    kill_loop("mdbx");
}
