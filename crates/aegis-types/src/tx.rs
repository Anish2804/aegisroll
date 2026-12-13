//! User transactions (normative: `docs/specs/tx-format.md`).
//!
//! Layout (version 1, all integers big-endian, 155 bytes total):
//! `version u8 · type u8 · nonce u64 · maxFee u128 · priorityFee u128 · deadline u64`
//! (50 bytes) · type-specific payload (40 bytes) · `r[32] · s[32] · v u8` (65 bytes).

extern crate alloc;
use alloc::vec::Vec;

#[cfg(feature = "signing")]
use aegis_crypto::SignatureError;
use aegis_crypto::eip712::{self, Domain, word_address, word_u64, word_u128};
use aegis_crypto::{Address, B256, Signature, keccak256, recover_address};

use crate::codec::{DecodeError, Reader, Writer};

/// Integer amount in base units (never floating point).
pub type Amount = u128;
/// Asset identifier; [`NATIVE_ASSET`] is ETH.
pub type AssetId = u32;
/// AMM pool identifier.
pub type PoolId = u32;
/// Native ETH.
pub const NATIVE_ASSET: AssetId = 0;
/// Current transaction encoding version.
pub const TX_VERSION: u8 = 1;
/// Encoded size of every version-1 user transaction.
pub const TX_SIZE: usize = 155;

/// Type tags.
pub mod tag {
    /// Transfer.
    pub const TRANSFER: u8 = 0x01;
    /// AMM swap.
    pub const SWAP: u8 = 0x02;
    /// Withdrawal to L1.
    pub const WITHDRAW: u8 = 0x03;
}

/// Fields shared by all user transactions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TxCommon {
    /// Must equal the sender's current nonce.
    pub nonce: u64,
    /// Maximum total fee (base + priority) the sender will pay, in wei.
    pub max_fee: Amount,
    /// Tip to the block leader, in wei (capped by `max_fee - base_fee`).
    pub priority_fee: Amount,
    /// Latest L2 block timestamp (seconds) at which the tx may be included.
    pub deadline: u64,
}

/// What a transaction does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TxPayload {
    /// Move `amount` of `asset` to `to`.
    Transfer {
        /// Recipient (non-zero).
        to: Address,
        /// Asset moved.
        asset: AssetId,
        /// Amount moved.
        amount: Amount,
    },
    /// Swap `amount_in` of `asset_in` through `pool`, receiving at least `min_amount_out`.
    Swap {
        /// Pool.
        pool: PoolId,
        /// Input asset (must be one of the pool's two assets).
        asset_in: AssetId,
        /// Input amount.
        amount_in: Amount,
        /// Slippage bound on the output.
        min_amount_out: Amount,
    },
    /// Burn `amount` of `asset` on L2, claimable by `l1_recipient` on L1 once finalized.
    Withdraw {
        /// L1 recipient (non-zero).
        l1_recipient: Address,
        /// Asset withdrawn.
        asset: AssetId,
        /// Amount withdrawn.
        amount: Amount,
    },
}

/// A transaction without its signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UnsignedTx {
    /// Common fields.
    pub common: TxCommon,
    /// Action.
    pub payload: TxPayload,
}

/// A signed user transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SignedTx {
    /// The signed content.
    pub tx: UnsignedTx,
    /// EIP-712 signature by the sender.
    pub sig: Signature,
}

const TRANSFER_TYPE: &str = "Transfer(uint64 nonce,uint128 maxFee,uint128 priorityFee,uint64 deadline,address to,uint32 asset,uint128 amount)";
const SWAP_TYPE: &str = "Swap(uint64 nonce,uint128 maxFee,uint128 priorityFee,uint64 deadline,uint32 pool,uint32 assetIn,uint128 amountIn,uint128 minAmountOut)";
const WITHDRAW_TYPE: &str = "Withdraw(uint64 nonce,uint128 maxFee,uint128 priorityFee,uint64 deadline,address l1Recipient,uint32 asset,uint128 amount)";

impl UnsignedTx {
    /// The type tag of the payload.
    pub fn type_tag(&self) -> u8 {
        match self.payload {
            TxPayload::Transfer { .. } => tag::TRANSFER,
            TxPayload::Swap { .. } => tag::SWAP,
            TxPayload::Withdraw { .. } => tag::WITHDRAW,
        }
    }

