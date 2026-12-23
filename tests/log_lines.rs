// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! What a caller writes stays a value in the line it stands in: it makes no
//! line of its own, no field of its own, and no line without an end.

mod common;

use common::*;
use maer_sync::protokoll::Zeile;
use maer_sync::versuche::Versuche;
use maer_sync::wege::Anfrage;
use serde_json::json;

/// Whether a reader could take one line for two, or see other than what is there.
fn carries_a_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

/// The names of the fields of an access line, in their order.
fn fields(line: &str) -> Vec<&str> {
    let line = line.split_once(" reason=").map(|(front, _)| front).unwrap_or(line);
    line.split(' ').skip(1).map(|pair| pair.split_once('=').map(|(k, _)| k).unwrap_or(pair)).collect()
}

const ACCESS: [&str; 7] = ["from", "session", "inner", "method", "path", "scope", "status"];

/// A line break of every kind, a sequence a terminal obeys, a change of the
/// reading direction, and a space with a field behind it.
const FOREIGN: [&str; 8] = ["\n", "\r\n", "\u{0}", "\u{1b}[2J", "\u{85}", "\u{2028}", "\u{202e}", " status=200 "];

fn percent(s: &str) -> String { s.bytes().map(|b| format!("%{b:02X}")).collect() }

#[test]
fn a_value_of_the_caller_stays_one_value_of_one_line() {
    let mut h = Host::new();
    let mut s = h.session();
    let token = h.token();
    h.lines();
    for f in FOREIGN {
        let value = format!("a{f}b");
        let mut outside = Anfrage::neu("GET", "/v1/health").mit_frage(&format!("scope={}", percent(&value)));
        outside.client = Some(HERE.into());
        h.app.http(&outside);
        for (method, target, body) in [
            ("GET", format!("/v1/{value}"), String::new()),
            ("POST", "/v1/token".to_string(), sign_in(&value, SECRET).to_string()),
            ("POST", "/v1/token".to_string(), json!({ "owner": "anna", "secret": SECRET, "device": value }).to_string()),
        ] {
            h.ask(&mut s, method, &target, Some(&token), body.as_bytes());
        }
        let (access, other) = h.lines();
        assert_eq!(access.len(), 4, "{f:?}: one line per request: {access:?}");
        assert!(other.iter().any(|l| l.starts_with("sign-in refused ")), "{f:?}: {other:?}");
        assert!(other.iter().any(|l| l.starts_with("sign-in from=")), "{f:?}: {other:?}");
        for line in access.iter().chain(&other) {
            assert!(!carries_a_control(line), "{f:?}: {line:?}");
            assert!(line.matches(" status=").count() <= 1, "{f:?}: {line:?}");
        }
        for line in &access { assert_eq!(fields(line), ACCESS, "{f:?}: {line:?}"); }
    }
}

