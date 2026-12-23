// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! What only the running service shows: the order on a socket, a host that has
//! run out of files, the settings it starts with, and its own access lines.

mod wire;

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::protocol::{Message, Role, WebSocket};
use wire::*;

/// A sealed listener that is on the list: it has heard the scope `ready`.
fn sealed_listener(r: &Running, token: &str) -> (Socket, maer_sync::handshake::CipherState) {
    let mut d = Device::new(r.at);
    assert_eq!(upgrade(&mut d.wire, &format!("x-maer-session: {}\r\n", d.name)).status, 101);
    let mut socket = WebSocket::from_raw_socket(d.wire, Role::Client, None);
    let head = json!({ "method": "GET", "target": "/v1/changes", "headers": { "authorization": format!("Bearer {token}") } });
    let first = d.send.encrypt_with_ad(b"", &maer_sync::frames::pack(&head, b"").unwrap()).unwrap();
    socket.send(Message::Binary(first.into())).unwrap();
    socket.get_ref().set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    let end = Instant::now() + PATIENCE;
    for n in 0.. {
        assert!(Instant::now() < end, "the listener did not come on the list");
        put(&mut connect(r.at), token, &format!("ready{n}"), None);
        if let Ok(Message::Binary(b)) = socket.read() {
            d.receive.decrypt_with_ad(b"", &b).expect("the first announcement opens");
            break;
        }
    }
    socket.get_ref().set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    (socket, d.receive)
}

fn put(s: &mut std::net::TcpStream, token: &str, scope: &str, etag: Option<&str>) -> String {
    let mut extra = bearer(token);
    if let Some(e) = etag { extra.push_str(&format!("if-match: {e}\r\n")); }
    let a = ask(s, "PUT", &format!("/v1/doc/stands?scope={scope}"), &extra, b"{\"a\": 1}").expect("an answer");
    assert_eq!(a.status, 200, "{}", String::from_utf8_lossy(&a.body));
    serde_json::from_slice::<Value>(&a.body).unwrap()["version"].as_str().unwrap().to_string()
}

#[test]
fn sealed_announcements_open_in_the_order_they_arrive() {
    const WRITERS: usize = 8;
    const EACH: usize = 60;
    let r = start("127.0.0.1", "127.0.0.1");
    let token = r.token("anna");
    let (mut socket, mut receive) = sealed_listener(&r, &token);
    let writers: Vec<_> = (0..WRITERS).map(|w| {
        let (at, token) = (r.at, token.clone());
        std::thread::spawn(move || {
            let mut s = connect(at);
            let mut etag = None;
            for _ in 0..EACH { etag = Some(put(&mut s, &token, &format!("w{w}"), etag.as_deref())); }
        })
    }).collect();
    let mut heard = 0;
    while heard < WRITERS * EACH {
        let Message::Binary(b) = socket.read().expect("an announcement") else { continue };
        let text = receive.decrypt_with_ad(b"", &b).unwrap_or_else(|_| panic!("announcement {heard} does not open"));
        if String::from_utf8(text).unwrap().contains("\"scope\":\"w") { heard += 1; }
    }
    for w in writers { w.join().unwrap(); }
}

#[test]
fn a_host_without_a_file_left_keeps_the_listeners_of_two_owners_apart() {
    const FILES: usize = 40;
    let r = start_with("127.0.0.1", "127.0.0.1", &[], Some(FILES as u32));
    let (anna, bodo) = (r.token("anna"), r.token("bodo"));
    let in_use = || std::fs::read_dir(format!("/proc/{}/fd", r.child.id())).unwrap().count();
    let mut held = Vec::new();
    while in_use() < FILES {
        let mut s = connect(r.at);
        assert_eq!(ask(&mut s, "GET", "/v1/health", "", b"").expect("a place is left").status, 200);
        held.push(s);
    }
    let mut a = listen(held.pop().unwrap(), &anna);
    let mut b = listen(held.pop().unwrap(), &bodo);
    let mut s = held.pop().unwrap();
    // Until both are on the list; the first thing each hears has to be its own.
    r.until_said(" status=101 ");
    let mut heard = |socket: &mut Socket, token: &str, scope: &str| {
        socket.get_ref().set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        let end = Instant::now() + PATIENCE;
        for n in 0.. {
            assert!(Instant::now() < end, "{scope}: nothing was announced");
            put(&mut s, token, &format!("{scope}{n}"), None);
            if let Ok(Message::Text(t)) = socket.read() { return t.to_string(); }
        }
        unreachable!()
    };
    let to_anna = heard(&mut a, &anna, "of-anna");
    let to_bodo = heard(&mut b, &bodo, "of-bodo");
    assert!(to_anna.contains("of-anna"), "{to_anna}");
    assert!(to_bodo.contains("of-bodo"), "what one owner writes reached another: {to_bodo}");
    assert_eq!(in_use(), FILES, "a file came free, so this measured nothing");
}

