# Architecture Decision Records

Format: each ADR states context, decision, alternatives, trade-offs, and status
(`accepted`, `proposed` = to be confirmed in the named phase, `superseded by ADR-x`).
Facts from external sources include the source and the date they were checked.
Anything that could not be verified is listed under **Assumptions** at the end.

---

## ADR-0001: Keep an ADR log  *(accepted, Phase 0)*
Every non-obvious choice is recorded here before or with the change that implements it.
Reviewers can audit *why*, not just *what*.

## ADR-0002: SP1 as the zkVM; RISC Zero as the documented fallback  *(accepted, Phase 0)*
- **Context:** we need a RISC-V zkVM that runs an ordinary Rust `no_std` STF, has secp256k1 and Keccak precompiles, and has an audited on-chain verifier deployed on Sepolia.
- **Decision:** SP1 **6.10.0** (`sp1-sdk`, `sp1-zkvm`, `sp1-build`, released 2026-10-23, checked on crates.io and GitHub 2026-12-13). Verifier contracts come from `succinctlabs/sp1-contracts` **v6.1.1**.
- **Alternatives:** RISC Zero (`risc0-zkvm` 3.1.0) offers comparable functionality and patches k256/tiny-keccak but not `secp256k1`. A custom circuit is out of scope (the brief excludes building a new proof system).
- **Trade-offs:** we couple to Succinct's release cadence and its verifier-gateway governance (ADR-0007). Mitigation: the STF lives in `aegis-stf`, independent of the zkVM; only `zk/` and `aegis-prover` know about SP1.

## ADR-0003: The SP1 guest and host live in a separate Cargo workspace (`zk/`)  *(accepted, Phase 0)*
- **Context:** `sp1-sdk` pulls in a very large dependency tree (the prover, gnark FFI and others). The dev laptop has about 5 GB RAM shared with two other projects.
- **Decision:** `zk/Cargo.toml` is its own workspace (members `common`, `guest`, `host`); the root workspace `exclude`s it. The guest depends on `crates/aegis-crypto` (and from Phase 4 on `aegis-stf`) by path, so there is still a single source of truth.
- **Alternative:** one workspace. Rejected because every `cargo check` would resolve, and often build, sp1-sdk.
- **Trade-off:** two lockfiles. CI runs both workspaces.
- **Structure deviation:** `zk/common/` exists in addition to `zk/guest/` and `zk/host/` (types shared by guest and host). The guest crate holds multiple binaries (`aegis-hello` now, the batch guest in Phase 4).

## ADR-0004: Toolchain pins  *(accepted, Phase 0)*
- Rust **1.100.1** (latest stable, 2026-11-25), edition 2024. Constraints: alloy 2.8.0 needs MSRV 1.94.1, cargo-deny 0.22.3 needs 1.95, SP1 6.10.0 needs 1.91.1.
- **MSRV 1.96.0** for the workspace: SP1 6.10.0's `succinct` guest toolchain is rustc 1.96.0-dev (found when the first guest build failed on `rust-version = 1.100.1`). Crates compiled into the guest must not use features newer than 1.96. The host still builds with 1.100.1.
- Linker: Rust ≥1.90 uses the bundled `rust-lld` by default on `x86_64-unknown-linux-gnu`, so no system lld/mold is needed. No sudo is available on the dev box, which made this the deciding factor.
- `CARGO_BUILD_JOBS=2` on the laptop via `.cargo/config.toml`; CI overrides it through the environment.
- Foundry **v1.10.1**, Solidity **0.8.28**, OpenZeppelin **v5.7.0**, Node **26 LTS**, Postgres **18**, kind **v0.33.0**, Helm **v4.3.3**, Terraform **v1.17.3** + AWS provider **v6.75.0**.
- The full version table lives in `CLAUDE.md`. Bumps go through Dependabot PRs plus CI.

