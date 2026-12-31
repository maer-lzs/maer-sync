// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The store: one SQLite file.
//!
//! The tables, their columns and the file are those of the first version of the
//! service, so a store that is there goes on without being moved.
//!
//! - **The version number of a document IS its tag.** It is unique and in order
//!   for each document already; a hash beside it would be a second truth to keep
//!   in step.
//! - **Reading and writing of one write are ONE step** (`BEGIN IMMEDIATE`).
//!   Otherwise two devices could overwrite each other between the comparison and
//!   the write.

use rusqlite::{params, Connection, OptionalExtension};

use crate::authorization::{caller_for, Caller};
use crate::formats::serve_verdict;
use crate::signin::{Check, Checked, NewPassword, Offer, Row};
use crate::versions::rotate;
use crate::writes::{decide, Write, WriteDecision};

/// The form of THESE tables. It rises when the tables change, never when the
/// format of a document does: two numbers with two purposes.
pub const SCHEMA: i64 = 3;

/// The name under which the secret behind the made-up salts stands.
pub const SALZ_ROW: &str = "salt_secret";

/// The reason a withdrawn token carries, word for word as in the contract
/// (`X-Maer-Refusal`).
pub const GRUND_PASSWORT_GEWECHSELT: &str = "password-changed";

/// How `devices` names a device that did not sign in but took a token of its own.
pub const OWN_TOKEN: &str = "own-token";

/// What a device hears that asks whether its token is its own.
#[derive(Debug)]
pub enum OwnToken {
    /// The token does not hold.
    Nobody,
    Own,
    /// It was issued to another device; this one is new, and the other holds on.
    New(String),
}

/// What a sign-in comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Anmeldung {
    /// A new token for this device.
    Zeichen(String),
    /// Wrong, unknown, or a form this account does not take any more: ONE answer
    /// for all of them.
    Abgewiesen,
    /// The password is right, but the operator set it: it is only good for a
    /// change, and no token comes of it.
    NurWechsel,
}

/// What `/v1/salt` says about a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Salz {
    pub salt: Vec<u8>,
    pub rounds: u64,
    pub form: &'static str,
}

/// What is known of an account besides its secret.
#[derive(Debug, Clone)]
pub struct Konto {
    pub form: String,
    pub betreiber: bool,
    pub umgezogen: Option<f64>,
}

/// The name under which the fingerprint of the static key stands.
pub const KEY_ROW: &str = "static_key";

/// The name under which the floor of the versions stands: every version that is
/// given is above it. A store without one has the floor 0.
pub const FLOOR_ROW: &str = "version_floor";

/// The name under which a copy says that it is one. The store it was made of
/// goes on, and gives versions this one knows nothing of. So the first write to
/// it, whoever has it open, raises the floor by a leap and takes this away.
pub const COPY_ROW: &str = "is_a_copy";

/// The last version there is: the largest whole number that every reader of
/// JSON takes for itself. After it a write is refused.
pub const LAST_VERSION: i64 = (1 << 53) - 1;

/// The least a leap raises the floor by; as much again is drawn on top.
///
/// Nobody writes a document this often between a backup and its return: at a
/// thousand writes a second it takes 34 years. The part that is drawn keeps two
/// returns of the same backup apart: they meet in a version of a document when
/// they lie closer than it was written, after a million writes twice in a
/// million. And the numbers carry 2^53 / 2^41 = 4096 leaps at the least.
pub const LEAP: i64 = 1 << 40;

/// How many versions of a document survive.
pub const DEFAULT_KEEP: i64 = 10;

#[derive(Debug)]
pub enum StoreError {
    /// The store was written by a newer service. One that was rolled back stops
    /// here instead of migrating backwards.
    AheadOfService(String),
    Sql(rusqlite::Error),
    Gate(String),
    /// The store refuses, and says why. An answer and no fault.
    Refused(String),
    /// A copy has its name, and its folder could not be put to the disk.
    Unsettled(String),
}

impl StoreError {
    /// Somebody else held the store for longer than this step waits. Nothing was
    /// changed, and the same step may go through a moment later.
    pub fn is_busy(&self) -> bool {
        use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked};
        matches!(self, StoreError::Sql(e) if matches!(e.sqlite_error_code(), Some(DatabaseBusy | DatabaseLocked)))
    }
}

/// The sentence SQLite itself writes, without Rust's names for its types.
impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Sql(e) => e.fmt(f),
            StoreError::AheadOfService(s) | StoreError::Gate(s) | StoreError::Refused(s) | StoreError::Unsettled(s) => s.fmt(f),
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self { StoreError::Sql(e) }
}

pub struct Store {
    pub db: Connection,
    pub keep: i64,
    pub shrink_floor: Option<f64>,
    /// The decoy, made once and kept. See `decoy`.
    attrappe: Option<String>,
    /// The secret behind the made-up salts, read once and kept.
    salzgeheimnis: Option<Vec<u8>>,
}

/// How long opening a store waits for somebody who is just making it: as long as
/// SQLite waits at every other step.
pub const LOG_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Let the store keep its log beside it. While somebody else opens the same new
/// file, SQLite refuses this step at once instead of waiting as everywhere else,
/// so it is asked again after every `pause` until `wait` is over.
fn with_a_log(db: &Connection, wait: std::time::Duration, pause: &mut dyn FnMut()) -> Result<(), StoreError> {
    use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked};
    let end = std::time::Instant::now() + wait;
    loop {
        match db.pragma_update(None, "journal_mode", "WAL") {
            Err(e) if matches!(e.sqlite_error_code(), Some(DatabaseBusy | DatabaseLocked)) => {
                if std::time::Instant::now() >= end {
                    return Err(StoreError::Refused("somebody else keeps the file locked".into()));
                }
                pause();
            }
            done => return Ok(done?),
        }
    }
}

fn a_moment() { std::thread::sleep(std::time::Duration::from_millis(10)); }

/// A copy of the store that waits beside its target. See `Store::copy_beside`.
pub struct CopyBeside {
    beside: String,
    target: String,
    /// How a file gets a second name, which fails when that name is taken. A
    /// field for witnesses: some file systems cannot do it.
    pub link: fn(&str, &str) -> std::io::Result<()>,
}

impl CopyBeside {
    pub fn path(&self) -> &str { &self.beside }

    /// Take the place of what lies at the target, in one step: until then the old
    /// file is whole. For a copy that came back fitting, over the backup before it,
    /// and for nothing else: the name comes from the operator, and beside the store
    /// lies the key of the service, which is in no backup.
    ///
    /// The bytes are on the disk before the name: a name that survives a power
    /// cut its content did not survive would trade a good backup for an empty one.
    pub fn put_in_place(self) -> Result<(), StoreError> {
        let failed = |why: String| StoreError::Refused(format!("unable to put the copy in place: {why}"));
        let stays = |why: &str| failed(format!("{} {why} and stays as it is; name another file", self.target));
        match gives_way(&self.target) {
            Ok(true) => {
                self.to_the_disk().and_then(|()| std::fs::rename(&self.beside, &self.target))
                    .map_err(|e| failed(e.to_string()))?;
                self.settle()
            }
            Ok(false) => Err(stays("is neither a database nor empty")),
            Err(e) => Err(stays(&format!("cannot be read ({e})"))),
        }
    }

    /// The same, but never over anything. False when something lies there: then
    /// nothing was changed, and the copy is gone.
    pub fn put_where_nothing_lies(self) -> Result<bool, StoreError> {
        match self.to_the_disk().and_then(|()| self.name_it(&self.target)) {
            Ok(()) => self.settle().map(|()| true),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(no_second_name(&e)),
        }
    }

