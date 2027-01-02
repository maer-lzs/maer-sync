// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The gates of the service that no recorded case drives: the limit on a body,
//! the settings, the encoding of a scope, a token that was withdrawn, and two
//! owners kept apart.
//!
//! Where a write is refused, the store is asked too: a 401 is half of the
//! promise, and the other half is that nothing was written.

mod common;

use common::Tokens;
use maer_sync::authorization::zufall;
use maer_sync::handshake::HandshakeState;
use maer_sync::identity::{fingerprint, public_of};
use maer_sync::store::Store;
use maer_sync::wege::{read_settings, Anfrage, App, DEFAULT_MAX_BODY_BYTES, GRENZE, PLAIN_WAYS};

struct Stand { app: App, zeichen: String, privat: [u8; 32], wo: std::path::PathBuf }

fn aufbauen() -> Stand {
    let besitzer = "anna";
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nr = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let wo = std::env::temp_dir().join(format!("tore-{}-{nr}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&wo);
    let mut laden = Store::open(wo.to_str().unwrap(), maer_sync::store::DEFAULT_KEEP, None)
        .expect("Laden");
    laden.create_account(besitzer, "ein hinreichend langes geheimnis").expect("Konto");
    let zeichen = laden.issue_token(besitzer, "ein hinreichend langes geheimnis", "g1")
        .unwrap().unwrap();
    let mut privat = [0u8; 32];
    privat.copy_from_slice(&zufall(32).unwrap());
    let abdruck = fingerprint(&public_of(&privat)).unwrap();
    Stand { app: App::neu(laden).mit_kennung(privat, &abdruck), zeichen, privat, wo }
}

fn schrieb(zeichen: &str, frage: &str, koerper: &[u8]) -> Anfrage {
    Anfrage::neu("PUT", "/v1/doc/playback").mit_frage(frage)
        .mit_kopf("authorization", &format!("Bearer {zeichen}"))
        .mit_kopf("x-maer-format", "1")
        .mit_koerper(koerper)
}

// ------------------------------------------------- the store, not the answer

#[test]
fn a_write_without_a_token_never_reaches_the_store() {
    let mut st = aufbauen();
    let gab = st.app.http(&Anfrage::neu("PUT", "/v1/doc/playback")
        .mit_frage("scope=g1").mit_kopf("x-maer-format", "1")
        .mit_koerper(br#"{"a": 1}"#));
    assert_eq!(gab.status, 401);
    // The other half of the promise. A 401 after which the document is there
    // all the same would be worse than no check at all.
    assert_eq!(st.app.store.current("anna", "playback", "g1").unwrap().is_none(), true,
               "nach einer 401 darf im Laden nichts liegen");
}

#[test]
fn a_document_cannot_be_seen_or_changed_by_another_account() {
    let mut st = aufbauen();
    let bodos = st.app.store.create_account("bodo", "ein ganz anderes langes geheimnis")
        .and_then(|_| st.app.store.issue_token("bodo", "ein ganz anderes langes geheimnis", "gx"))
        .expect("Konto").expect("Zeichen");
    let z = st.zeichen.clone();

    assert_eq!(st.app.http(&schrieb(&z, "scope=g1", br#"{"a": 1}"#)).status, 200);

    // Bodo asks for the same path with the same scope.
    let gab = st.app.http(&Anfrage::neu("GET", "/v1/doc/playback").mit_frage("scope=g1")
        .mit_kopf("authorization", &format!("Bearer {bodos}")));
    assert_eq!(gab.status, 404, "fuer Bodo gibt es das Dokument nicht");
    // A write of his leaves Anna's document as it is.
    assert_eq!(st.app.http(&schrieb(&bodos, "scope=g1", br#"{"b": 2}"#)).status, 200);
    let annas = st.app.store.current("anna", "playback", "g1").unwrap().expect("Annas Stand");
    assert_eq!(annas.body, br#"{"a": 1}"#, "Annas Dokument ist unveraendert");
}

#[test]
fn a_withdrawn_token_stops_working() {
    let mut st = aufbauen();
    let z = st.zeichen.clone();
    assert_eq!(st.app.http(&schrieb(&z, "scope=g1", br#"{"a": 1}"#)).status, 200);

    let abdruck = maer_sync::authorization::token_digest(&z);
    st.app.store.revoke_token(&abdruck);

    let gab = st.app.http(&Anfrage::neu("GET", "/v1/doc/playback").mit_frage("scope=g1")
        .mit_kopf("authorization", &format!("Bearer {z}")));
    assert_eq!(gab.status, 401, "das widerrufene Zeichen traegt nicht mehr");
    assert_eq!(gab.grund().as_deref(), Some("not authorized"));
}

#[test]
fn a_shrink_is_declared_with_a_one_and_with_nothing_else() {
    let mut st = aufbauen();
    let z = st.zeichen.clone();
    let mut etag = "1".to_string();
    assert_eq!(st.app.http(&schrieb(&z, "scope=g1", format!("\"{}\"", "a".repeat(1000)).as_bytes())).status, 200);
    for (declared, status) in [(None, 409), (Some("0"), 409), (Some(""), 409), (Some("true"), 409), (Some("11"), 409), (Some("1"), 200)] {
        let mut a = schrieb(&z, "scope=g1", b"1").mit_kopf("if-match", &etag);
        if let Some(d) = declared { a = a.mit_kopf("x-maer-declared-shrink", d); }
        let gab = st.app.http(&a);
        assert_eq!(gab.status, status, "{declared:?}");
        etag = gab.kopf("etag").expect("the version").to_string();
    }
    assert_eq!(st.app.store.current("anna", "playback", "g1").unwrap().unwrap().body, b"1");
}

#[test]
fn a_write_may_leave_half_of_a_document_and_not_less() {
    let of = |size: usize| format!("\"{}\"", "a".repeat(size - 2)).into_bytes();
    for (size, status) in [(499, 409), (500, 200)] {
        let mut st = aufbauen();
        let z = st.zeichen.clone();
        assert_eq!(st.app.http(&schrieb(&z, "scope=g1", &of(1000))).status, 200);
        assert_eq!(st.app.http(&schrieb(&z, "scope=g1", &of(size)).mit_kopf("if-match", "1")).status, status, "{size} of 1000");
    }
}

// ------------------------------------------------------------ the limit on a body

#[test]
fn a_body_above_the_limit_is_413_and_never_reaches_the_store() {
    let mut st = aufbauen();
    st.app.max_body_bytes = 64;
    let z = st.zeichen.clone();
    let gross = format!("{{\"a\": \"{}\"}}", "x".repeat(200));
    let gab = st.app.http(&schrieb(&z, "scope=g1", gross.as_bytes()));
    assert_eq!(gab.status, 413);
    assert_eq!(gab.grund().as_deref(), Some("the document is larger than this host takes"));
    assert!(st.app.store.current("anna", "playback", "g1").unwrap().is_none(),
            "nach einer 413 darf im Laden nichts liegen");
    // Just below it goes through, or this case would only measure a wall.
    assert_eq!(st.app.http(&schrieb(&z, "scope=g1", br#"{"a": 1}"#)).status, 200);
}

#[test]
fn a_limit_is_a_number_above_zero_and_anything_else_is_said() {
    let of = |v: &str| read_settings(None, Some(v));
    for (value, limit) in [("4096", 4096), ("  4096  ", 4096), ("1", 1), ("", DEFAULT_MAX_BODY_BYTES)] {
        let s = of(value);
        assert_eq!((s.max_body_bytes, s.unread.len()), (limit, 0), "{value:?}: {:?}", s.unread);
    }
    // A slip of the pen does not stop the service: a limit of nothing would
    // refuse every write. It is said, with the name to look for.
    for value in ["4k", "10MB", "-1", "0"] {
        let s = of(value);
        assert_eq!(s.max_body_bytes, DEFAULT_MAX_BODY_BYTES, "{value:?}");
        assert!(s.unread.len() == 1 && s.unread[0].contains(GRENZE) && s.unread[0].contains(value), "{:?}", s.unread);
    }
}

#[test]
fn the_plain_ways_close_on_a_word_for_no_and_an_unknown_word_is_said() {
    let of = |v: &str| read_settings(Some(v), None);
    let unset = read_settings(None, None);
    assert!(unset.plain_ways && unset.unread.is_empty(), "without a word they stay open");
    for off in ["off", "0", "no", "false", "OFF", "False", "off ", "\toff\n"] {
        let s = of(off);
        assert!(!s.plain_ways && s.unread.is_empty(), "{off:?}");
    }
    for on in ["on", "1", "yes", "true", "On", ""] {
        let s = of(on);
        assert!(s.plain_ways && s.unread.is_empty(), "{on:?}: {:?}", s.unread);
    }
    for unknown in ["disabled", "aus", "of"] {
        let s = of(unknown);
        assert!(s.plain_ways, "{unknown:?}: devices that only speak the plain ways go on");
        assert!(s.unread.len() == 1 && s.unread[0].contains(PLAIN_WAYS) && s.unread[0].contains(unknown), "{:?}", s.unread);
    }
}

// ----------------------------------------------------- the scope on the wire

#[test]
fn a_scope_with_an_encoded_colon_finds_its_own_document() {
    // The id of a device carries a colon, and a client that encodes it has to
    // find its own document again.
    let mut st = aufbauen();
    let z = st.zeichen.clone();
    // Only what a scope may hold can be encoded here: `[A-Za-z0-9._:-]`.
    assert_eq!(st.app.http(&schrieb(&z, "scope=geraet%3A1", br#"{"a": 1}"#)).status, 200);

    let gab = st.app.http(&Anfrage::neu("GET", "/v1/doc/playback")
        .mit_frage("scope=geraet%3A1")
        .mit_kopf("authorization", &format!("Bearer {z}")));
    assert_eq!(gab.status, 200, "derselbe kodierte Bereich findet es wieder");
    assert_eq!(gab.body, br#"{"a": 1}"#);

    // The name that is not encoded means the same document. Otherwise one
    // device would stand under two addresses.
    let roh = st.app.http(&Anfrage::neu("GET", "/v1/doc/playback")
        .mit_frage("scope=geraet:1")
        .mit_kopf("authorization", &format!("Bearer {z}")));
    assert_eq!(roh.status, 200, "kodiert und roh sind derselbe Bereich");
    assert_eq!(roh.body, br#"{"a": 1}"#);
}

// ---------------------------------------------------------------- the handshake

#[test]
fn a_handshake_for_another_key_is_refused() {
    let mut st = aufbauen();
    let fremder = {
        let mut k = [0u8; 32];
        k.copy_from_slice(&zufall(32).unwrap());
        k
    };
    let mut rufer = HandshakeState::new(true, b"", None, Some(public_of(&fremder)), None)
        .expect("Rufer");
    let erst = rufer.write_message(b"").expect("erste Nachricht");
    let gab = st.app.http(&Anfrage::neu("POST", "/v1/session").mit_koerper(&erst));
    assert_eq!(gab.status, 400);
    assert_eq!(gab.grund().as_deref(), Some("this is not a handshake"),
               "und er sagt nicht, WIE weit der Rufer gekommen ist");
}

#[test]
fn an_empty_body_is_no_handshake() {
    let mut st = aufbauen();
    let gab = st.app.http(&Anfrage::neu("POST", "/v1/session").mit_koerper(b""));
    assert_eq!(gab.status, 400);
    assert_eq!(gab.grund().as_deref(), Some("this is not a handshake"));
}

// --------------------------------------------------------- inside and outside

#[test]
fn a_token_from_inside_holds_outside_and_the_other_way_round() {
    // The tunnel is a way and not a second world: what holds inside holds
    // outside.
    let mut st = aufbauen();
    st.app.plain_ways = true;
    let privat = st.privat;

    let mut rufer = HandshakeState::new(true, b"", None, Some(public_of(&privat)), None).unwrap();
    let erst = rufer.write_message(b"").unwrap();
    let auf = st.app.http(&Anfrage::neu("POST", "/v1/session").mit_koerper(&erst));
    let sname = auf.kopf("x-maer-session").unwrap().to_string();
    rufer.read_message(&auf.body).unwrap();
    let (mut hin, mut her) = rufer.split();

    // Sign in inside the session.
    let kopf = serde_json::json!({ "method": "POST", "target": "/v1/token" });
    let koerper = br#"{"owner": "anna", "secret": "ein hinreichend langes geheimnis"}"#;
    let roh = maer_sync::frames::pack(&kopf, koerper).unwrap();
    let gab = st.app.http(&Anfrage::neu("POST", "/v1/session")
        .mit_kopf("x-maer-session", &sname)
        .mit_koerper(&hin.encrypt_with_ad(b"", &roh).unwrap()));
    let klar = her.decrypt_with_ad(b"", &gab.body).unwrap();
    let (_, innen) = maer_sync::frames::unpack(&klar).unwrap();
    let innen_zeichen = serde_json::from_slice::<serde_json::Value>(&innen).unwrap()
        ["token"].as_str().unwrap().to_string();

    // Read with it from outside.
    assert_eq!(st.app.http(&schrieb(&innen_zeichen, "scope=g1", br#"{"a": 1}"#)).status, 200,
               "das innen geholte Zeichen traegt aussen");

    // The other way round: the token from outside holds inside.
    let z = st.zeichen.clone();
    let kopf2 = serde_json::json!({ "method": "GET",
        "target": "/v1/doc/playback?scope=g1",
        "headers": { "authorization": format!("Bearer {z}") } });
    let roh2 = maer_sync::frames::pack(&kopf2, b"").unwrap();
    let gab2 = st.app.http(&Anfrage::neu("POST", "/v1/session")
        .mit_kopf("x-maer-session", &sname)
        .mit_koerper(&hin.encrypt_with_ad(b"", &roh2).unwrap()));
    let klar2 = her.decrypt_with_ad(b"", &gab2.body).unwrap();
    let (kopf_zurueck, _) = maer_sync::frames::unpack(&klar2).unwrap();
    assert_eq!(kopf_zurueck["status"].as_u64(), Some(200),
               "das aussen geholte Zeichen traegt innen");
    let _ = st.wo;
}

// ------------------------------------------------------------- the backup

#[test]
fn the_accounts_travel_with_the_backup() {
    // The rehearsal compares documents and says nothing about the accounts. A
    // store that came back without them would be of no use: nobody could sign in.
    let mut st = aufbauen();
    let z = st.zeichen.clone();
    assert_eq!(st.app.http(&schrieb(&z, "scope=g1", br#"{"a": 1}"#)).status, 200);

    let kopie = std::env::temp_dir().join(format!("tore-kopie-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&kopie);
    let urteil = maer_sync::befehle::backup_and_rehearse(&st.app.store, kopie.to_str().unwrap());
    assert!(urteil.passed(), "die Probe muss durchgehen: {}", urteil.reason);

    let zurueck = Store::open(kopie.to_str().unwrap(), maer_sync::store::DEFAULT_KEEP, None)
        .expect("die Kopie oeffnet als Laden");
    assert_eq!(zurueck.owner_of_token(&maer_sync::authorization::token_digest(&z)).unwrap(),
               Some("anna".to_string()),
               "das Zeichen und damit das Konto sind mitgereist");
    let _ = std::fs::remove_file(&kopie);
}
