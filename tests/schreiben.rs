// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The gates of a write, against `vektoren/schreiben.json`.
//!
//! Every case checks the verdict and its sentence. A test that only compares the
//! status would let a wrong reason pass.

use maer_sync::{admission, formats, paths, versions, writes};
use serde_json::Value;

fn lese() -> Value {
    let txt = std::fs::read_to_string("vektoren/schreiben.json").expect("schreiben.json");
    serde_json::from_str(&txt).expect("JSON")
}

/// One recorded sentence rounds a share up to the floor it is below, and so
/// contradicts itself. The service says it differently.
const ROUNDED_UP: (&str, &str) = (
    "state shrank to 50%, below the 50% floor (1000 to 499 bytes)",
    "state shrank to just under 50%, below the 50% floor (1000 to 499 bytes)");

fn zahl(v: &Value) -> Option<i64> { if v.is_null() { None } else { v.as_i64() } }
fn text(v: &Value) -> Option<&str> { if v.is_null() { None } else { v.as_str() } }

#[test]
fn the_vector_file_has_all_of_its_groups() {
    // Without this, half a file could turn every case green.
    let v = lese();
    for (name, soll) in [("rotate", 7), ("admit", 14), ("write_verdict", 6),
                         ("serve_verdict", 5), ("decide", 11), ("paths", 14), ("scopes", 8)] {
        assert_eq!(v[name].as_array().map(|a| a.len()), Some(soll),
                   "Gruppe {name} hat nicht {soll} Faelle");
    }
    assert_eq!(v["konstanten"]["DEFAULT_SHRINK_FLOOR"].as_f64(),
               Some(admission::DEFAULT_SHRINK_FLOOR));
    assert_eq!(v["konstanten"]["VERSION"].as_str(), Some(paths::VERSION));
    assert_eq!(v["status"]["STALE"].as_u64(), Some(writes::STALE as u64));
    assert_eq!(v["status"]["REFUSED"].as_u64(), Some(writes::REFUSED as u64));
    assert_eq!(v["status"]["WRITTEN"].as_u64(), Some(writes::WRITTEN as u64));
}

#[test]
fn versions_rotate_as_recorded() {
    let v = lese();
    for fall in v["rotate"].as_array().unwrap() {
        let ids: Vec<String> = fall["ids"].as_array().unwrap().iter()
            .map(|x| x.as_str().unwrap().to_string()).collect();
        let keep = fall["keep"].as_i64().unwrap();
        let (kept, dropped) = versions::rotate(&ids, keep).expect("gueltig");
        let soll_k: Vec<String> = fall["kept"].as_array().unwrap().iter()
            .map(|x| x.as_str().unwrap().to_string()).collect();
        let soll_d: Vec<String> = fall["dropped"].as_array().unwrap().iter()
            .map(|x| x.as_str().unwrap().to_string()).collect();
        assert_eq!(kept, soll_k, "kept bei keep={keep}");
        assert_eq!(dropped, soll_d, "dropped bei keep={keep}");
        // What no single case says: nothing is lost and nothing appears.
        let mut zusammen = dropped.clone(); zusammen.extend(kept.clone());
        assert_eq!(zusammen, ids, "rotate darf nichts erfinden und nichts verlieren");
    }
    for fall in v["rotate_fehler"].as_array().unwrap() {
        let keep = fall["keep"].as_i64().unwrap();
        assert!(versions::rotate(&[], keep).is_err(), "keep={keep} muss scheitern");
    }
}

#[test]
fn the_gate_of_the_size_judges_as_recorded() {
    let v = lese();
    let mut moved = 0;
    for fall in v["admit"].as_array().unwrap() {
        let u = admission::admit(zahl(&fall["stored_bytes"]),
                                 fall["incoming_bytes"].as_i64().unwrap(),
                                 fall["declared_shrink"].as_bool().unwrap(),
                                 admission::DEFAULT_SHRINK_FLOOR).expect("gueltig");
        assert_eq!(u.accepted, fall["verdict"]["accepted"].as_bool().unwrap(),
                   "Urteil bei {fall}");
        let recorded = fall["verdict"]["reason"].as_str().unwrap();
        let expected = if recorded == ROUNDED_UP.0 { moved += 1; ROUNDED_UP.1 } else { recorded };
        assert_eq!(u.reason, expected, "{fall}");
    }
    assert_eq!(moved, 1, "the one sentence that differs from the recording was not met exactly once");
    for fall in v["admit_fehler"].as_array().unwrap() {
        assert!(admission::admit(zahl(&fall["stored_bytes"]),
                                 fall["incoming_bytes"].as_i64().unwrap(),
                                 false, admission::DEFAULT_SHRINK_FLOOR).is_err(),
                "muss scheitern: {fall}");
    }
    // A floor outside (0, 1] is a mistake of the caller and no preference.
    for boden in [0.0, -0.5, 1.5] {
        assert!(admission::admit(Some(100), 10, false, boden).is_err(), "Boden {boden}");
    }
}

