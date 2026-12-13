//! Node-local block encoding for the WAL (not a consensus format; Phase 3 defines the
//! canonical block encoding, batch-format.md). Strict decoding: a WAL record that passes its
//! checksum but does not decode is corruption.

use aegis_crypto::eip712::Domain;
use aegis_stf::{BlockContext, BlockItem};
use aegis_types::codec::{DecodeError, Reader, Writer};
use aegis_types::{L1Message, SignedTx};

const VERSION: u8 = 1;

/// A block as the executor receives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// Header fields that enter the STF.
    pub ctx: BlockContext,
    /// Ordered items.
    pub items: Vec<BlockItem>,
}

impl Block {
    /// Encodes for the WAL.
    pub fn encode(&self) -> Vec<u8> {
        let c = &self.ctx;
        let mut w = Writer::with_capacity(128);
        w.u8(VERSION)
            .u64(c.number)
            .u64(c.timestamp)
            .u128(c.base_fee)
            .bytes(&c.leader)
            .u64(c.domain.l1_chain_id)
            .bytes(&c.domain.verifying_contract);
        w.u32(u32::try_from(self.items.len()).unwrap_or(u32::MAX));
        for it in &self.items {
            let (tag, bytes) = match it {
                BlockItem::Tx(t) => (0u8, t.encode()),
                BlockItem::L1(m) => (1u8, m.encode()),
            };
            w.u8(tag)
                .u32(u32::try_from(bytes.len()).unwrap_or(u32::MAX))
                .bytes(&bytes);
        }
        w.finish()
    }

    /// Strict decoding.
    pub fn decode(b: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new(b);
        let v = r.u8()?;
        if v != VERSION {
            return Err(DecodeError::UnknownVersion(v));
        }
        let ctx = BlockContext {
            number: r.u64()?,
            timestamp: r.u64()?,
            base_fee: r.u128()?,
            leader: r.array()?,
            domain: Domain {
                l1_chain_id: r.u64()?,
                verifying_contract: r.array()?,
            },
        };
        let n = r.u32()?;
        let mut items = Vec::new();
        for _ in 0..n {
            let tag = r.u8()?;
            let len = usize::try_from(r.u32()?).map_err(|_| DecodeError::TooLong)?;
            let bytes = r.take(len)?;
            items.push(match tag {
                0 => BlockItem::Tx(SignedTx::decode(bytes)?),
                1 => BlockItem::L1(L1Message::decode(bytes)?),
                t => return Err(DecodeError::UnknownType(t)),
            });
        }
        r.finish()?;
        Ok(Self { ctx, items })
    }
}
