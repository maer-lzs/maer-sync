// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Die Versuchsgrenze an den Anmeldewegen.
//!
//! Bis Fassung 6 gab es keine: ein falsches Geheimnis kostete eine Zeile im
//! Protokoll und sonst nichts. Seit das Passwort beides traegt, die Anmeldung
//! und den Schluessel der Feed-Zugaenge, haengt die Sicherheit gegen Raten
//! allein an der Staerke des Passworts, und Raten ueber die Leitung darf dann
//! nicht beliebig schnell gehen.
//!
//! Gezaehlt wird je PAAR aus Konto und Adresse, und zwar **Fehlversuche**:
//! zehn in einem Fenster von fuenfzehn Minuten, danach ist das Paar bis zum
//! Ende des Fensters gesperrt. Drei Dinge daran sind Absicht:
//!
//! - **Ein unbekanntes Konto zaehlt genauso.** Sonst waere die Grenze eine
//!   Auskunft darueber, wen es gibt.
//! - **Nur das Paar, nicht das Konto allein.** Eine Grenze je Konto ueber alle
//!   Adressen waere ein Hebel, mit dem ein Fremder den Besitzer aussperrt.
//! - **Geprueft wird VOR jeder Ableitung.** Eine Sperre, die erst nach dem
//!   teuren Vergleich greift, spart dem Wirt nichts.
//!
//! Die Buchfuehrung lebt im Speicher und nicht im Laden: nach einem Neustart
//! ist sie leer. Das ist hingenommen, weil ein Neustart selten ist und das
//! Fenster kurz; ein Zaehler im Laden hiesse einen Schrieb je Fehlversuch, und
//! damit waere ein Ratender derjenige, der die Datei waechst.
//!
//! Die Uhr kommt von aussen, als Zahl. So ist jede Entscheidung hier ohne
//! Warten bezeugbar.

use std::collections::HashMap;

/// Wie viele Fehlversuche ein Paar im Fenster hat.
pub const GRENZE: u32 = 10;

/// Wie lang ein Fenster ist, in Sekunden.
pub const FENSTER_S: f64 = 15.0 * 60.0;

/// How many failed attempts one ADDRESS has in a window, over all names. High
/// enough for a household behind one address, and a sign-in that succeeds
/// never counts.
pub const PER_ADDRESS: u32 = 60;

/// What an attempt meets before anything is derived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// It may derive. `end` has to follow, whatever comes of it.
    Open,
    /// Too many failed attempts; so many seconds until the next one is taken.
    Locked(u64),
    /// As many attempts are under way as may still fail. Ask again shortly.
    Busy,
}

/// Wie viele Paare hoechstens gefuehrt werden. Die Menge waechst mit jedem
/// neuen Namen, den ein Ratender versucht; ohne Deckel waere die Grenze
/// selbst der Weg, den Speicher des Wirts zu fuellen.
pub const DECKEL: usize = 10_000;

#[derive(Debug, Clone, Copy)]
struct Stand {
    beginn: f64,
    fehler: u32,
}

#[derive(Debug, Default)]
pub struct Versuche {
    paare: HashMap<(String, String), Stand>,
    addresses: HashMap<String, Stand>,
    /// Attempts between `begin` and `end`, per pair and per address. They
    /// count towards both limits, or many at once would all pass the check
    /// before the first of them has failed.
    under_way: HashMap<(String, String), u32>,
    under_way_of: HashMap<String, u32>,
}

/// A name has any length, a key a fixed one.
fn pair(konto: &str, adresse: &str) -> (String, String) {
    (crate::authorization::token_digest(konto), adresse.to_string())
}

fn locked(s: Option<&Stand>, limit: u32, jetzt: f64) -> Option<u64> {
    let s = s?;
    let ende = s.beginn + FENSTER_S;
    (s.fehler >= limit && jetzt < ende).then(|| (ende - jetzt).ceil().max(1.0) as u64)
}

