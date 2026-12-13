//! Canonical, strict binary encoding (normative: `docs/specs/protocol.md` §1).
//!
//! Fixed-width big-endian integers, fixed-size byte arrays, no varints. The [`Reader`] rejects
//! truncated input and, via [`Reader::finish`], trailing bytes, so every value has exactly one
//! accepted encoding.

extern crate alloc;
use alloc::vec::Vec;

/// Decoding failures. Every variant means "not the canonical encoding of any valid value".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// Input ended before the value was complete.
    UnexpectedEnd,
    /// Bytes remained after a complete value.
    TrailingBytes,
    /// Unsupported encoding version.
    UnknownVersion(u8),
    /// Unknown type tag.
    UnknownType(u8),
    /// A length prefix exceeds its allowed maximum.
    TooLong,
    /// A field violates a canonical-form rule (named by the message).
    NonCanonical(&'static str),
    /// The signature is not in canonical form.
    Signature(aegis_crypto::SignatureError),
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::UnexpectedEnd => f.write_str("unexpected end of input"),
            Self::TrailingBytes => f.write_str("trailing bytes after value"),
            Self::UnknownVersion(v) => write!(f, "unknown encoding version {v}"),
            Self::UnknownType(t) => write!(f, "unknown type tag 0x{t:02x}"),
            Self::TooLong => f.write_str("length prefix exceeds maximum"),
            Self::NonCanonical(why) => write!(f, "non-canonical encoding: {why}"),
            Self::Signature(e) => write!(f, "invalid signature: {e}"),
        }
    }
}

/// Append-only canonical writer.
#[derive(Default, Debug)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    /// A writer with pre-allocated capacity.
    pub fn with_capacity(n: usize) -> Self {
        Self {
            buf: Vec::with_capacity(n),
        }
    }
    /// Writes one byte.
    pub fn u8(&mut self, x: u8) -> &mut Self {
        self.buf.push(x);
        self
    }
    /// Writes a big-endian `u16`.
    pub fn u16(&mut self, x: u16) -> &mut Self {
        self.buf.extend_from_slice(&x.to_be_bytes());
        self
    }
    /// Writes a big-endian `u32`.
    pub fn u32(&mut self, x: u32) -> &mut Self {
        self.buf.extend_from_slice(&x.to_be_bytes());
        self
    }
    /// Writes a big-endian `u64`.
    pub fn u64(&mut self, x: u64) -> &mut Self {
        self.buf.extend_from_slice(&x.to_be_bytes());
        self
    }
    /// Writes a big-endian `u128`.
    pub fn u128(&mut self, x: u128) -> &mut Self {
        self.buf.extend_from_slice(&x.to_be_bytes());
        self
    }
    /// Writes raw fixed-size bytes.
    pub fn bytes(&mut self, b: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(b);
        self
    }
    /// The encoded bytes.
    pub fn finish(self) -> Vec<u8> {
        self.buf
    }
}

/// Strict reader over a byte slice.
#[derive(Debug)]
pub struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    /// Starts reading `input`.
    pub fn new(input: &'a [u8]) -> Self {
        Self { rest: input }
    }
    /// Reads exactly `n` bytes.
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        if self.rest.len() < n {
            return Err(DecodeError::UnexpectedEnd);
        }
        let (head, tail) = self.rest.split_at(n);
        self.rest = tail;
        Ok(head)
    }
    /// Reads a fixed-size array.
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }
    /// Reads one byte.
    pub fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.array::<1>()?[0])
    }
    /// Reads a big-endian `u16`.
    pub fn u16(&mut self) -> Result<u16, DecodeError> {
        Ok(u16::from_be_bytes(self.array()?))
    }
    /// Reads a big-endian `u32`.
    pub fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_be_bytes(self.array()?))
    }
    /// Reads a big-endian `u64`.
    pub fn u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_be_bytes(self.array()?))
    }
    /// Reads a big-endian `u128`.
    pub fn u128(&mut self) -> Result<u128, DecodeError> {
        Ok(u128::from_be_bytes(self.array()?))
    }
    /// Bytes not yet consumed.
    pub fn remaining(&self) -> usize {
        self.rest.len()
    }
    /// Succeeds only if every byte was consumed.
    pub fn finish(self) -> Result<(), DecodeError> {
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err(DecodeError::TrailingBytes)
        }
    }
}
