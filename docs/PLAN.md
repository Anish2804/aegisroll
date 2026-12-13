# AegisRoll: phase plan and acceptance gates

Rules (from the project brief):
- Phases run strictly in order. A phase is complete only when it is implemented, tested,
  passing, committed, merged via PR, tagged `phase-N-complete`, its scorecard rows are filled
  (or explicitly marked "not yet measured"), and the reviewer has said "go".
- Each phase report covers: what was built, test summary, measured metrics (scorecard diff),
  what is NOT done, risks, environment note, git/CI status, and the next-phase plan.
- **Where things run** follows `docs/ENVIRONMENT.md`: the dev laptop runs lite workloads,
  CI runs full-depth suites, and a short-lived benchmark machine (approved case by case)
  produces the publishable performance numbers.

Status legend: `[x]` done and verified, `[~]` in progress, `[ ]` not started, `[d]` deferred
(with the reason recorded in the phase report and in DECISIONS.md).

---

## Phase 0: Foundation  `[~]`
- [x] Hardware check recorded (docs/ENVIRONMENT.md)
- [x] Toolchains pinned and installed: Rust 1.100.1, SP1 6.10.0 (`succinct` toolchain), Foundry 1.10.1, Docker Engine, kind, Helm, Terraform, tflint, gitleaks
- [x] Cargo workspace with all 16 crates (compiling skeletons; `aegis-crypto` has real hashing)
- [x] `no_std` crates verified on a bare-metal RISC-V target
- [~] CLAUDE.md, PLAN, DECISIONS, SCORECARD, BENCHMARKS, BENCHMARK_PLAN, ENVIRONMENT, TRUST_MODEL (draft), THREAT_MODEL (draft), specs drafts, DESIGN_SYSTEM + tokens
- [~] docker-compose `lite` profile (Anvil + Postgres) behind `make up`
- [~] CI skeleton: rust, contracts, zk (execute-only), security (gitleaks, cargo-deny, cargo-audit), e2e (lite stack smoke), infra (compose/workflow lint), release, web (activates in Phase 11)
- [~] Foundry project with `local` and `ci` profiles, OpenZeppelin v5.7.0

**Gate:** a fresh clone gets `make up` working (lite profile), and an SP1 hello-world proof is generated and verified locally with the real CPU prover (core/compressed STARK; the Groth16 wrap needs about 14 GB RAM and is deferred to the Phase 4 prover environment, see ADR-0006).

## Phase 1: Core types, state tree, storage, WAL, serial STF  `[ ]`
Spec-first: finalize `docs/specs/{tx-format,state-tree,batch-format}.md` before writing code.
- [ ] `aegis-types`: tx/block/batch types, canonical versioned encoding, non-canonical rejection, low-s check
- [ ] `aegis-crypto`: secp256k1 recovery (k256 0.13.4), EIP-712 hashing, Merkle utils
- [ ] `aegis-state`: path-compressed SMT (Keccak), batched updates, multiproofs, exclusion proofs, naive reference tree
- [ ] `aegis-storage`: KV backend ADR + benchmark (RocksDB vs MDBX), column families, WAL with checksums, atomic commits, recovery, snapshots, pruning, failpoints
- [ ] `aegis-stf` + `aegis-exec` serial executor (transfers, swaps, withdrawals, deposits, forced txs, fees)

**Gate:** differential test against the reference tree (≥1,000,000 random ops in CI, 0 mismatches); ≥1,000 randomized crash-injection runs with 0 divergence; deterministic serial executor; property tests green; coverage measured.

## Phase 2: L1 contracts v1  `[ ]`
- [ ] L1Inbox (deposit + forced queues as hash chains), L1Vault (custody, claim-once bitmap), RollupCore (with a clearly named test verifier), Governance skeleton (timelock + council)
- [ ] Unit tests for every function and revert; fuzz (local 256 / CI ≥10,000); invariants (local 64×15 / CI ≥1,000×50)

**Gate:** deposit/withdraw/batch flow on Anvil; fuzz and invariants green in CI; gas snapshot committed.

## Phase 3: Single-node sequencer, batch builder, calldata DA, derivation  `[ ]`
**Gate:** users deposit, transact and withdraw on Anvil; `aegis verify-from-l1` on a fresh data dir reproduces the exact L1 state root (automated test).

## Phase 4: ZK, the SP1 guest + prover service + real on-chain verification on Sepolia  `[ ]`
**Gate (FIRST MAJOR MILESTONE):** real SP1 proofs of real batches are verified on-chain on Sepolia; ≥50 tamper cases caught, with the catching layer recorded; node-vs-guest differential test (execute-only mode). **MVP CUT 1** after this plus a basic explorer UI. Needs a prover environment with ≥16 GB RAM, decision pending (ADR-0006).

## Phase 5: P2P, multi-node network, sync, deterministic simulation  `[ ]`
**Gate:** an N-node local testnet converges; 10,000 seeded simulation runs hold all invariants.

## Phase 6: Sequencer set, lookahead, preconfirmations, forced inclusion, escape hatch, PreconfSlasher  `[ ]`
**Gate (SECOND MAJOR MILESTONE):** leader rotation; equivocation slashed on Sepolia; forced-inclusion and escape-hatch drills pass; forged evidence never slashes an honest leader. **MVP CUT 2.**

## Phase 7: Parallel execution (Block-STM + adaptive) and benchmarks  `[ ]`
**Gate:** bit-for-bit equality with serial over ≥1M randomized batches (CI/benchmark machine); published speedup curves (benchmark machine only).

## Phase 8: Observability  `[ ]`
**Gate:** exporters, OTel traces across the full lifecycle, dashboards as code, SLOs + burn-rate alerts, promtool tests for every rule, runbook link on every alert.

## Phase 9: Platform  `[ ]`
**Gate:** one-command local kind deploy (minimal profile on the laptop, full profile in CI); terraform validate/plan/tflint/checkov clean; RPC gateway failover measured; KMS signer; ArgoCD GitOps; optional time-boxed EKS demo with a cost report.

## Phase 10: Chaos and resilience  `[ ]`
**Gate (THIRD MAJOR MILESTONE):** ≥15 experiments with automated invariant checks; 3 game days with postmortems. **MVP CUT 3.**

## Phase 11: Console, explorer indexer, API  `[ ]`
**Gate:** full demo runs from the UI with real data; Lighthouse, Web Vitals and bundle budgets pass in CI.

## Phase 12: Hardening  `[ ]`
**Gate:** mutation testing, Slither/Aderyn, cargo-fuzz campaigns, ≥6 h soak (benchmark machine), threat model complete; CI green; every scorecard row filled or honestly explained.

## Phase 13: Release  `[ ]`
**Gate:** verified Sepolia deployment, services deployed, web on Vercel, README "By the numbers" with linked evidence, FINAL_REVIEW.md, cloud resources destroyed with a cost report.

## Stretch (post-release, each with an ADR)
revm-in-guest EVM, blob DA (EIP-4844), proof aggregation, GPU proving, based/shared sequencing.
