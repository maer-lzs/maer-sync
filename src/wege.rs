// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The paths, and the tunnel through them.
//!
//! **The whole service is a function here, from a request to an answer.** No
//! socket, no runtime, and no clock but the ones handed in. A request from
//! INSIDE a session is the same `Anfrage` as one from outside, only with
//! `innen: true`.
//!
//! Two things belong to the transport and are not here:
//!
//! - **Reading a body from the wire.** One that breaks off can only be told
//!   where the bytes arrive. What gets here is a whole body. The one exception
//!   is the ANNOUNCED length: when `content-length` is there and does not fit, a
//!   write is refused for it here too.
//! - **Sending an announcement.** An accepted write puts its announcement into
//!   the answer, and whoever carries the answer away carries that away too.

use std::collections::BTreeMap;

use crate::frames::{pack, request_of, unpack_owned};
use crate::identity::public_of;
use crate::listeners::Listeners;
use crate::paths::{parse_document_path, parse_katalog_path, parse_listing_path, valid_scope, KATALOG_PATH};
use crate::protokoll::{field, woher, Access, Zeile};
use crate::sitzungsladen::{SessionStore, SitzungsFehler};
use crate::load::{BUSY_SECONDS, SIGN_IN_BODY, SMALL_BODY};
use crate::signin::{Check, Checked, NewPassword, Offer};
use crate::store::{Anmeldung, OwnToken, Store, StoreError};
use crate::versuche::Entry;

use serde_json::{json, Value};

/// A guard for the host and NOT a cap on data: a body above it is refused with
/// 413 before the whole of it is in memory.
pub const DEFAULT_MAX_BODY_BYTES: usize = 64 * 1024 * 1024;

/// Whether the five older paths still answer OUTSIDE a session. On by default,
/// so devices that speak only those keep up until they are updated.
pub const PLAIN_WAYS: &str = "MAER_SYNC_PLAIN_WAYS";

/// How the operator sets the largest body.
pub const GRENZE: &str = "MAER_SYNC_MAX_BODY_BYTES";

/// The settings of the environment as the service reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub plain_ways: bool,
    pub max_body_bytes: usize,
    /// One sentence for every value that could not be read.
    pub unread: Vec<String>,
}

/// Reads both settings. An empty value counts as none, because that is what a
/// compose file hands on for a variable nobody has set.
///
/// A value nobody can read leaves the default, and is said: a slip of the pen
/// must not stop a service that has been running, and it must not look as if
/// it had worked either. A limit of zero counts among those, since it would
/// refuse every write.
pub fn read_settings(plain: Option<&str>, limit: Option<&str>) -> Settings {
    let given = |v: Option<&str>| v.map(|v| v.trim().to_ascii_lowercase()).filter(|v| !v.is_empty());
    let mut unread = Vec::new();
    let plain_ways = match given(plain).as_deref() {
        None | Some("on" | "1" | "yes" | "true") => true,
        Some("off" | "0" | "no" | "false") => false,
        Some(other) => {
            unread.push(format!("{PLAIN_WAYS}: '{}' is neither on nor off; the plain ways stay on", field(other)));
            true
        }
    };
    let max_body_bytes = match given(limit) {
        None => DEFAULT_MAX_BODY_BYTES,
        Some(v) => v.parse().ok().filter(|n| *n > 0).unwrap_or_else(|| {
            unread.push(format!("{GRENZE}: '{}' is not a number of bytes above zero; the limit stays at {DEFAULT_MAX_BODY_BYTES}",
                                field(limit.unwrap_or_default().trim())));
            DEFAULT_MAX_BODY_BYTES
        }),
    };
    Settings { plain_ways, max_body_bytes, unread }
}

/// A request, from outside or from inside. `innen` is never read from the
/// wire: it is set when a session has unsealed the request.
#[derive(Debug, Clone, Default)]
pub struct Anfrage {
    pub method: String,
    pub path: String,
    pub query: Vec<u8>,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
    pub innen: bool,
    pub client: Option<String>,
    /// The name of the session this request was unsealed from. Only for the line of
    /// the log.
    pub sitzung: Option<String>,
    /// The address the limit on attempts counts for. Empty for a request from
    /// outside: then it comes from the peer and `X-Real-IP`
    /// (`versuche::adresse_aus`). Inside it is the address of the ENVELOPE and never
    /// a header of the sealed frame, which the caller writes.
    pub adresse: Option<String>,
}

impl Anfrage {
    pub fn neu(method: &str, path: &str) -> Self {
        Self { method: method.into(), path: path.into(), ..Default::default() }
    }
    pub fn mit_frage(mut self, query: &str) -> Self { self.query = query.as_bytes().to_vec(); self }
    pub fn mit_kopf(mut self, k: &str, v: &str) -> Self {
        self.headers.insert(k.to_ascii_lowercase(), v.into()); self
    }
    pub fn mit_koerper(mut self, body: &[u8]) -> Self { self.body = body.to_vec(); self }
    pub fn von_innen(mut self) -> Self { self.innen = true; self }
}

/// What there is to say to somebody who listens. The answer carries it, the
/// transport sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ansage {
    pub owner: String,
    pub text: String,
}

#[derive(Debug)]
pub struct Antwort {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub ansagen: Vec<Ansage>,
    /// The listeners a sign-out took off the list, each with its close.
    pub closes: Vec<(String, crate::horcher::Tat)>,
    /// Whether this request has shown who asks: a token was taken, or a
    /// sign-in brought one. The status alone does not say it.
    pub proves: bool,
    /// The room its body takes until it is read, if it is not small.
    pub share: Option<tokio::sync::OwnedSemaphorePermit>,
}

