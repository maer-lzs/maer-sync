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
    // Nobody can tell whose they are, so they are no part of a new account.
    assert!(s.create_account("anna", SECRET).is_err());
    holds_its_documents(&s);
    s.create_account("bodo", SECRET).unwrap();
    assert!(s.issue_token("bodo", SECRET, "d").unwrap().is_some());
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
        other.execute_batch(&format!("{tables} INSERT INTO meta VALUES ('static_key', 'the key')")).unwrap();
        other.execute_batch("BEGIN IMMEDIATE; INSERT INTO documents VALUES ('bodo', 'stands', '', 1, x'7b7d', 1, 7.0)").unwrap();
        BESIDE.with(|b| *b.borrow_mut() = Some(other));
        let mut db = rusqlite::Connection::open(&path).unwrap();
        db.busy_handler(Some(|_| ends())).unwrap();
        let s = Store::over(db, 10, None, LOG_WAIT, &mut || panic!("it has its log")).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!ends(), "{name}: it waited for the other one");
        holds_its_documents(&s);
        assert!(s.current("bodo", "stands", "").unwrap().is_some(), "{name}");
        assert_eq!(s.remembered_key().unwrap().as_deref(), Some("the key"), "{name}");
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

/// Documents without an account belong to nobody. Whoever got their name would
/// read them, so there is no account of that name before they are gone, also
/// when they come in the moment the account is made.
#[test]
fn a_new_account_never_gets_documents_that_were_there_before_it() {
    const LEFT: &str = "INSERT INTO documents VALUES ('dora', 'stands', 'g1', 1, x'7b7d', 1, 1.0)";
    const REFUSED: &str = "there is no account named 'dora', but documents lie under that name, and a new account would get them; \
`account-remove dora` drops them after a backup";
    for in_the_same_moment in [false, true] {
        let path = wegwerf("left-behind");
        let _files = common::Files(path.clone().into());
        let mut s = Store::open(&path, 10, None).unwrap();
        let other = rusqlite::Connection::open(&path).unwrap();
        if in_the_same_moment {
            other.execute_batch(&format!("BEGIN IMMEDIATE; {LEFT}")).unwrap();
            BESIDE.with(|b| *b.borrow_mut() = Some(other));
            s.db.busy_handler(Some(|_| ends())).unwrap();
        } else {
            other.execute_batch(LEFT).unwrap();
        }
        assert_eq!(s.create_account("dora", SECRET).unwrap_err().to_string(), REFUSED);
        assert!(!ends(), "it waited for the other one");
        assert!(s.db.is_autocommit(), "the store is free for the next one");
        assert!(s.konto("dora").unwrap().is_none());
        assert!(s.current("dora", "stands", "g1").unwrap().is_some(), "nothing was dropped");
        s.create_account("bodo", SECRET).expect("another name is free");
        assert_eq!(s.remove_account("dora").unwrap(), (0, 1));
        s.create_account("dora", SECRET).unwrap();
        assert_eq!(s.scopes("dora", "stands").unwrap(), []);
    }
}

// ------------------------------------------------- What the store is made of

#[test]
fn the_tables_are_laid_down_word_for_word_as_ever() {
    let laid = |tables: &str| {
        let path = wegwerf("tables");
        let _files = common::Files(path.clone().into());
        rusqlite::Connection::open(&path).unwrap().execute_batch(tables).unwrap();
        let s = Store::open(&path, 10, None).unwrap();
        let mut q = s.db.prepare("SELECT name, sql FROM sqlite_master WHERE sql IS NOT NULL").unwrap();
        let all: std::collections::BTreeMap<String, String> = q.query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?))).unwrap()
            .map(|r| { let (n, s) = r.unwrap(); (n, s.split_whitespace().collect::<Vec<_>>().join(" ")) }).collect();
        all
    };
    let fresh = laid("");
    assert_eq!(laid(FIRST), fresh, "raised from the first form");
    assert_eq!(laid(&format!("{FIRST}{SECOND}")), fresh, "raised from the second form");
    assert_eq!(fresh.len(), 5);
    assert_eq!(fresh["accounts"], "CREATE TABLE accounts ( owner TEXT PRIMARY KEY, secret TEXT NOT NULL, made_at REAL NOT NULL , \
form TEXT NOT NULL DEFAULT 'secret', salt TEXT, rounds INTEGER, operator INTEGER NOT NULL DEFAULT 0, moved_at REAL)");
    assert_eq!(fresh["sign_ins"], "CREATE TABLE sign_ins ( owner TEXT NOT NULL, device TEXT NOT NULL DEFAULT '', form TEXT NOT NULL, \
at REAL NOT NULL, PRIMARY KEY (owner, device), FOREIGN KEY (owner) REFERENCES accounts(owner) ON DELETE CASCADE )");
}

