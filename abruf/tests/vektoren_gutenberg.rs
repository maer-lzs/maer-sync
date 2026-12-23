// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The reader of the Gutenberg dump against the fixtures of the app, which come
//! byte for byte from the app's tests: the excerpt of `pg_catalog.csv` and
//! the 132 music works with their art-music verdict.

use std::path::PathBuf;

use maer_sync_abruf::gutenberg::{is_art_music, is_music, parts, rows_from_catalog, Parts};
use serde_json::Value;

fn vektor(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../vektoren/katalog/gutenberg").join(name)
}

fn auszug() -> Vec<u8> {
    std::fs::read(vektor("pg_catalog-excerpt.csv")).unwrap()
}

#[test]
fn only_sound_works_become_rows() {
    let rows = rows_from_catalog(&auszug()).unwrap();
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["gut:3002", "gut:5884"], "the excerpt holds two works of type Sound among fifteen");
    for r in &rows {
        assert_eq!(r.quelle, "gutenberg");
        assert_eq!(r.art, "hoerbuch", "the kind stays a book");
    }
}

#[test]
fn a_title_keeps_its_commas_and_quotes() {
    let rows = rows_from_catalog(&auszug()).unwrap();
    assert_eq!(rows[0].titel.as_deref(), Some("Society's Child (audiofile)"));
    assert_eq!(rows[1].titel.as_deref(), Some("The Flying Saucers are Real"));
}

#[test]
fn a_dump_without_its_columns_is_refused() {
    let ohne_klasse = b"Text#,Type,Issued,Title,Language,Authors,Subjects,Bookshelves\n3002,Sound,2002-01-01,T,en,A,S,\n";
    assert!(rows_from_catalog(ohne_klasse).is_err(), "a dump without LoCC");
    let ohne_kopf = b"3002,Sound,2002-01-01,T,en,A,S,M,\n";
    assert!(rows_from_catalog(ohne_kopf).is_err(), "a dump without its header");
    assert!(rows_from_catalog(b"").is_err(), "an empty dump");
}

#[test]
fn music_is_the_class_m() {
    for (locc, want) in [(Some("M"), true), (Some(" M "), true), (Some("M; PS"), true),
                         (Some("ML"), false), (Some("PR"), false), (Some(""), false), (None, false)] {
        assert_eq!(is_music(locc), want, "{locc:?}");
    }
}

#[test]
fn the_parts_of_a_work() {
    let p = |c: Option<&str>, s: Option<&str>| Parts { composer: c.map(str::to_string), performer: s.map(str::to_string) };
    assert_eq!(parts(Some("Edison Concert Band; Liszt, Franz, 1811-1886 [Composer]")), p(Some("Franz Liszt"), Some("Edison Concert Band")));
    assert_eq!(parts(Some("United States Marine Band [Performer]; Sousa, John Philip, 1854-1932 [Composer]")), p(Some("John Philip Sousa"), Some("United States Marine Band")));
    assert_eq!(parts(Some("Ian, Janis, 1951- [Performer]")), p(Some("Janis Ian"), None));
    assert_eq!(parts(Some("")), p(None, None));
    assert_eq!(parts(None), p(None, None));
}

#[test]
fn a_music_row_names_music_and_art_music_in_tief() {
    let rows = rows_from_catalog(&auszug()).unwrap();
    let tief = |i: usize| -> Value { serde_json::from_str(rows[i].tief.as_deref().expect("tief")).unwrap() };
    // 3002 is music (class M), popular, not art music; its urheber leads.
    assert_eq!(tief(0)["musik"], Value::Bool(true));
    assert_eq!(tief(0)["kunstmusik"], Value::Bool(false));
    assert_eq!(rows[0].urheber.as_deref(), Some("Janis Ian"));
    // 5884 is no music: musik false and no kunstmusik at all.
    assert_eq!(tief(1)["musik"], Value::Bool(false));
    assert!(tief(1).get("kunstmusik").is_none(), "{}", tief(1));
}

