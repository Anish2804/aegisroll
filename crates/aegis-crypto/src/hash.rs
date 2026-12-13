//! Keccak-256 and domain-separated hashing.
//!
//! Normative definition: `docs/specs/protocol.md` §"Hashing and domain separation".
//!
//! `domain_hash(tag, data) = keccak256(keccak256(tag) || data)`
//!
//! The tag is hashed to a fixed 32-byte prefix, so the encoding `(tag, data)` is unambiguous
//! (no length-extension or concatenation ambiguity between tag and data), and two different tags
//! can only collide if Keccak-256 does. Tags are ASCII strings of the form `AEGIS/v1/<purpose>`.

use tiny_keccak::{Hasher, Keccak};

/// A 32-byte hash output.
pub type B256 = [u8; 32];

/// A domain-separation tag. Construct only from `'static` ASCII strings so tags are
/// reviewable constants and never derived from untrusted input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DomainTag(&'static str);

impl DomainTag {
    /// Creates a tag. The string must start with `AEGIS/v` (checked at compile time when used
    /// in a `const`).
    pub const fn new(tag: &'static str) -> Self {
        let b = tag.as_bytes();
        assert!(
            b.len() > 7
                && b[0] == b'A'
                && b[1] == b'E'
                && b[2] == b'G'
                && b[3] == b'I'
                && b[4] == b'S'
                && b[5] == b'/'
                && b[6] == b'v',
            "domain tags must start with \"AEGIS/v\""
        );
        Self(tag)
    }

    /// The tag string.
    pub const fn as_str(&self) -> &'static str {
        self.0
    }
}

/// Plain Keccak-256 (the Ethereum variant, not NIST SHA3-256).
pub fn keccak256(data: &[u8]) -> B256 {
    let mut out = [0u8; 32];
    let mut k = Keccak::v256();
    k.update(data);
    k.finalize(&mut out);
    out
}

/// Domain-separated Keccak-256: `keccak256(keccak256(tag) || data)`.
pub fn domain_hash(tag: DomainTag, data: &[u8]) -> B256 {
    let prefix = keccak256(tag.as_str().as_bytes());
    let mut out = [0u8; 32];
    let mut k = Keccak::v256();
    k.update(&prefix);
    k.update(data);
    k.finalize(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use hex_literal::hex;
    use proptest::prelude::*;

    const TAG_A: DomainTag = DomainTag::new("AEGIS/v1/test-a");
    const TAG_B: DomainTag = DomainTag::new("AEGIS/v1/test-b");

    #[test]
    fn keccak256_known_answers() {
        // Ethereum Keccak-256 test vectors (empty string and "abc").
        assert_eq!(
            keccak256(b""),
            hex!("c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470")
        );
        assert_eq!(
            keccak256(b"abc"),
            hex!("4e03657aea45a94fc7d47ba826c8d667c0d1e6e33a64a036ec44f58fa12d6c45")
        );
    }

    #[test]
    fn domain_hash_matches_definition() {
        let mut buf = keccak256(TAG_A.as_str().as_bytes()).to_vec();
        buf.extend_from_slice(b"payload");
        assert_eq!(domain_hash(TAG_A, b"payload"), keccak256(&buf));
    }

    #[test]
    fn cross_language_vector_matches_solidity() {
        // Same vector is asserted in contracts/test/unit/AegisHash.t.sol (and was produced
        // independently with Foundry's `cast keccak`). If this changes, L1 and L2 disagree.
        assert_eq!(
            domain_hash(TAG_A, b"payload"),
            hex!("665c7b1d7647a13eb3b19290be2c7b81409c1de7fe99272176e95d5612ad17de")
        );
    }

    #[test]
    #[should_panic(expected = "AEGIS/v")]
    fn rejects_unprefixed_tags() {
        let _ = DomainTag::new("not-a-tag");
    }

    proptest! {
        #[test]
        fn distinct_tags_separate_domains(data in proptest::collection::vec(any::<u8>(), 0..256)) {
            prop_assert_ne!(domain_hash(TAG_A, &data), domain_hash(TAG_B, &data));
            prop_assert_ne!(domain_hash(TAG_A, &data), keccak256(&data));
        }
    }
}
