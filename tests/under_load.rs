// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! One caller does not hold up the others, and a stranger takes little of the
//! host. Driven without a wire; `under_load_wire.rs` runs the binary.

mod common;

use common::*;
use maer_sync::authorization::derivations;
use maer_sync::load::{read, NotRead, Pace, Places, Pot, PACE, PACE_UNPROVEN, PIECE, SIGN_IN_BODY, SMALL_BODY};
use maer_sync::signin::Offer;
use maer_sync::versuche::{adresse_aus, Entry, Versuche, DECKEL, FENSTER_S, GRENZE, PER_ADDRESS};
use maer_sync::wege::{Anfrage, Step};
use serde_json::json;
use std::time::Duration;

// ------------------------------------------------ The derivation holds nobody

#[test]
fn while_a_sign_in_is_derived_the_service_answers_others() {
    let mut h = Host::new();
    let token = h.token();
    let (mut a, mut b) = (h.session(), h.session());
    let parked = h.park(&mut a, sign_in("anna", SECRET));

    assert!(matches!(h.app.begin(Anfrage::neu("GET", "/v1/health")), Step::Done(x) if x.status == 200));
    let (status, said) = h.ask(&mut b, "PUT", "/v1/doc/stands?scope=g1", Some(&token), b"{\"a\": 1}");
    assert_eq!(status, 200, "{said}");

    let answer = h.derive(parked);
    assert_eq!(open(&mut a, &answer).0, 200);
    // The session of the sign-in goes on where it was, though another answered
    // in between.
    assert_eq!(h.ask(&mut a, "GET", "/v1/doc/stands?scope=g1", Some(&token), b"").0, 200);
}

#[test]
fn a_password_that_changes_during_the_derivation_brings_no_token() {
    let mut h = Host::new();
    let mut s = h.session();
    let parked = h.park(&mut s, sign_in("anna", SECRET));
    h.app.store.zuruecksetzen("anna").unwrap().expect("the account is there");
    let answer = h.derive(parked);
    assert_eq!(open(&mut s, &answer).0, 401);
}

#[test]
fn a_derivation_that_does_not_end_counts_as_nothing_and_frees_its_attempt() {
    let mut h = Host::new();
    let mut s = h.session();
    for _ in 0..GRENZE + 1 {
        let parked = h.park(&mut s, sign_in("anna", SECRET));
        let answer = h.app.finish(*parked, None);
        assert_eq!(open(&mut s, &answer).0, 500);
    }
    assert_eq!(h.app.versuche.anzahl(), 0, "nothing was measured, so nothing failed");
}

#[test]
fn every_refusal_costs_the_same_derivations() {
    let mut h = Host::new();
    let proof = |n: u8| Offer::Proof(vec![n; 32]);
    let secret = |s: &str| Offer::Secret(s.into());
    let cost = |h: &mut Host, owner: &str, offer: Offer| {
        let before = derivations();
        let check = h.app.store.sign_in_check(owner, "d", offer, None).unwrap();
        let done = h.app.store.sign_in_finish(check.derive()).unwrap();
        assert_eq!(done, maer_sync::store::Anmeldung::Abgewiesen);
        derivations() - before
    };
    for (what, owner, offer) in [
        ("wrong secret", "anna", secret("wrong")), ("empty secret", "anna", secret("")),
        ("a proof before the move", "anna", proof(1)), ("unknown, secret", "nobody", secret("x")),
        ("unknown, empty", "nobody", secret("")), ("unknown, proof", "nobody", proof(1)),
    ] {
        assert_eq!(cost(&mut h, owner, offer), 1, "{what}");
    }
    let change = maer_sync::signin::NewPassword { salt: vec![7; 16], rounds: 600_000, proof: vec![9; 32] };
    let check = h.app.store.sign_in_check("anna", "d", secret(SECRET), Some(change)).unwrap();
    h.app.store.sign_in_finish(check.derive()).unwrap();
    for (what, offer) in [("moved, old secret", secret(SECRET)), ("moved, empty", secret("")), ("moved, wrong proof", proof(1))] {
        assert_eq!(cost(&mut h, "anna", offer), 1, "{what}");
    }
}

// ------------------------------------------------ Attempts per address

