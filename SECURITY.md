# Security policy

AegisRoll is a **testnet-only research and portfolio project**. It is **not audited** and must not hold real funds. There is no mainnet deployment and there will not be one.

## Reporting a vulnerability
Please report suspected vulnerabilities privately through GitHub's **"Report a vulnerability"** (Security Advisories) on this repository, not through a public issue. Include reproduction steps and affected commit(s). Expect an acknowledgement within 7 days.

## Scope
Contracts in `contracts/`, the Rust node stack in `crates/`, the ZK guest/host in `zk/`, services, and infrastructure-as-code. Out of scope: third-party dependencies (report upstream), and test-only contracts under `contracts/src/mocks/` and `contracts/test/`.

## Keys
Only throwaway, publicly known Anvil keys appear in this repository (`.env.example`). Real testnet keys live only in a gitignored `.env` or in a cloud KMS. If you find what looks like a real secret in the history, please report it as above.

See also: [THREAT_MODEL.md](THREAT_MODEL.md), [docs/TRUST_MODEL.md](docs/TRUST_MODEL.md).
