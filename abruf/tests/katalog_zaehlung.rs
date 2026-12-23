// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The full pass of the archive.org sources read by scrape counts against
//! the `total` of the scrape answer it reads, strictly; `numFound` of
//! advancedsearch is a cross check that only writes both numbers into the
//! line of the run (02.12.2026).
//!
//! Measured on librivox, 02.12.2026: advancedsearch `numFound=21989`, scrape
//! `total=21988` and 21988 distinct records, no doubles; the two indexes of
//! archive.org disagree by one, and the pass that counted against
//! `numFound` was refused for it. The `total` of a scrape page is the rest
//! from its cursor on (21988, 11988, 1988 over three pages of 10 000), so
//! only the first page names the count of the pass.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use maer_sync::katalog::Katalog;
use maer_sync_abruf::lauf::{lauf, Einstellungen, LaufFehler, Laufbericht};
use maer_sync_abruf::netz::{Anfrage, Antwort, HolFehler, Holer, Netz, Uhr};
use maer_sync_abruf::plan::Art;
use serde_json::{json, Value};

mod adresse;
mod archiv;
use adresse::decode_params;
use archiv::wie_archive;

#[derive(Clone)]
struct Clock(Rc<RefCell<i64>>);
impl Uhr for Clock {
    fn jetzt_ms(&self) -> i64 { *self.0.borrow() }
    fn schlafe_ms(&mut self, ms: i64) { *self.0.borrow_mut() += ms.max(0); }
}

/// archive.org for librivox: `numfound` answers advancedsearch, `totals`
/// the first scrape page of each pass (the last one repeats), `ids` the
/// records the pages hand out.
struct Archiv { clock: Clock, numfound: usize, totals: Vec<usize>, ids: Vec<String>, erste_seiten: usize,
                gefragt: Rc<RefCell<Vec<usize>>> }

impl Holer for Archiv {
    fn hole(&mut self, a: &Anfrage) -> Result<Antwort, HolFehler> {
        *self.clock.0.borrow_mut() += 50;
        let p: BTreeMap<String, String> = decode_params(&a.url).into_iter().collect();
        let q = p.get("q").cloned().unwrap_or_default();
        let item = |i: &String| json!({"identifier": i, "title": i, "collection": ["librivoxaudio"]});
        let body = if a.url.starts_with("https://archive.org/advancedsearch.php") {
            json!({"responseHeader": {"status": 0, "params": {"query": wie_archive(&q), "qin": q}},
                   "response": {"numFound": self.numfound, "start": 0, "docs": []}})
        } else if a.url.starts_with("https://archive.org/services/search/v1/scrape") {
            let count: usize = p["count"].parse().unwrap();
            self.gefragt.borrow_mut().push(count);
            // Measured 02.12.2026 11:35 on librivox, twice: with count=100
            // scrape answers one foreign record, total=1 and no cursor; from
            // 101 on the answer holds (101, 200, 500, 999, 1000, 10000).
            if count == 100 {
                let v = json!({"items": [{"identifier": "theses-and-dissertations"}], "count": 1, "total": 1});
                return Ok(Antwort { status: 200, koerper: v.to_string().into_bytes(), ..Default::default() });
            }
            let start: usize = p.get("cursor").map(|c| c.parse().unwrap()).unwrap_or(0);
            let total = if start == 0 {
                let t = self.totals[self.erste_seiten.min(self.totals.len() - 1)];
                self.erste_seiten += 1;
                t
            } else {
                self.totals[(self.erste_seiten - 1).min(self.totals.len() - 1)]
            };
            let items: Vec<Value> = self.ids.iter().skip(start).take(count).map(item).collect();
            // The rest from the cursor on, as archive.org counts it.
            let mut v = json!({"items": items, "count": items.len(), "total": total.saturating_sub(start)});
            if start + count < self.ids.len() {
                v["cursor"] = json!((start + count).to_string());
            }
            v
        } else {
            panic!("the fake does not know {}", a.url);
        };
        Ok(Antwort { status: 200, koerper: body.to_string().into_bytes(), ..Default::default() })
    }
}

fn ids(n: usize) -> Vec<String> { (0..n).map(|i| format!("lv-{i}")).collect() }

fn voll(name: &str, numfound: usize, totals: Vec<usize>, ids: Vec<String>, seite: usize) -> (Laufbericht, Katalog) {
    let (b, k, _) = voll_gefragt(name, numfound, totals, ids, seite);
    (b, k)
}

/// The same, with the counts the scrape pages were asked with.
fn voll_gefragt(name: &str, numfound: usize, totals: Vec<usize>, ids: Vec<String>, seite: usize)
    -> (Laufbericht, Katalog, Vec<usize>) {
    let clock = Clock(Rc::new(RefCell::new(1_764_000_000_000)));
    let gefragt = Rc::new(RefCell::new(vec![]));
    let mut n = Netz::new(Archiv { clock: clock.clone(), numfound, totals, ids, erste_seiten: 0, gefragt: gefragt.clone() }, clock);
    let p = std::env::temp_dir().join(format!("maer-sync-zaehlung-{name}-{}", std::process::id()));
    for s in ["", "-wal", "-shm"] { let _ = std::fs::remove_file(format!("{}{s}", p.display())); }
    let mut k = Katalog::open(p.to_str().unwrap()).unwrap();
    let b = lauf(&mut n, &mut k, "librivox", Art::Voll, &Einstellungen { scrape_count: seite, adv_rows: 10, kalenderjahr: 2026 });
    let g = gefragt.borrow().clone();
    (b, k, g)
}

