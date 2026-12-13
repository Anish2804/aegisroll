//! SP1 hello-world harness (Phase 0 gate): execute, prove and verify the `aegis-hello` guest
//! with the real local CPU prover, and print one JSON measurement record.
//!
//! ```text
//! hello execute [--n N]                 # run the guest in the SP1 executor, count cycles
//! hello prove   [--n N] [--compressed]  # real core (or compressed) STARK proof + verify
//! ```
//!
//! `prove` also runs two negative checks so the gate cannot pass vacuously:
//! the proof must FAIL verification after one public-value byte is flipped, and the committed
//! public values must differ from those of a different input.
//!
//! Never uses the mock prover. Numbers printed here are labelled `dev-laptop` unless
//! `AEGIS_BENCH_ENV` says otherwise; they are not publishable benchmark results
//! (docs/BENCHMARK_PLAN.md).

use std::time::Instant;

use aegis_zk_common::{HelloPublicValues, fibonacci, hello_msg_hash};
use alloy_sol_types::SolValue;
use sp1_sdk::blocking::{ProveRequest, Prover, ProverClient};
use sp1_sdk::{Elf, HashableKey, ProvingKey, SP1PublicValues, SP1Stdin, include_elf};

const HELLO_ELF: Elf = include_elf!("aegis-hello");
const MSG: &[u8] = b"AegisRoll Phase 0: SP1 toolchain smoke test";

struct Args {
    mode: String,
    n: u32,
    compressed: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let mode = it.next().ok_or("usage: hello <execute|prove> [--n N] [--compressed]")?;
    if mode != "execute" && mode != "prove" {
        return Err(format!("unknown mode {mode:?}"));
    }
    let mut args = Args { mode, n: 1000, compressed: false };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--n" => {
                args.n = it
                    .next()
                    .ok_or("--n needs a value")?
                    .parse()
                    .map_err(|e| format!("--n: {e}"))?
            }
            "--compressed" => args.compressed = true,
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(args)
}

fn stdin_for(n: u32) -> SP1Stdin {
    let mut stdin = SP1Stdin::new();
    stdin.write(&n);
    stdin.write(&MSG.to_vec());
    stdin
}

fn expected(n: u32) -> Vec<u8> {
    HelloPublicValues { n, fib: fibonacci(n), msgHash: hello_msg_hash(MSG).into() }.abi_encode()
}

/// Peak resident set size of this process (Linux `VmHWM`), in KiB.
fn peak_rss_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM:"))
                .and_then(|l| l.split_whitespace().nth(1).and_then(|v| v.parse().ok()))
        })
        .unwrap_or(0)
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let env_label = std::env::var("AEGIS_BENCH_ENV").unwrap_or_else(|_| "dev-laptop".into());
    let client = ProverClient::builder().cpu().build();

    // Always execute first: cheap, and checks guest output against the host reference.
    let t = Instant::now();
    let (output, report) =
        client.execute(HELLO_ELF, stdin_for(args.n)).run().expect("guest execution failed");
    let exec_ms = t.elapsed().as_secs_f64() * 1e3;
    assert_eq!(output.as_slice(), expected(args.n).as_slice(), "guest output != host reference");
    let cycles = report.total_instruction_count();

    if args.mode == "execute" {
        println!(
            "{{\"env\":\"{env_label}\",\"mode\":\"execute\",\"n\":{},\"cycles\":{cycles},\
             \"syscalls\":{},\"exec_ms\":{exec_ms:.1},\"output_matches_reference\":true,\
             \"peak_rss_kib\":{}}}",
            args.n,
            report.total_syscall_count(),
            peak_rss_kib()
        );
        return;
    }

    let t = Instant::now();
    let pk = client.setup(HELLO_ELF).expect("setup failed");
    let setup_ms = t.elapsed().as_secs_f64() * 1e3;
    let vk = pk.verifying_key().clone();

    let t = Instant::now();
    let proof = if args.compressed {
        client.prove(&pk, stdin_for(args.n)).compressed().run()
    } else {
        client.prove(&pk, stdin_for(args.n)).core().run()
    }
    .expect("proving failed");
    let prove_ms = t.elapsed().as_secs_f64() * 1e3;
    assert_eq!(proof.public_values.as_slice(), expected(args.n).as_slice());

    let t = Instant::now();
    client.verify(&proof, &vk, None).expect("valid proof failed to verify");
    let verify_ms = t.elapsed().as_secs_f64() * 1e3;

    // Negative check 1: flipping one public-value byte must break verification.
    let mut tampered = proof.clone();
    let mut pv = tampered.public_values.to_vec();
    if let Some(last) = pv.last_mut() {
        *last ^= 0x01;
    }
    tampered.public_values = SP1PublicValues::from(&pv);
    let tamper_rejected = client.verify(&tampered, &vk, None).is_err();
    assert!(tamper_rejected, "SOUNDNESS: tampered public values were accepted");

    // Negative check 2: a different input yields different committed values.
    let other_differs = expected(args.n.wrapping_add(1)) != proof.public_values.to_vec();
    assert!(other_differs);

    let proof_dir = std::env::var("AEGIS_PROOF_DIR").unwrap_or_else(|_| "target/proofs".into());
    std::fs::create_dir_all(&proof_dir).expect("create proof dir");
    let kind = if args.compressed { "compressed" } else { "core" };
    let path = format!("{proof_dir}/hello-{kind}-n{}.bin", args.n);
    proof.save(&path).expect("save proof");
    let proof_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);

    println!(
        "{{\"env\":\"{env_label}\",\"mode\":\"prove\",\"proof\":\"{kind}\",\"n\":{},\
         \"cycles\":{cycles},\"exec_ms\":{exec_ms:.1},\"setup_ms\":{setup_ms:.1},\
         \"prove_ms\":{prove_ms:.1},\"verify_ms\":{verify_ms:.1},\"proof_file_bytes\":{proof_bytes},\
         \"vkey\":\"{}\",\"tampered_public_values_rejected\":{tamper_rejected},\
         \"peak_rss_kib\":{},\"sp1_circuit_version\":\"{}\"}}",
        args.n,
        vk.bytes32(),
        peak_rss_kib(),
        sp1_sdk::SP1_CIRCUIT_VERSION
    );
}
