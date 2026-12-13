//! SP1 hello-world harness (Phase 0 gate). Prints one JSON measurement record per run.
//!
//! ```text
//! hello execute [--n N]                      # SP1 executor only (light prover): cycles, output check
//! hello prove   [--n N] [--compressed] [--out FILE]
//!                                            # REAL CPU proof (core or compressed) + verify + tamper check
//! hello verify  --proof FILE [--n N]         # verify a saved proof with the light prover (no proving)
//! ```
//!
//! Why three modes: constructing SP1 6.10's CPU prover alone peaks at about 3.7 GiB RSS
//! (measured), more than the shared dev laptop has free. So proofs are generated where memory
//! allows (the `zk-prove` workflow or the benchmark machine), and verified anywhere with the
//! light prover, which executes and verifies but never generates proofs (ADR-0006).
//!
//! `prove` and `verify` both run negative checks so the gate cannot pass vacuously: the proof must
//! FAIL verification after one public-value byte is flipped, and the committed values must equal
//! the host's independent reference computation. The mock prover is never used.
//!
//! Numbers are labelled with `AEGIS_BENCH_ENV` (default `dev-laptop`); laptop and CI numbers are
//! not publishable benchmark results (docs/BENCHMARKS.md).

use std::time::Instant;

use aegis_zk_common::{HelloPublicValues, fibonacci, hello_msg_hash};
use alloy_sol_types::SolValue;
use sp1_sdk::blocking::{LightProver, ProveRequest, Prover, ProverClient};
use sp1_sdk::{
    Elf, HashableKey, ProvingKey, SP1ProofWithPublicValues, SP1PublicValues, SP1Stdin,
    SP1VerifyingKey, include_elf,
};

const HELLO_ELF: Elf = include_elf!("aegis-hello");
const MSG: &[u8] = b"AegisRoll Phase 0: SP1 toolchain smoke test";
const USAGE: &str =
    "usage: hello <execute|prove|verify> [--n N] [--compressed] [--out FILE] [--proof FILE]";

struct Args {
    mode: String,
    n: u32,
    compressed: bool,
    out: Option<String>,
    proof: Option<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let mode = it.next().ok_or(USAGE)?;
    if !matches!(mode.as_str(), "execute" | "prove" | "verify") {
        return Err(format!("unknown mode {mode:?}\n{USAGE}"));
    }
    let mut args = Args {
        mode,
        n: 1000,
        compressed: false,
        out: None,
        proof: None,
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--n" => {
                args.n = it
                    .next()
                    .ok_or("--n needs a value")?
                    .parse()
                    .map_err(|e| format!("--n: {e}"))?;
            }
            "--compressed" => args.compressed = true,
            "--out" => args.out = Some(it.next().ok_or("--out needs a path")?),
            "--proof" => args.proof = Some(it.next().ok_or("--proof needs a path")?),
            other => return Err(format!("unknown argument {other:?}\n{USAGE}")),
        }
    }
    if args.mode == "verify" && args.proof.is_none() {
        return Err("verify needs --proof FILE".into());
    }
    Ok(args)
}

fn stdin_for(n: u32) -> SP1Stdin {
    let mut stdin = SP1Stdin::new();
    stdin.write(&n);
    stdin.write(&MSG.to_vec());
    stdin
}

