// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Wie die Sitzung entsteht: Noise, Muster `NK`, in der Schreibweise
//! `Noise_NK_25519_ChaChaPoly_SHA256`.
//!
//! **Nichts erfunden.** Das Muster steht im Rahmenwerk, und die zwei
//! veroeffentlichten Vektoren entscheiden, ob diese Umsetzung es trifft. `NK`,
//! weil das Geraet den statischen Schluessel des Dienstes vorher kennt und
//! selbst anonym bleibt; genau diese Anonymitaet schuetzt die ANMELDUNG, die
//! das Kontogeheimnis traegt und vor jedem Zeichen stattfindet.
//!
//! Die Ableitung ist HKDF-SHA256 mit leerem `info`, und das ist keine
//! Annaeherung: das Rahmenwerk kettet HMAC als `out1 = HMAC(tk, 0x01)`,
//! `out2 = HMAC(tk, out1 || 0x02)`, und genau das ist HKDF-Expand mit leerem
//! `info`, waehrend `temp_key = HMAC(ck, ikm)` HKDF-Extract mit `salt = ck` ist.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hkdf::Hkdf;
use ml_kem::{Decapsulate, DecapsulationKey, EncapsulationKey, KeyExport, MlKem768, Seed, B32};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

pub const PROTOCOL_NAME: &[u8] = b"Noise_NK_25519_ChaChaPoly_SHA256";
/// NK with the KEM tokens of the Noise HFS draft: `-> e, es, e1` and
/// `<- e, ee, ekem1`. The name is longer than HASHLEN, so it is hashed.
pub const PROTOCOL_NAME_HYBRID: &[u8] = b"Noise_NKhfs_25519+MLKEM768_ChaChaPoly_SHA256";
/// ML-KEM-768 encapsulation key, FIPS 203.
pub const KEM_PUBLIC_LEN: usize = 1184;
/// ML-KEM-768 ciphertext, FIPS 203.
pub const KEM_CIPHERTEXT_LEN: usize = 1088;
/// The seed `d || z` of FIPS 203 key generation.
pub const KEM_SEED_LEN: usize = 64;
pub const HASHLEN: usize = 32;
pub const KEYLEN: usize = 32;
pub const TAGLEN: usize = 16;
/// Die groesste Noise-Nachricht. Das Rahmenwerk legt sie fest.
pub const MAX_MESSAGE: usize = 65535;

#[derive(Debug, PartialEq, Eq)]
pub struct HandshakeError(pub String);

fn hash(data: &[u8]) -> [u8; HASHLEN] {
    Sha256::digest(data).into()
}

/// Die Ableitung des Rahmenwerks, zwei oder drei Ausgaben.
pub fn hkdf(chaining_key: &[u8; HASHLEN], ikm: &[u8], outputs: usize) -> Vec<[u8; HASHLEN]> {
    let hk = Hkdf::<Sha256>::new(Some(chaining_key), ikm);
    let mut okm = vec![0u8; HASHLEN * outputs];
    hk.expand(&[], &mut okm).expect("HASHLEN mal drei ist erlaubt");
    okm.chunks(HASHLEN)
        .map(|c| {
            let mut a = [0u8; HASHLEN];
            a.copy_from_slice(c);
            a
        })
        .collect()
}

pub fn dh(private: &[u8; 32], public: &[u8; 32]) -> [u8; 32] {
    let secret = StaticSecret::from(*private);
    secret.diffie_hellman(&PublicKey::from(*public)).to_bytes()
}

/// Ein Schluessel einer Richtung und sein Zaehler.
///
/// Der Zaehler ist der Grund, warum das ein eigenes Ding ist: ein zweimal
/// benutzter Zaehler mit demselben Schluessel bricht ChaCha20-Poly1305
/// vollstaendig. Er darf deshalb nie von aussen kommen, nur hier gezaehlt
/// werden.
pub struct CipherState {
    key: Option<[u8; KEYLEN]>,
    nonce: u64,
}

