// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! A service without a wire, and a device that speaks with it.
#![allow(dead_code)]

use maer_sync::authorization::zufall;
use maer_sync::frames::{pack, unpack};
use maer_sync::handshake::{CipherState, HandshakeState};
use maer_sync::horcher::{Horcher, Tat, Wort};
use maer_sync::identity::{fingerprint, public_of};
use maer_sync::protokoll::{Art, Zeile};
use maer_sync::signin::Offer;
use maer_sync::store::{Anmeldung, Store, StoreError, DEFAULT_KEEP};
use maer_sync::wege::{Anfrage, Antwort, App, Parked, Step};
use serde_json::{json, Value};

pub const SECRET: &str = "a long enough secret";
pub const HERE: &str = "203.0.113.7:40000";
/// Longer than anything waits, on a clock that stands still.
pub const FOREVER: std::time::Duration = std::time::Duration::from_secs(1_000_000);

/// The tables as the first two versions of the store laid them down, word for
/// word. The first one had documents and no accounts.
pub const FIRST: &str = "
    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT);
    CREATE TABLE documents (
        owner      TEXT    NOT NULL,
        kind       TEXT    NOT NULL,
        scope      TEXT    NOT NULL DEFAULT '',
        version    INTEGER NOT NULL,
        body       BLOB    NOT NULL,
        format     INTEGER NOT NULL,
        written_at REAL    NOT NULL,
        PRIMARY KEY (owner, kind, scope, version)
    );
    INSERT INTO documents VALUES ('anna', 'stands', '', 1, x'7b7d', 1, 5.0);
    INSERT INTO documents VALUES ('anna', 'stands', '', 2, x'7b2261223a317d', 1, 6.0);
    INSERT INTO meta VALUES ('schema', '1');";
pub const SECOND: &str = "
    CREATE TABLE accounts (
        owner  TEXT PRIMARY KEY,
        secret TEXT NOT NULL,
        made_at REAL NOT NULL
    );
    CREATE TABLE tokens (
        digest  TEXT PRIMARY KEY,
        owner   TEXT NOT NULL,
        device  TEXT NOT NULL DEFAULT '',
        made_at REAL NOT NULL,
        FOREIGN KEY (owner) REFERENCES accounts(owner) ON DELETE CASCADE
    );
    UPDATE meta SET value='2' WHERE key='schema';";

pub struct Host {
    pub app: App,
    pub key: [u8; 32],
    pub path: std::path::PathBuf,
    pub files: Files,
    /// The path a session begins on and is carried on.
    pub way: &'static str,
}

/// The files of a store, which go away with this.
pub struct Files(pub std::path::PathBuf);

pub struct Session {
    pub name: String,
    pub send: CipherState,
    pub receive: CipherState,
}

/// Tokens without the wire: what a sign-in with a password comes to, and a
/// single row taken away.
pub trait Tokens {
    fn issue_token(&mut self, owner: &str, secret: &str, device: &str) -> Result<Option<String>, StoreError>;
    fn revoke_token(&mut self, digest: &str);
}

impl Tokens for Store {
    fn issue_token(&mut self, owner: &str, secret: &str, device: &str) -> Result<Option<String>, StoreError> {
        let check = self.sign_in_check(owner, device, Offer::Secret(secret.into()), None)?;
        Ok(match self.sign_in_finish(check.derive())? { Anmeldung::Zeichen(z) => Some(z), _ => None })
    }
    fn revoke_token(&mut self, digest: &str) {
        assert_eq!(self.db.execute("DELETE FROM tokens WHERE digest=?1", [digest]).unwrap(), 1);
    }
}

/// A store as the bytes of its file. Laying down an account derives a key on
/// purpose slowly; a witness that only needs the account to be there gets a
/// file of its own with these bytes.
pub fn bytes_of(store: &Store) -> Vec<u8> {
    let copy = Files(std::path::PathBuf::from(format!("{}.copy", store.db.path().unwrap())));
    let _ = std::fs::remove_file(&copy.0);
    store.db.execute("VACUUM INTO ?1", [copy.0.to_str().unwrap()]).unwrap();
    std::fs::read(&copy.0).unwrap()
}

