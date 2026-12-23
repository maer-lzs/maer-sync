// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Der Speicher: dieselben Tabellen, dieselbe Datei.
//!
//! Invariante 4 des Auftrags verlangt, dass der Bestand ohne Verlust umzieht,
//! und der billigste Weg dahin ist, ihn gar nicht umzuziehen: dieselbe
//! SQLite-Datei, dieselben Tabellen, dieselben Spaltennamen. Deshalb steht
//! hier die DDL der Python-Fassung woertlich, und deshalb ist `bundled`
//! entschieden worden, also echtes SQLite als C und keine Nachbildung.
//!
//! Zwei Dinge sind keine Bequemlichkeit, sondern die Sache selbst:
//!
//! - **Die Fassungsnummer eines Dokuments IST sein Etikett.** Sie ist je
//!   Dokument schon eindeutig und schon geordnet; einen Hash daneben zu
//!   erfinden waere eine zweite Wahrheit, die man in Schritt halten muss.
//! - **Lesen und Schreiben eines Schriebs sind EIN Schritt** (`BEGIN
//!   IMMEDIATE`). Sonst ist das Vergleichen-und-Setzen eine Geschichte, die
//!   wir erzaehlen, und zwei Geraete schreiben sich gegenseitig zu.

use rusqlite::{params, Connection, OptionalExtension};

use crate::authorization::{caller_for, Caller};
use crate::formats::serve_verdict;
use crate::signin::{Check, Checked, NewPassword, Offer, Row};
use crate::versions::rotate;
use crate::writes::{decide, Write, WriteDecision};

/// Die Gestalt DIESER Tabellen. Wird erhoeht, wenn die Tabellen sich aendern,
/// nie wenn sich das Format eines Dokuments aendert: zwei Nummern mit zwei
/// Aufgaben.
pub const SCHEMA: i64 = 3;

/// Unter welchem Namen das Geheimnis des Dienstes fuer das Schein-Salz steht.
pub const SALZ_ROW: &str = "salt_secret";

/// Der Grund, den ein zurueckgezogenes Zeichen traegt, woertlich wie im
/// Vertrag (`X-Maer-Refusal`).
pub const GRUND_PASSWORT_GEWECHSELT: &str = "password-changed";

/// Was eine Anmeldung ergibt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Anmeldung {
    /// Ein frisches Zeichen fuer dieses Geraet.
    Zeichen(String),
    /// Falsch, unbekannt, oder eine Form, die dieses Konto nicht mehr nimmt:
    /// EINE Antwort fuer alles.
    Abgewiesen,
    /// Das Passwort stimmt, aber der Betreiber hat es gesetzt: es taugt nur
    /// zum Wechsel, und kein Zeichen entsteht daraus.
    NurWechsel,
}

/// Was `/v1/salt` fuer einen Namen sagt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Salz {
    pub salt: Vec<u8>,
    pub rounds: u64,
    pub form: &'static str,
}

/// Der Zustand eines Kontos, soweit Fassung 6 ihn braucht.
#[derive(Debug, Clone)]
pub struct Konto {
    pub form: String,
    pub betreiber: bool,
    pub umgezogen: Option<f64>,
}

/// Unter welchem Namen der Abdruck des statischen Schluessels im Speicher steht.
pub const KEY_ROW: &str = "static_key";

/// Wie viele Fassungen eines Dokuments ueberleben.
pub const DEFAULT_KEEP: i64 = 10;

#[derive(Debug)]
pub enum StoreError {
    /// Der Speicher wurde von einem neueren Dienst geschrieben. Ein
    /// zurueckgerollter Dienst haelt hier an, statt rueckwaerts zu wandern.
    AheadOfService(String),
    Sql(rusqlite::Error),
    Gate(String),
    /// Der Laden weigert sich, und sagt warum. Kein Fehler des Aufrufers im
    /// Sinne eines Absturzes: eine Antwort.
    Refused(String),
}

