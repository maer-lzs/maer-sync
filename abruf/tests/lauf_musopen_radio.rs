// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Runs of Musopen and Radio Browser against a fake network: counting,
//! paging, the client name, maxlag, the server list, and that a delta of
//! these two sources is a full pass. The fake panics on any address it does
//! not know, a station's own address among them.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use maer_sync::katalog::{Katalog, MAX_PAGE};
use maer_sync_abruf::lauf::{lauf, Einstellungen, LaufFehler};
use maer_sync_abruf::netz::{gewichtigster, Anfrage, Antwort, HolFehler, Holer, Netz, Uhr, USER_AGENT};
use maer_sync_abruf::plan::Art;
use serde_json::{json, Value};

mod adresse;
use adresse::decode_params;

type Handler = Box<dyn FnMut(&Anfrage, &BTreeMap<String, String>) -> Result<Antwort, HolFehler>>;

#[derive(Clone)]
struct Clock(Rc<RefCell<i64>>);
impl Uhr for Clock {
    fn jetzt_ms(&self) -> i64 { *self.0.borrow() }
    fn schlafe_ms(&mut self, ms: i64) { *self.0.borrow_mut() += ms.max(0); }
}

struct Fake { clock: Clock, log: Rc<RefCell<Vec<Anfrage>>>, handler: Handler }
impl Holer for Fake {
    fn hole(&mut self, a: &Anfrage) -> Result<Antwort, HolFehler> {
        self.log.borrow_mut().push(a.clone());
        *self.clock.0.borrow_mut() += 50;
        let p: BTreeMap<String, String> = decode_params(&a.url).into_iter().collect();
        (self.handler)(a, &p)
    }
}

fn net(h: Handler) -> (Netz<Fake, Clock>, Rc<RefCell<Vec<Anfrage>>>) {
    let clock = Clock(Rc::new(RefCell::new(1_764_000_000_000)));
    let log = Rc::new(RefCell::new(vec![]));
    (Netz::new(Fake { clock: clock.clone(), log: log.clone(), handler: h }, clock), log)
}

fn ok(v: Value) -> Result<Antwort, HolFehler> {
    Ok(Antwort { status: 200, koerper: v.to_string().into_bytes(), ..Default::default() })
}

fn katalog(name: &str) -> Katalog {
    let p = std::env::temp_dir().join(format!("maer-sync-mr-{name}-{}", std::process::id()));
    for s in ["", "-wal", "-shm"] { let _ = std::fs::remove_file(format!("{}{s}", p.display())); }
    Katalog::open(p.to_str().unwrap()).unwrap()
}

fn e(rows: usize) -> Einstellungen { Einstellungen { scrape_count: 10_000, adv_rows: rows, kalenderjahr: 2026 } }

fn live(k: &Katalog, q: &str) -> Vec<String> {
    k.full(q, None, MAX_PAGE).unwrap().zeilen.into_iter().map(|s| s.row.id).collect()
}

// ---------------------------------------------------------------- Musopen

fn file(id: i64) -> Value {
    json!({"pageid": id, "ns": 6, "title": format!("File:Composer - Work - {}. Part.ogg", id % 5 + 1),
           "videoinfo": [{"url": format!("https://upload.wikimedia.org/x/{id}.ogg"), "mime": "application/ogg",
                          "derivatives": [{"src": format!("https://upload.wikimedia.org/t/{id}.ogg.mp3"), "type": "audio/mpeg", "transcodekey": "mp3"}],
                          "extmetadata": {"License": {"value": "pd"}, "LicenseShortName": {"value": "Public domain"}}}]})
}

/// Two categories; `said` overrides the count of a category.
fn commons(cats: BTreeMap<&'static str, Vec<i64>>, said: BTreeMap<&'static str, usize>) -> Handler {
    Box::new(move |a, p| {
        assert!(a.url.starts_with("https://commons.wikimedia.org/w/api.php"), "the fake does not know {}", a.url);
        if p.get("prop").map(String::as_str) == Some("categoryinfo") {
            let t = p["titles"].clone();
            let n = said.get(t.as_str()).copied().unwrap_or_else(|| cats[t.as_str()].len());
            return ok(json!({"query": {"pages": [{"title": t, "categoryinfo": {"files": n}}]}}));
        }
        let t = p["gcmtitle"].clone();
        let all = &cats[t.as_str()];
        let start: usize = p.get("gcmcontinue").map(|c| c.parse().unwrap()).unwrap_or(0);
        let limit: usize = p["gcmlimit"].parse().unwrap();
        let pages: Vec<Value> = all.iter().skip(start).take(limit).map(|i| file(*i)).collect();
        let mut v = json!({"query": {"pages": pages}});
        if start + limit < all.len() { v["continue"] = json!({"gcmcontinue": (start + limit).to_string()}); }
        ok(v)
    })
}

