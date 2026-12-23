// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The whole decision behind a write, in one place and without I/O.
//!
//! The gates beside it answer one question each. The ORDER they are asked in is
//! a decision of its own:
//!
//! 1. The precondition first. A device with an old version has to hear that it
//!    should read anew, merge and come back. Refused for the size first, it would
//!    hear that its state is too small and repair the wrong thing.
//! 2. The format next. A device older than the document must not write, whatever
//!    the size, and has to hear that reason.
//! 3. The size last. Now the writer is known to be current, so a drop really is
//!    one.

use crate::admission::admit;
use crate::formats::write_verdict;

/// The stored state is not the one the device saw last.
pub const STALE: u16 = 412;
/// The device may not write this document in this form at all.
pub const REFUSED: u16 = 409;
pub const WRITTEN: u16 = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteDecision {
    pub status: u16,
    pub reason: String,
}

impl WriteDecision {
    pub fn accepted(&self) -> bool { self.status == WRITTEN }
}

/// Everything a verdict on a write needs. With names, because eight arguments in
/// a row could be mixed up without the compiler noticing.
#[derive(Debug, Clone)]
pub struct Write<'a> {
    pub stored_bytes: Option<i64>,
    pub stored_format: Option<i64>,
    pub stored_etag: Option<&'a str>,
    pub incoming_bytes: i64,
    pub writer_format: Option<i64>,
    pub if_match: Option<&'a str>,
    pub declared_shrink: bool,
    pub shrink_floor: f64,
}

pub fn decide(w: &Write<'_>) -> Result<WriteDecision, String> {
    let exists = w.stored_etag.is_some();

    if exists {
        let stored_etag = w.stored_etag.expect("just checked");
        match w.if_match {
            None => {
                // Silence is no claim to be current. Replacing a document without naming the
                // version that was read is the blind overwriting this service stands against.
                return Ok(WriteDecision { status: STALE, reason:
                    "this document exists and the write named no version; \
read it, merge, and write again naming what you read".into() });
            }
            Some(im) if im != stored_etag => {
                return Ok(WriteDecision { status: STALE, reason: format!(
                    "version {im} is not the stored one; read it, merge, and write again") });
            }
            Some(_) => {}
        }
    } else if let Some(im) = w.if_match {
        // A device with a version of a document that is not there lost a race
        // against a removal, or speaks with the wrong store.
        return Ok(WriteDecision { status: STALE, reason: format!(
            "no such document, but the write named version {im}") });
    }

    let formats = write_verdict(w.stored_format, w.writer_format)?;
    if !formats.accepted {
        return Ok(WriteDecision { status: REFUSED, reason: formats.reason });
    }
    let sizes = admit(w.stored_bytes, w.incoming_bytes, w.declared_shrink, w.shrink_floor)?;
    if !sizes.accepted {
        return Ok(WriteDecision { status: REFUSED, reason: sizes.reason });
    }
    Ok(WriteDecision { status: WRITTEN, reason: sizes.reason })
}