/// The sentence SQLite itself writes, without Rust's names for its types.
impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Sql(e) => e.fmt(f),
            StoreError::AheadOfService(s) | StoreError::Gate(s) | StoreError::Refused(s) => s.fmt(f),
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
    /// Die Attrappe, einmal gemacht und behalten. Siehe `decoy`.
    attrappe: Option<String>,
    /// Das Geheimnis des Schein-Salzes, einmal gelesen und behalten.
    salzgeheimnis: Option<Vec<u8>>,
}

/// A copy of the store that waits beside its target. See `Store::copy_beside`.
pub struct CopyBeside {
    beside: String,
    target: String,
    placed: bool,
}

impl CopyBeside {
    pub fn path(&self) -> &str { &self.beside }

    /// Take the place of what lies at the target. The bytes are on the disk
    /// first: a rename that survives a power cut its content did not survive
    /// would trade a good backup for an empty one.
    pub fn put_in_place(mut self) -> Result<(), StoreError> {
        std::fs::File::open(&self.beside).and_then(|f| f.sync_all())
            .and_then(|()| std::fs::rename(&self.beside, &self.target))
            .map_err(|e| StoreError::Refused(format!("unable to put the copy in place: {e}")))?;
        self.placed = true;
        Ok(())
    }
}

impl Drop for CopyBeside {
    fn drop(&mut self) {
        if !self.placed {
            let _ = std::fs::remove_file(&self.beside);
        }
    }
}

/// Der neueste Stand eines Dokuments: Koerper, Format, Etikett.
pub struct Held {
    pub body: Vec<u8>,
    pub format: i64,
    pub etag: String,
}

impl Store {
    pub fn open(path: &str, keep: i64, shrink_floor: Option<f64>) -> Result<Self, StoreError> {
        Self::over(Connection::open(path)?, keep, shrink_floor)
    }

