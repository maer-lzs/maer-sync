// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The store of the sessions, driven directly: that two sessions share no keys,
//! that a failed handshake costs nothing, that a proof needs a living session.
//!
//! The clock is set by the test, so an hour of silence takes no hour.

use std::sync::{Arc, Mutex};

use maer_sync::authorization::zufall;
use maer_sync::handshake::HandshakeState;
use maer_sync::identity::public_of;
use maer_sync::sessions::Limits;
use maer_sync::sitzungsladen::{SessionStore, SitzungsFehler};

fn schluessel() -> [u8; 32] {
    let mut k = [0u8; 32];
    k.copy_from_slice(&zufall(32).expect("Zufall"));
    k
}

/// A store with a clock that stands still until somebody sets it.
struct Uhr(Arc<Mutex<f64>>);

impl Uhr {
    fn stellen(&self, wann: f64) { *self.0.lock().expect("Uhr") = wann; }
}

fn laden_mit_uhr(limits: Limits) -> (SessionStore, Uhr) {
    let uhr = Arc::new(Mutex::new(1000.0));
    let lesen = uhr.clone();
    (SessionStore::mit(limits, Box::new(move || *lesen.lock().expect("Uhr"))), Uhr(uhr))
}

/// A handshake from the side of the client, as a device sends it.
fn erste_nachricht(fremd: &[u8; 32], prologue: &[u8]) -> (HandshakeState, Vec<u8>) {
    let mut rufer = HandshakeState::new(true, prologue, None, Some(*fremd), None)
        .expect("Rufer");
    let erst = rufer.write_message(b"").expect("erste Nachricht");
    (rufer, erst)
}

#[test]
fn two_sessions_share_no_keys() {
    // A message of one session must not open in the other one.
    let privat = schluessel();
    let mut laden = SessionStore::new();

    let (mut r1, e1) = erste_nachricht(&public_of(&privat), b"");
    let (n1, a1, _) = laden.open(&e1, &privat, b"").expect("erste Sitzung");
    r1.read_message(&a1).expect("Antwort");
    let (mut hin1, _) = r1.split();

    let (mut r2, e2) = erste_nachricht(&public_of(&privat), b"");
    let (n2, a2, _) = laden.open(&e2, &privat, b"").expect("zweite Sitzung");
    r2.read_message(&a2).expect("Antwort");
    let (mut hin2, _) = r2.split();

    assert_ne!(n1, n2, "zwei Sitzungen, zwei Namen");

    let brief = hin1.encrypt_with_ad(b"", b"fuer die erste").expect("siegeln");
    assert!(laden.unseal(&n1, &brief, b"").is_ok(), "in ihrer eigenen Sitzung geht er auf");

    let brief2 = hin2.encrypt_with_ad(b"", b"fuer die zweite").expect("siegeln");
    assert!(matches!(laden.unseal(&n1, &brief2, b""), Err(SitzungsFehler::Chiffre(_))),
            "ein Brief der zweiten Sitzung darf in der ersten NICHT aufgehen");
}

#[test]
fn a_different_prologue_never_becomes_a_session() {
    // The prologue binds the handshake to something both already know. If the two
    // sides differ in it, nothing may come of it.
    let privat = schluessel();
    let mut laden = SessionStore::new();
    let (_, erst) = erste_nachricht(&public_of(&privat), b"ein anderer anfang");
    assert!(laden.open(&erst, &privat, b"").is_err(),
            "ein Handschlag mit fremdem Prologue wird keine Sitzung");
    assert_eq!(laden.len(), 0, "und er hinterlaesst auch nichts");
}

#[test]
fn a_failed_handshake_costs_the_store_nothing() {
    // Who does not bring the exchange to its end leaves nothing behind, which is
    // why a flood of failed ones costs nothing.
    let privat = schluessel();
    let mut laden = SessionStore::new();
    for unsinn in [&b""[..], b"zu kurz", &[0u8; 31][..], &[7u8; 200][..]] {
        assert!(laden.open(unsinn, &privat, b"").is_err(), "das ist kein Handschlag");
    }
    assert_eq!(laden.len(), 0, "und der Laden ist leer geblieben");
}

#[test]
fn a_real_message_keeps_the_session_alive() {
    // The time of the last use moves on success, and only then.
    let privat = schluessel();
    let grenzen = Limits { idle_seconds: 100.0, unproven_idle_seconds: 100.0,
                           max_age_seconds: 10_000.0, capacity: 8 };
    let (mut laden, uhr) = laden_mit_uhr(grenzen);
    let (mut rufer, erst) = erste_nachricht(&public_of(&privat), b"");
    let (name, antwort, _) = laden.open(&erst, &privat, b"").expect("Sitzung");
    rufer.read_message(&antwort).expect("Antwort");
    let (mut hin, _) = rufer.split();

    uhr.stellen(1090.0);
    let brief = hin.encrypt_with_ad(b"", b"noch da").expect("siegeln");
    assert!(laden.unseal(&name, &brief, b"").is_ok(), "innerhalb der Frist geht sie auf");

    // Without the use it would be dead at 1101; with it the time runs anew.
    uhr.stellen(1185.0);
    let brief2 = hin.encrypt_with_ad(b"", b"immer noch").expect("siegeln");
    assert!(laden.unseal(&name, &brief2, b"").is_ok(),
            "die echte Nachricht hat die Frist neu gestellt");

    uhr.stellen(1300.0);
    let brief3 = hin.encrypt_with_ad(b"", b"jetzt nicht mehr").expect("siegeln");
    assert!(matches!(laden.unseal(&name, &brief3, b""), Err(SitzungsFehler::Unbekannt(_))),
            "nach der Frist ist sie zu Ende");
}

