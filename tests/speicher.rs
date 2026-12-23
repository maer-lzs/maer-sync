// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The store.
//!
//! The stores of the two older forms are made here from their own tables, so a
//! service that no longer opens or completes one of them is red.

mod common;

use common::{Tokens, FIRST, SECOND};
use maer_sync::signin::{NewPassword, Offer};
use maer_sync::store::{Anmeldung, Store, StoreError, LOG_WAIT, SCHEMA};
use maer_sync::writes;

fn wegwerf(name: &str) -> String {
    let d = std::env::temp_dir().join(format!("maer-sync-zeuge-{name}-{}", std::process::id()));
    let _ = std::fs::remove_file(&d);
    d.to_string_lossy().into_owned()
}

#[test]
fn a_fresh_store_carries_its_form_and_its_tables() {
    let pfad = wegwerf("frisch");
    let s = Store::open(&pfad, 10, None).expect("anlegen");
    let gefunden: String = s.db
        .query_row("SELECT value FROM meta WHERE key='schema'", [], |r| r.get(0))
        .expect("Gestalt steht drin");
    assert_eq!(gefunden, SCHEMA.to_string());
    // The tables are really there, not only claimed.
    for t in ["documents", "accounts", "tokens", "meta"] {
        let n: i64 = s.db.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
            [t], |r| r.get(0)).unwrap();
        assert_eq!(n, 1, "Tabelle {t} fehlt");
    }
    let _ = std::fs::remove_file(&pfad);
}

#[test]
fn what_is_written_is_read_and_the_version_counts_up() {
    let pfad = wegwerf("schreiben");
    let mut s = Store::open(&pfad, 10, None).expect("anlegen");
    let (u1, e1) = s.write("lzs", "stands", b"erster", 1, "", None, false).expect("Schrieb");
    assert_eq!(u1.status, writes::WRITTEN);
    assert_eq!(e1.as_deref(), Some("1"));

    let held = s.current("lzs", "stands", "").expect("lesen").expect("da");
    assert_eq!(held.body, b"erster");
    assert_eq!(held.format, 1);
    assert_eq!(held.etag, "1");

    // A write that names the version it read goes through.
    let (u2, e2) = s.write("lzs", "stands", b"zweiter Stand", 1, "", Some("1"), false).unwrap();
    assert_eq!(u2.status, writes::WRITTEN);
    assert_eq!(e2.as_deref(), Some("2"));
    assert_eq!(s.versions("lzs", "stands", "").unwrap(), vec![1, 2]);
    let _ = std::fs::remove_file(&pfad);
}

#[test]
fn a_write_against_a_wrong_version_leaves_no_trace() {
    let pfad = wegwerf("cas");
    let mut s = Store::open(&pfad, 10, None).expect("anlegen");
    s.write("lzs", "stands", b"erster", 1, "", None, false).unwrap();

    // A wrong version: 412, and what is there stays.
    let (u, e) = s.write("lzs", "stands", b"ueberschreiben", 1, "", Some("9"), false).unwrap();
    assert_eq!(u.status, writes::STALE);
    assert!(e.is_none());
    // Silence is no claim: 412 without a version too.
    let (u2, _) = s.write("lzs", "stands", b"blind", 1, "", None, false).unwrap();
    assert_eq!(u2.status, writes::STALE);

    // One version, and its body is the old one.
    assert_eq!(s.versions("lzs", "stands", "").unwrap(), vec![1]);
    assert_eq!(s.current("lzs", "stands", "").unwrap().unwrap().body, b"erster");
    let _ = std::fs::remove_file(&pfad);
}

#[test]
fn only_the_newest_versions_are_kept() {
    let pfad = wegwerf("rotation");
    let mut s = Store::open(&pfad, 3, None).expect("anlegen");
    let mut etikett: Option<String> = None;
    for i in 1..=5 {
        let koerper = format!("stand {i} mit genug Bytes, damit kein Einbruch entsteht");
        let (u, e) = s.write("lzs", "stands", koerper.as_bytes(), 1, "",
                             etikett.as_deref(), false).unwrap();
        assert_eq!(u.status, writes::WRITTEN, "Schrieb {i}: {}", u.reason);
        etikett = e;
    }
    assert_eq!(s.versions("lzs", "stands", "").unwrap(), vec![3, 4, 5],
               "keep=3 laesst die drei neuesten stehen");
    let _ = std::fs::remove_file(&pfad);
}

#[test]
fn a_store_of_a_newer_service_is_not_opened() {
    // A service that was rolled back does not migrate backwards and does not
    // guess.
    let pfad = wegwerf("zukunft");
    {
        let s = Store::open(&pfad, 10, None).expect("anlegen");
        s.db.execute("UPDATE meta SET value='99' WHERE key='schema'", []).unwrap();
    }
    match Store::open(&pfad, 10, None) {
        Err(StoreError::AheadOfService(grund)) => {
            assert!(grund.contains("does not migrate backwards"), "Grund: {grund}");
        }
        Err(e) => panic!("falscher Fehler: {e:?}"),
        Ok(_) => panic!("ein Speicher aus der Zukunft wurde geoeffnet"),
    }
    let _ = std::fs::remove_file(&pfad);
}

