//! STF outcomes: per-item status codes (shared by node, guest and UI) and block-level errors.

use aegis_crypto::SignatureError;
use aegis_state::TreeError;

/// Receipt status (`u16` on the wire). 0 = success; 1–15 = included-but-failed user tx (fee and
/// nonce charged, no other effect); 16–31 = forced tx consumed without any state change;
/// 32–47 = deposit refunded to the L1 sender via the withdrawals tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum Status {
    /// Executed.
    Success = 0,
    /// Balance below the amount.
    InsufficientBalance = 1,
    /// Asset not in the registry.
    UnknownAsset = 2,
    /// Pool does not exist.
    UnknownPool = 3,
    /// `assetIn` is not one of the pool's assets.
    AssetNotInPool = 4,
    /// Output below `minAmountOut` (or zero).
    SlippageExceeded = 5,
    /// A checked arithmetic operation overflowed.
    Overflow = 6,
    /// Zero amount where it is not allowed (swap, withdrawal).
    ZeroAmount = 7,
    /// Forced tx: bytes are not a canonical user tx.
    ForcedDecode = 16,
    /// Forced tx: signature does not recover.
    ForcedSignature = 17,
    /// Forced tx: nonce mismatch.
    ForcedNonce = 18,
    /// Forced tx: fee below base fee or not payable.
    ForcedFee = 19,
    /// Forced tx: deadline passed.
    ForcedDeadline = 20,
    /// Deposit: asset not registered, refunded.
    DepositUnknownAssetRefunded = 32,
    /// Deposit: recipient balance would overflow, refunded.
    DepositOverflowRefunded = 33,
}

impl Status {
    /// Wire code.
    pub fn code(self) -> u16 {
        self as u16
    }
}

/// Why a user tx cannot be included at all (batch-invalid for sequenced txs; for forced txs,
/// mapped to a `Forced*` status).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    /// Signature does not recover under the domain.
    Signature(SignatureError),
    /// Nonce is not the account's current nonce (or the nonce space is exhausted).
    Nonce {
        /// Account nonce.
        expected: u64,
        /// Tx nonce.
        got: u64,
    },
    /// `maxFee < baseFee`.
    FeeBelowBase,
    /// ETH balance below the fee.
    FeeUnpayable,
    /// Block timestamp after the deadline.
    DeadlineExpired,
}

impl Reject {
    /// Status used when a forced tx is consumed for this reason.
    pub fn forced_status(self) -> Status {
        match self {
            Self::Signature(_) => Status::ForcedSignature,
            Self::Nonce { .. } => Status::ForcedNonce,
            Self::FeeBelowBase | Self::FeeUnpayable => Status::ForcedFee,
            Self::DeadlineExpired => Status::ForcedDeadline,
        }
    }
}

/// Block-level failure: the block (and its batch) is invalid, or the state is unreadable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StfError {
    /// A sequenced user tx cannot be included (item index, reason).
    InvalidTx(usize, Reject),
    /// An L1 message is out of queue order.
    QueueOrder {
        /// Next index according to state.
        expected: u64,
        /// Index carried by the message.
        got: u64,
    },
    /// Invalid genesis configuration.
    Genesis(&'static str),
    /// A stored value violates its encoding (indicates a bug or corruption).
    CorruptState(&'static str),
    /// Tree access failed (including access outside a proof's revealed paths).
    Tree(TreeError),
    /// Internal invariant violation.
    Internal(&'static str),
}

impl core::fmt::Display for StfError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidTx(i, r) => write!(f, "item {i}: tx cannot be included: {r:?}"),
            Self::QueueOrder { expected, got } => {
                write!(f, "L1 message {got} out of order (expected {expected})")
            }
            Self::Genesis(why) => write!(f, "invalid genesis: {why}"),
            Self::CorruptState(why) => write!(f, "corrupt state: {why}"),
            Self::Tree(e) => write!(f, "{e}"),
            Self::Internal(why) => write!(f, "internal error: {why}"),
        }
    }
}
