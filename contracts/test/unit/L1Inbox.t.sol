// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";

import {L1Inbox} from "../../src/bridge/L1Inbox.sol";
import {IL1Inbox} from "../../src/interfaces/IL1Inbox.sol";
import {L1Messages} from "../../src/libraries/L1Messages.sol";

contract L1InboxTest is Test {
    bytes32 internal constant QUEUE_TAG = keccak256("AEGIS/v1/l1-queue");
    address internal vault = makeAddr("vault");
    L1Inbox internal inbox;

    function setUp() public {
        inbox = new L1Inbox(vault);
    }

    function _step(bytes32 prev, bytes memory m) internal pure returns (bytes32) {
        return keccak256(abi.encodePacked(QUEUE_TAG, prev, keccak256(m)));
    }

    function test_constructor_rejectsZeroVault() public {
        vm.expectRevert(L1Inbox.ZeroAddress.selector);
        new L1Inbox(address(0));
    }

    function test_emptyQueue() public {
        assertEq(inbox.length(), 0);
        assertEq(inbox.hashAt(0), bytes32(0));
        vm.expectRevert(abi.encodeWithSelector(L1Inbox.IndexOutOfRange.selector, 1, 0));
        inbox.hashAt(1);
        vm.expectRevert(abi.encodeWithSelector(L1Inbox.IndexOutOfRange.selector, 0, 0));
        inbox.enqueuedAt(0);
    }

    function test_enqueueDeposit_onlyVault() public {
        vm.expectRevert(L1Inbox.OnlyVault.selector);
        inbox.enqueueDeposit(address(1), address(2), 0, 1);
    }

    function test_enqueueDeposit_appendsAndEmits() public {
        bytes memory m = L1Messages.encodeDeposit(0, address(1), address(2), 3, 4);
        bytes32 h = _step(0, m);
        vm.roll(77);
        vm.expectEmit(address(inbox));
        emit IL1Inbox.MessageEnqueued(0, h, m);
        vm.prank(vault);
        assertEq(inbox.enqueueDeposit(address(1), address(2), 3, 4), 0);
        assertEq(inbox.length(), 1);
        assertEq(inbox.hashAt(1), h);
        assertEq(inbox.enqueuedAt(0), 77);
        assertEq(m.length, 70);
    }

    function test_enqueueForcedTx_recordsSenderAndBounds() public {
        bytes memory raw = new bytes(1024);
        raw[0] = 0xab;
        vm.prank(bob());
        assertEq(inbox.enqueueForcedTx(raw), 0);
        assertEq(inbox.hashAt(1), _step(0, L1Messages.encodeForcedTx(0, bob(), raw)));

        vm.expectRevert(abi.encodeWithSelector(L1Inbox.ForcedTxTooLong.selector, 1025));
        inbox.enqueueForcedTx(new bytes(1025));

        // empty raw tx is enqueueable (consumed on L2 as ForcedDecode)
        assertEq(inbox.enqueueForcedTx(""), 1);
    }

    function bob() internal pure returns (address) {
        return address(0xb0b);
    }

    function testFuzz_chainMatchesRecomputation(uint8 n, uint256 seed) public {
        bytes32 h;
        for (uint64 i; i < n % 24; ++i) {
            seed = uint256(keccak256(abi.encode(seed)));
            bytes memory m;
            if (seed & 1 == 0) {
                vm.prank(vault);
                inbox.enqueueDeposit(
                    address(uint160(seed)),
                    address(uint160(seed >> 8)),
                    uint32(seed >> 16),
                    uint128(seed >> 64)
                );
                m = L1Messages.encodeDeposit(
                    i,
                    address(uint160(seed)),
                    address(uint160(seed >> 8)),
                    uint32(seed >> 16),
                    uint128(seed >> 64)
                );
            } else {
                bytes memory raw = abi.encodePacked(seed, seed);
                vm.prank(address(uint160(seed >> 3)));
                inbox.enqueueForcedTx(raw);
                m = L1Messages.encodeForcedTx(i, address(uint160(seed >> 3)), raw);
            }
            h = _step(h, m);
            assertEq(inbox.hashAt(i + 1), h);
            assertEq(inbox.length(), i + 1);
        }
    }
}
