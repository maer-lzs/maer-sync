// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The readers of Musopen (Wikimedia Commons) and Radio Browser against the
//! shared vectors, and their rules as tables. Pure: no request is made here.

use std::path::{Path, PathBuf};

use maer_sync::katalog::Row;
use maer_sync_abruf::musopen::{self, MusopenFehler};
use maer_sync_abruf::radio;
use serde_json::{json, Value};

fn root(q: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("vektoren").join("katalog").join(q)
}

fn cases(q: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(root(q)).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    v.sort();
    v
}

fn read(p: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

fn opt(v: &Value) -> Option<String> { v.as_str().map(str::to_string) }
fn strings(v: &Value) -> Vec<String> { v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect() }

fn expected(v: &Value) -> Row {
    Row {
        quelle: v["quelle"].as_str().unwrap().into(), id: v["id"].as_str().unwrap().into(), art: v["art"].as_str().unwrap().into(),
        titel: opt(&v["titel"]), urheber: opt(&v["urheber"]), sprache: opt(&v["sprache"]), jahr: v["jahr"].as_i64(),
        rechte_kennung: v["rechte"]["kennung"].as_str().unwrap().into(), rechte_url: opt(&v["rechte"]["url"]),
        laden: v["laden"].as_bool().unwrap(), reihen: strings(&v["reihen"]), auch: strings(&v["auch"]),
        tief: if v["tief"].is_null() { None } else { Some(v["tief"].to_string()) }, beliebt_stufe: None,
    }
}

/// Compare rows with `tief` as JSON, not as text.
fn same(got: &[Row], want: &[Row]) -> bool {
    let norm = |r: &Row| { let mut r = r.clone(); r.tief = r.tief.as_deref().map(|t| serde_json::from_str::<Value>(t).unwrap().to_string()); r };
    got.iter().map(norm).collect::<Vec<_>>() == want.iter().map(norm).collect::<Vec<_>>()
}

// ---------------------------------------------------------------- Musopen

#[test]
fn musopen_rows_match_the_vectors() {
    let all = cases("musopen");
    assert_eq!(all.len(), 13);
    for dir in all {
        let a = std::fs::read(dir.join("antwort.json")).unwrap();
        let want: Vec<Row> = read(&dir.join("erwartet.json"))["zeilen"].as_array().unwrap().iter().map(expected).collect();
        let got = musopen::rows_from_answer(&a).unwrap_or_else(|e| panic!("{}: {e:?}", dir.display())).zeilen;
        assert!(same(&got, &want), "{}:\n got  {got:?}\n want {want:?}", dir.display());
    }
}

fn info(mime: Option<&str>, url: &str, derivatives: Value, licence: &str) -> Value {
    json!({"mime": mime, "url": url, "derivatives": derivatives,
           "extmetadata": {"License": {"value": licence}, "LicenseShortName": {"value": licence}}})
}

/// The index takes exactly the files the app takes (iOS
/// `MusopenCatalog.recording`), in its order: a sound at all, then the
/// licence, then a form the player takes; and it plays what the app plays:
/// the MP3 Commons derives, else an MP3 original without its query.
#[test]
fn playable_form_as_the_app() {
    use musopen::Dropped::*;
    let mp3 = json!([{"src": "https://upload.wikimedia.org/t/a.ogg.mp3", "type": "audio/mpeg", "transcodekey": "mp3"}]);
    let only_ogg = json!([{"src": "https://upload.wikimedia.org/t/a.flac.ogg", "type": "audio/ogg; codecs=\"vorbis\"", "transcodekey": "ogg"}]);
    let video = json!([{"src": "https://upload.wikimedia.org/t/a.ogv.webm", "type": "video/webm; codecs=\"vp9\"", "transcodekey": "240p.vp9.webm"},
                       {"src": "https://upload.wikimedia.org/t/a.ogv.mp3", "type": "audio/mpeg", "transcodekey": "mp3"}]);
    let by_type = json!([{"src": "https://upload.wikimedia.org/t/b.mp3", "type": "audio/mpeg"}]);
    let o = "https://upload.wikimedia.org/o/a";
    let table: Vec<(Value, Result<&str, musopen::Dropped>)> = vec![
        (info(Some("application/ogg"), &format!("{o}.ogg"), mp3.clone(), "pd"), Ok("https://upload.wikimedia.org/t/a.ogg.mp3")),
        (info(Some("audio/flac"), &format!("{o}.flac"), mp3.clone(), "cc0"), Ok("https://upload.wikimedia.org/t/a.ogg.mp3")),
        (info(Some("audio/x-flac"), &format!("{o}.flac"), by_type, "cc0"), Ok("https://upload.wikimedia.org/t/b.mp3")),
        (info(Some("audio/mpeg"), &format!("{o}.mp3?utm_source=commons#t=2"), json!([]), "pd"), Ok("https://upload.wikimedia.org/o/a.mp3#t=2")),
        (info(Some("audio/mpeg"), &format!("{o}.mp3"), json!([]), "pd"), Ok("https://upload.wikimedia.org/o/a.mp3")),
        (info(Some("audio/flac"), &format!("{o}.flac"), only_ogg, "pd"), Err(NoPlayableForm)),
        (info(Some("audio/flac"), &format!("{o}.flac"), json!([]), "pd"), Err(NoPlayableForm)),
        (info(Some("application/ogg"), &format!("{o}.ogv"), video, "pd"), Err(NotAudio)),
        (info(Some("video/webm"), &format!("{o}.webm"), mp3.clone(), "pd"), Err(NotAudio)),
        (info(Some("image/png"), &format!("{o}.png"), json!([]), "pd"), Err(NotAudio)),
        (info(None, &format!("{o}.ogg"), mp3.clone(), "pd"), Err(NotAudio)),
        (info(Some("application/ogg"), &format!("{o}.ogg"), mp3.clone(), "cc-by-sa-3.0"), Err(Licence)),
        // Not a rule of the app: the address the device plays is on Commons.
        (info(Some("application/ogg"), &format!("{o}.ogg"), json!([{"src": "https://example.org/a.mp3", "type": "audio/mpeg", "transcodekey": "mp3"}]), "pd"), Err(ForeignHost)),
    ];
    for (vi, want) in table {
        assert_eq!(musopen::playable(&vi).as_deref().map_err(|e| *e), want, "{vi}");
    }
    // Every row of the vectors plays the address its answer derives.
    for dir in cases("musopen") {
        for r in musopen::rows_from_answer(&std::fs::read(dir.join("antwort.json")).unwrap()).unwrap().zeilen {
            let t: Value = serde_json::from_str(r.tief.as_deref().unwrap()).unwrap();
            assert!(t["spuren"][0]["adresse"].as_str().unwrap().ends_with(".mp3"), "{}: {t}", dir.display());
        }
    }
}

#[test]
fn musopen_licence_as_the_app() {
    let table: [(Option<&str>, Option<&str>, Option<&str>); 9] = [
        (Some("pd"), Some("Public domain"), Some("pd")),
        (Some("PD"), Some("Public Domain"), Some("pd")),
        (Some("cc0"), Some("CC0"), Some("cc0")),
        (None, Some("PDM-owner"), Some("pdm")),
        (Some(""), Some("PDM-owner"), Some("pdm")),
        (Some("cc-by-3.0"), Some("PDM-owner"), None),
        (Some("cc-by-sa-3.0"), Some("CC BY-SA 3.0"), None),
        (Some("attribution"), Some("Attribution"), None),
        (None, Some("FAL"), None),
    ];
    for (stated, short, mark) in table {
        assert_eq!(musopen::licence(stated, short), mark, "{stated:?} {short:?}");
    }
}

/// The cases of iOS `MovementNumberTests` (1d254baa).
#[test]
fn musopen_movement_number_as_the_app() {
    let table: [(&str, Option<i64>); 14] = [
        ("Suite - IX. Air", Some(9)),
        ("Suite - XII. Gigue", Some(12)),
        ("Suite - IV) Bourrée", Some(4)),
        ("Suite - 10. Air", Some(10)),
        ("Wiener Blut Op. 354", None),
        ("Traviata - Act 1 - Libiamo", None),
        ("Nocturne Op. 9, I. Allegro", Some(1)),
        ("String Quartet op. 95 - ii. largo", Some(2)),
        ("String Quartet op. 95, iv. allegretto agitato", Some(4)),
        ("Prelude, C. major", None),
        ("Bach, J. S. - Air", None),
        ("Suite in D major BWV 1068 - XII. Satz 12", Some(12)),
        ("Suite in D major BWV 1068 - 12. Satz 12", Some(12)),
        // A number with nothing before it names no movement.
        (" - IX. Air", None),
    ];
    for (t, n) in table {
        assert_eq!(musopen::movement_number(t), n, "{t}");
    }
}

/// The cases of iOS `MusopenComposerTests.fieldForms` (1d254baa).
#[test]
fn musopen_composer_as_the_app() {
    let table: [(Option<&str>, &str, Option<&str>); 14] = [
        (Some("(See Musopen for author information)"), "Isaac Albeniz - suite espanola op. 47 - leyenda", Some("Isaac Albeniz")),
        (Some("(See Musopen for author information)"), "Jacques Ibert- cinq pieces en trio", None),
        (Some("Unknown authorUnknown author"), "Nocturne in E flat", None),
        (Some("Musopen Symphony Orchestra"), "Symphony No. 5 in C minor", None),
        (Some("The Modena Chamber Orchestra"), "Concerto", None),
        (Some("European Archives"), "A Midsummer Night's Dream", None),
        (Some("Composer: Frédéric Chopin; Performer: Paul Pitman"), "Nocturne Op. 9 No. 2", Some("Frédéric Chopin")),
        (Some("Performers: Ensemble Morales\n\nComposer: William Byrd (c.1539–1623)"), "Mass for Four Voices", Some("William Byrd")),
        (Some("J.S. Bach. Performer: Michel Rondeau"), "Prelude in C", None),
        (Some("Frank Lévy (performer)"), "Sonata", None),
        (Some("Grieg, Edvard; Musopen Symphony Orchestra"), "Peer Gynt", Some("Edvard Grieg")),
        (Some("Robert Schumann (1810-1856) (see Musopen for performance author information)"), "Kinderszenen", Some("Robert Schumann")),
        (Some("Johann Sebastian Bach"), "Bach, J S - Goldberg Variations, BWV988 - 01. Aria", Some("Johann Sebastian Bach")),
        (None, "Bach, J S - Goldberg Variations", Some("J S Bach")),
    ];
    for (field, title, want) in table {
        assert_eq!(musopen::composer(field, title).as_deref(), want, "{field:?} | {title}");
    }
    assert_eq!(musopen::composer(Some("Performer: A B; Author: Franz Liszt"), "Sonata").as_deref(), Some("Franz Liszt"));
    // A name has four words at most.
    assert_eq!(musopen::composer(Some("Carl Maria von Weber"), "Oberon").as_deref(), Some("Carl Maria von Weber"));
    assert_eq!(musopen::composer(Some("Carl Maria Friedrich von Weber"), "Oberon"), None);
    assert_eq!(musopen::composer(None, "La Traviata - Act 1 - Libiamo ne' lieti calici").as_deref(), Some("Giuseppe Verdi"));
}

/// The cases of iOS `MusopenMetadataTests.artistText` (1d254baa).
#[test]
fn musopen_artist_text_as_the_app() {
    assert_eq!(musopen::artist_text(Some("Unknown author<span style=\"display: none;\">Unknown author</span>")), None);
    assert_eq!(musopen::artist_text(Some("<a href=\"//commons.wikimedia.org/wiki/User:Morn\" title=\"User:Morn\">Morn</a>")), None);
    assert_eq!(musopen::artist_text(Some("<bdi><a href=\"https://en.wikipedia.org/wiki/en:Fr%C3%A9d%C3%A9ric_Chopin\">Frédéric Chopin</a></bdi> / <bdi>Frank Levy</bdi>")).as_deref(),
               Some("Frédéric Chopin; Frank Levy"));
    assert_eq!(musopen::artist_text(Some("European &amp; Archive")).as_deref(), Some("European & Archive"));
    assert_eq!(musopen::artist_text(None), None);
}

/// iOS `MusopenCatalog.shownTitle`: the object name the page states, else the
/// file name without its namespace and its extension; an object name with
/// markup is the rendering of a template, not a name.
#[test]
fn musopen_titles_as_the_app() {
    for (object, file, title) in [
        (Some("Oboe Concerto - I. Allegro"), "File:Albinoni, Concerto.ogg", "Oboe Concerto - I. Allegro"),
        (Some("  "), "File:A - I. B.ogg", "A - I. B"),
        (Some("<span>x</span>"), "File:y.flac", "y"),
        (None, "File:z.MP3", "z"),
        (None, "File:u.mid", "u"),
        (None, "File:Op. 9 no.2.ogg", "Op. 9 no.2"),
        (None, "File:noext", "noext"),
    ] {
        assert_eq!(musopen::shown_title(object, file), title);
    }
}

fn page(pageid: i64, title: &str, url: &str, licence: &str) -> Value {
    json!({"pageid": pageid, "ns": 6, "title": title, "videoinfo": [{"url": url, "mime": "application/ogg",
        "derivatives": [{"src": format!("{url}.mp3"), "type": "audio/mpeg", "transcodekey": "mp3"}],
        "extmetadata": {"License": {"value": licence}, "LicenseShortName": {"value": licence}}}]})
}

#[test]
fn musopen_a_malformed_answer_is_an_error() {
    for bad in [&b"<html>"[..], br#"{"batchcomplete": true}"#, br#"{"query": {"pages": [{"title": "File:x.ogg"}]}}"#] {
        assert!(matches!(musopen::rows_from_answer(bad), Err(MusopenFehler::Unreadable(_))), "{}", String::from_utf8_lossy(bad));
    }
    // A page without videoinfo is no media file: skipped, but counted as seen.
    let a = json!({"query": {"pages": [{"pageid": 1, "ns": 6, "title": "File:x.pdf"}, page(2, "File:y.ogg", "https://upload.wikimedia.org/y.ogg", "pd")]}});
    let s = musopen::rows_from_answer(a.to_string().as_bytes()).unwrap();
    assert_eq!((s.zeilen.len(), s.gesehen), (1, 2));
}

/// The app keeps the page of each recording on Commons
/// (`MusopenCatalog.Recording.pageURL`, from `descriptionurl`).
#[test]
fn musopen_page_of_the_recording() {
    let mut a: Value = serde_json::from_slice(&std::fs::read(root("musopen").join("normal-cc0").join("antwort.json")).unwrap()).unwrap();
    let want = a["query"]["pages"][0]["videoinfo"][0]["descriptionurl"].as_str().unwrap().to_string();
    let t = |a: &Value| -> Value {
        let r = musopen::rows_from_answer(a.to_string().as_bytes()).unwrap().zeilen;
        serde_json::from_str(r[0].tief.as_deref().unwrap()).unwrap()
    };
    assert_eq!(t(&a)["seite"], json!(want));
    a["query"]["pages"][0]["videoinfo"][0].as_object_mut().unwrap().remove("descriptionurl");
    assert_eq!(t(&a)["seite"], Value::Null, "no page stated, none in tief");
}

/// The tile of the app names the composer (`authorName` from
/// `MusopenOrder.parts`); the row's `urheber` is the same, none where the
/// rule finds none.
#[test]
fn musopen_urheber_is_the_composer() {
    for dir in cases("musopen") {
        for r in musopen::rows_from_answer(&std::fs::read(dir.join("antwort.json")).unwrap()).unwrap().zeilen {
            let t: Value = serde_json::from_str(r.tief.as_deref().unwrap()).unwrap();
            assert_eq!(r.urheber.as_deref(), t["komponist"].as_str(), "{}", dir.display());
        }
    }
}

#[test]
fn musopen_maxlag_postpones() {
    let a = json!({"error": {"code": "maxlag", "info": "Waiting for a database server", "lag": 7}});
    assert_eq!(musopen::rows_from_answer(a.to_string().as_bytes()), Err(MusopenFehler::Maxlag(7)));
}

#[test]
fn musopen_continue_token() {
    let a = json!({"continue": {"gcmcontinue": "file|ABC|123", "continue": "gcmcontinue||"}, "query": {"pages": []}});
    assert_eq!(musopen::rows_from_answer(a.to_string().as_bytes()).unwrap().weiter.as_deref(), Some("file|ABC|123"));
}

// ---------------------------------------------------------------- Radio Browser

#[test]
fn radio_rows_match_the_vectors() {
    let all = cases("radio");
    assert_eq!(all.len(), 10);
    for dir in all {
        let a = std::fs::read(dir.join("antwort.json")).unwrap();
        let want: Vec<Row> = read(&dir.join("erwartet.json"))["zeilen"].as_array().unwrap().iter().map(expected).collect();
        let got = radio::rows_from_page(&a).unwrap_or_else(|e| panic!("{}: {e:?}", dir.display())).zeilen;
        assert!(same(&got, &want), "{}:\n got  {got:?}\n want {want:?}", dir.display());
    }
}

#[test]
fn radio_a_malformed_page_is_an_error() {
    for bad in [&b"<html>"[..], br#"{"stations": []}"#, br#"[{"name": "no uuid", "url": "https://x"}]"#, br#"[{"stationuuid": "", "name": "x", "url": "https://x"}]"#] {
        assert!(radio::rows_from_page(bad).is_err(), "{}", String::from_utf8_lossy(bad));
    }
    let empty = radio::rows_from_page(b"[]").unwrap();
    assert_eq!((empty.zeilen.len(), empty.roh), (0, 0));
}

#[test]
fn radio_no_station_is_ever_loaded() {
    for dir in cases("radio") {
        for r in radio::rows_from_page(&std::fs::read(dir.join("antwort.json")).unwrap()).unwrap().zeilen {
            assert!(!r.laden && r.rechte_kennung == "unbekannt" && r.id.starts_with("radio:rb:") && r.art == "sender");
        }
    }
}

#[test]
fn radio_counts_the_raw_page_and_its_uuids() {
    // Dropped entries (empty name or address) still count for the paging and
    // the count against the statistics; a uuid twice in one page counts once.
    let a = std::fs::read(root("radio").join("doppelte-uuid").join("antwort.json")).unwrap();
    let s = radio::rows_from_page(&a).unwrap();
    assert_eq!((s.roh, s.uuids.len(), s.zeilen.len()), (2, 1, 1));
    let b = std::fs::read(root("radio").join("leerer-name").join("antwort.json")).unwrap();
    let s = radio::rows_from_page(&b).unwrap();
    assert_eq!((s.roh, s.uuids.len(), s.zeilen.len()), (1, 1, 0));
}

fn station(uuid: &str, name: &str, url: &str, resolved: &str) -> Value {
    json!({"stationuuid": uuid, "name": name, "url": url, "url_resolved": resolved, "languagecodes": ""})
}

/// iOS `RadioMapping.stations`: name and address lose spaces and tabs at
/// their ends, the address played is `url_resolved`, else `url`; an entry
/// without a name or an address is dropped before the uuid counts as seen.
#[test]
fn radio_name_and_address_as_the_app() {
    let page = |v: Value| radio::rows_from_page(v.to_string().as_bytes()).unwrap();
    let s = page(json!([station("a", "\tBlasmusikradio mit Bernd ", " https://x/a\t", "")]));
    assert_eq!(s.zeilen[0].titel.as_deref(), Some("Blasmusikradio mit Bernd"));
    let t: Value = serde_json::from_str(s.zeilen[0].tief.as_deref().unwrap()).unwrap();
    assert_eq!((t["url"].clone(), t["url_resolved"].clone()), (json!("https://x/a"), Value::Null));
    assert_eq!(page(json!([station("b", "B", "", "https://x/b")])).zeilen.len(), 1, "url_resolved alone plays");
    assert_eq!(page(json!([station("c", "C", " \t", "")])).zeilen.len(), 0, "an address of blanks is none");
    assert_eq!(page(json!([station("d", " \t", "https://x/d", "")])).zeilen.len(), 0, "a name of blanks is none");
    // The first entry of a uuid is unusable, the second is not: the app keeps the second.
    let s = page(json!([station("e", "", "https://x/e", ""), station("e", "E", "https://x/e", "")]));
    assert_eq!((s.zeilen.len(), s.uuids.len(), s.roh), (1, 1, 2));
    assert_eq!(s.zeilen[0].titel.as_deref(), Some("E"));
}

/// `URL(string:)` gives nil only for an empty string and for a host that
/// opens a bracket and never closes it (measured on macOS 27.2.1, the
/// behaviour since iOS 17); everything else becomes an address, encoded.
#[test]
fn radio_drops_only_what_url_string_refuses() {
    let rows = |url: &str| radio::rows_from_page(json!([station("u", "U", url, "")]).to_string().as_bytes()).unwrap().zeilen.len();
    for bad in ["http://[::1/stream", "https://user@[fe80::1/x", "http://[::1"] {
        assert_eq!(rows(bad), 0, "{bad}");
    }
    for good in ["http://[::1]/stream", "http://a b/c", "kein url", "http://", "http://x/[y]", "http://x/\u{1}y", "http://h\u{e4}user/"] {
        assert_eq!(rows(good), 1, "{good}");
    }
}

#[test]
fn radio_a_resolved_url_of_spaces_drops_the_station_as_the_devices() {
    // iOS (RadioModels.swift, RadioMapping.stations) and Kotlin ask whether
    // `url_resolved` is empty before they trim: one of spaces is not empty,
    // trims to nothing, and the station has no stream. The `url` beside it
    // does not stand in.
    let page = json!([{"stationuuid": "u-1", "name": "Station", "url_resolved": "   ", "url": "https://stream.example/a"}]);
    let s = radio::rows_from_page(page.to_string().as_bytes()).unwrap();
    assert!(s.zeilen.is_empty(), "{:?}", s.zeilen);
    assert_eq!(s.uuids, ["u-1"]);
    // An empty `url_resolved` still falls back to `url`, trimmed.
    let page = json!([{"stationuuid": "u-2", "name": "Station", "url_resolved": "", "url": " https://stream.example/b "}]);
    let s = radio::rows_from_page(page.to_string().as_bytes()).unwrap();
    assert_eq!(s.zeilen.len(), 1);
    let tief: Value = serde_json::from_str(s.zeilen[0].tief.as_deref().unwrap()).unwrap();
    assert_eq!(tief["url"], "https://stream.example/b");
}

#[test]
fn both_readers_trim_the_same_characters() {
    // Both readers follow Swift's `.whitespaces`: spaces and tabs, not line
    // breaks. Held against the same characters on both ways.
    let trims = |c: char| {
        let musopen = musopen::licence(Some(&format!("{c}PD{c}")), None) == Some("pd");
        let page = json!([{"stationuuid": "u", "name": format!("{c}Station{c}"), "url": "https://s.example/a"}]);
        let zeilen = radio::rows_from_page(page.to_string().as_bytes()).unwrap().zeilen;
        let radio = zeilen.first().and_then(|r| r.titel.as_deref()) == Some("Station");
        (musopen, radio)
    };
    for c in [' ', '\t', '\u{A0}', '\u{2003}', '\u{3000}', '\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'] {
        let (m, r) = trims(c);
        assert_eq!(m, r, "{c:?}");
    }
    assert_eq!(trims(' '), (true, true));
    assert_eq!(trims('\n'), (false, false));
}

#[test]
fn white_space_ends_at_a_line_break_as_in_swift() {
    use maer_sync_abruf::text::{is_newline, trim_spaces};
    for c in [' ', '\t', '\u{A0}', '\u{2003}', '\u{3000}'] {
        assert_eq!((trim_spaces(&format!("{c}{c}a{c}b{c}")), is_newline(c)), (format!("a{c}b").as_str(), false), "{c:?}");
    }
    for c in ['\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'] {
        let t = format!("{c}a{c}");
        assert_eq!((trim_spaces(&t), is_newline(c)), (t.as_str(), true), "{c:?}");
    }
}

#[test]
fn radio_votes_are_whole_numbers_from_zero() {
    let page = json!([
        {"stationuuid": "a", "votes": 12}, {"stationuuid": "b", "votes": 0}, {"stationuuid": "c", "votes": -1},
        {"stationuuid": "d", "votes": 1.5}, {"stationuuid": "e", "votes": "7"}, {"stationuuid": "f"},
        {"stationuuid": "", "votes": 5}, {"votes": 5}, {"stationuuid": "g", "votes": u64::MAX},
    ]);
    let got = radio::votes_from_page(page.to_string().as_bytes());
    assert_eq!(got, [("radio:rb:a".to_string(), 12), ("radio:rb:b".to_string(), 0)].into_iter().collect());
    assert!(radio::votes_from_page(b"<html>").is_empty() && radio::votes_from_page(b"{}").is_empty());
}

#[test]
fn radio_a_row_carries_what_the_app_plays_and_orders_by() {
    let page = json!([{
        "stationuuid": "u", "name": "S", "url": " http://s.example/a ", "url_resolved": "http://s.example/b\t", "favicon": "  ", "homepage": "\n",
        "countrycode": "DE", "tags": "jazz, x", "bitrate": 128, "codec": "MP3", "votes": 3, "languagecodes": " , de ,en", "state": "",
        "clickcount": 9, "lastcheckok": 1, "changeuuid": "not carried"}]);
    let s = radio::rows_from_page(page.to_string().as_bytes()).unwrap();
    let r = &s.zeilen[0];
    assert_eq!((r.id.as_str(), r.sprache.as_deref(), r.rechte_url.as_deref()), ("radio:rb:u", Some("de"), None));
    let tief: Value = serde_json::from_str(r.tief.as_deref().unwrap()).unwrap();
    assert_eq!(tief, json!({
        "url": "http://s.example/a", "url_resolved": "http://s.example/b", "favicon": null, "homepage": null, "countrycode": "DE",
        "tags": "jazz, x", "bitrate": 128, "codec": "MP3", "votes": 3, "languagecodes": " , de ,en", "state": null, "clickcount": 9}));
    // Of a uuid twice in a page the first usable entry stands.
    let zwei = json!([station("u", "First", "http://s/1", ""), station("u", "Second", "http://s/2", "")]);
    assert_eq!(radio::rows_from_page(zwei.to_string().as_bytes()).unwrap().zeilen[0].titel.as_deref(), Some("First"));
}

#[test]
fn musopen_parts_of_a_recording() {
    let p = |author: Option<&str>, title: &str| {
        let (c, w, i) = musopen::parts(author, title);
        (c.unwrap_or_default(), w, i.unwrap_or_default())
    };
    let t = |c: &str, w: &str, i: &str| (c.to_string(), w.to_string(), i.to_string());
    // The field names the composer: no performer. The title names them too.
    assert_eq!(p(Some("Johann Sebastian Bach"), "Bach, J S - Goldberg Variations - 01. Aria"), t("Johann Sebastian Bach", "Goldberg Variations - 01. Aria", ""));
    // The field names someone else: they perform.
    assert_eq!(p(Some("Paul Pitman"), "Chopin - Nocturne"), t("Chopin", "Nocturne", "Paul Pitman"));
    assert_eq!(p(Some(" Musopen Symphony Orchestra "), "Symphony"), t("", "Symphony", "Musopen Symphony Orchestra"));
    // A family of the stock stands before a comma, any other does not.
    assert_eq!(p(None, "Dvorak, Humoresque"), t("Dvorak", "Humoresque", ""));
    assert_eq!(p(None, "Nobody, Humoresque"), t("", "Nobody, Humoresque", ""));
    // The work of a known title keeps it, and nothing left keeps the title.
    assert_eq!(p(None, "La Traviata - Libiamo"), t("Giuseppe Verdi", "La Traviata - Libiamo", ""));
    assert_eq!(p(None, "Chopin -  "), t("Chopin", "Chopin -  ", ""));
}

#[test]
fn musopen_movements_from_one_to_forty() {
    for (t, n) in [("S - 1. A", Some(1)), ("S - 40. A", Some(40)), ("S - 41. A", None), ("S - 0. A", None), ("S - XL. A", Some(40)),
                   ("S - XXIX. A", Some(29)), ("S - 3 A", None), ("S - 3.A", None), ("3. A", None)] {
        assert_eq!(musopen::movement_number(t), n, "{t}");
    }
}

#[test]
fn musopen_a_title_that_is_the_identifier_is_none() {
    let titel = |object: &str| {
        let mut p = page(77, "File:x.ogg", "https://upload.wikimedia.org/x.ogg", "pd");
        p["videoinfo"][0]["extmetadata"]["ObjectName"] = json!({"value": object});
        musopen::rows_from_answer(json!({"query": {"pages": [p]}}).to_string().as_bytes()).unwrap().zeilen[0].titel.clone()
    };
    assert_eq!(titel("77"), None);
    assert_eq!(titel(" 78 ").as_deref(), Some("78"));
}

#[test]
fn musopen_a_lag_without_a_number_waits_five_seconds() {
    let a = json!({"error": {"code": "maxlag"}});
    assert_eq!(musopen::rows_from_answer(a.to_string().as_bytes()), Err(MusopenFehler::Maxlag(5)));
    // Another error is no wait, and no empty page.
    let a = json!({"error": {"code": "ratelimited", "lag": 7}});
    assert!(matches!(musopen::rows_from_answer(a.to_string().as_bytes()), Err(MusopenFehler::Unreadable(_))));
}

#[test]
fn musopen_artist_text_parts_and_names() {
    let a = |t: &str| musopen::artist_text(Some(t));
    assert_eq!(a("<p>One</p><p>Two<br />three<BR>One</p>").as_deref(), Some("One; Two; three"), "breaks part the names, each once");
    assert_eq!(a("unknown AUTHOR; Someone").as_deref(), Some("Someone"));
    assert_eq!(a("<div style='display:none'>x</div>A &amp;lt; B&nbsp;C").as_deref(), Some("A &lt; B C"));
    // Only a link to a user of Commons goes with its name.
    assert_eq!(a("<a href=\"/wiki/User:M\">M</a> and <a href=\"/wiki/Bach\">Bach</a>").as_deref(), Some("and Bach"));
    assert_eq!((a(""), a(" ; ")), (None, None));
    // What stands before and between the removed elements stays.
    assert_eq!(a("Before <a href=\"/wiki/User:M\">M</a>between<span style=\"display:none\">x</span> after").as_deref(), Some("Before between after"));
    // An element that never closes stays as text, and a later one still goes.
    assert_eq!(a("<b style='display:none'>x <a href='/wiki/User:M'>M</a>y").as_deref(), Some("x y"));
    // Signs that open no tag, and a tag that only begins like a break.
    assert_eq!(a("1 < 2").as_deref(), Some("1 < 2"));
    assert_eq!(a("a <> b<i>c</i>").as_deref(), Some("a <> bc"));
    assert_eq!(a("a<brown>b<br>c<br  >d").as_deref(), Some("ab; c; d"));
    assert_eq!((a("a<br").as_deref(), a("a<br ").as_deref()), (Some("a<br"), Some("a<br")), "a text that ends in a tag");
}
