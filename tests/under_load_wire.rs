// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The limits at the wire: the binary, real connections, and a device that
//! speaks inside a session.

use maer_sync::frames::{pack, unpack};
use maer_sync::handshake::{CipherState, HandshakeState};
use maer_sync::load::{DERIVATIONS, DERIVATION_BYTES, PER_ADDRESS, POT_BYTES, SMALL_BODY};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SECRET: &str = "a long enough secret";
/// The end of waiting for something that has to happen; on a busy host it
/// takes longer, and a witness that waits for it ends as soon as it is there.
const PATIENCE: Duration = Duration::from_secs(30);

struct Running {
    child: Child,
    at: SocketAddr,
    dir: std::path::PathBuf,
    said: Arc<Mutex<String>>,
    /// What it writes to the other stream, where the lines of the start go.
    at_start: Arc<Mutex<String>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn start(host: &str, trusted: &str) -> Running {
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
    let mut account = command("account").arg("anna").stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    account.stdin.take().unwrap().write_all(format!("{SECRET}\n").as_bytes()).unwrap();
    assert!(account.wait().unwrap().success());
    // With a key of its own, as every start but the very first finds it.
    assert!(command("key").arg("--new").stdout(Stdio::null()).status().unwrap().success());
    let mut child = command("serve").stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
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

fn connect(at: SocketAddr) -> TcpStream {
    let s = TcpStream::connect(at).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    s
}

struct Reply { status: u16, headers: String, body: Vec<u8> }

/// One answer, or nothing when the connection ends without one.
fn reply(s: &mut TcpStream) -> Option<Reply> {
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

fn head(method: &str, path: &str, length: usize, extra: &str) -> String {
    format!("{method} {path} HTTP/1.1\r\nhost: x\r\ncontent-length: {length}\r\n{extra}\r\n")
}

fn ask(s: &mut TcpStream, method: &str, path: &str, extra: &str, body: &[u8]) -> Option<Reply> {
    s.write_all(head(method, path, body.len(), extra).as_bytes()).ok()?;
    s.write_all(body).ok()?;
    reply(s)
}

struct Device { wire: TcpStream, name: String, send: CipherState, receive: CipherState }

impl Device {
    fn new(at: SocketAddr) -> Self {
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
    fn ask(&mut self, method: &str, target: &str, token: Option<&str>, body: &[u8]) -> (u16, Value) {
        let mut headers = json!({ "x-maer-format": "1" });
        if let Some(t) = token { headers["authorization"] = json!(format!("Bearer {t}")); }
        let frame = pack(&json!({ "method": method, "target": target, "headers": headers }), body).unwrap();
        let sealed = self.send.encrypt_with_ad(b"", &frame).unwrap();
        let answer = ask(&mut self.wire, "POST", "/v1/session", &format!("x-maer-session: {}\r\n", self.name), &sealed).unwrap();
        assert_eq!(answer.status, 200, "{}", String::from_utf8_lossy(&answer.body));
        let (head, body) = unpack(&self.receive.decrypt_with_ad(b"", &answer.body).unwrap()).unwrap();
        (head["status"].as_u64().unwrap() as u16, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }
    fn sign_in(&mut self, owner: &str) -> (u16, Value) {
        self.ask("POST", "/v1/token", None, json!({ "owner": owner, "secret": SECRET }).to_string().as_bytes())
    }
}

#[test]
fn twelve_sign_ins_at_once_each_get_their_own_answer() {
    let r = start("127.0.0.1", "127.0.0.1");
    let at = r.at;
    let all: Vec<_> = (0..12).map(|n| std::thread::spawn(move || {
        let mut d = Device::new(at);
        // More than ten of one account at once would be held back for a moment.
        if n % 2 == 0 { (200, d.sign_in("anna").0) } else { (401, d.sign_in(&format!("nobody{n}")).0) }
    })).collect();
    for t in all {
        let (expected, got) = t.join().unwrap();
        assert_eq!(got, expected);
    }
}

#[test]
fn a_fresh_session_still_begins_with_a_large_document() {
    let r = start("127.0.0.1", "127.0.0.1");
    let (status, said) = Device::new(r.at).sign_in("anna");
    assert_eq!(status, 200, "{said}");
    let token = said["token"].as_str().unwrap().to_string();
    let body = format!("{{\"a\": \"{}\"}}", "x".repeat(20 * 1024 * 1024));
    let (status, said) = Device::new(r.at).ask("PUT", "/v1/doc/stands?scope=g1", Some(&token), body.as_bytes());
    assert_eq!(status, 200, "{said}");
}

impl Device {
    /// Send a sealed write except for its last bytes, and give those back.
    fn begin_write(&mut self, scope: &str, token: &str, body: &[u8]) -> Vec<u8> {
        let frame = pack(&json!({ "method": "PUT", "target": format!("/v1/doc/stands?scope={scope}"),
            "headers": { "x-maer-format": "1", "authorization": format!("Bearer {token}") } }), body).unwrap();
        let sealed = self.send.encrypt_with_ad(b"", &frame).unwrap();
        self.wire.write_all(head("POST", "/v1/session", sealed.len(),
                                 &format!("x-maer-session: {}\r\n", self.name)).as_bytes()).unwrap();
        let cut = sealed.len() - 10;
        self.wire.write_all(&sealed[..cut]).unwrap();
        sealed[cut..].to_vec()
    }
}

/// A line of `/proc/<pid>/status` in bytes.
fn memory(r: &Running, line: &str) -> usize {
    let s = std::fs::read_to_string(format!("/proc/{}/status", r.child.id())).unwrap();
    let kib: usize = s.lines().find_map(|l| l.strip_prefix(line)).unwrap()
        .trim().trim_end_matches(" kB").parse().unwrap();
    kib * 1024
}

#[test]
fn the_fullest_host_stays_below_the_limit_of_its_container() {
    let limit: usize = std::fs::read_to_string("compose.yaml").unwrap().lines()
        .find_map(|l| l.trim().strip_prefix("mem_limit: ")).expect("the first service has a limit")
        .strip_suffix('m').expect("in megabytes").parse::<usize>().unwrap() * 1024 * 1024;
    let r = start("127.0.0.1", "127.0.0.1");
    let token = Device::new(r.at).sign_in("anna").1["token"].as_str().unwrap().to_string();
    let body = format!("{{\"a\": \"{}\"}}", "x".repeat(POT_BYTES - 1024 * 1024));

    // One body in each pot, both all but there.
    let mut signed_in = Device::new(r.at);
    signed_in.ask("GET", "/v1/doc/claim", Some(&token), b"");
    let mut writes: Vec<(Device, Vec<u8>)> = [(signed_in, "g1"), (Device::new(r.at), "g2")].into_iter()
        .map(|(mut d, scope)| { let rest = d.begin_write(scope, &token, body.as_bytes()); (d, rest) }).collect();
    let end = Instant::now() + Duration::from_secs(20);
    while memory(&r, "VmRSS:") < 2 * (POT_BYTES - 1024 * 1024) {
        assert!(Instant::now() < end, "the bodies did not arrive");
        std::thread::yield_now();
    }
    for (d, rest) in &mut writes { d.wire.write_all(rest).unwrap(); }
    for (d, _) in &mut writes {
        assert_eq!(reply(&mut d.wire).expect("an answer").status, 200);
    }
    // The derivations are added in full: whether they met the peak is chance.
    let peak = memory(&r, "VmHWM:") + DERIVATIONS * DERIVATION_BYTES;
    assert!(peak < limit, "peak {} MiB, limit {} MiB", peak >> 20, limit >> 20);
    assert!(peak > 3 * POT_BYTES, "peak {} MiB: the bodies were not there at once", peak >> 20);
    eprintln!("peak with derivations: {} MiB of {} MiB", peak >> 20, limit >> 20);
}

#[test]
fn a_large_handshake_is_refused_before_it_is_sent() {
    let r = start("127.0.0.1", "127.0.0.1");
    let mut s = connect(r.at);
    s.write_all(head("POST", "/v1/session", SMALL_BODY + 1, "").as_bytes()).unwrap();
    assert_eq!(reply(&mut s).expect("an answer without a body").status, 413);
}

#[test]
fn connections_of_one_address_have_a_limit_and_come_back() {
    let r = start("127.0.0.1", "203.0.113.1");
    let open = |at| { let mut s = connect(at); ask(&mut s, "GET", "/v1/health", "", b"").map(|a| (s, a.status)) };
    let mut held: Vec<TcpStream> = (0..PER_ADDRESS).map(|_| {
        let (s, status) = open(r.at).expect("within the limit");
        assert_eq!(status, 200);
        s
    }).collect();
    assert!(open(r.at).is_none(), "one more is closed without an answer");
    held.pop();
    let end = Instant::now() + PATIENCE;
    while open(r.at).is_none() {
        assert!(Instant::now() < end, "the place did not come back");
    }
}

#[test]
fn behind_a_trusted_proxy_the_limit_holds_per_caller() {
    let r = start("127.0.0.1", "127.0.0.1");
    let from = |n: u8| format!("x-real-ip: 198.51.100.{n}\r\n");
    // Requests whose body does not come to its end keep their place.
    let hold = || {
        let mut s = connect(r.at);
        s.write_all(head("PUT", "/v1/doc/stands", 10, &from(1)).as_bytes()).unwrap();
        s
    };
    let mut held: Vec<TcpStream> = (0..PER_ADDRESS).map(|_| hold()).collect();
    let end = Instant::now() + PATIENCE;
    let refused = loop {
        let a = ask(&mut connect(r.at), "GET", "/v1/health", &from(1), b"").unwrap();
        if a.status == 503 { break a; }
        // This question may have had a place one of those above came too late for.
        held.push(hold());
        assert!(Instant::now() < end, "the limit does not hold");
    };
    assert!(refused.headers.contains("retry-after: "), "{}", refused.headers);
    assert_eq!(ask(&mut connect(r.at), "GET", "/v1/health", &from(2), b"").unwrap().status, 200);
    held.clear();
}

#[test]
fn an_unnamed_proxy_is_said_once_and_without_its_address() {
    let r = start("127.0.0.1", "203.0.113.1");
    for _ in 0..3 {
        ask(&mut connect(r.at), "GET", "/v1/health", "x-real-ip: 198.51.100.1\r\n", b"").unwrap();
    }
    let end = Instant::now() + PATIENCE;
    while r.said.lock().unwrap().matches("path=/v1/health").count() < 3 {
        assert!(Instant::now() < end, "the access lines did not come");
        std::thread::yield_now();
    }
    let said = r.said.lock().unwrap().clone();
    let lines: Vec<&str> = said.lines().filter(|l| l.contains("MAER_SYNC_TRUSTED_PROXIES")).collect();
    assert_eq!(lines.len(), 1, "{said}");
    assert!(!lines[0].contains("127.0.0.1") && !lines[0].contains("198.51.100.1"), "{}", lines[0]);
}

#[test]
fn a_start_says_once_who_it_is_and_once_where_it_serves() {
    // Two loggers on one line are two lines for everyone who counts them. The
    // request makes sure the service is past its start before it is read.
    let r = start("127.0.0.1", "127.0.0.1");
    assert_eq!(ask(&mut connect(r.at), "GET", "/v1/health", "", b"").unwrap().status, 200);
    let end = Instant::now() + PATIENCE;
    while !r.said.lock().unwrap().contains("path=/v1/health") {
        assert!(Instant::now() < end, "the access line did not come");
        std::thread::yield_now();
    }
    let all = format!("{}{}", r.at_start.lock().unwrap(), r.said.lock().unwrap());
    for line in ["serving as ", "serving on "] {
        assert_eq!(all.matches(line).count(), 1, "{line}: {all}");
    }
}

#[test]
fn an_ipv6_peer_is_written_with_its_brackets() {
    let Ok(probe) = TcpListener::bind("[::1]:0") else {
        eprintln!("skipped: this host has no IPv6 loopback");
        return;
    };
    drop(probe);
    let r = start("::1", "127.0.0.1");
    ask(&mut connect(r.at), "GET", "/v1/health", "", b"").unwrap();
    let end = Instant::now() + PATIENCE;
    while !r.said.lock().unwrap().contains("from=[::1]:") {
        assert!(Instant::now() < end, "{}", r.said.lock().unwrap());
        std::thread::yield_now();
    }
}
