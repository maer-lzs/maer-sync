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
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocket};

pub const SECRET: &str = "a long enough secret";
/// The end of waiting for something that has to happen; on a busy host it
/// takes longer, and a witness that waits for it ends as soon as it is there.
pub const PATIENCE: Duration = Duration::from_secs(30);

pub struct Running {
    pub child: Child,
    pub at: SocketAddr,
    pub dir: std::path::PathBuf,
    pub said: Arc<Mutex<String>>,
    /// What it writes to the other stream, where the lines of the start go.
    pub at_start: Arc<Mutex<String>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn start(host: &str, trusted: &str) -> Running { start_with(host, trusted, &[], None) }

/// The service with settings of its own, and with at most `files` open files.
pub fn start_with(host: &str, trusted: &str, settings: &[(&str, &str)], files: Option<u32>) -> Running {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("under-load-wire-{}-{}", std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let at = TcpListener::bind((host, 0)).unwrap().local_addr().unwrap();
    let command = |word: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_maer-sync"));
        c.arg(word).env("MAER_SYNC_DB", dir.join("s.sqlite")).env("MAER_SYNC_BIND", at.to_string())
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
    let into = Arc::clone(&at_start);
    std::thread::spawn(move || for l in first.lines().map_while(Result::ok) {
        let mut s = into.lock().unwrap();
        s.push_str(&l);
        s.push('\n');
    });
    let said = Arc::new(Mutex::new(String::new()));
    let (out, into) = (child.stdout.take().unwrap(), Arc::clone(&said));
    std::thread::spawn(move || for l in BufReader::new(out).lines().map_while(Result::ok) {
        let mut s = into.lock().unwrap();
        s.push_str(&l);
        s.push('\n');
    });
    Running { child, at, dir, said, at_start }
}

pub fn connect(at: SocketAddr) -> TcpStream {
    let s = TcpStream::connect(at).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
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
            Ok(0) | Err(_) => return None,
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

pub struct Device { pub wire: TcpStream, pub name: String, pub send: CipherState, pub receive: CipherState }

impl Running {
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

pub type Socket = WebSocket<TcpStream>;

/// A listener in the clear.
pub fn listen(mut s: TcpStream, token: &str) -> Socket {
    assert_eq!(upgrade(&mut s, &bearer(token)).status, 101);
    WebSocket::from_raw_socket(s, Role::Client, None)
}

pub fn header(name: &str, value: &str) -> String { format!("{name}: {value}\r\n") }

/// What a signed-in device sends along in the clear.
pub fn bearer(token: &str) -> String {
    header("authorization", &format!("Bearer {token}")) + &header("x-maer-format", "1")
}

impl Device {
    pub fn new(at: SocketAddr) -> Self {
        let mut wire = connect(at);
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
        Device { wire, name, send, receive }
    }
    pub fn ask(&mut self, method: &str, target: &str, token: Option<&str>, body: &[u8]) -> (u16, Value) {
        let mut headers = json!({ "x-maer-format": "1" });
        if let Some(t) = token { headers["authorization"] = json!(format!("Bearer {t}")); }
        let frame = pack(&json!({ "method": method, "target": target, "headers": headers }), body).unwrap();
        let sealed = self.send.encrypt_with_ad(b"", &frame).unwrap();
        let answer = ask(&mut self.wire, "POST", "/v1/session", &format!("x-maer-session: {}\r\n", self.name), &sealed).unwrap();
        assert_eq!(answer.status, 200, "{}", String::from_utf8_lossy(&answer.body));
        let (head, body) = unpack(&self.receive.decrypt_with_ad(b"", &answer.body).unwrap()).unwrap();
        (head["status"].as_u64().unwrap() as u16, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }
    pub fn sign_in(&mut self, owner: &str) -> (u16, Value) {
        self.ask("POST", "/v1/token", None, json!({ "owner": owner, "secret": SECRET }).to_string().as_bytes())
    }
}
