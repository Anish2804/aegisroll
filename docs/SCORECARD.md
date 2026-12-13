# Scorecard

**Rules.** Real measurements only. Every cell is either a measured value with an evidence link (command, hardware, versions, date, sample size) or **"not yet measured"**. Targets come from the brief and never change to fit results. Latency, throughput, proving, speedup and load numbers are publishable only from the benchmark machine (`bench-*`). Correctness, coverage, gas and static-analysis numbers may come from CI or the laptop. Updated at the end of every phase with a before/after diff.

Legend: ⏳ not yet measured · ✅ meets target · ⚠️ measured, misses target (explained in BENCHMARKS.md) · 🧪 dev-laptop only (not publishable)

## A. L1 contracts
| Metric | Target | Measured | Env | Evidence |
|---|---|---|---|---|
| Coverage on RollupCore/L1Vault/L1Inbox/SequencerRegistry/PreconfSlasher | ≥95% (≥90% overall) | ✅ 100% lines (225/225), statements, branches (65/65), functions on RollupCore, L1Vault, L1Inbox + libraries (SequencerRegistry/PreconfSlasher: Phase 6) | ci | contracts-ci run 49151351606 (step summary) |
| Fuzz runs per test | ≥10,000 | ✅ 10,000 per fuzz test (4 fuzz tests), 0 failures | ci | contracts-ci run 49151351606 |
| Invariant runs / depth, violations | ≥1,000 / ≥50, 0 | ✅ 1,000 × 50 = 50,000 handler calls, 0 reverts, 0 violations of 6 invariants (solvency to the wei, no double/forged claim, queue == ghost chain, counter order, finalized roots immutable) | ci | contracts-ci run 49151351606; test/invariant/Bridge.invariant.t.sol |
| Mutation score | published | ⏳ | ci | |
| Slither + Aderyn high/medium open | 0 | ⏳ | ci | |
| Gas table (deposit, force, submit, verify, claim, exit, slash, stake) | published | partial: deposit ETH 79,318 · deposit ERC-20 136,105 · force (155 B) 66,925 · submit (4 KiB zeros) 172,146 · prove checks w/o verifier 115,983 · finalize 32,995 · claim ETH 117,078 (call gas, excl. 21k intrinsic + calldata). verify: Phase 4; exit/slash/stake: Phase 6 | deterministic (EVM gas) | contracts/snapshots/GasTest.json (CI-checked) |
| Amortized L1 cost per L2 tx vs batch size | curve + break-even | ⏳ | ci | |

## B. State, storage, recovery
| Metric | Target | Measured | Env | Evidence |
|---|---|---|---|---|
| State-tree differential ops, root mismatches | ≥1,000,000, 0 | ✅ 1,000,006 and 1,000,084 ops, 0 mismatches (2 CI runs, fresh seeds) | ci | rust-ci runs 49118601578, 49119340036 |
| Root-update throughput (1k/10k/100k batch) | published | ⏳ | bench | |
| Witness size per tx; multiproof gen time | published | ⏳ | bench | |
| Crash points tested, divergence | ≥1,000, 0 | ✅ 1,000 runs / 1,444 injected crashes (incl. during recovery, torn writes), 0 divergences, 0 lost acks per CI run | ci | rust-ci run 49120673398; storage.md §6 |
| Recovery time vs chain length (10k/100k/1M) | published | ⏳ | bench | |
| WAL fsync-policy trade-off table | published | ⏳ | bench | |
| Snapshot create/restore time and size; pruning effect; amplification; growth per 1M txs | published | ⏳ | bench | |

## C. Execution
| Metric | Target | Measured | Env | Evidence |
|---|---|---|---|---|
| Serial tx/s (in-memory; persistent + root) per tx type | published | ⏳ | bench | |
| Parallel speedup at 8 threads, low contention | ≥3× (report real) | ⏳ | bench | |
| Abort / re-execution rate per workload | published | ⏳ | bench | |
| Adaptive fallback worst case vs serial | ≥0.9× | ⏳ | bench | |
| Parallel == serial, randomized batches, mismatches | ≥1,000,000, 0 | ⏳ | ci | |
| loom/shuttle model-check of the MV structure | passing | ⏳ | ci | |
| Sustained e2e sequencer throughput (≥30 min) | ≥5,000 tx/s (report real) | ⏳ | bench | |

## D. ZK
| Metric | Target | Measured | Env | Evidence |
|---|---|---|---|---|
| Cycles per tx (by type) and per batch | published | ⏳ | ci/bench | |
| Proving time vs batch size (100/500/1,000/5,000) | published | ⏳ | bench | |
| Proof sizes (core/compressed/Groth16/PLONK) | published | ⏳ | bench | |
| On-chain verification gas | published | ⏳ | ci (fork) | |
| Prover throughput (tx/hour/worker), scaling | published | ⏳ | bench | |
| Cost per 1,000 txs proven (pricing stated) | published | ⏳ | bench | |
| Tamper cases rejected (layer recorded) | ≥50, all | ⏳ | ci | |
| Node-STF vs guest-STF differential batches | ≥100,000, 0 mismatches | ⏳ | ci | |
| Proof-to-finality latency on Sepolia p50/p95 | published | ⏳ | sepolia | |