impl Antwort {
    pub fn kopf(&self, name: &str) -> Option<&str> {
        self.headers.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    /// The body as JSON, or nothing.
    pub fn als_json(&self) -> Option<Value> { serde_json::from_slice(&self.body).ok() }
    pub fn grund(&self) -> Option<String> {
        self.als_json()?.get("reason")?.as_str().map(|s| s.to_string())
    }
}

fn antwort(status: u16, art: &str, body: Vec<u8>, extra: Vec<(String, String)>) -> Antwort {
    let mut headers = vec![
        ("content-type".to_string(), art.to_string()),
        ("content-length".to_string(), body.len().to_string()),
    ];
    headers.extend(extra);
    Antwort { status, headers, body, ansagen: Vec::new(), closes: Vec::new(), proves: false, share: None }
}

fn als_json(status: u16, wert: Value, extra: Vec<(String, String)>) -> Antwort {
    antwort(status, "application/json", wert.to_string().into_bytes(), extra)
}

fn grund(status: u16, satz: &str) -> Antwort {
    als_json(status, json!({ "reason": satz }), vec![])
}

/// An answer without a body.
pub fn leer(status: u16) -> Antwort {
    antwort(status, "application/json", Vec::new(), vec![])
}

/// The line for a store that did not answer. Doing what, it says itself.
pub(crate) fn store_failed(doing: &str, e: &StoreError) -> Zeile {
    Zeile::warnung(format!("the store failed {doing}: {e}"))
}

/// One catalog row on the wire (addition katalog-1): a deletion mark in a
/// delta carries exactly `id` and `geloescht`; a live row all its fields,
/// and in a delta `"geloescht": false`.
/// `unlesbar` counts rows whose `tief` cannot be read: the writer checks it,
/// so only a damaged file gets here; the row still goes out, `tief` null.
fn katalog_zeile(s: &crate::katalog::Stored, delta: bool, unlesbar: &mut Vec<String>) -> Value {
    if s.geloescht {
        return json!({ "id": s.row.id, "geloescht": true });
    }
    let r = &s.row;
    let tief = match r.tief.as_deref().map(serde_json::from_str::<Value>) {
        None => Value::Null,
        Some(Ok(v)) => v,
        Some(Err(_)) => { unlesbar.push(r.id.clone()); Value::Null }
    };
    let mut z = json!({
        "id": r.id, "art": r.art, "titel": r.titel, "urheber": r.urheber, "sprache": r.sprache,
        "jahr": r.jahr, "rechte": { "kennung": r.rechte_kennung, "url": r.rechte_url },
        "laden": r.laden, "reihen": r.reihen, "auch": r.auch, "tief": tief,
    });
    if let Some(s) = r.beliebt_stufe {
        z["beliebt_stufe"] = json!(s);
    }
    if delta {
        z["geloescht"] = json!(false);
    }
    z
}

/// The host is full for the moment. Nothing has been judged about the request.
pub fn busy() -> Antwort { busy_for(BUSY_SECONDS) }

fn busy_for(seconds: u64) -> Antwort {
    als_json(503, json!({ "reason": "this service is busy; ask again shortly" }),
             vec![("retry-after".into(), seconds.to_string())])
}

/// The new password of a change, or nothing when a field of it is missing or
/// not in its form. The store holds the lengths.
fn new_password(v: Option<&Value>) -> Option<NewPassword> {
    let field = |n: &str| v?.get(n);
    let bytes = |n: &str| field(n)?.as_str().and_then(base64_lesen);
    if field("kdf")?.as_str()? != crate::authorization::KDF {
        return None;
    }
    Some(NewPassword { salt: bytes("salt")?, rounds: field("rounds")?.as_u64()?, proof: bytes("proof")? })
}

fn falsche_methode(method: &str) -> Antwort {
    grund(405, &format!("{method} is not what this path is for"))
}

fn als_bytes(status: u16, body: Vec<u8>, extra: Vec<(String, String)>) -> Antwort {
    antwort(status, "application/octet-stream", body, extra)
}

impl Allowance {
    /// How fast its body has to arrive.
    pub fn pace(&self) -> crate::load::Pace {
        if self.proven { crate::load::PACE } else { crate::load::PACE_UNPROVEN }
    }
}

/// What a request comes to: an answer, or a derivation that is made without
/// holding the service, after which `App::finish` gives the answer.
pub enum Step {
    Done(Antwort),
    Derive(Box<Parked>),
}

/// A sign-in that waits for its derivation. Take `check`, derive, hand both to
/// `App::finish`: always, also when the caller has left, because the attempt
/// counts as under way until then.
pub struct Parked {
    pub check: Option<Check>,
    waiting: Waiting,
    session: String,
    outer: Anfrage,
    inner: Anfrage,
}

/// What a sign-in or a change still needs once the derivation is made.
struct Waiting {
    owner: String,
    device: String,
    address: String,
    client: Option<String>,
    change: bool,
}

/// What a request may bring, known before its body is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allowance {
    pub limit: usize,
    /// Whether the caller has shown who it is, so its body comes out of the
    /// pot nobody else can fill.
    pub proven: bool,
    /// Whether the body counts for anything. The answer to a session that is
    /// over and to a token that opens nothing does not depend on it, so it is
    /// read past and takes no memory.
    pub kept: bool,
}

pub struct App {
    pub store: Store,
    /// How every listener on the list wants its announcement. Apart from
    /// `listeners`, which only knows who listens for whom.
    pub zustellarten: BTreeMap<String, crate::horcher::Listening>,
    /// How many listeners were opened so far; the next one is named by it.
    pub(crate) listeners_opened: u64,
    /// The static private key and its fingerprint. An application without one
    /// answers no handshake: it would answer as nobody.
    pub identity: Option<([u8; 32], String)>,
    pub sessions: SessionStore,
    pub listeners: Listeners,
    pub plain_ways: bool,
    pub max_body_bytes: usize,
    /// Where large answers take their room; the transport sets it.
    pub answers: Option<crate::load::Pot>,
    /// How many answers found none. It spreads when their devices come back.
    pub turned_away: u64,
    /// What there is to write since the last time. The transport takes the lines
    /// and writes them.
    pub protokoll: Vec<Zeile>,
    /// The failed attempts at the sign-in paths, by account and address.
    pub versuche: crate::versuche::Versuche,
    /// Which peers are believed about `X-Real-IP`. The loopback by default; `main`
    /// sets the list from `MAER_SYNC_TRUSTED_PROXIES`.
    pub vertraute_proxys: Vec<std::net::IpAddr>,
    /// The clock of the limit on attempts, in seconds. Handed in, so a witness can
    /// let a window run out without waiting.
    pub uhr: Box<dyn Fn() -> f64 + Send>,
    /// The path of the catalog file, if this service carries one.
    pub katalog: Option<String>,
}


impl App {
    /// With the default settings. Reading the environment is up to `main`.
    pub fn neu(store: Store) -> Self {
        Self {
            store,
            zustellarten: BTreeMap::new(),
            listeners_opened: 0,
            identity: None,
            sessions: SessionStore::new(),
            listeners: Listeners::new(),
            plain_ways: true,
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
            answers: None,
            turned_away: 0,
            protokoll: Vec::new(),
            versuche: crate::versuche::Versuche::neu(),
            vertraute_proxys: crate::versuche::vertraute_aus(None)
                .expect("the default can be read"),
            uhr: Box::new(crate::clock::seconds),
            katalog: None,
        }
    }

