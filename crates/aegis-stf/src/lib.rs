//! The pure, deterministic state-transition function, shared bit-for-bit by the node and the
//! SP1 zkVM guest. `no_std`; checked `u128` arithmetic; no clock, randomness or hash-map
//! iteration.
//!
//! Normative: `docs/specs/stf.md`, `docs/specs/tx-format.md` §4–5, `docs/specs/state-tree.md` §2.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]

pub mod error;
pub mod exec;
pub mod genesis;
pub mod keys;
pub mod math;
pub mod state;

pub use error::{Reject, Status, StfError};
pub use exec::{
    BlockContext, BlockItem, BlockOutput, Receipt, SWAP_FEE_BPS, Withdrawal, apply_block,
    execute_block,
};
pub use genesis::Genesis;
pub use keys::Pool;

#[cfg(test)]
#[allow(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_lossless,
    clippy::indexing_slicing
)]
mod tests;
