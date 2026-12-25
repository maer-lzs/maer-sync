// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Version 6, one secret: every promise of the contract that the service bears.
//!
//! The cases follow the contract and not the code: every paragraph that promises
//! an answer has at least one. Where the service cannot check a promise (the
//! normal form of a password it never sees), the case abstains and says why.

mod common;

use common::Tokens;
use std::sync::{Arc, Mutex};

use maer_sync::authorization::{
    hash_proof, proof_matches, zufall, EINMAL_ALPHABET, EINMAL_LAENGE, MIN_ROUNDS, SALT_BYTES,
};
use maer_sync::frames::{pack, unpack};
use maer_sync::handshake::HandshakeState;
use maer_sync::identity::{fingerprint, public_of};
use maer_sync::store::Store;
use maer_sync::versuche::{adresse_aus, vertraute_aus, Versuche, FENSTER_S, GRENZE};
use maer_sync::wege::{base64, base64_lesen, Anfrage, Antwort, App};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const BESITZER: &str = "anna";
const ALT: &str = "ein hinreichend langes geheimnis";
const QUELLE: &str = "203.0.113.7:40000";

// ------------------------------------------------------------ Setting up

fn laden() -> Store {
    static ZAEHLER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nr = ZAEHLER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let wo = std::env::temp_dir().join(format!("ein-geheimnis-{}-{nr}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&wo);
    Store::open(wo.to_str().unwrap(), maer_sync::store::DEFAULT_KEEP, None).expect("Laden")
}

struct Stand {
    app: App,
    uhr: Arc<Mutex<f64>>,
    privat: [u8; 32],
}

/// An account in the form of version 5, a service with a key of its own, and a
/// clock the test sets.
fn aufbauen() -> Stand {
    let mut l = laden();
    l.create_account(BESITZER, ALT).expect("Konto");
    let mut privat = [0u8; 32];
    privat.copy_from_slice(&zufall(32).expect("Zufall"));
    let abdruck = fingerprint(&public_of(&privat)).expect("Abdruck");
    let uhr = Arc::new(Mutex::new(1_000_000.0));
    let u = Arc::clone(&uhr);
    let mut app = App::neu(l).mit_kennung(privat, &abdruck)
        .mit_uhr(Box::new(move || *u.lock().unwrap()));
    app.plain_ways = true;
    Stand { app, uhr, privat }
}

/// A request a session has unsealed, from one address.
fn innen(method: &str, pfad: &str, koerper: Value) -> Anfrage {
    let mut a = Anfrage::neu(method, pfad).mit_koerper(koerper.to_string().as_bytes()).von_innen();
    a.client = Some(QUELLE.into());
    a
}

fn salz_fragen(app: &mut App, owner: &str) -> Value {
    let mut a = Anfrage::neu("GET", "/v1/salt").mit_frage(&format!("owner={owner}")).von_innen();
    a.client = Some(QUELLE.into());
    let gab = app.http(&a);
    assert_eq!(gab.status, 200, "das Salz antwortet fuer jeden Namen");
    gab.als_json().expect("JSON")
}

/// A new password as its proof: 32 bytes that stand for what the device derives
/// from a password. The service never sees more than that.
fn beweis(n: u8) -> Vec<u8> { vec![n; 32] }

fn neu_json(salz: &[u8], b: &[u8]) -> Value {
    json!({ "proof": base64(b), "salt": base64(salz), "kdf": "pbkdf2-hmac-sha256", "rounds": 600000 })
}

fn umziehen(app: &mut App, b: &[u8]) -> Antwort {
    app.http(&innen("POST", "/v1/password", json!({
        "owner": BESITZER, "device": "geraet-neu",
        "current": { "secret": ALT }, "new": neu_json(&[7u8; 16], b) })))
}

fn anmelden_beweis(app: &mut App, b: &[u8]) -> Antwort {
    app.http(&innen("POST", "/v1/token",
                    json!({ "owner": BESITZER, "proof": base64(b), "device": "geraet-neu" })))
}

fn zeichen_aus(gab: &Antwort) -> String {
    gab.als_json().and_then(|j| j["token"].as_str().map(|s| s.to_string())).expect("ein Zeichen")
}

fn lesen_mit(app: &mut App, zeichen: &str) -> Antwort {
    app.http(&Anfrage::neu("GET", "/v1/doc/playback").mit_frage("scope=g1")
        .mit_kopf("authorization", &format!("Bearer {zeichen}")))
}

// ------------------------------------------------ The vectors

const VEKTOR_DIGEST: &str = "1b796ce806b708a7f9ce07b5c06f6696395915d294d9136c00872d338c410cb9";

fn vektoren() -> Value {
    let roh = std::fs::read("vektoren/sign-in-v6.json").expect("vektoren/sign-in-v6.json");
    let d: String = Sha256::digest(&roh).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(d, VEKTOR_DIGEST, "die Vektoren sind nicht die, die beide Seiten vereinbart haben");
    serde_json::from_slice(&roh).expect("JSON")
}

fn hex(s: &str) -> Vec<u8> {
    maer_sync::authorization::hex_lesen(s).expect("hex")
}

/// PBKDF2-HMAC-SHA256 after RFC 8018, for this test alone.
///
/// The service never reckons PBKDF2 itself; here it only checks that the vectors
/// both sides share are right. The HMAC comes from `hkdf`, which hands it on.
/// Checked against RFC 7914, section 11, so a mistake here does not look like a
/// mistake of the vectors.
fn pbkdf2(passwort: &[u8], salz: &[u8], runden: u32, laenge: usize) -> Vec<u8> {
    use hkdf::hmac::{Hmac, KeyInit, Mac};
    let mac = || <Hmac<Sha256> as KeyInit>::new_from_slice(passwort).expect("jede Laenge geht");
    let mut aus = Vec::new();
    let mut block: u32 = 1;
    while aus.len() < laenge {
        let mut m = mac();
        m.update(salz);
        m.update(&block.to_be_bytes());
        let mut u = m.finalize().into_bytes().to_vec();
        let mut t = u.clone();
        for _ in 1..runden {
            let mut m = mac();
            m.update(&u);
            u = m.finalize().into_bytes().to_vec();
            for (a, b) in t.iter_mut().zip(&u) { *a ^= b; }
        }
        aus.extend_from_slice(&t);
        block += 1;
    }
    aus.truncate(laenge);
    aus
}

fn hkdf_info(m: &[u8], info: &str) -> Vec<u8> {
    let hk = hkdf::Hkdf::<Sha256>::new(None, m);
    let mut aus = vec![0u8; 32];
    hk.expand(info.as_bytes(), &mut aus).expect("32 Byte");
    aus
}

#[test]
fn the_pbkdf2_of_this_test_gives_the_published_value() {
    // RFC 7914, section 11: PBKDF2-HMAC-SHA256, P="passwd", S="salt", c=1.
    let will = hex("55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc\
49ca9cccf179b645991664b39d77ef317c71b845b1e30bd509112041d3a19783");
    assert_eq!(pbkdf2(b"passwd", b"salt", 1, 64), will,
               "the PBKDF2 of this witness computes wrong; its verdicts on the vectors would count for nothing");
}

#[test]
fn the_shared_vectors_hold_as_far_as_the_service_can_reckon_them() {
    let v = vektoren();
    assert_eq!(v["kdf"], "pbkdf2-hmac-sha256");
    let liste = v["vectors"].as_array().expect("vectors");
    assert!(liste.len() >= 3, "nur {} Vektoren", liste.len());
    let (mut gedehnt_geprueft, mut enthalten) = (0, 0);
    for f in liste {
        let name = f["name"].as_str().unwrap();
        let m = hex(f["stretched_hex"].as_str().unwrap());
        let sign_in = hex(f["sign_in_hex"].as_str().unwrap());
        let feed = hex(f["feed_hex"].as_str().unwrap());
        assert_eq!(f["rounds"].as_u64(), Some(MIN_ROUNDS), "{name}: Runden");

        // What the service can reckon itself: the two derivations from M, and that
        // `proof` on the wire is exactly `sign_in`.
        assert_eq!(hkdf_info(&m, "maer sign in v1"), sign_in, "{name}: sign_in aus M");
        assert_eq!(hkdf_info(&m, "maer feed auth v2"), feed, "{name}: feed aus M");
        assert_ne!(sign_in, feed, "{name}: Anmelden und Feed muessen verschieden sein");
        assert_eq!(base64(&sign_in), f["proof_base64"].as_str().unwrap(), "{name}: base64");
        assert_eq!(base64_lesen(f["proof_base64"].as_str().unwrap()).unwrap(), sign_in);

        // What it stores of it: the proof fits its form, and one bit beside it
        // does not.
        let form = hash_proof(&sign_in, &[3u8; SALT_BYTES]).expect("Form");
        assert!(proof_matches(&form, &sign_in), "{name}: der gespeicherte Beweis passt nicht");
        let mut daneben = sign_in.clone();
        daneben[0] ^= 1;
        assert!(!proof_matches(&form, &daneben), "{name}: ein Bit daneben passt trotzdem");

        // P, S -> M. The service cannot reckon the normal form NFC, it never sees a
        // password. For an input of plain ASCII the normal form is the input itself;
        // for any other this case abstains instead of stretching the raw bytes.
        let roh = hex(f["password_utf8_hex"].as_str().unwrap());
        if roh.is_ascii() {
            let salz = hex(f["salt_hex"].as_str().unwrap());
            assert_eq!(pbkdf2(&roh, &salz, MIN_ROUNDS as u32, 32), m, "{name}: M aus P und S");
            gedehnt_geprueft += 1;
        } else {
            println!("enthalten: {name}: die Eingabe ist nicht ASCII, und NFC rechnet der Dienst nicht");
            enthalten += 1;
        }
    }
    // An abstention must never be all there is.
    assert!(gedehnt_geprueft >= 2, "nur {gedehnt_geprueft} Vektoren gedehnt, {enthalten} enthalten");
}

// ------------------------------------------------ The paths of version 6

#[test]
fn the_old_path_to_the_key_says_404_to_every_method() {
    let mut st = aufbauen();
    for m in ["GET", "POST", "PUT"] {
        let gab = st.app.http(&Anfrage::neu(m, "/v1/key"));
        assert_eq!(gab.status, 404, "{m} /v1/key");
        assert_eq!(gab.grund().as_deref(), Some("no such path"));
    }
    // With the plain ways closed too: the 404 stands before that gate, or an
    // app of version 5 would get a 426 and go on.
    st.app.plain_ways = false;
    assert_eq!(st.app.http(&Anfrage::neu("GET", "/v1/key")).status, 404);
}

#[test]
fn the_path_to_the_key_names_the_version_of_the_contract() {
    let mut st = aufbauen();
    let gab = st.app.http(&Anfrage::neu("GET", "/v2/key"));
    assert_eq!(gab.status, 200);
    assert_eq!(gab.kopf("x-maer-contract"), Some("6"));
    assert_eq!(gab.kopf("x-maer-contract"), Some(maer_sync::contract::VERSION));
    let j = gab.als_json().unwrap();
    assert!(j["key"].is_string() && j["fingerprint"].is_string());
    assert_eq!(st.app.http(&Anfrage::neu("POST", "/v2/key")).status, 405);
}

#[test]
fn the_sign_in_paths_speak_only_inside_a_session_whatever_the_switch_says() {
    let mut st = aufbauen();
    assert!(st.app.plain_ways, "Vorbedingung: die alten Wege sind AN");
    for (m, p) in [("POST", "/v1/token"), ("GET", "/v1/salt"), ("POST", "/v1/password")] {
        let gab = st.app.http(&Anfrage::neu(m, p).mit_koerper(
            json!({ "owner": BESITZER, "secret": ALT }).to_string().as_bytes()));
        assert_eq!(gab.status, 426, "{p} von aussen");
        assert_eq!(gab.grund().as_deref(), Some("the sign-in paths speak only inside a session"));
    }
}

#[test]
fn the_salt_looks_the_same_for_every_name_and_stays() {
    let mut st = aufbauen();
    let fremd1 = salz_fragen(&mut st.app, "niemand");
    let fremd2 = salz_fragen(&mut st.app, "niemand");
    let fremd3 = salz_fragen(&mut st.app, "auchniemand");
    assert_eq!(fremd1, fremd2, "dasselbe Schein-Salz bei jeder Frage");
    assert_ne!(fremd1["salt"], fremd3["salt"], "zwei Namen, zwei Schein-Salze");
    assert_eq!(base64_lesen(fremd1["salt"].as_str().unwrap()).unwrap().len(), 16);
    assert_eq!(fremd1["kdf"], "pbkdf2-hmac-sha256");
    assert_eq!(fremd1["rounds"], 600000);
    assert_eq!(fremd1["form"], "proof", "ein unbekannter Name sieht aus wie ein umgezogenes Konto");

    // The account in the form of version 5 is the one difference.
    assert_eq!(salz_fragen(&mut st.app, BESITZER)["form"], "secret");

    // After the move: the salt the device has chosen, and the same fields as for
    // an unknown name.
    assert_eq!(umziehen(&mut st.app, &beweis(1)).status, 200);
    let echt = salz_fragen(&mut st.app, BESITZER);
    assert_eq!(echt["salt"], base64(&[7u8; 16]));
    assert_eq!(echt["form"], "proof");
    let schluessel = |v: &Value| { let mut k: Vec<_> = v.as_object().unwrap().keys().cloned().collect(); k.sort(); k };
    assert_eq!(schluessel(&echt), schluessel(&fremd1));

    // The made-up salt outlives a restart: it stands in the store.
    let wieder = salz_fragen(&mut st.app, "niemand");
    assert_eq!(wieder, fremd1);
}

#[test]
fn asking_for_a_salt_without_an_owner_is_a_400() {
    let mut st = aufbauen();
    let gab = st.app.http(&Anfrage::neu("GET", "/v1/salt").von_innen());
    assert_eq!(gab.status, 400);
}

// ------------------------------------------------ Move, sign-in, change

#[test]
fn the_move_sets_the_proof_and_withdraws_every_other_token() {
    let mut st = aufbauen();
    let alt_zeichen = st.app.store.issue_token(BESITZER, ALT, "geraet-alt").unwrap().expect("Zeichen");
    assert_ne!(lesen_mit(&mut st.app, &alt_zeichen).status, 401, "Vorbedingung: das alte Zeichen gilt");

    let gab = umziehen(&mut st.app, &beweis(1));
    assert_eq!(gab.status, 200, "{:?}", gab.grund());
    let neu_zeichen = zeichen_aus(&gab);

    // The old token says why it no longer holds.
    let alt = lesen_mit(&mut st.app, &alt_zeichen);
    assert_eq!(alt.status, 401);
    assert_eq!(alt.kopf("x-maer-refusal"), Some("password-changed"));
    // An unknown token does not say that.
    let fremd = lesen_mit(&mut st.app, "unsinnszeichen");
    assert_eq!(fremd.status, 401);
    assert_eq!(fremd.kopf("x-maer-refusal"), None);
    // The new token holds (no document there: 404, but not 401).
    assert_eq!(lesen_mit(&mut st.app, &neu_zeichen).status, 404);

    // From here on only the proof signs in.
    assert_eq!(anmelden_beweis(&mut st.app, &beweis(1)).status, 200);
    assert_eq!(anmelden_beweis(&mut st.app, &beweis(2)).status, 401);
    let alt_form = st.app.http(&innen("POST", "/v1/token",
        json!({ "owner": BESITZER, "secret": ALT, "device": "x" })));
    assert_eq!(alt_form.status, 401, "das alte Passwort meldet ein umgezogenes Konto nicht mehr an");
    // A second move with the old password is none.
    assert_eq!(umziehen(&mut st.app, &beweis(3)).status, 401);

    let k = st.app.store.konto(BESITZER).unwrap().unwrap();
    assert_eq!(k.form, "proof");
    assert!(k.umgezogen.is_some());
    let formen: Vec<String> = st.app.store.geraete(BESITZER).unwrap().into_iter()
        .map(|(g, f, _)| format!("{g}={f}")).collect();
    assert!(formen.contains(&"geraet-neu=proof".to_string()), "{formen:?}");
    assert!(formen.contains(&"geraet-alt=secret".to_string()), "{formen:?}");
}

#[test]
fn a_change_with_the_proof_withdraws_the_tokens_after_the_move_too() {
    let mut st = aufbauen();
    let erst = zeichen_aus(&umziehen(&mut st.app, &beweis(1)));
    let zweit = zeichen_aus(&anmelden_beweis(&mut st.app, &beweis(1)));
    let gab = st.app.http(&innen("POST", "/v1/password", json!({
        "owner": BESITZER, "device": "geraet-w",
        "current": { "proof": base64(&beweis(1)) }, "new": neu_json(&[9u8; 16], &beweis(4)) })));
    assert_eq!(gab.status, 200, "{:?}", gab.grund());
    for z in [&erst, &zweit] {
        let a = lesen_mit(&mut st.app, z);
        assert_eq!((a.status, a.kopf("x-maer-refusal")), (401, Some("password-changed")));
    }
    assert_eq!(anmelden_beweis(&mut st.app, &beweis(1)).status, 401, "der alte Beweis gilt nicht mehr");
    assert_eq!(anmelden_beweis(&mut st.app, &beweis(4)).status, 200);
    assert_eq!(salz_fragen(&mut st.app, BESITZER)["salt"], base64(&[9u8; 16]));
}

#[test]
fn a_wrong_current_secret_is_401_and_changes_nothing() {
    let mut st = aufbauen();
    let gab = st.app.http(&innen("POST", "/v1/password", json!({
        "owner": BESITZER, "device": "d", "current": { "secret": "falsch" },
        "new": neu_json(&[1u8; 16], &beweis(1)) })));
    assert_eq!(gab.status, 401);
    assert_eq!(st.app.store.konto(BESITZER).unwrap().unwrap().form, "secret");
    // A proof to an account that has not moved yet: 401 as well.
    let gab = st.app.http(&innen("POST", "/v1/password", json!({
        "owner": BESITZER, "device": "d", "current": { "proof": base64(&beweis(1)) },
        "new": neu_json(&[1u8; 16], &beweis(1)) })));
    assert_eq!(gab.status, 401);
    // An unknown account.
    let gab = st.app.http(&innen("POST", "/v1/password", json!({
        "owner": "niemand", "device": "d", "current": { "secret": ALT },
        "new": neu_json(&[1u8; 16], &beweis(1)) })));
    assert_eq!(gab.status, 401);
}

#[test]
fn an_unreadable_new_secret_is_400_before_anything_is_checked() {
    let mut st = aufbauen();
    let gut = neu_json(&[1u8; 16], &beweis(1));
    let mut faelle = Vec::new();
    let mut f = gut.clone(); f["salt"] = json!(base64(&[1u8; 15])); faelle.push(("Salz 15 Byte", f));
    let mut f = gut.clone(); f["rounds"] = json!(599999); faelle.push(("Runden unter 600000", f));
    let mut f = gut.clone(); f["proof"] = json!(base64(&[1u8; 31])); faelle.push(("Beweis 31 Byte", f));
    let mut f = gut.clone(); f["kdf"] = json!("argon2id"); faelle.push(("anderes Verfahren", f));
    let mut f = gut.clone(); f.as_object_mut().unwrap().remove("salt"); faelle.push(("ohne Salz", f));
    for (name, neu) in faelle {
        let gab = st.app.http(&innen("POST", "/v1/password", json!({
            "owner": BESITZER, "device": "d", "current": { "secret": ALT }, "new": neu })));
        assert_eq!(gab.status, 400, "{name}");
    }
    // None of them touched the account, and none was a failed attempt.
    assert_eq!(st.app.store.konto(BESITZER).unwrap().unwrap().form, "secret");
    assert_eq!(st.app.versuche.anzahl(), 0);
}

// ------------------------------------------------ The one-time password

#[test]
fn the_one_time_password_is_good_for_a_change_only() {
    let mut st = aufbauen();
    let erst = zeichen_aus(&umziehen(&mut st.app, &beweis(1)));
    let einmal = st.app.store.zuruecksetzen(BESITZER).unwrap().expect("es gibt das Konto");
    assert_eq!(einmal.len(), EINMAL_LAENGE);
    assert!(einmal.bytes().all(|b| EINMAL_ALPHABET.contains(&b)), "{einmal}");
    assert!(einmal.chars().count() >= 12, "mindestens zwoelf Zeichen, auch hier");

    // Every token is withdrawn, and the account calls itself `secret`.
    let a = lesen_mit(&mut st.app, &erst);
    assert_eq!((a.status, a.kopf("x-maer-refusal")), (401, Some("password-changed")));
    assert_eq!(salz_fragen(&mut st.app, BESITZER)["form"], "secret");
    // The old proof no longer signs in.
    assert_eq!(anmelden_beweis(&mut st.app, &beweis(1)).status, 401);

    // Signing in with the one-time password: 428 and no token.
    let gab = st.app.http(&innen("POST", "/v1/token",
        json!({ "owner": BESITZER, "secret": einmal, "device": "d" })));
    assert_eq!(gab.status, 428);
    assert!(gab.als_json().unwrap().get("token").is_none(), "aus 428 entsteht kein Zeichen");
    // A wrong one is the ordinary refusal.
    let gab = st.app.http(&innen("POST", "/v1/token",
        json!({ "owner": BESITZER, "secret": "FALSCHFALSCHFALSCHFALSCH", "device": "d" })));
    assert_eq!(gab.status, 401);

    // The change with it goes through, and then only the new proof holds.
    let gab = st.app.http(&innen("POST", "/v1/password", json!({
        "owner": BESITZER, "device": "geraet-r", "current": { "secret": einmal },
        "new": neu_json(&[5u8; 16], &beweis(6)) })));
    assert_eq!(gab.status, 200, "{:?}", gab.grund());
    let k = st.app.store.konto(BESITZER).unwrap().unwrap();
    assert!(!k.betreiber, "die Marke des Betreibers ist weg");
    assert_eq!(anmelden_beweis(&mut st.app, &beweis(6)).status, 200);
    let formen: Vec<(String, String, f64)> = st.app.store.geraete(BESITZER).unwrap();
    assert!(formen.iter().any(|(g, f, _)| g == "geraet-r" && f == "reset"), "{formen:?}");
}

#[test]
fn there_is_no_one_time_password_for_an_unknown_account() {
    let mut st = aufbauen();
    assert_eq!(st.app.store.zuruecksetzen("niemand").unwrap(), None);
}

// ------------------------------------------------ The limit on attempts

fn falsch(app: &mut App, owner: &str, von: &str) -> Antwort {
    let mut a = Anfrage::neu("POST", "/v1/token")
        .mit_koerper(json!({ "owner": owner, "secret": "falsch", "device": "d" }).to_string().as_bytes())
        .von_innen();
    a.client = Some(von.into());
    app.http(&a)
}

#[test]
fn ten_failed_attempts_block_the_pair_for_the_right_password_too() {
    let mut st = aufbauen();
    for i in 0..GRENZE {
        assert_eq!(falsch(&mut st.app, BESITZER, QUELLE).status, 401, "Versuch {}", i + 1);
    }
    let gab = falsch(&mut st.app, BESITZER, QUELLE);
    assert_eq!(gab.status, 429);
    let warte: u64 = gab.kopf("retry-after").expect("Retry-After").parse().expect("Sekunden");
    assert!(warte >= 1 && warte as f64 <= FENSTER_S, "{warte}");

    // Blocked means blocked, for the right password too: the block stands before
    // the comparison.
    let mut richtig = innen("POST", "/v1/token", json!({ "owner": BESITZER, "secret": ALT, "device": "d" }));
    richtig.client = Some(QUELLE.into());
    assert_eq!(st.app.http(&richtig).status, 429);
    // The same for the change of a password.
    let gab = st.app.http(&innen("POST", "/v1/password", json!({
        "owner": BESITZER, "device": "d", "current": { "secret": ALT },
        "new": neu_json(&[1u8; 16], &beweis(1)) })));
    assert_eq!(gab.status, 429);

    // Another address is another pair.
    assert_eq!(falsch(&mut st.app, BESITZER, "198.51.100.9:1").status, 401);

    // Open again after the window.
    *st.uhr.lock().unwrap() += FENSTER_S + 1.0;
    assert_eq!(st.app.http(&richtig).status, 200, "nach dem Fenster geht es wieder");
}

#[test]
fn an_unknown_name_counts_the_same() {
    let mut st = aufbauen();
    for _ in 0..GRENZE { assert_eq!(falsch(&mut st.app, "niemand", QUELLE).status, 401); }
    assert_eq!(falsch(&mut st.app, "niemand", QUELLE).status, 429,
               "sonst verriete die Grenze, wen es gibt");
}

#[test]
fn a_success_clears_the_count_of_the_pair() {
    let mut st = aufbauen();
    for _ in 0..GRENZE - 1 { falsch(&mut st.app, BESITZER, QUELLE); }
    let mut richtig = innen("POST", "/v1/token", json!({ "owner": BESITZER, "secret": ALT, "device": "d" }));
    richtig.client = Some(QUELLE.into());
    assert_eq!(st.app.http(&richtig).status, 200);
    for _ in 0..GRENZE - 1 {
        assert_eq!(falsch(&mut st.app, BESITZER, QUELLE).status, 401,
                   "nach dem Erfolg zaehlt das Paar von vorn");
    }
}

#[test]
fn the_address_comes_from_x_real_ip_only_behind_the_loopback() {
    // The list as it is without `MAER_SYNC_TRUSTED_PROXIES`.
    let v = vertraute_aus(None).unwrap();
    assert_eq!(adresse_aus(Some("127.0.0.1:51234"), Some("203.0.113.5"), &v), "203.0.113.5");
    assert_eq!(adresse_aus(Some("[::1]:51234"), Some("203.0.113.5"), &v), "203.0.113.5");
    // Straight from outside: the caller writes the header itself, so it does not
    // count.
    assert_eq!(adresse_aus(Some("198.51.100.2:4000"), Some("203.0.113.5"), &v), "198.51.100.2");
    // Without the port, or every connection would be a new pair.
    assert_eq!(adresse_aus(Some("198.51.100.2:4000"), None, &v), "198.51.100.2");
    assert_eq!(adresse_aus(Some("[2001:db8::1]:4000"), None, &v), "2001:db8::1");
    assert_eq!(adresse_aus(None, None, &v), "-");
    // Behind the loopback without the header: the loopback itself.
    assert_eq!(adresse_aus(Some("127.0.0.1:5"), None, &v), "127.0.0.1");
}

#[test]
fn behind_the_proxy_the_limit_tells_the_real_addresses_apart() {
    let mut st = aufbauen();
    let hinter = |app: &mut App, echt: &str| {
        let mut a = Anfrage::neu("POST", "/v1/token")
            .mit_koerper(json!({ "owner": BESITZER, "secret": "falsch" }).to_string().as_bytes())
            .mit_kopf("x-real-ip", echt).von_innen();
        a.client = Some("127.0.0.1:61000".into());
        app.http(&a).status
    };
    for _ in 0..GRENZE { hinter(&mut st.app, "203.0.113.1"); }
    assert_eq!(hinter(&mut st.app, "203.0.113.1"), 429);
    assert_eq!(hinter(&mut st.app, "203.0.113.2"), 401, "eine andere echte Adresse ist frei");
}

#[test]
fn the_number_of_counted_pairs_has_a_cap() {
    let mut v = Versuche::neu();
    for i in 0..(maer_sync::versuche::DECKEL + 50) {
        v.fehlschlag(&format!("n{i}"), "a", i as f64);
    }
    assert!(v.anzahl() <= maer_sync::versuche::DECKEL, "{}", v.anzahl());
}

// ------------------------------------------------ Inside the tunnel

#[test]
fn a_change_inside_the_tunnel_signs_in_and_the_path_to_the_key_stays_outside() {
    let mut st = aufbauen();
    st.app.plain_ways = false;
    let mut rufer = HandshakeState::new(true, b"", None, Some(public_of(&st.privat)), None).expect("Rufer");
    let erst = rufer.write_message(b"").expect("erste Nachricht");
    let auf = st.app.http(&Anfrage::neu("POST", "/v1/session").mit_koerper(&erst));
    assert_eq!(auf.status, 200);
    let sname = auf.kopf("x-maer-session").unwrap().to_string();
    rufer.read_message(&auf.body).expect("Antwort");
    let (mut hin, mut her) = rufer.split();

    let mut senden = |app: &mut App, kopf: Value, koerper: &[u8]| -> (u16, Value, Vec<u8>) {
        let roh = pack(&kopf, koerper).unwrap();
        let versiegelt = hin.encrypt_with_ad(b"", &roh).unwrap();
        let gab = app.http(&Anfrage::neu("POST", "/v1/session")
            .mit_kopf("x-maer-session", &sname).mit_koerper(&versiegelt));
        if gab.status != 200 { return (gab.status, Value::Null, gab.body); }
        let offen = her.decrypt_with_ad(b"", &gab.body).unwrap();
        let (k, b) = unpack(&offen).unwrap();
        (200, k, b)
    };

    let (aussen, _, _) = senden(&mut st.app, json!({ "method": "GET", "target": "/v2/key", "headers": {} }), b"");
    assert_eq!(aussen, 400, "der neue Schluesselweg wird innen nicht beantwortet");

    let koerper = json!({ "owner": BESITZER, "device": "tunnel", "current": { "secret": ALT },
                          "new": neu_json(&[2u8; 16], &beweis(8)) }).to_string();
    let (aussen, kopf, b) = senden(&mut st.app,
        json!({ "method": "POST", "target": "/v1/password", "headers": {} }), koerper.as_bytes());
    assert_eq!(aussen, 200);
    assert_eq!(kopf["status"], 200, "{}", String::from_utf8_lossy(&b));
    let z: Value = serde_json::from_slice(&b).unwrap();
    assert!(z["token"].is_string());

    // The session has proven who asks and goes on: a request with the new token
    // passes through the same one.
    let (aussen, kopf, _) = senden(&mut st.app, json!({
        "method": "GET", "target": "/v1/doc/playback?scope=g1",
        "headers": { "Authorization": format!("Bearer {}", z["token"].as_str().unwrap()) } }), b"");
    assert_eq!((aussen, kopf["status"].as_u64()), (200, Some(404)));
}

// ------------------------------------------------ What never stands in the log

#[test]
fn no_password_and_no_proof_stands_in_the_log() {
    let mut st = aufbauen();
    umziehen(&mut st.app, &beweis(1));
    st.app.http(&innen("POST", "/v1/token", json!({ "owner": BESITZER, "secret": ALT })));
    anmelden_beweis(&mut st.app, &beweis(2));
    for _ in 0..GRENZE + 1 { falsch(&mut st.app, BESITZER, QUELLE); }
    let alles: String = st.app.protokoll.iter().map(|z| z.satz.clone()).collect::<Vec<_>>().join("\n");
    assert!(!alles.is_empty(), "Vorbedingung: es gibt Zeilen");
    for geheim in [ALT.to_string(), base64(&beweis(1)), base64(&beweis(2)), "falsch".to_string()] {
        assert!(!alles.contains(&geheim), "im Protokoll steht ein Geheimnis: {geheim}");
    }
}