    /// Another clock for the limit on attempts. For witnesses.
    pub fn mit_uhr(mut self, uhr: Box<dyn Fn() -> f64 + Send>) -> Self { self.uhr = uhr; self }

    /// The address that counts. See `Anfrage::adresse`.
    fn adresse_von(&self, a: &Anfrage) -> String {
        a.adresse.clone().unwrap_or_else(|| crate::versuche::adresse_aus(
            a.client.as_deref(), a.headers.get("x-real-ip").map(|s| s.as_str()),
            &self.vertraute_proxys))
    }

    pub fn mit_kennung(mut self, private: [u8; 32], abdruck: &str) -> Self {
        self.identity = Some((private, abdruck.to_string()));
        self
    }

    /// The catalog paths (addition katalog-1), behind the gate and the token.
    /// Reads the catalog file only, opened per request so a restart of the
    /// fetch program never holds the service; touches no user data, and its
    /// log line names neither the account nor the token.
    fn katalog_weg(&mut self, a: &Anfrage) -> Antwort {
        use crate::katalog::{Katalog, Since, KATALOG_FORMAT, MAX_PAGE};
        let Some(pfad) = self.katalog.clone() else { return grund(404, "no such path") };
        let Some(quelle) = parse_katalog_path(&a.path) else { return grund(404, "no such path") };
        if a.method != "GET" {
            return falsche_methode(&a.method);
        }
        let frage = frage_lesen(&a.query);
        let anzahl = match frage.get("anzahl") {
            None => MAX_PAGE,
            Some(n) => match n.parse::<usize>() {
                Ok(n) if (1..=MAX_PAGE).contains(&n) => n,
                _ => return grund(400, "anzahl is not between 1 and 5000"),
            },
        };
        let seit = match frage.get("seit") {
            None => None,
            Some(v) => match v.parse::<i64>() {
                Ok(v) if v >= 0 => Some(v),
                _ => return grund(400, "seit is not a version"),
            },
        };
        let nach = frage.get("nach").map(|s| s.as_str());
        let art = if seit.is_some() { "delta" } else { "voll" };
        let zeile = |status: u16| Zeile::hinweis(format!("katalog quelle={} art={art} status={status}", field(&quelle)));
        let k = match Katalog::open_read(&pfad) {
            Ok(k) => k,
            Err(e) => {
                self.protokoll.push(Zeile::warnung(format!("katalog quelle={} unreadable: {e}", field(&quelle))));
                return als_json(503, json!({ "reason": "the catalog cannot be read right now" }),
                                vec![("retry-after".into(), "300".into())]);
            }
        };
        let (page, delta) = match seit {
            None => match k.full(&quelle, nach, anzahl) {
                Ok(p) => (p, false),
                Err(e) => return self.katalog_fehler(&quelle, e),
            },
            Some(v) => match k.since(&quelle, v, nach, anzahl) {
                Ok(Since::Page(p)) => (p, true),
                Ok(Since::TooOld { .. }) => {
                    self.protokoll.push(zeile(410));
                    return als_json(410, json!({ "reason": "seit is older than this service answers a delta for",
                                                 "voll": format!("{KATALOG_PATH}/{quelle}") }), vec![]);
                }
                Ok(Since::Unknown { .. }) => {
                    self.protokoll.push(zeile(400));
                    return grund(400, "seit is above the version of the catalog");
                }
                Err(e) => return self.katalog_fehler(&quelle, e),
            },
        };
        let etag = format!("\"{KATALOG_FORMAT}-{quelle}-{}\"", page.version);
        if a.headers.get("if-none-match").map(|v| v.trim()) == Some(etag.as_str()) {
            self.protokoll.push(zeile(304));
            // No body; the contract fence reads statuses behind the answer helpers.
            return als_bytes(304, Vec::new(), vec![("etag".into(), etag)]);
        }
        let mut unlesbar = vec![];
        let zeilen: Vec<Value> = page.zeilen.iter().map(|s| katalog_zeile(s, delta, &mut unlesbar)).collect();
        if let Some(erste) = unlesbar.first() {
            self.protokoll.push(Zeile::warnung(format!(
                "katalog quelle={}: tief unreadable in {} rows, first id={}; sent as null", field(&quelle), unlesbar.len(), field(erste))));
        }
        self.protokoll.push(zeile(200));
        als_json(200, json!({
            "katalog_format": KATALOG_FORMAT, "quelle": quelle, "version": page.version,
            "zeilen": zeilen, "weiter": page.weiter,
        }), vec![("etag".into(), etag)])
    }

    fn katalog_fehler(&mut self, quelle: &str, e: crate::katalog::KatalogError) -> Antwort {
        self.protokoll.push(Zeile::warnung(format!("katalog quelle={} unreadable: {e}", field(quelle))));
        als_json(503, json!({ "reason": "the catalog cannot be read right now" }),
                 vec![("retry-after".into(), "300".into())])
    }
    /// The catalog file this service reads (read only), if it carries one.
    pub fn mit_katalog(mut self, pfad: &str) -> Self { self.katalog = Some(pfad.to_string()); self }

    // ----------------------------------------------------------------- HTTP

    /// A request, an answer, and a line for the access.
    ///
    /// **Every request gets its line HERE**, inside and outside, with the status
    /// that was given. The one exception is an envelope: a sealed request comes by
    /// TWICE, as `POST /v1/session` from outside and unsealed from inside. The inner
    /// line names the path that counts. An envelope that fails ITSELF gets a line,
    /// because then there is no inner one.
    pub fn http(&mut self, a: &Anfrage) -> Antwort {
        let gab = self.entscheiden(a);
        self.note(a, &gab);
        gab
    }

    fn note(&mut self, a: &Anfrage, gab: &Antwort) {
        if !(ist_getragener_umschlag(a) && gab.status == 200) {
            let frage = frage_lesen(&a.query);
            let grund = if gab.status >= 400 { gab.grund() } else { None };
            self.protokoll.push(Zeile::zugriff(&Access {
                from: &woher(a.client.as_deref()), session: a.sitzung.as_deref(), inner: a.innen,
                method: &a.method, path: &a.path, scope: frage.get("scope").map_or("", |s| s),
                status: gab.status, reason: grund.as_deref(),
            }));
        }
    }

