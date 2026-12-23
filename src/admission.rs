// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The gate every write passes: may this state replace the stored one?
//!
//! The loss it stands against is a device that writes an EMPTY state at its
//! start, before it has loaded. So it looks at bytes and at nothing else: the
//! length shows both forms of that loss, the empty write and the sudden drop,
//! and the service does not have to understand a document for it.
//!
//! A refusal is never silent. Every verdict carries the sentence that explains
//! it.

/// Accepted or not, and always why, in one sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub accepted: bool,
    pub reason: String,
}

impl Verdict {
    pub(crate) fn ja(reason: String) -> Self { Self { accepted: true, reason } }
    pub(crate) fn nein(reason: String) -> Self { Self { accepted: false, reason } }
}

/// The smallest share of the stored state a write may have before the device
/// has to declare that it meant it. A default somebody chose, not a measurement.
pub const DEFAULT_SHRINK_FLOOR: f64 = 0.5;

/// A share as a whole percentage.
fn prozent(anteil: f64) -> String {
    format!("{:.0}%", anteil * 100.0)
}

pub fn admit(
    stored_bytes: Option<i64>,
    incoming_bytes: i64,
    declared_shrink: bool,
    shrink_floor: f64,
) -> Result<Verdict, String> {
    if incoming_bytes < 0 {
        return Err(format!("incoming size is not a size: {incoming_bytes}"));
    }
    if let Some(s) = stored_bytes {
        if s < 0 { return Err(format!("stored size is not a size: {s}")); }
    }
    if !(shrink_floor > 0.0 && shrink_floor <= 1.0) {
        return Err(format!("shrink floor outside (0, 1]: {shrink_floor}"));
    }

    // Nothing is stored, so nothing can be lost. A refusal here would keep a new
    // installation from ever writing its first state.
    let Some(stored) = stored_bytes else {
        return Ok(Verdict::ja(format!("first state, {incoming_bytes} bytes, nothing to lose")));
    };
    if stored == 0 {
        return Ok(Verdict::ja(format!("stored state was empty, {incoming_bytes} bytes accepted")));
    }
    // Empty over full is refused even when it is meant honestly, unless the
    // device says so.
    if incoming_bytes == 0 {
        return Ok(if declared_shrink {
            Verdict::ja(format!("empty state accepted, the client declared it (was {stored} bytes)"))
        } else {
            Verdict::nein(format!("an empty state never replaces a full one ({stored} bytes stored)"))
        });
    }
    let share = incoming_bytes as f64 / stored as f64;
    if share < shrink_floor {
        return Ok(if declared_shrink {
            Verdict::ja(format!(
                "shrink to {} accepted, the client declared it ({stored} to {incoming_bytes} bytes)",
                prozent(share)))
        } else {
            // Rounding must not write the share as the floor it is below.
            let near = if prozent(share) == prozent(shrink_floor) { "just under " } else { "" };
            Verdict::nein(format!(
                "state shrank to {near}{}, below the {} floor ({stored} to {incoming_bytes} bytes)",
                prozent(share), prozent(shrink_floor)))
        });
    }
    Ok(Verdict::ja(format!("{incoming_bytes} bytes, {} of the stored state", prozent(share))))
}
