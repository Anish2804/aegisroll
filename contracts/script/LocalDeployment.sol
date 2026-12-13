// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {TimelockController} from "@openzeppelin/contracts/governance/TimelockController.sol";
import {Vm} from "forge-std/Vm.sol";

import {L1Inbox} from "../src/bridge/L1Inbox.sol";
import {L1Vault} from "../src/bridge/L1Vault.sol";
import {RollupCore} from "../src/core/RollupCore.sol";
import {IRollupCore} from "../src/interfaces/IRollupCore.sol";
import {TestOnlyFakeVerifier} from "../test/mocks/TestOnlyFakeVerifier.sol";
import {TestOnlyToken} from "../test/mocks/TestOnlyToken.sol";

/// @title LocalDeployment
/// @notice LOCAL (Anvil 31337) deployment with the TEST-ONLY fake verifier and test token. Used by
///         `script/DeployLocal.s.sol` (inside a broadcast) and by integration tests (inside a
///         prank), so both deploy the same contracts in the same order: deployer nonces
///         0 timelock, 1 verifier, 2 token, 3 inbox, 4 rollup, 5 vault (crates/aegis-fixtures).
///         A Sepolia deployment needs the real SP1 verifier (Phase 4, ADR-0007).
library LocalDeployment {
    Vm private constant VM = Vm(address(uint160(uint256(keccak256("hevm cheat code")))));

    /// @notice Local parameters. Testnet values are fixed in Phase 4/6 with the exit-window spec.
    uint256 internal constant TIMELOCK_MIN_DELAY = 2 days;
    uint64 internal constant FINALIZATION_DELAY = 1 hours;
    bytes32 internal constant LOCAL_VKEY = keccak256("aegisroll/local/fake-vkey");

    struct Deployment {
        TimelockController timelock;
        TestOnlyFakeVerifier verifier;
        TestOnlyToken token;
        L1Inbox inbox;
        RollupCore rollup;
        L1Vault vault;
    }

    error LocalChainOnly(uint256 chainId);

    function deploy(
        address deployer,
        address council,
        address sequencer,
        uint64 rollupId,
        bytes32 genesisStateRoot
    ) internal returns (Deployment memory d) {
        if (block.chainid != 31_337) revert LocalChainOnly(block.chainid);
        address[] memory councilList = new address[](1);
        councilList[0] = council;
        // Council proposes, executes and cancels; no admin, so the timelock administers itself.
        d.timelock =
            new TimelockController(TIMELOCK_MIN_DELAY, councilList, councilList, address(0));
        d.verifier = new TestOnlyFakeVerifier();
        d.token = new TestOnlyToken();
        d.inbox = new L1Inbox(VM.computeCreateAddress(deployer, VM.getNonce(deployer) + 2));
        address[] memory seqs = new address[](1);
        seqs[0] = sequencer;
        d.rollup = new RollupCore(
            rollupId,
            d.inbox,
            d.verifier,
            LOCAL_VKEY,
            genesisStateRoot,
            FINALIZATION_DELAY,
            address(d.timelock),
            council,
            seqs
        );
        uint32[] memory ids = new uint32[](1);
        address[] memory tokens = new address[](1);
        (ids[0], tokens[0]) = (1, address(d.token));
        d.vault = new L1Vault(
            d.inbox, IRollupCore(address(d.rollup)), address(d.timelock), council, ids, tokens
        );
    }
}
