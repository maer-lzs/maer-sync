// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! "The store did not answer" is an answer of its own: neither a refusal, nor
//! "there is nothing", and it leaves its cause in the log.

mod common;

use common::*;
use maer_sync::authorization::derivations;
use maer_sync::horcher::{Tat, Wort};
use maer_sync::versuche::GRENZE;
use maer_sync::wege::{base64, Ansage};
use serde_json::json;

/// The code a socket is closed with when the service failed, not the caller.
const FAILED: u16 = 1011;

/// Exactly one line, it says that the store failed, and it carries a cause.
fn one_cause(h: &mut Host, what: &str) -> String {
    let (_, other) = h.lines();
    assert_eq!(other.len(), 1, "{what}: {other:?}");
    assert!(other[0].starts_with("the store failed "), "{what}: {}", other[0]);
    assert!(other[0].contains("no such table"), "{what}: the cause is missing: {}", other[0]);
    other[0].clone()
}

#[test]
fn a_token_that_cannot_be_looked_up_is_not_refused() {
    let mut h = Host::new();
    let token = h.token();
    let mut s = h.session();
    h.break_table("tokens");
    h.lines();
    for (method, path) in [("GET", "/v1/doc/stands"), ("PUT", "/v1/doc/stands"), ("GET", "/v1/docs/stands"), ("GET", "/v1/katalog/librivox")] {
        let a = h.plain(method, path, "", &token, b"{}");
        assert_eq!(a.status, 500, "{method} {path}");
        assert!(a.kopf("www-authenticate").is_none(), "{method} {path}: nobody is asked to sign in again");
        one_cause(&mut h, path);
    }
    assert_eq!(h.ask(&mut s, "GET", "/v1/doc/stands", Some(&token), b"").0, 500);
    assert!(!h.app.sessions.is_proven(&s.name), "nothing was shown");
    h.app.plain_ways = false;
    h.lines();
    assert_eq!(h.plain("GET", "/v1/doc/stands", "", &token, b"").status, 426, "a closed way asks the store nothing");
    assert!(h.lines().1.is_empty());
}

#[test]
fn a_document_that_cannot_be_read_is_not_a_missing_one() {
    let mut h = Host::new();
    let token = h.token();
    h.lines();
    assert_eq!(h.plain("GET", "/v1/doc/stands", "", &token, b"").status, 404);
    assert_eq!(h.plain("GET", "/v1/docs/stands", "", &token, b"").status, 200);
    assert!(h.lines().1.is_empty(), "a document that is not there is an ordinary answer");
    h.break_table("documents");
    for (method, path) in [("GET", "/v1/doc/stands"), ("GET", "/v1/docs/stands"), ("PUT", "/v1/doc/stands")] {
        let a = h.plain(method, path, "", &token, b"{}");
        assert_eq!((a.status, a.body.len()), (500, 0), "{method} {path}");
        one_cause(&mut h, path);
    }
}

#[test]
fn a_sign_in_the_store_cannot_finish_is_no_failed_attempt() {
    let mut h = Host::new();
    let mut s = h.session();
    h.break_table("sign_ins");
    h.lines();
    let change = json!({ "owner": "anna", "current": { "secret": SECRET },
        "new": { "proof": base64(&[1; 32]), "salt": base64(&[2; 16]), "kdf": "pbkdf2-hmac-sha256", "rounds": 600_000 } });
    for n in 0..=GRENZE {
        let (path, body) = if n % 2 == 0 { ("/v1/token", sign_in("anna", SECRET)) } else { ("/v1/password", change.clone()) };
        assert_eq!(h.ask(&mut s, "POST", path, None, body.to_string().as_bytes()).0, 500, "attempt {n}");
        one_cause(&mut h, path);
    }
    assert_eq!(h.app.versuche.anzahl(), 0);
    let row: String = h.beside().db.query_row("SELECT form FROM accounts WHERE owner='anna'", [], |r| r.get(0)).unwrap();
    assert_eq!(row, "secret", "the change that failed changed nothing");
}