fn two() -> BTreeMap<&'static str, Vec<i64>> {
    let mut m = BTreeMap::new();
    m.insert("Category:Musopen", vec![1, 2, 3, 4, 5, 6, 7]);
    m.insert("Category:Set Chopin Free", vec![7, 8]);
    m
}

#[test]
fn musopen_reads_both_categories_once_each_file() {
    let (mut n, _) = net(commons(two(), BTreeMap::new()));
    let mut k = katalog("mus-both");
    let b = lauf(&mut n, &mut k, "musopen", Art::Voll, &e(3));
    assert_eq!(b.ausgang, Ok(()));
    assert_eq!(live(&k, "musopen").len(), 8, "file 7 stands in both categories and is one row");
}

#[test]
fn musopen_a_short_category_writes_nothing() {
    let mut said = BTreeMap::new();
    said.insert("Category:Musopen", 9);
    let (mut n, _) = net(commons(two(), said));
    let mut k = katalog("mus-short");
    let b = lauf(&mut n, &mut k, "musopen", Art::Voll, &e(3));
    assert_eq!(b.ausgang, Err(LaufFehler::Zaehlung { erwartet: 9, gelesen: 7, eindeutig: 7, toleranz: 0 }));
    assert_eq!(k.version("musopen").unwrap(), 0);
}

#[test]
fn musopen_every_request_names_the_client_and_asks_maxlag() {
    let (mut n, log) = net(commons(two(), BTreeMap::new()));
    let mut k = katalog("mus-ua");
    lauf(&mut n, &mut k, "musopen", Art::Voll, &e(3));
    assert!(log.borrow().len() >= 6);
    for a in log.borrow().iter() {
        assert_eq!(a.user_agent, USER_AGENT);
        let p: BTreeMap<String, String> = decode_params(&a.url).into_iter().collect();
        assert_eq!(p.get("maxlag").map(String::as_str), Some("5"), "{}", a.url);
        assert_eq!(p.get("format").map(String::as_str), Some("json"));
        if p.get("generator").map(String::as_str) == Some("categorymembers") {
            // The same fields as the app asks (iOS `MusopenCatalog.fileFields`).
            assert_eq!(p.get("prop").map(String::as_str), Some("videoinfo"));
            assert_eq!(p.get("viprop").map(String::as_str), Some("url|size|mime|derivatives|extmetadata"), "{}", a.url);
        }
    }
}

#[test]
fn musopen_maxlag_postpones_the_run() {
    let h: Handler = Box::new(|_, _| ok(json!({"error": {"code": "maxlag", "info": "lagged", "lag": 12}})));
    let (mut n, _) = net(h);
    let mut k = katalog("mus-lag");
    let b = lauf(&mut n, &mut k, "musopen", Art::Voll, &e(3));
    assert_eq!(b.ausgang, Err(LaufFehler::Holen(HolFehler::SpaeterWieder(12))));
}

#[test]
fn a_delta_of_musopen_is_a_full_pass() {
    let mut k = katalog("mus-delta");
    let (mut n, _) = net(commons(two(), BTreeMap::new()));
    assert_eq!(lauf(&mut n, &mut k, "musopen", Art::Voll, &e(3)).ausgang, Ok(()));
    let mut fewer = two();
    fewer.get_mut("Category:Musopen").unwrap().retain(|i| *i != 2);
    let (mut n, log) = net(commons(fewer, BTreeMap::new()));
    assert_eq!(lauf(&mut n, &mut k, "musopen", Art::Delta, &e(3)).ausgang, Ok(()));
    assert!(log.borrow().iter().any(|a| a.url.contains("categoryinfo")), "the delta did not count like a full pass");
    assert_eq!(live(&k, "musopen").len(), 7, "a file gone from Commons stays live after a delta");
}

// ---------------------------------------------------------------- Radio Browser

fn station(i: usize) -> Value {
    json!({"stationuuid": format!("00000000-0000-0000-0000-{i:012}"), "name": format!("Station {i}"), "url": format!("http://stream.example/{i}"),
           "url_resolved": format!("http://stream.example/{i}"), "favicon": "", "homepage": "", "countrycode": "DE", "tags": "jazz",
           "bitrate": 128, "codec": "MP3", "votes": 3, "languagecodes": "de", "state": "", "clickcount": 1, "lastcheckok": 1})
}

/// The servers that resolve (measured 26.11.2026: `de1` and `all`, one
/// machine; `at1` and `nl1` no longer resolve).
const RESOLVING: [&str; 2] = ["de1.", "all."];

