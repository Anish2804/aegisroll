// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Ownable} from "@openzeppelin/contracts/access/Ownable.sol";
import {IERC20Errors} from "@openzeppelin/contracts/interfaces/draft-IERC6093.sol";

import {L1Inbox} from "../../src/bridge/L1Inbox.sol";
import {L1Vault} from "../../src/bridge/L1Vault.sol";
import {IRollupCore} from "../../src/interfaces/IRollupCore.sol";
import {L1Messages} from "../../src/libraries/L1Messages.sol";
import {Withdrawals} from "../../src/libraries/Withdrawals.sol";
import {TestOnlyEthRejecter, TestOnlyFeeToken} from "../mocks/TestOnlyToken.sol";
import {Base} from "../utils/Base.sol";
import {MerkleBuilder} from "../utils/MerkleBuilder.sol";

contract L1VaultTest is Base {
    struct W {
        address recipient;
        uint32 asset;
        uint128 amount;
    }

    function setUp() public override {
        super.setUp();
        vm.deal(alice, 100 ether);
        token.mint(alice, 1000 ether);
        vm.prank(alice);
        token.approve(address(vault), type(uint256).max);
    }

    // ------------------------------------------------------------ constructor

    /// A fresh inbox pointing at the address the next CREATE will get (a reverted CREATE still
    /// consumes a nonce, so each attempt needs its own inbox).
    function _inboxForNext() internal returns (L1Inbox) {
        return new L1Inbox(vm.computeCreateAddress(address(this), vm.getNonce(address(this)) + 1));
    }

    function _expectBadRegistry(uint32[] memory ids, address[] memory toks) internal {
        L1Inbox inb = _inboxForNext();
        vm.expectRevert(L1Vault.BadAssetRegistry.selector);
        new L1Vault(inb, IRollupCore(address(rollup)), owner, guardian, ids, toks);
    }

    function test_constructor_validatesRegistry() public {
        uint32[] memory ids = new uint32[](1);
        address[] memory toks = new address[](1);
        (ids[0], toks[0]) = (0, address(token)); // id 0 is ETH
        _expectBadRegistry(ids, toks);
        (ids[0], toks[0]) = (1, address(0xdead)); // no code
        _expectBadRegistry(ids, toks);
        uint32[] memory dup = new uint32[](2);
        address[] memory dupT = new address[](2);
        (dup[0], dup[1], dupT[0], dupT[1]) = (1, 1, address(token), address(token));
        _expectBadRegistry(dup, dupT);
        _expectBadRegistry(new uint32[](1), new address[](2)); // length mismatch
        // a valid registry deploys
        L1Inbox inb = _inboxForNext();
        (ids[0], toks[0]) = (1, address(token));
        new L1Vault(inb, IRollupCore(address(rollup)), owner, guardian, ids, toks);
    }

    function test_constructor_requiresMatchingInbox() public {
        vm.expectRevert(L1Vault.InboxVaultMismatch.selector);
        new L1Vault(
            inbox, IRollupCore(address(rollup)), owner, guardian, new uint32[](0), new address[](0)
        );
    }

    function test_constructor_rejectsZeroes() public {
        address predicted = vm.computeCreateAddress(address(this), vm.getNonce(address(this)) + 1);
        L1Inbox inb = new L1Inbox(predicted);
        vm.expectRevert(L1Vault.ZeroAddress.selector);
        new L1Vault(
            inb, IRollupCore(address(0)), owner, guardian, new uint32[](0), new address[](0)
        );
        vm.expectRevert(L1Vault.ZeroAddress.selector);
        new L1Vault(
            inb, IRollupCore(address(rollup)), owner, address(0), new uint32[](0), new address[](0)
        );
        vm.expectRevert(abi.encodeWithSelector(Ownable.OwnableInvalidOwner.selector, address(0)));
        new L1Vault(
            inb,
            IRollupCore(address(rollup)),
            address(0),
            guardian,
            new uint32[](0),
            new address[](0)
        );
    }

    function test_registryViews() public view {
        assertEq(vault.tokenOf(1), address(token));
        assertEq(vault.tokenOf(2), address(0));
        assertEq(vault.assetCount(), 1);
        assertEq(vault.assets(0), 1);
        assertEq(vault.owner(), owner);
        assertEq(vault.guardian(), guardian);
    }

    // ------------------------------------------------------------ deposits

    function test_depositETH_enqueuesMessage() public {
        vm.expectEmit(address(vault));
        emit L1Vault.Deposited(0, alice, bob, 0, 1 ether);
        vm.prank(alice);
        assertEq(vault.depositETH{value: 1 ether}(bob), 0);
        bytes memory m = L1Messages.encodeDeposit(0, alice, bob, 0, 1 ether);
        assertEq(
            inbox.hashAt(1),
            keccak256(abi.encodePacked(keccak256("AEGIS/v1/l1-queue"), bytes32(0), keccak256(m)))
        );
        assertEq(address(vault).balance, 1 ether);
        assertEq(vault.totalDeposited(0), 1 ether);
    }

    function test_depositERC20_enqueuesMessage() public {
        vm.prank(alice);
        vault.depositERC20(1, bob, 5 ether);
        assertEq(token.balanceOf(address(vault)), 5 ether);
        assertEq(vault.totalDeposited(1), 5 ether);
        assertEq(inbox.length(), 1);
    }

    function test_deposit_rejections() public {
        vm.startPrank(alice);
        vm.expectRevert(L1Vault.ZeroAmount.selector);
        vault.depositETH(bob);
        vm.expectRevert(L1Vault.ZeroAddress.selector);
        vault.depositETH{value: 1}(address(0));
        vm.expectRevert(abi.encodeWithSelector(L1Vault.UnknownAsset.selector, 2));
        vault.depositERC20(2, bob, 1);
        vm.expectRevert(abi.encodeWithSelector(L1Vault.UnknownAsset.selector, 0));
        vault.depositERC20(0, bob, 1);
        vm.expectRevert(L1Vault.ZeroAmount.selector);
        vault.depositERC20(1, bob, 0);
        vm.expectRevert(
            abi.encodeWithSelector(
                IERC20Errors.ERC20InsufficientBalance.selector, alice, 1000 ether, 1001 ether
            )
        );
        vault.depositERC20(1, bob, 1001 ether);
        vm.stopPrank();
    }

    function test_deposit_amountAboveU128Rejected() public {
        token.mint(alice, uint256(type(uint128).max) + 1);
        vm.prank(alice);
        vm.expectRevert(L1Vault.AmountTooLarge.selector);
        vault.depositERC20(1, bob, uint256(type(uint128).max) + 1);
    }

    function test_feeOnTransfer_creditsAmountReceived() public {
        TestOnlyFeeToken fee = new TestOnlyFeeToken();
        uint32[] memory ids = new uint32[](1);
        address[] memory toks = new address[](1);
        (ids[0], toks[0]) = (1, address(fee));
        _deploy(GENESIS_ROOT, address(fee));
        fee.mint(alice, 100 ether);
        vm.startPrank(alice);
        fee.approve(address(vault), type(uint256).max);
        vm.expectEmit(address(vault));
        emit L1Vault.Deposited(0, alice, bob, 1, 99 ether);
        vault.depositERC20(1, bob, 100 ether);
        vm.stopPrank();
        assertEq(vault.totalDeposited(1), 99 ether);
    }

    function test_pause_onlyGuardian_blocksDepositsOnly() public {
        vm.expectRevert(L1Vault.OnlyGuardian.selector);
        vault.setDepositsPaused(true);
        vm.prank(owner);
        vm.expectRevert(L1Vault.OnlyGuardian.selector);
        vault.setDepositsPaused(true);

        vm.prank(guardian);
        vault.setDepositsPaused(true);
        vm.prank(alice);
        vm.expectRevert(L1Vault.DepositsArePaused.selector);
        vault.depositETH{value: 1}(bob);
        // forced txs and claims are unaffected
        inbox.enqueueForcedTx(hex"00");

        vm.prank(guardian);
        vault.setDepositsPaused(false);
        vm.prank(alice);
        vault.depositETH{value: 1}(bob);
    }

    function test_setGuardian_onlyOwner() public {
        vm.expectRevert(
            abi.encodeWithSelector(Ownable.OwnableUnauthorizedAccount.selector, address(this))
        );
        vault.setGuardian(bob);
        vm.prank(owner);
        vm.expectRevert(L1Vault.ZeroAddress.selector);
        vault.setGuardian(address(0));
        vm.prank(owner);
        vault.setGuardian(bob);
        assertEq(vault.guardian(), bob);
    }

    // ------------------------------------------------------------ withdrawals

    function _tree(uint64 batch, W[] memory ws) internal pure returns (bytes32[] memory leaves) {
        leaves = new bytes32[](ws.length);
        for (uint256 i; i < ws.length; ++i) {
            leaves[i] =
                Withdrawals.leaf(batch, uint64(i), ws[i].recipient, ws[i].asset, ws[i].amount);
        }
    }

    function _fundAndFinalize(W[] memory ws) internal returns (uint64 n, bytes32[] memory leaves) {
        vm.startPrank(alice);
        vault.depositETH{value: 10 ether}(alice);
        vault.depositERC20(1, alice, 100 ether);
        vm.stopPrank();
        n = rollup.lastSubmitted() + 1;
        leaves = _tree(n, ws);
        assertEq(_finalizeNext(MerkleBuilder.root(Withdrawals.NODE_TAG, leaves)), n);
    }

    function _ws() internal view returns (W[] memory ws) {
        ws = new W[](3);
        ws[0] = W(bob, 0, 1 ether);
        ws[1] = W(bob, 1, 7 ether);
        ws[2] = W(alice, 0, 2 ether);
    }

    function _claim(uint64 n, bytes32[] memory leaves, W[] memory ws, uint64 i) internal {
        vault.claimWithdrawal(
            n,
            i,
            ws[i].recipient,
            ws[i].asset,
            ws[i].amount,
            MerkleBuilder.proof(Withdrawals.NODE_TAG, leaves, i)
        );
    }

    function test_claim_paysOnceEach() public {
        W[] memory ws = _ws();
        (uint64 n, bytes32[] memory leaves) = _fundAndFinalize(ws);
        uint256 bobEth = bob.balance;

        vm.expectEmit(address(vault));
        emit L1Vault.WithdrawalClaimed(n, 0, bob, 0, 1 ether);
        _claim(n, leaves, ws, 0); // relayed by this contract; paid to bob
        _claim(n, leaves, ws, 1);
        assertEq(bob.balance, bobEth + 1 ether);
        assertEq(token.balanceOf(bob), 7 ether);
        assertTrue(vault.isClaimed(n, 0) && vault.isClaimed(n, 1) && !vault.isClaimed(n, 2));

        vm.expectRevert(abi.encodeWithSelector(L1Vault.AlreadyClaimed.selector, n, 0));
        _claim(n, leaves, ws, 0);
        assertEq(vault.totalClaimed(0), 1 ether);
        assertEq(vault.totalClaimed(1), 7 ether);
    }

    function test_claim_rejectsUnfinalizedAndGenesis() public {
        W[] memory ws = _ws();
        bytes32[] memory proof;
        vm.expectRevert(abi.encodeWithSelector(L1Vault.BatchNotFinalized.selector, 0));
        vault.claimWithdrawal(0, 0, bob, 0, 1, proof);

        // submitted + proven but delay not elapsed
        bytes32[] memory leaves = _tree(1, ws);
        _submit(1, 1, 0, 0, hex"01");
        _prove(_pv(1, keccak256("post"), MerkleBuilder.root(Withdrawals.NODE_TAG, leaves)));
        vm.expectRevert(abi.encodeWithSelector(L1Vault.BatchNotFinalized.selector, 1));
        _claim(1, leaves, ws, 0);
    }

    function test_claim_rejectsForgedFields() public {
        W[] memory ws = _ws();
        (uint64 n, bytes32[] memory leaves) = _fundAndFinalize(ws);
        bytes32[] memory p = MerkleBuilder.proof(Withdrawals.NODE_TAG, leaves, 0);
        vm.expectRevert(L1Vault.InvalidWithdrawalProof.selector);
        vault.claimWithdrawal(n, 0, alice, 0, 1 ether, p); // other recipient
        vm.expectRevert(L1Vault.InvalidWithdrawalProof.selector);
        vault.claimWithdrawal(n, 0, bob, 0, 2 ether, p); // other amount
        vm.expectRevert(L1Vault.InvalidWithdrawalProof.selector);
        vault.claimWithdrawal(n, 0, bob, 1, 1 ether, p); // other asset
        vm.expectRevert(L1Vault.InvalidWithdrawalProof.selector);
        vault.claimWithdrawal(n, 1, bob, 0, 1 ether, p); // other index
        vm.expectRevert(L1Vault.InvalidWithdrawalProof.selector);
        vault.claimWithdrawal(n, 4, bob, 0, 1 ether, p); // index beyond proof width
    }

    function test_claim_ethRejectingRecipientLeavesItUnclaimed() public {
        TestOnlyEthRejecter rej = new TestOnlyEthRejecter();
        W[] memory ws = new W[](1);
        ws[0] = W(address(rej), 0, 1 ether);
        (uint64 n, bytes32[] memory leaves) = _fundAndFinalize(ws);
        vm.expectRevert(L1Vault.EthTransferFailed.selector);
        _claim(n, leaves, ws, 0);
        assertFalse(vault.isClaimed(n, 0));
    }

    /// Defensive: a withdrawal of an asset the vault doesn't know is refused, never mis-paid.
    function test_claim_unknownAssetRefused() public {
        W[] memory ws = new W[](1);
        ws[0] = W(bob, 2, 1 ether);
        (uint64 n, bytes32[] memory leaves) = _fundAndFinalize(ws);
        vm.expectRevert(abi.encodeWithSelector(L1Vault.UnknownAsset.selector, 2));
        _claim(n, leaves, ws, 0);
        assertFalse(vault.isClaimed(n, 0));
    }

    function test_claim_notPausable() public {
        W[] memory ws = _ws();
        (uint64 n, bytes32[] memory leaves) = _fundAndFinalize(ws);
        vm.prank(guardian);
        vault.setDepositsPaused(true);
        vm.prank(guardian);
        rollup.setFinalizationPaused(true);
        _claim(n, leaves, ws, 2);
        assertTrue(vault.isClaimed(n, 2));
    }

    function test_claim_reentrancyBlocked() public {
        Reenterer r = new Reenterer(vault);
        W[] memory ws = new W[](2);
        ws[0] = W(address(r), 0, 1 ether);
        ws[1] = W(address(r), 0, 1 ether);
        (uint64 n, bytes32[] memory leaves) = _fundAndFinalize(ws);
        r.arm(n, MerkleBuilder.proof(Withdrawals.NODE_TAG, leaves, 1));
        _claim(n, leaves, ws, 0);
        assertTrue(r.reentryBlocked());
        assertFalse(vault.isClaimed(n, 1));
    }

    function testFuzz_claimBitmap_isolatesIndices(uint64 a, uint64 b) public {
        vm.assume(a != b);
        W[] memory ws = new W[](0);
        _fundAndFinalize(ws);
        assertFalse(vault.isClaimed(1, a));
        assertFalse(vault.isClaimed(1, b));
    }
}

/// Tries to claim a second withdrawal from inside the ETH transfer of the first.
contract Reenterer {
    L1Vault internal immutable vault;
    uint64 internal batch;
    bytes32[] internal proof;
    bool public reentryBlocked;

    constructor(L1Vault v) {
        vault = v;
    }

    function arm(uint64 n, bytes32[] memory p) external {
        batch = n;
        proof = p;
    }

    receive() external payable {
        try vault.claimWithdrawal(batch, 1, address(this), 0, 1 ether, proof) {}
        catch {
            reentryBlocked = true;
        }
    }
}
