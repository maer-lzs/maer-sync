// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The reason of a message carries no access in an address: the user and
//! password of `scheme://user:pass@host` become `***`, and nothing else in
//! the text changes.

use maer_sync_abruf::lauf::{LaufFehler, Laufbericht};
use maer_sync_abruf::netz::HolFehler;
use maer_sync_abruf::plan::Art;
use maer_sync_abruf::programm::ohne_zugang;

#[test]
fn z1_an_address_with_access_loses_it() {
    assert_eq!(ohne_zugang("Verbindung(\"https://nutzer:geheim@archive.org/x\")"),
               "Verbindung(\"https://***@archive.org/x\")");
    assert_eq!(ohne_zugang("https://nur-nutzer@archive.org/x"), "https://***@archive.org/x");
}

#[test]
fn z2_an_address_without_access_stays_as_it_is() {
    for t in ["https://archive.org/advancedsearch.php?q=a", "Status(503)", "http://a.b/c d", "no address at all"] {
        assert_eq!(ohne_zugang(t), t);
    }
}

#[test]
fn z3_two_addresses_in_one_text_both_lose_it() {
    assert_eq!(ohne_zugang("von https://a:b@x.org/1 nach http://c:d@y.org/2"),
               "von https://***@x.org/1 nach http://***@y.org/2");
}

#[test]
fn z4_an_address_without_a_path() {
    assert_eq!(ohne_zugang("https://a:b@x.org"), "https://***@x.org");
    assert_eq!(ohne_zugang("\"https://a:b@x.org\")"), "\"https://***@x.org\")");
}

/// The line of a run that a `Location` ended.
fn zeile_nach(location: &str) -> String {
    Laufbericht::ohne_lauf("librivox", Art::Delta, false,
                           LaufFehler::Holen(HolFehler::UnsichereWeiterleitung(location.into()))).zeile()
}

#[test]
fn z6_the_line_of_a_run_carries_no_access_of_a_location() {
    // Only a Location the server hands over can bring an address with
    // access into a reason; the holer refuses it to plain http as
    // UnsichereWeiterleitung(<the address>).
    let z = zeile_nach("http://nutzer:geheim@archive.org/x");
    assert!(z.contains("UnsichereWeiterleitung") && z.contains("archive.org/x"), "{z}");
    assert!(!z.contains("geheim") && !z.contains("nutzer"), "an address with access in the line: {z}");
}

#[test]
fn z5_an_at_sign_in_the_query_is_no_access() {
    // Userinfo ends before the first `/`, `?` or `#`; an `@` after them
    // belongs to the path, the query or the fragment.
    for t in ["https://x.org/s?mail=a@b.c", "https://x.org?mail=a@b.c", "https://x.org#a@b"] {
        assert_eq!(ohne_zugang(t), t);
    }
    assert_eq!(ohne_zugang("https://a:b@x.org?mail=c@d.e"), "https://***@x.org?mail=c@d.e");
}

#[test]
fn z7_an_apostrophe_belongs_to_the_access() {
    // RFC 3986 allows it in user and password.
    for t in ["http://nutzer:ge'heim@archive.org/x", "http://nut'zer:geheim@archive.org/x", "http://'n':'g'@archive.org/x"] {
        assert_eq!(ohne_zugang(t), "http://***@archive.org/x", "{t}");
        assert_eq!(ohne_zugang(&format!("Verbindung({t:?})")), "Verbindung(\"http://***@archive.org/x\")", "{t}");
    }
    // An address in apostrophes, and one without access before them, stay.
    for t in ["'https://archive.org/x'", "'https://archive.org' refused"] {
        assert_eq!(ohne_zugang(t), t);
    }
}

#[test]
fn z8_a_location_with_signs_no_address_may_carry_loses_its_access_too() {
    // A foreign server writes the Location: nothing holds it to RFC 3986.
    for l in ["http://nutzer:ge\"heim@archive.org/x", "http://nutzer:ge heim@archive.org/x", "http://nutzer:ge/heim@archive.org/x",
              "http://nutzer:ge?heim@archive.org/x", "http://nutzer:ge#heim@archive.org/x", "http://nutzer:ge@heim@archive.org/x"] {
        let z = zeile_nach(l);
        assert!(z.contains("UnsichereWeiterleitung") && z.contains("archive.org/x"), "{z}");
        for teil in ["nutzer", "ge", "heim"] {
            assert!(!z.replace("abgewiesen", "").replace("gelesen", "").replace("gewechselt", "").contains(teil), "{l}: {z}");
        }
    }
}

#[test]
fn z9_the_line_names_where_a_location_leads_and_not_what_it_carries() {
    let z = zeile_nach("http://archive.org/x?signature=abcdef#part");
    assert!(z.contains("archive.org/x") && !z.contains("abcdef") && !z.contains("part"), "{z}");
    let z = zeile_nach(&format!("http://archive.org/{}", "x".repeat(20_000)));
    assert!(z.len() < 1_000, "the line grows with the answer: {} bytes", z.len());
}

#[test]
fn z10_an_at_sign_behind_the_host_shows_nothing_of_the_query() {
    // Read as access up to the last `@`, the rest of the query would stand
    // there as a host. Where the two readings part, the line names neither.
    for l in ["http://archive.org/x?mail=a@b.example&signature=abcdef", "http://archive.org/x?mail=a@b.example/abcdef",
              "http://archive.org/x#a@abcdef", "http://archive.org:80/x?mail=a@abcdef", "http://nutzer:geheim@archive.org/x?mail=a@abcdef",
              "http://archive.org/a@abcdef", "http://nutzer:abcdef@b.example/heim@archive.org/x", "x:y@z?u=http://abcdef"] {
        let z = zeile_nach(l);
        assert!(z.contains("UnsichereWeiterleitung"), "{z}");
        for teil in ["abcdef", "b.example", "geheim"] {
            assert!(!z.contains(teil), "{l}: {z}");
        }
    }
    // Without a doubt the place still stands there.
    assert!(zeile_nach("http://archive.org:8080/x?a=b").contains("\"http://archive.org:8080/x\""));
    assert!(zeile_nach("http://nutzer:geheim@archive.org/x?a=b").contains("\"http://***@archive.org/x\""));
    assert!(zeile_nach("ftp://archive.org/x").contains("\"ftp://archive.org/x\""));
}

#[test]
fn z11_the_line_of_a_run_that_never_began() {
    let z = Laufbericht::ohne_lauf("otr", Art::Voll, true, LaufFehler::Belegt).zeile();
    assert_eq!(z, "lauf quelle=otr art=voll gelesen=0 version=-1->-1 dauer_ms=0 \
                   ausgang=abgewiesen grund=Belegt (another run holds the catalog; nothing fetched or written, later again) \
                   stufen_gewechselt=0 bestaetigt=ja");
}
