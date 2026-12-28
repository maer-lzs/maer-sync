// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! `forget-versions`: of each document only the newest version stays.
//!
//! What it must never do: take a version no device could get back, change what a
//! device sees, or leave the store half done.

use maer_sync::befehle::{forget_with_backup, text_that_stays, Forgetting, Moment, REMOVAL_TRIES};
use maer_sync::store::{Of, Store, DEFAULT_KEEP};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

struct Place(PathBuf);

impl Place {
    /// Two accounts. `anna` has three documents with older versions and one
    /// without, `bodo` has one with older versions.
    fn in_use() -> (Self, Store) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!("older-versions-{}-{}", std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("tmp")).unwrap();
        let p = Place(d);
        let mut s = p.open();
        for owner in ["anna", "bodo"] {
            s.db.execute("INSERT INTO accounts (owner, secret, made_at) VALUES (?1, 'x', 0.0)", [owner]).unwrap();
        }
        for (owner, kind, scope, times) in [("anna", "choices", "", 3), ("anna", "feedauth", "", 2),
                                            ("anna", "feedauth", "phone", 4), ("anna", "stands", "", 1),
                                            ("bodo", "choices", "", 3)] {
            for _ in 0..times { write(&mut s, owner, kind, scope); }
        }
        (p, s)
    }
    fn store(&self) -> PathBuf { self.0.join("store.sqlite") }
    fn open(&self) -> Store { Store::open(self.store().to_str().unwrap(), DEFAULT_KEEP, None).unwrap() }
    fn backup(&self) -> String { self.0.join("store.sqlite.before-forget-anna.sqlite").to_str().unwrap().into() }
    fn command(&self, tmp: &Path, words: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_maer-sync"));
        c.arg("forget-versions").args(words).env("MAER_SYNC_DB", self.store()).env("TMPDIR", tmp).current_dir(&self.0);
        c
    }
    fn run(&self, words: &[&str]) -> Output { self.command(&self.0.join("tmp"), words).output().unwrap() }
    /// The backups that have their name; a copy that is being made has another.
    fn backups(&self) -> Vec<PathBuf> {
        self.named(".before-forget-").into_iter().filter(|p| !p.to_string_lossy().contains("im-entstehen")).collect()
    }
    fn named(&self, piece: &str) -> Vec<PathBuf> {
        let mut n: Vec<PathBuf> = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().path())
            .filter(|p| p.file_name().unwrap().to_string_lossy().contains(piece)).collect();
        n.sort();
        n
    }
}

impl Drop for Place {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn said(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

/// One more version, as a device writes it: over the newest it has seen. Its text
/// stands nowhere else.
fn write(s: &mut Store, owner: &str, kind: &str, scope: &str) -> i64 {
    let held = s.current(owner, kind, scope).unwrap().map(|h| h.etag);
    let next = held.as_deref().unwrap_or("0").parse::<i64>().unwrap() + 1;
    let (verdict, etag) = s.write(owner, kind, text(owner, kind, scope, next).as_bytes(), 1, scope, held.as_deref(), false).unwrap();
    assert!(verdict.accepted(), "{}", verdict.reason);
    assert_eq!(etag.unwrap(), next.to_string(), "the text names its version");
    next
}

fn text(owner: &str, kind: &str, scope: &str, version: i64) -> String {
    format!("{{\"a\": \"text-of-{owner}-{kind}-{scope}-{version:04}-end\"}}")
}

type Row = (String, String, String, i64, String);

/// Every row of the documents, with its content.
fn rows(db: &rusqlite::Connection) -> Vec<Row> {
    let mut s = db.prepare("SELECT owner, kind, scope, version, body FROM documents ORDER BY 1, 2, 3, 4").unwrap();
    let all = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?,
        String::from_utf8(r.get::<_, Vec<u8>>(4)?).unwrap()))).unwrap().map(Result::unwrap).collect();
    all
}

fn rows_in(file: &Path) -> Vec<Row> { rows(&rusqlite::Connection::open(file).unwrap()) }

/// What should be left of `before` when the older versions of these go.
fn without_older(before: &[Row], goes: impl Fn(&Row) -> bool) -> Vec<Row> {
    before.iter().filter(|r| !goes(r) || !before.iter().any(|o| (&o.0, &o.1, &o.2) == (&r.0, &r.1, &r.2) && o.3 > r.3))
        .cloned().collect()
}

