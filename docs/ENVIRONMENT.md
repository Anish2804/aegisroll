# Environment: what runs where

Constraint (from the brief, section 12): this changes **how and where** things run, never **what** gets built. Product scope, test depth in CI, security rules and metric targets stay as specified.

## Dev laptop (measured 2026-12-13)
| | |
|---|---|
| CPU | Intel Core i5-1135G7 @ 2.40 GHz (Tiger Lake), 4 threads visible to WSL (2 cores × 2 SMT), AVX2 |
| RAM | 4.8 GiB visible to WSL (host has 8 GB), 8 GiB swap; shared with two other concurrent projects |
| Disk | ext4 VHD, about 893 GB free |
| OS | Windows + WSL2, Ubuntu 26.04 LTS, kernel 6.18.33.2-microsoft-standard-WSL2 |
| Containers | Docker Engine 29.7.2 inside WSL, Compose v5.5.0 (no Docker Desktop) |
| Privileges | no passwordless sudo, so user-space tool installs go to `~/.local/bin`, `~/.sp1`, `~/.foundry` |

**Timing caveat:** WSL2 runs under a shared Hyper-V scheduler with possible clock drift, CPU contention from other sessions, and power-management throttling. Timing numbers from this machine are labelled **dev laptop**. They are never published in the README "By the numbers" table or used in resume bullets.

## What runs where
| Workload | Dev laptop (≈5 GB) | GitHub Actions CI | Benchmark machine (short-lived, approved per use) |
|---|---|---|---|
| Writing code, `cargo check`, unit tests | ✅ | ✅ | |
| Lite stack (`make up`: Anvil + Postgres) | ✅ | ✅ (e2e smoke) | |
| Foundry fuzz / invariants | short (`local` profile: 256 fuzz; 64 runs × depth 15) | full (`ci` profile: ≥10,000 fuzz; ≥1,000 × depth ≥50) | |
| Coverage, mutation testing, Slither/Aderyn, clippy, cargo-deny/audit, Trivy, gitleaks | partial | ✅ | |
| Gas snapshots | ✅ | ✅ (regression check) | |
| SP1 execute-only (cycle counts) | ✅ | ✅ | |
| SP1 core/compressed STARK proofs | ❌ (prover construction alone ≈3.6 GiB; measured) | ❌ on free 7.7 GiB runners (measured); `zk-prove` accepts a larger runner label | ✅ (≥16 GB) |
| SP1 proof **verification** (light prover) | ✅ | ✅ | ✅ |
| SP1 Groth16/PLONK wrap (≈14 GB / ≈60 GB RAM per SP1 docs) | ❌ | ❌ | ✅ or Succinct Prover Network (ADR-0006) |
| State-tree / Block-STM differential tests (≥1M cases) | smoke sizes | ✅ (nightly) | |
| Deterministic simulation (≥10,000 seeds) | smoke sizes | ✅ (nightly) | |
| kind cluster | minimal profile only, one heavy thing at a time | ✅ (e2e on kind) | full profile + chaos suite |
| Throughput / latency / speedup / proving benchmarks, k6, 6 h soak | ❌ (dev-laptop numbers only) | ❌ (noisy shared runners) | ✅ |
| Lighthouse CI, bundle budgets, axe, visual regression | | ✅ | |

## Local rules
1. Run `free -h` before heavy commands; `make` targets call `scripts/mem-guard.sh`, which refuses when available RAM < 1.5 GiB.
2. Never run two heavy things at once (e.g. a Rust release build while the compose stack is up).
3. Rust: `cargo check` while iterating; full builds and `cargo nextest` at task boundaries; 2 build jobs.
4. Stop compose services when done (`make down`). Only touch containers and volumes named `aegisroll-*`.
5. Watch `df -h`; ask before deleting anything that is not a build artifact.

## Ports and names (this project only)
Compose project `aegisroll`, containers `aegisroll-*`, all bound to `127.0.0.1`:
Anvil 28545 · Postgres 25432 · API 28080 · web 23000 · Prometheus 29090 · Grafana 23001.

## Peak memory observed
| Date | Task | Peak RSS | Notes |
|---|---|---|---|
| 2026-12-13 | `cargo clippy --workspace` (Phase 0 skeleton) | 0.29 GiB | `/usr/bin/time -f %M` |
| 2026-12-13 | `cargo build --release` of zk host (sp1-sdk 6.10.0, 2 jobs) | 1.35 GiB | cold build ≈20 min cumulative over three attempts (705 s + 441 s + 99 s; first two failed on protoc and MSRV) |
| 2026-12-13 | SP1 `CpuProver` construction alone (`hello prove`) | ≈3.6 GiB (3,759,288 KiB) | ≈40 s; SP1 warns "memory usage is high" |
| 2026-12-13 | SP1 core proof attempt (low-memory worker profile) | killed by watchdog at MemAvailable 441 MiB | `scripts/run-guarded.sh 500 …`; did not fit, so proving moved to CI (ADR-0006) |
| 2026-12-13 | SP1 execute via `LightProver` (`make sp1-execute`) | 43 MiB | vs ≈3.6 GiB through `CpuProver` |
| 2026-12-13 | SP1 core proof on GitHub runner (2 vCPU / 7.7 GiB), low-memory profile | system used 7.2 GiB after 2.5 min; killed at 246 MiB available | run 49089992749; proof generation needs a ≥16 GB machine |
| 2026-12-13 | `make up` lite stack (Anvil + Postgres) | ≈50 MiB total | 38 s including first image pulls |