fn failed(s: Option<&Stand>, jetzt: f64) -> u32 {
    s.filter(|s| jetzt < s.beginn + FENSTER_S).map(|s| s.fehler).unwrap_or(0)
}

fn one_less<K: std::hash::Hash + Eq>(m: &mut HashMap<K, u32>, k: &K) {
    match m.get_mut(k) {
        Some(n) if *n > 1 => *n -= 1,
        _ => { m.remove(k); }
    }
}

impl Versuche {
    pub fn neu() -> Self { Self::default() }

    /// Whether an attempt may derive now, and if so, it is under way.
    pub fn begin(&mut self, konto: &str, adresse: &str, jetzt: f64) -> Entry {
        if let Some(s) = self.gesperrt(konto, adresse, jetzt) {
            return Entry::Locked(s);
        }
        let k = pair(konto, adresse);
        let mine = self.under_way.get(&k).copied().unwrap_or(0);
        let here = self.under_way_of.get(adresse).copied().unwrap_or(0);
        if failed(self.paare.get(&k), jetzt) + mine >= GRENZE
            || failed(self.addresses.get(adresse), jetzt) + here >= PER_ADDRESS
        {
            return Entry::Busy;
        }
        self.under_way.insert(k, mine + 1);
        self.under_way_of.insert(adresse.to_string(), here + 1);
        Entry::Open
    }

    /// The attempt is over. What came of it is said with `erfolg` or
    /// `fehlschlag`, or not at all when it measured nothing.
    pub fn end(&mut self, konto: &str, adresse: &str) {
        one_less(&mut self.under_way, &pair(konto, adresse));
        one_less(&mut self.under_way_of, &adresse.to_string());
    }

    /// Wie lange das Paar noch gesperrt ist, in ganzen Sekunden, oder nichts.
    ///
    /// Aufgerundet: eine Antwort `Retry-After: 0` hiesse "sofort", und ein
    /// Geraet, das sofort wiederholt, traefe noch die Sperre.
    pub fn gesperrt(&self, konto: &str, adresse: &str, jetzt: f64) -> Option<u64> {
        let of_pair = locked(self.paare.get(&pair(konto, adresse)), GRENZE, jetzt);
        let of_address = locked(self.addresses.get(adresse), PER_ADDRESS, jetzt);
        of_pair.max(of_address)
    }

    /// Ein Fehlversuch. Ein abgelaufenes Fenster faengt neu an.
    pub fn fehlschlag(&mut self, konto: &str, adresse: &str, jetzt: f64) {
        if self.paare.len() >= DECKEL {
            make_room(&mut self.paare, GRENZE, jetzt);
        }
        if self.addresses.len() >= DECKEL {
            make_room(&mut self.addresses, PER_ADDRESS, jetzt);
        }
        let fresh = Stand { beginn: jetzt, fehler: 0 };
        for s in [self.paare.entry(pair(konto, adresse)).or_insert(fresh),
                  self.addresses.entry(adresse.to_string()).or_insert(fresh)] {
            if jetzt >= s.beginn + FENSTER_S {
                *s = fresh;
            }
            s.fehler = s.fehler.saturating_add(1);
        }
    }

    /// A sign-in that succeeds clears the pair. The count of the
    /// address stays: whoever has an account of their own could clear it.
    pub fn erfolg(&mut self, konto: &str, adresse: &str) {
        self.paare.remove(&pair(konto, adresse));
    }

    /// Wie viele Paare gefuehrt werden. Fuer Zeugen.
    pub fn anzahl(&self) -> usize { self.paare.len() }

}

