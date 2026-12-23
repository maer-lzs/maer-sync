// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The tree of the service stays as it was. The fetch program (`abruf/`) is
//! a package of its own, and the crates it needs to fetch (`ureq` and those
//! that follow it) live only there. This
//! witness asks cargo for the tree of the delivered package itself, for the
//! target the delivery is built for, not only the manifest.

use std::collections::BTreeSet;
use std::process::Command;

/// The crates of the service, as `cargo tree -e normal` counts them for the
/// target of the delivery.
const SERVICE_CRATES: usize = 78;
/// Left out on purpose: `serde` was never called directly, and the other three
/// come only with the defaults of rusqlite.
const DROPPED: [&str; 4] = ["serde", "hashlink", "hashbrown", "foldhash"];
const FETCH_CRATES: [&str; 6] = ["ureq", "roxmltree", "csv", "rustls", "ring", "webpki-roots"];

/// What cargo says of every package of the service, for the target it is
/// delivered for and without what only the tests ask for.
fn tree(format: &str) -> BTreeSet<String> {
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut cmd = Command::new(cargo);
    cmd.args(["tree", "-e", "normal", "--prefix", "none", "--format", format, "--offline", "-p", "maer-sync", "--manifest-path", manifest]);
    if let Ok(target) = std::env::var("CARGO_BUILD_TARGET") {
        cmd.args(["--target", &target]);
    }
    let out = cmd.output().expect("cargo tree runs");
    assert!(out.status.success(), "cargo tree failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).lines()
        .map(|l| l.split(" (").next().unwrap().trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

#[test]
fn the_service_is_delivered_without_the_clock_of_the_tests() {
    let tokio: Vec<String> = tree("{lib}:{f}").into_iter().filter(|l| l.starts_with("tokio:")).collect();
    let [features] = tokio.as_slice() else { panic!("tokio once, found {tokio:?}") };
    assert!(features.contains("time"), "the features are read: {features}");
    assert!(!features.contains("test-util"), "{features}");
}

#[test]
fn the_service_names_no_fetch_crate() {
    let names = tree("{p}");
    for c in FETCH_CRATES {
        assert!(!names.iter().any(|n| n.split(' ').next() == Some(c)), "{c} is in the tree of the service");
    }
    for c in DROPPED {
        assert!(!names.iter().any(|n| n.split(' ').next() == Some(c)), "{c} is back in the tree of the service");
    }
    assert_eq!(names.len(), SERVICE_CRATES, "the tree of the service changed: {names:?}");
}
