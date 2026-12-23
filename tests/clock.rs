// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! How a point in time is written, in the log and in the name of a file.

use maer_sync::clock::{mark, mark_of, stamp, stamp_of};
use std::time::Duration;

/// Known days, reckoned with `date -u -d @<seconds>`.
const KNOWN: [(u64, &str, &str); 9] = [
    (0, "1970-01-01T00:00:00.000Z", "19700101-000000"),
    (951_782_399, "2000-02-28T23:59:59.000Z", "20000228-235959"),
    (951_782_400, "2000-02-29T00:00:00.000Z", "20000229-000000"),
    (1_709_164_800, "2024-02-29T00:00:00.000Z", "20240229-000000"),
    (1_709_251_200, "2024-03-01T00:00:00.000Z", "20240301-000000"),
    (1_735_689_599, "2024-12-31T23:59:59.000Z", "20241231-235959"),
    (1_789_831_200, "2026-09-19T15:20:00.000Z", "20260919-152000"),
    (2_147_483_648, "2038-01-19T03:14:08.000Z", "20380119-031408"),
    (4_107_542_400, "2100-03-01T00:00:00.000Z", "21000301-000000"),
];

#[test]
fn a_known_moment_is_written_as_that_moment() {
    for (seconds, line, name) in KNOWN {
        let at = Duration::from_secs(seconds);
        assert_eq!((stamp_of(at).as_str(), mark_of(at).as_str()), (line, name));
    }
    assert_eq!(stamp_of(Duration::new(0, 999_999_999)), "1970-01-01T00:00:00.999Z", "cut and not rounded");
}

#[test]
fn a_stamp_has_a_fixed_form_so_a_reader_can_cut_it_off() {
    let shape = |s: String| s.replace(|c: char| c.is_ascii_digit(), "0");
    assert_eq!(shape(stamp()), "0000-00-00T00:00:00.000Z");
    assert_eq!(shape(mark()), "00000000-000000");
    assert!(stamp().starts_with("20"), "the clock of the host is in another century");
}
