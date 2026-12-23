// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The living sessions, by name.
//!
//! The RULES are in `sessions`: when a session stands, and which gives way. Here
//! the keys are added. The rules stay apart from them, so all their numbers can
//! be witnessed with `vektoren/sitzungen.json`.
//!
//! The clock is handed in, so a witness need not wait for an hour of silence.

use std::collections::HashMap;

use crate::authorization::{hex, zufall};
use crate::handshake::{CipherState, HandshakeError, HandshakeState};
use crate::sessions::{room_for_one, standing, Limits, Sitzung, LIVE};

/// How long the name of a session is. A name is no secret, but one that can be
/// GUESSED would let a stranger ask for the sessions of others.
pub const NAME_BYTES: usize = 16;

/// No such session, or one that has ended. ONE error for both: the caller does
/// the same, a new handshake, and telling them apart would show whether a name
/// ever existed.
#[derive(Debug, PartialEq, Eq)]
pub struct UnknownSession(pub String);

struct Zeile {
    send: CipherState,
    receive: CipherState,
    made: f64,
    used: f64,
    proven: bool,
    /// How many open sockets listen in it.
    held: u32,
}

impl Zeile {
    /// When it was last used. A socket that listens uses it all the time: the
    /// device has nothing to say there, and its silence is no sign of leaving.
    fn last_used(&self, now: f64) -> f64 { if self.held > 0 { now } else { self.used } }
}

pub struct SessionStore {
    pub limits: Limits,
    zeilen: HashMap<String, Zeile>,
    pub uhr: Box<dyn Fn() -> f64 + Send + Sync>,
}

impl Default for SessionStore {
    fn default() -> Self { Self::new() }
}

impl SessionStore {
    pub fn new() -> Self {
        Self::mit(Limits::default(), Box::new(crate::clock::seconds))
    }

    pub fn mit(limits: Limits, uhr: Box<dyn Fn() -> f64 + Send + Sync>) -> Self {
        Self { limits, zeilen: HashMap::new(), uhr }
    }

    pub fn len(&self) -> usize { self.zeilen.len() }
    pub fn is_empty(&self) -> bool { self.zeilen.is_empty() }

    // ------------------------------------------------------ Making one

    /// Answer a handshake and keep the session. Gives its name, the answer, and
    /// the payload of the first message.
    ///
    /// Room is made BEFORE the session is added, through the one door that drops the
    /// dead first: a dead one must never cost a living one its place.
    ///
    /// A handshake that does not open ends in `read_message`, and nothing is
    /// stored. A caller that does not finish leaves no trace here, so a flood of
    /// failed ones costs nothing.
    pub fn open(&mut self, first_message: &[u8], static_private: &[u8; 32], prologue: &[u8])
        -> Result<(String, Vec<u8>, Vec<u8>), HandshakeError>
    {
        let state = HandshakeState::new(false, prologue, Some(*static_private), None, None)?;
        self.answer(state, first_message)
    }

    /// The same door for the hybrid handshake of `/v2/session`. After Split
    /// the session is a row like any other: one table, one name space, so a
    /// name from either handshake is carried on either path.
    pub fn open_hybrid(&mut self, first_message: &[u8], static_private: &[u8; 32], prologue: &[u8])
        -> Result<(String, Vec<u8>, Vec<u8>), HandshakeError>
    {
        let state = HandshakeState::new_hybrid(false, prologue, Some(*static_private), None, None, None, None)?;
        self.answer(state, first_message)
    }

    fn answer(&mut self, mut state: HandshakeState, first_message: &[u8])
        -> Result<(String, Vec<u8>, Vec<u8>), HandshakeError>
    {
        let payload = state.read_message(first_message)?;
        let reply = state.write_message(b"")?;
        let (send, receive) = state.split();

        let now = (self.uhr)();
        for name in room_for_one(&self.als_zeilen(now), now, &self.limits) {
            self.zeilen.remove(&name);
        }

        let name = hex(&zufall(NAME_BYTES).map_err(HandshakeError)?);
        self.zeilen.insert(name.clone(), Zeile {
            send, receive, made: now, used: now, proven: false, held: 0,
        });
        Ok((name, reply, payload))
    }