#[test]
fn the_gates_of_the_two_versions_judge_as_recorded() {
    let v = lese();
    for fall in v["write_verdict"].as_array().unwrap() {
        let u = formats::write_verdict(zahl(&fall["stored_format"]),
                                       zahl(&fall["writer_format"])).expect("gueltig");
        assert_eq!(u.accepted, fall["verdict"]["accepted"].as_bool().unwrap(), "{fall}");
        assert_eq!(u.reason, fall["verdict"]["reason"].as_str().unwrap(), "SATZ bei {fall}");
    }
    for fall in v["serve_verdict"].as_array().unwrap() {
        let u = formats::serve_verdict(zahl(&fall["store_schema"]),
                                       zahl(&fall["service_schema"])).expect("gueltig");
        assert_eq!(u.accepted, fall["verdict"]["accepted"].as_bool().unwrap(), "{fall}");
        assert_eq!(u.reason, fall["verdict"]["reason"].as_str().unwrap(), "SATZ bei {fall}");
    }
    // A number that is missing or impossible is an error and no silent yes.
    assert!(formats::write_verdict(None, None).is_err());
    assert!(formats::write_verdict(None, Some(0)).is_err());
    assert!(formats::write_verdict(Some(0), Some(1)).is_err());
    assert!(formats::serve_verdict(None, None).is_err());
    assert!(formats::serve_verdict(Some(0), Some(1)).is_err());
}

#[test]
fn a_write_is_judged_as_recorded() {
    let v = lese();
    for fall in v["decide"].as_array().unwrap() {
        let e = &fall["eingaben"];
        let w = writes::Write {
            stored_bytes: zahl(&e["stored_bytes"]),
            stored_format: zahl(&e["stored_format"]),
            stored_etag: text(&e["stored_etag"]),
            incoming_bytes: e["incoming_bytes"].as_i64().unwrap(),
            writer_format: zahl(&e["writer_format"]),
            if_match: e.get("if_match").and_then(|x| text(x)),
            declared_shrink: e.get("declared_shrink").and_then(|x| x.as_bool()).unwrap_or(false),
            shrink_floor: admission::DEFAULT_SHRINK_FLOOR,
        };
        let u = writes::decide(&w).expect("gueltig");
        assert_eq!(u.status, fall["status"].as_u64().unwrap() as u16, "Status bei {e}");
        assert_eq!(u.reason, fall["reason"].as_str().unwrap(), "SATZ bei {e}");
        assert_eq!(u.accepted(), fall["accepted"].as_bool().unwrap(), "accepted bei {e}");
    }
}

#[test]
fn the_version_speaks_before_the_format_and_the_format_before_the_size() {
    // A stale version, a writer that is too old and a shrink, all at once. Naming
    // the size first would send the client to repair the wrong thing.
    let w = writes::Write {
        stored_bytes: Some(100), stored_format: Some(2), stored_etag: Some("3"),
        incoming_bytes: 1, writer_format: Some(1), if_match: Some("2"),
        declared_shrink: false, shrink_floor: admission::DEFAULT_SHRINK_FLOOR,
    };
    let u = writes::decide(&w).unwrap();
    assert_eq!(u.status, writes::STALE, "die Vorbedingung spricht zuerst");
    assert!(u.reason.contains("read it, merge"), "und sie sagt, was zu tun ist: {}", u.reason);

    // Only the format and the size are wrong: then the format speaks.
    let w2 = writes::Write { if_match: Some("3"), ..w.clone() };
    let u2 = writes::decide(&w2).unwrap();
    assert_eq!(u2.status, writes::REFUSED);
    assert!(u2.reason.contains("must not overwrite"), "Format zuerst: {}", u2.reason);
}

#[test]
fn paths_and_scopes_are_read_as_recorded() {
    let v = lese();
    for fall in v["paths"].as_array().unwrap() {
        let p = fall["pfad"].as_str().unwrap();
        assert_eq!(paths::parse_document_path(p).as_deref(), text(&fall["document"]),
                   "Dokumentpfad {p}");
        assert_eq!(paths::parse_listing_path(p).as_deref(), text(&fall["listing"]),
                   "Listenpfad {p}");
    }
    for fall in v["scopes"].as_array().unwrap() {
        assert_eq!(paths::valid_scope(text(&fall["scope"])),
                   fall["gueltig"].as_bool().unwrap(), "Bereich {fall}");
    }
}

// ---------------------------------------------------------------------------
// What the table does not drive: it runs every case with the default floor,
// and it never holds the two version numbers against each other.
// ---------------------------------------------------------------------------

