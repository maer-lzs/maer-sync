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
    assert!(z.contains("UnsichereWeiterleitung(\"http://***\")"), "{z}");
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
fn z9_the_line_names_where_a_location_leads_and_not_what_it_carries() {
    let z = zeile_nach("http://archive.org/x?signature=abcdef#part");
    assert!(z.contains("archive.org/x") && !z.contains("abcdef") && !z.contains("part"), "{z}");
    let z = zeile_nach(&format!("http://archive.org/{}", "x".repeat(20_000)));
    assert!(z.len() < 1_000, "the line grows with the answer: {} bytes", z.len());
}

#[test]
fn z10_a_location_is_named_only_when_its_host_is_surely_one() {
    // A foreign server writes the Location, and nothing holds it to RFC 3986:
    // an at sign, or a host that is none, leaves the scheme alone.
    let nennt = |l: &str| {
        let z = zeile_nach(l);
        let i = z.find("UnsichereWeiterleitung(\"").expect("the reason") + "UnsichereWeiterleitung(\"".len();
        z[i..].split("\")").next().unwrap().to_string()
    };
    for l in [
        // Access, with signs no address may carry.
        "http://nutzer:geheim@archive.org/x", "http://nutzer@archive.org/x", "http://nutzer:ge\"heim@archive.org/x",
        "http://nutzer:ge heim@archive.org/x", "http://nutzer:ge/heim@archive.org/x", "http://nutzer:ge?heim@archive.org/x",
        "http://nutzer:ge#heim@archive.org/x", "http://nutzer:ge@heim@archive.org/x", "http://nutzer:geheim@b.example/heim@archive.org/x",
        "http://nutzer:pa/ss@archive.org/p?mail=a@b.example/geheim",
        // An at sign behind the host.
        "http://archive.org/x?mail=a@b.example&signature=geheim", "http://archive.org/x#a@geheim", "http://archive.org/a@geheim",
        "http://archive.org:80/x?mail=a@geheim", "http://archive.org:http/x?m=a@geheim",
        "http://[::1]/x?mail=a@b.example/geheim", "http://[::1]:80/x?u=a@geheim",
        // The at sign written as `%40`, or lost.
        "http://nutzer:geheim%40archive.org/p", "http://nutzer%3Ageheim%40archive.org/p", "http://nutzer/geheim%40archive.org/p",
        "http://nutzer:geheim", "http://nutzer:geheim/p", "http://nutzer:80:geheim/p", "http://nutzer:/geheim",
        // No host at all.
        "http://", "http:///geheim", "http://ge heim/p", "http://ge\\heim/p", "http://[geheim]/p", "http://[::1/geheim", "http://[::1]geheim/p",
        "http://archive.org:123456/geheim",
    ] {
        assert_eq!(nennt(l), "http://***", "{l}");
    }
    for l in ["", "geheim", "http:nutzer:geheim@archive.org/x", "data:text/plain,geheim", "x:y@z?u=http://geheim", "ge heim://archive.org/x"] {
        assert_eq!(nennt(l), "***", "{l}");
    }
    // A name or an address, with a port of digits or none: scheme, host and
    // path stand there, query and fragment do not.
    for (l, soll) in [("http://archive.org/x?a=b", "http://archive.org/x"), ("http://archive.org:8080/x/y#a", "http://archive.org:8080/x/y"),
                      ("ftp://archive.org/x", "ftp://archive.org/x"), ("http://archive.org", "http://archive.org"),
                      ("http://archive.org?a=b", "http://archive.org"), ("http://127.0.0.1/x", "http://127.0.0.1/x"),
                      ("http://ia_8.us-1.example/x", "http://ia_8.us-1.example/x"), ("http://[::1]:80/x?a=b", "http://[::1]:80/x")] {
        assert_eq!(nennt(l), soll);
    }
}

#[test]
fn z11_the_line_of_a_run_that_never_began() {
    let z = Laufbericht::ohne_lauf("otr", Art::Voll, true, LaufFehler::Belegt).zeile();
    assert_eq!(z, "lauf quelle=otr art=voll gelesen=0 version=-1->-1 dauer_ms=0 \
                   ausgang=abgewiesen grund=Belegt (another run holds the catalog; nothing fetched or written, later again) \
                   stufen_gewechselt=0 bestaetigt=ja");
}