/// A Radio Browser server; `down` servers fail, a name outside `RESOLVING`
/// does not resolve. Its statistics as the real
/// API states them: `stations` counts the stations that are not broken,
/// exactly what the pages with `hidebroken=true` list, and `stations_broken`
/// the others (de1, 25.11.2026: 53 393 listed, 53 393 stations, 330 broken).
fn radio_api(stations: Rc<RefCell<Vec<Value>>>, stats: Rc<RefCell<(usize, usize)>>, down: Vec<&'static str>) -> Handler {
    Box::new(move |a, p| {
        let host = a.url.split('/').nth(2).unwrap_or("").to_string();
        assert!(host.ends_with(".api.radio-browser.info"), "the fake does not know {} (a station address?)", a.url);
        if !RESOLVING.iter().any(|d| host.starts_with(d)) { return Err(HolFehler::WirtUnbekannt); }
        if down.iter().any(|d| host.starts_with(d)) { return Err(HolFehler::Verbindung("down".into())); }
        if a.url.contains("/json/stats") {
            let (s, b) = *stats.borrow();
            return ok(json!({"stations": s, "stations_broken": b, "status": "OK"}));
        }
        assert!(a.url.contains("/json/stations?"), "{}", a.url);
        assert_eq!(p.get("hidebroken").map(String::as_str), Some("true"));
        let offset: usize = p["offset"].parse().unwrap();
        let limit: usize = p["limit"].parse().unwrap();
        ok(Value::Array(stations.borrow().iter().skip(offset).take(limit).cloned().collect()))
    })
}

#[test]
fn radio_pages_to_the_end_and_counts() {
    let st = Rc::new(RefCell::new((0..7).map(station).collect::<Vec<_>>()));
    let (mut n, log) = net(radio_api(st, Rc::new(RefCell::new((7, 330))), vec![]));
    let mut k = katalog("radio-pages");
    let b = lauf(&mut n, &mut k, "radio", Art::Voll, &e(3));
    assert_eq!(b.ausgang, Ok(()));
    assert_eq!(live(&k, "radio").len(), 7);
    let pages = log.borrow().iter().filter(|a| a.url.contains("/json/stations?")).count();
    assert_eq!(pages, 3, "pages of 3: 3, 3, 1");
    for a in log.borrow().iter() {
        assert_eq!(a.user_agent, USER_AGENT);
        assert!(a.url.starts_with("https://"));
    }
}

#[test]
fn radio_a_count_that_does_not_match_writes_nothing() {
    let st = Rc::new(RefCell::new((0..7).map(station).collect::<Vec<_>>()));
    let (mut n, _) = net(radio_api(st, Rc::new(RefCell::new((9, 1))), vec![]));
    let mut k = katalog("radio-count");
    let b = lauf(&mut n, &mut k, "radio", Art::Voll, &e(3));
    assert!(matches!(b.ausgang, Err(LaufFehler::Zaehlung { .. })), "{:?}", b.ausgang);
    assert_eq!(k.version("radio").unwrap(), 0);
}

#[test]
fn radio_a_uuid_on_two_pages_repeats_then_refuses() {
    // A station that moves between pages while paging: same uuid on page 1 and 2.
    let mut v: Vec<Value> = (0..6).map(station).collect();
    v[3] = station(2);
    let st = Rc::new(RefCell::new(v));
    let (mut n, log) = net(radio_api(st, Rc::new(RefCell::new((6, 0))), vec![]));
    let mut k = katalog("radio-twice");
    let b = lauf(&mut n, &mut k, "radio", Art::Voll, &e(3));
    assert_eq!(b.ausgang, Err(LaufFehler::Zaehlung { erwartet: 6, gelesen: 6, eindeutig: 5, toleranz: 0 }));
    let passes = log.borrow().iter().filter(|a| a.url.contains("offset=0")).count();
    assert_eq!(passes, 2, "the pass was not repeated once");
    assert_eq!(k.version("radio").unwrap(), 0);
}

#[test]
fn radio_falls_back_to_the_next_server_of_the_list() {
    let st = Rc::new(RefCell::new((0..2).map(station).collect::<Vec<_>>()));
    let (mut n, log) = net(radio_api(st, Rc::new(RefCell::new((2, 0))), vec!["de1."]));
    let mut k = katalog("radio-next");
    assert_eq!(lauf(&mut n, &mut k, "radio", Art::Voll, &e(3)).ausgang, Ok(()));
    let hosts: Vec<String> = log.borrow().iter().map(|a| a.url.split('/').nth(2).unwrap().to_string()).collect();
    assert_eq!(hosts[0], "de1.api.radio-browser.info");
    assert!(hosts[1..].iter().all(|h| h == "all.api.radio-browser.info"), "{hosts:?}");
}

