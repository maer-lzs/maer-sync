// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The addition sign-out-1: a device takes back its own token and no other,
//! and a device that got a token by a backup asks for one of its own.

mod common;

use common::*;
use maer_sync::horcher::{Horcher, Tat, Wort, NICHT_BERECHTIGT};
use maer_sync::wege::{base64, Ansage};
use serde_json::{json, Value};

const OUT: &str = "/v1/sign-out";
const OWN: &str = "/v1/own-token";

fn news(owner: &str) -> Ansage { Ansage { owner: owner.into(), text: "{\"kind\":\"stands\"}".into() } }

/// A request in a session of its own, so no answer leans on the one before.
fn ask(h: &mut Host, method: &str, path: &str, token: Option<&str>, body: &[u8]) -> (u16, Value) {
    let mut s = h.session();
    h.ask(&mut s, method, path, token, body)
}

fn sign_out(h: &mut Host, token: &str) -> (u16, Value) { ask(h, "POST", OUT, Some(token), b"") }

fn own(h: &mut Host, token: &str, device: &str) -> (u16, Value) {
    ask(h, "POST", OWN, Some(token), json!({ "device": device }).to_string().as_bytes())
}

/// What a token opens: the listing of a kind.
fn opens(h: &mut Host, token: &str) -> u16 { ask(h, "GET", "/v1/docs/stands", Some(token), b"").0 }

fn issued(h: &mut Host, owner: &str, device: &str) -> String {
    h.app.store.issue_token(owner, SECRET, device).unwrap().unwrap()
}

fn swapped(h: &mut Host, token: &str, device: &str) -> String {
    let (status, said) = own(h, token, device);
    assert_eq!((status, &said["own"]), (200, &json!(false)), "{said}");
    said["token"].as_str().unwrap().to_string()
}

fn listening(h: &mut Host, token: &str) -> (Horcher, Session) {
    let (mut l, mut s) = h.sealed_listener();
    let first = h.first_line(&mut s, Some(token));
    assert_eq!(h.app.horcher_wort(&mut l, Wort::Bytes(first)), []);
    (l, s)
}

fn rows(h: &Host, what: &str) -> i64 { h.app.store.db.query_row(what, [], |r| r.get(0)).unwrap() }

// ------------------------------------------------------------ Signing out

#[test]
fn a_device_ends_the_token_it_asks_with_and_no_other() {
    let mut h = Host::new();
    h.app.store.create_account("bodo", SECRET).unwrap();
    let mine = issued(&mut h, "anna", "phone");
    let same_name = issued(&mut h, "anna", "phone");
    let tablet = issued(&mut h, "anna", "tablet");
    let bodo = issued(&mut h, "bodo", "phone");
    assert_eq!(sign_out(&mut h, &mine), (200, json!({ "ok": true })));
    assert_eq!(opens(&mut h, &mine), 401);
    for (whose, token) in [("a second one of the same device name", &same_name), ("another device", &tablet), ("another owner", &bodo)] {
        assert_eq!(opens(&mut h, token), 200, "{whose}");
    }
}

#[test]
fn what_stands_in_the_body_ends_nothing_else() {
    let mut h = Host::new();
    let (mine, tablet) = (issued(&mut h, "anna", "phone"), issued(&mut h, "anna", "tablet"));
    let body = json!({ "owner": "anna", "device": "tablet", "token": tablet }).to_string();
    assert_eq!(ask(&mut h, "POST", OUT, Some(&mine), body.as_bytes()).0, 200);
    assert_eq!((opens(&mut h, &mine), opens(&mut h, &tablet)), (401, 200));
}

#[test]
fn a_second_call_meets_a_token_that_does_not_hold() {
    let mut h = Host::new();
    let token = issued(&mut h, "anna", "phone");
    assert_eq!(sign_out(&mut h, &token).0, 200);
    let mut s = h.session();
    let step = h.step(&mut s, "POST", OUT, Some(&token), b"");
    let maer_sync::wege::Step::Done(answer) = step else { panic!("nothing is derived here") };
    let plain = maer_sync::frames::unpack(&s.receive.decrypt_with_ad(b"", &answer.body).unwrap()).unwrap().0;
    assert_eq!(plain["status"], 401);
    assert_eq!(plain["headers"]["x-maer-refusal"], Value::Null, "no reason is named: this is no change of password");
    for bad in [None, Some("made up")] { assert_eq!(ask(&mut h, "POST", OUT, bad, b"").0, 401, "{bad:?}"); }
}

