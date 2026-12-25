// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The wire driven whole, from the first byte of a connection to its last, on a
//! clock that stands still: every limit in time and number that `wire.rs` hands
//! on to a caller. What the program is told at its start is in
//! `settings_wire.rs`.

mod common;

use common::{sign_in, Files, Host, FOREVER, SECRET};
use futures_util::{SinkExt, StreamExt};
use maer_sync::authorization::derivations;
use maer_sync::frames::{pack, unpack};
use maer_sync::handshake::{CipherState, HandshakeState};
use maer_sync::identity::public_of;
use maer_sync::load::{CONNECTIONS, DERIVATIONS, FIRST_LINE_WAIT, HEAD_WAIT, PACE, PACE_UNPROVEN, PER_ADDRESS, PIECE,
                      POT_BYTES, SMALL_BODY, WRITE_WAIT};
use maer_sync::katalog::Katalog;
use maer_sync::versuche::GRENZE;
use maer_sync::wege::App;
use maer_sync::wire::Dienst;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::time::{sleep, Instant};
use tokio_tungstenite::tungstenite::protocol::{Message, Role};
use tokio_tungstenite::WebSocketStream;

const PROXY: &str = "10.1.1.1:5000";

/// The clock moves only when nothing works, so a busy host changes nothing and
/// what never comes is red at once.
fn block<F: std::future::Future>(f: F) -> F::Output { block_with(512, f) }

/// The same with so many threads for what is derived.
fn block_with<F: std::future::Future>(threads: usize, f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).max_blocking_threads(threads).build().unwrap()
        .block_on(async { tokio::time::timeout(FOREVER, f).await })
        .expect("the witness waits for something that does not come")
}

struct Service { wire: Arc<Dienst>, key: [u8; 32], token: String, log: Arc<Mutex<String>>, files: Files }

impl Service {
    fn new() -> Self { Self::with(|_| {}) }
    fn with(set: impl FnOnce(&mut App)) -> Self { Self::with_log(set, |_| {}) }
    /// The same, with something that sees every line before it is written.
    fn with_log(set: impl FnOnce(&mut App), sees: impl Fn(&str) + Send + Sync + 'static) -> Self {
        let mut h = Host::new();
        let token = h.token();
        h.app.protokoll.clear();
        h.app.vertraute_proxys = vec!["10.1.1.1".parse().unwrap()];
        set(&mut h.app);
        let log = Arc::new(Mutex::new(String::new()));
        let into = Arc::clone(&log);
        let wire = Dienst::new(h.app, Box::new(move |l| { sees(l); let mut s = into.lock().unwrap(); s.push_str(l); s.push('\n'); }));
        Service { wire: wire.unwrap_or_else(|e| panic!("{e}")), key: h.key, token, log, files: h.files }
    }
    fn connect(&self, peer: &str) -> Caller { self.connect_over(peer, 64 * 1024) }
    /// The same over a wire that holds only so much of what nobody has read yet.
    fn connect_over(&self, peer: &str, holds: usize) -> Caller {
        let (here, there) = tokio::io::duplex(holds);
        tokio::spawn(Arc::clone(&self.wire).serve(there, peer.parse().unwrap()));
        Caller(here)
    }
    /// What a signed-in device sends along in the clear.
    fn bearer(&self) -> String {
        let token = &self.token;
        header("authorization", &format!("Bearer {token}")) + &header("x-maer-format", "1")
    }
    /// Something at the store, beside the service.
    fn at_the_store(&self, what: &str) {
        rusqlite::Connection::open(&self.files.0).unwrap().execute_batch(what).unwrap();
    }
    async fn session(&self, peer: &str) -> Device {
        let mut wire = self.connect(peer);
        let mut state = HandshakeState::new(true, b"", None, Some(public_of(&self.key)), None).unwrap();
        let answer = wire.ask("POST", "/v1/session", "", &state.write_message(b"").unwrap()).await.unwrap();
        assert_eq!(answer.status, 200);
        state.read_message(&answer.body).unwrap();
        let (send, receive) = state.split();
        Device { wire, name: answer.header("x-maer-session").unwrap(), send, receive }
    }
}

fn header(name: &str, value: &str) -> String { format!("{name}: {value}\r\n") }

struct Reply { status: u16, head: String, body: Vec<u8> }

impl Reply {
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| l.strip_prefix(&format!("{name}: "))).map(str::to_string)
    }
}

/// The other end of a connection.
struct Caller(DuplexStream);

impl Caller {
    /// The head of a request, and nothing of its body.
    async fn begin(&mut self, method: &str, path: &str, extra: &str, length: usize) {
        let head = format!("{method} {path} HTTP/1.1\r\nhost: x\r\ncontent-length: {length}\r\n{extra}\r\n");
        let _ = self.0.write_all(head.as_bytes()).await;
    }
    async fn ask(&mut self, method: &str, path: &str, extra: &str, body: &[u8]) -> Option<Reply> {
        self.begin(method, path, extra, body.len()).await;
        let _ = self.0.write_all(body).await;
        self.reply().await
    }
    /// The next answer, or nothing when the connection ends without one.
    async fn reply(&mut self) -> Option<Reply> {
        let mut all = vec![];
        while !all.ends_with(b"\r\n\r\n") { all.push(self.0.read_u8().await.ok()?); }
        let head = String::from_utf8(all).unwrap().to_lowercase();
        let mut r = Reply { status: head[9..12].parse().unwrap(), head, body: vec![] };
        r.body = vec![0; r.header("content-length").map_or(0, |n| n.parse().unwrap())];
        self.0.read_exact(&mut r.body).await.ok()?;
        Some(r)
    }
    async fn health(&mut self, extra: &str) -> Option<u16> { self.ask("GET", "/v1/health", extra, b"").await.map(|r| r.status) }
    async fn upgrade(&mut self, extra: &str) -> Option<u16> {
        self.ask("GET", "/v1/changes", &format!("upgrade: websocket\r\nconnection: Upgrade\r\nsec-websocket-version: 13\r\n\
sec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n{extra}"), b"").await.map(|r| r.status)
    }
    async fn socket(self) -> WebSocketStream<DuplexStream> { WebSocketStream::from_raw_socket(self.0, Role::Client, None).await }
}

struct Device { wire: Caller, name: String, send: CipherState, receive: CipherState }

impl Device {
    fn envelope(&self) -> String { format!("x-maer-session: {}\r\n", self.name) }
    fn seal(&mut self, method: &str, target: &str, token: Option<&str>, body: &[u8]) -> Vec<u8> {
        let mut headers = json!({ "x-maer-format": "1" });
        if let Some(t) = token { headers["authorization"] = json!(format!("Bearer {t}")); }
        self.seal_with(method, target, headers, body)
    }
    fn seal_with(&mut self, method: &str, target: &str, headers: Value, body: &[u8]) -> Vec<u8> {
        self.send.encrypt_with_ad(b"", &pack(&json!({ "method": method, "target": target, "headers": headers }), body).unwrap()).unwrap()
    }
    fn open(&mut self, r: &Reply) -> (u16, Value) {
        let inner = self.open_whole(r);
        (inner.status, serde_json::from_slice(&inner.body).unwrap_or(Value::Null))
    }
    /// The answer inside, in the form one in the clear has.
    fn open_whole(&mut self, r: &Reply) -> Reply {
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        let (head, body) = unpack(&self.receive.decrypt_with_ad(b"", &r.body).unwrap()).unwrap();
        let lines = head["headers"].as_object().unwrap().iter().map(|(k, v)| format!("{}: {}\n", k.to_lowercase(), v.as_str().unwrap()));
        Reply { status: head["status"].as_u64().unwrap() as u16, head: lines.collect(), body }
    }
    async fn ask(&mut self, method: &str, target: &str, token: Option<&str>, body: &[u8]) -> (u16, Value) {
        let sealed = self.seal(method, target, token, body);
        let r = self.wire.ask("POST", "/v1/session", &self.envelope(), &sealed).await.unwrap();
        self.open(&r)
    }
}

