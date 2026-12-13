# Benchmark plan (benchmark machine)

Nothing is rented or bought without the reviewer's explicit approval of a specific cost estimate. Prices are **not** quoted from memory. Each session request includes the provider's live on-demand/spot price for the chosen instance, fetched at request time.

## Metrics that need the benchmark machine
| Scorecard section | Metric | Why not laptop/CI |
|---|---|---|
| C | Serial tx/s (in-memory, persistent + root), Block-STM speedup curves (1..N threads), adaptive fallback ratio, 30-min sustained sequencer throughput | needs ≥8 dedicated physical cores and a stable clock |
| D | Proving time vs batch size (100/500/1,000/5,000 txs), proof sizes, Groth16/PLONK wrap, prover throughput and worker scaling, cost per 1,000 txs | Groth16 wrap ≈14 GB RAM, PLONK ≈60 GB (SP1 docs) |
| E | Gossip propagation p50/p95/p99 at 20/50 containerized nodes, preconf latency p50/p99, snapshot sync and derivation speed | node count × memory; stable latency |
| F | Lifecycle stage latency breakdown (local Anvil part) | stable timing |
| G | RTO/RPO table, RPC failover time, zero-downtime rolling upgrade under load, full chaos suite, exporter overhead | full kind profile (observability + ArgoCD + Chaos Mesh) |
| H | k6 API p95, 6-hour soak, 30-minute frontend live-feed soak | duration, stable load |

## Recommended machine
- **Default:** x86_64, **≥16 dedicated vCPU (8 physical cores), 64 GB RAM**, ≥200 GB NVMe/gp3 SSD, Ubuntu LTS. Example class: AWS `m7i.4xlarge` / `c7i.8xlarge` or an equivalent Hetzner/GCP machine. Covers Groth16, Block-STM curves at 1–16 threads, the full kind profile and soak runs.
- **PLONK measurement only:** ≥64 GB free for the wrap, so a 96–128 GB machine for that one run, or skip PLONK and publish Groth16 only, with the reason stated.
- **No GPU** unless explicitly approved (ADR-0006).
- Prefer spot/preemptible for benchmark batches that can resume; use on-demand for the soak test (a spot interruption would invalidate the 6 h run).

## Estimated sessions (refined as phases land)
| Session | After phase | Contents | Est. hours |
|---|---|---|---|
| S1 | 4 | proving vs batch size, Groth16 wrap, cycle tables, proof sizes, on-chain verify gas | 3–5 |
| S2 | 7 | serial/parallel throughput, speedup curves, sustained 30 min | 2–3 |
| S3 | 10 | full kind profile, chaos suite, RTO/RPO, failover, rolling upgrade | 3–4 |
| S4 | 12 | 6 h soak + k6 + frontend soak | 7–8 |

Cost estimate formula per session: `hours × live hourly price + storage (GB-month prorated) + egress`. Filled with live prices in each request.

## `make bench` order (each step writes JSON to `benchmarks/results/<machine-id>/`)
1. `make bench-preflight`: records CPU model, core count, governor, kernel, RAM, versions, git SHA; fails if the governor isn't `performance` or other heavy processes are running
2. `make bench-state`: state-tree update throughput, multiproof size/time
3. `make bench-storage`: WAL fsync policies, recovery time vs chain length, snapshot create/restore
4. `make bench-exec`: serial, then parallel × workloads × thread counts (CPU-pinned with `taskset`, 5 repetitions, median + p95 + stddev)
5. `make bench-zk`: execute-only cycle counts, then core/compressed/Groth16 proving per batch size (3 repetitions)
6. `make bench-net`: containerized N-node gossip/preconf latency
7. `make bench-load`: k6 API and soak (S4 only)
8. `make scorecard`: regenerates `docs/SCORECARD.md` and the README table from the JSON files

## Pre-flight checklist (so paid time isn't wasted)
- [ ] Everything to be measured is merged on `main`, and CI is green at the exact SHA
- [ ] All benchmarks run end-to-end in "smoke" sizes on the laptop or in CI first
- [ ] Machine image / bootstrap script tested (installs pinned toolchains, no interactive steps)
- [ ] Results upload path tested (rsync to laptop or a private artifact bucket); nothing depends on the VM surviving
- [ ] Auto-shutdown timer set on the VM (hard stop at the estimated hours + 1)
- [ ] Budget alarm active on the account before launch
- [ ] Destroy is verified after the session, and the cost report entry is written to `docs/BENCHMARKS.md`
