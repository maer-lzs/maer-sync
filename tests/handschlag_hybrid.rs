// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The hybrid handshake of `/v2/session` (addition session-pq-1).
//!
//! First the vectors from `vektoren/noise-nkhfs.json`, both sides, byte for
//! byte. They were not made by this implementation: OpenSSL 3.5.10 produced
//! the ML-KEM values, RustCrypto ml-kem cross-checked them, and the Noise half
//! of the generator first reproduced both published NK vectors. A round trip
//! against itself only proves something after that.
//!
//! Then the witnesses for the service: a `/v1` device keeps connecting, and a
//! session name is valid on both paths.

mod common;

use common::Tokens;
use maer_sync::authorization::zufall;
use maer_sync::frames::{pack, unpack};
use maer_sync::handshake::{dh, HandshakeState, SymmetricState, PROTOCOL_NAME_HYBRID};
use maer_sync::identity::{fingerprint, public_of};
use maer_sync::store::Store;
use maer_sync::wege::{Anfrage, App};
use serde_json::Value;

fn vektoren() -> Value {
    let t = std::fs::read_to_string("vektoren/noise-nkhfs.json").expect("vektoren/noise-nkhfs.json");
    serde_json::from_str(&t).expect("JSON")
}

fn h(v: &Value) -> Vec<u8> {
    let s = v.as_str().expect("hex");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

fn fest<const N: usize>(v: &Value) -> [u8; N] {
    let b = h(v);
    let mut a = [0u8; N];
    a.copy_from_slice(&b);
    a
}

#[test]
fn there_are_two_vectors_and_they_carry_the_pattern_name() {
    let v = vektoren();
    let alle = v["vectors"].as_array().expect("vectors");
    // Only what is counted was read: an empty list would pass here.
    assert_eq!(alle.len(), 2);
    for x in alle {
        assert_eq!(x["protocol_name"].as_str().unwrap().as_bytes(), PROTOCOL_NAME_HYBRID);
    }
}

#[test]
fn the_service_matches_the_vectors_byte_for_byte() {
    let v = vektoren();
    for (i, x) in v["vectors"].as_array().unwrap().iter().enumerate() {
        let nachrichten = x["messages"].as_array().unwrap();
        let mut dienst = HandshakeState::new_hybrid(
            false, &h(&x["prologue"]), Some(fest(&x["resp_static"])), None,
            Some(fest(&x["resp_ephemeral"])), None, Some(fest(&x["resp_kem_randomness"])),
        ).expect("service");
        let nutzlast = dienst.read_message(&h(&nachrichten[0]["ciphertext"])).expect("first message");
        assert_eq!(nutzlast, h(&nachrichten[0]["payload"]), "vector {i}: payload of the first message");
        let antwort = dienst.write_message(&h(&nachrichten[1]["payload"])).expect("reply");
        assert_eq!(antwort, h(&nachrichten[1]["ciphertext"]), "vector {i}: the reply");
        assert_eq!(dienst.handshake_hash().to_vec(), h(&x["handshake_hash"]), "vector {i}: handshake hash");

        // After Split the service reads the even messages and writes the odd ones.
        let (mut schreiben, mut lesen) = dienst.split();
        let mut gezaehlt = 0;
        for (k, n) in nachrichten[2..].iter().enumerate() {
            if k % 2 == 0 {
                assert_eq!(lesen.decrypt_with_ad(b"", &h(&n["ciphertext"])).expect("open"),
                           h(&n["payload"]), "vector {i}: transport {k}");
            } else {
                assert_eq!(schreiben.encrypt_with_ad(b"", &h(&n["payload"])).expect("seal"),
                           h(&n["ciphertext"]), "vector {i}: transport {k}");
            }
            gezaehlt += 1;
        }
        assert_eq!(gezaehlt, 2, "vector {i}: two transport messages");
    }
}

#[test]
fn a_device_in_rust_matches_the_vectors_too() {
    // The device side as Swift and Kotlin will follow it: a device never
    // encapsulates, so it needs no fixed randomness, only the seed.
    let v = vektoren();
    for (i, x) in v["vectors"].as_array().unwrap().iter().enumerate() {
        let nachrichten = x["messages"].as_array().unwrap();
        let mut geraet = HandshakeState::new_hybrid(
            true, &h(&x["prologue"]), None, Some(fest(&x["resp_static_public"])),
            Some(fest(&x["init_ephemeral"])), Some(fest(&x["init_kem_seed"])), None,
        ).expect("device");
        let erst = geraet.write_message(&h(&nachrichten[0]["payload"])).expect("first");
        assert_eq!(erst, h(&nachrichten[0]["ciphertext"]), "vector {i}: the first message");
        assert_eq!(geraet.read_message(&h(&nachrichten[1]["ciphertext"])).expect("reply"),
                   h(&nachrichten[1]["payload"]), "vector {i}: payload of the reply");
        assert_eq!(geraet.handshake_hash().to_vec(), h(&x["handshake_hash"]), "vector {i}: handshake hash");
    }
}

#[test]
fn both_vectors_have_the_lengths_of_the_contract() {
    // message 0 is 32 + (1184 + 16) + (n + 16) = 1248 + n,
    // message 1 is 32 + (1088 + 16) + (n + 16) = 1152 + n.
    let v = vektoren();
    let mut counted = 0;
    for (i, x) in v["vectors"].as_array().unwrap().iter().enumerate() {
        let m = x["messages"].as_array().unwrap();
        let n0 = h(&m[0]["payload"]).len();
        let n1 = h(&m[1]["payload"]).len();
        assert_eq!(h(&m[0]["ciphertext"]).len(), 1248 + n0, "vector {i}: message 0");
        assert_eq!(h(&m[1]["ciphertext"]).len(), 1152 + n1, "vector {i}: message 1");
        counted += 1;
    }
    assert_eq!(counted, 2);
    // The two vectors differ in payload, so both ends of the formula are held:
    // vector 0 carries 16 bytes (1264 on the wire), vector 1 none (1248).
    assert_eq!(h(&v["vectors"][0]["messages"][0]["ciphertext"]).len(), 1264);
    assert_eq!(h(&v["vectors"][1]["messages"][0]["ciphertext"]).len(), 1248);
}

#[test]
fn a_flipped_byte_is_refused() {
    let v = vektoren();
    let weigerungen = v["refusals"].as_array().expect("refusals");
    assert_eq!(weigerungen.len(), 2);
    // The file counts vectors from 1, like the N in its labels: `"vector": 1`
    // is `v["vectors"][0]` here. Byte 132 lies in the sealed KEM field of
    // both messages (32..1232 and 32..1136).
    for w in weigerungen {
        assert_eq!(w["vector"].as_u64(), Some(1), "both refusals name the first vector");
    }
    let x = &v["vectors"][0];
    let nachrichten = x["messages"].as_array().unwrap();

    let mut erst = h(&nachrichten[0]["ciphertext"]);
    erst[weigerungen[0]["flip_byte_at"].as_u64().unwrap() as usize] ^= 1;
    let mut dienst = HandshakeState::new_hybrid(
        false, b"", Some(fest(&x["resp_static"])), None, None, None, None).unwrap();
    assert!(dienst.read_message(&erst).is_err(), "a flipped byte in the e1 field");

    let mut zweit = h(&nachrichten[1]["ciphertext"]);
    zweit[weigerungen[1]["flip_byte_at"].as_u64().unwrap() as usize] ^= 1;
    let mut geraet = HandshakeState::new_hybrid(
        true, b"", None, Some(fest(&x["resp_static_public"])),
        Some(fest(&x["init_ephemeral"])), Some(fest(&x["init_kem_seed"])), None).unwrap();
    geraet.write_message(&h(&nachrichten[0]["payload"])).unwrap();
    assert!(geraet.read_message(&zweit).is_err(), "a flipped byte in the KEM ciphertext");
}

#[test]
fn a_fresh_hybrid_pair_has_the_lengths_of_the_contract() {
    let mut statisch = [0u8; 32];
    statisch.copy_from_slice(&zufall(32).unwrap());
    let mut geraet = HandshakeState::new_hybrid(true, b"", None, Some(public_of(&statisch)), None, None, None).unwrap();
    let mut dienst = HandshakeState::new_hybrid(false, b"", Some(statisch), None, None, None, None).unwrap();
    let erst = geraet.write_message(b"").unwrap();
    assert_eq!(erst.len(), 1248, "device: 32 + (1184 + 16) + (0 + 16)");
    dienst.read_message(&erst).unwrap();
    let zweit = dienst.write_message(b"").unwrap();
    assert_eq!(zweit.len(), 1152, "service: 32 + (1088 + 16) + (0 + 16)");
    geraet.read_message(&zweit).unwrap();
    assert_eq!(geraet.handshake_hash(), dienst.handshake_hash());

    // Two fresh handshakes to the same service never look alike, not even in
    // the KEM part.
    let mut zweites = HandshakeState::new_hybrid(true, b"", None, Some(public_of(&statisch)), None, None, None).unwrap();
    assert_ne!(zweites.write_message(b"").unwrap()[32..], erst[32..]);
}

// ------------------------------------------------------------ the service

struct Stand {
    app: App,
    privat: [u8; 32],
    zeichen: String,
}

fn aufbauen() -> Stand {
    static ZAEHLER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nr = ZAEHLER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let wo = std::env::temp_dir().join(format!("hybrid-{}-{nr}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&wo);
    let mut laden = Store::open(wo.to_str().unwrap(), maer_sync::store::DEFAULT_KEEP, None).expect("store");
    laden.create_account("anna", "ein hinreichend langes geheimnis").expect("account");
    let zeichen = laden.issue_token("anna", "ein hinreichend langes geheimnis", "geraet-1")
        .expect("token").expect("issued");
    let mut privat = [0u8; 32];
    privat.copy_from_slice(&zufall(32).unwrap());
    let abdruck = fingerprint(&public_of(&privat)).expect("fingerprint");
    let mut app = App::neu(laden).mit_kennung(privat, &abdruck);
    app.plain_ways = false;
    Stand { app, privat, zeichen }
}

/// One handshake on `pfad`, hybrid or not. Returns the session name and the
/// device's two directions.
fn verbinden(st: &mut Stand, pfad: &str, hybrid: bool)
    -> (String, maer_sync::handshake::CipherState, maer_sync::handshake::CipherState)
{
    let mut geraet = if hybrid {
        HandshakeState::new_hybrid(true, b"", None, Some(public_of(&st.privat)), None, None, None).unwrap()
    } else {
        HandshakeState::new(true, b"", None, Some(public_of(&st.privat)), None).unwrap()
    };
    let erst = geraet.write_message(b"").unwrap();
    let auf = st.app.http(&Anfrage::neu("POST", pfad).mit_koerper(&erst));
    assert_eq!(auf.status, 200, "{pfad}: the handshake must be accepted");
    assert_eq!(auf.kopf("content-type"), Some("application/octet-stream"));
    let name = auf.kopf("x-maer-session").expect("session name").to_string();
    geraet.read_message(&auf.body).expect("reply");
    let (hin, her) = geraet.split();
    (name, hin, her)
}

/// One sealed request for the documents, over `pfad`.
fn lesen(st: &mut Stand, pfad: &str, name: &str,
         hin: &mut maer_sync::handshake::CipherState, her: &mut maer_sync::handshake::CipherState) -> u64 {
    let roh = pack(&serde_json::json!({
        "method": "GET", "target": "/v1/docs/stands",
        "headers": { "Authorization": format!("Bearer {}", st.zeichen) } }), b"").unwrap();
    let gab = st.app.http(&Anfrage::neu("POST", pfad)
        .mit_kopf("x-maer-session", name)
        .mit_koerper(&hin.encrypt_with_ad(b"", &roh).unwrap()));
    assert_eq!(gab.status, 200, "{pfad}: the session carries");
    let (kopf, _) = unpack(&her.decrypt_with_ad(b"", &gab.body).expect("unseal")).unwrap();
    kopf["status"].as_u64().unwrap()
}

#[test]
fn a_v1_device_keeps_connecting_as_before() {
    let mut st = aufbauen();
    let (name, mut hin, mut her) = verbinden(&mut st, "/v1/session", false);
    assert_eq!(lesen(&mut st, "/v1/session", &name, &mut hin, &mut her), 200,
               "the old path, unchanged");
}

#[test]
fn a_hybrid_device_connects_over_v2() {
    let mut st = aufbauen();
    let (name, mut hin, mut her) = verbinden(&mut st, "/v2/session", true);
    assert_eq!(lesen(&mut st, "/v2/session", &name, &mut hin, &mut her), 200);
}

#[test]
fn a_session_name_is_valid_on_both_paths() {
    // From /v2, carried on /v1 and then on /v2, with ONE counter.
    let mut st = aufbauen();
    let (name, mut hin, mut her) = verbinden(&mut st, "/v2/session", true);
    assert_eq!(lesen(&mut st, "/v1/session", &name, &mut hin, &mut her), 200, "v2 name on /v1");
    assert_eq!(lesen(&mut st, "/v2/session", &name, &mut hin, &mut her), 200, "v2 name on /v2");
    // And the other way: from /v1, carried on /v2.
    let (alt, mut hin1, mut her1) = verbinden(&mut st, "/v1/session", false);
    assert_eq!(lesen(&mut st, "/v2/session", &alt, &mut hin1, &mut her1), 200, "v1 name on /v2");
}

#[test]
fn a_handshake_of_the_wrong_kind_is_none() {
    let mut st = aufbauen();
    let mut klassisch = HandshakeState::new(true, b"", None, Some(public_of(&st.privat)), None).unwrap();
    let gab = st.app.http(&Anfrage::neu("POST", "/v2/session").mit_koerper(&klassisch.write_message(b"").unwrap()));
    assert_eq!(gab.status, 400, "an NK handshake on /v2");
    assert_eq!(gab.grund().as_deref(), Some("this is not a handshake"));

    let mut hybrid = HandshakeState::new_hybrid(true, b"", None, Some(public_of(&st.privat)), None, None, None).unwrap();
    let gab = st.app.http(&Anfrage::neu("POST", "/v1/session").mit_koerper(&hybrid.write_message(b"").unwrap()));
    assert_eq!(gab.status, 400, "an NKhfs handshake on /v1");
    assert_eq!(gab.grund().as_deref(), Some("this is not a handshake"));
}

#[test]
fn v2_session_is_not_answered_inside_a_session() {
    let mut st = aufbauen();
    let (name, mut hin, _her) = verbinden(&mut st, "/v2/session", true);
    let roh = pack(&serde_json::json!({ "method": "POST", "target": "/v2/session" }), b"").unwrap();
    let gab = st.app.http(&Anfrage::neu("POST", "/v2/session")
        .mit_kopf("x-maer-session", &name)
        .mit_koerper(&hin.encrypt_with_ad(b"", &roh).unwrap()));
    assert_eq!(gab.status, 400);
    assert_eq!(gab.grund().as_deref(), Some("this path is not answered inside a session"));
}

#[test]
fn only_post_on_v2_session() {
    let mut st = aufbauen();
    let gab = st.app.http(&Anfrage::neu("GET", "/v2/session"));
    assert_eq!(gab.status, 405);
}

/// Message 0 written by hand, step by step, with any KEM key in `e1`. With the
/// key of the vector it must give the vector byte for byte, so a refusal of
/// another key comes from the key and not from this construction.
fn first_message_with_key(x: &Value, kem_public: &[u8]) -> Vec<u8> {
    let rs = fest::<32>(&x["resp_static_public"]);
    let e = fest::<32>(&x["init_ephemeral"]);
    let e_public = public_of(&e);
    let mut s = SymmetricState::new(PROTOCOL_NAME_HYBRID);
    s.mix_hash(&h(&x["prologue"]));
    s.mix_hash(&rs);
    s.mix_hash(&e_public);
    s.mix_key(&dh(&e, &rs));
    let mut out = e_public.to_vec();
    out.extend_from_slice(&s.encrypt_and_hash(kem_public).unwrap());
    out.extend_from_slice(&s.encrypt_and_hash(&h(&x["messages"][0]["payload"])).unwrap());
    out
}

#[test]
fn a_kem_key_that_is_not_reduced_is_refused() {
    let v = vektoren();
    let x = &v["vectors"][0];
    let key = h(&x["init_kem_public"]);
    assert_eq!(first_message_with_key(x, &key), h(&x["messages"][0]["ciphertext"]),
               "the hand-written message 0 is the vector");

    // The first coefficient is the low 12 bits of bytes 0 and 1. 4095 is not
    // below q = 3329, so FIPS 203 refuses the key on input.
    let mut bad = key.clone();
    bad[0] = 0xff;
    bad[1] |= 0x0f;
    let message = first_message_with_key(x, &bad);
    assert_eq!(message.len(), h(&x["messages"][0]["ciphertext"]).len(), "same length, only the key differs");
    let mut service = HandshakeState::new_hybrid(
        false, b"", Some(fest(&x["resp_static"])), None, None, None, None).unwrap();
    let err = service.read_message(&message).expect_err("a key that is not reduced");
    assert_eq!(err.0, "the KEM key is not valid");
}

#[test]
fn a_cut_hybrid_message_is_refused_without_a_panic() {
    let v = vektoren();
    let x = &v["vectors"][1];
    let m = x["messages"].as_array().unwrap();
    let first = h(&m[0]["ciphertext"]);
    let reply = h(&m[1]["ciphertext"]);
    // Vector 1 has empty payloads: 1248 and 1152 are the shortest messages
    // that can open. Every cut below them, and a cut inside the KEM field,
    // is an error, never a panic.
    assert_eq!((first.len(), reply.len()), (1248, 1152));
    for cut in [0, 31, 32, 33, 32 + 1200, 1247] {
        let mut service = HandshakeState::new_hybrid(
            false, b"", Some(fest(&x["resp_static"])), None, None, None, None).unwrap();
        assert!(service.read_message(&first[..cut]).is_err(), "message 0 cut to {cut} bytes");
    }
    for cut in [0, 31, 32, 33, 32 + 1104, 1151] {
        let mut device = HandshakeState::new_hybrid(
            true, b"", None, Some(fest(&x["resp_static_public"])),
            Some(fest(&x["init_ephemeral"])), Some(fest(&x["init_kem_seed"])), None).unwrap();
        device.write_message(&h(&m[0]["payload"])).unwrap();
        assert!(device.read_message(&reply[..cut]).is_err(), "the reply cut to {cut} bytes");
    }
}

// ------------------------------------------- what each half of the mix holds

/// The three secrets of one vector: `es` and `ee` from X25519, and the one
/// ML-KEM agrees on.
#[derive(Clone, Copy)]
struct Secrets {
    es: [u8; 32],
    ee: [u8; 32],
    kem: [u8; 32],
}

fn secrets_of(x: &Value) -> Secrets {
    use ml_kem::{Decapsulate, DecapsulationKey, MlKem768, Seed};
    let e = fest::<32>(&x["init_ephemeral"]);
    let seed = Seed::try_from(&h(&x["init_kem_seed"])[..]).expect("a seed has 64 bytes");
    // The KEM ciphertext travels sealed, so it is made again from the values
    // of the vector: the device's public key and the service's randomness.
    let key = DecapsulationKey::<MlKem768>::from_seed(seed);
    let m = ml_kem::B32::try_from(&h(&x["resp_kem_randomness"])[..]).expect("randomness has 32 bytes");
    let (ciphertext, _) = key.encapsulation_key().encapsulate_deterministic(&m);
    let mut kem = [0u8; 32];
    kem.copy_from_slice(&key.decapsulate(&ciphertext));
    Secrets {
        es: dh(&e, &fest(&x["resp_static_public"])),
        ee: dh(&e, &public_of(&fest(&x["resp_ephemeral"]))),
        kem,
    }
}

/// The first transport message of a vector, sealed with the session key that
/// follows from the messages on the wire and from `s`. The wire is public, so
/// this is what somebody computes who heard the handshake and holds `s`.
fn first_transport_message(x: &Value, s: &Secrets) -> Vec<u8> {
    let m = x["messages"].as_array().unwrap();
    let (first, reply) = (h(&m[0]["ciphertext"]), h(&m[1]["ciphertext"]));
    let mut state = SymmetricState::new(PROTOCOL_NAME_HYBRID);
    state.mix_hash(&h(&x["prologue"]));
    state.mix_hash(&h(&x["resp_static_public"]));
    state.mix_hash(&first[..32]);
    state.mix_key(&s.es);
    state.mix_hash(&first[32..1232]);
    state.mix_hash(&first[1232..]);
    state.mix_hash(&reply[..32]);
    state.mix_key(&s.ee);
    state.mix_hash(&reply[32..1136]);
    state.mix_key(&s.kem);
    state.mix_hash(&reply[1136..]);
    assert_eq!(state.h.to_vec(), h(&x["handshake_hash"]), "the replay is not the handshake of the vector");
    state.split().0.encrypt_with_ad(b"", &h(&m[2]["payload"])).expect("seal")
}

fn flipped(mut secret: [u8; 32]) -> [u8; 32] {
    secret[0] ^= 1;
    secret
}

#[test]
fn the_replay_with_all_three_secrets_gives_the_vector() {
    // Without this, a refusal below could come from a wrong replay.
    let v = vektoren();
    for (i, x) in v["vectors"].as_array().unwrap().iter().enumerate() {
        assert_eq!(first_transport_message(x, &secrets_of(x)), h(&x["messages"][2]["ciphertext"]), "vector {i}");
    }
}

#[test]
fn a_kem_secret_that_everybody_knows_leaves_the_key_on_x25519() {
    // ML-KEM fails in the worst way: it always agrees on the same known value.
    // The session key then still changes with each of the two X25519 secrets.
    let v = vektoren();
    for (i, x) in v["vectors"].as_array().unwrap().iter().enumerate() {
        let s = secrets_of(x);
        for known in [[0u8; 32], s.kem] {
            let agreed = first_transport_message(x, &Secrets { kem: known, ..s });
            for (name, guess) in [("es", Secrets { es: flipped(s.es), kem: known, ..s }),
                                  ("ee", Secrets { ee: flipped(s.ee), kem: known, ..s })] {
                assert_ne!(first_transport_message(x, &guess), agreed,
                           "vector {i}: the key does not depend on {name} once the KEM secret is known");
            }
        }
    }
}

#[test]
fn known_x25519_secrets_leave_the_key_on_the_kem() {
    // The other way round, the case of a quantum computer: both X25519
    // secrets are known, and the key still changes with the KEM secret.
    let v = vektoren();
    for (i, x) in v["vectors"].as_array().unwrap().iter().enumerate() {
        let s = secrets_of(x);
        let agreed = first_transport_message(x, &s);
        for wrong in [[0u8; 32], flipped(s.kem)] {
            assert_ne!(first_transport_message(x, &Secrets { kem: wrong, ..s }), agreed,
                       "vector {i}: the key does not depend on the KEM secret");
        }
    }
}