#[test]
fn a_token_a_password_change_withdrew_still_says_why() {
    let mut h = Host::new();
    let token = issued(&mut h, "anna", "phone");
    h.beside().zuruecksetzen("anna").unwrap().unwrap();
    let answer = h.app.http(&maer_sync::wege::Anfrage::neu("POST", OUT)
        .mit_kopf("authorization", &format!("Bearer {token}")).von_innen());
    assert_eq!((answer.status, answer.kopf("x-maer-refusal")), (401, Some("password-changed")));
}

#[test]
fn signing_out_and_in_again_ends_only_the_former_token() {
    let mut h = Host::new();
    let before = issued(&mut h, "anna", "phone");
    let after = issued(&mut h, "anna", "phone");
    assert_eq!(sign_out(&mut h, &before).0, 200, "the call that came late");
    assert_eq!(opens(&mut h, &after), 200);
}

#[test]
fn nothing_but_the_token_moves() {
    let mut h = Host::new();
    let (mine, tablet) = (issued(&mut h, "anna", "phone"), issued(&mut h, "anna", "tablet"));
    assert_eq!(ask(&mut h, "PUT", "/v1/doc/stands?scope=a", Some(&mine), b"{\"a\":1}").0, 200);
    let documents = "SELECT count(*) * 1000 + max(version) FROM documents";
    let before = rows(&h, documents);
    let (l, _s) = listening(&mut h, &tablet);
    let answer = h.plain("POST", OUT, "", &mine, b"");
    assert_eq!(answer.status, 200);
    assert!(answer.ansagen.is_empty(), "no announcement");
    assert_eq!(rows(&h, documents), before);
    assert!(l.ist_offen());
    assert_eq!(ask(&mut h, "GET", "/v1/doc/stands?scope=a", Some(&tablet), b""), (200, json!({ "a": 1 })));
}

#[test]
fn the_listeners_of_the_ended_token_are_off_the_list_at_once() {
    let mut h = Host::new();
    let (mine, tablet) = (issued(&mut h, "anna", "phone"), issued(&mut h, "anna", "tablet"));
    let (_clear, _) = h.listener(&mine);
    let (_sealed, _s) = listening(&mut h, &mine);
    let (other, _) = h.listener(&tablet);
    assert_eq!(h.app.zustellen(&news("anna")).len(), 3, "all three hear it before");
    assert_eq!(sign_out(&mut h, &mine).0, 200);
    let heard = h.app.zustellen(&news("anna"));
    assert_eq!(heard, [(other.id.clone(), Tat::SendeText(news("anna").text))], "nobody waits for this announcement to be closed");
}

/// The way a socket in the clear opens has two moments: the token is looked at,
/// and only when the connection stands the socket is on the list.
fn on_its_way(h: &mut Host, token: &str) -> Horcher {
    let headers = [("authorization".to_string(), format!("Bearer {token}"))].into();
    let (l, out) = h.app.horcher_oeffnen("/v1/changes", &headers, Some(HERE));
    assert_eq!(out, [], "let in so far");
    l
}

#[test]
fn a_socket_on_its_way_while_its_token_ends_does_not_open() {
    let ends: [(&str, fn(&mut Host, &str)); 2] = [
        ("signed out", |h, token| assert_eq!(sign_out(h, token).0, 200)),
        ("password withdrawn", |h, _| { h.beside().zuruecksetzen("anna").unwrap().unwrap(); }),
    ];
    for (what, end) in ends {
        let mut h = Host::new();
        let mine = issued(&mut h, "anna", "phone");
        let mut l = on_its_way(&mut h, &mine);
        end(&mut h, &mine);
        assert_eq!(h.app.horcher_wort(&mut l, Wort::Verbunden), [Tat::Schliessen(NICHT_BERECHTIGT)], "{what}");
        assert!(!l.ist_offen(), "{what}");
        assert!(h.app.zustellen(&news("anna")).is_empty(), "{what}: it never came on the list");
        h.app.horcher_austragen(&mut l);
    }
}

