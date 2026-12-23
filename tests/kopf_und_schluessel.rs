// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The head of a request, and the verdict on the key of a service, against
//! `vektoren/kopf-und-schluessel.json`.

use maer_sync::{frames, identity};
use serde_json::Value;

fn lese() -> Value {
    let t = std::fs::read_to_string("vektoren/kopf-und-schluessel.json").expect("Datei");
    serde_json::from_str(&t).expect("JSON")
}

#[test]
fn the_head_of_a_request_is_read_as_recorded() {
    let v = lese();
    for f in v["request_of"].as_array().unwrap() {
        let (m, p, q, h) = frames::request_of(&f["head"]).expect("lesbar");
        assert_eq!(m, f["method"].as_str().unwrap(), "Methode bei {}", f["name"]);
        assert_eq!(p, f["path"].as_str().unwrap(), "Pfad bei {}", f["name"]);
        assert_eq!(String::from_utf8(q).unwrap(), f["query"].as_str().unwrap(),
                   "Frage bei {}", f["name"]);
        let soll: std::collections::BTreeMap<String, String> = f["headers"].as_object().unwrap()
            .iter().map(|(k, x)| (k.clone(), x.as_str().unwrap().to_string())).collect();
        assert_eq!(h, soll, "Kopfzeilen bei {}", f["name"]);
    }
}

#[test]
fn what_is_no_head_of_a_request_is_refused() {
    let v = lese();
    for f in v["request_of_fehler"].as_array().unwrap() {
        assert!(frames::request_of(&f["head"]).is_err(), "durchgelassen: {}", f["name"]);
    }
}

/// The one exception of this table: recorded is the command of the program that
/// served this contract before, and this service names its own
/// (`identity::ADOPT`, `identity::MAKE_NEW`). Only these two are put in its
/// place, and the case below counts that they meet exactly the two sentences
/// that refuse. Fewer, and the exception is about nothing; more, and it covers
/// something nobody meant.
const AUFGEZEICHNET_ADOPT: &str = "python3 -m service key --adopt";
const AUFGEZEICHNET_MAKE_NEW: &str = "python3 -m service key --new";

#[test]
fn the_standing_of_a_service_key_is_the_recorded_one() {
    let v = lese();
    // The recording is unchanged, and the exception knows what it is about.
    assert_eq!(v["ADOPT"].as_str(), Some(AUFGEZEICHNET_ADOPT));
    assert_eq!(v["MAKE_NEW"].as_str(), Some(AUFGEZEICHNET_MAKE_NEW));
    assert_eq!(v["decide"].as_array().map(|a| a.len()), Some(5), "fuenf Faelle");
    let mut uebersetzt = Vec::new();
    for f in v["decide"].as_array().unwrap() {
        let s = identity::decide(f["found"].as_str(), f["remembered"].as_str());
        assert_eq!(s.name, f["name"].as_str().unwrap(), "Name bei {f}");
        assert_eq!(s.may_serve, f["may_serve"].as_bool().unwrap(), "may_serve bei {f}");
        let aufgezeichnet = f["reason"].as_str().unwrap();
        let soll = aufgezeichnet
            .replace(AUFGEZEICHNET_ADOPT, identity::ADOPT)
            .replace(AUFGEZEICHNET_MAKE_NEW, identity::MAKE_NEW);
        if soll != aufgezeichnet {
            uebersetzt.push(s.name.clone());
        }
        assert_eq!(s.reason, soll, "SATZ bei {f}");
    }
    assert_eq!(uebersetzt, ["gone", "changed"],
               "die Ausnahme trifft genau die zwei abweisenden Saetze");
}

#[test]
fn no_sentence_names_a_command_that_does_not_exist() {
    // The other direction: what the service says to the operator names no command
    // that does not exist.
    for (f, r) in [(None, Some("ZZZZ-YYYY-XXXX-WWWW-VVVV-TTTT")),
                   (Some("AAAA-BBBB-CCCC-DDDD-EEEE-FFFF"), Some("ZZZZ-YYYY-XXXX-WWWW-VVVV-TTTT"))] {
        let s = identity::decide(f, r);
        assert!(!s.reason.contains("python"), "names a command that is gone: {}", s.reason);
    }
    assert!(!identity::ADOPT.contains("python") && !identity::MAKE_NEW.contains("python"));
}

#[test]
fn both_refusals_say_what_to_do() {
    // This is why `reason` travels along: a refusal must not reach a terminal
    // without saying what to do.
    let weg = identity::decide(None, Some("ZZZZ-YYYY-XXXX-WWWW-VVVV-TTTT"));
    assert!(!weg.may_serve);
    assert!(weg.reason.contains(identity::MAKE_NEW), "nennt den Befehl: {}", weg.reason);

    let anders = identity::decide(Some("AAAA-BBBB-CCCC-DDDD-EEEE-FFFF"),
                                  Some("ZZZZ-YYYY-XXXX-WWWW-VVVV-TTTT"));
    assert!(!anders.may_serve);
    assert!(anders.reason.contains(identity::ADOPT), "nennt den Befehl: {}", anders.reason);
    // Both fingerprints are named, so they can be compared.
    assert!(anders.reason.contains("AAAA") && anders.reason.contains("ZZZZ"));
}

#[test]
fn a_head_longer_than_its_length_field_is_not_packed() {
    // The field of the length has two bytes. A longer head cannot be announced,
    // and one that is packed all the same puts a wrong length on the wire: the
    // reader then takes the rest of the head for the body.
    let zu_lang = "y".repeat(1 << 16);
    let kopf: Value = serde_json::json!({ "x": zu_lang });
    assert!(frames::pack(&kopf, b"").is_err(), "ein zu langer Kopf wird nicht gepackt");

    // Just below the limit the same head goes through, or the case would only show
    // that `pack` can fail.
    let knapp: Value = serde_json::json!({ "x": "y".repeat(60_000) });
    assert!(frames::pack(&knapp, b"").is_ok(), "knapp darunter wird gepackt");
}

#[test]
fn the_same_head_gives_the_same_bytes_however_it_was_written() {
    // What counts is the step from text to frame, so the order is measured there,
    // in both ways of writing it.
    let eine: Value = serde_json::from_str(r#"{"b":"2","a":"1"}"#).expect("JSON");
    let andere: Value = serde_json::from_str(r#"{"a":"1","b":"2"}"#).expect("JSON");
    let links = frames::pack(&eine, b"").expect("packbar");
    let rechts = frames::pack(&andere, b"").expect("packbar");
    assert_eq!(links, rechts, "dieselbe Bedeutung, dieselben Bytes");

    // Another head gives other bytes, or the case compares two equal things.
    let dritte: Value = serde_json::from_str(r#"{"a":"1","b":"3"}"#).expect("JSON");
    assert_ne!(links, frames::pack(&dritte, b"").expect("packbar"));
}

