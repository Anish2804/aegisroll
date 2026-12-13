//! Codec and signing tests for `aegis-types`.

use aegis_crypto::eip712::Domain;
use hex_literal::hex;
use proptest::prelude::*;

use crate::codec::DecodeError;
use crate::l1msg::{L1Message, MAX_FORCED_TX_BYTES};
use crate::tx::{SignedTx, TX_SIZE, TxCommon, TxPayload, UnsignedTx};

/// Anvil default account #0 (public, throwaway).
const SK: [u8; 32] = hex!("ac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80");
const ADDR: [u8; 20] = hex!("f39fd6e51aad88f6f4ce6ab8827279cfffb92266");
const DOMAIN: Domain = Domain {
    l1_chain_id: 31337,
    verifying_contract: [0x11; 20],
};

fn arb_payload() -> impl Strategy<Value = TxPayload> {
    let nz_addr = prop::array::uniform20(any::<u8>()).prop_filter("non-zero", |a| *a != [0; 20]);
    prop_oneof![
        (nz_addr.clone(), any::<u32>(), any::<u128>())
            .prop_map(|(to, asset, amount)| TxPayload::Transfer { to, asset, amount }),
        (any::<u32>(), any::<u32>(), any::<u128>(), any::<u128>()).prop_map(
            |(pool, asset_in, amount_in, min_amount_out)| {
                TxPayload::Swap {
                    pool,
                    asset_in,
                    amount_in,
                    min_amount_out,
                }
            }
        ),
        (nz_addr, any::<u32>(), any::<u128>()).prop_map(|(l1_recipient, asset, amount)| {
            TxPayload::Withdraw {
                l1_recipient,
                asset,
                amount,
            }
        }),
    ]
}

fn arb_tx() -> impl Strategy<Value = UnsignedTx> {
    (
        any::<u64>(),
        any::<u128>(),
        any::<u128>(),
        any::<u64>(),
        arb_payload(),
    )
        .prop_map(
            |(nonce, max_fee, priority_fee, deadline, payload)| UnsignedTx {
                common: TxCommon {
                    nonce,
                    max_fee,
                    priority_fee,
                    deadline,
                },
                payload,
            },
        )
}

fn sample() -> SignedTx {
    UnsignedTx {
        common: TxCommon {
            nonce: 7,
            max_fee: 1_000_000,
            priority_fee: 1_000,
            deadline: 1_900_000_000,
        },
        payload: TxPayload::Transfer {
            to: [0x22; 20],
            asset: 0,
            amount: 500_000_000_000_000_000,
        },
    }
    .sign(&DOMAIN, &SK)
    .unwrap()
}

#[test]
fn encoded_size_is_fixed() {
    assert_eq!(sample().encode().len(), TX_SIZE);
}

#[test]
fn sender_recovers_and_domain_separates() {
    let tx = sample();
    assert_eq!(tx.sender(&DOMAIN).unwrap(), ADDR);
    // Same tx under another chain or another RollupCore recovers a different address.
    let other_chain = Domain {
        l1_chain_id: 11_155_111,
        ..DOMAIN
    };
    let other_rollup = Domain {
        verifying_contract: [0x12; 20],
        ..DOMAIN
    };
    assert_ne!(tx.sender(&other_chain).ok(), Some(ADDR));
    assert_ne!(tx.sender(&other_rollup).ok(), Some(ADDR));
}

#[test]
fn rejects_non_canonical_inputs() {
    let good = sample().encode();
    let mut v = good.clone();
    v[0] = 2;
    assert_eq!(SignedTx::decode(&v), Err(DecodeError::UnknownVersion(2)));
    let mut t = good.clone();
    t[1] = 0x09;
    assert_eq!(SignedTx::decode(&t), Err(DecodeError::UnknownType(0x09)));
    let mut long = good.clone();
    long.push(0);
    assert_eq!(SignedTx::decode(&long), Err(DecodeError::TrailingBytes));
    assert_eq!(
        SignedTx::decode(&good[..TX_SIZE - 1]),
        Err(DecodeError::UnexpectedEnd)
    );
    let mut zero_to = good.clone();
    zero_to[50..70].fill(0);
    assert!(matches!(
        SignedTx::decode(&zero_to),
        Err(DecodeError::NonCanonical(_))
    ));
    let mut bad_v = good;
    bad_v[TX_SIZE - 1] = 1;
    assert!(matches!(
        SignedTx::decode(&bad_v),
        Err(DecodeError::Signature(_))
    ));
}