#[test]
fn the_scopes_of_a_document_are_listed_with_their_versions() {
    let pfad = wegwerf("bereiche");
    let mut s = Store::open(&pfad, 10, None).expect("anlegen");
    s.write("lzs", "stands", b"eins", 1, "geraet-a", None, false).unwrap();
    s.write("lzs", "stands", b"zwei", 1, "geraet-b", None, false).unwrap();
    s.write("lzs", "stands", b"zwei aber laenger", 1, "geraet-b", Some("1"), false).unwrap();
    let b = s.scopes("lzs", "stands").unwrap();
    assert_eq!(b, vec![("geraet-a".to_string(), "1".to_string(), 1),
                       ("geraet-b".to_string(), "2".to_string(), 1)]);
    let _ = std::fs::remove_file(&pfad);
}

// ------------------------------------------------- Stores of older versions

const SECRET: &str = "a long enough secret";

fn holds_its_documents(s: &Store) {
    let held = s.current("anna", "stands", "").unwrap().expect("the document is there");
    assert_eq!((held.body.as_slice(), held.format, held.etag.as_str()), (&b"{\"a\":1}"[..], 1, "2"));
    assert_eq!(s.versions("anna", "stands", "").unwrap(), [1, 2]);
    let schema: String = s.db.query_row("SELECT value FROM meta WHERE key='schema'", [], |r| r.get(0)).unwrap();
    assert_eq!(schema, SCHEMA.to_string(), "an older service now knows that it must not open it");
}

#[test]
fn a_store_from_before_the_accounts_opens_and_takes_one() {
    let path = wegwerf("schema-1");
    rusqlite::Connection::open(&path).unwrap().execute_batch(FIRST).unwrap();
    let mut s = Store::open(&path, 10, None).expect("the first form opens");
    holds_its_documents(&s);
    s.create_account("anna", SECRET).unwrap();
    assert!(s.issue_token("anna", SECRET, "d").unwrap().is_some());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn an_account_from_before_the_proof_signs_in_keeps_its_devices_and_moves() {
    use maer_sync::authorization::{hash_secret, token_digest};
    let path = wegwerf("schema-2");
    {
        let old = rusqlite::Connection::open(&path).unwrap();
        old.execute_batch(&format!("{FIRST}{SECOND}")).unwrap();
        old.execute("INSERT INTO accounts VALUES ('anna', ?1, 1.0)", [hash_secret(SECRET, &[3; 16]).unwrap()]).unwrap();
        old.execute("INSERT INTO tokens VALUES (?1, 'anna', 'phone', 2.0)", [token_digest("handed out long ago")]).unwrap();
    }
    // Twice: what was added is not added again.
    drop(Store::open(&path, 10, None).expect("the second form opens"));
    let mut s = Store::open(&path, 10, None).unwrap();
    holds_its_documents(&s);
    assert_eq!(s.owner_of_token(&token_digest("handed out long ago")).unwrap().as_deref(), Some("anna"));
    let account = s.konto("anna").unwrap().unwrap();
    assert_eq!((account.form.as_str(), account.betreiber, account.umgezogen), ("secret", false, None));
    assert_eq!(s.salz_fuer("anna").unwrap().form, "secret");
    assert!(s.geraete("anna").unwrap().is_empty());
    assert!(s.issue_token("anna", SECRET, "tablet").unwrap().is_some(), "the old password signs in");

    let new = NewPassword { salt: vec![7; 16], rounds: 600_000, proof: vec![9; 32] };
    let check = s.sign_in_check("anna", "phone", Offer::Secret(SECRET.into()), Some(new)).unwrap();
    assert!(matches!(s.sign_in_finish(check.derive()).unwrap(), Anmeldung::Zeichen(_)));
    assert_eq!(s.owner_of_token(&token_digest("handed out long ago")).unwrap(), None, "withdrawn with the move");
    assert_eq!(s.konto("anna").unwrap().unwrap().form, "proof");
    let _ = std::fs::remove_file(&path);
}

// ------------------------------------------------- Several at one store

thread_local! {
    /// Another program in the middle of a step.
    static BESIDE: std::cell::RefCell<Option<rusqlite::Connection>> = const { std::cell::RefCell::new(None) };
}

/// The other program comes to its end. Whether it was still at work.
fn ends() -> bool {
    BESIDE.with(|b| match b.borrow_mut().take() {
        Some(db) => { db.execute_batch("COMMIT").unwrap(); true }
        None => false,
    })
}

/// A new file that somebody else has locked, and a connection to it that does
/// not wait by itself.
fn a_locked_new_file(name: &str) -> (common::Files, rusqlite::Connection) {
    let path = wegwerf(name);
    let other = rusqlite::Connection::open(&path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE; CREATE TABLE just_made (a)").unwrap();
    BESIDE.with(|b| *b.borrow_mut() = Some(other));
    let db = rusqlite::Connection::open(&path).unwrap();
    db.busy_timeout(std::time::Duration::ZERO).unwrap();
    (common::Files(path.into()), db)
}

#[test]
fn a_store_waits_for_somebody_who_is_just_making_its_file() {
    let (_files, db) = a_locked_new_file("being-made");
    let mut pauses = 0;
    let s = Store::over(db, 10, None, common::FOREVER, &mut || {
        pauses += 1;
        assert!(ends(), "one pause is enough");
    }).expect("the other one is ready");
    assert_eq!(pauses, 1);
    let log: String = s.db.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    assert_eq!(log, "wal");
}

#[test]
fn a_file_that_stays_locked_is_said_when_the_wait_is_over() {
    let (_files, db) = a_locked_new_file("stays-locked");
    let Err(e) = Store::over(db, 10, None, std::time::Duration::ZERO, &mut || panic!("no time is left for a pause"))
        else { panic!("opened a locked file") };
    assert_eq!(e.to_string(), "somebody else keeps the file locked");
    assert!(ends(), "it is still locked");
    assert_eq!(LOG_WAIT, std::time::Duration::from_secs(5));
}

/// Raising a store begins with the lock. Without it the step would have read
/// the store as it was and could not write any more.
#[test]
fn an_older_store_is_raised_after_somebody_who_is_writing_to_it() {
    for (name, tables) in [("raise-1", FIRST.to_string()), ("raise-2", format!("{FIRST}{SECOND}"))] {
        let path = wegwerf(name);
        let _files = common::Files(path.clone().into());
        let other = rusqlite::Connection::open(&path).unwrap();
        other.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(())).unwrap();
        other.execute_batch(&tables).unwrap();
        other.execute_batch("BEGIN IMMEDIATE; INSERT INTO documents VALUES ('bodo', 'stands', '', 1, x'7b7d', 1, 7.0)").unwrap();
        BESIDE.with(|b| *b.borrow_mut() = Some(other));
        let mut db = rusqlite::Connection::open(&path).unwrap();
        db.busy_handler(Some(|_| ends())).unwrap();
        let s = Store::over(db, 10, None, LOG_WAIT, &mut || panic!("it has its log")).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!ends(), "{name}: it waited for the other one");
        holds_its_documents(&s);
        assert!(s.current("bodo", "stands", "").unwrap().is_some(), "{name}");
    }
}

