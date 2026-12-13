// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";

import {PublicValues} from "../../src/libraries/PublicValues.sol";
import {Withdrawals} from "../../src/libraries/Withdrawals.sol";
import {MerkleBuilder} from "../utils/MerkleBuilder.sol";

contract LibrariesTest is Test {
    function verify(bytes32 root, bytes32 leaf, uint64 index, bytes32[] calldata proof)
        external
        pure
        returns (bool)
    {
        return Withdrawals.verify(root, leaf, index, proof);
    }

    function decode(bytes calldata data) external pure returns (PublicValues.Values memory) {
        return PublicValues.decode(data);
    }

    function _leaves(uint256 n) internal pure returns (bytes32[] memory l) {
        l = new bytes32[](n);
        for (uint256 i; i < n; ++i) {
            l[i] = Withdrawals.leaf(9, uint64(i), address(uint160(i + 1)), 1, uint128(i + 1));
        }
    }

    function testFuzz_merkle_everyLeafVerifies_andTamperingFails(uint8 nRaw, uint8 iRaw)
        public
        view
    {
        uint256 n = bound(nRaw, 1, 40);
        uint256 i = bound(iRaw, 0, n - 1);
        bytes32[] memory l = _leaves(n);
        bytes32 root = MerkleBuilder.root(Withdrawals.NODE_TAG, l);
        bytes32[] memory p = MerkleBuilder.proof(Withdrawals.NODE_TAG, l, i);
        assertTrue(this.verify(root, l[i], uint64(i), p));
        // index outside the proof width (same low bits) is rejected
        assertFalse(this.verify(root, l[i], uint64(i + (1 << p.length)), p));
        // wrong leaf
        assertFalse(this.verify(root, keccak256("x"), uint64(i), p));
        if (p.length > 0) {
            // neighbour index, flipped sibling, truncated proof
            assertFalse(this.verify(root, l[i], uint64(i ^ 1), p));
            p[0] = ~p[0];
            assertFalse(this.verify(root, l[i], uint64(i), p));
        }
    }

    function test_merkle_shorterPathToANodeVerifies_soTagSeparationIsLoadBearing() public view {
        bytes32[] memory l = _leaves(4);
        bytes32 root = MerkleBuilder.root(Withdrawals.NODE_TAG, l);
        bytes32[] memory p = MerkleBuilder.proof(Withdrawals.NODE_TAG, l, 0);
        // the parent of leaves 0,1 with a 1-element proof: right hash, but index 0 at depth 1
        bytes32 parent = keccak256(abi.encodePacked(Withdrawals.NODE_TAG, l[0], l[1]));
        bytes32[] memory short = new bytes32[](1);
        short[0] = p[1];
        // structurally valid path, but a withdrawal leaf is never equal to an internal node, so a
        // claimant would need a preimage of `parent` under the leaf tag
        assertTrue(this.verify(root, parent, 0, short));
        assertTrue(parent != l[0] && parent != l[1]);
    }

    function test_merkle_rejectsOverlongProof() public view {
        assertFalse(this.verify(0, 0, 0, new bytes32[](64)));
    }

    function test_publicValues_lengthMustBeExact() public {
        PublicValues.Values memory v;
        v.version = 1;
        bytes memory enc = abi.encode(v);
        assertEq(enc.length, 512);
        this.decode(enc);
        vm.expectRevert(PublicValues.NonCanonicalPublicValues.selector);
        this.decode(bytes.concat(enc, bytes1(0)));
        vm.expectRevert(PublicValues.NonCanonicalPublicValues.selector);
        this.decode(new bytes(511));
    }

    function test_publicValues_dirtyHighBitsRejected() public {
        bytes memory enc = abi.encode(
            PublicValues.Values({
                version: 1,
                l1ChainId: 1,
                rollupId: 1,
                batchNumber: 1,
                prevBatchHash: 0,
                preStateRoot: 0,
                postStateRoot: 0,
                batchDataCommitment: 0,
                txRoot: 0,
                l2BlockStart: 0,
                l2BlockEnd: 0,
                l1QueueIndexStart: 0,
                l1QueueIndexEnd: 0,
                l1QueueHashStart: 0,
                l1QueueHashEnd: 0,
                withdrawalsRoot: 0
            })
        );
        enc[0] = 0x01; // high byte of the uint32 `version` word
        vm.expectRevert();
        this.decode(enc);
    }
}