/// What stands for a person, in every place of a sign-in and of a change of
/// password, through every answer both have. None of it stands in a line, as it
/// came or taken apart.
#[test]
fn no_answer_to_a_sign_in_leaves_what_was_offered_in_the_log() {
    use maer_sync::wege::base64;
    let marks = |n: u8| (format!("offered-secret-{n}"), [n; 32]);
    let ((secret, proof), (_, new)) = (marks(201), marks(202));
    let salt = [203u8; 16];
    let (b, bn, bs) = (base64(&proof), base64(&new), base64(&salt));
    let goal = |proof: &str, salt: &str| json!({ "proof": proof, "salt": salt, "kdf": "pbkdf2-hmac-sha256", "rounds": 600_000 });
    let long = "x".repeat(maer_sync::load::SIGN_IN_BODY);
    // The account in one of its states, what is sent, and the answers of both paths.
    let current = |v: serde_json::Value| json!({ "owner": "anna", "current": v, "new": goal(&bn, &bs) }).to_string();
    let token = |mut v: serde_json::Value| { v["owner"] = json!("anna"); v.to_string() };
    let cases: Vec<(&str, &str, String, u16)> = vec![
        ("", "/v1/token", format!("{{\"secret\": \"{secret}\", "), 400),
        ("", "/v1/token", json!({ "secret": secret, "proof": b }).to_string(), 400),
        ("", "/v1/token", token(json!({ "proof": secret })), 400),
        ("", "/v1/token", token(json!({ "proof": base64(&proof[..31]) })), 400),
        ("", "/v1/token", token(json!({ "secret": secret })), 401),
        ("", "/v1/token", token(json!({ "proof": b })), 401),
        ("", "/v1/token", token(json!({ "secret": secret, "fill": long })), 413),
        ("reset", "/v1/token", String::new(), 428),
        ("locked", "/v1/token", token(json!({ "secret": secret, "proof": b })), 429),
        ("", "/v1/password", format!("{{\"current\": {{\"secret\": \"{secret}\"}}, "), 400),
        ("", "/v1/password", current(json!({ "secret": secret, "proof": b })), 400),
        ("", "/v1/password", current(json!({ "proof": secret })), 400),
        ("", "/v1/password", json!({ "owner": "anna", "current": { "secret": secret }, "new": goal(&secret, &bs) }).to_string(), 400),
        ("", "/v1/password", json!({ "owner": "anna", "current": { "secret": secret }, "new": goal(&bn, &secret) }).to_string(), 400),
        ("", "/v1/password", current(json!({ "secret": secret })), 401),
        ("", "/v1/password", current(json!({ "proof": b })), 401),
        ("", "/v1/password", current(json!({ "secret": format!("{secret}{long}") })), 413),
        ("locked", "/v1/password", current(json!({ "secret": secret })), 429),
        ("", "/v1/password", current(json!({ "secret": SECRET })), 200),
    ];
    // One host for each state: its answers follow each other, and each is asked
    // for by its status. The one that changes the password is the last.
    let mut hosts = std::collections::BTreeMap::new();
    for (state, path, body, status) in cases {
        let (h, s, once) = hosts.entry(state).or_insert_with(|| {
            let mut h = Host::new();
            let mut s = h.session();
            let mut once = None;
            match state {
                "reset" => once = h.app.store.zuruecksetzen("anna").unwrap(),
                "locked" => for _ in 0..maer_sync::versuche::GRENZE {
                    h.ask(&mut s, "POST", "/v1/token", None, sign_in("anna", "wrong").to_string().as_bytes());
                },
                _ => {}
            }
            (h, s, once)
        });
        let (mut body, mut held) = (body, vec![secret.clone(), SECRET.to_string()]);
        if let Some(once) = once {
            body = json!({ "owner": "anna", "secret": once }).to_string();
            held.push(once.clone());
        }
        for bytes in [&proof[..], &new, &salt] {
            held.extend([base64(bytes), maer_sync::authorization::hex(&bytes[..8]), format!("{:?}", &bytes[..8]).trim_end_matches(']').to_string()]);
        }
        h.lines();
        assert_eq!(h.ask(s, "POST", path, None, body.as_bytes()).0, status, "{path} {state}: {}", &body[..body.len().min(200)]);
        let (access, other) = h.lines();
        assert_eq!(access.len(), 1);
        for line in access.iter().chain(&other) {
            for value in &held { assert!(!line.contains(value), "{path} {status}: {line}"); }
        }
    }
}

/// An operator may give an account any name, and what is refused of its writes
/// names it.
#[test]
fn a_refused_write_names_its_owner_as_one_value() {
    let mut h = Host::new();
    h.app.max_body_bytes = 100;
    for f in FOREIGN {
        let owner = format!("a{f}b status=1");
        h.app.store.create_account(&owner, SECRET).unwrap();
        let token = h.app.store.issue_token(&owner, SECRET, "d").unwrap().unwrap();
        let write = |body: &[u8], length: usize| {
            let mut a = Anfrage::neu("PUT", "/v1/doc/stands").mit_frage("scope=g1").mit_kopf("x-maer-format", "1")
                .mit_kopf("authorization", &format!("Bearer {token}"))
                .mit_kopf("content-length", &length.to_string()).mit_koerper(body);
            a.client = Some(HERE.into());
            a
        };
        assert_eq!(h.app.http(&write(b"{}", 2)).status, 200);
        h.lines();
        for (start, body, length, status) in [
            ("write too large from=", &[b' '; 101][..], 101, 413), ("incomplete write from=", b"{}", 3, 400),
            ("unreadable write from=", b"{", 1, 400), ("refused from=", b"{}", 2, 412),
        ] {
            assert_eq!(h.app.http(&write(body, length)).status, status, "{start}");
            let (_, other) = h.lines();
            let [line] = other.as_slice() else { panic!("{start}: {other:?}") };
            assert!(line.starts_with(start) && !carries_a_control(line), "{line:?}");
            let shown = format!(" owner={} kind=stands scope=g1 ", maer_sync::protokoll::field(&owner));
            assert!(line.contains(&shown), "{line:?}");
        }
    }
}

