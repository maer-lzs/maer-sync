// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Whom the service believes `X-Real-IP`, and that making room does not set a
//! blocked pair free.
//!
//! In a container the peer is not the loopback but the gateway of the bridge.
//! When its header is not believed, ten failed attempts of a stranger on a name
//! block everybody who signs in under it. `MAER_SYNC_TRUSTED_PROXIES` names the
//! proxies; without it only the loopback is believed.

use std::io::{BufRead, BufReader};
use std::net::IpAddr;
use std::process::{Command, Stdio};

use maer_sync::versuche::{adresse_aus, vertraute_aus, Versuche, DECKEL, FENSTER_S, GRENZE,
                          VERTRAUT_VAR};

fn ip(s: &str) -> IpAddr { s.parse().unwrap() }

#[test]
fn without_a_list_it_is_the_loopback_and_otherwise_exactly_the_list() {
    assert_eq!(vertraute_aus(None).unwrap(), vec![ip("127.0.0.1"), ip("::1")]);
    assert_eq!(vertraute_aus(Some("10.89.12.1")).unwrap(), vec![ip("10.89.12.1")]);
    assert_eq!(vertraute_aus(Some(" 127.0.0.1 , ::1,10.89.12.1 ")).unwrap(),
               vec![ip("127.0.0.1"), ip("::1"), ip("10.89.12.1")]);
}

#[test]
fn an_unreadable_entry_is_an_error_and_not_left_out() {
    for schlecht in ["", "kein-proxy", "127.0.0.1,", "127.0.0.1,,::1", "10.0.0.0/8", "10.89.12.1:80"] {
        let e = vertraute_aus(Some(schlecht)).expect_err(schlecht);
        assert!(e.starts_with(VERTRAUT_VAR), "nennt die Variable: {e}");
    }
    // The sentence names the entry, so the operator knows which one.
    assert!(vertraute_aus(Some("127.0.0.1,kein-proxy")).unwrap_err().contains("'kein-proxy'"));
}

#[test]
fn a_gateway_is_believed_only_when_it_is_in_the_list() {
    let tor = "10.89.12.1:60870";
    let mit = vertraute_aus(Some("127.0.0.1,::1,10.89.12.1")).unwrap();
    let ohne = vertraute_aus(None).unwrap();
    assert_eq!(adresse_aus(Some(tor), Some("198.51.100.1"), &mit), "198.51.100.1");
    assert_eq!(adresse_aus(Some(tor), Some("198.51.100.1"), &ohne), "10.89.12.1",
               "ohne Eintrag bleibt es das Tor, fuer alle gleich");
    // A stranger who is not in the list does not choose an address.
    assert_eq!(adresse_aus(Some("198.51.100.9:4000"), Some("203.0.113.5"), &mit), "198.51.100.9");
}

#[test]
fn making_room_leaves_a_blocked_pair_blocked() {
    let mut v = Versuche::neu();
    // The oldest pair, blocked.
    for _ in 0..GRENZE {
        v.fehlschlag("opfer", "198.51.100.1", 0.0);
    }
    assert!(v.gesperrt("opfer", "198.51.100.1", 1.0).is_some(), "Hebel: das Paar ist gesperrt");
    // Fill up to the cap with younger pairs that are not blocked, until room is
    // made.
    for i in 0..DECKEL {
        v.fehlschlag(&format!("name-{i}"), "198.51.100.2", 1.0 + i as f64 * 1e-6);
    }
    assert!(v.anzahl() < DECKEL, "Hebel: es wurde geraeumt ({})", v.anzahl());
    assert!(v.gesperrt("opfer", "198.51.100.1", 2.0).is_some(),
            "das gesperrte Paar ist beim Raeumen verschwunden");
    // It stays blocked until its window ends, and not longer.
    assert!(v.gesperrt("opfer", "198.51.100.1", FENSTER_S + 0.5).is_none());
}

fn wegwerf() -> std::path::PathBuf {
    static Z: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!("vertraut-{}-{}", std::process::id(),
        Z.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_start_stops_loudly_at_an_unreadable_list() {
    let d = wegwerf();
    let aus = Command::new(env!("CARGO_BIN_EXE_maer-sync"))
        .arg("serve")
        .env("MAER_SYNC_DB", d.join("s.sqlite"))
        .env("MAER_SYNC_BIND", "127.0.0.1:0")
        .env(VERTRAUT_VAR, "127.0.0.1,kein-proxy")
        .output().expect("Start");
    let fehler = String::from_utf8_lossy(&aus.stderr);
    assert_eq!(aus.status.code(), Some(6), "Ausgang: {:?}, {fehler}", aus.status);
    assert!(fehler.contains("'kein-proxy' is not an address"), "Satz: {fehler}");
    assert!(!fehler.contains("serving on"), "er darf nicht dienen: {fehler}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_start_names_the_believed_proxies_in_one_line() {
    let d = wegwerf();
    let mut kind = Command::new(env!("CARGO_BIN_EXE_maer-sync"))
        .arg("serve")
        .env("MAER_SYNC_DB", d.join("s.sqlite"))
        .env("MAER_SYNC_BIND", "127.0.0.1:0")
        .env(VERTRAUT_VAR, "127.0.0.1, ::1, 10.89.12.1")
        .stderr(Stdio::piped()).stdout(Stdio::null())
        .spawn().expect("Start");
    let leser = BufReader::new(kind.stderr.take().unwrap());
    let mut gesehen = Vec::new();
    for zeile in leser.lines().map_while(Result::ok) {
        let fertig = zeile.starts_with("serving on");
        gesehen.push(zeile);
        if fertig { break; }
    }
    let _ = kind.kill();
    let _ = kind.wait();
    let _ = std::fs::remove_dir_all(&d);
    let treffer: Vec<&String> = gesehen.iter().filter(|z| z.starts_with("trusting X-Real-IP from:")).collect();
    assert_eq!(treffer.len(), 1, "genau eine Zeile: {gesehen:?}");
    assert_eq!(treffer[0], "trusting X-Real-IP from: 127.0.0.1, ::1, 10.89.12.1");
}
