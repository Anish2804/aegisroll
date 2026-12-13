//! Authenticated state tree: a path-compressed sparse Merkle tree over 256-bit keys with
//! Keccak-256 and domain separation, batched updates, multiproofs, and a naive reference for
//! differential testing. `no_std`: the zkVM guest runs the same update code over a partial tree
//! rebuilt from a multiproof.
//!
//! Normative: `docs/specs/state-tree.md` (design decision: ADR-0017).
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]

pub mod hash;
pub mod node;
pub mod proof;
pub mod reference;
pub mod tree;

pub use hash::EMPTY;
pub use node::{MemStore, Node, NodeSource, TreeError};
pub use proof::{MultiProof, ProofItem, Verified, prove, verify};
pub use tree::{Update, UpdateBatch, apply, get};

#[cfg(test)]
// Test-only PRNG and index arithmetic.
#[allow(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_lossless,
    clippy::indexing_slicing
)]
mod tests;
