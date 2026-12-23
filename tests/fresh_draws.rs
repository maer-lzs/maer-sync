// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Every value the service has to draw is drawn, each one by itself.
//!
//! The vectors hand in the random values, so they are green whatever the
//! service draws, and a round trip agrees with itself on a constant too. Here
//! the same input goes in twice, and everything but the one value is held fast:
//! otherwise a second value that differs would cover for the first.

mod common;

use common::{Host, SECRET};
use maer_sync::authorization::{einmal_passwort, hex_lesen, new_token, zufall};
use maer_sync::handshake::{dh, HandshakeState, SymmetricState, PROTOCOL_NAME_HYBRID};
use maer_sync::identity::public_of;
use maer_sync::kennung::{make_new, open_identity, read_key};
use maer_sync::signin::{NewPassword, Offer};
use maer_sync::sitzungsladen::SessionStore;
use maer_sync::store::{Anmeldung, Store, DEFAULT_KEEP};
use maer_sync::wege::Anfrage;

const STATIC: [u8; 32] = [11; 32];
const EPHEMERAL: [u8; 32] = [12; 32];
const SEED: [u8; 64] = [13; 64];
const M: [u8; 32] = [14; 32];
/// Where the key stands in a message, and the sealed KEM field of each.
const KEY: std::ops::Range<usize> = 0..32;
const E1: std::ops::Range<usize> = 32..32 + 1184 + 16;
const EKEM1: std::ops::Range<usize> = 32..32 + 1088 + 16;

/// No place holds the same byte in all of them: a value that is drawn in part
/// differs as a whole and has places that never move. Eight drawn ones agree
/// at some place of 64 with a chance of one in 10^15.
fn every_place_moves(what: &str, drawn: &[Vec<u8>]) {
    assert!(drawn.len() >= 8 && !drawn[0].is_empty(), "{what}: too few to say anything");
    for place in 0..drawn[0].len() {
        assert!(drawn.iter().any(|d| d[place] != drawn[0][place]), "{what}: byte {place} never moves");
    }
}

fn eight(mut draw: impl FnMut() -> Vec<u8>) -> Vec<Vec<u8>> { (0..8).map(|_| draw()).collect() }

// ------------------------------------------------ The source

#[test]
fn the_source_draws_every_byte_it_is_asked_for() {
    for n in [16, 32, 64] {
        let drawn = eight(|| zufall(n).unwrap());
        assert!(drawn.iter().all(|d| d.len() == n));
        every_place_moves("the source", &drawn);
    }
}

// ------------------------------------------------ The handshakes

/// The first message of a device, with what is handed in held fast.
fn first(hybrid: bool, ephemeral: Option<[u8; 32]>, seed: Option<[u8; 64]>) -> Vec<u8> {
    let to = Some(public_of(&STATIC));
    let mut device = if hybrid { HandshakeState::new_hybrid(true, b"", None, to, ephemeral, seed, None) }
                     else { HandshakeState::new(true, b"", None, to, ephemeral) }.unwrap();
    device.write_message(b"").unwrap()
}

/// The reply of the service to one and the same first message.
fn reply(hybrid: bool, ephemeral: Option<[u8; 32]>, m: Option<[u8; 32]>) -> Vec<u8> {
    let own = Some(STATIC);
    let mut service = if hybrid { HandshakeState::new_hybrid(false, b"", own, None, ephemeral, None, m) }
                      else { HandshakeState::new(false, b"", own, None, ephemeral) }.unwrap();
    service.read_message(&first(hybrid, Some(EPHEMERAL), Some(SEED))).unwrap();
    service.write_message(b"").unwrap()
}

#[test]
fn the_service_draws_the_randomness_of_its_kem_for_every_reply() {
    let (a, b) = (reply(true, Some(EPHEMERAL), None), reply(true, Some(EPHEMERAL), None));
    assert_eq!(a[KEY], b[KEY], "the key is held fast, or this measures nothing");
    assert_ne!(a[EKEM1], b[EKEM1]);
}

#[test]
fn the_service_draws_its_ephemeral_key_for_every_reply() {
    assert_eq!(reply(true, Some(EPHEMERAL), Some(M)), reply(true, Some(EPHEMERAL), Some(M)), "nothing else is drawn");
    assert_ne!(reply(true, None, Some(M))[KEY], reply(true, None, Some(M))[KEY], "hybrid");
    assert_ne!(reply(false, None, None)[KEY], reply(false, None, None)[KEY], "without the KEM");
}

