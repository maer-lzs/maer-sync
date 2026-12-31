// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! What only the running service shows: the order on a socket, a host that has
//! run out of files, the settings it starts with, and its own access lines.

mod wire;

use serde_json::json;
use std::io::{Read, Write};
use std::time::Instant;
use tokio_tungstenite::tungstenite::protocol::{Message, Role, WebSocket};
use wire::*;

/// A sealed listener that is on the list: it has heard the scope `ready`.
fn sealed_listener(r: &Running, token: &str) -> (Socket, maer_sync::handshake::CipherState) {
    let mut d = Device::new(r.at);
    assert_eq!(upgrade(&mut d.wire, &format!("x-maer-session: {}\r\n", d.name)).status, 101);
    let mut socket = WebSocket::from_raw_socket(Whole(d.wire), Role::Client, None);
    let head = json!({ "method": "GET", "target": "/v1/changes", "headers": { "authorization": format!("Bearer {token}") } });
    let first = d.send.encrypt_with_ad(b"", &maer_sync::frames::pack(&head, b"").unwrap()).unwrap();
    socket.send(Message::Binary(first.into())).unwrap();
    on_the_list(&mut connect(r.at), token, "ready", || opened(&mut socket, &mut d.receive));
    (socket, d.receive)
}

/// The next announcement of a sealed socket. It has to open.
fn opened(socket: &mut Socket, receive: &mut maer_sync::handshake::CipherState) -> String {
    loop {
        if let Message::Binary(b) = socket.read().expect("an announcement") {
            return String::from_utf8(receive.decrypt_with_ad(b"", &b).expect("the announcement opens")).unwrap();
        }
    }
}

