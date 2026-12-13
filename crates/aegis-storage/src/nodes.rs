//! Versioned, content-addressed tree-node store on a [`Kv`] (normative:
//! `docs/specs/storage.md` §3).
//!
//! - `Nodes`: `hash → birth u64 ‖ node`. `birth` is the last version that (re)created the node.
//! - `Stale`: `version u64 ‖ hash → []`: the node stopped being reachable at `version`.
//! - `Roots`: `version u64 → root`, for every retained version.
//!
//! Pruning to `oldest` (keep versions `>= oldest`) deletes each stale entry `(v, h)` with
//! `v <= oldest`, and deletes node `h` only if `birth(h) <= v`. A node that went stale and was
//! later re-created (same content, so same hash) is therefore kept. Content addressing makes
//! that possible, and it is why naive "delete stale" would be unsafe.

use std::io;

use aegis_crypto::B256;
use aegis_state::{Node, NodeSource, TreeError, UpdateBatch};

use crate::kv::{Cf, Kv, WriteBatch};

/// Node value encoding: `birth u64 · tag u8 · body` (tag 0: `key[32] · value`; 1: `left · right`).
pub fn encode_node(birth: u64, node: &Node) -> Vec<u8> {
    let mut v = Vec::with_capacity(73);
    v.extend_from_slice(&birth.to_be_bytes());
    match node {
        Node::Leaf { key, value } => {
            v.push(0);
            v.extend_from_slice(key);
            v.extend_from_slice(value);
        }
        Node::Internal { left, right } => {
            v.push(1);
            v.extend_from_slice(left);
            v.extend_from_slice(right);
        }
    }
    v
}

/// Inverse of [`encode_node`].
pub fn decode_node(b: &[u8]) -> Option<(u64, Node)> {
    let birth = u64::from_be_bytes(b.get(..8)?.try_into().ok()?);
    let body = b.get(9..)?;
    let node = match *b.get(8)? {
        0 if body.len() > 32 => Node::Leaf {
            key: body[..32].try_into().ok()?,
            value: body[32..].to_vec(),
        },
        1 if body.len() == 64 => Node::Internal {
            left: body[..32].try_into().ok()?,
            right: body[32..].try_into().ok()?,
        },
        _ => return None,
    };
    Some((birth, node))
}

fn stale_key(version: u64, h: &B256) -> Vec<u8> {
    [version.to_be_bytes().as_slice(), h.as_slice()].concat()
}

/// Read access to the tree through a [`Kv`]. Every node read is hash-checked.
#[derive(Debug, Clone)]
pub struct KvNodes<K> {
    /// Backend.
    pub kv: K,
}

impl<K: Kv> NodeSource for KvNodes<K> {
    fn get(&self, hash: &B256) -> Result<Option<Node>, TreeError> {
        match self
            .kv
            .get(Cf::Nodes, hash)
            .map_err(|_| TreeError::Storage)?
        {
            None => Ok(None),
            Some(b) => {
                let (_, node) =
                    decode_node(&b).ok_or(TreeError::Corrupt("undecodable stored node"))?;
                if node.hash() != *hash {
                    return Err(TreeError::Corrupt("stored node does not match its hash"));
                }
                Ok(Some(node))
            }
        }
    }
}

/// Adds the KV writes that commit `batch` as `version` (nodes, stale index, root) to `wb`.
pub fn stage_version(wb: &mut WriteBatch, version: u64, batch: &UpdateBatch) {
    for (h, node) in &batch.new_nodes {
        wb.put(Cf::Nodes, h.to_vec(), encode_node(version, node));
    }
    for h in &batch.stale {
        // A hash both replaced and (re)created in the same version stays live: never index it.
        if batch.new_nodes.iter().any(|(n, _)| n == h) {
            continue;
        }
        wb.put(Cf::Stale, stale_key(version, h), Vec::new());
    }
    wb.put(
        Cf::Roots,
        version.to_be_bytes().to_vec(),
        batch.root.to_vec(),
    );
}

/// Meta key of the prune cursor `P`: every stale entry with version `< P` has been processed
/// and every root `< P` deleted. Stale entries are only ever written for the current (newest)
/// version, so nothing below `P` can appear later.
pub const PRUNE_CURSOR: &[u8] = b"pruned";

/// Deletes everything only needed by versions `< oldest`. Idempotent and resumable; processes at
/// most `limit` stale entries per call and returns how many it handled. Scans start at the
/// persisted cursor, so LSM tombstones left by earlier prunes are never re-scanned.
pub fn prune<K: Kv>(kv: &K, oldest: u64, limit: usize) -> io::Result<usize> {
    let cursor = match kv.get(Cf::Meta, PRUNE_CURSOR)? {
        None => 0,
        Some(b) => u64::from_be_bytes(b.as_slice().try_into().map_err(io::Error::other)?),
    };
    if cursor > oldest {
        return Ok(0);
    }
    let start = stale_key(cursor, &[0u8; 32]);
    let end = stale_key(oldest.saturating_add(1), &[0u8; 32]);
    let entries = kv.range(Cf::Stale, &start, &end, limit)?;
    let mut wb = WriteBatch::default();
    for (k, _) in &entries {
        let (vb, hb) = k.split_at(8);
        let version = u64::from_be_bytes(vb.try_into().map_err(io::Error::other)?);
        if let Some(stored) = kv.get(Cf::Nodes, hb)? {
            let (birth, _) =
                decode_node(&stored).ok_or_else(|| io::Error::other("undecodable stored node"))?;
            if birth <= version {
                wb.delete(Cf::Nodes, hb.to_vec());
            }
        }
        wb.delete(Cf::Stale, k.clone());
    }
    let n = entries.len();
    if n < limit {
        // Everything up to `oldest` is handled: drop old roots and advance the cursor.
        for (k, _) in kv.range(
            Cf::Roots,
            &cursor.to_be_bytes(),
            &oldest.to_be_bytes(),
            usize::MAX,
        )? {
            wb.delete(Cf::Roots, k);
        }
        wb.put(
            Cf::Meta,
            PRUNE_CURSOR.to_vec(),
            oldest.to_be_bytes().to_vec(),
        );
    }
    kv.write(wb)?;
    Ok(n)
}

/// Root of a retained version.
pub fn root_at<K: Kv>(kv: &K, version: u64) -> io::Result<Option<B256>> {
    match kv.get(Cf::Roots, &version.to_be_bytes())? {
        None => Ok(None),
        Some(r) => r.as_slice().try_into().map(Some).map_err(io::Error::other),
    }
}
