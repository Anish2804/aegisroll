//! Generates `contracts/test/fixtures/{vectors,flow}.json`.
//!
//! The Solidity suite checks its encodings, hash chains, trees and batch hashes against these
//! Rust reference values, so the two languages can't drift apart silently. `flow.json` is one
//! real L2 batch executed by `aegis-stf` (deposits, a forced tx, withdrawals) for the Anvil flow.
//! Only its proof is faked (`TestOnlyFakeVerifier`) until Phase 4.
//!
//! Test tooling only: never linked into the node or the guest.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation
)]

use std::fmt::Write as _;

use aegis_crypto::eip712::Domain;
use aegis_crypto::secp256k1::address_of_secret;
use aegis_crypto::{Address, B256, DomainTag, domain_hash, keccak256};
use aegis_exec::Block;
use aegis_state::{EMPTY, MemStore};
use aegis_stf::{BlockContext, BlockItem, Genesis, Status, apply_block};
use aegis_types::batch::tx_root;
use aegis_types::{BatchHeader, L1Message, SignedTx, TxCommon, TxPayload, UnsignedTx, withdrawal};

const L1_QUEUE_TAG: DomainTag = DomainTag::new("AEGIS/v1/l1-queue");
const E18: u128 = 1_000_000_000_000_000_000;

/// Anvil account 0 (public, well-known test key): deploys everything.
pub const DEPLOYER: Address = hex("f39fd6e51aad88f6f4ce6ab8827279cfffb92266");
/// Anvil account 1: sequencer (as in `.env.example`).
pub const SEQUENCER: Address = hex("70997970c51812dc3a010c7d01b50e0d17dc79c8");
/// Anvil account 3: depositor.
pub const DEPOSITOR: Address = hex("90f79bf6eb2c4f870365e785982e1f101e93b906");
/// Anvil account 2: L1 withdrawal recipient and forced-tx sender.
pub const L1_RECIPIENT: Address = hex("3c44cdddb6a900fa2b585dd299e03d12fa4293bc");
/// Rollup id used by the flow deployment.
pub const ROLLUP_ID: u64 = 1;

const fn hex(s: &str) -> Address {
    let b = s.as_bytes();
    let mut out = [0u8; 20];
    let mut i = 0;
    while i < 20 {
        out[i] = (nib(b[2 * i]) << 4) | nib(b[2 * i + 1]);
        i += 1;
    }
    out
}
const fn nib(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => panic!("bad hex"),
    }
}

/// `CREATE` address of `sender` at `nonce` (nonce < 0x80 is all we need).
pub fn create_address(sender: &Address, nonce: u8) -> Address {
    assert!(nonce < 0x80);
    let mut rlp = vec![0xd6, 0x94];
    rlp.extend_from_slice(sender);
    rlp.push(if nonce == 0 { 0x80 } else { nonce });
    keccak256(&rlp)[12..].try_into().unwrap()
}

/// Deployment order of `script/Deploy.s.sol` on a fresh Anvil (deployer nonces 0..=5).
pub mod deploy_nonce {
    /// TimelockController.
    pub const TIMELOCK: u8 = 0;
    /// TestOnlyFakeVerifier (Anvil only).
    pub const VERIFIER: u8 = 1;
    /// TestOnlyToken (asset 1).
    pub const TOKEN: u8 = 2;
    /// L1Inbox.
    pub const INBOX: u8 = 3;
    /// RollupCore.
    pub const ROLLUP: u8 = 4;
    /// L1Vault.
    pub const VAULT: u8 = 5;
}