#[test]
fn a_sign_in_that_cannot_begin_and_a_salt_that_cannot_be_asked_leave_their_cause() {
    let mut h = Host::new();
    let mut s = h.session();
    h.break_table("accounts");
    h.lines();
    assert_eq!(h.ask(&mut s, "POST", "/v1/token", None, sign_in("anna", SECRET).to_string().as_bytes()).0, 500);
    one_cause(&mut h, "sign-in");
    assert_eq!(h.ask(&mut s, "GET", "/v1/salt?owner=anna", None, b"").0, 500);
    one_cause(&mut h, "salt");
}

#[test]
fn a_derivation_that_did_not_end_is_said() {
    let mut h = Host::new();
    let mut s = h.session();
    let parked = h.park(&mut s, sign_in("anna", SECRET));
    h.lines();
    let answer = h.app.finish(*parked, None);
    assert_eq!(open(&mut s, &answer).0, 500);
    let (_, other) = h.lines();
    assert_eq!(other.len(), 1, "{other:?}");
    assert!(other[0].contains("did not come to an end"), "{}", other[0]);
}

fn moved() -> (Host, Session) {
    let mut h = Host::new();
    let mut s = h.session();
    let change = json!({ "owner": "anna", "current": { "secret": SECRET },
        "new": { "proof": base64(&[1; 32]), "salt": base64(&[2; 16]), "kdf": "pbkdf2-hmac-sha256", "rounds": 600_000 } });
    assert_eq!(h.ask(&mut s, "POST", "/v1/password", None, change.to_string().as_bytes()).0, 200);
    h.lines();
    (h, s)
}

#[test]
fn a_salt_nobody_can_read_is_said_and_never_replaced_by_another() {
    let (mut h, mut s) = moved();
    let (_, good) = h.ask(&mut s, "GET", "/v1/salt?owner=anna", None, b"");
    assert_eq!((good["form"].as_str(), good["salt"].as_str()), (Some("proof"), Some(base64(&[2; 16]).as_str())));
    for damage in ["salt='zz'", "salt='0ä0'", "salt='0102'", "salt=NULL", "rounds=NULL", "rounds=-1", "rounds=1"] {
        h.app.store.db.execute_batch(&format!("UPDATE accounts SET {damage}")).unwrap();
        h.lines();
        let (status, said) = h.ask(&mut s, "GET", "/v1/salt?owner=anna", None, b"");
        assert_eq!((status, said), (500, serde_json::Value::Null), "{damage}");
        let (_, other) = h.lines();
        assert!(other.len() == 1 && other[0].contains("owner=anna"), "{damage}: {other:?}");
        h.app.store.db.execute("UPDATE accounts SET salt=?1, rounds=600000", ["02".repeat(16)]).unwrap();
    }
    assert_eq!(h.ask(&mut s, "GET", "/v1/salt?owner=anna", None, b"").1, good, "the account itself is whole again");
}

#[test]
fn a_stored_form_nobody_can_read_refuses_like_a_wrong_one_and_is_said() {
    let (mut h, mut s) = moved();
    h.app.store.db.execute_batch("UPDATE accounts SET secret='scrypt$broken'").unwrap();
    let before = derivations();
    let body = json!({ "owner": "anna", "proof": base64(&[1; 32]) }).to_string();
    assert_eq!(h.ask(&mut s, "POST", "/v1/token", None, body.as_bytes()).0, 401);
    assert_eq!(derivations() - before, 1, "the time does not tell it apart");
    let (_, other) = h.lines();
    assert!(other.iter().any(|l| l.contains("cannot be read") && l.contains("owner=anna")), "{other:?}");
}