#[test]
fn radio_the_line_names_the_server_a_run_went_past() {
    let st = Rc::new(RefCell::new((0..2).map(station).collect::<Vec<_>>()));
    let stats = Rc::new(RefCell::new((2, 0)));
    let (mut n, _) = net(radio_api(st.clone(), stats.clone(), vec!["de1."]));
    let b = lauf(&mut n, &mut katalog("radio-past"), "radio", Art::Voll, &e(3));
    assert_eq!(b.ausgang, Ok(()));
    assert!(b.zeile().contains(" uebergangen=de1.api.radio-browser.info:Verbindung"), "{}", b.zeile());
    // None left out, none named; all of them failed, all named.
    let (mut n, _) = net(radio_api(st.clone(), stats.clone(), vec![]));
    let b = lauf(&mut n, &mut katalog("radio-past-none"), "radio", Art::Voll, &e(3));
    assert!(!b.zeile().contains("uebergangen"), "{}", b.zeile());
    let (mut n, _) = net(radio_api(st, stats, vec!["de1.", "all."]));
    let b = lauf(&mut n, &mut katalog("radio-past-all"), "radio", Art::Voll, &e(3));
    assert!(b.zeile().contains(" uebergangen=de1.api.radio-browser.info:Verbindung,all.api.radio-browser.info:Verbindung"), "{}", b.zeile());
}

#[test]
fn radio_a_later_is_not_carried_to_the_next_name_of_the_machine() {
    for (name, status, s, grund) in [("429-s", 429, Some(600), HolFehler::SpaeterWieder(600)),
                                     ("503-s", 503, Some(600), HolFehler::SpaeterWieder(600)),
                                     ("429", 429, None, HolFehler::Status(429))] {
        let (mut n, log) = net(Box::new(move |_, _| Ok(Antwort { status, retry_after_s: s, ..Default::default() })));
        let b = lauf(&mut n, &mut katalog(&format!("radio-{name}")), "radio", Art::Voll, &e(3));
        assert_eq!(b.ausgang, Err(LaufFehler::Holen(grund)), "{name}: {}", b.zeile());
        assert_eq!(log.borrow().len(), 1, "{name}: asked again under another name");
    }
}

#[test]
fn the_weightiest_error_counts() {
    // As the app (`RadioBrowserClient.weightiest`, SourceOutageTests): a
    // server that answered says most, one that timed out or refused more
    // than a host not found; on a tie the first of the list.
    use HolFehler::*;
    let fall: [(Vec<HolFehler>, HolFehler); 5] = [
        (vec![Status(503), WirtUnbekannt], Status(503)),
        (vec![WirtUnbekannt, Zeit], Zeit),
        (vec![Zeit, Status(503)], Status(503)),
        (vec![Status(500), Status(502)], Status(500)),
        (vec![Verbindung("refused".into()), Zeit], Verbindung("refused".into())),
    ];
    for (fehler, erwartet) in fall {
        assert_eq!(gewichtigster(fehler.clone()), erwartet, "{fehler:?}");
    }
}

#[test]
fn radio_reports_the_weightiest_error() {
    // de1 runs out of time, the fallback does not resolve: the line names
    // the time, not the missing name of the fallback.
    let handler: Handler = Box::new(|a, _| {
        let host = a.url.split('/').nth(2).unwrap_or("").to_string();
        if host.starts_with("de1.") { return Err(HolFehler::Zeit); }
        Err(HolFehler::WirtUnbekannt)
    });
    let (mut n, _) = net(handler);
    let mut k = katalog("radio-weightiest");
    let b = lauf(&mut n, &mut k, "radio", Art::Voll, &e(3));
    assert_eq!(b.ausgang, Err(LaufFehler::Holen(HolFehler::Zeit)), "{}", b.zeile());
}

/// When every server of the list fails, the run is refused and the stations
/// of the last good run stay as they were.
#[test]
fn radio_all_servers_fail_and_the_catalog_stays() {
    let st = Rc::new(RefCell::new((0..3).map(station).collect::<Vec<_>>()));
    let stats = Rc::new(RefCell::new((3, 0)));
    let (mut n, _) = net(radio_api(st.clone(), stats.clone(), vec![]));
    let mut k = katalog("radio-all-down");
    assert_eq!(lauf(&mut n, &mut k, "radio", Art::Voll, &e(3)).ausgang, Ok(()));
    let (mut down, log) = net(radio_api(st, stats, vec!["de1.", "all."]));
    let b = lauf(&mut down, &mut k, "radio", Art::Voll, &e(3));
    assert!(matches!(b.ausgang, Err(LaufFehler::Holen(_))), "{:?}", b.ausgang);
    let hosts: Vec<String> = log.borrow().iter().map(|a| a.url.split('/').nth(2).unwrap().to_string()).collect();
    // The servers of the app, in its order (iOS `RadioBrowserClient.mirrors`).
    assert_eq!(hosts, ["de1.api.radio-browser.info", "all.api.radio-browser.info"]);
    assert_eq!(k.version("radio").unwrap(), 1, "a refused run wrote");
    assert_eq!(live(&k, "radio").len(), 3, "the stations of the last run are gone");
}

