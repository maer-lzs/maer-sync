// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The verdict on a rehearsed return: did the backup really come back?
//!
//! The backup command opens its own copy in a store of its own in the same run
//! and asks here whether it fits.
//!
//! **Three outcomes, and the third is the point.** A rehearsal that could not
//! run is NOT one that passed: with two outcomes it would have to be reported
//! as one of them.
//!
//! What is compared are SIZES by name and not contents: the service does not
//! read what it holds, and a document that comes back under its name and at its
//! length is as much as a store of bytes can honestly say.

use std::collections::BTreeMap;

pub const FITS: &str = "fits";
pub const DIFFERS: &str = "differs";
pub const NOT_MEASURED: &str = "not_measured";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreVerdict {
    pub outcome: String,
    pub reason: String,
}

impl RestoreVerdict {
    /// Only `FITS` passes. `NOT_MEASURED` does NOT.
    pub fn passed(&self) -> bool { self.outcome == FITS }
    /// The rehearsal was through, and the copy did not get its place for sure:
    /// what was found stays in the answer, and nothing passes.
    pub fn but(self, why: &str) -> Self { Self::neu(NOT_MEASURED, format!("{}; {why}", self.reason)) }
    fn neu(outcome: &str, reason: String) -> Self {
        Self { outcome: outcome.to_string(), reason }
    }
}

/// The verdict on a rehearsal. Both maps lead from the name of a document to
/// its length: what the backup claimed to hold, and what came back.
pub fn restore_verdict(
    backed_up: Option<&BTreeMap<String, i64>>,
    read_back: Option<&BTreeMap<String, i64>>,
    error: Option<&str>,
) -> RestoreVerdict {
    if let Some(e) = error.filter(|e| !e.is_empty()) {
        return RestoreVerdict::neu(NOT_MEASURED,
            format!("not measured, the rehearsal stopped: {e}"));
    }
    let (Some(aus), Some(zurueck)) = (backed_up, read_back) else {
        return RestoreVerdict::neu(NOT_MEASURED,
            "not measured, the rehearsal handed back nothing to compare".into());
    };
    // Comparing nothing with nothing would always fit, so an empty backup gets
    // an answer of its own.
    if aus.is_empty() {
        return RestoreVerdict::neu(NOT_MEASURED, "not measured, the backup held no documents".into());
    }

    let fehlend: Vec<&String> = aus.keys().filter(|k| !zurueck.contains_key(*k)).collect();
    if !fehlend.is_empty() {
        let erste: Vec<&str> = fehlend.iter().take(5).map(|s| s.as_str()).collect();
        return RestoreVerdict::neu(DIFFERS, format!(
            "{} of {} documents did not come back: {}",
            fehlend.len(), aus.len(), erste.join(", ")));
    }
    let zuviel: Vec<&String> = zurueck.keys().filter(|k| !aus.contains_key(*k)).collect();
    if !zuviel.is_empty() {
        let erste: Vec<&str> = zuviel.iter().take(5).map(|s| s.as_str()).collect();
        return RestoreVerdict::neu(DIFFERS, format!(
            "{} documents came back that were not backed up: {}",
            zuviel.len(), erste.join(", ")));
    }
    let falsch: Vec<&String> = aus.iter()
        .filter(|(k, v)| zurueck.get(*k) != Some(v))
        .map(|(k, _)| k)
        .collect();
    if !falsch.is_empty() {
        let erste = falsch[0];
        return RestoreVerdict::neu(DIFFERS, format!(
            "{} of {} documents came back at a different size, first {}: {} bytes out, {} bytes back",
            falsch.len(), aus.len(), erste, aus[erste], zurueck[erste]));
    }
    let gesamt: i64 = aus.values().sum();
    RestoreVerdict::neu(FITS, format!(
        "{} documents, {} bytes, came back unchanged", aus.len(), gesamt))
}
