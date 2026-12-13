//! Multiproofs (normative: `docs/specs/state-tree.md` §4).
//!
//! A multiproof for a sorted key set is the pre-order walk of the tree restricted to the paths
//! of those keys:
//! - on a path with keys: `Branch` (internal node, descend), `Empty`, or `Leaf` (terminal);
//! - for a child no key goes into: `Empty`, `Leaf`, or `Node{left,right}`, i.e. the child
//!   **expanded one level** instead of an opaque hash. That way a deletion can collapse
//!   `(empty, sibling)` without trusting the prover about the sibling's kind. Every item is a
//!   hash preimage, so a proof that reproduces the root is the real tree, up to Keccak
//!   collisions.
//!
//! [`verify`] returns the proven values and a [`MemStore`] holding every node the proof reveals;
//! [`crate::tree::apply`] over that store computes the post-state root, and fails with
//! `MissingNode` if a write goes outside the proven paths.

extern crate alloc;
use alloc::vec::Vec;

use aegis_crypto::B256;

use crate::hash::{EMPTY, MAX_VALUE_LEN, bit, leaf_hash, node_hash};
use crate::node::{MemStore, Node, NodeSource, TreeError};

/// One proof item (see module docs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProofItem {
    /// Internal node on a path with keys; its two children follow.
    Branch,
    /// Empty subtree.
    Empty,
    /// A leaf.
    Leaf {
        /// Its key.
        key: B256,
        /// Its value.
        value: Vec<u8>,
    },
    /// An internal node off every proven path, given by its children's hashes.
    Node {
        /// Left child hash.
        left: B256,
        /// Right child hash.
        right: B256,
    },
}

/// A multiproof: items in pre-order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MultiProof {
    /// The walk.
    pub items: Vec<ProofItem>,
}

fn check_keys(keys: &[B256]) -> Result<(), TreeError> {
    if keys.is_empty() {
        return Err(TreeError::InvalidProof("empty key set"));
    }
    if keys.windows(2).any(|w| w[0] >= w[1]) {
        return Err(TreeError::UnsortedUpdates);
    }
    Ok(())
}

/// Builds a multiproof for `keys` (strictly ascending, non-empty) against `root`.
pub fn prove<S: NodeSource>(store: &S, root: B256, keys: &[B256]) -> Result<MultiProof, TreeError> {
    check_keys(keys)?;
    let mut items = Vec::new();
    prove_at(store, root, 0, keys, &mut items)?;
    Ok(MultiProof { items })
}

fn load<S: NodeSource>(store: &S, h: &B256) -> Result<Node, TreeError> {
    store.get(h)?.ok_or(TreeError::MissingNode(*h))
}

fn prove_at<S: NodeSource>(
    store: &S,
    h: B256,
    depth: usize,
    keys: &[B256],
    items: &mut Vec<ProofItem>,
) -> Result<(), TreeError> {
    if keys.is_empty() {
        // Off-path child: expand one level.
        items.push(if h == EMPTY {
            ProofItem::Empty
        } else {
            match load(store, &h)? {
                Node::Leaf { key, value } => ProofItem::Leaf { key, value },
                Node::Internal { left, right } => ProofItem::Node { left, right },
            }
        });
        return Ok(());
    }
    if h == EMPTY {
        items.push(ProofItem::Empty);
        return Ok(());
    }
    match load(store, &h)? {
        Node::Leaf { key, value } => items.push(ProofItem::Leaf { key, value }),
        Node::Internal { left, right } => {
            if depth >= 256 {
                return Err(TreeError::Corrupt("internal node below depth 256"));
            }
            items.push(ProofItem::Branch);
            let split = keys.partition_point(|k| !bit(k, depth));
            prove_at(store, left, depth.saturating_add(1), &keys[..split], items)?;
            prove_at(store, right, depth.saturating_add(1), &keys[split..], items)?;
        }
    }
    Ok(())
}

