// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The delta of the five archive.org sources, and the message a refusal
//! that repeats leaves (02.12.2026).
//!
//! Delta: archive.org states the bound on `addeddate` back as a time with
//! masked colons and an open upper end, whatever form it was asked in
//! (measured on four forms, librivox and the jazz shelf: `2026-11-27 TO
//! null`, `2026-11-27 TO *`, `2026-11-27T00:00:00Z TO *`, and
//! `2026-11-27T00\:00\:00Z TO *`; the count was the same, only the last came
//! back as asked). From 29.11. to 01.12. every delta of the five sources was
//! refused for its echo, 70 times; the fakes of the older witnesses echoed
//! the query as asked, so none of them saw it.
//!
//! Message: a source refused three runs in a row, or refused again 24 hours
//! after the first refusal of the row, leaves one message, until a run of it
//! succeeds. The message names the source and the reason, never an address
//! with access.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use maer_sync::katalog::Katalog;
use maer_sync_abruf::lauf::{echo_gleich, lauf, Einstellungen, LaufFehler};
use maer_sync_abruf::netz::{Anfrage, Antwort, HolFehler, Holer, Netz, Uhr};
use maer_sync_abruf::plan::{Art, BACKOFF_S};
use maer_sync_abruf::programm::{Meldung, Programm};
use serde_json::{json, Value};

mod adresse;
mod archiv;
use adresse::decode_params;
use archiv::Echo;

type Handler = Box<dyn FnMut(&Anfrage, &BTreeMap<String, String>) -> Result<Antwort, HolFehler>>;

#[derive(Clone)]
struct Clock(Rc<RefCell<i64>>);
impl Uhr for Clock {
    fn jetzt_ms(&self) -> i64 { *self.0.borrow() }
    fn schlafe_ms(&mut self, ms: i64) { *self.0.borrow_mut() += ms.max(0); }
}

struct Fake { clock: Clock, log: Rc<RefCell<Vec<Anfrage>>>, handler: Rc<RefCell<Handler>> }
impl Holer for Fake {
    fn hole(&mut self, a: &Anfrage) -> Result<Antwort, HolFehler> {
        self.log.borrow_mut().push(a.clone());
        *self.clock.0.borrow_mut() += 50;
        let p: BTreeMap<String, String> = decode_params(&a.url).into_iter().collect();
        (self.handler.borrow_mut())(a, &p)
    }
}

/// The full pass of the log: librivox, 28.11.2026 09:40:54 UTC.
const VOLL_MS: i64 = 1_795_858_854_000;
const TAG_MS: i64 = 86_400_000;

/// The pair of the log (01.12.2026 20:44, librivox), as it stands there.
const LOG_GESTELLT: &str = "collection:librivoxaudio AND addeddate:[2026-11-27 TO null]";
const LOG_ZURUECK: &str = "collection:librivoxaudio AND addeddate:[2026-11-27T00\\:00\\:00Z TO *]";

fn ok(v: Value) -> Result<Antwort, HolFehler> {
    Ok(Antwort { status: 200, koerper: v.to_string().into_bytes(), ..Default::default() })
}

fn e() -> Einstellungen { Einstellungen { scrape_count: 10_000, adv_rows: 10, kalenderjahr: 2026 } }

fn katalog(name: &str) -> Katalog {
    let p = std::env::temp_dir().join(format!("maer-sync-delta-{name}-{}", std::process::id()));
    for s in ["", "-wal", "-shm"] { let _ = std::fs::remove_file(format!("{}{s}", p.display())); }
    Katalog::open(p.to_str().unwrap()).unwrap()
}

// The echo as archive.org states it: `wie_archive` in tests/archiv.

