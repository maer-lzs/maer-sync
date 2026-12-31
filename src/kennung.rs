// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The static key as a FILE: reading it, laying it down, and the one door the
//! service uses.
//!
//! The rule itself is `identity::decide`, which knows no disk. Here is what it
//! cannot be: a file, its rights, and the record in the store.
//!
//! **A static key that changes silently is none.** So the door writes in
//! exactly two cases, both allowed by the rule before: it makes the first key,
//! and it records one the store has never seen. It never replaces one.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use crate::authorization::{hex, zufall};
use crate::clock;
use crate::identity::{ADOPT, decide, fingerprint, public_of, refused_beside, Standing};
use crate::store::{folder_to_the_disk, new_file, Store};
use crate::wege::{base64, base64_lesen};

pub const KEY_NAME: &str = "identity.key";
pub const KEY_MODE: u32 = 0o600;

/// The service refuses to serve, and says why.
#[derive(Debug)]
pub struct RefusedToServe(pub String);

/// The private key from its file, or nothing when there is none.
///
/// A file that IS there and does not read as a key is **not** absence. Absent
/// means that this service is new; a damaged file means that somebody has a key
/// and it is not this one, and beginning anew would throw the real one away.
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
    lay_beside(path, private)?.take_its_place()?;
    settle(path).map_err(RefusedToServe)
}

/// The last step, when a key has its place: whatever fails here, it lies there.
fn settle(place: &Path) -> Result<(), String> {
    folder_to_the_disk(place).map_err(|e| format!(
        "the key lies at {}, but its folder could not be put to the disk ({e}); \
after a power cut the place may be as it was before", place.display()))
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
    fn take_its_place(self) -> Result<(), RefusedToServe> {
        std::fs::rename(&self.file, self.place)
            .map_err(|e| RefusedToServe(format!("{} cannot be written ({e})", self.place.display())))
    }
}

impl Drop for Beside<'_> {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.file); }
}

/// Said, and not refused over: a mount or an unpacked archive can hand the file
/// over like that without anybody's fault.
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

/// What to do about the key at this place. A refusal looks beside it first:
/// the expected key may lie there under the name `make_new` keeps one by.
pub fn standing(found: Option<&str>, remembered: Option<&str>, place: &Path) -> Standing {
    let mut said = decide(found, remembered);
    if let (false, Some(r)) = (said.may_serve, remembered) {
        if let Some(kept) = kept_beside(place, r) {
            said.reason = refused_beside(found, r, &kept, &place.display().to_string());
        }
    }
    said
}

/// The name of the kept key with this fingerprint. One that cannot be read is
/// said and passed over: it may be the one that is missing.
fn kept_beside(place: &Path, fingerprint_of: &str) -> Option<String> {
    let folder = place.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let begin = format!("{}.was-", file_name(place));
    let mut names: Vec<String> = std::fs::read_dir(folder).ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with(&begin)).collect();
    names.sort();
    names.into_iter().find(|n| read_key(&folder.join(n))
        .unwrap_or_else(|e| { eprintln!("a key kept from before is passed over: {}", e.0); None })
        .is_some_and(|k| fingerprint(&public_of(&k)).is_ok_and(|f| f == fingerprint_of)))
}

fn file_name(place: &Path) -> &str { place.file_name().and_then(|n| n.to_str()).unwrap_or(KEY_NAME) }

/// One at a time: whoever changes who this service is holds the store until the
/// file and the memory of the store say the same.
fn alone<T>(laden: &mut Store, work: impl FnOnce(&mut Store) -> Result<T, RefusedToServe>) -> Result<T, RefusedToServe> {
    let failed = |e| RefusedToServe(format!("the store cannot be written ({e})"));
    laden.db.execute_batch("BEGIN IMMEDIATE").map_err(failed)?;
    let done = work(laden).and_then(|v| laden.db.execute_batch("COMMIT").map(|()| v).map_err(failed));
    if done.is_err() { let _ = laden.db.execute_batch("ROLLBACK"); }
    done
}

/// The key this service answers with, or a refusal.
pub fn open_identity(laden: &mut Store, pfad: &Path) -> Result<([u8; 32], String), RefusedToServe> {
    alone(laden, |laden| identity_of(laden, pfad))
}

