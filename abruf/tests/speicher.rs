// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Measurements, not witnesses: the peak memory of a full run of 190 000
//! rows against a throwaway catalog. Run it by hand with `--ignored`; it
//! prints the number for the report.

use maer_sync::katalog::{Katalog, Row};
use maer_sync_abruf::lauf::{lauf, Einstellungen};
use maer_sync_abruf::plan::Art;

mod probe;
use probe::real_net_or_red;

/// The peak of the resident memory in KiB, as `/proc/self/status` states it.
fn peak_in(status: &str) -> Option<u64> {
    status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?.trim().strip_suffix("kB")?.trim().parse().ok()
}

/// The peak of this process; red when it cannot be read, never a zero.
fn peak_kib() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").expect("/proc/self/status names the peak");
    peak_in(&s).expect("a line VmHWM in kB")
}

#[test]
fn a_peak_that_cannot_be_read_is_no_number() {
    assert_eq!(peak_in("Name:\tx\nVmHWM:\t   12345 kB\nVmRSS:\t 1 kB\n"), Some(12_345));
    for s in ["", "VmRSS:\t 1 kB\n", "VmHWM:\t many kB\n", "VmHWM:\t 12 MB\n"] {
        assert_eq!(peak_in(s), None, "{s:?}");
    }
}

#[test]
#[ignore]
fn memory_of_a_full_run() {
    let p = std::env::temp_dir().join(format!("maer-sync-abruf-speicher-{}", std::process::id()));
    let _ = std::fs::remove_file(&p);
    let mut k = Katalog::open(p.to_str().unwrap()).unwrap();
    let rows: Vec<Row> = (0..190_000).map(|i| Row {
        quelle: "schellack".into(), id: format!("lva:78_record-{i:06}_some-performer-and-orchestra_gbia{i:07}b"),
        art: "musik".into(), titel: Some(format!("A title of some length, number {i}")),
        urheber: Some("Performer One; Orchestra Two; Composer Three".into()), sprache: Some("English".into()),
        jahr: Some(1920 + (i % 30) as i64), rechte_kennung: "unbekannt".into(), rechte_url: None, laden: false,
        reihen: vec!["shellac-jazz".into()], auch: vec![], tief: None, beliebt_stufe: None,
    }).collect();
    let before = peak_kib();
    k.write_run("schellack", &rows, false).unwrap();
    let mut second = rows.clone();
    second[0].titel = Some("changed".into());
    k.write_run("schellack", &second, false).unwrap();
    println!("MESSUNG peak_kib_vor={before} peak_kib_nach={} zeilen=190000", peak_kib());
    for s in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{s}", p.display()));
    }
}

/// A real full run of Radio Browser over the network, as the program makes
/// it (pages of 10 000), against a throwaway catalog. By hand with
/// `--ignored` and `MAER_PROBELAUF=1`; it prints the peak and the size of
/// the file.
#[test]
#[ignore]
fn memory_of_a_radio_run() {
    let mut n = real_net_or_red();
    let p = std::env::temp_dir().join(format!("maer-sync-abruf-radio-{}", std::process::id()));
    let _ = std::fs::remove_file(&p);
    let mut k = Katalog::open(p.to_str().unwrap()).unwrap();
    let e = Einstellungen { scrape_count: 10_000, adv_rows: 10_000, kalenderjahr: 2026 };
    let before = peak_kib();
    let b = lauf(&mut n, &mut k, "radio", Art::Voll, &e);
    let after = peak_kib();
    k.close_clean().unwrap();
    let bytes = std::fs::metadata(&p).expect("the catalog file").len();
    println!("MESSUNG {} peak_kib_vor={before} peak_kib_nach={after} datei_bytes={bytes}", b.zeile());
    for s in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{s}", p.display()));
    }
    assert_eq!(b.ausgang, Ok(()));
}