#[test]
fn a_delta_of_radio_is_a_full_pass() {
    let st = Rc::new(RefCell::new((0..4).map(station).collect::<Vec<_>>()));
    let stats = Rc::new(RefCell::new((4, 0)));
    let (mut n, _) = net(radio_api(st.clone(), stats.clone(), vec![]));
    let mut k = katalog("radio-delta");
    assert_eq!(lauf(&mut n, &mut k, "radio", Art::Voll, &e(3)).ausgang, Ok(()));
    st.borrow_mut().remove(1);
    *stats.borrow_mut() = (3, 0);
    assert_eq!(lauf(&mut n, &mut k, "radio", Art::Delta, &e(3)).ausgang, Ok(()));
    assert_eq!(live(&k, "radio").len(), 3, "a station gone stays live after a delta");
}

// ---------------------------------------------------------------- pages without end

/// Hands each request to `h` until 200 were made, then times them all out:
/// a loop without a cap ends here, with the fake's time-out instead of a
/// reason of its own.
fn braked(h: Handler) -> Handler { braked_after(200, h) }

fn braked_after(requests: usize, mut h: Handler) -> Handler {
    let mut n = 0;
    Box::new(move |a, p| {
        n += 1;
        if n > requests { return Err(HolFehler::Zeit); }
        h(a, p)
    })
}

fn category(p: &BTreeMap<String, String>, files: usize) -> Option<Result<Antwort, HolFehler>> {
    (p.get("prop").map(String::as_str) == Some("categoryinfo"))
        .then(|| ok(json!({"query": {"pages": [{"title": p["titles"], "categoryinfo": {"files": files}}]}})))
}

#[test]
fn musopen_the_same_cursor_twice_stops() {
    // Every page answers with the first two files and the same cursor.
    let h: Handler = Box::new(|_, p| {
        if let Some(a) = category(p, 4) { return a; }
        ok(json!({"query": {"pages": [file(1), file(2)]}, "continue": {"gcmcontinue": "2"}}))
    });
    let (mut n, log) = net(braked(h));
    let mut k = katalog("mus-same-cursor");
    let b = lauf(&mut n, &mut k, "musopen", Art::Voll, &e(2));
    assert!(matches!(b.ausgang, Err(LaufFehler::Seiten(_))), "{}", b.zeile());
    assert!(log.borrow().len() <= 3, "{} requests", log.borrow().len());
    assert_eq!(k.version("musopen").unwrap(), 0);
}

#[test]
fn musopen_more_seen_than_files_stops() {
    // The category says 2; every page brings one new file and a new cursor.
    let h: Handler = Box::new(|_, p| {
        if let Some(a) = category(p, 2) { return a; }
        let c: i64 = p.get("gcmcontinue").map(|c| c.parse().unwrap()).unwrap_or(0);
        ok(json!({"query": {"pages": [file(c + 1)]}, "continue": {"gcmcontinue": (c + 1).to_string()}}))
    });
    let (mut n, log) = net(braked(h));
    let mut k = katalog("mus-more-seen");
    let b = lauf(&mut n, &mut k, "musopen", Art::Voll, &e(1));
    assert!(matches!(b.ausgang, Err(LaufFehler::Zaehlung { erwartet: 2, gelesen: 3, toleranz: 0, .. })), "{}", b.zeile());
    assert!(log.borrow().len() <= 4, "{} requests", log.borrow().len());
    assert_eq!(k.version("musopen").unwrap(), 0);
}

#[test]
fn radio_a_server_that_ignores_offset_stops() {
    // The statistics say 7; every page is the same full page of 3.
    let h: Handler = Box::new(|a, _| {
        if a.url.contains("/json/stats") { return ok(json!({"stations": 7, "stations_broken": 0, "status": "OK"})); }
        ok(Value::Array((0..3).map(station).collect()))
    });
    let (mut n, log) = net(braked(h));
    let mut k = katalog("radio-no-offset");
    let b = lauf(&mut n, &mut k, "radio", Art::Voll, &e(3));
    assert!(matches!(b.ausgang, Err(LaufFehler::Seiten(_))), "{}", b.zeile());
    let pages = log.borrow().iter().filter(|a| a.url.contains("/json/stations?")).count();
    assert_eq!(pages, 6, "a cap of 3 pages for 7 stations plus 2, and the one above it");
    assert_eq!(k.version("radio").unwrap(), 0);
}