    /// The same decision for the transport, which must not hold the service
    /// while a credential is derived.
    ///
    /// Only a sign-in and a change of password leave with `Step::Derive`, and
    /// both speak only inside a session. The sealed body is given up as soon as
    /// it is open, so a document never stands in memory twice for longer than
    /// that takes.
    pub fn begin(&mut self, mut a: Anfrage) -> Step {
        let name = match a.headers.get("x-maer-session") {
            Some(n) if ist_getragener_umschlag(&a) && a.method == "POST"
                && self.identity.is_some() && a.body.len() <= self.max_body_bytes => n.clone(),
            _ => return Step::Done(self.http(&a)),
        };
        let sealed = std::mem::take(&mut a.body);
        let mut inner = match self.open_envelope(&a, &sealed, &name) {
            Ok(i) => i,
            Err(gab) => { self.note(&a, &gab); return Step::Done(gab); }
        };
        drop(sealed);
        let gab = if inner.method == "POST" && matches!(inner.path.as_str(), "/v1/token" | "/v1/password") {
            match self.prepare(&inner) {
                Ok((check, waiting)) => {
                    inner.body = Vec::new();
                    return Step::Derive(Box::new(Parked {
                        check: Some(check), waiting, session: name, outer: a, inner,
                    }));
                }
                Err(gab) => gab,
            }
        } else {
            self.entscheiden(&inner)
        };
        Step::Done(self.answer_inner(&a, &inner, &name, gab))
    }

    /// The second half of a parked sign-in. `None` when the derivation did not
    /// come to an end: then nothing was measured, and nothing counts.
    pub fn finish(&mut self, parked: Parked, checked: Option<Checked>) -> Antwort {
        let gab = match checked {
            Some(c) => self.complete(parked.waiting, c),
            None => {
                self.versuche.end(&parked.waiting.owner, &parked.waiting.address);
                self.protokoll.push(Zeile::warnung(format!(
                    "a derivation did not come to an end from={}", woher(parked.waiting.client.as_deref()))));
                leer(500)
            }
        };
        self.answer_inner(&parked.outer, &parked.inner, &parked.session, gab)
    }

    fn answer_inner(&mut self, outer: &Anfrage, inner: &Anfrage, name: &str, gab: Antwort) -> Antwort {
        self.note(inner, &gab);
        let sealed = self.seal_answer(name, gab);
        self.note(outer, &sealed);
        sealed
    }

    /// The answer to a request the store could not serve: no body, and the cause
    /// in the log. It says nothing about the caller and nothing about the data.
    ///
    /// A store somebody else holds for a moment, an operator command for example,
    /// is no failure of this kind: nothing was decided, and the device comes back.
    fn failed(&mut self, doing: &str, e: &StoreError) -> Antwort {
        self.protokoll.push(store_failed(doing, e));
        if e.is_busy() { busy() } else { leer(500) }
    }

    /// How large a body may be and which pot it comes out of, from what stands
    /// in the clear: the path, the name of a session, a token.
    ///
    /// A fresh session may begin with a whole document, and who asks stands
    /// only inside it. So the limit there is the one for documents, and what
    /// keeps it in bounds is the pot all unproven callers share.
    pub fn allowance(&mut self, method: &str, path: &str, headers: &BTreeMap<String, String>) -> Allowance {
        let small = Allowance { limit: SMALL_BODY.min(self.max_body_bytes), proven: false, kept: true };
        let most = self.max_body_bytes;
        let large = |proven| Allowance { limit: most, proven, kept: true };
        // The limit stays: a smaller one would tell a device with a large document
        // that it is too large, where it has to hear that its session is over.
        let refused = Allowance { limit: most, proven: false, kept: false };
        if path == "/v1/session" || path == "/v2/session" {
            return match headers.get("x-maer-session") {
                Some(name) if !self.sessions.is_live(name) => refused,
                Some(name) => large(self.sessions.is_proven(name)),
                None => small,
            };
        }
        if method != "PUT" {
            return small;
        }
        // A store that does not answer has shown nobody. The request itself
        // meets it again and says so.
        match self.store.caller(headers.get("authorization").map(|s| s.as_str())) {
            Ok(c) if !c.authorized() => refused,
            caller => large(caller.is_ok()),
        }
    }

    /// The ORDER of the gates here is what matters, not any single line. It is
    /// fixed case by case in `vektoren/wege.json`.
    fn entscheiden(&mut self, a: &Anfrage) -> Antwort {
        // Health answers before everything else, whatever the method and also when
        // the plain ways are closed. It says nothing about the store.
        if a.path == "/v1/health" {
            return als_json(200, json!({ "ok": true }), vec![]);
        }
        // The old path of the key answers 404, whatever the method. An app of
        // version 5 asks it before EVERY sign-in and every session, and only a 404
        // stops it BEFORE it sends a password; after a 401 or a 426 it would go on. So
        // the path stands here although the contract does not list it any more.
        if a.path == "/v1/key" {
            return grund(404, "no such path");
        }
        if a.path == "/v2/key" {
            if a.method != "GET" { return falsche_methode(&a.method); }
            let mut aus = self.schluessel();
            if aus.status == 200 {
                aus.headers.push(("x-maer-contract".into(), crate::contract::VERSION.into()));
            }
            return aus;
        }
        if a.path == "/v1/session" {
            if a.method != "POST" { return falsche_methode(&a.method); }
            return self.sitzung(a, false);
        }
        // The hybrid handshake (addition session-pq-1). With a session header
        // it is the same door as /v1/session: names live in one table.
        if a.path == "/v2/session" {
            if a.method != "POST" { return falsche_methode(&a.method); }
            return self.sitzung(a, true);
        }
        // The three sign-in paths speak ONLY inside a session, whatever the switch
        // for the plain ways says: they carry the values that stand for a person.
        if matches!(a.path.as_str(), "/v1/token" | "/v1/salt" | "/v1/password") {
            if !a.innen {
                return grund(426, "the sign-in paths speak only inside a session");
            }
            return match (a.path.as_str(), a.method.as_str()) {
                ("/v1/token" | "/v1/password", "POST") => self.sign_in(a),
                ("/v1/salt", "GET") => self.salz(a),
                _ => falsche_methode(&a.method),
            };
        }
        // Its answer carries a token, so it is given only inside a session as well.
        if a.path == "/v1/own-token" && !a.innen {
            return grund(426, "a token is given only inside a session");
        }
        // This gate stands BEFORE the token: with the plain ways closed a request
        // WITH a good token is 426 too, and so is an unknown path. It is said, because
        // a device that still speaks in the clear has to learn it.
        if !self.plain_ways && !a.innen {
            return grund(426, "this service speaks only inside a session");
        }

        if a.path == "/v1/sign-out" { return self.sign_out(a); }
        self.for_token(a, |app, owner, digest| app.for_owner(a, owner, digest))
    }