#[test]
fn a_device_draws_the_seed_of_its_kem_key_for_every_handshake() {
    let (a, b) = (first(true, Some(EPHEMERAL), None), first(true, Some(EPHEMERAL), None));
    assert_eq!(a[KEY], b[KEY], "the key is held fast, or this measures nothing");
    assert_ne!(a[E1], b[E1]);
}

#[test]
fn a_device_draws_its_ephemeral_key_for_every_handshake() {
    assert_eq!(first(true, Some(EPHEMERAL), Some(SEED)), first(true, Some(EPHEMERAL), Some(SEED)), "nothing else is drawn");
    assert_ne!(first(true, None, Some(SEED))[KEY], first(true, None, Some(SEED))[KEY], "hybrid");
    assert_ne!(first(false, None, None)[KEY], first(false, None, None)[KEY], "without the KEM");
}

/// The KEM ciphertext inside a reply. The key it was sealed with is another in
/// every reply, so only opened does it say anything about `m`.
fn kem_ciphertext(to: &[u8; 32], first: &[u8], reply: &[u8]) -> Vec<u8> {
    let mut s = SymmetricState::new(PROTOCOL_NAME_HYBRID);
    s.mix_hash(b"");
    s.mix_hash(to);
    s.mix_hash(&first[KEY]);
    s.mix_key(&dh(&EPHEMERAL, to));
    s.decrypt_and_hash(&first[E1]).unwrap();
    s.decrypt_and_hash(&first[E1.end..]).unwrap();
    let mut theirs = [0u8; 32];
    theirs.copy_from_slice(&reply[KEY]);
    s.mix_hash(&theirs);
    s.mix_key(&dh(&EPHEMERAL, &theirs));
    s.decrypt_and_hash(&reply[EKEM1]).unwrap()
}

/// The same through the paths, where nobody hands anything in.
#[test]
fn the_same_first_message_twice_gets_two_replies_that_share_nothing() {
    for hybrid in [false, true] {
        let mut h = Host::new();
        let to = public_of(&h.key);
        let mut device = if hybrid { HandshakeState::new_hybrid(true, b"", None, Some(to), Some(EPHEMERAL), Some(SEED), None) }
                         else { HandshakeState::new(true, b"", None, Some(to), Some(EPHEMERAL)) }.unwrap();
        let first = device.write_message(b"").unwrap();
        let path = if hybrid { "/v2/session" } else { "/v1/session" };
        let mut ask = || {
            let a = h.app.http(&Anfrage::neu("POST", path).mit_koerper(&first));
            assert_eq!(a.status, 200, "{path}");
            (a.kopf("x-maer-session").unwrap().to_string(), a.body)
        };
        let ((name_a, a), (name_b, b)) = (ask(), ask());
        assert_ne!(name_a, name_b, "{path}: the name");
        assert_ne!(a[KEY], b[KEY], "{path}: the ephemeral key");
        if hybrid {
            assert_ne!(kem_ciphertext(&to, &first, &a), kem_ciphertext(&to, &first, &b), "the randomness of the KEM");
        }
    }
}

/// Names that differ inside one store could be counted. The first name of a
/// store differs from the first name of the next one only when it is drawn.
#[test]
fn the_name_of_a_session_is_drawn_and_not_counted() {
    let message = first(false, Some(EPHEMERAL), None);
    let names = eight(|| hex_lesen(&SessionStore::new().open(&message, &STATIC, b"").unwrap().0).expect("a name in hex"));
    assert_eq!(names[0].len(), 16);
    every_place_moves("the name", &names);
}

// ------------------------------------------------ The store

/// The salt inside the stored form of an account.
fn salt_of(store: &Store, owner: &str) -> String {
    let form: String = store.db.query_row("SELECT secret FROM accounts WHERE owner=?1", [owner], |r| r.get(0)).unwrap();
    salt_in(&form)
}

fn salt_in(form: &str) -> String {
    let salt = form.split('$').nth(4).expect("the stored form names its salt");
    assert_eq!(salt.len(), 32, "sixteen bytes: {form}");
    salt.to_string()
}

fn change(store: &mut Store, owner: &str) {
    let new = NewPassword { salt: vec![7; 16], rounds: 600_000, proof: vec![9; 32] };
    let check = store.sign_in_check(owner, "d", Offer::Secret(SECRET.into()), Some(new)).unwrap();
    assert!(matches!(store.sign_in_finish(check.derive()).unwrap(), Anmeldung::Zeichen(_)));
}

