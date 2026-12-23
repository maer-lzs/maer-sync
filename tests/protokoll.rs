// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! What the operator sees, against the recorded table.
//!
//! Two halves. No failure goes without a trace, so every refusal leaves its
//! line. And a line never names a token, a secret or a body: the log is where a
//! value ends up in files that somebody else reads.

mod common;

use common::Tokens;
use std::collections::BTreeMap;

use maer_sync::authorization::zufall;
use maer_sync::identity::{fingerprint, public_of};
use maer_sync::protokoll::Art;
use maer_sync::store::Store;
use maer_sync::wege::{Anfrage, App};
use serde_json::Value;

const BESITZER: &str = "anna";
const GEHEIMNIS: &str = "ein hinreichend langes geheimnis";
const QUELLE: &str = "10.0.0.7:51234";

fn tafel() -> Value {
    let t = std::fs::read_to_string("vektoren/protokoll.json").expect("protokoll.json");
    serde_json::from_str(&t).expect("JSON")
}

struct Stand { app: App, zeichen: String }

fn aufbauen() -> Stand {
    static ZAEHLER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nr = ZAEHLER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let wo = std::env::temp_dir().join(format!("protokoll-{}-{nr}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&wo);
    let mut laden = Store::open(wo.to_str().unwrap(), maer_sync::store::DEFAULT_KEEP, None)
        .expect("Laden");
    laden.create_account(BESITZER, GEHEIMNIS).expect("Konto");
    let zeichen = laden.issue_token(BESITZER, GEHEIMNIS, "geraet-1").unwrap().unwrap();
    let mut privat = [0u8; 32];
    privat.copy_from_slice(&zufall(32).unwrap());
    let abdruck = fingerprint(&public_of(&privat)).unwrap();
    Stand { app: App::neu(laden).mit_kennung(privat, &abdruck), zeichen }
}

fn mit_quelle(mut a: Anfrage) -> Anfrage { a.client = Some(QUELLE.into()); a }

/// What the service writes for a case, as (level, sentence).
///
/// Only the messages: the table knows no access lines. `tests/zugriff.rs` has
/// those.
fn zeilen(app: &mut App) -> Vec<(String, String)> {
    app.protokoll.drain(..)
        .filter(|z| z.art == Art::Meldung)
        .map(|z| (z.stufe.name().to_string(), z.satz))
        .collect()
}

#[test]
fn every_refusal_leaves_the_recorded_line() {
    let t = tafel();
    let faelle = t["faelle"].as_array().expect("faelle");
    assert!(faelle.len() >= 11, "die Tafel ist geschrumpft: {}", faelle.len());
    let mut st = aufbauen();
    let z = st.zeichen.clone();
    let mit = format!("Bearer {z}");

    // The cases in the order of the table, with the same requests.
    let mut tun: Vec<(&str, Box<dyn Fn(&mut App)>)> = Vec::new();
    tun.push(("ohne Zeichen an ein Schriftstueck", Box::new(|app: &mut App| {
        app.http(&mit_quelle(Anfrage::neu("GET", "/v1/doc/playback")));
    })));
    let m1 = mit.clone();
    let _ = m1;
    tun.push(("mit einem Zeichen, das niemandem gehoert", Box::new(|app: &mut App| {
        app.http(&mit_quelle(Anfrage::neu("GET", "/v1/doc/playback")
            .mit_kopf("authorization", "Bearer unsinnszeichen")));
    })));
    // Since version 6 signing in speaks only inside a session (426 from outside,
    // without a sentence). What is asked here is the sentence it leaves, and
    // inside it is the one of the table.
    tun.push(("eine Anmeldung mit falschem Geheimnis", Box::new(|app: &mut App| {
        app.http(&mit_quelle(Anfrage::neu("POST", "/v1/token")
            .mit_koerper(br#"{"owner": "anna", "secret": "falschgeheim"}"#).von_innen()));
    })));
    tun.push(("eine Anmeldung, die glueckt", Box::new(|app: &mut App| {
        app.http(&mit_quelle(Anfrage::neu("POST", "/v1/token").mit_koerper(
            br#"{"owner": "anna", "secret": "ein hinreichend langes geheimnis", "device": "geraet-9"}"#)
            .von_innen()));
    })));
    tun.push(("ein Handschlag, der keiner ist", Box::new(|app: &mut App| {
        app.http(&mit_quelle(Anfrage::neu("POST", "/v1/session")
            .mit_koerper(b"kein handschlag")));
    })));

    for (name, was) in tun {
        let will = faelle.iter().find(|f| f["name"] == name)
            .unwrap_or_else(|| panic!("die Tafel kennt '{name}' nicht"));
        was(&mut st.app);
        pruefe(name, will, zeilen(&mut st.app));
    }

    // The cases that write need the owner, and some of them a document.
    let schrieb = |pfad: &str, frage: &str, koerper: &[u8]| -> Anfrage {
        mit_quelle(Anfrage::neu("PUT", pfad).mit_frage(frage)
            .mit_kopf("authorization", &mit).mit_kopf("x-maer-format", "1")
            .mit_koerper(koerper))
    };
    st.app.http(&schrieb("/v1/doc/playback", "scope=g1", b"nicht json"));
    pruefe("ein unlesbarer Schrieb",
           faelle.iter().find(|f| f["name"] == "ein unlesbarer Schrieb").unwrap(),
           zeilen(&mut st.app));

    let mut a = schrieb("/v1/doc/playback", "scope=g1", br#"{"a": 1}"#);
    a.headers.insert("content-length".into(), "99".into());
    st.app.http(&a);
    pruefe("ein Schrieb, der mitten im Koerper abbricht",
           faelle.iter().find(|f| f["name"] == "ein Schrieb, der mitten im Koerper abbricht").unwrap(),
           zeilen(&mut st.app));

    st.app.http(&schrieb("/v1/doc/playback", "scope=g2", br#"{"a": 1}"#));
    let _ = zeilen(&mut st.app);
    st.app.http(&schrieb("/v1/doc/playback", "scope=g3", br#"{"a": 2}"#));
    pruefe("ein angenommener Schrieb sagt NICHTS",
           faelle.iter().find(|f| f["name"] == "ein angenommener Schrieb sagt NICHTS").unwrap(),
           zeilen(&mut st.app));

    st.app.http(&schrieb("/v1/doc/playback", "scope=g2", b""));
    pruefe("ein Schrieb, den das Tor abweist",
           faelle.iter().find(|f| f["name"] == "ein Schrieb, den das Tor abweist").unwrap(),
           zeilen(&mut st.app));

    // The two listeners.
    let leer: BTreeMap<String, String> = BTreeMap::new();
    let (_h, _) = st.app.horcher_oeffnen("/v1/changes", &leer, Some(QUELLE));
    pruefe("ein Horcher ohne Zeichen",
           faelle.iter().find(|f| f["name"] == "ein Horcher ohne Zeichen").unwrap(),
           zeilen(&mut st.app));
    let fremd = BTreeMap::from([
        ("authorization".to_string(), "Bearer anderesunsinnszeichen".to_string())]);
    let (_h, _) = st.app.horcher_oeffnen("/v1/changes", &fremd, Some(QUELLE));
    pruefe("ein Horcher mit fremdem Zeichen",
           faelle.iter().find(|f| f["name"] == "ein Horcher mit fremdem Zeichen").unwrap(),
           zeilen(&mut st.app));
}

fn pruefe(name: &str, will: &Value, hat: Vec<(String, String)>) {
    let soll = will["zeilen"].as_array().expect("zeilen");
    assert_eq!(hat.len(), soll.len(),
               "{name}: {} Zeilen statt {}: {hat:?}", hat.len(), soll.len());
    for ((stufe, satz), w) in hat.iter().zip(soll) {
        assert_eq!(stufe, w["stufe"].as_str().unwrap(), "{name}: Stufe");
        assert_eq!(satz, w["nachricht"].as_str().unwrap(), "{name}: Satz");
    }
    // What never stands in a line.
    if let Some(nie) = will.get("darf_nicht_enthalten").and_then(|x| x.as_array()) {
        for wort in nie {
            let w = wort.as_str().unwrap();
            for (_, satz) in &hat {
                assert!(!satz.contains(w),
                        "{name}: eine Protokollzeile traegt einen Wert: {satz}");
            }
        }
    }
}

/// What makes a line of the log, or hands it a part.
const DOORS: [&str; 3] = ["Zeile::", "store_failed(", "self.failed("];

/// Every call that makes a line of the log, up to the parenthesis that closes
/// it: at a fixed run of characters it would read on into the code behind it.
fn statements(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (start, _) in DOORS.iter().flat_map(|d| text.match_indices(d)) {
        let Some(open) = text[start..].find('(').map(|p| start + p) else { continue };
        let (mut depth, mut quoted, mut escaped) = (0, false, false);
        for (i, c) in text[open..].char_indices() {
            match c {
                _ if escaped => escaped = false,
                '\\' if quoted => escaped = true,
                '"' => quoted = !quoted,
                '(' if !quoted => depth += 1,
                ')' if !quoted => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                out.push(text[start..open + i + 1].to_string());
                break;
            }
        }
    }
    out
}

#[test]
fn a_statement_ends_where_its_parenthesis_closes() {
    let code = r#"self.protokoll.push(Zeile::hinweis(format!("a :) \" b {}", f(x)))); let token = 1;
        let line = Zeile::warnung(text); body(secret)"#;
    assert_eq!(statements(code), [r#"Zeile::hinweis(format!("a :) \" b {}", f(x)))"#, "Zeile::warnung(text)"]);
}

/// A fence over the source and not over a run: the words that never belong into
/// a line stand in no statement that logs. A run checks the cases it drives; this
/// checks the ones nobody has driven yet.
#[test]
fn no_statement_that_logs_names_a_token_a_secret_or_a_body() {
    let mut anweisungen = Vec::new();
    for e in std::fs::read_dir("src").expect("src/") {
        let p = e.unwrap().path();
        // The constructors themselves take any sentence.
        if p.ends_with("src/protokoll.rs") { continue; }
        anweisungen.extend(statements(&std::fs::read_to_string(&p).unwrap()));
    }
    assert!(anweisungen.len() >= 8,
            "der Zaun findet nur {} Protokoll-Anweisungen, er sieht zu wenig",
            anweisungen.len());
    for a in &anweisungen {
        assert_eq!(names_a_value(a), None, "{a}");
    }
}

/// What may stand in a line by its name alone: numbers, an address the service
/// has read itself, words of the service, and the part of a line about a write
/// that `a_refused_write_names_its_owner_as_one_value` drives.
const PLAIN: [&str; 9] = ["von", "status", "sekunden", "angekuendigt", "art", "what", "doing", "e", "written"];

/// The first value a statement puts into its line by name that is not one of
/// `PLAIN`. A value goes through `field`, and then it has no name there.
fn raw(statement: &str) -> Option<&str> {
    statement.split('{').skip(1).filter_map(|s| s.split_once('}')).map(|(name, _)| name)
        .find(|n| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_') && !PLAIN.contains(n))
}

#[test]
fn no_value_of_a_caller_or_an_account_stands_raw_in_a_line() {
    let mut read = 0;
    for e in std::fs::read_dir("src").expect("src/") {
        let p = e.unwrap().path();
        if p.ends_with("src/protokoll.rs") { continue; }
        for a in statements(&std::fs::read_to_string(&p).unwrap()) {
            read += 1;
            assert_eq!(raw(&a), None, "{}: {a}", p.display());
        }
    }
    assert!(read >= 30, "only {read} statements were read");
    assert_eq!(raw(r#"Zeile::warnung(format!("x from={von} owner={owner}"))"#), Some("owner"));
    assert_eq!(raw(r#"Zeile::warnung(format!("x from={von} owner={}", field(owner)))"#), None);
}

#[test]
fn the_fence_tears_at_a_value_and_lets_a_number_pass() {
    for (line, value) in [
        (r#"Zeile::hinweis(format!("x {token}"))"#, Some("token")), ("Zeile::hinweis(token)", Some("token")),
        ("self.failed(&a.headers[0], &e)", Some("headers")), ("Zeile::warnung(text_of(&a.body))", Some("body")),
        (r#"Zeile::warnung(format!("x {:?}", given("proof")))"#, Some("proof")), ("Zeile::warnung(text_of(offer))", Some("offer")),
        ("Zeile::warnung(text_of(credential))", Some("credential")),
        ("Zeile::warnung(text_of(header))", Some("header")), (r#"Zeile::warnung(format!("x {header:?}"))"#, Some("header")),
        (r#"Zeile::warnung(format!("x {:?}", innere.get("authorization")))"#, Some("authorization")),
        ("Zeile::warnung(bearer(h).into())", Some("bearer")),
        (r#"Zeile::warnung("unauthorized socket".into())"#, None),
        ("Zeile::warnung(self.max_body_bytes)", None), (r#"Zeile::warnung(format!("{}", a.body.len()))"#, None),
    ] {
        assert_eq!(names_a_value(line), value, "{line}");
        assert_eq!(statements(&format!("f(); {line}; g(body)")), [line]);
    }
}

/// The value a statement names, if it names one. Asked for as a whole word:
/// `max_body_bytes` is a number, and `_` counts as part of a word. A body may
/// be counted and never shown.
fn names_a_value(statement: &str) -> Option<&'static str> {
    let text = statement.to_lowercase().replace("body.len()", "");
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric() && c != '_').collect();
    ["headers", "secret", "token", "geheimnis", "zeichen", "body", "koerper", "proof", "offer", "credential",
     "header", "authorization", "bearer"].into_iter().find(|v| words.contains(v))
}