#[test]
fn a_proof_needs_a_living_session() {
    let privat = schluessel();
    let grenzen = Limits { idle_seconds: 50.0, unproven_idle_seconds: 50.0,
                           max_age_seconds: 10_000.0, capacity: 8 };
    let (mut laden, uhr) = laden_mit_uhr(grenzen);
    let (_, erst) = erste_nachricht(&public_of(&privat), b"");
    let (name, _, _) = laden.open(&erst, &privat, b"").expect("Sitzung");

    assert!(laden.prove(&name).is_ok(), "solange sie lebt, geht es");
    uhr.stellen(1100.0);
    assert!(laden.prove(&name).is_err(), "auf eine tote Sitzung nicht");
    assert!(laden.prove("gibtsnicht").is_err(), "und auf eine erfundene auch nicht");
}

#[test]
fn two_sessions_never_share_a_name() {
    // The name is no secret, but a name that can be guessed would let a stranger
    // keep the sessions of others from being swept, or push them out.
    let privat = schluessel();
    let mut laden = SessionStore::new();
    let mut namen = std::collections::BTreeSet::new();
    for _ in 0..24 {
        let (_, erst) = erste_nachricht(&public_of(&privat), b"");
        let (name, _, _) = laden.open(&erst, &privat, b"").expect("Sitzung");
        assert_eq!(name.len(), 32, "sechzehn Byte als Hex");
        assert!(name.chars().all(|c| c.is_ascii_hexdigit()), "nur Hex: {name}");
        assert!(namen.insert(name), "ein Name kam zweimal");
    }
    assert_eq!(namen.len(), 24);
}

#[test]
fn a_name_nobody_made_is_unknown() {
    let mut laden = SessionStore::new();
    assert!(laden.is_empty());
    assert!(matches!(laden.unseal("gibtsnicht", b"egal", b""),
                     Err(SitzungsFehler::Unbekannt(_))));
    assert!(matches!(laden.seal("gibtsnicht", b"egal", b""),
                     Err(SitzungsFehler::Unbekannt(_))));
    assert!(!laden.is_live("gibtsnicht"));
}

#[test]
fn a_session_past_its_age_is_dropped_at_once() {
    // Not only at the next sweep: it can never be used again, and keeping it would
    // let a stranger keep a name alive by asking for it.
    let privat = schluessel();
    let grenzen = Limits { idle_seconds: 50.0, unproven_idle_seconds: 50.0,
                           max_age_seconds: 10_000.0, capacity: 8 };
    let (mut laden, uhr) = laden_mit_uhr(grenzen);
    let (_, erst) = erste_nachricht(&public_of(&privat), b"");
    let (name, _, _) = laden.open(&erst, &privat, b"").expect("Sitzung");
    assert_eq!(laden.len(), 1);

    uhr.stellen(1100.0);
    assert!(!laden.is_live(&name), "sie ist zu Ende");
    assert_eq!(laden.len(), 0, "und schon weg, ohne dass jemand gefegt hat");
}

#[test]
fn a_flood_does_not_let_the_store_grow() {
    let privat = schluessel();
    let grenzen = Limits { idle_seconds: 10_000.0, unproven_idle_seconds: 10_000.0,
                           max_age_seconds: 100_000.0, capacity: 4 };
    let (mut laden, _uhr) = laden_mit_uhr(grenzen);
    for _ in 0..40 {
        let (_, erst) = erste_nachricht(&public_of(&privat), b"");
        laden.open(&erst, &privat, b"").expect("Sitzung");
        assert!(laden.len() <= 4, "der Laden waechst ueber seine Decke: {}", laden.len());
    }
    assert_eq!(laden.len(), 4, "und er bleibt voll, nicht leer");
}