/// The same password for two accounts, at each of the places that store one:
/// what is stored must not tell that they are the same.
#[test]
fn every_stored_form_has_a_salt_of_its_own() {
    let mut h = Host::new();
    let store = &mut h.app.store;
    store.create_account("bodo", SECRET).unwrap();
    assert_ne!(salt_of(store, "anna"), salt_of(store, "bodo"), "a new account");
    for owner in ["anna", "bodo"] { change(store, owner); }
    assert_ne!(salt_of(store, "anna"), salt_of(store, "bodo"), "a change of password");
    for owner in ["anna", "bodo"] { store.zuruecksetzen(owner).unwrap().unwrap(); }
    assert_ne!(salt_of(store, "anna"), salt_of(store, "bodo"), "a reset");
    let other = Host::new().app.store.decoy().unwrap();
    assert_ne!(salt_in(&store.decoy().unwrap()), salt_in(&other), "the form nothing fits");
}

#[test]
fn a_one_time_password_is_drawn_at_every_place_and_for_every_reset() {
    let drawn: Vec<_> = (0..24).map(|_| einmal_passwort().unwrap().into_bytes()).collect();
    every_place_moves("the one-time password", &drawn);
    // Of 2400 letters one of the 22 is missing by chance once in 10^47.
    let letters: std::collections::BTreeSet<u8> = (0..100).flat_map(|_| einmal_passwort().unwrap().into_bytes()).collect();
    assert!(letters.iter().eq(maer_sync::authorization::EINMAL_ALPHABET), "every letter of the alphabet: {letters:?}");
    let mut h = Host::new();
    let mut reset = || h.app.store.zuruecksetzen("anna").unwrap().unwrap();
    assert_ne!(reset(), reset());
}

/// A name nobody has gets the same salt for as long as the store lasts, or the
/// question asked twice would tell it apart from an account. Another store has
/// a secret of its own behind it, or anybody could reckon the salts and tell.
#[test]
fn a_made_up_salt_stays_in_its_store_and_differs_from_that_of_another() {
    let (mut one, mut other) = (Host::new(), Host::new());
    let ask = |s: &mut Store| s.salz_fuer("nobody").unwrap().salt;
    let here = ask(&mut one.app.store);
    assert_eq!(ask(&mut one.app.store), here, "asked twice");
    assert_eq!(ask(&mut one.beside()), here, "opened again");
    assert_ne!(ask(&mut other.app.store), here, "another store");
    let secret = |h: &Host| h.app.store.db.query_row("SELECT value FROM meta WHERE key='salt_secret'", [], |r| r.get::<_, String>(0)).unwrap();
    assert_ne!(secret(&one), secret(&other));
}

#[test]
fn a_token_is_drawn_for_every_sign_in() {
    every_place_moves("the token", &eight(|| hex_lesen(&new_token().unwrap()).unwrap()));
    // The first sign-in at each of two hosts: a count would give both the same.
    assert_ne!(Host::new().token(), Host::new().token());
    let mut h = Host::new();
    assert_ne!(h.token(), h.token(), "the same device again");
}

// ------------------------------------------------ The key of the service

#[test]
fn the_key_of_a_service_is_drawn_at_its_first_start_and_when_it_is_turned() {
    let hosts = [Host::new(), Host::new()];
    let folder = |h: &Host| h.path.with_extension("key.d");
    let mut keys = vec![];
    for h in &hosts {
        let place = folder(h).join("identity.key");
        let mut store = Store::open(h.path.to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
        keys.push(open_identity(&mut store, &place).unwrap().0);
        make_new(&mut store, &place).unwrap();
        keys.push(read_key(&place).unwrap().expect("a key is there"));
    }
    for h in &hosts { std::fs::remove_dir_all(folder(h)).unwrap(); }
    let different: std::collections::BTreeSet<_> = keys.iter().collect();
    assert_eq!(different.len(), 4, "two first keys and two that took their place");
}

#[test]
fn a_folder_for_a_rehearsal_has_a_name_nobody_can_foresee() {
    let h = Host::new();
    let parent = h.path.with_extension("rehearsal.d");
    std::fs::create_dir_all(&parent).unwrap();
    let names = eight(|| {
        let made = maer_sync::befehle::rehearsal_folder(&parent).unwrap();
        // Gone before the next one, so nothing but the draw makes them differ.
        std::fs::remove_dir(&made).unwrap();
        hex_lesen(made.file_name().unwrap().to_str().unwrap().rsplit_once('-').unwrap().1).expect("hex")
    });
    std::fs::remove_dir_all(&parent).unwrap();
    every_place_moves("the folder", &names);
}
