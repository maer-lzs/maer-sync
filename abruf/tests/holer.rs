// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The real `Holer` over `ureq`, against a local server on 127.0.0.1 in a
//! thread of the witness: no request leaves the host. The witnesses use a
//! plain-http holer because the local server speaks no TLS; the program
//! uses `UreqHoler::new()`, which allows https only and always verifies
//! certificates.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Duration;

use maer_sync_abruf::netz::{Anfrage, HolFehler, Holer, USER_AGENT};
use maer_sync_abruf::ureq_holer::{mapped, UreqHoler};

/// Serve one connection with `answer` after reading the request head; the
/// head comes back over the channel.
fn serve_once(answer: Vec<u8>) -> (String, mpsc::Receiver<String>) {
    serve(Some(answer))
}

/// The same; without an answer the server holds the connection until the
/// client lets go of it.
fn serve(answer: Option<Vec<u8>>) -> (String, mpsc::Receiver<String>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", l.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        if let Ok((s, _)) = l.accept() {
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut head = String::new();
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            let _ = tx.send(head);
            let mut s = s;
            match answer {
                Some(answer) => {
                    let _ = s.write_all(&answer);
                    let _ = s.flush();
                }
                None => {
                    let _ = r.read(&mut [0u8; 1]);
                }
            }
        }
    });
    (addr, rx)
}

fn answer(status: &str, headers: &[&str], body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n", body.len()).into_bytes();
    for h in headers {
        out.extend_from_slice(h.as_bytes());
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(body);
    out
}

fn ask(url: &str, max_bytes: usize, timeout_s: u64) -> Anfrage {
    Anfrage { url: url.into(), user_agent: USER_AGENT.into(), max_bytes, timeout_s }
}

#[test]
fn the_program_holer_verifies_and_allows_https_only() {
    let h = UreqHoler::new();
    assert!(h.verifies_certificates());
    assert!(h.https_only());
    // The witnesses' holer differs only in the scheme, never in verification.
    assert!(UreqHoler::plain_http_for_witnesses().verifies_certificates());
}

#[test]
fn a_request_names_the_client_and_reads_the_body() {
    let (url, head) = serve_once(answer("200 OK", &[], b"{\"ok\":true}"));
    let a = UreqHoler::plain_http_for_witnesses().hole(&ask(&format!("{url}/x?q=a%20b"), 1024, 5)).unwrap();
    assert_eq!(a.status, 200);
    assert_eq!(a.koerper, b"{\"ok\":true}");
    let head = head.recv_timeout(Duration::from_secs(5)).unwrap().to_lowercase();
    assert!(head.starts_with("get /x?q=a%20b http/1.1"), "{head}");
    assert!(head.contains(&format!("user-agent: {}", USER_AGENT.to_lowercase())), "{head}");
}

#[test]
fn a_redirect_is_returned_not_followed() {
    let (url, _) = serve_once(answer("301 Moved Permanently", &["Location: http://example.org/elsewhere"], b""));
    let a = UreqHoler::plain_http_for_witnesses().hole(&ask(&url, 1024, 5)).unwrap();
    assert_eq!(a.status, 301);
    assert_eq!(a.location.as_deref(), Some("http://example.org/elsewhere"));
}

#[test]
fn an_error_status_is_an_answer_with_its_wait() {
    let (url, _) = serve_once(answer("429 Too Many Requests", &["Retry-After: 120"], b"slow down"));
    let a = UreqHoler::plain_http_for_witnesses().hole(&ask(&url, 1024, 5)).unwrap();
    assert_eq!((a.status, a.retry_after_s), (429, Some(120)));
    // A number no counter holds is still a wait; a date is one too.
    for (kopf, s, am) in [("99999999999999999999999", Some(u64::MAX), None), ("Wed, 21 Oct 2026 07:28:00 GMT", None, Some(1_792_567_680)),
                          ("soon", None, None)] {
        let (url, _) = serve_once(answer("503 Service Unavailable", &[&format!("Retry-After: {kopf}")], b""));
        let a = UreqHoler::plain_http_for_witnesses().hole(&ask(&url, 1024, 5)).unwrap();
        assert_eq!((a.status, a.retry_after_s, a.retry_after_am), (503, s, am), "{kopf}");
    }
    let (url, _) = serve_once(answer("500 Internal Server Error", &[], b""));
    assert_eq!(UreqHoler::plain_http_for_witnesses().hole(&ask(&url, 1024, 5)).unwrap().status, 500);
}

#[test]
fn reading_stops_at_the_bound() {
    let big = vec![b'x'; 2 * 1024 * 1024];
    let (url, _) = serve_once(answer("200 OK", &[], &big));
    assert_eq!(UreqHoler::plain_http_for_witnesses().hole(&ask(&url, 1024, 5)), Err(HolFehler::ZuGross(1025)));
}

#[test]
fn a_slow_server_runs_into_the_time_limit() {
    // The server never answers, so only the limit of the request ends it.
    // The holer runs in a thread: without its limit it would never come back.
    let (url, _) = serve(None);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(UreqHoler::plain_http_for_witnesses().hole(&ask(&url, 1024, 1))));
    let a = rx.recv_timeout(Duration::from_secs(30)).expect("the request has no end");
    assert_eq!(a, Err(HolFehler::Zeit));
}

