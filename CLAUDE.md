# CLAUDE.md: AegisRoll working guide

## What this is
AegisRoll is a testnet-only ZK validity rollup: a Rust node stack (custom mempool, libp2p, authenticated state tree on RocksDB/MDBX with WAL, rotating staked sequencers with preconfirmations, Block-STM parallel execution), SP1 RISC-V validity proofs of every batch, Solidity L1 contracts (Foundry), and a Kubernetes + Terraform + GitOps + OpenTelemetry operations platform with chaos testing. The reviewer is Anish (GitHub `Anish2804`). Never mainnet; never claim "audited", "trustless" or "production-ready".

## Current status
**Phase 0: complete** (tag `phase-0-complete`; real SP1 proof generation deferred to Phase 4, ADR-0006). **Phase 1: complete** (tag `phase-1-complete`). **Phase 2: complete** (tag `phase-2-complete`; L1 contracts, spec `docs/specs/l1-contracts.md`, ADR-0021..0025). Phase 3 starts only after the reviewer's "go". See `docs/PLAN.md` for the checklist and gates.

## Working rules (from the brief; full text in the original prompt)
- Strict phase order; don't start phase N+1 without the reviewer's "go". End every phase with a report: built / tests / scorecard diff / not done / risks / environment note / git+CI status.
- Spec first (`docs/specs/`), ADR for every non-obvious choice (`docs/DECISIONS.md`), real measurements only (`docs/SCORECARD.md`, `docs/BENCHMARKS.md`). Dev-laptop timings are never publishable.
- No placeholder success on critical paths; the mock SP1 prover/verifier is only for clearly named tests.
- Money is `u128` base units; no floats, wall clock or HashMap iteration order in protocol code.
- Verify versions, addresses and APIs against official sources before use; unverifiable items go to the Assumptions table in DECISIONS.md.
- Git: work on `phase-N/topic` branches, conventional commits, PR to `main` (never force-push main), tag `phase-N-complete`, run `make secrets` before every push.

## Machine constraints (docs/ENVIRONMENT.md)
8 GB laptop, WSL2 with ≈4.8 GiB visible, 4 threads, shared with two other projects. Run `free -h` / `scripts/mem-guard.sh` before heavy work; one heavy task at a time; `cargo check` while iterating; `make down` when done. Only touch `aegisroll-*` containers and volumes. No passwordless sudo: tools live in `~/.local/bin`, `~/.sp1/bin`, `~/.foundry/bin`.

## Pinned versions (verified 2026-12-13)
| Tool | Version |
|---|---|
| Rust (host) | 1.100.1 (`rust-toolchain.toml`), edition 2024 |
| SP1 sdk/zkvm/build | =6.10.0; `succinct` toolchain via `sp1up --version v6.10.0` |
| SP1 patches | tiny-keccak `patch-2.0.2-sp1-6.10.0`; k256 `patch-k256-13.4-sp1-6.10.0` (Phase 1+) |
| sp1-contracts | v6.1.1 (addresses in ADR-0007; never use `*_BROKEN_*`) |
| Foundry / solc | v1.10.1 / 0.8.28 |
| OpenZeppelin / forge-std | v5.7.0 / v1.18.0 (git submodules) |
| alloy · libp2p · tokio | 2.8.0 · 0.57.1 · 1.54.2 (added when first used) |
| KV engines | rocksdb =0.25.0 (node, ADR-0019) · libmdbx =0.9.0 (tested alternative); need clang/libclang |
| cargo-llvm-cov | 0.9.4 (CI coverage) |
| protoc | 37.0 (`~/.local/bin`, needed by sp1-sdk) |
| Node / Next.js | 26 LTS / 16.5.1 (Phase 11) |
| Postgres | 18 |
| kind · Helm · Terraform · AWS provider | v0.33.0 · v4.3.3 · v1.17.3 · v6.75.0 |
| gitleaks · cargo-deny · actionlint | 8.30.1 · 0.22.3 · 1.7.12 |

## Ports and names (ADR-0008)
Compose project `aegisroll`; containers `aegisroll-*`; all bound to 127.0.0.1:
Anvil **28545** · Postgres **25432** · API 28080 · web 23000 · Prometheus 29090 · Grafana 23001.

## Commands
| Task | Command |
|---|---|
| list targets | `make help` |
| lite stack up / down | `make up` / `make down` |
| Rust check / lint / test | `make check` / `make lint` / `make test` |
| no_std check | `make nostd` |
| Phase 1 gates locally | `AEGIS_DIFF_OPS=1000000 AEGIS_DIFF_BATCH=256 cargo test --release -p aegis-state differential`; `AEGIS_CRASH_RUNS=1000 cargo test --release -p aegis-exec --test crash` |
| engines (slow first build, ~15 min) | `cargo test --release -p aegis-exec --features rocksdb,mdbx --test kill`; `... --example engine_bench` |
| contracts | `make contracts-build` / `make contracts-test` (local) / `make contracts-ci` (CI depth) / `make contracts-gas` (update snapshots) |
| Rust→Solidity fixtures | `make fixtures` (regenerate; `cargo test -p aegis-fixtures` fails if stale) |
| L1 e2e (fake proof) | `make up && make e2e-l1 && make down` (needs a fresh Anvil) |
| SP1 hello: execute / prove+verify | `make sp1-execute` / `make sp1-hello` |
| supply chain | `make deny` |
| secrets scan | `make secrets` |
| design-token contrast | `make contrast` |
| benchmarks / scorecard / chaos | planned (`make bench`, `make scorecard`, `make chaos`) |

## Layout
`crates/` (root Cargo workspace) · `zk/` (separate workspace: `common`, `guest`, `host`, ADR-0003) · `contracts/` (Foundry) · `services/` · `apps/web/` · `infra/` · `benchmarks/` · `docs/` (PLAN, DECISIONS, SCORECARD, BENCHMARKS, BENCHMARK_PLAN, ENVIRONMENT, TRUST_MODEL, specs/, design/).

## Conventions
- Every crate: `#![forbid(unsafe_code)]`, workspace lints, docs on public items. Protocol crates (`types`, `crypto`, `state`, `stf`) are `no_std` behind a `std` feature.
- Domain-separated hashing only via `aegis_crypto::domain_hash` (Rust) / `AegisHash` (Solidity); cross-language test vectors live in both test suites.
- Benchmark JSON goes to `benchmarks/results/<env>/`, where `env` is `dev-laptop`, `ci` or `bench-<id>`.