/// A caller in the clear, or one inside a session, that asks the same.
enum Way { Clear(Caller), Sealed(Box<Device>) }

impl Way {
    async fn both(s: &Service) -> [(&'static str, Way); 2] {
        [("in the clear", Way::Clear(s.connect("198.51.100.1:1000"))),
         ("inside a session", Way::Sealed(Box::new(s.session("198.51.100.1:1001").await)))]
    }
    async fn ask(&mut self, method: &str, target: &str, headers: &[(&str, &str)], body: &[u8]) -> Reply {
        match self {
            Way::Clear(c) => {
                let lines: String = headers.iter().map(|(k, v)| header(k, v)).collect();
                c.ask(method, target, &lines, body).await.unwrap()
            }
            Way::Sealed(d) => {
                let map: serde_json::Map<String, Value> = headers.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
                let sealed = d.seal_with(method, target, Value::Object(map), body);
                let r = d.wire.ask("POST", "/v1/session", &d.envelope(), &sealed).await.unwrap();
                d.open_whole(&r)
            }
        }
    }
}

/// A document of this size.
fn document(size: usize) -> Vec<u8> {
    let mut d = vec![b'a'; size];
    (d[0], d[size - 1]) = (b'"', b'"');
    d
}

/// Until everything that can go on without the clock has.
async fn settle() { for _ in 0..2000 { tokio::task::yield_now().await; } }

// ------------------------------------------------ From the wire to the rules and back

/// What a rule decides by has to reach it, and what it says has to reach the
/// caller, on both ways: method, path, query, each header, the body.
#[test]
fn every_part_of_a_request_reaches_its_rule_and_every_part_of_an_answer_its_caller() {
    block(async {
        let s = Service::new();
        let token = s.token.clone();
        let holder = format!("Bearer {token}");
        for (way, mut w) in Way::both(&s).await {
            let scope = if way == "in the clear" { "a%3A1" } else { "b%3A1" };
            let target = format!("/v1/doc/stands?scope={scope}");
            let auth = ("Authorization", holder.as_str());
            let put: Vec<(Vec<(&str, &str)>, Vec<u8>, u16, Option<&str>)> = vec![
                (vec![], document(1000), 401, None),
                (vec![auth], document(1000), 400, None),
                (vec![auth, ("X-Maer-Format", "0")], document(1000), 400, None),
                (vec![auth, ("X-Maer-Format", "3")], b"no document".to_vec(), 400, None),
                (vec![auth, ("X-Maer-Format", "3")], document(1000), 200, Some("1")),
                (vec![auth, ("X-Maer-Format", "3")], document(1000), 412, Some("1")),
                (vec![auth, ("X-Maer-Format", "3"), ("If-Match", "7")], document(1000), 412, Some("1")),
                (vec![auth, ("X-Maer-Format", "2"), ("If-Match", "1")], document(1000), 409, Some("1")),
                (vec![auth, ("X-Maer-Format", "3"), ("If-Match", "1")], document(499), 409, Some("1")),
                (vec![auth, ("X-Maer-Format", "3"), ("If-Match", "1"), ("X-Maer-Declared-Shrink", "0")], document(9), 409, Some("1")),
                (vec![auth, ("X-Maer-Format", "3"), ("If-Match", "1"), ("X-Maer-Declared-Shrink", "1")], document(9), 200, Some("2")),
            ];
            for (n, (headers, body, status, etag)) in put.iter().enumerate() {
                let r = w.ask("PUT", &target, headers, body).await;
                assert_eq!((r.status, r.header("etag").as_deref()), (*status, *etag), "{way}, write {n}: {}", String::from_utf8_lossy(&r.body));
            }
            let r = w.ask("GET", &target, &[auth], b"").await;
            assert_eq!((r.status, r.body.as_slice()), (200, &document(9)[..]), "{way}");
            assert_eq!((r.header("etag").as_deref(), r.header("x-maer-format").as_deref()), (Some("2"), Some("3")), "{way}");
            assert_eq!(r.header("content-type").as_deref(), Some("application/octet-stream"), "{way}");
            assert_eq!(w.ask("GET", "/v1/doc/stands?scope=other", &[auth], b"").await.status, 404, "{way}");
            assert_eq!(w.ask("POST", &target, &[auth], b"").await.status, 405, "{way}");
            let r = w.ask("GET", "/v1/docs/stands", &[auth], b"").await;
            let listed: Value = serde_json::from_slice(&r.body).unwrap();
            assert!(listed["documents"].as_array().unwrap().iter().any(|d| d["scope"] == scope.replace("%3A", ":") && d["version"] == "2"), "{way}: {listed}");
        }
    });
}

/// What the store could not do is said as that on both ways, and never as
/// "there is nothing" or "you may not".
#[test]
fn a_store_that_does_not_answer_reaches_the_caller_as_that() {
    for (damage, others, tokens_hold) in [("ALTER TABLE tokens RENAME TO gone", 500, false), ("ALTER TABLE documents RENAME TO gone", 500, true)] {
        block(async {
            let s = Service::new();
            let holder = format!("Bearer {}", s.token);
            let ways = Way::both(&s).await;
            s.at_the_store(damage);
            for (way, mut w) in ways {
                for (method, target) in [("GET", "/v1/doc/stands"), ("PUT", "/v1/doc/stands"), ("GET", "/v1/docs/stands")] {
                    let r = w.ask(method, target, &[("authorization", &holder), ("x-maer-format", "1")], b"{}").await;
                    assert_eq!((r.status, r.body.len()), (others, 0), "{way}: {method} {target}, {damage}");
                    assert!(r.header("www-authenticate").is_none(), "{way}: {method} {target}");
                }
                assert_eq!(w.ask("GET", "/v1/unknown", &[("authorization", &holder)], b"").await.status,
                           if tokens_hold { 404 } else { 500 }, "{way}");
            }
            assert!(s.log.lock().unwrap().contains("the store failed "));
        });
    }
}

#[test]
fn a_catalog_that_cannot_be_read_reaches_the_caller_with_its_time() {
    let h = Host::new();
    let file = Files(h.path.with_extension("catalog"));
    let path = file.0.to_str().unwrap().to_string();
    Katalog::open(&path).unwrap().close_clean().unwrap();
    block(async {
        let s = Service::with(|app| app.katalog = Some(path.clone()));
        let holder = format!("Bearer {}", s.token);
        let ways = Way::both(&s).await;
        for (way, mut w) in ways {
            for query in ["", "?seit=0"] {
                let target = format!("/v1/katalog/librivox{query}");
                let r = w.ask("GET", &target, &[("authorization", &holder)], b"").await;
                assert_ne!(r.status, 503, "{way}: whole, or this measures nothing");
            }
            let beside = rusqlite::Connection::open(&path).unwrap();
            beside.execute_batch("ALTER TABLE stand RENAME TO gone").unwrap();
            for query in ["", "?seit=0"] {
                let target = format!("/v1/katalog/librivox{query}");
                let r = w.ask("GET", &target, &[("authorization", &holder)], b"").await;
                assert_eq!((r.status, r.header("retry-after").as_deref()), (503, Some("300")), "{way} {query}");
            }
            beside.execute_batch("ALTER TABLE gone RENAME TO stand").unwrap();
        }
    });
}

/// The attempts count for the address the envelope came from, through the whole
/// wire, and the answer says how long to wait.
#[test]
fn sealed_attempts_through_a_proxy_count_for_the_address_it_names() {
    block(async {
        let s = Service::new();
        let try_it = async |real: &str, inner: &str, secret: &str| {
            let mut d = s.session(PROXY).await;
            let sealed = d.seal_with("POST", "/v1/token", json!({ "x-real-ip": inner }), sign_in("anna", secret).to_string().as_bytes());
            let r = d.wire.ask("POST", "/v1/session", &(d.envelope() + &header("x-real-ip", real)), &sealed).await.unwrap();
            d.open_whole(&r)
        };
        for n in 0..GRENZE {
            assert_eq!(try_it("198.51.100.1", &format!("203.0.113.{n}"), "wrong").await.status, 401, "attempt {n}");
        }
        let locked = try_it("198.51.100.1", "203.0.113.200", SECRET).await;
        assert_eq!(locked.status, 429);
        let wait: u64 = locked.header("retry-after").unwrap().parse().unwrap();
        assert!((1..=900).contains(&wait), "{wait}");
        assert_eq!(try_it("198.51.100.2", "198.51.100.1", SECRET).await.status, 200);
    });
}

/// What stands for a device never stands in a line, on any way that asks for
/// it, whether it is taken or not. The whole wire is asked, so the lines the
/// transport writes itself count too.
#[test]
fn no_way_that_asks_for_a_token_leaves_what_was_shown_in_the_log() {
    const SOCKET: &str = "upgrade: websocket\r\nconnection: Upgrade\r\nsec-websocket-version: 13\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n";
    let mut h = Host::new();
    let withdrawn = h.token();
    let file = Files(h.path.with_extension("catalog"));
    let catalog = file.0.to_str().unwrap().to_string();
    Katalog::open(&catalog).unwrap().close_clean().unwrap();
    let digest = maer_sync::authorization::token_digest(&withdrawn);
    let unknown = maer_sync::authorization::new_token().unwrap();
    block(async {
        let s = Service::with(|app| {
            app.katalog = Some(catalog.clone());
            app.store.db.execute("INSERT INTO tokens (digest, owner, device, made_at, withdrawn) VALUES (?1, 'anna', 'old', 1.0, 'password-changed')",
                                 [&digest]).unwrap();
        });
        for (what, value, header, holds) in [
            ("unknown", &unknown, format!("Bearer {unknown}"), false),
            ("withdrawn", &withdrawn, format!("Bearer {withdrawn}"), false),
            ("without its word", &s.token, s.token.clone(), false),
            ("under another word", &s.token, format!("Basic {}", s.token), false),
            ("with something behind it", &s.token, format!("Bearer {} and more", s.token), false),
            ("one that holds", &s.token, format!("Bearer {}", s.token), true),
        ] {
            let said = || std::mem::take(&mut *s.log.lock().unwrap());
            let quiet = |at: &str, lines: &str| {
                assert_eq!(lines.contains("WARNING maer.sync unauthorized "), !holds, "{what}, {at}: {lines}");
                let hashed = maer_sync::authorization::token_digest(value);
                for piece in [&value[..8], &value[value.len() - 8..], &hashed[..8]] {
                    assert!(!lines.contains(piece), "{what}, {at}: {lines}");
                }
                assert!(!lines.contains("Bearer") && !lines.contains("Basic"), "{what}, {at}: {lines}");
            };
            for (way, mut w) in Way::both(&s).await {
                for target in ["/v1/docs/stands", "/v1/katalog/librivox"] {
                    said();
                    let r = w.ask("GET", target, &[("authorization", &header)], b"").await;
                    assert_eq!(r.status, if holds { 200 } else { 401 }, "{what}, {way}: {target}");
                    quiet(&format!("{way}: {target}"), &said());
                }
            }

            said();
            let mut c = s.connect("198.51.100.1:1000");
            let r = c.ask("GET", "/v1/changes", &format!("{SOCKET}authorization: {header}\r\n"), b"").await.unwrap();
            assert_eq!(r.status, if holds { 101 } else { 403 }, "{what}");
            quiet("a socket in the clear", &said());

            let mut d = s.session("198.51.100.2:1").await;
            let mut c = s.connect("198.51.100.1:1000");
            assert_eq!(c.upgrade(&d.envelope()).await, Some(101));
            let mut socket = c.socket().await;
            said();
            let first = d.seal_with("GET", "/v1/changes", json!({ "authorization": header }), b"");
            socket.send(Message::Binary(first.into())).await.unwrap();
            settle().await;
            quiet("a sealed socket", &said());
        }
    });
}

/// A sign-in that waits for its turn keeps the place of its caller, or one
/// address could have any number of them waiting.
#[test]
fn a_sign_in_that_waits_keeps_its_place_behind_a_proxy() {
    block(async {
        let s = Service::new();
        let from = header("x-real-ip", "198.51.100.1");
        let turns = s.wire.derivations.acquire_many(DERIVATIONS as u32).await.unwrap();
        let mut d = s.session(PROXY).await;
        let sealed = d.seal("POST", "/v1/token", None, sign_in("anna", SECRET).to_string().as_bytes());
        d.wire.begin("POST", "/v1/session", &(d.envelope() + &from), sealed.len()).await;
        d.wire.0.write_all(&sealed).await.unwrap();
        settle().await;
        let mut held = vec![];
        for n in 1..PER_ADDRESS {
            let mut c = s.connect(PROXY);
            assert_eq!(c.health(&from).await, Some(200), "{n} of its places are taken");
            c.begin("PUT", "/v1/doc/stands", &from, 10).await;
            settle().await;
            held.push(c);
        }
        assert_eq!(s.connect(PROXY).health(&from).await, Some(503), "the sign-in has the last one");
        assert!(s.log.lock().unwrap().contains(" path=/v1/health scope=- status=503 reason=too many at once from this address "));
        assert_eq!(s.connect(PROXY).health(&header("x-real-ip", "198.51.100.2")).await, Some(200));
        drop(turns);
        let r = d.wire.reply().await.unwrap();
        assert_eq!(d.open(&r).0, 200);
        settle().await;
        assert_eq!(s.connect(PROXY).health(&from).await, Some(200));
        let log = s.log.lock().unwrap().clone();
        assert!(!log.contains(maer_sync::versuche::VERTRAUT_VAR), "a proxy that is trusted is not complained about: {log}");
    });
}

// ------------------------------------------------ Sockets

/// An upgrade is one that says so in both headers. One that is refused has the
/// line of its refusal and no other.
#[test]
fn half_an_upgrade_is_an_ordinary_request_and_a_refused_one_has_one_line() {
    block(async {
        let s = Service::new();
        let mut c = s.connect("198.51.100.1:1000");
        for half in ["upgrade: websocket\r\n", "connection: upgrade\r\n", "upgrade: websocket\r\nconnection: keep-alive\r\n", "upgrade: other\r\nconnection: upgrade\r\n"] {
            assert_eq!(c.health(half).await, Some(200), "{half}");
        }
        s.log.lock().unwrap().clear();
        for (extra, status, reason) in [
            ("sec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n", 403, "not authorized code=4401"), ("", 400, "this upgrade names no key"),
        ] {
            let r = s.connect("198.51.100.1:1000").ask("GET", "/v1/changes", &format!("upgrade: websocket\r\nconnection: Upgrade\r\n{extra}"), b"").await.unwrap();
            assert_eq!(r.status, status);
            let log = std::mem::take(&mut *s.log.lock().unwrap());
            assert_eq!(log.matches(" access ").count(), 1, "{log}");
            assert!(log.contains(&format!(" inner=false method=GET path=/v1/changes scope=- status={status} reason={reason} ms=")), "{log}");
        }
    });
}

#[test]
fn a_socket_without_its_first_line_ends_and_gives_its_place_back() {
    // An address counts its connections; behind a proxy it counts what the proxy carries.
    for (peer, from) in [("198.51.100.1:1000", ""), (PROXY, "x-real-ip: 198.51.100.1\r\n")] {
        block(async {
            let s = Service::new();
            let named = s.session("198.51.100.2:1").await.envelope();
            let begin = Instant::now();
            let mut sockets = vec![];
            for _ in 0..PER_ADDRESS {
                let mut c = s.connect(peer);
                assert_eq!(c.upgrade(&format!("{named}{from}")).await, Some(101));
                sockets.push(c);
            }
            let turned_away = |status: Option<u16>| if from.is_empty() { status.is_none() } else { status == Some(503) };
            assert!(turned_away(s.connect(peer).health(from).await), "every place is taken");
            sleep(FIRST_LINE_WAIT - Duration::from_secs(1)).await;
            assert!(turned_away(s.connect(peer).health(from).await), "and held until the wait is over");
            for c in &mut sockets { c.0.read_to_end(&mut vec![]).await.unwrap(); }
            assert_eq!(begin.elapsed().as_secs(), FIRST_LINE_WAIT.as_secs());
            settle().await;
            assert_eq!(s.connect(peer).health(from).await, Some(200));
        });
    }
}

#[test]
fn a_socket_that_said_its_first_line_stays_open_and_hears() {
    block(async {
        let s = Service::new();
        let mut d = s.session("198.51.100.2:1").await;
        let mut c = s.connect("198.51.100.1:1000");
        assert_eq!(c.upgrade(&d.envelope()).await, Some(101));
        let mut sealed = c.socket().await;
        let first = d.seal("GET", "/v1/changes", Some(&s.token), b"");
        sealed.send(Message::Binary(first.into())).await.unwrap();
        let mut c = s.connect("198.51.100.1:1001");
        assert_eq!(c.upgrade(&s.bearer()).await, Some(101));
        let mut clear = c.socket().await;

        sleep(FIRST_LINE_WAIT * 100).await;
        assert_eq!(s.connect("198.51.100.3:1").ask("PUT", "/v1/doc/stands?scope=g1", &s.bearer(), b"{}").await.unwrap().status, 200);
        let mut writer = s.session("198.51.100.3:2").await;
        assert_eq!(writer.ask("PUT", "/v1/doc/stands?scope=g2", Some(&s.token), b"{}").await.0, 200);
        for scope in ["g1", "g2"] {
            let Message::Text(t) = clear.next().await.unwrap().unwrap() else { panic!("no text") };
            assert!(t.contains(&format!("\"scope\":\"{scope}\"")), "{t}");
            let Message::Binary(b) = sealed.next().await.unwrap().unwrap() else { panic!("not sealed") };
            assert_eq!(d.receive.decrypt_with_ad(b"", &b).unwrap(), t.as_bytes());
        }
    });
}

/// A device that does not read what it is told keeps no place and no queue. One
/// that reads is not touched, however long nothing is said to it.
#[test]
fn a_socket_that_reads_nothing_ends_and_gives_its_place_back() {
    block(async {
        let s = Service::new();
        let mut reads = s.connect("198.51.100.2:1000");
        assert_eq!(reads.upgrade(&s.bearer()).await, Some(101));
        let mut reads = reads.socket().await;
        let mut silent = vec![];
        for _ in 0..PER_ADDRESS {
            let mut c = s.connect_over("198.51.100.1:1000", 256);
            assert_eq!(c.upgrade(&s.bearer()).await, Some(101));
            silent.push(c);
        }
        let mut writer = s.connect("198.51.100.3:1");
        for n in 0..20 {
            assert_eq!(writer.ask("PUT", &format!("/v1/doc/stands?scope=g{n}"), &s.bearer(), b"{}").await.unwrap().status, 200);
            let Message::Text(t) = reads.next().await.unwrap().unwrap() else { panic!("no text") };
            assert!(t.contains(&format!("\"scope\":\"g{n}\"")), "{t}");
        }
        settle().await;
        sleep(WRITE_WAIT - Duration::from_secs(1)).await;
        assert_eq!(s.connect("198.51.100.1:1").health("").await, None, "a slow device has its time");
        sleep(Duration::from_secs(2)).await;
        settle().await;
        assert_eq!(s.connect("198.51.100.1:1").health("").await, Some(200), "its places are free");
        sleep(WRITE_WAIT * 100).await;
        let mut writer = s.connect("198.51.100.3:2");
        assert_eq!(writer.ask("PUT", "/v1/doc/stands?scope=last", &s.bearer(), b"{}").await.unwrap().status, 200);
        let Message::Text(t) = reads.next().await.unwrap().unwrap() else { panic!("no text") };
        assert!(t.contains("\"scope\":\"last\""), "{t}");
    });
}

/// Words that say nothing about who listens do not buy a stranger more time. A
/// device that has said it is asked for nothing more, and its pings are answered.
#[test]
fn a_ping_is_answered_and_is_no_first_line() {
    block(async {
        let s = Service::new();
        let named = s.session("198.51.100.2:1").await.envelope();
        let mut c = s.connect("198.51.100.1:1000");
        assert_eq!(c.upgrade(&named).await, Some(101));
        let mut stranger = c.socket().await;
        let begin = Instant::now();
        let mut answered = 0;
        loop {
            sleep(FIRST_LINE_WAIT / 4).await;
            if stranger.send(Message::Ping(vec![1].into())).await.is_err() { break; }
            match stranger.next().await { Some(Ok(Message::Pong(_))) => answered += 1, _ => break }
            assert!(begin.elapsed() < FIRST_LINE_WAIT * 2, "still open after {answered} pings");
        }
        assert!(answered > 0, "a ping is answered");

        let mut c = s.connect("198.51.100.1:1000");
        assert_eq!(c.upgrade(&s.bearer()).await, Some(101));
        let mut device = c.socket().await;
        for _ in 0..20 {
            sleep(FIRST_LINE_WAIT).await;
            device.send(Message::Ping(vec![2].into())).await.unwrap();
            assert!(matches!(device.next().await, Some(Ok(Message::Pong(_)))));
        }
    });
}

#[test]
fn a_first_line_that_shows_nobody_ends_the_socket_with_its_code() {
    block(async {
        let s = Service::new();
        for (first, code) in [("no frame", 4400), ("text", 4400), ("no token", 4401)] {
            let mut d = s.session("198.51.100.2:1").await;
            let mut c = s.connect("198.51.100.1:1000");
            let r = c.ask("GET", "/v1/changes", &format!("upgrade: websocket\r\nconnection: Upgrade\r\nsec-websocket-version: 13\r\n\
sec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n{}", d.envelope()), b"").await.unwrap();
            // The example of RFC 6455, 1.3, in lower case like the whole head here.
            assert_eq!(r.header("sec-websocket-accept").as_deref(), Some("s3pplmbitxaq9kygzzhzrbk+xoo="));
            let mut socket = c.socket().await;
            socket.send(match first {
                "no frame" => Message::Binary(vec![0; 40].into()),
                "text" => Message::Text("hello".into()),
                _ => Message::Binary(d.seal("GET", "/v1/changes", None, b"").into()),
            }).await.unwrap();
            let Some(Ok(Message::Close(Some(said)))) = socket.next().await else { panic!("{first}: no close") };
            assert_eq!(u16::from(said.code), code, "{first}");
            settle().await;
            let line = format!(" INFO maer.sync socket close from=198.51.100.1:1000 code={code} reason={}", said.reason);
            assert!(s.log.lock().unwrap().contains(&line), "{first}: {line}");
        }
    });
}

#[test]
fn a_socket_takes_no_long_message() {
    block(async {
        let s = Service::new();
        for (size, ends_at_once) in [(SMALL_BODY, false), (SMALL_BODY + 1, true)] {
            let mut c = s.connect("198.51.100.1:1000");
            assert_eq!(c.upgrade(&s.bearer()).await, Some(101));
            let mut socket = c.socket().await;
            // The service may have ended it before the last byte is out.
            let _ = socket.send(Message::Binary(vec![0; size].into())).await;
            settle().await;
            let open = s.connect("198.51.100.3:1").ask("PUT", &format!("/v1/doc/stands?scope=s{size}"), &s.bearer(), b"{}").await;
            assert_eq!(open.unwrap().status, 200);
            let heard = matches!(socket.next().await, Some(Ok(Message::Text(_))));
            assert_eq!(heard, !ends_at_once, "{size} bytes");
        }
    });
}

// ------------------------------------------------ Connections

#[test]
fn a_connection_without_a_head_ends_and_one_that_asks_in_time_stays() {
    block(async {
        let s = Service::new();
        let mut half = s.connect("198.51.100.1:1000");
        let begin = Instant::now();
        half.0.write_all(b"GET /v1/health HTTP/1.1\r\n").await.unwrap();
        assert!(half.reply().await.is_none());
        assert_eq!(begin.elapsed().as_secs(), HEAD_WAIT.as_secs());

        let mut c = s.connect("198.51.100.1:1000");
        for _ in 0..5 {
            assert_eq!(c.health("").await, Some(200));
            sleep(HEAD_WAIT - Duration::from_secs(1)).await;
        }
    });
}

#[test]
fn all_connections_together_have_a_limit_and_come_back() {
    block(async {
        let s = Service::new();
        let mut held = vec![];
        for n in 0..CONNECTIONS {
            let mut c = s.connect(&format!("198.51.{}.{}:1000", n / 250, n % 250));
            assert_eq!(c.health("").await, Some(200), "{n}");
            held.push(c);
        }
        assert_eq!(s.connect("203.0.113.1:1").health("").await, None);
        held.pop();
        settle().await;
        assert_eq!(s.connect("203.0.113.1:1").health("").await, Some(200));
    });
}

// ------------------------------------------------ Bodies

/// Sends pieces for as long as somebody reads them.
async fn feed(c: &mut Caller, every: Duration, piece: usize, times: usize) {
    for _ in 0..times {
        sleep(every).await;
        if c.0.write_all(&vec![b' '; piece]).await.is_err() { return; }
    }
}

#[test]
fn only_a_stranger_has_an_end_for_the_whole_body() {
    const EVERY: Duration = Duration::from_secs(20);
    let whole = PACE_UNPROVEN.whole.unwrap();
    let times = 2 * (whole.as_secs() / EVERY.as_secs()) as usize;
    block(async {
        let s = Service::new();
        for (proven, extra, status) in [(false, String::new(), 400), (true, s.bearer(), 200)] {
            let mut c = s.connect("198.51.100.1:1000");
            c.begin("PUT", &format!("/v1/doc/stands?scope={proven}"), &extra, times * PACE.least + 2).await;
            let begin = Instant::now();
            feed(&mut c, EVERY, PACE.least, times).await;
            let _ = c.0.write_all(b"{}").await;
            assert_eq!(c.reply().await.unwrap().status, status, "signed in: {proven}");
            assert_eq!(begin.elapsed() > whole + EVERY, proven, "{:?}", begin.elapsed());
        }
    });
}

#[test]
fn a_body_that_stands_still_ends_for_a_signed_in_device_too() {
    block(async {
        let s = Service::new();
        let mut c = s.connect("198.51.100.1:1000");
        c.begin("PUT", "/v1/doc/stands", &s.bearer(), 100).await;
        let begin = Instant::now();
        let r = c.reply().await.unwrap();
        assert_eq!((r.status, begin.elapsed().as_secs()), (400, PACE.window.as_secs()));
        assert!(String::from_utf8(r.body).unwrap().contains("the write ended before the body did"));
    });
}

/// The limit of a path is the one its body is read with, and the refusal says
/// what was too large or broke off.
#[test]
fn each_path_refuses_a_body_with_its_limit_and_its_sentence() {
    const MOST: usize = 4 * SMALL_BODY;
    block(async {
        let s = Service::with(|app| app.max_body_bytes = MOST);
        let open = s.session("198.51.100.2:1").await.envelope();
        s.log.lock().unwrap().clear();
        for (method, path, extra, most, large, broken) in [
            ("POST", "/v1/session", String::new(), SMALL_BODY, "a handshake is not this large", "the handshake broke off mid request"),
            ("POST", "/v2/session", String::new(), SMALL_BODY, "a handshake is not this large", "the handshake broke off mid request"),
            ("POST", "/v1/session", open.clone(), MOST, "a handshake is not this large", "the handshake broke off mid request"),
            ("POST", "/v2/session", open, MOST, "a handshake is not this large", "the handshake broke off mid request"),
            ("POST", "/v1/token", String::new(), SMALL_BODY, "the request is larger than this host takes", "the request ended before it was whole"),
            ("POST", "/v1/password", String::new(), SMALL_BODY, "the request is larger than this host takes", "the request ended before it was whole"),
            ("PUT", "/v1/doc/stands", String::new(), MOST, "the document is larger than this host takes", "the write ended before the body did"),
            ("POST", "/v1/doc/stands", s.bearer(), SMALL_BODY, "the document is larger than this host takes", "the write ended before the body did"),
            ("PUT", "/v1/doc/stands", s.bearer(), MOST, "the document is larger than this host takes", "the write ended before the body did"),
        ] {
            for (length, status, sentence) in [(most + 1, 413, large), (most, 400, broken)] {
                // Announced and never sent: one is refused at once, one is waited for.
                let mut c = s.connect("198.51.100.1:1000");
                c.begin(method, path, &extra, length).await;
                let r = c.reply().await.unwrap();
                let said: Value = serde_json::from_slice(&r.body).unwrap();
                assert_eq!((r.status, said), (status, json!({ "reason": sentence })), "{method} {path} {length}");
                let log = std::mem::take(&mut *s.log.lock().unwrap());
                let line = format!(" access from=198.51.100.1:1000 session=- inner=false method={method} path={path} scope=- status={status} reason={sentence} ms=");
                assert_eq!(log.matches(&line).count(), 1, "{method} {path} {length}: {log}");
            }
        }
    });
}

/// Two pots: what strangers send takes no place from signed-in devices, and what
/// those send takes none from a stranger.
#[test]
fn a_full_pot_of_one_kind_leaves_the_other_kind_its_own() {
    const LARGE: usize = 64 * PIECE;
    for filled_by_strangers in [true, false] {
        block(async {
            let s = Service::new();
            let device = s.session("198.51.100.4:1000").await;
            let (stranger, signed_in) = (("POST", "/v1/session", device.envelope()), ("PUT", "/v1/doc/stands?scope=own", s.bearer()));
            let ((how, path, own), (other_how, other_path, other)) =
                if filled_by_strangers { (stranger, signed_in) } else { (signed_in, stranger) };
            let mut full = s.connect("198.51.100.1:1000");
            full.begin(how, path, &own, POT_BYTES).await;
            full.0.write_all(&vec![b' '; POT_BYTES - PIECE]).await.unwrap();
            settle().await;
            let turned = s.connect("198.51.100.2:1000").ask(how, path, &own, &document(LARGE)).await.unwrap();
            assert_eq!(turned.status, 503, "the pot of its own kind is full");
            assert!(s.log.lock().unwrap().contains(" scope=- status=503 reason=no memory left for this body "));
            assert!(turned.header("retry-after").is_some(), "{}", turned.head);
            let let_in = s.connect("198.51.100.3:1000").ask(other_how, other_path, &other, &document(LARGE)).await.unwrap();
            assert_eq!(let_in.status, if filled_by_strangers { 200 } else { 400 }, "read to its end and judged");
            drop(full);
            settle().await;
            let again = s.connect("198.51.100.2:1000").ask(how, path, &own, &document(LARGE)).await.unwrap();
            assert_ne!(again.status, 503, "the pot is free again");
        });
    }
}

/// A session that is over and a token that opens nothing are refused whatever the
/// body says. So the body is read to its end, or the refusal would not arrive, but
/// it takes nothing out of the pot a fresh session needs for its first document.
#[test]
fn a_body_that_is_refused_anyway_takes_no_memory_from_anybody() {
    block(async {
        let s = Service::new();
        let gone = header("x-maer-session", &"0".repeat(32));
        let unknown = "x".repeat(43);
        let made_up = header("authorization", &format!("Bearer {unknown}")) + &header("x-maer-format", "1");
        for (n, (method, path, extra, status, sentence)) in [
            ("POST", "/v1/session", gone.clone(), 410, "this session has ended"),
            ("POST", "/v2/session", gone, 410, "this session has ended"),
            ("PUT", "/v1/doc/stands?scope=a", made_up, 401, ""),
            ("PUT", "/v1/doc/stands?scope=a", String::new(), 401, ""),
        ].into_iter().enumerate() {
            let mut large = s.connect("198.51.100.1:1000");
            large.begin(method, path, &extra, POT_BYTES).await;
            large.0.write_all(&vec![b' '; POT_BYTES - PIECE]).await.unwrap();
            settle().await;
            let mut fresh = s.session("198.51.100.2:1000").await;
            assert_eq!(fresh.ask("PUT", &format!("/v1/doc/stands?scope=b{n}"), Some(&s.token), &document(64 * PIECE)).await.0, 200, "{method} {path} {extra}");
            large.0.write_all(&vec![b' '; PIECE]).await.unwrap();
            let r = large.reply().await.unwrap();
            assert_eq!(r.status, status, "{method} {path} {extra}");
            assert!(String::from_utf8_lossy(&r.body).contains(sentence), "{}", String::from_utf8_lossy(&r.body));
        }
    });
}

#[test]
fn a_host_that_takes_larger_documents_takes_one_from_either_kind() {
    let size = POT_BYTES + 4 * PIECE;
    block(async {
        let s = Service::with(|app| app.max_body_bytes = POT_BYTES + 8 * PIECE);
        let r = s.connect("198.51.100.1:1000").ask("PUT", "/v1/doc/stands?scope=a", &s.bearer(), &document(size)).await.unwrap();
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        let mut d = s.session("198.51.100.2:1000").await;
        assert_eq!(d.ask("PUT", "/v1/doc/stands?scope=b", Some(&s.token), &document(size)).await.0, 200, "in a fresh session");
    });
}

// ------------------------------------------------ Answers on their way out

const LARGE: usize = 1024 * 1024;

impl Service {
    async fn store(&self, scope: &str, size: usize) {
        let r = self.connect("198.51.100.9:1").ask("PUT", &format!("/v1/doc/stands?scope={scope}"), &self.bearer(), &document(size)).await.unwrap();
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    }
    /// Asks for a document and reads nothing of the answer.
    async fn unread(&self, peer: &str, scope: &str) -> Caller {
        let mut c = self.connect(peer);
        c.begin("GET", &format!("/v1/doc/stands?scope={scope}"), &self.bearer(), 0).await;
        settle().await;
        c
    }
    /// So many unread answers that no large one has room beside them.
    async fn fill_with_unread(&self) -> Vec<Caller> {
        self.store("quarter", POT_BYTES / 4).await;
        let mut held = vec![];
        for _ in 0..3 { held.push(self.unread("198.51.100.8:1", "quarter").await); }
        held
    }
}

/// Read for so many seconds, so much in each.
async fn sip(callers: &mut [Caller], bytes: usize, seconds: u64) {
    for _ in 0..seconds {
        sleep(Duration::from_secs(1)).await;
        if bytes > 0 { for c in callers.iter_mut() { let _ = c.0.read_exact(&mut vec![0; bytes]).await; } }
    }
    settle().await;
}

/// What a second has to bring for the pace to be met exactly.
fn a_second() -> usize { PACE.least / PACE.window.as_secs() as usize }

/// Neither one that reads nothing nor one that reads a tenth less than the pace
/// asks for keeps an answer in the memory of the host.
#[test]
fn an_answer_that_is_not_read_ends_with_its_connection() {
    assert_eq!(PACE.window, WRITE_WAIT);
    for bytes in [0, a_second() * 9 / 10] {
        block(async {
            let s = Service::new();
            s.store("a", LARGE / 2).await;
            let mut silent = vec![];
            for _ in 0..PER_ADDRESS { silent.push(s.unread("198.51.100.1:1000", "a").await); }
            sip(&mut silent, bytes, WRITE_WAIT.as_secs() - 1).await;
            assert_eq!(s.connect("198.51.100.1:1").health("").await, None, "a slow device has its time");
            sleep(Duration::from_secs(2)).await;
            settle().await;
            assert_eq!(s.connect("198.51.100.1:1").health("").await, Some(200), "{bytes} a second, its places are free");
            let log = s.log.lock().unwrap().clone();
            let line = " INFO maer.sync answer given up from=198.51.100.1:1000 reason=it is not read";
            assert_eq!(log.matches(line).count(), PER_ADDRESS, "{log}");
        });
    }
}

/// A slow line is no fault: whoever reads a tenth more than the pace asks for gets
/// all of it, however long that takes.
#[test]
fn a_slow_device_that_reads_steadily_gets_a_large_answer_whole() {
    block(async {
        let s = Service::new();
        s.store("a", LARGE).await;
        let mut c = s.unread("198.51.100.1:1000", "a").await;
        let (begin, mut got) = (Instant::now(), vec![]);
        while !got.ends_with(b"a\"") {
            sleep(Duration::from_secs(1)).await;
            let mut part = vec![0; a_second() * 11 / 10];
            let n = c.0.read(&mut part).await.unwrap();
            assert!(n > 0, "ended after {} bytes", got.len());
            got.extend_from_slice(&part[..n]);
        }
        assert!(begin.elapsed() > PACE.window * 10, "{:?}", begin.elapsed());
        assert!(got.ends_with(&document(LARGE)));
        assert_eq!(c.health("").await, Some(200), "the connection goes on");
    });
}

/// The wait belongs to one answer. A connection that rests between two is not
/// waiting, however slowly each of them was taken.
#[test]
fn a_wait_ends_with_its_answer_and_a_rest_is_none() {
    block(async {
        let s = Service::new();
        let mut c = s.connect_over("198.51.100.1:1000", 64);
        for round in 0..4 {
            c.begin("GET", "/v1/health", "", 0).await;
            sleep(WRITE_WAIT / 3).await;
            assert_eq!(c.reply().await.map(|r| r.status), Some(200), "round {round}");
            sleep(WRITE_WAIT * 2).await;
        }
    });
}

/// Answers nobody reads yet stay together below the pot of the signed-in devices.
/// The next one is told to come back, inside a session too, and the session goes on.
#[test]
fn unread_answers_have_a_limit_together_and_the_next_one_comes_back() {
    block(async {
        let s = Service::new();
        let held = s.fill_with_unread().await;
        for (which, mut way) in Way::both(&s).await {
            let token = format!("Bearer {}", s.token);
            let headers = [("authorization", token.as_str()), ("x-maer-format", "1")];
            let r = way.ask("GET", "/v1/doc/stands?scope=quarter", &headers, b"").await;
            assert_eq!(r.status, 503, "{which}");
            // Not before an unread answer has met its end.
            let after: u64 = r.header("retry-after").unwrap_or_else(|| panic!("{which}: {}", r.head)).parse().unwrap();
            assert!((WRITE_WAIT.as_secs()..2 * WRITE_WAIT.as_secs()).contains(&after), "{which}: {after}");
            assert_eq!(way.ask("GET", "/v1/doc/claim?scope=none", &headers, b"").await.status, 404, "{which}: a small one goes out");
        }
        let mut d = s.session("198.51.100.1:2000").await;
        assert_eq!(d.ask("GET", "/v1/doc/stands?scope=quarter", Some(&s.token), b"").await.0, 503);
        drop(held);
        settle().await;
        let (status, said) = d.ask("GET", "/v1/doc/stands?scope=quarter", Some(&s.token), b"").await;
        assert_eq!((status, said.as_str().map(str::len)), (200, Some(POT_BYTES / 4 - 2)), "whole, in the same session");
    });
}

/// Eight devices turned away together do not come back together.
#[test]
fn devices_turned_away_together_come_back_apart() {
    block(async {
        let s = Service::new();
        let _held = s.fill_with_unread().await;
        let mut times = std::collections::BTreeSet::new();
        for n in 0..8 {
            let r = s.connect(&format!("198.51.100.{n}:1")).ask("GET", "/v1/doc/stands?scope=quarter", &s.bearer(), b"").await.unwrap();
            assert_eq!(r.status, 503);
            times.insert(r.header("retry-after").unwrap());
        }
        assert_eq!(times.len(), 8, "{times:?}");
    });
}

/// One slow device with a huge document leaves the others their room, to read and
/// to write, and gives its own back while it reads.
#[test]
fn a_huge_answer_leaves_room_for_the_others_and_gives_its_own_back_bit_by_bit() {
    const USUAL: usize = POT_BYTES / 16;
    block(async {
        let s = Service::new();
        s.store("huge", POT_BYTES - PIECE).await;
        s.store("half", POT_BYTES / 2).await;
        s.store("usual", USUAL).await;
        let mut slow = [s.unread("198.51.100.8:1", "huge").await];
        let mut d = s.session("198.51.100.1:1").await;
        assert_eq!(d.ask("GET", "/v1/doc/stands?scope=usual", Some(&s.token), b"").await.0, 200, "a read");
        assert_eq!(d.ask("PUT", "/v1/doc/stands?scope=other", Some(&s.token), &document(USUAL)).await.0, 200, "a write");
        // Others that do not read either: a write still has its room.
        let mut more = vec![];
        for _ in 0..16 { more.push(s.unread("198.51.100.7:1", "usual").await); }
        assert_eq!(d.ask("PUT", "/v1/doc/stands?scope=beside", Some(&s.token), &document(USUAL)).await.0, 200, "a write beside many");
        drop(more);
        settle().await;
        assert_eq!(d.ask("GET", "/v1/doc/stands?scope=half", Some(&s.token), b"").await.0, 503, "no room for another huge one");
        slow[0].0.read_exact(&mut vec![0; POT_BYTES * 7 / 8]).await.unwrap();
        settle().await;
        assert_eq!(d.ask("GET", "/v1/doc/stands?scope=half", Some(&s.token), b"").await.0, 200, "what is read is free");
    });
}

/// A device that leaves in the middle of an answer gives its room back at once.
#[test]
fn an_answer_whose_reader_leaves_is_given_up_at_once() {
    block(async {
        let s = Service::new();
        let mut held = s.fill_with_unread().await;
        let begin = Instant::now();
        held[0].0.read_exact(&mut vec![0; LARGE]).await.unwrap();
        let mut c = s.connect("198.51.100.1:1");
        assert_eq!(c.ask("GET", "/v1/doc/stands?scope=quarter", &s.bearer(), b"").await.unwrap().status, 503);
        held.remove(0);
        settle().await;
        assert_eq!(c.ask("GET", "/v1/doc/stands?scope=quarter", &s.bearer(), b"").await.unwrap().status, 200);
        assert_eq!(begin.elapsed(), Duration::ZERO);
    });
}

/// A household after a restart: eight devices open a session at once and fetch all
/// there is, twenty documents of four megabytes together. Nobody is turned away.
#[test]
fn eight_devices_that_fetch_everything_at_once_are_all_served() {
    const EACH: usize = 4 * 1024 * 1024 / 20;
    block(async {
        let s = Service::new();
        for n in 0..20 { s.store(&format!("d{n}"), EACH).await; }
        let mut devices = vec![];
        for n in 0..8 { devices.push(s.session(&format!("198.51.100.{n}:1")).await); }
        for n in 0..20 {
            for d in &mut devices {
                let sealed = d.seal("GET", &format!("/v1/doc/stands?scope=d{n}"), Some(&s.token), b"");
                let envelope = d.envelope();
                d.wire.begin("POST", "/v1/session", &envelope, sealed.len()).await;
                d.wire.0.write_all(&sealed).await.unwrap();
            }
            settle().await;
            for d in &mut devices {
                let r = d.wire.reply().await.unwrap();
                assert_eq!(d.open(&r).0, 200, "document {n}");
            }
        }
    });
}

/// What is small gets through a host whose memory for answers is taken.
#[test]
fn unread_answers_hold_up_nothing_that_is_small() {
    block(async {
        let s = Service::new();
        let _held = s.fill_with_unread().await;
        let mut d = s.session("198.51.100.1:1000").await;
        let secret = json!({ "owner": "anna", "secret": SECRET, "device": "new" }).to_string();
        assert_eq!(d.ask("POST", "/v1/token", None, secret.as_bytes()).await.0, 200, "a sign-in");
        assert_eq!(d.ask("PUT", "/v1/doc/stands?scope=small", Some(&s.token), b"{}").await.0, 200, "a write");
        assert_eq!(d.ask("GET", "/v1/doc/stands?scope=small", Some(&s.token), b"").await, (200, json!({})), "a read");
    });
}

/// The largest document the host takes goes out again, though the envelope makes
/// its answer larger than the pot.
#[test]
fn the_largest_document_goes_out_again() {
    block(async {
        let s = Service::new();
        s.store("a", POT_BYTES).await;
        for (which, mut way) in Way::both(&s).await {
            let token = format!("Bearer {}", s.token);
            let r = way.ask("GET", "/v1/doc/stands?scope=a", &[("authorization", &token), ("x-maer-format", "1")], b"").await;
            assert_eq!((r.status, r.body.len()), (200, POT_BYTES), "{which}");
        }
    });
}

// ------------------------------------------------ Derivations

#[test]
fn a_sign_in_waits_for_its_turn_and_holds_up_nobody_else() {
    block(async {
        let s = Service::new();
        assert_eq!(s.wire.derivations.available_permits(), DERIVATIONS);
        let turns = s.wire.derivations.acquire_many(DERIVATIONS as u32).await.unwrap();
        let mut d = s.session("198.51.100.1:1000").await;
        let sealed = d.seal("POST", "/v1/token", None, sign_in("anna", SECRET).to_string().as_bytes());
        d.wire.begin("POST", "/v1/session", &d.envelope(), sealed.len()).await;
        d.wire.0.write_all(&sealed).await.unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(600), d.wire.reply()).await.is_err(), "no turn is free");
        assert_eq!(s.connect("198.51.100.1:1001").health("").await, Some(200));
        drop(turns);
        let r = d.wire.reply().await.unwrap();
        assert_eq!(d.open(&r).0, 200);
        assert_eq!(s.wire.derivations.available_permits(), DERIVATIONS, "the turn is given back");
    });
}

