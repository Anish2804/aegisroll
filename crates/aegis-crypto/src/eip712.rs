//! EIP-712 typed-data hashing for AegisRoll (normative: `docs/specs/protocol.md` §4).
//!
//! Domain: `EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)`
//! with `name = "AegisRoll"`, `version = "1"`, `chainId` = the **L1** chain id and
//! `verifyingContract` = the RollupCore address. Digest: `keccak256(0x19 ‖ 0x01 ‖ domain ‖ struct)`.

use crate::hash::{B256, keccak256};
use crate::secp256k1::Address;

/// `keccak256("EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)")`
pub const DOMAIN_TYPEHASH_STR: &str =
    "EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)";
/// Domain `name`.
pub const DOMAIN_NAME: &str = "AegisRoll";
/// Domain `version`.
pub const DOMAIN_VERSION: &str = "1";

/// The parameters that identify one AegisRoll deployment for signing purposes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Domain {
    /// L1 chain id (31337 Anvil, 11155111 Sepolia).
    pub l1_chain_id: u64,
    /// RollupCore contract address on L1.
    pub verifying_contract: Address,
}

impl Domain {
    /// The EIP-712 domain separator.
    pub fn separator(&self) -> B256 {
        let mut buf = [0u8; 32 * 5];
        buf[0..32].copy_from_slice(&keccak256(DOMAIN_TYPEHASH_STR.as_bytes()));
        buf[32..64].copy_from_slice(&keccak256(DOMAIN_NAME.as_bytes()));
        buf[64..96].copy_from_slice(&keccak256(DOMAIN_VERSION.as_bytes()));
        buf[96..128].copy_from_slice(&word_u64(self.l1_chain_id));
        buf[128..160].copy_from_slice(&word_address(&self.verifying_contract));
        keccak256(&buf)
    }
}

/// `keccak256(0x19 ‖ 0x01 ‖ domainSeparator ‖ structHash)`.
pub fn digest(domain_separator: &B256, struct_hash: &B256) -> B256 {
    let mut buf = [0u8; 66];
    buf[0] = 0x19;
    buf[1] = 0x01;
    buf[2..34].copy_from_slice(domain_separator);
    buf[34..66].copy_from_slice(struct_hash);
    keccak256(&buf)
}

/// ABI word for an unsigned integer up to 64 bits (left-padded, big-endian).
pub fn word_u64(x: u64) -> B256 {
    let mut w = [0u8; 32];
    w[24..].copy_from_slice(&x.to_be_bytes());
    w
}

/// ABI word for a `uint128`.
pub fn word_u128(x: u128) -> B256 {
    let mut w = [0u8; 32];
    w[16..].copy_from_slice(&x.to_be_bytes());
    w
}

/// ABI word for an `address`.
pub fn word_address(a: &Address) -> B256 {
    let mut w = [0u8; 32];
    w[12..].copy_from_slice(a);
    w
}