/// archive.org for every collection and shelf, each echo as `echo` names it.
fn archive(echo: Echo) -> Handler {
    Box::new(move |a, p| {
        let q = p.get("q").cloned().unwrap_or_default();
        let ids: Vec<String> = (0..3).map(|i| format!("r-{i}")).collect();
        let coll = q.split("collection:").nth(1).and_then(|r| r.split(char::is_whitespace).next()).unwrap_or("").to_string();
        let word = q.split("subject:\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or("jazz").to_string();
        let item = |i: &String| json!({"identifier": i, "title": i, "collection": [coll], "subject": ["78rpm", word], "year": 1920});
        if a.url.starts_with("https://archive.org/advancedsearch.php") {
            let rows: usize = p.get("rows").and_then(|r| r.parse().ok()).unwrap_or(0);
            let page: usize = p.get("page").and_then(|r| r.parse().ok()).unwrap_or(1);
            let docs: Vec<Value> = ids.iter().skip((page - 1) * rows).take(rows).map(item).collect();
            return ok(json!({"responseHeader": {"status": 0, "params": {"query": echo.antwort(&q), "qin": q}},
                             "response": {"numFound": ids.len(), "start": 0, "docs": docs}}));
        }
        if a.url.starts_with("https://archive.org/services/search/v1/scrape") {
            let items: Vec<Value> = ids.iter().map(item).collect();
            return ok(json!({"items": items, "count": ids.len(), "total": ids.len()}));
        }
        // Musopen, Radio Browser and Gutenberg are not archive.org: they fail.
        Ok(Antwort { status: 503, ..Default::default() })
    })
}

struct Netzteil { netz: Netz<Fake, Clock>, log: Rc<RefCell<Vec<Anfrage>>>, clock: Clock }

fn net(h: Handler, start_ms: i64) -> Netzteil {
    let clock = Clock(Rc::new(RefCell::new(start_ms)));
    let log = Rc::new(RefCell::new(vec![]));
    let netz = Netz::new(Fake { clock: clock.clone(), log: log.clone(), handler: Rc::new(RefCell::new(h)) }, clock.clone());
    Netzteil { netz, log, clock }
}

fn asked(log: &Rc<RefCell<Vec<Anfrage>>>) -> Vec<String> {
    log.borrow().iter().filter_map(|a| decode_params(&a.url).into_iter().find(|(k, _)| k == "q").map(|(_, v)| v)).collect()
}

/// A full pass of `quelle` at the time of the log, then a delta three days
/// later; the answer of the delta.
fn voll_dann_delta(name: &str, quelle: &str, echo: Echo) -> (maer_sync_abruf::lauf::Laufbericht, Vec<String>, Katalog) {
    let mut n = net(archive(echo), VOLL_MS);
    let mut k = katalog(&format!("{name}-{quelle}"));
    let v = lauf(&mut n.netz, &mut k, quelle, Art::Voll, &e());
    assert_eq!(v.ausgang, Ok(()), "{quelle}, the full pass: {}", v.zeile());
    n.log.borrow_mut().clear();
    *n.clock.0.borrow_mut() = VOLL_MS + 3 * TAG_MS;
    let d = lauf(&mut n.netz, &mut k, quelle, Art::Delta, &e());
    (d, asked(&n.log), k)
}

// ---------------------------------------------------------------- delta

#[test]
fn d1_the_delta_asks_in_the_form_archive_org_states_back() {
    let (b, qs, _) = voll_dann_delta("d1", "librivox", Echo::WieArchive);
    assert!(!qs.is_empty(), "the delta asked nothing");
    for q in &qs {
        assert_eq!(q, LOG_ZURUECK, "the delta of the log, asked");
    }
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
}

#[test]
fn d2_the_echo_of_archive_org_passes_the_delta_of_all_five_sources() {
    for quelle in ["librivox", "archive-buch", "netlabel", "otr", "schellack"] {
        let (b, qs, _) = voll_dann_delta("d2", quelle, Echo::WieArchive);
        assert_eq!(b.ausgang, Ok(()), "{quelle}: {}", b.zeile());
        for q in qs {
            assert!(q.ends_with("addeddate:[2026-11-27T00\\:00\\:00Z TO *]"), "{quelle}: {q}");
        }
    }
}

#[test]
fn d3_the_comparison_stays_strict_on_the_pair_of_the_log() {
    // The pair of the log differs: the comparison does not learn to read a
    // bound in another form; the query changes, not the comparison.
    assert!(!echo_gleich(LOG_GESTELLT, LOG_ZURUECK));
    assert!(!echo_gleich("addeddate:[2026-11-27T00:00:00Z TO *]", "addeddate:[2026-11-27T00\\:00\\:00Z TO *]"),
            "unmasked colons are another query");
    assert!(echo_gleich(LOG_ZURUECK, LOG_ZURUECK));
}

#[test]
fn d4_an_echo_with_another_day_stays_refused() {
    let (b, _, k) = voll_dann_delta("d4", "librivox", Echo::Ersetzt(&[("2026-11-27T", "2026-11-20T")]));
    assert!(matches!(b.ausgang, Err(LaufFehler::Echo { .. })), "{}", b.zeile());
    assert_eq!(k.last_run("librivox", "delta").unwrap(), None, "a refused delta moved the time of the last run");
}

#[test]
fn d5_a_refused_delta_keeps_the_time_of_the_last_run() {
    // Only the delta comes back foreign (the replacement meets the delta
    // query alone); the full pass before it passes.
    let fremd = Echo::Ersetzt(&[("librivoxaudio AND addeddate", "something-else AND addeddate")]);
    let (b, _, k) = voll_dann_delta("d5a", "librivox", fremd);
    assert!(matches!(b.ausgang, Err(LaufFehler::Echo { .. })), "{}", b.zeile());
    assert_eq!(k.last_run("librivox", "delta").unwrap(), None);
    // The other way round: a delta that passes moves it.
    let (b, _, k) = voll_dann_delta("d5b", "librivox", Echo::WieArchive);
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert!(k.last_run("librivox", "delta").unwrap().is_some());
}

// ---------------------------------------------------------------- message

struct Aufbau { programm: Programm<Fake, Clock>, clock: Clock, handler: Rc<RefCell<Handler>>, path: String }

fn aufbau(name: &str, handler: Handler) -> Aufbau {
    let dir = std::env::temp_dir().join(format!("maer-sync-meldung-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("katalog.db").to_string_lossy().into_owned();
    let clock = Clock(Rc::new(RefCell::new(VOLL_MS)));
    let handler = Rc::new(RefCell::new(handler));
    let netz = Netz::new(Fake { clock: clock.clone(), log: Rc::new(RefCell::new(vec![])), handler: handler.clone() }, clock.clone());
    Aufbau { programm: Programm::new(netz, &path).unwrap(), clock, handler, path }
}

fn status(code: u16) -> Handler {
    Box::new(move |_, _| Ok(Antwort { status: code, ..Default::default() }))
}

/// Run every source that is due, until none is.
fn runde(a: &mut Aufbau) {
    for _ in 0..50 {
        if a.programm.schritt().0.is_none() { return; }
    }
    panic!("the round did not end");
}

fn warte(a: &Aufbau, s: i64) { *a.clock.0.borrow_mut() += s * 1000 + 1000; }

fn von(m: &[Meldung], quelle: &str) -> usize { m.iter().filter(|m| m.quelle == quelle).count() }

#[test]
fn m1_three_refusals_in_a_row_leave_one_message() {
    let mut a = aufbau("drei", status(503));
    runde(&mut a);
    warte(&a, BACKOFF_S[0]);
    runde(&mut a);
    assert_eq!(a.programm.meldungen(), vec![], "a message after two refusals");
    warte(&a, BACKOFF_S[1]);
    runde(&mut a);
    let m = a.programm.meldungen();
    for quelle in maer_sync_abruf::programm::QUELLEN {
        assert_eq!(von(&m, quelle), 1, "{quelle}: {m:?}");
    }
    // A fourth refusal leaves none: one message until a run succeeds.
    warte(&a, BACKOFF_S[2]);
    runde(&mut a);
    assert_eq!(a.programm.meldungen(), vec![]);
}

#[test]
fn m2_a_run_that_succeeds_starts_the_count_again() {
    let mut a = aufbau("zurueck", status(503));
    for s in [0, BACKOFF_S[0], BACKOFF_S[1]] { warte(&a, s); runde(&mut a); }
    assert_eq!(von(&a.programm.meldungen(), "librivox"), 1);
    *a.handler.borrow_mut() = archive(Echo::WieArchive);
    warte(&a, BACKOFF_S[2]);
    runde(&mut a);
    // Two refusals after the success leave nothing, the third one message.
    *a.handler.borrow_mut() = status(503);
    warte(&a, 86_400);
    runde(&mut a);
    warte(&a, BACKOFF_S[0]);
    runde(&mut a);
    assert_eq!(von(&a.programm.meldungen(), "librivox"), 0);
    warte(&a, BACKOFF_S[1]);
    runde(&mut a);
    assert_eq!(von(&a.programm.meldungen(), "librivox"), 1);
}

#[test]
fn m3_a_refusal_24_hours_after_the_first_leaves_one_message() {
    // `Retry-After` of a day: two refusals a day apart.
    let mut a = aufbau("tag", Box::new(|_, _| Ok(Antwort { status: 429, retry_after_s: Some(90_000), ..Default::default() })));
    runde(&mut a);
    assert_eq!(a.programm.meldungen(), vec![]);
    warte(&a, 90_000);
    runde(&mut a);
    assert_eq!(von(&a.programm.meldungen(), "librivox"), 1);
}

#[test]
fn m8_the_day_counts_from_the_first_refusal_and_to_the_second() {
    for (warten, meldungen) in [(86_398, 0), (86_400, 1)] {
        let mut a = aufbau(&format!("tag-{warten}"), Box::new(move |_, _| Ok(Antwort { status: 429, retry_after_s: Some(warten), ..Default::default() })));
        // One source alone, so that no other moves the clock.
        let mut k = Katalog::open(&a.path).unwrap();
        for q in maer_sync_abruf::programm::QUELLEN.iter().filter(|q| **q != "otr") {
            k.set_last_run(q, "voll", VOLL_MS / 1000 + 86_400).unwrap();
        }
        k.close_clean().unwrap();
        let netz = Netz::new(Fake { clock: a.clock.clone(), log: Rc::new(RefCell::new(vec![])), handler: a.handler.clone() }, a.clock.clone());
        a.programm = Programm::new(netz, &a.path).unwrap();
        a.programm.schritt();
        *a.clock.0.borrow_mut() += warten as i64 * 1000;
        assert!(a.programm.schritt().0.is_some(), "{warten}: due after its wait");
        assert_eq!(a.programm.meldungen().len(), meldungen, "{warten}");
        assert!(a.programm.meldungen().is_empty(), "a message is handed over once");
    }
}

#[test]
fn m9_a_busy_catalog_neither_counts_nor_ends_a_row() {
    let mut a = aufbau("belegt-reihe", status(503));
    runde(&mut a);
    warte(&a, BACKOFF_S[0]);
    runde(&mut a);
    warte(&a, BACKOFF_S[1]);
    let sperre = Katalog::laufsperre(&a.path).unwrap();
    assert_eq!(a.programm.schritt().0.unwrap().ausgang, Err(LaufFehler::Belegt));
    drop(sperre);
    warte(&a, 60);
    runde(&mut a);
    assert_eq!(a.programm.meldungen().len(), 8, "the third refusal of each source");
}

#[test]
fn m4_the_message_names_source_and_reason_and_no_address_with_access() {
    let mut a = aufbau("text", Box::new(|_, _| Err(HolFehler::Verbindung("https://nutzer:geheim@archive.org/x".into()))));
    for s in [0, BACKOFF_S[0], BACKOFF_S[1]] { warte(&a, s); runde(&mut a); }
    let m = a.programm.meldungen();
    let l = m.iter().find(|m| m.quelle == "librivox").expect("a message for librivox");
    let t = l.text();
    assert!(t.contains("librivox"), "{t}");
    assert!(t.contains("Verbindung"), "{t}");
    assert!(!t.contains("geheim") && !t.contains("nutzer"), "an address with access in the message: {t}");
}

#[test]
fn m6_a_redirect_with_access_reaches_the_message_without_it() {
    // A `Location` to plain http with user and password: the holer refuses
    // it as UnsichereWeiterleitung(<the address>), which goes into the reason.
    let mut a = aufbau("ort", Box::new(|_, _| Ok(Antwort {
        status: 302, location: Some("http://nutzer:geheim@archive.org/x".into()), ..Default::default()
    })));
    for s in [0, BACKOFF_S[0], BACKOFF_S[1]] { warte(&a, s); runde(&mut a); }
    let m = a.programm.meldungen();
    let l = m.iter().find(|m| m.quelle == "librivox").expect("a message for librivox");
    let t = l.text();
    assert!(t.contains("UnsichereWeiterleitung"), "{t}");
    assert!(t.contains("archive.org/x"), "{t}");
    assert!(!t.contains("geheim") && !t.contains("nutzer"), "an address with access in the message: {t}");
}

#[test]
fn m7_the_message_carries_no_text_of_a_foreign_echo() {
    let mut a = aufbau("echo", archive(Echo::Ersetzt(&[("librivoxaudio", "something-else")])));
    for s in [0, BACKOFF_S[0], BACKOFF_S[1]] { warte(&a, s); runde(&mut a); }
    let m = a.programm.meldungen();
    let t = m.iter().find(|m| m.quelle == "librivox").expect("a message for librivox").text();
    assert!(t.contains("Echo") && t.contains("collection:librivoxaudio"), "{t}");
    assert!(!t.contains("something-else"), "{t}");
}

#[test]
fn m5_a_busy_catalog_counts_no_refusal() {
    let mut a = aufbau("belegt", archive(Echo::WieArchive));
    runde(&mut a);
    let _sperre = Katalog::laufsperre(&a.path).unwrap();
    *a.handler.borrow_mut() = status(503);
    warte(&a, 86_400);
    let (b, _) = a.programm.schritt();
    assert_eq!(b.expect("a source is due").ausgang, Err(LaufFehler::Belegt));
    for _ in 0..5 { warte(&a, 86_400); runde(&mut a); }
    assert_eq!(a.programm.meldungen(), vec![], "a busy catalog was counted as a refusal");
}

#[test]
#[should_panic(expected = "Echo::Ersetzt without a replacement")]
fn e_an_echo_with_no_replacement_is_refused() {
    // An empty list would be one more name for Echo::WieArchive.
    Echo::Ersetzt(&[]).antwort("collection:librivoxaudio");
}
