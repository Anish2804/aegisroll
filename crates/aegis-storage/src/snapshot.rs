//! State snapshots (normative: `docs/specs/storage.md` §4): every node reachable from one root,
//! in depth-first order, with a trailing CRC-32C.
//!
//! `"AEGISSNP" · version u8 · height u64 · root[32] · count u64 · (len u32 · node)* · crc u32`
//!
//! Import never trusts the file. Every node is re-hashed, the graph must be exactly the tree
//! under the declared root (no missing, extra or unreachable nodes), and the result is written
//! in one atomic batch.

use std::collections::BTreeMap;
use std::io;

use aegis_crypto::B256;
use aegis_state::{EMPTY, Node, NodeSource};

use crate::crc::crc32c;
use crate::kv::{Cf, Kv, WriteBatch};
use crate::nodes::{KvNodes, decode_node, encode_node};

const MAGIC: &[u8; 8] = b"AEGISSNP";
const VERSION: u8 = 1;

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_owned())
}

/// Serializes the tree under `root` (state at `height`).
pub fn export<K: Kv>(kv: &K, height: u64, root: B256) -> io::Result<Vec<u8>> {
    let src = KvNodes {
        kv: kv.clone_handle(),
    };
    let mut nodes: Vec<Vec<u8>> = Vec::new();
    let mut stack = vec![root];
    while let Some(h) = stack.pop() {
        if h == EMPTY {
            continue;
        }
        let node = src
            .get(&h)
            .map_err(|e| io::Error::other(e.to_string()))?
            .ok_or_else(|| bad("missing node during export"))?;
        if let Node::Internal { left, right } = &node {
            stack.push(*right);
            stack.push(*left);
        }
        // Birth is local bookkeeping, not part of the snapshot: strip it.
        nodes.push(encode_node(0, &node).split_off(8));
    }
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&root);
    out.extend_from_slice(&(nodes.len() as u64).to_be_bytes());
    for n in &nodes {
        let len = u32::try_from(n.len()).map_err(io::Error::other)?;
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(n);
    }
    let crc = crc32c(&out);
    out.extend_from_slice(&crc.to_be_bytes());
    Ok(out)
}

/// Validates a snapshot and writes it into `kv` as version `height`. Returns `(height, root)`.
pub fn import<K: Kv>(kv: &K, bytes: &[u8]) -> io::Result<(u64, B256)> {
    let body_len = bytes
        .len()
        .checked_sub(4)
        .ok_or_else(|| bad("truncated snapshot"))?;
    let (body, crc) = bytes.split_at(body_len);
    if crc32c(body) != u32::from_be_bytes(crc.try_into().map_err(io::Error::other)?) {
        return Err(bad("snapshot checksum mismatch"));
    }
    let take = |pos: &mut usize, n: usize| -> io::Result<&[u8]> {
        let end = pos.checked_add(n).ok_or_else(|| bad("overflow"))?;
        let s = body
            .get(*pos..end)
            .ok_or_else(|| bad("truncated snapshot"))?;
        *pos = end;
        Ok(s)
    };
    let mut pos = 0usize;
    if take(&mut pos, 8)? != MAGIC || take(&mut pos, 1)? != [VERSION] {
        return Err(bad("not a v1 snapshot"));
    }
    let height = u64::from_be_bytes(take(&mut pos, 8)?.try_into().map_err(io::Error::other)?);
    let root: B256 = take(&mut pos, 32)?.try_into().map_err(io::Error::other)?;
    let count = u64::from_be_bytes(take(&mut pos, 8)?.try_into().map_err(io::Error::other)?);
    let mut by_hash: BTreeMap<B256, Node> = BTreeMap::new();
    for _ in 0..count {
        let len =
            u32::from_be_bytes(take(&mut pos, 4)?.try_into().map_err(io::Error::other)?) as usize;
        let enc = [0u64.to_be_bytes().as_slice(), take(&mut pos, len)?].concat();
        let (_, node) = decode_node(&enc).ok_or_else(|| bad("undecodable node"))?;
        if by_hash.insert(node.hash(), node).is_some() {
            return Err(bad("duplicate node"));
        }
    }
    if pos != body.len() {
        return Err(bad("trailing bytes"));
    }
    // Exactly the tree under `root`: walk it, consuming nodes.
    let mut stack = vec![root];
    let mut wb = WriteBatch::default();
    while let Some(h) = stack.pop() {
        if h == EMPTY {
            continue;
        }
        let node = by_hash
            .remove(&h)
            .ok_or_else(|| bad("snapshot is missing a reachable node"))?;
        if let Node::Internal { left, right } = &node {
            stack.push(*left);
            stack.push(*right);
        }
        wb.put(Cf::Nodes, h.to_vec(), encode_node(height, &node));
    }
    if !by_hash.is_empty() {
        return Err(bad("snapshot contains unreachable nodes"));
    }
    wb.put(Cf::Roots, height.to_be_bytes().to_vec(), root.to_vec());
    kv.write(wb)?;
    Ok((height, root))
}
