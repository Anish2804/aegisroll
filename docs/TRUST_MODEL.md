# Trust model (DRAFT, Phase 0)

> AegisRoll is a **testnet-grade** system. It is **not audited**, **not trustless in every respect**, **not fully decentralized**, and **not production-ready for real funds**. It runs only on local Anvil and the Sepolia testnet.

This document is updated as each component lands; every privileged power must be listed here before the code that grants it is merged.

## Honest stage (L2BEAT framework)
**Stage 0.** Reasons: upgrades are controlled by a testnet security council and timelock without the decentralization properties Stage 1 requires; the sequencer and prover sets are permissioned; and the system is unaudited. What we aim to provide anyway: validity proofs for every state transition, forced inclusion, an escape hatch, and an upgrade delay longer than the exit window.

## What is trustless (given correct code)
- **State transitions:** an L1-finalized state root is accepted only with a valid SP1 proof that executing exactly the committed batch data on the previous finalized root yields it (Phase 4). This assumes the guest program, `aegis-stf`, the SP1 proof system and the pinned verifier contract are correct.
- **Data availability:** batch data is posted to Ethereum (calldata in v1) and bound to the proof via `batchDataCommitment`, so anyone can rebuild state from L1 alone (`aegis verify-from-l1`).
- **Deposits and forced transactions:** consumed in L1 queue order, enforced by the hash chain in the public values.

## What requires trust
| Party | Power | Bound / backstop |
|---|---|---|
| Sequencer set (permissioned, staked) | ordering, censorship, liveness, MEV within a slot | forced inclusion via L1Inbox; escape hatch; slashing for *objectively verifiable* preconf violations only (ADR-0013) |
| Current leader | issues preconfirmations | equivocation and broken positional promises are slashable on L1; lateness is not |
| Prover set (operator-run) | liveness of proofs | cannot forge state (validity proofs); if proofs stop, finality stops → escape hatch after the timeout |
| Security council (testnet multisig) + timelock | upgrade contracts, rotate the program vkey, change parameters, pause | timelock delay > exit window (to be specified in Phase 2); every function listed below |
| Succinct (SP1 verifier) | maintains verifier contracts; owns the gateway | we pin a versioned verifier behind our own timelock (ADR-0007) |
| Ethereum L1 | ordering of L1 txs, DA, finality | base-layer assumption |

## Privileged functions (filled as contracts are written; Phase 2+)
| Contract | Function | Who | Delay | Effect |
|---|---|---|---|---|
| RollupCore | `setVerifier`, `setProgramVKey` | timelock (council proposes) | timelock min delay | changes which proofs are accepted. **The most powerful function**: a malicious verifier/vkey could prove any root. Bounded only by the delay, which is visible on-chain |
| RollupCore | `setSequencer` | timelock | min delay | allows/removes batch submitters (censorship/liveness; forced inclusion arrives in Phase 6) |
| RollupCore | `setFinalizationDelay` | timelock | min delay | 0–7 days |
| RollupCore | `revertBatches(to)` | timelock | min delay | drops **unfinalized** batches (submitted or proven) above `to`; finalized batches are immutable |
| RollupCore, L1Vault | `setGuardian`, `transferOwnership` (2-step) | timelock | min delay | replaces the guardian / owner |
| RollupCore | `setFinalizationPaused` | guardian (council) | **none** | stops new batches from finalizing (withdrawals of already finalized batches stay claimable) |
| L1Vault | `setDepositsPaused` | guardian (council) | **none** | stops new deposits; forced txs and claims are unaffected |
| TimelockController | `schedule` / `execute` / `cancel`, `updateDelay` (only via itself) | council | min delay | no admin role: the timelock administers itself |
| L1Inbox | — | nobody | — | no privileged functions |

**Not possible for anyone:** moving vault funds outside a proven, finalized withdrawal; claiming twice; pausing claims of finalized batches; pausing forced txs; upgrading code (no proxies, ADR-0021).

**Current gaps (testnet, Phase 2):** the sequencer can stop posting and nothing forces it (forced inclusion and the escape hatch come in Phase 6). Proofs are produced by the **TEST-ONLY fake verifier on local Anvil only**: there is no deployment with real proofs until Phase 4. Local delays are timelock 2 days and finalization 1 hour; the testnet exit-window values are specified in Phase 6.

## Known limitations (testnet)
- Calldata DA (blob DA is a stretch goal).
- The leader-schedule seed (L1 `prevrandao`) is biasable by L1 proposers (assumption A2).
- Proving times are hardware-bound; finality latency depends on the prover environment.
- Before any mainnet launch, AegisRoll would still need: external audits, a decentralized sequencer and prover set, a hardened security council (L2BEAT Stage 1 requirements), formal verification of critical contracts, and a proof-system upgrade path.
