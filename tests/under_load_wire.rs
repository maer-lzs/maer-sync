// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The limits at the wire: the binary, real connections, and a device that
//! speaks inside a session.

mod wire;

use maer_sync::frames::pack;
use maer_sync::load::{DERIVATIONS, DERIVATION_BYTES, PER_ADDRESS, POT_BYTES};
use serde_json::json;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::time::Instant;
use wire::*;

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

/// `mem_limit` of the service in `compose.yaml`, in bytes.
fn container_limit() -> usize {
    std::fs::read_to_string("compose.yaml").unwrap().lines()
        .find_map(|l| l.trim().strip_prefix("mem_limit: ")).expect("the first service has a limit")
        .strip_suffix('m').expect("in megabytes").parse::<usize>().unwrap() * 1024 * 1024
}

/// The peak of a fresh service that gets this document twice at the same time,
/// one in each pot, with the derivations in full: whether they met the peak is
/// chance.
fn two_at_once(body: &str) -> usize {
    let r = start("127.0.0.1", "127.0.0.1");
    let token = Device::new(r.at).sign_in("anna").1["token"].as_str().unwrap().to_string();
    let mut signed_in = Device::new(r.at);
    signed_in.ask("GET", "/v1/doc/claim", Some(&token), b"");
    let mut writes: Vec<(Device, Vec<u8>)> = [(signed_in, "g1"), (Device::new(r.at), "g2")].into_iter()
        .map(|(mut d, scope)| { let rest = d.begin_write(scope, &token, body.as_bytes()); (d, rest) }).collect();
    // Both all but there.
    let end = Instant::now() + PATIENCE;
    while memory(&r, "VmRSS:") < 2 * (body.len() - 1024 * 1024) {
        assert!(Instant::now() < end, "the bodies did not arrive");
        std::thread::yield_now();
    }
    for (d, rest) in &mut writes { d.wire.write_all(rest).unwrap(); }
    for (d, _) in &mut writes {
        assert_eq!(reply(&mut d.wire).expect("an answer").status, 200);
    }
    memory(&r, "VmHWM:") + DERIVATIONS * DERIVATION_BYTES
}

#[test]
fn the_fullest_host_stays_below_the_limit_of_its_container() {
    let limit = container_limit();
    let peak = two_at_once(&format!("{{\"a\": \"{}\"}}", "x".repeat(POT_BYTES - 1024 * 1024)));
    assert!(peak < limit, "peak {} MiB, limit {} MiB", peak >> 20, limit >> 20);
    assert!(peak > 3 * POT_BYTES, "peak {} MiB: the bodies were not there at once", peak >> 20);
    eprintln!("peak with derivations: {} MiB of {} MiB", peak >> 20, limit >> 20);
}

