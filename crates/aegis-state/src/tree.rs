//! Batched updates (normative: `docs/specs/state-tree.md` §4).
//!
//! `apply` rewrites only the paths touched by the updates. The same code runs over the full
//! store (node) and over the partial store rebuilt from a multiproof (zkVM guest), so the two
//! cannot drift apart.

extern crate alloc;
use alloc::vec::Vec;

use aegis_crypto::B256;

use crate::hash::{EMPTY, MAX_VALUE_LEN, bit, leaf_hash, node_hash};
use crate::node::{Node, NodeSource, TreeError};

/// One write: `Some(value)` sets, `None` deletes (a zero logical value is a deletion).
pub type Update = (B256, Option<Vec<u8>>);

/// Result of [`apply`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateBatch {
    /// New root.
    pub root: B256,
    /// Nodes created by this update.
    pub new_nodes: Vec<(B256, Node)>,
    /// Hashes of nodes that this update replaced (unreachable from the new root unless also in
    /// `new_nodes`).
    pub stale: Vec<B256>,
}

/// What a rewritten subtree turned into.
#[derive(Clone, Copy)]
enum Sub {
    Empty,
    Leaf(B256),
    Internal(B256),
    /// Untouched subtree; kind resolved lazily, only if a collapse needs it.
    Unknown(B256),
}

impl Sub {
    fn hash(self) -> B256 {
        match self {
            Self::Empty => EMPTY,
            Self::Leaf(h) | Self::Internal(h) | Self::Unknown(h) => h,
        }
    }
}

/// Applies `updates` (strictly ascending by key) to the tree with root `root`.
pub fn apply<S: NodeSource>(
    store: &S,
    root: B256,
    updates: &[Update],
) -> Result<UpdateBatch, TreeError> {
    for w in updates.windows(2) {
        if w[0].0 >= w[1].0 {
            return Err(TreeError::UnsortedUpdates);
        }
    }
    for (_, v) in updates {
        if let Some(v) = v
            && (v.is_empty() || v.len() > MAX_VALUE_LEN)
        {
            return Err(TreeError::InvalidValue);
        }
    }
    let mut ctx = Ctx {
        store,
        out: UpdateBatch::default(),
    };
    let sub = ctx.update(root, 0, updates)?;
    ctx.out.root = sub.hash();
    Ok(ctx.out)
}

struct Ctx<'s, S> {
    store: &'s S,
    out: UpdateBatch,
}

