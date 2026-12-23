// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Who asks, and whether they may.
//!
//! Three mistakes are easy to make here and expensive to find:
//!
//! - **One answer for every failure.** An account that does not exist and a
//!   wrong secret give the same sentence. Anything else would turn the sign-in
//!   into a list of who has an account here.
//! - **Comparison in constant time.** One that returns at the first wrong byte
//!   gives the secret away byte by byte.
//! - **A token is not a name.** The caller presents a token; the OWNER comes
//!   from the answer of the store and from nothing the caller wrote.
//!
//! `matches_with` takes the derivation as an argument, so every check before it
//! and every refusal can be measured without the cost of scrypt.

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// All a refused caller ever hears. It does not say which half was wrong.
pub const DENIED: &str = "not authorized";

/// Whom a request is from, or nobody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub owner: Option<String>,
    pub reason: String,
}

impl Caller {
    pub fn authorized(&self) -> bool { self.owner.is_some() }
    fn niemand() -> Self { Self { owner: None, reason: DENIED.to_string() } }
}

/// What is stored of a token. A token has plenty of entropy, so a plain digest
/// is enough; a slow hash at EVERY request would let anybody exhaust the host.
pub fn token_digest(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

/// A stored form in its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub n: u64,
    pub r: u32,
    pub p: u32,
    pub salt: Vec<u8>,
    pub key: Vec<u8>,
}

/// The parts of a stored form, or nothing.
///
/// An unknown method is a refusal and never a fall back to a weaker one: a
/// form this build cannot read means that somebody rolled the service back.
pub fn parse_stored(stored: &str) -> Option<Stored> {
    let teile: Vec<&str> = stored.split('$').collect();
    if teile.len() != 6 || teile[0] != "scrypt" { return None; }
    Some(Stored {
        n: teile[1].parse().ok()?,
        r: teile[2].parse().ok()?,
        p: teile[3].parse().ok()?,
        salt: hex_lesen(teile[4])?,
        key: hex_lesen(teile[5])?,
    })
}

/// Whether `offered` is what stands behind `stored`, with the derivation as an
/// argument.
///
/// An unreadable stored form is `false` and never an error a handler could turn
/// into another answer than the one for a wrong secret: the SHAPE of a failure
/// must not differ either.
pub fn matches_with<F>(stored: &str, offered: &[u8], derive: F) -> bool
where
    F: Fn(&[u8], &[u8], u64, u32, u32, usize) -> Option<Vec<u8>>,
{
    if offered.is_empty() { return false; }
    let Some(s) = parse_stored(stored) else { return false };
    let Some(berechnet) = derive(offered, &s.salt, s.n, s.r, s.p, s.key.len()) else {
        return false;
    };
    berechnet.ct_eq(&s.key).into()
}

/// The token an `Authorization` header carries, if it carries one.
pub fn bearer(header: Option<&str>) -> Option<&str> {
    let (kind, rest) = header?.split_once(' ')?;
    Some(rest.trim()).filter(|t| kind.eq_ignore_ascii_case("bearer") && !t.is_empty())
}

/// The caller behind an `Authorization` header.
///
/// `besitzer_von` takes the digest of a token and answers with its owner. The
/// owner comes from THERE and from nowhere else.
pub fn caller_for<F>(header: Option<&str>, besitzer_von: F) -> Caller
where
    F: Fn(&str) -> Option<String>,
{
    let Some(token) = bearer(header) else { return Caller::niemand() };
    match besitzer_von(&token_digest(token)) {
        Some(owner) if !owner.is_empty() => Caller { owner: Some(owner), reason: "authorized".into() },
        _ => Caller::niemand(),
    }
}

// --------------------------------------------------- The derivation itself

/// scrypt with `n = 2^15` and `r = 8` costs 32 MiB and about a tenth of a
/// second for each check: enough that guessing is no strategy, little enough
/// that a device that signs in now and then does not notice.
pub const SCRYPT_LOG_N: u8 = 15;
pub const SCRYPT_R: u32 = 8;
pub const SCRYPT_P: u32 = 1;
pub const SALT_BYTES: usize = 16;
pub const KEY_BYTES: usize = 32;