#[test]
fn a_withdrawn_listener_is_closed_and_gives_its_place_back_without_answering() {
    let r = start("127.0.0.1", "127.0.0.1");
    let token = r.token("anna");
    let mut s = connect(r.at);
    assert_eq!(upgrade(&mut s, &bearer(&token)).status, 101);
    let mut writer = connect(r.at);
    // Until it is on the list. Each text frame is short: two bytes of head.
    s.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    let mut two = [0u8; 2];
    let end = Instant::now() + PATIENCE;
    for n in 0.. {
        assert!(Instant::now() < end, "the listener did not come on the list");
        put(&mut writer, &token, &format!("s{n}"), None);
        if s.read_exact(&mut two).is_ok() { break; }
    }
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    s.read_exact(&mut vec![0; two[1] as usize]).unwrap();

    let mut d = Device::new(r.at);
    let new = json!({ "proof": maer_sync::wege::base64(&[1; 32]), "salt": maer_sync::wege::base64(&[2; 16]),
                      "kdf": "pbkdf2-hmac-sha256", "rounds": 600_000 });
    let body = json!({ "owner": "anna", "current": { "secret": SECRET }, "new": new }).to_string();
    let (status, said) = d.ask("POST", "/v1/password", None, body.as_bytes());
    assert_eq!(status, 200, "{said}");
    put(&mut writer, said["token"].as_str().unwrap(), "after", None);

    // The device answers nothing, so the end comes from the service alone.
    let mut rest = Vec::new();
    s.read_to_end(&mut rest).expect("the service ends the connection");
    assert_eq!(rest[0], 0x88, "nothing but a close frame: {rest:?}");
    assert_eq!(u16::from_be_bytes([rest[2], rest[3]]), 4401);
    assert_eq!(rest.len(), 2 + rest[1] as usize, "and nothing behind it");
}

#[test]
fn a_socket_nobody_could_judge_is_not_turned_away_as_unauthorized() {
    let r = start("127.0.0.1", "127.0.0.1");
    let token = r.token("anna");
    let beside = rusqlite::Connection::open(r.dir.join("s.sqlite")).unwrap();
    beside.execute_batch("ALTER TABLE tokens RENAME TO gone").unwrap();
    let refused = upgrade(&mut connect(r.at), &bearer(&token));
    assert_eq!((refused.status, refused.body.len()), (500, 0));
    let said = r.until_said(" path=/v1/changes scope=- status=500 ");
    assert!(said.contains("the store failed ") && !said.contains("unauthorized"), "{said}");
}

#[test]
fn a_setting_nobody_can_read_is_said_at_the_start() {
    let plain = |r: &Running| ask(&mut connect(r.at), "GET", "/v1/doc/stands", "", b"").unwrap().status;
    let r = start_with("127.0.0.1", "127.0.0.1",
                       &[("MAER_SYNC_PLAIN_WAYS", "disabled"), ("MAER_SYNC_MAX_BODY_BYTES", "10MB")], None);
    assert_eq!(plain(&r), 401, "a word nobody can read closes nothing");
    let said = r.at_start.lock().unwrap().clone();
    for (name, value) in [("MAER_SYNC_PLAIN_WAYS", "disabled"), ("MAER_SYNC_MAX_BODY_BYTES", "10MB")] {
        assert_eq!(said.lines().filter(|l| l.contains(name) && l.contains(value)).count(), 1, "{name}: {said}");
    }
}

