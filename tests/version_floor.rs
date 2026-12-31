// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! A version is given once, also over a backup that was put back and over an
//! account that was removed.
//!
//! A device keeps the version it read last and names it when it writes. Were the
//! number given a second time, for another content, that device would write over
//! what it never saw, or take the other content for its own and not read it.

mod common;

use common::SECRET;
use maer_sync::store::{Store, DEFAULT_KEEP};
use std::process::{Command, Output};

/// The largest whole number that every reader of JSON takes for itself.
const MOST: i64 = (1 << 53) - 1;

/// A folder of its own, gone with the test.
struct Files(std::path::PathBuf);

impl Files {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Files(folder)
    }
    fn path(&self, name: &str) -> String { self.0.join(name).display().to_string() }
}

impl Drop for Files {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn open(path: &str) -> Store { Store::open(path, DEFAULT_KEEP, None).unwrap() }

/// A store with the accounts `anna` and `bodo`.
fn with_accounts(files: &Files, name: &str) -> Store {
    let mut s = open(&files.path(name));
    for owner in ["anna", "bodo"] { s.create_account(owner, SECRET).unwrap(); }
    s
}

/// Writes for anna; the version it got, or the status of the refusal.
fn put(s: &mut Store, scope: &str, body: &str, read: Option<i64>) -> Result<i64, u16> {
    let read = read.map(|v| v.to_string());
    let (verdict, tag) = s.write("anna", "stands", body.as_bytes(), 1, scope, read.as_deref(), false).unwrap();
    tag.map(|t| t.parse().unwrap()).ok_or(verdict.status)
}

fn body(s: &Store, scope: &str) -> String {
    String::from_utf8(s.current("anna", "stands", scope).unwrap().unwrap().body).unwrap()
}

fn copy_of(s: &Store, files: &Files, name: &str) -> String {
    let to = files.path(name);
    s.copy_beside(&to).unwrap().put_in_place().unwrap();
    to
}

/// The backup in the place of a store: the file as it lies there, copied by hand.
fn put_back(files: &Files, backup: &str, name: &str) -> String {
    let to = files.path(name);
    std::fs::copy(backup, &to).unwrap();
    to
}

fn remembers(s: &Store) -> Vec<(String, String)> {
    let mut q = s.db.prepare("SELECT key, value FROM meta ORDER BY key").unwrap();
    let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    rows.collect::<Result<_, _>>().unwrap()
}

fn command(store: &str, words: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_maer-sync")).args(words).env("MAER_SYNC_DB", store)
        .env("MAER_SYNC_KEY", format!("{store}.key")).output().unwrap()
}

#[test]
fn a_store_that_was_never_put_back_counts_one_two_three() {
    let files = Files::new("floor-fresh");
    let mut s = with_accounts(&files, "s");
    for n in 1..=3 {
        assert_eq!(put(&mut s, "", &format!("{{\"n\": {n}}}"), (n > 1).then_some(n - 1)), Ok(n));
        // Making a backup changes nothing in the store it is made of.
        copy_of(&s, &files, "b");
    }
}

#[test]
fn a_version_from_before_the_return_fits_nothing_written_after_it() {
    let files = Files::new("floor-return");
    let mut s = with_accounts(&files, "s");
    assert_eq!(put(&mut s, "", "\"both\"", None), Ok(1));
    let backup = copy_of(&s, &files, "b");
    // What the phone writes after the backup is lost with the return.
    assert_eq!(put(&mut s, "", "\"phone\"", Some(1)), Ok(2));
    assert_eq!(put(&mut s, "new", "\"phone, new\"", None), Ok(1));

    let mut r = open(&put_back(&files, &backup, "r"));
    let tablet = put(&mut r, "", "\"tablet\"", Some(1)).unwrap();
    assert_eq!(put(&mut r, "", "\"phone again\"", Some(2)), Err(412), "the tablet got {tablet}");
    assert_eq!(body(&r, ""), "\"tablet\"");
    // Nor a document that is not in the backup at all.
    let new = put(&mut r, "new", "\"tablet, new\"", None).unwrap();
    assert_eq!(put(&mut r, "new", "\"phone again\"", Some(1)), Err(412), "the tablet got {new}");
    assert_eq!(body(&r, "new"), "\"tablet, new\"");
    // From there on it counts one by one, and below what JSON carries.
    assert_eq!(put(&mut r, "", "\"tablet 2\"", Some(tablet)), Ok(tablet + 1));
    assert!(tablet > 1 << 40 && tablet < 1 << 42, "{tablet}");
}

#[test]
fn the_same_backup_put_back_twice_gives_other_versions() {
    let files = Files::new("floor-twice");
    let mut s = with_accounts(&files, "s");
    put(&mut s, "", "1", None).unwrap();
    let backup = copy_of(&s, &files, "b");
    let given: std::collections::BTreeSet<i64> = (0..8).map(|n| {
        put(&mut open(&put_back(&files, &backup, &format!("r{n}"))), "", "2", Some(1)).unwrap()
    }).collect();
    assert_eq!(given.len(), 8, "{given:?}");
}

#[test]
fn a_backup_of_a_backup_begins_above_both() {
    let files = Files::new("floor-chain");
    let mut s = with_accounts(&files, "s");
    put(&mut s, "", "1", None).unwrap();
    let first = copy_of(&s, &files, "b1");
    // Nobody has written to it yet when it is backed up again.
    let second = copy_of(&open(&put_back(&files, &first, "r1")), &files, "b2");
    let mut r = open(&put_back(&files, &second, "r2"));
    let before = put(&mut r, "", "2", Some(1)).unwrap();
    assert!(before > 1 << 40, "{before}");
    // And of one that was written to.
    let third = copy_of(&r, &files, "b3");
    let lost = put(&mut r, "", "3", Some(before)).unwrap();
    let mut r = open(&put_back(&files, &third, "r3"));
    let after = put(&mut r, "", "4", Some(before)).unwrap();
    assert!(after > lost + (1 << 40), "{lost} {after}");
}

#[test]
fn whoever_only_looks_leaves_the_return_to_the_first_who_writes() {
    let files = Files::new("floor-looks");
    let mut s = with_accounts(&files, "s");
    put(&mut s, "", "\"both\"", None).unwrap();
    let store = files.path("s");
    assert!(command(&store, &["key"]).status.code().is_some());
    // The rehearsal of the command opens the copy it has just made.
    let backup = files.path("b");
    let o = command(&store, &["backup", &backup]);
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    assert_eq!(put(&mut s, "", "\"phone\"", Some(1)), Ok(2));

    let back = put_back(&files, &backup, "r");
    let marked = remembers(&open(&back));
    assert_ne!(marked, remembers(&s), "a copy says that it is one");
    for words in [&["backup", &files.path("b2")][..], &["devices", "anna"], &["key"], &["account-remove", "nobody"]] {
        command(&back, words);
        assert_eq!(remembers(&open(&back)), marked, "{words:?}");
    }
    let mut r = open(&back);
    assert_eq!(put(&mut r, "", "\"stale\"", Some(2)), Err(412));
    assert_eq!(remembers(&r), marked, "a write that was refused is none");
    assert!(put(&mut r, "", "\"tablet\"", Some(1)).unwrap() > 1 << 40);
    assert_ne!(remembers(&r), marked);
}

#[test]
fn a_write_that_breaks_off_leaves_the_return_as_it_was() {
    let files = Files::new("floor-one-step");
    let mut s = with_accounts(&files, "s");
    put(&mut s, "", "1", None).unwrap();
    let backup = copy_of(&s, &files, "b");
    let mut r = open(&put_back(&files, &backup, "r"));
    let marked = remembers(&r);
    r.db.execute_batch("CREATE TEMP TRIGGER t BEFORE INSERT ON main.documents BEGIN SELECT RAISE(ABORT, 'full'); END").unwrap();
    assert!(r.write("anna", "stands", b"2", 1, "", Some("1"), false).is_err());
    assert_eq!(remembers(&r), marked);
    r.db.execute_batch("DROP TRIGGER t").unwrap();
    assert!(put(&mut r, "", "2", Some(1)).unwrap() > 1 << 40);
}

/// The service opens a store once and keeps it, and so may two at a time.
#[test]
fn of_two_who_have_the_store_open_the_first_write_counts_for_both() {
    let files = Files::new("floor-two");
    let mut s = with_accounts(&files, "s");
    put(&mut s, "", "1", None).unwrap();
    let back = put_back(&files, &copy_of(&s, &files, "b"), "r");
    let (mut a, mut b) = (open(&back), open(&back));
    let first = put(&mut a, "", "2", Some(1)).unwrap();
    assert_eq!(put(&mut b, "", "3", Some(first)), Ok(first + 1), "once, and not once for each");
    assert_eq!(put(&mut b, "new", "1", None), Ok(first), "the floor is one for the whole store");
}

#[test]
fn a_store_from_before_goes_on_with_the_number_it_has() {
    let files = Files::new("floor-older");
    let mut s = with_accounts(&files, "s");
    s.db.execute("INSERT INTO documents (owner, kind, scope, version, body, format, written_at) \
                  VALUES ('anna', 'stands', '', 41, x'31', 1, 0.0)", []).unwrap();
    assert_eq!(put(&mut s, "", "2", Some(41)), Ok(42));
    // Its backup, made while its form is still the one before, begins above.
    s.db.execute_batch("UPDATE meta SET value='2' WHERE key='schema'").unwrap();
    let to = files.path("b");
    Store::open_reading(&files.path("s")).unwrap().copy_beside(&to).unwrap().put_in_place().unwrap();
    assert!(put(&mut open(&put_back(&files, &to, "r")), "", "3", Some(42)).unwrap() > 1 << 40);
}

#[test]
fn an_account_laid_down_anew_gets_no_version_the_one_before_it_had() {
    let files = Files::new("floor-removed");
    let removals: [fn(&mut Store, &Files); 2] = [
        |s, _| { s.remove_account("anna").unwrap(); },
        |s, files| {
            let copy = s.copy_beside(&files.path("before-remove.sqlite")).unwrap();
            assert!(s.remove_account_held_in("anna", copy).unwrap().is_some());
        },
    ];
    for (n, remove) in removals.into_iter().enumerate() {
        let mut s = with_accounts(&files, &format!("s{n}"));
        for v in 1..=3 { put(&mut s, "", "1", (v > 1).then_some(v - 1)).unwrap(); }
        put(&mut s, "other", "1", None).unwrap();
        remove(&mut s, &files);
        s.create_account("anna", SECRET).unwrap();
        // The highest of them was 3, so nothing is skipped without need.
        assert_eq!(put(&mut s, "", "\"new\"", None), Ok(4));
        assert_eq!(put(&mut s, "other", "\"new\"", None), Ok(4));
        assert_eq!(put(&mut s, "", "\"stale\"", Some(3)), Err(412));
        // Another account that is removed does not lower it.
        s.remove_account("bodo").unwrap();
        assert_eq!(put(&mut s, "third", "1", None), Ok(4));
    }
}

#[test]
fn the_numbers_end_with_a_refusal_and_never_begin_anew() {
    let files = Files::new("floor-end");
    let mut s = with_accounts(&files, "s");
    s.db.execute("INSERT INTO documents (owner, kind, scope, version, body, format, written_at) \
                  VALUES ('anna', 'stands', '', ?1, x'31', 1, 0.0)", [MOST - 1]).unwrap();
    let backup = copy_of(&s, &files, "b");
    assert_eq!(put(&mut s, "", "2", Some(MOST - 1)), Ok(MOST));
    let e = s.write("anna", "stands", b"3", 1, "", Some(&MOST.to_string()), false).unwrap_err();
    assert!(e.to_string().contains("no version left"), "{e}");
    assert_eq!((body(&s, "").as_str(), s.versions("anna", "stands", "").unwrap()), ("2", vec![MOST - 1, MOST]));
    // No room for a leap either: nothing is written, and it stays a return.
    let mut r = open(&put_back(&files, &backup, "r"));
    let marked = remembers(&r);
    let e = r.write("anna", "stands", b"3", 1, "new", None, false).unwrap_err();
    assert!(e.to_string().contains("no version left"), "{e}");
    assert_eq!(remembers(&r), marked);
}

#[test]
fn a_copy_of_the_disk_is_told_that_it_is_one() {
    let files = Files::new("floor-command");
    let mut s = with_accounts(&files, "s");
    put(&mut s, "", "\"both\"", None).unwrap();
    s.settle().unwrap();
    let back = put_back(&files, &files.path("s"), "r");
    assert_eq!(put(&mut s, "", "\"phone\"", Some(1)), Ok(2));
    // A service that has the store open sees it with its next write.
    let mut r = open(&back);
    let o = command(&back, &["after-restore"]);
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    assert_eq!(body(&r, ""), "\"both\"");
    let tablet = put(&mut r, "", "\"tablet\"", Some(1)).unwrap();
    assert!(tablet > 1 << 40, "{tablet}");
    // Once: the write that follows does not leap again.
    assert_eq!(put(&mut r, "", "\"tablet 2\"", Some(tablet)), Ok(tablet + 1));
}

#[test]
fn the_command_names_the_accounts_whose_passwords_are_back() {
    let files = Files::new("floor-passwords");
    let s = with_accounts(&files, "s");
    s.db.execute("UPDATE accounts SET owner='bo\u{1b}[2J\ndo' WHERE owner='bodo'", []).unwrap();
    s.settle().unwrap();
    let o = command(&files.path("s"), &["after-restore"]);
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    assert!(said.starts_with("from here on every document gets versions no device has seen; nothing else was changed\n"), "{said}");
    assert!(said.contains("reset <owner>"), "{said}");
    let last = said.lines().last().unwrap();
    assert!(last.starts_with("accounts: anna bo") && !last.contains('\u{1b}'), "a name writes no line of its own: {said:?}");
    assert_eq!(said.lines().count(), 3, "{said}");
}

#[test]
fn a_store_without_accounts_has_no_password_to_name() {
    let files = Files::new("floor-no-accounts");
    let s = open(&files.path("s"));
    s.settle().unwrap();
    let o = command(&files.path("s"), &["after-restore"]);
    assert_eq!((o.status.code(), String::from_utf8_lossy(&o.stdout).lines().count()), (Some(0), 1), "{o:?}");
}

#[test]
fn a_backup_the_command_was_run_on_leaps_once() {
    let files = Files::new("floor-command-mark");
    let mut s = with_accounts(&files, "s");
    put(&mut s, "", "1", None).unwrap();
    let mut r = open(&put_back(&files, &copy_of(&s, &files, "b"), "r"));
    r.raise_versions().unwrap();
    assert!(put(&mut r, "", "2", Some(1)).unwrap() <= 1 << 41);
}

#[test]
fn the_numbers_carry_thousands_of_returns() {
    let mut s = Store::open(":memory:", DEFAULT_KEEP, None).unwrap();
    s.create_account("anna", SECRET).unwrap();
    for n in 0..4095 { s.raise_versions().unwrap_or_else(|e| panic!("return {n}: {e}")); }
    let version = put(&mut s, "", "1", None).unwrap();
    assert!(version < MOST, "{version}");
    // The end is a refusal, and it leaves the floor where it was.
    let refused = (0..4096).find_map(|_| s.raise_versions().err()).expect("the numbers end");
    assert!(refused.to_string().contains("no version left"), "{refused}");
    assert_eq!(put(&mut s, "", "2", Some(version)).map(|v| v > version && v <= MOST), Ok(true));
}

#[test]
fn a_floor_nobody_can_read_gives_no_version() {
    let files = Files::new("floor-unreadable");
    let mut s = with_accounts(&files, "s");
    for floor in ["", "many", "-1", "9007199254740992", "9223372036854775808"] {
        s.db.execute("INSERT INTO meta VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                     [maer_sync::store::FLOOR_ROW, floor]).unwrap();
        let e = s.write("anna", "stands", b"1", 1, "", None, false).unwrap_err();
        assert!(e.to_string().contains("cannot be read"), "{floor:?}: {e}");
        assert!(s.raise_versions().is_err() && s.remove_account("anna").is_err(), "{floor:?}");
        assert!(s.knows("anna").unwrap());
    }
    let o = command(&files.path("s"), &["after-restore"]);
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    assert!(String::from_utf8_lossy(&o.stderr).starts_with("refused: the floor of the versions cannot be read"), "{o:?}");
}

/// One damaged row must cost neither the other accounts their versions nor the
/// operator the removal.
#[test]
fn a_version_that_is_none_does_not_move_the_floor() {
    let files = Files::new("floor-damaged");
    for (n, damaged) in ["'broken'", "9223372036854775807", "9007199254740992", "-7"].into_iter().enumerate() {
        let mut s = with_accounts(&files, &format!("s{n}"));
        put(&mut s, "", "1", None).unwrap();
        s.db.execute(&format!("INSERT INTO documents VALUES ('bodo', 'stands', '', {damaged}, x'31', 1, 0.0)"), []).unwrap();
        let mut r = open(&put_back(&files, &copy_of(&s, &files, &format!("b{n}")), &format!("r{n}")));
        let version = put(&mut r, "", "2", Some(1)).unwrap();
        assert!(version > 1 << 40 && version < 1 << 42, "{damaged}: {version}");
        assert_eq!(s.remove_account("bodo").unwrap(), (1, 1), "{damaged}");
        assert_eq!(put(&mut s, "", "2", Some(1)), Ok(2), "{damaged}");
    }
}

#[test]
fn a_copy_that_cannot_say_that_it_is_one_is_no_backup() {
    let files = Files::new("floor-unmarked");
    let mut s = with_accounts(&files, "s");
    put(&mut s, "", "1", None).unwrap();
    s.db.execute_batch("CREATE TRIGGER t BEFORE INSERT ON meta BEGIN SELECT RAISE(ABORT, 'full'); END").unwrap();
    let e = s.copy_beside(&files.path("b")).map(|_| ()).unwrap_err();
    assert!(e.to_string().contains("cannot be marked"), "{e}");
    let left: Vec<_> = std::fs::read_dir(&files.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with('b')).collect();
    assert!(left.is_empty(), "{left:?}");
}