#[test]
fn the_floor_can_be_set_and_its_sentence_names_the_one_that_was_set() {
    // A setup whose clients clean up hard sets the floor lower, and one that never
    // cleans up sets it higher.
    let tief = admission::admit(Some(1000), 400, false, 0.1).expect("gueltig");
    assert!(tief.accepted, "unter einem tiefen Boden geht derselbe Schrieb durch");
    assert_eq!(tief.reason, "400 bytes, 40% of the stored state");

    let hoch = admission::admit(Some(1000), 900, false, 0.95).expect("gueltig");
    assert!(!hoch.accepted, "unter einem hohen Boden faellt er");
    assert_eq!(hoch.reason,
               "state shrank to 90%, below the 95% floor (1000 to 900 bytes)",
               "und der Satz nennt den GESETZTEN Boden, nicht die Vorgabe");

    // With the default the same write is judged the other way round, or this
    // case would only compare two numbers.
    let vorgabe = admission::admit(Some(1000), 400, false,
                                   admission::DEFAULT_SHRINK_FLOOR).expect("gueltig");
    assert!(!vorgabe.accepted, "sonst misst der Fall den Boden gar nicht");
}

#[test]
fn the_floor_that_was_set_reaches_the_gate_of_a_write() {
    // That `admit` knows a floor does not mean that `decide` hands it on.
    let durch = writes::Write {
        stored_bytes: Some(1000), stored_format: Some(2), stored_etag: Some("v7"),
        incoming_bytes: 400, writer_format: Some(2), if_match: Some("v7"),
        declared_shrink: false, shrink_floor: 0.1,
    };
    let u = writes::decide(&durch).expect("gueltig");
    assert_eq!(u.status, writes::WRITTEN, "der gesetzte Boden erreicht das Tor");
    assert_eq!(u.reason, "400 bytes, 40% of the stored state");

    // The same write with the default is refused. Without this line `decide` could
    // swallow the floor and the case would still be green.
    let vorgabe = writes::Write { shrink_floor: admission::DEFAULT_SHRINK_FLOOR, ..durch.clone() };
    let v = writes::decide(&vorgabe).expect("gueltig");
    assert_eq!(v.status, writes::REFUSED);
    assert_eq!(v.reason, "state shrank to 40%, below the 50% floor (1000 to 400 bytes)");
}

#[test]
fn the_version_of_a_document_and_the_form_of_the_store_are_two_numbers() {
    // If the version of a document and the form of the store were taken for each
    // other, a new version of the client would look like a migration of the store,
    // and an update of the app would lock out every device. The table checks each
    // number alone; this case holds them against each other.
    assert!(formats::serve_verdict(Some(1), Some(1)).expect("gueltig").accepted,
            "eine weit vorausliegende Dokumentfassung sagt nichts ueber das Bedienen");
    assert!(!formats::write_verdict(Some(9), Some(1)).expect("gueltig").accepted);

    assert!(!formats::serve_verdict(Some(9), Some(1)).expect("gueltig").accepted,
            "eine weit vorausliegende Speichergestalt sagt nichts ueber das Schreiben");
    assert!(formats::write_verdict(Some(1), Some(1)).expect("gueltig").accepted);

    // A missing version of the writer beside a stored one that is there. Reading it
    // as 1 in silence would let every client that forgets the field write over
    // everything.
    assert!(formats::write_verdict(Some(3), None).is_err());
    assert!(formats::write_verdict(Some(3), Some(0)).is_err());
    assert!(formats::serve_verdict(Some(4), None).is_err());
}

#[test]
fn nothing_over_nothing_is_accepted() {
    // The table knows "stored empty, something comes" and not "empty over empty".
    // Checking the empty arrival first would refuse here and defend an empty store
    // against the one who uses it.
    let u = admission::admit(Some(0), 0, false, admission::DEFAULT_SHRINK_FLOOR)
        .expect("gueltig");
    assert!(u.accepted, "leer ueber leer verliert nichts: {}", u.reason);
    assert_eq!(u.reason, "stored state was empty, 0 bytes accepted");
}

#[test]
fn a_share_just_under_the_floor_does_not_read_as_the_floor() {
    for (stored, incoming, floor, shown) in [
        (1000, 499, 0.5, "just under 50%"), (1_000_000, 499_999, 0.5, "just under 50%"),
        (1000, 949, 0.95, "just under 95%"), (1000, 494, 0.5, "49%"),
    ] {
        let v = admission::admit(Some(stored), incoming, false, floor).unwrap();
        assert!(!v.accepted);
        assert!(v.reason.starts_with(&format!("state shrank to {shown}, below the ")), "{}", v.reason);
    }
    assert!(admission::admit(Some(1000), 500, false, 0.5).unwrap().accepted, "the floor itself is enough");
}
