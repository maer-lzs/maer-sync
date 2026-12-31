// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Who hears an announcement: every open listener for as long as its token
//! holds, and nobody after that.

mod common;

use common::*;
use maer_sync::horcher::{Horcher, Tat, Wort, NICHT_BERECHTIGT, SITZUNG_ZU_ENDE};
use maer_sync::sessions::Limits;
use maer_sync::sitzungsladen::SessionStore;
use maer_sync::wege::{base64, Ansage};
use serde_json::json;
use std::sync::{Arc, Mutex};

const HOUR: f64 = 3600.0;

fn news(owner: &str) -> Ansage { Ansage { owner: owner.into(), text: "{\"kind\":\"stands\"}".into() } }

/// A host whose sessions run on a clock the witness sets.
fn with_clock(limits: Limits) -> (Host, Arc<Mutex<f64>>) {
    let mut h = Host::new();
    let clock = Arc::new(Mutex::new(0.0));
    let read = Arc::clone(&clock);
    h.app.sessions = SessionStore::mit(limits, Box::new(move || *read.lock().unwrap()));
    (h, clock)
}

fn sealed(h: &mut Host, token: &str) -> (Horcher, Session) {
    let (mut l, mut s) = h.sealed_listener();
    let first = h.first_line(&mut s, Some(token));
    assert_eq!(h.app.horcher_wort(&mut l, Wort::Bytes(first)), []);
    assert!(l.ist_offen());
    (l, s)
}

/// The one announcement for this owner, opened by the listener's session.
fn hears(h: &mut Host, s: &mut Session) {
    let out = h.app.zustellen(&news("anna"));
    let [(_, Tat::SendeBytes(b))] = out.as_slice() else { panic!("not delivered: {out:?}") };
    assert_eq!(s.receive.decrypt_with_ad(b"", b).unwrap(), news("anna").text.as_bytes());
}

#[test]
fn a_quiet_listener_hears_the_next_announcement_however_long_it_waited() {
    let (mut h, clock) = with_clock(Limits::default());
    let token = h.token();
    let (mut l, mut s) = sealed(&mut h, &token);
    for at in [3.0 * HOUR, 9.0 * HOUR, 23.0 * HOUR] {
        *clock.lock().unwrap() = at;
        hears(&mut h, &mut s);
    }
    *clock.lock().unwrap() = 25.0 * HOUR;
    assert_eq!(h.app.zustellen(&news("anna")), [(l.id.clone(), Tat::Schliessen(SITZUNG_ZU_ENDE))], "a day is the end in any case");
    assert!(h.app.zustellen(&news("anna")).is_empty(), "said once");
    h.app.horcher_austragen(&mut l);
}

#[test]
fn a_session_nobody_listens_in_any_more_ends_after_its_hour() {
    let (mut h, clock) = with_clock(Limits::default());
    let token = h.token();
    let (mut l, s) = sealed(&mut h, &token);
    *clock.lock().unwrap() = 5.0 * HOUR;
    h.app.horcher_wort(&mut l, Wort::Getrennt);
    h.app.horcher_austragen(&mut l); // the transport cleans up a second time
    assert!(h.app.sessions.is_live(&s.name));
    *clock.lock().unwrap() = 6.0 * HOUR + 1.0;
    assert!(!h.app.sessions.is_live(&s.name));
}

#[test]
fn a_full_house_does_not_push_out_a_session_somebody_listens_in() {
    let (mut h, clock) = with_clock(Limits { capacity: 2, ..Limits::default() });
    let token = h.token();
    let (_l, mut s) = sealed(&mut h, &token);
    *clock.lock().unwrap() = 60.0;
    let mut later = h.session();
    assert_eq!(h.ask(&mut later, "GET", "/v1/docs/stands", Some(&token), b"").0, 200);
    *clock.lock().unwrap() = 120.0;
    h.session();
    assert!(!h.app.sessions.is_live(&later.name), "one had to go");
    hears(&mut h, &mut s);
}

fn change_password(h: &mut Host) -> String {
    let mut s = h.session();
    let body = json!({ "owner": "anna", "current": { "secret": SECRET },
        "new": { "proof": base64(&[1; 32]), "salt": base64(&[2; 16]), "kdf": "pbkdf2-hmac-sha256", "rounds": 600_000 } });
    let (status, said) = h.ask(&mut s, "POST", "/v1/password", None, body.to_string().as_bytes());
    assert_eq!(status, 200);
    said["token"].as_str().unwrap().to_string()
}

