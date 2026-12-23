// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The records of the Gutenberg works: read one by one from the mirror, in
//! the full pass only, at most a cap of them a run. The rights come from
//! there and the downloads give the step. A failed record leaves a living
//! work as the last run had it and keeps a new one out; more than a tenth
//! failed refuses the run.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use maer_sync::katalog::{Katalog, MAX_PAGE};
use maer_sync_abruf::gutenberg::{rdf_lesen, Rdf, Rechte};
use maer_sync_abruf::lauf::{
    gutenberg_rdf_url, lauf, Einstellungen, Laufbericht, LaufFehler, GUTENBERG_KATALOG, GUTENBERG_RDF_DECKEL, LAUF_GRENZE_S,
};
use maer_sync_abruf::netz::{Anfrage, Antwort, HolFehler, Holer, Netz, Uhr};
use maer_sync_abruf::plan::Art;

fn vektor(name: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../vektoren/katalog/gutenberg").join(name)).unwrap()
}

#[derive(Clone)]
struct Clock(Rc<RefCell<i64>>);
impl Uhr for Clock {
    fn jetzt_ms(&self) -> i64 { *self.0.borrow() }
    fn schlafe_ms(&mut self, ms: i64) { *self.0.borrow_mut() += ms.max(0); }
}

/// What the mirror does instead of answering the record of a work.
#[derive(Clone, Copy)]
enum Stoerung {
    /// A status, with or without the seconds to come back after.
    Status(u16, Option<u64>),
    /// No answer: the request ends at its own time limit.
    Haengt,
    /// The record of another work.
    Fremd,
}

/// The mirror: the dump of `werke` (number, type) and a record per number,
/// `None` for a 404. Every request is kept with the time it came; an answer
/// takes `dauer_ms`.
struct Spiegel {
    clock: Clock,
    log: Rc<RefCell<Vec<(String, i64)>>>,
    csv: Vec<u8>,
    rdf: Rc<RefCell<BTreeMap<String, Option<(String, i64)>>>>,
    stoerung: Rc<RefCell<BTreeMap<String, Stoerung>>>,
    dauer_ms: Rc<RefCell<i64>>,
    /// Every record ends with this error, when it is set.
    tot: Option<HolFehler>,
}

impl Holer for Spiegel {
    fn hole(&mut self, a: &Anfrage) -> Result<Antwort, HolFehler> {
        let now = *self.clock.0.borrow();
        self.log.borrow_mut().push((a.url.clone(), now));
        *self.clock.0.borrow_mut() += *self.dauer_ms.borrow();
        if a.url == GUTENBERG_KATALOG {
            return Ok(Antwort { status: 200, koerper: self.csv.clone(), ..Default::default() });
        }
        let n = a.url.rsplit("/pg").next().unwrap().trim_end_matches(".rdf").to_string();
        assert_eq!(a.url, gutenberg_rdf_url(&n), "an address off the mirror");
        if let Some(f) = &self.tot { return Err(f.clone()); }
        match self.stoerung.borrow().get(&n) {
            Some(Stoerung::Status(status, retry_after_s)) =>
                return Ok(Antwort { status: *status, retry_after_s: *retry_after_s, ..Default::default() }),
            Some(Stoerung::Haengt) => {
                *self.clock.0.borrow_mut() += a.timeout_s as i64 * 1000;
                return Err(HolFehler::Zeit);
            }
            Some(Stoerung::Fremd) =>
                return Ok(Antwort { status: 200, koerper: record("999999", PD, 1).into_bytes(), ..Default::default() }),
            None => {}
        }
        match self.rdf.borrow().get(&n) {
            Some(Some((rights, d))) => Ok(Antwort { status: 200, koerper: record(&n, rights, *d).into_bytes(), ..Default::default() }),
            _ => Ok(Antwort { status: 404, ..Default::default() }),
        }
    }
}

