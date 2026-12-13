//! State access for the STF: a read-only base (the tree at the pre-state root, or a partial
//! tree from a multiproof in the guest) under two write layers. Block-level writes are
//! committed; tx-level writes sit in a scratch layer, committed on success and discarded on
//! failure, so a failed tx leaves only its fee and nonce charge.

extern crate alloc;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use aegis_crypto::{Address, B256};
use aegis_state::{NodeSource, TreeError, Update};
use aegis_types::{AssetId, NATIVE_ASSET, PoolId};

use crate::error::StfError;
use crate::keys::{Pool, asset_key, balance_key, global_key, nonce_key, pool_key};

/// Read-only access to the pre-state.
pub trait StateReader {
    /// The stored value under `key`, if any.
    fn read(&self, key: &B256) -> Result<Option<Vec<u8>>, StfError>;
}

/// The tree at a given root, over any node source (full store or a proof's partial store).
#[derive(Debug)]
pub struct TreeReader<'s, S> {
    /// Node source.
    pub store: &'s S,
    /// Pre-state root.
    pub root: B256,
}

impl<S: NodeSource> StateReader for TreeReader<'_, S> {
    fn read(&self, key: &B256) -> Result<Option<Vec<u8>>, StfError> {
        aegis_state::get(self.store, self.root, key).map_err(StfError::Tree)
    }
}

/// Layered write overlay (see module docs).
#[derive(Debug)]
pub struct Overlay<'r, R> {
    base: &'r R,
    committed: BTreeMap<B256, Option<Vec<u8>>>,
    scratch: BTreeMap<B256, Option<Vec<u8>>>,
}

fn fixed<const N: usize>(v: Option<Vec<u8>>, what: &'static str) -> Result<[u8; N], StfError> {
    match v {
        None => Ok([0u8; N]),
        Some(v) => v
            .as_slice()
            .try_into()
            .map_err(|_| StfError::CorruptState(what)),
    }
}

/// `None` for an all-zero value (zero is never stored).
fn nonzero(v: &[u8]) -> Option<Vec<u8>> {
    v.iter().any(|b| *b != 0).then(|| v.to_vec())
}

impl<'r, R: StateReader> Overlay<'r, R> {
    /// A fresh overlay over `base`.
    pub fn new(base: &'r R) -> Self {
        Self {
            base,
            committed: BTreeMap::new(),
            scratch: BTreeMap::new(),
        }
    }

    /// Current value of `key` (scratch, then committed, then base).
    pub fn get(&self, key: &B256) -> Result<Option<Vec<u8>>, StfError> {
        if let Some(v) = self.scratch.get(key).or_else(|| self.committed.get(key)) {
            return Ok(v.clone());
        }
        self.base.read(key)
    }

    /// Writes to the scratch layer (`None` deletes).
    pub fn set(&mut self, key: B256, value: Option<Vec<u8>>) {
        self.scratch.insert(key, value);
    }

    /// Promotes scratch writes to committed.
    pub fn commit(&mut self) {
        let scratch = core::mem::take(&mut self.scratch);
        self.committed.extend(scratch);
    }

    /// Drops scratch writes.
    pub fn discard(&mut self) {
        self.scratch.clear();
    }

    /// Committed writes as sorted tree updates (uncommitted scratch writes are an error).
    pub fn into_updates(self) -> Result<Vec<Update>, StfError> {
        if !self.scratch.is_empty() {
            return Err(StfError::Internal("uncommitted scratch writes"));
        }
        Ok(self.committed.into_iter().collect())
    }

    /// Account nonce (0 if absent).
    pub fn nonce(&self, a: &Address) -> Result<u64, StfError> {
        Ok(u64::from_be_bytes(fixed(
            self.get(&nonce_key(a))?,
            "nonce width",
        )?))
    }
    /// Sets an account nonce.
    pub fn set_nonce(&mut self, a: &Address, n: u64) {
        self.set(nonce_key(a), nonzero(&n.to_be_bytes()));
    }
    /// Balance (0 if absent).
    pub fn balance(&self, a: &Address, asset: AssetId) -> Result<u128, StfError> {
        Ok(u128::from_be_bytes(fixed(
            self.get(&balance_key(a, asset))?,
            "balance width",
        )?))
    }
    /// Sets a balance (0 deletes the leaf).
    pub fn set_balance(&mut self, a: &Address, asset: AssetId, v: u128) {
        self.set(balance_key(a, asset), nonzero(&v.to_be_bytes()));
    }
    /// A pool, if it exists.
    pub fn pool(&self, id: PoolId) -> Result<Option<Pool>, StfError> {
        match self.get(&pool_key(id))? {
            None => Ok(None),
            Some(v) => Pool::decode(&v)
                .map(Some)
                .ok_or(StfError::CorruptState("pool encoding")),
        }
    }
    /// Writes a pool.
    pub fn set_pool(&mut self, id: PoolId, p: &Pool) {
        self.set(pool_key(id), Some(p.encode().to_vec()));
    }
    /// Whether `asset` is registered (native ETH always is).
    pub fn asset_registered(&self, asset: AssetId) -> Result<bool, StfError> {
        if asset == NATIVE_ASSET {
            return Ok(true);
        }
        match self.get(&asset_key(asset))? {
            None => Ok(false),
            Some(v) if v.len() == 20 => Ok(true),
            Some(_) => Err(StfError::CorruptState("asset registry width")),
        }
    }
    /// A `u128` global (0 if absent).
    pub fn global_u128(&self, id: u32) -> Result<u128, StfError> {
        Ok(u128::from_be_bytes(fixed(
            self.get(&global_key(id))?,
            "global u128 width",
        )?))
    }
    /// Sets a `u128` global.
    pub fn set_global_u128(&mut self, id: u32, v: u128) {
        self.set(global_key(id), nonzero(&v.to_be_bytes()));
    }
    /// A `u64` global (0 if absent).
    pub fn global_u64(&self, id: u32) -> Result<u64, StfError> {
        Ok(u64::from_be_bytes(fixed(
            self.get(&global_key(id))?,
            "global u64 width",
        )?))
    }
    /// Sets a `u64` global.
    pub fn set_global_u64(&mut self, id: u32, v: u64) {
        self.set(global_key(id), nonzero(&v.to_be_bytes()));
    }
    /// A `B256` global (zero if absent).
    pub fn global_b256(&self, id: u32) -> Result<B256, StfError> {
        fixed(self.get(&global_key(id))?, "global b256 width")
    }
    /// Sets a `B256` global.
    pub fn set_global_b256(&mut self, id: u32, v: &B256) {
        self.set(global_key(id), nonzero(v));
    }
}

impl From<TreeError> for StfError {
    fn from(e: TreeError) -> Self {
        Self::Tree(e)
    }
}
