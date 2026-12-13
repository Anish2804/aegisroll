//! Tree nodes and node sources (normative: `docs/specs/state-tree.md` §3).
//!
//! Nodes are content-addressed by their hash. Domain separation makes leaf and internal hashes
//! disjoint, and a node's hash commits to every key below it, so within one tree version each
//! node hash occurs at exactly one position.

extern crate alloc;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use aegis_crypto::B256;

use crate::hash::{leaf_hash, node_hash};

/// A stored tree node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    /// A single key-value pair; sits at the shallowest depth where its key is alone.
    Leaf {
        /// Full 256-bit key.
        key: B256,
        /// Canonical value bytes (1..=`MAX_VALUE_LEN`).
        value: Vec<u8>,
    },
    /// Two children; never both empty, and never (empty, leaf).
    Internal {
        /// Left child hash (bit = 0).
        left: B256,
        /// Right child hash (bit = 1).
        right: B256,
    },
}

impl Node {
    /// The node's hash.
    pub fn hash(&self) -> B256 {
        match self {
            Self::Leaf { key, value } => leaf_hash(key, value),
            Self::Internal { left, right } => node_hash(left, right),
        }
    }
}

/// Tree errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeError {
    /// A node needed by the operation is not available (absent from storage, or outside what a
    /// multiproof covers).
    MissingNode(B256),
    /// Updates must be strictly ascending by key.
    UnsortedUpdates,
    /// A value is empty (use deletion) or longer than `MAX_VALUE_LEN`.
    InvalidValue,
    /// Stored data violates a tree invariant.
    Corrupt(&'static str),
    /// A multiproof is malformed or does not match the root.
    InvalidProof(&'static str),
    /// The backing store failed (details are logged by the storage layer).
    Storage,
}

impl core::fmt::Display for TreeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::MissingNode(h) => {
                f.write_str("missing tree node 0x")?;
                h.iter().take(8).try_for_each(|b| write!(f, "{b:02x}"))
            }
            Self::UnsortedUpdates => f.write_str("updates are not strictly ascending by key"),
            Self::InvalidValue => f.write_str("value is empty or too long"),
            Self::Corrupt(why) => write!(f, "corrupt tree: {why}"),
            Self::InvalidProof(why) => write!(f, "invalid multiproof: {why}"),
            Self::Storage => f.write_str("node store failure"),
        }
    }
}

/// Read access to nodes by hash.
pub trait NodeSource {
    /// The node with this hash, if present.
    fn get(&self, hash: &B256) -> Result<Option<Node>, TreeError>;
}

/// In-memory node store (tests, the guest's partial tree, small tools).
#[derive(Clone, Debug, Default)]
pub struct MemStore {
    nodes: BTreeMap<B256, Node>,
}

impl MemStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }
    /// Number of stored nodes.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    /// True if no nodes are stored.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    /// Inserts a node under its hash.
    pub fn insert(&mut self, node: Node) {
        self.nodes.insert(node.hash(), node);
    }
    /// Applies an update batch: removes stale nodes, then inserts new ones (an identical node
    /// that is both stale and new is therefore kept).
    pub fn commit(&mut self, batch: &crate::tree::UpdateBatch) {
        for h in &batch.stale {
            self.nodes.remove(h);
        }
        for (h, n) in &batch.new_nodes {
            self.nodes.insert(*h, n.clone());
        }
    }
}

impl NodeSource for MemStore {
    fn get(&self, hash: &B256) -> Result<Option<Node>, TreeError> {
        Ok(self.nodes.get(hash).cloned())
    }
}