    /// EIP-712 `hashStruct(message)`: `keccak256(typeHash ‖ encodeData(fields…))`.
    pub fn struct_hash(&self) -> B256 {
        let type_str = match self.payload {
            TxPayload::Transfer { .. } => TRANSFER_TYPE,
            TxPayload::Swap { .. } => SWAP_TYPE,
            TxPayload::Withdraw { .. } => WITHDRAW_TYPE,
        };
        let c = &self.common;
        let mut buf = Vec::with_capacity(32 * 9);
        buf.extend_from_slice(&keccak256(type_str.as_bytes()));
        buf.extend_from_slice(&word_u64(c.nonce));
        buf.extend_from_slice(&word_u128(c.max_fee));
        buf.extend_from_slice(&word_u128(c.priority_fee));
        buf.extend_from_slice(&word_u64(c.deadline));
        match self.payload {
            TxPayload::Transfer {
                to: addr,
                asset,
                amount,
            }
            | TxPayload::Withdraw {
                l1_recipient: addr,
                asset,
                amount,
            } => {
                buf.extend_from_slice(&word_address(&addr));
                buf.extend_from_slice(&word_u64(u64::from(asset)));
                buf.extend_from_slice(&word_u128(amount));
            }
            TxPayload::Swap {
                pool,
                asset_in,
                amount_in,
                min_amount_out,
            } => {
                buf.extend_from_slice(&word_u64(u64::from(pool)));
                buf.extend_from_slice(&word_u64(u64::from(asset_in)));
                buf.extend_from_slice(&word_u128(amount_in));
                buf.extend_from_slice(&word_u128(min_amount_out));
            }
        }
        keccak256(&buf)
    }

    /// The EIP-712 digest the sender signs.
    pub fn signing_hash(&self, domain: &Domain) -> B256 {
        eip712::digest(&domain.separator(), &self.struct_hash())
    }

    fn encode_into(&self, w: &mut Writer) {
        let c = &self.common;
        w.u8(TX_VERSION)
            .u8(self.type_tag())
            .u64(c.nonce)
            .u128(c.max_fee)
            .u128(c.priority_fee)
            .u64(c.deadline);
        match self.payload {
            TxPayload::Transfer { to, asset, amount } => {
                w.bytes(&to).u32(asset).u128(amount);
            }
            TxPayload::Swap {
                pool,
                asset_in,
                amount_in,
                min_amount_out,
            } => {
                w.u32(pool)
                    .u32(asset_in)
                    .u128(amount_in)
                    .u128(min_amount_out);
            }
            TxPayload::Withdraw {
                l1_recipient,
                asset,
                amount,
            } => {
                w.bytes(&l1_recipient).u32(asset).u128(amount);
            }
        }
    }

    /// Signs with `secret_key` under `domain` (feature `signing`: tests and tooling only,
    /// see ADR-0016; protocol code only verifies).
    #[cfg(feature = "signing")]
    pub fn sign(self, domain: &Domain, secret_key: &B256) -> Result<SignedTx, SignatureError> {
        let sig = aegis_crypto::secp256k1::sign_prehash(secret_key, &self.signing_hash(domain))?;
        Ok(SignedTx { tx: self, sig })
    }
}

impl SignedTx {
    /// Canonical encoding (exactly [`TX_SIZE`] bytes).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(TX_SIZE);
        self.tx.encode_into(&mut w);
        w.bytes(&self.sig.r).bytes(&self.sig.s).u8(self.sig.v);
        w.finish()
    }

    /// Strict decoding: rejects wrong version/type/length, trailing bytes, zero recipients and
    /// non-canonical (incl. high-s) signatures.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new(bytes);
        let version = r.u8()?;
        if version != TX_VERSION {
            return Err(DecodeError::UnknownVersion(version));
        }
        let ty = r.u8()?;
        let common = TxCommon {
            nonce: r.u64()?,
            max_fee: r.u128()?,
            priority_fee: r.u128()?,
            deadline: r.u64()?,
        };
        let payload = match ty {
            tag::TRANSFER => {
                let to: Address = r.array()?;
                if to == [0; 20] {
                    return Err(DecodeError::NonCanonical("transfer to the zero address"));
                }
                TxPayload::Transfer {
                    to,
                    asset: r.u32()?,
                    amount: r.u128()?,
                }
            }
            tag::SWAP => TxPayload::Swap {
                pool: r.u32()?,
                asset_in: r.u32()?,
                amount_in: r.u128()?,
                min_amount_out: r.u128()?,
            },
            tag::WITHDRAW => {
                let l1_recipient: Address = r.array()?;
                if l1_recipient == [0; 20] {
                    return Err(DecodeError::NonCanonical("withdrawal to the zero address"));
                }
                TxPayload::Withdraw {
                    l1_recipient,
                    asset: r.u32()?,
                    amount: r.u128()?,
                }
            }
            other => return Err(DecodeError::UnknownType(other)),
        };
        let sig = Signature {
            r: r.array()?,
            s: r.array()?,
            v: r.u8()?,
        };
        r.finish()?;
        sig.check_canonical().map_err(DecodeError::Signature)?;
        Ok(Self {
            tx: UnsignedTx { common, payload },
            sig,
        })
    }

    /// `keccak256(canonical encoding)`.
    pub fn hash(&self) -> B256 {
        keccak256(&self.encode())
    }

    /// Recovers the sender under `domain`.
    pub fn sender(&self, domain: &Domain) -> Result<Address, aegis_crypto::SignatureError> {
        recover_address(&self.tx.signing_hash(domain), &self.sig)
    }
}
