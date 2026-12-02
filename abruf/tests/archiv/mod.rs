// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The echo of archive.org, as the fakes of the witnesses state it back. In
//! one place, so that a new measurement changes every fake at once.

/// A query of advancedsearch as archive.org states it back in
/// `responseHeader.params.query`:
/// - the quotes masked as `&quot;` (measured 28.11.2026 and again
///   02.12.2026 02:45 on the queries of all five sources, full and delta);
/// - no parentheses around a single value (measured 28.11.2026);
/// - the bound on `addeddate` as a time with masked colons and `*` above,
///   whatever form it was asked in, `<day> TO null`, `<day> TO *`,
///   `<day>T00:00:00Z TO *` or `<day>T00\:00\:00Z TO *` (measured
///   02.12.2026 on librivox and the jazz shelf; only the last came back as
///   asked, the count was the same for all). Only the day is kept.
pub fn wie_archive(q: &str) -> String {
    let q = q.replace("mediatype:(audio)", "mediatype:audio").replace('"', "&quot;");
    let Some(i) = q.find("addeddate:[") else { return q };
    let von = i + "addeddate:[".len();
    let ende = von + q[von..].find(']').expect("a closed bound");
    let tag = &q[von..von + 10];
    format!("{}{tag}T00\\:00\\:00Z TO *{}", &q[..von], &q[ende..])
}

/// The echo a fake states back: the one of archive.org, or that one with
/// named replacements, for a witness that needs a foreign echo. No free
/// function: a fake gets a case with a name, and a replacement is read at
/// the call that names it (the fence in zaeune.rs does not check what it
/// does). Not every witness file asks a named case.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub enum Echo {
    WieArchive,
    /// `wie_archive`, then each `(from, to)` replaced; never empty.
    Ersetzt(&'static [(&'static str, &'static str)]),
}

#[allow(dead_code)]
impl Echo {
    pub fn antwort(&self, q: &str) -> String {
        match self {
            Echo::WieArchive => wie_archive(q),
            Echo::Ersetzt(liste) => {
                assert!(!liste.is_empty(), "Echo::Ersetzt without a replacement: that is Echo::WieArchive");
                let mut a = wie_archive(q);
                for (von, nach) in liste.iter() {
                    a = a.replace(von, nach);
                }
                a
            }
        }
    }
}
