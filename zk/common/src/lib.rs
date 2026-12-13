//! Types shared by the SP1 guest and host.
//!
//! Phase 0 contains only the toolchain smoke test ("hello") program's public values. The real
//! batch public values (`docs/specs/public-values.md`) arrive in Phase 4.
#![no_std]
#![forbid(unsafe_code)]

use aegis_crypto::{B256, DomainTag, domain_hash};

alloy_sol_types::sol! {
    /// Public values committed by the hello program, ABI-encoded so Solidity can decode them.
    struct HelloPublicValues {
        uint32 n;
        uint32 fib;
        bytes32 msgHash;
    }
}

/// Domain tag for the hello program's message hash.
pub const HELLO_TAG: DomainTag = DomainTag::new("AEGIS/v1/zk-hello");

/// Reference Fibonacci (wrapping `u32`), computed identically by guest and host.
pub fn fibonacci(n: u32) -> u32 {
    let (mut a, mut b) = (0u32, 1u32);
    for _ in 0..n {
        let c = a.wrapping_add(b);
        a = b;
        b = c;
    }
    a
}

/// Reference message hash, computed identically by guest and host.
pub fn hello_msg_hash(msg: &[u8]) -> B256 {
    domain_hash(HELLO_TAG, msg)
}
