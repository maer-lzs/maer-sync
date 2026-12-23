// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The net between the program and a source: where a redirect leads, what a
//! `Retry-After` says, and that a clock set back holds nothing up. Against a
//! fake that answers by address; nothing here reaches the network.

use std::cell::RefCell;
use std::rc::Rc;

use maer_sync_abruf::netz::{wartezeit, Anfrage, Antwort, HolFehler, Holer, Netz, Uhr, MIN_GAP_MS};

const T0_MS: i64 = 1_764_000_000_000;

#[derive(Clone)]
struct Clock(Rc<RefCell<i64>>);
impl Uhr for Clock {
    fn jetzt_ms(&self) -> i64 { *self.0.borrow() }
    fn schlafe_ms(&mut self, ms: i64) { *self.0.borrow_mut() += ms.max(0); }
}

/// The first request gets `erste`, every later one an empty 200. Each is
/// kept with the time it came.
struct Fake { clock: Clock, erste: Option<Antwort>, log: Rc<RefCell<Vec<(String, i64)>>> }
impl Holer for Fake {
    fn hole(&mut self, a: &Anfrage) -> Result<Antwort, HolFehler> {
        self.log.borrow_mut().push((a.url.clone(), self.clock.jetzt_ms()));
        Ok(self.erste.take().unwrap_or(Antwort { status: 200, ..Default::default() }))
    }
}

type Log = Rc<RefCell<Vec<(String, i64)>>>;

fn net(erste: Antwort) -> (Netz<Fake, Clock>, Log, Clock) {
    let clock = Clock(Rc::new(RefCell::new(T0_MS)));
    let log: Log = Rc::new(RefCell::new(vec![]));
    (Netz::new(Fake { clock: clock.clone(), erste: Some(erste), log: log.clone() }, clock.clone()), log, clock)
}

fn nach(location: &str) -> Antwort {
    Antwort { status: 302, location: Some(location.into()), ..Default::default() }
}

const VON: &str = "https://a.example/dir/x?q=1";

#[test]
fn a_redirect_leads_where_its_location_says() {
    for (location, ziel) in [
        ("https://b.example/p", "https://b.example/p"),
        ("/p", "https://a.example/p"),
        ("y", "https://a.example/dir/y"),
        // The host alone, on the scheme of the request.
        ("//b.example/p", "https://b.example/p"),
        // An address inside the query says nothing about the target.
        ("/p?u=http://c.example/", "https://a.example/p?u=http://c.example/"),
        ("y?u=https://c.example/", "https://a.example/dir/y?u=https://c.example/"),
        ("?page=2", "https://a.example/dir/x?page=2"),
        // The fragment stays with the client, and a scheme has no case.
        ("https://b.example/p#part", "https://b.example/p"),
        ("HTTPS://b.example/p", "https://b.example/p"),
    ] {
        let (mut n, log, _) = net(nach(location));
        assert_eq!(n.get(VON).map(|a| a.status), Ok(200), "{location}");
        assert_eq!(log.borrow()[1].0, ziel, "{location}");
    }
}

#[test]
fn a_redirect_off_https_is_refused_in_every_spelling() {
    for location in ["http://a.example/p", "HTTP://a.example/p", "http://a.example/p?u=https://a.example/", "ftp://a.example/p", "data:text/plain,x",
                     "http://user:pass#word@a.example/p"] {
        let (mut n, log, _) = net(nach(location));
        // The Location whole: cut at its fragment it would pass off the
        // first half of a password as a host.
        assert_eq!(n.get(VON), Err(HolFehler::UnsichereWeiterleitung(location.into())));
        assert_eq!(log.borrow().len(), 1, "{location}: the target was asked");
    }
}

#[test]
fn one_host_is_spaced_however_its_address_is_written() {
    for location in ["https://A.EXAMPLE/p", "https://user@a.example/p", "https://a.example#part"] {
        let (mut n, log, _) = net(nach(location));
        n.get(VON).unwrap();
        let l = log.borrow();
        assert!(l[1].1 - l[0].1 >= MIN_GAP_MS, "{location}: {l:?}");
    }
    // Another host does not wait.
    let (mut n, log, _) = net(nach("https://b.example/p"));
    n.get(VON).unwrap();
    assert_eq!(log.borrow()[1].1, log.borrow()[0].1);
}

#[test]
fn a_date_to_come_back_is_a_wait_from_now() {
    let am = |t: i64| Antwort { status: 503, retry_after_am: Some(t), ..Default::default() };
    let (mut n, _, _) = net(am(T0_MS / 1000 + 7_200));
    assert_eq!(n.get(VON), Err(HolFehler::SpaeterWieder(7_200)));
    // A date that is past asks for no wait, and is still a "later".
    let (mut n, _, _) = net(am(T0_MS / 1000 - 5));
    assert_eq!(n.get(VON), Err(HolFehler::SpaeterWieder(0)));
}

#[test]
fn a_retry_after_is_read_as_seconds_or_as_a_date() {
    assert_eq!(wartezeit("120"), (Some(120), None));
    assert_eq!(wartezeit(" 0 "), (Some(0), None));
    assert_eq!(wartezeit("Thu, 01 Jan 1970 00:00:10 GMT"), (None, Some(10)));
    assert_eq!(wartezeit("Tue, 29 Feb 2000 00:00:00 GMT"), (None, Some(951_782_400)));
    for t in ["", "-5", "1.5", "soon", "Tue, 29 Feb 2000 00:00:00", "Tue, 29 Feb 2000 25:00:00 GMT", "Tue, 40 Feb 2000 00:00:00 GMT",
              "Tue, 29 Foo 2000 00:00:00 GMT", "Tue, 29 Feb 2000 00:00:00 CET", "Tue, 29 Feb 99999999999999 00:00:00 GMT"] {
        assert_eq!(wartezeit(t), (None, None), "{t:?}");
    }
}

#[test]
fn a_clock_set_back_does_not_hold_the_next_request() {
    let (mut n, log, clock) = net(Antwort { status: 200, ..Default::default() });
    n.get(VON).unwrap();
    *clock.0.borrow_mut() = T0_MS - 3_600_000;
    n.get(VON).unwrap();
    let waited = log.borrow()[1].1 - (T0_MS - 3_600_000);
    assert_eq!(waited, MIN_GAP_MS, "the gap is waited once, not the hour the clock lost");
}
