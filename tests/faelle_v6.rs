// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The answers of version 6 as a second author wrote them down from the text of
//! the contract, played against this service.
//!
//! `vektoren/faelle-v6.json` was written from `CONTRACT.md` and not from this
//! code, and every case carries the line that promises it. Where the service
//! differs, the service is looked at; the file is not made to fit.
//!
//! Two rules the file states itself:
//!
//! - The one-time password of `carla` stands in the decoded body as the
//!   placeholder `<einmal_passwort>`. The service draws it (`reset`), and there is
//!   no door to set one. The test puts in the one that was really made, and stops
//!   when a placeholder is left over.
//! - A case that compares itself with another one (the same body, or a salt that
//!   differs) runs on the same state, right after the case it names: the made-up
//!   salt hangs on a secret every store draws for itself when it is made.

mod common;

use std::collections::BTreeMap;

use maer_sync::authorization::zufall;
use maer_sync::identity::{fingerprint, public_of};
use maer_sync::store::Store;
use maer_sync::wege::{base64_lesen, Anfrage, Antwort, App};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const DATEI: &str = "vektoren/faelle-v6.json";
/// The state of the file as it was taken over. A new version of it is entered
/// here on purpose and never read in silence.
const DATEI_DIGEST: &str = "57b1c873dbaa6fe9158b1b5562999af69aec0235ec9ddf11fe8de5d4344cc657";
const QUELLE: &str = "203.0.113.7:40000";
/// The text of the contract these cases were written from: version 6 before its
/// additions. An addition changes no answer of version 6, so every case holds
/// unchanged.
const VERTRAG_V6_DIGEST: &str = "283761495f6fd0abc669ca30ab97fc02370addf3a7353e0fc770acfe32143b55";

/// How the file describes the accounts (`anwendungen.v6`).
const ANNA: &str = "anna6";
const ANNA_AUFBAU: &str = "ein passwort nur fuer den aufbau dieses zeugen";
const BERTA: &str = "berta";
const BERTA_ALT: &str = "ein hinreichend langes geheimnis";
const CARLA: &str = "carla";
const CARLA_IN_DER_DATEI: &str = "<einmal_passwort>";

/// What an `erwartet` block may carry. A kind of check that does not stand here
/// is red, so an extension of the file cannot pass unseen.
const BEKANNT: &[&str] = &["status", "kopfzeilen", "felder", "felder_gleich", "salt_bytes",
                           "koerper", "gleich_wie", "salt_ungleich_wie", "merke"];

fn datei() -> Value {
    let roh = std::fs::read(DATEI).expect(DATEI);
    let d: String = Sha256::digest(&roh).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(d, DATEI_DIGEST, "{DATEI} ist nicht die uebernommene Lieferung");
    serde_json::from_slice(&roh).expect("JSON")
}