/// What a verified multiproof establishes.
#[derive(Clone, Debug)]
pub struct Verified {
    /// `values[i]` is the value of `keys[i]` under the root (`None` = absent).
    pub values: Vec<Option<Vec<u8>>>,
    /// Every node revealed by the proof, for [`crate::tree::apply`].
    pub store: MemStore,
}

/// Verifies `proof` for `keys` (strictly ascending, non-empty) against `root`.
pub fn verify(root: &B256, keys: &[B256], proof: &MultiProof) -> Result<Verified, TreeError> {
    check_keys(keys)?;
    let mut v = Verifier {
        items: &proof.items,
        pos: 0,
        values: Vec::with_capacity(keys.len()),
        store: MemStore::new(),
    };
    let computed = v.keyed(0, keys)?;
    if v.pos != proof.items.len() {
        return Err(TreeError::InvalidProof("trailing items"));
    }
    if computed != *root {
        return Err(TreeError::InvalidProof("root mismatch"));
    }
    Ok(Verified {
        values: v.values,
        store: v.store,
    })
}

struct Verifier<'p> {
    items: &'p [ProofItem],
    pos: usize,
    values: Vec<Option<Vec<u8>>>,
    store: MemStore,
}

impl<'p> Verifier<'p> {
    fn next(&mut self) -> Result<&'p ProofItem, TreeError> {
        let item = self
            .items
            .get(self.pos)
            .ok_or(TreeError::InvalidProof("truncated"))?;
        self.pos = self.pos.saturating_add(1);
        Ok(item)
    }

    fn leaf(&mut self, key: &B256, value: &[u8]) -> Result<B256, TreeError> {
        if value.is_empty() || value.len() > MAX_VALUE_LEN {
            return Err(TreeError::InvalidProof("leaf value length"));
        }
        self.store.insert(Node::Leaf {
            key: *key,
            value: value.to_vec(),
        });
        Ok(leaf_hash(key, value))
    }

    /// Subtree at `depth` on the path of `keys` (non-empty; all share the first `depth` bits).
    fn keyed(&mut self, depth: usize, keys: &[B256]) -> Result<B256, TreeError> {
        match self.next()? {
            ProofItem::Branch => {
                if depth >= 256 {
                    return Err(TreeError::InvalidProof("branch below depth 256"));
                }
                let split = keys.partition_point(|k| !bit(k, depth));
                let d = depth.saturating_add(1);
                let l = if split == 0 {
                    self.unkeyed()?
                } else {
                    self.keyed(d, &keys[..split])?
                };
                let r = if split == keys.len() {
                    self.unkeyed()?
                } else {
                    self.keyed(d, &keys[split..])?
                };
                if l == EMPTY && r == EMPTY {
                    return Err(TreeError::InvalidProof("branch with two empty children"));
                }
                let h = node_hash(&l, &r);
                self.store.insert(Node::Internal { left: l, right: r });
                Ok(h)
            }
            ProofItem::Empty => {
                self.values.extend(keys.iter().map(|_| None));
                Ok(EMPTY)
            }
            ProofItem::Leaf { key, value } => {
                // The leaf lies on these keys' path, so it shares their first `depth` bits.
                if (0..depth).any(|i| bit(key, i) != bit(&keys[0], i)) {
                    return Err(TreeError::InvalidProof("leaf off its path"));
                }
                let h = self.leaf(key, value)?;
                self.values
                    .extend(keys.iter().map(|k| (k == key).then(|| value.clone())));
                Ok(h)
            }
            ProofItem::Node { .. } => Err(TreeError::InvalidProof("opaque node on a proven path")),
        }
    }

    /// A child no proven key goes into.
    fn unkeyed(&mut self) -> Result<B256, TreeError> {
        match self.next()? {
            ProofItem::Empty => Ok(EMPTY),
            ProofItem::Leaf { key, value } => self.leaf(key, value),
            ProofItem::Node { left, right } => {
                let h = node_hash(left, right);
                self.store.insert(Node::Internal {
                    left: *left,
                    right: *right,
                });
                Ok(h)
            }
            ProofItem::Branch => Err(TreeError::InvalidProof("branch off the proven paths")),
        }
    }
}
