// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The operator commands around a backup and the key, run as the binary an
//! operator runs.
//!
//! What they have in common: a backup that is already there and good is never
//! traded for one that has not proven itself, a store that is not there is
//! never made by asking for a copy of it, and "could not be read" is not
//! "there is nothing".

mod common;

use common::{Tokens, FIRST, SECOND};
use maer_sync::befehle::{rehearsal_folder, remove_with_backup, Moment, Removal, REMOVAL_TRIES};
use maer_sync::store::{Store, DEFAULT_KEEP};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

struct Place(PathBuf);

impl Place {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!("operator-backup-{}-{}", std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("tmp")).unwrap();
        std::fs::create_dir_all(d.join("copies")).unwrap();
        Place(d)
    }
    fn store(&self) -> PathBuf { self.0.join("store.sqlite") }
    fn copy(&self) -> PathBuf { self.0.join("copies").join("copy.sqlite") }

    fn command(&self, db: &Path, tmp: &Path, words: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_maer-sync"));
        c.args(words).env("MAER_SYNC_DB", db).env("TMPDIR", tmp).current_dir(&self.0);
        c
    }
    fn run(&self, words: &[&str]) -> Output {
        self.command(&self.store(), &self.0.join("tmp"), words).output().expect("the binary runs")
    }
    /// The same with a secret on its input.
    fn told_a_secret(&self, words: &[&str]) -> Output {
        let mut child = self.command(&self.store(), &self.0.join("tmp"), words)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let _ = child.stdin.take().unwrap().write_all(b"a long enough secret\n");
        child.wait_with_output().unwrap()
    }
    fn backup(&self) -> Output { self.run(&["backup", self.copy().to_str().unwrap()]) }
    fn account(&self, owner: &str) {
        let mut kind = self.command(&self.store(), &self.0.join("tmp"), &["account", owner])
            .stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        kind.stdin.take().unwrap().write_all(b"a long enough secret\n").unwrap();
        assert!(kind.wait().unwrap().success());
    }
    fn document(&self, scope: &str, body: &[u8]) {
        let s = Store::open(self.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
        s.db.execute("INSERT INTO documents (owner, kind, scope, version, body, format, written_at) \
                      VALUES ('anna', 'stands', ?1, 1, ?2, 1, 0.0)",
                     rusqlite::params![scope, body]).unwrap();
    }
    /// A row whose version is a word: every reading of the sizes stops at it.
    fn unreadable_document(&self) {
        let s = Store::open(self.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
        s.db.execute("INSERT INTO documents (owner, kind, scope, version, body, format, written_at) \
                      VALUES ('anna', 'stands', 'g1', 'broken', x'00', 1, 0.0)", []).unwrap();
        assert!(s.sizes().is_err(), "the lever holds: the sizes cannot be read");
    }
    fn accounts(&self) -> i64 {
        let s = Store::open(self.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
        s.db.query_row("SELECT count(*) FROM accounts", [], |r| r.get(0)).unwrap()
    }
    fn beside_the_copy(&self) -> Vec<String> {
        let mut n: Vec<String> = std::fs::read_dir(self.0.join("copies")).unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        n.sort();
        n
    }
    /// A store with one document and a backup of it that passed.
    fn with_good_backup() -> (Self, Vec<u8>) {
        let p = Self::new();
        p.account("anna");
        p.document("g1", b"abcdefgh");
        let o = p.backup();
        assert_eq!(o.status.code(), Some(0), "the good backup: {}", said(&o));
        let bytes = std::fs::read(p.copy()).unwrap();
        (p, bytes)
    }
}

impl Drop for Place {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn said(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

#[test]
fn a_good_backup_stays_when_the_new_one_cannot_be_rehearsed() {
    let (p, good) = Place::with_good_backup();
    p.document("g2", b"later");
    // The rehearsal has nowhere to open the copy: its directory is a file.
    let blocked = p.0.join("no-directory");
    std::fs::write(&blocked, b"").unwrap();
    let o = p.command(&p.store(), &blocked, &["backup", p.copy().to_str().unwrap()]).output().unwrap();
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("the copy did not open as a store"), "the expected reason: {}", said(&o));
    assert!(std::fs::read(p.copy()).unwrap() == good, "the good backup is untouched");
    assert_eq!(p.beside_the_copy(), ["copy.sqlite"], "no working file is left");
}

#[test]
fn a_good_backup_stays_when_the_store_has_become_empty() {
    let (p, good) = Place::with_good_backup();
    std::fs::remove_file(p.store()).unwrap();
    for end in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(p.0.join(format!("store.sqlite{end}")));
    }
    p.account("anna");
    let o = p.backup();
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("the backup held no documents"), "{}", said(&o));
    assert!(std::fs::read(p.copy()).unwrap() == good, "the good backup is untouched");
    assert_eq!(p.beside_the_copy(), ["copy.sqlite"], "no working file is left");
}

#[test]
fn a_failed_first_backup_leaves_nothing_behind() {
    let p = Place::new();
    p.account("anna");
    p.document("g1", b"abcdefgh");
    let blocked = p.0.join("no-directory");
    std::fs::write(&blocked, b"").unwrap();
    let o = p.command(&p.store(), &blocked, &["backup", p.copy().to_str().unwrap()]).output().unwrap();
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert_eq!(p.beside_the_copy(), Vec::<String>::new(),
               "a copy that proved nothing does not lie there under the name of a backup");
}

#[test]
fn a_store_that_is_not_there_is_not_made_by_a_command_that_reads_it() {
    let (p, good) = Place::with_good_backup();
    let nowhere = p.0.join("nowhere.sqlite");
    let copy = p.copy();
    for words in [vec!["backup", copy.to_str().unwrap()], vec!["account-remove", "anna"],
                  vec!["reset", "anna"], vec!["devices", "anna"]] {
        let o = p.command(&nowhere, &p.0.join("tmp"), &words).output().unwrap();
        assert_eq!(o.status.code(), Some(2), "{words:?}: {}", said(&o));
        assert!(said(&o).contains("there is no store at"), "{words:?}: {}", said(&o));
        assert!(!nowhere.exists(), "{words:?} made a store");
    }
    assert!(std::fs::read(&copy).unwrap() == good, "the good backup is untouched");
    let made: Vec<String> = std::fs::read_dir(&p.0).unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("nowhere")).collect();
    assert!(made.is_empty(), "nothing is laid beside it: {made:?}");
}

#[test]
fn an_account_whose_documents_cannot_be_read_is_not_removed() {
    let p = Place::new();
    p.account("anna");
    p.unreadable_document();
    let o = p.run(&["account-remove", "anna"]);
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("the documents could not be read"), "the expected reason: {}", said(&o));
    assert!(said(&o).contains("nothing removed"), "{}", said(&o));
    assert_eq!(p.accounts(), 1, "the account is still there");
}

