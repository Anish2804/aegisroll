// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {stdJson} from "forge-std/StdJson.sol";

import {L1Vault} from "../../src/bridge/L1Vault.sol";
import {RollupCore} from "../../src/core/RollupCore.sol";
import {PublicValues} from "../../src/libraries/PublicValues.sol";
import {LocalDeployment} from "../../script/LocalDeployment.sol";

/// @notice Deposit -> forced tx -> batch -> (fake) proof -> finalize -> claim, driven by
///         test/fixtures/flow.json: one L2 block REALLY executed by aegis-stf from the very
///         messages this test enqueues. The L1 queue hash, batch hash and withdrawals root
///         computed here must equal the Rust values. Only the proof is fake (Phase 4).
contract FlowTest is Test {
    using stdJson for string;

    string internal flow;
    LocalDeployment.Deployment internal d;
    address internal deployer;
    address internal sequencer;
    address internal depositor;
    address internal recipient;

    function setUp() public {
        flow = vm.readFile("test/fixtures/flow.json");
        deployer = flow.readAddress(".deployer");
        sequencer = flow.readAddress(".sequencer");
        depositor = flow.readAddress(".depositor");
        recipient = flow.readAddress(".l1Recipient");
        vm.startPrank(deployer);
        d = LocalDeployment.deploy(
            deployer,
            deployer,
            sequencer,
            uint64(flow.readUint(".rollupId")),
            flow.readBytes32(".genesisStateRoot")
        );
        vm.stopPrank();
    }

    function test_addressesMatchFixture() public view {
        assertEq(address(d.timelock), flow.readAddress(".expected.timelock"));
        assertEq(address(d.verifier), flow.readAddress(".expected.verifier"));
        assertEq(address(d.token), flow.readAddress(".expected.erc20"));
        assertEq(address(d.inbox), flow.readAddress(".expected.inbox"));
        assertEq(address(d.rollup), flow.readAddress(".expected.rollup"));
        assertEq(address(d.vault), flow.readAddress(".expected.vault"));
        assertEq(d.rollup.batch(0).batchHash, flow.readBytes32(".genesisBatchHash"));
    }

    function test_fullFlow() public {
        uint256 ethIn = flow.readUint(".depositEth");
        uint256 tokIn = flow.readUint(".depositToken");
        address l2User = flow.readAddress(".l2User");

        // 1. L1 -> L2: two deposits and one forced tx, in fixture order
        vm.deal(depositor, ethIn);
        d.token.mint(depositor, tokIn);
        vm.startPrank(depositor);
        d.vault.depositETH{value: ethIn}(l2User);
        d.token.approve(address(d.vault), tokIn);
        d.vault.depositERC20(1, l2User, tokIn);
        vm.stopPrank();
        vm.prank(recipient);
        d.inbox.enqueueForcedTx(flow.readBytes(".forcedRawTx"));
        // Solidity queue == the STF's L1_QUEUE_HASH after consuming the same messages
        assertEq(d.inbox.hashAt(3), flow.readBytes32(".batch.l1QueueHashEnd"), "queue hash");

        // 2. sequencer posts the batch (calldata DA)
        bytes memory data = flow.readBytes(".batch.batchData");
        vm.prank(sequencer, sequencer);
        uint64 n = d.rollup.submitBatch(1, 1, 3, flow.readBytes32(".batch.txRoot"), data);
        assertEq(n, 1);
        RollupCore.Batch memory b = d.rollup.batch(1);
        assertEq(b.dataCommitment, flow.readBytes32(".batch.dataCommitment"), "data commitment");
        assertEq(b.batchHash, flow.readBytes32(".batch.batchHash"), "batch hash");

        // 3. proof (FAKE until Phase 4) over the real STF outputs
        bytes memory pv = abi.encode(
            PublicValues.Values({
                version: 1,
                l1ChainId: 31_337,
                rollupId: uint64(flow.readUint(".rollupId")),
                batchNumber: 1,
                prevBatchHash: flow.readBytes32(".genesisBatchHash"),
                preStateRoot: flow.readBytes32(".genesisStateRoot"),
                postStateRoot: flow.readBytes32(".batch.postStateRoot"),
                batchDataCommitment: flow.readBytes32(".batch.dataCommitment"),
                txRoot: flow.readBytes32(".batch.txRoot"),
                l2BlockStart: 1,
                l2BlockEnd: 1,
                l1QueueIndexStart: 0,
                l1QueueIndexEnd: 3,
                l1QueueHashStart: bytes32(0),
                l1QueueHashEnd: flow.readBytes32(".batch.l1QueueHashEnd"),
                withdrawalsRoot: flow.readBytes32(".batch.withdrawalsRoot")
            })
        );
        d.rollup.proveBatch(pv, d.verifier.proofFor(LocalDeployment.LOCAL_VKEY, pv));

        // 4. finalize after the delay
        vm.warp(vm.getBlockTimestamp() + LocalDeployment.FINALIZATION_DELAY);
        assertEq(d.rollup.finalizeBatches(1), 1);
        assertEq(d.rollup.finalizedStateRoot(), flow.readBytes32(".batch.postStateRoot"));

        // 5. claim both withdrawals (relayed by a third party)
        uint256 ethBefore = recipient.balance;
        uint256 count = flow.readUint(".batch.withdrawalCount");
        assertEq(count, 2);
        for (uint256 i; i < count; ++i) _claim(i);
        assertEq(recipient.balance - ethBefore, flow.readUint(".batch.withdrawals[0].amount"));
        assertEq(d.token.balanceOf(recipient), flow.readUint(".batch.withdrawals[1].amount"));
        assertEq(address(d.vault).balance, ethIn - flow.readUint(".batch.withdrawals[0].amount"));

        // 6. never twice
        vm.expectRevert(abi.encodeWithSelector(L1Vault.AlreadyClaimed.selector, 1, 0));
        _claim(0);
    }

    function _claim(uint256 i) internal {
        string memory p = string.concat(".batch.withdrawals[", vm.toString(i), "]");
        d.vault
            .claimWithdrawal(
                1,
                uint64(flow.readUint(string.concat(p, ".index"))),
                flow.readAddress(string.concat(p, ".recipient")),
                uint32(flow.readUint(string.concat(p, ".asset"))),
                uint128(flow.readUint(string.concat(p, ".amount"))),
                flow.readBytes32Array(string.concat(p, ".proof"))
            );
    }
}