    /// Never over anything either: a name that is taken is counted up. Gives back
    /// the name it got, also when only what comes after it fails.
    pub fn put_at_a_new_name(self) -> Result<String, StoreError> {
        self.to_the_disk().map_err(|e| no_second_name(&e))?;
        let (name, ()) = free_name(&self.target, ".sqlite", |name| self.name_it(name)).map_err(|e| no_second_name(&e))?;
        self.folder_to_the_disk().map_err(|e| {
            backup_stays(&name, format!("the folder of the backup could not be put to the disk ({e})"))
        })?;
        Ok(name)
    }

    /// The last step, when the copy has its name: whatever fails here, it lies there.
    fn settle(&self) -> Result<(), StoreError> {
        self.folder_to_the_disk().map_err(|e| StoreError::Unsettled(format!(
            "the copy lies whole at {}, but its folder could not be put to the disk ({e}); \
after a power cut it may be gone", self.target)))
    }

    fn folder_to_the_disk(&self) -> std::io::Result<()> { folder_to_the_disk(self.target.as_ref()) }

    fn to_the_disk(&self) -> std::io::Result<()> { std::fs::File::open(&self.beside)?.sync_all() }

    /// A second name for the same file, then the first one goes. A rename would
    /// replace what lies there, and looking before it would only make that rare.
    /// With its name the copy is there, also when the working name stays.
    fn name_it(&self, name: &str) -> std::io::Result<()> {
        (self.link)(&self.beside, name)?;
        let _ = std::fs::remove_file(&self.beside);
        Ok(())
    }
}

/// Put the folder of a file to the disk: only then a new name in it survives a
/// power cut.
pub(crate) fn folder_to_the_disk(file: &std::path::Path) -> std::io::Result<()> {
    let folder = file.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    std::fs::File::open(folder)?.sync_all()
}

/// Whether a backup may take this place: nothing lies there, an empty file, or
/// one that begins as every SQLite database does. Only the beginning is read: a
/// backup that broke further on must not hold up every one after it.
fn gives_way(path: &str) -> std::io::Result<bool> {
    use std::io::{ErrorKind, Read};
    let there = match std::fs::metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(true),
        there => there?,
    };
    // Opening a pipe would wait for somebody who writes to it.
    if !there.is_file() { return Ok(false); }
    if there.len() == 0 { return Ok(true); }
    let mut begins = [0; 16];
    match std::fs::File::open(path)?.read_exact(&mut begins) {
        Ok(()) => Ok(&begins == b"SQLite format 3\0"),
        Err(e) if e.kind() == ErrorKind::UnexpectedEof => Ok(false),
        Err(e) => Err(e),
    }
}

/// There is no way around it on purpose: every other step could take the place
/// of another backup.
fn no_second_name(e: &std::io::Error) -> StoreError {
    use std::io::ErrorKind::{PermissionDenied, Unsupported};
    if !matches!(e.kind(), PermissionDenied | Unsupported) {
        return StoreError::Refused(format!("the copy could not be put at its name ({e})"));
    }
    StoreError::Refused(format!("the copy could not be given its name with a hard link, the one step that never \
replaces another file; does the file system know hard links? ({e})"))
}

/// What failed after a backup got its name, and where that backup is. It is not
/// taken away: after an end that failed it is the sure way back.
fn backup_stays(backup: &str, why: impl std::fmt::Display) -> StoreError {
    StoreError::Refused(format!("{why}; the backup made before it stays at {backup}"))
}

/// Make a file nobody has yet, readable for its owner alone: `path`, or with
/// `-2`, `-3` and so on before `end`.
pub fn new_file(path: &str, end: &str) -> std::io::Result<(String, std::fs::File)> {
    use std::os::unix::fs::OpenOptionsExt;
    free_name(path, end, |name| std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(name))
}

/// The first name that is free. Taking it is what tells whether it is; looking
/// first would let two find the same one.
fn free_name<T>(path: &str, end: &str, take: impl Fn(&str) -> std::io::Result<T>) -> std::io::Result<(String, T)> {
    let (stem, end) = path.strip_suffix(end).map_or((path, ""), |s| (s, end));
    let mut name = path.to_string();
    let mut n = 2;
    loop {
        match take(&name) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => name = format!("{stem}-{n}{end}"),
            taken => return taken.map(|t| (name, t)),
        }
        n += 1;
    }
}

impl Drop for CopyBeside {
    fn drop(&mut self) {
        // Once the copy has its name there is nothing left here.
        let _ = std::fs::remove_file(&self.beside);
    }
}

/// Where a backup or a removal stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// The documents are counted, the copy is not made yet.
    Counted,
    /// The copy is made and rehearsed. It has no place yet, and nothing is
    /// removed.
    BackedUp,
    /// All of the account is compared with the copy, and nobody was held up. The
    /// removal has not got its turn yet.
    Compared,
    /// The backup has its name. What it guards against has not happened yet.
    Placed,
}

/// What a removal took away, and where it lies now.
pub struct Removed {
    pub accounts: usize,
    pub documents: usize,
    pub backup: String,
}

/// Whose documents a command is about: all of an account, one kind of them, or one
/// scope of a kind. The empty scope is a scope like any other.
pub struct Of<'a> {
    pub owner: &'a str,
    pub kind: Option<&'a str>,
    pub scope: Option<&'a str>,
}

/// What became of the older versions.
pub struct Forgotten {
    pub versions: usize,
    /// Older ones that are still there: they were written after the backup was
    /// made, and it does not hold them.
    pub left: usize,
    pub backup: String,
}

/// Whether both stores hold the same under this name: the account, every kept
/// version of every document to the last byte, the tokens with the reasons they
/// were withdrawn for, and the sign-ins. One row at a time, so a large account
/// does not stand in memory.
///
/// Without the `bodies` it is quick, however large the account: of a document it
/// takes the name, the version and the length, which SQLite tells without
/// reading the body. A version is laid down once and never written over, so
/// after a comparison of everything this finds what was written since.
fn same_under(live: &Connection, copy: &Connection, owner: &str, bodies: bool) -> Result<bool, StoreError> {
    let documents = if bodies { "*" } else { "owner, kind, scope, version, length(body)" };
    for (table, columns) in [("accounts", "*"), ("documents", documents), ("tokens", "*"), ("sign_ins", "*")] {
        // The first columns are the ones that tell the rows apart.
        let all = format!("SELECT {columns} FROM {table} WHERE owner=?1 ORDER BY 1, 2, 3, 4");
        let (mut live, mut copy) = (live.prepare(&all)?, copy.prepare(&all)?);
        let columns = live.column_count();
        if copy.column_count() != columns { return Ok(false); }
        let (mut live, mut copy) = (live.query([owner])?, copy.query([owner])?);
        loop {
            match (live.next()?, copy.next()?) {
                (None, None) => break,
                (Some(a), Some(b)) => for i in 0..columns {
                    if a.get_ref(i)? != b.get_ref(i)? { return Ok(false); }
                },
                _ => return Ok(false),
            }
        }
    }
    Ok(true)
}

/// Which rows of `documents` an `Of` means: owner, kind and scope as 1, 2 and 3.
const ASKED: &str = "owner=?1 AND (?2 IS NULL OR kind=?2) AND (?3 IS NULL OR scope=?3)";

