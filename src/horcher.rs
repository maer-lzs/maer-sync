// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The listener as a state machine: **words in, deeds out.** Whoever checks it
//! needs no network.
//!
//! A failure is answered with a NUMBER and nothing else, so the numbers are
//! fixed in `vektoren/horcher.json`.
//!
//! **The two kinds are let in at different moments.** A listener in the clear
//! is closed BEFORE it is accepted when its token is no good: accepting it first
//! would put a stranger on the list of announcements for that long. A sealed
//! one cannot be judged there, because the request for the upgrade is not
//! sealed and the token must not travel in it. So it is accepted, has to send a
//! sealed frame with the token as its FIRST word, and only then comes on the
//! list. A session that does not exist is still turned away before that.

use std::collections::BTreeMap;

use crate::authorization::{bearer, token_digest};
use crate::frames::{request_of, unpack};
use crate::protokoll::{woher, Zeile};
use crate::sitzungsladen::SitzungsFehler;
use crate::wege::{store_failed, Ansage, App};

/// The one path announcements travel on.
pub const WEG: &str = "/v1/changes";

/// Not this path.
pub const NICHT_DER_WEG: u16 = 4004;
/// No token, or one that belongs to nobody.
pub const NICHT_BERECHTIGT: u16 = 4401;
/// This service speaks only inside a session.
pub const NUR_INNEN: u16 = 4426;
/// There is no such session any more.
pub const SITZUNG_ZU_ENDE: u16 = 4410;
/// That was no sealed frame.
pub const KEIN_RAHMEN: u16 = 4400;
/// The service could not judge, because its store did not answer. The code
/// WebSocket itself has for that; it says nothing about the token.
pub const FAILED: u16 = 1011;

/// What comes in from the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wort {
    Verbunden,
    Text(String),
    Bytes(Vec<u8>),
    Getrennt,
}

/// What goes out. Whoever carries it speaks the protocol; this machine does
/// not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tat {
    Annehmen,
    Schliessen(u16),
    SendeText(String),
    SendeBytes(Vec<u8>),
}

impl Tat {
    /// The name of the deed in `vektoren/horcher.json`.
    pub fn art(&self) -> &'static str {
        match self {
            Tat::Annehmen => "websocket.accept",
            Tat::Schliessen(_) => "websocket.close",
            Tat::SendeText(_) | Tat::SendeBytes(_) => "websocket.send",
        }
    }
}

/// How a listener wants its announcement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Zustellart {
    /// As text, the way older devices know it.
    Klar,
    /// Sealed in THIS session.
    Versiegelt(String),
}

/// An open listener as an announcement finds it.
#[derive(Debug, Clone)]
pub struct Listening {
    pub kind: Zustellart,
    /// The digest of its token, asked again at every announcement.
    digest: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zustand {
    /// Refused before anything happened.
    Zu,
    /// Waits for the connection; is then accepted and put on the list.
    WartetImKlaren,
    /// Waits for the connection; is then accepted but NOT put on the list, because
    /// the first sealed frame is still missing.
    WartetVersiegelt,
    /// Accepted, waits for the first sealed frame.
    WartetAufDenErstenRahmen,
    /// On the list.
    Offen,
}

pub struct Horcher {
    zustand: Zustand,
    /// Where the caller comes from, for the lines of the log after the upgrade.
    von: String,
    /// The name of this listener on the list: a count, so no two are ever the
    /// same. It never leaves the service, so nobody has to be unable to guess it.
    pub id: String,
    besitzer: Option<String>,
    /// The digest of the token it was let in with.
    digest: Option<String>,
    sitzung: Option<String>,
}

impl Horcher {
    pub fn ist_offen(&self) -> bool { self.zustand == Zustand::Offen }
    pub fn besitzer(&self) -> Option<&str> { self.besitzer.as_deref() }
}

impl App {
    /// Open a listener. Refusals happen HERE, before the first word.
    pub fn horcher_oeffnen(&mut self, pfad: &str, kopfzeilen: &BTreeMap<String, String>,
                           client: Option<&str>)
        -> (Horcher, Vec<Tat>)
    {
        // The source comes as an argument and not out of a header: the CALLER writes
        // the headers, and could name any origin there.
        let von = woher(client);
        self.listeners_opened += 1;
        let id = self.listeners_opened.to_string();
        let zu = |grund: u16| (
            Horcher { zustand: Zustand::Zu, id: id.clone(), von: von.clone(),
                      besitzer: None, digest: None, sitzung: None },
            vec![Tat::Schliessen(grund)],
        );

        if pfad != WEG {
            return zu(NICHT_DER_WEG);
        }
        if let Some(name) = kopfzeilen.get("x-maer-session") {
            if self.identity.is_none() || !self.sessions.is_live(name) {
                return zu(SITZUNG_ZU_ENDE);
            }
            return (Horcher {
                zustand: Zustand::WartetVersiegelt, id, von,
                besitzer: None, digest: None, sitzung: Some(name.clone()),
            }, vec![]);
        }
        if !self.plain_ways {
            return zu(NUR_INNEN);
        }
        // A socket without the right is closed BEFORE it is accepted.
        let header = kopfzeilen.get("authorization").map(|s| s.as_str());
        let caller = match self.store.caller(header) {
            Ok(c) => c,
            Err(e) => {
                self.protokoll.push(store_failed("looking up who listens", &e));
                return zu(FAILED);
            }
        };
        if !caller.authorized() {
            self.protokoll.push(Zeile::warnung(format!("unauthorized socket from={von}")));
            return zu(NICHT_BERECHTIGT);
        }
        (Horcher {
            zustand: Zustand::WartetImKlaren, id, von,
            besitzer: caller.owner, digest: bearer(header).map(token_digest), sitzung: None,
        }, vec![])
    }

