//! Shared test workload: genesis, a seeded block generator and an independent in-memory
//! oracle (pure STF over `MemStore`, no WAL/KV/pruning).
#![allow(
    dead_code,
    missing_docs,
    unreachable_pub,
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation
)]

use aegis_crypto::eip712::Domain;
use aegis_crypto::secp256k1::address_of_secret;
use aegis_crypto::{Address, B256, keccak256};
use aegis_exec::Block;
use aegis_state::{EMPTY, MemStore};
use aegis_stf::{BlockContext, BlockItem, Genesis, Pool, apply_block};
use aegis_types::{L1Message, TxCommon, TxPayload, UnsignedTx};

pub const DOMAIN: Domain = Domain {
    l1_chain_id: 31337,
    verifying_contract: [0x11; 20],
};
pub const E18: u128 = 1_000_000_000_000_000_000;
pub const ACCOUNTS: u64 = 4;

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
}

pub fn sk(i: u64) -> B256 {
    keccak256(&(i + 1000).to_be_bytes())
}
pub fn addr(i: u64) -> Address {
    address_of_secret(&sk(i)).unwrap()
}

pub fn genesis() -> Genesis {
    Genesis {
        assets: vec![(1, [0xa1; 20])],
        balances: (0..ACCOUNTS)
            .flat_map(|i| [(addr(i), 0, 100 * E18), (addr(i), 1, 100 * E18)])
            .collect(),
        pools: vec![(
            1,
            Pool {
                asset_a: 0,
                asset_b: 1,
                reserve_a: 1_000 * E18,
                reserve_b: 1_000 * E18,
                total_shares: 1,
            },
        )],
    }
}

pub fn workload(seed: u64, blocks: u64) -> Vec<Block> {
    let mut rng = Rng(seed);
    let mut nonces = [0u64; ACCOUNTS as usize];
    let mut queue = 0u64;
    (1..=blocks)
        .map(|n| {
            let items = (0..1 + rng.below(6))
                .map(|_| {
                    let i = rng.below(ACCOUNTS);
                    let amount = u128::from(rng.below(1_000)) * E18 / 1_000;
                    let payload = match rng.below(3) {
                        0 => TxPayload::Transfer {
                            to: addr(rng.below(ACCOUNTS + 1)),
                            asset: rng.below(2) as u32,
                            amount,
                        },
                        1 => TxPayload::Swap {
                            pool: 1,
                            asset_in: rng.below(2) as u32,
                            amount_in: amount,
                            min_amount_out: 0,
                        },
                        _ => TxPayload::Withdraw {
                            l1_recipient: [0xee; 20],
                            asset: 1,
                            amount,
                        },
                    };
                    if rng.below(5) == 0 {
                        queue += 1;
                        BlockItem::L1(L1Message::Deposit {
                            queue_index: queue - 1,
                            l1_sender: [0xd0; 20],
                            l2_recipient: addr(i),
                            asset: 1,
                            amount,
                        })
                    } else {
                        nonces[i as usize] += 1;
                        let c = TxCommon {
                            nonce: nonces[i as usize] - 1,
                            max_fee: 10_000,
                            priority_fee: 100,
                            deadline: u64::MAX,
                        };
                        BlockItem::Tx(
                            UnsignedTx { common: c, payload }
                                .sign(&DOMAIN, &sk(i))
                                .unwrap(),
                        )
                    }
                })
                .collect();
            Block {
                ctx: BlockContext {
                    number: n,
                    timestamp: 1_000 + n,
                    base_fee: 1_000,
                    leader: [0x1e; 20],
                    domain: DOMAIN,
                },
                items,
            }
        })
        .collect()
}

/// Independent oracle: pure STF over an in-memory tree (no WAL, no KV, no pruning).
pub fn oracle_roots(blocks: &[Block]) -> Vec<B256> {
    let mut store = MemStore::new();
    let g = aegis_state::apply(&store, EMPTY, &genesis().updates().unwrap()).unwrap();
    store.commit(&g);
    let mut roots = vec![g.root];
    for b in blocks {
        let (_, batch) = apply_block(&store, *roots.last().unwrap(), &b.ctx, &b.items).unwrap();
        store.commit(&batch);
        roots.push(batch.root);
    }
    roots
}
