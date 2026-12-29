// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The key on the disk: every place at which the private key of the service is
//! made, read or replaced (`src/kennung.rs`).
//!
//! `tests/vektoren.rs` checks how a fingerprint is reckoned. Here it is about the
//! writing, and most of all about the cases in which something on the disk is
//! not right.

use std::path::PathBuf;

use maer_sync::authorization::zufall;
use maer_sync::identity::{decide, fingerprint, public_of};
use maer_sync::kennung::{adopt, make_new, open_identity, read_key, standing, write_key,
                         KEY_MODE};
use maer_sync::store::Store;

// ----------------------------------------------------------------- Tools

/// A folder of its own for every case, and it goes away again. A fixed path in
/// `/tmp` would belong to nobody, and another file of that name would look like a
/// result.
struct Wegwerf {
    ordner: PathBuf,
}

impl Wegwerf {
    fn neu(name: &str) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static ZAEHLER: AtomicU32 = AtomicU32::new(0);
        let n = ZAEHLER.fetch_add(1, Ordering::SeqCst);
        let ordner = std::env::temp_dir().join(format!(
            "maer-sync-kennung-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ordner);
        std::fs::create_dir_all(&ordner).expect("Ordner anlegen");
        Self { ordner }
    }

    fn db(&self) -> String {
        self.ordner.join("store.sqlite").to_string_lossy().into_owned()
    }

    fn schluessel(&self) -> PathBuf {
        self.ordner.join("identity.key")
    }

    fn laden(&self) -> Store {
        Store::open(&self.db(), 10, None).expect("Speicher")
    }
}

impl Drop for Wegwerf {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.ordner);
    }
}

fn ein_schluessel() -> [u8; 32] {
    let mut k = [0u8; 32];
    k.copy_from_slice(&zufall(32).expect("Zufall"));
    k
}

// ------------------------------------------------------------ the key is made

#[test]
fn the_first_start_makes_a_key_and_remembers_it() {
    let w = Wegwerf::neu("erster-start");
    let mut laden = w.laden();
    let (privat, abdruck) = open_identity(&mut laden, &w.schluessel()).expect("Kennung");
    assert!(w.schluessel().exists(), "der erste Start legt die Datei an");
    assert_eq!(laden.remembered_key().expect("lesen").as_deref(), Some(abdruck.as_str()),
               "und der Speicher merkt sich denselben Abdruck");
    assert_eq!(fingerprint(&public_of(&privat)).expect("Abdruck"), abdruck,
               "der gemeldete Abdruck gehört zum gelieferten Schlüssel");
}

#[test]
fn the_key_file_can_be_read_by_its_owner_alone() {
    use std::os::unix::fs::PermissionsExt;
    let w = Wegwerf::neu("rechte");
    let mut laden = w.laden();
    open_identity(&mut laden, &w.schluessel()).expect("Kennung");
    let rechte = std::fs::metadata(w.schluessel()).expect("Datei")
        .permissions().mode() & 0o777;
    assert_eq!(rechte, KEY_MODE,
               "ein Schlüssel, den die Welt eine Millisekunde lesen konnte, war lesbar");
}

#[test]
fn a_second_start_does_not_replace_the_key() {
    let w = Wegwerf::neu("zweiter-start");
    let mut laden = w.laden();
    let (erst, abdruck) = open_identity(&mut laden, &w.schluessel()).expect("erster Start");
    let (wieder, abdruck_wieder) = open_identity(&mut laden, &w.schluessel())
        .expect("zweiter Start");
    assert_eq!(erst, wieder, "derselbe private Schlüssel");
    assert_eq!(abdruck, abdruck_wieder, "und derselbe Abdruck");
}