thread_local! {
    static DERIVED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many derivations this thread has made. For witnesses: equal work is
/// counted, not timed.
pub fn derivations() -> u64 { DERIVED.with(|d| d.get()) }

/// scrypt over these bytes, or nothing when the parameters are none.
fn derive(input: &[u8], salt: &[u8], n: u64, r: u32, p: u32, length: usize) -> Option<Vec<u8>> {
    DERIVED.with(|d| d.set(d.get() + 1));
    // scrypt takes the logarithm, the stored form names the number. One that is
    // no power of two comes from a foreign or damaged form.
    if n == 0 || !n.is_power_of_two() { return None; }
    let log_n = n.trailing_zeros() as u8;
    // The length comes from the output buffer alone. `new_with_output_len` needs
    // the feature `phc`, and scrypt ignores a length set there anyway.
    let params = scrypt::Params::new(log_n, r, p).ok()?;
    let mut aus = vec![0u8; length];
    scrypt::scrypt(input, salt, &params, &mut aus).ok()?;
    Some(aus)
}

/// What is kept of a secret or a proof: method, parameters, salt and key, so
/// the parameters can rise later without making what is stored worthless.
fn stored_form(input: &[u8], salt: &[u8]) -> Result<String, String> {
    let n: u64 = 1 << SCRYPT_LOG_N;
    let key = derive(input, salt, n, SCRYPT_R, SCRYPT_P, KEY_BYTES)
        .ok_or_else(|| "the derivation refused these parameters".to_string())?;
    Ok(format!("scrypt${n}${SCRYPT_R}${SCRYPT_P}${}${}", hex(salt), hex(&key)))
}

/// The stored form of a password.
pub fn hash_secret(secret: &str, salt: &[u8]) -> Result<String, String> {
    if secret.is_empty() { return Err("an empty secret is not a secret".into()); }
    stored_form(secret.as_bytes(), salt)
}

/// Whether `offered` is the password behind `stored`.
pub fn secret_matches(stored: &str, offered: &str) -> bool {
    matches_with(stored, offered.as_bytes(), derive)
}

/// A new token for a device.
///
/// The bytes come from `zufall`. When that cannot be read there is an error and
/// NEVER a weaker token: nobody would notice one from another source.
pub fn new_token() -> Result<String, String> {
    Ok(hex(&zufall(32)?))
}

/// `n` bytes from `/dev/urandom`, or an error. The ONE source for everything
/// that has to be random here: the token, the salt of a derivation, the name of
/// a session, the key of the service.
pub fn zufall(n: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut f = std::fs::File::open("/dev/urandom")
        .map_err(|e| format!("no source of randomness: {e}"))?;
    let mut roh = vec![0u8; n];
    f.read_exact(&mut roh).map_err(|e| format!("the source of randomness fell short: {e}"))?;
    Ok(roh)
}

/// Bytes as lower case hex.
pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

/// Hex back into bytes, or nothing.
pub fn hex_lesen(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 { return None; }
    s.as_bytes().chunks(2)
        .map(|two| Some((char::from(two[0]).to_digit(16)? * 16 + char::from(two[1]).to_digit(16)?) as u8))
        .collect()
}

// ------------------------------------------------- The proof of version 6

/// The length of a proof: `HKDF-SHA256(M, "maer sign in v1")`, 32 bytes.
pub const PROOF_BYTES: usize = 32;

/// The length of the salt of an account that the devices stretch with.
pub const KONTO_SALZ_BYTES: usize = 16;

/// The stretching on the device that version 6 prescribes. The service takes
/// no less; a later version may ask for more.
pub const KDF: &str = "pbkdf2-hmac-sha256";
pub const MIN_ROUNDS: u64 = 600_000;

/// The stored form of a PROOF.
///
/// The service stretches the proof once more with scrypt: for stolen data every
/// guessed password then costs both, the stretching of the device and this one.
/// It is taken over the 32 raw bytes, not over their base64 form.
pub fn hash_proof(proof: &[u8], salt: &[u8]) -> Result<String, String> {
    if proof.len() != PROOF_BYTES { return Err("a proof is 32 bytes".into()); }
    stored_form(proof, salt)
}

/// Whether `proof` is the one behind `stored`. As for a secret: unreadable is
/// `false`, never an error of another shape.
pub fn proof_matches(stored: &str, proof: &[u8]) -> bool {
    proof.len() == PROOF_BYTES && matches_with(stored, proof, derive)
}

/// Spend the time of one check WITHOUT touching the offer.
///
/// For a `secret` offered to an account that has moved: it is neither
/// stretched nor compared nor logged. Answered at once, the refusal would tell
/// by its duration that the account has moved, so the same work is done on a
/// fixed value.
pub fn zeit_verbrauchen() {
    let _ = derive(b"maer sync: time spent on nothing", &[0u8; SALT_BYTES],
                   1 << SCRYPT_LOG_N, SCRYPT_R, SCRYPT_P, KEY_BYTES);
}

/// The made-up salt for a name that is no moved account.
///
/// From the secret of the service and the name, the same every time: a salt that
/// changed from one question to the next would show that it is not a real one.
pub fn schein_salz(geheimnis: &[u8], owner: &str) -> Vec<u8> {
    let hk = hkdf::Hkdf::<Sha256>::new(None, geheimnis);
    let mut info = b"maer salt v1 ".to_vec();
    info.extend_from_slice(owner.as_bytes());
    let mut aus = vec![0u8; KONTO_SALZ_BYTES];
    // Fixed, and far below the limit of HKDF (255 * 32).
    hk.expand(&info, &mut aus).expect("16 bytes are below the limit of HKDF");
    aus
}

/// The alphabet of the one-time password: 22 letters without those that are
/// mistaken for another (I and L for 1, O and Q for 0).
pub const EINMAL_ALPHABET: &[u8; 22] = b"ABCDEFGHJKMNPRSTUVWXYZ";
pub const EINMAL_LAENGE: usize = 24;

/// A one-time password for the operator, or an error.
///
/// Every letter is equally likely: a byte counts only below the largest
/// multiple of 22 that fits in one. `byte % 22` alone would favour the first
/// letters.
pub fn einmal_passwort() -> Result<String, String> {
    let grenze = (256 / EINMAL_ALPHABET.len() * EINMAL_ALPHABET.len()) as u8;
    let mut aus = String::with_capacity(EINMAL_LAENGE);
    while aus.len() < EINMAL_LAENGE {
        for b in zufall(64)? {
            if b < grenze && aus.len() < EINMAL_LAENGE {
                aus.push(EINMAL_ALPHABET[(b as usize) % EINMAL_ALPHABET.len()] as char);
            }
        }
    }
    Ok(aus)
}
