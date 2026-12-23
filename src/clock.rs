// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The clock of the host, and how a point in time is written.
//!
//! Always UTC, and a stamp names its zone: it is the same number on every
//! host. Writing the local time would take a database of time zones.

use std::time::Duration;

/// The time since 1970. A clock before that is no clock and gives zero.
fn since_1970() -> Duration {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default()
}

/// Now, as seconds since 1970.
pub fn seconds() -> f64 { since_1970().as_secs_f64() }

/// Now, for a line of the log.
pub fn stamp() -> String { stamp_of(since_1970()) }

/// Now, for the name of a file: `YYYYMMDD-HHMMSS`.
pub fn mark() -> String { mark_of(since_1970()) }

/// ISO 8601 with milliseconds, cut and not rounded, and the `Z` of UTC.
pub fn stamp_of(at: Duration) -> String {
    let ([year, month, day], [h, m, s]) = parts(at);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}.{:03}Z", at.subsec_millis())
}

pub fn mark_of(at: Duration) -> String {
    let ([year, month, day], [h, m, s]) = parts(at);
    format!("{year:04}{month:02}{day:02}-{h:02}{m:02}{s:02}")
}

fn parts(at: Duration) -> ([u64; 3], [u64; 3]) {
    let (days, rest) = (at.as_secs() / 86_400, at.as_secs() % 86_400);
    (date(days), [rest / 3600, rest / 60 % 60, rest % 60])
}

/// Days since 1970-01-01 as year, month, day: `civil_from_days` by Howard
/// Hinnant, for days that are not negative. The year begins in March there, so
/// the day a leap year adds is its last one.
fn date(days: u64) -> [u64; 3] {
    let z = days + 719_468;
    let (era, of_era) = (z / 146_097, z % 146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let mp = (5 * of_year + 2) / 153;
    let day = of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    [year + era * 400 + u64::from(month <= 2), month, day]
}