impl CipherState {
    pub fn new(key: Option<[u8; KEYLEN]>) -> Self {
        Self { key, nonce: 0 }
    }
    pub fn has_key(&self) -> bool {
        self.key.is_some()
    }
    /// Der Zaehler dieser Chiffre: vier Nullbyte, dann acht Byte little
    /// endian. Jede andere Schreibweise verschluesselt auch und passt zu
    /// niemandem.
    fn aead_nonce(&self) -> Nonce {
        let mut raw = [0u8; 12];
        raw[4..].copy_from_slice(&self.nonce.to_le_bytes());
        Nonce::from(raw)
    }
    pub fn encrypt_with_ad(&mut self, ad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, HandshakeError> {
        let Some(key) = self.key else {
            return Ok(plaintext.to_vec());
        };
        let cipher = ChaCha20Poly1305::new(&Key::from(key));
        let out = cipher
            .encrypt(&self.aead_nonce(), Payload { msg: plaintext, aad: ad })
            .map_err(|_| HandshakeError("encryption failed".into()))?;
        self.nonce += 1;
        Ok(out)
    }
    pub fn decrypt_with_ad(&mut self, ad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, HandshakeError> {
        let Some(key) = self.key else {
            return Ok(ciphertext.to_vec());
        };
        let cipher = ChaCha20Poly1305::new(&Key::from(key));
        let out = cipher
            .decrypt(&self.aead_nonce(), Payload { msg: ciphertext, aad: ad })
            .map_err(|_| HandshakeError("the sealed message does not open".into()))?;
        self.nonce += 1;
        Ok(out)
    }
}

/// Kettenschluessel und laufender Hash, wie das Rahmenwerk sie nennt.
pub struct SymmetricState {
    pub h: [u8; HASHLEN],
    chaining_key: [u8; HASHLEN],
    cipher: CipherState,
}

impl SymmetricState {
    pub fn new(protocol_name: &[u8]) -> Self {
        // Ein Name von hoechstens HASHLEN Byte wird mit Nullen aufgefuellt,
        // NICHT gehasht. Der eine Name hier ist genau 32 Byte lang, und die
        // Regel des Rahmenwerks haengt daran.
        let mut h = [0u8; HASHLEN];
        if protocol_name.len() <= HASHLEN {
            h[..protocol_name.len()].copy_from_slice(protocol_name);
        } else {
            h = hash(protocol_name);
        }
        Self { h, chaining_key: h, cipher: CipherState::new(None) }
    }
    pub fn mix_key(&mut self, ikm: &[u8]) {
        let out = hkdf(&self.chaining_key, ikm, 2);
        self.chaining_key = out[0];
        self.cipher = CipherState::new(Some(out[1]));
    }
    pub fn mix_hash(&mut self, data: &[u8]) {
        let mut buf = Vec::with_capacity(HASHLEN + data.len());
        buf.extend_from_slice(&self.h);
        buf.extend_from_slice(data);
        self.h = hash(&buf);
    }
    pub fn encrypt_and_hash(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, HandshakeError> {
        let h = self.h;
        let ciphertext = self.cipher.encrypt_with_ad(&h, plaintext)?;
        self.mix_hash(&ciphertext);
        Ok(ciphertext)
    }
    pub fn decrypt_and_hash(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, HandshakeError> {
        let h = self.h;
        let plaintext = self.cipher.decrypt_with_ad(&h, ciphertext)?;
        self.mix_hash(ciphertext);
        Ok(plaintext)
    }
    pub fn split(&self) -> (CipherState, CipherState) {
        let out = hkdf(&self.chaining_key, b"", 2);
        (CipherState::new(Some(out[0])), CipherState::new(Some(out[1])))
    }
}

/// The KEM half of the hybrid pattern. Absent on plain `NK`.
struct KemState {
    /// Device side: fixed only by the vector tests, otherwise drawn when the
    /// first message is written.
    seed: Option<[u8; KEM_SEED_LEN]>,
    /// Service side: the `m` of ML-KEM.Encaps_internal, fixed only by the
    /// vector tests, otherwise drawn when the reply is written.
    randomness: Option<[u8; 32]>,
    decapsulation: Option<DecapsulationKey<MlKem768>>,
    remote: Option<EncapsulationKey<MlKem768>>,
}

/// Eine Seite von `NK`, von ihrer ersten Nachricht bis zu den zwei
/// Sitzungsschluesseln.
pub struct HandshakeState {
    initiator: bool,
    pub symmetric: SymmetricState,
    static_private: Option<[u8; 32]>,
    remote_static: Option<[u8; 32]>,
    ephemeral_private: Option<[u8; 32]>,
    remote_ephemeral: Option<[u8; 32]>,
    kem: Option<KemState>,
}

fn drawn<const N: usize>() -> Result<[u8; N], HandshakeError> {
    let raw = crate::authorization::zufall(N).map_err(HandshakeError)?;
    let mut out = [0u8; N];
    out.copy_from_slice(&raw);
    Ok(out)
}

impl HandshakeState {
    /// `ephemeral_private` ist NUR einspeisbar, damit die veroeffentlichten
    /// Vektoren nachgefahren werden koennen. Jeder andere Rufer laesst es
    /// weg; ein Handschlag, der einen fluechtigen Schluessel wiederverwendet,
    /// ist keiner.
    pub fn new(
        initiator: bool,
        prologue: &[u8],
        static_private: Option<[u8; 32]>,
        remote_static: Option<[u8; 32]>,
        ephemeral_private: Option<[u8; 32]>,
    ) -> Result<Self, HandshakeError> {
        Self::with_name(PROTOCOL_NAME, initiator, prologue, static_private, remote_static, ephemeral_private, None)
    }

    /// The hybrid pattern of `/v2/session`. `kem_seed` (device) and
    /// `kem_randomness` (service) are injectable ONLY so that the vectors can
    /// be reproduced; every other caller leaves them out, like
    /// `ephemeral_private`.
    pub fn new_hybrid(
        initiator: bool,
        prologue: &[u8],
        static_private: Option<[u8; 32]>,
        remote_static: Option<[u8; 32]>,
        ephemeral_private: Option<[u8; 32]>,
        kem_seed: Option<[u8; KEM_SEED_LEN]>,
        kem_randomness: Option<[u8; 32]>,
    ) -> Result<Self, HandshakeError> {
        let kem = KemState { seed: kem_seed, randomness: kem_randomness, decapsulation: None, remote: None };
        Self::with_name(PROTOCOL_NAME_HYBRID, initiator, prologue, static_private, remote_static, ephemeral_private, Some(kem))
    }

    fn with_name(
        name: &[u8],
        initiator: bool,
        prologue: &[u8],
        static_private: Option<[u8; 32]>,
        remote_static: Option<[u8; 32]>,
        ephemeral_private: Option<[u8; 32]>,
        kem: Option<KemState>,
    ) -> Result<Self, HandshakeError> {
        let mut symmetric = SymmetricState::new(name);
        symmetric.mix_hash(prologue);
        // Die Vorab-Nachricht von NK: der statische Schluessel des
        // Antwortenden ist beiden vorher bekannt, also mischen ihn beide ein.
        if initiator {
            let rs = remote_static.ok_or_else(|| HandshakeError("NK needs the responder's static key".into()))?;
            symmetric.mix_hash(&rs);
        } else {
            let sp = static_private.ok_or_else(|| HandshakeError("the responder needs its static key".into()))?;
            let pubk = PublicKey::from(&StaticSecret::from(sp));
            symmetric.mix_hash(pubk.as_bytes());
        }
        Ok(Self { initiator, symmetric, static_private, remote_static, ephemeral_private, remote_ephemeral: None, kem })
    }

    pub fn handshake_hash(&self) -> [u8; HASHLEN] {
        self.symmetric.h
    }

    pub fn write_message(&mut self, payload: &[u8]) -> Result<Vec<u8>, HandshakeError> {
        // Ist keiner eingespeist, entsteht hier einer. Woertlich Pythons
        // Verhalten, und die einzige Stelle, an der einer entstehen darf:
        // wer einen fluechtigen Schluessel wiederverwendet, fuehrt keinen
        // Handschlag. Scheibe 1 hat das Einspeisen gebaut, weil sie nur
        // Vektoren nachfahren musste; ein Dienst, der selbst antwortet,
        // braucht die andere Haelfte.
        let eph = match self.ephemeral_private {
            Some(e) => e,
            None => {
                let roh = crate::authorization::zufall(32).map_err(HandshakeError)?;
                let mut e = [0u8; 32];
                e.copy_from_slice(&roh);
                self.ephemeral_private = Some(e);
                e
            }
        };
        let e_public = PublicKey::from(&StaticSecret::from(eph));
        self.symmetric.mix_hash(e_public.as_bytes());
        let peer = if self.initiator {
            self.remote_static.ok_or_else(|| HandshakeError("the responder's static key is missing".into()))?
        } else {
            self.remote_ephemeral.ok_or_else(|| HandshakeError("the initiator's ephemeral key is missing".into()))?
        };
        self.symmetric.mix_key(&dh(&eph, &peer));
        let mut out = e_public.as_bytes().to_vec();
        if self.kem.is_some() {
            let field = if self.initiator { self.write_e1()? } else { self.write_ekem1()? };
            out.extend_from_slice(&field);
        }
        out.extend_from_slice(&self.symmetric.encrypt_and_hash(payload)?);
        Ok(out)
    }

    /// `e1`: a fresh ML-KEM-768 key pair, its public key sealed. It follows
    /// `es`, so the cipher already has a key.
    fn write_e1(&mut self) -> Result<Vec<u8>, HandshakeError> {
        let kem = self.kem.as_mut().ok_or_else(|| HandshakeError("not a hybrid handshake".into()))?;
        let seed = match kem.seed {
            Some(s) => s,
            None => drawn::<KEM_SEED_LEN>()?,
        };
        let seed = Seed::try_from(&seed[..]).map_err(|_| HandshakeError("a KEM seed has 64 bytes".into()))?;
        let dk = DecapsulationKey::<MlKem768>::from_seed(seed);
        let public = dk.encapsulation_key().to_bytes();
        kem.decapsulation = Some(dk);
        self.symmetric.encrypt_and_hash(&public)
    }

    /// `ekem1`: encapsulate to the device's KEM key, seal the ciphertext,
    /// then mix the shared secret into the chaining key.
    fn write_ekem1(&mut self) -> Result<Vec<u8>, HandshakeError> {
        let kem = self.kem.as_mut().ok_or_else(|| HandshakeError("not a hybrid handshake".into()))?;
        let remote = kem.remote.as_ref().ok_or_else(|| HandshakeError("the initiator's KEM key is missing".into()))?;
        let m = match kem.randomness {
            Some(m) => m,
            None => drawn::<32>()?,
        };
        let m = B32::try_from(&m[..]).map_err(|_| HandshakeError("KEM randomness has 32 bytes".into()))?;
        let (ciphertext, shared) = remote.encapsulate_deterministic(&m);
        let sealed = self.symmetric.encrypt_and_hash(&ciphertext)?;
        self.symmetric.mix_key(&shared);
        Ok(sealed)
    }

    pub fn read_message(&mut self, message: &[u8]) -> Result<Vec<u8>, HandshakeError> {
        if message.len() < KEYLEN {
            return Err(HandshakeError("the message is shorter than a key".into()));
        }
        let mut re = [0u8; 32];
        re.copy_from_slice(&message[..KEYLEN]);
        self.remote_ephemeral = Some(re);
        self.symmetric.mix_hash(&re);
        // Der Anrufer mischt `ee` ein, der Antwortende `es`. Ohne den zweiten
        // Fall bleibt seine Chiffre OHNE Schluessel, und dann gibt
        // `decrypt_with_ad` den Text unveraendert zurueck: der Handschlag
        // sieht aus als ginge er auf, und ein gekipptes Byte faellt nicht auf.
        // Genau so ist dieser Fehler hier aufgefallen.
        if self.initiator {
            let eph = self
                .ephemeral_private
                .ok_or_else(|| HandshakeError("no ephemeral key was provided".into()))?;
            self.symmetric.mix_key(&dh(&eph, &re));
        } else {
            let sp = self
                .static_private
                .ok_or_else(|| HandshakeError("the responder needs its static key".into()))?;
            self.symmetric.mix_key(&dh(&sp, &re));
        }
        let mut rest = &message[KEYLEN..];
        if self.kem.is_some() {
            let field = if self.initiator { KEM_CIPHERTEXT_LEN + TAGLEN } else { KEM_PUBLIC_LEN + TAGLEN };
            if rest.len() < field + TAGLEN {
                return Err(HandshakeError("the message is too short for a hybrid handshake".into()));
            }
            let opened = self.symmetric.decrypt_and_hash(&rest[..field])?;
            let kem = self.kem.as_mut().ok_or_else(|| HandshakeError("not a hybrid handshake".into()))?;
            if self.initiator {
                // The ciphertext was authenticated by its tag before it
                // reaches ML-KEM.
                let dk = kem.decapsulation.as_ref().ok_or_else(|| HandshakeError("no KEM key was made".into()))?;
                let ct = ml_kem::Ciphertext::<MlKem768>::try_from(&opened[..])
                    .map_err(|_| HandshakeError("the KEM ciphertext has the wrong length".into()))?;
                let shared = dk.decapsulate(&ct);
                self.symmetric.mix_key(&shared);
            } else {
                let key = ml_kem::Key::<EncapsulationKey<MlKem768>>::try_from(&opened[..])
                    .map_err(|_| HandshakeError("the KEM key has the wrong length".into()))?;
                // The FIPS 203 input check: a key whose coefficients are not
                // reduced is refused here, not used.
                let ek = EncapsulationKey::<MlKem768>::new(&key)
                    .map_err(|_| HandshakeError("the KEM key is not valid".into()))?;
                kem.remote = Some(ek);
            }
            rest = &rest[field..];
        }
        self.symmetric.decrypt_and_hash(rest)
    }

    /// Die zwei Sitzungsschluessel: der ANRUFER sendet mit dem ersten.
    ///
    /// Beim Antwortenden sind sie deshalb vertauscht. Ohne den Tausch
    /// verschluesseln beide Seiten mit demselben Schluessel und entschluesseln
    /// mit dem anderen, und die Sitzungsnachrichten der Vektoren passen nicht.
    pub fn split(&self) -> (CipherState, CipherState) {
        let (send, receive) = self.symmetric.split();
        if self.initiator { (send, receive) } else { (receive, send) }
    }
}
