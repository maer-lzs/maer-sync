// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The binary with real connections, and a device that speaks with it.
#![allow(dead_code)]

use maer_sync::frames::{pack, unpack};
use maer_sync::handshake::{CipherState, HandshakeState};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocket};

pub const SECRET: &str = "a long enough secret";
/// The end of waiting for something that has to happen. Nothing is measured by
/// it: a witness goes on as soon as the thing is there, and one that waits this
/// long is red. So it is far longer than a busy host takes.
pub const PATIENCE: Duration = Duration::from_secs(120);

pub struct Running {
    pub child: Child,
    pub at: SocketAddr,
    pub dir: std::path::PathBuf,
    pub said: Arc<Mutex<String>>,
    /// What it writes to the other stream, where the lines of the start go.
    pub at_start: Arc<Mutex<String>>,
    readers: Vec<std::thread::JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let ended = self.child.try_wait();
        let _ = self.child.kill();
        let _ = self.child.wait();
        // A red witness says what the service said to its end, and whether it
        // still ran.
        if std::thread::panicking() {
            for r in self.readers.drain(..) { let _ = r.join(); }
            let of = |s: &Arc<Mutex<String>>| s.lock().map(|s| s.clone()).unwrap_or_default();
            eprintln!("the service, ended {ended:?}:\n{}{}", of(&self.at_start), of(&self.said));
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn start(host: &str, trusted: &str) -> Running { start_with(host, trusted, &[], None) }

/// The service with settings of its own, and with at most `files` open files.
pub fn start_with(host: &str, trusted: &str, settings: &[(&str, &str)], files: Option<u32>) -> Running {
    start_after(host, trusted, settings, files, |_| {})
}

/// The same, with a step at the store before the service opens it.
pub fn start_after(host: &str, trusted: &str, settings: &[(&str, &str)], files: Option<u32>,
                   prepare: impl FnOnce(&mut maer_sync::store::Store)) -> Running
{
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("under-load-wire-{}-{}", std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // The service takes a free port itself: one that was looked for before
    // could be gone by now.
    let bind = std::net::SocketAddr::new(host.parse().unwrap(), 0).to_string();
    let command = |word: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_maer-sync"));
        c.arg(word).env("MAER_SYNC_DB", dir.join("s.sqlite")).env("MAER_SYNC_BIND", &bind)
            .env("MAER_SYNC_TRUSTED_PROXIES", trusted);
        c
    };
    for owner in ["anna", "bodo"] {
        let mut account = command("account").arg(owner).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        account.stdin.take().unwrap().write_all(format!("{SECRET}\n").as_bytes()).unwrap();
        assert!(account.wait().unwrap().success());
    }
    // With a key of its own, as every start but the very first finds it.
    assert!(command("key").arg("--new").stdout(Stdio::null()).status().unwrap().success());
    prepare(&mut maer_sync::store::Store::open(dir.join("s.sqlite").to_str().unwrap(), 10, None).unwrap());
    let mut serve = command("serve");
    if let Some(n) = files {
        let bare = serve;
        serve = Command::new("sh");
        serve.arg("-c").arg(format!("ulimit -n {n}; exec \"$0\" serve")).arg(bare.get_program());
        for (k, v) in bare.get_envs() { serve.env(k, v.unwrap()); }
    }
    let mut child = serve.envs(settings.iter().copied()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut first = BufReader::new(child.stderr.take().unwrap());
    let at_start = Arc::new(Mutex::new(String::new()));
    let mut line = String::new();
    while !line.starts_with("serving on") {
        line.clear();
        assert!(first.read_line(&mut line).unwrap() > 0, "the service did not come up");
        at_start.lock().unwrap().push_str(&line);
    }
    let at = line.trim().rsplit_once(' ').unwrap().1.parse().expect(&line);
    let into = Arc::clone(&at_start);
    let start = std::thread::spawn(move || for l in first.lines().map_while(Result::ok) {
        let mut s = into.lock().unwrap();
        s.push_str(&l);
        s.push('\n');
    });
    let said = Arc::new(Mutex::new(String::new()));
    let (out, into) = (child.stdout.take().unwrap(), Arc::clone(&said));
    let log = std::thread::spawn(move || for l in BufReader::new(out).lines().map_while(Result::ok) {
        let mut s = into.lock().unwrap();
        s.push_str(&l);
        s.push('\n');
    });
    Running { child, at, dir, said, at_start, readers: vec![start, log] }
}

pub fn connect(at: SocketAddr) -> TcpStream {
    let s = TcpStream::connect(at).unwrap();
    s.set_read_timeout(Some(PATIENCE)).unwrap();
    s
}

pub struct Reply { pub status: u16, pub headers: String, pub body: Vec<u8> }

/// One answer, or nothing when the connection ends without one.
pub fn reply(s: &mut TcpStream) -> Option<Reply> {
    let mut all = Vec::new();
    let mut piece = [0u8; 65536];
    loop {
        if let Some(end) = all.windows(4).position(|w| w == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&all[..end]).to_lowercase();
            let length: usize = headers.lines().find_map(|l| l.strip_prefix("content-length: "))
                .and_then(|n| n.trim().parse().ok()).unwrap_or(0);
            if all.len() >= end + 4 + length {
                return Some(Reply { status: headers[9..12].parse().ok()?, body: all[end + 4..end + 4 + length].to_vec(), headers });
            }
        }
        match s.read(&mut piece) {
            Ok(0) => return None,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
                panic!("neither an answer nor an end of the connection"),
            // A reading the host interrupted is no end; it is asked again.
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => { eprintln!("the connection broke: {e}"); return None; }
            Ok(n) => all.extend_from_slice(&piece[..n]),
        }
    }
}

pub fn head(method: &str, path: &str, length: usize, extra: &str) -> String {
    format!("{method} {path} HTTP/1.1\r\nhost: x\r\ncontent-length: {length}\r\n{extra}\r\n")
}

pub fn ask(s: &mut TcpStream, method: &str, path: &str, extra: &str, body: &[u8]) -> Option<Reply> {
    s.write_all(head(method, path, body.len(), extra).as_bytes()).ok()?;
    s.write_all(body).ok()?;
    reply(s)
}

pub struct Device { pub wire: TcpStream, pub name: String, pub send: CipherState, pub receive: CipherState, pub extra: String }

impl Running {
    /// Ends the service and gives all it has written, the start first. Only
    /// then can be told what it did not say.
    pub fn all_said(&mut self) -> String {
        let _ = self.child.kill();
        let _ = self.child.wait();
        for r in self.readers.drain(..) { r.join().unwrap(); }
        format!("{}{}", self.at_start.lock().unwrap(), self.said.lock().unwrap())
    }
    /// Waits until a line of the log holds this, and gives the whole log.
    pub fn until_said(&self, what: &str) -> String {
        let end = Instant::now() + PATIENCE;
        loop {
            let said = self.said.lock().unwrap().clone();
            if said.contains(what) { return said; }
            assert!(Instant::now() < end, "{what:?} was never said:\n{said}");
            std::thread::yield_now();
        }
    }
    pub fn token(&self, owner: &str) -> String {
        let (status, said) = Device::new(self.at).sign_in(owner);
        assert_eq!(status, 200, "{said}");
        said["token"].as_str().unwrap().to_string()
    }
}

/// The upgrade to the changes socket. The answer is given back as it came.
pub fn upgrade(s: &mut TcpStream, extra: &str) -> Reply {
    ask(s, "GET", "/v1/changes", &format!("upgrade: websocket\r\nconnection: Upgrade\r\n\
sec-websocket-version: 13\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n{extra}"), b"").expect("an answer")
}

pub type Socket = WebSocket<Whole>;

/// A connection whose reading goes on when the host interrupts it.
pub struct Whole(pub TcpStream);

impl Read for Whole {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        loop {
            match self.0.read(into) {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                done => return done,
            }
        }
    }
}

impl Write for Whole {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> { self.0.write(bytes) }
    fn flush(&mut self) -> std::io::Result<()> { self.0.flush() }
}

/// A listener in the clear.
pub fn listen(mut s: TcpStream, token: &str) -> Socket {
    assert_eq!(upgrade(&mut s, &bearer(token)).status, 101);
    WebSocket::from_raw_socket(Whole(s), Role::Client, None)
}

pub fn header(name: &str, value: &str) -> String { format!("{name}: {value}\r\n") }

/// What a signed-in device sends along in the clear.
pub fn bearer(token: &str) -> String {
    header("authorization", &format!("Bearer {token}")) + &header("x-maer-format", "1")
}

pub fn put(s: &mut TcpStream, token: &str, scope: &str, etag: Option<&str>) -> String {
    let mut extra = bearer(token);
    if let Some(e) = etag { extra.push_str(&format!("if-match: {e}\r\n")); }
    let a = ask(s, "PUT", &format!("/v1/doc/stands?scope={scope}"), &extra, b"{\"a\": 1}").expect("an answer");
    assert_eq!(a.status, 200, "{}", String::from_utf8_lossy(&a.body));
    serde_json::from_slice::<Value>(&a.body).unwrap()["version"].as_str().unwrap().to_string()
}

/// Until a listener is on the list. Its owner writes under `scope` until the
/// listener hears of it, and it hears all of that to the end: the next thing it
/// hears is new. Whatever it hears before has to be of this scope.
pub fn on_the_list(writer: &mut TcpStream, token: &str, scope: &str, mut hear: impl FnMut() -> String) {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct Stops<'a>(&'a AtomicBool);
    impl Drop for Stops<'_> { fn drop(&mut self) { self.0.store(true, Ordering::SeqCst); } }
    let stop = AtomicBool::new(false);
    std::thread::scope(|t| {
        let stops = Stops(&stop);
        let writes = t.spawn(|| {
            for n in 0u32.. {
                put(writer, token, &format!("{scope}{n}"), None);
                if stop.load(Ordering::SeqCst) { return n; }
            }
            unreachable!()
        });
        let mut heard = hear();
        drop(stops);
        let last = format!("\"scope\":\"{scope}{}\"", writes.join().unwrap());
        loop {
            assert!(heard.contains(&format!("\"scope\":\"{scope}")), "not of {scope}: {heard}");
            if heard.contains(&last) { return; }
            heard = hear();
        }
    });
}

