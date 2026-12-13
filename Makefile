# AegisRoll developer entry points. `make help` lists targets.
# Heavy targets run scripts/mem-guard.sh first (docs/ENVIRONMENT.md).

SHELL := /usr/bin/env bash
.SHELLFLAGS := -euo pipefail -c
.DEFAULT_GOAL := help

COMPOSE      := docker compose --profile lite
SP1_PATH     := $(HOME)/.sp1/bin
FOUNDRY_PATH := $(HOME)/.foundry/bin
export PATH  := $(PATH):$(SP1_PATH):$(FOUNDRY_PATH):$(HOME)/.local/bin
RESULTS_DIR  := benchmarks/results/$(or $(AEGIS_BENCH_ENV),dev-laptop)

.PHONY: help
help: ## List targets
	@grep -hE '^[a-zA-Z0-9_-]+:.*?## ' $(MAKEFILE_LIST) | awk 'BEGIN{FS=":.*?## "}{printf "  \033[36m%-18s\033[0m %s\n",$$1,$$2}'

# ---------- local stack ----------
.PHONY: up down ps logs
up: ## Start the lite stack (Anvil + Postgres) and wait until healthy
	@scripts/mem-guard.sh 1024
	$(COMPOSE) up -d --wait
	@echo "Anvil:    http://127.0.0.1:$${ANVIL_PORT:-28545}"
	@echo "Postgres: postgres://127.0.0.1:$${POSTGRES_PORT:-25432}"

down: ## Stop the stack (keeps volumes)
	$(COMPOSE) down

ps: ## Show stack status
	$(COMPOSE) ps

logs: ## Tail stack logs
	$(COMPOSE) logs -f --tail=100

# ---------- Rust ----------
.PHONY: check fmt fmt-check lint test nostd deny audit
check: ## cargo check the workspace
	cargo check --workspace --all-targets

fmt: ## Format Rust + Solidity
	cargo fmt --all
	cd contracts && forge fmt

fmt-check: ## Check formatting (Rust + Solidity)
	cargo fmt --all --check
	cd contracts && forge fmt --check

lint: ## clippy with warnings as errors
	cargo clippy --workspace --all-targets -- -D warnings

test: ## Run Rust tests (nextest if installed) and Foundry tests (local profile)
	@scripts/mem-guard.sh
	@if command -v cargo-nextest >/dev/null; then cargo nextest run --workspace; else cargo test --workspace; fi
	cd contracts && FOUNDRY_PROFILE=local forge test

nostd: ## Prove the no_std crates build for bare-metal RISC-V
	cargo check --target riscv64imac-unknown-none-elf --no-default-features \
	  -p aegis-types -p aegis-crypto -p aegis-state -p aegis-stf

deny: ## cargo-deny (licenses, bans, advisories, sources)
	cargo deny check

audit: ## cargo-audit (RustSec advisories)
	cargo audit

# ---------- contracts ----------
.PHONY: contracts-build contracts-test
contracts-build: ## forge build
	cd contracts && forge build

contracts-test: ## forge test (local profile: short fuzz/invariants)
	cd contracts && FOUNDRY_PROFILE=local forge test

# ---------- ZK ----------
.PHONY: zk-build sp1-execute sp1-hello
zk-build: ## Build the SP1 guest + host (release)
	@scripts/mem-guard.sh
	cd zk && cargo build --release -p aegis-zk-host

sp1-execute: zk-build ## Execute the hello guest in the SP1 executor (cycle count)
	@mkdir -p $(RESULTS_DIR)
	zk/target/release/hello execute | tee $(RESULTS_DIR)/sp1-hello-execute.json

sp1-hello: zk-build ## Phase 0 gate: real core STARK proof of the hello guest + verify + tamper check
	@scripts/mem-guard.sh 2048
	@mkdir -p $(RESULTS_DIR)
	cd zk && AEGIS_PROOF_DIR=target/proofs target/release/hello prove | tee ../$(RESULTS_DIR)/sp1-hello-prove-core.json

# ---------- hygiene ----------
.PHONY: secrets contrast
secrets: ## Scan git history and uncommitted changes for secrets
	gitleaks git . --config .gitleaks.toml --no-banner --redact
	gitleaks git . --pre-commit --config .gitleaks.toml --no-banner --redact

contrast: ## WCAG contrast check of design tokens
	python3 -I scripts/check-contrast.py
