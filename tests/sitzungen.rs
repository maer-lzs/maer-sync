// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The bookkeeping of the sessions.
//!
//! What is held here is the order and not a single number. So every case carries
//! the whole list and its answer, and the case in which two dead sessions could
//! cost a living one its place has a test of its own.

use maer_sync::sessions::{self as se, Limits, Sitzung};
use serde_json::Value;

fn lese() -> Value {
    let t = std::fs::read_to_string("vektoren/sitzungen.json").expect("sitzungen.json");
    serde_json::from_str(&t).expect("JSON")
}

fn kleine(v: &Value) -> Limits {
    let g = &v["kleine_grenzen"];
    Limits {
        idle_seconds: g["idle_seconds"].as_f64().unwrap(),
        unproven_idle_seconds: g["unproven_idle_seconds"].as_f64().unwrap(),
        max_age_seconds: g["max_age_seconds"].as_f64().unwrap(),
        capacity: g["capacity"].as_u64().unwrap() as usize,
    }
}

fn paare(v: &Value) -> Vec<(String, f64, bool)> {
    v.as_array().unwrap().iter().map(|r| {
        let a = r.as_array().unwrap();
        (a[0].as_str().unwrap().to_string(), a[1].as_f64().unwrap(), a[2].as_bool().unwrap())
    }).collect()
}

fn vierer(v: &Value) -> Vec<Sitzung> {
    v.as_array().unwrap().iter().map(|r| {
        let a = r.as_array().unwrap();
        Sitzung {
            id: a[0].as_str().unwrap().to_string(),
            created_at: a[1].as_f64().unwrap(),
            last_used_at: a[2].as_f64().unwrap(),
            proven: a[3].as_bool().unwrap(),
        }
    }).collect()
}

fn liste(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()
}

#[test]
fn the_limits_are_the_recorded_ones() {
    let v = lese();
    let k = &v["konstanten"];
    assert_eq!(k["IDLE_SECONDS"].as_f64(), Some(se::IDLE_SECONDS));
    assert_eq!(k["UNPROVEN_IDLE_SECONDS"].as_f64(), Some(se::UNPROVEN_IDLE_SECONDS));
    assert_eq!(k["MAX_AGE_SECONDS"].as_f64(), Some(se::MAX_AGE_SECONDS));
    assert_eq!(k["CAPACITY"].as_u64(), Some(se::CAPACITY as u64));
    assert_eq!(k["LIVE"].as_str(), Some(se::LIVE));
    assert_eq!(k["IDLE"].as_str(), Some(se::IDLE));
    assert_eq!(k["OLD"].as_str(), Some(se::OLD));
    assert_eq!(v["standing"].as_array().map(|a| a.len()), Some(16),
               "sechzehn, darunter vier, in denen BEIDES zutrifft");
}

#[test]
fn the_standing_of_a_session_is_the_recorded_one() {
    let v = lese();
    let g = Limits::default();
    for f in v["standing"].as_array().unwrap() {
        let ist = se::standing(f["created_at"].as_f64().unwrap(),
                               f["last_used_at"].as_f64().unwrap(),
                               f["now"].as_f64().unwrap(),
                               f["proven"].as_bool().unwrap(), &g);
        assert_eq!(ist, f["standing"].as_str().unwrap(), "Stand bei {f}");
    }
}

#[test]
fn sessions_without_a_proof_give_way_first() {
    let v = lese();
    let g = kleine(&v);
    for f in v["give_way"].as_array().unwrap() {
        let s = paare(&f["sessions"]);
        assert_eq!(se::give_way(&s, &g), liste(&f["give_way"]), "Fall {}", f["name"]);
    }
}

#[test]
fn what_is_not_alive_is_swept() {
    let v = lese();
    let g = kleine(&v);
    for f in v["sweep"].as_array().unwrap() {
        let s = vierer(&f["sessions"]);
        assert_eq!(se::sweep(&s, f["now"].as_f64().unwrap(), &g),
                   liste(&f["sweep"]), "Fall {}", f["name"]);
    }
}

#[test]
fn a_dead_session_costs_no_living_one_its_place() {
    let v = lese();
    let g = kleine(&v);
    for f in v["room_for_one"].as_array().unwrap() {
        let s = vierer(&f["sessions"]);
        assert_eq!(se::room_for_one(&s, f["now"].as_f64().unwrap(), &g),
                   liste(&f["room_for_one"]), "Fall {}", f["name"]);
    }
}

#[test]
fn sweeping_comes_before_giving_way() {
    // The same sessions reckoned twice: through the one door, and by hand in the
    // wrong order. The answers have to differ, or the case above measures nothing.
    let v = lese();
    let g = kleine(&v);
    let s = vierer(&v["room_for_one"][0]["sessions"]);
    let now = v["room_for_one"][0]["now"].as_f64().unwrap();

    let richtig = se::room_for_one(&s, now, &g);
    assert_eq!(richtig, vec!["alt1", "alt2"], "die zwei toten gehen, das Geraet bleibt");

    // The wrong way round: first give way, then sweep.
    let als_paare: Vec<(String, f64, bool)> = s.iter()
        .map(|x| (x.id.clone(), x.last_used_at, x.proven)).collect();
    let zuerst_weichen = se::give_way(&als_paare, &g);
    assert_eq!(zuerst_weichen, vec!["neu"],
               "in der falschen Reihenfolge trifft es das echte Geraet mitten im Handschlag");
    assert_ne!(richtig, zuerst_weichen, "waeren sie gleich, waere die Ordnung egal");
}
