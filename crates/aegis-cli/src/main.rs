//! `aegis`: the AegisRoll operator and user CLI.
//!
//! Subcommands arrive with the phases that implement them (`verify-from-l1` in Phase 3,
//! operator commands in Phase 6+). Phase 0 ships only `--version` so the binary can be
//! packaged and smoke-tested in CI.
#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--version" | "-V") => {
            println!("aegis {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "aegis {}: no subcommands are implemented yet (see docs/PLAN.md).\nusage: aegis --version",
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::from(2)
        }
    }
}