/// Every document beside the one in the middle differs from it in one part of
/// its name, was written before and after it, and is further.
#[test]
fn a_document_is_read_written_and_dropped_by_its_whole_name() {
    let path = wegwerf("neighbours");
    let _files = common::Files(path.clone().into());
    let mut s = Store::open(&path, 2, None).unwrap();
    // What does not ask for an order gets the other one.
    s.db.execute_batch("PRAGMA reverse_unordered_selects=ON").unwrap();
    let beside = [["a", "m", "m"], ["z", "m", "m"], ["m", "a", "m"], ["m", "z", "m"], ["m", "m", "a"], ["m", "m", "z"]];
    let lay = |s: &Store, [o, k, c]: [&str; 3], version: i64, format: i64| {
        s.db.execute("INSERT INTO documents VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1.0)",
                     rusqlite::params![o, k, c, version, format!("{o}{k}{c}{version}").into_bytes(), format]).unwrap();
    };
    let others = |s: &Store| -> Vec<(String, i64)> {
        let mut q = s.db.prepare("SELECT owner || kind || scope, version FROM documents WHERE owner || kind || scope <> 'mmm' ORDER BY 1, 2").unwrap();
        let all = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        all
    };
    for n in beside { for v in [1, 2] { lay(&s, n, v, 7); } }
    for v in [3, 4] { lay(&s, ["m", "m", "m"], v, 2); }
    for n in beside { for v in [3, 4, 9] { lay(&s, n, v, 7); } }
    let before = others(&s);

    let held = s.current("m", "m", "m").unwrap().unwrap();
    assert_eq!((held.body.as_slice(), held.format, held.etag.as_str()), (&b"mmm4"[..], 2, "4"));
    assert_eq!(s.versions("m", "m", "m").unwrap(), [3, 4]);
    let listed = |scope: &str, v: &str, f| (scope.to_string(), v.to_string(), f);
    assert_eq!(s.scopes("m", "m").unwrap(), [listed("a", "9", 7), listed("m", "4", 2), listed("z", "9", 7)]);
    let (said, etag) = s.write("m", "m", b"mmm5", 2, "m", Some("4"), false).unwrap();
    assert!(said.accepted(), "{}", said.reason);
    assert_eq!(etag.as_deref(), Some("5"));
    assert_eq!(s.versions("m", "m", "m").unwrap(), [4, 5]);
    assert_eq!(others(&s), before, "nothing beside it was touched");

    assert_eq!(s.remove_account("m").unwrap().1, 2 + 4 * 5);
    assert_eq!(others(&s), before.iter().filter(|(n, _)| !n.starts_with('m')).cloned().collect::<Vec<_>>());
}