    /// `/v1/sign-out`: the token of this request ends, and nothing else.
    ///
    /// It does not go through `for_token`, which asks for the token once more when
    /// the answer is there: here it is gone by then, on purpose.
    fn sign_out(&mut self, a: &Anfrage) -> Antwort {
        let header = a.headers.get("authorization").map(|s| s.as_str());
        let owner = match self.store.caller(header) {
            Ok(c) => c.owner,
            Err(e) => return self.failed("looking up who asks", &e),
        };
        let (Some(owner), Some(token)) = (owner, crate::authorization::bearer(header)) else {
            return self.unauthorized(a);
        };
        if a.method != "POST" { return Antwort { proves: true, ..falsche_methode(&a.method) }; }
        let digest = crate::authorization::token_digest(token);
        let device = match self.store.end_token(&digest) {
            Ok(Some(d)) => d,
            Ok(None) => return self.unauthorized(a),
            Err(e) => return self.failed("signing out", &e),
        };
        self.protokoll.push(Zeile::hinweis(format!("signed out from={} owner={} device={}",
            woher(a.client.as_deref()), field(&owner), field(&device))));
        let closes = self.hang_up(&owner, &digest);
        Antwort { closes, proves: true, ..als_json(200, json!({ "ok": true }), vec![]) }
    }

    /// `/v1/own-token`: a token that came to this device by a backup is held by
    /// the former device too. This one gets its own, and the other keeps its.
    fn own_token(&mut self, a: &Anfrage, owner: &str, digest: &str) -> Antwort {
        if a.method != "POST" { return falsche_methode(&a.method); }
        if a.body.len() > SIGN_IN_BODY.min(self.max_body_bytes) {
            return grund(413, "the request is larger than this host takes");
        }
        let asked = serde_json::from_slice::<Value>(&a.body).ok();
        let Some(device) = asked.as_ref().and_then(|v| v.get("device")?.as_str()).filter(|d| !d.is_empty()) else {
            return grund(400, "this path wants a device");
        };
        match self.store.own_token(digest, device) {
            Ok(OwnToken::Own) => als_json(200, json!({ "own": true }), vec![]),
            Ok(OwnToken::New(token)) => {
                self.protokoll.push(Zeile::hinweis(format!("a sign-in of its own from={} owner={} device={}",
                    woher(a.client.as_deref()), field(owner), field(device))));
                als_json(200, json!({ "own": false, "token": token }), vec![])
            }
            Ok(OwnToken::Nobody) => self.unauthorized(a),
            Err(e) => self.failed("giving a device a sign-in of its own", &e),
        }
    }

    /// Answer a request whose token holds, with `work`.
    ///
    /// The token is asked again when the answer is there. An operator command is
    /// another process and may take the account away in between; what was read
    /// then may already belong to the next one of that name. A write is not asked
    /// again: it asked in its own step, and it stands.
    pub fn for_token(&mut self, a: &Anfrage, work: impl FnOnce(&mut Self, String, &str) -> Antwort) -> Antwort {
        let header = a.headers.get("authorization").map(|s| s.as_str());
        let caller = match self.store.caller(header) {
            Ok(c) => c,
            Err(e) => return self.failed("looking up who asks", &e),
        };
        let digest = crate::authorization::bearer(header).map(crate::authorization::token_digest).unwrap_or_default();
        let Some(owner) = caller.owner else { return self.unauthorized(a) };
        let mut gab = work(self, owner.clone(), &digest);
        if gab.ansagen.is_empty() {
            match self.store.owner_of_token(&digest) {
                Ok(still) if still.as_ref() == Some(&owner) => {}
                Ok(_) => return self.unauthorized(a),
                Err(e) => return self.failed("looking up who asks", &e),
            }
        }
        gab.proves = true;
        self.room_for(gab)
    }

    /// An answer stays in memory until it is read, so one that is not small needs
    /// room. Without it the device asks again, when answers nobody reads have met
    /// their end; the seconds differ, so devices turned away together come back
    /// apart. A write that was taken is never told anything else.
    fn room_for(&mut self, mut gab: Antwort) -> Antwort {
        let Some(pot) = &self.answers else { return gab };
        if gab.body.len() <= crate::load::PIECE || !gab.ansagen.is_empty() { return gab; }
        gab.share = pot.answer(gab.body.len());
        if gab.share.is_some() { return gab; }
        self.turned_away = self.turned_away.wrapping_add(1);
        Antwort { proves: true, ..busy_for(crate::load::WRITE_WAIT.as_secs() + self.turned_away % 16) }
    }

    fn unauthorized(&mut self, a: &Anfrage) -> Antwort {
        self.protokoll.push(Zeile::warnung(format!(
            "unauthorized from={} method={} path={}",
            woher(a.client.as_deref()), field(&a.method), field(&a.path))));
        let mut kopf = vec![("www-authenticate".to_string(), "Bearer".to_string())];
        // A WITHDRAWN token says why: otherwise the device asks for the password as
        // if nothing had happened.
        if let Some(g) = self.rueckzug_von(a.headers.get("authorization").map(|s| s.as_str())) {
            kopf.push(("x-maer-refusal".into(), g));
        }
        als_json(401, json!({ "reason": crate::authorization::DENIED }), kopf)
    }

    /// What an accepted token opens.
    fn for_owner(&mut self, a: &Anfrage, owner: String, digest: &str) -> Antwort {
        if a.path == KATALOG_PATH || a.path.starts_with(&format!("{KATALOG_PATH}/")) {
            return self.katalog_weg(a);
        }
        if a.path == "/v1/own-token" { return self.own_token(a, &owner, digest); }
        if let Some(sorte) = parse_listing_path(&a.path) {
            if a.method != "GET" { return falsche_methode(&a.method); }
            return self.liste(&owner, &sorte);
        }
        let Some(sorte) = parse_document_path(&a.path) else {
            return grund(404, "no such path");
        };
        let frage = frage_lesen(&a.query);
        let bereich = frage.get("scope").cloned().unwrap_or_default();
        if !valid_scope(Some(&bereich)) {
            return grund(400, "the scope is not a scope");
        }
        match a.method.as_str() {
            "GET" => self.holen(&owner, &sorte, &bereich),
            "PUT" => self.legen(a, digest, &owner, &sorte, &bereich),
            _ => falsche_methode(&a.method),
        }
    }

    /// The PUBLIC static key, so a device can pin it. It asks for no token: this
    /// is the first thing a device fetches.
    ///
    /// **This is where the first trust comes from.** Over an open wire anybody in
    /// between can hand out a key of their own here. Pinning it is up to the device,
    /// and turns a later change into an event.
    fn schluessel(&self) -> Antwort {
        let Some((private, abdruck)) = &self.identity else {
            return grund(503, "this service has no static key");
        };
        als_json(200, json!({
            "key": base64(&public_of(private)),
            "fingerprint": abdruck,
        }), vec![])
    }