#[test]
fn an_older_store_opens_for_everybody_who_comes_at_once() {
    for (name, tables) in [("at-once-1", FIRST.to_string()), ("at-once-2", format!("{FIRST}{SECOND}"))] {
        let path = wegwerf(name);
        let _files = common::Files(path.clone().into());
        rusqlite::Connection::open(&path).unwrap().execute_batch(&tables).unwrap();
        let ready = std::sync::Barrier::new(8);
        std::thread::scope(|t| for _ in 0..8 { t.spawn(|| {
            ready.wait();
            holds_its_documents(&Store::open(&path, 10, None).unwrap_or_else(|e| panic!("{name}: {e}")));
        }); });
    }
}

#[test]
fn the_newest_versions_stay_when_their_number_gets_another_digit() {
    let path = wegwerf("digits");
    let _files = common::Files(path.clone().into());
    let mut s = Store::open(&path, 3, None).unwrap();
    for n in 1..=101i64 {
        let read = (n > 1).then(|| (n - 1).to_string());
        let body = format!("state {n:03}");
        let (said, etag) = s.write("anna", "stands", body.as_bytes(), 1, "", read.as_deref(), false).unwrap();
        assert!(said.accepted(), "{n}: {}", said.reason);
        assert_eq!(etag, Some(n.to_string()));
        assert_eq!(s.versions("anna", "stands", "").unwrap(), ((n - 2).max(1)..=n).collect::<Vec<_>>());
        let held = s.current("anna", "stands", "").unwrap().unwrap();
        assert_eq!((held.body, held.etag), (body.into_bytes(), n.to_string()));
        assert_eq!(s.scopes("anna", "stands").unwrap(), [(String::new(), n.to_string(), 1)]);
    }
}

#[test]
fn a_name_somebody_takes_in_the_same_moment_is_said_to_be_taken() {
    let path = wegwerf("same-name");
    let _files = common::Files(path.clone().into());
    let mut s = Store::open(&path, 10, None).unwrap();
    let other = rusqlite::Connection::open(&path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE; INSERT INTO accounts (owner, secret, made_at) VALUES ('anna', 'of the other', 1.0)").unwrap();
    BESIDE.with(|b| *b.borrow_mut() = Some(other));
    s.db.busy_handler(Some(|_| ends())).unwrap();
    let said = s.create_account("anna", SECRET).unwrap_err().to_string();
    assert!(!ends(), "it waited for the other one");
    assert_eq!(said, "an account named 'anna' is already here");
    let held: String = s.db.query_row("SELECT secret FROM accounts", [], |r| r.get(0)).unwrap();
    assert_eq!(held, "of the other");
}
