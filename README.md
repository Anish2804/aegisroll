# AegisRoll

[![rust-ci](https://github.com/Anish2804/aegisroll/actions/workflows/rust-ci.yml/badge.svg)](https://github.com/Anish2804/aegisroll/actions/workflows/rust-ci.yml)
[![contracts-ci](https://github.com/Anish2804/aegisroll/actions/workflows/contracts-ci.yml/badge.svg)](https://github.com/Anish2804/aegisroll/actions/workflows/contracts-ci.yml)
[![zk-ci](https://github.com/Anish2804/aegisroll/actions/workflows/zk-ci.yml/badge.svg)](https://github.com/Anish2804/aegisroll/actions/workflows/zk-ci.yml)
[![security](https://github.com/Anish2804/aegisroll/actions/workflows/security.yml/badge.svg)](https://github.com/Anish2804/aegisroll/actions/workflows/security.yml)

**A modular Layer-2 ZK validity rollup built from scratch in Rust**, with SP1 RISC-V validity proofs of every state transition, Solidity L1 contracts for settlement, bridging, forced inclusion and slashing, and a Kubernetes + Terraform + GitOps + OpenTelemetry operations platform hardened with chaos experiments.

> **Testnet-only, unaudited, Stage 0.** AegisRoll runs on local Anvil and Sepolia only. It has a permissioned sequencer set and a security-council upgrade key, and must never hold real funds. See [docs/TRUST_MODEL.md](docs/TRUST_MODEL.md).

## Status
| Phase | Scope | Status |
|---|---|---|
| 0 | Foundation: workspace, toolchains, local stack, CI, specs, design system | ✅ done (real proof generation deferred to Phase 4) |
| 1 | Types, state tree, storage + WAL, serial STF | ✅ done |
| 2 | L1 contracts v1 (Inbox, Vault, RollupCore, Governance) | in progress (gate checks green locally; CI pending) |
| 3 | Sequencer, batches, calldata DA, derivation from L1 | planned |
| 4 | SP1 guest + prover + on-chain verification on Sepolia | planned |
| 5–13 | P2P, preconfs and slashing, Block-STM, observability, platform, chaos, console, hardening, release | planned |

**What works today:**
- `make up` starts the local L1 (Anvil) and Postgres.
- A real SP1 RISC-V guest runs; it reuses the project's own `aegis-crypto` with SP1's Keccak precompile patch.
- The proof generate/verify harness (with tamper checks) is built. Generating a real proof needs a ≥16 GB machine; none is available in the free tier (measured), so it waits on a decision.
- Rust and Solidity agree on the protocol's domain-separated hash (a shared test vector).
- Transactions: strict canonical encoding, secp256k1 with low-s, and EIP-712 signatures that are byte-identical to Foundry's signer.
- State tree: a path-compressed Keccak sparse Merkle tree with multiproofs. Every CI run checks 1,000,000 random operations against a naive reference (0 mismatches so far).
- A deterministic STF (fees, transfers, AMM swaps, withdrawals, deposits, forced txs) that gives identical results over the full tree and over a multiproof's partial tree, as the zkVM guest will need.
- A durable executor (WAL + atomic commits + recovery) on RocksDB (MDBX also supported and tested); real-engine processes are SIGKILLed mid-block in CI and recover with nothing lost.
- Crash simulation: every CI run injects ~1,400 simulated power losses across 1,000 runs, with 0 divergences so far.
- L1 contracts (Foundry): `L1Inbox`, `L1Vault` and `RollupCore` with a timelock and a pause-only council. Every line and branch is covered by tests; fuzzing and invariants run at full depth in CI; Rust and Solidity are cross-checked byte for byte.
- `make e2e-l1`: deposit → forced tx → batch → finalize → withdraw on local Anvil, using a batch really executed by the STF. **The proof is fake** (a test-only verifier that refuses any chain but local Anvil) until Phase 4.

Everything else is **planned**; the full checklist is in [docs/PLAN.md](docs/PLAN.md).

## Architecture
See [ARCHITECTURE.md](ARCHITECTURE.md) (component and lifecycle diagrams) and the protocol specs in [docs/specs/](docs/specs/).

Transaction lifecycle: `submitted → preconfirmed → soft → posted to L1 → proven → finalized`. Each stage's guarantee is documented and shown honestly in the console.

## Quickstart (Linux / WSL2)
Prerequisites: Docker Engine with Compose v2, Rust via rustup (the pinned 1.100.1 installs automatically), [Foundry](https://getfoundry.sh) v1.10.1, and for `zk/` the SP1 toolchain (`sp1up --version v6.10.0`) plus `protoc`.

```bash
git clone --recurse-submodules https://github.com/Anish2804/aegisroll && cd aegisroll
cp .env.example .env        # throwaway Anvil keys only
make up                     # Anvil on 127.0.0.1:28545, Postgres on 127.0.0.1:25432
make lint test              # clippy + Rust tests + Foundry tests
make sp1-execute            # run the SP1 guest, count cycles (light prover, ~45 MB RAM)
make down
```
`make help` lists every target. Machine sizing and what runs where: [docs/ENVIRONMENT.md](docs/ENVIRONMENT.md).

## By the numbers
No publishable performance numbers yet. Every figure will come from a documented benchmark machine with its reproduce command ([docs/SCORECARD.md](docs/SCORECARD.md), [docs/BENCHMARKS.md](docs/BENCHMARKS.md)). Dev-laptop numbers never appear here.

## Docs
[PLAN](docs/PLAN.md) · [DECISIONS (ADRs)](docs/DECISIONS.md) · [SCORECARD](docs/SCORECARD.md) · [TRUST_MODEL](docs/TRUST_MODEL.md) · [THREAT_MODEL](THREAT_MODEL.md) · [SECURITY](SECURITY.md) · [DESIGN_SYSTEM](docs/design/DESIGN_SYSTEM.md)

## Limitations and honest trade-offs
Permissioned, staked sequencer set and council-controlled upgrades (testnet); calldata DA (blobs are a stretch goal); proving times are hardware-bound; not audited. A mainnet launch would still need audits, decentralized sequencing and proving, a hardened security council, and a proof-system upgrade path.

## License
MIT. See [LICENSE](LICENSE).
