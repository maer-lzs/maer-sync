// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The contract, held against what this service does.
//!
//! A side that only holds its file against its own constant stays green while the
//! other one moves. So the paths, status values, headers and fields are read out
//! of the code and out of the contract, and both directions are asked.

mod common;

use common::Tokens;
use maer_sync::contract::{self, declared, digest_of, DIGEST, VERSION};
use maer_sync::{paths, writes};

/// A line of the block together with its addition line (`additions-<key>`):
/// what the service answers is version 6 plus its additions.
fn samt_ergaenzungen(block: &std::collections::BTreeMap<String, Vec<String>>, key: &str) -> Vec<String> {
    let mut v = block.get(key).cloned().unwrap_or_default();
    v.extend(block.get(&format!("additions-{key}")).cloned().unwrap_or_default());
    v
}

fn vertrag() -> Vec<u8> {
    std::fs::read("CONTRACT.md").expect("CONTRACT.md liegt neben dem Zweig")
}

#[test]
fn the_contract_has_the_digest_this_service_expects() {
    assert_eq!(digest_of(&vertrag()), DIGEST,
               "der Vertrag ist nicht der, den dieser Bau bedient");
}

#[test]
fn the_contract_names_the_version_this_service_speaks() {
    let text = String::from_utf8(vertrag()).expect("UTF-8");
    let block = declared(&text).expect("der Vertrag hat einen maschinenlesbaren Block");
    assert_eq!(block.get("version").map(|v| v.as_slice()), Some(&[VERSION.to_string()][..]),
               "der Vertrag nennt eine andere Fassung als dieser Bau bedient");
}

#[test]
fn the_contract_names_the_verdicts_of_a_write_and_the_paths_of_documents() {
    // Not "the contract is unchanged" but "what the code does is named in it".
    // Without this the contract could be unchanged and still not kept.
    let text = String::from_utf8(vertrag()).expect("UTF-8");
    let block = declared(&text).unwrap();
    let status = block.get("status").expect("der Vertrag nennt Statuswerte");
    for s in [writes::WRITTEN, writes::STALE, writes::REFUSED] {
        assert!(status.contains(&s.to_string()),
                "dieser Bau antwortet mit {s}, der Vertrag nennt es nicht");
    }
    let pfade = block.get("paths").expect("der Vertrag nennt Pfade");
    for p in ["/v1/doc", "/v1/docs"] {
        assert!(pfade.contains(&p.to_string()), "Pfad {p} fehlt im Vertrag");
    }
    // The form of a path here fits the paths the contract names.
    assert_eq!(paths::parse_document_path("/v1/doc/stands").as_deref(), Some("stands"));
    assert_eq!(paths::parse_listing_path("/v1/docs/stands").as_deref(), Some("stands"));
}

#[test]
fn a_contract_without_its_block_is_noticed() {
    // The empty case must not be an empty map: every check over it would be green
    // without having measured anything.
    assert!(declared("nur Prosa, kein Block").is_none());
    assert!(declared("<!-- maer-sync-contract\n-->").is_none());
    assert!(contract::declared("<!-- maer-sync-contract\nversion: 5\n-->").is_some());
}

// --------------------------------------------------------------------------
// The code is read, not a list kept by hand, which forgets.
//
// Every scan first shows that it sees what the contract names. One that finds
// less does not see everything, and what it says about the rest means nothing.

