// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The fetch program as a program.
//!
//! One `schritt` runs the source that is due (if any) and answers how long
//! to sleep. The catalog is opened for that run only and closed cleanly
//! after it (`close_clean`, `journal_mode=DELETE`), so a stop while the
//! program sleeps, which is nearly always, leaves no side files and the
//! service, which mounts the catalog read only, always opens it. A stop in
//! the middle of a run leaves the side files; measured 25.11.2026,
//! the service then still reads the last committed state, and the next run
//! cleans up. So the program needs no signal handling of its own.
//!
//! Failures stay in memory (backoff, `Retry-After`); a restart forgets them
//! and tries again, which is the safe side. Run times come from the catalog.
//! The row of refusals behind a `Meldung` lives in memory as well: after a
//! restart a source counts its refusals from the start again, so a message
//! may come later than three refusals after the first.
//!
//! One run at a time on a catalog file: every run, planned or confirmed by
//! the operator, holds the run lock (`Katalog::laufsperre`) from its first
//! request to its clean close. A run that finds it taken fetches and writes
//! nothing; the plan tries again after a minute and counts no failure.

use std::collections::BTreeMap;

use maer_sync::katalog::{Katalog, KatalogError};

use crate::lauf::{datum, lauf, lauf_bestaetigt, Einstellungen, LaufFehler, Laufbericht};
use crate::netz::{HolFehler, Holer, Netz, Uhr};
use crate::plan::{naechster, nicht_vor, schlaf_s, Art, Zustand, MIN_SCHLAF_S};

/// What the program was started to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Befehl {
    /// No argument: run the sources as the plan says, without end.
    Dauerlauf,
    /// `--bestaetigt <quelle>`: one confirmed full pass of that source, then end.
    Bestaetigt(String),
}

/// Read the arguments after the program name.
pub fn befehl(args: &[String]) -> Result<Befehl, String> {
    match args {
        [] => Ok(Befehl::Dauerlauf),
        [flag, quelle] if flag == "--bestaetigt" && QUELLEN.contains(&quelle.as_str()) =>
            Ok(Befehl::Bestaetigt(quelle.clone())),
        _ => Err(format!("usage: maer-sync-abruf [--bestaetigt <quelle>], quelle one of {}", QUELLEN.join(", "))),
    }
}

/// The catalog file: as `MAER_SYNC_KATALOG` names it, else the one of the
/// image. A value that is no text is an error with its sentence: the default
/// in its place would fill a catalog nobody reads.
pub fn katalog_pfad(variable: Option<std::ffi::OsString>) -> Result<String, String> {
    let Some(v) = variable.filter(|v| !v.is_empty()) else { return Ok("/var/lib/maer-sync-katalog/katalog.db".into()) };
    v.into_string().map_err(|v| format!("MAER_SYNC_KATALOG: '{}' is not text in UTF-8", v.to_string_lossy().escape_debug()))
}

/// The sources that have a reader today, in the order of their names.
pub const QUELLEN: &[&str] = &["archive-buch", "gutenberg", "librivox", "musopen", "netlabel", "otr", "radio", "schellack"];

/// A message on a source whose runs are refused again and again: three in
/// a row, or again 24 hours after the first refusal of the row. One per
/// source until a run of it succeeds. The program writes it as a line of
/// its own; the host forwards it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meldung {
    pub quelle: String,
    pub grund: String,
}

impl Meldung {
    /// One line, `meldung quelle=<source> ...`; the reason carries no access
    /// in an address.
    pub fn text(&self) -> String {
        format!("{MELDUNG_PRAEFIX}{} wiederholt abgewiesen grund={}", self.quelle, self.grund)
    }
}

/// The start of a message line; the forwarding on the host picks the lines
/// out by it (werkzeug/meldung/abruf-meldung.sh, whose witness reads it here).
pub const MELDUNG_PRAEFIX: &str = "meldung quelle=";

