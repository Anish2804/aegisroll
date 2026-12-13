//! secp256k1 ECDSA with Ethereum conventions: address recovery from a 32-byte prehash,
//! `v ∈ {27, 28}`, and **low-s enforcement** (signature malleability is rejected, as in EIP-2).
//!
//! Normative: `docs/specs/tx-format.md` §"Signatures". Uses `k256` 0.13.4, the version SP1 6.10
//! patches, so recovery inside the zkVM guest uses the secp256k1 precompile (ADR-0005).

#[cfg(feature = "signing")]
use k256::ecdsa::SigningKey;
use k256::ecdsa::{RecoveryId, Signature as K256Signature, VerifyingKey};

use crate::hash::{B256, keccak256};

/// A 20-byte Ethereum-style address.
pub type Address = [u8; 20];

/// secp256k1 group order `n`, big-endian.
const N: [u8; 32] = [
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xfe,
    0xba, 0xae, 0xdc, 0xe6, 0xaf, 0x48, 0xa0, 0x3b, 0xbf, 0xd2, 0x5e, 0x8c, 0xd0, 0x36, 0x41, 0x41,
];
/// `n / 2` (floor), big-endian: the largest allowed `s`.
const HALF_N: [u8; 32] = [
    0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0x5d, 0x57, 0x6e, 0x73, 0x57, 0xa4, 0x50, 0x1d, 0xdf, 0xe9, 0x2f, 0x46, 0x68, 0x1b, 0x20, 0xa0,
];

/// A recoverable ECDSA signature in Ethereum layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Signature {
    /// `r`, big-endian.
    pub r: B256,
    /// `s`, big-endian; must satisfy `0 < s <= n/2`.
    pub s: B256,
    /// Recovery parity: 27 or 28.
    pub v: u8,
}

/// Why a signature was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignatureError {
    /// `v` is not 27 or 28.
    InvalidV,
    /// `s > n/2` (malleable form).
    HighS,
    /// `r` or `s` is zero or not below the group order.
    OutOfRange,
    /// No public key recovers from this signature and prehash.
    RecoveryFailed,
    /// The secret key is not a valid scalar (signing only).
    InvalidSecretKey,
}

impl core::fmt::Display for SignatureError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let msg = match self {
            Self::InvalidV => "signature v must be 27 or 28",
            Self::HighS => "signature s is in the upper half of the curve order (malleable)",
            Self::OutOfRange => "signature r or s is zero or not below the curve order",
            Self::RecoveryFailed => "no public key recovers from this signature",
            Self::InvalidSecretKey => "secret key is not a valid secp256k1 scalar",
        };
        f.write_str(msg)
    }
}

fn is_zero(x: &B256) -> bool {
    x.iter().all(|b| *b == 0)
}

impl Signature {
    /// Checks the canonical-form rules that do not need the curve: `v ∈ {27, 28}`,
    /// `0 < r < n`, `0 < s <= n/2`. Decoders call this so malleable encodings never enter the
    /// system.
    pub fn check_canonical(&self) -> Result<(), SignatureError> {
        if self.v != 27 && self.v != 28 {
            return Err(SignatureError::InvalidV);
        }
        if is_zero(&self.r) || is_zero(&self.s) || self.r >= N {
            return Err(SignatureError::OutOfRange);
        }
        // Big-endian byte arrays compare lexicographically = numerically.
        if self.s > HALF_N {
            return Err(SignatureError::HighS);
        }
        Ok(())
    }
}

/// The Ethereum address of an uncompressed public key: last 20 bytes of `keccak256(x ‖ y)`.
pub fn address_of(key: &VerifyingKey) -> Address {
    let point = key.to_encoded_point(false);
    let bytes = point.as_bytes(); // 0x04 ‖ x ‖ y
    let hash = keccak256(&bytes[1..]);
    let mut out = [0u8; 20];
    out.copy_from_slice(&hash[12..]);
    out
}

/// Recovers the signer address of `prehash`, enforcing the canonical-form rules first.
pub fn recover_address(prehash: &B256, sig: &Signature) -> Result<Address, SignatureError> {
    sig.check_canonical()?;
    let k_sig =
        K256Signature::from_scalars(sig.r, sig.s).map_err(|_| SignatureError::OutOfRange)?;
    let rec_id = RecoveryId::new(sig.v == 28, false);
    let key = VerifyingKey::recover_from_prehash(prehash, &k_sig, rec_id)
        .map_err(|_| SignatureError::RecoveryFailed)?;
    Ok(address_of(&key))
}

