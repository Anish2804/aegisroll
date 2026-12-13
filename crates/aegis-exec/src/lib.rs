//! Block executors. Phase 1: the durable serial executor (STF + WAL + atomic KV commit +
//! recovery), the reference the Phase 5 Block-STM executor must match bit for bit.
//!
//! Normative: `docs/specs/storage.md` §5, `docs/specs/stf.md`.
#![forbid(unsafe_code)]

pub mod executor;
pub mod wire;

pub use executor::{ExecConfig, ExecError, Head, RecoveryReport, SerialExecutor};
pub use wire::Block;
