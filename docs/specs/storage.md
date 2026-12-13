# Storage, WAL and recovery (v1, normative since Phase 1; `aegis-storage`, `aegis-exec`)

## 1. Backend interface
`Kv`: point `get`, ordered `range`, and **atomic, durable** `write(WriteBatch)` over the column families:

| CF | Key | Value |
|---|---|---|
| `nodes` | node hash | `birth u64 · tag u8 · body` (leaf: `key · value`; internal: `left · right`) |
| `stale` | `version u64 · hash` | empty: the node stopped being reachable at `version` |
| `roots` | `version u64` | root (every retained version) |
| `meta` | `"head"` / `"pruned"` | `height u64 · root` / prune cursor `u64` |

Engines (features `rocksdb`, `mdbx`): `RocksKv` (one column family per CF; `WriteBatch` with `sync=true`) and `MdbxKv` (one named table per CF; one RW transaction in `SyncMode::Durable`). The choice is in ADR-0019. `MemKv` is used for tests and simulation. All three pass the same conformance test against the in-memory model, including across reopens. Every node read is re-hashed, so a corrupted value is detected, never trusted.

## 2. Write-ahead log
- Segments are named `wal-<firstHeight:020>.log`, with header `"AEGISWAL" · 0x01 · firstHeight u64`.
- Record: `len u32 · crc32c(height ‖ payload) u32 · height u64 · payload`. Heights are consecutive across the log. The payload is the block in the node-local encoding (`aegis-exec::wire`).
- Every append is **fsynced before it returns**. Creating or removing a segment also fsyncs the directory.
- Open:
  - In the last segment, everything from the first damaged record on is a torn tail and is truncated. Fsync-per-record means power loss can only damage the record being written.
  - Damage in an earlier segment, a bad header, a height gap or a record that doesn't decode is **corruption**: an error, never a silent drop.
- Checkpoint: segments whose records are all ≤ the committed head are deleted. The active segment is kept.

## 3. Versions and pruning
- Committing block `h` writes one atomic batch: new nodes (`birth = h`), stale entries `(h, hash)` (excluding any hash that is also re-created in `h`), `roots[h]` and `head`.
- Pruning to `oldest` deletes each stale entry `(v, hash)` with `v ≤ oldest`, but deletes the node only if `birth ≤ v`. A node that was re-created later (same content, same hash) is kept, which is the content-addressing hazard of ADR-0017. Roots below `oldest` are deleted.
- Pruning is idempotent and resumable. A persisted cursor `pruned = P` (written in the same batch) records that every stale entry below `P` is processed, so scans start at `P`. Without it, an LSM engine re-scans the tombstones of every earlier prune. Measured on RocksDB: per-block latency 5.5 → 1.0 ms p50 (dev laptop).

## 4. Snapshots
- Format: `"AEGISSNP" · 0x01 · height u64 · root · count u64 · (len u32 · node)* · crc32c`, with nodes in DFS order and no birth versions.
- Import re-hashes every node and requires the node set to be **exactly** the tree under `root` (no missing, extra or duplicate nodes). It writes everything in one atomic batch as version `height`.

## 5. Durable executor
For each block:
1. Run the pure STF over the KV tree. An invalid block writes nothing.
2. WAL append + fsync. This is the **durability/ack point**: from here the block survives any crash (preconfirmations will be issued only after it, Phase 3).
3. Atomic KV commit (§3).
4. Maintenance: prune to `head + 1 − retain`, and checkpoint the WAL every N blocks.

Recovery: read `head`, replay the WAL records above it through the STF (they must be `head+1, head+2, …`, and a logged block failing on replay is corruption), then re-run maintenance. The last step is needed because a crash can interrupt pruning after the last durable commit; the crash harness found that (§6).

Any I/O error from `execute` is fatal for the handle: reopen.

## 6. Crash testing (ADR-0020)
- **Model:** deterministic simulation. `SimFs` keeps durable and volatile bytes per file; power loss keeps a random prefix of the volatile bytes (torn writes). `MemKv` batches are atomic. A shared `CrashClock` fails I/O op number *N* and everything after it.
- **Run:** 1–4 power losses at random ops, including during recovery. Verified each time:
  - no acknowledged block is lost
  - the recovered root equals an independent in-memory oracle at that height
- **End of run:** same final root as the oracle; nodes stored == nodes reachable from the retained versions (no dangling, no leak); pruned roots gone; snapshot round-trip.
- **CI:** 1,000 runs per CI run with a fresh seed.
- **Mutation check:** removing the WAL fsync makes the harness fail within 300 runs.
- **Limits:** the simulation trusts the engine's atomic-batch guarantee and POSIX fsync semantics.
- **Real engines (`aegis-exec/tests/kill.rs`):** a child process runs the executor on RocksDB/MDBX and real WAL files and is SIGKILLed at random moments. Kills only count if they land after the child acknowledged a block, and most must. After each kill the parent recovers and checks no lost ack and the oracle root. This covers process crashes of the real engines; it doesn't reproduce power loss, because the page cache survives SIGKILL.