/// The versions both hold to the last byte, one row at a time.
fn held_versions(live: &Connection, copy: &Connection, of: &Of) -> Result<Vec<(String, String, i64)>, StoreError> {
    let mut there = live.prepare("SELECT body, format, written_at FROM documents WHERE owner=?1 AND kind=?2 AND scope=?3 AND version=?4")?;
    let mut all = copy.prepare(&format!("SELECT body, format, written_at, kind, scope, version FROM documents WHERE {ASKED}"))?;
    let mut all = all.query(params![of.owner, of.kind, of.scope])?;
    let mut same = vec![];
    while let Some(held) = all.next()? {
        let name: (String, String, i64) = (held.get(3)?, held.get(4)?, held.get(5)?);
        let mut row = there.query(params![of.owner, name.0, name.1, name.2])?;
        let Some(row) = row.next()? else { continue };
        let mut equal = true;
        for i in 0..3 { equal &= row.get_ref(i)? == held.get_ref(i)?; }
        if equal { same.push(name); }
    }
    Ok(same)
}

fn no_version_left() -> StoreError {
    StoreError::Refused("there is no version left to give in this store".into())
}

/// The newest state of a document.
pub struct Held {
    pub body: Vec<u8>,
    pub format: i64,
    pub etag: String,
}

impl Store {
    pub fn open(path: &str, keep: i64, shrink_floor: Option<f64>) -> Result<Self, StoreError> {
        Self::over(Connection::open(path)?, keep, shrink_floor, LOG_WAIT, &mut a_moment)
    }

    /// A store that is already there. A path that holds none is refused, and
    /// nothing is made: a command would otherwise work on an empty store that it
    /// has just laid down itself.
    ///
    /// The sentence comes from the look at the path; that nothing is made
    /// comes from the flags, also when the file goes away in between.
    pub fn open_existing(path: &str, keep: i64, shrink_floor: Option<f64>)
        -> Result<Self, StoreError>
    {
        if !std::path::Path::new(path).is_file() {
            return Err(StoreError::Refused(format!("there is no store at {path}")));
        }
        let flags = rusqlite::OpenFlags::default() & !rusqlite::OpenFlags::SQLITE_OPEN_CREATE;
        Self::over(Connection::open_with_flags(path, flags)?, keep, shrink_floor, LOG_WAIT, &mut a_moment)
    }

