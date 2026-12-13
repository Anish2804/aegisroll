//! Cryptographic primitives for AegisRoll: Keccak-256 with domain separation, secp256k1
//! (Ethereum conventions, low-s) and EIP-712 typed-data hashing.
//!
//! The hash function is Keccak-256 (ADR-0005): it is native on L1 (cheap to recompute in
//! Solidity) and accelerated by SP1's patched `tiny-keccak` inside the zkVM guest. This crate
//! is `no_std` and must stay deterministic and platform-independent.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]

pub mod eip712;
pub mod hash;
pub mod secp256k1;

pub use hash::{B256, DomainTag, domain_hash, keccak256};
pub use secp256k1::{Address, Signature, SignatureError, recover_address};