#[test]
fn a_write_names_a_format_from_one_on() {
    let mut h = Host::new();
    let token = h.token();
    let put = |h: &mut Host, format: &str, etag: &str| {
        let mut a = maer_sync::wege::Anfrage::neu("PUT", "/v1/doc/stands").mit_koerper(b"{\"a\": 1}")
            .mit_kopf("authorization", &format!("Bearer {token}")).mit_kopf("x-maer-format", format);
        if !etag.is_empty() { a = a.mit_kopf("if-match", etag); }
        h.app.http(&a).status
    };
    for bad in ["0", "-1", "", "one"] { assert_eq!(put(&mut h, bad, ""), 400, "{bad:?}, the first write"); }
    assert!(h.app.store.current("anna", "stands", "").unwrap().is_none());
    assert_eq!(put(&mut h, "1", ""), 200);
    for bad in ["0", "-1"] { assert_eq!(put(&mut h, bad, "1"), 400, "{bad:?}, over a document"); }
    assert_eq!(put(&mut h, "1", "1"), 200);
}

#[test]
fn a_socket_the_store_cannot_judge_is_not_called_unauthorized() {
    let mut h = Host::new();
    let token = h.token();
    let news = Ansage { owner: "anna".into(), text: "{}".into() };
    let (mut open, _) = h.listener(&token);
    let (mut waiting, mut s) = h.sealed_listener();
    let first = h.first_line(&mut s, Some(&token));
    let headers = [("authorization".to_string(), format!("Bearer {token}"))].into();
    let (mut on_its_way, _) = h.app.horcher_oeffnen("/v1/changes", &headers, Some(HERE));
    h.break_table("tokens");
    h.lines();

    assert_eq!(h.app.horcher_oeffnen("/v1/changes", &headers, Some(HERE)).1, [Tat::Schliessen(FAILED)]);
    one_cause(&mut h, "in the clear");
    assert_eq!(h.app.horcher_wort(&mut on_its_way, Wort::Verbunden), [Tat::Schliessen(FAILED)]);
    one_cause(&mut h, "on its way");
    assert_eq!(h.app.horcher_wort(&mut waiting, Wort::Bytes(first)), [Tat::Schliessen(FAILED)]);
    one_cause(&mut h, "sealed");
    assert_eq!(h.app.zustellen(&news), [(open.id.clone(), Tat::Schliessen(FAILED))],
               "whether it may still hear is not known, so it hears nothing");
    one_cause(&mut h, "an announcement");
    assert!(h.app.zustellen(&news).is_empty(), "and it is off the list");
    h.app.horcher_austragen(&mut open);
}

/// An operator command holds the store for longer than the service waits: that
/// decides nothing about a request, and the device comes back.
#[test]
fn a_store_somebody_holds_is_busy_and_not_broken() {
    let mut h = Host::new();
    let token = h.token();
    let mut s = h.session();
    let parked = h.park(&mut s, sign_in("anna", SECRET));
    h.app.store.db.busy_timeout(std::time::Duration::ZERO).unwrap();
    let command = h.beside();
    command.db.execute_batch("BEGIN IMMEDIATE").unwrap();
    h.lines();
    let a = h.plain("PUT", "/v1/doc/stands", "", &token, b"{}");
    assert_eq!((a.status, a.kopf("retry-after")), (503, Some("5")));
    let (_, other) = h.lines();
    assert!(other.len() == 1 && other[0].contains("the store failed writing a document") && other[0].contains("locked"), "{other:?}");
    let answer = h.derive(parked);
    assert_eq!(open(&mut s, &answer).0, 503, "a sign-in as well");
    assert_eq!(h.app.versuche.anzahl(), 0, "it is no failed attempt");
    assert_eq!(h.plain("GET", "/v1/docs/stands", "", &token, b"").status, 200, "who reads is not held up");

    command.db.execute_batch("ROLLBACK").unwrap();
    assert_eq!(h.plain("PUT", "/v1/doc/stands", "", &token, b"{}").status, 200, "nothing was laid down before");
    let parked = h.park(&mut s, sign_in("anna", SECRET));
    let answer = h.derive(parked);
    assert_eq!(open(&mut s, &answer).0, 200);
}
