//! Genesis state: registered assets, initial balances and AMM pools.

extern crate alloc;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use aegis_crypto::{Address, B256};
use aegis_state::Update;
use aegis_types::{AssetId, NATIVE_ASSET, PoolId};

use crate::error::StfError;
use crate::keys::{Pool, asset_key, balance_key, pool_key};

/// Genesis configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Genesis {
    /// Bridged assets: `(assetId ≥ 1, L1 token address ≠ 0)`. ETH (0) is implicit.
    pub assets: Vec<(AssetId, Address)>,
    /// Initial balances (non-zero, registered assets, each `(address, asset)` once).
    pub balances: Vec<(Address, AssetId, u128)>,
    /// Pools (registered assets, `asset_a < asset_b`, non-zero reserves).
    pub pools: Vec<(PoolId, Pool)>,
}

impl Genesis {
    /// Validates and converts to sorted tree updates.
    pub fn updates(&self) -> Result<Vec<Update>, StfError> {
        let mut m: BTreeMap<B256, Vec<u8>> = BTreeMap::new();
        let mut put = |k: B256, v: Vec<u8>, what| {
            if m.insert(k, v).is_some() {
                Err(StfError::Genesis(what))
            } else {
                Ok(())
            }
        };
        let mut registered: Vec<AssetId> = Vec::from([NATIVE_ASSET]);
        for (id, token) in &self.assets {
            if *id == NATIVE_ASSET || *token == [0; 20] {
                return Err(StfError::Genesis(
                    "asset 0 is ETH; token address must be non-zero",
                ));
            }
            put(asset_key(*id), token.to_vec(), "duplicate asset")?;
            registered.push(*id);
        }
        let known = |a: &AssetId| registered.contains(a);
        for (addr, asset, amount) in &self.balances {
            if !known(asset) || *amount == 0 {
                return Err(StfError::Genesis("balance in unknown asset or zero"));
            }
            put(
                balance_key(addr, *asset),
                amount.to_be_bytes().to_vec(),
                "duplicate balance",
            )?;
        }
        for (id, p) in &self.pools {
            if !known(&p.asset_a)
                || !known(&p.asset_b)
                || p.asset_a >= p.asset_b
                || p.reserve_a == 0
                || p.reserve_b == 0
            {
                return Err(StfError::Genesis("invalid pool"));
            }
            put(pool_key(*id), p.encode().to_vec(), "duplicate pool")?;
        }
        Ok(m.into_iter().map(|(k, v)| (k, Some(v))).collect())
    }
}