#[test]
fn c1_numfound_off_the_scrape_total_is_a_cross_check_only() {
    // The pair of 02.12.2026, one smaller.
    let (b, k) = voll("c1", 4, vec![3], ids(3), 1000);
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert_eq!(k.version("librivox").unwrap(), 1);
    let z = b.zeile();
    assert!(z.contains("numfound=4") && z.contains("total=3"), "the line names both numbers: {z}");
}

#[test]
fn c2_fewer_records_than_the_scrape_total_are_refused() {
    // advancedsearch agrees with what was read, the scrape answer does not:
    // the pass counts against the answer it reads.
    let (b, k) = voll("c2", 3, vec![4], ids(3), 1000);
    assert!(matches!(b.ausgang, Err(LaufFehler::Zaehlung { erwartet: 4, gelesen: 3, eindeutig: 3, toleranz: 0 })), "{}", b.zeile());
    assert_eq!(k.version("librivox").unwrap(), 0);
}

#[test]
fn c3_when_both_agree_the_line_names_no_cross_check() {
    let (b, _) = voll("c3", 3, vec![3], ids(3), 1000);
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert!(!b.zeile().contains("numfound="), "{}", b.zeile());
}

#[test]
fn c4_a_double_record_is_refused() {
    let mut v = ids(3);
    v[2] = v[0].clone();
    let (b, _) = voll("c4", 3, vec![3], v, 1000);
    assert!(matches!(b.ausgang, Err(LaufFehler::Zaehlung { eindeutig: 2, .. })), "{}", b.zeile());
}

#[test]
fn c5_a_record_added_while_reading_passes_on_the_second_scrape_count() {
    // The first page counted 3, the pages handed out 4, the scrape count
    // asked again says 4; advancedsearch still says 3.
    let (b, _) = voll("c5", 3, vec![3, 4], ids(4), 1000);
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
}

#[test]
fn c12_a_double_beside_the_full_count_is_refused() {
    // As many distinct records as counted, and one of them twice.
    let mut v = ids(3);
    v.push(v[0].clone());
    let (b, _) = voll("c12", 3, vec![3], v, 1000);
    assert_eq!(b.ausgang, Err(LaufFehler::Zaehlung { erwartet: 3, gelesen: 4, eindeutig: 3, toleranz: 0 }), "{}", b.zeile());
}

#[test]
fn c13_a_page_behind_the_count_is_still_read() {
    // Three counted and read, and the page names another: the record on it
    // came while the pages were read.
    let (b, _) = voll("c13", 4, vec![3, 4], ids(4), 3);
    assert_eq!((b.ausgang.clone(), b.gelesen), (Ok(()), 4), "{}", b.zeile());
}

#[test]
fn c6_only_the_first_page_names_the_count() {
    // Three pages of two; the later pages name only the rest.
    let (b, _) = voll("c6", 5, vec![5], ids(5), 2);
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert_eq!(b.gelesen, 5, "{}", b.zeile());
}

// The cross check has a bound (02.12.2026): the pass is refused when
// numFound stands further off the scrape total than 10 records or a
// thousandth of the total, whichever is more. Measured that day on the four
// scrape sources: never more than one, either way.

#[test]
fn c7_one_off_passes_with_its_line() {
    let (b, _) = voll("c7", 4, vec![3], ids(3), 1000);
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert!(b.zeile().contains("gegenprobe numfound=4 total=3"), "{}", b.zeile());
}

#[test]
fn c8_on_the_bound_passes() {
    // Ten off three: the fixed rest of ten holds.
    let (b, _) = voll("c8", 13, vec![3], ids(3), 1000);
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
}

#[test]
fn c9_beyond_the_bound_is_refused() {
    let (b, k) = voll("c9", 14, vec![3], ids(3), 1000);
    assert!(b.ausgang.is_err(), "{}", b.zeile());
    assert!(b.zeile().contains("Gegenprobe"), "the reason names the cross check: {}", b.zeile());
    assert_eq!(k.version("librivox").unwrap(), 0, "written");
}

#[test]
fn c10_a_thousandth_of_a_large_source() {
    // 20 000 records: the bound is 20, below it passes, beyond it not.
    let (b, _) = voll("c10a", 20_020, vec![20_000], ids(20_000), 1000);
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    let (b, _) = voll("c10b", 19_979, vec![20_000], ids(20_000), 1000);
    assert!(b.ausgang.is_err() && b.zeile().contains("Gegenprobe"), "{}", b.zeile());
}

#[test]
fn c11_the_second_count_never_asks_below_101() {
    // scrape answers count=100 with a foreign record (measured 02.12.2026);
    // the second count of a moving list asks a page above it.
    let (b, _, gefragt) = voll_gefragt("c11", 3, vec![3, 4], ids(4), 1000);
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert_eq!(gefragt.len(), 2, "one page and one second count: {gefragt:?}");
    assert!(gefragt.iter().all(|&c| c >= 101), "a scrape page asked below 101: {gefragt:?}");
}
