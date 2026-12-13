//! Core protocol types (transactions, blocks, batches, public values) and their canonical,
//! versioned, fixed-endian encoding. `no_std` so the SP1 guest can use it unchanged.
//!
//! Implementation phase: Phase 1 (see `docs/PLAN.md`). The normative definitions live in
//! `docs/specs/tx-format.md`, `docs/specs/batch-format.md` and `docs/specs/public-values.md`;
//! this crate is implemented from those specs, not the other way round.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