#[test]
fn many_names_from_one_address_meet_a_limit_and_another_address_does_not() {
    let mut v = Versuche::neu();
    for n in 0..PER_ADDRESS - 1 {
        v.fehlschlag(&format!("name{n}"), "a", 0.0);
    }
    assert_eq!(v.begin("fresh", "a", 1.0), Entry::Open, "the last attempt before the limit");
    v.end("fresh", "a");
    v.fehlschlag("fresh", "a", 1.0);
    assert!(matches!(v.begin("another", "a", 2.0), Entry::Locked(s) if s > 0));
    assert_eq!(v.begin("another", "b", 2.0), Entry::Open);
    assert_eq!(v.begin("another", "a", maer_sync::versuche::FENSTER_S + 1.0), Entry::Open, "the window runs out");
}

#[test]
fn a_success_does_not_clear_the_count_of_the_address() {
    let mut v = Versuche::neu();
    for n in 0..PER_ADDRESS {
        v.fehlschlag(&format!("name{n}"), "a", 0.0);
        v.erfolg("own", "a");
    }
    assert!(matches!(v.begin("own", "a", 1.0), Entry::Locked(_)));
}

#[test]
fn attempts_under_way_count_before_they_have_failed() {
    let mut v = Versuche::neu();
    for _ in 0..GRENZE {
        assert_eq!(v.begin("anna", "a", 0.0), Entry::Open);
    }
    assert_eq!(v.begin("anna", "a", 0.0), Entry::Busy);
    assert_eq!(v.begin("bodo", "a", 0.0), Entry::Open, "another name is not held up");
    v.end("anna", "a");
    assert_eq!(v.begin("anna", "a", 0.0), Entry::Open);

    let mut v = Versuche::neu();
    for n in 0..PER_ADDRESS {
        assert_eq!(v.begin(&format!("name{n}"), "a", 0.0), Entry::Open);
    }
    assert_eq!(v.begin("one more", "a", 0.0), Entry::Busy);
    assert_eq!(v.begin("one more", "b", 0.0), Entry::Open);
}

/// The witnesses here take the limits by their names, so they would follow a
/// slip in one of them. The first three stand in `CONTRACT.md`.
#[test]
fn the_limits_are_these_numbers() {
    assert_eq!((GRENZE, PER_ADDRESS, FENSTER_S), (10, 60, 15.0 * 60.0));
    assert_eq!((DECKEL, maer_sync::wege::DEFAULT_MAX_BODY_BYTES), (10_000, 64 * 1024 * 1024));
    assert_eq!(maer_sync::authorization::EINMAL_LAENGE, 24);
}

/// A lock says the seconds that are left, and ends with its window.
#[test]
fn a_lock_says_how_long_it_lasts_and_ends_to_the_second() {
    let mut v = Versuche::neu();
    for _ in 0..GRENZE { v.fehlschlag("anna", "a", 100.0); }
    for (after, left) in [(0.0, 900), (0.5, 900), (1.0, 899), (600.0, 300), (898.5, 2), (899.5, 1)] {
        assert_eq!(v.begin("anna", "a", 100.0 + after), Entry::Locked(left), "{after} seconds later");
    }
    assert_eq!(v.begin("anna", "a", 100.0 + FENSTER_S), Entry::Open, "at its end");
}

/// A failed attempt at the end of a window is the first of the next one.
#[test]
fn a_new_window_begins_with_the_attempt_that_opened_it() {
    let mut v = Versuche::neu();
    for _ in 0..GRENZE - 1 { v.fehlschlag("anna", "a", 0.0); }
    for n in 0..GRENZE {
        assert_eq!(v.gesperrt("anna", "a", FENSTER_S), None, "after {n} of the new window");
        v.fehlschlag("anna", "a", FENSTER_S);
    }
    assert_eq!(v.gesperrt("anna", "a", FENSTER_S), Some(900));
}

/// Each attempt that ends makes room for one, and when all have ended nothing
/// is kept of them: a name somebody made up would otherwise stay for good.
#[test]
fn an_attempt_that_ends_frees_one_place_and_leaves_nothing_behind() {
    let name = |of_address: bool, n: u32| if of_address { format!("name{n}") } else { "anna".into() };
    for (of_address, limit) in [(false, GRENZE), (true, PER_ADDRESS)] {
        let mut v = Versuche::neu();
        for n in 0..limit { assert_eq!(v.begin(&name(of_address, n), "a", 0.0), Entry::Open); }
        for n in 0..limit {
            v.end(&name(of_address, n), "a");
            assert_eq!(v.begin(&name(of_address, n), "a", 0.0), Entry::Open, "one place came free");
            assert_eq!(v.begin(&name(of_address, limit), "a", 0.0), Entry::Busy, "and only one");
        }
        for ended in 1..=limit {
            v.end(&name(of_address, ended - 1), "a");
            if ended == limit / 2 || ended == limit - 1 {
                for n in 0..ended { assert_eq!(v.begin(&name(of_address, n), "a", 0.0), Entry::Open, "{n} of {ended}"); }
                assert_eq!(v.begin(&name(of_address, limit), "a", 0.0), Entry::Busy);
                for n in 0..ended { v.end(&name(of_address, n), "a"); }
            }
        }
        assert_eq!(format!("{v:?}"), format!("{:?}", Versuche::neu()));
    }
}