#[test]
fn the_program_holer_refuses_plain_http() {
    let (url, head) = serve_once(answer("200 OK", &[], b"x"));
    assert!(UreqHoler::new().hole(&ask(&url, 1024, 5)).is_err());
    assert!(head.try_recv().is_err(), "a request went out in plain http");
}

#[test]
fn a_name_that_does_not_resolve_is_host_not_found() {
    // Measured 26.11.2026 with this holer in the build container: a name
    // that does not resolve comes from the system as an io error with this
    // text, not as ureq's own HostNotFound (that one stands for an empty
    // answer). A refused connection stays a connection failure.
    let io = |kind, text: &str| ureq::Error::Io(std::io::Error::new(kind, text.to_string()));
    let unknown = io(std::io::ErrorKind::Other, "failed to lookup address information: Name does not resolve");
    assert_eq!(mapped(unknown, 10), HolFehler::WirtUnbekannt);
    assert_eq!(mapped(ureq::Error::HostNotFound, 10), HolFehler::WirtUnbekannt);
    let refused = io(std::io::ErrorKind::ConnectionRefused, "Connection refused (os error 111)");
    assert!(matches!(mapped(refused, 10), HolFehler::Verbindung(_)));
}

#[test]
fn a_body_that_stops_runs_into_the_time_limit() {
    // The head and half the body come at once, then nothing more.
    let mut halb = b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n".to_vec();
    halb.extend_from_slice(&[b'x'; 50]);
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let _ = s.write_all(&halb);
        // Held open until the client lets go of it.
        let _ = std::io::copy(&mut s, &mut std::io::sink());
    });
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(UreqHoler::plain_http_for_witnesses().hole(&ask(&url, 1024, 1))));
    let a = rx.recv_timeout(Duration::from_secs(30)).expect("the body has no end");
    assert_eq!(a, Err(HolFehler::Zeit));
}

#[test]
fn the_bound_counts_the_body_as_it_unfolds() {
    let genau = |n: usize| {
        let (url, _) = serve_once(answer("200 OK", &[], &vec![b'x'; n]));
        UreqHoler::plain_http_for_witnesses().hole(&ask(&url, 1024, 5)).map(|a| a.koerper.len())
    };
    assert_eq!(genau(1024), Ok(1024));
    assert_eq!(genau(1025), Err(HolFehler::ZuGross(1025)));
    // 100 000 times `a`, 133 bytes on the way: gzip packs a run of one
    // letter into zeros.
    let mut gz = vec![31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 237, 193, 49, 1, 0, 0, 0, 194, 160, 172, 235, 95, 194, 26, 30, 64, 1];
    gz.extend([0; 96]);
    gz.extend([175, 6, 135, 250, 226, 27, 160, 134, 1, 0]);
    let gepackt = |max: usize| {
        let (url, _) = serve_once(answer("200 OK", &["Content-Encoding: gzip"], &gz));
        UreqHoler::plain_http_for_witnesses().hole(&ask(&url, max, 5)).map(|a| a.koerper)
    };
    assert_eq!(gepackt(100_000), Ok(vec![b'a'; 100_000]));
    assert_eq!(gepackt(99_999), Err(HolFehler::ZuGross(100_000)));
}
