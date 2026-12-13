// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Script, console} from "forge-std/Script.sol";
import {stdJson} from "forge-std/StdJson.sol";

import {LocalDeployment} from "./LocalDeployment.sol";

/// @notice Deploys the L1 contracts to a FRESH local Anvil (chain 31337) with the TEST-ONLY
///         verifier, for the end-to-end flow (scripts/e2e-l1-flow.sh). Uses Anvil's unlocked
///         default accounts; no keys are involved:
///         forge script script/DeployLocal.s.sol --rpc-url $L1_RPC_URL --broadcast --unlocked \
///           --sender 0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266
contract DeployLocal is Script {
    using stdJson for string;

    function run() external returns (LocalDeployment.Deployment memory d) {
        string memory flow = vm.readFile("test/fixtures/flow.json");
        address deployer = flow.readAddress(".deployer");
        require(vm.getNonce(deployer) == 0, "DeployLocal: needs a fresh Anvil (deployer nonce 0)");
        vm.startBroadcast(deployer);
        d = LocalDeployment.deploy(
            deployer,
            deployer, // council = deployer on a local chain
            flow.readAddress(".sequencer"),
            uint64(flow.readUint(".rollupId")),
            flow.readBytes32(".genesisStateRoot")
        );
        vm.stopBroadcast();
        require(address(d.rollup) == flow.readAddress(".expected.rollup"), "rollup address");
        require(address(d.vault) == flow.readAddress(".expected.vault"), "vault address");
        require(address(d.token) == flow.readAddress(".expected.erc20"), "token address");
        console.log("timelock", address(d.timelock));
        console.log("verifier (TEST ONLY)", address(d.verifier));
        console.log("token (TEST ONLY)", address(d.token));
        console.log("inbox", address(d.inbox));
        console.log("rollup", address(d.rollup));
        console.log("vault", address(d.vault));
    }
}