#[test]
fn a_socket_on_its_way_opens_while_another_token_ends() {
    let mut h = Host::new();
    let (mine, tablet) = (issued(&mut h, "anna", "phone"), issued(&mut h, "anna", "tablet"));
    let mut l = on_its_way(&mut h, &tablet);
    assert_eq!(sign_out(&mut h, &mine).0, 200);
    assert_eq!(h.app.horcher_wort(&mut l, Wort::Verbunden), [Tat::Annehmen]);
    assert_eq!(h.app.zustellen(&news("anna")), [(l.id.clone(), Tat::SendeText(news("anna").text))]);
}

#[test]
fn only_a_post_signs_out() {
    let mut h = Host::new();
    let token = issued(&mut h, "anna", "phone");
    for path in [OUT, OWN] {
        for method in ["GET", "PUT"] { assert_eq!(ask(&mut h, method, path, Some(&token), b"").0, 405, "{method} {path}"); }
    }
    assert_eq!(h.plain("DELETE", OUT, "", &token, b"").status, 405);
    assert_eq!(opens(&mut h, &token), 200);
}

#[test]
fn signing_out_stands_behind_the_same_gate_as_the_documents() {
    let mut h = Host::new();
    let (one, two) = (issued(&mut h, "anna", "phone"), issued(&mut h, "anna", "tablet"));
    h.app.plain_ways = false;
    assert_eq!(h.plain("POST", OUT, "", &one, b"").status, 426);
    assert_eq!(opens(&mut h, &one), 200, "a request turned away ended nothing");
    h.app.plain_ways = true;
    assert_eq!(h.plain("POST", OUT, "", &two, b"").status, 200);
    assert_eq!(opens(&mut h, &two), 401);
}

#[test]
fn a_store_that_does_not_answer_ends_nothing_and_says_so() {
    let mut h = Host::new();
    let token = issued(&mut h, "anna", "phone");
    // Reading goes on, so the token is found, and only the last step fails.
    h.app.store.db.execute_batch("CREATE TRIGGER stop BEFORE DELETE ON tokens BEGIN SELECT RAISE(ABORT, 'no'); END;").unwrap();
    assert_eq!(sign_out(&mut h, &token).0, 500);
    h.app.store.db.execute_batch("DROP TRIGGER stop").unwrap();
    assert_eq!(opens(&mut h, &token), 200);
}

#[test]
fn the_log_names_the_device_and_never_the_token() {
    let mut h = Host::new();
    let token = issued(&mut h, "anna", "phone");
    let new = swapped(&mut h, &token, "new phone");
    assert_eq!(sign_out(&mut h, &new).0, 200);
    let (_, said) = h.lines();
    let all = said.join("\n");
    assert!(all.contains("a sign-in of its own from=") && all.contains("signed out from="), "{all}");
    assert!(all.contains("owner=anna") && !all.contains(&token) && !all.contains(&new), "{all}");
}

// ------------------------------------------------------- A token of its own

#[test]
fn a_token_issued_to_this_device_is_its_own() {
    let mut h = Host::new();
    let token = issued(&mut h, "anna", "phone");
    let before = rows(&h, "SELECT count(*) FROM tokens");
    assert_eq!(own(&mut h, &token, "phone"), (200, json!({ "own": true })));
    assert_eq!(rows(&h, "SELECT count(*) FROM tokens"), before);
    assert_eq!(opens(&mut h, &token), 200);
}

#[test]
fn after_a_move_each_device_signs_out_for_itself() {
    for old_leaves in [true, false] {
        let mut h = Host::new();
        let old = issued(&mut h, "anna", "old phone");
        let new = swapped(&mut h, &old, "new phone");
        assert_ne!(old, new);
        assert_eq!((opens(&mut h, &old), opens(&mut h, &new)), (200, 200), "the former one keeps holding");
        assert_eq!(own(&mut h, &new, "new phone"), (200, json!({ "own": true })));
        let (leaves, stays) = if old_leaves { (&old, &new) } else { (&new, &old) };
        assert_eq!(sign_out(&mut h, leaves).0, 200);
        assert_eq!((opens(&mut h, leaves), opens(&mut h, stays)), (401, 200), "old leaves: {old_leaves}");
    }
}

