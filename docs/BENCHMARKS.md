# Benchmarks: methodology and results

**Honesty rule.** Every published number states the reproduce command, hardware (CPU model, cores, RAM), OS and kernel, toolchain and crate versions, git SHA, date, sample size, statistic (median / p95 / stddev), and what is excluded. Targets are targets: a missed target is published as the real number with an explanation, never tuned, rounded up or cherry-picked.

## Environments
| Label | Use | Publishable? |
|---|---|---|
| `dev-laptop` | i5-1135G7, 4 threads, 4.8 GiB WSL2 (docs/ENVIRONMENT.md) | **No.** Smoke checks and sanity only |
| `ci` | GitHub-hosted runners | Correctness/coverage/gas/static analysis only, no timing claims |
| `bench-<id>` | dedicated benchmark machine (docs/BENCHMARK_PLAN.md) | **Yes**, for latency/throughput/proving/speedup/load |

## General method
- Release builds (`--release`, the same profile as deployment), warm-up runs discarded.
- Benchmarks pinned to cores with `taskset` on `bench-*` machines; CPU governor `performance`; turbo state recorded.
- At least 5 repetitions for timing (3 for proving runs longer than 10 minutes); report the median, p95 and stddev, and list every raw sample in `benchmarks/results/`.
- Microbenchmarks use criterion with committed baselines; CI fails on regressions beyond the noise threshold (configured in Phase 1).
- Floats appear only in statistics, never in protocol code.

## Results log
### 2026-12-13: SP1 hello-world (Phase 0 gate), `dev-laptop`
Filled from `make sp1-hello` output; see `benchmarks/results/dev-laptop/`.