/// First the windows that have run out, and if that is not enough, the oldest.
///
/// The second step lets somebody who tries very many names push out the count
/// of another. That is the price of the cap, and it is smaller than a host
/// without memory. Those that are not locked go before those that are: a locked
/// one is almost always the oldest, and would otherwise free itself by filling
/// the cap with new names.
fn make_room<K: Clone + std::hash::Hash + Eq>(m: &mut HashMap<K, Stand>, limit: u32, jetzt: f64) {
    m.retain(|_, s| jetzt < s.beginn + FENSTER_S);
    if m.len() < DECKEL {
        return;
    }
    let mut by_age: Vec<(K, bool, f64)> = m.iter()
        .map(|(k, s)| (k.clone(), s.fehler >= limit, s.beginn)).collect();
    by_age.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.total_cmp(&b.2)));
    for (k, _, _) in by_age.into_iter().take(m.len() - DECKEL / 2) {
        m.remove(&k);
    }
}

/// Welchen Gegenstellen `X-Real-IP` geglaubt wird, wenn niemand etwas sagt:
/// der Schleife, also genau dem Proxy auf demselben Wirt.
pub const VERTRAUT_VORGABE: &str = "127.0.0.1,::1";

/// Wie der Betreiber die Liste nennt.
pub const VERTRAUT_VAR: &str = "MAER_SYNC_TRUSTED_PROXIES";

/// Die Liste der vertrauten Proxys aus dem Wert der Umgebungsvariablen.
///
/// **Ein Eintrag, der keine Adresse ist, ist ein Fehler und kein Weglassen.**
/// Eine Liste, die still kuerzer wird, glaubt einem Proxy nicht mehr, und die
/// Grenze zaehlt dann wieder alle Geraete unter einer Adresse; das sieht von
/// innen gesund aus. Deshalb bricht der Start ab und nennt den Eintrag. Ein
/// leerer Eintrag zaehlt ebenso als unlesbar, und Netze (`10.0.0.0/8`) gibt es
/// mit Absicht nicht: vertraut wird einer Maschine, keinem Bereich.
pub fn vertraute_aus(wert: Option<&str>) -> Result<Vec<std::net::IpAddr>, String> {
    let text = wert.unwrap_or(VERTRAUT_VORGABE);
    text.split(',')
        .map(|teil| {
            let t = teil.trim();
            t.parse::<std::net::IpAddr>()
                .map_err(|_| format!("{VERTRAUT_VAR}: '{t}' is not an address"))
        })
        .collect()
}

/// Die Adresse, fuer die gezaehlt wird.
///
/// Hinter dem Proxy ist die Gegenstelle der Proxy selbst: auf demselben Wirt
/// die Schleife, vor einem Container das Tor seiner Bruecke. Eine Grenze auf
/// dieser Adresse griffe fuer alle zugleich. Der Proxy setzt `X-Real-IP`.
/// **Geglaubt wird die Kopfzeile nur, wenn die Gegenstelle in `vertraut`
/// steht**: kaeme die Anfrage von woanders, koennte sie sich mit der
/// Kopfzeile jede Adresse geben und die Grenze nach Belieben zuruecksetzen.
///
/// Die Gegenstelle kommt als `ip:port`; gezaehlt wird ohne Port, sonst waere
/// jede neue Verbindung ein neues Paar.
pub fn adresse_aus(gegenstelle: Option<&str>, real_ip: Option<&str>,
                   vertraut: &[std::net::IpAddr]) -> String {
    let ohne_port = gegenstelle.map(ohne_port).unwrap_or_default();
    let geglaubt = ohne_port.parse::<std::net::IpAddr>()
        .map(|ip| vertraut.contains(&ip))
        .unwrap_or(false);
    match real_ip.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(ip) if geglaubt => ip.to_string(),
        _ => if ohne_port.is_empty() { "-".to_string() } else { ohne_port },
    }
}

fn ohne_port(s: &str) -> String {
    // `[::1]:4711` und `1.2.3.4:4711`. Eine nackte IPv6-Adresse ohne Klammern
    // hat mehrere Doppelpunkte und keinen Port.
    if let Some(rest) = s.strip_prefix('[') {
        return rest.split(']').next().unwrap_or("").to_string();
    }
    if s.matches(':').count() == 1 {
        return s.split(':').next().unwrap_or("").to_string();
    }
    s.to_string()
}