fn vektor_1() -> (Vec<u8>, String) {
    let v: Value = serde_json::from_slice(&std::fs::read("vektoren/sign-in-v6.json").unwrap()).unwrap();
    let e = &v["vectors"][0];
    let salz = (0..16).map(|i| u8::from_str_radix(&e["salt_hex"].as_str().unwrap()[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    (salz, e["proof_base64"].as_str().unwrap().to_string())
}

fn b64(roh: &[u8]) -> String { maer_sync::wege::base64(roh) }

struct Stand {
    app: App,
    carla_einmal: String,
    _files: common::Files,
}

/// A store in a file of its own, empty or with these bytes.
fn laden(bytes: &[u8]) -> (Store, common::Files) {
    static ZAEHLER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nr = ZAEHLER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let wo = std::env::temp_dir().join(format!("faelle-v6-{}-{nr}.sqlite", std::process::id()));
    std::fs::write(&wo, bytes).unwrap();
    let store = Store::open(wo.to_str().unwrap(), maer_sync::store::DEFAULT_KEEP, None).expect("Laden");
    (store, common::Files(wo))
}

/// The three accounts of the file, made once, and the one-time password of
/// `carla`. `anna6` moves as a device would do it: `/v1/password` with the old
/// password as `current.secret` and the proof of the first vector as `new`.
fn accounts() -> &'static (Vec<u8>, String) {
    static ONCE: std::sync::OnceLock<(Vec<u8>, String)> = std::sync::OnceLock::new();
    ONCE.get_or_init(lay_down_accounts)
}

fn lay_down_accounts() -> (Vec<u8>, String) {
    let (mut l, _files) = laden(b"");
    l.create_account(ANNA, ANNA_AUFBAU).expect("anna6");
    l.create_account(BERTA, BERTA_ALT).expect("berta");
    l.create_account(CARLA, "ein passwort, das niemand mehr braucht").expect("carla");
    let carla_einmal = l.zuruecksetzen(CARLA).expect("reset").expect("carla gibt es");
    let mut app = App::neu(l);

    let (salz, beweis) = vektor_1();
    let umzug = json!({ "owner": ANNA, "device": "aufbau",
        "current": { "secret": ANNA_AUFBAU },
        "new": { "proof": beweis, "salt": b64(&salz), "kdf": "pbkdf2-hmac-sha256", "rounds": 600000 } });
    let mut a = Anfrage::neu("POST", "/v1/password").mit_koerper(umzug.to_string().as_bytes()).von_innen();
    a.client = Some(QUELLE.into());
    let gab = app.http(&a);
    assert_eq!(gab.status, 200, "Aufbau: anna6 zieht um wie ein Geraet");
    // The secret behind the made-up salts is drawn by each state for itself.
    let drawn: i64 = app.store.db.query_row("SELECT count(*) FROM meta WHERE key=?1", [maer_sync::store::SALZ_ROW], |r| r.get(0)).unwrap();
    assert_eq!(drawn, 0, "the states would share the secret of their salts");
    (common::bytes_of(&app.store), carla_einmal)
}

/// A fresh state: a file of its own with the three accounts, a key of its own,
/// and no attempt, token or session of another case.
fn aufbauen(anwendung: &str) -> Stand {
    let (bytes, carla_einmal) = accounts();
    let (l, files) = laden(bytes);
    let mut privat = [0u8; 32];
    privat.copy_from_slice(&zufall(32).expect("Zufall"));
    let abdruck = fingerprint(&public_of(&privat)).expect("Abdruck");
    let mut app = App::neu(l).mit_kennung(privat, &abdruck);
    app.plain_ways = true;

    match anwendung {
        "v6" => {}
        "v6_ohne_kennung" => app.identity = None,
        andere => panic!("unbekannte Anwendung {andere}"),
    }
    Stand { app, carla_einmal: carla_einmal.clone(), _files: files }
}

/// Puts a remembered token in the place of `<name>` in a header. A placeholder
/// without a value stops the test instead of travelling along as it is.
fn einsetzen(wert: &str, gemerkt: &BTreeMap<String, String>) -> String {
    let mut w = wert.to_string();
    for (k, v) in gemerkt {
        w = w.replace(&format!("<{k}>"), v);
    }
    assert!(!(w.contains('<') && w.contains('>')), "Platzhalter ohne Wert: {wert}");
    w
}

fn anfrage(an: &Value, st: &Stand, gemerkt: &BTreeMap<String, String>) -> Anfrage {
    let mut a = Anfrage::neu(an["method"].as_str().unwrap(), an["path"].as_str().unwrap());
    if let Some(q) = an.get("query").and_then(|x| x.as_str()) {
        a = a.mit_frage(q);
    }
    if let Some(h) = an.get("headers").and_then(|x| x.as_object()) {
        for (k, v) in h {
            a = a.mit_kopf(k, &einsetzen(v.as_str().unwrap(), gemerkt));
        }
    }
    if let Some(b) = an.get("koerper_b64").and_then(|x| x.as_str()) {
        let roh = base64_lesen(b).expect("koerper_b64");
        let text = String::from_utf8(roh).expect("UTF-8")
            .replace(CARLA_IN_DER_DATEI, &st.carla_einmal);
        assert!(!text.contains(CARLA_IN_DER_DATEI), "Platzhalter blieb im Koerper");
        a = a.mit_koerper(text.as_bytes());
    }
    if an.get("innen").and_then(|x| x.as_bool()).unwrap_or(false) {
        a = a.von_innen();
    }
    a.client = Some(QUELLE.into());
    a
}

/// Checks an answer against `erwartet` and gives back how many things were
/// checked. A block that checks nothing is red.
fn pruefen(name: &str, e: &Value, gab: &Antwort, frueher: &BTreeMap<String, Vec<u8>>) -> usize {
    for k in e.as_object().expect("erwartet ist ein Objekt").keys() {
        assert!(BEKANNT.contains(&k.as_str()), "{name}: unbekannte Pruefart {k}");
    }
    let mut n = 0;
    assert_eq!(gab.status as u64, e["status"].as_u64().unwrap(), "{name}: Status");
    n += 1;
    if let Some(z) = e.get("kopfzeilen").and_then(|x| x.as_object()) {
        for (k, v) in z {
            let hat = gab.kopf(k).map(|s| s.to_string());
            if v.as_str() == Some("<sekunden>") {
                let s: u64 = hat.as_deref().and_then(|s| s.parse().ok())
                    .unwrap_or_else(|| panic!("{name}: {k} ist keine ganze Zahl: {hat:?}"));
                assert!(s > 0, "{name}: {k} ist 0");
            } else {
                assert_eq!(hat.as_deref(), v.as_str(), "{name}: Kopfzeile {k}");
            }
            n += 1;
        }
    }
    let json = || gab.als_json().unwrap_or_else(|| panic!("{name}: Koerper ist kein JSON"));
    if let Some(f) = e.get("felder").and_then(|x| x.as_array()) {
        let mut haben: Vec<String> = json().as_object().expect("Objekt").keys().cloned().collect();
        haben.sort();
        let mut wollen: Vec<String> = f.iter().map(|x| x.as_str().unwrap().to_string()).collect();
        wollen.sort();
        assert_eq!(haben, wollen, "{name}: Felder");
        n += 1;
    }
    if let Some(g) = e.get("felder_gleich").and_then(|x| x.as_object()) {
        let j = json();
        for (k, v) in g {
            assert_eq!(&j[k], v, "{name}: Feld {k}");
            n += 1;
        }
    }
    if let Some(b) = e.get("salt_bytes").and_then(|x| x.as_u64()) {
        let salz = json()["salt"].as_str().map(|s| s.to_string()).expect("salt");
        assert_eq!(base64_lesen(&salz).expect("salt ist base64").len() as u64, b, "{name}: salt_bytes");
        n += 1;
    }
    if let Some(k) = e.get("koerper") {
        assert_eq!(&json(), k, "{name}: Koerper");
        n += 1;
    }
    if let Some(w) = e.get("gleich_wie").and_then(|x| x.as_str()) {
        let vorher = frueher.get(w).unwrap_or_else(|| panic!("{name}: {w} lief nicht vorher"));
        assert_eq!(&gab.body, vorher, "{name}: Koerper wie {w}");
        n += 1;
    }
    if let Some(w) = e.get("salt_ungleich_wie").and_then(|x| x.as_str()) {
        let vorher = frueher.get(w).unwrap_or_else(|| panic!("{name}: {w} lief nicht vorher"));
        let jenes: Value = serde_json::from_slice(vorher).expect("JSON des verwiesenen Falls");
        let dieses = json();
        assert!(dieses["salt"].is_string() && jenes["salt"].is_string(), "{name}: ohne salt");
        assert_ne!(dieses["salt"], jenes["salt"], "{name}: dasselbe Salz wie {w}");
        n += 1;
    }
    n
}

#[test]
fn the_file_is_the_one_taken_over_and_belongs_to_version_6() {
    let d = datei();
    assert_eq!(d["vertrag_sha256"].as_str(), Some(VERTRAG_V6_DIGEST),
               "die Faelle sind aus einem anderen Vertrag geschrieben");
    assert_ne!(maer_sync::contract::DIGEST, VERTRAG_V6_DIGEST, "the text carries the addition katalog-1 now");
    assert_eq!(d["faelle"].as_array().unwrap().len(), 25, "Faelle");
    assert_eq!(d["ablaeufe"].as_array().unwrap().len(), 9, "Ablaeufe");
    for f in d["faelle"].as_array().unwrap() {
        assert!(!f["vertrag"].as_str().unwrap_or("").trim().is_empty(), "ohne Vertragszeile: {}", f["name"]);
    }
}

#[test]
fn every_case_of_the_second_author_is_answered_as_written() {
    let d = datei();
    let faelle = d["faelle"].as_array().unwrap();
    let nach_name: BTreeMap<&str, &Value> =
        faelle.iter().map(|f| (f["name"].as_str().unwrap(), f)).collect();
    let mut geprueft = 0;
    for f in faelle {
        let name = f["name"].as_str().unwrap();
        let mut st = aufbauen(f["anwendung"].as_str().unwrap());
        let leer = BTreeMap::new();
        let mut frueher = BTreeMap::new();
        // Both run on the same state right before it (see above).
        for art in ["gleich_wie", "salt_ungleich_wie"] {
            if let Some(w) = f["erwartet"].get(art).and_then(|x| x.as_str()) {
                let vor = nach_name.get(w).unwrap_or_else(|| panic!("{name}: {w} gibt es nicht"));
                let a = anfrage(&vor["anfrage"], &st, &leer);
                let gab = st.app.http(&a);
                frueher.insert(w.to_string(), gab.body.clone());
            }
        }
        let a = anfrage(&f["anfrage"], &st, &leer);
        let gab = st.app.http(&a);
        let n = pruefen(name, &f["erwartet"], &gab, &frueher);
        assert!(n > 0, "{name}: nichts geprueft");
        geprueft += 1;
    }
    assert_eq!(geprueft, faelle.len());
}

#[test]
fn every_sequence_of_the_second_author_runs_as_written() {
    let d = datei();
    let ablaeufe = d["ablaeufe"].as_array().unwrap();
    let mut schritte_gesamt = 0;
    for ab in ablaeufe {
        let aname = ab["name"].as_str().unwrap();
        let schritte = ab["schritte"].as_array().expect("schritte");
        let anw = schritte[0]["anwendung"].as_str().unwrap();
        assert!(schritte.iter().all(|s| s["anwendung"].as_str() == Some(anw)),
                "{aname}: ein Ablauf laeuft auf EINEM Stand");
        let mut st = aufbauen(anw);
        let mut gemerkt = BTreeMap::new();
        let frueher = BTreeMap::new();
        for s in schritte {
            let sname = format!("{aname} / {}", s["name"].as_str().unwrap());
            let mal = s.get("wiederhole").and_then(|x| x.as_u64()).unwrap_or(1);
            for i in 0..mal {
                let a = anfrage(&s["anfrage"], &st, &gemerkt);
                let gab = st.app.http(&a);
                pruefen(&format!("{sname} #{}", i + 1), &s["erwartet"], &gab, &frueher);
                if let Some(m) = s["erwartet"].get("merke").and_then(|x| x.as_str()) {
                    let z = gab.als_json().and_then(|j| j["token"].as_str().map(|t| t.to_string()))
                        .unwrap_or_else(|| panic!("{sname}: kein Zeichen zum Merken"));
                    gemerkt.insert(m.to_string(), z);
                }
            }
            schritte_gesamt += 1;
        }
    }
    assert!(schritte_gesamt >= ablaeufe.len());
}