/// Noise does not keep a session alive. Otherwise a stranger who knows a name
/// could hold the session of its owner open for as long as nonsense is sent, and
/// the limit would be none.
#[test]
fn noise_does_not_keep_a_session_alive() {
    let privat = schluessel();
    let grenzen = Limits { idle_seconds: 100.0, unproven_idle_seconds: 100.0,
                           max_age_seconds: 10_000.0, capacity: 8 };
    let (mut laden, uhr) = laden_mit_uhr(grenzen);
    let (mut rufer, erst) = erste_nachricht(&public_of(&privat), b"");
    let (name, antwort, _) = laden.open(&erst, &privat, b"").expect("Sitzung");
    rufer.read_message(&antwort).expect("Antwort");
    let (mut hin, _) = rufer.split();

    // Shortly before the limit: nonsense under its name. It is refused.
    uhr.stellen(1090.0);
    assert!(matches!(laden.unseal(&name, b"kein siegel", b""),
                     Err(SitzungsFehler::Chiffre(_))),
            "Unsinn geht nicht auf");
    assert!(laden.is_live(&name), "und die Sitzung ueberlebt ihn");

    // Had the nonsense moved the time, the session would still be alive here.
    uhr.stellen(1150.0);
    let brief = hin.encrypt_with_ad(b"", b"echt").expect("siegeln");
    assert!(matches!(laden.unseal(&name, &brief, b""), Err(SitzungsFehler::Unbekannt(_))),
            "der Unsinn darf die Frist NICHT gestellt haben");
}

/// Two sockets may listen in one session. The one that leaves does not take the
/// session from the one that stays.
#[test]
fn a_session_is_held_until_the_last_of_its_listeners_has_left() {
    let privat = schluessel();
    let grenzen = Limits { idle_seconds: 50.0, unproven_idle_seconds: 50.0,
                           max_age_seconds: 10_000.0, capacity: 8 };
    let (mut laden, uhr) = laden_mit_uhr(grenzen);
    let (_, erst) = erste_nachricht(&public_of(&privat), b"");
    let (name, _, _) = laden.open(&erst, &privat, b"").expect("Sitzung");
    assert!(!laden.is_empty());
    laden.hold(&name);
    laden.hold(&name);
    laden.let_go(&name);
    uhr.stellen(2000.0);
    assert!(laden.is_live(&name), "one of them still listens");
    laden.let_go(&name);
    uhr.stellen(2049.0);
    assert!(laden.is_live(&name), "the silence begins with the last one that leaves");
    uhr.stellen(2050.0);
    assert!(!laden.is_live(&name));
}

/// The short limit is for a handshake that has not proven anything yet: it is to
/// be cheap and quickly gone. As soon as a sign-in or a token has shown who asks,
/// the long one holds.
#[test]
fn a_proven_session_outlives_the_short_limit() {
    let privat = schluessel();
    let grenzen = Limits { idle_seconds: 500.0, unproven_idle_seconds: 50.0,
                           max_age_seconds: 10_000.0, capacity: 8 };
    let (mut laden, uhr) = laden_mit_uhr(grenzen);

    let (_, e1) = erste_nachricht(&public_of(&privat), b"");
    let (ohne_beweis, _, _) = laden.open(&e1, &privat, b"").expect("Sitzung");
    let (_, e2) = erste_nachricht(&public_of(&privat), b"");
    let (mit_beweis, _, _) = laden.open(&e2, &privat, b"").expect("Sitzung");
    laden.prove(&mit_beweis).expect("beweisen");

    // Within the short limit both are alive.
    uhr.stellen(1040.0);
    assert!(laden.is_live(&ohne_beweis), "vor der kurzen Frist lebt auch der Handschlag");
    assert!(laden.is_live(&mit_beweis));

    // After it they part.
    uhr.stellen(1100.0);
    assert!(!laden.is_live(&ohne_beweis), "der Handschlag faellt nach der kurzen Frist");
    assert!(laden.is_live(&mit_beweis), "die bewiesene Sitzung nicht");

    // It does not live forever either.
    uhr.stellen(1600.0);
    assert!(!laden.is_live(&mit_beweis), "nach der langen Frist faellt auch sie");
}

/// What `give_way` is there for: a handshake gives way before a session that has
/// already proven who asks. A hundred times the cap, because a few rounds could
/// be a lucky arrangement.
#[test]
fn a_flood_does_not_push_out_a_proven_session() {
    let privat = schluessel();
    let grenzen = Limits { idle_seconds: 10_000.0, unproven_idle_seconds: 10_000.0,
                           max_age_seconds: 100_000.0, capacity: 5 };
    let (mut laden, uhr) = laden_mit_uhr(grenzen);
    let (_, erst) = erste_nachricht(&public_of(&privat), b"");
    let (meine, _, _) = laden.open(&erst, &privat, b"").expect("Sitzung");
    laden.prove(&meine).expect("beweisen");

    for round in 0..500 {
        // Every stranger comes later than the last use of the proven one.
        uhr.stellen(1001.0 + f64::from(round));
        let (_, e) = erste_nachricht(&public_of(&privat), b"");
        laden.open(&e, &privat, b"").expect("Sitzung");
        assert!(laden.len() <= 5, "der Laden waechst ueber seine Decke: {}", laden.len());
    }
    assert!(laden.is_live(&meine),
            "ein Fremder, der immer weiter fragt, darf ein Geraet nicht verdraengen, \
das schon bewiesen hat, wer es ist");
}
