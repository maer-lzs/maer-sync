// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The verdict on a rehearsed return.
//!
//! What counts is not that it knows two equal sides, but that a rehearsal that
//! could not run does not pass. With only two outcomes, one that never took place
//! would one day be told as a fit.

use maer_sync::restore::{self as rk, restore_verdict};
use serde_json::Value;
use std::collections::BTreeMap;

fn lese() -> Value {
    let t = std::fs::read_to_string("vektoren/rueckkehr.json").expect("rueckkehr.json");
    serde_json::from_str(&t).expect("JSON")
}

fn karte(v: &Value) -> Option<BTreeMap<String, i64>> {
    if v.is_null() { return None; }
    Some(v.as_object().unwrap().iter()
        .map(|(k, x)| (k.clone(), x.as_i64().unwrap())).collect())
}

#[test]
fn the_three_outcomes_have_the_recorded_names() {
    let v = lese();
    assert_eq!(v["ausgaenge"]["FITS"].as_str(), Some(rk::FITS));
    assert_eq!(v["ausgaenge"]["DIFFERS"].as_str(), Some(rk::DIFFERS));
    assert_eq!(v["ausgaenge"]["NOT_MEASURED"].as_str(), Some(rk::NOT_MEASURED));
    assert_eq!(v["faelle"].as_array().map(|a| a.len()), Some(10));
}

#[test]
fn every_case_gets_the_recorded_verdict_and_sentence() {
    let v = lese();
    for f in v["faelle"].as_array().unwrap() {
        let aus = karte(&f["backed_up"]);
        let zurueck = karte(&f["read_back"]);
        let fehler = f["error"].as_str();
        let u = restore_verdict(aus.as_ref(), zurueck.as_ref(), fehler);
        assert_eq!(u.outcome, f["outcome"].as_str().unwrap(), "Ausgang bei {}", f["name"]);
        assert_eq!(u.reason, f["reason"].as_str().unwrap(), "SATZ bei {}", f["name"]);
        assert_eq!(u.passed(), f["passed"].as_bool().unwrap(), "besteht bei {}", f["name"]);
    }
}

#[test]
fn a_rehearsal_that_could_not_run_does_not_pass() {
    // Three ways in which a rehearsal does not take place, and none may pass.
    let leer: BTreeMap<String, i64> = BTreeMap::new();
    let voll: BTreeMap<String, i64> = [("a".to_string(), 10)].into_iter().collect();

    let gestoppt = restore_verdict(Some(&voll), Some(&voll), Some("Platte weg"));
    assert_eq!(gestoppt.outcome, rk::NOT_MEASURED);
    assert!(!gestoppt.passed(), "eine gestoppte Probe besteht nicht");

    let nichts = restore_verdict(None, None, None);
    assert_eq!(nichts.outcome, rk::NOT_MEASURED);
    assert!(!nichts.passed(), "nichts zu vergleichen besteht nicht");

    let leere_sicherung = restore_verdict(Some(&leer), Some(&leer), None);
    assert_eq!(leere_sicherung.outcome, rk::NOT_MEASURED,
               "nichts mit nichts verglichen ist die Messung, die wie ein Erfolg aussieht");
    assert!(!leere_sicherung.passed());

    // The other direction, so this case does not simply refuse everything.
    let passt = restore_verdict(Some(&voll), Some(&voll), None);
    assert_eq!(passt.outcome, rk::FITS);
    assert!(passt.passed());
}

#[test]
fn a_difference_is_named_and_not_only_counted() {
    let a: BTreeMap<String, i64> = [("eins".to_string(), 10), ("zwei".to_string(), 20)]
        .into_iter().collect();
    let b: BTreeMap<String, i64> = [("eins".to_string(), 10), ("zwei".to_string(), 21)]
        .into_iter().collect();
    let u = restore_verdict(Some(&a), Some(&b), None);
    assert_eq!(u.outcome, rk::DIFFERS);
    // The sentence names the document and both numbers: "1 of 2" alone does not
    // say where to look.
    assert!(u.reason.contains("zwei"), "{}", u.reason);
    assert!(u.reason.contains("20 bytes out"), "{}", u.reason);
    assert!(u.reason.contains("21 bytes back"), "{}", u.reason);
}

#[test]
fn an_error_without_a_word_is_none_and_every_extra_document_is_named() {
    let of = |names: &[&str]| names.iter().map(|n| (n.to_string(), 1)).collect::<BTreeMap<String, i64>>();
    assert!(restore_verdict(Some(&of(&["a"])), Some(&of(&["a"])), Some("")).passed());
    let said = restore_verdict(Some(&of(&["a"])), Some(&of(&["a", "b", "c", "d", "e", "f", "g"])), None);
    assert_eq!(said.reason, "6 documents came back that were not backed up: b, c, d, e, f");
}