/// A sign-in that breaks off inside the service is a 500 like every other one: the
/// contract gives it no body, and nothing is said about the token or the data.
#[test]
fn a_sign_in_that_breaks_off_inside_is_a_500_without_a_body() {
    block(async {
        let s = Service::with_log(|_| {}, |line| assert!(!line.contains(" sign-in from="), "the log is full"));
        let mut d = s.session("198.51.100.1:1000").await;
        let secret = json!({ "owner": "anna", "secret": SECRET, "device": "new" }).to_string();
        let sealed = d.seal("POST", "/v1/token", None, secret.as_bytes());
        let r = d.wire.ask("POST", "/v1/session", &d.envelope(), &sealed).await.unwrap();
        assert_eq!((r.status, r.header("content-length").as_deref()), (500, Some("0")), "{}", String::from_utf8_lossy(&r.body));
    });
}

/// The same sign-in leaves a line with where it came from, and nothing of the
/// account or its secret.
#[test]
fn a_sign_in_that_breaks_off_inside_leaves_a_line() {
    block(async {
        let s = Service::with_log(|_| {}, |line| assert!(!line.contains(" sign-in from="), "the log is full"));
        let mut d = s.session("198.51.100.1:1000").await;
        let sealed = d.seal("POST", "/v1/token", None, sign_in("anna", SECRET).to_string().as_bytes());
        let r = d.wire.ask("POST", "/v1/session", &d.envelope(), &sealed).await.unwrap();
        assert_eq!(r.status, 500);
        let log = s.log.lock().unwrap().clone();
        let said: Vec<&str> = log.lines().filter(|l| l.contains("did not come to an end")).collect();
        assert_eq!(said.len(), 1, "{log}");
        assert!(said[0].ends_with(" WARNING maer.sync a sign-in did not come to an end from=198.51.100.1:1000"), "{}", said[0]);
        assert!(!log.contains(SECRET) && !said[0].contains("anna"), "{log}");
    });
}

