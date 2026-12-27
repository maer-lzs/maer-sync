// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! What the program is told at its start, asked of the running program: each
//! setting changes what a caller sees.

mod wire;

use maer_sync::katalog::{Katalog, Row};
use maer_sync::store::DEFAULT_KEEP;
use maer_sync::versuche::GRENZE;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use wire::*;

/// A folder that goes away with this.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!("settings-wire-{}-{}", std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Folder(d)
    }
}

impl Drop for Folder {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

/// The program in this folder, told nothing at all.
fn program(folder: &Path, words: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_maer-sync"));
    c.args(words).current_dir(folder);
    for name in ["DB", "BIND", "KEY", "KATALOG", "PLAIN_WAYS", "MAX_BODY_BYTES", "TRUSTED_PROXIES"] {
        c.env_remove(format!("MAER_SYNC_{name}"));
    }
    c
}

/// What a start says until it serves or ends, and how it ended if it did.
fn started(mut c: Command) -> (String, Option<i32>) {
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
    let mut said = String::new();
    for l in BufReader::new(child.stderr.take().unwrap()).lines().map_while(Result::ok) {
        said += &l;
        said.push('\n');
        if l.starts_with("serving on ") {
            child.kill().unwrap();
            child.wait().unwrap();
            return (said, None);
        }
    }
    (said, child.wait().unwrap().code())
}

/// A connection that comes from this address of the host.
fn connect_from(from: &str, at: SocketAddr) -> TcpStream {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_io().build().unwrap();
    let s = runtime.block_on(async {
        let s = tokio::net::TcpSocket::new_v4().unwrap();
        s.bind(SocketAddr::new(from.parse().unwrap(), 0)).unwrap();
        s.connect(at).await.unwrap().into_std().unwrap()
    });
    s.set_nonblocking(false).unwrap();
    s.set_read_timeout(Some(PATIENCE)).unwrap();
    s
}

/// The proxy of a container is no loopback address the service believes by
/// itself, so the list has to reach the decisions as well as the wire.
#[test]
fn behind_a_proxy_that_is_named_each_address_has_its_own_attempts() {
    let r = start("127.0.0.1", "127.0.0.2");
    let sign_in = |real: &str, secret: &str| {
        let mut d = Device::over(connect_from("127.0.0.2", r.at));
        d.extra = header("x-real-ip", real);
        d.ask("POST", "/v1/token", None, json!({ "owner": "anna", "secret": secret }).to_string().as_bytes()).0
    };
    for _ in 0..GRENZE { assert_eq!(sign_in("198.51.100.1", "wrong"), 401); }
    assert_eq!(sign_in("198.51.100.1", SECRET), 429);
    assert_eq!(sign_in("198.51.100.2", SECRET), 200, "another device behind the same proxy");
}

#[test]
fn the_catalog_is_the_file_that_was_named() {
    let folder = Folder::new();
    let file = folder.0.join("catalog.db").to_string_lossy().into_owned();
    let mut k = Katalog::open(&file).unwrap();
    k.write_run("librivox", &[Row {
        quelle: "librivox".into(), id: "lva:x".into(), art: "hoerbuch".into(), titel: Some("T".into()), urheber: None,
        sprache: None, jahr: None, rechte_kennung: "pd".into(), rechte_url: None, laden: true, reihen: vec![],
        auch: vec![], tief: None, beliebt_stufe: None,
    }], false).unwrap();
    k.close_clean().unwrap();
    for (settings, status) in [(vec![("MAER_SYNC_KATALOG", file.as_str())], 200), (vec![("MAER_SYNC_KATALOG", "")], 404), (vec![], 404)] {
        let r = start_with("127.0.0.1", "127.0.0.1", &settings, None);
        let a = ask(&mut connect(r.at), "GET", "/v1/katalog/librivox", &bearer(&r.token("anna")), b"").unwrap();
        assert_eq!(a.status, status, "{settings:?}");
        if status == 200 { assert_eq!(serde_json::from_slice::<Value>(&a.body).unwrap()["zeilen"][0]["id"], "lva:x"); }
    }
}

#[test]
fn the_service_answers_with_the_key_it_was_pointed_at() {
    let folder = Folder::new();
    let (key, file) = ([9u8; 32], folder.0.join("elsewhere.key"));
    maer_sync::kennung::write_key(&file, &key).unwrap();
    let print = maer_sync::identity::fingerprint(&maer_sync::identity::public_of(&key)).unwrap();
    let r = start_after("127.0.0.1", "127.0.0.1", &[("MAER_SYNC_KEY", file.to_str().unwrap())], None, |store| {
        store.remember_key(&print).unwrap();
    });
    let said: Value = serde_json::from_slice(&ask(&mut connect(r.at), "GET", "/v2/key", "", b"").unwrap().body).unwrap();
    assert_eq!(said["fingerprint"], print.as_str());
    assert_eq!(said["key"], maer_sync::wege::base64(&maer_sync::identity::public_of(&key)), "the key itself, not only its name");
}

#[test]
fn the_store_is_the_file_that_was_named_and_keeps_its_versions() {
    let r = start("127.0.0.1", "127.0.0.1");
    let token = r.token("anna");
    let mut s = connect(r.at);
    let mut etag = None;
    for _ in 0..DEFAULT_KEEP + 3 { etag = Some(put(&mut s, &token, "g1", etag.as_deref())); }
    let beside = rusqlite::Connection::open(r.dir.join("s.sqlite")).unwrap();
    let (held, newest): (i64, i64) = beside.query_row(
        "SELECT count(*), max(version) FROM documents WHERE owner='anna' AND scope='g1'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((held, newest), (DEFAULT_KEEP, DEFAULT_KEEP + 3));
}

#[test]
fn a_host_told_to_close_the_plain_ways_closes_the_socket_in_the_clear_too() {
    let r = start_with("127.0.0.1", "127.0.0.1", &[("MAER_SYNC_PLAIN_WAYS", "off")], None);
    let token = r.token("anna");
    assert_eq!(upgrade(&mut connect(r.at), &bearer(&token)).status, 403);
    assert_eq!(Device::new(r.at).ask("GET", "/v1/docs/stands", Some(&token), b"").0, 200, "a session goes on");
}

#[test]
fn told_nothing_it_serves_on_the_loopback_out_of_the_folder_it_stands_in() {
    let folder = Folder::new();
    let (said, _) = started(program(&folder.0, &[]));
    // Another program may have the port; the sentence about it names it too.
    assert!(said.contains("serving on 127.0.0.1:8081\n") || said.contains("127.0.0.1:8081 cannot be listened on"), "{said}");
    assert!(said.contains("trusting X-Real-IP from: 127.0.0.1, ::1\n"), "{said}");
    for file in ["maer-sync.sqlite", "identity.key"] { assert!(folder.0.join(file).is_file(), "{file}"); }
}

#[test]
fn a_start_that_cannot_be_ends_with_the_code_of_its_cause() {
    let folder = Folder::new();
    std::fs::create_dir(folder.0.join("a-folder")).unwrap();
    maer_sync::store::Store::open(folder.0.join("known.sqlite").to_str().unwrap(), 10, None).unwrap()
        .remember_key("another key").unwrap();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().to_string();
    for (store, bind, trusted, code) in [
        ("a-folder", "127.0.0.1:0", "::1", Some(2)),
        ("known.sqlite", "127.0.0.1:0", "::1", Some(3)),
        ("s.sqlite", port.as_str(), "::1", Some(5)),
        ("s.sqlite", "127.0.0.1:0", "proxy", Some(6)),
        ("s.sqlite", "127.0.0.1:0", "::1", None),
    ] {
        let mut c = program(&folder.0, &["serve"]);
        c.env("MAER_SYNC_DB", store).env("MAER_SYNC_BIND", bind).env("MAER_SYNC_TRUSTED_PROXIES", trusted);
        let (said, ended) = started(c);
        assert_eq!(ended, code, "{store} {bind} {trusted}: {said}");
        assert_eq!(said.contains("serving on "), code.is_none(), "{said}");
    }
}

#[test]
fn health_asks_the_service_at_the_address_it_was_told() {
    let mut r = start("0.0.0.0", "127.0.0.1");
    let ask = |bind: &str| {
        let folder = Folder::new();
        let o = program(&folder.0, &["health"]).env("MAER_SYNC_BIND", bind).output().unwrap();
        // Healthy is said on the one stream, everything else on the other.
        let (healthy, not) = (String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap());
        assert_eq!((healthy.starts_with("healthy: "), not.starts_with("not healthy: ")), (o.status.success(), !o.status.success()), "{healthy}{not}");
        o.status.code()
    };
    let bind = r.at.to_string();
    assert_eq!(ask(&bind), Some(0), "{bind}");
    r.all_said();
    assert_eq!(ask(&bind), Some(1), "after its end");
    assert_eq!(ask("nowhere"), Some(1));
}

/// A change of the key is two steps on the disk. Stopped between them, or with
/// the old key moved aside by hand, the right one still lies beside its place,
/// and both the service and `key` name it.
#[test]
fn a_key_that_lies_beside_its_place_is_named_and_can_be_put_back() {
    for (kept_name, present) in [("identity.key.was-20260101-000000", false), ("identity.key.was-20260101-000000", true)] {
        let folder = Folder::new();
        for _ in 0..3 { assert!(program(&folder.0, &["key", "--new"]).output().unwrap().status.success()); }
        let (place, kept) = (folder.0.join("identity.key"), folder.0.join(kept_name));
        std::fs::rename(&place, &kept).unwrap();
        if present { maer_sync::kennung::write_key(&place, &[7u8; 32]).unwrap(); }
        assert_eq!(files_like(&folder.0, ".was-"), 3, "two of earlier changes and the one that counts");

        let o = program(&folder.0, &["key"]).output().unwrap();
        let mut serve = program(&folder.0, &["serve"]);
        serve.env("MAER_SYNC_BIND", "127.0.0.1:0");
        let (said, code) = started(serve);
        assert_eq!((o.status.code(), code), (Some(1), Some(3)), "{said}");
        for said in [String::from_utf8_lossy(&o.stdout).into_owned(), said] {
            assert!(said.contains(&format!("lies beside it as {kept_name}")), "{said}");
            assert!(said.contains("put it back"), "{said}");
            assert!(!said.contains("--new"), "nobody is asked to give the key up: {said}");
            assert_eq!(said.contains("--adopt"), present, "{said}");
            assert_eq!(said.matches(".was-").count(), 1, "the one the store remembers and no other: {said}");
        }
        std::fs::rename(&kept, &place).unwrap();
        let mut serve = program(&folder.0, &["serve"]);
        serve.env("MAER_SYNC_BIND", "127.0.0.1:0");
        assert_eq!(started(serve).1, None, "put back, it serves");
    }
}

#[test]
fn a_kept_key_that_is_not_the_one_is_not_offered() {
    let folder = Folder::new();
    for _ in 0..2 { assert!(program(&folder.0, &["key", "--new"]).output().unwrap().status.success()); }
    std::fs::remove_file(folder.0.join("identity.key")).unwrap();
    std::fs::write(folder.0.join("identity.key.was-damaged"), "no key").unwrap();
    let o = program(&folder.0, &["key"]).output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(1), "{said}");
    assert!(!said.contains(".was-") && said.contains("--new"), "{said}");
    // Not offered, and not passed over in silence: it may be the one that is missing.
    let beside = String::from_utf8_lossy(&o.stderr);
    assert_eq!(beside.matches("/identity.key.was-damaged ").count(), 1, "{beside}");
    assert!(!beside.contains("no key"), "never what it holds: {beside}");
}

fn files_like(folder: &Path, piece: &str) -> usize {
    std::fs::read_dir(folder).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains(piece)).count()
}

