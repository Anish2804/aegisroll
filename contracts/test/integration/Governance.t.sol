// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Ownable} from "@openzeppelin/contracts/access/Ownable.sol";
import {IAccessControl} from "@openzeppelin/contracts/access/IAccessControl.sol";
import {TimelockController} from "@openzeppelin/contracts/governance/TimelockController.sol";
import {Test} from "forge-std/Test.sol";

import {RollupCore} from "../../src/core/RollupCore.sol";
import {LocalDeployment} from "../../script/LocalDeployment.sol";

/// @notice Every owner power sits behind the timelock; the council's only instant power is to
///         pause (deposits, finalization).
contract GovernanceTest is Test {
    address internal deployer = makeAddr("deployer");
    address internal council = makeAddr("council");
    address internal attacker = makeAddr("attacker");
    LocalDeployment.Deployment internal d;

    function setUp() public {
        vm.startPrank(deployer);
        d = LocalDeployment.deploy(
            deployer, council, makeAddr("sequencer"), 1, keccak256("genesis")
        );
        vm.stopPrank();
    }

    function test_ownersAreTheTimelock() public view {
        assertEq(d.rollup.owner(), address(d.timelock));
        assertEq(d.vault.owner(), address(d.timelock));
        assertEq(d.rollup.guardian(), council);
        assertEq(d.timelock.getMinDelay(), LocalDeployment.TIMELOCK_MIN_DELAY);
        // nobody but the timelock itself administers the timelock
        assertFalse(d.timelock.hasRole(d.timelock.DEFAULT_ADMIN_ROLE(), deployer));
        assertTrue(d.timelock.hasRole(d.timelock.DEFAULT_ADMIN_ROLE(), address(d.timelock)));
    }

    /// Timelock delay > finalization delay: a malicious verifier/vkey swap is visible on-chain
    /// for longer than it takes an in-flight withdrawal to finalize. (Full exit-window spec,
    /// including forced inclusion and the escape hatch, lands in Phase 6.)
    function test_timelockDelayExceedsFinalizationDelay() public view {
        assertGt(d.timelock.getMinDelay(), uint256(d.rollup.finalizationDelay()));
    }

    function test_councilCannotActDirectly() public {
        vm.prank(council);
        vm.expectRevert(
            abi.encodeWithSelector(Ownable.OwnableUnauthorizedAccount.selector, council)
        );
        d.rollup.setProgramVKey(keccak256("evil"));
    }

    function test_parameterChange_requiresDelay() public {
        bytes memory call = abi.encodeCall(RollupCore.setProgramVKey, (keccak256("vkey-v2")));
        bytes32 salt = keccak256("rotate-1");

        bytes32 proposer = d.timelock.PROPOSER_ROLE();
        vm.prank(attacker);
        vm.expectRevert(
            abi.encodeWithSelector(
                IAccessControl.AccessControlUnauthorizedAccount.selector, attacker, proposer
            )
        );
        d.timelock.schedule(address(d.rollup), 0, call, 0, salt, LocalDeployment.TIMELOCK_MIN_DELAY);

        vm.prank(council);
        d.timelock.schedule(address(d.rollup), 0, call, 0, salt, LocalDeployment.TIMELOCK_MIN_DELAY);

        uint256 t0 = vm.getBlockTimestamp();
        vm.warp(t0 + LocalDeployment.TIMELOCK_MIN_DELAY - 1);
        bytes32 id = d.timelock.hashOperation(address(d.rollup), 0, call, 0, salt);
        vm.prank(council);
        vm.expectRevert(
            abi.encodeWithSelector(
                TimelockController.TimelockUnexpectedOperationState.selector,
                id,
                bytes32(1 << uint8(TimelockController.OperationState.Ready))
            )
        );
        d.timelock.execute(address(d.rollup), 0, call, 0, salt);

        vm.warp(t0 + LocalDeployment.TIMELOCK_MIN_DELAY);
        vm.prank(council);
        d.timelock.execute(address(d.rollup), 0, call, 0, salt);
        assertEq(d.rollup.programVKey(), keccak256("vkey-v2"));
    }

    function test_councilPausesInstantly() public {
        vm.startPrank(council);
        d.vault.setDepositsPaused(true);
        d.rollup.setFinalizationPaused(true);
        vm.stopPrank();
        assertTrue(d.vault.depositsPaused() && d.rollup.finalizationPaused());
    }

    function test_localDeployment_refusesOtherChains() public {
        vm.chainId(11_155_111);
        vm.expectRevert(abi.encodeWithSelector(LocalDeployment.LocalChainOnly.selector, 11_155_111));
        this.deployExternal();
    }

    function deployExternal() external {
        LocalDeployment.deploy(address(this), council, council, 1, keccak256("g"));
    }
}
