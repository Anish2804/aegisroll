# Demo script (outline; written in full in Phase 13)

Ten-step story, about 3 minutes, using only real local/testnet transactions (no seeded fake data):
1. Deposit ETH on Sepolia (L1Inbox).
2. The balance appears on L2 (deposit consumed in queue order).
3. Send a transfer and receive a signed preconfirmation (latency shown, labelled with its source).
4. Watch the lifecycle view: soft → posted → proven → finalized, each with L1 links.
5. Withdraw, then claim on L1 with a Merkle proof.
6. Run "verify from L1": a fresh node reproduces the same state root.
7. A faulty leader equivocates and is slashed on L1 (evidence tx linked).
8. Chaos control room: kill the leader pod, partition the network; SLO gauges recover and the invariants stay green.
9. Parallel execution lab: speedup vs conflict rate (REPLAY of stored benchmark runs, labelled).
10. Prover dashboard: cycles, time and cost per tx (benchmark-machine data, labelled).