## ADR-0005: Keccak-256 hashing and secp256k1 via SP1-patched crate versions  *(accepted, Phase 0)*
- **Context:** the state tree, tx root, withdrawals root and data commitments are recomputed both in the guest (cycles matter) and on L1 (gas matters).
- **Decision:** Keccak-256 everywhere it is protocol-visible. Rust implementation: `tiny-keccak` **=2.0.2**. The guest workspace patches it with `sp1-patches/tiny-keccak` tag `patch-2.0.2-sp1-6.10.0` (precompile). secp256k1 will use `k256` **0.13.4** (patch `patch-k256-13.4-sp1-6.10.0`), **not** the newer k256 0.14, because only 0.13.4 is patched for SP1 6.10 (tags checked on GitHub 2026-12-13).
- **Alternatives:** SHA-256 (also accelerated in SP1, but L1 has no cheap native opcode, only a precompile call); Poseidon (cheap in circuits, but not accelerated in SP1's RISC-V model and expensive on L1).
- **Trade-off:** we can't take k256 0.14 improvements until SP1 patches it.

## ADR-0006: Proving environment  *(accepted for Phase 0 on 2026-12-13; the Phase 4 environment is still to be chosen)*
- **Measured context:** the dev laptop has 4.8 GiB in WSL and 4 threads. SP1 docs (checked 2026-12-13) state the Groth16 wrap needs about 14 GB RAM and PLONK about 60 GB; local Groth16/PLONK needs at least 16 GB RAM and Docker.
- **Phase 0 finding (measured):** constructing SP1 6.10's `CpuProver` alone peaks at ≈3.6 GiB RSS, even with a one-worker-per-stage profile (`zk/lowmem.env`). A core-proof attempt was stopped by the memory watchdog at 441 MiB available. Local proving doesn't fit next to the other projects, even for a 17k-cycle program.
- **Phase 0 decision:** proofs are **generated** on a GitHub-hosted runner by the `zk-prove` workflow (real CPU prover; triggered by the `zk-prove` PR label or manually) and **verified locally** with SP1's `LightProver` (`make sp1-verify`), which verifies real proofs and refuses to generate any. Execution and cycle counting also use the light prover (43 MiB). The mock prover is never used. No Groth16 or PLONK on the laptop.
- **CI finding (measured 2026-12-13, run 49089992749):** on the free GitHub-hosted runner (2 vCPU, 7.7 GiB, 3 GiB swap), even with the low-memory profile, used memory climbed 2.1 → 7.2 GiB within 2.5 min of proving the 17k-cycle hello program, and the watchdog stopped it at 246 MiB available. A first attempt with SP1 defaults lost the runner after ~6 min. **Conclusion: SP1 6.10 CPU core proving needs more than ~8 GB even for trivial programs, so no free environment available to this project can generate a real proof.** Real proof generation, including the Phase 0 hello proof, needs one of the ADR-0006 options (a)–(c), or a paid larger GitHub runner (≥16 GB). **Reviewer decision (2026-12-13):** the Phase 0 real-proof gate item is **deferred to Phase 4**, where a ≥16 GB prover environment (Prover Network or a short-lived VM) is needed anyway. Phase 0 closes with execute, the light verifier and the proving harness in place.
- **Options for Phase 4 (reviewer decides):** (a) Succinct Prover Network, if access is obtained; (b) a short-lived cloud VM with ≥32 GB RAM (Groth16) / ≥64 GB (PLONK), costed in `docs/BENCHMARK_PLAN.md`; (c) GPU proving only with explicit approval.

## ADR-0007: On-chain verifier binding  *(proposed, confirm in Phase 4)*
- **Context:** Succinct's `SP1VerifierGateway` routes proofs to versioned verifiers by a 4-byte selector. The gateway has an owner who can add routes and, per an unofficial third-party report not verified by us, has frozen at least one route. Sepolia also lists `V6_1_0_BROKEN_*` verifiers.
- **Addresses (from `sp1-contracts/contracts/deployments/11155111.json` @ v6.1.1, checked 2026-12-13):** Groth16 gateway `0x397A5f7f3dBd538f23DE225B51f532c34448dA9B`; PLONK gateway `0xd685a80aF2d1761648e56716af4868d850Dae49B`; `V6_1_0_SP1_VERIFIER_GROTH16` `0xb69f2584CBcFf99a58C4e7002E8b89Af54a6f4e2`; `V6_1_0_SP1_VERIFIER_PLONK` `0xc3c6dDDAc8829b233Dc6536Ec024775a57b0AF2A`.
- **Proposed decision:** our `ZKVerifier` wrapper calls a **pinned versioned verifier address** and changes it only via our timelock, which removes the gateway owner from the trust path. **Never** use any `*_BROKEN_*` entry.
- **Open item:** confirm which verifier version a proof from SDK 6.10.0 targets (circuit version / selector), and fork-test against it on Sepolia. Until then no address is hard-coded in any contract.

## ADR-0008: Local environment layout, compose project, ports  *(accepted, Phase 0)*
- Docker Engine inside WSL (no Docker Desktop). Compose project `aegisroll`, containers prefixed `aegisroll-`, all ports bound to `127.0.0.1` in a range that doesn't collide with other projects on this machine (5432/5433/6379/6380/9092 are taken):
  Anvil **28545**, Postgres **25432**, API **28080**, web **23000**, Prometheus **29090**, Grafana **23001**.
- Compose profiles: `lite` (default, what `make up` starts) and `full` (added phase by phase).
- Every heavy Make target runs a memory guard (`scripts/mem-guard.sh`, refuses when available RAM < 1.5 GiB).
- Repo location: `~/aegisroll` (WSL ext4, not `/mnt/c`); it satisfies the "inside WSL" rule.

## ADR-0009: Domain separation construction  *(accepted, Phase 0)*
`domain_hash(tag, data) = keccak256(keccak256(tag) || data)`, with tags as `'static` ASCII constants `AEGIS/v<N>/<purpose>`. The fixed-length tag prefix makes `(tag, data)` unambiguous. The same construction is trivially reproducible in Solidity. EIP-712 signing (user transactions) uses EIP-712's own domain separator, not this function. Specified in `docs/specs/protocol.md`.

## ADR-0010: GitHub Actions pinning  *(accepted, Phase 0)*
Actions are pinned to major-version tags now and kept current by Dependabot. In Phase 9 (supply-chain hardening) all third-party actions get pinned to full commit SHAs. Heavy jobs (full-depth fuzz, mutation, 1M-batch differential, zk builds) run on path filters / nightly / manual dispatch to save private-repo CI minutes.

## ADR-0011: Deterministic simulation framework  *(proposed, Phase 5)*
Lean towards **turmoil** (0.7.2, updated 2026-04) over madsim (0.2.34, last updated 2025-10). Turmoil simulates the network over real tokio. Decide with a spike in Phase 5.

## ADR-0012: Preconfirmation signing latency vs KMS  *(proposed, Phase 6)*
A remote KMS sign takes tens of milliseconds, which conflicts with the p50 < 50 ms preconf target. Proposed: the KMS-held sequencer identity key signs a per-epoch **session key** registered on L1, and the session key signs preconfirmations. The threat model will record that the session key lives in process memory.

## ADR-0013: Preconfirmation contents and ordering  *(proposed, Phase 6)*
A preconf commits to `(txHash, slot, l2BlockNumber, txIndex, chainId)`. The batch number is unknown at preconf time; the block-to-batch mapping is bound later by the posted batch header. Instant positional preconfs imply first-come-first-served order within a slot (fee priority governs admission, not reordering). Slashable on L1: equivocation, and a broken positional promise against a posted batch's tx root. Not slashable: lateness, liveness failures, censorship (handled by rotation, reputation, forced inclusion and the escape hatch).

## ADR-0014: Own primitive types and codec instead of alloy-primitives in protocol crates  *(accepted, Phase 1)*
- **Decision:** `aegis-types`/`aegis-crypto` use plain `[u8; 20]`/`[u8; 32]` and a hand-written strict fixed-layout codec (`codec::Reader`/`Writer`). EIP-712 hashing is implemented directly (≈60 lines) and checked against Foundry.
- **Why:** smaller guest binary and fewer cycles, full control of canonical encoding and rejection rules, and no dependency churn inside the zkVM. alloy is used on the host side only (L1 bindings, Phase 2+).
- **Trade-off:** we own correctness of the codec, mitigated by property tests (round-trip, tamper, decoder-never-panics) and cross-implementation vectors (Foundry).

## ADR-0015: Every user tx is a fixed 155 bytes  *(accepted, Phase 1)*
All three types share a 50-byte header and a 40-byte payload, so the decoder needs no length prefixes, rejects any other length, and batch sizing is exact. A future type with a different layout requires a new `version`.

## ADR-0016: RUSTSEC-2026-0387 (crypto-bigint timing) and the signing boundary  *(accepted, Phase 1)*
- **Context:** k256 0.13.4 is the only k256 that SP1 6.10 patches (ADR-0005). It depends on crypto-bigint 0.5.5, which is affected by RUSTSEC-2026-0387 (secret-dependent branches; fixed only in ≥0.7.6, checked 2026-12-13).
- **Exposure:** the leak needs *secret* operands. Protocol code (node and guest) only verifies and recovers signatures, on public data, so it is not exposed. Signing is exposed.
- **Decision:** signing in `aegis-crypto`/`aegis-types` sits behind an off-by-default `signing` feature enabled only via dev-dependencies (tests use public Anvil keys). Verified that normal builds of `aegis-types` and the zk guest don't enable it. The advisory is ignored in `deny.toml` and `.cargo/audit.toml` **with this reason**.
- **Obligation (Phase 3/6):** sequencer keys (block headers, preconfirmations) sign through a separate signer: either KMS (the key never leaves AWS), or a local signer on a crate version with crypto-bigint ≥0.7.9. The ignore entry is removed as soon as SP1 patches a fixed k256.

## ADR-0017: State tree = path-compressed binary SMT, content-addressed nodes, preimage multiproofs  *(accepted, Phase 1)*
- **Options:** (a) path-compressed binary sparse Merkle tree; (b) indexed incremental Merkle tree plus an authenticated address→index map; (c) a 16-ary Jellyfish-style tree.
- **Decision:** (a), binary with Keccak and domain separation (spec state-tree.md).
- **Why:**
  - Exclusion proofs come for free (the escape hatch needs them).
  - The root depends only on the state (no index allocation, so no ordering consensus problem).
  - Binary nodes are the cheapest to verify in Solidity and in the zkVM (Keccak precompile, 64-byte preimages).
  - The update code is small enough to share between node and guest.
  - (c) shortens paths but needs 15 siblings per level in proofs; (b) needs a second structure for exclusion.
- **Consequences:**
  - Path length is ~log₂(n) for Keccak-derived keys and up to 256 under adversarial prefix grinding. Grinding costs 2^d hashes per extra depth d. Every tx or L1 message touches a fixed, small key set (≤ 10 leaves; a forced transfer touches 9), so per-item work is bounded by 10 × 256 node hashes even in that worst case.
  - Multiproofs expand off-path siblings one level (64 vs 32 bytes) so deletions need no trusted hints. The measured size trade-off goes in BENCHMARKS when the guest consumes proofs (Phase 4).
  - Content addressing makes multi-version pruning need version-aware bookkeeping (Phase 1 step 4).

## ADR-0018: STF economics and L1-message semantics  *(accepted, Phase 1)*
- **Flat per-tx fee** (`min(maxFee, baseFee + tip)`) instead of gas. Every tx type has a fixed, small cost (≤ 10 leaves, ADR-0017), so metering would add complexity without bounding anything new. The base fee is burned to a sink leaf so the vault solvency invariant can count it.
- **Swap fee 30 bps on input, rounding toward the pool**, so `k` never decreases (property-tested). Pools exist from genesis in Phase 1; liquidity add/remove is out of scope until a phase needs it.
- **Deposit failures refund through the withdrawals tree** to the L1 sender (not a separate L1 refund mechanism). One claim path on L1, already proven by the batch proof.
- **Admission rejects make a sequenced block invalid, but only consume a forced tx.** The sequencer can always avoid the former; it cannot refuse the latter (censorship resistance).
- **Reads outside a proof fail, never default to zero.** A missing node in the guest is a proving error, not an empty account.

## ADR-0019: KV engine = RocksDB (MDBX kept as a tested alternative)  *(accepted, Phase 1)*
- **Candidates:** `rocksdb` 0.25.0 (rust-rocksdb org; synced `WriteBatch`, one CF per table) and `libmdbx` 0.9.0 (durable RW transactions, named tables). Both sit behind `aegis-storage`'s `Kv` trait and features. Both pass the conformance suite against the in-memory model and SIGKILL recovery tests (20 interrupting kills per engine, 0 lost acks, 0 divergences) in CI.
- **Measurement** (`engine_bench`, 2,000 durable blocks with ~3.5 items each, retain 64; `benchmarks/results/ci/kv-engines.jsonl`, rust-ci run 49130258595, one sample per engine):

  | | RocksDB | MDBX |
  |---|---|---|
  | bytes written per block (WAL + KV) | **24.8 KB** | 805 KB |
  | write amplification, synced 64×93 B batches | **1.7×** | 127× |
  | durable blocks/s · block p50/p99 | **764 · 1.31/1.97 ms** | 292 · 3.83/4.96 ms |
  | synced batch commit p50 | **0.18 ms** | 4.1 ms |
  | point read p50 | 0.90 µs | **0.48 µs** |
  | reopen | 248 ms | **4 ms** |
  | on-disk size | 9.6 MB | 16.8 MB (geometry preallocation) |

- **Decision:** RocksDB for the node.
  - **Primary reason (not a timing claim):** MDBX's copy-on-write B-tree rewrites a page path and meta page on every durable commit, which comes to 32× the bytes written per block at our one-commit-per-block cadence. That costs SSD endurance and cloud IOPS/throughput budget, which matters to the cost guardrails.
  - **Supporting (ci timings, not publishable):** higher durable throughput and lower commit latency.
  - **What MDBX does better:** faster point reads and near-instant reopen. Neither is the bottleneck: reads are in the µs range, and reopen happens once per start.
- **Dev-laptop note:** WSL2 acknowledges fsync in ~50 µs, so laptop durability timings are meaningless. The laptop's per-block numbers before the prune-cursor fix exposed a RocksDB tombstone-rescan problem in pruning (fixed: storage.md §3).
- **Revisit:** re-measure on `bench-*` with ≥5 repetitions (BENCHMARK_PLAN.md), plus a batching/group-commit variant, before publishing any storage numbers. MDBX stays compiled and tested in CI, so switching back is cheap if the bench machine disagrees.

## ADR-0020: Crash testing by deterministic simulation  *(accepted, Phase 1)*
- **Options:** (a) the `fail` crate's failpoints with panics; (b) killing real processes; (c) a deterministic simulated FS/KV with a crash clock.
- **Decision:** (c) for the ≥1,000-run gate, with (b) added per engine in ADR-0019.
- **Why:**
  - (a) and (b) can't model unsynced data (the page cache survives a process kill), so they never produce torn writes, which are the hard case.
  - The `fail` crate's global registry also conflicts with parallel tests.
  - (c) is reproducible from a printed seed, needs no root, runs 1,000 runs in ~22 s (dev laptop), and crashes at *every* I/O op class, including inside recovery.
- **Limits:** it assumes engine atomicity and POSIX fsync semantics (storage.md §6).

---

## ADR-0021: L1 governance = non-upgradeable contracts, timelock owner, council guardian with pause-only powers  *(accepted, Phase 2)*
- **Context:** the brief asks for a timelock + council skeleton, and the trust model promises an upgrade delay longer than the exit window. Proxies add an "upgrade anything" power and storage-layout risk.
- **Decision:**
  - **No proxies.** The privileged powers are explicit functions: verifier and vkey rotation, sequencer allowlist, finalization delay (≤ 7 days), guardian replacement, and reverting *unfinalized* batches.
  - **Owner of RollupCore and L1Vault:** an OZ `TimelockController` with no admin, so it administers itself (council proposes, executes and cancels). Ownership moves are two-step (`Ownable2Step`).
  - **Guardian (council), instant powers:** pause deposits and pause finalization, nothing else. It can't touch claims of already finalized batches, forced txs, or any funds.
  - **L1Inbox** has no owner at all.
- **Why the finalization delay exists despite validity proofs:** it's the window in which the guardian can stop a root accepted through a soundness bug (verifier, guest or STF) from becoming claimable, and the timelock can then `revertBatches`. This is a Stage 0 safety net (TRUST_MODEL.md).
- **Trade-offs:** a bug fix means redeploying and migrating instead of upgrading (acceptable on testnet). The council's pause is a liveness power over new withdrawals, listed in TRUST_MODEL.md. The exit window is fully specified only with forced inclusion and the escape hatch (Phase 6); until then the local delays are `timelock 2 days > finalization 1 hour`, asserted in tests.

## ADR-0022: Calldata DA is enforced with a top-level-call check; batch commitments bind the queue end at submission  *(accepted, Phase 2)*
- **Calldata DA:** `submitBatch` hashes `batchData` from calldata and requires `msg.sender == tx.origin`. A contract caller could pass bytes built in memory that never appear in any transaction input, so no one could reconstruct the batch. The `tx.origin` check is not authorization: the sequencer allowlist is. EIP-7702 delegated EOAs still satisfy it, because the call is still top level.
- **Header binds `l1QueueIndexEnd` at submission** (added to the draft header). The queue range a batch consumes is fixed when its data is published, not when it's proven. That lets Phase 6 enforce the forced-inclusion deadline at submission, against the sequencer's own action rather than against proving latency. public-values.md rule 4 is updated to match.
- **Proof acceptance** checks every public value against the stored commitments, and changing any single field reverts with the field's name (tested for all 15 bound fields). Public values must be exactly 512 bytes: `abi.decode` alone accepts trailing bytes.

## ADR-0023: Withdrawals tree and `txRoot` = padded binary Merkle tree with separate leaf and node tags  *(accepted, Phase 2)*
- Leaves are padded with `EMPTY` to a power of two; an internal node is `domainHash(nodeTag, l ‖ r)`. Withdrawal leaves use `AEGIS/v1/withdrawal` and nodes `AEGIS/v1/withdrawal-node`. The `txRoot` nodes use `AEGIS/v1/tx-root`, with tx hashes as leaves.
- The verifier requires `index < 2^len(proof)`, so a proof of a different length can't reuse an index. A shorter path to an *internal node* is structurally valid (a test demonstrates it), so **leaf/node tag separation is load-bearing**: a forged claim would need a preimage of a node hash under the leaf tag.
- **Considered:** an OZ `MerkleProof`-style sorted-pair tree. It was rejected because sorting hides positions and we need `(batch, index)` uniqueness for the claim bitmap; it would also need its own Rust mirror anyway.
- Shared Rust implementation: `aegis_types::merkle`; Solidity: `MerkleTree.sol`. Vectors are cross-checked (ADR-0025).

## ADR-0024: Test verifier policy  *(accepted, Phase 2)*
- The only non-SP1 verifier is `test/mocks/TestOnlyFakeVerifier`, which lives under `test/`, not `src/`. It accepts only `proof == 0xfa4efa4e ‖ keccak256(abi.encode(vkey, publicValues))`, which anyone can compute. Unlike accept-all, it still catches wiring bugs (wrong bytes, wrong vkey). Its constructor reverts on every chain except 31337, as do `TestOnlyToken` and `LocalDeployment`. So it cannot reach Sepolia even by mistake.
- Every output that uses it is labelled "fake proof" (scripts, tests, README). Real proofs, and the pinned SP1 verifier, arrive in Phase 4 (ADR-0007).

## ADR-0025: Cross-language fixtures are generated from Rust and checked for staleness  *(accepted, Phase 2)*
- `crates/aegis-fixtures` writes `contracts/test/fixtures/{vectors,flow}.json`. Its Rust test fails if the committed files differ from what the code generates today, and the Solidity tests fail if Solidity disagrees with them. Covered: L1 message encodings and the queue chain (edge amounts, forced txs of 0/1/155/1024 bytes), withdrawal leaves/roots/proofs (1, 2, 3, 5 and 8 leaves), and batch hashes.
- `flow.json` is one L2 block **executed by `aegis-stf`**: 2 deposits, a forced transfer, 2 withdrawals. The deployment addresses are computed by the generator (CREATE from Anvil account 0) and checked against `cast compute-address`. The Anvil e2e and the Foundry flow test both reproduce its queue hash, batch hash and data commitment on-chain.

## Assumptions (unverified; each must be confirmed or replaced before the phase that depends on it)
| # | Assumption | Verify in |
|---|---|---|
| A1 | Proofs from SDK 6.10.0 are verifiable by the deployed v6.1.x Sepolia verifiers | Phase 4 |
| A2 | Sepolia `prevrandao` is an acceptable (biasable, documented) leader-schedule seed | Phase 6 |
| A3 | Chaos Mesh NetworkChaos works on kind under this WSL2 kernel (`CONFIG_NET_SCH_NETEM=m` present) | Phase 10 |
| A4 | The reported freeze of a v5 Groth16 gateway route (third-party PR, not official) | Phase 4 |
| A5 | GitHub-hosted runner sizes and free-minute limits for private repos | measured in Phase 0: 2 vCPU / 7.7 GiB / 3 GiB swap |
| A6 | SP1's k256 patch pulls `ecdsa` from tag `sp1-skip-verify-on-recovery`; recovery inside the guest must still be cryptographically constrained (no unchecked hint). Must read the patch source and add a negative test (a forged signature fails inside the guest) | Phase 4 (soundness suite) |