/// Signs `prehash` deterministically (RFC 6979) and returns a canonical low-s signature.
///
/// **Test/tooling only** (feature `signing`): not constant-time with k256 0.13 /
/// crypto-bigint 0.5 (RUSTSEC-2026-0387). Production keys sign via the Phase 3 signer (ADR-0016).
#[cfg(feature = "signing")]
pub fn sign_prehash(secret_key: &B256, prehash: &B256) -> Result<Signature, SignatureError> {
    let key =
        SigningKey::from_bytes(secret_key.into()).map_err(|_| SignatureError::InvalidSecretKey)?;
    let (sig, rec_id) = key
        .sign_prehash_recoverable(prehash)
        .map_err(|_| SignatureError::InvalidSecretKey)?;
    // k256 returns low-s; normalize defensively and flip parity if normalization happened.
    let (sig, y_odd) = match sig.normalize_s() {
        Some(n) => (n, !rec_id.is_y_odd()),
        None => (sig, rec_id.is_y_odd()),
    };
    let (r, s) = sig.split_bytes();
    let out = Signature {
        r: r.into(),
        s: s.into(),
        v: if y_odd { 28 } else { 27 },
    };
    out.check_canonical()?;
    Ok(out)
}

/// The address controlled by `secret_key` (feature `signing`).
#[cfg(feature = "signing")]
pub fn address_of_secret(secret_key: &B256) -> Result<Address, SignatureError> {
    let key =
        SigningKey::from_bytes(secret_key.into()).map_err(|_| SignatureError::InvalidSecretKey)?;
    Ok(address_of(key.verifying_key()))
}

#[cfg(test)]
// Test-only big-integer helpers do explicit byte arithmetic.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::arithmetic_side_effects
)]
mod tests {
    use super::*;
    use hex_literal::hex;
    use proptest::prelude::*;

    /// Anvil default account #0 (public, throwaway).
    const ANVIL0_SK: B256 =
        hex!("ac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80");
    const ANVIL0_ADDR: Address = hex!("f39fd6e51aad88f6f4ce6ab8827279cfffb92266");

    #[test]
    fn known_address() {
        assert_eq!(address_of_secret(&ANVIL0_SK).unwrap(), ANVIL0_ADDR);
    }

    #[test]
    fn half_n_is_floor_of_n_over_2() {
        // n is odd, so 2 * HALF_N + 1 == n.
        let mut carry = 1u16;
        let mut doubled = [0u8; 32];
        for i in (0..32).rev() {
            let v = u16::from(HALF_N[i]) * 2 + carry;
            doubled[i] = (v & 0xff) as u8;
            carry = v >> 8;
        }
        assert_eq!(carry, 0);
        assert_eq!(doubled, N);
    }

    #[test]
    fn high_s_twin_is_rejected() {
        let digest = keccak256(b"malleability");
        let sig = sign_prehash(&ANVIL0_SK, &digest).unwrap();
        // s' = n - s, v flipped: a valid ECDSA signature for the same key, but malleable.
        let mut s2 = [0u8; 32];
        let mut borrow = 0i16;
        for i in (0..32).rev() {
            let mut v = i16::from(N[i]) - i16::from(sig.s[i]) - borrow;
            borrow = if v < 0 {
                v += 256;
                1
            } else {
                0
            };
            s2[i] = v as u8;
        }
        let twin = Signature {
            r: sig.r,
            s: s2,
            v: if sig.v == 27 { 28 } else { 27 },
        };
        assert_eq!(recover_address(&digest, &twin), Err(SignatureError::HighS));
    }

    #[test]
    fn rejects_bad_v_and_zero_values() {
        let digest = keccak256(b"x");
        let sig = sign_prehash(&ANVIL0_SK, &digest).unwrap();
        for v in [0u8, 1, 26, 29, 35] {
            assert_eq!(
                recover_address(&digest, &Signature { v, ..sig }),
                Err(SignatureError::InvalidV)
            );
        }
        assert_eq!(
            recover_address(&digest, &Signature { r: [0; 32], ..sig }),
            Err(SignatureError::OutOfRange)
        );
        assert_eq!(
            recover_address(&digest, &Signature { r: N, ..sig }),
            Err(SignatureError::OutOfRange)
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        #[test]
        fn sign_recover_roundtrip(sk in prop::array::uniform32(1u8..), msg in prop::collection::vec(any::<u8>(), 0..64)) {
            let digest = keccak256(&msg);
            if let Ok(addr) = address_of_secret(&sk) {
                let sig = sign_prehash(&sk, &digest).unwrap();
                prop_assert!(sig.s <= HALF_N);
                prop_assert_eq!(recover_address(&digest, &sig).unwrap(), addr);
                // A different digest recovers a different address (or fails).
                let other = keccak256(&[msg.as_slice(), b"!"].concat());
                prop_assert_ne!(recover_address(&other, &sig).ok(), Some(addr));
            }
        }
    }
}
