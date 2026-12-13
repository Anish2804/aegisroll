#!/usr/bin/env bash
# Phase 2 gate: deposit -> forced tx -> batch -> proof -> finalize -> withdraw, on a FRESH local
# Anvil (`make up`), using Anvil's unlocked default accounts (no keys anywhere).
#
# The batch is contracts/test/fixtures/flow.json: one L2 block REALLY executed by aegis-stf from the
# exact messages this script enqueues. The on-chain queue hash and batch hash must equal the Rust
# values. ONLY THE PROOF IS FAKE (TestOnlyFakeVerifier, refuses non-local chains) until Phase 4.
set -euo pipefail
RPC="${L1_RPC_URL:-http://127.0.0.1:28545}"
cd "$(dirname "$0")/../contracts"
F=test/fixtures/flow.json
# Fixture lookup: j .a.b[0].c  (lists are printed comma-joined)
j() { python3 -I -c '
import json, re, sys
v = json.load(open(sys.argv[1]))
for name, idx in re.findall(r"\.(\w+)|\[(\d+)\]", sys.argv[2]):
    v = v[name] if name else v[int(idx)]
print(",".join(v) if isinstance(v, list) else v)' "$F" "$1"; }
ok() { printf '  ok  %s\n' "$*"; }
die() { printf 'FAIL %s\n' "$*" >&2; exit 1; }
eq() { [ "$(echo "$2" | tr 'A-F' 'a-f')" = "$(echo "$3" | tr 'A-F' 'a-f')" ] && ok "$1" || die "$1: got $2, want $3"; }
send() { local from=$1; shift; cast send -q --rpc-url "$RPC" --unlocked --from "$from" "$@" >/dev/null; }
call() { cast call --rpc-url "$RPC" "$@"; }

[ "$(cast chain-id --rpc-url "$RPC")" = 31337 ] || die "not a local Anvil at $RPC"
DEPLOYER=$(j .deployer); SEQ=$(j .sequencer); DEPOSITOR=$(j .depositor); REC=$(j .l1Recipient)
[ "$(cast nonce "$DEPLOYER" --rpc-url "$RPC")" = 0 ] || die "Anvil is not fresh (deployer nonce != 0): make down && make up"

echo "1. deploy (TEST-ONLY verifier and token)"
forge script script/DeployLocal.s.sol --rpc-url "$RPC" --broadcast --unlocked --sender "$DEPLOYER" -q >/dev/null
TOKEN=$(j .expected.erc20); INBOX=$(j .expected.inbox); ROLLUP=$(j .expected.rollup); VAULT=$(j .expected.vault); VERIFIER=$(j .expected.verifier)
eq "genesis batch hash (Rust == Solidity)" "$(call "$ROLLUP" 'batch(uint64)((bytes32))' 0 | tr -d '()')" "$(j .genesisBatchHash)"

echo "2. deposits + forced tx"
send "$DEPLOYER" "$TOKEN" 'mint(address,uint256)' "$DEPOSITOR" "$(j .depositToken)"
send "$DEPOSITOR" "$VAULT" 'depositETH(address)' "$(j .l2User)" --value "$(j .depositEth)"
send "$DEPOSITOR" "$TOKEN" 'approve(address,uint256)' "$VAULT" "$(j .depositToken)"
send "$DEPOSITOR" "$VAULT" 'depositERC20(uint32,address,uint256)' 1 "$(j .l2User)" "$(j .depositToken)"
send "$REC" "$INBOX" 'enqueueForcedTx(bytes)' "$(j .forcedRawTx)"
eq "L1 queue hash after 3 messages (Solidity == aegis-stf L1_QUEUE_HASH)" "$(call "$INBOX" 'hashAt(uint64)(bytes32)' 3)" "$(j .batch.l1QueueHashEnd)"

echo "3. submit batch (calldata DA)"
send "$SEQ" "$ROLLUP" 'submitBatch(uint64,uint64,uint64,bytes32,bytes)' 1 1 3 "$(j .batch.txRoot)" "$(j .batch.batchData)"
eq "batch hash (Rust == Solidity)" "$(call "$ROLLUP" 'batch(uint64)((bytes32))' 1 | tr -d '()')" "$(j .batch.batchHash)"

echo "4. prove (FAKE proof until Phase 4) over the real STF outputs"
PV=$(cast abi-encode 'f(uint32,uint64,uint64,uint64,bytes32,bytes32,bytes32,bytes32,bytes32,uint64,uint64,uint64,uint64,bytes32,bytes32,bytes32)' \
  1 31337 "$(j .rollupId)" 1 "$(j .genesisBatchHash)" "$(j .genesisStateRoot)" "$(j .batch.postStateRoot)" \
  "$(j .batch.dataCommitment)" "$(j .batch.txRoot)" 1 1 0 3 \
  0x0000000000000000000000000000000000000000000000000000000000000000 "$(j .batch.l1QueueHashEnd)" "$(j .batch.withdrawalsRoot)")
VKEY=$(call "$ROLLUP" 'programVKey()(bytes32)')
PROOF=$(call "$VERIFIER" 'proofFor(bytes32,bytes)(bytes)' "$VKEY" "$PV")
send "$SEQ" "$ROLLUP" 'proveBatch(bytes,bytes)' "$PV" "$PROOF"
eq "lastProven" "$(call "$ROLLUP" 'lastProven()(uint64)')" 1

echo "5. finalize after the delay"
DELAY=$(call "$ROLLUP" 'finalizationDelay()(uint64)')
cast rpc --rpc-url "$RPC" evm_increaseTime "$DELAY" >/dev/null && cast rpc --rpc-url "$RPC" evm_mine >/dev/null
send "$DEPLOYER" "$ROLLUP" 'finalizeBatches(uint64)' 10
eq "finalized state root == aegis-stf post-state root" "$(call "$ROLLUP" 'finalizedStateRoot()(bytes32)')" "$(j .batch.postStateRoot)"

echo "6. claim withdrawals (relayed by a third party)"
ETH0=$(cast balance "$REC" --rpc-url "$RPC")
for i in $(seq 0 $(( $(j .batch.withdrawalCount) - 1 ))); do
  W=".batch.withdrawals[$i]"
  send "$DEPLOYER" "$VAULT" 'claimWithdrawal(uint64,uint64,address,uint32,uint128,bytes32[])' \
    1 "$(j "$W.index")" "$(j "$W.recipient")" "$(j "$W.asset")" "$(j "$W.amount")" "[$(j "$W.proof")]"
done
ETH1=$(cast balance "$REC" --rpc-url "$RPC")
eq "ETH received" "$(python3 -c "print($ETH1-$ETH0)")" "$(j '.batch.withdrawals[0].amount')"
eq "TEST received" "$(call "$TOKEN" 'balanceOf(address)(uint256)' "$REC" | awk '{print $1}')" "$(j '.batch.withdrawals[1].amount')"
if send "$DEPLOYER" "$VAULT" 'claimWithdrawal(uint64,uint64,address,uint32,uint128,bytes32[])' \
  1 0 "$(j '.batch.withdrawals[0].recipient')" 0 "$(j '.batch.withdrawals[0].amount')" "[$(j '.batch.withdrawals[0].proof')]" 2>/dev/null; then
  die "double claim succeeded"
fi
ok "double claim rejected"
echo "e2e L1 flow: PASS (proof faked; everything else real)"
