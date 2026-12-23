// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! A session is carried on `/v1/session` and on `/v2/session` alike, whichever
//! of the two it began on: every promise about an envelope holds on both. The
//! recorded cases of the tunnel run over both in `wege.rs`, the limits of a
//! body in `transport.rs`.

mod common;

use common::{sign_in, Host, Session, SECRET};
use maer_sync::load::SMALL_BODY;
use maer_sync::wege::{base64, Anfrage, Step};
use serde_json::json;

/// Begun on one way and carried on the other, and on its own.
const WAYS: [(&str, &str); 4] = [("/v1/session", "/v1/session"), ("/v2/session", "/v2/session"),
                                 ("/v1/session", "/v2/session"), ("/v2/session", "/v1/session")];

fn over(began: &'static str, carried: &'static str) -> (Host, Session) {
    let mut h = Host::new();
    h.way = began;
    let s = h.session();
    h.way = carried;
    h.lines();
    (h, s)
}

/// What is derived while the service is held stops everybody. The answer alone
/// does not show it: it is the same one, only everyone waited for it.
#[test]
fn a_sign_in_and_a_change_of_password_are_parked_on_both_ways() {
    let new = json!({ "proof": base64(&[1; 32]), "salt": base64(&[2; 16]), "kdf": "pbkdf2-hmac-sha256", "rounds": 600_000 });
    let change = json!({ "owner": "anna", "device": "d", "current": { "secret": SECRET }, "new": new });
    for (began, carried) in WAYS {
        let (mut h, mut s) = over(began, carried);
        for (target, body) in [("/v1/token", sign_in("anna", SECRET)), ("/v1/password", change.clone())] {
            let at = format!("{target}, begun on {began}, carried on {carried}");
            let Step::Derive(parked) = h.step(&mut s, "POST", target, None, body.to_string().as_bytes())
                else { panic!("{at}: derived while everybody waits") };
            assert!(matches!(h.app.begin(Anfrage::neu("GET", "/v1/health")), Step::Done(a) if a.status == 200), "{at}");
            h.lines();
            let answer = h.derive(parked);
            assert_eq!(common::open(&mut s, &answer).0, 200, "{at}");
            let (access, _) = h.lines();
            let [line] = access.as_slice() else { panic!("{at}: {access:?}") };
            assert!(line.contains(&format!(" inner=true method=POST path={target} ")), "{at}: {line}");
        }
    }
}

/// The envelope is silent when it carried something, and has its own line when
/// it did not. Its refusal travels unsealed.
#[test]
fn an_envelope_has_a_line_only_when_it_fails_and_says_the_same_on_both_ways() {
    for (began, carried) in WAYS {
        let (mut h, mut s) = over(began, carried);
        assert_eq!(h.ask(&mut s, "GET", "/v1/health", None, b"").0, 200);
        let (access, _) = h.lines();
        let [line] = access.as_slice() else { panic!("{carried}: {access:?}") };
        assert!(line.contains(" inner=true method=GET path=/v1/health "), "{carried}: {line}");

        let mut said = vec![];
        for inside in ["/v1/session", "/v2/session", "/v2/key"] {
            said.push(h.ask(&mut s, "POST", inside, None, b""));
        }
        let nonsense = s.send.encrypt_with_ad(b"", b"no frame").unwrap();
        let too_large = vec![0; h.app.max_body_bytes + 1];
        for (name, sealed) in [(s.name.as_str(), &nonsense[..]), (&s.name, b"no seal"), ("nobody", b"x"), (&s.name, &too_large)] {
            let Step::Done(a) = h.app.begin(common::outer_on(carried, sealed, Some(name))) else { panic!("{carried}: parked") };
            said.push((a.status, a.als_json().expect("unsealed")));
        }
        let nested = (400, json!({ "reason": "this path is not answered inside a session" }));
        assert_eq!(said, [nested.clone(), nested.clone(), nested,
            (400, json!({ "reason": "this is not a request" })), (400, json!({ "reason": "this is not a sealed message" })),
            (410, json!({ "reason": "this session has ended" })), (413, json!({ "reason": "a handshake is not this large" }))],
            "begun on {began}, carried on {carried}");
        let (access, other) = h.lines();
        assert_eq!(other, [format!("sealed message refused from={}", common::HERE)], "{carried}: noise under a name is said");
        assert_eq!(access.len(), said.len(), "{access:?}");
        for (line, (status, _)) in access.iter().zip(&said) {
            assert!(line.contains(&format!(" session=- inner=false method=POST path={carried} scope=- status={status} ")), "{line}");
        }
        assert_eq!(h.ask(&mut s, "GET", "/v1/health", None, b"").0, 200, "{carried}: none of it cost the session anything");

        let mut get = common::outer_on(carried, b"", Some(&s.name));
        get.method = "GET".into();
        assert!(matches!(h.app.begin(get), Step::Done(a) if a.status == 405), "{carried}");
    }
}

