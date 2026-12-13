//! Authenticated state tree (sparse Merkle, Keccak-256) with batched updates, multiproofs and a naive reference tree for differential testing.
//!
//! Implementation phase: Phase 1 (see `docs/PLAN.md`). Until then this crate is an
//! intentionally empty skeleton: it exports nothing and makes no behavioural claims.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
