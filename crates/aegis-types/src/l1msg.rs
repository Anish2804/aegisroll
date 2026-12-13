//! Messages from the L1 queue (normative: `docs/specs/tx-format.md` §1, `public-values.md` §3).
//!
//! These are authenticated by the L1 queue hash chain, not by signatures, and the sequencer must
//! consume them in order. A forced transaction carries raw user-tx bytes that may be invalid; the
//! STF consumes such a message with a failure receipt and no state change.

extern crate alloc;
use alloc::vec::Vec;

use aegis_crypto::{Address, B256, keccak256};

use crate::codec::{DecodeError, Reader, Writer};
use crate::tx::{Amount, AssetId};

/// Maximum raw size of a forced transaction (enforced on L1 too).
pub const MAX_FORCED_TX_BYTES: usize = 1024;
/// Current L1 message encoding version.
pub const L1_MSG_VERSION: u8 = 1;

/// Type tags (disjoint from user-tx tags).
pub mod tag {
    /// Deposit.
    pub const DEPOSIT: u8 = 0x10;
    /// Forced transaction.
    pub const FORCED_TX: u8 = 0x11;
}

/// An L1 queue message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum L1Message {
    /// Bridge deposit credited to `l2_recipient`.
    Deposit {
        /// Position in the L1 queue.
        queue_index: u64,
        /// L1 depositor.
        l1_sender: Address,
        /// L2 recipient.
        l2_recipient: Address,
        /// Asset (0 = ETH).
        asset: AssetId,
        /// Amount in base units.
        amount: Amount,
    },
    /// A user tx submitted through L1 to bypass censorship.
    ForcedTx {
        /// Position in the L1 queue.
        queue_index: u64,
        /// L1 account that paid for the submission.
        l1_sender: Address,
        /// Raw tx bytes as submitted (possibly invalid).
        raw_tx: Vec<u8>,
    },
}

impl L1Message {
    /// Position in the L1 queue.
    pub fn queue_index(&self) -> u64 {
        match self {
            Self::Deposit { queue_index, .. } | Self::ForcedTx { queue_index, .. } => *queue_index,
        }
    }

    /// Canonical encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(96);
        w.u8(L1_MSG_VERSION);
        match self {
            Self::Deposit {
                queue_index,
                l1_sender,
                l2_recipient,
                asset,
                amount,
            } => {
                w.u8(tag::DEPOSIT)
                    .u64(*queue_index)
                    .bytes(l1_sender)
                    .bytes(l2_recipient)
                    .u32(*asset)
                    .u128(*amount);
            }
            Self::ForcedTx {
                queue_index,
                l1_sender,
                raw_tx,
            } => {
                // Length fits u16 by construction (MAX_FORCED_TX_BYTES); checked in decode.
                let len = u16::try_from(raw_tx.len()).unwrap_or(u16::MAX);
                w.u8(tag::FORCED_TX)
                    .u64(*queue_index)
                    .bytes(l1_sender)
                    .u16(len)
                    .bytes(raw_tx);
            }
        }
        w.finish()
    }

    /// Strict decoding.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new(bytes);
        let version = r.u8()?;
        if version != L1_MSG_VERSION {
            return Err(DecodeError::UnknownVersion(version));
        }
        let msg = match r.u8()? {
            tag::DEPOSIT => Self::Deposit {
                queue_index: r.u64()?,
                l1_sender: r.array()?,
                l2_recipient: r.array()?,
                asset: r.u32()?,
                amount: r.u128()?,
            },
            tag::FORCED_TX => {
                let queue_index = r.u64()?;
                let l1_sender = r.array()?;
                let len = usize::from(r.u16()?);
                if len > MAX_FORCED_TX_BYTES {
                    return Err(DecodeError::TooLong);
                }
                Self::ForcedTx {
                    queue_index,
                    l1_sender,
                    raw_tx: r.take(len)?.to_vec(),
                }
            }
            other => return Err(DecodeError::UnknownType(other)),
        };
        r.finish()?;
        Ok(msg)
    }

    /// `keccak256(canonical encoding)`: the value folded into the L1 queue hash chain.
    pub fn hash(&self) -> B256 {
        keccak256(&self.encode())
    }
}