    /// A store for a question: nothing in the file changes, whatever form it has.
    ///
    /// To raise its form is up to the service. A command that only asks and
    /// comes from a newer build would otherwise keep the older service, which
    /// may be running, from opening its store again.
    ///
    /// SQLite may leave its two empty working files beside a store nobody has
    /// open; the next service takes them away.
    pub fn open_reading(path: &str) -> Result<Self, StoreError> {
        use rusqlite::OpenFlags;
        if !std::path::Path::new(path).is_file() {
            return Err(StoreError::Refused(format!("there is no store at {path}")));
        }
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        let has = |table: &str| db.query_row("SELECT count(*) FROM main.sqlite_master WHERE type='table' AND name=?1",
                                             [table], |r| r.get::<_, i64>(0)).map(|n| n > 0);
        if !has("meta")? { return Err(StoreError::Refused(format!("the file at {path} holds no store"))); }
        let found = Self::form_of(&db)?;
        let verdict = serve_verdict(found, Some(SCHEMA)).map_err(StoreError::Gate)?;
        if !verdict.accepted { return Err(StoreError::AheadOfService(verdict.reason)); }
        // What an older form does not have stands beside it for this connection
        // alone, with the values the service would add.
        if !has("sign_ins")? {
            let accounts = if has("accounts")? { "main.accounts" } else { "(SELECT '' AS owner WHERE 0)" };
            db.execute_batch(&format!(
                "CREATE TEMP VIEW accounts AS SELECT owner, 'secret' AS form, 0 AS operator, NULL AS moved_at FROM {accounts};
                 CREATE TEMP TABLE sign_ins (owner TEXT, device TEXT, form TEXT, at REAL);"))?;
        }
        Ok(Self { db, keep: DEFAULT_KEEP, shrink_floor: None, attrappe: None, salzgeheimnis: None })
    }

    /// The form a store says it has, or nothing.
    fn form_of(db: &Connection) -> Result<Option<i64>, StoreError> {
        Ok(db.query_row("SELECT value FROM meta WHERE key='schema'", [], |r| {
            let s: String = r.get(0)?;
            Ok(s.parse::<i64>().unwrap_or(0))
        }).optional()?)
    }

    /// A store over a connection that is open. The wait for the log and what
    /// happens in each pause of it are handed in, so a witness needs no clock.
    pub fn over(db: Connection, keep: i64, shrink_floor: Option<f64>,
                wait: std::time::Duration, pause: &mut dyn FnMut()) -> Result<Self, StoreError>
    {
        with_a_log(&db, wait, pause)?;
        db.pragma_update(None, "foreign_keys", "ON")?;
        // What is deleted is overwritten, or a document that was dropped would
        // stand in the file until its page is used again. The log beside it
        // keeps older pages until it begins anew after a checkpoint; then it is
        // cut to what it holds.
        db.pragma_update(None, "secure_delete", "ON")?;
        db.pragma_update(None, "journal_size_limit", 0)?;
        let s = Self { db, keep, shrink_floor, attrappe: None, salzgeheimnis: None };
        s.lay_out()?;
        Ok(s)
    }

    /// A new store or an older one is laid out by one at a time, and in one step.
    fn lay_out(&self) -> Result<(), StoreError> {
        if Self::form_of(&self.db).is_ok_and(|f| f == Some(SCHEMA)) {
            return self.lay_out_what_is_missing();
        }
        self.db.execute_batch("BEGIN IMMEDIATE")?;
        let done = self.lay_out_what_is_missing().and_then(|()| Ok(self.db.execute_batch("COMMIT")?));
        if done.is_err() { let _ = self.db.execute_batch("ROLLBACK"); }
        done
    }

    fn lay_out_what_is_missing(&self) -> Result<(), StoreError> {
        self.db.execute_batch(
            "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT)")?;
        let found = Self::form_of(&self.db)?;
        let verdict = serve_verdict(found, Some(SCHEMA)).map_err(StoreError::Gate)?;
        if !verdict.accepted {
            return Err(StoreError::AheadOfService(verdict.reason));
        }

        // These tables are never written differently, or the same file would be two.
        // What came later is added by `ein_geheimnis_auslegen`.
        self.db.execute_batch(
            "CREATE TABLE IF NOT EXISTS documents (
                owner      TEXT    NOT NULL,
                kind       TEXT    NOT NULL,
                scope      TEXT    NOT NULL DEFAULT '',
                version    INTEGER NOT NULL,
                body       BLOB    NOT NULL,
                format     INTEGER NOT NULL,
                written_at REAL    NOT NULL,
                PRIMARY KEY (owner, kind, scope, version)
            );
            CREATE TABLE IF NOT EXISTS accounts (
                owner  TEXT PRIMARY KEY,
                secret TEXT NOT NULL,
                made_at REAL NOT NULL
            );
            CREATE TABLE IF NOT EXISTS tokens (
                digest  TEXT PRIMARY KEY,
                owner   TEXT NOT NULL,
                device  TEXT NOT NULL DEFAULT '',
                made_at REAL NOT NULL,
                FOREIGN KEY (owner) REFERENCES accounts(owner) ON DELETE CASCADE
            );")?;
        self.ein_geheimnis_auslegen()?;

        match found {
            None => {
                self.db.execute("INSERT INTO meta (key, value) VALUES ('schema', ?1)",
                                params![SCHEMA.to_string()])?;
            }
            Some(f) if f < SCHEMA => {
                // The tables above are made when they are missing, so an older store lies
                // here in the new form already. Writing the number down is what lets a service
                // that is rolled back notice it.
                self.db.execute("UPDATE meta SET value=?1 WHERE key='schema'",
                                params![SCHEMA.to_string()])?;
            }
            Some(_) => {}
        }
        Ok(())
    }

    /// Schema 3: what version 6 holds besides.
    ///
    /// **Added, not laid down anew.** A store that is there gains columns: nothing
    /// is copied or renamed, so nothing can stop halfway. A column is only added
    /// when it is missing, so this may run at every opening.
    ///
    /// - `accounts.form`: `secret` (the service knows the password: version 5, or
    ///   set by the operator) or `proof` (moved).
    /// - `accounts.salt`, `accounts.rounds`: what the devices stretch with. Only for
    ///   `proof`.
    /// - `accounts.operator`: 1 when the operator set the password.
    /// - `accounts.moved_at`: when the account moved.
    /// - `tokens.withdrawn`: the reason a token was withdrawn for, or empty. The row
    ///   stays, so the 401 can say its reason.
    /// - `sign_ins`: for every account and device the form of its last sign-in. See
    ///   `befehl_devices`.
    fn ein_geheimnis_auslegen(&self) -> Result<(), StoreError> {
        let spalten = |tabelle: &str| -> Result<Vec<String>, StoreError> {
            let mut s = self.db.prepare(&format!("PRAGMA table_info({tabelle})"))?;
            let namen = s.query_map([], |r| r.get::<_, String>(1))?;
            Ok(namen.collect::<Result<Vec<_>, _>>()?)
        };
        let konten = spalten("accounts")?;
        for (name, art) in [
            ("form", "TEXT NOT NULL DEFAULT 'secret'"),
            ("salt", "TEXT"),
            ("rounds", "INTEGER"),
            ("operator", "INTEGER NOT NULL DEFAULT 0"),
            ("moved_at", "REAL"),
        ] {
            if !konten.iter().any(|s| s == name) {
                self.db.execute_batch(&format!("ALTER TABLE accounts ADD COLUMN {name} {art}"))?;
            }
        }
        if !spalten("tokens")?.iter().any(|s| s == "withdrawn") {
            self.db.execute_batch("ALTER TABLE tokens ADD COLUMN withdrawn TEXT")?;
        }
        self.db.execute_batch(
            "CREATE TABLE IF NOT EXISTS sign_ins (
                owner  TEXT NOT NULL,
                device TEXT NOT NULL DEFAULT '',
                form   TEXT NOT NULL,
                at     REAL NOT NULL,
                PRIMARY KEY (owner, device),
                FOREIGN KEY (owner) REFERENCES accounts(owner) ON DELETE CASCADE
            );")?;
        Ok(())
    }

    /// The newest state, or nothing.
    pub fn current(&self, owner: &str, kind: &str, scope: &str) -> Result<Option<Held>, StoreError> {
        let held = self.db.query_row(
            "SELECT body, format, version FROM documents \
             WHERE owner=?1 AND kind=?2 AND scope=?3 ORDER BY version DESC LIMIT 1",
            params![owner, kind, scope],
            |r| Ok(Held { body: r.get(0)?, format: r.get(1)?, etag: r.get::<_, i64>(2)?.to_string() }),
        ).optional()?;
        Ok(held)
    }

    /// Every version that is kept, the oldest first.
    pub fn versions(&self, owner: &str, kind: &str, scope: &str) -> Result<Vec<i64>, StoreError> {
        let mut s = self.db.prepare(
            "SELECT version FROM documents WHERE owner=?1 AND kind=?2 AND scope=?3 \
             ORDER BY version ASC")?;
        let rows = s.query_map(params![owner, kind, scope], |r| r.get(0))?;
        Ok(rows.collect::<Result<Vec<i64>, _>>()?)
    }

    /// Every scope that holds a document of this kind: name, tag, format. Never a
    /// body.
    pub fn scopes(&self, owner: &str, kind: &str) -> Result<Vec<(String, String, i64)>, StoreError> {
        let mut s = self.db.prepare(
            "SELECT scope, version, format FROM documents AS d \
             WHERE owner=?1 AND kind=?2 AND version = ( \
               SELECT MAX(version) FROM documents \
               WHERE owner=d.owner AND kind=d.kind AND scope=d.scope) \
             ORDER BY scope")?;
        let rows = s.query_map(params![owner, kind], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?.to_string(), r.get::<_, i64>(2)?))
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Writes when the gates allow it. Gives the verdict and, when something was
    /// written, the new tag.
    ///
    /// Everything happens under `BEGIN IMMEDIATE`: what the verdict is reached on
    /// and the insert after it are ONE step.
    pub fn write(
        &mut self,
        owner: &str,
        kind: &str,
        body: &[u8],
        writer_format: i64,
        scope: &str,
        if_match: Option<&str>,
        declared_shrink: bool,
    ) -> Result<(WriteDecision, Option<String>), StoreError> {
        Ok(self.write_checked(owner, kind, body, writer_format, scope, if_match, declared_shrink, None)?
            .expect("no token was asked about"))
    }

    /// The same for a device, or nothing when its token does not hold any more.
    ///
    /// The token is asked in the step that writes. An account that was removed
    /// since the request began, or that got a new password, is not written to:
    /// the document would lie under a name nobody has, and whoever gets that name
    /// next would find it.
    #[allow(clippy::too_many_arguments)]
    pub fn write_with_token(
        &mut self,
        digest: &str,
        owner: &str,
        kind: &str,
        body: &[u8],
        writer_format: i64,
        scope: &str,
        if_match: Option<&str>,
        declared_shrink: bool,
    ) -> Result<Option<(WriteDecision, Option<String>)>, StoreError> {
        self.write_checked(owner, kind, body, writer_format, scope, if_match, declared_shrink, Some(digest))
    }

    #[allow(clippy::too_many_arguments)]
    fn write_checked(
        &mut self,
        owner: &str,
        kind: &str,
        body: &[u8],
        writer_format: i64,
        scope: &str,
        if_match: Option<&str>,
        declared_shrink: bool,
        digest: Option<&str>,
    ) -> Result<Option<(WriteDecision, Option<String>)>, StoreError> {
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(digest) = digest {
            if Self::holder(&tx, digest)?.as_deref() != Some(owner) {
                tx.rollback()?;
                return Ok(None);
            }
        }

        let held = tx.query_row(
            "SELECT body, format, version FROM documents \
             WHERE owner=?1 AND kind=?2 AND scope=?3 ORDER BY version DESC LIMIT 1",
            params![owner, kind, scope],
            |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
        ).optional()?;

        let (stored_bytes, stored_format, stored) = match &held {
            Some((b, f, v)) => (Some(b.len() as i64), Some(*f), Some(*v)),
            None => (None, None, None),
        };
        let stored_etag = stored.map(|v| v.to_string());

        let w = Write {
            stored_bytes,
            stored_format,
            stored_etag: stored_etag.as_deref(),
            incoming_bytes: body.len() as i64,
            writer_format: Some(writer_format),
            if_match,
            declared_shrink,
            shrink_floor: self.shrink_floor.unwrap_or(crate::admission::DEFAULT_SHRINK_FLOOR),
        };
        let decision = decide(&w).map_err(StoreError::Gate)?;
        if !decision.accepted() {
            // No write, so no trace either.
            tx.rollback()?;
            return Ok(Some((decision, None)));
        }

        // In the step that writes: whoever comes next finds the floor raised.
        if Self::remembered(&tx, COPY_ROW)?.is_some() { Self::leap(&tx)?; }
        let version = Self::floor(&tx)?.max(stored.unwrap_or(0));
        if version >= LAST_VERSION { return Err(no_version_left()); }
        let version = version + 1;
        tx.execute(
            "INSERT INTO documents (owner, kind, scope, version, body, format, written_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![owner, kind, scope, version, body, writer_format, crate::clock::seconds()],
        )?;

        let alle: Vec<i64> = {
            let mut s = tx.prepare(
                "SELECT version FROM documents WHERE owner=?1 AND kind=?2 AND scope=?3 \
                 ORDER BY version ASC")?;
            let rows = s.query_map(params![owner, kind, scope], |r| r.get(0))?;
            rows.collect::<Result<Vec<i64>, _>>()?
        };
        let als_text: Vec<String> = alle.iter().map(|v| v.to_string()).collect();
        let (_, dropped) = rotate(&als_text, self.keep).map_err(StoreError::Gate)?;
        for alt in dropped {
            tx.execute(
                "DELETE FROM documents WHERE owner=?1 AND kind=?2 AND scope=?3 AND version=?4",
                params![owner, kind, scope, alt.parse::<i64>().unwrap_or(-1)],
            )?;
        }

        tx.commit()?;
        Ok(Some((decision, Some(version.to_string()))))
    }

    // ------------------------------------------------ The floor of the versions

    fn remembered(db: &Connection, name: &str) -> Result<Option<String>, StoreError> {
        Ok(db.query_row("SELECT value FROM meta WHERE key=?1", [name], |r| r.get(0)).optional()?)
    }

    fn remember(db: &Connection, name: &str, value: &str) -> Result<(), StoreError> {
        db.execute("INSERT INTO meta (key, value) VALUES (?1, ?2) \
                    ON CONFLICT(key) DO UPDATE SET value=excluded.value", [name, value])?;
        Ok(())
    }

    /// Every version that is given is above this one. A floor nobody can read is
    /// no floor 0: that would give away numbers a second time.
    fn floor(db: &Connection) -> Result<i64, StoreError> {
        match Self::remembered(db, FLOOR_ROW)? {
            None => Ok(0),
            Some(s) => s.parse().ok().filter(|f| (0..=LAST_VERSION).contains(f))
                .ok_or_else(|| StoreError::Refused("the floor of the versions cannot be read".into())),
        }
    }

    /// The highest version under this name, or in the whole store. Every document
    /// keeps its newest one, so none above it was given here. A row whose version
    /// is no number does not count.
    fn highest(db: &Connection, owner: Option<&str>) -> Result<i64, StoreError> {
        Ok(db.query_row("SELECT COALESCE(MAX(version), 0) FROM documents \
                         WHERE owner=COALESCE(?1, owner) AND typeof(version)='integer' AND version BETWEEN 0 AND ?2",
                        params![owner, LAST_VERSION], |r| r.get(0))?)
    }

    /// Raise the floor above everything a device may have seen from a store that
    /// went on beside this one. Whoever calls it holds the lock.
    fn leap(db: &Connection) -> Result<(), StoreError> {
        let mut drawn = [0u8; 8];
        drawn.copy_from_slice(&crate::authorization::zufall(8).map_err(StoreError::Refused)?);
        let on_top = i64::from_le_bytes(drawn) & (LEAP - 1);
        let floor = Self::floor(db)?.max(Self::highest(db, None)?) + LEAP + on_top;
        if floor >= LAST_VERSION { return Err(no_version_left()); }
        Self::remember(db, FLOOR_ROW, &floor.to_string())?;
        db.execute("DELETE FROM meta WHERE key=?1", [COPY_ROW])?;
        Ok(())
    }

    /// For a store that was put back from a copy `copy_beside` did not make, and
    /// which therefore does not say that it is one.
    pub fn raise_versions(&mut self) -> Result<(), StoreError> {
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        Self::leap(&tx)?;
        Ok(tx.commit()?)
    }

    // ------------------------------------------------ For the rehearsed return

    /// The length in bytes of every document, by name.
    ///
    /// Sizes and not bodies: holding every body in memory would grow with the
    /// store, and a length is what a store of bytes can honestly vouch for.
    pub fn sizes(&self) -> Result<std::collections::BTreeMap<String, i64>, StoreError> {
        let mut s = self.db.prepare(
            "SELECT owner, kind, scope, version, length(body) FROM documents")?;
        let zeilen = s.query_map([], |r| {
            Ok((format!("{}/{}/{}/{}", r.get::<_, String>(0)?, r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?, r.get::<_, i64>(3)?),
                r.get::<_, i64>(4)?))
        })?;
        let mut aus = std::collections::BTreeMap::new();
        for z in zeilen {
            let (k, v) = z?;
            aus.insert(k, v);
        }
        Ok(aus)
    }

    /// Whether this name leads to the store or a file SQLite keeps beside it,
    /// also over another path, a link or a second name. A name that is not there
    /// yet counts by its folder: the files beside the store come and go.
    fn is_its_own(&self, name: &str) -> bool {
        use std::os::unix::fs::MetadataExt;
        use std::path::{Path, PathBuf};
        let place = |p: &Path| -> Option<PathBuf> {
            let folder = p.parent().filter(|f| !f.as_os_str().is_empty()).unwrap_or(Path::new("."));
            Some(folder.canonicalize().ok()?.join(p.file_name()?))
        };
        let file = |p: &Path| std::fs::metadata(p).ok().map(|m| (m.dev(), m.ino()));
        let (Some(store), name) = (self.db.path(), Path::new(name)) else { return false };
        ["", "-wal", "-shm", "-journal"].iter().any(|end| {
            let own = PathBuf::from(format!("{store}{end}"));
            (file(name).is_some() && file(name) == file(&own)) || (place(name).is_some() && place(name) == place(&own))
        })
    }

    /// A copy of the whole store that is one moment in time, still beside `pfad`.
    /// What lies at `pfad` is not touched until the copy is put there, and a copy
    /// that is dropped without it is gone: whoever rehearses it decides in between.
    ///
    /// Never at a place of the store itself: a copy there would replace the file
    /// a running service writes to, and that service would go on writing where
    /// nobody finds it.
    ///
    /// With `VACUUM INTO`: the copy is also compacted, so the BYTES of the file
    /// differ from those of the store. The rehearsal compares the size of every
    /// DOCUMENT and not the file. The backup interface of SQLite would take another
    /// feature of `rusqlite`.
    pub fn copy_beside(&self, pfad: &str) -> Result<CopyBeside, StoreError> {
        if self.is_its_own(pfad) {
            return Err(StoreError::Refused(format!("{pfad} belongs to the store itself; name another file")));
        }
        // `VACUUM INTO` refuses a target that is there. An operator who backs up to
        // the SAME path every day needs the second day to work as well, so the copy is
        // written beside it and renamed. The old backup stays whole until the new one
        // is. Its name is drawn: the number of this program is the same in two
        // containers, and each would take the working file of the other.
        let drawn = crate::authorization::zufall(8).map_err(StoreError::Refused)?;
        // SQLite reads a name that begins with `file:` as an address and would
        // write somewhere else; from the folder on it is a name.
        let here = if pfad.starts_with("file:") { "./" } else { "" };
        let daneben = format!("{here}{pfad}.im-entstehen-{}", crate::authorization::hex(&drawn));
        // The working file exists before anything is in it, and belongs to this
        // user alone. SQLite takes an empty one. Where it cannot be made, SQLite
        // fails at the same place and says it in its own words.
        use std::os::unix::fs::OpenOptionsExt;
        if let Err(e) = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&daneben) {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                return Err(StoreError::Refused(format!("somebody else is writing a copy at {pfad}")));
            }
        }
        self.db.execute("VACUUM INTO ?1", params![&daneben])
            .map_err(|e| {
                let _ = std::fs::remove_file(&daneben);
                // The operator asked about the TARGET. The working name beside it would lead
                // them to a file that is not there any more.
                StoreError::Refused(e.to_string().replace(&daneben, pfad))
            })?;
        let copy = CopyBeside { beside: daneben, target: pfad.to_string(),
                                link: |file, name| std::fs::hard_link(file, name) };
        // It says that it is a copy before anybody can take it for a store. Its
        // journal stays in memory: a copy that breaks off here is thrown away.
        Connection::open_with_flags(copy.path(), rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)
            .and_then(|db| db.pragma_update(None, "journal_mode", "MEMORY").map(|()| db)).map_err(StoreError::Sql)
            .and_then(|db| Self::remember(&db, COPY_ROW, "1"))
            .map_err(|e| StoreError::Refused(format!("the copy cannot be marked as one: {e}")))?;
        // Whoever may read the store may read its copy, and nobody else.
        if let Some(store) = self.db.path().filter(|p| !p.is_empty()) {
            std::fs::metadata(store).and_then(|m| std::fs::set_permissions(copy.path(), m.permissions()))
                .map_err(|e| StoreError::Refused(format!("the rights of the copy cannot be set: {e}")))?;
        }
        Ok(copy)
    }

