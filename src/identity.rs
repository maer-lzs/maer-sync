// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Who the service IS, in a form a person can compare.

use sha2::{Digest, Sha256};

/// The base32 of Crockford: no I, L, O or U, which are mistaken for others.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// The bytes of a fingerprint. 15 of them are exactly 24 letters.
const FINGERPRINT_BYTES: usize = 15;
const GROUP: usize = 4;

/// The public key to a private one: plain X25519.
pub fn public_of(private: &[u8; 32]) -> [u8; 32] {
    use x25519_dalek::{PublicKey, StaticSecret};
    *PublicKey::from(&StaticSecret::from(*private)).as_bytes()
}

/// The fingerprint of a public key, as it is written.
///
/// A key of the wrong length is refused: something was cut off on the way, and
/// just then a fingerprint must not look right.
pub fn fingerprint(public_key: &[u8]) -> Result<String, String> {
    if public_key.len() != 32 {
        return Err(format!(
            "a static key is 32 bytes, this one is {}",
            public_key.len()
        ));
    }
    let digest = Sha256::digest(public_key);
    let mut bits: u128 = 0;
    for b in &digest[..FINGERPRINT_BYTES] {
        bits = (bits << 8) | u128::from(*b);
    }
    let anzahl = FINGERPRINT_BYTES * 8 / 5;
    let mut zeichen = Vec::with_capacity(anzahl);
    for i in (0..anzahl).rev() {
        zeichen.push(ALPHABET[((bits >> (i * 5)) & 0x1F) as usize]);
    }
    let text = String::from_utf8(zeichen).expect("the alphabet is ASCII");
    Ok(text
        .as_bytes()
        .chunks(GROUP)
        .map(|c| std::str::from_utf8(c).expect("ASCII"))
        .collect::<Vec<_>>()
        .join("-"))
}

/// What the operator types to say that a change is meant. Named once, so the
/// refusals and the help cannot drift apart.
pub const ADOPT: &str = "maer-sync key --adopt";
pub const MAKE_NEW: &str = "maer-sync key --new";

/// What to do about the key that lies here, and why.
///
/// A caller branches on `may_serve` alone, and `reason` is the sentence the
/// operator reads. They travel together, so a refusal never reaches a terminal
/// without saying what to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    pub name: String,
    pub may_serve: bool,
    pub reason: String,
}

/// The refusal when the expected key lies beside its place: then nothing is
/// lost, and nobody is asked to give it up.
pub fn refused_beside(found: Option<&str>, remembered: &str, kept: &str, place: &str) -> String {
    match found {
        None => format!("this store expects the key {remembered} and there is no key file at {place}. That key \
lies beside it as {kept}, moved aside by a change that did not come to its end or by hand. Name it {place} \
again to put it back; no device will notice."),
        Some(f) => format!("this store expects the key {remembered} but the key file at {place} is {f}. The expected \
key lies beside it as {kept}. Move the present file away and name the kept one {place} again to put it back, or \
run `{ADOPT}` to say that the present key is the right one now."),
    }
}

/// The key on the disk against the one the store remembers.
///
/// Two of the five cases refuse: **a static key that changes silently is
/// none.** Every device that pinned the old one would see its handshake fail
/// and could not tell a new key from somebody in between.
///
/// `remember` is lenient on purpose: a key lies here and the store has never
/// recorded one. That is a store brought back from a backup, on the host that
/// still has its key.
pub fn decide(found: Option<&str>, remembered: Option<&str>) -> Standing {
    match (found, remembered) {
        (None, None) => Standing {
            name: "make_one".into(), may_serve: true,
            reason: "no static key here and none remembered, so this service is new".into() },
        (Some(f), None) => Standing {
            name: "remember".into(), may_serve: true,
            reason: format!("the key {f} is here and this store has never recorded one, \
so it is recorded now") },
        (Some(f), Some(r)) if f == r => Standing {
            name: "carry_on".into(), may_serve: true,
            reason: format!("the key {f} is the one this store expects") },
        (None, Some(r)) => Standing {
            name: "gone".into(), may_serve: false,
            reason: format!("this store expects the key {r} and there is no key file. \
Making a new one would silently break every device that pinned the old one. Put the key file \
back, or run `{MAKE_NEW}` to say that a new identity is wanted and every device should ask again.") },
        (Some(f), Some(r)) => Standing {
            name: "changed".into(), may_serve: false,
            reason: format!("this store expects the key {r} but the key file is {f}. \
Serving anyway would hand a different identity to devices that pinned the first. Put the \
expected key back, or run `{ADOPT}` to say that this key is the right one now.") },
    }
}