    // ------------------------------------------------------ Using one

    fn lebende(&mut self, name: &str) -> Result<&mut Zeile, UnknownSession> {
        let now = (self.uhr)();
        let limits = self.limits;
        let tot = match self.zeilen.get(name) {
            None => return Err(UnknownSession("no such session".into())),
            Some(z) => standing(z.made, z.last_used(now), now, z.proven, &limits) != LIVE,
        };
        if tot {
            // Dropped at once: it can never be used again, and keeping it would let a
            // stranger keep a name alive by asking for it.
            self.zeilen.remove(name);
            return Err(UnknownSession("this session has ended".into()));
        }
        Ok(self.zeilen.get_mut(name).unwrap())
    }

    /// Whether a session of this name can still carry messages. The socket asks
    /// BEFORE it accepts, so a stranger with an invented name is turned away at the
    /// door and never comes on a list.
    pub fn is_live(&mut self, name: &str) -> bool {
        self.lebende(name).is_ok()
    }

    /// Open a message.
    ///
    /// **The time of use is noted only when it OPENS.** A stranger that knows a name
    /// and sends noise must not be able to keep the session alive.
    pub fn unseal(&mut self, name: &str, ciphertext: &[u8], ad: &[u8])
        -> Result<Vec<u8>, SitzungsFehler>
    {
        let now = (self.uhr)();
        let zeile = self.lebende(name).map_err(SitzungsFehler::Unbekannt)?;
        let klar = zeile.receive.decrypt_with_ad(ad, ciphertext)
            .map_err(SitzungsFehler::Chiffre)?;
        zeile.used = now;
        Ok(klar)
    }

    pub fn seal(&mut self, name: &str, plaintext: &[u8], ad: &[u8])
        -> Result<Vec<u8>, SitzungsFehler>
    {
        let zeile = self.lebende(name).map_err(SitzungsFehler::Unbekannt)?;
        zeile.send.encrypt_with_ad(ad, plaintext).map_err(SitzungsFehler::Chiffre)
    }

    /// Say that this session carried a request that showed WHO asks. From here on
    /// it gives way only when every handshake has.
    ///
    /// Apart from `unseal`: opening a message shows that somebody holds the keys,
    /// not that they hold an ACCOUNT. The token inside shows the second, and only
    /// the layer that reads it knows.
    pub fn prove(&mut self, name: &str) -> Result<(), UnknownSession> {
        self.lebende(name)?.proven = true;
        Ok(())
    }

    /// Whether this session is alive and has shown who asks.
    pub fn is_proven(&mut self, name: &str) -> bool {
        self.lebende(name).map(|z| z.proven).unwrap_or(false)
    }

    /// A socket listens in this session from now on, so it does not end for
    /// want of messages. It still ends with its age.
    pub fn hold(&mut self, name: &str) {
        if let Some(z) = self.zeilen.get_mut(name) { z.held += 1; }
    }

    /// The socket is gone; the time without a message begins now.
    pub fn let_go(&mut self, name: &str) {
        let now = (self.uhr)();
        if let Some(z) = self.zeilen.get_mut(name) {
            z.held = z.held.saturating_sub(1);
            z.used = now;
        }
    }

    // ------------------------------------------------------- Keeping house

    fn als_zeilen(&self, now: f64) -> Vec<Sitzung> {
        self.zeilen.iter().map(|(name, z)| Sitzung {
            id: name.clone(), created_at: z.made, last_used_at: z.last_used(now), proven: z.proven,
        }).collect()
    }
}

/// What can go wrong when a session is used. The service answers the two
/// DIFFERENTLY: an unknown session is 410 and a new handshake, a message that
/// does not open is 400, and the session survives it.
#[derive(Debug)]
pub enum SitzungsFehler {
    Unbekannt(UnknownSession),
    Chiffre(HandshakeError),
}