    /// A store that is already there. A path that holds none is refused, and
    /// nothing is made: a command that reads would otherwise answer about an
    /// empty store that it has just laid down itself.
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
        Self::over(Connection::open_with_flags(path, flags)?, keep, shrink_floor)
    }

    fn over(db: Connection, keep: i64, shrink_floor: Option<f64>) -> Result<Self, StoreError> {
        db.pragma_update(None, "journal_mode", "WAL")?;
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

    fn lay_out(&self) -> Result<(), StoreError> {
        self.db.execute_batch(
            "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT)")?;
        let found: Option<i64> = self.db
            .query_row("SELECT value FROM meta WHERE key='schema'", [], |r| {
                let s: String = r.get(0)?;
                Ok(s.parse::<i64>().unwrap_or(0))
            })
            .optional()?;

        let verdict = serve_verdict(found, Some(SCHEMA)).map_err(StoreError::Gate)?;
        if !verdict.accepted {
            return Err(StoreError::AheadOfService(verdict.reason));
        }

        // Woertlich die Tabellen der Python-Fassung. Wer hier eine Spalte
        // anders nennt, macht aus derselben Datei zwei.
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
                // Die Tabellen oben entstehen, wenn sie fehlen, also liegt ein
                // aelterer Speicher hier schon in der neuen Gestalt. Es
                // aufzuschreiben ist das, was den NAECHSTEN Rueckweg merken
                // laesst.
                self.db.execute("UPDATE meta SET value=?1 WHERE key='schema'",
                                params![SCHEMA.to_string()])?;
            }
            Some(_) => {}
        }
        Ok(())
    }

    /// Schema 3: was Fassung 6 zusaetzlich haelt.
    ///
    /// **Angefuegt, nicht neu angelegt.** Die Tabellen darueber stehen
    /// woertlich wie in Fassung 5, und ein vorhandener Laden zieht um, indem
    /// ihm Spalten wachsen: kein Kopieren, kein Umbenennen, nichts, was einen
    /// Bestand in der Mitte anhalten koennte. Jede Spalte wird nur angefuegt,
    /// wenn sie fehlt, also darf das hier bei jedem Oeffnen laufen.
    ///
    /// - `accounts.form`: `secret` (der Dienst kennt das Passwort: Fassung 5,
    ///   oder vom Betreiber gesetzt) oder `proof` (umgezogen).
    /// - `accounts.salt`, `accounts.rounds`: das Salz und die Runden, mit denen
    ///   die Geraete dehnen. Nur fuer `proof`.
    /// - `accounts.operator`: 1, wenn der Betreiber das Passwort gesetzt hat.
    /// - `accounts.moved_at`: wann das Konto umgezogen ist.
    /// - `tokens.withdrawn`: der Grund, aus dem ein Zeichen zurueckgezogen ist,
    ///   oder leer. Ein zurueckgezogenes Zeichen bleibt stehen, damit die 401
    ///   ihren Grund sagen kann.
    /// - `sign_ins`: je Konto und Geraet die Form der letzten Anmeldung, die
    ///   Messung fuer Bedingung (b).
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

    /// Der neueste Stand, oder nichts.
    pub fn current(&self, owner: &str, kind: &str, scope: &str) -> Result<Option<Held>, StoreError> {
        let held = self.db.query_row(
            "SELECT body, format, version FROM documents \
             WHERE owner=?1 AND kind=?2 AND scope=?3 ORDER BY version DESC LIMIT 1",
            params![owner, kind, scope],
            |r| Ok(Held { body: r.get(0)?, format: r.get(1)?, etag: r.get::<_, i64>(2)?.to_string() }),
        ).optional()?;
        Ok(held)
    }

    /// Jede gespeicherte Fassung, aeltestes zuerst: das Rueckweg-Material.
    pub fn versions(&self, owner: &str, kind: &str, scope: &str) -> Result<Vec<i64>, StoreError> {
        let mut s = self.db.prepare(
            "SELECT version FROM documents WHERE owner=?1 AND kind=?2 AND scope=?3 \
             ORDER BY version ASC")?;
        let rows = s.query_map(params![owner, kind, scope], |r| r.get(0))?;
        Ok(rows.collect::<Result<Vec<i64>, _>>()?)
    }

    /// Jeder Bereich, der ein Dokument dieser Sorte haelt: Name, Etikett,
    /// Format. Namen und Fassungen, nie Koerper.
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

    /// Schreibt, wenn die Tore es zulassen. Gibt das Urteil und, wenn
    /// geschrieben wurde, das neue Etikett.
    ///
    /// Alles darin passiert unter `BEGIN IMMEDIATE`: das Lesen, gegen das
    /// entschieden wird, und das Einfuegen danach sind EIN Schritt.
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
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        let held = tx.query_row(
            "SELECT body, format, version FROM documents \
             WHERE owner=?1 AND kind=?2 AND scope=?3 ORDER BY version DESC LIMIT 1",
            params![owner, kind, scope],
            |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
        ).optional()?;

        let (stored_bytes, stored_format, stored_etag) = match &held {
            Some((b, f, v)) => (Some(b.len() as i64), Some(*f), Some(v.to_string())),
            None => (None, None, None),
        };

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
            // Kein Schrieb, also auch keine Spur: die Abweisung rollt zurueck.
            tx.rollback()?;
            return Ok((decision, None));
        }

        let version: i64 = stored_etag.as_deref()
            .and_then(|e| e.parse::<i64>().ok())
            .map(|v| v + 1)
            .unwrap_or(1);
        let jetzt = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        tx.execute(
            "INSERT INTO documents (owner, kind, scope, version, body, format, written_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![owner, kind, scope, version, body, writer_format, jetzt],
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
        Ok((decision, Some(version.to_string())))
    }

    // ------------------------------------------------ Fuer die Rueckkehr-Probe

    /// Die Byte-Laenge jedes Dokuments, nach Kennung.
    ///
    /// Groessen, nicht Koerper: die Probe vergleicht das, wofuer ein
    /// Byte-Laden ehrlich buergen kann, und jeden Koerper dafuer im Speicher
    /// zu halten waere die eine Verrichtung, die mit dem Bestand waechst.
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

    /// Eine in sich stimmige Kopie des ganzen Ladens nach `pfad`.
    ///
    /// **`VACUUM INTO` statt der Sicherungs-Schnittstelle**, und der
    /// Unterschied ist benannt: die Python-Fassung nimmt `sqlite3.backup`,
    /// diese hier nimmt `VACUUM INTO`. Beide geben einen Schnappschuss und
    /// keine zerrissene Datei; die Kopie ist hier zusaetzlich verdichtet, also
    /// sind die BYTES der Datei andere. Fuer die Probe ist das gleichgueltig,
    /// weil sie Groessen JE DOKUMENT vergleicht und nicht die Datei. Die
    /// Alternative waere das Merkmal `backup` von rusqlite, und das ist eine
    /// Aufnahme.
    ///
    /// `VACUUM INTO` weigert sich, wenn die Zieldatei schon da ist. Das ist
    /// die richtige Richtung: eine Sicherung, die eine aeltere ueberschreibt,
    /// ist der Verlust, den sie verhindern soll.
    pub fn backup(&self, pfad: &str) -> Result<(), StoreError> {
        self.copy_beside(pfad)?.put_in_place()
    }

    /// The copy, whole but still beside `pfad`. What lies at `pfad` is not
    /// touched until `put_in_place`, and a copy that is dropped without it is
    /// gone: whoever rehearses the copy decides in between.
    pub fn copy_beside(&self, pfad: &str) -> Result<CopyBeside, StoreError> {
        // **Erst daneben schreiben, dann darueberlegen.** `VACUUM INTO`
        // weigert sich, wenn das Ziel schon da ist, und das waere hier der
        // falsche Schutz: ein Betreiber, der taeglich auf DENSELBEN Pfad
        // sichert, bekaeme ab dem zweiten Tag einen Fehlschlag, waehrend die
        // Python-Fassung ueberschreibt. Gemessen an `vektoren/befehle.json`.
        //
        // Das Umbenennen ist dabei strenger als Python: dort schreibt die
        // Sicherungs-Schnittstelle in die Zieldatei selbst, ein Abbruch
        // mitten darin laesst also eine halbe Sicherung zurueck, wo vorher
        // eine ganze lag. Hier bleibt die alte unangetastet, bis die neue
        // vollstaendig ist.
        let daneben = format!("{pfad}.im-entstehen-{}", std::process::id());
        let _ = std::fs::remove_file(&daneben);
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
                // Der Betreiber hat nach dem ZIEL gefragt, nicht nach meinem
                // Arbeitsnamen daneben. Der taucht sonst in der Meldung auf,
                // samt Prozessnummer, und fuehrt ihn an eine Datei, die es
                // gar nicht mehr gibt.
                StoreError::Refused(e.to_string().replace(&daneben, pfad))
            })?;
        let copy = CopyBeside { beside: daneben, target: pfad.to_string(), placed: false };
        // Whoever may read the store may read its copy, and nobody else.
        if let Some(store) = self.db.path().filter(|p| !p.is_empty()) {
            std::fs::metadata(store).and_then(|m| std::fs::set_permissions(copy.path(), m.permissions()))
                .map_err(|e| StoreError::Refused(format!("the rights of the copy cannot be set: {e}")))?;
        }
        Ok(copy)
    }

    // ------------------------------------------------ Der gemerkte Schluessel

    /// Der Abdruck, den dieser Speicher erwartet, oder nichts.
    pub fn remembered_key(&self) -> Result<Option<String>, StoreError> {
        Ok(self.db
            .query_row("SELECT value FROM meta WHERE key=?1", params![KEY_ROW], |r| r.get(0))
            .optional()?)
    }

    /// Festhalten, zu wem dieser Speicher gehoert.
    ///
    /// Mit Absicht stumpf: es ueberschreibt. Der Schutz vor dem versehentlichen
    /// Ueberschreiben steht nicht hier, sondern in `identity::decide`, das rein
    /// und pruefbar ist.
    pub fn remember_key(&mut self, printed: &str) -> Result<(), StoreError> {
        self.db.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![KEY_ROW, printed])?;
        Ok(())
    }

    // ------------------------------------------------ Konten und Zeichen

    /// Ein Konto anlegen. Ueberschreibt nie eines: ein Geheimnis zu aendern
    /// ist ein eigener Akt mit eigener Sorgfalt, und ein versehentliches
    /// Neuanlegen darf niemanden still von seinen Daten aussperren.
    pub fn create_account(&mut self, owner: &str, secret: &str) -> Result<(), StoreError> {
        if owner.is_empty() {
            return Err(StoreError::Refused("an account has an owner".into()));
        }
        let da: Option<i64> = self.db
            .query_row("SELECT 1 FROM accounts WHERE owner=?1", params![owner], |r| r.get(0))
            .optional()?;
        if da.is_some() {
            return Err(StoreError::Refused(format!("an account named '{owner}' is already here")));
        }
        let salz = crate::authorization::zufall(crate::authorization::SALT_BYTES)
            .map_err(StoreError::Refused)?;
        let form = crate::authorization::hash_secret(secret, &salz).map_err(StoreError::Refused)?;
        self.db.execute("INSERT INTO accounts (owner, secret, made_at) VALUES (?1, ?2, ?3)",
                        params![owner, form, jetzt()])?;
        Ok(())
    }

    /// Ein Konto und alles darunter nehmen: erst die Dokumente, dann das Konto
    /// selbst (die Zeichen fallen ueber den Fremdschluessel). Die Dokumente
    /// gehen mit Absicht mit: wer kein Konto hat, kann kein Zeichen halten,
    /// also waere das unerreichbarer Speicher, und ein spaeteres Konto
    /// desselben Namens muss leer anfangen statt zu erben.
    pub fn remove_account(&mut self, owner: &str) -> Result<(usize, usize), StoreError> {
        if owner.is_empty() {
            return Err(StoreError::Refused("an account has an owner".into()));
        }
        // EIN Schritt: eine Unterbrechung dazwischen darf kein Konto ohne
        // seine Dokumente hinterlassen.
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let dokumente = tx.execute("DELETE FROM documents WHERE owner=?1", params![owner])?;
        let konten = tx.execute("DELETE FROM accounts WHERE owner=?1", params![owner])?;
        tx.commit()?;
        Ok((konten, dokumente))
    }

    /// Empty the log beside the store into it, so nothing deleted stands in
    /// either. False when somebody reads the store right now.
    pub fn settle(&self) -> Result<bool, StoreError> {
        let busy: i64 = self.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        Ok(busy == 0)
    }

    /// Ein Geraetezeichen gegen das Geheimnis des Kontos, oder nichts.
    ///
    /// Nichts bei falschem Geheimnis UND bei einem Konto, das es nicht gibt:
    /// eine Antwort fuer beides, sonst wird das hier eine Liste, wer ein Konto
    /// hat. Die Arbeit wird in beiden Faellen getan, damit die beiden sich
    /// auch in der DAUER nicht unterscheiden.
    pub fn issue_token(&mut self, owner: &str, secret: &str, device: &str)
        -> Result<Option<String>, StoreError>
    {
        let check = self.sign_in_check(owner, device, Offer::Secret(secret.to_string()), None)?;
        Ok(match self.sign_in_finish(check.derive())? {
            Anmeldung::Zeichen(z) => Some(z),
            _ => None,
        })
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
        let jetzt_s = jetzt();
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
        let zeichen = crate::authorization::new_token().map_err(StoreError::Refused)?;
        tx.execute(
            "INSERT INTO tokens (digest, owner, device, made_at) VALUES (?1, ?2, ?3, ?4)",
            params![crate::authorization::token_digest(&zeichen), check.owner, check.device, jetzt_s])?;
        tx.execute(
            "INSERT INTO sign_ins (owner, device, form, at) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(owner, device) DO UPDATE SET form=excluded.form, at=excluded.at",
            params![check.owner, check.device, form, jetzt_s])?;
        tx.commit()?;
        Ok(Anmeldung::Zeichen(zeichen))
    }

    /// Ein Einmal-Passwort des Betreibers setzen, oder nichts, wenn es das
    /// Konto nicht gibt.
    ///
    /// Das Konto faellt dabei in die Form `secret` zurueck, mit der Marke des
    /// Betreibers, und JEDES seiner Zeichen wird zurueckgezogen: wer das
    /// Passwort neu setzen muss, soll keine Geraete behalten, die noch mit dem
    /// alten angemeldet sind. Aus dem Einmal-Passwort entsteht nie ein Zeichen
    /// (428), nur ein Wechsel.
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

    /// Was `/v1/salt` fuer einen Namen sagt.
    ///
    /// Fuer ein umgezogenes Konto das echte Salz. Fuer jeden anderen Namen das
    /// Schein-Salz, und die Form sagt `secret` nur, wenn es ein Konto gibt,
    /// dessen Passwort der Dienst kennt: das ist die eine Unterscheidung, die
    /// der Vertrag zulaesst, solange sie gilt.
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

    /// Der Zustand eines Kontos, oder nichts.
    pub fn konto(&self, owner: &str) -> Result<Option<Konto>, StoreError> {
        Ok(self.db
            .query_row("SELECT form, operator, moved_at FROM accounts WHERE owner=?1",
                       params![owner], |r| Ok(Konto {
                           form: r.get(0)?, betreiber: r.get::<_, i64>(1)? != 0, umgezogen: r.get(2)?,
                       }))
            .optional()?)
    }

    /// Je Geraet die Form der letzten Anmeldung und ihre Zeit, aeltestes
    /// zuerst. Die Messung fuer Bedingung (b).
    pub fn geraete(&self, owner: &str) -> Result<Vec<(String, String, f64)>, StoreError> {
        let mut s = self.db.prepare(
            "SELECT device, form, at FROM sign_ins WHERE owner=?1 ORDER BY at ASC")?;
        let zeilen = s.query_map(params![owner], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(zeilen.collect::<Result<Vec<_>, _>>()?)
    }

    /// Ein Zeichen ausgeben und die Form der Anmeldung festhalten.
    /// Das Geheimnis des Schein-Salzes: einmal gezogen, im Laden gehalten,
    /// damit es jeden Neustart ueberlebt. Der Sitzungsschluessel taugt dafuer
    /// nicht, er lebt nur im Speicher; und der statische Schluessel hat eine
    /// Aufgabe, die er nicht mit einer zweiten teilen soll.
    fn salzgeheimnis(&mut self) -> Result<Vec<u8>, StoreError> {
        if let Some(g) = &self.salzgeheimnis { return Ok(g.clone()); }
        let da: Option<String> = self.db
            .query_row("SELECT value FROM meta WHERE key=?1", params![SALZ_ROW], |r| r.get(0))
            .optional()?;
        let roh = match da.as_deref().and_then(crate::authorization::hex_lesen) {
            Some(r) if r.len() == 32 => r,
            _ => {
                let neu = crate::authorization::zufall(32).map_err(StoreError::Refused)?;
                // `INSERT OR IGNORE` und danach LESEN: zwei Prozesse, die
                // gleichzeitig zum ersten Mal fragen, bekommen dasselbe.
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

    /// Wem ein Zeichen gehoert, solange es gilt. Ein zurueckgezogenes Zeichen
    /// gehoert niemandem mehr.
    pub fn owner_of_token(&self, digest: &str) -> Result<Option<String>, StoreError> {
        Ok(self.db
            .query_row("SELECT owner FROM tokens WHERE digest=?1 AND withdrawn IS NULL",
                       params![digest], |r| r.get(0))
            .optional()?)
    }

    /// Warum ein Zeichen zurueckgezogen ist, oder nichts (unbekannt oder gueltig).
    pub fn grund_des_rueckzugs(&self, digest: &str) -> Result<Option<String>, StoreError> {
        Ok(self.db
            .query_row("SELECT withdrawn FROM tokens WHERE digest=?1", params![digest],
                       |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten())
    }

    pub fn revoke_token(&mut self, digest: &str) -> Result<(), StoreError> {
        self.db.execute("DELETE FROM tokens WHERE digest=?1", params![digest])?;
        Ok(())
    }

    /// Eine gespeicherte Form, auf die nichts passt, einmal gemacht und
    /// behalten, damit eine Anfrage nach einem unbekannten Konto dasselbe
    /// kostet wie eine nach einem echten.
    /// Making it is a derivation too, so the service asks for it before it serves.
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

/// Die Wanduhr als Sekunden seit 1970, wie Pythons `time.time()`.
fn jetzt() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}
