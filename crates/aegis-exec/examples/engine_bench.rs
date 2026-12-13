//! KV engine benchmark for ADR-0019. Prints one JSON object per engine, labelled with
//! `AEGIS_BENCH_ENV` (dev-laptop | ci | bench-<id>). Dev-laptop numbers are never publishable.
//!
//! `cargo run --release -p aegis-exec --features rocksdb,mdbx --example engine_bench`
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::float_arithmetic,
    clippy::cast_sign_loss,
    missing_docs
)]

use std::path::Path;
use std::time::Instant;

use aegis_exec::{ExecConfig, SerialExecutor};
use aegis_storage::{Cf, Kv, StdFs, WriteBatch};

#[path = "../tests/common/mod.rs"]
mod common;
use common::{Rng, genesis, workload};

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}

fn dir_size(p: &Path) -> u64 {
    std::fs::read_dir(p)
        .map(|rd| {
            rd.flatten()
                .map(|e| {
                    let m = e.metadata().unwrap();
                    if m.is_dir() {
                        dir_size(&e.path())
                    } else {
                        m.len()
                    }
                })
                .sum()
        })
        .unwrap_or(0)
}

/// Bytes this process caused to be written to storage (Linux `/proc/self/io`).
fn write_bytes() -> u64 {
    std::fs::read_to_string("/proc/self/io")
        .ok()
        .and_then(|s| {
            s.lines().find_map(|l| {
                l.strip_prefix("write_bytes: ")
                    .and_then(|v| v.trim().parse().ok())
            })
        })
        .unwrap_or(0)
}

fn bench<K: Kv>(name: &str, open: impl Fn(&Path) -> K, blocks: &[aegis_exec::Block], env: &str) {
    let dir = std::env::temp_dir().join(format!("aegis-bench-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = ExecConfig {
        retain_versions: 64,
        segment_limit: 8 << 20,
        checkpoint_every: 32,
    };

    // 1. Durable block execution (STF + WAL fsync + synced KV commit + pruning).
    let wb0 = write_bytes();
    let (mut ex, _) = SerialExecutor::open(
        open(&dir.join("kv")),
        StdFs::new(dir.join("wal")).unwrap(),
        &genesis(),
        cfg,
    )
    .unwrap();
    let mut lat = Vec::with_capacity(blocks.len());
    let t0 = Instant::now();
    for b in blocks {
        let t = Instant::now();
        ex.execute(b).unwrap();
        lat.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let total_s = t0.elapsed().as_secs_f64();
    let txs: usize = blocks.iter().map(|b| b.items.len()).sum();
    // `None` when the kernel does not account block-layer writes (e.g. WSL2): not measurable.
    let disk_written = write_bytes().checked_sub(wb0).filter(|d| *d > 0);
    let kv = ex.kv().clone_handle();
    let nodes = kv.count(Cf::Nodes).unwrap();
    drop(kv);
    drop(ex);

    // 2. Reopen time (nothing to replay).
    let t = Instant::now();
    let (ex, _) = SerialExecutor::open(
        open(&dir.join("kv")),
        StdFs::new(dir.join("wal")).unwrap(),
        &genesis(),
        cfg,
    )
    .unwrap();
    let reopen_ms = t.elapsed().as_secs_f64() * 1e3;
    drop(ex);

    // 3. Raw synced batch commits (64 puts of 80 B) and random point reads.
    let kv = open(&dir.join("kv"));
    let mut rng = Rng(7);
    let mut commit = Vec::new();
    let mut logical = 0u64;
    let wb1 = write_bytes();
    for _ in 0..500 {
        let mut wb = WriteBatch::default();
        for _ in 0..64 {
            let k = rng.next().to_be_bytes().to_vec();
            wb.put(Cf::Meta, [b"bench".as_slice(), &k].concat(), vec![7u8; 80]);
            logical += 13 + 80;
        }
        let t = Instant::now();
        kv.write(wb).unwrap();
        commit.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let amp = write_bytes()
        .checked_sub(wb1)
        .filter(|d| *d > 0)
        .map(|d| format!("{:.2}", d as f64 / logical as f64))
        .unwrap_or_else(|| "null".into());
    let keys: Vec<Vec<u8>> = kv
        .range(Cf::Nodes, &[], &[0xff; 33], 20_000)
        .unwrap()
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    let mut reads = Vec::new();
    for _ in 0..20_000 {
        let k = &keys[(rng.next() % keys.len() as u64) as usize];
        let t = Instant::now();
        assert!(kv.get(Cf::Nodes, k).unwrap().is_some());
        reads.push(t.elapsed().as_secs_f64() * 1e6);
    }
    let kv_size = dir_size(&dir.join("kv"));
    drop(kv);
    let _ = std::fs::remove_dir_all(&dir);

    println!(
        "{{\"env\":\"{env}\",\"engine\":\"{name}\",\"blocks\":{},\"items\":{txs},\"retain_versions\":64,\"blocks_per_s\":{:.1},\"block_ms_p50\":{:.3},\"block_ms_p99\":{:.3},\"bytes_written_per_block\":{},\"live_nodes\":{nodes},\"kv_dir_bytes\":{kv_size},\"reopen_ms\":{:.2},\"commit64_ms_p50\":{:.3},\"commit64_ms_p99\":{:.3},\"write_amp_raw_batches\":{},\"get_us_p50\":{:.2},\"get_us_p99\":{:.2}}}",
        blocks.len(),
        blocks.len() as f64 / total_s,
        pct(&mut lat.clone(), 0.5),
        pct(&mut lat, 0.99),
        disk_written
            .map(|d| (d / blocks.len() as u64).to_string())
            .unwrap_or_else(|| "null".into()),
        reopen_ms,
        pct(&mut commit.clone(), 0.5),
        pct(&mut commit, 0.99),
        amp,
        pct(&mut reads.clone(), 0.5),
        pct(&mut reads, 0.99)
    );
}

fn main() {
    let env = std::env::var("AEGIS_BENCH_ENV").unwrap_or_else(|_| "dev-laptop".into());
    let n: u64 = std::env::var("AEGIS_BENCH_BLOCKS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(2_000);
    let blocks = workload(0xbe7c, n);
    #[cfg(feature = "rocksdb")]
    bench(
        "rocksdb",
        |p| aegis_storage::RocksKv::open(p).unwrap(),
        &blocks,
        &env,
    );
    #[cfg(feature = "mdbx")]
    bench(
        "mdbx",
        |p| aegis_storage::MdbxKv::open(p).unwrap(),
        &blocks,
        &env,
    );
    let _ = (&blocks, &env);
}
