# Threat model (DRAFT, Phase 0)

Scope: the full AegisRoll system (L1 contracts, node stack, prover, P2P, operations platform, console). Method: STRIDE per component plus protocol-specific attacks. Each threat lists its mitigation and the test that proves the mitigation, as they land. Completed in Phase 12.

## Assets
User funds in L1Vault · correctness of finalized state roots · sequencer stake · sequencer/preconf signing keys · liveness (users can always exit) · operator infrastructure credentials.

## Adversaries
1. External users (malformed txs, spam, replay, signature malleability)
2. A malicious or faulty sequencer/leader (censorship, equivocation, invalid batches, reorgs of soft blocks)
3. Malicious P2P peers (malformed messages, eclipse, flooding)
4. A malicious prover (forged or tampered proofs)
5. A compromised operator credential (cloud, CI, KMS)
6. L1 conditions (reorgs, RPC outage, gas spikes)

## Initial threat list
| # | Threat | Component | Mitigation (planned) | Evidence (test) |
|---|---|---|---|---|
| T1 | Invalid state transition finalized | RollupCore / guest | validity proof; root continuity; pinned vkey | Phase 4 tamper suite (≥50 cases) |
| T2 | Batch data withheld | sequencer | DA on L1, bound by `batchDataCommitment` | Phase 3 derivation test |
| T3 | Censorship | sequencer | forced inclusion queue enforced in proof | Phase 6 drill |
| T4 | Sequencer halt | sequencer set | escape hatch (state inclusion proof) | Phase 6 drill |
| T5 | Preconf equivocation | leader | persisted signing guard; L1-verifiable slashing | Phase 6 tests |
| T6 | Honest leader slashed by forged evidence | PreconfSlasher | signature recovery + Merkle checks; property tests | ≥100,000 randomized attempts |
| T7 | Withdrawal double-claim | L1Vault | claim bitmap | invariant test |
| T8 | Tx replay across chains/rollups | tx format | EIP-712 domain with chainId + rollupId, nonces | Phase 1 tests |
| T9 | Signature malleability | crypto | low-s enforcement | Phase 1 tests |
| T10 | Malformed P2P input crashes a node | p2p decoders | size caps, validation, cargo-fuzz targets | Phase 5/12 fuzz campaigns |
| T11 | Crash causes state divergence or accidental equivocation | storage / sequencer | WAL, atomic commits, persisted signing guard | ≥1,000 crash-injection runs |
| T12 | Key exfiltration | ops | KMS (keys never on disk/logs), IRSA, no static creds | Phase 9 review |
| T13 | Secret committed to git | repo | gitleaks pre-push + CI | security.yml |
| T14 | Supply-chain compromise | deps / CI | cargo-deny/audit, pinned versions, SBOM, cosign, SHA-pinned actions | security.yml, Phase 9 |
| T15 | Malicious upgrade | governance | timelock > exit window; council multisig | Phase 2/6 tests |
| T16 | Verifier route changed by a third party | SP1 gateway | pin a versioned verifier behind our timelock (ADR-0007) | Phase 4 fork test |