/// Names and addresses each have their cap, also when no window has run out.
/// The oldest half goes at once, so not every attempt after it has to sort.
#[test]
fn names_and_addresses_that_only_grow_meet_their_cap() {
    let held = |v: &Versuche| {
        let all = format!("{v:?}");
        let addresses = all.split_once("addresses: ").unwrap().1.split_once("under_way: ").unwrap().0;
        (v.anzahl(), addresses.matches("Stand").count())
    };
    let (mut names, mut addresses) = (Versuche::neu(), Versuche::neu());
    for n in 0..DECKEL {
        names.fehlschlag(&format!("n{n}"), "a", 0.0);
        addresses.fehlschlag("anna", &format!("a{n}"), 0.0);
    }
    assert_eq!((held(&names), held(&addresses)), ((DECKEL, 1), (DECKEL, DECKEL)));
    names.fehlschlag("one more", "a", 0.0);
    addresses.fehlschlag("anna", "one more", 0.0);
    assert_eq!((held(&names), held(&addresses)), ((DECKEL / 2 + 1, 1), (DECKEL / 2 + 1, DECKEL / 2 + 1)));
    // Those whose window ends now go first, and then nobody else has to.
    let mut over = Versuche::neu();
    for n in 0..DECKEL { over.fehlschlag(&format!("n{n}"), "a", 0.0); }
    over.fehlschlag("one more", "a", FENSTER_S);
    assert_eq!(over.anzahl(), 1);
}

#[test]
fn a_peer_that_is_no_address_is_not_believed() {
    let trusted = ["127.0.0.1".parse().unwrap()];
    assert_eq!(adresse_aus(Some("127.0.0.1:1"), Some("198.51.100.1"), &trusted), "198.51.100.1", "or this measures nothing");
    assert_eq!(adresse_aus(Some("somebody"), Some("198.51.100.1"), &trusted), "somebody");
    assert_eq!(adresse_aus(None, Some("198.51.100.1"), &trusted), "-");
}

/// What cannot be read is no attempt: it says what its own path wants, and
/// however often it comes, the account behind it can still sign in. While a
/// caller is held back it is told so, whatever else is wrong.
#[test]
fn a_request_nobody_can_read_counts_nothing_and_a_lock_comes_first() {
    let mut h = Host::new();
    let mut s = h.session();
    let of = |path: &str| if path == "/v1/token" { "this path wants an owner and a proof" }
                          else { "this path wants an owner, the current credential and the new one" };
    let new = json!({ "proof": maer_sync::wege::base64(&[1; 32]), "salt": maer_sync::wege::base64(&[2; 16]), "kdf": "pbkdf2-hmac-sha256", "rounds": 600_000 });
    for (path, body) in [("/v1/token", json!({ "owner": "anna" })), ("/v1/password", json!({ "owner": "anna", "current": {}, "new": new })),
                         ("/v1/token", json!({ "secret": SECRET })), ("/v1/password", json!({ "current": { "secret": SECRET }, "new": new })),
                         ("/v1/token", json!("")), ("/v1/password", json!(""))] {
        for _ in 0..=GRENZE {
            let said = h.ask(&mut s, "POST", path, None, body.to_string().as_bytes());
            assert_eq!(said, (400, json!({ "reason": of(path) })), "{path} {body}");
        }
    }
    assert!(matches!(h.step(&mut s, "POST", "/v1/token", None, sign_in("anna", SECRET).to_string().as_bytes()), Step::Derive(_)));

    let now = (h.app.uhr)();
    let address = adresse_aus(Some(HERE), None, &[]);
    for _ in 0..GRENZE { h.app.versuche.fehlschlag("anna", &address, now); }
    for (path, body) in [("/v1/token", json!({ "owner": "anna" })), ("/v1/password", json!({ "owner": "anna", "new": {} }))] {
        assert_eq!(h.ask(&mut s, "POST", path, None, body.to_string().as_bytes()).0, 429, "{path}");
    }
}