    // ------------------------------------------------------------- The tunnel

    /// Without the header of a session: answer a handshake and give back its name.
    /// With it: carry a sealed request in that session.
    ///
    /// Nothing here is JSON: these are two messages of a protocol with a fixed form.
    fn sitzung(&mut self, a: &Anfrage, hybrid: bool) -> Antwort {
        let Some((private, _)) = self.identity else {
            return grund(503, "this service has no static key");
        };
        if a.body.len() > self.max_body_bytes {
            return grund(413, "a handshake is not this large");
        }
        if let Some(name) = a.headers.get("x-maer-session").cloned() {
            return self.versiegelt(a, &name);
        }
        if a.body.len() > SMALL_BODY {
            return grund(413, "a handshake is not this large");
        }
        let opened = if hybrid {
            self.sessions.open_hybrid(&a.body, &private, b"")
        } else {
            self.sessions.open(&a.body, &private, b"")
        };
        match opened {
            // Every way to be no handshake is ONE answer. Saying which would tell
            // somebody who probes how far they came.
            Err(_) => {
                self.protokoll.push(Zeile::warnung(format!(
                    "handshake refused from={}", woher(a.client.as_deref()))));
                grund(400, "this is not a handshake")
            }
            Ok((name, reply, _)) =>
                als_bytes(200, reply, vec![("x-maer-session".into(), name)]),
        }
    }

    /// A request inside a session: open it, send it through the same doors as
    /// every other request, seal the answer.
    ///
    /// The frame carries method, target, headers and body, so the token rides in
    /// `Authorization` as the contract says, only that nobody in between can read
    /// it.
    ///
    /// A session that has ended is 410 and nothing else. A message that does not
    /// open is 400, and the session survives it: the counter of the cipher moves on
    /// only when one opens, so noise under a stolen name costs its owner nothing.
    fn versiegelt(&mut self, a: &Anfrage, name: &str) -> Antwort {
        let innen = match self.open_envelope(a, &a.body, name) {
            Ok(i) => i,
            Err(gab) => return gab,
        };
        let gab = self.http(&innen);
        self.seal_answer(name, gab)
    }

    /// The request inside an envelope, or the answer to an envelope that does
    /// not carry one.
    fn open_envelope(&mut self, a: &Anfrage, sealed: &[u8], name: &str) -> Result<Anfrage, Antwort> {
        let klartext = match self.sessions.unseal(name, sealed, b"") {
            Ok(k) => k,
            Err(SitzungsFehler::Unbekannt(_)) => return Err(grund(410, "this session has ended")),
            Err(SitzungsFehler::Chiffre(_)) => {
                self.protokoll.push(Zeile::warnung(format!(
                    "sealed message refused from={}", woher(a.client.as_deref()))));
                return Err(grund(400, "this is not a sealed message"));
            }
        };
        let Ok((kopf, koerper)) = unpack_owned(klartext) else {
            return Err(grund(400, "this is not a request"));
        };
        let Ok((method, pfad, frage, kopfzeilen)) = request_of(&kopf) else {
            return Err(grund(400, "this is not a request"));
        };
        // A session does not nest, and the key is what it was made with. The refusal
        // goes back UNSEALED, like every refusal of the outer layer: it is no answer to
        // the inner request.
        if pfad == "/v1/session" || pfad == "/v2/session" || pfad == "/v2/key" {
            return Err(grund(400, "this path is not answered inside a session"));
        }

        // The TRUE length wins over the announced one. The body is exactly what came
        // out of the frame; a number in its head that says something else decides
        // nothing.
        let mut innere_kopfzeilen = kopfzeilen;
        innere_kopfzeilen.insert("content-length".into(), koerper.len().to_string());
        Ok(Anfrage {
            method, path: pfad, query: frage,
            headers: innere_kopfzeilen, body: koerper,
            innen: true, client: a.client.clone(), sitzung: Some(name.to_string()),
            adresse: Some(self.adresse_von(a)),
        })
    }

    /// Seal the answer to an inner request.
    ///
    /// Proven means: this session carried a request that showed WHO asks. An
    /// accepted token shows it, and a sign-in or a change of password that
    /// brought one. No other answer does, whatever its status.
    fn seal_answer(&mut self, name: &str, mut gab: Antwort) -> Antwort {
        // They are off the list already, so they close whatever becomes of the answer.
        let closes = std::mem::take(&mut gab.closes);
        Antwort { closes, ..self.sealed(name, gab) }
    }