#[test]
fn radio_pages_beyond_the_count_stop() {
    // The statistics say 3; the pages bring new stations without end.
    let h: Handler = Box::new(|a, p| {
        if a.url.contains("/json/stats") { return ok(json!({"stations": 3, "stations_broken": 0, "status": "OK"})); }
        let offset: usize = p["offset"].parse().unwrap();
        ok(Value::Array((offset..offset + 3).map(station).collect()))
    });
    let (mut n, log) = net(braked(h));
    let mut k = katalog("radio-beyond");
    let b = lauf(&mut n, &mut k, "radio", Art::Voll, &e(3));
    assert!(matches!(b.ausgang, Err(LaufFehler::Seiten(_))), "{}", b.zeile());
    let pages = log.borrow().iter().filter(|a| a.url.contains("/json/stations?")).count();
    assert_eq!(pages, 4, "a cap of 1 page plus 2, and the one above it");
    assert_eq!(k.version("radio").unwrap(), 0);
}

#[test]
fn the_pages_within_the_cap_still_pass() {
    // First of the four: exactly as many pages as the count needs, and a
    // last empty one, pass on both sources.
    let st = Rc::new(RefCell::new((0..6).map(station).collect::<Vec<_>>()));
    let (mut n, log) = net(radio_api(st, Rc::new(RefCell::new((6, 0))), vec![]));
    let mut k = katalog("radio-cap-ok");
    let b = lauf(&mut n, &mut k, "radio", Art::Voll, &e(3));
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert_eq!(log.borrow().iter().filter(|a| a.url.contains("/json/stations?")).count(), 3, "3, 3, 0");
    let mut m = BTreeMap::new();
    m.insert("Category:Musopen", (1..=6).collect::<Vec<i64>>());
    m.insert("Category:Set Chopin Free", vec![7]);
    let (mut n, _) = net(commons(m, BTreeMap::new()));
    let mut k = katalog("mus-cap-ok");
    let b = lauf(&mut n, &mut k, "musopen", Art::Voll, &e(3));
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    assert_eq!(live(&k, "musopen").len(), 7);
}
#[test]
fn musopen_pages_without_end_stop() {
    // The category says 2; every page is empty and names a new cursor, so no
    // cursor comes back and nothing is counted. Only the cap ends it.
    let h: Handler = Box::new(|_, p| {
        if let Some(a) = category(p, 2) { return a; }
        let c: i64 = p.get("gcmcontinue").map(|c| c.parse().unwrap()).unwrap_or(0);
        ok(json!({"query": {"pages": []}, "continue": {"gcmcontinue": (c + 1).to_string()}}))
    });
    let (mut n, log) = net(braked(h));
    let mut k = katalog("mus-no-end");
    let b = lauf(&mut n, &mut k, "musopen", Art::Voll, &e(1));
    assert!(matches!(b.ausgang, Err(LaufFehler::Seiten(_))), "{}", b.zeile());
    // One count, then the cap of 2 / 1 + 2 = 4 pages and the one beyond it.
    assert_eq!(log.borrow().len(), 6);
    assert_eq!(k.version("musopen").unwrap(), 0);
}

#[test]
fn a_count_the_source_makes_up_does_not_lift_the_cap() {
    let riesig = 1usize << 62;
    let h: Handler = Box::new(move |_, p| {
        if let Some(a) = category(p, riesig) { return a; }
        let c: i64 = p.get("gcmcontinue").map(|c| c.parse().unwrap()).unwrap_or(0);
        ok(json!({"query": {"pages": []}, "continue": {"gcmcontinue": (c + 1).to_string()}}))
    });
    let (mut n, log) = net(braked_after(3_000, h));
    let b = lauf(&mut n, &mut katalog("mus-huge"), "musopen", Art::Voll, &e(1));
    assert!(matches!(b.ausgang, Err(LaufFehler::Seiten(_))), "{}", b.zeile());
    assert_eq!(log.borrow().len(), 1 + 1_001);
    let h: Handler = Box::new(move |a, p| {
        if a.url.contains("/json/stats") { return ok(json!({"stations": riesig, "stations_broken": 0, "status": "OK"})); }
        ok(json!([station(p["offset"].parse().unwrap())]))
    });
    let (mut n, log) = net(braked_after(3_000, h));
    let b = lauf(&mut n, &mut katalog("radio-huge"), "radio", Art::Voll, &e(1));
    assert!(matches!(b.ausgang, Err(LaufFehler::Seiten(_))), "{}", b.zeile());
    assert_eq!(log.borrow().len(), 1 + 1_001);
}

