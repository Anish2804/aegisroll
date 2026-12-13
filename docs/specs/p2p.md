# P2P protocol (DRAFT v0, Phase 5)

Transport: libp2p (rust-libp2p 0.57.x) over TCP, with Noise and Yamux. Discovery: static bootnodes plus Kademlia.

## Gossipsub topics (`/aegis/<rollupId>/<name>/1`)
| Topic | Payload | Max size | Validation before forwarding |
|---|---|---|---|
| `txs` | canonical user tx | 1 KiB | decodes canonically; low-s signature; chain/rollup domain; basic nonce window |
| `blocks` | block header + txs | 2 MiB | the leader of the slot signed it; parent known or buffered; size cap |
| `preconfs` | signed preconf | 256 B | signer = scheduled leader for the slot |
| `batches` | batch announcement (L1 tx hash + header) | 1 KiB | consistent with the L1 watcher |

Invalid messages are rejected (penalized in peer scoring); duplicates are ignored. Peer scoring parameters are documented with the code.

## Request-response
- `/aegis/sync/blocks/1`: `(from, count ≤ 256)` → blocks
- `/aegis/sync/snapshot/1`: `(snapshotId, chunkIndex)` → chunk + proof against the snapshot's state root

## Limits
Per-peer inbound rate limits, maximum peers (inbound and outbound separately), message size caps enforced before decoding. Every decoder has a cargo-fuzz target.
