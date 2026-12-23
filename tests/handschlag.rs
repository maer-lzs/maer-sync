// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The handshake against itself: the cases a vector does not reach because it
//! brings fixed keys. A freshly made pair, two handshakes side by side, and the
//! counter that keeps a nonce from holding twice.
//!
//! `tests/vektoren.rs` replays the two published vectors byte for byte and
//! carries the weight: a round trip only shows that a construction agrees with
//! itself, and one that is not quite Noise does so perfectly.

use maer_sync::authorization::zufall;
use maer_sync::handshake::HandshakeState;
use maer_sync::identity::public_of;

fn schluessel() -> [u8; 32] {
    let mut k = [0u8; 32];
    k.copy_from_slice(&zufall(32).expect("Zufall"));
    k
}

/// A pair with fresh keys, as a device and a service make it.
fn paar() -> (HandshakeState, HandshakeState) {
    let statisch = schluessel();
    let rufer = HandshakeState::new(true, b"", None, Some(public_of(&statisch)), None)
        .expect("Rufer");
    let dienst = HandshakeState::new(false, b"", Some(statisch), None, None)
        .expect("Dienst");
    (rufer, dienst)
}

#[test]
fn a_fresh_pair_reads_each_other_in_both_directions() {
    let (mut rufer, mut dienst) = paar();
    dienst.read_message(&rufer.write_message(b"hallo").expect("erste")).expect("gelesen");
    rufer.read_message(&dienst.write_message(b"da").expect("zweite")).expect("gelesen");

    let (mut hin, mut zurueck_lesen) = rufer.split();
    let (mut zurueck, mut hin_lesen) = dienst.split();

    let versiegelt = hin.encrypt_with_ad(b"", b"eine Position").expect("siegeln");
    assert_eq!(hin_lesen.decrypt_with_ad(b"", &versiegelt).expect("oeffnen"),
               b"eine Position", "die Richtung zum Dienst");

    let antwort = zurueck.encrypt_with_ad(b"", b"eine Antwort").expect("siegeln");
    assert_eq!(zurueck_lesen.decrypt_with_ad(b"", &antwort).expect("oeffnen"),
               b"eine Antwort", "und die Richtung zurueck");
}

#[test]
fn two_handshakes_never_look_the_same() {
    // Without a fresh ephemeral pair for every handshake the construction falls
    // apart, and no round trip notices: both sides still reach each other.
    let (mut erster, _) = paar();
    let (mut zweiter, _) = paar();
    assert_ne!(erster.write_message(b"x").expect("erste"),
               zweiter.write_message(b"x").expect("zweite"),
               "derselbe Text, zwei Handschlaege, zwei verschiedene Nachrichten");

    // Also when both call the same service: the difference must not come from
    // the static key but from the ephemeral one.
    let statisch = schluessel();
    let oeffentlich = public_of(&statisch);
    let mut a = HandshakeState::new(true, b"", None, Some(oeffentlich), None).expect("a");
    let mut b = HandshakeState::new(true, b"", None, Some(oeffentlich), None).expect("b");
    assert_ne!(a.write_message(b"x").expect("a"), b.write_message(b"x").expect("b"),
               "zwei Anrufe an denselben Dienst sehen trotzdem verschieden aus");
}

#[test]
fn the_counter_moves_so_no_nonce_holds_twice() {
    // A nonce that repeats gives away the key stream of ChaCha20-Poly1305. A
    // round trip with one message never sees it.
    let (mut rufer, mut dienst) = paar();
    dienst.read_message(&rufer.write_message(b"").expect("erste")).expect("gelesen");
    rufer.read_message(&dienst.write_message(b"").expect("zweite")).expect("gelesen");

    let (mut hin, _) = rufer.split();
    let (_, mut hin_lesen) = dienst.split();

    let erst = hin.encrypt_with_ad(b"", b"gleich").expect("siegeln");
    let dann = hin.encrypt_with_ad(b"", b"gleich").expect("siegeln");
    assert_ne!(erst, dann, "derselbe Klartext darf nicht zweimal gleich versiegelt werden");

    // Both open at the receiver in their order. Without these lines the counters
    // of the two sides could run apart and the case would still be green.
    assert_eq!(hin_lesen.decrypt_with_ad(b"", &erst).expect("erste"), b"gleich");
    assert_eq!(hin_lesen.decrypt_with_ad(b"", &dann).expect("zweite"), b"gleich");
}