impl Host {
    pub fn new() -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!("under-load-{}-{}.sqlite", std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let _ = std::fs::remove_file(&path);
        static WITH_ANNA: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        let bytes = WITH_ANNA.get_or_init(|| {
            let first = Files(path.with_extension("first"));
            let _ = std::fs::remove_file(&first.0);
            let mut store = Store::open(first.0.to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
            store.create_account("anna", SECRET).unwrap();
            bytes_of(&store)
        });
        std::fs::write(&path, bytes).unwrap();
        let mut store = Store::open(path.to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
        store.decoy().unwrap();
        let mut key = [0u8; 32];
        key.copy_from_slice(&zufall(32).unwrap());
        let print = fingerprint(&public_of(&key)).unwrap();
        Host { app: App::neu(store).mit_kennung(key, &print), key, files: Files(path.clone()), path, way: "/v1/session" }
    }

    pub fn session(&mut self) -> Session {
        let to = Some(public_of(&self.key));
        let mut device = match self.way {
            "/v2/session" => HandshakeState::new_hybrid(true, b"", None, to, None, None, None),
            _ => HandshakeState::new(true, b"", None, to, None),
        }.unwrap();
        let first = device.write_message(b"").unwrap();
        let Step::Done(answer) = self.app.begin(outer_on(self.way, &first, None)) else { panic!("a handshake derives nothing") };
        assert_eq!(answer.status, 200);
        device.read_message(&answer.body).unwrap();
        let (send, receive) = device.split();
        Session { name: answer.kopf("x-maer-session").unwrap().to_string(), send, receive }
    }

    pub fn step(&mut self, s: &mut Session, method: &str, target: &str, token: Option<&str>, body: &[u8]) -> Step {
        let mut headers = json!({ "x-maer-format": "1" });
        if let Some(t) = token {
            headers["authorization"] = json!(format!("Bearer {t}"));
        }
        let frame = pack(&json!({ "method": method, "target": target, "headers": headers }), body).unwrap();
        let sealed = s.send.encrypt_with_ad(b"", &frame).unwrap();
        self.app.begin(outer_on(self.way, &sealed, Some(&s.name)))
    }

    /// The same store as another process opens it: an operator command.
    pub fn beside(&self) -> Store { Store::open(self.path.to_str().unwrap(), DEFAULT_KEEP, None).unwrap() }

    /// From here on every step at this table fails, as on a damaged file.
    pub fn break_table(&self, table: &str) {
        self.app.store.db.execute_batch(&format!("ALTER TABLE {table} RENAME TO {table}_gone")).unwrap();
    }

    /// A request in the clear.
    pub fn plain(&mut self, method: &str, path: &str, query: &str, token: &str, body: &[u8]) -> Antwort {
        let mut a = Anfrage::neu(method, path).mit_frage(query).mit_kopf("x-maer-format", "1")
            .mit_kopf("authorization", &format!("Bearer {token}")).mit_koerper(body);
        a.client = Some(HERE.into());
        self.app.http(&a)
    }

    /// The lines of the log since the last time, the accesses and the others.
    pub fn lines(&mut self) -> (Vec<String>, Vec<String>) {
        let (access, other): (Vec<Zeile>, Vec<Zeile>) =
            self.app.protokoll.drain(..).partition(|z| z.art == Art::Zugriff);
        (access.into_iter().map(|z| z.satz).collect(), other.into_iter().map(|z| z.satz).collect())
    }

    /// A request inside a session that is answered at once.
    pub fn ask(&mut self, s: &mut Session, method: &str, target: &str, token: Option<&str>, body: &[u8]) -> (u16, Value) {
        match self.step(s, method, target, token, body) {
            Step::Done(a) => open(s, &a),
            Step::Derive(p) => { let a = self.derive(p); open(s, &a) }
        }
    }

    pub fn park(&mut self, s: &mut Session, body: Value) -> Box<Parked> {
        match self.step(s, "POST", "/v1/token", None, body.to_string().as_bytes()) {
            Step::Derive(p) => p,
            Step::Done(a) => panic!("answered at once: {:?}", open(s, &a)),
        }
    }

    pub fn derive(&mut self, mut p: Box<Parked>) -> Antwort {
        let checked = p.check.take().unwrap().derive();
        self.app.finish(*p, Some(checked))
    }

    pub fn token(&mut self) -> String {
        let mut s = self.session();
        let (status, said) = self.ask(&mut s, "POST", "/v1/token", None, sign_in("anna", SECRET).to_string().as_bytes());
        assert_eq!(status, 200, "{said}");
        said["token"].as_str().unwrap().to_string()
    }
}

impl Host {
    /// An open listener in the clear.
    pub fn listener(&mut self, token: &str) -> (Horcher, Vec<Tat>) {
        let headers = [("authorization".to_string(), format!("Bearer {token}"))].into();
        let (mut l, mut out) = self.app.horcher_oeffnen("/v1/changes", &headers, Some(HERE));
        out.extend(self.app.horcher_wort(&mut l, Wort::Verbunden));
        assert!(l.ist_offen(), "{out:?}");
        (l, out)
    }

    /// A listener in a session of its own that has not said its first line.
    pub fn sealed_listener(&mut self) -> (Horcher, Session) {
        let s = self.session();
        let headers = [("x-maer-session".to_string(), s.name.clone())].into();
        let (mut l, out) = self.app.horcher_oeffnen("/v1/changes", &headers, Some(HERE));
        assert!(out.is_empty(), "{out:?}");
        assert_eq!(self.app.horcher_wort(&mut l, Wort::Verbunden), [Tat::Annehmen]);
        (l, s)
    }

    /// The first line of a sealed listener, with this token or without one.
    pub fn first_line(&self, s: &mut Session, token: Option<&str>) -> Vec<u8> {
        let mut head = json!({ "method": "GET", "target": "/v1/changes" });
        if let Some(t) = token { head["headers"] = json!({ "authorization": format!("Bearer {t}") }); }
        s.send.encrypt_with_ad(b"", &pack(&head, b"").unwrap()).unwrap()
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{end}", self.0.display()));
        }
    }
}

pub fn outer(body: &[u8], session: Option<&str>) -> Anfrage { outer_on("/v1/session", body, session) }

pub fn outer_on(way: &str, body: &[u8], session: Option<&str>) -> Anfrage {
    let mut a = Anfrage::neu("POST", way).mit_koerper(body);
    a.client = Some(HERE.into());
    match session { Some(n) => a.mit_kopf("x-maer-session", n), None => a }
}

pub fn open(s: &mut Session, a: &Antwort) -> (u16, Value) {
    if a.status != 200 {
        return (a.status, a.als_json().unwrap_or(Value::Null));
    }
    let (head, body) = unpack(&s.receive.decrypt_with_ad(b"", &a.body).expect("the answer opens")).unwrap();
    (head["status"].as_u64().unwrap() as u16, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

pub fn sign_in(owner: &str, secret: &str) -> Value { json!({ "owner": owner, "secret": secret, "device": "d" }) }