#[test]
fn a_listener_whose_token_is_withdrawn_hears_nothing_more() {
    // The last three happen in another process, as an operator does them.
    let ways: [(&str, fn(&mut Host, &str)); 4] = [
        ("a change of password", |h, _| { change_password(h); }),
        ("a reset", |h, _| { h.beside().zuruecksetzen("anna").unwrap().unwrap(); }),
        ("the account removed", |h, _| { h.beside().remove_account("anna").unwrap(); }),
        ("one token taken back", |h, t| h.beside().revoke_token(&maer_sync::authorization::token_digest(t))),
    ];
    for (what, withdraw) in ways {
        let mut h = Host::new();
        h.app.store.create_account("bodo", SECRET).unwrap();
        let token = h.token();
        let other = h.app.store.issue_token("bodo", SECRET, "d").unwrap().unwrap();
        let (mut clear, _) = h.listener(&token);
        let (_sealed, _s) = sealed(&mut h, &token);
        let (_bodo, _) = h.listener(&other);
        assert_eq!(h.app.zustellen(&news("anna")).len(), 2, "both hear it before");

        withdraw(&mut h, &token);
        let out = h.app.zustellen(&news("anna"));
        assert_eq!(out.len(), 2, "{what}: {out:?}");
        for (_, tat) in &out { assert_eq!(*tat, Tat::Schliessen(NICHT_BERECHTIGT), "{what}"); }
        assert!(h.app.zustellen(&news("anna")).is_empty(), "{what}: off the list");
        assert_eq!(h.app.zustellen(&news("bodo")).len(), 1, "{what}: nobody else is touched");
        h.app.horcher_austragen(&mut clear);
    }
}

#[test]
fn the_device_that_changed_the_password_listens_with_its_new_token() {
    let mut h = Host::new();
    let old = h.token();
    let (_gone, _) = h.listener(&old);
    let new = change_password(&mut h);
    let (l, _) = h.listener(&new);
    let out = h.app.zustellen(&news("anna"));
    assert_eq!(out.iter().find(|(id, _)| *id == l.id).unwrap().1, Tat::SendeText(news("anna").text));
}

#[test]
fn a_sealed_listener_needs_a_token_that_holds_not_just_any_header() {
    let mut h = Host::new();
    let token = h.token();
    h.app.store.revoke_token(&maer_sync::authorization::token_digest(&token));
    for bad in [None, Some("made up"), Some(token.as_str()), Some("")] {
        let (mut l, mut s) = h.sealed_listener();
        let first = h.first_line(&mut s, bad);
        assert_eq!(h.app.horcher_wort(&mut l, Wort::Bytes(first)), [Tat::Schliessen(NICHT_BERECHTIGT)], "{bad:?}");
        assert_eq!(h.app.listeners.owners(), 0, "{bad:?}: nobody is on the list");
        assert!(!h.app.sessions.is_proven(&s.name), "{bad:?}");
    }
}

/// Every limit in time is only as good as the clock it is given.
#[test]
fn a_service_nobody_gave_a_clock_reads_the_one_of_the_host() {
    let h = Host::new();
    let before = maer_sync::clock::seconds();
    let read = [(h.app.uhr)(), (h.app.sessions.uhr)()];
    let after = maer_sync::clock::seconds();
    for t in read { assert!((before..=after).contains(&t), "{before} {t} {after}"); }
    let l = &h.app.sessions.limits;
    assert_eq!((l.idle_seconds, l.unproven_idle_seconds, l.max_age_seconds, l.capacity), (3600.0, 60.0, 86400.0, 4096));
}

// What is left of an account that an operator removed while the service runs.

thread_local! {
    /// The operator in another process, in the middle of a removal.
    static REMOVING: std::cell::RefCell<Option<maer_sync::store::Store>> = const { std::cell::RefCell::new(None) };
}

#[test]
fn a_write_that_waited_for_the_removal_leaves_nothing_under_the_name() {
    let mut h = Host::new();
    let token = h.token();
    let operator = h.beside();
    operator.db.execute_batch("BEGIN IMMEDIATE; DELETE FROM accounts WHERE owner='anna'").unwrap();
    REMOVING.with(|r| *r.borrow_mut() = Some(operator));
    // The request has shown its token when it meets the lock, and the removal
    // comes to its end while it waits.
    h.app.store.db.busy_handler(Some(|_| REMOVING.with(|r| match r.borrow_mut().take() {
        Some(o) => { o.db.execute_batch("COMMIT").unwrap(); true }
        None => false,
    }))).unwrap();
    let a = h.plain("PUT", "/v1/doc/stands", "", &token, b"{}");
    assert!(REMOVING.with(|r| r.borrow().is_none()), "the write waited for the removal");
    assert_eq!(a.status, 401);
    assert!(a.ansagen.is_empty());
    assert!(h.lines().1.iter().any(|l| l.contains("unauthorized")));
    assert!(!h.app.store.knows("anna").unwrap(), "a later account of this name would find it");
}

