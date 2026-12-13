//! Cryptographic primitives for AegisRoll: hashing with domain separation now; signatures
//! (secp256k1, EIP-712) and Merkle utilities from Phase 1 on.
//!
//! The hash function is Keccak-256 (ADR-0005): it is native on L1 (cheap to recompute in
//! Solidity) and accelerated by SP1's patched `tiny-keccak` inside the zkVM guest. This crate
//! is `no_std` and must stay deterministic and platform-independent.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]

pub mod hash;

pub use hash::{B256, DomainTag, domain_hash, keccak256};