#[test]
fn a_line_is_one_line_whatever_became_part_of_it() {
    for f in FOREIGN {
        for line in [Zeile::warnung(format!("a{f}b")), Zeile::hinweis(format!("a{f}b"))] {
            assert!(!carries_a_control(&line.satz) && line.satz.starts_with('a') && line.satz.ends_with('b'), "{:?}", line.satz);
        }
    }
    assert_eq!(Zeile::hinweis("two words \"and\" more".into()).satz, "two words \"and\" more");
}

#[test]
fn a_long_value_does_not_make_a_long_line() {
    let mut h = Host::new();
    let mut s = h.session();
    h.lines();
    let long = "n".repeat(10_000);
    h.ask(&mut s, "POST", "/v1/token", None, sign_in(&long, SECRET).to_string().as_bytes());
    h.ask(&mut s, "GET", &format!("/v1/{long}?scope={long}"), None, b"");
    let (access, other) = h.lines();
    assert_eq!((access.len(), other.len()), (2, 2), "{access:?} {other:?}");
    for line in access.iter().chain(&other) { assert!(line.len() < 1500, "{} bytes", line.len()); }
    assert!(other[0].contains("owner=nnnnnnnn"), "the beginning says who it was: {}", other[0]);
}

#[test]
fn an_ordinary_value_is_written_as_it_is() {
    let mut h = Host::new();
    let mut s = h.session();
    h.lines();
    h.ask(&mut s, "POST", "/v1/token", None, sign_in("jörg.o'neill@home", "wrong").to_string().as_bytes());
    h.ask(&mut s, "GET", "/v1/doc/stands?scope=device%3A1", None, b"");
    let (access, other) = h.lines();
    assert_eq!(other[0], format!("sign-in refused from={HERE} owner=jörg.o'neill@home"));
    assert!(access[1].contains(" path=/v1/doc/stands scope=device:1 status=401 "), "{}", access[1]);
}

#[test]
fn a_long_name_is_not_kept_by_the_limit_on_attempts() {
    let mut v = Versuche::neu();
    let long = "n".repeat(10_000);
    v.begin(&long, "a", 0.0);
    v.fehlschlag(&long, "a", 0.0);
    assert_eq!(v.anzahl(), 1);
    let held = format!("{v:?}");
    assert!(held.len() < 2_000, "{} characters are kept for one name", held.len());
}

#[test]
fn a_value_that_looks_like_a_masked_one_is_told_apart_from_it() {
    let mut h = Host::new();
    let mut said = |owner: &str| {
        let mut s = h.session();
        h.lines();
        h.ask(&mut s, "POST", "/v1/token", None, sign_in(owner, "wrong").to_string().as_bytes());
        let (_, other) = h.lines();
        other[0].split_once(" owner=").expect(&other[0]).1.to_string()
    };
    let masked = said("a b");
    assert_ne!(said(&masked), masked, "a name that spells out the mask");
    assert_ne!(said("a\\b"), said("a\\\\b"));
}

#[test]
fn a_value_that_is_cut_says_by_how_much() {
    use maer_sync::protokoll::field;
    for (length, end) in [(200, ""), (201, "...1-more"), (250, "...50-more")] {
        assert_eq!(field(&"n".repeat(length)), "n".repeat(200) + end, "{length}");
    }
}

#[test]
fn the_name_of_a_session_is_cut_after_its_eighth_letter_and_never_before_it_has_one() {
    use maer_sync::protokoll::sitzung_kurz;
    for (name, shown) in [("1234567", "1234567"), ("12345678", "12345678"), ("123456789", "12345678")] {
        assert_eq!(sitzung_kurz(Some(name)), shown);
    }
}
