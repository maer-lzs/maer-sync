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