/// How many are derived at once, counted and not timed. All derivations go to
/// one thread, which is held, so what the service hands over stands in a line
/// there; behind it stands the question how many the thread has made. When the
/// thread goes on, whatever came in later stands behind the question.
#[test]
fn never_more_derive_at_once_than_there_are_turns() {
    const SIGN_INS: usize = 3 * DERIVATIONS;
    block_with(1, async {
        let s = Service::new();
        let before = tokio::task::spawn_blocking(derivations).await.unwrap();
        let (go_on, held) = std::sync::mpsc::channel::<()>();
        let holding = tokio::task::spawn_blocking(move || held.recv());
        let mut devices = vec![];
        for n in 0..SIGN_INS {
            let mut d = s.session(&format!("198.51.100.{n}:1000")).await;
            let sealed = d.seal("POST", "/v1/token", None, sign_in("anna", SECRET).to_string().as_bytes());
            let way = if n % 2 == 0 { "/v1/session" } else { "/v2/session" };
            d.wire.begin("POST", way, &d.envelope(), sealed.len()).await;
            d.wire.0.write_all(&sealed).await.unwrap();
            devices.push(d);
        }
        settle().await;
        let at_once = tokio::task::spawn_blocking(derivations);
        go_on.send(()).unwrap();
        holding.await.unwrap().unwrap();
        assert_eq!(at_once.await.unwrap() - before, DERIVATIONS as u64);
        for mut d in devices {
            let r = d.wire.reply().await.unwrap();
            assert_eq!(d.open(&r).0, 200, "the others have their turn after them");
        }
        assert_eq!(tokio::task::spawn_blocking(derivations).await.unwrap() - before, SIGN_INS as u64);
    });
}