/// Documents of this many bytes that are nothing but small values. Built as a
/// value, each of them takes many times its own length.
fn small_values(bytes: usize) -> [(&'static str, String); 3] {
    [("numbers", "0"), ("empty objects", "{}"), ("objects of one key", "{\"\":0}")].map(|(name, one)| {
        let more = format!(",{one}");
        (name, format!("[{one}{}]", more.repeat((bytes - one.len() - 2) / more.len())))
    })
}

/// How far a write of this document lifts the memory of a fresh service.
fn lifted_by(body: &str, sealed: bool) -> usize {
    let r = start("127.0.0.1", "127.0.0.1");
    let mut d = Device::new(r.at);
    let token = d.sign_in("anna").1["token"].as_str().unwrap().to_string();
    let before = memory(&r, "VmHWM:");
    let way = "/v1/doc/stands?scope=g1";
    let status = if sealed { d.ask("PUT", way, Some(&token), body.as_bytes()).0 } else {
        let bearer = format!("Bearer {token}");
        let shown = format!("authorization: {bearer}\r\nx-maer-format: 1\r\n");
        ask(&mut connect(r.at), "PUT", way, &shown, body.as_bytes()).unwrap().status
    };
    assert_eq!(status, 200);
    memory(&r, "VmHWM:") - before
}

const SMALL: usize = 8 * 1024 * 1024;

/// The small documents come first: a service that builds the value stops there
/// and does not fill the host with the large ones.
#[test]
fn a_document_of_small_values_takes_no_more_memory_than_a_text() {
    for (name, body) in small_values(SMALL) {
        for sealed in [true, false] {
            let lifted = lifted_by(&body, sealed);
            assert!(lifted < 4 * SMALL, "{name}, sealed {sealed}: {} MiB for {} MiB", lifted >> 20, SMALL >> 20);
        }
    }
    let large = POT_BYTES - 1024 * 1024;
    let text = lifted_by(&format!("\"{}\"", "x".repeat(large - 2)), true);
    for (name, body) in small_values(large) {
        let lifted = lifted_by(&body, true);
        assert!(lifted < text + text / 8, "{name}: {} MiB, a text {} MiB", lifted >> 20, text >> 20);
    }
}

#[test]
fn two_documents_of_small_values_at_once_stay_below_the_limit_of_the_container() {
    for ((name, small), (_, body)) in small_values(SMALL).into_iter().zip(small_values(POT_BYTES - 1024 * 1024)) {
        let lifted = lifted_by(&small, true);
        assert!(lifted < 4 * SMALL, "{name}: {} MiB for {} MiB", lifted >> 20, SMALL >> 20);
        let peak = two_at_once(&body);
        assert!(peak < container_limit(), "{name}: peak {} MiB, limit {} MiB", peak >> 20, container_limit() >> 20);
    }
}

/// Large answers nobody reads, asked for by one signed-in device over and over.
#[test]
fn unread_answers_keep_the_host_below_the_limit_of_its_container() {
    let r = start("127.0.0.1", "127.0.0.1");
    let mut d = Device::new(r.at);
    let token = d.sign_in("anna").1["token"].as_str().unwrap().to_string();
    let body = format!("{{\"a\": \"{}\"}}", "x".repeat(POT_BYTES - 1024 * 1024));
    assert_eq!(d.ask("PUT", "/v1/doc/stands?scope=g1", Some(&token), body.as_bytes()).0, 200);
    let mut unread = vec![];
    for n in 0..8 {
        let mut d = Device::new(r.at);
        let frame = pack(&json!({ "method": "GET", "target": "/v1/doc/stands?scope=g1",
            "headers": { "x-maer-format": "1", "authorization": format!("Bearer {token}") } }), b"").unwrap();
        let sealed = d.send.encrypt_with_ad(b"", &frame).unwrap();
        d.wire.write_all(head("POST", "/v1/session", sealed.len(), &format!("x-maer-session: {}\r\n", d.name)).as_bytes()).unwrap();
        d.wire.write_all(&sealed).unwrap();
        // The first byte says that the answer is there; the rest stays where it is.
        std::io::Read::read_exact(&mut d.wire, &mut [0]).unwrap_or_else(|e| panic!("answer {n}: {e}"));
        unread.push(d);
    }
    // What strangers may fill and what is derived comes on top.
    let peak = memory(&r, "VmHWM:") + POT_BYTES + DERIVATIONS * DERIVATION_BYTES;
    assert!(peak < container_limit(), "peak {} MiB, limit {} MiB", peak >> 20, container_limit() >> 20);
    eprintln!("peak with unread answers: {} MiB of {} MiB", peak >> 20, container_limit() >> 20);
}

/// Bytes that lie in the system between the service and a device that does not
/// read: written and not yet arrived, and arrived and not yet read.
fn in_the_system(r: &Running, device: &TcpStream) -> usize {
    let (service, device) = (r.at.port(), device.local_addr().unwrap().port());
    let table = std::fs::read_to_string(format!("/proc/{}/net/tcp", r.child.id())).unwrap();
    let port = |address: &str| u16::from_str_radix(address.rsplit(':').next().unwrap(), 16).unwrap();
    table.lines().skip(1).map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        let (sent, arrived) = f[4].split_once(':').unwrap();
        match (port(f[1]), port(f[2])) {
            (from, to) if (from, to) == (service, device) => usize::from_str_radix(sent, 16).unwrap(),
            (from, to) if (from, to) == (device, service) => usize::from_str_radix(arrived, 16).unwrap(),
            _ => 0,
        }
    }).sum()
}