    // ------------------------------------------------ The remembered key

    /// The fingerprint this store expects, or nothing.
    pub fn remembered_key(&self) -> Result<Option<String>, StoreError> {
        Self::remembered(&self.db, KEY_ROW)
    }

    /// Record whom this store belongs to. It overwrites; that this does not happen
    /// by accident is up to `identity::decide`.
    pub fn remember_key(&mut self, printed: &str) -> Result<(), StoreError> {
        Self::remember(&self.db, KEY_ROW, printed)
    }

    // ------------------------------------------------ Accounts and tokens

    /// Lay down an account. It never overwrites one: that would silently lock
    /// somebody out of their data.
    pub fn create_account(&mut self, owner: &str, secret: &str) -> Result<(), StoreError> {
        if owner.is_empty() {
            return Err(StoreError::Refused("an account has an owner".into()));
        }
        Self::name_is_free(&self.db, owner)?;
        let salz = crate::authorization::zufall(crate::authorization::SALT_BYTES)
            .map_err(StoreError::Refused)?;
        let form = crate::authorization::hash_secret(secret, &salz).map_err(StoreError::Refused)?;
        // Somebody else may have taken it since the look above.
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        Self::name_is_free(&tx, owner)?;
        tx.execute("INSERT INTO accounts (owner, secret, made_at) VALUES (?1, ?2, ?3)",
                   params![owner, form, crate::clock::seconds()])?;
        Ok(tx.commit()?)
    }