#[test]
fn an_answer_that_was_begun_before_the_removal_shows_nothing_of_the_next_account() {
    let mut h = Host::new();
    let token = h.token();
    let mut ask = maer_sync::wege::Anfrage::neu("GET", "/v1/doc/stands");
    ask.headers.insert("authorization".into(), format!("Bearer {token}"));
    let mut operator = h.beside();
    let a = h.app.for_token(&ask, |app, owner, _| {
        operator.remove_account("anna").unwrap();
        operator.create_account("anna", "another secret").unwrap();
        assert!(operator.write("anna", "stands", b"\"of the next\"", 1, "", None, false).unwrap().0.accepted());
        let mut found = maer_sync::wege::Antwort { status: 200, headers: vec![], body: vec![], ansagen: vec![], closes: vec![], proves: false, share: None };
        found.body = app.store.current(&owner, "stands", "").unwrap().unwrap().body;
        found
    });
    assert_eq!(a.status, 401);
    assert!(!String::from_utf8_lossy(&a.body).contains("of the next"));
}

#[test]
fn a_write_that_was_taken_stands_when_the_account_goes_right_after_it() {
    let mut h = Host::new();
    let token = h.token();
    let mut ask = maer_sync::wege::Anfrage::neu("PUT", "/v1/doc/stands");
    ask.headers.insert("authorization".into(), format!("Bearer {token}"));
    let mut operator = h.beside();
    let a = h.app.for_token(&ask, |app, owner, digest| {
        assert!(app.store.write_with_token(digest, &owner, "stands", b"{}", 1, "", None, false).unwrap().unwrap().0.accepted());
        assert_eq!(operator.remove_account("anna").unwrap(), (1, 1));
        maer_sync::wege::Antwort { status: 200, headers: vec![], body: vec![], ansagen: vec![news("anna")], closes: vec![], proves: false, share: None }
    });
    assert_eq!((a.status, a.proves), (200, true));
    assert_eq!(h.plain("GET", "/v1/doc/stands", "", &token, b"").status, 401);
}

/// Time goes on while a first line is worked on. Wherever the end of the
/// session falls, a listener that is let in has a session that goes on.
#[test]
fn a_session_that_ends_during_the_first_line_lets_nobody_in() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let mut h = Host::new();
    let token = h.token();
    let mut ended = [0, 0];
    for readings in 0..8 {
        let left = Arc::new(AtomicU32::new(u32::MAX));
        let clock = Arc::clone(&left);
        // So many readings from now the hour is over that ends a session.
        h.app.sessions = SessionStore::mit(Limits::default(), Box::new(move || {
            match clock.load(Ordering::SeqCst) {
                u32::MAX => 0.0,
                0 => HOUR,
                n => { clock.store(n - 1, Ordering::SeqCst); 0.0 }
            }
        }));
        let (mut l, mut s) = h.sealed_listener();
        let first = h.first_line(&mut s, Some(&token));
        left.store(readings, Ordering::SeqCst);
        let out = h.app.horcher_wort(&mut l, Wort::Bytes(first));
        ended[l.ist_offen() as usize] += 1;
        if l.ist_offen() {
            assert_eq!(out, [], "{readings}");
            assert!(h.app.sessions.is_live(&s.name), "{readings}: let in without a session");
        } else {
            assert_eq!(out, [Tat::Schliessen(SITZUNG_ZU_ENDE)], "{readings}");
            assert_eq!(h.app.listeners.owners(), 0, "{readings}");
        }
        h.app.horcher_austragen(&mut l);
    }
    assert!(ended[0] >= 2 && ended[1] >= 1, "both happen, or this measures nothing: {ended:?}");
}

/// The path is asked first: a session opens no other one, and what is no frame
/// leaves its line.
#[test]
fn a_session_does_not_make_a_socket_of_another_path() {
    let mut h = Host::new();
    let s = h.session();
    let headers = [("x-maer-session".to_string(), s.name.clone())].into();
    assert_eq!(h.app.horcher_oeffnen("/v1/other", &headers, Some(HERE)).1, [Tat::Schliessen(maer_sync::horcher::NICHT_DER_WEG)]);
    let (mut l, mut s) = h.sealed_listener();
    let nonsense = s.send.encrypt_with_ad(b"", b"no frame").unwrap();
    h.lines();
    assert_eq!(h.app.horcher_wort(&mut l, Wort::Bytes(nonsense)), [Tat::Schliessen(maer_sync::horcher::KEIN_RAHMEN)]);
    assert_eq!(h.lines().1, [format!("sealed socket refused from={HERE}")]);
}