impl Device {
    pub fn new(at: SocketAddr) -> Self { Self::over(connect(at)) }
    pub fn over(mut wire: TcpStream) -> Self {
        let said: Value = serde_json::from_slice(&ask(&mut wire, "GET", "/v2/key", "", b"").unwrap().body).unwrap();
        let mut key = [0u8; 32];
        key.copy_from_slice(&maer_sync::wege::base64_lesen(said["key"].as_str().unwrap()).unwrap());
        let mut state = HandshakeState::new(true, b"", None, Some(key), None).unwrap();
        let first = state.write_message(b"").unwrap();
        let answer = ask(&mut wire, "POST", "/v1/session", "", &first).unwrap();
        assert_eq!(answer.status, 200);
        let name = answer.headers.lines().find_map(|l| l.strip_prefix("x-maer-session: ")).unwrap().to_string();
        state.read_message(&answer.body).unwrap();
        let (send, receive) = state.split();
        Device { wire, name, send, receive, extra: String::new() }
    }
    pub fn ask(&mut self, method: &str, target: &str, token: Option<&str>, body: &[u8]) -> (u16, Value) {
        let mut headers = json!({ "x-maer-format": "1" });
        if let Some(t) = token { headers["authorization"] = json!(format!("Bearer {t}")); }
        let frame = pack(&json!({ "method": method, "target": target, "headers": headers }), body).unwrap();
        let sealed = self.send.encrypt_with_ad(b"", &frame).unwrap();
        let answer = ask(&mut self.wire, "POST", "/v1/session", &format!("x-maer-session: {}\r\n{}", self.name, self.extra), &sealed).unwrap();
        assert_eq!(answer.status, 200, "{}", String::from_utf8_lossy(&answer.body));
        let (head, body) = unpack(&self.receive.decrypt_with_ad(b"", &answer.body).unwrap()).unwrap();
        (head["status"].as_u64().unwrap() as u16, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }
    pub fn sign_in(&mut self, owner: &str) -> (u16, Value) {
        self.ask("POST", "/v1/token", None, json!({ "owner": owner, "secret": SECRET }).to_string().as_bytes())
    }
}