/// The next announcement of a socket in the clear.
fn heard(socket: &mut Socket) -> String {
    loop {
        if let Message::Text(t) = socket.read().expect("an announcement") { return t.to_string(); }
    }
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
    for n in 0..WRITERS * EACH {
        let text = opened(&mut socket, &mut receive);
        assert!(text.contains("\"scope\":\"w"), "announcement {n}: {text}");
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
    let mut s = held.pop().unwrap();
    let mut a = listen(held.pop().unwrap(), &anna);
    on_the_list(&mut s, &anna, "of-anna", || heard(&mut a));
    let mut b = listen(held.pop().unwrap(), &bodo);
    on_the_list(&mut s, &bodo, "of-bodo", || heard(&mut b));
    // Both are on the list and have heard all there was: the next thing each of
    // them hears has to be its own.
    put(&mut s, &anna, "next-of-anna", None);
    put(&mut s, &bodo, "next-of-bodo", None);
    let (to_anna, to_bodo) = (heard(&mut a), heard(&mut b));
    assert!(to_anna.contains("next-of-anna"), "{to_anna}");
    assert!(to_bodo.contains("next-of-bodo"), "what one owner writes reached another: {to_bodo}");
    assert_eq!(in_use(), FILES, "a file came free, so this measured nothing");
}

#[test]
fn a_withdrawn_listener_is_closed_and_gives_its_place_back_without_answering() {
    let mut r = start("127.0.0.1", "127.0.0.1");
    let token = r.token("anna");
    let mut s = connect(r.at);
    assert_eq!(upgrade(&mut s, &bearer(&token)).status, 101);
    let mut writer = connect(r.at);
    on_the_list(&mut writer, &token, "s", || {
        // Each text frame is short: two bytes of head.
        let mut two = [0u8; 2];
        s.read_exact(&mut two).expect("an announcement");
        let mut text = vec![0; two[1] as usize];
        s.read_exact(&mut text).unwrap();
        String::from_utf8(text).unwrap()
    });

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
    r.until_said(" socket closed from=");
    // The start of another connection comes after the end of that one.
    assert_eq!(ask(&mut writer, "GET", "/v1/health", "", b"").unwrap().status, 200);
    let said = r.all_said();
    assert!(!said.contains("panicked"), "{said}");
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
    let mut r = start_with("127.0.0.1", "127.0.0.1",
                       &[("MAER_SYNC_PLAIN_WAYS", "disabled"), ("MAER_SYNC_MAX_BODY_BYTES", "10MB")], None);
    assert_eq!(plain(&r), 401, "a word nobody can read closes nothing");
    let said = r.all_said();
    for (name, value) in [("MAER_SYNC_PLAIN_WAYS", "disabled"), ("MAER_SYNC_MAX_BODY_BYTES", "10MB")] {
        assert_eq!(said.lines().filter(|l| l.contains(name) && l.contains(value)).count(), 1, "{name}: {said}");
    }
}

#[test]
fn a_setting_that_can_be_read_holds_and_is_not_talked_about() {
    let mut r = start_with("127.0.0.1", "127.0.0.1",
                       &[("MAER_SYNC_PLAIN_WAYS", " Off "), ("MAER_SYNC_MAX_BODY_BYTES", "100")], None);
    let mut s = connect(r.at);
    assert_eq!(ask(&mut s, "GET", "/v1/doc/stands", "", b"").unwrap().status, 426);
    assert_eq!(ask(&mut s, "PUT", "/v1/doc/stands", "", &[b' '; 101]).unwrap().status, 413);
    let mut r2 = start_with("127.0.0.1", "127.0.0.1", &[("MAER_SYNC_PLAIN_WAYS", ""), ("MAER_SYNC_MAX_BODY_BYTES", "")], None);
    assert_eq!(ask(&mut connect(r2.at), "GET", "/v1/health", "", b"").unwrap().status, 200);
    for r in [&mut r, &mut r2] {
        let said = r.all_said();
        assert!(!said.contains("MAER_SYNC_PLAIN_WAYS") && !said.contains("MAER_SYNC_MAX_BODY_BYTES"), "{said}");
    }
}

/// A caller that leaves in the middle of its head is nobody's fault. One that
/// speaks something else is said, by its address.
#[test]
fn a_connection_that_speaks_no_http_is_said_and_one_that_leaves_is_not() {
    let mut r = start("127.0.0.1", "127.0.0.1");
    let end = |bytes: &[u8]| {
        let mut s = connect(r.at);
        s.write_all(bytes).unwrap();
        s.shutdown(std::net::Shutdown::Write).unwrap();
        let _ = s.read_to_end(&mut Vec::new());
    };
    end(b"GET /v1/health HT");
    end(b"\x16\x03\x01 no http\r\n\r\n");
    let begin = Instant::now();
    while !r.at_start.lock().unwrap().contains("connection from ") { assert!(begin.elapsed() < PATIENCE); std::thread::yield_now(); }
    let said = r.all_said();
    let lines: Vec<&str> = said.lines().filter(|l| l.contains("connection from ")).collect();
    assert_eq!(lines.len(), 1, "{said}");
    assert!(lines[0].starts_with("connection from 127.0.0.1: ") && !lines[0].contains("closed"), "{}", lines[0]);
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

/// A request whose body is still to come. `begun` is a moment at which the
/// service had begun with it: it asked for the body.
struct Slow { wire: std::net::TcpStream, asked: Instant, begun: Instant }

impl Slow {
    fn new(r: &Running) -> Self {
        let mut wire = connect(r.at);
        let asked = Instant::now();
        wire.write_all(head("PUT", "/v1/doc/slow", 2, "expect: 100-continue\r\n").as_bytes()).unwrap();
        let mut said = [0u8; 25];
        wire.read_exact(&mut said).unwrap();
        assert_eq!(&said, b"HTTP/1.1 100 Continue\r\n\r\n");
        Slow { wire, asked, begun: Instant::now() }
    }
}

/// The times of one connection, in the order of its requests.
fn times(said: &str, of: std::net::SocketAddr) -> Vec<u128> {
    said.lines().filter(|l| l.contains(&format!(" access from={of} ")))
        .map(|l| l.rsplit_once(" ms=").unwrap().1.parse().unwrap()).collect()
}

/// Requests that take long because their body does, beside many that do not. No
/// time is expected: what the caller has seen lies around the time of the line,
/// on a busy host as on an idle one.
#[test]
fn an_access_line_carries_the_time_of_its_own_request() {
    const SLOW: usize = 30;
    const BEFORE: usize = 3000;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let r = start("127.0.0.1", "127.0.0.1");
    let slow: Vec<Slow> = (0..SLOW).map(|_| Slow::new(&r)).collect();
    let (answered, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    let mut seen_slow = vec![];
    let mut seen_fast = vec![];
    std::thread::scope(|t| {
        let fast: Vec<_> = (0..30).map(|_| t.spawn(|| {
            let mut s = connect(r.at);
            let mut took = vec![];
            while !stop.load(Ordering::SeqCst) {
                let asked = Instant::now();
                assert_eq!(ask(&mut s, "GET", "/v1/fast", "", b"").unwrap().status, 401);
                took.push(asked.elapsed().as_millis());
                answered.fetch_add(1, Ordering::SeqCst);
            }
            (s.local_addr().unwrap(), took)
        })).collect();
        // So many that a slow one has waited far longer than a fast one takes.
        while answered.load(Ordering::SeqCst) < BEFORE {
            assert!(!fast.iter().any(|f| f.is_finished()), "a fast one failed");
            std::thread::yield_now();
        }
        for mut s in slow {
            let held = s.begun.elapsed().as_millis();
            s.wire.write_all(b"{}").unwrap();
            assert_eq!(reply(&mut s.wire).expect("an answer").status, 401);
            seen_slow.push((s.wire.local_addr().unwrap(), held, s.asked.elapsed().as_millis()));
        }
        stop.store(true, Ordering::SeqCst);
        seen_fast.extend(fast.into_iter().map(|f| f.join().unwrap()));
    });
    assert_eq!(ask(&mut connect(r.at), "GET", "/v1/last", "", b"").unwrap().status, 401);
    let said = r.until_said(" path=/v1/last ");
    for (from, held, whole) in seen_slow {
        let line = times(&said, from);
        assert!(line.len() == 1 && held <= line[0] && line[0] <= whole, "{from}: {line:?} is not within {held} and {whole}");
    }
    for (from, took) in seen_fast {
        let lines = times(&said, from);
        assert_eq!(lines.len(), took.len(), "{from}");
        for (line, seen) in lines.iter().zip(&took) { assert!(line <= seen, "{from}: {line} ms, and it took {seen}"); }
    }
}

/// What a device does while the operator removes its account, and what it can
/// do afterwards, on every way it has.
#[test]
fn a_removal_beside_the_running_service_keeps_what_a_device_writes_and_ends_its_ways() {
    let r = start("127.0.0.1", "127.0.0.1");
    let db = r.dir.join("s.sqlite");
    let token = r.token("anna");
    let (mut sealed, mut receive) = sealed_listener(&r, &token);
    let mut clear = listen(connect(r.at), &token);
    let mut s = connect(r.at);
    on_the_list(&mut s, &token, "clear", || heard(&mut clear));
    let mut session = Device::new(r.at);
    let first = put(&mut s, &token, "g1", None);

    // The device writes when the backup has been made and nothing is removed yet.
    let mut store = maer_sync::store::Store::open(db.to_str().unwrap(), 10, None).unwrap();
    let mut backups = 0;
    let done = maer_sync::befehle::remove_with_backup(&mut store, "anna", r.dir.join("kept.sqlite").to_str().unwrap(), &mut |at| {
        if at != maer_sync::befehle::Moment::BackedUp { return; }
        backups += 1;
        if backups == 1 {
            let (status, said) = session.ask("PUT", "/v1/doc/stands?scope=of-the-session", Some(&token), b"{\"b\": 2}");
            assert_eq!(status, 200, "{said}");
            put(&mut s, &token, "g1", Some(&first));
        }
    });
    let maer_sync::befehle::Removal::Done(gone) = done else { panic!("not removed") };
    assert_eq!(backups, 2);
    let kept = maer_sync::store::Store::open_reading(&gone.backup).unwrap();
    assert_eq!(kept.versions("anna", "stands", "g1").unwrap(), [1, 2]);
    assert_eq!(kept.current("anna", "stands", "of-the-session").unwrap().unwrap().body, b"{\"b\": 2}");

    // The next one of that name has a document of its own.
    let ends = |s: &mut std::net::TcpStream, session: &mut Device| {
        for (method, path) in [("GET", "/v1/doc/stands?scope=g1"), ("PUT", "/v1/doc/stands?scope=late"), ("GET", "/v1/docs/stands"), ("GET", "/v1/changes-of-nothing")] {
            assert_eq!(ask(s, method, path, &bearer(&token), b"{}").unwrap().status, 401, "{method} {path}");
            assert_eq!(session.ask(method, path, Some(&token), b"{}").0, 401, "sealed, {method} {path}");
        }
        assert_eq!(upgrade(&mut connect(r.at), &bearer(&token)).status, 403);
    };
    ends(&mut s, &mut session);
    assert!(!store.knows("anna").unwrap());
    store.create_account("anna", SECRET).unwrap();
    ends(&mut s, &mut session);
    let new = r.token("anna");
    let listing = ask(&mut s, "GET", "/v1/docs/stands", &bearer(&new), b"").unwrap();
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&listing.body).unwrap()["documents"], json!([]));
    assert_eq!(ask(&mut s, "GET", "/v1/doc/stands?scope=g1", &bearer(&new), b"").unwrap().status, 404);

    // The sockets of the old one stand open and hear nothing: what the next one
    // writes closes them.
    put(&mut s, &new, "of-the-next", None);
    let close = |socket: &mut Socket, open: &mut dyn FnMut(&[u8]) -> String| loop {
        match socket.read() {
            Ok(Message::Close(Some(c))) => { assert_eq!(u16::from(c.code), 4401); return; }
            Ok(Message::Text(t)) => assert!(!t.contains("of-the-next"), "{t}"),
            Ok(Message::Binary(b)) => { let t = open(&b); assert!(!t.contains("of-the-next"), "{t}"); }
            other => panic!("no close: {other:?}"),
        }
    };
    close(&mut clear, &mut |_| unreachable!("a socket in the clear"));
    close(&mut sealed, &mut |b| String::from_utf8(receive.decrypt_with_ad(b"", b).unwrap()).unwrap());
}

#[test]
fn a_backup_told_to_the_key_file_leaves_the_running_service_its_key() {
    let r = start("127.0.0.1", "127.0.0.1");
    r.token("anna");
    let mut d = Device::new(r.at);
    let token = d.sign_in("anna").1["token"].as_str().unwrap().to_string();
    assert_eq!(d.ask("PUT", "/v1/doc/stands?scope=g1", Some(&token), b"{}").0, 200);
    let key = r.dir.join("identity.key");
    let before = std::fs::read(&key).unwrap();
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_maer-sync")).arg("backup").arg(&key)
        .env("MAER_SYNC_DB", r.dir.join("s.sqlite")).output().unwrap();
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    assert!(std::fs::read(&key).unwrap() == before, "the key was replaced");
    assert_eq!(Device::new(r.at).sign_in("anna").0, 200);
}

#[test]
fn signing_out_closes_the_sockets_of_this_token_and_no_other() {
    let r = start("127.0.0.1", "127.0.0.1");
    let (mine, other) = (r.token("anna"), r.token("anna"));
    let mut clear = listen(connect(r.at), &mine);
    on_the_list(&mut connect(r.at), &mine, "clear", || heard(&mut clear));
    let mut stays = listen(connect(r.at), &other);
    on_the_list(&mut connect(r.at), &other, "stays", || heard(&mut stays));
    let (mut sealed, _receive) = sealed_listener(&r, &mine);

    assert_eq!(Device::new(r.at).ask("POST", "/v1/sign-out", Some(&mine), b"").0, 200);
    // Nobody writes from here on until both are closed: no announcement closes them.
    for (which, socket) in [("clear", &mut clear), ("sealed", &mut sealed)] {
        let code = loop {
            match socket.read() {
                Ok(Message::Close(said)) => break said.map(|c| u16::from(c.code)),
                Ok(_) => {}
                Err(e) => panic!("{which}: ended without a close: {e}"),
            }
        };
        assert_eq!(code, Some(4401), "{which}");
    }
    put(&mut connect(r.at), &other, "after", None);
    while !heard(&mut stays).contains("\"scope\":\"after\"") {}
}