    /// A word from the wire, and what follows from it.
    pub fn horcher_wort(&mut self, h: &mut Horcher, wort: Wort) -> Vec<Tat> {
        match (h.zustand, &wort) {
            (Zustand::Zu, _) => vec![],

            (Zustand::WartetImKlaren, Wort::Verbunden) => {
                // The token can have ended since the upgrade was let in, and whoever
                // ended it found no socket on the list to close. So it is asked once
                // more in the step that puts this one there.
                let owner = match h.digest.as_deref().map_or(Ok(None), |d| self.store.owner_of_token(d)) {
                    Ok(o) => o,
                    Err(e) => {
                        self.protokoll.push(store_failed("looking up who listens", &e));
                        return Self::schliessen(h, FAILED);
                    }
                };
                if owner.is_none() || owner != h.besitzer {
                    return Self::schliessen(h, NICHT_BERECHTIGT);
                }
                h.zustand = Zustand::Offen;
                self.enter(h, Zustellart::Klar);
                vec![Tat::Annehmen]
            }
            (Zustand::WartetVersiegelt, Wort::Verbunden) => {
                h.zustand = Zustand::WartetAufDenErstenRahmen;
                vec![Tat::Annehmen]
            }
            // Anything but a connection is no beginning. Nothing was accepted, so there
            // is nothing to close.
            (Zustand::WartetImKlaren, _) | (Zustand::WartetVersiegelt, _) => {
                h.zustand = Zustand::Zu;
                vec![]
            }

            (Zustand::WartetAufDenErstenRahmen, Wort::Bytes(roh)) => {
                let name = h.sitzung.clone().expect("a sealed listener has a session");
                let klar = match self.sessions.unseal(&name, roh, b"") {
                    Ok(k) => k,
                    Err(SitzungsFehler::Unbekannt(_)) => return Self::schliessen(h, SITZUNG_ZU_ENDE),
                    Err(SitzungsFehler::Chiffre(_)) => return Self::schliessen(h, KEIN_RAHMEN),
                };
                let Ok((kopf, _)) = unpack(&klar) else {
                    self.protokoll.push(Zeile::warnung(format!(
                        "sealed socket refused from={}", h.von)));
                    return Self::schliessen(h, KEIN_RAHMEN);
                };
                let Ok((_, _, _, innere)) = request_of(&kopf) else {
                    return Self::schliessen(h, KEIN_RAHMEN);
                };
                let header = innere.get("authorization").map(|s| s.as_str());
                let caller = match self.store.caller(header) {
                    Ok(c) => c,
                    Err(e) => {
                        self.protokoll.push(store_failed("looking up who listens", &e));
                        return Self::schliessen(h, FAILED);
                    }
                };
                if !caller.authorized() {
                    self.protokoll.push(Zeile::warnung(format!(
                        "unauthorized sealed socket from={}", h.von)));
                    return Self::schliessen(h, NICHT_BERECHTIGT);
                }
                if self.sessions.prove(&name).is_err() {
                    return Self::schliessen(h, SITZUNG_ZU_ENDE);
                }
                h.besitzer = caller.owner;
                h.digest = bearer(header).map(token_digest);
                h.zustand = Zustand::Offen;
                self.sessions.hold(&name);
                self.enter(h, Zustellart::Versiegelt(name));
                vec![]
            }
            // Text is no sealed frame: a listener inside a session speaks only sealed.
            (Zustand::WartetAufDenErstenRahmen, Wort::Text(_)) =>
                Self::schliessen(h, KEIN_RAHMEN),
            (Zustand::WartetAufDenErstenRahmen, Wort::Getrennt) => {
                h.zustand = Zustand::Zu;
                vec![]
            }
            (Zustand::WartetAufDenErstenRahmen, Wort::Verbunden) => vec![],

            (Zustand::Offen, Wort::Getrennt) => {
                self.horcher_austragen(h);
                vec![]
            }
            // A device has nothing to say on this path. What it sends anyway is dropped
            // without a look at it.
            (Zustand::Offen, _) => vec![],
        }
    }

