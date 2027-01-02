// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The contract, measured from this side.
//!
//! A side that holds only its own file against its own constant stays green
//! while the two sides drift apart. The witness holds the file against the
//! constant here. What it cannot see is the app in its own repository: there
//! the file has to be brought up to date by hand.

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

/// The SHA-256 digest of CONTRACT.md, the bytes both repositories hold.
pub const DIGEST: &str = "aaf96fa9d65ad8e4bce376fa3a9b0db81d317c6b412629ade5490c150a21ced9";

/// The version this build speaks.
pub const VERSION: &str = "6";

/// The additions to this version the service carries. An addition adds
/// paths a device of the version never calls and never raises `VERSION`
/// (CONTRACT.md, "An addition does not bump the version").
pub const ADDITIONS: &[&str] = &["katalog-1", "session-pq-1", "sign-out-1"];

pub fn digest_of(bytes: &[u8]) -> String {
    crate::authorization::hex(&Sha256::digest(bytes))
}

/// The machine-readable block of the contract, names to values.
///
/// Nothing when the block is missing: that has to stand out and must not pass
/// as an empty map.
pub fn declared(text: &str) -> Option<BTreeMap<String, Vec<String>>> {
    let start = text.find("<!-- maer-sync-contract\n")? + "<!-- maer-sync-contract\n".len();
    let rest = &text[start..];
    let end = rest.find("-->")?;
    let mut aus = BTreeMap::new();
    for zeile in rest[..end].trim().lines() {
        let Some((name, werte)) = zeile.split_once(':') else { continue };
        aus.insert(name.trim().to_string(),
                   werte.split_whitespace().map(|s| s.to_string()).collect());
    }
    if aus.is_empty() { None } else { Some(aus) }
}