#[test]
fn musopen_a_page_cut_short_is_refused_and_deletes_nothing() {
    // Commons may end an answer before the files of the page have their
    // `videoinfo`; it then names where to go on, but no next page. A file
    // without it looks like one that is no sound.
    let mut k = katalog("mus-cut");
    let (mut n, _) = net(commons(two(), BTreeMap::new()));
    assert_eq!(lauf(&mut n, &mut k, "musopen", Art::Voll, &e(50)).ausgang, Ok(()));
    let mut inner = commons(two(), BTreeMap::new());
    let (mut n, _) = net(Box::new(move |a, p| {
        let r = inner(a, p)?;
        if p.get("gcmtitle").map(String::as_str) != Some("Category:Musopen") { return Ok(r); }
        let mut v: Value = serde_json::from_slice(&r.koerper).unwrap();
        v["query"]["pages"][6].as_object_mut().unwrap().remove("videoinfo");
        v["query"]["pages"][5].as_object_mut().unwrap().remove("videoinfo");
        v["continue"] = json!({"vicontinue": "6|x", "continue": "||"});
        ok(v)
    }));
    let b = lauf(&mut n, &mut k, "musopen", Art::Voll, &e(50));
    assert!(matches!(b.ausgang, Err(LaufFehler::Lesen(_))), "{}", b.zeile());
    assert_eq!(live(&k, "musopen").len(), 8, "a file the answer had not finished is gone");
}

#[test]
fn the_line_of_a_cursor_that_came_back_carries_no_text_of_the_answer() {
    let cursor = "file|4d555349434f50454e2d61-cursor-text|17";
    let h: Handler = Box::new(move |_, p| {
        if let Some(a) = category(p, 4) { return a; }
        ok(json!({"query": {"pages": [file(1), file(2)]}, "continue": {"gcmcontinue": cursor}}))
    });
    let (mut n, _) = net(braked(h));
    let mut k = katalog("mus-line");
    let b = lauf(&mut n, &mut k, "musopen", Art::Voll, &e(2));
    assert!(matches!(b.ausgang, Err(LaufFehler::Seiten(_))), "{}", b.zeile());
    assert!(!b.zeile().contains("cursor-text"), "the line carries the cursor: {}", b.zeile());
}

// ---------------------------------------------------------------- the popularity step

#[test]
fn radio_steps_follow_the_votes_not_the_clicks() {
    let list: Vec<Value> = (0..10).map(|i| {
        let mut s = station(i);
        s["votes"] = json!(100 - i as i64);
        s["clickcount"] = json!(i as i64);
        s
    }).collect();
    let n = list.len();
    let (mut net, _) = net(radio_api(Rc::new(RefCell::new(list)), Rc::new(RefCell::new((n, 0))), vec![]));
    let mut k = katalog("radio-stufe");
    let b = lauf(&mut net, &mut k, "radio", Art::Voll, &e(100));
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    for s in k.full("radio", None, MAX_PAGE).unwrap().zeilen {
        let i: i64 = s.row.id.rsplit('-').next().unwrap().parse().unwrap();
        assert_eq!(s.row.beliebt_stufe, Some(1 + i), "{}", s.row.id);
    }
}

#[test]
fn musopen_rows_have_no_step() {
    let (mut n, _) = net(commons(two(), BTreeMap::new()));
    let mut k = katalog("mus-stufe");
    let b = lauf(&mut n, &mut k, "musopen", Art::Voll, &e(10_000));
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    let rows = k.full("musopen", None, MAX_PAGE).unwrap().zeilen;
    assert!(!rows.is_empty());
    assert!(rows.iter().all(|s| s.row.beliebt_stufe.is_none()));
}

// ---------------------------------------------------------------- gathering the numbers

#[test]
fn radio_gathers_the_votes_of_every_page() {
    // Seven stations on three pages of three; the votes fall with the number.
    let list: Vec<Value> = (0..7).map(|i| {
        let mut s = station(i);
        s["votes"] = json!(100 - i as i64);
        s
    }).collect();
    let (mut net, log) = net(radio_api(Rc::new(RefCell::new(list)), Rc::new(RefCell::new((7, 0))), vec![]));
    let mut k = katalog("radio-sammeln");
    let b = lauf(&mut net, &mut k, "radio", Art::Voll, &e(3));
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
    let pages = log.borrow().iter().filter(|a| a.url.contains("/json/stations?")).count();
    assert_eq!(pages, 3, "the witness needs three pages");
    for s in k.full("radio", None, MAX_PAGE).unwrap().zeilen {
        let i: i64 = s.row.id.rsplit('-').next().unwrap().parse().unwrap();
        assert_eq!(s.row.beliebt_stufe, Some(1 + 10 * i / 7), "{}", s.row.id);
    }
}

