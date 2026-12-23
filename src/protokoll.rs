// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Was der Betreiber sieht: jede Abweisung, und seit Scheibe 6 Teil 6 jeder
//! Zugriff.
//!
//! **Regel 3: kein Fehler verschwindet spurlos.** Ohne diese Zeilen ist der
//! Fall, für den der Dienst gebaut ist (ein Gerät schreibt leer, wird
//! abgewiesen, der Klient schluckt die 409), für den Betreiber unsichtbar,
//! solange er dauert.
//!
//! **Und seit dem 19.09.2026 die zweite Hälfte: kein Zugriff verschwindet
//! spurlos.** Gemessen an der Python-Fassung: ihr Zugriffsprotokoll sieht nur
//! den Umschlag (`POST /v1/session 200`, hundertfach), nie den inneren Weg,
//! und Erfolge nie. Ein Betreiber, der wissen will, ob ein Gerät seine Wahl
//! geschrieben hat, findet dort nichts. Deshalb nennt hier jede Zugriffszeile
//! den INNEREN Weg: Art, Bereich, Status, bei Abweisung den Grund. Der
//! Umschlag selbst bekommt nur dann eine Zeile, wenn ER scheitert.
//!
//! **Und was eine Zeile NIE nennt: ein Zeichen, ein Geheimnis, einen Körper.**
//! Das Protokoll ist die Stelle, an der ein Wert in Dateien wandert, die
//! jemand anders liest, in Sicherungen und in Fehlerberichte. Ein Zaun über
//! dem Quelltext hält das, nicht die Aufmerksamkeit beim Schreiben.
//!
//! **Die Zeilen reisen, sie werden nicht geschrieben.** Genau wie die Ansage:
//! die Entscheidung, dass etwas zu melden ist, fällt hier und ist ohne Netz
//! prüfbar; wer sie wegträgt und in einen Strom schreibt, ist der Transport.
//! Ein `eprintln!` mitten in der Entscheidung wäre bequem und machte jeden
//! Zeugen davon abhängig, einen Strom abzufangen. Der Transport stempelt beim
//! Wegtragen die Zeit und, bei einem Zugriff, die Dauer: beides kennt nur er.

/// Die zwei Stufen, die dieser Dienst benutzt. Woertlich die Namen, die
/// Pythons `logging` in die Zeile schreibt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stufe {
    /// Etwas wurde abgewiesen. Der Betreiber soll es sehen.
    Warnung,
    /// Etwas ist geschehen, das erwartbar ist und trotzdem zählt.
    Hinweis,
}

impl Stufe {
    /// Wie Pythons `logging` sie nennt.
    pub fn name(&self) -> &'static str {
        match self {
            Stufe::Warnung => "WARNING",
            Stufe::Hinweis => "INFO",
        }
    }
}

/// Wovon eine Zeile handelt. Die Zeugen der Meldungen zählen gegen die an
/// Python gemessene Tafel, und Python kennt keine Zugriffszeilen; ohne diese
/// Trennung würde jede Zugriffszeile dort als Abweichung zählen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Art {
    /// Eine Abweisung oder ein Ereignis, wie Python sie schreibt.
    Meldung,
    /// Ein Zugriff, mit seinem inneren Weg. Nur diese Sorte bekommt vom
    /// Transport eine Dauer.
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

/// Die Quelle, wie sie in der Zeile steht, oder ein Strich.
///
/// Ein Strich und nicht das Weglassen des Feldes: eine Zeile ohne `from=`
/// liesse den Leser raten, ob die Quelle unbekannt war oder das Feld vergessen
/// wurde.
pub fn woher(client: Option<&str>) -> String {
    client.unwrap_or("-").to_string()
}

/// Ein Sitzungsname, wie er in einer Zeile steht: die ersten acht Zeichen,
/// oder ein Strich. Der Name ist kein Geheimnis (er reist im Klaren im Kopf
/// der Anfrage), aber er ist lang, und acht Zeichen reichen, um zwei
/// Sitzungen in einem Protokoll auseinanderzuhalten.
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
