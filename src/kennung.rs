// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Der statische Schlüssel als DATEI: lesen, hinlegen, und die eine Tür, die
//! der Dienst benutzt.
//!
//! Die ENTSCHEIDUNG liegt in `identity::decide` und ist rein, an Vektoren
//! bezeugt und ohne Platte. Hier steht nur, was sie nicht sein kann: eine
//! Datei, ihre Rechte und der Vermerk im Speicher. Die Trennung ist der
//! Grund, warum die fünf Fälle überhaupt prüfbar sind.
//!
//! **Ein statischer Schlüssel, der sich still ändert, ist keiner.** Deshalb
//! schreibt die Tür in genau zwei Fällen, die die reine Entscheidung schon
//! erlaubt hat: sie macht den ersten Schlüssel, und sie vermerkt einen, den
//! der Speicher nie gesehen hat. Sie ersetzt nie einen.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use crate::authorization::{hex, zufall};
use crate::clock;
use crate::identity::{decide, fingerprint, public_of};
use crate::store::Store;
use crate::wege::{base64, base64_lesen};

pub const KEY_NAME: &str = "identity.key";
pub const KEY_MODE: u32 = 0o600;

/// Der Dienst weigert sich zu dienen, und sagt warum.
#[derive(Debug)]
pub struct RefusedToServe(pub String);

/// Wo der Schlüssel liegt: `MAER_SYNC_KEY`, sonst neben der Datenbank.
pub fn key_path(db_path: Option<&str>) -> PathBuf {
    if let Ok(genannt) = std::env::var("MAER_SYNC_KEY") {
        if !genannt.is_empty() {
            return PathBuf::from(genannt);
        }
    }
    let db = db_path.map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var("MAER_SYNC_DB").unwrap_or_else(|_| "maer-sync.sqlite".into()))
    });
    db.parent().unwrap_or(Path::new(".")).join(KEY_NAME)
}

/// Der private Schlüssel aus seiner Datei, oder nichts, wenn es keine gibt.
///
/// Eine Datei, die DA ist und sich nicht als Schlüssel lesen lässt, gilt
/// **nicht** als Abwesenheit. Abwesend heißt „dieser Dienst ist neu"; eine
/// beschädigte Datei heißt, dass jemand einen Schlüssel hat und es nicht
/// dieser ist, und neu anzufangen würfe den echten weg.
pub fn read_key(pfad: &Path) -> Result<Option<[u8; 32]>, RefusedToServe> {
    // Only "it is not there" is absence. A folder that cannot be looked into
    // may hold the key all the same.
    if !pfad.try_exists().map_err(|e| RefusedToServe(format!(
        "whether there is a key file at {} cannot be told ({e})", pfad.display())))? {
        return Ok(None);
    }
    let text = std::fs::read_to_string(pfad)
        .map_err(|e| RefusedToServe(format!(
            "the key file {} is there but cannot be read ({e}). It is not being replaced.",
            pfad.display())))?;
    let Some(roh) = base64_lesen(&text) else {
        return Err(RefusedToServe(format!(
            "the key file {} is there but does not read as a key. It is not being replaced, \
because a new key here would lose whatever the damaged one was. Restore the file or move it \
aside deliberately.", pfad.display())));
    };
    if roh.len() != 32 {
        return Err(RefusedToServe(format!(
            "the key file {} holds {} bytes where a key is 32. It is not being replaced; \
restore the file or move it aside deliberately.", pfad.display(), roh.len())));
    }
    warnen_wenn_andere_lesen_koennen(pfad);
    let mut k = [0u8; 32];
    k.copy_from_slice(&roh);
    Ok(Some(k))
}

/// Lay down a key, for its owner alone, in the place of whatever is there.
pub fn write_key(path: &Path, private: &[u8; 32]) -> Result<(), RefusedToServe> {
    lay_beside(path, private)?.put_in_place()
}

/// A key that is whole and on the disk, but not yet at its place. Dropped
/// before that, it is gone.
struct Beside<'a> { file: PathBuf, place: &'a Path }

/// Writing into the file itself would leave half a key when it is interrupted,
/// and the service would not start with one.
///
/// The rights are set as the file is made and not afterwards: in between, it
/// would be readable for others.
fn lay_beside<'a>(place: &'a Path, private: &[u8; 32]) -> Result<Beside<'a>, RefusedToServe> {
    let failed = |e: std::io::Error| RefusedToServe(format!("{} cannot be written ({e})", place.display()));
    if let Some(folder) = place.parent() {
        std::fs::create_dir_all(folder).map_err(|e| RefusedToServe(
            format!("the directory for {} cannot be made ({e})", place.display())))?;
    }
    let name = hex(&zufall(16).map_err(RefusedToServe)?);
    let beside = Beside { file: place.with_file_name(format!("{KEY_NAME}.{name}")), place };
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(KEY_MODE)
        .open(&beside.file).map_err(failed)?;
    file.write_all((base64(private) + "\n").as_bytes()).and_then(|()| file.sync_all()).map_err(failed)?;
    Ok(beside)
}

impl Beside<'_> {
    fn put_in_place(self) -> Result<(), RefusedToServe> {
        let folder = self.place.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        std::fs::rename(&self.file, self.place)
            .and_then(|()| std::fs::File::open(folder)?.sync_all())
            .map_err(|e| RefusedToServe(format!("{} cannot be written ({e})", self.place.display())))
    }
}

impl Drop for Beside<'_> {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.file); }
}