/// Refusals in a row before a message.
pub const MELDEN_NACH: u32 = 3;
/// Or a refusal this long after the first refusal of the row.
pub const MELDEN_NACH_S: i64 = 86_400;

/// The row of refusals of one source. It lives in memory, like the backoff:
/// a restart forgets it and counts again.
#[derive(Debug, Clone, Default)]
struct Folge {
    anzahl: u32,
    seit: i64,
    gemeldet: bool,
}

/// The text with the user and password of every address replaced:
/// `scheme://user:pass@host` becomes `scheme://***@host`.
pub fn ohne_zugang(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("://") {
        let (vor, nach) = rest.split_at(i + 3);
        out.push_str(vor);
        // Userinfo ends before the first `/`, `?` or `#` (RFC 3986): an `@`
        // after them belongs to the path, the query or the fragment. An
        // apostrophe may stand in it; a quote may not and ends the address.
        let ende = nach.find(|c: char| matches!(c, '/' | '?' | '#' | '"') || c.is_whitespace()).unwrap_or(nach.len());
        match nach[..ende].rfind('@') {
            Some(at) => {
                out.push_str("***");
                rest = &nach[at..];
            }
            None => rest = nach,
        }
    }
    out.push_str(rest);
    out
}

pub struct Programm<H: Holer, U: Uhr> {
    pub netz: Netz<H, U>,
    path: String,
    zustaende: BTreeMap<String, Zustand>,
    folgen: BTreeMap<String, Folge>,
    meldungen: Vec<Meldung>,
}

impl<H: Holer, U: Uhr> Programm<H, U> {
    /// Read the run times, reading only: a run of another process may hold
    /// the catalog (measured 26.11.2026: opening for writing beside a writer
    /// fails at once, which would end the program at its start). A file that
    /// is not there yet has no run times; the first run lays it down. A
    /// file that holds no catalog yet (no bytes, or no table `meta`, as a
    /// first run leaves it when it ends before the schema) is the same.
    pub fn new(netz: Netz<H, U>, path: &str) -> Result<Self, String> {
        let k = if std::path::Path::new(path).exists() {
            match Katalog::open_read(path) {
                Ok(k) => Some(k),
                Err(KatalogError::NoCatalog) => None,
                Err(e) => return Err(e.to_string()),
            }
        } else {
            None
        };
        let mut zustaende = BTreeMap::new();
        for q in QUELLEN {
            let z = match &k {
                Some(k) => Zustand {
                    letzter_voll: k.last_run(q, "voll").map_err(|e| e.to_string())?,
                    letzter_delta: k.last_run(q, "delta").map_err(|e| e.to_string())?,
                    ..Default::default()
                },
                None => Zustand::default(),
            };
            zustaende.insert(q.to_string(), z);
        }
        Ok(Programm { netz, path: path.to_string(), zustaende, folgen: BTreeMap::new(), meldungen: vec![] })
    }

    fn jetzt_s(&self) -> i64 {
        self.netz.uhr.jetzt_ms().div_euclid(1000)
    }

    /// The calendar year of the clock (UTC), for the shellac year bound.
    pub fn kalenderjahr(&self) -> i32 {
        datum(self.jetzt_s())[..4].parse().expect("datum starts with the year")
    }

    fn einstellungen(&self) -> Einstellungen {
        Einstellungen { scrape_count: 10_000, adv_rows: 10_000, kalenderjahr: self.kalenderjahr() }
    }

    /// One full pass of `quelle` that the operator confirmed
    /// (`--bestaetigt`), outside the plan. The catalog is opened for that run
    /// and closed cleanly, as for a planned one.
    pub fn bestaetigt(&mut self, quelle: &str) -> Laufbericht {
        self.ein_lauf(quelle, Art::Voll, true)
    }