#[test]
fn an_account_without_documents_is_not_removed_when_its_backup_is_not_there() {
    let p = Place::new();
    p.account("anna");
    let blocked = p.0.join("no-directory");
    std::fs::write(&blocked, b"").unwrap();
    let o = p.command(&p.store(), &blocked, &["account-remove", "anna"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("the safety backup did not verify"), "{}", said(&o));
    assert_eq!(p.accounts(), 1, "the account is still there");
}

// What has to keep getting through.

#[test]
fn backing_up_twice_to_the_same_path_replaces_the_first() {
    let (p, first) = Place::with_good_backup();
    p.document("g2", b"later");
    let o = p.backup();
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert!(said(&o).contains("fits: 2 documents"), "{}", said(&o));
    assert!(std::fs::read(p.copy()).unwrap() != first, "the new one is in place");
    let back = Store::open(p.copy().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    assert_eq!(back.sizes().unwrap().len(), 2);
    assert_eq!(p.beside_the_copy().iter().filter(|n| !n.starts_with("copy.sqlite")).count(), 0);
}

#[test]
fn an_empty_store_still_lays_down_its_first_copy_and_says_it_measured_nothing() {
    let p = Place::new();
    p.account("anna");
    let o = p.backup();
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("the backup held no documents"), "{}", said(&o));
    assert_eq!(p.beside_the_copy(), ["copy.sqlite"]);
}

#[test]
fn an_account_without_documents_is_removed_and_its_backup_is_there() {
    let p = Place::new();
    p.account("anna");
    let o = p.run(&["account-remove", "anna"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert_eq!(p.accounts(), 0);
    let kept = std::fs::read_dir(&p.0).unwrap()
        .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains(".before-remove-anna-"))
        .count();
    assert_eq!(kept, 1, "the backup it names exists");
}

#[test]
fn an_account_with_documents_is_removed_after_a_backup_that_passed() {
    let (p, _) = Place::with_good_backup();
    let o = p.run(&["account-remove", "anna"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert!(said(&o).contains("documents dropped: 1"), "{}", said(&o));
    assert_eq!(p.accounts(), 0);
}

fn rights(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

fn set_rights(p: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn a_copy_is_open_to_nobody_the_store_is_closed_to() {
    for mode in [0o600, 0o640, 0o644] {
        let (p, _) = Place::with_good_backup();
        set_rights(&p.store(), mode);
        for what in ["over the old one", "in a free place"] {
            let o = p.backup();
            assert_eq!(o.status.code(), Some(0), "{}", said(&o));
            assert_eq!(rights(&p.copy()), mode, "{what}");
            std::fs::remove_file(p.copy()).unwrap();
        }
    }
}

#[test]
fn the_rehearsal_happens_in_a_folder_only_the_operator_can_enter() {
    let p = Place::new();
    let (a, b) = (rehearsal_folder(&p.0).unwrap(), rehearsal_folder(&p.0).unwrap());
    assert_eq!((rights(&a), rights(&b)), (0o700, 0o700));
    let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
    // What is random in the name is long, and differs from one to the next.
    let ends = |p: &Path| { let n = name(p); n[n.len() - 32..].to_string() };
    assert!(ends(&a).chars().all(|c| c.is_ascii_hexdigit()), "{}", name(&a));
    assert_ne!(ends(&a), ends(&b));
    assert!(rehearsal_folder(&p.0.join("nowhere")).is_err());
}

// Who the service is, as `key` shows it.

/// What a changed key costs, and the way around it.
fn names_the_cost(said: &str) -> bool {
    ["refuse", "lose", "old key file", "--adopt"].iter().all(|w| said.contains(w))
}

#[test]
fn a_new_identity_says_what_it_costs_and_the_first_one_costs_nothing() {
    let p = Place::new();
    let first = said(&p.run(&["key", "--new"]));
    assert!(first.contains("a new identity was made") && !first.contains("lose"), "{first}");
    let second = said(&p.run(&["key", "--new"]));
    assert!(names_the_cost(&second), "{second}");
    let kept = p.holding("identity.key.was-").into_keys().next().unwrap();
    assert!(second.contains(&format!("the previous key file was kept at {}, not overwritten", p.0.join(kept).display())), "{second}");
}

#[test]
fn taking_another_key_says_what_it_costs_and_taking_the_same_one_does_not() {
    let p = Place::new();
    assert!(p.run(&["key", "--new"]).status.success());
    let same = p.run(&["key", "--adopt"]);
    assert!(same.status.success() && !said(&same).contains("lose"), "{}", said(&same));
    assert!(said(&same).starts_with("this service now answers as "), "{}", said(&same));
    let old = std::fs::read(p.0.join("identity.key")).unwrap();
    assert!(p.run(&["key", "--new"]).status.success());
    std::fs::write(p.0.join("identity.key"), old).unwrap();
    let other = p.run(&["key", "--adopt"]);
    assert!(other.status.success(), "{}", said(&other));
    assert!(names_the_cost(&said(&other)), "{}", said(&other));
}

#[test]
fn a_remembered_key_that_cannot_be_read_is_not_a_key_nobody_recorded() {
    let p = Place::new();
    assert!(p.run(&["key", "--new"]).status.success());
    let s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    s.db.execute("UPDATE meta SET value=x'ff' WHERE key='static_key'", []).unwrap();
    let o = p.run(&["key"]);
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("the store cannot be read"), "{}", said(&o));
    assert!(!said(&o).contains("nothing yet"), "{}", said(&o));
}

#[test]
fn showing_the_key_records_nothing_and_does_not_say_it_did() {
    let p = Place::new();
    assert!(p.run(&["key", "--new"]).status.success());
    let s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    s.db.execute("DELETE FROM meta WHERE key='static_key'", []).unwrap();
    let o = p.run(&["key"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert!(said(&o).contains("this store expects: nothing yet"), "{}", said(&o));
    assert!(!said(&o).contains("recorded now"), "{}", said(&o));
    assert!(said(&o).contains("the next start of the service records this one"), "{}", said(&o));
    assert_eq!(s.remembered_key().unwrap(), None);
}

#[test]
fn showing_the_key_names_it_and_leaves_it_as_it_is() {
    let p = Place::new();
    let made = said(&p.run(&["key", "--new"]));
    let print = made.trim().rsplit(' ').next().unwrap().to_string();
    let file = p.0.join("identity.key");
    let before = std::fs::read(&file).unwrap();
    let o = p.run(&["key"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert!(said(&o).contains(&format!("the key {print} is the one this store expects")), "{}", said(&o));
    assert_eq!(std::fs::read(&file).unwrap(), before);
    let s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    assert_eq!(s.remembered_key().unwrap(), Some(print));
}

#[test]
fn showing_the_key_of_a_store_that_is_not_there_makes_none() {
    let p = Place::new();
    let o = p.run(&["key"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert!(said(&o).contains("fingerprint: none here\nthis store expects: nothing yet\n\
no static key here and none remembered, so this service is new"), "{}", said(&o));
    assert!(!p.store().exists(), "a question laid down a store");
}

#[test]
fn a_device_names_itself_and_not_the_lines_around_it() {
    let p = Place::new();
    p.account("anna");
    let s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    s.db.execute("INSERT INTO sign_ins (owner, device, form, at) VALUES ('anna', ?1, 'proof', 5.0)",
                 ["phone\u{1b}[2J\ndevice=other form=proof"]).unwrap();
    let o = p.run(&["devices", "anna"]);
    let out = said(&o);
    assert_eq!(out.lines().count(), 2, "{out:?}");
    assert!(!out.contains('\u{1b}'), "{out:?}");
    assert!(out.contains("device=phone") && out.ends_with(" form=proof at=5\n"), "{out:?}");
}

/// A backup while `times` writes land between the sizes and the copy.
fn backup_with_writes(p: &Place, times: usize) -> maer_sync::restore::RestoreVerdict {
    let store = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    let mut n = 0;
    maer_sync::befehle::backup_and_rehearse_with(&store, p.copy().to_str().unwrap(), &mut |at| {
        if at != Moment::Counted { return; }
        n += 1;
        if n <= times { p.document(&format!("between{n}"), b"written meanwhile"); }
    })
}

#[test]
fn a_write_during_the_backup_does_not_cost_the_backup() {
    let (p, first) = Place::with_good_backup();
    let v = backup_with_writes(&p, 1);
    assert!(v.passed(), "{}", v.reason);
    assert!(std::fs::read(p.copy()).unwrap() != first, "the new one is in place");
    let back = Store::open(p.copy().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    assert_eq!(back.sizes().unwrap().len(), 2, "with what was written meanwhile");
}

#[test]
fn a_store_that_never_holds_still_keeps_the_good_backup_and_says_so() {
    let (p, first) = Place::with_good_backup();
    let v = backup_with_writes(&p, usize::MAX);
    assert_eq!(v.outcome, maer_sync::restore::DIFFERS, "{}", v.reason);
    assert!(std::fs::read(p.copy()).unwrap() == first);
}

#[test]
fn a_damaged_store_is_said_in_words_and_not_in_names_of_the_program() {
    let p = Place::new();
    std::fs::write(p.store(), "this is no store at all\n".repeat(200)).unwrap();
    std::fs::write(p.0.join("identity.key"), "x").unwrap();
    for words in [vec!["account", "anna"], vec!["account-remove", "anna"], vec!["reset", "anna"], vec!["devices", "anna"],
                  vec!["key"], vec!["key", "--adopt"], vec!["key", "--new"], vec!["backup", "copy.sqlite"], vec!["serve"]] {
        // The key file is asked first by the one that only shows it.
        let code = if words == ["key"] { 1 } else { 2 };
        let mut c = p.command(&p.store(), &p.0.join("tmp"), &words);
        let mut child = c.env("MAER_SYNC_BIND", "127.0.0.1:0").stdin(Stdio::piped())
            .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let _ = child.stdin.take().unwrap().write_all(b"a long enough secret\n");
        let o = child.wait_with_output().unwrap();
        assert_eq!(o.status.code(), Some(code), "{words:?}: {}", said(&o));
        if words == ["key"] { assert!(said(&o).starts_with("refused: the key file "), "{}", said(&o)); }
        if words != ["key"] { assert!(said(&o).contains("file is not a database"), "{words:?}: {}", said(&o)); }
        assert!(!said(&o).contains("Sql") && !said(&o).contains(" { "), "{words:?}: {}", said(&o));
    }
}

#[test]
fn a_store_that_breaks_under_a_command_is_said_in_words_too() {
    // A row in the place of a table column nobody can read, met behind the opening.
    for (code, words, broken) in [
        (1, vec!["key", "--adopt"], "UPDATE meta SET value=x'ff' WHERE key='static_key'"),
        (1, vec!["key", "--new"], "UPDATE meta SET value=x'ff' WHERE key='static_key'"),
        (3, vec!["serve"], "UPDATE meta SET value=x'ff' WHERE key='static_key'"),
        (1, vec!["account", "bodo"], "CREATE TRIGGER t BEFORE INSERT ON accounts BEGIN SELECT RAISE(ABORT, 'not now'); END"),
        (1, vec!["account-remove", "anna"], "INSERT INTO documents (owner, kind, scope, version, body, format, written_at) VALUES (x'ff', 'stands', '', 1, 'b', 1, 0.0)"),
        (1, vec!["backup", "copy.sqlite"], "INSERT INTO documents (owner, kind, scope, version, body, format, written_at) VALUES (x'ff', 'stands', '', 1, 'b', 1, 0.0)"),
        (1, vec!["account-remove", "anna"], "CREATE TRIGGER t BEFORE DELETE ON accounts BEGIN SELECT RAISE(ABORT, 'not now'); END"),
        (1, vec!["reset", "anna"], "CREATE TRIGGER t BEFORE UPDATE ON accounts BEGIN SELECT RAISE(ABORT, 'not now'); END"),
        (1, vec!["devices", "anna"], "UPDATE accounts SET form=x'ff'"),
        (1, vec!["devices", "anna"], "INSERT INTO sign_ins VALUES ('anna', 'phone', x'ff', 1.0)"),
        (1, vec!["key"], "UPDATE meta SET value=x'ff' WHERE key='static_key'"),
    ] {
        let p = Place::new();
        p.account("anna");
        assert!(p.run(&["key", "--new"]).status.success());
        Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap().db.execute_batch(broken).unwrap();
        let mut child = p.command(&p.store(), &p.0.join("tmp"), &words).env("MAER_SYNC_BIND", "127.0.0.1:0")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let _ = child.stdin.take().unwrap().write_all(b"a long enough secret\n");
        let o = child.wait_with_output().unwrap();
        assert_eq!(o.status.code(), Some(code), "{words:?}: {}", said(&o));
        if words != ["backup", "copy.sqlite"] && words != ["serve"] { assert!(said(&o).contains("refused: "), "{words:?}: {}", said(&o)); }
        assert!(!said(&o).contains("Sql") && !said(&o).contains(" { "), "{words:?}: {}", said(&o));
    }
}

/// Raising the form of the store is up to the service: once it is raised, the
/// older service the operator may want to go back to does not open it.
#[test]
fn a_question_leaves_an_older_store_byte_for_byte_as_it_is() {
    use maer_sync::{identity, kennung};
    let key = [7u8; 32];
    let print = identity::fingerprint(&identity::public_of(&key)).unwrap();
    for (form, tables) in [("1", FIRST.to_string()), ("2", format!("{FIRST}{SECOND}\n\
        INSERT INTO accounts VALUES ('anna', 'scrypt$2$1$1$00$00', 1.0);"))] {
        let p = Place::new();
        kennung::write_key(&p.0.join("identity.key"), &key).unwrap();
        let old = rusqlite::Connection::open(p.store()).unwrap();
        old.execute_batch(&tables).unwrap();
        old.execute("INSERT INTO meta VALUES ('static_key', ?1)", [&print]).unwrap();
        drop(old);
        let before = std::fs::read(p.store()).unwrap();
        for (words, answer) in [
            (vec!["key"], format!("this store expects: {print}")),
            (vec!["devices", "anna"], if form == "1" { "no account named 'anna'".to_string() }
                                      else { "account anna: form=secret set-by-operator=no moved-at=not yet\nno device".to_string() }),
            (vec!["backup", "copies/copy.sqlite"], "fits: ".to_string()),
        ] {
            let o = p.run(&words);
            assert!(said(&o).contains(&answer), "form {form}, {words:?}: {}", said(&o));
            assert!(std::fs::read(p.store()).unwrap() == before, "form {form}: {words:?} changed the store");
        }
        let copy = rusqlite::Connection::open(p.copy()).unwrap();
        let held: String = copy.query_row("SELECT value FROM meta WHERE key='schema'", [], |r| r.get(0)).unwrap();
        assert_eq!(held, form, "the copy can go back to where the store came from");
    }
}

#[test]
fn a_question_is_answered_beside_a_running_service_and_finds_what_it_wrote_last() {
    let p = Place::new();
    p.account("anna");
    let running = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    running.db.execute("INSERT INTO sign_ins (owner, device, form, at) VALUES ('anna', 'phone', 'proof', 5.0)", []).unwrap();
    running.db.execute("INSERT INTO meta VALUES ('static_key', 'WHO-IT-WAS')", []).unwrap();
    let before = std::fs::read(p.store()).unwrap();
    assert!(said(&p.run(&["devices", "anna"])).contains("device=phone form=proof at=5"));
    assert!(said(&p.run(&["key"])).contains("this store expects: WHO-IT-WAS"));
    assert!(std::fs::read(p.store()).unwrap() == before, "a question moved the log into the store");
}

#[test]
fn a_file_that_holds_no_store_and_one_of_a_newer_service_are_named() {
    for (tables, sentence) in [("", "holds no store"), ("CREATE TABLE other (x)", "holds no store"),
                               ("CREATE TABLE meta (key TEXT, value TEXT); INSERT INTO meta VALUES ('schema', '99')", "does not migrate backwards")] {
        let p = Place::new();
        rusqlite::Connection::open(p.store()).unwrap().execute_batch(tables).unwrap();
        std::fs::OpenOptions::new().create(true).append(true).open(p.store()).unwrap();
        for words in [vec!["key"], vec!["devices", "anna"], vec!["backup", "copy.sqlite"]] {
            let o = p.run(&words);
            assert!(!o.status.success() && said(&o).contains(sentence), "{tables:?} {words:?}: {}", said(&o));
        }
    }
}

/// A name becomes part of the name of a file. It stays one name there, whatever
/// it holds, and two names never become the same.
#[test]
fn an_account_of_any_name_can_be_removed_and_its_backup_stays_in_the_folder() {
    let long = "n".repeat(400);
    let names = ["a/b", "a%2Fb", "../../outside", "/etc/anna", "..", ".", "a b", "a\nb", "jörg.o'neill@home", &long, &long[1..], "anna"];
    let p = Place::new();
    let mut backups = std::collections::BTreeSet::new();
    for name in names {
        p.account(name);
        let o = p.run(&["account-remove", name]);
        assert_eq!(o.status.code(), Some(0), "{name:?}: {}", said(&o));
        assert_eq!(p.run(&["devices", name]).status.code(), Some(1), "{name:?} is gone");
        let now: std::collections::BTreeSet<String> = std::fs::read_dir(&p.0).unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n.contains(".before-remove-")).collect();
        let new: Vec<_> = now.difference(&backups).cloned().collect();
        assert_eq!(new.len(), 1, "{name:?}: {new:?}");
        assert!(said(&o).contains(&new[0]) && new[0].len() <= 255, "{name:?}: {}", said(&o));
        assert!(!new[0].contains(|c: char| c.is_control() || c.is_whitespace()), "{:?}", new[0]);
        backups = now;
    }
    assert!(backups.iter().any(|b| b.starts_with("store.sqlite.before-remove-anna-")), "an ordinary name reads as it is: {backups:?}");
    let outside: Vec<_> = std::fs::read_dir(p.0.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name())
        .filter(|n| n.to_string_lossy().contains("outside")).collect();
    assert!(outside.is_empty(), "{outside:?}");
}

// A copy that keeps something never takes the place of another one.

impl Place {
    /// The files whose name holds this, with what is in them.
    fn holding(&self, piece: &str) -> std::collections::BTreeMap<String, Vec<u8>> {
        std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().path())
            .filter(|p| p.is_file() && p.file_name().unwrap().to_string_lossy().contains(piece))
            .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap())).collect()
    }
    /// Two accounts and a document of the one that stays.
    fn with_two() -> Self {
        let p = Self::new();
        for owner in ["bodo", "anna"] { p.account(owner); }
        p.document("g1", b"abcdefgh");
        p
    }
}

fn accounts_in(file: &Path) -> Vec<String> {
    let db = rusqlite::Connection::open(file).unwrap();
    let mut s = db.prepare("SELECT owner FROM accounts ORDER BY owner").unwrap();
    let all = s.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    all
}

#[test]
fn removing_an_account_a_second_time_leaves_the_backup_of_the_first() {
    let p = Place::with_two();
    assert_eq!(p.run(&["account-remove", "bodo"]).status.code(), Some(0));
    let kept = p.holding(".before-remove-");
    assert_eq!(kept.len(), 1);
    for _ in 0..3 {
        let o = p.run(&["account-remove", "bodo"]);
        assert_eq!(o.status.code(), Some(0), "{}", said(&o));
        assert_eq!(said(&o).trim(), "no account named 'bodo', nothing removed");
        assert!(p.holding(".before-remove-") == kept, "a backup came or changed");
    }
    assert_eq!(accounts_in(&p.0.join(kept.keys().next().unwrap())), ["anna", "bodo"]);
}

/// The name holds the second. Every name of the seconds to come is taken here,
/// so the command meets one whenever it runs.
#[test]
fn a_backup_whose_name_is_taken_is_counted_up() {
    let p = Place::with_two();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    for s in 0..600 {
        let mark = maer_sync::clock::mark_of(now + std::time::Duration::from_secs(s));
        std::fs::write(p.0.join(format!("store.sqlite.before-remove-bodo-{mark}.sqlite")), "good").unwrap();
    }
    let o = p.run(&["account-remove", "bodo"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    let (old, new): (Vec<_>, Vec<_>) = p.holding(".before-remove-").into_iter().partition(|(_, held)| held == b"good");
    assert_eq!((old.len(), new.len()), (600, 1), "{}", said(&o));
    assert!(new[0].0.ends_with("-2.sqlite") && said(&o).contains(&new[0].0), "{}: {}", new[0].0, said(&o));
    assert_eq!(accounts_in(&p.0.join(&new[0].0)), ["anna", "bodo"]);
}

#[test]
fn documents_without_an_account_can_still_be_removed_and_are_named() {
    let p = Place::with_two();
    let s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    s.db.execute_batch("DELETE FROM accounts WHERE owner='anna'").unwrap();
    drop(s);
    let o = p.told_a_secret(&["account", "anna"]);
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).starts_with("refused: there is no account named 'anna', but documents lie under that name"), "{}", said(&o));
    assert!(said(&o).contains("`account-remove anna`"), "{}", said(&o));
    let o = p.run(&["account-remove", "anna"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert!(said(&o).contains("no account named 'anna', but documents under that name dropped: 1"), "{}", said(&o));
    p.account("anna");
    assert!(all_under(&rusqlite::Connection::open(p.store()).unwrap(), "anna").iter().all(|r| !r.starts_with("documents")));
    assert_eq!(p.holding(".before-remove-anna-").len(), 1);
}

#[test]
fn many_removals_at_once_leave_a_whole_backup_with_the_account() {
    let p = Place::with_two();
    std::thread::scope(|s| for _ in 0..8 { s.spawn(|| {
        let o = p.run(&["account-remove", "bodo"]);
        assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    }); });
    let kept = p.holding(".before-remove-");
    assert!(kept.keys().any(|f| accounts_in(&p.0.join(f)) == ["anna", "bodo"]), "{:?}", kept.keys());
    for f in kept.keys() { assert!(accounts_in(&p.0.join(f)).contains(&"anna".into()), "{f} is whole"); }
    assert!(p.holding("im-entstehen").is_empty());
}

/// In two containers two programs have the same number, as here.
#[test]
fn two_copies_to_one_place_do_not_touch_each_other() {
    let p = Place::with_two();
    let s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    let to = p.copy();
    let (first, second) = (s.copy_beside(to.to_str().unwrap()).unwrap(), s.copy_beside(to.to_str().unwrap()).unwrap());
    assert!(Path::new(first.path()).exists() && Path::new(second.path()).exists());
    for copy in [first, second] {
        copy.put_in_place().unwrap();
        assert_eq!(accounts_in(&to), ["anna", "bodo"]);
    }
}

/// Whoever comes last, the store expects the key that lies there, and every key
/// that was one lies beside it.
#[test]
fn many_new_keys_at_once_lose_none() {
    let p = Place::with_two();
    // On a slow disk the last of them wait longer for the store than the service
    // does, and are refused. That is an answer and loses nothing, so they ask again;
    // a refused one that left a key behind would be found at the end.
    let new_key = || {
        for _ in 0..20 {
            let o = p.run(&["key", "--new"]);
            if o.status.success() || !said(&o).contains("locked") { return o; }
        }
        panic!("refused twenty times, one after the other");
    };
    let made: Vec<String> = std::thread::scope(|s| {
        let all: Vec<_> = (0..8).map(|_| s.spawn(|| {
            let o = new_key();
            assert_eq!(o.status.code(), Some(0), "{}", said(&o));
            said(&o).lines().find_map(|l| l.strip_prefix("a new identity was made: ")).unwrap().to_string()
        })).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let o = p.run(&["key"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    let mut held: Vec<String> = p.holding("identity.key").into_keys().map(|f| {
        let key = maer_sync::kennung::read_key(&p.0.join(&f)).unwrap().unwrap();
        maer_sync::identity::fingerprint(&maer_sync::identity::public_of(&key)).unwrap()
    }).collect();
    let mut made = made;
    (held.sort(), made.sort());
    assert_eq!(held, made);
}

/// The account goes only when a new file lies there and has been rehearsed.
#[test]
fn a_removal_whose_backup_fails_removes_nothing_and_leaves_what_lies_there() {
    let whole = |p: &Place, db: &Path| {
        let s = Store::open(db.to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
        assert_eq!(accounts_in(db), ["anna", "bodo"]);
        assert_eq!(s.current("anna", "stands", "g1").unwrap().unwrap().body, b"abcdefgh");
        assert!(p.holding("im-entstehen").is_empty());
    };
    // The rehearsal has nowhere to open the copy.
    let p = Place::with_two();
    assert_eq!(p.run(&["account-remove", "bodo"]).status.code(), Some(0));
    p.account("bodo");
    let kept = p.holding(".before-remove-");
    let blocked = p.0.join("no-directory");
    std::fs::write(&blocked, b"").unwrap();
    let o = p.command(&p.store(), &blocked, &["account-remove", "anna"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("did not open as a store") && said(&o).contains("nothing removed"), "{}", said(&o));
    assert!(p.holding(".before-remove-") == kept, "neither a new file nor a changed one");
    whole(&p, &p.store());

    // The copy cannot be made: its name would be longer than a file may have.
    let long = p.0.join(format!("{}.sqlite", "s".repeat(230)));
    std::fs::copy(p.store(), &long).unwrap();
    let o = p.command(&long, &p.0.join("tmp"), &["account-remove", "anna"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("did not get written") && said(&o).contains("nothing removed"), "{}", said(&o));
    whole(&p, &long);
}

/// Raising an older store is one step, so two that open it find it old or new,
/// and one that fails on the way leaves it as it was.
#[test]
fn an_older_store_that_cannot_be_raised_stays_as_it_was() {
    let p = Place::new();
    let db = rusqlite::Connection::open(p.store()).unwrap();
    // The last table of the new form cannot be made: its name is taken.
    db.execute_batch(&format!("{FIRST}{SECOND} CREATE INDEX sign_ins ON documents(owner);")).unwrap();
    let form = || -> Vec<String> {
        let mut s = db.prepare("SELECT sql FROM sqlite_master WHERE sql IS NOT NULL UNION ALL SELECT value FROM meta ORDER BY 1").unwrap();
        let all = s.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        all
    };
    let before = form();
    // A question is answered all the same, and an index is no table.
    let asked = Store::open_reading(p.store().to_str().unwrap()).unwrap();
    assert!(asked.konto("anna").unwrap().is_none() && asked.geraete("anna").unwrap().is_empty());
    drop(asked);
    assert!(Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).is_err());
    assert_eq!(form(), before);
}

/// A name is a name: SQLite would read one that begins with `file:` as an
/// address and write the copy somewhere else.
#[test]
fn a_backup_goes_to_the_file_it_was_told_whatever_the_name_begins_with() {
    let p = Place::with_two();
    for name in ["file:copy.sqlite", ":memory:"] {
        let o = p.run(&["backup", name]);
        assert_eq!(o.status.code(), Some(0), "{name}: {}", said(&o));
        assert_eq!(accounts_in(&p.0.join(name)), ["anna", "bodo"], "{name}");
        assert!(p.holding("im-entstehen").is_empty(), "{name}");
    }
}

// The service may run while an account is removed, and a device may write.

/// Every row under this name, to the last byte.
fn all_under(db: &rusqlite::Connection, owner: &str) -> Vec<String> {
    ["accounts", "documents", "tokens", "sign_ins"].iter().flat_map(|table| {
        let mut s = db.prepare(&format!("SELECT * FROM {table} WHERE owner=?1 ORDER BY 1, 2, 3, 4")).unwrap();
        let columns = s.column_count();
        let rows: Vec<String> = s.query_map([owner], |r| Ok((0..columns).map(|i| format!("{:?}|", r.get_ref(i).unwrap())).collect::<String>()))
            .unwrap().map(|r| format!("{table}|{}", r.unwrap())).collect();
        rows
    }).collect()
}

/// Two accounts; the one to remove has two versions of a document, two devices
/// and a token that was withdrawn.
fn in_use() -> (Place, Store) {
    let p = Place::with_two();
    let mut s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    assert!(s.write("anna", "stands", b"{\"a\":1}", 1, "", None, false).unwrap().0.accepted());
    assert!(s.write("anna", "stands", b"{\"a\":2}", 1, "", Some("1"), false).unwrap().0.accepted());
    for device in ["phone", "tablet"] { s.issue_token("anna", common::SECRET, device).unwrap().unwrap(); }
    s.db.execute("UPDATE tokens SET withdrawn='password-changed' WHERE device='tablet'", []).unwrap();
    // The store and its copy are compared in one order, whatever each has by itself.
    s.db.execute_batch("PRAGMA reverse_unordered_selects=ON").unwrap();
    (p, s)
}

fn remove_anna(p: &Place, s: &mut Store, between: &mut dyn FnMut()) -> Removal {
    remove_with_backup(s, "anna", p.0.join("store.sqlite.before-remove-anna.sqlite").to_str().unwrap(),
                       &mut |at| if at == Moment::BackedUp { between() })
}

#[test]
fn only_what_the_backup_holds_is_removed() {
    let changes: [(&str, &str); 10] = [
        ("a new state as large as the one before",
         "INSERT INTO documents SELECT owner, kind, scope, 3, x'7b2261223a337d', format, 9.0 FROM documents WHERE version=2"),
        ("another document", "INSERT INTO documents VALUES ('anna', 'stands', 'new', 1, x'7b7d', 1, 9.0)"),
        ("a document emptied", "INSERT INTO documents VALUES ('anna', 'stands', 'g1', 2, x'', 1, 9.0)"),
        ("an earlier version, as large as before", "UPDATE documents SET body=x'7b2261223a397d' WHERE owner='anna' AND scope='' AND version=1"),
        ("the format of a version", "UPDATE documents SET format=2 WHERE owner='anna' AND scope='' AND version=2"),
        ("an earlier version dropped", "DELETE FROM documents WHERE owner='anna' AND scope='' AND version=1"),
        ("a password", "UPDATE accounts SET operator=1 WHERE owner='anna'"),
        ("a token withdrawn", "UPDATE tokens SET withdrawn='password-changed' WHERE device='phone'"),
        ("a sign-in", "INSERT INTO sign_ins VALUES ('anna', 'watch', 'secret', 9.0)"),
        ("a token", "INSERT INTO tokens (digest, owner, device, made_at) VALUES ('00', 'anna', 'watch', 9.0)"),
    ];
    for (what, sql) in changes {
        let (p, mut s) = in_use();
        let device = rusqlite::Connection::open(p.store()).unwrap();
        let (mut backups, mut written) = (0, Vec::new());
        let done = remove_anna(&p, &mut s, &mut || {
            backups += 1;
            if backups == 1 {
                assert_eq!(device.execute(sql, []).unwrap(), 1, "{what}");
                written = all_under(&device, "anna");
            }
        });
        let Removal::Done(gone) = done else { panic!("{what}: not removed") };
        assert_eq!(backups, 2, "{what}: the backup is made anew, once");
        let backup = rusqlite::Connection::open(&gone.backup).unwrap();
        assert_eq!(all_under(&backup, "anna"), written, "{what}");
        assert_eq!(gone.accounts, 1, "{what}");
        assert_eq!(gone.documents, written.iter().filter(|r| r.starts_with("documents")).count(), "{what}");
        assert!(all_under(&s.db, "anna").is_empty(), "{what}");
        assert_eq!(accounts_in(&p.store()), ["bodo"], "{what}");
        assert_eq!(p.holding("before-remove").len(), 1, "{what}: no backup that was given up is left");
        assert!(p.holding("im-entstehen").is_empty(), "{what}");
    }
}

#[test]
fn what_somebody_else_writes_does_not_hold_a_removal_up() {
    let (p, mut s) = in_use();
    let mut device = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    let mut backups = 0;
    let done = remove_anna(&p, &mut s, &mut || {
        backups += 1;
        assert!(device.write("bodo", "stands", b"{}", 1, "", None, false).unwrap().0.accepted());
    });
    assert!(matches!(done, Removal::Done(_)));
    assert_eq!(backups, 1);
    assert_eq!(s.current("bodo", "stands", "").unwrap().unwrap().body, b"{}");
}

#[test]
fn an_account_that_is_written_to_all_the_time_stays_and_the_reason_is_said() {
    let (p, mut s) = in_use();
    let mut device = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    let mut backups = 0;
    let done = remove_anna(&p, &mut s, &mut || {
        let etag = (backups + 2).to_string();
        backups += 1;
        assert!(device.write("anna", "stands", b"{\"a\":3}", 1, "", Some(&etag), false).unwrap().0.accepted());
    });
    let Removal::Refused(why) = done else { panic!("removed although it is written to") };
    assert!(why.contains("'anna' was written to during each of 5 backups"), "{why}");
    assert_eq!(backups, 5);
    assert!(why.contains("`reset` signs its devices out"), "{why}");
    assert_eq!(accounts_in(&p.store()), ["anna", "bodo"]);
    assert_eq!(s.versions("anna", "stands", "").unwrap(), [1, 2, 3, 4, 5, 6, 7]);
    assert!(p.holding("before-remove").is_empty() && p.holding("im-entstehen").is_empty());
}

#[test]
fn an_account_that_is_gone_when_its_turn_comes_leaves_no_second_backup() {
    let (p, mut s) = in_use();
    let mut other = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    let done = remove_anna(&p, &mut s, &mut || assert_eq!(other.remove_account("anna").unwrap(), (1, 3)));
    assert!(matches!(done, Removal::Nobody));
    assert!(p.holding("before-remove").is_empty() && p.holding("im-entstehen").is_empty());
}

/// From the moment the backup has its name it stays, whatever fails after that. A
/// file the answer does not name is one the operator does not know of.
#[test]
fn a_removal_that_fails_after_its_backup_names_it() {
    for (what, sql, why) in [
        ("the deleting", "CREATE TRIGGER held BEFORE DELETE ON accounts BEGIN SELECT RAISE(ABORT, 'held up'); END", "held up"),
        ("the end of it", "CREATE TABLE held (owner TEXT REFERENCES accounts(owner) DEFERRABLE INITIALLY DEFERRED); \
INSERT INTO held VALUES ('anna')", "FOREIGN KEY constraint failed"),
    ] {
        let (p, s) = in_use();
        s.db.execute_batch(sql).unwrap();
        let before = all_under(&s.db, "anna");
        let o = p.run(&["account-remove", "anna"]);
        assert_eq!(o.status.code(), Some(1), "{what}: {}", said(&o));
        assert_eq!(all_under(&s.db, "anna"), before, "{what}");
        let kept: Vec<String> = p.holding("before-remove").into_keys().collect();
        assert_eq!(kept.len(), 1, "{what}: one backup, and no working file: {kept:?}");
        let kept = p.0.join(&kept[0]);
        assert_eq!(all_under(&rusqlite::Connection::open(&kept).unwrap(), "anna"), before, "{what}");
        assert_eq!(said(&o), format!("refused: {why}; the backup made before it stays at {}; nothing removed\n", kept.display()), "{what}");
    }
}

/// The name is there, and then its folder cannot be put to the disk.
#[test]
fn a_copy_with_its_name_is_named_when_its_folder_fails() {
    let (p, mut s) = in_use();
    let folder = p.0.join("by-another-name");
    std::os::unix::fs::symlink("copies", &folder).unwrap();
    std::fs::create_dir_all(p.0.join("copies")).unwrap();
    let to = folder.join("copy.sqlite");
    let mut copy = s.copy_beside(to.to_str().unwrap()).unwrap();
    copy.link = |file, name| std::fs::hard_link(file, name).and_then(|()| std::fs::remove_file(Path::new(name).parent().unwrap()));
    let why = s.remove_account_held_in("anna", copy).err().expect("the folder is gone").to_string();
    assert!(why.ends_with(&format!("; the backup made before it stays at {}", to.display())), "{why}");
    assert_eq!(accounts_in(&p.0.join("copies/copy.sqlite")), ["anna", "bodo"], "it is there");
    assert_eq!(accounts_in(&p.store()), ["anna", "bodo"], "nothing is removed");
}

#[test]
fn a_new_file_belongs_to_its_owner_alone() {
    let p = Place::with_two();
    let name = p.0.join("kept.sqlite");
    for expected in ["kept.sqlite", "kept-2.sqlite"] {
        let (made, _) = maer_sync::store::new_file(name.to_str().unwrap(), ".sqlite").unwrap();
        assert_eq!(made, p.0.join(expected).to_str().unwrap());
        assert_eq!(rights(Path::new(&made)), 0o600, "{made}");
    }
    // A store without a file has no rights the copy could take over.
    let s = Store::open(":memory:", DEFAULT_KEEP, None).unwrap();
    let copy = s.copy_beside(p.copy().to_str().unwrap()).unwrap();
    assert_eq!(rights(Path::new(copy.path())), 0o600);
}

#[test]
fn a_backup_that_cannot_be_written_names_the_place_it_was_told() {
    let p = Place::with_two();
    let o = p.run(&["backup", "nowhere/copy.sqlite"]);
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("nowhere/copy.sqlite") && !said(&o).contains("im-entstehen"), "{}", said(&o));
    assert!(!said(&o).contains("somebody else"), "nobody is there: {}", said(&o));

    // The copy is good and its place is taken by a folder.
    std::fs::create_dir(p.copy()).unwrap();
    let o = p.backup();
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("unable to put the copy in place"), "{}", said(&o));
    assert_eq!(p.beside_the_copy(), ["copy.sqlite"]);
}

/// The code and the first words of every end the recorded table does not have.
#[test]
fn every_end_of_a_command_has_its_code_and_its_words() {
    let p = Place::with_two();
    let ends = |words: &[&str], code: i32, begins: &str| {
        let o = p.run(words);
        assert_eq!(o.status.code(), Some(code), "{words:?}: {}", said(&o));
        assert!(said(&o).starts_with(begins), "{words:?}: {}", said(&o));
        said(&o)
    };
    for word in ["backup", "account", "account-remove", "reset", "devices"] {
        let usage = format!("usage: maer-sync {word} <");
        ends(&[word], 2, &usage);
        ends(&[word, ""], 2, &usage);
    }
    ends(&["reset", "nobody"], 1, "no account named 'nobody'");
    ends(&["devices", "nobody"], 1, "no account named 'nobody'");
    ends(&["key", "--adopt"], 1, "refused: there is no key file at ");
    let none = ends(&["devices", "bodo"], 0, "account bodo: form=secret set-by-operator=no moved-at=not yet\n");
    assert!(none.ends_with("no device has signed in since version 6\n"), "{none}");
    let once = ends(&["reset", "bodo"], 0, "one-time password for bodo: ");
    assert!(once.contains("\nit only changes the password; every token of bodo is withdrawn\n"), "{once}");
    Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap().db.execute_batch(
        "UPDATE accounts SET moved_at=1234.4 WHERE owner='bodo';
         INSERT INTO sign_ins VALUES ('bodo', '', 'move', 7.2), ('bodo', 'phone', 'proof', 8.0)").unwrap();
    assert_eq!(ends(&["devices", "bodo"], 0, ""), "account bodo: form=secret set-by-operator=yes moved-at=1234\n\
device=- form=move at=7\ndevice=phone form=proof at=8\n");

    // A secret that is no text is none.
    let mut child = p.command(&p.store(), &p.0.join("tmp"), &["account", "carl"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"a long \xff secret\n").unwrap();
    let o = child.wait_with_output().unwrap();
    assert_eq!((o.status.code(), said(&o).as_str()), (Some(2), "no secret given\n"));

    // Nobody listens on a port that was just given back.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    for (bind, begins) in [(free.as_str(), "not healthy: nothing answers on "), ("no address", "not healthy: MAER_SYNC_BIND is not an address: no address")] {
        let o = p.command(&p.store(), &p.0.join("tmp"), &["health"]).env("MAER_SYNC_BIND", bind).output().unwrap();
        assert_eq!(o.status.code(), Some(1), "{}", said(&o));
        assert!(said(&o).starts_with(begins), "{}", said(&o));
    }

    // Whether there is a store cannot be told: that is not "there is none".
    assert!(p.run(&["key", "--new"]).status.success());
    let o = p.command(&p.store().join("below-a-file"), &p.0.join("tmp"), &["key"])
        .env("MAER_SYNC_KEY", p.0.join("identity.key")).output().unwrap();
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).starts_with("refused: the store cannot be read: "), "{}", said(&o));
}

#[test]
fn a_long_name_is_cut_in_the_name_of_its_backup() {
    let p = Place::with_two();
    for (length, piece) in [(96, "x".repeat(96) + "-"), (97, "x".repeat(32) + "%~" + &maer_sync::authorization::token_digest(&"x".repeat(97)) + "-")] {
        let owner = "x".repeat(length);
        p.account(&owner);
        let o = p.run(&["account-remove", &owner]);
        assert_eq!(o.status.code(), Some(0), "{length}: {}", said(&o));
        assert_eq!(p.holding(&format!(".before-remove-{piece}")).len(), 1, "{length}: {}", said(&o));
    }
}

#[test]
fn a_backup_of_a_store_that_holds_still_is_made_once() {
    let (p, _) = Place::with_good_backup();
    let s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    let mut made = 0;
    assert!(maer_sync::befehle::backup_and_rehearse_with(&s, p.copy().to_str().unwrap(), &mut |at| made += usize::from(at == Moment::Counted)).passed());
    assert_eq!(made, 1);
}

/// A write between the counting and the copy makes the two differ, whoever
/// wrote. That is no broken backup, and one more is made.
#[test]
fn a_removal_counts_again_when_somebody_wrote_before_the_copy() {
    for (times, removed) in [(1, true), (REMOVAL_TRIES - 1, true), (REMOVAL_TRIES, false)] {
        let (p, mut s) = in_use();
        let mut device = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
        let (mut counted, mut copied) = (0, 0);
        let end = remove_with_backup(&mut s, "anna", p.0.join("store.sqlite.before-remove-anna.sqlite").to_str().unwrap(), &mut |at| {
            if at == Moment::BackedUp { copied += 1; }
            if at != Moment::Counted { return; }
            counted += 1;
            if counted <= times {
                assert!(device.write("bodo", "stands", b"{}", 1, &format!("s{counted}"), None, false).unwrap().0.accepted());
            }
        });
        assert_eq!((counted, copied), if removed { (times + 1, 1) } else { (times, 0) });
        assert_eq!(accounts_in(&p.store()).len(), if removed { 1 } else { 2 });
        assert_eq!(p.holding("before-remove").len(), usize::from(removed));
        match end {
            Removal::Done(_) => assert!(removed),
            Removal::Refused(why) => assert!(!removed && why.contains("the safety backup did not verify"), "{why}"),
            Removal::Nobody => panic!("there is an account"),
        }
    }
    // What cannot be measured is not measured five times.
    let (_p, mut s) = in_use();
    let mut counted = 0;
    let end = remove_with_backup(&mut s, "anna", "/nowhere/copy.sqlite", &mut |_| counted += 1);
    assert!(matches!(end, Removal::Refused(_)));
    assert_eq!(counted, 1);
}

#[test]
fn a_key_others_may_read_is_named_and_one_of_its_owner_is_not() {
    let p = Place::new();
    assert!(p.run(&["key", "--new"]).status.success());
    for (mode, named) in [(0o600, false), (0o400, false), (0o640, true), (0o604, true), (0o610, true)] {
        set_rights(&p.0.join("identity.key"), mode);
        let o = p.run(&["key"]);
        assert_eq!(o.status.code(), Some(0), "{mode:o}: {}", said(&o));
        assert_eq!(said(&o).contains(&format!("is readable beyond its owner (mode {mode:o})")), named, "{mode:o}: {}", said(&o));
        assert_eq!(said(&o).contains("beyond its owner"), named, "{mode:o}: {}", said(&o));
    }
}

// A backup of nothing replaces nothing, and one that holds something replaces
// the one before it only when it is good, and in one step.

/// The working copy that waits beside its place.
fn waiting(p: &Place) -> PathBuf {
    let all: Vec<String> = p.beside_the_copy().into_iter().filter(|n| n.contains("im-entstehen")).collect();
    assert_eq!(all.len(), 1, "{all:?}");
    p.0.join("copies").join(&all[0])
}

#[test]
fn an_empty_copy_never_takes_the_place_of_a_backup_laid_down_meanwhile() {
    let p = Place::new();
    p.account("anna");
    let s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    let v = maer_sync::befehle::backup_and_rehearse_with(&s, p.copy().to_str().unwrap(), &mut |at| {
        if at == Moment::BackedUp { std::fs::write(p.copy(), "the good one of another run").unwrap(); }
    });
    assert_eq!(v.outcome, maer_sync::restore::NOT_MEASURED);
    assert!(std::fs::read(p.copy()).unwrap() == b"the good one of another run", "it was replaced");
    assert_eq!(p.beside_the_copy(), ["copy.sqlite"], "no working file is left");
}

#[test]
fn a_backup_that_does_not_get_its_place_leaves_the_one_before_byte_for_byte() {
    type Trouble = fn(&Place);
    let troubles: [(&str, Moment, Trouble); 3] = [
        ("the copy is gone", Moment::BackedUp, |p| std::fs::remove_file(waiting(p)).unwrap()),
        // A folder is no file the old one could give way to.
        ("the renaming fails", Moment::BackedUp, |p| {
            let copy = waiting(p);
            std::fs::remove_file(&copy).unwrap();
            std::fs::create_dir(&copy).unwrap();
        }),
        ("there is nothing to copy any more", Moment::Counted, |p| {
            let s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
            s.db.execute_batch("DROP TABLE documents").unwrap();
        }),
    ];
    for (what, when, trouble) in troubles {
        let (p, before) = Place::with_good_backup();
        p.document("g2", b"later");
        let s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
        let v = maer_sync::befehle::backup_and_rehearse_with(&s, p.copy().to_str().unwrap(), &mut |at| {
            assert!(std::fs::read(p.copy()).unwrap() == before, "{what}: it stands until the new one is good");
            if at == when { trouble(&p); }
        });
        assert!(!v.passed(), "{what}: {}", v.reason);
        if when == Moment::BackedUp {
            assert!(v.reason.contains("the copy did not get written: "), "{what}: {}", v.reason);
            assert!(v.reason.starts_with("2 documents, "), "{what}: {}", v.reason);
        }
        assert!(std::fs::read(p.copy()).unwrap() == before, "{what}: {}", v.reason);
    }
}

#[test]
fn a_name_somebody_takes_in_the_last_moment_stays_theirs() {
    let (p, mut s) = in_use();
    let to = p.copy();
    let mut copy = s.copy_beside(to.to_str().unwrap()).unwrap();
    // Until the copy has it, the name is free: a command that is killed leaves
    // no empty file that looks like a backup.
    copy.link = |file, name| {
        assert!(!Path::new(name).exists(), "{name}");
        if !name.ends_with("-3.sqlite") { std::fs::write(name, "of another run").unwrap(); }
        std::fs::hard_link(file, name)
    };
    let gone = s.remove_account_held_in("anna", copy).unwrap().unwrap();
    assert_eq!(gone.backup, p.0.join("copies/copy-3.sqlite").to_str().unwrap());
    assert_eq!(accounts_in(Path::new(&gone.backup)), ["anna", "bodo"]);
    for theirs in ["copy.sqlite", "copy-2.sqlite"] {
        assert_eq!(std::fs::read(p.0.join("copies").join(theirs)).unwrap(), b"of another run");
    }
    assert_eq!(p.beside_the_copy(), ["copy-2.sqlite", "copy-3.sqlite", "copy.sqlite"]);
}

#[test]
fn without_hard_links_a_copy_gets_no_name_and_nothing_is_removed() {
    use maer_sync::store::CopyBeside;
    type Put = fn(&mut Store, CopyBeside) -> Option<String>;
    let puts: [(&str, Put); 3] = [
        ("a first copy", |_, c| c.put_where_nothing_lies().err().map(|e| e.to_string())),
        ("a copy with a name of its own", |_, c| c.put_at_a_new_name().err().map(|e| e.to_string())),
        ("a removal", |s, c| s.remove_account_held_in("anna", c).err().map(|e| e.to_string())),
    ];
    for (what, put) in puts {
        let (p, mut s) = in_use();
        let mut copy = s.copy_beside(p.copy().to_str().unwrap()).unwrap();
        copy.link = |_, _| Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        let said = put(&mut s, copy).unwrap_or_else(|| panic!("{what}: it got a name another way"));
        assert!(said.contains("does the file system know hard links?"), "{what}: {said}");
        assert!(p.beside_the_copy().is_empty(), "{what}: {:?}", p.beside_the_copy());
        assert_eq!(accounts_in(&p.store()), ["anna", "bodo"], "{what}");
    }
}

/// Only an error that a file system without hard links gives asks about them. With
/// any other the operator would look in the wrong place.
#[test]
fn another_error_is_not_put_down_to_hard_links() {
    use std::io::{Error, ErrorKind};
    let cases: [(fn(&str, &str) -> std::io::Result<()>, bool); 4] = [
        (|_, _| Err(Error::from(ErrorKind::PermissionDenied)), true),
        (|_, _| Err(Error::from(ErrorKind::Unsupported)), true),
        (|_, _| Err(Error::from(ErrorKind::StorageFull)), false),
        (|_, _| Err(Error::from(ErrorKind::NotFound)), false),
    ];
    for (link, about_links) in cases {
        let (p, s) = in_use();
        let mut copy = s.copy_beside(p.copy().to_str().unwrap()).unwrap();
        copy.link = link;
        let why = link("", "").unwrap_err().to_string();
        let said = copy.put_at_a_new_name().unwrap_err().to_string();
        assert_eq!(said.contains("hard link"), about_links, "{said}");
        assert!(said.contains(&why), "{said}");
    }
}

#[test]
fn the_first_copy_of_a_store_takes_a_free_name_and_no_other() {
    let p = Place::with_two();
    let s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    let to = p.copy();
    assert!(s.copy_beside(to.to_str().unwrap()).unwrap().put_where_nothing_lies().unwrap());
    let first = std::fs::read(&to).unwrap();
    assert_eq!(rights(&to), rights(&p.store()));
    p.document("g2", b"later");
    assert!(!s.copy_beside(to.to_str().unwrap()).unwrap().put_where_nothing_lies().unwrap());
    assert!(std::fs::read(&to).unwrap() == first);
    // A link that leads nowhere is a name that is taken as well.
    std::fs::remove_file(&to).unwrap();
    std::os::unix::fs::symlink("nowhere", &to).unwrap();
    assert!(!s.copy_beside(to.to_str().unwrap()).unwrap().put_where_nothing_lies().unwrap());
    assert_eq!(std::fs::read_link(&to).unwrap(), Path::new("nowhere"));
    assert_eq!(p.beside_the_copy(), ["copy.sqlite"]);
}

#[test]
fn a_key_that_is_put_aside_takes_no_name_that_is_taken() {
    let p = Place::new();
    assert!(p.run(&["key", "--new"]).status.success());
    let old = std::fs::read(p.0.join("identity.key")).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    for s in 0..600 {
        let mark = maer_sync::clock::mark_of(now + std::time::Duration::from_secs(s));
        std::fs::write(p.0.join(format!("identity.key.was-{mark}")), "theirs").unwrap();
    }
    let o = p.run(&["key", "--new"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    let (theirs, ours): (Vec<_>, Vec<_>) = p.holding("identity.key.was-").into_iter().partition(|(_, held)| held == b"theirs");
    assert_eq!((theirs.len(), ours.len()), (600, 1), "{}", said(&o));
    assert!(ours[0].0.ends_with("-2") && ours[0].1 == old, "{}", ours[0].0);
}

/// The backup lies there, whole and under its name: that the working name is
/// gone already, or stays, is no failure of it.
#[test]
fn a_copy_that_has_its_name_is_there_whatever_becomes_of_the_working_name() {
    let (p, mut s) = in_use();
    let taken_away = |file: &str, name: &str| std::fs::hard_link(file, name).and_then(|()| std::fs::remove_file(file));
    let mut copy = s.copy_beside(p.copy().to_str().unwrap()).unwrap();
    copy.link = taken_away;
    assert!(copy.put_where_nothing_lies().unwrap());
    let mut copy = s.copy_beside(p.copy().to_str().unwrap()).unwrap();
    copy.link = taken_away;
    let gone = s.remove_account_held_in("anna", copy).unwrap().unwrap();
    assert_eq!(gone.backup, p.0.join("copies/copy-2.sqlite").to_str().unwrap());
    assert_eq!(accounts_in(Path::new(&gone.backup)), ["anna", "bodo"]);
}

/// The long part of a removal holds nobody up, and what is written after it is
/// still found: the same ways as after the backup, in the last moment before the
/// removal has its turn.
#[test]
fn a_removal_compares_while_others_write_and_finds_what_came_after() {
    let changes: [(&str, Option<&str>); 8] = [
        ("nothing", None),
        ("another account", Some("INSERT INTO documents VALUES ('bodo', 'stands', 'new', 1, x'7b7d', 1, 9.0)")),
        ("a new version as large as the one before", Some("INSERT INTO documents SELECT owner, kind, scope, 3, x'7b2261223a337d', format, 9.0 FROM documents WHERE version=2")),
        ("another document", Some("INSERT INTO documents VALUES ('anna', 'stands', 'new', 1, x'7b7d', 1, 9.0)")),
        ("an earlier version dropped", Some("DELETE FROM documents WHERE owner='anna' AND scope='' AND version=1")),
        ("a password", Some("UPDATE accounts SET operator=1 WHERE owner='anna'")),
        ("a token withdrawn", Some("UPDATE tokens SET withdrawn='password-changed' WHERE device='phone'")),
        ("a sign-in", Some("INSERT INTO sign_ins VALUES ('anna', 'watch', 'secret', 9.0)")),
    ];
    for (what, sql) in changes {
        let (p, mut s) = in_use();
        let device = rusqlite::Connection::open(p.store()).unwrap();
        // It does not wait: were the lock held here, it would fail.
        device.busy_timeout(std::time::Duration::ZERO).unwrap();
        let hers = sql.is_some() && what != "another account";
        let (mut compared, mut written) = (0, Vec::new());
        let end = remove_with_backup(&mut s, "anna", p.0.join("store.sqlite.before-remove-anna.sqlite").to_str().unwrap(), &mut |at| {
            if at != Moment::Compared { return; }
            compared += 1;
            if compared == 1 {
                if let Some(sql) = sql { assert_eq!(device.execute(sql, []).unwrap(), 1, "{what}"); }
                written = all_under(&device, "anna");
            }
        });
        let Removal::Done(gone) = end else { panic!("{what}: not removed") };
        assert_eq!(compared, if hers { 2 } else { 1 }, "{what}");
        assert_eq!(all_under(&rusqlite::Connection::open(&gone.backup).unwrap(), "anna"), written, "{what}");
        assert!(all_under(&s.db, "anna").is_empty(), "{what}");
        assert_eq!(accounts_in(&p.store()), ["bodo"], "{what}");
        assert_eq!(s.current("bodo", "stands", "new").unwrap().is_some(), what == "another account");
        assert_eq!(p.holding("before-remove").len(), 1, "{what}");
        assert!(p.holding("im-entstehen").is_empty(), "{what}");
    }
}

/// The copy would take the place of the store, and what the running service
/// writes from then on would go to a file nobody can open any more.
#[test]
fn a_backup_never_takes_the_place_of_the_store_itself() {
    let (p, _) = Place::with_good_backup();
    let store = p.store();
    let running = Store::open(store.to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    std::os::unix::fs::symlink(&store, p.0.join("copies/link.sqlite")).unwrap();
    std::fs::hard_link(&store, p.0.join("copies/second.sqlite")).unwrap();
    std::os::unix::fs::symlink(&p.0, p.0.join("copies/folder")).unwrap();
    use std::os::unix::fs::MetadataExt;
    let before = std::fs::metadata(&store).unwrap().ino();
    for target in ["store.sqlite", "./store.sqlite", "copies/../store.sqlite", "copies/link.sqlite", "copies/second.sqlite",
                   "copies/folder/store.sqlite", "store.sqlite-wal", "copies/folder/store.sqlite-shm", "store.sqlite-journal",
                   store.to_str().unwrap()] {
        let o = p.run(&["backup", target]);
        assert_eq!(o.status.code(), Some(1), "{target}: {}", said(&o));
        assert!(said(&o).contains("belongs to the store itself"), "{target}: {}", said(&o));
        assert_eq!(std::fs::metadata(&store).unwrap().ino(), before, "{target}: the store is the same file");
    }
    assert_eq!(running.sizes().unwrap().len(), 1);
    let left: Vec<String> = std::fs::read_dir(&p.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("im-entstehen")).collect();
    assert_eq!(left, Vec::<String>::new(), "no working file is left");
    assert_eq!(p.run(&["backup", "store.sqlite-copy"]).status.code(), Some(0), "a name of its own beside it is fine");
}

/// All files in the folder of the store that a copy was being written to.
fn working_files(p: &Place) -> Vec<String> {
    [p.0.clone(), p.0.join("copies")].iter().flat_map(|d| std::fs::read_dir(d).unwrap())
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("im-entstehen")).collect()
}

/// The key of the service is what every device holds on to, and it is in no
/// backup. A slip in the name of the target must not cost it, nor any other file
/// that is no backup.
#[test]
fn a_backup_takes_the_place_of_no_file_that_is_neither_a_database_nor_empty() {
    let (p, _) = Place::with_good_backup();
    assert!(p.run(&["key", "--new"]).status.success());
    let key = std::fs::read(p.0.join("identity.key")).unwrap();
    std::fs::write(p.0.join("identity.key.kept"), &key).unwrap();
    std::fs::write(p.0.join("notes.txt"), "written by hand\n".repeat(20)).unwrap();
    std::fs::write(p.0.join("short"), "SQLite form").unwrap();
    std::os::unix::fs::symlink(p.0.join("identity.key"), p.0.join("link.sqlite")).unwrap();
    let mut broken = std::fs::read(p.copy()).unwrap();
    broken[..16].fill(0);
    std::fs::write(p.0.join("broken.sqlite"), broken).unwrap();
    let who = said(&p.run(&["key"]));
    for target in ["identity.key", "./identity.key", "identity.key.kept", "notes.txt", "short", "link.sqlite", "broken.sqlite"] {
        let before = std::fs::read(p.0.join(target)).unwrap();
        let o = p.run(&["backup", target]);
        assert_eq!(o.status.code(), Some(1), "{target}: {}", said(&o));
        assert!(said(&o).contains(&format!("{target} is neither a database nor empty")), "{target}: {}", said(&o));
        assert!(std::fs::read(p.0.join(target)).unwrap() == before, "{target}: it was replaced");
        assert_eq!(working_files(&p), Vec::<String>::new(), "{target}");
    }
    assert!(std::fs::symlink_metadata(p.0.join("link.sqlite")).unwrap().is_symlink());
    assert_eq!(said(&p.run(&["key"])), who, "the service is who it was");
}

/// Reading a pipe nobody writes to would never end.
#[test]
fn a_backup_to_what_is_no_file_is_refused_and_does_not_wait() {
    let (p, _) = Place::with_good_backup();
    let pipe = p.0.join("pipe");
    assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    std::fs::create_dir(p.0.join("folder")).unwrap();
    for target in ["pipe", "folder"] {
        let o = p.run(&["backup", target]);
        assert_eq!(o.status.code(), Some(1), "{target}: {}", said(&o));
        assert!(said(&o).contains(&format!("{target} is neither a database nor empty")), "{target}: {}", said(&o));
    }
    use std::os::unix::fs::FileTypeExt;
    assert!(std::fs::metadata(&pipe).unwrap().file_type().is_fifo(), "the pipe was replaced");
}

#[test]
fn a_file_somebody_lays_down_during_the_backup_stays_theirs() {
    let (p, _) = Place::with_good_backup();
    let s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    let v = maer_sync::befehle::backup_and_rehearse_with(&s, p.copy().to_str().unwrap(), &mut |at| {
        if at == Moment::BackedUp { std::fs::write(p.copy(), "a key of another run").unwrap(); }
    });
    assert!(!v.passed(), "{}", v.reason);
    assert_eq!(std::fs::read(p.copy()).unwrap(), b"a key of another run");
    assert_eq!(p.beside_the_copy(), ["copy.sqlite"], "no working file is left");
}

/// A backup that broke must not hold up every one after it.
#[test]
fn an_empty_file_and_a_backup_that_was_cut_off_give_way() {
    let (p, good) = Place::with_good_backup();
    for (what, old) in [("empty", &b""[..]), ("cut off", &good[..good.len() / 2])] {
        std::fs::write(p.copy(), old).unwrap();
        let o = p.backup();
        assert_eq!(o.status.code(), Some(0), "{what}: {}", said(&o));
        let back = Store::open_reading(p.copy().to_str().unwrap()).unwrap();
        assert_eq!(back.sizes().unwrap().len(), 1, "{what}");
    }
}

// ------------------------------ the name is there, its folder is not on the disk

impl Place {
    /// Run the binary while `folder` lets a file be renamed inside it and cannot be
    /// opened itself: only the last step of laying a file down fails then. Root
    /// may open every folder, so for root the binary runs as somebody else, who
    /// owns the place for that time.
    fn run_with_a_closed(&self, folder: &Path, words: &[&str]) -> Output {
        use std::os::unix::{fs::{chown, MetadataExt, PermissionsExt}, process::CommandExt};
        const SOMEBODY: u32 = 65534;
        fn give(at: &Path, to: u32) {
            if at.is_dir() { for e in std::fs::read_dir(at).unwrap() { give(&e.unwrap().path(), to); } }
            chown(at, Some(to), Some(to)).unwrap();
        }
        let owner = std::fs::metadata(&self.0).unwrap().uid();
        let mut command = self.command(&self.store(), &self.0.join("tmp"), words);
        if owner == 0 {
            // The folder of the build may be closed for others.
            let theirs = self.0.join("tmp/maer-sync");
            std::fs::copy(env!("CARGO_BIN_EXE_maer-sync"), &theirs).unwrap();
            give(&self.0, SOMEBODY);
            command = Command::new(theirs);
            command.args(words).env("MAER_SYNC_DB", self.store()).env("TMPDIR", self.0.join("tmp"))
                .current_dir(&self.0).uid(SOMEBODY).gid(SOMEBODY);
        }
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o300)).unwrap();
        let o = command.output();
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)).unwrap();
        if owner == 0 { give(&self.0, 0); }
        o.expect("the binary runs")
    }
}

#[test]
fn a_copy_whose_folder_fails_is_said_to_be_there() {
    let (over, _) = Place::with_good_backup();
    over.document("g2", b"later");
    let first = Place::new();
    first.account("anna");
    for (what, p, scopes, found) in [("over the one before it", over, 2, "2 documents, 13 bytes, came back unchanged"),
                                     ("the first one of an empty store", first, 0, "the backup held no documents")] {
        let o = p.run_with_a_closed(&p.0.join("copies"), &["backup", p.copy().to_str().unwrap()]);
        assert_eq!(o.status.code(), Some(1), "{what}: {}", said(&o));
        let kept = Store::open_reading(p.copy().to_str().unwrap()).unwrap_or_else(|e| panic!("{what}: {e}"));
        assert_eq!(kept.sizes().unwrap().len(), scopes, "{what}: the new copy lies there");
        assert!(said(&o).contains(&format!("the copy lies whole at {}, but its folder could not be put to the disk (",
                                           p.copy().display())), "{what}: {}", said(&o));
        assert!(!said(&o).contains("did not get written"), "{what}: {}", said(&o));
        assert!(said(&o).contains(found) && !said(&o).contains("stopped"), "{what}: the rehearsal was through: {}", said(&o));
        assert_eq!(p.beside_the_copy(), ["copy.sqlite"], "{what}: no working file is left");
    }
}

/// What `key` says, and whether the key and the store fit.
fn key_fits(p: &Place) -> (bool, String) {
    let o = p.run(&["key"]);
    (o.status.success(), said(&o))
}

fn print_of(p: &Place) -> String {
    let key = maer_sync::kennung::read_key(&p.0.join("identity.key")).unwrap().expect("a key lies there");
    maer_sync::identity::fingerprint(&maer_sync::identity::public_of(&key)).unwrap()
}

#[test]
fn a_new_key_whose_folder_fails_is_the_one_the_store_expects() {
    for (what, old) in [("over an old one", true), ("the first one", false)] {
        let p = Place::new();
        p.account("anna");
        if old { assert!(p.run(&["key", "--new"]).status.success(), "{what}"); }
        let before = std::fs::read(p.0.join("identity.key")).ok();
        let o = p.run_with_a_closed(&p.0, &["key", "--new"]);
        assert_ne!(std::fs::read(p.0.join("identity.key")).ok(), before, "{what}: the new key took the place");
        let (fits, says) = key_fits(&p);
        assert!(fits && says.contains("is the one this store expects"), "{what}: {says}");
        let mut s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
        maer_sync::kennung::open_identity(&mut s, &p.0.join("identity.key")).unwrap_or_else(|e| panic!("{what}: {}", e.0));

        assert_eq!(o.status.code(), Some(1), "{what}: {}", said(&o));
        assert!(said(&o).contains(&print_of(&p)), "{what}: {}", said(&o));
        assert!(said(&o).contains("could not be put to the disk ("), "{what}: {}", said(&o));
        assert!(!said(&o).contains("cannot be written"), "{what}: {}", said(&o));
        let kept = p.holding("identity.key.was-");
        assert_eq!(kept.len(), usize::from(old), "{what}");
        for (name, held) in kept {
            assert_eq!(Some(held), before, "{what}");
            assert!(said(&o).contains(&name), "{what}: {}", said(&o));
        }
    }
}

/// Nobody has pinned this key yet, so the start may stop. The next one takes
/// the key that lies there.
#[test]
fn a_first_start_whose_folder_fails_says_where_the_key_lies_and_the_next_one_serves() {
    let p = Place::new();
    p.account("anna");
    let o = p.run_with_a_closed(&p.0, &[]);
    assert_eq!(o.status.code(), Some(3), "{}", said(&o));
    let place = p.0.join("identity.key");
    let laid = maer_sync::kennung::read_key(&place).unwrap().expect("the key lies there");
    let mut s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
    assert!(maer_sync::kennung::open_identity(&mut s, &place).unwrap().0 == laid, "the next start serves with it");
    assert!(said(&o).contains(&format!("the key lies at {}, but its folder could not be put to the disk (", place.display())), "{}", said(&o));
}

#[test]
fn a_new_key_the_store_does_not_take_names_the_command_that_makes_them_fit() {
    let p = Place::new();
    assert!(p.run(&["key", "--new"]).status.success());
    let before = std::fs::read(p.0.join("identity.key")).unwrap();
    let sql = |words: &str| Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap().db.execute_batch(words).unwrap();
    sql("CREATE TRIGGER t BEFORE UPDATE ON meta BEGIN SELECT RAISE(ABORT, 'not now'); END");
    let o = p.run(&["key", "--new"]);
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(std::fs::read(p.0.join("identity.key")).unwrap() != before, "the lever holds: the new key took the place");
    let kept: Vec<_> = p.holding("identity.key.was-").into_iter().collect();
    assert!(kept.len() == 1 && kept[0].1 == before, "nothing is deleted");
    assert!(!key_fits(&p).0, "the lever holds: they do not fit");

    let says = said(&o);
    assert!(says.contains("the store cannot be written (not now)"), "{says}");
    assert!(says.contains("do not fit together"), "{says}");
    assert!(says.contains(&print_of(&p)) && says.contains(&kept[0].0), "{says}");
    let command = says.split('`').find(|w| w.starts_with("maer-sync ")).unwrap_or_else(|| panic!("no command: {says}"));
    sql("DROP TRIGGER t");
    let words: Vec<&str> = command.split(' ').skip(1).collect();
    assert_eq!(p.run(&words).status.code(), Some(0), "{command}");
    let (fits, says) = key_fits(&p);
    assert!(fits, "{command}: {says}");
}

/// The store has never recorded a key: the next start records the one that lies
/// there, so nothing has to be made to fit.
#[test]
fn a_first_key_the_store_does_not_take_is_recorded_by_the_next_start() {
    for folder_fails in [false, true] {
        let p = Place::new();
        p.account("anna");
        let sql = |words: &str| Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap().db.execute_batch(words).unwrap();
        sql("CREATE TRIGGER t BEFORE INSERT ON meta BEGIN SELECT RAISE(ABORT, 'not now'); END");
        let new = ["key", "--new"];
        let o = if folder_fails { p.run_with_a_closed(&p.0, &new) } else { p.run(&new) };
        let says = said(&o);
        assert_eq!(o.status.code(), Some(1), "{says}");
        assert!(says.contains("the store cannot be written (not now)") && says.contains(&print_of(&p)), "{says}");
        assert!(!says.contains("do not fit") && !says.contains("--adopt"), "{says}");
        assert!(says.contains("the next start records it"), "{says}");
        assert_eq!(says.contains("could not be put to the disk ("), folder_fails, "{says}");

        sql("DROP TRIGGER t");
        let laid = maer_sync::kennung::read_key(&p.0.join("identity.key")).unwrap().expect("the key lies there");
        let mut s = Store::open(p.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap();
        assert!(maer_sync::kennung::open_identity(&mut s, &p.0.join("identity.key")).unwrap().0 == laid, "the next start serves with it");
        assert!(key_fits(&p).0, "and it is recorded");
    }
}