    /// Put a listener on the list. Whoever comes here has shown a token.
    fn enter(&mut self, h: &Horcher, kind: Zustellart) {
        let (Some(owner), Some(digest)) = (&h.besitzer, &h.digest) else { return };
        self.listeners.add(owner, &h.id);
        self.zustellarten.insert(h.id.clone(), Listening { kind, digest: digest.clone() });
    }

    /// Take a listener off the list, however often it is asked for.
    fn leave(&mut self, owner: &str, id: &str) {
        self.listeners.remove(owner, id);
        if let Some(Listening { kind: Zustellart::Versiegelt(name), .. }) = self.zustellarten.remove(id) {
            self.sessions.let_go(&name);
        }
    }

    /// Every listener of this one token is off the list, and what closes it.
    /// Whoever asks has to send that: no announcement finds them any more.
    pub fn hang_up(&mut self, owner: &str, digest: &str) -> Vec<(String, Tat)> {
        let theirs: Vec<String> = self.listeners.audience(owner).into_iter()
            .filter(|id| self.zustellarten.get(id).is_some_and(|l| l.digest == digest))
            .collect();
        for id in &theirs { self.leave(owner, id); }
        theirs.into_iter().map(|id| (id, Tat::Schliessen(NICHT_BERECHTIGT))).collect()
    }

    fn schliessen(h: &mut Horcher, grund: u16) -> Vec<Tat> {
        h.zustand = Zustand::Zu;
        vec![Tat::Schliessen(grund)]
    }

    /// Take a listener off the list, also when the wire has gone by itself.
    pub fn horcher_austragen(&mut self, h: &mut Horcher) {
        if let Some(besitzer) = &h.besitzer {
            self.leave(besitzer, &h.id);
        }
        h.zustand = Zustand::Zu;
    }

    /// One announcement for everybody who listens for this owner, each in its
    /// own form.
    ///
    /// The token of every listener is asked again here. It may have been
    /// withdrawn since the socket opened, also by an operator command in
    /// another process, and this is the one place every announcement passes.
    ///
    /// A listener that is closed here is off the list at once. It is not told
    /// again: an announcement makes things faster and is never the only truth,
    /// and a device that missed one catches up when it asks next.
    pub fn zustellen(&mut self, ansage: &Ansage) -> Vec<(String, Tat)> {
        let mut aus = Vec::new();
        for id in self.listeners.audience(&ansage.owner) {
            let Some(l) = self.zustellarten.get(&id).cloned() else { continue };
            let tat = match self.store.owner_of_token(&l.digest) {
                Err(e) => {
                    self.protokoll.push(store_failed("looking up who still listens", &e));
                    Tat::Schliessen(FAILED)
                }
                Ok(owner) if owner.as_deref() != Some(ansage.owner.as_str()) => Tat::Schliessen(NICHT_BERECHTIGT),
                Ok(_) => match &l.kind {
                    Zustellart::Klar => Tat::SendeText(ansage.text.clone()),
                    Zustellart::Versiegelt(name) => self.sessions.seal(name, ansage.text.as_bytes(), b"")
                        .map_or(Tat::Schliessen(SITZUNG_ZU_ENDE), Tat::SendeBytes),
                },
            };
            if matches!(tat, Tat::Schliessen(_)) {
                self.leave(&ansage.owner, &id);
            }
            aus.push((id, tat));
        }
        aus
    }
}