    fn sealed(&mut self, name: &str, gab: Antwort) -> Antwort {
        if gab.proves && self.sessions.prove(name).is_err() {
            return grund(410, "this session has ended");
        }

        let kopf_zurueck: BTreeMap<String, String> = gab.headers.iter()
            .filter(|(k, _)| !k.eq_ignore_ascii_case("content-length"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let Ok(roh) = pack(&json!({ "status": gab.status, "headers": kopf_zurueck }), &gab.body)
        else {
            return grund(400, "this is not a request");
        };
        match self.sessions.seal(name, &roh, b"") {
            Err(SitzungsFehler::Unbekannt(_)) => grund(410, "this session has ended"),
            Err(SitzungsFehler::Chiffre(_)) => grund(400, "this is not a sealed message"),
            Ok(versiegelt) => {
                let mut aus = als_bytes(200, versiegelt, vec![]);
                // The announcement of the inner write goes out with it.
                aus.ansagen = gab.ansagen;
                aus.share = gab.share;
                aus
            }
        }
    }

    // ------------------------------------------------------- The five paths

    /// `/v1/token`: a proof, or a password the service knows (only for an account
    /// that has not moved yet). `/v1/password`: change the password, and with it
    /// the move of an account.
    fn sign_in(&mut self, a: &Anfrage) -> Antwort {
        match self.prepare(a) {
            Ok((check, waiting)) => self.complete(waiting, check.derive()),
            Err(gab) => gab,
        }
    }

    /// Everything before the derivation: read the request, hold the limits,
    /// fetch what the derivation needs.
    fn prepare(&mut self, a: &Anfrage) -> Result<(Check, Waiting), Antwort> {
        if a.body.len() > SIGN_IN_BODY.min(self.max_body_bytes) {
            return Err(grund(413, "the request is larger than this host takes"));
        }
        let change = a.path == "/v1/password";
        let satz = if change { "this path wants an owner, the current credential and the new one" }
                   else { "this path wants an owner and a proof" };
        let Ok(gefragt) = serde_json::from_slice::<Value>(&a.body) else {
            return Err(grund(400, satz));
        };
        let Some(owner) = gefragt.get("owner").and_then(|v| v.as_str()) else {
            return Err(grund(400, satz));
        };
        let device = gefragt.get("device").and_then(|v| v.as_str()).unwrap_or("");
        let address = self.adresse_von(a);
        // The limit BEFORE any derivation: a lock after the expensive
        // comparison spares the host nothing.
        if let Some(s) = self.versuche.gesperrt(owner, &address, (self.uhr)()) {
            return Err(self.locked(owner, &address, s));
        }

        // The new one first: a change whose goal is not readable does not even
        // ask whether the caller is the right one.
        let new = if change { Some(new_password(gefragt.get("new"))
            .ok_or_else(|| grund(400, "the new password is not readable"))?) } else { None };
        let credential = if change { gefragt.get("current") } else { Some(&gefragt) };
        let given = |n: &str| credential.and_then(|v| v.get(n)).and_then(|v| v.as_str());
        let offer = match (given("proof"), given("secret")) {
            (Some(_), Some(_)) if change => return Err(grund(400, satz)),
            (Some(b), _) => Offer::Proof(base64_lesen(b)
                .filter(|r| r.len() == crate::authorization::PROOF_BYTES)
                .ok_or_else(|| grund(400, satz))?),
            (None, Some(s)) => Offer::Secret(s.to_string()),
            (None, None) => return Err(grund(400, satz)),
        };

        match self.versuche.begin(owner, &address, (self.uhr)()) {
            Entry::Open => {}
            Entry::Locked(s) => return Err(self.locked(owner, &address, s)),
            Entry::Busy => return Err(busy()),
        }
        match self.store.sign_in_check(owner, device, offer, new) {
            Ok(check) => {
                if check.unreadable {
                    self.protokoll.push(Zeile::warnung(format!(
                        "the stored form of an account cannot be read, nothing fits it owner={}", field(owner))));
                }
                Ok((check, Waiting {
                    owner: owner.into(), device: device.into(), address, client: a.client.clone(), change,
                }))
            }
            Err(e) => {
                self.versuche.end(owner, &address);
                Err(match e {
                    StoreError::Refused(_) if change => grund(400, "the new password is not readable"),
                    e => self.failed("beginning a sign-in", &e),
                })
            }
        }
    }

    /// Everything after it: what the store says, and what that means for the
    /// limit and the log.
    fn complete(&mut self, w: Waiting, checked: Checked) -> Antwort {
        let Waiting { owner, device, address, client, change } = w;
        self.versuche.end(&owner, &address);
        let von = woher(client.as_deref());
        match self.store.sign_in_finish(checked) {
            Ok(Anmeldung::Zeichen(zeichen)) => {
                self.versuche.erfolg(&owner, &address);
                if change {
                    self.protokoll.push(Zeile::hinweis(format!(
                        "password changed from={von} owner={} device={}; \
every other sign-in of this owner is withdrawn", field(&owner), field(&device))));
                } else {
                    self.protokoll.push(Zeile::hinweis(format!(
                        "sign-in from={von} owner={} device={}", field(&owner), field(&device))));
                }
                let mut gab = als_json(200, json!({ "token": zeichen }), vec![]);
                gab.proves = true;
                gab
            }
            // The password is right, but the operator set it. No failed attempt, and no
            // token.
            Ok(Anmeldung::NurWechsel) => {
                self.versuche.erfolg(&owner, &address);
                self.protokoll.push(Zeile::hinweis(format!(
                    "sign-in with the password the operator set from={von} owner={}", field(&owner))));
                grund(428, "the operator set this password; change it on /v1/password")
            }
            // The store did not answer: nothing was measured, so it is neither
            // a refusal nor an attempt.
            Err(e) => self.failed("finishing a sign-in", &e),
            // The same answer for a wrong secret and for an account that does not exist.
            // Anything else would make it a list of who has an account.
            Ok(Anmeldung::Abgewiesen) => {
                self.versuche.fehlschlag(&owner, &address, (self.uhr)());
                let what = if change { "password change" } else { "sign-in" };
                self.protokoll.push(Zeile::warnung(format!("{what} refused from={von} owner={}", field(&owner))));
                grund(401, crate::authorization::DENIED)
            }
        }
    }

    /// `/v1/salt?owner=`: the same shape for every name.
    fn salz(&mut self, a: &Anfrage) -> Antwort {
        let owner = frage_lesen(&a.query).get("owner").cloned().unwrap_or_default();
        if owner.is_empty() {
            return grund(400, "this path wants an owner");
        }
        match self.store.salz_fuer(&owner) {
            Ok(s) => als_json(200, json!({
                "salt": base64(&s.salt),
                "kdf": crate::authorization::KDF,
                "rounds": s.rounds,
                "form": s.form,
            }), vec![]),
            Err(e) => self.failed(&format!("reading a salt owner={}", field(&owner)), &e),
        }
    }

    /// The 429 and its line in the log.
    fn locked(&mut self, owner: &str, adresse: &str, sekunden: u64) -> Antwort {
        self.protokoll.push(Zeile::warnung(format!(
            "sign-in held back from={} owner={} for={sekunden}s", field(adresse), field(owner))));
        als_json(429, json!({ "reason": "too many failed attempts; try again later" }),
                 vec![("retry-after".into(), sekunden.to_string())])
    }

    /// Why the token that was presented was withdrawn, or nothing.
    fn rueckzug_von(&mut self, kopf: Option<&str>) -> Option<String> {
        let digest = crate::authorization::token_digest(crate::authorization::bearer(kopf)?);
        self.store.grund_des_rueckzugs(&digest).unwrap_or_else(|e| {
            self.protokoll.push(store_failed("reading why a sign-in was withdrawn", &e));
            None
        })
    }

    fn liste(&mut self, owner: &str, sorte: &str) -> Antwort {
        let gefunden = match self.store.scopes(owner, sorte) {
            Ok(g) => g,
            Err(e) => return self.failed("listing documents", &e),
        };
        let dokumente: Vec<Value> = gefunden.into_iter()
            .map(|(bereich, etikett, format)| json!({
                "scope": bereich, "version": etikett, "format": format }))
            .collect();
        als_json(200, json!({ "kind": sorte, "documents": dokumente }), vec![])
    }

    fn holen(&mut self, owner: &str, sorte: &str, bereich: &str) -> Antwort {
        match self.store.current(owner, sorte, bereich) {
            Ok(Some(held)) => als_bytes(200, held.body, vec![
                ("etag".into(), held.etag),
                ("x-maer-format".into(), held.format.to_string()),
            ]),
            Ok(None) => grund(404, "no such document"),
            Err(e) => self.failed("reading a document", &e),
        }
    }

    fn legen(&mut self, a: &Anfrage, digest: &str, owner: &str, sorte: &str, bereich: &str) -> Antwort {
        // To GUESS a format would let every device that forgets the header replace
        // documents a newer version has written.
        let Some(format) = a.headers.get("x-maer-format").and_then(|v| v.parse::<i64>().ok()).filter(|f| *f >= 1)
        else {
            return grund(400, "the write named no format");
        };
        let written = format!("from={} owner={} kind={} scope={}",
                              woher(a.client.as_deref()), field(owner), field(sorte), field(bereich));
        if a.body.len() > self.max_body_bytes {
            self.protokoll.push(Zeile::warnung(format!(
                "write too large {written} limit={}", self.max_body_bytes)));
            return grund(413, "the document is larger than this host takes");
        }
        // The one incompleteness that can still be seen here: an announced length
        // that is not true. Nothing is stored: a write that breaks off is no smaller
        // document but half of one.
        if let Some(angekuendigt) = a.headers.get("content-length").and_then(|v| v.parse::<usize>().ok()) {
            if angekuendigt != a.body.len() {
                self.protokoll.push(Zeile::warnung(format!(
                    "incomplete write {written} announced={angekuendigt}")));
                return grund(400, "the write ended before the body did");
            }
        }
        // What the service cannot read never replaces what it holds. An EMPTY body is
        // no broken document: that is the empty state, and the store has a sentence of
        // its own for it.
        if !a.body.is_empty() && !crate::readable::is_document(&a.body) {
            self.protokoll.push(Zeile::warnung(format!(
                "unreadable write {written} bytes={}", a.body.len())));
            return grund(400, "the write is not readable as a document");
        }

        let geschrieben = self.store.write_with_token(
            digest, owner, sorte, &a.body, format, bereich,
            a.headers.get("if-match").map(|s| s.as_str()),
            a.headers.get("x-maer-declared-shrink").map(|s| s == "1").unwrap_or(false));
        let (urteil, etikett) = match geschrieben {
            Ok(Some(g)) => g,
            Ok(None) => return self.unauthorized(a),
            // Without a body: the contract names no sentence for a 500.
            Err(e) => return self.failed("writing a document", &e),
        };

        if !urteil.accepted() {
            self.protokoll.push(Zeile::warnung(format!(
                "refused {written} status={} reason={}", urteil.status, urteil.reason)));
            // The refusal stands without the tag too; the device reads anew.
            let gehalten = self.store.current(owner, sorte, bereich).unwrap_or_else(|e| {
                self.protokoll.push(store_failed("reading the version a write was refused for", &e));
                None
            });
            let extra = gehalten.map(|h| vec![("etag".to_string(), h.etag)]).unwrap_or_default();
            return als_json(urteil.status, json!({ "reason": urteil.reason }), extra);
        }
        let etikett = etikett.unwrap_or_default();
        let mut aus = als_json(200,
            json!({ "reason": urteil.reason, "version": etikett }),
            vec![("etag".into(), etikett.clone())]);
        // EXACTLY ONE announcement for every accepted write, however many listen.
        // Whoever carries it away spreads it.
        aus.ansagen = vec![Ansage {
            owner: owner.to_string(),
            text: json!({ "kind": sorte, "scope": bereich, "version": etikett }).to_string(),
        }];
        aus
    }
}

/// A `POST /v1/session` WITH the header of a session is an envelope: it
/// carries an inner request, and that writes its own line. Without the header it
/// is the handshake itself.
fn ist_getragener_umschlag(a: &Anfrage) -> bool {
    !a.innen && (a.path == "/v1/session" || a.path == "/v2/session") && a.headers.contains_key("x-maer-session")
}

// ------------------------------------------- The little HTTP this needs

/// The query as a map, its values decoded: a device that encodes the colon in
/// its name has to find its own document again. A pair without `=` is left out.
pub fn frage_lesen(roh: &[u8]) -> BTreeMap<String, String> {
    let text = String::from_utf8_lossy(roh);
    let mut aus = BTreeMap::new();
    for paar in text.split('&') {
        if let Some((k, v)) = paar.split_once('=') {
            aus.insert(k.to_string(), prozent_lesen(v));
        }
    }
    aus
}

/// `%XX` back into a byte. `+` stays `+`.
fn prozent_lesen(s: &str) -> String {
    let b = s.as_bytes();
    let mut aus: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hoch = (b[i + 1] as char).to_digit(16);
            let tief = (b[i + 2] as char).to_digit(16);
            if let (Some(h), Some(t)) = (hoch, tief) {
                aus.push((h * 16 + t) as u8);
                i += 3;
                continue;
            }
        }
        aus.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&aus).into_owned()
}