#[test]
fn a_lost_answer_is_asked_for_again() {
    let mut h = Host::new();
    let old = issued(&mut h, "anna", "old phone");
    let (lost, second) = (swapped(&mut h, &old, "new phone"), swapped(&mut h, &old, "new phone"));
    assert_ne!(lost, second);
    assert_eq!(opens(&mut h, &second), 200);
    assert_eq!(sign_out(&mut h, &second).0, 200);
    assert_eq!(opens(&mut h, &old), 200);
}

#[test]
fn the_new_token_is_of_the_same_owner_and_ends_with_the_password() {
    let mut h = Host::new();
    h.app.store.create_account("bodo", SECRET).unwrap();
    let old = issued(&mut h, "bodo", "old phone");
    let new = swapped(&mut h, &old, "new phone");
    assert_eq!(h.app.store.caller(Some(&format!("Bearer {new}"))).unwrap().owner.as_deref(), Some("bodo"));
    let body = json!({ "owner": "bodo", "device": "tablet", "current": { "secret": SECRET },
        "new": { "proof": base64(&[1; 32]), "salt": base64(&[2; 16]), "kdf": "pbkdf2-hmac-sha256", "rounds": 600_000 } });
    assert_eq!(ask(&mut h, "POST", "/v1/password", None, body.to_string().as_bytes()).0, 200);
    assert_eq!((opens(&mut h, &old), opens(&mut h, &new)), (401, 401));
    assert_eq!(own(&mut h, &old, "third phone").0, 401, "a withdrawn token brings no new one");
    assert_eq!(rows(&h, "SELECT count(*) FROM tokens WHERE withdrawn IS NULL"), 1);
}

#[test]
fn without_a_device_name_there_is_no_token() {
    let mut h = Host::new();
    let token = issued(&mut h, "anna", "phone");
    for body in ["", "{}", "[]", "{\"device\":\"\"}", "{\"device\":7}", "not json"] {
        assert_eq!(ask(&mut h, "POST", OWN, Some(&token), body.as_bytes()).0, 400, "{body}");
    }
    assert_eq!(rows(&h, "SELECT count(*) FROM tokens"), 1);
}

#[test]
fn a_token_that_names_no_device_belongs_to_nobody_who_asks() {
    let mut h = Host::new();
    let token = issued(&mut h, "anna", "");
    let new = swapped(&mut h, &token, "phone");
    assert_eq!((opens(&mut h, &token), opens(&mut h, &new)), (200, 200));
}

#[test]
fn an_own_token_is_given_only_inside_a_session_and_only_for_a_token() {
    let mut h = Host::new();
    let token = issued(&mut h, "anna", "phone");
    let body = b"{\"device\":\"new phone\"}";
    for plain_ways in [true, false] {
        h.app.plain_ways = plain_ways;
        assert_eq!(h.plain("POST", OWN, "", &token, body).status, 426);
    }
    for bad in [None, Some("made up")] { assert_eq!(ask(&mut h, "POST", OWN, bad, body).0, 401, "{bad:?}"); }
    assert_eq!(rows(&h, "SELECT count(*) FROM tokens"), 1);
}

#[test]
fn a_store_that_does_not_answer_gives_no_token() {
    let mut h = Host::new();
    let token = issued(&mut h, "anna", "phone");
    h.app.store.db.execute_batch("CREATE TRIGGER stop BEFORE INSERT ON sign_ins BEGIN SELECT RAISE(ABORT, 'no'); END;").unwrap();
    assert_eq!(own(&mut h, &token, "new phone").0, 500);
    assert_eq!(rows(&h, "SELECT count(*) FROM tokens"), 1, "both rows or none");
}

#[test]
fn the_operator_sees_the_device_that_took_a_token_of_its_own() {
    let mut h = Host::new();
    let old = issued(&mut h, "anna", "old phone");
    swapped(&mut h, &old, "new phone");
    let seen = h.app.store.geraete("anna").unwrap();
    let new = seen.iter().find(|(device, _, _)| device == "new phone").expect("the device stands in the list");
    assert!(new.1 == "own-token" && new.2 > 0.0, "{seen:?}");
    assert_eq!(seen.len(), 2);
}
