//! The pure, deterministic state-transition function shared bit-for-bit by the node and the SP1 zkVM guest.
//!
//! Implementation phase: Phase 1 (see `docs/PLAN.md`). Until then this crate is an
//! intentionally empty skeleton: it exports nothing and makes no behavioural claims.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