#[test]
fn a_new_key_takes_the_place_of_the_old_file_and_never_writes_into_it() {
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;
    let w = Wegwerf::neu("in-place");
    std::fs::write(w.schluessel(), "what was here\n").unwrap();
    std::fs::set_permissions(w.schluessel(), std::fs::Permissions::from_mode(0o644)).unwrap();
    let mut before = std::fs::File::open(w.schluessel()).unwrap();
    let key = ein_schluessel();
    write_key(&w.schluessel(), &key).unwrap();
    // Whoever holds the old file open reads the old one: an end in the middle
    // of writing would have left it whole as well.
    let mut old = String::new();
    before.read_to_string(&mut old).unwrap();
    assert_eq!(old, "what was here\n");
    assert_eq!(read_key(&w.schluessel()).unwrap(), Some(key));
    assert_eq!(std::fs::metadata(w.schluessel()).unwrap().permissions().mode() & 0o777, KEY_MODE);
    assert_eq!(std::fs::read_dir(&w.ordner).unwrap().count(), 1, "no working file is left");
}

#[test]
fn a_key_that_cannot_be_written_leaves_the_old_one_where_it_is() {
    let w = Wegwerf::neu("full");
    let mut laden = w.laden();
    open_identity(&mut laden, &w.schluessel()).unwrap();
    // The name is as long as a name may be, so the old file has no room for a
    // date and nothing can lie beside it.
    let long = w.ordner.join("k".repeat(255));
    std::fs::rename(w.schluessel(), &long).unwrap();
    let before = std::fs::read(&long).unwrap();
    let remembered = laden.remembered_key().unwrap();
    assert!(make_new(&mut laden, &long).is_err());
    assert_eq!(std::fs::read(&long).unwrap(), before);
    assert_eq!(laden.remembered_key().unwrap(), remembered);
    let left: Vec<_> = std::fs::read_dir(&w.ordner).unwrap().map(|e| e.unwrap().file_name())
        .filter(|n| n.to_string_lossy().starts_with("identity.key")).collect();
    assert!(left.is_empty(), "the key that was not taken still lies there: {left:?}");
}

// ------------------------------------------------- what is not right on the disk

#[test]
fn a_changed_key_file_is_refused_and_the_memory_stays() {
    let w = Wegwerf::neu("geaendert");
    let mut laden = w.laden();
    let (_, abdruck) = open_identity(&mut laden, &w.schluessel()).expect("erster Start");

    write_key(&w.schluessel(), &ein_schluessel()).expect("fremden Schlüssel hinlegen");
    assert!(open_identity(&mut laden, &w.schluessel()).is_err(),
            "ein fremder Schlüssel darf nicht einfach bedient werden");
    // If the memory did not outlive the refusal, the second try would look like
    // the friendly case `remember` and let the stranger in.
    assert_eq!(laden.remembered_key().expect("lesen").as_deref(), Some(abdruck.as_str()),
               "die Weigerung darf das Gedächtnis nicht anfassen");
}

#[test]
fn a_missing_key_file_is_refused_and_no_new_one_is_made() {
    let w = Wegwerf::neu("fehlend");
    let mut laden = w.laden();
    let (_, abdruck) = open_identity(&mut laden, &w.schluessel()).expect("erster Start");
    std::fs::remove_file(w.schluessel()).expect("wegnehmen");

    assert!(open_identity(&mut laden, &w.schluessel()).is_err(),
            "ein Speicher, der einen Schlüssel erwartet, bekommt keinen neuen");
    assert!(!w.schluessel().exists(), "eine Weigerung darf keinen Schlüssel hinlegen");
    assert_eq!(laden.remembered_key().expect("lesen").as_deref(), Some(abdruck.as_str()));
}

#[test]
fn a_damaged_file_does_not_count_as_absent() {
    // Absent means "this service is new". A damaged file means that somebody has
    // a key and it is not this one, and starting over would throw the real one
    // away.
    let w = Wegwerf::neu("beschaedigt");
    std::fs::write(w.schluessel(), "this is not a key\n").expect("schreiben");
    assert!(read_key(&w.schluessel()).is_err(), "kein stilles Nichts");
    assert_eq!(std::fs::read_to_string(w.schluessel()).expect("lesen"),
               "this is not a key\n",
               "und die beschädigte Datei bleibt liegen, wie sie war");
}

