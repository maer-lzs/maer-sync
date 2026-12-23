// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! What was dropped or deleted is gone from the files of the store, not only
//! from its tables.

mod common;

use common::*;
use maer_sync::store::{Store, DEFAULT_KEEP};

/// Which of the files of this store still hold the text.
fn held_in(path: &std::path::Path, text: &str) -> Vec<&'static str> {
    ["", "-wal"].into_iter().filter(|end| {
        std::fs::read(format!("{}{end}", path.display()))
            .is_ok_and(|b| b.windows(text.len()).any(|w| w == text.as_bytes()))
    }).collect()
}

/// A document of more than one page, with a text that stands nowhere else.
fn document(n: usize) -> Vec<u8> {
    format!("{{\"a\": \"{}plain-text-of-version-{n:04}-{}\"}}", "x".repeat(20_000), "y".repeat(20_000)).into_bytes()
}

fn text_of(n: usize) -> String { format!("plain-text-of-version-{n:04}-") }

fn write(s: &mut Store, scope: &str, n: usize, etag: Option<String>) -> Option<String> {
    let (said, new) = s.write("anna", "stands", &document(n), 1, scope, etag.as_deref(), false).unwrap();
    assert!(said.accepted(), "{}", said.reason);
    new
}

#[test]
fn a_version_that_was_dropped_is_gone_after_the_next_checkpoint() {
    let mut h = Host::new();
    let path = h.path.clone();
    let s = &mut h.app.store;
    let mut etag = None;
    for n in 0..=DEFAULT_KEEP as usize { etag = write(s, "", n, etag); }
    assert_eq!(s.versions("anna", "stands", "").unwrap().len(), DEFAULT_KEEP as usize);
    s.db.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |_| Ok(())).unwrap();
    assert!(!held_in(&path, &text_of(1)).is_empty(), "the lever holds: what is kept is found");
    assert!(!held_in(&path, &text_of(0)).contains(&""), "it still stands in the database");
    // The write after a checkpoint begins the log anew.
    write(s, "other", 99, None);
    assert_eq!(held_in(&path, &text_of(0)), Vec::<&str>::new());
}

#[test]
fn the_service_reaches_that_checkpoint_by_writing() {
    let mut h = Host::new();
    let path = h.path.clone();
    let s = &mut h.app.store;
    let mut etag = None;
    for n in 0..200 { etag = write(s, "", n, etag); }
    assert_eq!(held_in(&path, &text_of(0)), Vec::<&str>::new());
}

#[test]
fn an_account_that_was_removed_is_gone_while_the_service_runs() {
    let mut h = Host::new();
    let path = h.path.clone();
    write(&mut h.app.store, "", 7, None);
    // The service has the store open; the operator removes the account beside it.
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_maer-sync")).args(["account-remove", "anna"])
        .env("MAER_SYNC_DB", &path).output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(0), "{said}");
    let backup = said.trim().rsplit(' ').next().unwrap();
    assert_eq!(held_in(std::path::Path::new(backup), &text_of(7)), [""], "the backup it made holds it: {said}");
    std::fs::remove_file(backup).unwrap();
    assert_eq!(held_in(&path, &text_of(7)), Vec::<&str>::new());
}

#[test]
fn a_store_that_is_being_read_says_that_the_text_is_not_gone_yet() {
    let mut h = Host::new();
    write(&mut h.app.store, "", 7, None);
    let reader = h.beside();
    let open = reader.db.unchecked_transaction().unwrap();
    open.query_row("SELECT count(*) FROM documents", [], |r| r.get::<_, i64>(0)).unwrap();
    h.app.store.db.busy_timeout(std::time::Duration::ZERO).unwrap();
    h.app.store.remove_account("anna").unwrap();
    assert!(!h.app.store.settle().unwrap());
    drop(open);
    assert!(h.app.store.settle().unwrap());
    assert_eq!(held_in(&h.path, &text_of(7)), Vec::<&str>::new());
}