/// Sagen, nicht darüber abweisen.
///
/// Ein Schlüssel, den jeder lesen kann, ist ein echter Befund, und er ist
/// zugleich die Gestalt, in der eine Einhängung oder ein zurückgeholtes
/// Archiv ohne jemandes Schuld ankommt.
fn warnen_wenn_andere_lesen_koennen(pfad: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(daten) = std::fs::metadata(pfad) {
        let rechte = daten.permissions().mode() & 0o777;
        if rechte & 0o077 != 0 {
            eprintln!("the key file {} is readable beyond its owner (mode {:o})",
                      pfad.display(), rechte);
        }
    }
}

/// Der Schlüssel, mit dem dieser Dienst antwortet, oder eine Weigerung.
pub fn open_identity(laden: &mut Store, pfad: &Path)
    -> Result<([u8; 32], String), RefusedToServe>
{
    let privat = read_key(pfad)?;
    let gefunden = privat.map(|p| fingerprint(&public_of(&p)))
        .transpose()
        .map_err(RefusedToServe)?;
    let gemerkt = laden.remembered_key()
        .map_err(|e| RefusedToServe(format!("the store cannot be read ({e})")))?;

    let urteil = decide(gefunden.as_deref(), gemerkt.as_deref());
    if !urteil.may_serve {
        return Err(RefusedToServe(urteil.reason));
    }

    let (privat, gefunden) = if urteil.name == "make_one" {
        let mut neu = [0u8; 32];
        neu.copy_from_slice(&zufall(32).map_err(RefusedToServe)?);
        write_key(pfad, &neu)?;
        let abdruck = fingerprint(&public_of(&neu)).map_err(RefusedToServe)?;
        eprintln!("a static key was made: {abdruck} (every device that connects will pin it)");
        (neu, abdruck)
    } else {
        (privat.expect("jeder andere Fall hat einen Schluessel"),
         gefunden.expect("jeder andere Fall hat einen Abdruck"))
    };

    if urteil.name == "make_one" || urteil.name == "remember" {
        laden.remember_key(&gefunden)
            .map_err(|e| RefusedToServe(format!("the store cannot be written ({e})")))?;
        eprintln!("this service now answers as {gefunden}");
    } else {
        eprintln!("serving as {gefunden}");
    }
    Ok((privat, gefunden))
}


/// Sagen, dass der Schluessel, der hier liegt, jetzt der richtige ist.
///
/// Der Weg des Betreibers, eine Aenderung zu WOLLEN, nachdem ein Dienst
/// umgezogen ist oder auf eine Maschine zurueckgeholt wurde, die ihren
/// eigenen Schluessel hat. Es vermerkt; es macht nie einen, denn ein
/// `adopt`, das still erzeugte, waere genau die stille Ersetzung, gegen die
/// diese Datei geschrieben ist.
pub fn adopt(laden: &mut Store, pfad: &Path) -> Result<(String, Option<String>), RefusedToServe> {
    let Some(privat) = read_key(pfad)? else {
        return Err(RefusedToServe(format!(
            "there is no key file at {} to adopt. To make a new identity, which every \
device will have to accept again, run `key --new`.", pfad.display())));
    };
    let gefunden = fingerprint(&public_of(&privat)).map_err(RefusedToServe)?;
    let war = laden.remembered_key()
        .map_err(|e| RefusedToServe(format!("the store cannot be read ({e})")))?;
    laden.remember_key(&gefunden)
        .map_err(|e| RefusedToServe(format!("the store cannot be written ({e})")))?;
    Ok((gefunden, war))
}

/// Eine neue Kennung machen, mit Absicht, und sagen, was sie kostet.
///
/// **Die alte Schluesseldatei wird BEHALTEN, nicht ueberschrieben**, und ihr
/// Name traegt ein Datum. Eine versehentliche Drehung ist sonst nicht
/// rueckholbar, und das einzige, was schlimmer ist als ein Identitaetswechsel,
/// ist einer, den man nicht rueckgaengig machen kann.
///
/// Innerhalb einer Sekunde traefe eine zweite Drehung denselben Namen, und
/// diese Funktion ist dafuer da, keine Schluessel zu verlieren: dann wird
/// hochgezaehlt.
pub fn make_new(laden: &mut Store, pfad: &Path)
    -> Result<(String, Option<String>, Option<String>), RefusedToServe>
{
    let war = laden.remembered_key()
        .map_err(|e| RefusedToServe(format!("the store cannot be read ({e})")))?;
    let mut neu = [0u8; 32];
    neu.copy_from_slice(&zufall(32).map_err(RefusedToServe)?);
    let gefunden = fingerprint(&public_of(&neu)).map_err(RefusedToServe)?;
    // The new key is on the disk before the old one moves aside.
    let fresh = lay_beside(pfad, &neu)?;
    let mut behalten = None;
    if pfad.try_exists().map_err(|e| RefusedToServe(format!(
        "whether there is a key file at {} cannot be told ({e})", pfad.display())))? {
        let marke = clock::mark();
        let name = pfad.file_name().and_then(|n| n.to_str()).unwrap_or("identity.key");
        let mut ziel = pfad.with_file_name(format!("{name}.was-{marke}"));
        let mut n = 2;
        while ziel.exists() {
            ziel = pfad.with_file_name(format!("{name}.was-{marke}-{n}"));
            n += 1;
        }
        std::fs::rename(pfad, &ziel).map_err(|e| RefusedToServe(format!(
            "the previous key at {} could not be kept ({e}); nothing was replaced",
            pfad.display())))?;
        behalten = Some(ziel.display().to_string());
    }
    fresh.put_in_place()?;
    laden.remember_key(&gefunden)
        .map_err(|e| RefusedToServe(format!("the store cannot be written ({e})")))?;
    Ok((gefunden, war, behalten))
}