#[test]
fn ten_devices_of_a_household_sign_in_from_one_address() {
    let mut h = Host::new();
    let address = adresse_aus(Some(HERE), None, &[]);
    for n in 0..50 {
        h.app.versuche.fehlschlag(&format!("stranger{n}"), &address, 0.0);
    }
    let mut sessions: Vec<Session> = (0..10).map(|_| h.session()).collect();
    let parked: Vec<_> = sessions.iter_mut().map(|s| h.park(s, sign_in("anna", SECRET))).collect();
    for (s, p) in sessions.iter_mut().zip(parked) {
        let answer = h.derive(p);
        assert_eq!(open(s, &answer).0, 200);
    }
}

#[test]
fn one_ipv6_address_is_one_address_whatever_its_port() {
    let of = |port: u16| {
        let peer = std::net::SocketAddr::new("2001:db8::1".parse().unwrap(), port).to_string();
        adresse_aus(Some(&peer), None, &[])
    };
    assert_eq!(of(40000), "2001:db8::1");
    assert_eq!(of(40000), of(40001));
}

// ------------------------------------------------ What proves who asks

#[test]
fn only_an_accepted_token_or_sign_in_proves_a_session() {
    let mut h = Host::new();
    let token = h.token();
    let mut s = h.session();
    for (method, target, token, body) in [
        ("POST", "/v1/token", None, "{}"), ("POST", "/v1/password", None, "{}"),
        ("GET", "/v1/health", Some("made up"), ""), ("GET", "/v1/doc/stands", Some("made up"), ""),
        ("GET", "/v1/nowhere", Some("made up"), ""), ("GET", "/v1/salt?owner=anna", Some("made up"), ""),
        ("POST", "/v1/token", Some("made up"), "{\"owner\": \"anna\", \"secret\": \"wrong\"}"),
    ] {
        h.ask(&mut s, method, target, token, body.as_bytes());
        assert!(!h.app.sessions.is_proven(&s.name), "{method} {target}");
    }
    h.ask(&mut s, "GET", "/v1/doc/stands", Some(&token), b"");
    assert!(h.app.sessions.is_proven(&s.name), "a token that is taken does, also for a document that is not there");

    let mut s = h.session();
    h.ask(&mut s, "POST", "/v1/token", None, sign_in("anna", SECRET).to_string().as_bytes());
    assert!(h.app.sessions.is_proven(&s.name));
}

// ------------------------------------------------ Bodies

#[test]
fn a_sign_in_has_a_small_limit_of_its_own() {
    let mut h = Host::new();
    let mut s = h.session();
    let mut fill = |h: &mut Host, size: usize| {
        let bare = json!({ "owner": "nobody", "secret": "x", "fill": "" }).to_string().len();
        let body = json!({ "owner": "nobody", "secret": "x", "fill": "a".repeat(size - bare) }).to_string();
        assert_eq!(body.len(), size);
        h.ask(&mut s, "POST", "/v1/token", None, body.as_bytes()).0
    };
    assert_eq!(fill(&mut h, SIGN_IN_BODY), 401, "read and refused for what it says");
    assert_eq!(fill(&mut h, SIGN_IN_BODY + 1), 413);
}

#[test]
fn what_a_request_may_bring_depends_on_who_asks() {
    let mut h = Host::new();
    let token = h.token();
    let mut s = h.session();
    let max = h.app.max_body_bytes;
    let may = |h: &mut Host, method: &str, path: &str, k: &str, v: &str| {
        let a = h.app.allowance(method, path, &[(k.to_string(), v.to_string())].into());
        (a.limit, a.proven)
    };
    assert_eq!(may(&mut h, "POST", "/v1/session", "x", ""), (SMALL_BODY, false), "a handshake");
    assert_eq!(may(&mut h, "POST", "/v2/session", "x", ""), (SMALL_BODY, false), "a hybrid handshake");
    assert_eq!(may(&mut h, "POST", "/v1/token", "x", ""), (SMALL_BODY, false));
    assert_eq!(may(&mut h, "GET", "/v1/doc/stands", "x", ""), (SMALL_BODY, false));
    assert_eq!(may(&mut h, "POST", "/v1/session", "x-maer-session", &s.name), (max, false), "a fresh session may begin with a document");
    assert_eq!(may(&mut h, "PUT", "/v1/doc/stands", "authorization", "Bearer made up"), (max, false));
    assert_eq!(may(&mut h, "PUT", "/v1/doc/stands", "authorization", &format!("Bearer {token}")), (max, true));
    h.ask(&mut s, "GET", "/v1/doc/stands", Some(&token), b"");
    assert_eq!(may(&mut h, "POST", "/v1/session", "x-maer-session", &s.name), (max, true));
}