#[test]
fn a_place_that_cannot_be_looked_into_is_not_a_place_without_a_key() {
    let w = Wegwerf::neu("unklar");
    let no_folder = w.ordner.join("a-file");
    std::fs::write(&no_folder, b"").unwrap();
    assert!(read_key(&no_folder.join("identity.key")).is_err());
    assert!(read_key(&w.ordner.join("identity.key")).unwrap().is_none(), "and an empty place is one without a key");
}

#[test]
fn a_key_of_the_wrong_length_is_refused() {
    // Readable base64 with five bytes in it. The form is right and the length is
    // not, so a check of the form alone lets this case pass.
    let w = Wegwerf::neu("laenge");
    std::fs::write(w.schluessel(), "c2hvcnQ=\n").expect("schreiben");
    assert!(read_key(&w.schluessel()).is_err(), "32 Byte, oder gar keine Antwort");
}

#[test]
fn a_store_without_a_memory_takes_the_key_that_lies_beside_it() {
    // The ordinary return: the database comes back from a backup that is older
    // than the memory, and the machine still holds its key. Refusing here would
    // break the case this construction is there for.
    let w = Wegwerf::neu("rueckkehr");
    let meiner = ein_schluessel();
    write_key(&w.schluessel(), &meiner).expect("hinlegen");
    let mut laden = w.laden();
    let (getragen, abdruck) = open_identity(&mut laden, &w.schluessel()).expect("Kennung");
    assert_eq!(getragen, meiner, "der Schlüssel, der schon dalag");
    assert_eq!(laden.remembered_key().expect("lesen").as_deref(), Some(abdruck.as_str()));
}

// -------------------------------------------------- the operator says so

#[test]
fn adopt_takes_the_key_that_is_there_and_says_what_was_before() {
    let w = Wegwerf::neu("adopt");
    let mut laden = w.laden();
    let (_, war) = open_identity(&mut laden, &w.schluessel()).expect("erster Start");
    write_key(&w.schluessel(), &ein_schluessel()).expect("anderen hinlegen");

    let (gefunden, vorher) = adopt(&mut laden, &w.schluessel()).expect("übernehmen");
    assert_eq!(vorher.as_deref(), Some(war.as_str()), "es sagt, was vorher galt");
    assert_ne!(gefunden, war, "und es ist ein anderer");
    assert_eq!(laden.remembered_key().expect("lesen").as_deref(), Some(gefunden.as_str()));
    // The service starts again, which is what the command is for.
    let urteil = decide(Some(&gefunden), Some(&gefunden));
    assert!(urteil.may_serve, "nach dem Übernehmen darf bedient werden");
}

#[test]
fn adopt_makes_no_key_of_its_own() {
    // An `adopt` that makes one when there is nothing to adopt would be the silent
    // replacement this module is written against.
    let w = Wegwerf::neu("adopt-leer");
    let mut laden = w.laden();
    assert!(adopt(&mut laden, &w.schluessel()).is_err(), "nichts da, nichts zu übernehmen");
    assert!(!w.schluessel().exists(), "und es hat auch keinen angelegt");
}

#[test]
fn new_makes_a_key_and_keeps_the_old_file_beside_it() {
    let w = Wegwerf::neu("new");
    let mut laden = w.laden();
    let (_, war) = open_identity(&mut laden, &w.schluessel()).expect("erster Start");
    let vorher_text = std::fs::read_to_string(w.schluessel()).expect("lesen");

    let made = make_new(&mut laden, &w.schluessel()).expect("drehen");
    let (gefunden, vorher, behalten) = (made.fingerprint, made.before, made.kept);
    assert_eq!(made.unsettled, None);
    assert_eq!(vorher.as_deref(), Some(war.as_str()));
    assert_ne!(gefunden, war);
    assert_eq!(laden.remembered_key().expect("lesen").as_deref(), Some(gefunden.as_str()));
    // A turn made by mistake must not be final.
    let behalten = behalten.expect("die alte Datei wurde behalten");
    assert_eq!(std::fs::read_to_string(&behalten).expect("lesen"), vorher_text,
               "und sie steht unverändert daneben");
}

