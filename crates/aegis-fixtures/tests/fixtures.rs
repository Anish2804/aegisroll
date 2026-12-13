//! The committed fixtures must equal what the Rust reference generates today.
//! Regenerate with `AEGIS_WRITE_FIXTURES=1 cargo test -p aegis-fixtures`.
#![allow(clippy::unwrap_used, missing_docs)]

use std::path::PathBuf;

use aegis_fixtures::{DEPLOYER, create_address, flow_json, vectors_json};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/test/fixtures")
}

fn check(name: &str, content: &str) {
    let path = dir().join(name);
    if std::env::var_os("AEGIS_WRITE_FIXTURES").is_some() {
        std::fs::create_dir_all(dir()).unwrap();
        std::fs::write(&path, content).unwrap();
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == content,
        "{name} is stale: run AEGIS_WRITE_FIXTURES=1 cargo test -p aegis-fixtures"
    );
}

#[test]
fn vectors_are_current() {
    check("vectors.json", &vectors_json());
}

#[test]
fn flow_is_current() {
    check("flow.json", &flow_json());
}

/// Matches `cast compute-address 0xf39F…2266 --nonce N` (checked 2026-12-13).
#[test]
fn create_addresses_match_cast() {
    let hex = |a: [u8; 20]| a.iter().map(|b| format!("{b:02x}")).collect::<String>();
    assert_eq!(
        hex(create_address(&DEPLOYER, 0)),
        "5fbdb2315678afecb367f032d93f642f64180aa3"
    );
    assert_eq!(
        hex(create_address(&DEPLOYER, 4)),
        "dc64a140aa3e981100a9beca4e685f962f0cf6c9"
    );
    assert_eq!(
        hex(create_address(&DEPLOYER, 5)),
        "5fc8d32690cc91d4c39d9d3abcbd16989f875707"
    );
}
