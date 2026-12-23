// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The register of the listeners.

use maer_sync::listeners::Listeners;

#[test]
fn an_announcement_reaches_only_the_connections_of_its_owner() {
    let mut l = Listeners::new();
    l.add("lzs", "a");
    l.add("lzs", "b");
    l.add("fremd", "c");
    assert_eq!(l.audience("lzs"), vec!["a", "b"]);
    assert_eq!(l.audience("fremd"), vec!["c"]);
    assert_eq!(l.audience("niemand"), Vec::<String>::new());
    assert_eq!(l.count("lzs"), 2);
}

#[test]
fn an_owner_without_connections_leaves_the_register() {
    // A register that keeps empty lists grows with every device that was ever
    // there.
    let mut l = Listeners::new();
    l.add("lzs", "a");
    l.add("lzs", "b");
    assert_eq!(l.owners(), 1);
    l.remove("lzs", "a");
    assert_eq!(l.count("lzs"), 1);
    assert_eq!(l.owners(), 1, "einer ist noch da");
    l.remove("lzs", "b");
    assert_eq!(l.count("lzs"), 0);
    assert_eq!(l.owners(), 0, "der Besitzer faellt weg, wenn keine Verbindung bleibt");
}

#[test]
fn removing_what_is_not_there_changes_nothing() {
    let mut l = Listeners::new();
    l.add("lzs", "a");
    l.remove("lzs", "gibtsnicht");
    l.remove("niemand", "a");
    assert_eq!(l.count("lzs"), 1);
    assert_eq!(l.owners(), 1);
}

#[test]
fn a_connection_added_twice_counts_twice() {
    // A connection that is added twice counts twice, and one removal takes one.
    let mut l = Listeners::new();
    l.add("lzs", "a");
    l.add("lzs", "a");
    assert_eq!(l.count("lzs"), 2);
    l.remove("lzs", "a");
    assert_eq!(l.count("lzs"), 1, "ein Entfernen nimmt genau eine");
}