#[test]
fn every_turn_keeps_its_key_and_not_only_the_last_one() {
    // One turn finds the old file beside the new one, and is green over a
    // construction with a single fixed name, too. The second turn would then
    // write over what the first one had laid aside. So this case counts them.
    let w = Wegwerf::neu("drehungen");
    let mut laden = w.laden();
    open_identity(&mut laden, &w.schluessel()).expect("erster Start");

    let mut gesehen = std::collections::BTreeSet::new();
    gesehen.insert(std::fs::read_to_string(w.schluessel()).expect("lesen").trim().to_string());
    for _ in 0..3 {
        make_new(&mut laden, &w.schluessel()).expect("drehen");
        gesehen.insert(std::fs::read_to_string(w.schluessel()).expect("lesen").trim().to_string());
    }
    assert_eq!(gesehen.len(), 4, "vier Kennungen sind entstanden");

    let mut beiseite: Vec<PathBuf> = std::fs::read_dir(&w.ordner).expect("Ordner")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str())
                     .map(|n| n.contains(".was")).unwrap_or(false))
        .collect();
    beiseite.sort();
    assert_eq!(beiseite.len(), 3, "eine Drehung hat einen Schlüssel verloren: {beiseite:?}");

    let mut auf_der_platte: std::collections::BTreeSet<String> = beiseite.iter()
        .map(|p| std::fs::read_to_string(p).expect("lesen").trim().to_string())
        .collect();
    auf_der_platte.insert(std::fs::read_to_string(w.schluessel()).expect("lesen").trim().to_string());
    assert_eq!(auf_der_platte, gesehen, "jeder je bediente Schlüssel ist noch da");
}

// --------------------------------------- the key does not lie in the database

#[test]
fn the_private_key_stands_neither_in_the_store_nor_in_its_copy() {
    // The point of the identity key, measured rather than claimed. Every
    // other case of this file would pass with the private key stored as a
    // row in the database. This one is why it is not: `backup` hands the
    // database to wherever backups go, and a private key in it would let
    // anyone holding an old copy answer as this service.
    let w = Wegwerf::neu("nicht-in-der-db");
    let kopie = w.ordner.join("kopie.sqlite").to_string_lossy().into_owned();
    let (privat, abdruck) = {
        let mut laden = w.laden();
        let (privat, abdruck) = open_identity(&mut laden, &w.schluessel()).expect("Kennung");
        laden.write("the-owner", "stands", b"{}", 1, "", None, false).expect("Schrieb");
        laden.copy_beside(&kopie).unwrap().put_in_place().expect("Kopie");
        (privat, abdruck)
    };

    let geschrieben = std::fs::read(w.schluessel()).expect("Schlüsseldatei");
    let geschrieben = geschrieben.strip_suffix(b"\n").unwrap_or(&geschrieben).to_vec();
    assert!(!geschrieben.is_empty(), "die geschriebene Form ist nicht leer");

    for pfad in [w.db(), kopie.clone()] {
        let inhalt = std::fs::read(&pfad).expect("Datei");
        assert!(!enthaelt(&inhalt, &privat), "der rohe private Schlüssel liegt in {pfad}");
        assert!(!enthaelt(&inhalt, &geschrieben),
                "die geschriebene Form des privaten Schlüssels liegt in {pfad}");
        // The fingerprint stands in it, and that is the point: it names without
        // proving, so the memory may travel where the key may not.
        assert!(enthaelt(&inhalt, abdruck.as_bytes()), "der Abdruck fehlt in {pfad}");
    }
}

fn enthaelt(heuhaufen: &[u8], nadel: &[u8]) -> bool {
    if nadel.is_empty() || nadel.len() > heuhaufen.len() { return false; }
    heuhaufen.windows(nadel.len()).any(|f| f == nadel)
}