fn identity_of(laden: &mut Store, pfad: &Path)
    -> Result<([u8; 32], String), RefusedToServe>
{
    let privat = read_key(pfad)?;
    let gefunden = privat.map(|p| fingerprint(&public_of(&p)))
        .transpose()
        .map_err(RefusedToServe)?;
    let gemerkt = laden.remembered_key()
        .map_err(|e| RefusedToServe(format!("the store cannot be read ({e})")))?;

    let urteil = standing(gefunden.as_deref(), gemerkt.as_deref(), pfad);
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
        (privat.expect("every other case has a key"),
         gefunden.expect("every other case has a fingerprint"))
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


/// Say that the key lying here is the right one from now on.
///
/// For an operator who WANTS the change, after moving the service or bringing it
/// back on a host with a key of its own. It records and never makes one: an
/// `adopt` that made a key would be the silent replacement this file stands
/// against.
pub fn adopt(laden: &mut Store, pfad: &Path) -> Result<(String, Option<String>), RefusedToServe> {
    alone(laden, |laden| take_over(laden, pfad))
}

fn take_over(laden: &mut Store, pfad: &Path) -> Result<(String, Option<String>), RefusedToServe> {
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

/// A new identity: what was there before it, and where the old key file is kept.
#[derive(Debug)]
pub struct NewIdentity {
    pub fingerprint: String,
    pub before: Option<String>,
    pub kept: Option<String>,
    /// Set when the change stands and only the folder of the key could not be put
    /// to the disk.
    pub unsettled: Option<String>,
}

/// Make a new identity, on purpose.
///
/// **The old key file is KEPT** as a copy with a date in its name: a slip can
/// then be taken back. A name that is taken is counted up. The old key stays at
/// its place until the new one takes it, so there is always one.
///
/// **From then on the change goes to its end.** The store is told about the new
/// key also when the folder could not be put to the disk: a key and a store that
/// do not fit start no service.
pub fn make_new(laden: &mut Store, pfad: &Path) -> Result<NewIdentity, RefusedToServe> {
    let mut placed = None;
    alone(laden, |laden| new_identity(laden, pfad, &mut placed)).map_err(|e| match placed {
        None => e,
        Some(Placed { new, kept, recorded, unsettled }) => {
            let lies = format!("{}; the new key {new} already lies at {}", e.0, pfad.display());
            let kept = kept.map(|k| format!("The previous one was kept at {k}. ")).unwrap_or_default();
            let on = if recorded {
                format!(", so the key and the store do not fit together. {kept}\
Once the store can be written, run `{ADOPT}` to go on with the new key.")
            } else {
                format!(". {kept}This store has never recorded a key: once it can be written, the next start records it.")
            };
            RefusedToServe(format!("{lies}{on}{}", unsettled.map(|u| format!(" Also, {u}.")).unwrap_or_default()))
        }
    })
}

/// The new key has its place, and what an answer needs when a later step fails.
struct Placed {
    new: String,
    /// Where the old file is kept.
    kept: Option<String>,
    /// Whether the store expects another key: only then it does not fit the new one.
    recorded: bool,
    /// The folder of the key could not be put to the disk.
    unsettled: Option<String>,
}

/// `placed` is set as soon as the new key has its place.
fn new_identity(laden: &mut Store, pfad: &Path, placed: &mut Option<Placed>)
    -> Result<NewIdentity, RefusedToServe>
{
    let war = laden.remembered_key()
        .map_err(|e| RefusedToServe(format!("the store cannot be read ({e})")))?;
    let mut neu = [0u8; 32];
    neu.copy_from_slice(&zufall(32).map_err(RefusedToServe)?);
    let gefunden = fingerprint(&public_of(&neu)).map_err(RefusedToServe)?;
    // Both are on the disk before the new one takes the place.
    let fresh = lay_beside(pfad, &neu)?;
    let mut behalten = None;
    if pfad.try_exists().map_err(|e| RefusedToServe(format!(
        "whether there is a key file at {} cannot be told ({e})", pfad.display())))? {
        let failed = |e: std::io::Error| RefusedToServe(format!(
            "the previous key at {} could not be kept ({e}); nothing was replaced", pfad.display()));
        let old = std::fs::read(pfad).map_err(failed)?;
        let name = pfad.with_file_name(format!("{}.was-{}", file_name(pfad), clock::mark()));
        let (ziel, mut file) = new_file(&name.display().to_string(), "").map_err(failed)?;
        file.write_all(&old).and_then(|()| file.sync_all()).map_err(|e| {
            let _ = std::fs::remove_file(&ziel);
            failed(e)
        })?;
        behalten = Some(ziel);
    }
    fresh.take_its_place()?;
    let unsettled = settle(pfad).err();
    *placed = Some(Placed { new: gefunden.clone(), kept: behalten.clone(), recorded: war.is_some(), unsettled: unsettled.clone() });
    laden.remember_key(&gefunden)
        .map_err(|e| RefusedToServe(format!("the store cannot be written ({e})")))?;
    Ok(NewIdentity { fingerprint: gefunden, before: war, kept: behalten, unsettled })
}