fn h(b: &[u8]) -> String {
    let mut s = String::from("0x");
    for x in b {
        write!(s, "{x:02x}").unwrap();
    }
    s
}
fn arr(items: &[B256]) -> String {
    format!(
        "[{}]",
        items
            .iter()
            .map(|x| format!("\"{}\"", h(x)))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn queue_step(prev: &B256, msg: &L1Message) -> B256 {
    let mut b = [0u8; 64];
    b[..32].copy_from_slice(prev);
    b[32..].copy_from_slice(&msg.hash());
    domain_hash(L1_QUEUE_TAG, &b)
}

fn msg_json(m: &L1Message, after: &B256) -> String {
    let enc = h(&m.encode());
    let hash = h(&m.hash());
    match m {
        L1Message::Deposit {
            queue_index,
            l1_sender,
            l2_recipient,
            asset,
            amount,
        } => format!(
            "{{\"kind\":16,\"index\":{queue_index},\"sender\":\"{}\",\"recipient\":\"{}\",\"asset\":{asset},\"amount\":\"{amount}\",\"raw\":\"0x\",\"encoded\":\"{enc}\",\"hash\":\"{hash}\",\"hashAfter\":\"{}\"}}",
            h(l1_sender),
            h(l2_recipient),
            h(after)
        ),
        L1Message::ForcedTx {
            queue_index,
            l1_sender,
            raw_tx,
        } => format!(
            "{{\"kind\":17,\"index\":{queue_index},\"sender\":\"{}\",\"recipient\":\"0x0000000000000000000000000000000000000000\",\"asset\":0,\"amount\":\"0\",\"raw\":\"{}\",\"encoded\":\"{enc}\",\"hash\":\"{hash}\",\"hashAfter\":\"{}\"}}",
            h(l1_sender),
            h(raw_tx),
            h(after)
        ),
    }
}

/// Cross-language vectors: L1 messages + queue chain, withdrawal trees, batch hashes.
pub fn vectors_json() -> String {
    // A queue mixing deposits (edge amounts/assets) and forced txs (empty, odd, max length).
    let mut msgs = Vec::new();
    let amounts = [
        1u128,
        E18,
        u128::MAX,
        0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10,
    ];
    for (i, amount) in amounts.iter().enumerate() {
        msgs.push(L1Message::Deposit {
            queue_index: msgs.len() as u64,
            l1_sender: [0xd0 ^ i as u8; 20],
            l2_recipient: [0x0e ^ i as u8; 20],
            asset: [0, 1, u32::MAX, 7][i],
            amount: *amount,
        });
    }
    for len in [0usize, 1, 155, 1024] {
        msgs.push(L1Message::ForcedTx {
            queue_index: msgs.len() as u64,
            l1_sender: [0xf0; 20],
            raw_tx: (0..len).map(|j| (j * 7 + len) as u8).collect(),
        });
    }
    let mut chain = EMPTY;
    let queue: Vec<String> = msgs
        .iter()
        .map(|m| {
            chain = queue_step(&chain, m);
            msg_json(m, &chain)
        })
        .collect();

    let trees: Vec<String> = [1u64, 2, 3, 5, 8]
        .iter()
        .map(|&n| {
            let ws: Vec<(u64, Address, u32, u128)> =
                (0..n).map(|i| (i, [0xa0 ^ i as u8; 20], (i % 3) as u32, u128::from(i + 1) * E18)).collect();
            let leaves: Vec<B256> = ws.iter().map(|(i, r, a, m)| withdrawal::leaf(42, *i, r, *a, *m)).collect();
            let items: Vec<String> = ws
                .iter()
                .zip(&leaves)
                .map(|((i, r, a, m), l)| {
                    format!(
                        "{{\"index\":{i},\"recipient\":\"{}\",\"asset\":{a},\"amount\":\"{m}\",\"leaf\":\"{}\",\"proof\":{}}}",
                        h(r),
                        h(l),
                        arr(&withdrawal::proof(&leaves, *i as usize).unwrap())
                    )
                })
                .collect();
            format!(
                "{{\"batch\":42,\"count\":{n},\"root\":\"{}\",\"items\":[{}]}}",
                h(&withdrawal::root(&leaves)),
                items.join(",")
            )
        })
        .collect();

    let headers = [
        BatchHeader::default(),
        BatchHeader {
            batch_number: 1,
            prev_batch_hash: BatchHeader::default().hash(),
            l2_block_start: 1,
            l2_block_end: 10,
            l1_queue_index_end: 3,
            tx_root: [0x11; 32],
            data_commitment: [0x22; 32],
        },
        BatchHeader {
            batch_number: u64::MAX,
            prev_batch_hash: [0xff; 32],
            l2_block_start: u64::MAX - 1,
            l2_block_end: u64::MAX,
            l1_queue_index_end: u64::MAX,
            tx_root: [0x33; 32],
            data_commitment: [0x44; 32],
        },
    ]
    .iter()
    .map(|b| {
        format!(
            "{{\"batchNumber\":\"{}\",\"prevBatchHash\":\"{}\",\"l2BlockStart\":\"{}\",\"l2BlockEnd\":\"{}\",\"l1QueueIndexEnd\":\"{}\",\"txRoot\":\"{}\",\"dataCommitment\":\"{}\",\"hash\":\"{}\"}}",
            b.batch_number,
            h(&b.prev_batch_hash),
            b.l2_block_start,
            b.l2_block_end,
            b.l1_queue_index_end,
            h(&b.tx_root),
            h(&b.data_commitment),
            h(&b.hash())
        )
    })
    .collect::<Vec<_>>();

    format!(
        "{{\n\"comment\":\"GENERATED by crates/aegis-fixtures (AEGIS_WRITE_FIXTURES=1 cargo test -p aegis-fixtures). Do not edit.\",\n\"queueCount\":{},\n\"queue\":[\n{}\n],\n\"trees\":[\n{}\n],\n\"headers\":[\n{}\n]\n}}\n",
        queue.len(),
        queue.join(",\n"),
        trees.join(",\n"),
        headers.join(",\n")
    )
}

/// L2 key of the flow's user (throwaway, test only).
fn user_sk() -> B256 {
    keccak256(b"aegisroll/fixtures/l2-user")
}

/// The flow batch: genesis -> one L2 block consuming 2 deposits + 1 forced tx, then 2 withdrawals.
pub fn flow_json() -> String {
    let token = create_address(&DEPLOYER, deploy_nonce::TOKEN);
    let rollup = create_address(&DEPLOYER, deploy_nonce::ROLLUP);
    let domain = Domain {
        l1_chain_id: 31337,
        verifying_contract: rollup,
    };
    let user = address_of_secret(&user_sk()).unwrap();
    let l2_friend: Address = keccak256(b"aegisroll/fixtures/l2-friend")[12..]
        .try_into()
        .unwrap();

    let genesis = Genesis {
        assets: vec![(1, token)],
        balances: vec![],
        pools: vec![],
    };
    let mut store = MemStore::new();
    let g = aegis_state::apply(&store, EMPTY, &genesis.updates().unwrap()).unwrap();
    store.commit(&g);

    let (eth_in, tok_in) = (E18, 500 * E18);
    let (eth_out, tok_out, tok_forced) = (E18 / 4, 100 * E18, E18);
    let fee = |nonce| TxCommon {
        nonce,
        max_fee: 2_000_000_000,
        priority_fee: 500_000_000,
        deadline: u64::MAX,
    };
    let sign = |nonce, payload| {
        UnsignedTx {
            common: fee(nonce),
            payload,
        }
        .sign(&domain, &user_sk())
        .unwrap()
    };

    let forced: SignedTx = sign(
        0,
        TxPayload::Transfer {
            to: l2_friend,
            asset: 1,
            amount: tok_forced,
        },
    );
    let l1 = [
        L1Message::Deposit {
            queue_index: 0,
            l1_sender: DEPOSITOR,
            l2_recipient: user,
            asset: 0,
            amount: eth_in,
        },
        L1Message::Deposit {
            queue_index: 1,
            l1_sender: DEPOSITOR,
            l2_recipient: user,
            asset: 1,
            amount: tok_in,
        },
        L1Message::ForcedTx {
            queue_index: 2,
            l1_sender: L1_RECIPIENT,
            raw_tx: forced.encode(),
        },
    ];
    let w_eth = sign(
        1,
        TxPayload::Withdraw {
            l1_recipient: L1_RECIPIENT,
            asset: 0,
            amount: eth_out,
        },
    );
    let w_tok = sign(
        2,
        TxPayload::Withdraw {
            l1_recipient: L1_RECIPIENT,
            asset: 1,
            amount: tok_out,
        },
    );

    let mut items: Vec<BlockItem> = l1.iter().cloned().map(BlockItem::L1).collect();
    items.push(BlockItem::Tx(w_eth));
    items.push(BlockItem::Tx(w_tok));
    let block = Block {
        ctx: BlockContext {
            number: 1,
            timestamp: 1_765_000_000,
            base_fee: 1_000_000_000,
            leader: [0x1e; 20],
            domain,
        },
        items,
    };
    let (out, post) = apply_block(&store, g.root, &block.ctx, &block.items).unwrap();
    for r in &out.receipts {
        assert_eq!(r.status, Status::Success, "flow item failed: {r:?}");
    }
    assert_eq!(out.withdrawals.len(), 2);

    let batch_number = 1u64;
    let leaves: Vec<B256> = out
        .withdrawals
        .iter()
        .enumerate()
        .map(|(i, w)| withdrawal::leaf(batch_number, i as u64, &w.l1_recipient, w.asset, w.amount))
        .collect();
    let batch_data = block.encode();
    let txs = [forced.hash(), w_eth.hash(), w_tok.hash()];
    let mut q = EMPTY;
    for m in &l1 {
        q = queue_step(&q, m);
    }
    let genesis_batch = BatchHeader::default();
    let header = BatchHeader {
        batch_number,
        prev_batch_hash: genesis_batch.hash(),
        l2_block_start: 1,
        l2_block_end: 1,
        l1_queue_index_end: 3,
        tx_root: tx_root(&txs),
        data_commitment: keccak256(&batch_data),
    };
    let ws: Vec<String> = out
        .withdrawals
        .iter()
        .enumerate()
        .map(|(i, w)| {
            format!(
                "{{\"index\":{i},\"recipient\":\"{}\",\"asset\":{},\"amount\":\"{}\",\"proof\":{}}}",
                h(&w.l1_recipient),
                w.asset,
                w.amount,
                arr(&withdrawal::proof(&leaves, i).unwrap())
            )
        })
        .collect();
    let addr = |n| format!("\"{}\"", h(&create_address(&DEPLOYER, n)));
    use deploy_nonce as d;
    format!(
        r#"{{
"comment":"GENERATED by crates/aegis-fixtures from a real aegis-stf execution. Only the proof is faked (TestOnlyFakeVerifier) until Phase 4. Do not edit.",
"chainId":31337,
"rollupId":{ROLLUP_ID},
"deployer":"{}",
"sequencer":"{}",
"depositor":"{}",
"l1Recipient":"{}",
"l2User":"{}",
"expected":{{"timelock":{},"verifier":{},"erc20":{},"inbox":{},"rollup":{},"vault":{}}},
"genesisStateRoot":"{}",
"genesisBatchHash":"{}",
"depositEth":"{eth_in}",
"depositToken":"{tok_in}",
"forcedRawTx":"{}",
"batch":{{
"l2BlockStart":1,"l2BlockEnd":1,"l1QueueIndexEnd":3,
"txRoot":"{}",
"batchData":"{}",
"dataCommitment":"{}",
"batchHash":"{}",
"postStateRoot":"{}",
"l1QueueHashEnd":"{}",
"withdrawalsRoot":"{}",
"withdrawalCount":{},
"withdrawals":[{}]
}}
}}
"#,
        h(&DEPLOYER),
        h(&SEQUENCER),
        h(&DEPOSITOR),
        h(&L1_RECIPIENT),
        h(&user),
        addr(d::TIMELOCK),
        addr(d::VERIFIER),
        addr(d::TOKEN),
        addr(d::INBOX),
        addr(d::ROLLUP),
        addr(d::VAULT),
        h(&g.root),
        h(&genesis_batch.hash()),
        h(&forced.encode()),
        h(&header.tx_root),
        h(&batch_data),
        h(&header.data_commitment),
        h(&header.hash()),
        h(&post.root),
        h(&q),
        h(&withdrawal::root(&leaves)),
        ws.len(),
        ws.join(",")
    )
}