#[test]
fn the_key_lies_beside_the_store_and_outside_its_backup_pattern_or_where_it_is_told() {
    // `store.sqlite*` is what the backup line of an operator looks like. Run as
    // the binary, so the environment is its own.
    let w = Wegwerf::neu("glob");
    let elsewhere = w.ordner.join("elsewhere").join("own.key");
    let make = |told: Option<&PathBuf>| {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_maer-sync"));
        c.args(["key", "--new"]).env("MAER_SYNC_DB", w.db()).env_remove("MAER_SYNC_KEY");
        if let Some(p) = told { c.env("MAER_SYNC_KEY", p); }
        assert!(c.output().unwrap().status.success());
    };
    make(Some(&elsewhere));
    assert!(elsewhere.exists() && !w.schluessel().exists());
    make(None);
    let key = std::fs::read(w.schluessel()).expect("beside the store");
    for e in std::fs::read_dir(&w.ordner).unwrap() {
        let p = e.unwrap().path();
        if p.file_name().unwrap().to_string_lossy().starts_with("store.sqlite") {
            assert!(!enthaelt(&std::fs::read(&p).unwrap(), key.trim_ascii()), "{}", p.display());
        }
    }
}

// ------------------------------------------------ the written form

#[test]
fn a_fingerprint_is_six_groups_of_four() {
    let gedruckt = fingerprint(&public_of(&ein_schluessel())).expect("Abdruck");
    let gruppen: Vec<&str> = gedruckt.split('-').collect();
    assert_eq!(gruppen.len(), 6, "sechs Gruppen: {gedruckt}");
    for g in &gruppen {
        assert_eq!(g.len(), 4, "vier Zeichen je Gruppe: {gedruckt}");
    }
}

#[test]
fn a_fingerprint_holds_no_letter_that_reads_like_another() {
    // Crockford leaves out `I`, `L`, `O` and `U`, so nobody has to tell a one from
    // an I and a zero from an O. The alphabet itself is not public, so it is
    // measured by what comes out of it.
    const ERLAUBT: &str = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut gesehen = std::collections::BTreeSet::new();
    for i in 0u8..64 {
        let gedruckt = fingerprint(&public_of(&[i; 32])).expect("Abdruck");
        for c in gedruckt.chars().filter(|c| *c != '-') {
            assert!(ERLAUBT.contains(c), "{c} steht nicht im Alphabet: {gedruckt}");
            gesehen.insert(c);
        }
    }
    for verwechselbar in ['I', 'L', 'O', 'U'] {
        assert!(!gesehen.contains(&verwechselbar),
                "{verwechselbar} ist in 64 Abdrücken aufgetaucht");
    }
    // The fingerprints have to show more than a handful of characters together, or
    // the case would only show that the loop ran.
    assert!(gesehen.len() > 20, "nur {} verschiedene Zeichen gesehen", gesehen.len());
}

thread_local! {
    /// Another program that has just made a new key and not yet said so.
    static NEW_KEY: std::cell::RefCell<Option<(rusqlite::Connection, PathBuf, String)>> = const { std::cell::RefCell::new(None) };
}

#[test]
fn adopt_takes_the_key_that_lies_there_when_its_turn_comes() {
    let w = Wegwerf::neu("adopt-beside");
    let mut laden = w.laden();
    open_identity(&mut laden, &w.schluessel()).expect("the first key");
    let new: [u8; 32] = zufall(32).unwrap().try_into().unwrap();
    let print = fingerprint(&public_of(&new)).unwrap();
    let other = rusqlite::Connection::open(w.db()).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    NEW_KEY.with(|n| *n.borrow_mut() = Some((other, w.schluessel(), maer_sync::wege::base64(&new))));
    laden.db.busy_handler(Some(|_| NEW_KEY.with(|n| match n.borrow_mut().take() {
        Some((db, place, key)) => {
            std::fs::write(place, key).unwrap();
            db.execute_batch("COMMIT").unwrap();
            true
        }
        None => false,
    }))).unwrap();
    assert_eq!(adopt(&mut laden, &w.schluessel()).expect("adopted").0, print);
    assert_eq!(laden.remembered_key().unwrap(), Some(print));
    open_identity(&mut laden, &w.schluessel()).expect("the service starts with it");
}