/// Every command with its exit code and its sentence, as they are recorded.
/// Cases with one number follow each other in one folder.
#[test]
fn every_command_ends_as_it_is_recorded() {
    let table: Value = serde_json::from_str(include_str!("../vektoren/befehle.json")).unwrap();
    let mut folders = std::collections::BTreeMap::new();
    let cases = table["faelle"].as_array().unwrap();
    assert!(cases.len() >= 18, "the table has shrunk: {}", cases.len());
    for case in cases {
        let number = case["lauf"].as_u64().unwrap();
        let new = !folders.contains_key(&number);
        let folder = folders.entry(number).or_insert_with(Folder::new).0.clone();
        let at = |s: &str| s.replace("<pfad>", folder.to_str().unwrap());
        let store = at("<pfad>/a.sqlite");
        if new && number >= 5 {
            let mut s = maer_sync::store::Store::open(&store, 10, None).unwrap();
            s.create_account("anna", SECRET).unwrap();
            s.db.execute("INSERT INTO documents (owner, kind, scope, version, body, format, written_at) \
VALUES ('anna', 'stands', '', 1, ?1, 1, 0)", [&b"{\"a\": 1}"[..]]).unwrap();
        }
        let words: Vec<String> = case["befehl"].as_array().unwrap().iter().map(|w| at(w.as_str().unwrap())).collect();
        let mut child = program(&folder, &words.iter().map(String::as_str).collect::<Vec<_>>()).env("MAER_SYNC_DB", &store)
            .envs(case["umgebung"].as_object().into_iter().flatten().map(|(k, v)| (k, v.as_str().unwrap()))).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let input = case["auf_der_eingabe"].as_str().unwrap_or("").replace("<geheimnis>", SECRET);
        // A command that asks for nothing may have ended already.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        let out = child.wait_with_output().unwrap();
        let said = [&out.stdout, &out.stderr].map(|b| String::from_utf8_lossy(b).trim_end().to_string());
        let (name, wanted) = (case["name"].as_str().unwrap(), &case["erwartet"]);
        assert_eq!(out.status.code().map(i64::from), wanted["ausgang"].as_i64(), "{name}: {said:?}");
        // Its own words where the table has those of another reader of arguments.
        if wanted.get("satz_von").is_some() {
            assert!(said[1].starts_with(&format!("usage: maer-sync {}", words[0])), "{name}: {said:?}");
            continue;
        }
        for (field, said) in [("ausgabe", &said[0]), ("fehlerausgabe", &said[1])] {
            let whole = wanted[field].as_str().unwrap_or("");
            let whole = at(wanted["satz_bis"].as_str().and_then(|end| whole.find(end).map(|i| &whole[..i + end.len()])).unwrap_or(whole));
            // What changes from run to run stands between fixed pieces.
            let mut rest = said.as_str();
            for (n, piece) in whole.split(['<', '>']).step_by(2).enumerate() {
                let found = rest.find(piece).filter(|i| n > 0 || *i == 0);
                rest = &rest[found.unwrap_or_else(|| panic!("{name}: {said:?} is not {whole:?}")) + piece.len()..];
            }
            assert!(rest.is_empty() || whole.ends_with('>') || wanted.get("satz_bis").is_some(), "{name}: {said:?} goes on");
        }
    }
    // Two words the table does not know.
    let folder = Folder::new();
    assert_eq!(program(&folder.0, &["--help"]).output().unwrap().status.code(), Some(0));
    assert_eq!(program(&folder.0, &["no-command"]).output().unwrap().status.code(), Some(2));
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 0, "neither starts the service");
}

