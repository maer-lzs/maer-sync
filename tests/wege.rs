// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The order of the gates, and the tunnel, against `vektoren/wege.json`.
//!
//! The file is a recording of the program that served this contract before: every
//! case was called and its answer written down.
//!
//! The cases run in their order against one store, because some of them write and
//! the later ones see what the earlier ones left.

mod common;

use common::Tokens;
use std::collections::BTreeMap;

use maer_sync::authorization::zufall;
use maer_sync::frames::{pack, unpack};
use maer_sync::handshake::HandshakeState;
use maer_sync::identity::{fingerprint, public_of};
use maer_sync::store::Store;
use maer_sync::wege::{Anfrage, App};
use serde_json::Value;

const BESITZER: &str = "anna";
const GEHEIMNIS: &str = "ein hinreichend langes geheimnis";

fn vektoren() -> Value {
    let t = std::fs::read_to_string("vektoren/wege.json").expect("vektoren/wege.json");
    serde_json::from_str(&t).expect("JSON")
}

struct Stand {
    app: App,
    zeichen: String,
    privat: [u8; 32],
}

/// The state the recording began with: an account, a token, a document.
///
/// The recording had three applications over one store. Here it is one, and its
/// two switches are set for every case: the three differed in exactly these two
/// fields.
fn aufbauen() -> Stand {
    // A file of its own for every test: they run side by side, and two on one
    // database would measure each other.
    static ZAEHLER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nr = ZAEHLER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let wo = std::env::temp_dir()
        .join(format!("wege-{}-{nr}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&wo);
    let mut laden = Store::open(wo.to_str().unwrap(), maer_sync::store::DEFAULT_KEEP, None)
        .expect("Laden");
    laden.create_account(BESITZER, GEHEIMNIS).expect("Konto");
    let zeichen = laden.issue_token(BESITZER, GEHEIMNIS, "geraet-1").expect("Zeichen").expect("da");

    let mut privat = [0u8; 32];
    privat.copy_from_slice(&zufall(32).expect("Zufall"));
    let abdruck = fingerprint(&public_of(&privat)).expect("Abdruck");
    let mut app = App::neu(laden).mit_kennung(privat, &abdruck);
    app.plain_ways = true;

    // The first write byte for byte as in the recording, with a space behind the
    // colon: the number of bytes goes into the gate of the size.
    let erst = Anfrage::neu("PUT", "/v1/doc/playback")
        .mit_frage("scope=geraet-1")
        .mit_kopf("authorization", &format!("Bearer {zeichen}"))
        .mit_kopf("x-maer-format", "1")
        .mit_koerper(b"{\"a\": 1}");
    let gab = app.http(&erst);
    assert_eq!(gab.status, 200, "der erste Schrieb muss durchgehen");

    Stand { app, zeichen, privat }
}

/// The three applications of the recording as two switches. `kennung` is handed
/// in: `ohne_kennung` takes it away, and the next case needs it back.
fn stellen(app: &mut App, welche: &str, kennung: &([u8; 32], String)) {
    match welche {
        "ohne_kennung" => { app.identity = None; app.plain_ways = true; }
        "mit_kennung" => { app.identity = Some(kennung.clone()); app.plain_ways = true; }
        "geschlossen" => { app.identity = Some(kennung.clone()); app.plain_ways = false; }
        anderes => panic!("unbekannte Anwendung: {anderes}"),
    }
}

/// Checks an answer against an `erwartet` block. Gives back what was checked, so
/// a case that checks nothing is noticed.
fn pruefen(name: &str, e: &Value, status: u16, kopf: &dyn Fn(&str) -> Option<String>,
           koerper: &[u8]) -> usize
{
    let mut geprueft = 0;
    assert_eq!(status as u64, e["status"].as_u64().unwrap(), "{name}: Status");
    geprueft += 1;

    if let Some(zeilen) = e.get("kopfzeilen").and_then(|v| v.as_object()) {
        for (k, v) in zeilen {
            assert_eq!(kopf(k).as_deref(), v.as_str(), "{name}: Kopfzeile {k}");
            geprueft += 1;
        }
    }
    if let Some(satz) = e.get("grund").and_then(|v| v.as_str()) {
        let gelesen: Value = serde_json::from_slice(koerper)
            .unwrap_or_else(|_| panic!("{name}: Körper ist kein JSON"));
        assert_eq!(gelesen["reason"].as_str(), Some(satz), "{name}: Satz");
        geprueft += 1;
    }
    if let Some(felder) = e.get("felder").and_then(|v| v.as_array()) {
        let gelesen: Value = serde_json::from_slice(koerper)
            .unwrap_or_else(|_| panic!("{name}: Körper ist kein JSON"));
        let mut haben: Vec<String> =
            gelesen.as_object().expect("Objekt").keys().cloned().collect();
        haben.sort();
        let wollen: Vec<String> =
            felder.iter().map(|f| f.as_str().unwrap().to_string()).collect();
        assert_eq!(haben, wollen, "{name}: Felder");
        geprueft += 1;
    }
    if let Some(wollen) = e.get("koerper") {
        let gelesen: Value = serde_json::from_slice(koerper)
            .unwrap_or_else(|_| panic!("{name}: Körper ist kein JSON"));
        assert_eq!(&gelesen, wollen, "{name}: Körper");
        geprueft += 1;
    }
    geprueft
}

/// The cases of the frozen table that version 6 moves on purpose.
///
/// `vektoren/wege.json` records version 5 and stays as it is. Where version 6
/// answers differently, the case stands here with the new answer, which is
/// promised instead of the recorded one, and with the place in the contract that
/// asks for it. Every other case holds unchanged.
///
/// The list closes both ways (`every_exception_has_a_case_that_records_something_else`):
/// a name the table does not have is red, and so is a case whose recording
/// already carries the new answer.
struct Bewegt {
    name: &'static str,
    tunnel: bool,
    status: u16,
    innen_status: Option<u16>,
    satz: &'static str,
    grund: &'static str,
}

const KEY_404: &str = "CONTRACT.md: /v1/key answers 404 in version 6, on purpose (Riegel c)";
const NUR_INNEN: &str = "CONTRACT.md: the three sign-in paths speak only inside a session, 426 whatever the plain ways switch says";

const FASSUNG_6: &[Bewegt] = &[
    Bewegt { name: "Schluessel ohne Kennung", tunnel: false, status: 404, innen_status: None, satz: "no such path", grund: KEY_404 },
    Bewegt { name: "Schluessel mit Kennung", tunnel: false, status: 404, innen_status: None, satz: "no such path", grund: KEY_404 },
    Bewegt { name: "Schluessel mit falscher Methode", tunnel: false, status: 404, innen_status: None, satz: "no such path", grund: KEY_404 },
    Bewegt { name: "Schluessel auch bei geschlossenen Wegen", tunnel: false, status: 404, innen_status: None, satz: "no such path", grund: KEY_404 },
    Bewegt { name: "Zeichen mit falscher Methode", tunnel: false, status: 426, innen_status: None, satz: "the sign-in paths speak only inside a session", grund: NUR_INNEN },
    Bewegt { name: "Zeichen ohne JSON", tunnel: false, status: 426, innen_status: None, satz: "the sign-in paths speak only inside a session", grund: NUR_INNEN },
    Bewegt { name: "Zeichen ohne Geheimnis", tunnel: false, status: 426, innen_status: None, satz: "the sign-in paths speak only inside a session", grund: NUR_INNEN },
    Bewegt { name: "Zeichen, falsches Geheimnis", tunnel: false, status: 426, innen_status: None, satz: "the sign-in paths speak only inside a session", grund: NUR_INNEN },
    Bewegt { name: "Zeichen, Konto gibt es nicht", tunnel: false, status: 426, innen_status: None, satz: "the sign-in paths speak only inside a session", grund: NUR_INNEN },
    Bewegt { name: "Zeichen, richtig", tunnel: false, status: 426, innen_status: None, satz: "the sign-in paths speak only inside a session", grund: NUR_INNEN },
    Bewegt { name: "geschlossen: das Zeichen selbst ist hinter dem Tor", tunnel: false, status: 426, innen_status: None, satz: "the sign-in paths speak only inside a session", grund: NUR_INNEN },
    Bewegt { name: "innen: der Schluessel wird innen nicht beantwortet", tunnel: true, status: 200, innen_status: Some(404), satz: "no such path",
             grund: "CONTRACT.md: inside, only /v1/session and /v2/key are not answered; /v1/key is no path in version 6 and answers the 404 of an unknown path, sealed" },
];

fn bewegt(name: &str) -> Option<&'static Bewegt> {
    FASSUNG_6.iter().find(|b| b.name == name)
}

#[test]
fn every_recorded_path_answers_the_same() {
    let v = vektoren();
    let faelle = v["faelle"].as_array().expect("faelle");
    assert!(faelle.len() >= 38, "die Vektordatei ist geschrumpft: {}", faelle.len());
    let mut st = aufbauen();
    let kennung = st.app.identity.clone().expect("Kennung");
    let mut geprueft = 0;
    let mut angewandt = 0;

    for fall in faelle {
        let name = fall["name"].as_str().unwrap();
        stellen(&mut st.app, fall["anwendung"].as_str().unwrap(), &kennung);

        let an = &fall["anfrage"];
        let mut a = Anfrage::neu(an["method"].as_str().unwrap(), an["path"].as_str().unwrap());
        if let Some(q) = an.get("query").and_then(|x| x.as_str()) {
            a = a.mit_frage(q);
        }
        if let Some(h) = an.get("headers").and_then(|x| x.as_object()) {
            for (k, val) in h {
                let val = val.as_str().unwrap();
                // The real token never stands in the file. Only this value is masked and
                // not every `authorization` line: "Bearer nichtvergeben" and "Basic
                // irgendwas" carry no secret, and masking them alike would make one case
                // out of three.
                let echt = if val == "<zeichen>" {
                    format!("Bearer {}", st.zeichen)
                } else {
                    val.to_string()
                };
                a = a.mit_kopf(k, &echt);
            }
        }
        if let Some(b) = an.get("koerper_b64").and_then(|x| x.as_str()) {
            a = a.mit_koerper(&b64_lesen(b));
        }
        if an.get("innen").and_then(|x| x.as_bool()).unwrap_or(false) {
            a = a.von_innen();
        }

        let gab = st.app.http(&a);
        if let Some(b) = bewegt(name) {
            assert!(!b.tunnel, "{name}: steht als Tunnelfall in der Liste");
            assert_eq!(gab.status, b.status, "{name}: Status nach Fassung 6 ({})", b.grund);
            assert_eq!(gab.grund().as_deref(), Some(b.satz), "{name}: Satz nach Fassung 6 ({})", b.grund);
            assert!(gab.ansagen.is_empty(), "{name}: sagt an");
            angewandt += 1;
            geprueft += 1;
            continue;
        }
        let kopf = |k: &str| gab.kopf(k).map(|s| s.to_string());
        geprueft += pruefen(name, &fall["erwartet"], gab.status, &kopf, &gab.body);

        // The announcement: if it stands in the file it has to come out the same, and
        // if it does not, none may be made.
        let gewollt = fall.get("ansage").and_then(|x| x.as_array());
        match gewollt {
            Some(liste) => {
                assert_eq!(gab.ansagen.len(), liste.len(), "{name}: Zahl der Ansagen");
                for (hat, will) in gab.ansagen.iter().zip(liste) {
                    let gelesen: Value = serde_json::from_str(&hat.text).expect("Ansage ist JSON");
                    assert_eq!(&gelesen, will, "{name}: Ansage");
                    assert_eq!(hat.owner, BESITZER, "{name}: Empfänger der Ansage");
                }
                geprueft += 1;
            }
            None => assert!(gab.ansagen.is_empty(),
                            "{name}: sagt an, obwohl der Erzeuger nichts gehört hat"),
        }
    }
    assert!(geprueft >= faelle.len(), "zu wenig geprüft: {geprueft}");
    assert_eq!(angewandt, FASSUNG_6.iter().filter(|b| !b.tunnel).count(),
               "jede Ausnahme der Wegefaelle muss genau einmal gegriffen haben");
}

#[test]
fn the_tunnel_carries_the_same_answers_on_both_ways() {
    for way in ["/v1/session", "/v2/session"] { tunnel_over(way); }
}

fn tunnel_over(way: &str) {
    let v = vektoren();
    let tunnel = v["tunnel"].as_array().expect("tunnel");
    assert!(tunnel.len() >= 11, "die Tunnelliste ist geschrumpft: {}", tunnel.len());
    let mut st = aufbauen();
    st.app.plain_ways = false;

    // A real handshake from the side of the client, as in the recording.
    let to = Some(public_of(&st.privat));
    let mut rufer = if way == "/v2/session" { HandshakeState::new_hybrid(true, b"", None, to, None, None, None) }
                    else { HandshakeState::new(true, b"", None, to, None) }.expect("Rufer");
    let erst = rufer.write_message(b"").expect("erste Nachricht");
    let auf = st.app.http(&Anfrage::neu("POST", way).mit_koerper(&erst));
    assert_eq!(auf.status, 200, "der Handschlag muss angenommen werden");
    let sname = auf.kopf("x-maer-session").expect("Sitzungsname").to_string();
    rufer.read_message(&auf.body).expect("Antwort");
    let (mut hin, mut her) = rufer.split();
    let mut angewandt = 0;

    for fall in tunnel {
        let case = fall["name"].as_str().unwrap();
        let name = &format!("{way}: {case}");
        let aussen = &fall["aussen"];

        // Four forms, and the file says which one, not the name of the case.
        let gesendet = match fall["gestalt"].as_str().expect("gestalt") {
            "rahmen" => {
                let (kopf, koerper) = rahmen_aus(fall, &st.zeichen);
                hin.encrypt_with_ad(b"", &pack(&kopf, &koerper).expect("packen")).expect("siegeln")
            }
            "versiegelter_unsinn" =>
                hin.encrypt_with_ad(b"", b"kein rahmen").expect("siegeln"),
            "kein_siegel" => b"kein siegel".to_vec(),
            "fremde_sitzung" => b"egal".to_vec(),
            andere => panic!("{name}: unbekannte Gestalt {andere}"),
        };
        let an_wen = fall.get("fremder_name").and_then(|x| x.as_str())
            .map(|s| s.to_string()).unwrap_or_else(|| sname.clone());

        let gab = st.app.http(&Anfrage::neu("POST", way)
            .mit_kopf("x-maer-session", &an_wen)
            .mit_koerper(&gesendet));

        if let Some(b) = bewegt(case) {
            assert!(b.tunnel, "{name}: steht als Wegefall in der Liste");
            assert_eq!(gab.status, b.status, "{name}: Status aussen nach Fassung 6 ({})", b.grund);
            let klar = her.decrypt_with_ad(b"", &gab.body).expect("entsiegeln");
            let (kopf, koerper) = unpack(&klar).expect("Rahmen");
            assert_eq!(kopf["status"].as_u64(), b.innen_status.map(u64::from),
                       "{name}: Status innen nach Fassung 6 ({})", b.grund);
            let gelesen: Value = serde_json::from_slice(&koerper).expect("JSON innen");
            assert_eq!(gelesen["reason"].as_str(), Some(b.satz), "{name}: Satz innen nach Fassung 6");
            assert!(gab.ansagen.is_empty(), "{name}: sagt an");
            angewandt += 1;
            continue;
        }
        assert_eq!(gab.status as u64, aussen["status"].as_u64().unwrap(), "{name}: Status aussen");
        if let Some(satz) = aussen.get("grund").and_then(|x| x.as_str()) {
            assert_eq!(gab.grund().as_deref(), Some(satz), "{name}: Satz aussen");
        }

        if let Some(innen) = fall.get("innen") {
            let klar = her.decrypt_with_ad(b"", &gab.body).expect("entsiegeln");
            let (kopf, koerper) = unpack(&klar).expect("Rahmen");
            let status = kopf["status"].as_u64().unwrap() as u16;
            let zeilen: BTreeMap<String, String> = kopf["headers"].as_object()
                .map(|o| o.iter().map(|(k, val)| (k.clone(), val.as_str().unwrap().to_string()))
                    .collect())
                .unwrap_or_default();
            let hol = |k: &str| zeilen.get(k).cloned();
            pruefen(name, innen, status, &hol, &koerper);
        }

        match fall.get("ansage").and_then(|x| x.as_array()) {
            Some(liste) => {
                assert_eq!(gab.ansagen.len(), liste.len(), "{name}: Zahl der Ansagen im Tunnel");
                for (hat, will) in gab.ansagen.iter().zip(liste) {
                    let gelesen: Value = serde_json::from_str(&hat.text).expect("JSON");
                    assert_eq!(&gelesen, will, "{name}: Ansage im Tunnel");
                }
            }
            None => assert!(gab.ansagen.is_empty(), "{name}: sagt an, obwohl nichts gehört wurde"),
        }
    }
    assert_eq!(angewandt, FASSUNG_6.iter().filter(|b| b.tunnel).count(),
               "jede Ausnahme der Tunnelfaelle muss genau einmal gegriffen haben");
}

/// The other direction of the exceptions: each names a case the frozen table
/// has, exactly once, in the right place, with a reason, and the recording says
/// something else there than the new answer.
#[test]
fn every_exception_has_a_case_that_records_something_else() {
    let v = vektoren();
    for b in FASSUNG_6 {
        assert!(!b.grund.trim().is_empty(), "{}: ohne Grund", b.name);
        let liste = if b.tunnel { "tunnel" } else { "faelle" };
        let treffer: Vec<&Value> = v[liste].as_array().unwrap().iter()
            .filter(|f| f["name"].as_str() == Some(b.name)).collect();
        assert_eq!(treffer.len(), 1, "{}: steht {} mal in {liste}", b.name, treffer.len());
        assert!(moves(b, treffer[0]), "{}: the recording says the new answer already", b.name);
    }
    assert_eq!(FASSUNG_6.len(), 12, "ausgezaehlt waren zwoelf; eine neue Ausnahme braucht eine neue Zaehlung");
}

/// Whether the answer of an exception differs from the recorded one: in the
/// status outside, the status inside, or the sentence.
fn moves(b: &Bewegt, case: &Value) -> bool {
    let outer = if b.tunnel { &case["aussen"] } else { &case["erwartet"] };
    let inner = case.get("innen");
    let recorded = (outer["status"].as_u64(), inner.and_then(|i| i["status"].as_u64()),
                    inner.unwrap_or(outer)["grund"].as_str());
    recorded != (Some(b.status.into()), b.innen_status.map(u64::from), Some(b.satz))
}

#[test]
fn an_exception_that_says_what_is_recorded_is_found() {
    let v = vektoren();
    let mut probed = 0;
    for tunnel in [false, true] {
        for case in v[if tunnel { "tunnel" } else { "faelle" }].as_array().unwrap() {
            let outer = &case[if tunnel { "aussen" } else { "erwartet" }];
            let Some(sentence) = case.get("innen").unwrap_or(outer)["grund"].as_str() else { continue };
            let same = || Bewegt {
                name: "", tunnel, status: outer["status"].as_u64().unwrap() as u16,
                innen_status: case.get("innen").and_then(|i| i["status"].as_u64()).map(|s| s as u16),
                satz: Box::leak(sentence.to_string().into_boxed_str()), grund: "",
            };
            assert!(!moves(&same(), case), "{}", case["name"]);
            assert!(moves(&Bewegt { status: 299, ..same() }, case));
            assert!(moves(&Bewegt { innen_status: Some(299), ..same() }, case));
            assert!(moves(&Bewegt { satz: "another", ..same() }, case));
            probed += 1;
        }
    }
    assert!(probed >= 10, "only {probed} cases carry a sentence");
}

/// A refusal of the outer layer travels unsealed. The request came sealed, so
/// sealing the answer would seem natural; but it is no answer to the inner
/// request, it says that there is none.
#[test]
fn a_refusal_of_the_outer_layer_travels_unsealed() {
    let mut st = aufbauen();
    st.app.plain_ways = false;
    let mut rufer = HandshakeState::new(true, b"", None, Some(public_of(&st.privat)), None).unwrap();
    let erst = rufer.write_message(b"").unwrap();
    let auf = st.app.http(&Anfrage::neu("POST", "/v1/session").mit_koerper(&erst));
    let sname = auf.kopf("x-maer-session").unwrap().to_string();
    rufer.read_message(&auf.body).unwrap();
    let (mut hin, _her) = rufer.split();

    let roh = pack(&serde_json::json!({ "method": "POST", "target": "/v1/session" }), b"").unwrap();
    let gab = st.app.http(&Anfrage::neu("POST", "/v1/session")
        .mit_kopf("x-maer-session", &sname)
        .mit_koerper(&hin.encrypt_with_ad(b"", &roh).unwrap()));

    assert_eq!(gab.status, 400);
    assert_eq!(gab.grund().as_deref(), Some("this path is not answered inside a session"));
    assert_eq!(gab.kopf("content-type"), Some("application/json"),
               "unversiegelt heisst: als JSON lesbar, ohne den Sitzungsschluessel");
}

/// The session outlives noise under its name, and the counter does not move.
/// Otherwise a stranger who knows a name could make the session of its owner
/// useless by sending nonsense once.
#[test]
fn noise_under_a_name_costs_the_session_nothing() {
    let mut st = aufbauen();
    st.app.plain_ways = false;
    let mut rufer = HandshakeState::new(true, b"", None, Some(public_of(&st.privat)), None).unwrap();
    let erst = rufer.write_message(b"").unwrap();
    let auf = st.app.http(&Anfrage::neu("POST", "/v1/session").mit_koerper(&erst));
    let sname = auf.kopf("x-maer-session").unwrap().to_string();
    rufer.read_message(&auf.body).unwrap();
    let (mut hin, mut her) = rufer.split();

    let unsinn = st.app.http(&Anfrage::neu("POST", "/v1/session")
        .mit_kopf("x-maer-session", &sname)
        .mit_koerper(b"das ist kein siegel"));
    assert_eq!(unsinn.status, 400);
    assert_eq!(unsinn.grund().as_deref(), Some("this is not a sealed message"));

    // The same session then carries a real request, with the counter it had before.
    let roh = pack(&serde_json::json!({ "method": "GET", "target": "/v1/health" }), b"").unwrap();
    let gab = st.app.http(&Anfrage::neu("POST", "/v1/session")
        .mit_kopf("x-maer-session", &sname)
        .mit_koerper(&hin.encrypt_with_ad(b"", &roh).unwrap()));
    assert_eq!(gab.status, 200, "die Sitzung hat das Rauschen überlebt");
    let klar = her.decrypt_with_ad(b"", &gab.body).expect("entsiegeln");
    let (kopf, _) = unpack(&klar).unwrap();
    assert_eq!(kopf["status"].as_u64(), Some(200));
}

fn rahmen_aus(fall: &Value, zeichen: &str) -> (Value, Vec<u8>) {
    let kopf = fall["rahmen"].clone();
    let koerper = fall.get("rahmen_koerper_b64").and_then(|x| x.as_str())
        .map(b64_lesen).unwrap_or_default();
    (ersetze_zeichen(kopf, zeichen), koerper)
}

fn ersetze_zeichen(mut kopf: Value, zeichen: &str) -> Value {
    if let Some(h) = kopf.get_mut("headers").and_then(|x| x.as_object_mut()) {
        if let Some(a) = h.get_mut("authorization") {
            if a.as_str() == Some("<zeichen>") {
                *a = Value::String(format!("Bearer {zeichen}"));
            }
        }
    }
    kopf
}

fn b64_lesen(s: &str) -> Vec<u8> {
    const TAFEL: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bits: Vec<u8> = Vec::new();
    let mut puffer: u32 = 0;
    let mut wie_viel = 0;
    for c in s.bytes() {
        if c == b'=' { break; }
        let Some(i) = TAFEL.iter().position(|&t| t == c) else { continue };
        puffer = (puffer << 6) | i as u32;
        wie_viel += 6;
        if wie_viel >= 8 {
            wie_viel -= 8;
            bits.push((puffer >> wie_viel) as u8);
        }
    }
    bits
}

/// A query is what a stranger writes. What is no `%XX` stays as it stands, also
/// where the text ends in the middle of one.
#[test]
fn a_query_is_read_to_its_last_byte_and_not_beyond() {
    for (query, value) in [
        ("a=%41", "A"), ("a=x%3A1", "x:1"), ("a=%41%42", "AB"), ("a=%4", "%4"), ("a=%", "%"), ("a=%%41", "%A"), ("a=%zz", "%zz"),
        ("a=%2F", "/"), ("a=%f0%9F%8e%B5", "\u{1f3b5}"), ("a=%4g", "%4g"), ("a=%g4", "%g4"), ("a=1+2", "1+2"), ("a=%e4", "\u{fffd}"), ("a=b=c", "b=c"), ("b&a=1&a", "1"), ("a=", ""),
    ] {
        assert_eq!(maer_sync::wege::frage_lesen(query.as_bytes()).get("a").map(|v| v.as_str()), Some(value), "{query}");
    }
    assert!(maer_sync::wege::frage_lesen(b"a").is_empty());
}

/// RFC 4648, section 10, and what is not of its alphabet.
#[test]
fn base64_is_the_one_of_the_rfc_in_both_directions() {
    use maer_sync::wege::{base64, base64_lesen};
    for (plain, text) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")] {
        assert_eq!(base64(plain.as_bytes()), text);
        assert_eq!(base64_lesen(text).as_deref(), Some(plain.as_bytes()));
        assert_eq!(base64_lesen(&format!(" {text}\n")).as_deref(), Some(plain.as_bytes()), "a line of a file");
    }
    assert_eq!((base64(&[0xfb, 0xff, 0xfe]).as_str(), base64_lesen("+//+")), ("+//+", Some(vec![0xfb, 0xff, 0xfe])));
    assert_eq!(base64_lesen("Zm9v\r\nYm Fy").as_deref(), Some(&b"foobar"[..]), "broken into lines");
    for bad in ["Zg-_", "Zm9v!", "\u{e4}"] { assert_eq!(base64_lesen(bad), None, "{bad}"); }
}

/// The largest document is one the host takes, and one that broke off is said
/// to have broken off, though it cannot be read either.
#[test]
fn a_document_of_just_the_largest_size_is_taken_and_a_broken_one_named() {
    let mut st = aufbauen();
    st.app.max_body_bytes = 8;
    let mut put = |body: &[u8], announced: &str| {
        let a = Anfrage::neu("PUT", "/v1/doc/playback").mit_frage("scope=g1").mit_kopf("x-maer-format", "1")
            .mit_kopf("authorization", &format!("Bearer {}", st.zeichen)).mit_kopf("content-length", announced).mit_koerper(body);
        let gab = st.app.http(&a);
        (gab.status, gab.grund())
    };
    assert_eq!(put(b"{\"a\": 1}", "8").0, 200);
    assert_eq!(put(b"{\"a\": 12}", "9").0, 413);
    assert_eq!(put(b"{\"a\":", "8"), (400, Some("the write ended before the body did".into())));
}
