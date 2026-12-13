//! Core protocol types (transactions, L1 messages; blocks, batches and public values follow)
//! and their canonical, versioned, fixed-endian encoding. `no_std` so the SP1 guest can use it
//! unchanged.
//!
//! Normative definitions live in `docs/specs/`; this crate is implemented from those specs.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]

pub mod batch;
pub mod codec;
pub mod l1msg;
pub mod merkle;
pub mod tx;
pub mod withdrawal;

pub use aegis_crypto::{Address, B256, Signature};
pub use batch::BatchHeader;
pub use codec::DecodeError;
pub use l1msg::L1Message;
pub use tx::{Amount, AssetId, NATIVE_ASSET, PoolId, SignedTx, TxCommon, TxPayload, UnsignedTx};

#[cfg(test)]
mod tests;