#[test]
fn what_an_envelope_may_bring_is_the_same_on_both_ways() {
    for (began, carried) in WAYS {
        let (mut h, mut s) = over(began, carried);
        let token = h.token();
        let max = h.app.max_body_bytes;
        let may = |h: &mut Host, session: Option<&str>| {
            let a = h.app.allowance("POST", carried, &common::outer_on(carried, b"", session).headers);
            (a.limit, a.proven)
        };
        assert_eq!(may(&mut h, None), (SMALL_BODY, false), "{carried}: a handshake");
        assert_eq!(may(&mut h, Some(&s.name)), (max, false), "{carried}: a fresh session may begin with a document");
        assert_eq!(may(&mut h, Some("nobody")), (max, false), "{carried}: a name nobody has shows nobody");
        assert_eq!(h.ask(&mut s, "GET", "/v1/docs/stands", Some(&token), b"").0, 200);
        assert_eq!(may(&mut h, Some(&s.name)), (max, true), "{carried}: a token was taken in it");
    }
}

/// The attempts of an envelope count for where it came from, on both ways as
/// for one caller: whoever is held back on one does not go on over the other.
#[test]
fn attempts_on_one_way_count_on_the_other() {
    let (mut h, mut s) = over("/v2/session", "/v2/session");
    let mut wrong = |h: &mut Host| h.ask(&mut s, "POST", "/v1/token", None, sign_in("anna", "wrong").to_string().as_bytes()).0;
    for n in 0..maer_sync::versuche::GRENZE {
        h.way = WAYS[n as usize % 2].0;
        assert_eq!(wrong(&mut h), 401, "attempt {n}");
    }
    for (way, _) in &WAYS[..2] {
        h.way = way;
        assert_eq!(wrong(&mut h), 429, "{way}");
    }
}

/// Room is made for a handshake and not for something that is none: otherwise
/// a stranger empties a full house with a few bytes at a time.
#[test]
fn what_is_no_handshake_costs_nobody_their_place_in_a_full_house() {
    use maer_sync::sessions::Limits;
    use maer_sync::sitzungsladen::SessionStore;
    for way in ["/v1/session", "/v2/session"] {
        let mut h = Host::new();
        h.way = way;
        h.app.sessions = SessionStore::mit(Limits { capacity: 3, ..Limits::default() }, Box::new(|| 1.0));
        let held: Vec<String> = (0..3).map(|_| h.session().name).collect();
        h.app.sessions.prove(&held[0]).unwrap();
        for body in [vec![], vec![7; 31], vec![7; 48], vec![7; 1248], vec![7; SMALL_BODY + 1]] {
            let Step::Done(a) = h.app.begin(common::outer_on(way, &body, None)) else { panic!("parked") };
            assert_eq!(a.status, if body.len() > SMALL_BODY { 413 } else { 400 }, "{way}: {} bytes", body.len());
            for name in &held { assert!(h.app.sessions.is_live(name), "{way}: {} bytes pushed one out", body.len()); }
        }
        h.session();
        assert_eq!(held.iter().filter(|n| h.app.sessions.is_live(n)).count(), 2, "{way}: a real one gets a place, so the house was full");
    }
}

/// The largest body a host takes is one it takes, and a sign-in of just that
/// size is parked like any other.
#[test]
fn a_body_of_just_the_largest_size_is_carried() {
    for way in ["/v1/session", "/v2/session"] {
        let mut h = Host::new();
        h.way = way;
        h.app.max_body_bytes = if way == "/v1/session" { 48 } else { 1248 };
        let mut s = h.session();
        let body = sign_in("anna", SECRET).to_string();
        let frame = maer_sync::frames::pack(&json!({ "method": "POST", "target": "/v1/token", "headers": {} }), body.as_bytes()).unwrap();
        let sealed = s.send.encrypt_with_ad(b"", &frame).unwrap();
        h.app.max_body_bytes = sealed.len();
        assert!(matches!(h.app.begin(common::outer_on(way, &sealed, Some(&s.name))), Step::Derive(_)), "{way}");
    }
}