fn record(n: &str, rights: &str, downloads: i64) -> String {
    format!(r#"<?xml version="1.0" encoding="utf-8"?>
<rdf:RDF xml:base="http://www.gutenberg.org/" xmlns:pgterms="http://www.gutenberg.org/2009/pgterms/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <pgterms:ebook rdf:about="ebooks/{n}">
    <dcterms:rights>{rights}</dcterms:rights>
    <pgterms:downloads rdf:datatype="http://www.w3.org/2001/XMLSchema#integer">{downloads}</pgterms:downloads>
  </pgterms:ebook>
</rdf:RDF>
"#)
}

fn dump(werke: &[(u32, &str)]) -> Vec<u8> {
    let mut s = String::from("Text#,Type,Issued,Title,Language,Authors,Subjects,LoCC,Bookshelves\n");
    for (n, typ) in werke {
        s.push_str(&format!("{n},{typ},2003-01-01,Title {n},en,\"Author, A\",,PR,\n"));
    }
    s.into_bytes()
}

const PD: &str = "Public domain in the USA.";
const CR: &str = "Copyrighted. Read the copyright notice inside this book for details.";

struct Aufbau {
    netz: Netz<Spiegel, Clock>,
    log: Rc<RefCell<Vec<(String, i64)>>>,
    rdf: Rc<RefCell<BTreeMap<String, Option<(String, i64)>>>>,
    stoerung: Rc<RefCell<BTreeMap<String, Stoerung>>>,
    dauer_ms: Rc<RefCell<i64>>,
    clock: Clock,
    k: Katalog,
}

fn aufbau(name: &str, werke: &[(u32, &str)], rdf: &[(u32, Option<(&str, i64)>)]) -> Aufbau {
    let clock = Clock(Rc::new(RefCell::new(1_764_000_000_000)));
    let log = Rc::new(RefCell::new(vec![]));
    let rdf = Rc::new(RefCell::new(rdf.iter().map(|(n, r)| (n.to_string(), r.map(|(a, d)| (a.to_string(), d)))).collect()));
    let stoerung = Rc::new(RefCell::new(BTreeMap::new()));
    let dauer_ms = Rc::new(RefCell::new(50));
    let netz = Netz::new(Spiegel { clock: clock.clone(), log: log.clone(), csv: dump(werke), rdf: rdf.clone(),
                                   stoerung: stoerung.clone(), dauer_ms: dauer_ms.clone(), tot: None }, clock.clone());
    let p = std::env::temp_dir().join(format!("maer-sync-gut-{name}-{}", std::process::id()));
    for s in ["", "-wal", "-shm"] { let _ = std::fs::remove_file(format!("{}{s}", p.display())); }
    Aufbau { netz, log, rdf, stoerung, dauer_ms, clock, k: Katalog::open(p.to_str().unwrap()).unwrap() }
}

fn e() -> Einstellungen { Einstellungen { scrape_count: 10_000, adv_rows: 10_000, kalenderjahr: 2026 } }

fn zeilen(k: &Katalog) -> BTreeMap<String, (String, bool, Option<i64>)> {
    k.full("gutenberg", None, MAX_PAGE).unwrap().zeilen.into_iter()
        .map(|s| (s.row.id, (s.row.rechte_kennung, s.row.laden, s.row.beliebt_stufe))).collect()
}

fn elf(fehlt: &[u32]) -> Vec<(u32, Option<(&'static str, i64)>)> {
    (1..=11).map(|n| (n, (!fehlt.contains(&n)).then_some((PD, 1000 - n as i64)))).collect()
}

fn elf_werke() -> Vec<(u32, &'static str)> { (1..=11).map(|n| (n, "Sound")).collect() }

// ---------------------------------------------------------------- the record

#[test]
fn r1_a_record_in_the_public_domain() {
    assert_eq!(rdf_lesen(&vektor("gemeinfrei-usa/antwort.rdf"), "10157"), Ok(Rdf { rechte: Rechte::Pd, downloads: Some(63) }));
}

#[test]
fn r2_the_records_of_the_app_are_copyrighted() {
    assert_eq!(rdf_lesen(&vektor("pg3002.rdf"), "3002"), Ok(Rdf { rechte: Rechte::Copyrighted, downloads: Some(326) }));
    assert_eq!(rdf_lesen(&vektor("pg5884.rdf"), "5884"), Ok(Rdf { rechte: Rechte::Copyrighted, downloads: Some(246) }));
}

#[test]
fn r3_another_text_of_rights() {
    // Only the one sentence of the USA is free, and a text about copyright
    // is so only by its first word.
    for t in ["Some other statement.", "Public domain in Australia.", "Public domain in the USA", "Not copyrighted in the USA.", ""] {
        let r = rdf_lesen(record("7", t, 5).as_bytes(), "7").unwrap();
        assert_eq!(r.rechte, Rechte::Andere, "{t}");
    }
    for (t, rechte) in [("\n Public domain in the USA. ", Rechte::Pd), (" Copyrighted.", Rechte::Copyrighted)] {
        assert_eq!(rdf_lesen(record("7", t, 5).as_bytes(), "7").unwrap().rechte, rechte, "{t:?}");
    }
    // Without a number from 0 there is none, and 0 is one.
    assert_eq!(rdf_lesen(record("7", PD, 0).as_bytes(), "7").unwrap().downloads, Some(0));
    assert_eq!(rdf_lesen(record("7", PD, -1).as_bytes(), "7").unwrap().downloads, None);
}

#[test]
fn r4_a_record_of_another_work_or_no_xml_is_refused() {
    assert!(rdf_lesen(&vektor("gemeinfrei-usa/antwort.rdf"), "3002").is_err(), "the record of 10157 asked as 3002");
    assert!(rdf_lesen(b"<rdf:RDF", "7").is_err(), "not XML");
}

// ---------------------------------------------------------------- the run

#[test]
fn r5_the_full_pass_asks_the_mirror_once_per_sound_work() {
    let werke = [(1, "Sound"), (2, "Text"), (3, "Sound"), (4, "Sound")];
    let mut a = aufbau("r5", &werke, &[(1, Some((PD, 30))), (3, Some((PD, 20))), (4, Some((CR, 10)))]);
    let b = lauf(&mut a.netz, &mut a.k, "gutenberg", Art::Voll, &e());
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    let urls: Vec<String> = a.log.borrow().iter().map(|(u, _)| u.clone()).collect();
    assert_eq!(urls, [GUTENBERG_KATALOG.to_string(), gutenberg_rdf_url("1"), gutenberg_rdf_url("3"), gutenberg_rdf_url("4")]);
    let t: Vec<i64> = a.log.borrow().iter().map(|(_, t)| *t).collect();
    for w in t.windows(2) {
        assert!(w[1] - w[0] >= 1000, "two requests to the mirror less than 1 s apart: {t:?}");
    }
    // 4 is copyrighted and stays out; 2 is a text.
    let z = zeilen(&a.k);
    assert_eq!(z.keys().cloned().collect::<Vec<_>>(), ["gut:1", "gut:3"]);
    assert_eq!(z["gut:1"].0, "pd");
    assert!(z["gut:1"].1, "a work in the public domain loads");
}

#[test]
fn r6_a_new_work_whose_record_fails_stays_out() {
    let mut a = aufbau("r6", &elf_werke(), &elf(&[5]));
    let b = lauf(&mut a.netz, &mut a.k, "gutenberg", Art::Voll, &e());
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    let z = zeilen(&a.k);
    assert_eq!(z.len(), 10);
    assert!(!z.contains_key("gut:5"), "a new work without its record came in");
}

#[test]
fn r7_more_than_a_tenth_failed_refuses_the_run() {
    let mut a = aufbau("r7", &elf_werke(), &elf(&[5, 6]));
    let b = lauf(&mut a.netz, &mut a.k, "gutenberg", Art::Voll, &e());
    assert!(matches!(b.ausgang, Err(LaufFehler::Ausfall { ausgefallen: 2, gesamt: 11 })), "{}", b.zeile());
    assert_eq!(a.k.version("gutenberg").unwrap(), 0);
}

#[test]
fn r8_more_works_than_the_cap_refuses_before_the_first_record() {
    let werke: Vec<(u32, &str)> = (1..=(GUTENBERG_RDF_DECKEL as u32 + 1)).map(|n| (n, "Sound")).collect();
    let mut a = aufbau("r8", &werke, &[]);
    let b = lauf(&mut a.netz, &mut a.k, "gutenberg", Art::Voll, &e());
    assert!(matches!(b.ausgang, Err(LaufFehler::Deckel(_))), "{}", b.zeile());
    assert_eq!(a.log.borrow().len(), 1, "only the dump was asked");
    assert_eq!(a.k.version("gutenberg").unwrap(), 0);
}

#[test]
fn r9_a_delta_of_gutenberg_asks_nothing() {
    let mut a = aufbau("r9", &elf_werke(), &elf(&[]));
    assert_eq!(lauf(&mut a.netz, &mut a.k, "gutenberg", Art::Voll, &e()).ausgang, Ok(()));
    let vorher = (a.log.borrow().len(), a.k.version("gutenberg").unwrap());
    let b = lauf(&mut a.netz, &mut a.k, "gutenberg", Art::Delta, &e());
    // The records are read weekly: as a source without a delta (`OHNE_DELTA`)
    // the mirror would be asked for all of them every day.
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert_eq!((a.log.borrow().len(), a.k.version("gutenberg").unwrap()), vorher, "a delta asked the mirror or wrote");
    assert!(b.zeile().contains("art=delta gelesen=0"), "{}", b.zeile());
    assert_eq!(a.k.last_run("gutenberg", "delta").unwrap(), Some(a.clock.jetzt_ms() / 1000), "the day is kept as run");
}

#[test]
fn r11_the_downloads_give_the_step() {
    let werke: Vec<(u32, &str)> = (1..=10).map(|n| (n, "Sound")).collect();
    let rdf: Vec<(u32, Option<(&str, i64)>)> = (1..=10).map(|n| (n, Some((PD, 100 - n as i64)))).collect();
    let mut a = aufbau("r11", &werke, &rdf);
    assert_eq!(lauf(&mut a.netz, &mut a.k, "gutenberg", Art::Voll, &e()).ausgang, Ok(()));
    let z = zeilen(&a.k);
    for n in 1..=10 {
        assert_eq!(z[&format!("gut:{n}")].2, Some(n as i64), "gut:{n}");
    }
}

#[test]
fn r12_a_living_work_whose_record_fails_keeps_the_last_run() {
    let mut a = aufbau("r12", &elf_werke(), &elf(&[]));
    assert_eq!(lauf(&mut a.netz, &mut a.k, "gutenberg", Art::Voll, &e()).ausgang, Ok(()));
    let vorher = zeilen(&a.k)["gut:3"].clone();
    assert_eq!((vorher.0.as_str(), vorher.1), ("pd", true));
    assert!(vorher.2.is_some());
    a.rdf.borrow_mut().insert("3".into(), None);
    let b = lauf(&mut a.netz, &mut a.k, "gutenberg", Art::Voll, &e());
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert_eq!(zeilen(&a.k)["gut:3"], vorher, "a living work lost its rights or step");
}

// ---------------------------------------------------------------- records that fail

/// `n` works in the public domain, each with its record.
fn viele(name: &str, n: u32) -> Aufbau {
    let werke: Vec<(u32, &str)> = (1..=n).map(|i| (i, "Sound")).collect();
    let rdf: Vec<(u32, Option<(&str, i64)>)> = (1..=n).map(|i| (i, Some((PD, 10_000 - i as i64)))).collect();
    aufbau(name, &werke, &rdf)
}

impl Aufbau {
    fn stoere(&self, werke: impl IntoIterator<Item = u32>, s: Stoerung) {
        for n in werke {
            self.stoerung.borrow_mut().insert(n.to_string(), s);
        }
    }

    fn voll(&mut self) -> Laufbericht {
        self.log.borrow_mut().clear();
        lauf(&mut self.netz, &mut self.k, "gutenberg", Art::Voll, &e())
    }

    /// The records asked in the last run.
    fn gefragt(&self) -> usize { self.log.borrow().len() - 1 }
}

#[test]
fn r13_the_line_counts_the_failed_records_and_names_why() {
    let mut a = viele("r13", 40);
    let b = a.voll();
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert!(b.zeile().contains(" ausgefallen=0/40") && !b.zeile().contains("ausfallgrund="), "{}", b.zeile());
    a.stoere([3, 9], Stoerung::Status(500, None));
    a.stoere([20], Stoerung::Haengt);
    a.stoere([30], Stoerung::Fremd);
    let b = a.voll();
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert!(b.zeile().contains(" ausgefallen=4/40 ausfallgrund=ForeignAnswer:1,Status(500):2,Zeit:1"), "{}", b.zeile());
}

#[test]
fn r14_a_later_at_a_record_ends_the_run_and_reaches_the_plan() {
    // With and without the seconds to wait: a source that says "too many"
    // is not asked for the next record.
    for (name, s, grund) in [("429-s", Stoerung::Status(429, Some(7_200)), HolFehler::SpaeterWieder(7_200)),
                             ("503-s", Stoerung::Status(503, Some(60)), HolFehler::SpaeterWieder(60)),
                             ("429", Stoerung::Status(429, None), HolFehler::Status(429))] {
        let mut a = viele(&format!("r14-{name}"), 40);
        assert_eq!(a.voll().ausgang, Ok(()));
        let vorher = (a.k.version("gutenberg").unwrap(), zeilen(&a.k));
        a.stoere([2], Stoerung::Status(404, None));
        a.stoere([5], s);
        let b = a.voll();
        assert_eq!(b.ausgang, Err(LaufFehler::Holen(grund)), "{name}: {}", b.zeile());
        assert_eq!(a.gefragt(), 5, "{name}: asked on after a later");
        assert!(b.zeile().contains(" ausgefallen=1/40 "), "{name}: {}", b.zeile());
        assert!(b.zeile().ends_with(" www=0 spiegel=6"), "{name}: the requests count also when the run fails: {}", b.zeile());
        // An ended run writes nothing: no row changed, none is gone.
        assert_eq!((a.k.version("gutenberg").unwrap(), zeilen(&a.k)), vorher, "{name}");
    }
}

#[test]
fn r15_a_mirror_that_hangs_ends_the_run_after_ten_records() {
    let mut a = viele("r15", 400);
    assert_eq!(a.voll().ausgang, Ok(()));
    let vorher = (a.k.version("gutenberg").unwrap(), zeilen(&a.k));
    a.stoere(50..=400, Stoerung::Haengt);
    let b = a.voll();
    assert_eq!(b.ausgang, Err(LaufFehler::Holen(HolFehler::Zeit)), "{}", b.zeile());
    assert_eq!(a.gefragt(), 49 + 10);
    assert!(b.zeile().contains(" ausgefallen=10/400 ausfallgrund=Zeit:10"), "{}", b.zeile());
    assert_eq!((a.k.version("gutenberg").unwrap(), zeilen(&a.k)), vorher);
}

#[test]
fn r16_more_than_a_tenth_ends_the_run_where_it_is_reached() {
    let mut a = viele("r16", 100);
    a.stoere(1..=30, Stoerung::Status(404, None));
    let b = a.voll();
    assert_eq!(b.ausgang, Err(LaufFehler::Ausfall { ausgefallen: 11, gesamt: 100 }), "{}", b.zeile());
    assert_eq!(a.gefragt(), 11, "the run asked on when it was lost");
}

#[test]
fn r17_failures_within_the_bounds_still_pass() {
    // Exactly a tenth: nine without an answer, one that is answered, and
    // nine more without one, never ten in a row. Statuses in a row are answers.
    let mut a = viele("r17", 400);
    a.stoere(100..=118, Stoerung::Haengt);
    a.stoere([109], Stoerung::Status(404, None));
    a.stoere(200..=220, Stoerung::Status(500, None));
    let b = a.voll();
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert!(b.zeile().contains(" ausgefallen=40/400 "), "{}", b.zeile());
    assert_eq!(a.gefragt(), 400);
    assert_eq!(zeilen(&a.k).len(), 360);
}

#[test]
fn r18_a_run_ends_at_its_time_limit() {
    // Every record comes, each just within its own limit: no failure to
    // count, and 400 of them would hold the catalog for thirteen hours.
    let mut a = viele("r18", 400);
    *a.dauer_ms.borrow_mut() = 119_000;
    let start = a.clock.jetzt_ms();
    let b = a.voll();
    assert_eq!(b.ausgang, Err(LaufFehler::Holen(HolFehler::Frist)), "{}", b.zeile());
    let s = (a.clock.jetzt_ms() - start) / 1000;
    assert!((LAUF_GRENZE_S..LAUF_GRENZE_S + 120).contains(&s), "ended after {s} s");
    assert!(b.zeile().contains(" ausgefallen=0/400"), "the end of the run is no failure of a record: {}", b.zeile());
    assert_eq!(a.k.version("gutenberg").unwrap(), 0);
    // The next run has its own time.
    *a.dauer_ms.borrow_mut() = 50;
    assert_eq!(a.voll().ausgang, Ok(()));
}

#[test]
fn r19_a_dump_with_a_foreign_number_is_refused_without_its_text() {
    let mut a = aufbau("r19", &[], &[]);
    a.netz.holer.csv = b"Text#,Type,Issued,Title,Language,Authors,Subjects,LoCC,Bookshelves\nfrom-the-dump,Sound,,T,en,A,,PR,\n".to_vec();
    let b = lauf(&mut a.netz, &mut a.k, "gutenberg", Art::Voll, &e());
    assert!(matches!(b.ausgang, Err(LaufFehler::Lesen(_))), "{}", b.zeile());
    assert!(b.zeile().contains("a work without a number") && !b.zeile().contains("from-the-dump"), "{}", b.zeile());
}

#[test]
fn r20_a_work_that_went_does_not_come_back_through_a_failed_record() {
    let mut a = viele("r20", 40);
    assert_eq!(a.voll().ausgang, Ok(()));
    a.rdf.borrow_mut().insert("7".into(), Some((CR.into(), 5)));
    assert_eq!(a.voll().ausgang, Ok(()));
    assert!(!zeilen(&a.k).contains_key("gut:7"), "a copyrighted work stays out");
    let vorher = a.k.version("gutenberg").unwrap();
    a.stoere([7], Stoerung::Status(500, None));
    let b = a.voll();
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert!(!zeilen(&a.k).contains_key("gut:7"), "a failed record brought it back");
    assert_eq!(a.k.version("gutenberg").unwrap(), vorher);
    // Its record brings it back, when it says so.
    a.stoerung.borrow_mut().clear();
    a.rdf.borrow_mut().insert("7".into(), Some((PD.into(), 5)));
    assert_eq!(a.voll().ausgang, Ok(()));
    assert_eq!(zeilen(&a.k)["gut:7"].0, "pd");
}

#[test]
fn r21_a_kept_work_keeps_its_rights_whatever_they_were() {
    let mut a = viele("r21", 40);
    a.rdf.borrow_mut().insert("7".into(), Some(("Public domain in Australia.".into(), 9_993)));
    assert_eq!(a.voll().ausgang, Ok(()));
    let vorher = zeilen(&a.k)["gut:7"].clone();
    assert_eq!((vorher.0.as_str(), vorher.1), ("unbekannt", false), "other rights name none and open no download");
    a.stoere([7], Stoerung::Status(500, None));
    assert_eq!(a.voll().ausgang, Ok(()));
    assert_eq!(zeilen(&a.k)["gut:7"], vorher);
}

#[test]
fn r22_the_cap_itself_is_read() {
    let mut a = viele("r22", GUTENBERG_RDF_DECKEL as u32);
    let b = a.voll();
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert_eq!((b.gelesen, a.gefragt()), (2000, 2000));
}

#[test]
fn r23_no_connection_and_no_name_are_no_answer_either() {
    for (name, f) in [("verbindung", HolFehler::Verbindung("refused".into())), ("name", HolFehler::WirtUnbekannt)] {
        let mut a = viele(&format!("r23-{name}"), 400);
        a.netz.holer.tot = Some(f.clone());
        let b = a.voll();
        assert_eq!(b.ausgang, Err(LaufFehler::Holen(f)), "{}", b.zeile());
        assert_eq!(a.gefragt(), 10);
    }
}

#[test]
fn r24_a_run_that_ends_early_keeps_the_time_of_the_last_one() {
    let mut a = viele("r24", 40);
    assert_eq!(a.voll().ausgang, Ok(()));
    let vorher = a.k.last_run("gutenberg", "voll").unwrap();
    assert!(vorher.is_some());
    a.stoere([1], Stoerung::Status(429, Some(60)));
    assert!(a.voll().ausgang.is_err());
    assert_eq!(a.k.last_run("gutenberg", "voll").unwrap(), vorher);
}
