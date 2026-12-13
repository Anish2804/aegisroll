//! Persistent storage: a key-value backend interface with column families and atomic batches,
//! a checksummed segmented write-ahead log, a versioned content-addressed node store with
//! safe pruning, and verified snapshots. A simulated file system and crash clock drive the
//! crash-injection tests deterministically.
//!
//! Normative: `docs/specs/storage.md`. Engine choice: ADR-0019.
#![forbid(unsafe_code)]

pub mod crc;
pub mod engines;
pub mod fs;
pub mod kv;
pub mod nodes;
pub mod snapshot;
pub mod wal;

#[cfg(feature = "mdbx")]
pub use engines::MdbxKv;
#[cfg(feature = "rocksdb")]
pub use engines::RocksKv;
pub use fs::{Clock, CrashClock, SimFs, StdFs, WalFs};
pub use kv::{Cf, Kv, MemKv, Op, WriteBatch};
pub use nodes::{KvNodes, prune, root_at, stage_version};
pub use wal::{Recovered, Wal, WalError};

#[cfg(test)]
#[allow(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::indexing_slicing
)]
mod tests;