## E. Networking and distributed systems
| Metric | Target | Measured | Env | Evidence |
|---|---|---|---|---|
| Gossip propagation p50/p95/p99 at 5/10/20/50 nodes | published | ⏳ | bench | |
| Preconf latency p50 / p99 (local testnet, WAN excluded) | <50 ms / <200 ms | ⏳ | bench | |
| Leader handover gap; soft-reorg frequency/depth under faults | published | ⏳ | bench | |
| Deterministic simulation seeded runs, invariant violations | ≥10,000, 0 | ⏳ | ci | |
| Snapshot sync time; derivation speed (blocks/s, tx/s) | published | ⏳ | bench | |
| Fresh-node-equals-L1-root test | 100% | ⏳ | ci | |
| Injected equivocation/broken-promise detection | 100% | ⏳ | ci | |
| False slashes over randomized forged evidence | 0 over ≥100,000 | ⏳ | ci | |

## F. Lifecycle latency (p50/p95 per stage, Anvil and Sepolia)
submit → preconf → L2 block → posted → proven → finalized: ⏳

## G. Ops, SRE, platform
| Metric | Target | Measured | Env | Evidence |
|---|---|---|---|---|
| RPC availability in the load window | ≥99.9% | ⏳ | bench | |
| promtool-tested alert rules / rules with runbooks | all / all | ⏳ | ci | |
| RTO/RPO table (pod kill, node loss, upgrade, restore, KMS blip, L1 outage, cold restart) | published | ⏳ | bench | |
| RPC failover time | <3 s (report real) | ⏳ | bench | |
| Failed requests during rolling upgrade under load | 0 | ⏳ | bench | |
| Chaos experiments with invariants | ≥15, 0 violations | ⏳ | bench | |
| terraform validate/tflint, checkov high | clean, 0 | ⏳ | ci | |
| Helm lint/kubeconform/kube-score; image critical CVEs | clean, 0 | ⏳ | ci | |
| gitleaks findings | 0 | ✅ 0 (full history) | laptop + ci | `make secrets`, security.yml |
| cargo-deny (advisories, bans, licenses, sources) | clean | ✅ clean (Phase 0 dependency set) | laptop | `make deny` |
| One-command local deploy time from fresh clone | <10 min (report real) | ⏳ | bench | |
| Drift detection → correction time | published | ⏳ | bench | |
| Exporter CPU overhead | <1% | ⏳ | bench | |
| Cloud demo cost report (hours, USD) | published | ⏳ | aws | |

## H. Code quality
| Metric | Target | Measured | Env | Evidence |
|---|---|---|---|---|
| clippy `-D warnings`; `forbid(unsafe_code)` | clean; all crates | ✅ clean; 16/16 crates | laptop | `make lint` |
| Coverage aegis-state/stf/exec/storage (others) | ≥85% (≥75%) | 🟡 lines: state 93.7%, stf 95.1%, storage 85.6%, **exec 79.1% (below target)**; others: types 93.6%, crypto 90.0% | ci | cargo-llvm-cov 0.9.4, rust-ci run 49120673398 (default test sizes) |
| cargo-mutants score (core crates) | published | ⏳ | ci | |
| cargo-fuzz campaigns ≥1 h each, crashes | 0 | ⏳ | ci/bench | |
| Criterion regression guard | active | ⏳ | ci | |
| API p95 cached / uncached; error rate | <100 ms / <300 ms; <0.1% | ⏳ | bench | |
| Frontend coverage; Playwright key flows | ≥80%; passing | ⏳ | ci | |
| Lighthouse perf / a11y / BP / SEO (mobile) | ≥95 / 100 / ≥95 / ≥90 | ⏳ | ci | |
| Design-token contrast (WCAG 2.2 AA) | all pass | ✅ all pass (dark + light) | laptop + ci | `make contrast`, DESIGN_SYSTEM.md §3 |

## Phase 0 measurements (🧪 dev-laptop: i5-1135G7, 4 threads, 4.8 GiB WSL2; NOT publishable)
| Measurement | Value | Command |
|---|---|---|
| SP1 hello execute (n=1000): cycles | 17,304 | `make sp1-execute` |
| SP1 hello execute: guest output == host reference | true | same |
| SP1 execute peak RSS: LightProver vs CpuProver | 43 MiB vs ≈3.6 GiB | `make sp1-execute`; `hello prove` (ENVIRONMENT.md) |
| SP1 hello execute on CI runner: cycles (determinism check vs laptop) | 17,304 (identical) | zk-ci run 49088250075 |
| SP1 hello core proof generation | ⏳ deferred to Phase 4 (reviewer decision); not achievable so far: does not fit in 4.8 GiB (laptop) or 7.7 GiB (free GitHub runner); needs ≥16 GB (ADR-0006) | `zk-prove` run 49089992749 |
| `make up` (lite) time incl. image pulls / stack RSS | 38 s / ≈50 MiB | `time make up`, `docker stats` |
| Cross-language domain-hash vector (Rust == Solidity) | match | `cargo test -p aegis-crypto`, `forge test` |

## Before/after diff
| Phase | Rows changed |
|---|---|
| 1 | State-tree differential ⏳→✅ (1M ops, 0 mismatches, 3 CI seeds). Crash points ⏳→✅ (1,000 runs, 0 divergence). Coverage ⏳→🟡 (measured; exec below target). STF property run: identical status counts on laptop and CI (determinism evidence). Real-engine SIGKILL recovery: 20 interrupting kills/engine, 0 lost acks (CI). Storage timing rows stay ⏳ (bench-only) |
| 0 | gitleaks ✅, cargo-deny ✅, clippy/forbid-unsafe ✅, token contrast ✅; Foundry fuzz/invariant depth configured (not yet exercised by protocol contracts); dev-laptop SP1 hello rows added. Everything else ⏳ |