#[test]
fn the_132_works_of_the_fixture() {
    let alle: Value = serde_json::from_slice(&std::fs::read(vektor("art-music.json")).unwrap()).unwrap();
    let faelle = alle["faelle"].as_array().unwrap();
    assert_eq!(faelle.len(), 132);
    let mut ja = 0;
    for f in faelle {
        let subjects: Vec<String> = f["subjects"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
        let want = f["kunstmusik"].as_bool().unwrap();
        ja += usize::from(want);
        assert_eq!(is_art_music(&subjects, f["authors"].as_str()), want, "{}", f["id"]);
    }
    assert_eq!(ja, 28);
}

#[test]
fn the_edges_of_art_music() {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert!(!is_art_music(&s(&["Operas -- Excerpts", "Popular music -- 1901-1910"]), None), "an opera with a light heading");
    assert!(!is_art_music(&s(&[]), Some("Verdi, Giuseppe, 1813-1901 [Composer]; Caruso, Enrico [Performer]")), "a composer who died 1901");
    assert!(is_art_music(&s(&[]), Some("Liszt, Franz, 1811-1886 [Composer]")), "a composer who died before 1900, no heading");
    assert!(is_art_music(&s(&["Piano music"]), None), "a heading of the art list");
}

fn dump(zeile: &str) -> Vec<u8> {
    format!("Text#,Type,Issued,Title,Language,Authors,Subjects,LoCC,Bookshelves\n{zeile}\n").into_bytes()
}

#[test]
fn a_row_of_the_dump_field_by_field() {
    let r = &rows_from_catalog(&dump(r#" 12 ,Sound,2003-01-01,Air, en ,"Bach, Johann Sebastian, 1685-1750 [Composer]; Doe, Jane [Performer]",Sonatas; Suites,M,Piano music"#)).unwrap()[0];
    assert_eq!((r.id.as_str(), r.titel.as_deref(), r.urheber.as_deref(), r.sprache.as_deref()),
               ("gut:12", Some("Air"), Some("Johann Sebastian Bach"), Some("en")));
    // The dump states no rights: nothing is loaded on its word.
    assert_eq!((r.rechte_kennung.as_str(), r.laden, r.jahr), ("unbekannt", false, None));
    let tief: Value = serde_json::from_str(r.tief.as_deref().unwrap()).unwrap();
    assert_eq!(tief, serde_json::json!({"musik": true, "kunstmusik": true, "komponist": "Johann Sebastian Bach", "interpret": "Jane Doe"}));
    let leer = &rows_from_catalog(&dump("13,Sound,,,,,,,")).unwrap()[0];
    assert_eq!((leer.titel.clone(), leer.urheber.clone(), leer.sprache.clone()), (None, None, None));
    // The kind is `Sound` as it stands, and a shelf heading counts as a subject.
    assert!(rows_from_catalog(&dump("14,sound,,T,en,A,,M,")).unwrap().is_empty());
    let shelf = |s: &str| rows_from_catalog(&dump(&format!("15,Sound,,T,en,A,,M,{s}"))).unwrap()[0].tief.clone().unwrap().contains("\"kunstmusik\":true");
    assert!(shelf("Masses") && !shelf("") && !shelf("Masses; Jazz"));
}

#[test]
fn a_dump_with_a_broken_number_is_refused_whole() {
    for n in ["", "12a", "-3", "1.5"] {
        assert_eq!(rows_from_catalog(&dump(&format!("1,Sound,,T,en,A,,M,\n{n},Sound,,T,en,A,,M,"))),
                   Err(maer_sync_abruf::archive::ReadError::Unreadable("a work without a number in record 2".into())), "{n:?}");
    }
    // A text is not read, so its number does not matter; shelves may lack.
    assert_eq!(rows_from_catalog(&dump("x,Text,,T,en,A,,M,\n1,Sound,,T,en,A,,M,")).unwrap().len(), 1);
    assert_eq!(rows_from_catalog(b"Text#,Type,Title,Language,Authors,Subjects,LoCC\n1,Sound,T,en,A,,M\n").unwrap().len(), 1);
}

#[test]
fn a_composer_counts_as_old_up_to_1899() {
    let kunst = |a: &str| is_art_music(&[], Some(a));
    assert!(kunst("X, Y, 1820-1899 [Composer]"));
    assert!(!kunst("X, Y, 1820-1900 [Composer]"));
    assert!(!kunst("X, Y, 1820-1899 [Performer]"));
    assert!(!kunst("X, Y, 1820- [Composer]"));
    assert!(kunst("A, B, 1950- [Performer]; X, Y, 1820-1899 [Composer]"));
}

#[test]
fn a_name_is_spoken_with_its_title_and_generation() {
    let c = |a: &str| parts(Some(a)).composer;
    assert_eq!(c("Sullivan, Arthur, Sir, 1842-1900").as_deref(), Some("Sir Arthur Sullivan"));
    assert_eq!(c("King, Martin (Martin Luther), Jr., 1929-1968").as_deref(), Some("Martin King Jr."));
    assert_eq!(c("Doe, Jane, active 1900").as_deref(), Some("Jane Doe"));
    assert_eq!(c("Librivox").as_deref(), Some("Librivox"));
    // A parenthesis that opens nothing is a letter like any other.
    assert_eq!(c("Doe), Jane").as_deref(), Some("Jane Doe)"));
    // No composer: the first performer leads, a mere writer only when alone.
    assert_eq!(parts(Some("Roe, R. [Translator]; Doe, Jane [Conductor]; Poe, E.")),
               Parts { composer: Some("Jane Doe".into()), performer: Some("E. Poe".into()) });
    assert_eq!(parts(Some("Roe, R. [Translator]")), Parts { composer: Some("R. Roe".into()), performer: None });
}
