// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {AegisHash} from "../../src/core/AegisHash.sol";

contract AegisHashTest is Test {
    /// Cross-language vector: must equal `aegis_crypto::domain_hash(AEGIS/v1/test-a, "payload")`
    /// (asserted on the Rust side in crates/aegis-crypto/src/hash.rs).
    bytes32 internal constant VECTOR =
        0x665c7b1d7647a13eb3b19290be2c7b81409c1de7fe99272176e95d5612ad17de;

    function test_crossLanguageVector() public pure {
        assertEq(AegisHash.domainHash("AEGIS/v1/test-a", bytes("payload")), VECTOR);
    }

    function test_precomputedTagHashMatches() public pure {
        assertEq(
            AegisHash.domainHashWithTagHash(keccak256("AEGIS/v1/test-a"), bytes("payload")), VECTOR
        );
    }

    function testFuzz_distinctTagsSeparateDomains(bytes memory data) public pure {
        assertTrue(
            AegisHash.domainHash("AEGIS/v1/test-a", data)
                != AegisHash.domainHash("AEGIS/v1/test-b", data)
        );
        assertTrue(AegisHash.domainHash("AEGIS/v1/test-a", data) != keccak256(data));
    }
}
