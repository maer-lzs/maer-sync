// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Which versions of a document survive a write, and which go.
//!
//! Keeping versions covers two losses at once: a broken update, and a device
//! that wrote nonsense. A backup that runs once a night covers neither within
//! that night.

/// Parts the versions into what stays and what goes.
///
/// The names come with the oldest first, the way the store gives them. Both
/// parts keep that order.
pub fn rotate(version_ids: &[String], keep: i64) -> Result<(Vec<String>, Vec<String>), String> {
    if keep < 1 {
        // Keeping none would delete the state that was just written.
        return Err(format!("a store keeps at least one version, asked for {keep}"));
    }
    let ids: Vec<String> = version_ids.to_vec();
    if ids.len() as i64 <= keep {
        return Ok((ids, Vec::new()));
    }
    let cut = ids.len() - keep as usize;
    Ok((ids[cut..].to_vec(), ids[..cut].to_vec()))
}