fn forget(p: &Place, s: &mut Store, between: &mut dyn FnMut(Moment)) -> Forgetting {
    forget_with_backup(s, &Of { owner: "anna", kind: None, scope: None }, &p.backup(), between)
}

fn done(f: Forgetting) -> maer_sync::store::Forgotten {
    match f {
        Forgetting::Done(d) => d,
        Forgetting::Nobody => panic!("nobody of this name"),
        Forgetting::Nothing => panic!("nothing older"),
        Forgetting::Refused(why) => panic!("refused: {why}"),
    }
}

#[test]
fn only_the_newest_of_each_document_stays_with_its_number() {
    let (p, s) = Place::in_use();
    let before = rows(&s.db);
    let o = p.run(&["anna", "--yes"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    let wanted = without_older(&before, |r| r.0 == "anna");
    assert_eq!(wanted.len(), 4 + 3, "the lever holds: six rows of anna go");
    assert_eq!(rows(&s.db), wanted);
    assert!(said(&o).contains("dropped: 6;"), "{}", said(&o));
    let accounts: i64 = s.db.query_row("SELECT count(*) FROM accounts", [], |r| r.get(0)).unwrap();
    assert_eq!(accounts, 2);
}

#[test]
fn a_kind_and_a_scope_narrow_it_down() {
    for (words, goes) in [
        (&["anna", "feedauth", "--yes"][..], (|r: &Row| r.0 == "anna" && r.1 == "feedauth") as fn(&Row) -> bool),
        (&["anna", "feedauth", "phone", "--yes"], |r| r.0 == "anna" && r.2 == "phone"),
        // The empty scope is one of its own and not "all of them".
        (&["anna", "feedauth", "", "--yes"], |r| r.0 == "anna" && r.1 == "feedauth" && r.2.is_empty()),
    ] {
        let (p, s) = Place::in_use();
        let before = rows(&s.db);
        let o = p.run(words);
        assert_eq!(o.status.code(), Some(0), "{words:?}: {}", said(&o));
        let wanted = without_older(&before, goes);
        assert!(wanted.len() < before.len(), "the lever holds");
        assert_eq!(rows(&s.db), wanted, "{words:?}");
    }
}

#[test]
fn without_the_switch_it_only_counts_and_says_what_the_backup_keeps() {
    let (p, s) = Place::in_use();
    drop(s);
    let whole = std::fs::read(p.store()).unwrap();
    let o = p.run(&["anna"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert_eq!(said(&o), "document=choices scope=- older=2\n\
document=feedauth scope=- older=1\n\
document=feedauth scope=phone older=3\n\
6 older versions of anna would go, and nothing was changed. With --yes they go, after a backup of the whole \
store. That backup still holds them, and so does every backup made before.\n");
    assert!(std::fs::read(p.store()).unwrap() == whole, "byte for byte");
    assert!(p.backups().is_empty());
    let o = p.run(&["anna", "feedauth", "phone"]);
    assert!(said(&o).starts_with("document=feedauth scope=phone older=3\n3 older versions of anna would go"), "{}", said(&o));
}

#[test]
fn the_backup_holds_what_went_and_takes_no_name_that_is_taken() {
    let (p, mut s) = Place::in_use();
    let before = rows(&s.db);
    std::fs::write(p.backup(), b"somebody else's").unwrap();
    let gone = done(forget(&p, &mut s, &mut |_| ()));
    assert_eq!((gone.versions, gone.left), (6, 0));
    assert_eq!(std::fs::read(p.backup()).unwrap(), b"somebody else's");
    assert!(gone.backup.ends_with("before-forget-anna-2.sqlite"), "{}", gone.backup);
    assert_eq!(rows_in(Path::new(&gone.backup)), before);
    assert!(p.named("im-entstehen").is_empty(), "no working file is left");
}

#[test]
fn a_backup_that_fails_drops_nothing() {
    let (p, s) = Place::in_use();
    let before = rows(&s.db);
    let blocked = p.0.join("no-directory");
    std::fs::write(&blocked, b"").unwrap();
    let o = p.command(&blocked, &["anna", "--yes"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("did not open as a store") && said(&o).ends_with("nothing was dropped\n"), "{}", said(&o));
    assert_eq!(rows(&s.db), before);
    assert!(p.backups().is_empty() && p.named("im-entstehen").is_empty());
}

/// From the moment the backup has its name it stays, whatever fails after that. A
/// file the answer does not name is one the operator does not know of.
#[test]
fn a_dropping_that_fails_after_its_backup_names_it() {
    for (what, sql, why, away) in [
        ("the deleting", "CREATE TRIGGER held BEFORE DELETE ON documents BEGIN SELECT RAISE(ABORT, 'held up'); END",
         "held up", "DROP TRIGGER held"),
        ("the end of it", "CREATE TABLE held (o TEXT, k TEXT, s TEXT, v INTEGER, \
FOREIGN KEY (o, k, s, v) REFERENCES documents (owner, kind, scope, version) DEFERRABLE INITIALLY DEFERRED); \
INSERT INTO held VALUES ('anna', 'choices', '', 1)", "FOREIGN KEY constraint failed", "DROP TABLE held"),
    ] {
        let (p, s) = Place::in_use();
        s.db.execute_batch(sql).unwrap();
        let before = rows(&s.db);
        let o = p.run(&["anna", "--yes"]);
        assert_eq!(o.status.code(), Some(1), "{what}: {}", said(&o));
        assert_eq!(rows(&s.db), before, "{what}");
        assert!(p.named("im-entstehen").is_empty(), "{what}: no working file is left");
        // The deleting comes before the backup gets its name, the end after it.
        let kept = p.backups();
        let stays = match &kept[..] {
            [] => String::new(),
            [one] => { assert_eq!(rows_in(one), before, "{what}"); format!("; the backup made before it stays at {}", one.display()) }
            more => panic!("{what}: {more:?}"),
        };
        assert_eq!(kept.len(), usize::from(what == "the end of it"), "{what}");
        assert_eq!(said(&o), format!("refused: {why}{stays}; nothing was dropped\n"), "{what}");
        s.db.execute_batch(away).unwrap();
        let o = p.run(&["anna", "--yes"]);
        assert_eq!(o.status.code(), Some(0), "{what}: {}", said(&o));
        assert_eq!(rows(&s.db), without_older(&before, |r| r.0 == "anna"), "{what}");
    }
}

#[test]
fn what_a_device_writes_after_the_backup_stays() {
    for moment in [Moment::BackedUp, Moment::Compared] {
        let (p, mut s) = Place::in_use();
        let before = rows(&s.db);
        let mut device = p.open();
        let gone = done(forget(&p, &mut s, &mut |at| if at == moment {
            for _ in 0..2 { write(&mut device, "anna", "choices", ""); }
        }));
        let now = rows(&s.db);
        let versions = |of: &[Row], kind: &str| of.iter().filter(|r| r.0 == "anna" && r.1 == kind).map(|r| r.3).collect::<Vec<_>>();
        // Version 3 was the newest and is in the backup, 4 is not in it.
        assert_eq!(versions(&now, "choices"), [4, 5], "{moment:?}");
        assert_eq!(gone.left, 1, "{moment:?}: 4 is older and was not dropped");
        assert_eq!(rows_in(Path::new(&gone.backup)), before);
        for r in &before {
            assert!(now.contains(r) || rows_in(Path::new(&gone.backup)).contains(r), "{r:?} is nowhere");
        }
    }
    // The command says so.
    let (p, mut s) = Place::in_use();
    let mut device = p.open();
    let gone = done(forget(&p, &mut s, &mut |at| if at == Moment::BackedUp { write(&mut device, "anna", "choices", ""); }));
    assert_eq!((gone.versions, gone.left), (7, 0), "one write makes the newest of before an older one the backup holds");
}

#[test]
fn a_write_while_the_copy_is_made_makes_it_anew_and_not_for_ever() {
    let (p, mut s) = Place::in_use();
    let mut device = p.open();
    let mut once = true;
    let gone = done(forget(&p, &mut s, &mut |at| if at == Moment::Counted && std::mem::take(&mut once) {
        write(&mut device, "anna", "choices", "");
    }));
    assert_eq!((gone.versions, gone.left), (7, 0));

    let (p, mut s) = Place::in_use();
    let (mut device, mut writes) = (p.open(), 0);
    let end = forget(&p, &mut s, &mut |at| if at == Moment::Counted { writes += 1; write(&mut device, "anna", "choices", ""); });
    let Forgetting::Refused(why) = end else { panic!("it was overtaken every time") };
    assert!(why.contains("did not verify"), "{why}");
    assert_eq!(writes, REMOVAL_TRIES);
    assert_eq!(s.versions("anna", "choices", "").unwrap(), [1, 2, 3, 4, 5, 6, 7, 8]);
    assert!(p.backups().is_empty() && p.named("im-entstehen").is_empty());
}

/// The account goes and comes back in between: its new documents get numbers the
/// backup does not hold, so none of them is taken for an old one.
#[test]
fn an_account_that_was_made_anew_meanwhile_keeps_all_it_has() {
    let (p, mut s) = Place::in_use();
    let mut other = p.open();
    let mut anew = vec![];
    let end = forget(&p, &mut s, &mut |at| if at == Moment::Compared && anew.is_empty() {
        assert_eq!(other.remove_account("anna").unwrap().0, 1);
        other.db.execute("INSERT INTO accounts (owner, secret, made_at) VALUES ('anna', 'x', 0.0)", []).unwrap();
        for n in 0..4 {
            let held = other.current("anna", "choices", "").unwrap().map(|h| h.etag);
            assert!(other.write("anna", "choices", format!("{{\"new\": {n}}}").as_bytes(), 1, "", held.as_deref(), false).unwrap().0.accepted());
        }
        anew = rows(&other.db);
    });
    // The first backup holds nothing of it, so it is made anew, and then the
    // older ones of the new account go as those of any other.
    let gone = done(end);
    assert_eq!((gone.versions, gone.left), (3, 0));
    let held = rows_in(Path::new(&gone.backup));
    assert!(anew.iter().filter(|r| r.0 == "anna").count() == 4 && held == anew, "all of it is in the backup that was kept");
    assert!(anew.iter().filter(|r| r.0 == "anna").all(|r| r.3 > 4), "no number comes twice");
    assert_eq!(rows(&s.db), without_older(&anew, |r| r.0 == "anna"));
}

/// At the crossing itself: the backup has its name, and the end does not come.
#[test]
fn an_end_between_the_backup_and_the_dropping_leaves_all_and_a_second_run_goes() {
    let (p, mut s) = Place::in_use();
    let before = rows(&s.db);
    let cut = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        forget(&p, &mut s, &mut |at| if at == Moment::Placed { std::panic::resume_unwind(Box::new("cut off")) });
    }));
    assert_eq!(*cut.unwrap_err().downcast::<&str>().unwrap(), "cut off");
    assert_eq!(rows(&s.db), before);
    assert_eq!(rows_in(Path::new(&p.backup())), before, "the backup is there and whole");
    let gone = done(forget(&p, &mut s, &mut |_| ()));
    assert_eq!((gone.versions, gone.left), (6, 0));
    assert_eq!(rows(&s.db), without_older(&before, |r| r.0 == "anna"));
}

/// Killed while the copy is made, and as soon as the backup has its name: all of
/// it is as before or all of it is done, and what comes next goes.
#[test]
fn a_process_that_is_killed_leaves_nothing_half_done() {
    for named in [false, true] {
        let (p, mut s) = Place::in_use();
        for n in 0..200 { for _ in 0..3 { write(&mut s, "anna", "listens", &format!("g{n}")); } }
        let before = rows(&s.db);
        let after = without_older(&before, |r| r.0 == "anna");
        let mut child = p.command(&p.0.join("tmp"), &["anna", "--yes"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let there = || if named { !p.backups().is_empty() } else { !p.named(".before-forget-").is_empty() };
        while !there() && child.try_wait().unwrap().is_none() { std::thread::yield_now(); }
        assert!(there(), "the lever holds: it got that far");
        let _ = child.kill();
        child.wait().unwrap();
        let now = rows(&s.db);
        assert!(now == before || now == after, "{} of {} rows, {} when done", now.len(), before.len(), after.len());
        assert!(now == before || !p.backups().is_empty(), "nothing goes before the backup has its name");
        for backup in p.backups() { assert_eq!(rows_in(&backup), before); }
        let o = p.run(&["anna", "--yes"]);
        assert_eq!(o.status.code(), Some(0), "{}", said(&o));
        assert_eq!(rows(&s.db), after);
    }
}

#[test]
fn a_name_nobody_has_and_a_document_without_older_versions_make_nothing() {
    let (p, s) = Place::in_use();
    let before = rows(&s.db);
    for (words, code, wanted) in [
        (&["nobody"][..], 1, "no account named 'nobody'\n"),
        (&["nobody", "--yes"], 1, "no account named 'nobody'\n"),
        (&["anna", "stands"], 0, "there are no older versions here, nothing to drop\n"),
        (&["anna", "stands", "--yes"], 0, "there are no older versions here, nothing to drop\n"),
        (&["anna", "no-such-kind", "--yes"], 0, "there are no older versions here, nothing to drop\n"),
    ] {
        let o = p.run(words);
        assert_eq!((o.status.code(), said(&o).as_str()), (Some(code), wanted), "{words:?}");
    }
    assert_eq!(rows(&s.db), before);
    assert!(p.backups().is_empty());
}

#[test]
fn a_call_it_does_not_know_changes_nothing() {
    let (p, s) = Place::in_use();
    let before = rows(&s.db);
    for words in [&[][..], &[""], &["--yes"], &["anna", "--force"], &["anna", "--yes", "choices"],
                  &["anna", "choices", "", "more"], &["anna", "choices", "", "more", "--yes"]] {
        let o = p.run(words);
        assert_eq!(o.status.code(), Some(2), "{words:?}: {}", said(&o));
        assert_eq!(said(&o), "usage: maer-sync forget-versions <owner> [<kind> [<scope>]] [--yes]\n", "{words:?}");
    }
    assert_eq!(rows(&s.db), before);
    assert!(p.backups().is_empty());
}

/// Which files of the store still hold the text.
fn held_in(store: &Path, text: &str) -> Vec<&'static str> {
    ["", "-wal"].into_iter().filter(|end| std::fs::read(format!("{}{end}", store.display()))
        .is_ok_and(|b| b.windows(text.len()).any(|w| w == text.as_bytes()))).collect()
}

#[test]
fn the_text_is_gone_from_the_store_beside_a_running_service_and_stands_in_the_backup() {
    // `s` is the service that has the store open.
    let (p, s) = Place::in_use();
    let old = text("anna", "feedauth", "phone", 1);
    assert!(!held_in(&p.store(), &old).is_empty(), "the lever holds: it is found while it is there");
    let o = p.run(&["anna", "--yes"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert_eq!(held_in(&p.store(), &old), Vec::<&str>::new());
    assert!(!held_in(&p.store(), &text("anna", "feedauth", "phone", 4)).is_empty());
    let out = said(&o);
    let (sentence, backup) = out.trim_end().rsplit_once(": ").unwrap();
    assert!(sentence.ends_with("the backup still holds what was dropped; delete it once the store is as you want it"), "{out}");
    assert_eq!(held_in(Path::new(backup), &old), [""]);
    drop(s);
}

#[test]
fn a_store_that_is_being_read_says_that_the_text_goes_later() {
    let (p, s) = Place::in_use();
    let open = s.db.unchecked_transaction().unwrap();
    open.query_row("SELECT count(*) FROM documents", [], |r| r.get::<_, i64>(0)).unwrap();
    let mut command = p.open();
    command.db.busy_timeout(std::time::Duration::ZERO).unwrap();
    done(forget(&p, &mut command, &mut |_| ()));
    assert!(text_that_stays(&command).unwrap().starts_with("the store is being read right now"));
    drop(open);
    assert_eq!(text_that_stays(&command), None);
}

#[test]
fn a_device_sees_no_difference_and_writes_on() {
    let (p, mut s) = Place::in_use();
    // One that was away for long still holds version 1.
    let late = |s: &mut Store| {
        let (v, etag) = s.write("anna", "choices", b"{\"late\": 1}", 1, "", Some("1"), false).unwrap();
        (v.accepted(), v.reason.clone(), etag)
    };
    let newest = |s: &Store| { let h = s.current("anna", "choices", "").unwrap().unwrap(); (h.etag, h.body, h.format) };
    let (refused, held, scopes) = (late(&mut s), newest(&s), s.scopes("anna", "feedauth").unwrap());
    assert!(!refused.0, "the lever holds: it has to fetch first");
    done(forget(&p, &mut s, &mut |_| ()));
    assert_eq!(late(&mut s), refused);
    assert_eq!(newest(&s), held);
    assert_eq!(s.scopes("anna", "feedauth").unwrap(), scopes);
    assert_eq!(write(&mut s, "anna", "choices", ""), 4);
    assert_eq!(s.versions("anna", "choices", "").unwrap(), [3, 4]);
}

#[test]
fn documents_without_an_account_can_be_cleaned_too() {
    let (p, s) = Place::in_use();
    s.db.execute("DELETE FROM accounts WHERE owner='anna'", []).unwrap();
    let before = rows(&s.db);
    let o = p.run(&["anna", "--yes"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert_eq!(rows(&s.db), without_older(&before, |r| r.0 == "anna"));
}