    /// Whether a new account may have this name, or the reason why not. Documents
    /// without an account belong to nobody, and a new account would find them.
    fn name_is_free(db: &Connection, owner: &str) -> Result<(), StoreError> {
        let lies_in = |table: &str| db.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE owner=?1)"), [owner], |r| r.get::<_, bool>(0));
        if lies_in("accounts")? {
            return Err(StoreError::Refused(format!("an account named '{owner}' is already here")));
        }
        if lies_in("documents")? {
            return Err(StoreError::Refused(format!("there is no account named '{owner}', but documents lie under \
that name, and a new account would get them; `account-remove {owner}` drops them after a backup")));
        }
        Ok(())
    }

    /// Whether there is an account of this name, or documents under it.
    pub fn knows(&self, owner: &str) -> Result<bool, StoreError> {
        Ok(self.db.query_row("SELECT EXISTS (SELECT 1 FROM accounts WHERE owner=?1) \
OR EXISTS (SELECT 1 FROM documents WHERE owner=?1)", params![owner], |r| r.get(0))?)
    }

    /// Take away an account and everything under it: the documents, then the
    /// account itself (the tokens fall through the foreign key). Without an account
    /// nobody could reach the documents, and a later account of the same name has to
    /// begin empty.
    pub fn remove_account(&mut self, owner: &str) -> Result<(usize, usize), StoreError> {
        if owner.is_empty() {
            return Err(StoreError::Refused("an account has an owner".into()));
        }
        // ONE step: an interruption must leave no account without its documents.
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let gone = Self::drop_all_under(&tx, owner)?;
        tx.commit()?;
        Ok(gone)
    }

    /// The versions the account had are not given again: whoever lays down one of
    /// the same name writes above them.
    fn drop_all_under(db: &Connection, owner: &str) -> Result<(usize, usize), StoreError> {
        let had = Self::highest(db, Some(owner))?;
        if had > Self::floor(db)? { Self::remember(db, FLOOR_ROW, &had.to_string())?; }
        let dokumente = db.execute("DELETE FROM documents WHERE owner=?1", params![owner])?;
        let konten = db.execute("DELETE FROM accounts WHERE owner=?1", params![owner])?;
        Ok((konten, dokumente))
    }

    /// The same, but only what this copy holds goes: everything under the name is
    /// compared with the copy, and only then the copy gets its place and the
    /// account goes. Nothing when the two differ; then nothing was removed, and the
    /// copy is gone.
    ///
    /// The long part happens before the lock, so nobody waits for it: the bodies
    /// are compared, and the copy goes to the disk. Under the lock, where no other
    /// writer gets past, what was written since is looked for.
    pub fn remove_account_held_in(&mut self, owner: &str, copy: CopyBeside) -> Result<Option<Removed>, StoreError> {
        self.remove_account_held_in_with(owner, copy, &mut || ())
    }

    /// The same, with something that happens before the lock is taken. For
    /// witnesses: that is where a device writes.
    pub fn remove_account_held_in_with(&mut self, owner: &str, copy: CopyBeside, compared: &mut dyn FnMut())
        -> Result<Option<Removed>, StoreError>
    {
        use rusqlite::OpenFlags;
        let held = Connection::open_with_flags(copy.path(), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        copy.to_the_disk().map_err(|e| StoreError::Refused(format!("unable to put the copy in place: {e}")))?;
        // One moment of the store for all four tables.
        let tx = self.db.transaction()?;
        let same = same_under(&tx, &held, owner, true)?;
        tx.rollback()?;
        if !same { return Ok(None); }
        compared();
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if !same_under(&tx, &held, owner, false)? {
            tx.rollback()?;
            return Ok(None);
        }
        drop(held);
        let backup = copy.put_at_a_new_name()?;
        let (accounts, documents) = Self::drop_all_under(&tx, owner).and_then(|gone| Ok(tx.commit().map(|()| gone)?))
            .map_err(|e| backup_stays(&backup, e))?;
        Ok(Some(Removed { accounts, documents, backup }))
    }

    /// The documents asked about that have older versions, each with their number.
    pub fn older(&self, of: &Of) -> Result<Vec<(String, String, i64)>, StoreError> {
        let mut s = self.db.prepare(&format!("SELECT kind, scope, count(*) - 1 FROM documents WHERE {ASKED} \
GROUP BY kind, scope HAVING count(*) > 1 ORDER BY kind, scope"))?;
        let all = s.query_map(params![of.owner, of.kind, of.scope], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(all.collect::<Result<_, _>>()?)
    }

    /// Drop every version that is not the newest of its document, as far as this
    /// copy holds it, and put the copy at its place. Nothing when that is none;
    /// then the copy is gone.
    ///
    /// The bodies are compared before the lock, so nobody waits for it. A version
    /// is laid down once and never written over, and its number is never given
    /// again, so what was the same then is the same under the lock.
    pub fn drop_older_held_in(&mut self, of: &Of, copy: CopyBeside, at: &mut dyn FnMut(Moment))
        -> Result<Option<Forgotten>, StoreError>
    {
        use rusqlite::OpenFlags;
        let held = Connection::open_with_flags(copy.path(), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        copy.to_the_disk().map_err(|e| StoreError::Refused(format!("unable to put the copy in place: {e}")))?;
        let same = held_versions(&self.db, &held, of)?;
        drop(held);
        at(Moment::Compared);
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut versions = 0;
        {
            let mut drop_it = tx.prepare("DELETE FROM documents WHERE owner=?1 AND kind=?2 AND scope=?3 AND version=?4 \
AND version < (SELECT max(version) FROM documents WHERE owner=?1 AND kind=?2 AND scope=?3)")?;
            for (kind, scope, version) in &same { versions += drop_it.execute(params![of.owner, kind, scope, version])?; }
        }
        if versions == 0 { return Ok(None); }
        let left: i64 = tx.query_row(&format!("SELECT count(*) - (SELECT count(*) FROM \
(SELECT DISTINCT kind, scope FROM documents WHERE {ASKED})) FROM documents WHERE {ASKED}"),
            params![of.owner, of.kind, of.scope], |r| r.get(0))?;
        let backup = copy.put_at_a_new_name()?;
        at(Moment::Placed);
        tx.commit().map_err(|e| backup_stays(&backup, e))?;
        Ok(Some(Forgotten { versions, left: left as usize, backup }))
    }

    /// Empty the log beside the store into it, so nothing deleted stands in
    /// either. False when somebody reads the store right now.
    pub fn settle(&self) -> Result<bool, StoreError> {
        let busy: i64 = self.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        Ok(busy == 0)
    }

    /// The row a sign-in is measured against, or none.
    fn sign_in_row(db: &Connection, owner: &str) -> Result<Option<Row>, StoreError> {
        Ok(db.query_row("SELECT secret, form, operator FROM accounts WHERE owner=?1",
                        params![owner], |r| Ok(Row {
                            secret: r.get(0)?, form: r.get(1)?, operator: r.get::<_, i64>(2)? != 0,
                        }))
            .optional()?)
    }

    /// The first half of a sign-in or of a change of password: everything the
    /// derivation needs, read and copied out.
    ///
    /// The ACCOUNT decides which form is taken, not the caller: a proof only
    /// for a moved account, a secret only for one in the form `secret`. An
    /// account that does not exist, and a proof for an account that has not
    /// moved, are measured against the decoy. A secret for a moved account is
    /// neither stretched nor compared nor logged, and an empty one has nothing
    /// to compare; both spend the same time on a fixed value.
    pub fn sign_in_check(&mut self, owner: &str, device: &str, offer: Offer,
                         change: Option<NewPassword>) -> Result<Check, StoreError>
    {
        if let Some(new) = &change {
            if new.salt.len() != crate::authorization::KONTO_SALZ_BYTES
                || new.rounds < crate::authorization::MIN_ROUNDS
                || new.proof.len() != crate::authorization::PROOF_BYTES
            {
                return Err(StoreError::Refused("the new password is not readable".into()));
            }
        }
        let row = Self::sign_in_row(&self.db, owner)?;
        let form = row.as_ref().map(|r| r.form.as_str());
        let (against, counts) = match (&offer, form) {
            (Offer::Secret(s), _) if s.is_empty() => (None, false),
            (Offer::Secret(_), Some("proof")) => (None, false),
            (Offer::Secret(_), Some(_)) | (Offer::Proof(_), Some("proof")) =>
                (row.as_ref().map(|r| r.secret.clone()), true),
            _ => (Some(self.decoy()?), false),
        };
        // Nothing fits a form nobody can read. It costs the same time as every
        // other refusal, and whoever asked for this check can say it.
        let unreadable = counts
            && against.as_deref().is_some_and(|a| crate::authorization::parse_stored(a).is_none());
        let (against, counts) = if unreadable { (None, false) } else { (against, counts) };
        Ok(Check { unreadable, owner: owner.into(), device: device.into(), offer, change, row, against, counts })
    }

    /// The second half. **The row is read again, in the same step that writes:**
    /// if it is not the one the derivation was made for, the password changed
    /// in between, and the offer proves nothing any more.
    ///
    /// A change happens in ONE step (`BEGIN IMMEDIATE`): the new form and salt,
    /// the mark of the operator, the withdrawal of EVERY token of the account
    /// and the one new token. An interruption leaves no account with a new
    /// password and old tokens, and none without any.
    pub fn sign_in_finish(&mut self, checked: Checked) -> Result<Anmeldung, StoreError> {
        let Checked { check, fits, stored_new } = checked;
        let Some(row) = check.row.filter(|_| fits) else { return Ok(Anmeldung::Abgewiesen) };
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if Self::sign_in_row(&tx, &check.owner)?.as_ref() != Some(&row) {
            tx.rollback()?;
            return Ok(Anmeldung::Abgewiesen);
        }
        let jetzt_s = crate::clock::seconds();
        let form = match (&check.change, &check.offer) {
            (None, _) if row.operator => {
                tx.rollback()?;
                return Ok(Anmeldung::NurWechsel);
            }
            (None, Offer::Proof(_)) => "proof",
            (None, Offer::Secret(_)) => "secret",
            (Some(_), _) if row.operator => "reset",
            (Some(_), Offer::Proof(_)) => "change",
            (Some(_), Offer::Secret(_)) => "move",
        };
        if let Some(new) = &check.change {
            let stored = stored_new
                .unwrap_or_else(|| Err("the new password was not derived".into()))
                .map_err(StoreError::Refused)?;
            tx.execute(
                "UPDATE accounts SET secret=?2, salt=?3, rounds=?4, form='proof', operator=0, \
                 moved_at=COALESCE(moved_at, ?5) WHERE owner=?1",
                params![check.owner, stored, crate::authorization::hex(&new.salt), new.rounds as i64, jetzt_s])?;
            tx.execute(
                "UPDATE tokens SET withdrawn=?2 WHERE owner=?1 AND withdrawn IS NULL",
                params![check.owner, GRUND_PASSWORT_GEWECHSELT])?;
        }
        let zeichen = Self::lay_down_token(&tx, &check.owner, &check.device, form, jetzt_s)?;
        tx.commit()?;
        Ok(Anmeldung::Zeichen(zeichen))
    }

    /// End this one token, or nothing when it does not hold any more. Its row
    /// goes: a reason to keep would be one an older build does not know. Returns
    /// the device it was issued to.
    pub fn end_token(&mut self, digest: &str) -> Result<Option<String>, StoreError> {
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let Some((_, device)) = Self::token_row(&tx, digest)? else { return Ok(None) };
        tx.execute("DELETE FROM tokens WHERE digest=?1", params![digest])?;
        tx.commit()?;
        Ok(Some(device))
    }

    /// Whether this token was issued to `device`, and a new one when it was not.
    ///
    /// Asked and laid down in one step: beside a change of password the new token
    /// is either withdrawn with the others or never made.
    pub fn own_token(&mut self, digest: &str, device: &str) -> Result<OwnToken, StoreError> {
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let Some((owner, issued_to)) = Self::token_row(&tx, digest)? else { return Ok(OwnToken::Nobody) };
        if issued_to == device { return Ok(OwnToken::Own); }
        let token = Self::lay_down_token(&tx, &owner, device, OWN_TOKEN, crate::clock::seconds())?;
        tx.commit()?;
        Ok(OwnToken::New(token))
    }

    /// The owner and the device of a token that holds.
    fn token_row(db: &Connection, digest: &str) -> Result<Option<(String, String)>, StoreError> {
        Ok(db.query_row("SELECT owner, device FROM tokens WHERE digest=?1 AND withdrawn IS NULL",
                        params![digest], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?)
    }

    /// A new token of this device, and how it came by it for `devices`.
    fn lay_down_token(db: &Connection, owner: &str, device: &str, form: &str, now: f64) -> Result<String, StoreError> {
        let token = crate::authorization::new_token().map_err(StoreError::Refused)?;
        db.execute(
            "INSERT INTO tokens (digest, owner, device, made_at) VALUES (?1, ?2, ?3, ?4)",
            params![crate::authorization::token_digest(&token), owner, device, now])?;
        db.execute(
            "INSERT INTO sign_ins (owner, device, form, at) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(owner, device) DO UPDATE SET form=excluded.form, at=excluded.at",
            params![owner, device, form, now])?;
        Ok(token)
    }

    /// Set a one-time password for the operator, or nothing when there is no such
    /// account.
    ///
    /// The account falls back to the form `secret`, marked as set by the operator,
    /// and EVERY token of it is withdrawn: whoever has to set the password anew
    /// shall keep no device that signed in with the old one. No token ever comes of
    /// the one-time password (428), only a change.
    pub fn zuruecksetzen(&mut self, owner: &str) -> Result<Option<String>, StoreError> {
        if owner.is_empty() {
            return Err(StoreError::Refused("an account has an owner".into()));
        }
        let einmal = crate::authorization::einmal_passwort().map_err(StoreError::Refused)?;
        let salz = crate::authorization::zufall(crate::authorization::SALT_BYTES)
            .map_err(StoreError::Refused)?;
        let form = crate::authorization::hash_secret(&einmal, &salz).map_err(StoreError::Refused)?;
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let geaendert = tx.execute(
            "UPDATE accounts SET secret=?2, salt=NULL, rounds=NULL, form='secret', operator=1 \
             WHERE owner=?1", params![owner, form])?;
        if geaendert == 0 {
            tx.rollback()?;
            return Ok(None);
        }
        tx.execute(
            "UPDATE tokens SET withdrawn=?2 WHERE owner=?1 AND withdrawn IS NULL",
            params![owner, GRUND_PASSWORT_GEWECHSELT])?;
        tx.commit()?;
        Ok(Some(einmal))
    }

    /// What `/v1/salt` says about a name.
    ///
    /// For a moved account the real salt. For every other name the made-up one, and
    /// the form is `secret` only when there is an account whose password the service
    /// knows: the one difference the contract allows, for as long as it holds.
    pub fn salz_fuer(&mut self, owner: &str) -> Result<Salz, StoreError> {
        let zeile: Option<(String, Option<String>, Option<i64>)> = self.db
            .query_row("SELECT form, salt, rounds FROM accounts WHERE owner=?1",
                       params![owner], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        if let Some((form, salz, runden)) = &zeile {
            if form == "proof" {
                // The made-up salt here would refuse the right password from
                // now on, and nobody would learn why.
                let salt = salz.as_deref().and_then(crate::authorization::hex_lesen)
                    .filter(|s| s.len() == crate::authorization::KONTO_SALZ_BYTES);
                let rounds = runden.and_then(|r| u64::try_from(r).ok())
                    .filter(|r| *r >= crate::authorization::MIN_ROUNDS);
                let (Some(salt), Some(rounds)) = (salt, rounds) else {
                    return Err(StoreError::Refused("the salt or the rounds of this account cannot be read".into()));
                };
                return Ok(Salz { salt, rounds, form: "proof" });
            }
        }
        let geheimnis = self.salzgeheimnis()?;
        let schein = crate::authorization::schein_salz(&geheimnis, owner);
        let form = match &zeile {
            Some((f, _, _)) if f == "secret" => "secret",
            _ => "proof",
        };
        Ok(Salz { salt: schein, rounds: crate::authorization::MIN_ROUNDS, form })
    }

    /// The names of all accounts, in order.
    pub fn owners(&self) -> Result<Vec<String>, StoreError> {
        let mut s = self.db.prepare("SELECT owner FROM accounts ORDER BY owner")?;
        let rows = s.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// The state of an account, or nothing.
    pub fn konto(&self, owner: &str) -> Result<Option<Konto>, StoreError> {
        Ok(self.db
            .query_row("SELECT form, operator, moved_at FROM accounts WHERE owner=?1",
                       params![owner], |r| Ok(Konto {
                           form: r.get(0)?, betreiber: r.get::<_, i64>(1)? != 0, umgezogen: r.get(2)?,
                       }))
            .optional()?)
    }

    /// For every device the form of its last sign-in and its time, the oldest
    /// first.
    pub fn geraete(&self, owner: &str) -> Result<Vec<(String, String, f64)>, StoreError> {
        let mut s = self.db.prepare(
            "SELECT device, form, at FROM sign_ins WHERE owner=?1 ORDER BY at ASC")?;
        let zeilen = s.query_map(params![owner], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(zeilen.collect::<Result<Vec<_>, _>>()?)
    }

    /// The secret behind the made-up salts: drawn once and kept in the store, so
    /// it survives every restart.
    fn salzgeheimnis(&mut self) -> Result<Vec<u8>, StoreError> {
        if let Some(g) = &self.salzgeheimnis { return Ok(g.clone()); }
        let da: Option<String> = self.db
            .query_row("SELECT value FROM meta WHERE key=?1", params![SALZ_ROW], |r| r.get(0))
            .optional()?;
        let roh = match da.as_deref().and_then(crate::authorization::hex_lesen) {
            Some(r) if r.len() == 32 => r,
            _ => {
                let neu = crate::authorization::zufall(32).map_err(StoreError::Refused)?;
                // `INSERT OR IGNORE`, then READ: two processes that ask for the first time
                // at once get the same.
                self.db.execute("INSERT OR IGNORE INTO meta (key, value) VALUES (?1, ?2)",
                                params![SALZ_ROW, crate::authorization::hex(&neu)])?;
                let gelesen: String = self.db.query_row(
                    "SELECT value FROM meta WHERE key=?1", params![SALZ_ROW], |r| r.get(0))?;
                crate::authorization::hex_lesen(&gelesen)
                    .filter(|r| r.len() == 32)
                    .ok_or_else(|| StoreError::Refused("the salt secret is unreadable".into()))?
            }
        };
        self.salzgeheimnis = Some(roh.clone());
        Ok(roh)
    }

    /// Who asks, by the `Authorization` header. A store that did not answer is
    /// an error here and never "nobody".
    pub fn caller(&self, header: Option<&str>) -> Result<Caller, StoreError> {
        let failed = std::cell::RefCell::new(None);
        let caller = caller_for(header, |d| self.owner_of_token(d).unwrap_or_else(|e| {
            *failed.borrow_mut() = Some(e);
            None
        }));
        failed.into_inner().map_or(Ok(caller), Err)
    }

    /// Whom a token belongs to, for as long as it holds. A withdrawn one belongs to
    /// nobody any more.
    pub fn owner_of_token(&self, digest: &str) -> Result<Option<String>, StoreError> {
        Self::holder(&self.db, digest)
    }

    fn holder(db: &Connection, digest: &str) -> Result<Option<String>, StoreError> {
        Ok(db
            .query_row("SELECT owner FROM tokens WHERE digest=?1 AND withdrawn IS NULL",
                       params![digest], |r| r.get(0))
            .optional()?)
    }

    /// Why a token was withdrawn, or nothing (unknown, or it still holds).
    pub fn grund_des_rueckzugs(&self, digest: &str) -> Result<Option<String>, StoreError> {
        Ok(self.db
            .query_row("SELECT withdrawn FROM tokens WHERE digest=?1", params![digest],
                       |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten())
    }

    /// A stored form nothing fits, made once and kept, so a sign-in with an unknown
    /// name costs what every other one costs. Making it is a derivation too, so the
    /// service asks for it before it serves.
    pub fn decoy(&mut self) -> Result<String, StoreError> {
        if self.attrappe.is_none() {
            let z = crate::authorization::new_token().map_err(StoreError::Refused)?;
            let salz = crate::authorization::zufall(crate::authorization::SALT_BYTES)
                .map_err(StoreError::Refused)?;
            self.attrappe = Some(
                crate::authorization::hash_secret(&z, &salz).map_err(StoreError::Refused)?);
        }
        Ok(self.attrappe.clone().unwrap())
    }
}