#[test]
fn forced_tx_length_is_bounded() {
    let msg = L1Message::ForcedTx {
        queue_index: 1,
        l1_sender: [1; 20],
        raw_tx: vec![0xab; MAX_FORCED_TX_BYTES + 1],
    };
    assert_eq!(L1Message::decode(&msg.encode()), Err(DecodeError::TooLong));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn tx_roundtrip_and_tamper_detection(tx in arb_tx(), flip in 0usize..TX_SIZE - 65) {
        let signed = tx.sign(&DOMAIN, &SK).unwrap();
        let bytes = signed.encode();
        let decoded = SignedTx::decode(&bytes).unwrap();
        prop_assert_eq!(decoded, signed);
        prop_assert_eq!(decoded.encode(), bytes.clone());
        prop_assert_eq!(decoded.sender(&DOMAIN).unwrap(), ADDR);
        // Flipping any signed byte either fails decoding or changes the recovered sender.
        let mut tampered = bytes;
        tampered[flip] ^= 0x01;
        if let Ok(t) = SignedTx::decode(&tampered) {
            prop_assert_ne!(t.sender(&DOMAIN).ok(), Some(ADDR));
        }
    }

    #[test]
    fn decoder_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..400)) {
        let _ = SignedTx::decode(&bytes);
        let _ = L1Message::decode(&bytes);
    }

    #[test]
    fn l1_message_roundtrip(qi in any::<u64>(), a in prop::array::uniform20(any::<u8>()), b in prop::array::uniform20(any::<u8>()),
                            asset in any::<u32>(), amount in any::<u128>(), raw in prop::collection::vec(any::<u8>(), 0..300)) {
        for m in [
            L1Message::Deposit { queue_index: qi, l1_sender: a, l2_recipient: b, asset, amount },
            L1Message::ForcedTx { queue_index: qi, l1_sender: a, raw_tx: raw.clone() },
        ] {
            prop_assert_eq!(L1Message::decode(&m.encode()).unwrap(), m);
        }
    }
}

/// Cross-implementation vectors produced independently by Foundry
/// (`cast wallet sign --data --from-file <typed-data.json>`, Foundry v1.10.1) with Anvil key #0.
/// RFC 6979 makes signatures deterministic, so byte equality proves our EIP-712 domain, type
/// strings, struct encoding and digest match a reference implementation used by real wallets.
#[test]
fn eip712_signatures_match_foundry() {
    let transfer = sample();
    assert_eq!(
        [
            transfer.sig.r.as_slice(),
            transfer.sig.s.as_slice(),
            &[transfer.sig.v]
        ]
        .concat(),
        hex!(
            "eac27715988c83363ec4f38d30c68c1d2442da2150c648f5a247486a42f128752c640016a0a3a0d4fb1c4788d4b711902b6d39499ac17481ff9d574f55b4d3491c"
        )
    );

    let swap = UnsignedTx {
        common: TxCommon {
            nonce: 0,
            max_fee: u128::MAX,
            priority_fee: 0,
            deadline: u64::MAX,
        },
        payload: TxPayload::Swap {
            pool: u32::MAX,
            asset_in: 1,
            amount_in: 123_456_789,
            min_amount_out: 1,
        },
    }
    .sign(
        &Domain {
            l1_chain_id: 11_155_111,
            verifying_contract: [0x11; 20],
        },
        &SK,
    )
    .unwrap();
    assert_eq!(
        [swap.sig.r.as_slice(), swap.sig.s.as_slice(), &[swap.sig.v]].concat(),
        hex!(
            "2aca5c5e04fe650fa7e7d2f24630c826950752f222d2e25056490df764b6e2445d090af1eae0330929d7df9b3142eeb50194f31526748fcd41855f8b4bc535141c"
        )
    );
}

#[allow(clippy::cast_possible_truncation)]
mod withdrawal_tree {
    use crate::withdrawal::{EMPTY, leaf, proof, root, verify};

    fn leaves(n: u64) -> Vec<[u8; 32]> {
        (0..n)
            .map(|i| leaf(7, i, &[0xee; 20], 1, u128::from(i) + 1))
            .collect()
    }

    #[test]
    fn empty_and_single() {
        assert_eq!(root(&[]), EMPTY);
        let l = leaves(1);
        assert_eq!(root(&l), l[0]);
        assert_eq!(proof(&l, 0).unwrap(), Vec::<[u8; 32]>::new());
        assert!(verify(&l[0], &l[0], 0, &[]));
        assert!(!verify(&l[0], &l[0], 1, &[]));
    }

    #[test]
    fn every_leaf_proves_and_nothing_else_does() {
        for n in 1..=17u64 {
            let l = leaves(n);
            let r = root(&l);
            for i in 0..n {
                let p = proof(&l, i as usize).unwrap();
                assert_eq!(
                    p.len(),
                    (n as usize).next_power_of_two().trailing_zeros() as usize
                );
                assert!(verify(&r, &l[i as usize], i, &p), "n={n} i={i}");
                // wrong index, wrong leaf, index beyond the proof width
                assert!(!verify(&r, &l[i as usize], i ^ 1, &p) || n == 1);
                assert!(!verify(&r, &leaf(7, i, &[0xee; 20], 1, 0), i, &p));
                assert!(!verify(&r, &l[i as usize], i + (1 << p.len()), &p));
            }
            assert!(proof(&l, n as usize).is_none());
        }
    }

    #[test]
    fn leaf_binds_every_field() {
        let base = leaf(1, 2, &[3; 20], 4, 5);
        for other in [
            leaf(9, 2, &[3; 20], 4, 5),
            leaf(1, 9, &[3; 20], 4, 5),
            leaf(1, 2, &[9; 20], 4, 5),
            leaf(1, 2, &[3; 20], 9, 5),
            leaf(1, 2, &[3; 20], 4, 9),
        ] {
            assert_ne!(base, other);
        }
    }
}

mod batch_header {
    use crate::BatchHeader;

    #[test]
    fn encoding_is_fixed_width_and_hash_binds_fields() {
        let h = BatchHeader::default();
        assert_eq!(h.encode().len(), 1 + 8 + 32 + 8 + 8 + 8 + 32 + 32);
        let mut g = h.clone();
        g.l1_queue_index_end = 1;
        assert_ne!(h.hash(), g.hash());
    }
}