/// Independent host-side reference for the guest's public values.
fn expected(n: u32) -> Vec<u8> {
    HelloPublicValues {
        n,
        fib: fibonacci(n),
        msgHash: hello_msg_hash(MSG).into(),
    }
    .abi_encode()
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

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

/// Verifies `proof` and checks it is sound against simple tampering. Returns verify time (ms).
fn verify_with_checks<P: Prover>(
    prover: &P,
    proof: &SP1ProofWithPublicValues,
    vk: &SP1VerifyingKey,
    n: u32,
) -> f64 {
    assert_eq!(
        proof.public_values.as_slice(),
        expected(n).as_slice(),
        "proof public values != host reference for n={n}"
    );
    let t = Instant::now();
    prover
        .verify(proof, vk, None)
        .expect("valid proof failed to verify");
    let verify_ms = ms(t);

    // Negative check: flipping one public-value byte must break verification.
    let mut tampered = proof.clone();
    let mut pv = tampered.public_values.to_vec();
    if let Some(last) = pv.last_mut() {
        *last ^= 0x01;
    }
    tampered.public_values = SP1PublicValues::from(&pv);
    assert!(
        prover.verify(&tampered, vk, None).is_err(),
        "SOUNDNESS: tampered public values were accepted"
    );
    verify_ms
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let env = std::env::var("AEGIS_BENCH_ENV").unwrap_or_else(|_| "dev-laptop".into());
    sp1_sdk::utils::setup_logger();

    match args.mode.as_str() {
        "execute" => {
            let light = LightProver::new();
            let t = Instant::now();
            let (output, report) = light
                .execute(HELLO_ELF, stdin_for(args.n))
                .run()
                .expect("guest execution failed");
            let exec_ms = ms(t);
            assert_eq!(
                output.as_slice(),
                expected(args.n).as_slice(),
                "guest output != reference"
            );
            println!(
                "{{\"env\":\"{env}\",\"mode\":\"execute\",\"prover\":\"light\",\"n\":{},\
                 \"cycles\":{},\"syscalls\":{},\"exec_ms\":{exec_ms:.1},\
                 \"output_matches_reference\":true,\"peak_rss_kib\":{}}}",
                args.n,
                report.total_instruction_count(),
                report.total_syscall_count(),
                peak_rss_kib()
            );
        }
        "verify" => {
            let path = args.proof.as_deref().unwrap_or_default();
            let light = LightProver::new();
            let pk = light.setup(HELLO_ELF).expect("vk setup failed");
            let vk = pk.verifying_key().clone();
            let proof = SP1ProofWithPublicValues::load(path).expect("load proof");
            let verify_ms = verify_with_checks(&light, &proof, &vk, args.n);
            println!(
                "{{\"env\":\"{env}\",\"mode\":\"verify\",\"prover\":\"light\",\"proof_file\":\"{path}\",\
                 \"n\":{},\"verified\":true,\"tampered_public_values_rejected\":true,\
                 \"verify_ms\":{verify_ms:.1},\"vkey\":\"{}\",\"peak_rss_kib\":{}}}",
                args.n,
                vk.bytes32(),
                peak_rss_kib()
            );
        }
        _ => {
            let t = Instant::now();
            let cpu = ProverClient::builder().cpu().build();
            let init_ms = ms(t);
            let rss_after_init_kib = peak_rss_kib();

            let (_, report) = cpu
                .execute(HELLO_ELF, stdin_for(args.n))
                .run()
                .expect("guest execution failed");

            let t = Instant::now();
            let pk = cpu.setup(HELLO_ELF).expect("setup failed");
            let setup_ms = ms(t);
            let vk = pk.verifying_key().clone();

            let kind = if args.compressed {
                "compressed"
            } else {
                "core"
            };
            let t = Instant::now();
            let proof = if args.compressed {
                cpu.prove(&pk, stdin_for(args.n)).compressed().run()
            } else {
                cpu.prove(&pk, stdin_for(args.n)).core().run()
            }
            .expect("proving failed");
            let prove_ms = ms(t);
            let verify_ms = verify_with_checks(&cpu, &proof, &vk, args.n);

            let path = args
                .out
                .unwrap_or_else(|| format!("target/proofs/hello-{kind}-n{}.bin", args.n));
            if let Some(dir) = std::path::Path::new(&path).parent() {
                std::fs::create_dir_all(dir).expect("create proof dir");
            }
            proof.save(&path).expect("save proof");
            let proof_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);

            println!(
                "{{\"env\":\"{env}\",\"mode\":\"prove\",\"prover\":\"cpu\",\"proof\":\"{kind}\",\
                 \"n\":{},\"cycles\":{},\"prover_init_ms\":{init_ms:.1},\
                 \"rss_after_prover_init_kib\":{rss_after_init_kib},\"setup_ms\":{setup_ms:.1},\
                 \"prove_ms\":{prove_ms:.1},\"verify_ms\":{verify_ms:.1},\
                 \"proof_file\":\"{path}\",\"proof_file_bytes\":{proof_bytes},\"vkey\":\"{}\",\
                 \"tampered_public_values_rejected\":true,\"peak_rss_kib\":{},\
                 \"sp1_circuit_version\":\"{}\"}}",
                args.n,
                report.total_instruction_count(),
                vk.bytes32(),
                peak_rss_kib(),
                sp1_sdk::SP1_CIRCUIT_VERSION
            );
        }
    }
}