/// The attempt was under way, so it comes to its end and counts, whoever has
/// left in the meantime.
#[test]
fn a_sign_in_whose_caller_left_comes_to_its_end() {
    block(async {
        let s = Service::new();
        let turns = s.wire.derivations.acquire_many(DERIVATIONS as u32).await.unwrap();
        let mut d = s.session("198.51.100.1:1000").await;
        let sealed = d.seal("POST", "/v1/token", None, sign_in("anna", "wrong").to_string().as_bytes());
        d.wire.begin("POST", "/v1/session", &d.envelope(), sealed.len()).await;
        d.wire.0.write_all(&sealed).await.unwrap();
        settle().await;
        drop(d);
        settle().await;
        drop(turns);
        settle().await;
        let _again = s.wire.derivations.acquire_many(DERIVATIONS as u32).await.unwrap();
        settle().await;
        let log = s.log.lock().unwrap().clone();
        assert!(log.contains("sign-in refused from=198.51.100.1:1000 owner=anna"), "{log}");
    });
}

#[test]
fn the_first_unknown_name_costs_what_every_other_one_costs() {
    block(async {
        // Opened anew, as the program does: nothing was derived for it yet.
        let s = Service::with(|app| {
            let path = app.store.db.path().unwrap().to_string();
            app.store = maer_sync::store::Store::open(&path, maer_sync::store::DEFAULT_KEEP, None).unwrap();
        });
        let mut d = s.session("198.51.100.1:1000").await;
        // The derivation of a sign-in runs on a thread of its own. One made while
        // the service is held would run on this one.
        let before = derivations();
        assert_eq!(d.ask("POST", "/v1/token", None, sign_in("nobody", "x").to_string().as_bytes()).await.0, 401);
        assert_eq!(derivations(), before);
    });
}

// ------------------------------------------------ The log

#[test]
fn a_line_names_the_caller_of_the_connection_and_how_long_it_took() {
    block(async {
        let s = Service::new();
        s.session("198.51.100.1:1000").await.ask("GET", "/v1/doc/stands?scope=g1", Some(&s.token), b"").await;
        let log = s.log.lock().unwrap().clone();
        let line = log.lines().find(|l| l.contains(" path=/v1/doc/stands ")).unwrap_or_else(|| panic!("{log}"));
        assert!(line.contains(" INFO maer.sync access from=198.51.100.1:1000 session="), "{line}");
        assert!(line.contains(" inner=true method=GET path=/v1/doc/stands scope=g1 status=404 reason=no such document ms="), "{line}");
    });
}
