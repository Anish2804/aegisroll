//! SP1 toolchain smoke test (Phase 0 gate).
//!
//! Reads `n: u32` and `msg: Vec<u8>`, computes `fib(n)` and the AegisRoll domain-separated
//! Keccak-256 of `msg` (exercising the SP1-patched `tiny-keccak` precompile through the real
//! `aegis-crypto` crate), and commits the ABI-encoded results as public values.
#![no_main]
sp1_zkvm::entrypoint!(main);

use aegis_zk_common::{HelloPublicValues, fibonacci, hello_msg_hash};
use alloy_sol_types::SolValue;

pub fn main() {
    let n = sp1_zkvm::io::read::<u32>();
    let msg = sp1_zkvm::io::read::<Vec<u8>>();

    let public = HelloPublicValues {
        n,
        fib: fibonacci(n),
        msgHash: hello_msg_hash(&msg).into(),
    };
    sp1_zkvm::io::commit_slice(&public.abi_encode());
}
