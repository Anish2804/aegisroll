//! Persistent storage: KV backend (RocksDB or MDBX per ADR), write-ahead log, crash recovery, snapshots and pruning.
//!
//! Implementation phase: Phase 1 (see `docs/PLAN.md`). Until then this crate is an
//! intentionally empty skeleton: it exports nothing and makes no behavioural claims.
#![forbid(unsafe_code)]