/// base64 as RFC 4648 has it, with padding. A character outside the alphabet
/// makes the whole input invalid.
pub fn base64_lesen(text: &str) -> Option<Vec<u8>> {
    const TAFEL: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut aus = Vec::new();
    let (mut puffer, mut wie_viel) = (0u32, 0u32);
    for c in text.trim().bytes() {
        if c == b'=' { break; }
        if c.is_ascii_whitespace() { continue; }
        // Leaving it out would read a damaged file as a shorter key.
        let i = TAFEL.iter().position(|&t| t == c)?;
        puffer = (puffer << 6) | i as u32;
        wie_viel += 6;
        if wie_viel >= 8 {
            wie_viel -= 8;
            aus.push((puffer >> wie_viel) as u8);
        }
    }
    Some(aus)
}

pub fn base64(roh: &[u8]) -> String {
    const TAFEL: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut aus = String::with_capacity(roh.len().div_ceil(3) * 4);
    for stueck in roh.chunks(3) {
        let b0 = stueck[0] as u32;
        let b1 = *stueck.get(1).unwrap_or(&0) as u32;
        let b2 = *stueck.get(2).unwrap_or(&0) as u32;
        let drei = (b0 << 16) | (b1 << 8) | b2;
        aus.push(TAFEL[(drei >> 18 & 63) as usize] as char);
        aus.push(TAFEL[(drei >> 12 & 63) as usize] as char);
        aus.push(if stueck.len() > 1 { TAFEL[(drei >> 6 & 63) as usize] as char } else { '=' });
        aus.push(if stueck.len() > 2 { TAFEL[(drei & 63) as usize] as char } else { '=' });
    }
    aus
}