/// The rows of `meta` are found by their name, wherever they stand.
#[test]
fn what_the_store_remembers_is_found_by_its_name() {
    let path = wegwerf("meta");
    let _files = common::Files(path.clone().into());
    let salt = |s: &mut Store| s.salz_fuer("nobody").unwrap().salt;
    let (first, key) = {
        let mut s = Store::open(&path, 10, None).unwrap();
        s.remember_key("the key").unwrap();
        (salt(&mut s), s.remembered_key().unwrap())
    };
    assert_eq!(key.as_deref(), Some("the key"));
    for turned in ["key DESC", "key ASC"] {
        rusqlite::Connection::open(&path).unwrap().execute_batch(&format!(
            "CREATE TABLE m AS SELECT * FROM meta; DELETE FROM meta; INSERT INTO meta VALUES ('a note', '{}');
             INSERT INTO meta SELECT * FROM m ORDER BY {turned}; DROP TABLE m;", "ab".repeat(32))).unwrap();
        let mut s = Store::open(&path, 10, None).expect(turned);
        assert_eq!((salt(&mut s), s.remembered_key().unwrap()), (first.clone(), key.clone()), "{turned}");
        s.remember_key("another").unwrap();
        s.remember_key("the key").unwrap();
        assert_eq!(salt(&mut Store::open(&path, 10, None).unwrap()), first, "{turned}");
        s.db.execute("DELETE FROM meta WHERE key='a note'", []).unwrap();
    }
}

/// Every row of these tables that is not of this owner.
fn of_the_others(s: &Store, owner: &str) -> Vec<String> {
    ["accounts", "tokens", "sign_ins"].iter().flat_map(|t| {
        let mut q = s.db.prepare(&format!("SELECT * FROM {t} WHERE owner <> ?1 ORDER BY 1, 2")).unwrap();
        let n = q.column_count();
        let all: Vec<String> = q.query_map([owner], |r| Ok((0..n).map(|i| format!("{:?}|", r.get_ref(i).unwrap())).collect())).unwrap()
            .map(Result::unwrap).collect();
        all
    }).collect()
}

#[test]
fn what_one_account_does_touches_no_other() {
    use maer_sync::authorization::token_digest;
    let path = wegwerf("accounts-beside");
    let _files = common::Files(path.clone().into());
    let mut s = Store::open(&path, 10, None).unwrap();
    s.db.execute_batch("PRAGMA reverse_unordered_selects=ON").unwrap();
    let new = |n: u8| NewPassword { salt: vec![n; 16], rounds: 600_000 + u64::from(n), proof: vec![n; 32] };
    let change = |s: &mut Store, owner: &str, offer: Offer, n: u8| {
        let check = s.sign_in_check(owner, "phone", offer, Some(new(n))).unwrap();
        match s.sign_in_finish(check.derive()).unwrap() { Anmeldung::Zeichen(t) => t, _ => panic!("{owner} did not change") }
    };
    let mut tokens = std::collections::BTreeMap::new();
    // Laid down before and after the one in the middle, one of each form.
    for owner in ["a", "m", "z"] {
        s.create_account(owner, &format!("{SECRET} of {owner}")).unwrap();
        tokens.insert(owner, s.issue_token(owner, &format!("{SECRET} of {owner}"), "tablet").unwrap().unwrap());
    }
    tokens.insert("a", change(&mut s, "a", Offer::Secret(format!("{SECRET} of a")), 1));
    let of_a: Vec<_> = s.geraete("a").unwrap().into_iter().map(|d| (d.0, d.1)).collect();
    assert_eq!(of_a, [("tablet".into(), "secret".into()), ("phone".into(), "move".into())]);
    s.db.execute("UPDATE accounts SET moved_at=5.0 WHERE owner='a'", []).unwrap();
    let before = of_the_others(&s, "m");

    // The password of the one in the middle, twice.
    let moved = change(&mut s, "m", Offer::Secret(format!("{SECRET} of m")), 7);
    assert_eq!(s.grund_des_rueckzugs(&token_digest(&tokens["m"])).unwrap().as_deref(), Some("password-changed"));
    s.db.execute_batch("UPDATE accounts SET moved_at=6.0 WHERE owner='m'; UPDATE tokens SET withdrawn='earlier' WHERE owner='m' AND device='tablet'").unwrap();
    let again = change(&mut s, "m", Offer::Proof(vec![7; 32]), 8);
    assert_eq!(s.konto("m").unwrap().unwrap().umgezogen, Some(6.0), "the time it moved stays");
    assert_eq!(s.grund_des_rueckzugs(&token_digest(&tokens["m"])).unwrap().as_deref(), Some("earlier"), "the first reason stays");
    assert_eq!(s.grund_des_rueckzugs(&token_digest(&moved)).unwrap().as_deref(), Some("password-changed"));
    assert_eq!(s.owner_of_token(&token_digest(&again)).unwrap().as_deref(), Some("m"));
    let salt = s.salz_fuer("m").unwrap();
    assert_eq!((salt.salt, salt.rounds, salt.form), (vec![8; 16], 600_008, "proof"));
    assert_eq!(of_the_others(&s, "m"), before);

    // Its devices, the one that signed in first at the beginning.
    s.db.execute_batch("UPDATE sign_ins SET at=9.0 WHERE owner='m' AND device='phone'; UPDATE sign_ins SET at=8.0 WHERE owner='m' AND device='tablet';
        INSERT INTO sign_ins VALUES ('m', 'watch', 'proof', 10.0)").unwrap();
    let devices: Vec<(String, String, f64)> = s.geraete("m").unwrap();
    assert_eq!(devices, [("tablet".into(), "secret".into(), 8.0), ("phone".into(), "change".into(), 9.0), ("watch".into(), "proof".into(), 10.0)]);

    // A reset, and the change after it.
    let once = s.zuruecksetzen("m").unwrap().unwrap();
    assert_eq!(s.grund_des_rueckzugs(&token_digest(&tokens["m"])).unwrap().as_deref(), Some("earlier"));
    assert_eq!(s.grund_des_rueckzugs(&token_digest(&again)).unwrap().as_deref(), Some("password-changed"));
    let m = s.konto("m").unwrap().unwrap();
    assert_eq!((m.form.as_str(), m.betreiber, m.umgezogen), ("secret", true, Some(6.0)));
    let kept: (Option<String>, Option<i64>) = s.db.query_row("SELECT salt, rounds FROM accounts WHERE owner='m'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(kept, (None, None), "nothing of the old password is left");
    assert_eq!(s.salz_fuer("m").unwrap().form, "secret");
    change(&mut s, "m", Offer::Secret(once), 9);
    assert!(!s.konto("m").unwrap().unwrap().betreiber);
    let phone = s.geraete("m").unwrap().into_iter().find(|d| d.0 == "phone").unwrap();
    assert_eq!(phone.1, "reset");
    assert!(phone.2 > 9.0, "and the time of it");
    assert_eq!(of_the_others(&s, "m"), before);

    // The others are read as what they are.
    let a = s.salz_fuer("a").unwrap();
    assert_eq!((a.salt, a.rounds, a.form), (vec![1; 16], 600_001, "proof"));
    assert_eq!(s.konto("a").unwrap().unwrap().umgezogen, Some(5.0));
    let z = s.konto("z").unwrap().unwrap();
    assert_eq!((z.form.as_str(), z.betreiber, z.umgezogen), ("secret", false, None));
    for owner in ["a", "z"] { assert_eq!(s.owner_of_token(&token_digest(&tokens[owner])).unwrap().as_deref(), Some(owner)); }

    assert!(s.zuruecksetzen("nobody").unwrap().is_none());
    s.remove_account("m").unwrap();
    assert!(!s.knows("m").unwrap());
    assert_eq!(of_the_others(&s, "m"), before);
}

#[test]
fn two_who_draw_the_secret_of_the_salts_at_once_get_the_same() {
    let path = wegwerf("same-salt");
    let _files = common::Files(path.clone().into());
    let mut s = Store::open(&path, 10, None).unwrap();
    let other = rusqlite::Connection::open(&path).unwrap();
    other.execute_batch(&format!("BEGIN IMMEDIATE; INSERT INTO meta VALUES ('salt_secret', '{}')", "cd".repeat(32))).unwrap();
    BESIDE.with(|b| *b.borrow_mut() = Some(other));
    s.db.busy_handler(Some(|_| ends())).unwrap();
    let salt = s.salz_fuer("nobody").unwrap().salt;
    assert!(!ends(), "it waited for the other one");
    assert_eq!(salt, maer_sync::authorization::schein_salz(&[0xcd; 32], "nobody"));
    assert_eq!(Store::open(&path, 10, None).unwrap().salz_fuer("nobody").unwrap().salt, salt);
}

#[test]
fn a_store_whose_form_is_no_number_is_not_raised() {
    let path = wegwerf("no-number");
    let _files = common::Files(path.clone().into());
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(&format!("{FIRST} UPDATE meta SET value='three'")).unwrap();
    assert!(matches!(Store::open(&path, 10, None), Err(StoreError::Gate(_))));
    assert!(matches!(Store::open_reading(&path), Err(StoreError::Gate(_))));
    let form: String = db.query_row("SELECT value FROM meta", [], |r| r.get(0)).unwrap();
    assert_eq!(form, "three");
}

#[test]
fn the_floor_a_store_was_given_is_the_one_that_holds() {
    for (floor, accepted) in [(None, false), (Some(0.05), true), (Some(0.95), false)] {
        let mut s = Store::open(":memory:", 10, floor).unwrap();
        s.write("anna", "stands", &[b'x'; 1000], 1, "", None, false).unwrap();
        assert_eq!(s.write("anna", "stands", &[b'x'; 100], 1, "", Some("1"), false).unwrap().0.accepted(), accepted, "{floor:?}");
        let more = Store::open(":memory:", 10, floor).and_then(|mut s| {
            s.write("anna", "stands", &[b'x'; 1000], 1, "", None, false)?;
            s.write("anna", "stands", &[b'x'; 900], 1, "", Some("1"), false)
        }).unwrap().0.accepted();
        assert_eq!(more, floor != Some(0.95), "{floor:?}, a little less");
    }
}

#[test]
fn a_store_that_is_only_asked_cannot_be_written_to() {
    let path = wegwerf("asked");
    let _files = common::Files(path.clone().into());
    drop(Store::open(&path, 10, None).unwrap());
    assert!(Store::open_reading(&path).unwrap().db.is_readonly("main").unwrap());
}

#[test]
fn a_store_of_this_form_opens_without_waiting_for_somebody_who_writes() {
    let path = wegwerf("no-wait");
    let _files = common::Files(path.clone().into());
    drop(Store::open(&path, 10, None).unwrap());
    let other = rusqlite::Connection::open(&path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE; INSERT INTO meta VALUES ('a note', 'x')").unwrap();
    BESIDE.with(|b| *b.borrow_mut() = Some(other));
    let mut db = rusqlite::Connection::open(&path).unwrap();
    db.busy_handler(Some(|_| ends())).unwrap();
    Store::over(db, 10, None, LOG_WAIT, &mut || panic!("it has its log")).unwrap();
    assert!(ends(), "the other one is still at work");
}

#[test]
fn what_is_no_name_and_no_secret_opens_nothing() {
    use maer_sync::authorization::derivations;
    let mut s = Store::open(":memory:", 10, None).unwrap();
    assert!(matches!(s.create_account("", SECRET), Err(StoreError::Refused(_))));
    assert!(matches!(s.remove_account(""), Err(StoreError::Refused(_))));
    assert!(matches!(s.zuruecksetzen(""), Err(StoreError::Refused(_))));
    assert!(matches!(s.create_account("anna", ""), Err(StoreError::Refused(_))));
    s.create_account("anna", SECRET).unwrap();
    assert!(s.issue_token("anna", "", "d").unwrap().is_none(), "an empty secret signs nobody in");
    let before = derivations();
    assert!(s.create_account("anna", SECRET).is_err());
    assert_eq!(derivations(), before, "a name that is taken costs nothing");
    assert_eq!(s.decoy().unwrap(), s.decoy().unwrap(), "it is made once");
}

#[test]
fn what_stands_in_the_store_and_reads_as_nothing_is_not_guessed() {
    let mut s = Store::open(":memory:", 10, None).unwrap();
    s.create_account("anna", SECRET).unwrap();
    s.db.execute("UPDATE accounts SET form='of a later service'", []).unwrap();
    assert_eq!(s.salz_fuer("anna").unwrap().form, "proof", "only a form that is known says that the service knows the password");
    for bad in ["", "no hex", "abcd"] {
        let mut s = Store::open(":memory:", 10, None).unwrap();
        s.db.execute("INSERT INTO meta VALUES ('salt_secret', ?1)", [bad]).unwrap();
        assert!(s.salz_fuer("nobody").is_err(), "{bad:?}: another secret would change the salt of every name");
    }
}

// ------------------------------------------------- A step that fails

fn everything(s: &Store) -> Vec<String> {
    ["accounts", "documents", "tokens", "sign_ins", "meta"].iter().flat_map(|t| {
        let mut q = s.db.prepare(&format!("SELECT * FROM {t} ORDER BY 1, 2, 3, 4").replace("meta ORDER BY 1, 2, 3, 4", "meta ORDER BY 1")).unwrap();
        let n = q.column_count();
        let all: Vec<String> = q.query_map([], |r| Ok((0..n).map(|i| format!("{:?}|", r.get_ref(i).unwrap())).collect())).unwrap()
            .map(Result::unwrap).collect();
        all
    }).collect()
}

/// Whoever changes something says so when it did not happen, and then nothing
/// of it did: whether a step on the way fails or only the end of it.
#[test]
fn a_change_that_fails_is_an_error_and_changes_nothing() {
    type Change = fn(&mut Store) -> Result<(), StoreError>;
    fn new() -> NewPassword { NewPassword { salt: vec![7; 16], rounds: 600_000, proof: vec![9; 32] } }
    fn signs_in(s: &mut Store, change: Option<NewPassword>) -> Result<(), StoreError> {
        let check = s.sign_in_check("anna", "phone", Offer::Secret(SECRET.into()), change)?.derive();
        s.sign_in_finish(check).map(|_| ())
    }
    fn removes_what_is_held(s: &mut Store) -> Result<(), StoreError> {
        let path = wegwerf("held");
        let _file = common::Files(path.clone().into());
        let copy = s.copy_beside(&path)?;
        s.remove_account_held_in("anna", copy).map(|gone| assert_eq!(gone.unwrap().documents, 2))
    }
    let changes: [(&str, Change, &[&str]); 10] = [
        ("a write", |s| s.write("anna", "stands", b"{}", 1, "", Some("2"), false).map(|_| ()),
         &["INSERT ON documents", "DELETE ON documents"]),
        ("a write of a device", |s| {
            s.write_with_token("of the tablet", "anna", "stands", b"{}", 1, "", Some("2"), false).map(|w| assert!(w.is_some()))
        }, &["INSERT ON documents"]),
        ("a new account", |s| s.create_account("bodo", SECRET), &["INSERT ON accounts"]),
        ("a removal", |s| s.remove_account("anna").map(|_| ()), &["DELETE ON documents", "DELETE ON accounts"]),
        ("a removal after a backup", removes_what_is_held, &["DELETE ON documents", "DELETE ON accounts"]),
        ("a reset", |s| s.zuruecksetzen("anna").map(|_| ()), &["UPDATE ON accounts", "UPDATE ON tokens"]),
        ("a sign-in", |s| signs_in(s, None), &["INSERT ON tokens", "INSERT ON sign_ins"]),
        ("a change of password", |s| signs_in(s, Some(new())),
         &["UPDATE ON accounts", "UPDATE ON tokens", "INSERT ON tokens", "INSERT ON sign_ins"]),
        ("a key", |s| s.remember_key("a key"), &["INSERT ON meta"]),
        ("the secret of the salts", |s| s.salz_fuer("nobody").map(|_| ()), &["INSERT ON meta"]),
    ];
    let stored = maer_sync::authorization::hash_secret(SECRET, &[3; 16]).unwrap();
    let fresh = || {
        let mut s = Store::open(":memory:", 2, None).unwrap();
        s.db.execute("INSERT INTO accounts (owner, secret, made_at) VALUES ('anna', ?1, 1.0)", [&stored]).unwrap();
        s.write("anna", "stands", b"{}", 1, "", None, false).unwrap();
        s.write("anna", "stands", b"{}", 1, "", Some("1"), false).unwrap();
        s.db.execute("INSERT INTO tokens (digest, owner, device, made_at) VALUES ('of the tablet', 'anna', 'tablet', 1.0)", []).unwrap();
        s
    };
    for (what, change, steps) in changes {
        change(&mut fresh()).unwrap_or_else(|e| panic!("{what} works when nothing fails: {e}"));
        for step in steps {
            for (when, fails) in [
                ("on the way", "SELECT RAISE(ABORT, 'not now')"),
                // A debt that is asked for at the end.
                ("at the end", "INSERT INTO owed VALUES ('nobody')"),
            ] {
                let mut s = fresh();
                s.db.execute_batch(&format!("CREATE TABLE owed (a TEXT REFERENCES accounts(owner) DEFERRABLE INITIALLY DEFERRED);
                    CREATE TRIGGER t AFTER {step} BEGIN {fails}; END")).unwrap();
                let before = everything(&s);
                assert!(change(&mut s).is_err(), "{what}, {step} fails {when}");
                assert_eq!(everything(&s), before, "{what}, {step} fails {when}");
                assert!(s.db.is_autocommit(), "{what}, {step} fails {when}: the next one can begin");
            }
        }
    }
}

#[test]
fn a_store_that_cannot_be_laid_out_is_not_opened() {
    let cases = [
        ("the documents have no place", "CREATE TABLE t (a); CREATE INDEX documents ON t(a)".to_string()),
        ("an account cannot get what is new", format!("{FIRST} CREATE VIEW accounts AS SELECT 'anna' AS owner")),
        ("a token cannot get what is new", format!("{FIRST} CREATE VIEW tokens AS SELECT 'anna' AS owner")),
        ("a new store cannot say its form", "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT);
            CREATE TRIGGER t BEFORE INSERT ON meta BEGIN SELECT RAISE(ABORT, 'not now'); END".to_string()),
        ("an older one cannot say its new form", format!("{FIRST} CREATE TRIGGER t BEFORE UPDATE ON meta BEGIN SELECT RAISE(ABORT, 'not now'); END")),
    ];
    for (what, sql) in cases {
        let path = wegwerf("not-laid-out");
        let _files = common::Files(path.clone().into());
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(&sql).unwrap();
        assert!(Store::open(&path, 10, None).is_err(), "{what}");
        let accounts: i64 = db.query_row("SELECT count(*) FROM sqlite_master WHERE type='table' AND name='sign_ins'", [], |r| r.get(0)).unwrap();
        assert_eq!(accounts, 0, "{what}: nothing is left halfway");
    }
}

#[test]
fn the_log_beside_the_store_is_cut_to_what_it_holds() {
    let s = Store::open(":memory:", 10, None).unwrap();
    for (name, value) in [("journal_size_limit", 0), ("foreign_keys", 1), ("secure_delete", 1)] {
        assert_eq!(s.db.query_row(&format!("PRAGMA {name}"), [], |r| r.get::<_, i64>(0)).unwrap(), value, "{name}");
    }
}

#[test]
fn a_copy_that_fails_leaves_nothing_and_says_so() {
    let path = wegwerf("no-copy");
    let _files = common::Files(path.clone().into());
    let folder = std::path::PathBuf::from(wegwerf("no-copy-folder"));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir(&folder).unwrap();
    let to = folder.join("copy.sqlite");
    let left = || std::fs::read_dir(&folder).unwrap().count();
    let s = Store::open(&path, 10, None).unwrap();
    s.db.execute_batch("BEGIN").unwrap();
    let said = s.copy_beside(to.to_str().unwrap()).err().expect("SQLite makes no copy inside a step").to_string();
    s.db.execute_batch("COMMIT").unwrap();
    assert!(said.contains("transaction") && !said.contains("im-entstehen"), "{said}");
    assert_eq!(left(), 0);
    // The file of the store is gone, and with it the rights the copy should get.
    std::fs::remove_file(&path).unwrap();
    let said = s.copy_beside(to.to_str().unwrap()).err().expect("no rights to take over").to_string();
    assert!(said.contains("the rights of the copy cannot be set"), "{said}");
    assert_eq!(left(), 0);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_sign_in_ends_on_the_account_as_it_is_when_its_turn_comes() {
    for (what, meanwhile, signed_in) in [
        ("somebody else writes", "INSERT INTO meta VALUES ('a note', 'x')", true),
        ("the operator sets a password", "UPDATE accounts SET operator=1", false),
        ("the account goes", "DELETE FROM accounts", false),
    ] {
        let path = wegwerf("turn");
        let _files = common::Files(path.clone().into());
        let mut s = Store::open(&path, 10, None).unwrap();
        s.create_account("anna", SECRET).unwrap();
        let check = s.sign_in_check("anna", "phone", Offer::Secret(SECRET.into()), None).unwrap().derive();
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch(&format!("BEGIN IMMEDIATE; {meanwhile}")).unwrap();
        BESIDE.with(|b| *b.borrow_mut() = Some(other));
        s.db.busy_handler(Some(|_| ends())).unwrap();
        let end = s.sign_in_finish(check).unwrap_or_else(|e| panic!("{what}: {e}"));
        assert!(!ends(), "{what}: it waited");
        assert_eq!(matches!(end, Anmeldung::Zeichen(_)), signed_in, "{what}");
        assert_eq!(matches!(end, Anmeldung::Abgewiesen), !signed_in, "{what}");
    }
}
