// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! What the operator sees: every refusal and every access.
//!
//! Without these lines the case this service is built for would be invisible: a
//! device writes an empty state, is refused, and swallows the 409.
//!
//! **An access names the INNER path**: method, path, scope, status, and for a
//! refusal the reason. The envelope around it (`POST /v1/session`) gets a line of
//! its own only when IT fails.
//!
//! **What a line NEVER names: a token, a secret, a body.** The log travels into
//! files other people read, into backups and into reports. A fence over the
//! source holds that.
//!
//! **The lines travel, they are not written here.** That something is worth a
//! line can be checked without a stream; the transport carries it away and adds
//! what only it knows, the time and for an access how long it took.

/// The two levels this service uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stufe {
    /// Something was refused.
    Warnung,
    /// Something expected happened that still counts.
    Hinweis,
}

impl Stufe {
    /// The word for it in a line.
    pub fn name(&self) -> &'static str {
        match self {
            Stufe::Warnung => "WARNING",
            Stufe::Hinweis => "INFO",
        }
    }
}

/// What a line is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Art {
    /// A refusal or an event.
    Meldung,
    /// An access with its inner path. Only these get a duration from the transport.
    Zugriff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zeile {
    pub stufe: Stufe,
    pub art: Art,
    pub satz: String,
}

impl Zeile {
    pub fn warnung(satz: String) -> Self { Self::of(Stufe::Warnung, Art::Meldung, satz) }
    pub fn hinweis(satz: String) -> Self { Self::of(Stufe::Hinweis, Art::Meldung, satz) }
    pub fn zugriff(access: &Access) -> Self { Self::of(Stufe::Hinweis, Art::Zugriff, access.sentence()) }

    /// Every line passes here, so none carries a line break, whatever became
    /// part of it.
    fn of(stufe: Stufe, art: Art, satz: String) -> Self { Self { stufe, art, satz: visible(&satz, false) } }
}

/// How much of a value a line shows. Owners, scopes and paths that mean
/// something are shorter.
const SHOWN: usize = 200;

/// A value a caller chose, as it stands in a line: one word without a space,
/// so it cannot look like another field, and of a bounded length.
pub fn field(value: &str) -> String {
    let more = value.chars().skip(SHOWN).count();
    let shown: String = value.chars().take(SHOWN).collect();
    let end = if more > 0 { format!("...{more}-more") } else { String::new() };
    visible(&shown, true) + &end
}

/// What a terminal or a reader could take for something else is written as its
/// number: control characters, line breaks of every kind, changes of the
/// reading direction, and in a single word the space.
fn visible(text: &str, word: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            ' ' if !word => out.push(c),
            '"' | '\'' => out.push(c),
            // A value doubles it, so one that spells out such a number is told
            // apart from what the number stands for.
            '\\' if !word => out.push(c),
            c if c.is_whitespace() => out.extend(c.escape_unicode()),
            // Leaves what can be seen and writes the rest as a number.
            c => out.extend(c.escape_debug()),
        }
    }
    out
}

/// One access, with the values its line names and no others.
pub struct Access<'a> {
    pub from: &'a str,
    pub session: Option<&'a str>,
    pub inner: bool,
    pub method: &'a str,
    pub path: &'a str,
    pub scope: &'a str,
    pub status: u16,
    /// Only for a refusal; it has spaces and therefore stands last.
    pub reason: Option<&'a str>,
}

impl Access<'_> {
    /// The one form of an access line, for the service and its transport.
    fn sentence(&self) -> String {
        let scope = if self.scope.is_empty() { "-".to_string() } else { field(self.scope) };
        let reason = self.reason.filter(|r| !r.is_empty())
            .map(|r| format!(" reason={}", r.chars().take(SHOWN).collect::<String>())).unwrap_or_default();
        format!("access from={} session={} inner={} method={} path={} scope={scope} status={}{reason}",
                field(self.from), sitzung_kurz(self.session), self.inner, field(self.method), field(self.path), self.status)
    }
}

/// The source as it stands in a line, or a dash. A line without `from=` would
/// leave open whether the source was unknown or forgotten.
pub fn woher(client: Option<&str>) -> String {
    client.unwrap_or("-").to_string()
}

/// The name of a session as it stands in a line: its first eight letters, or a
/// dash. The name is no secret, but it is long, and eight tell two sessions
/// apart.
pub fn sitzung_kurz(name: Option<&str>) -> String {
    match name {
        Some(n) if n.len() >= 8 => n[..8].to_string(),
        Some(n) if !n.is_empty() => n.to_string(),
        _ => "-".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_session_is_cut_and_never_guessed() {
        assert_eq!(sitzung_kurz(None), "-");
        assert_eq!(sitzung_kurz(Some("")), "-");
        assert_eq!(sitzung_kurz(Some("abc")), "abc");
        assert_eq!(sitzung_kurz(Some("0123456789abcdef0123456789abcdef")), "01234567");
    }
}