#[test]
fn radio_a_uuid_on_two_pages_passes_when_the_second_pass_is_clean() {
    let mut v: Vec<Value> = (0..6).map(station).collect();
    v[3] = station(2);
    let st = Rc::new(RefCell::new(v));
    let mut inner = radio_api(st.clone(), Rc::new(RefCell::new((6, 0))), vec![]);
    let mut zaehlungen = 0;
    let (mut n, _) = net(Box::new(move |a, p| {
        if a.url.contains("/json/stats") {
            zaehlungen += 1;
            if zaehlungen == 2 { st.borrow_mut()[3] = station(3); }
        }
        inner(a, p)
    }));
    let mut k = katalog("radio-clean-again");
    let b = lauf(&mut n, &mut k, "radio", Art::Voll, &e(3));
    assert_eq!((b.ausgang.clone(), b.gelesen), (Ok(()), 6), "{}", b.zeile());
    assert_eq!(live(&k, "radio").len(), 6);
}

#[test]
fn radio_a_count_that_moved_is_asked_again() {
    // The statistics say 9 before the pages and 7 after them.
    let stats = Rc::new(RefCell::new((9, 0)));
    let st = Rc::new(RefCell::new((0..7).map(station).collect::<Vec<_>>()));
    let mut inner = radio_api(st, stats.clone(), vec![]);
    let (mut n, _) = net(Box::new(move |a, p| {
        if a.url.contains("/json/stations?") { *stats.borrow_mut() = (7, 0); }
        inner(a, p)
    }));
    let b = lauf(&mut n, &mut katalog("radio-moved"), "radio", Art::Voll, &e(3));
    assert_eq!(b.ausgang, Ok(()), "{}", b.zeile());
}

#[test]
fn radio_pages_come_in_a_fixed_order_from_one_server() {
    let st = Rc::new(RefCell::new((0..7).map(station).collect::<Vec<_>>()));
    let (mut n, log) = net(radio_api(st, Rc::new(RefCell::new((7, 0))), vec![]));
    assert_eq!(lauf(&mut n, &mut katalog("radio-order"), "radio", Art::Voll, &e(3)).ausgang, Ok(()));
    let urls: Vec<String> = log.borrow().iter().map(|a| a.url.clone()).collect();
    let seite = |o: usize| format!("https://de1.api.radio-browser.info/json/stations?offset={o}&limit=3&hidebroken=true&order=stationuuid");
    assert_eq!(urls, ["https://de1.api.radio-browser.info/json/stats".to_string(), seite(0), seite(3), seite(6)]);
}

#[test]
fn radio_a_server_lost_between_the_pages_refuses_the_run() {
    // Pages of two servers do not make one list.
    let st = Rc::new(RefCell::new((0..7).map(station).collect::<Vec<_>>()));
    let mut inner = radio_api(st, Rc::new(RefCell::new((7, 0))), vec![]);
    let (mut n, log) = net(Box::new(move |a, p| {
        if a.url.contains("de1.") && a.url.contains("offset=3") { return Err(HolFehler::Zeit); }
        inner(a, p)
    }));
    let mut k = katalog("radio-lost");
    let b = lauf(&mut n, &mut k, "radio", Art::Voll, &e(3));
    assert_eq!(b.ausgang, Err(LaufFehler::Holen(HolFehler::Zeit)), "{}", b.zeile());
    assert!(log.borrow().iter().all(|a| a.url.contains("de1.")));
    assert_eq!(k.version("radio").unwrap(), 0);
}

#[test]
fn a_day_of_musopen_or_radio_is_kept_as_a_delta() {
    // The run reads everything, and the week of the full pass still ends.
    let (mut n, _) = net(commons(two(), BTreeMap::new()));
    let mut k = katalog("mus-day");
    assert_eq!(lauf(&mut n, &mut k, "musopen", Art::Delta, &e(3)).ausgang, Ok(()));
    assert!(k.last_run("musopen", "delta").unwrap().is_some());
    assert_eq!(k.last_run("musopen", "voll").unwrap(), None);
}

#[test]
fn musopen_asks_at_most_fifty_files_a_page() {
    let viele = BTreeMap::from([("Category:Musopen", (1..=51).collect::<Vec<i64>>()), ("Category:Set Chopin Free", vec![])]);
    let (mut n, log) = net(commons(viele, BTreeMap::new()));
    let b = lauf(&mut n, &mut katalog("mus-fifty"), "musopen", Art::Voll, &e(10_000));
    assert_eq!((b.ausgang.clone(), b.gelesen), (Ok(()), 51), "{}", b.zeile());
    let limits: Vec<String> = log.borrow().iter()
        .filter_map(|a| decode_params(&a.url).into_iter().find(|(k, _)| k == "gcmlimit").map(|(_, v)| v)).collect();
    assert_eq!(limits, ["50", "50", "50"]);
}