/// Whether every thread of the service waits for something.
fn rests(r: &Running) -> bool {
    std::fs::read_dir(format!("/proc/{}/task", r.child.id())).unwrap().all(|t| {
        // A thread that has ended meanwhile does nothing either.
        std::fs::read_to_string(t.unwrap().path().join("stat")).map_or(true, |s| s.rsplit(") ").next().unwrap().starts_with('S'))
    })
}

/// The service has written what the system took: something lies there, it grows
/// no more, and no thread of the service is at work.
fn until_the_system_takes_no_more(r: &Running, device: &TcpStream) {
    let end = Instant::now() + PATIENCE;
    let mut before = 0;
    loop {
        let now = in_the_system(r, device);
        if now > 0 && now == before && rests(r) { return; }
        before = now;
        assert!(Instant::now() < end, "the system still takes: {now} bytes");
        std::thread::yield_now();
    }
}

/// What the system takes from the service for a device that does not read is out
/// of sight of every limit here, so it stays small: the room of unread answers is
/// taken by them and not by what is left of them.
#[test]
fn the_system_holds_little_of_an_answer_nobody_reads() {
    let r = start("127.0.0.1", "127.0.0.1");
    let mut d = Device::new(r.at);
    let token = d.sign_in("anna").1["token"].as_str().unwrap().to_string();
    let body = format!("{{\"a\": \"{}\"}}", "x".repeat(POT_BYTES / 4 - 1024));
    assert_eq!(d.ask("PUT", "/v1/doc/stands?scope=g1", Some(&token), body.as_bytes()).0, 200);
    let bearer = format!("Bearer {token}");
    let shown = format!("authorization: {bearer}\r\nx-maer-format: 1\r\n");
    let mut unread = vec![];
    let mut seen = vec![];
    for _ in 0..4 {
        let mut c = std::net::TcpStream::connect(r.at).unwrap();
        c.set_read_timeout(Some(PATIENCE)).unwrap();
        c.write_all(head("GET", "/v1/doc/stands?scope=g1", 0, &shown).as_bytes()).unwrap();
        let mut start = [0; 12];
        std::io::Read::read_exact(&mut c, &mut start).unwrap();
        seen.push(String::from_utf8_lossy(&start[9..]).to_string());
        until_the_system_takes_no_more(&r, &c);
        unread.push(c);
    }
    assert_eq!(seen, ["200", "200", "200", "503"], "the fourth one found room, so the first three were out of sight");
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
    let mut r = start("127.0.0.1", "203.0.113.1");
    for _ in 0..3 {
        ask(&mut connect(r.at), "GET", "/v1/health", "x-real-ip: 198.51.100.1\r\n", b"").unwrap();
    }
    let said = r.all_said();
    let lines: Vec<&str> = said.lines().filter(|l| l.contains("MAER_SYNC_TRUSTED_PROXIES")).collect();
    assert_eq!(lines.len(), 1, "{said}");
    assert!(!lines[0].contains("127.0.0.1") && !lines[0].contains("198.51.100.1"), "{}", lines[0]);
}

#[test]
fn a_start_says_once_who_it_is_and_once_where_it_serves() {
    // Two loggers on one line are two lines for everyone who counts them. The
    // request makes sure the service is past its start before it is read.
    let mut r = start("127.0.0.1", "127.0.0.1");
    assert_eq!(ask(&mut connect(r.at), "GET", "/v1/health", "", b"").unwrap().status, 200);
    let all = r.all_said();
    for line in ["serving as ", "serving on "] {
        assert_eq!(all.matches(line).count(), 1, "{line}: {all}");
    }
}

#[test]
fn an_ipv6_peer_is_written_with_its_brackets() {
    let Ok(probe) = TcpListener::bind("[::1]:0") else {
        // In the gate a promise nobody measured is not green.
        assert!(std::env::var_os("MAER_SYNC_GATE").is_none(),
                "not measured: this host has no IPv6 loopback, and the gate needs one");
        eprintln!("skipped: this host has no IPv6 loopback");
        return;
    };
    drop(probe);
    let r = start("::1", "127.0.0.1");
    ask(&mut connect(r.at), "GET", "/v1/health", "", b"").unwrap();
    r.until_said("from=[::1]:");
}
