// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Scheibe 2, zweite Haelfte: der Speicher.
//!
//! The stores of the two older forms are made here from their own tables, so a
//! service that no longer opens or completes one of them is red.

mod common;

use common::Tokens;
use maer_sync::signin::{NewPassword, Offer};
use maer_sync::store::{Anmeldung, Store, StoreError, SCHEMA};
use maer_sync::writes;

fn wegwerf(name: &str) -> String {
    let d = std::env::temp_dir().join(format!("maer-sync-zeuge-{name}-{}", std::process::id()));
    let _ = std::fs::remove_file(&d);
    d.to_string_lossy().into_owned()
}

#[test]
fn ein_frischer_speicher_traegt_seine_gestalt() {
    let pfad = wegwerf("frisch");
    let s = Store::open(&pfad, 10, None).expect("anlegen");
    let gefunden: String = s.db
        .query_row("SELECT value FROM meta WHERE key='schema'", [], |r| r.get(0))
        .expect("Gestalt steht drin");
    assert_eq!(gefunden, SCHEMA.to_string());
    // Und die drei Tabellen sind wirklich da, nicht nur behauptet.
    for t in ["documents", "accounts", "tokens", "meta"] {
        let n: i64 = s.db.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
            [t], |r| r.get(0)).unwrap();
        assert_eq!(n, 1, "Tabelle {t} fehlt");
    }
    let _ = std::fs::remove_file(&pfad);
}

#[test]
fn schreiben_lesen_und_das_etikett_zaehlt_hoch() {
    let pfad = wegwerf("schreiben");
    let mut s = Store::open(&pfad, 10, None).expect("anlegen");
    let (u1, e1) = s.write("lzs", "stands", b"erster", 1, "", None, false).expect("Schrieb");
    assert_eq!(u1.status, writes::WRITTEN);
    assert_eq!(e1.as_deref(), Some("1"));

    let held = s.current("lzs", "stands", "").expect("lesen").expect("da");
    assert_eq!(held.body, b"erster");
    assert_eq!(held.format, 1);
    assert_eq!(held.etag, "1");

    // Mit dem gelesenen Etikett darf geschrieben werden.
    let (u2, e2) = s.write("lzs", "stands", b"zweiter Stand", 1, "", Some("1"), false).unwrap();
    assert_eq!(u2.status, writes::WRITTEN);
    assert_eq!(e2.as_deref(), Some("2"));
    assert_eq!(s.versions("lzs", "stands", "").unwrap(), vec![1, 2]);
    let _ = std::fs::remove_file(&pfad);
}

#[test]
fn ein_falsches_etikett_schreibt_nicht_und_laesst_keine_spur() {
    let pfad = wegwerf("cas");
    let mut s = Store::open(&pfad, 10, None).expect("anlegen");
    s.write("lzs", "stands", b"erster", 1, "", None, false).unwrap();

    // Falsche Fassung: 412, und der Bestand bleibt.
    let (u, e) = s.write("lzs", "stands", b"ueberschreiben", 1, "", Some("9"), false).unwrap();
    assert_eq!(u.status, writes::STALE);
    assert!(e.is_none());
    // Schweigen ist kein Anspruch: auch ohne Etikett 412.
    let (u2, _) = s.write("lzs", "stands", b"blind", 1, "", None, false).unwrap();
    assert_eq!(u2.status, writes::STALE);

    // Die Spur: genau eine Fassung, und der Koerper ist der alte.
    assert_eq!(s.versions("lzs", "stands", "").unwrap(), vec![1]);
    assert_eq!(s.current("lzs", "stands", "").unwrap().unwrap().body, b"erster");
    let _ = std::fs::remove_file(&pfad);
}

#[test]
fn die_rotation_laesst_genau_so_viele_stehen_wie_abgesprochen() {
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
fn ein_speicher_aus_der_zukunft_wird_nicht_geoeffnet() {
    // Der Rueckweg, der kein Rueckweg waere: ein zurueckgerollter Dienst
    // wandert nicht rueckwaerts und raet nicht.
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
fn bereiche_geben_namen_und_fassungen_ohne_koerper() {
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

/// The tables as the first two versions of the store laid them down, word for
/// word. The first one had documents and no accounts.
const FIRST: &str = "
    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT);
    CREATE TABLE documents (
        owner      TEXT    NOT NULL,
        kind       TEXT    NOT NULL,
        scope      TEXT    NOT NULL DEFAULT '',
        version    INTEGER NOT NULL,
        body       BLOB    NOT NULL,
        format     INTEGER NOT NULL,
        written_at REAL    NOT NULL,
        PRIMARY KEY (owner, kind, scope, version)
    );
    INSERT INTO documents VALUES ('anna', 'stands', '', 1, x'7b7d', 1, 5.0);
    INSERT INTO documents VALUES ('anna', 'stands', '', 2, x'7b2261223a317d', 1, 6.0);
    INSERT INTO meta VALUES ('schema', '1');";
const SECOND: &str = "
    CREATE TABLE accounts (
        owner  TEXT PRIMARY KEY,
        secret TEXT NOT NULL,
        made_at REAL NOT NULL
    );
    CREATE TABLE tokens (
        digest  TEXT PRIMARY KEY,
        owner   TEXT NOT NULL,
        device  TEXT NOT NULL DEFAULT '',
        made_at REAL NOT NULL,
        FOREIGN KEY (owner) REFERENCES accounts(owner) ON DELETE CASCADE
    );
    UPDATE meta SET value='2' WHERE key='schema';";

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
