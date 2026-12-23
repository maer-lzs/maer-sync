// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! `maer-sync-abruf`: the fetch program of the catalog index. It runs one
//! source at a time as the plan says and sleeps in between; every run leaves
//! one line on stderr, `lauf quelle=... ausgang=...`. A source refused three
//! runs in a row, or again 24 hours after the first refusal, leaves one line
//! more, `meldung quelle=... wiederholt abgewiesen grund=...`, once until a
//! run of it succeeds; a host may forward it (werkzeug/meldung).
//! `MAER_SYNC_KATALOG` names the catalog file; a value that is no text ends
//! the program with 6.
//!
//! `maer-sync-abruf --bestaetigt <quelle>` runs one full pass of that
//! source that the operator confirmed, for a source the catalog refused
//! because it would lose too many rows, and ends: 0 when it was written.

use maer_sync_abruf::netz::{Netz, SystemUhr};
use maer_sync_abruf::programm::{befehl, katalog_pfad, Befehl, Programm};
use maer_sync_abruf::ureq_holer::UreqHoler;

fn main() -> std::process::ExitCode {
    // An argument that is no text stays an unknown one.
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let befehl = match befehl(&args) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("abruf: {e}");
            return std::process::ExitCode::from(2);
        }
    };
    let path = match katalog_pfad(std::env::var_os("MAER_SYNC_KATALOG")) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return std::process::ExitCode::from(6);
        }
    };
    let mut p = match Programm::new(Netz::new(UreqHoler::new(), SystemUhr), &path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("abruf: the catalog {path} cannot be opened: {e}");
            return std::process::ExitCode::from(1);
        }
    };
    if let Befehl::Bestaetigt(quelle) = befehl {
        eprintln!("abruf: one confirmed full pass of {quelle}, catalog {path}");
        let b = p.bestaetigt(&quelle);
        eprintln!("{}", b.zeile());
        return std::process::ExitCode::from(if b.ausgang.is_ok() { 0 } else { 1 });
    }
    eprintln!("abruf: started, catalog {path}");
    loop {
        p.runde(|z| eprintln!("{z}"));
    }
}