#[test]
fn a_setting_that_can_be_read_holds_and_is_not_talked_about() {
    let r = start_with("127.0.0.1", "127.0.0.1",
                       &[("MAER_SYNC_PLAIN_WAYS", " Off "), ("MAER_SYNC_MAX_BODY_BYTES", "100")], None);
    let mut s = connect(r.at);
    assert_eq!(ask(&mut s, "GET", "/v1/doc/stands", "", b"").unwrap().status, 426);
    assert_eq!(ask(&mut s, "PUT", "/v1/doc/stands", "", &[b' '; 101]).unwrap().status, 413);
    let r2 = start_with("127.0.0.1", "127.0.0.1", &[("MAER_SYNC_PLAIN_WAYS", ""), ("MAER_SYNC_MAX_BODY_BYTES", "")], None);
    for r in [&r, &r2] {
        assert!(!r.at_start.lock().unwrap().contains("MAER_SYNC_PLAIN_WAYS"));
        assert!(!r.at_start.lock().unwrap().contains("MAER_SYNC_MAX_BODY_BYTES"));
    }
}

#[test]
fn an_access_line_has_one_form_whoever_writes_it() {
    let r = start("127.0.0.1", "127.0.0.1");
    let token = r.token("anna");
    let mut s = connect(r.at);
    assert_eq!(ask(&mut s, "GET", "/v1/health", "", b"").unwrap().status, 200);
    s.write_all(head("POST", "/v1/session", 100_000, "").as_bytes()).unwrap();
    assert_eq!(reply(&mut s).unwrap().status, 413);
    let mut s = connect(r.at);
    s.write_all(head("PUT", "/v1/doc/stands", 10, "").as_bytes()).unwrap();
    s.shutdown(std::net::Shutdown::Write).unwrap();
    assert_eq!(reply(&mut s).map(|a| a.status).unwrap_or(400), 400);
    assert_eq!(upgrade(&mut connect(r.at), "").status, 403);
    let _open = listen(connect(r.at), &token);
    let said = r.until_said(" status=101 ");
    let lines: Vec<&str> = said.lines().filter(|l| l.contains(" access ")).collect();
    for status in ["200", "413", "403", "101"] {
        assert!(lines.iter().any(|l| l.contains(&format!(" status={status} "))), "{status} is missing: {said}");
    }
    for line in lines {
        let (_, rest) = line.split_once(" INFO maer.sync access ").expect(line);
        let (front, ms) = rest.rsplit_once(" ms=").expect(line);
        assert!(ms.parse::<u64>().is_ok(), "{line}");
        let front = front.split_once(" reason=").map(|(f, _)| f).unwrap_or(front);
        let names: Vec<&str> = front.split(' ').map(|p| p.split_once('=').expect(line).0).collect();
        assert_eq!(names, ["from", "session", "inner", "method", "path", "scope", "status"], "{line}");
    }
}

#[test]
fn an_access_line_carries_the_time_of_its_own_request() {
    const SLOW: usize = 30;
    const TOOK: Duration = Duration::from_millis(2500);
    let r = start("127.0.0.1", "127.0.0.1");
    // Requests that take long because their body does, and many that do not.
    let mut slow: Vec<_> = (0..SLOW).map(|_| {
        let mut s = connect(r.at);
        s.write_all(head("PUT", "/v1/doc/slow", 2, "").as_bytes()).unwrap();
        s
    }).collect();
    let begin = Instant::now();
    let end = begin + TOOK + Duration::from_secs(1);
    let fast: Vec<_> = (0..30).map(|_| {
        let at = r.at;
        std::thread::spawn(move || {
            let mut s = connect(at);
            let mut longest = Duration::ZERO;
            while Instant::now() < end {
                let asked = Instant::now();
                assert_eq!(ask(&mut s, "GET", "/v1/fast", "", b"").unwrap().status, 401);
                longest = longest.max(asked.elapsed());
            }
            longest
        })
    }).collect();
    std::thread::sleep(TOOK);
    for s in &mut slow {
        s.write_all(b"{}").unwrap();
        reply(s).unwrap();
    }
    let longest = fast.into_iter().map(|t| t.join().unwrap()).max().unwrap();
    assert_eq!(ask(&mut connect(r.at), "GET", "/v1/last", "", b"").unwrap().status, 401);
    let said = r.until_said(" path=/v1/last ");
    let took = |l: &str| l.rsplit_once(" ms=").unwrap().1.parse::<u128>().unwrap();
    assert_eq!(said.lines().filter(|l| l.contains(" path=/v1/doc/slow ")).filter(|l| took(l) + 500 >= TOOK.as_millis()).count(), SLOW);
    for l in said.lines().filter(|l| l.contains(" path=/v1/fast ")) {
        assert!(took(l) <= longest.as_millis(), "none was under way for longer than {longest:?}: {l}");
    }
}