/// The code without its comments: what a comment names, nobody answers and
/// nobody reads.
fn code_of(text: &str) -> String {
    let mut out = String::new();
    let (mut quoted, mut chars) = (false, text.chars().peekable());
    while let Some(c) = chars.next() {
        match c {
            '\\' if quoted => { out.push(c); out.extend(chars.next()); continue; }
            // The character literal of a quote opens no text.
            '\'' if !quoted && chars.peek() == Some(&'"') => { out.push(c); out.extend(chars.next()); continue; }
            '"' => quoted = !quoted,
            '/' if !quoted && chars.peek() == Some(&'/') => {
                while chars.peek().is_some_and(|c| *c != '\n') { chars.next(); }
                continue;
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

/// Every whole path literal, whatever version it begins with.
fn paths_in(text: &str) -> std::collections::BTreeSet<String> {
    text.match_indices("\"/v").filter_map(|(i, _)| {
        let rest = &text[i + 1..];
        let path = &rest[..rest.find('"')?];
        let after = path[2..].trim_start_matches(|c: char| c.is_ascii_digit());
        (after.starts_with('/') && after.len() < path.len() - 2).then(|| path.to_string())
    }).collect()
}

#[test]
fn the_scans_see_what_the_service_says_and_not_what_it_talks_about() {
    let code = code_of(r#"
        // "/v2/spoken-of", grund(418, "x"), "if-spoken"
        let u = "http://x"; let q = '"'; // "/v1/also-spoken-of"
        if a.path == "/v2/new" || a.path == "/v1/old" { return einfach(451, satz) }
        a.headers.get("if-read"); "a \" // still text""#);
    assert_eq!(paths_in(&code).into_iter().collect::<Vec<_>>(), ["/v1/old", "/v2/new"]);
    assert_eq!(zahlen_hinter(&code, ANSWERS).into_iter().collect::<Vec<_>>(), ["451"]);
    assert!(names_header(&code, "If-Read") && !names_header(&code, "If-Spoken") && !names_header(&code, "If"));
    assert!(code.contains("http://x") && code.contains("// still text"), "{code}");
}

/// Whether this header stands in the code as a literal of its own.
fn names_header(code: &str, name: &str) -> bool {
    code.to_lowercase().contains(&format!("\"{}\"", name.to_lowercase()))
}

/// The doors through which a status leaves the service.
const ANSWERS: &[&str] = &["grund", "als_json", "als_bytes", "leer", "einfach", ".status"];

/// The code of the service as text. Not `tests/`: the question is what the
/// service does and not what its tests mention.
fn quelltext() -> String {
    let mut aus = String::new();
    let mut dateien: Vec<_> = std::fs::read_dir("src").expect("src/")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "rs").unwrap_or(false))
        .collect();
    dateien.sort();
    assert!(dateien.len() >= 10, "src/ ist zu klein, hier wird nichts gemessen");
    for p in dateien {
        aus.push_str(&code_of(&std::fs::read_to_string(&p).expect("lesbar")));
        aus.push('\n');
    }
    aus
}

/// Every number of three digits that stands right behind one of these names and
/// an opening bracket.
fn zahlen_hinter(text: &str, namen: &[&str]) -> std::collections::BTreeSet<String> {
    let mut aus = std::collections::BTreeSet::new();
    for name in namen {
        let muster = format!("{name}(");
        let mut i = 0;
        while let Some(pos) = text[i..].find(&muster) {
            let start = i + pos + muster.len();
            let ziffern: String = text[start..].chars().take_while(|c| c.is_ascii_digit()).collect();
            // Exactly three digits and no other one behind them: `4401` is a closing
            // code and not the status 440.
            if ziffern.len() == 3 {
                aus.insert(ziffern);
            }
            i = start;
        }
    }
    aus
}

/// Status values that come from a named constant (`pub const STALE: u16 = 412;`).
fn zahlen_als_konstante(text: &str) -> std::collections::BTreeSet<String> {
    let mut aus = std::collections::BTreeSet::new();
    for zeile in text.lines() {
        let z = zeile.trim();
        if !z.starts_with("pub const ") || !z.contains(": u16 = ") {
            continue;
        }
        if let Some((_, rest)) = z.split_once(": u16 = ") {
            let ziffern: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if ziffern.len() == 3 {
                aus.insert(ziffern);
            }
        }
    }
    aus
}

/// The status values the service answers with, in both forms: at the door of an
/// answer and as a named constant.
fn beantwortete_status() -> std::collections::BTreeSet<String> {
    let text = quelltext();
    let mut aus = zahlen_hinter(&text, ANSWERS);
    aus.extend(zahlen_als_konstante(&text));
    aus
}

/// Status values the service answers with and the list of the contract does not
/// name, each with its reason. The list closes both ways: an entry nothing
/// answers with is as wrong as a missing one.
const AUSSERHALB_DER_LISTE: &[(&str, &str)] = &[
    ("403", "the contract tells of 403 in its text about `/v1/changes` and not in \
its list: a socket that may not open is refused with it before the upgrade"),
    ("500", "the contract tells of 500 in its text and not in its list: any path \
that needs the store answers it when the store fails"),
];

/// Paths the service answers and the contract does not name, each with its
/// reason. It closes both ways, as above.
const AUSSERHALB_DER_PFADE: &[(&str, &str)] = &[
    ("/v1/key", "version 6 takes this path out of the list, and so the service has \
to know it: it answers 404 to every method before anything else. Without a \
branch of its own it would run into the check of the token and answer 401, and \
only a 404 stops an app of version 5 before it sends a password"),
];

#[test]
fn every_path_the_contract_names_is_in_the_code() {
    let text = quelltext();
    let vertragstext = String::from_utf8(vertrag()).expect("UTF-8");
    let block = declared(&vertragstext).expect("der Vertrag hat seinen Block");
    let wege = &samt_ergaenzungen(&block, "paths");
    assert!(wege.len() >= 7, "der Vertrag nennt nur {} Pfade", wege.len());
    for weg in wege {
        // Two forms, because the service builds its paths in two ways: as a whole
        // literal, and in parts (`sorte_aus(path, "doc")` with the version as a
        // constant). A scan for the first alone would never find `/v1/doc`.
        let ganz = text.contains(&format!("\"{weg}\""));
        let zerlegt = weg.strip_prefix("/v1/")
            .map(|rest| text.contains(&format!("\"{rest}\"")))
            .unwrap_or(false);
        assert!(ganz || zerlegt,
                "der Vertrag verspricht {weg} und diese Umsetzung kennt ihn nicht");
    }
}

#[test]
fn every_path_in_the_code_is_named_or_has_its_reason() {
    let text = quelltext();
    let vertragstext = String::from_utf8(vertrag()).expect("UTF-8");
    let block = declared(&vertragstext).expect("Block");
    let alle_wege = samt_ergaenzungen(&block, "paths");
    let genannt: std::collections::BTreeSet<&String> = alle_wege.iter().collect();

    let gefunden = paths_in(&text);
    // A scan that does not see the named paths says nothing about the others.
    let ganz_genannte: Vec<&&String> = genannt.iter()
        .filter(|w| text.contains(&format!("\"{w}\"")))
        .collect();
    assert!(ganz_genannte.len() >= 5,
            "dieser Scan findet nur {} der genannten Pfade als ganzes Literal, \
er sieht also zu wenig", ganz_genannte.len());

    let mit_grund: std::collections::BTreeSet<&str> =
        AUSSERHALB_DER_PFADE.iter().map(|(w, _)| *w).collect();
    let ungenannt: Vec<&String> = gefunden.iter()
        .filter(|w| !genannt.contains(w) && !mit_grund.contains(w.as_str()))
        .collect();
    assert!(ungenannt.is_empty(),
            "Wege, die diese Umsetzung beantwortet und der Vertrag nicht nennt: {ungenannt:?}");

    // The other direction of the exceptions.
    let ohne_gegenstand: Vec<&str> = AUSSERHALB_DER_PFADE.iter()
        .map(|(w, _)| *w)
        .filter(|w| !gefunden.contains(*w))
        .collect();
    assert!(ohne_gegenstand.is_empty(),
            "die Ausnahmeliste nennt {ohne_gegenstand:?}, und diese Umsetzung kennt den Weg gar nicht");
    for (w, grund) in AUSSERHALB_DER_PFADE {
        assert!(!genannt.iter().any(|g| g.as_str() == *w),
                "{w} steht in der Ausnahmeliste UND im Vertrag; eines von beiden ist alt");
        assert!(grund.len() > 40, "jede Ausnahme traegt ihren Grund, nicht nur ihren Weg");
    }
}

#[test]
fn every_status_the_contract_names_is_answered() {
    let vertragstext = String::from_utf8(vertrag()).expect("UTF-8");
    let block = declared(&vertragstext).expect("Block");
    let genannt = &samt_ergaenzungen(&block, "status");
    assert!(genannt.len() >= 10, "der Vertrag nennt nur {} Statuswerte", genannt.len());
    let beantwortet = beantwortete_status();
    let fehlen: Vec<&String> = genannt.iter().filter(|s| !beantwortet.contains(*s)).collect();
    assert!(fehlen.is_empty(),
            "der Vertrag verspricht {fehlen:?}, und diese Umsetzung antwortet nie damit");
}

#[test]
fn every_status_in_the_code_is_named_or_has_its_reason() {
    let vertragstext = String::from_utf8(vertrag()).expect("UTF-8");
    let block = declared(&vertragstext).expect("Block");
    let alle_status = samt_ergaenzungen(&block, "status");
    let genannt: std::collections::BTreeSet<&String> = alle_status.iter().collect();
    let beantwortet = beantwortete_status();

    // First that the scan sees everything the contract names.
    let fehlen: Vec<&&String> = genannt.iter().filter(|s| !beantwortet.contains(**s)).collect();
    assert!(fehlen.is_empty(),
            "dieser Scan sieht {fehlen:?} nicht, die der Vertrag nennt; sein Schweigen \
ueber Ungenanntes bedeutet damit nichts");

    let mit_grund: std::collections::BTreeSet<&str> =
        AUSSERHALB_DER_LISTE.iter().map(|(s, _)| *s).collect();
    let ungenannt: Vec<&String> = beantwortet.iter()
        .filter(|s| !genannt.contains(s) && !mit_grund.contains(s.as_str()))
        .collect();
    assert!(ungenannt.is_empty(),
            "Statuswerte, die diese Umsetzung beantwortet und die weder im Vertrag \
noch in der Ausnahmeliste stehen: {ungenannt:?}. Ein Geraet trifft dann eine Zahl \
ohne Bedeutung.");

    // The other direction of the exceptions: an entry nothing answers with.
    let ohne_gegenstand: Vec<&str> = AUSSERHALB_DER_LISTE.iter()
        .map(|(s, _)| *s)
        .filter(|s| !beantwortet.contains(*s))
        .collect();
    assert!(ohne_gegenstand.is_empty(),
            "die Ausnahmeliste nennt {ohne_gegenstand:?}, und diese Umsetzung \
antwortet gar nicht damit");
    for (_, grund) in AUSSERHALB_DER_LISTE {
        assert!(grund.len() > 40, "jede Ausnahme traegt ihren Grund, nicht nur ihre Zahl");
    }
}

#[test]
fn every_header_the_contract_names_is_in_the_code() {
    let text = quelltext();
    let vertragstext = String::from_utf8(vertrag()).expect("UTF-8");
    let block = declared(&vertragstext).expect("Block");
    let kopfzeilen = &samt_ergaenzungen(&block, "headers");
    assert!(kopfzeilen.len() >= 6, "nur {} Kopfzeilen genannt", kopfzeilen.len());
    for k in kopfzeilen {
        assert!(names_header(&text, k),
                "der Vertrag verspricht die Kopfzeile {k} und hier liest sie niemand");
    }
}

/// The announcement of the socket, measured and not looked for in the text: the
/// words `kind`, `scope` and `version` stand in the code for other reasons too,
/// so a search would stay green over a field with another name.
#[test]
fn the_announcement_has_the_fields_the_contract_names() {
    // What the contract promises, read from its line.
    let vertragstext = String::from_utf8(vertrag()).expect("UTF-8");
    let zeile = vertragstext.lines()
        .map(|z| z.trim())
        .find(|z| z.starts_with("{\"kind\""))
        .expect("der Vertrag nennt die Gestalt der Ansage");
    let muster: serde_json::Value = serde_json::from_str(zeile).expect("die Zeile ist JSON");
    let mut versprochen: Vec<&str> = muster.as_object().expect("Objekt").keys()
        .map(|s| s.as_str()).collect();
    versprochen.sort();
    assert_eq!(versprochen, ["kind", "scope", "version"],
               "der Vertrag nennt eine andere Gestalt als dieser Zeuge kennt");

    // What the service really announces.
    let wo = std::env::temp_dir().join(format!("vertrag-ansage-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&wo);
    let mut laden = maer_sync::store::Store::open(
        wo.to_str().unwrap(), maer_sync::store::DEFAULT_KEEP, None).expect("Laden");
    laden.create_account("anna", "ein hinreichend langes geheimnis").expect("Konto");
    let zeichen = laden.issue_token("anna", "ein hinreichend langes geheimnis", "g1")
        .expect("Zeichen").expect("da");
    let mut app = maer_sync::wege::App::neu(laden);
    let gab = app.http(&maer_sync::wege::Anfrage::neu("PUT", "/v1/doc/playback")
        .mit_frage("scope=g1")
        .mit_kopf("authorization", &format!("Bearer {zeichen}"))
        .mit_kopf("x-maer-format", "1")
        .mit_koerper(b"{\"a\": 1}"));
    assert_eq!(gab.status, 200, "der Schrieb muss durchgehen, sonst misst dieser Fall nichts");
    assert_eq!(gab.ansagen.len(), 1, "genau eine Ansage je angenommenem Schrieb");

    let gesagt: serde_json::Value =
        serde_json::from_str(&gab.ansagen[0].text).expect("die Ansage ist JSON");
    let mut hat: Vec<&str> = gesagt.as_object().expect("Objekt").keys()
        .map(|s| s.as_str()).collect();
    hat.sort();
    assert_eq!(hat, versprochen,
               "die Ansage dieses Baus hat andere Felder als der Vertrag verspricht");
    let _ = std::fs::remove_file(&wo);
}


// ---------------------------------------------------------------- additions to version 6

/// The service speaks version 6 with the catalog: an addition never raises
/// the number, so every app in the field keeps
/// signing in.
#[test]
fn the_service_speaks_version_6_with_its_additions() {
    assert_eq!(VERSION, "6");
    let text = String::from_utf8(vertrag()).expect("UTF-8");
    let block = declared(&text).expect("Block");
    assert_eq!(block.get("version").map(|v| v.as_slice()), Some(&["6".to_string()][..]));
    assert_eq!(block.get("additions").cloned().unwrap_or_default(), contract::ADDITIONS.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(contract::ADDITIONS, ["katalog-1", "session-pq-1", "sign-out-1"]);
}

/// An addition names only what version 6 does not: a path, header or status
/// of an addition never stands in the lines of version 6, where the app's
/// fence would ask for it in the app's own code.
#[test]
fn additions_do_not_touch_version_6() {
    let text = String::from_utf8(vertrag()).expect("UTF-8");
    let block = declared(&text).expect("Block");
    for key in ["paths", "headers", "status"] {
        let own: std::collections::BTreeSet<&String> = block.get(key).map(|v| v.iter().collect()).unwrap_or_default();
        let added = block.get(&format!("additions-{key}")).cloned().unwrap_or_default();
        for a in &added {
            assert!(!own.contains(a), "{a} stands in {key} and in additions-{key}");
        }
    }
    let paths = block.get("paths").cloned().unwrap_or_default();
    let added = block.get("additions-paths").cloned().unwrap_or_default();
    assert!(added.contains(&"/v1/katalog".to_string()) && !paths.contains(&"/v1/katalog".to_string()));
    for path in ["/v2/session", "/v1/sign-out", "/v1/own-token"] {
        assert!(added.contains(&path.to_string()) && !paths.contains(&path.to_string()), "{path}");
    }
}

/// No text of this service calls the catalog "version 7" while the spoken
/// version is 6: the catalog is the
/// addition katalog-1, and a comment that says otherwise is the next wrong
/// bump waiting to happen.
#[test]
fn no_text_names_a_version_the_service_does_not_speak() {
    assert_eq!(VERSION, "6");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = vec![];
    let mut read = 0;
    for dir in ["src", "tests", "abruf/src", "abruf/tests"] {
        // A directory that cannot be read fails the fence: skipped, it would
        // leave the fence green without having looked.
        let entries = std::fs::read_dir(root.join(dir)).unwrap_or_else(|e| panic!("{dir}: {e}"));
        for e in entries {
            let p = e.unwrap().path();
            if p.extension().and_then(|x| x.to_str()) != Some("rs") || p.ends_with("tests/vertrag.rs") { continue; }
            read += 1;
            let text = std::fs::read_to_string(&p).unwrap().to_lowercase();
            for (i, line) in text.lines().enumerate() {
                if line.contains("version 7") || line.contains("fassung 7") {
                    found.push(format!("{}:{}", p.strip_prefix(root).unwrap().display(), i + 1));
                }
            }
        }
    }
    // A scan that reads far fewer files than there are has looked in the
    // wrong place.
    assert!(read >= 70, "only {read} files were read");
    assert!(found.is_empty(), "texts that name version 7: {found:?}");
}

// ---------------------------------------------------------------- always backwards compatible

fn text() -> String {
    String::from_utf8(vertrag()).expect("UTF-8")
}

/// The text of one section, from its heading to the next one.
fn abschnitt(text: &str, heading: &str) -> Option<String> {
    let start = text.find(&format!("\n## {heading}\n"))? + 1;
    let rest = &text[start + 3 + heading.len()..];
    let end = rest.find("\n## ").unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

#[test]
fn the_contract_carries_the_rule_of_backwards_compatibility() {
    let s = abschnitt(&text(), "Always backwards compatible").expect("the section is missing");
    for n in 1..=4 {
        assert!(s.lines().any(|l| l.starts_with(&format!("{n}. "))), "point {n} is missing");
    }
    assert!(!s.lines().any(|l| l.starts_with("5. ")), "more than four points");
    // The text wraps its lines; a sentence is looked for with its spaces made one.
    let flach = s.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flach.contains("states which of the four it touches"), "the line of every delivery is missing");
}

#[test]
fn the_rule_names_its_three_exceptions() {
    let s = abschnitt(&text(), "Always backwards compatible").expect("the section is missing");
    let flach = s.split_whitespace().collect::<Vec<_>>().join(" ");
    for name in ["`/v1/key`", "`X-Maer-Format`", "rolled back"] {
        assert!(flach.contains(name), "the exception {name} is not named");
    }
}

/// The fields a catalog row carries, as the paragraph that begins "A row
/// carries" names them in backticks; the words in brackets after a field
/// (its values) are not fields.
fn felder_im_vertrag(text: &str) -> std::collections::BTreeSet<String> {
    let start = text.find("A row carries").expect("the paragraph of the row");
    let end = start + text[start..].find("Rows come in").expect("the end of the paragraph");
    let mut flat = String::new();
    let mut depth = 0;
    for c in text[start..end].chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 => flat.push(c),
            _ => {}
        }
    }
    flat.split('`').skip(1).step_by(2).map(str::to_string).collect()
}

#[test]
fn every_field_of_a_catalog_row_stands_in_the_contract() {
    use maer_sync::katalog::{Katalog, Row};
    let d = std::env::temp_dir().join(format!("vertrag-zeile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let katalog = d.join("katalog.db").to_string_lossy().into_owned();
    let mut k = Katalog::open(&katalog).unwrap();
    // A row with every field set, so the answer shows all of them.
    k.write_run("librivox", &[Row {
        quelle: "librivox".into(), id: "lva:x".into(), art: "hoerbuch".into(), titel: Some("T".into()),
        urheber: Some("U".into()), sprache: Some("eng".into()), jahr: Some(1900), rechte_kennung: "pd".into(),
        rechte_url: Some("http://example.org/pd".into()), laden: true, reihen: vec!["r".into()],
        auch: vec!["a".into()], tief: Some("{\"x\": 1}".into()), beliebt_stufe: Some(1),
    }], false).unwrap();
    k.close_clean().unwrap();
    let mut laden = maer_sync::store::Store::open(
        d.join("s.sqlite").to_str().unwrap(), maer_sync::store::DEFAULT_KEEP, None).unwrap();
    laden.create_account("anna", "ein hinreichend langes geheimnis").unwrap();
    let zeichen = laden.issue_token("anna", "ein hinreichend langes geheimnis", "g1").unwrap().unwrap();
    let mut app = maer_sync::wege::App::neu(laden).mit_katalog(&katalog);
    app.plain_ways = true;
    let a = app.http(&maer_sync::wege::Anfrage::neu("GET", "/v1/katalog/librivox")
        .mit_kopf("authorization", &format!("Bearer {zeichen}")));
    assert_eq!(a.status, 200);
    let v = a.als_json().unwrap();
    let geschrieben: std::collections::BTreeSet<String> =
        v["zeilen"][0].as_object().unwrap().keys().cloned().collect();
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(felder_im_vertrag(&text()), geschrieben,
               "the fields the contract names for a row and the fields the service writes differ");
}

#[test]
fn a_write_at_an_older_format_is_409_and_the_contract_says_so() {
    let wo = std::env::temp_dir().join(format!("vertrag-form-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&wo);
    let mut laden = maer_sync::store::Store::open(wo.to_str().unwrap(), maer_sync::store::DEFAULT_KEEP, None).unwrap();
    laden.create_account("anna", "ein hinreichend langes geheimnis").unwrap();
    let zeichen = laden.issue_token("anna", "ein hinreichend langes geheimnis", "g1").unwrap().unwrap();
    let mut app = maer_sync::wege::App::neu(laden);
    let schrieb = |form: &str, etag: Option<&str>| {
        let mut a = maer_sync::wege::Anfrage::neu("PUT", "/v1/doc/playback").mit_frage("scope=g1")
            .mit_kopf("authorization", &format!("Bearer {zeichen}"))
            .mit_kopf("x-maer-format", form).mit_koerper(b"{\"a\": 1, \"b\": 2}");
        if let Some(e) = etag {
            a = a.mit_kopf("if-match", e);
        }
        a
    };
    let neu = app.http(&schrieb("2", None));
    assert_eq!(neu.status, 200, "the first write at format 2 must pass, or this case measures nothing");
    let etag = neu.kopf("etag").expect("ETag").to_string();
    let alt = app.http(&schrieb("1", Some(&etag)));
    let _ = std::fs::remove_file(&wo);
    assert_eq!(alt.status, 409, "a write at format 1 over format 2");
    let zeile = text().lines().find(|l| l.starts_with("| 409 |")).expect("the line of 409").to_string();
    assert!(zeile.contains("`X-Maer-Format`"), "the contract names only the shrink for 409: {zeile}");
}
