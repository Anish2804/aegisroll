# AegisRoll architecture (DRAFT, Phase 0)

> Describes the **target** design. Each section says what exists today; components marked *planned* aren't built yet. Specs: `docs/specs/`. Decisions: `docs/DECISIONS.md`. Trust model: `docs/TRUST_MODEL.md`.

## 1. Components
```mermaid
flowchart LR
  subgraph L1["Ethereum L1 (Anvil / Sepolia)"]
    Inbox[L1Inbox<br/>deposit + forced queue]
    Core[RollupCore<br/>batches, roots, finality]
    Vault[L1Vault<br/>custody, claims, escape]
    Reg[SequencerRegistry]
    Slash[PreconfSlasher]
    Ver[ZKVerifier → pinned SP1 verifier]
    Gov[Timelock + council]
  end
  subgraph L2["AegisRoll L2 (Rust)"]
    RPC[RPC gateway] --> Node[Full nodes]
    Seq[Sequencer set<br/>leader per slot] -- gossip --> Node
    Seq -- preconfs --> RPC
    Prover[Prover coordinator + workers]
    Watch[L1 watcher]
  end
  Users((Users / wallets)) --> RPC
  Users -- deposit / force / claim / exit --> Inbox
  Seq -- submitBatch (calldata DA) --> Core
  Prover -- proveBatch (SP1 proof) --> Core
  Core --> Ver
  Watch -- events --> Seq & Node
  Slash --> Reg
  Gov -. timelocked upgrades .-> Core & Vault & Inbox & Reg
```

## 2. Crate map (all exist as skeletons; implementation phase in brackets)
`aegis-types` [1] · `aegis-crypto` [0–1, Keccak + domain separation implemented] · `aegis-state` [1] · `aegis-storage` [1] · `aegis-stf` [1] · `aegis-exec` [1/7] · `aegis-mempool` [3] · `aegis-p2p` [5] · `aegis-sequencer` [3/6] · `aegis-node` [3] · `aegis-l1` [2/3] · `aegis-prover` [4] · `aegis-telemetry` [8] · `aegis-sim` [5] · `aegis-loadgen` [7] · `aegis-cli` [3+].
`aegis-stf` is the single source of truth, used unchanged by the node and the SP1 guest (`zk/guest`). It is `no_std`, and CI builds it for bare-metal RISC-V.

## 3. Transaction lifecycle *(planned; Phases 3–6)*
```mermaid
sequenceDiagram
  participant U as User
  participant L as Leader (sequencer)
  participant N as Full nodes
  participant P as Prover
  participant C as RollupCore (L1)
  U->>L: aegis_sendTransaction (EIP-712 signed)
  L-->>U: Preconf receipt (txHash, slot, block, index), signed
  L->>N: gossip L2 block (soft)
  L->>C: submitBatch(header, calldata) → posted
  P->>C: proveBatch(SP1 proof, public values) → proven
  Note over C: safety delay elapses → finalized
  U->>C: claim withdrawal (Merkle proof vs withdrawalsRoot)
```

## 4. Further sequence diagrams (added with their phases)
Deposit/withdraw (2–3) · batch + proof + finality (4) · preconf + slashing (6) · forced inclusion and escape hatch (6) · crash recovery (1) · chaos game day (10).
