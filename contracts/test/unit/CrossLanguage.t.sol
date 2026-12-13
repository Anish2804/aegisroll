// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {stdJson} from "forge-std/StdJson.sol";

import {L1Inbox} from "../../src/bridge/L1Inbox.sol";
import {BatchHeaders} from "../../src/libraries/BatchHeaders.sol";
import {L1Messages} from "../../src/libraries/L1Messages.sol";
import {Withdrawals} from "../../src/libraries/Withdrawals.sol";
import {MerkleBuilder} from "../utils/MerkleBuilder.sol";

/// @notice Every value here was produced by the Rust reference (crates/aegis-fixtures); the
///         Solidity code must reproduce it bit for bit.
contract CrossLanguageTest is Test {
    using stdJson for string;

    string internal vectors;

    function setUp() public {
        vectors = vm.readFile("test/fixtures/vectors.json");
    }

    function _q(uint256 i, string memory key) internal pure returns (string memory) {
        return string.concat(".queue[", vm.toString(i), "].", key);
    }

    function test_l1MessageEncodingAndHash() public view {
        uint256 n = vectors.readUint(".queueCount");
        assertGt(n, 0);
        for (uint256 i; i < n; ++i) {
            bytes memory enc;
            uint64 index = uint64(vectors.readUint(_q(i, "index")));
            address sender = vectors.readAddress(_q(i, "sender"));
            if (vectors.readUint(_q(i, "kind")) == 16) {
                enc = L1Messages.encodeDeposit(
                    index,
                    sender,
                    vectors.readAddress(_q(i, "recipient")),
                    uint32(vectors.readUint(_q(i, "asset"))),
                    uint128(vectors.readUint(_q(i, "amount")))
                );
            } else {
                enc = L1Messages.encodeForcedTx(index, sender, vectors.readBytes(_q(i, "raw")));
            }
            assertEq(enc, vectors.readBytes(_q(i, "encoded")), "encoding");
            assertEq(keccak256(enc), vectors.readBytes32(_q(i, "hash")), "hash");
        }
    }

    /// The real L1Inbox, driven with the same messages, reproduces the Rust hash chain.
    function test_inboxHashChainMatchesRust() public {
        address vault = makeAddr("vault");
        L1Inbox inbox = new L1Inbox(vault);
        uint256 n = vectors.readUint(".queueCount");
        for (uint256 i; i < n; ++i) {
            address sender = vectors.readAddress(_q(i, "sender"));
            if (vectors.readUint(_q(i, "kind")) == 16) {
                vm.prank(vault);
                inbox.enqueueDeposit(
                    sender,
                    vectors.readAddress(_q(i, "recipient")),
                    uint32(vectors.readUint(_q(i, "asset"))),
                    uint128(vectors.readUint(_q(i, "amount")))
                );
            } else {
                vm.prank(sender);
                inbox.enqueueForcedTx(vectors.readBytes(_q(i, "raw")));
            }
            assertEq(inbox.hashAt(uint64(i + 1)), vectors.readBytes32(_q(i, "hashAfter")));
        }
    }

    function test_withdrawalTreesMatchRust() public view {
        for (uint256 t; t < 5; ++t) {
            string memory p = string.concat(".trees[", vm.toString(t), "]");
            uint256 count = vectors.readUint(string.concat(p, ".count"));
            uint64 batch = uint64(vectors.readUint(string.concat(p, ".batch")));
            bytes32 root = vectors.readBytes32(string.concat(p, ".root"));
            bytes32[] memory leaves = new bytes32[](count);
            for (uint256 i; i < count; ++i) {
                string memory it = string.concat(p, ".items[", vm.toString(i), "]");
                leaves[i] = Withdrawals.leaf(
                    batch,
                    uint64(vectors.readUint(string.concat(it, ".index"))),
                    vectors.readAddress(string.concat(it, ".recipient")),
                    uint32(vectors.readUint(string.concat(it, ".asset"))),
                    uint128(vectors.readUint(string.concat(it, ".amount")))
                );
                assertEq(leaves[i], vectors.readBytes32(string.concat(it, ".leaf")), "leaf");
            }
            for (uint256 i; i < count; ++i) {
                string memory it = string.concat(p, ".items[", vm.toString(i), "]");
                bytes32[] memory proof = vectors.readBytes32Array(string.concat(it, ".proof"));
                assertEq(
                    keccak256(abi.encode(proof)),
                    keccak256(abi.encode(MerkleBuilder.proof(Withdrawals.NODE_TAG, leaves, i))),
                    "proof"
                );
                assertTrue(this.verify(root, leaves[i], uint64(i), proof), "verify");
            }
            assertEq(MerkleBuilder.root(Withdrawals.NODE_TAG, leaves), root, "root");
        }
    }

    function test_batchHashesMatchRust() public view {
        for (uint256 i; i < 3; ++i) {
            string memory p = string.concat(".headers[", vm.toString(i), "]");
            bytes32 h = BatchHeaders.hash(
                uint64(vectors.readUint(string.concat(p, ".batchNumber"))),
                vectors.readBytes32(string.concat(p, ".prevBatchHash")),
                uint64(vectors.readUint(string.concat(p, ".l2BlockStart"))),
                uint64(vectors.readUint(string.concat(p, ".l2BlockEnd"))),
                uint64(vectors.readUint(string.concat(p, ".l1QueueIndexEnd"))),
                vectors.readBytes32(string.concat(p, ".txRoot")),
                vectors.readBytes32(string.concat(p, ".dataCommitment"))
            );
            assertEq(h, vectors.readBytes32(string.concat(p, ".hash")));
        }
    }

    /// External so `bytes32[] calldata` can be passed to the library.
    function verify(bytes32 root, bytes32 leaf, uint64 index, bytes32[] calldata proof)
        external
        pure
        returns (bool)
    {
        return Withdrawals.verify(root, leaf, index, proof);
    }
}