    /// One run under the run lock: take it, open the catalog, run, close
    /// cleanly, and only then let the lock go.
    pub fn ein_lauf(&mut self, quelle: &str, art: Art, bestaetigt: bool) -> Laufbericht {
        let ohne = |grund| Laufbericht::ohne_lauf(quelle, art, bestaetigt, grund);
        let _sperre = match Katalog::laufsperre(&self.path) {
            Ok(s) => s,
            Err(KatalogError::Busy) => return ohne(LaufFehler::Belegt),
            Err(err) => return ohne(LaufFehler::Katalog(err.to_string())),
        };
        let e = self.einstellungen();
        match Katalog::open(&self.path) {
            Ok(mut k) => {
                let b = if bestaetigt {
                    lauf_bestaetigt(&mut self.netz, &mut k, quelle, &e)
                } else {
                    lauf(&mut self.netz, &mut k, quelle, art, &e)
                };
                if let Err(err) = k.close_clean() {
                    eprintln!("abruf: catalog not closed cleanly: {err}");
                }
                b
            }
            Err(err) => ohne(LaufFehler::Katalog(err.to_string())),
        }
    }

    /// The messages left since the last call.
    pub fn meldungen(&mut self) -> Vec<Meldung> {
        std::mem::take(&mut self.meldungen)
    }

    /// Count a run in the row of its source; a busy catalog is no run.
    fn zaehle(&mut self, quelle: &str, ausgang: &Result<(), LaufFehler>, nach: i64) {
        match ausgang {
            Err(LaufFehler::Belegt) => {}
            Ok(()) => {
                self.folgen.remove(quelle);
            }
            Err(err) => {
                let f = self.folgen.entry(quelle.to_string()).or_default();
                if f.anzahl == 0 {
                    f.seit = nach;
                }
                f.anzahl += 1;
                if !f.gemeldet && (f.anzahl >= MELDEN_NACH || nach - f.seit >= MELDEN_NACH_S) {
                    f.gemeldet = true;
                    self.meldungen.push(Meldung { quelle: quelle.to_string(), grund: err.grund() });
                }
            }
        }
    }

    /// Run the source that is due, if any, and answer the seconds to sleep.
    pub fn schritt(&mut self) -> (Option<Laufbericht>, i64) {
        let jetzt = self.jetzt_s();
        let Some((quelle, art)) = naechster(jetzt, &self.zustaende) else {
            return (None, schlaf_s(jetzt, &self.zustaende));
        };
        let bericht = self.ein_lauf(&quelle, art, false);
        let nach = self.jetzt_s();
        self.zaehle(&quelle, &bericht.ausgang, nach);
        let z = self.zustaende.entry(quelle).or_default();
        match &bericht.ausgang {
            // Another run holds the catalog: later again, and no failure.
            Err(LaufFehler::Belegt) => z.nicht_vor = Some(nach + MIN_SCHLAF_S),
            Ok(()) => {
                z.fehler = 0;
                z.letzter_fehler = None;
                z.nicht_vor = None;
                match art {
                    Art::Voll => z.letzter_voll = Some(nach),
                    Art::Delta => z.letzter_delta = Some(nach),
                }
            }
            Err(err) => {
                z.fehler += 1;
                z.letzter_fehler = Some(nach);
                if let LaufFehler::Holen(HolFehler::SpaeterWieder(s)) = err {
                    z.nicht_vor = Some(nicht_vor(nach, *s));
                }
            }
        }
        (Some(bericht), schlaf_s(nach, &self.zustaende))
    }
    /// One round of the program: the step, a line for the run and one for each
    /// message, then the sleep.
    pub fn runde(&mut self, mut zeile: impl FnMut(&str)) {
        let (bericht, schlaf) = self.schritt();
        if let Some(b) = bericht {
            zeile(&b.zeile());
        }
        // A source refused again and again: one line of its own, which the
        // host forwards as a message.
        for m in self.meldungen() {
            zeile(&m.text());
        }
        self.netz.uhr.schlafe_ms(schlaf * 1000);
    }
}
