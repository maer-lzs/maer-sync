// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The command `health`, which the container uses as its check.
//!
//! The image holds only the binary, so the binary has to be able to ask itself.
//! Three things are held here: where it asks, what counts as healthy, and that
//! the question over TCP comes out right both ways, against a service that
//! answers and against a port where nobody is.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use maer_sync::befehle::{gesund, gesundheit_fragen, ziel_aus_bindung};

#[test]
fn a_binding_to_every_address_is_asked_on_the_loopback() {
    assert_eq!(ziel_aus_bindung("0.0.0.0:8099").unwrap().to_string(), "127.0.0.1:8099");
    assert_eq!(ziel_aus_bindung("[::]:8099").unwrap().to_string(), "[::1]:8099");
    assert_eq!(ziel_aus_bindung("127.0.0.1:8081").unwrap().to_string(), "127.0.0.1:8081");
    assert_eq!(ziel_aus_bindung("10.0.0.5:9000").unwrap().to_string(), "10.0.0.5:9000");
    assert_eq!(ziel_aus_bindung("[2001:db8::5]:9000").unwrap().to_string(), "[2001:db8::5]:9000");
    // A binding that cannot be read is not a guessed port.
    assert!(ziel_aus_bindung("localhost").is_none());
    assert!(ziel_aus_bindung("").is_none());
}

#[test]
fn healthy_means_200_and_the_body_of_this_service() {
    assert!(gesund(b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\r\n{\"ok\":true}"));
    assert!(gesund(b"HTTP/1.1 200 OK\r\n\r\n{\"ok\": true}\n"));
    // Another service on the same port answers with 200 too.
    assert!(!gesund(b"HTTP/1.1 200 OK\r\n\r\n<html>hallo</html>"));
    assert!(!gesund(b"HTTP/1.1 200 OK\r\n\r\n{\"ok\":false}"));
    assert!(!gesund(b"HTTP/1.1 503 Service Unavailable\r\n\r\n{\"ok\":true}"));
    assert!(!gesund(b""));
}

/// Nothing here is measured by it: a question that is answered or refused ends
/// at once.
const PATIENCE: Duration = Duration::from_secs(120);

/// A service that answers exactly one request, with `antwort`.
fn ein_dienst(antwort: &'static [u8]) -> std::net::SocketAddr {
    let horcher = TcpListener::bind("127.0.0.1:0").expect("ein freier Port");
    let wo = horcher.local_addr().unwrap();
    std::thread::spawn(move || {
        if let Ok((mut l, _)) = horcher.accept() {
            let mut puffer = [0u8; 1024];
            let _ = l.read(&mut puffer);
            let _ = l.write_all(antwort);
        }
    });
    wo
}

#[test]
fn the_question_over_tcp_finds_a_healthy_service() {
    let wo = ein_dienst(b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 11\r\n\r\n{\"ok\":true}");
    let satz = gesundheit_fragen(wo, PATIENCE).expect("gesund");
    assert!(satz.starts_with("healthy"), "{satz}");
}

#[test]
fn the_question_over_tcp_tells_another_service_apart() {
    let wo = ein_dienst(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nhallo");
    assert!(gesundheit_fragen(wo, PATIENCE).is_err());
}

#[test]
fn a_port_where_nobody_listens_is_not_healthy() {
    // The port of the calling end of a connection: it is taken for as long as
    // the connection is there, and nobody listens on it.
    let elsewhere = TcpListener::bind("127.0.0.1:0").unwrap();
    let calling = TcpStream::connect(elsewhere.local_addr().unwrap()).unwrap();
    let wo = calling.local_addr().unwrap();
    let grund = gesundheit_fragen(wo, PATIENCE).expect_err("an einem leeren Port ist nichts gesund");
    assert!(grund.contains("nothing answers"), "{grund}");
}