impl<S: NodeSource> Ctx<'_, S> {
    fn load(&self, h: &B256) -> Result<Node, TreeError> {
        self.store.get(h)?.ok_or(TreeError::MissingNode(*h))
    }

    fn update(&mut self, h: B256, depth: usize, ups: &[Update]) -> Result<Sub, TreeError> {
        if ups.is_empty() {
            return Ok(if h == EMPTY {
                Sub::Empty
            } else {
                Sub::Unknown(h)
            });
        }
        if h == EMPTY {
            let entries: Vec<(&B256, &[u8])> = ups
                .iter()
                .filter_map(|(k, v)| v.as_deref().map(|v| (k, v)))
                .collect();
            return self.build(depth, &entries, None);
        }
        match self.load(&h)? {
            Node::Leaf { key, value } => {
                let mut entries: Vec<(&B256, &[u8])> =
                    Vec::with_capacity(ups.len().saturating_add(1));
                let touched = ups.binary_search_by(|(k, _)| k.cmp(&key)).is_ok();
                let mut pending = (!touched).then_some((&key, value.as_slice()));
                for (k, v) in ups {
                    if let Some((pk, pv)) = pending
                        && pk < k
                    {
                        entries.push((pk, pv));
                        pending = None;
                    }
                    if let Some(v) = v.as_deref() {
                        entries.push((k, v));
                    }
                }
                if let Some(p) = pending {
                    entries.push(p);
                }
                let sub = self.build(depth, &entries, (!touched).then_some(key))?;
                if sub.hash() != h {
                    // Either the leaf was rewritten/deleted (touched), or it is still present
                    // unchanged below a new internal node: only the former makes it stale.
                    if touched {
                        self.out.stale.push(h);
                    }
                }
                Ok(sub)
            }
            Node::Internal { left, right } => {
                if depth >= 256 {
                    return Err(TreeError::Corrupt("internal node below depth 256"));
                }
                let split = ups.partition_point(|(k, _)| !bit(k, depth));
                let l = self.update(left, depth.saturating_add(1), &ups[..split])?;
                let r = self.update(right, depth.saturating_add(1), &ups[split..])?;
                let sub = self.combine(l, r)?;
                if sub.hash() != h {
                    self.out.stale.push(h);
                }
                Ok(sub)
            }
        }
    }

    /// Builds the canonical subtree for `entries` (sorted, distinct keys). `retained` names a key
    /// whose leaf already exists unchanged in the store, so it is not emitted again.
    fn build(
        &mut self,
        depth: usize,
        entries: &[(&B256, &[u8])],
        retained: Option<B256>,
    ) -> Result<Sub, TreeError> {
        match entries {
            [] => Ok(Sub::Empty),
            [(k, v)] => {
                let h = leaf_hash(k, v);
                if retained != Some(**k) {
                    self.out.new_nodes.push((
                        h,
                        Node::Leaf {
                            key: **k,
                            value: v.to_vec(),
                        },
                    ));
                }
                Ok(Sub::Leaf(h))
            }
            _ => {
                if depth >= 256 {
                    return Err(TreeError::Corrupt("distinct keys share all 256 bits"));
                }
                let split = entries.partition_point(|(k, _)| !bit(k, depth));
                let l = self.build(depth.saturating_add(1), &entries[..split], retained)?;
                let r = self.build(depth.saturating_add(1), &entries[split..], retained)?;
                self.combine(l, r)
            }
        }
    }

    /// Joins two rewritten children, collapsing `(empty, leaf)` so a lone leaf moves up.
    fn combine(&mut self, l: Sub, r: Sub) -> Result<Sub, TreeError> {
        let resolve = |this: &Self, s: Sub| -> Result<Sub, TreeError> {
            match s {
                Sub::Unknown(h) => Ok(match this.load(&h)? {
                    Node::Leaf { .. } => Sub::Leaf(h),
                    Node::Internal { .. } => Sub::Internal(h),
                }),
                other => Ok(other),
            }
        };
        let (l, r) = match (l, r) {
            (Sub::Empty, Sub::Empty) => return Ok(Sub::Empty),
            (Sub::Empty, x) => (Sub::Empty, resolve(self, x)?),
            (x, Sub::Empty) => (resolve(self, x)?, Sub::Empty),
            other => other,
        };
        match (l, r) {
            (Sub::Empty, Sub::Leaf(h)) | (Sub::Leaf(h), Sub::Empty) => Ok(Sub::Leaf(h)),
            (l, r) => {
                let (lh, rh) = (l.hash(), r.hash());
                let h = node_hash(&lh, &rh);
                self.out.new_nodes.push((
                    h,
                    Node::Internal {
                        left: lh,
                        right: rh,
                    },
                ));
                Ok(Sub::Internal(h))
            }
        }
    }
}

/// Reads the value stored under `key`, if any.
pub fn get<S: NodeSource>(store: &S, root: B256, key: &B256) -> Result<Option<Vec<u8>>, TreeError> {
    let mut h = root;
    let mut depth = 0usize;
    loop {
        if h == EMPTY {
            return Ok(None);
        }
        match store.get(&h)?.ok_or(TreeError::MissingNode(h))? {
            Node::Leaf { key: k, value } => return Ok((k == *key).then_some(value)),
            Node::Internal { left, right } => {
                if depth >= 256 {
                    return Err(TreeError::Corrupt("internal node below depth 256"));
                }
                h = if bit(key, depth) { right } else { left };
                depth = depth.saturating_add(1);
            }
        }
    }
}