#[test]
fn the_expected_key_is_looked_for_beside_its_place_and_under_its_name() {
    let w = Wegwerf::neu("beside");
    let key = ein_schluessel();
    let expected = fingerprint(&public_of(&key)).unwrap();
    // It lies in the folder of the key and not in the one the program runs in,
    // and a file of another name is somebody else's.
    write_key(&w.ordner.join("a-copy-of-mine"), &key).unwrap();
    assert!(!standing(None, Some(&expected), &w.schluessel()).reason.contains("lies beside it"));
    for n in [5, 2, 7, 1, 6, 3, 4] {
        write_key(&w.ordner.join(format!("identity.key.was-{n}")), &key).unwrap();
    }
    let said = standing(None, Some(&expected), &w.schluessel());
    assert!(!said.may_serve);
    assert!(said.reason.contains("lies beside it as identity.key.was-1,"), "{}", said.reason);
}

#[test]
fn a_key_that_could_not_be_laid_down_or_remembered_starts_no_service() {
    let w = Wegwerf::neu("not-laid-down");
    let mut laden = w.laden();
    for (place, said) in [(PathBuf::from("/proc/no-such-folder/identity.key"), "the directory for "), ("/proc/identity.key".into(), "cannot be written")] {
        let e = open_identity(&mut laden, &place).expect_err("no key, no service");
        assert!(e.0.contains(said), "{}", e.0);
        assert_eq!(laden.remembered_key().unwrap(), None);
        assert!(laden.db.is_autocommit(), "the store is free for the next one");
    }
    laden.db.execute_batch("CREATE TRIGGER t BEFORE INSERT ON meta BEGIN SELECT RAISE(ABORT, 'not now'); END").unwrap();
    let e = open_identity(&mut laden, &w.schluessel()).expect_err("what is not remembered is not served");
    assert!(e.0.contains("the store cannot be written"), "{}", e.0);
}

#[test]
fn a_new_key_waits_for_its_turn_and_changes_nothing_without_it() {
    let w = Wegwerf::neu("no-turn");
    let mut laden = w.laden();
    let (key, print) = open_identity(&mut laden, &w.schluessel()).unwrap();
    let other = rusqlite::Connection::open(w.db()).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    laden.db.busy_timeout(std::time::Duration::ZERO).unwrap();
    assert!(make_new(&mut laden, &w.schluessel()).is_err());
    other.execute_batch("COMMIT").unwrap();
    assert_eq!(read_key(&w.schluessel()).unwrap(), Some(key));
    assert_eq!(laden.remembered_key().unwrap(), Some(print));
    assert_eq!(std::fs::read_dir(&w.ordner).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with("identity.key")).count(), 1);
}

#[test]
fn a_key_the_store_does_not_take_is_an_error_and_the_old_one_stays_expected() {
    let w = Wegwerf::neu("not-taken");
    let mut laden = w.laden();
    let (old, print) = open_identity(&mut laden, &w.schluessel()).unwrap();
    laden.db.execute_batch("CREATE TRIGGER t BEFORE UPDATE ON meta BEGIN SELECT RAISE(ABORT, 'not now'); END").unwrap();
    write_key(&w.schluessel(), &ein_schluessel()).unwrap();
    assert!(adopt(&mut laden, &w.schluessel()).unwrap_err().0.contains("the store cannot be written"));
    write_key(&w.schluessel(), &old).unwrap();
    assert!(make_new(&mut laden, &w.schluessel()).unwrap_err().0.contains("the store cannot be written"));
    assert_eq!(laden.remembered_key().unwrap(), Some(print.clone()));
    // The key that is expected lies beside its place, and a start names it.
    assert!(open_identity(&mut laden, &w.schluessel()).unwrap_err().0.contains("lies beside it as identity.key.was-"));
}