/// `text` and one byte that no UTF-8 holds.
fn no_text(text: &str) -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt;
    std::ffi::OsString::from_vec([text.as_bytes(), &[0xff]].concat())
}

/// Taken as not set, the default would stand in its place unseen: an empty
/// store in another folder instead of the one that was meant.
#[test]
fn a_setting_that_is_no_text_ends_every_command_that_reads_it() {
    each_command_ends_at(&["DB", "BIND", "KEY", "KATALOG", "TRUSTED_PROXIES"], &no_text("/a/b\n"), "'/a/b\\u{a}");
}

/// SQLite takes these for a store that is gone when the command ends: an
/// account would be laid down, and nothing would be kept.
#[test]
fn a_store_that_is_no_file_ends_every_command_that_reads_it() {
    for value in ["", ":memory:", "file:s.sqlite", "file::memory:?cache=shared"] {
        each_command_ends_at(&["DB"], value.as_ref(), &format!("'{value}' "));
    }
}

#[test]
fn an_empty_address_ends_every_command_that_reads_it() {
    each_command_ends_at(&["BIND"], "".as_ref(), "'' ");
}

/// Runs every command with this value in each of these settings it reads. It
/// ends with 6 and one line that begins with the name and `said`, before it
/// makes anything.
fn each_command_ends_at(settings: &[&str], value: &std::ffi::OsStr, begins: &str) {
    const SERVE: &[&str] = &["DB", "BIND", "KEY", "KATALOG", "TRUSTED_PROXIES"];
    let commands: [(&[&str], &[&str]); 13] = [
        (&["serve"], SERVE), (&[], SERVE), (&["health"], &["BIND"]),
        (&["backup", "copy.sqlite"], &["DB"]), (&["account", "anna"], &["DB"]), (&["account-remove", "anna"], &["DB"]),
        (&["reset", "anna"], &["DB"]), (&["devices", "anna"], &["DB"]), (&["after-restore"], &["DB"]),
        (&["forget-versions", "anna"], &["DB"]),
        (&["key"], &["DB", "KEY"]), (&["key", "--new"], &["DB", "KEY"]), (&["key", "--adopt"], &["DB", "KEY"]),
    ];
    let mut wrong = vec![];
    for (words, reads) in commands {
        for name in reads.iter().filter(|n| settings.contains(n)) {
            let name = format!("MAER_SYNC_{name}");
            let folder = Folder::new();
            let mut c = program(&folder.0, words);
            c.env("MAER_SYNC_BIND", "127.0.0.1:0").env(&name, value);
            let (said, code) = if reads.len() == SERVE.len() { started(c) } else {
                let mut child = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
                // One that ends at its setting does not wait for the secret.
                let _ = child.stdin.take().unwrap().write_all(format!("{SECRET}\n").as_bytes());
                let out = child.wait_with_output().unwrap();
                (String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code())
            };
            let left = std::fs::read_dir(&folder.0).unwrap().count();
            let sentence = said.lines().count() == 1 && said.starts_with(&format!("{name}: {begins}"));
            if (code, left, sentence) != (Some(6), 0, true) { wrong.push(format!("{words:?} {name}: {code:?}, {left} files, {said:?}")); }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The limit of a body and the plain ways keep their default and say so, as
/// for any other value of theirs nobody can read.
#[test]
fn a_switch_that_is_no_text_is_said_and_keeps_its_default() {
    for name in ["MAER_SYNC_PLAIN_WAYS", "MAER_SYNC_MAX_BODY_BYTES"] {
        let folder = Folder::new();
        let mut c = program(&folder.0, &["serve"]);
        c.env("MAER_SYNC_BIND", "127.0.0.1:0").env(name, no_text("off"));
        let (said, code) = started(c);
        assert_eq!((code, said.matches(&format!("{name}: '")).count()), (None, 1), "{said}");
    }
}

#[test]
fn an_argument_that_is_no_text_is_refused_and_nothing_is_done() {
    for words in [vec![no_text("serve")], vec!["account".into(), no_text("anna")], vec!["backup".into(), no_text("copy")],
                  vec!["key".into(), no_text("--new")]] {
        let folder = Folder::new();
        let out = program(&folder.0, &[]).args(&words).stdin(Stdio::null()).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{words:?}: {said}");
        assert!(said.contains("is not text in UTF-8"), "{words:?}: {said}");
        assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 0, "{words:?}");
    }
}

/// A second place that reads one would forget one of the rules above.
#[test]
fn settings_are_read_in_one_place() {
    let elsewhere: Vec<_> = std::fs::read_dir("src").unwrap().map(|e| e.unwrap().path())
        .filter(|p| !p.ends_with("settings.rs") && std::fs::read_to_string(p).unwrap().contains("env::var")).collect();
    assert!(elsewhere.is_empty(), "{elsewhere:?}");
}

/// Two first starts at once make one key: what a device pins at the one is what
/// the other answers with, and what lies there afterwards.
#[test]
fn first_starts_at_once_agree_on_one_key() {
    let folder = Folder::new();
    let answers: std::collections::BTreeSet<String> = std::thread::scope(|s| {
        let all: Vec<_> = (0..6).map(|_| s.spawn(|| {
            let mut c = program(&folder.0, &["serve"]);
            c.env("MAER_SYNC_BIND", "127.0.0.1:0");
            let (said, code) = started(c);
            assert_eq!(code, None, "{said}");
            let line = said.lines().find(|l| l.starts_with("serving as ") || l.starts_with("this service now answers as ")).unwrap();
            line.rsplit(' ').next().unwrap().to_string()
        })).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(answers.len(), 1, "{answers:?}");
    let o = program(&folder.0, &["key"]).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stdout));
}

#[test]
fn a_start_says_whether_the_key_is_new_to_the_store() {
    let folder = Folder::new();
    let start = || {
        let mut serve = program(&folder.0, &["serve"]);
        serve.env("MAER_SYNC_BIND", "127.0.0.1:0");
        let (said, code) = started(serve);
        assert_eq!(code, None, "{said}");
        ["a static key was made: ", "this service now answers as ", "serving as "].map(|what| said.contains(what))
    };
    assert_eq!(start(), [true, true, false], "the first start");
    assert_eq!(start(), [false, false, true], "every other one");
    rusqlite::Connection::open(folder.0.join("maer-sync.sqlite")).unwrap().execute("DELETE FROM meta WHERE key='static_key'", []).unwrap();
    assert_eq!(start(), [false, true, false], "a store that remembers none");
    assert_eq!(start(), [false, false, true]);
}
