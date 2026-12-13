//! State key derivation and value encodings (normative: `docs/specs/state-tree.md` §2).
//!
//! One leaf per field: `key = domain_hash("AEGIS/v1/state-key", kind ‖ fields)`. Values are
//! fixed-width big-endian; a zero value is never stored (the leaf is deleted instead).

use aegis_crypto::{Address, B256, DomainTag, domain_hash};
use aegis_types::{AssetId, PoolId};

/// State-key derivation tag.
pub const STATE_KEY_TAG: DomainTag = DomainTag::new("AEGIS/v1/state-key");

/// Key kinds.
pub mod kind {
    /// Account nonce: `0x01 ‖ address`.
    pub const NONCE: u8 = 0x01;
    /// Balance: `0x02 ‖ address ‖ assetId`.
    pub const BALANCE: u8 = 0x02;
    /// AMM pool: `0x03 ‖ poolId`.
    pub const POOL: u8 = 0x03;
    /// Global singleton: `0x04 ‖ id`.
    pub const GLOBAL: u8 = 0x04;
    /// Asset registry: `0x05 ‖ assetId`, value = the L1 token address.
    pub const ASSET: u8 = 0x05;
}

/// Global singleton ids.
pub mod global {
    /// Burned base fees (`u128`): an unspendable sink that keeps L2 liabilities accountable.
    pub const FEE_SINK: u32 = 1;
    /// Index of the next L1 queue message to consume (`u64`).
    pub const L1_QUEUE_INDEX: u32 = 2;
    /// L1 queue hash-chain value after the last consumed message (`B256`).
    pub const L1_QUEUE_HASH: u32 = 3;
}

/// Key of an account nonce.
pub fn nonce_key(addr: &Address) -> B256 {
    let mut b = [0u8; 21];
    b[0] = kind::NONCE;
    b[1..].copy_from_slice(addr);
    domain_hash(STATE_KEY_TAG, &b)
}

/// Key of a balance.
pub fn balance_key(addr: &Address, asset: AssetId) -> B256 {
    let mut b = [0u8; 25];
    b[0] = kind::BALANCE;
    b[1..21].copy_from_slice(addr);
    b[21..].copy_from_slice(&asset.to_be_bytes());
    domain_hash(STATE_KEY_TAG, &b)
}

/// Key of an AMM pool.
pub fn pool_key(pool: PoolId) -> B256 {
    let mut b = [0u8; 5];
    b[0] = kind::POOL;
    b[1..].copy_from_slice(&pool.to_be_bytes());
    domain_hash(STATE_KEY_TAG, &b)
}

/// Key of a global singleton.
pub fn global_key(id: u32) -> B256 {
    let mut b = [0u8; 5];
    b[0] = kind::GLOBAL;
    b[1..].copy_from_slice(&id.to_be_bytes());
    domain_hash(STATE_KEY_TAG, &b)
}

/// Key of an asset-registry entry.
pub fn asset_key(asset: AssetId) -> B256 {
    let mut b = [0u8; 5];
    b[0] = kind::ASSET;
    b[1..].copy_from_slice(&asset.to_be_bytes());
    domain_hash(STATE_KEY_TAG, &b)
}

/// An AMM pool (constant product).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pool {
    /// First asset; `asset_a < asset_b`.
    pub asset_a: AssetId,
    /// Second asset.
    pub asset_b: AssetId,
    /// Reserve of `asset_a`.
    pub reserve_a: u128,
    /// Reserve of `asset_b`.
    pub reserve_b: u128,
    /// LP shares outstanding (liquidity ops arrive in a later phase; tracked from genesis).
    pub total_shares: u128,
}

/// Encoded pool size.
pub const POOL_LEN: usize = 56;

impl Pool {
    /// Canonical encoding: `assetA u32 · assetB u32 · reserveA u128 · reserveB u128 · totalShares u128`.
    pub fn encode(&self) -> [u8; POOL_LEN] {
        let mut b = [0u8; POOL_LEN];
        b[0..4].copy_from_slice(&self.asset_a.to_be_bytes());
        b[4..8].copy_from_slice(&self.asset_b.to_be_bytes());
        b[8..24].copy_from_slice(&self.reserve_a.to_be_bytes());
        b[24..40].copy_from_slice(&self.reserve_b.to_be_bytes());
        b[40..56].copy_from_slice(&self.total_shares.to_be_bytes());
        b
    }

    /// Strict decoding (exact length, `asset_a < asset_b`).
    pub fn decode(b: &[u8]) -> Option<Self> {
        let b: &[u8; POOL_LEN] = b.try_into().ok()?;
        let u32_at = |i: usize| {
            b.get(i..i.checked_add(4)?)?
                .try_into()
                .ok()
                .map(u32::from_be_bytes)
        };
        let u128_at = |i: usize| {
            b.get(i..i.checked_add(16)?)?
                .try_into()
                .ok()
                .map(u128::from_be_bytes)
        };
        let p = Self {
            asset_a: u32_at(0)?,
            asset_b: u32_at(4)?,
            reserve_a: u128_at(8)?,
            reserve_b: u128_at(24)?,
            total_shares: u128_at(40)?,
        };
        (p.asset_a < p.asset_b).then_some(p)
    }
}