/// A body the witness feeds piece by piece.
struct Fed(tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>);

impl hyper::body::Body for Fed {
    type Data = hyper::body::Bytes;
    type Error = std::io::Error;
    fn poll_frame(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>)
        -> std::task::Poll<Option<Result<hyper::body::Frame<Self::Data>, Self::Error>>>
    {
        self.0.poll_recv(cx).map(|d| d.map(|d| Ok(hyper::body::Frame::data(d.into()))))
    }
}

type Feeder = tokio::sync::mpsc::UnboundedSender<Vec<u8>>;
type Reading = tokio::task::JoinHandle<Result<maer_sync::load::Read, NotRead>>;

const LONG: Pace = Pace { window: Duration::from_secs(600), least: 1, whole: None };

fn reading(limit: usize, announced: Option<usize>, pot: &Pot, pace: Pace) -> (Feeder, Reading) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let pot = pot.clone();
    (tx, tokio::spawn(async move { read(Fed(rx), limit, announced, &pot, pace).await }))
}

/// Runs a witness on a clock that stands still while anything works, and moves
/// to the next end of a wait when nothing does. So a busy host changes nothing,
/// and what waits for something that never comes ends red at once.
fn block<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().enable_time().start_paused(true).build().unwrap()
        .block_on(async { tokio::time::timeout(Duration::from_secs(3600), f).await })
        .expect("the witness waits for something that does not come")
}

/// Until the pot shows this, or the witness fails. No fixed wait.
async fn until_free(pot: &Pot, bytes: usize) {
    for _ in 0..10_000 {
        if pot.free() == bytes { return; }
        tokio::task::yield_now().await;
    }
    panic!("the pot holds {}, expected {bytes}", pot.free());
}

#[test]
fn a_body_above_the_limit_is_refused_while_it_is_read() {
    block(async {
        let pot = Pot::of(64 * PIECE);
        let (_tx, r) = reading(100, Some(101), &pot, LONG);
        assert_eq!(r.await.unwrap().unwrap_err(), NotRead::TooLarge, "announced: nothing is read at all");
        let (tx, r) = reading(100, None, &pot, LONG);
        tx.send(vec![0; 60]).unwrap();
        tx.send(vec![0; 41]).unwrap();
        assert_eq!(r.await.unwrap().unwrap_err(), NotRead::TooLarge, "the feeder is still open");
        let (tx, r) = reading(100, Some(100), &pot, LONG);
        tx.send(vec![0; 100]).unwrap();
        drop(tx);
        assert_eq!(r.await.unwrap().unwrap().bytes.len(), 100, "the limit itself fits");
        let (tx, r) = reading(100, Some(100), &pot, LONG);
        tx.send(vec![0; 99]).unwrap();
        drop(tx);
        assert_eq!(r.await.unwrap().unwrap_err(), NotRead::Incomplete);
    });
}

#[test]
fn two_large_bodies_do_not_fit_at_once_and_the_pot_fills_again() {
    block(async {
        let pot = Pot::of(64 * PIECE);
        let whole = 64 * PIECE;
        let (a, first) = reading(whole, None, &pot, LONG);
        a.send(vec![0; 41 * PIECE]).unwrap();
        until_free(&pot, 24 * PIECE).await;

        let (b, second) = reading(whole, None, &pot, LONG);
        b.send(vec![0; 40 * PIECE]).unwrap();
        assert_eq!(second.await.unwrap().unwrap_err(), NotRead::Busy);

        let (c, small) = reading(whole, None, &pot, LONG);
        c.send(vec![0; PIECE]).unwrap();
        drop(c);
        assert!(small.await.unwrap().unwrap().share.is_none(), "the first piece is free");

        drop(a);
        let done = first.await.unwrap().unwrap();
        assert_eq!(pot.free(), 24 * PIECE, "it holds its share while it is worked on");
        drop(done);
        assert_eq!(pot.free(), whole);

        // One of the largest size fits, and a caller that leaves gives back.
        let (d, large) = reading(whole, None, &pot, LONG);
        d.send(vec![0; whole]).unwrap();
        until_free(&pot, PIECE).await;
        large.abort();
        let _ = large.await;
        assert_eq!(pot.free(), whole);
    });
}

