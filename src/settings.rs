// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! What the operator sets, read in one place.
//!
//! A value that is no text in UTF-8 is an error with its sentence. Taken as not
//! set, the default would stand in its place unseen: an empty store in another
//! folder instead of the one that was meant.

use std::ffi::OsString;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use crate::kennung::KEY_NAME;
use crate::protokoll::field;
use crate::versuche::{vertraute_aus, VERTRAUT_VAR};
use crate::wege::{read_settings, Settings, GRENZE, PLAIN_WAYS};

/// How a command ends that met a setting nobody can read.
pub const UNREADABLE: u8 = 6;

fn text(name: &str) -> Result<Option<String>, String> {
    std::env::var_os(name).map(|v| v.into_string().map_err(|v| no_text(name, &v))).transpose()
}

fn no_text(name: &str, value: &OsString) -> String {
    format!("{name}: '{}' is not text in UTF-8", field(&value.to_string_lossy()))
}

/// Where the store is. SQLite takes an empty name, `:memory:` and an address
/// that begins with `file:` for something else than a file of that name, and
/// what is written there may be gone with the command.
pub fn store() -> Result<String, String> {
    match text("MAER_SYNC_DB")? {
        None => Ok("maer-sync.sqlite".into()),
        Some(v) if v.is_empty() || v == ":memory:" || v.starts_with("file:") => Err(format!(
            "MAER_SYNC_DB: '{}' names no file, and what is written would be gone with the command", field(&v))),
        Some(v) => Ok(v),
    }
}

/// Where the service listens, and where `health` asks it.
pub fn bind() -> Result<String, String> {
    match text("MAER_SYNC_BIND")? {
        None => Ok("127.0.0.1:8081".into()),
        Some(v) if v.is_empty() => Err("MAER_SYNC_BIND: '' is no address, host and port together".into()),
        Some(v) => Ok(v),
    }
}

/// Where the key lies: `MAER_SYNC_KEY`, otherwise beside this store.
pub fn key(store: &str) -> Result<PathBuf, String> {
    Ok(match text("MAER_SYNC_KEY")?.filter(|k| !k.is_empty()) {
        Some(k) => PathBuf::from(k),
        None => Path::new(store).parent().unwrap_or(Path::new(".")).join(KEY_NAME),
    })
}

/// The catalog file, if this service carries one.
pub fn catalog() -> Result<Option<String>, String> {
    Ok(text("MAER_SYNC_KATALOG")?.filter(|k| !k.is_empty()))
}

/// Whose `X-Real-IP` is believed.
pub fn trusted() -> Result<Vec<IpAddr>, String> { vertraute_aus(text(VERTRAUT_VAR)?.as_deref()) }

/// The two that keep their default when nobody can read them, and say so.
pub fn switches() -> Settings {
    let of = |name: &str| std::env::var_os(name).map(|v| v.to_string_lossy().into_owned());
    read_settings(of(PLAIN_WAYS).as_deref(), of(GRENZE).as_deref())
}

/// Everything `serve` is told, read before it does anything.
pub struct Serve {
    pub store: String,
    pub bind: String,
    pub key: PathBuf,
    pub catalog: Option<String>,
    pub trusted: Vec<IpAddr>,
    pub switches: Settings,
}

pub fn serve() -> Result<Serve, String> {
    let store = store()?;
    Ok(Serve { bind: bind()?, key: key(&store)?, catalog: catalog()?, trusted: trusted()?, switches: switches(), store })
}

/// The words of the command line.
pub fn arguments() -> Result<Vec<String>, String> {
    std::env::args_os().skip(1).map(|a| a.into_string().map_err(|a| no_text("an argument", &a))).collect()
}