#[test]
fn a_host_that_takes_larger_documents_has_a_pot_for_them() {
    let usual = Pot::for_bodies(1).free();
    assert_eq!(usual, maer_sync::load::POT_BYTES);
    assert!(Pot::for_bodies(usual * 2 + 1).free() > usual * 2);
}

#[test]
fn announcing_a_length_takes_nothing_from_the_pot() {
    block(async {
        let pot = Pot::of(64 * PIECE);
        let (tx, r) = reading(64 * PIECE, Some(64 * PIECE), &pot, LONG);
        tx.send(vec![0; 1]).unwrap();
        for _ in 0..100 { tokio::task::yield_now().await; }
        assert_eq!(pot.free(), 64 * PIECE);
        r.abort();
    });
}

#[test]
fn a_body_that_stands_still_ends_and_a_slow_steady_one_gets_through() {
    block(async {
        let pot = Pot::of(64 * PIECE);
        let begin = tokio::time::Instant::now();
        let (tx, still) = reading(1 << 20, Some(1 << 20), &pot, PACE);
        tx.send(vec![0; PACE.least - 1]).unwrap();
        assert_eq!(still.await.unwrap().unwrap_err(), NotRead::Incomplete);
        assert_eq!(begin.elapsed().as_secs(), PACE.window.as_secs(), "at the end of its first window");

        // The least that is asked for, once in each window, for many of them.
        let begin = tokio::time::Instant::now();
        let (tx, steady) = reading(1 << 20, Some(20 * PACE.least), &pot, PACE);
        for _ in 0..20 {
            tokio::time::sleep(PACE.window - Duration::from_secs(1)).await;
            tx.send(vec![0; PACE.least]).unwrap();
        }
        drop(tx);
        assert_eq!(steady.await.unwrap().unwrap().bytes.len(), 20 * PACE.least);
        assert!(begin.elapsed() > PACE.window * 10, "it took many windows, or this measures nothing");
    });
}

#[test]
fn a_steady_body_ends_where_the_whole_has_an_end_and_only_there() {
    const EVERY: Duration = Duration::from_secs(10);
    block(async {
        let pot = Pot::of(256 * PIECE);
        let whole = PACE_UNPROVEN.whole.expect("a stranger has an end");
        let pieces = 2 * (whole.as_secs() / EVERY.as_secs()) as usize;
        // Twice as long as a stranger may take, and never too slow.
        let send = |tx: Feeder| async move {
            for _ in 0..pieces {
                if tx.send(vec![0; PIECE]).is_err() { return; }
                tokio::time::sleep(EVERY).await;
            }
        };
        let begin = tokio::time::Instant::now();
        let (tx, stranger) = reading(256 * PIECE, None, &pot, PACE_UNPROVEN);
        send(tx).await;
        assert_eq!(stranger.await.unwrap().unwrap_err(), NotRead::Incomplete);
        assert!(begin.elapsed() >= whole && begin.elapsed() <= whole + EVERY, "ended after {:?}", begin.elapsed());
        assert_eq!(pot.free(), 256 * PIECE, "what it held is free again");
        let (tx, signed_in) = reading(256 * PIECE, None, &pot, PACE);
        send(tx).await;
        assert_eq!(signed_in.await.unwrap().unwrap().bytes.len(), pieces * PIECE);
    });
}

#[test]
fn only_strangers_have_an_end_for_the_whole_body() {
    let of = |proven| maer_sync::wege::Allowance { limit: 1, proven, kept: true }.pace();
    assert!(of(false).whole.is_some_and(|w| w <= Duration::from_secs(600)));
    assert!(of(true).whole.is_none());
}

#[test]
fn places_are_counted_per_address_and_together_and_come_back() {
    let p = Places::of(4, 2);
    let a1 = p.take(Some("a")).unwrap();
    let _a2 = p.take(Some("a")).unwrap();
    assert!(p.take(Some("a")).is_none());
    let _b = p.take(Some("b")).unwrap();
    let c = p.take(None).unwrap();
    assert!(p.take(Some("c")).is_none(), "all places are taken");
    drop(c);
    drop(a1);
    let _a3 = p.take(Some("a")).expect("the place came back");
}

#[test]
fn a_handshake_that_is_too_large_is_refused_without_a_wire_too() {
    let mut h = Host::new();
    assert_eq!(h.app.http(&outer(&vec![0; SMALL_BODY + 1], None)).status, 413);
    assert_eq!(h.app.http(&outer(&vec![0; SMALL_BODY], None)).status, 400, "read, and not a handshake");
}
