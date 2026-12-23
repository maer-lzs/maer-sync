// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The network side of the fetch program.
//!
//! A `Holer` makes exactly one request and follows nothing; everything a
//! source may do to the process is decided here, in front of it:
//! - every request names the client (`USER_AGENT`);
//! - only https, and a redirect never leads from https to http; at most
//!   `MAX_REDIRECTS` are followed;
//! - an answer larger than `MAX_BYTES` is an error, and the `Holer` is told
//!   the bound so it stops reading there (a foreign server must not be able
//!   to lay the process down through its memory); every request has a
//!   time limit, and so has the run that asks them (`Netz::frist_ms`);
//! - two requests to the same host lie at least `MIN_GAP_MS` apart;
//! - 429 and 503 with `Retry-After`, as seconds or as a date, become `SpaeterWieder`, so the plan
//!   does not ask again before.
//!
//! The clock is a `Uhr`, so the witnesses run without sleeping.

use std::collections::BTreeMap;

pub const USER_AGENT: &str = "Maer/1.0 (+https://maer.fm)";
/// The largest answer read (a scrape page of 10 000 records measured 6.4 MB).
pub const MAX_BYTES: usize = 32 * 1024 * 1024;
/// The time limit of one request (a page measured up to 17.6 s).
pub const TIMEOUT_S: u64 = 120;
pub const MAX_REDIRECTS: usize = 3;
pub const MIN_GAP_MS: i64 = 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anfrage {
    pub url: String,
    pub user_agent: String,
    pub max_bytes: usize,
    pub timeout_s: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Antwort {
    pub status: u16,
    pub koerper: Vec<u8>,
    pub location: Option<String>,
    /// `Retry-After` as a number of seconds, and as a date (seconds since
    /// 1970); an answer carries one of them or none.
    pub retry_after_s: Option<u64>,
    pub retry_after_am: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HolFehler {
    Zeit,
    ZuGross(usize),
    Verbindung(String),
    Status(u16),
    NichtHttps(String),
    ZuVieleWeiterleitungen,
    UnsichereWeiterleitung(String),
    SpaeterWieder(u64),
    /// The name of the host does not resolve.
    WirtUnbekannt,
    /// The run is over its time (`Netz::frist_ms`); nothing was asked.
    Frist,
}

/// The error that counts when every server of a list failed, weighed as
/// the app weighs them: a server that answered says most, a time-out or a
/// failed connection more than a host not found (the missing name of a
/// fallback would otherwise cover what the main server said); on a tie the
/// first of the list.
pub fn gewichtigster(fehler: Vec<HolFehler>) -> HolFehler {
    fn gewicht(f: &HolFehler) -> u8 {
        match f {
            HolFehler::WirtUnbekannt => 0,
            HolFehler::Zeit | HolFehler::Verbindung(_) => 1,
            _ => 2,
        }
    }
    let mut best: Option<HolFehler> = None;
    for f in fehler {
        if best.as_ref().is_none_or(|b| gewicht(&f) > gewicht(b)) {
            best = Some(f);
        }
    }
    best.expect("at least one error")
}

/// One request, no redirect followed, reading at most `max_bytes + 1`
/// bytes within `timeout_s`.
pub trait Holer {
    fn hole(&mut self, anfrage: &Anfrage) -> Result<Antwort, HolFehler>;
}

pub trait Uhr {
    fn jetzt_ms(&self) -> i64;
    fn schlafe_ms(&mut self, ms: i64);
}

/// The clock of the program: wall time in milliseconds since 1970, and a
/// real sleep. A negative wait sleeps not at all.
pub struct SystemUhr;

impl Uhr for SystemUhr {
    fn jetzt_ms(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }
    fn schlafe_ms(&mut self, ms: i64) {
        if ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(ms as u64));
        }
    }
}

pub struct Netz<H: Holer, U: Uhr> {
    pub holer: H,
    pub uhr: U,
    /// The time (milliseconds since 1970) from which on nothing is asked any
    /// more: the end of the run that uses the net. `None` for no end.
    pub frist_ms: Option<i64>,
    last: BTreeMap<String, i64>,
}

/// The host an address asks, by which requests are spaced: in small letters
/// and without the user before it, so one host has one name.
fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    authority.rsplit_once('@').map_or(authority, |(_, h)| h).to_ascii_lowercase()
}

/// Whether a `Location` names a scheme of its own (RFC 3986: letters, digits,
/// `+`, `-` and `.` before the first colon); a `://` further on, as in a
/// query, names none.
fn schema(location: &str) -> Option<(&str, &str)> {
    let (s, rest) = location.split_once(':')?;
    (s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))).then_some((s, rest))
}

/// The address a `Location` leads to from `base`, without its fragment.
fn join(base: &str, location: &str) -> String {
    let location = location.trim().split('#').next().unwrap_or("");
    if let Some((s, rest)) = schema(location) {
        return format!("{}:{rest}", s.to_ascii_lowercase());
    }
    let scheme_end = base.find("://").map(|i| i + 3).unwrap_or(0);
    if let Some(rest) = location.strip_prefix("//") {
        return format!("{}{rest}", &base[..scheme_end]);
    }
    let path = base[scheme_end..].find(['/', '?']).map(|i| scheme_end + i).unwrap_or(base.len());
    let origin = &base[..path];
    if location.starts_with('/') {
        return format!("{origin}{location}");
    }
    let current = base[path..].split('?').next().unwrap_or("");
    if location.starts_with('?') {
        return format!("{origin}{current}{location}");
    }
    // Relative to the directory of the current path.
    let dir = current.rfind('/').map(|i| &current[..=i]).unwrap_or("/");
    format!("{origin}{dir}{location}")
}

impl<H: Holer, U: Uhr> Netz<H, U> {
    pub fn new(holer: H, uhr: U) -> Self {
        Netz { holer, uhr, frist_ms: None, last: BTreeMap::new() }
    }

    /// GET an https address within the bounds above.
    pub fn get(&mut self, url: &str) -> Result<Antwort, HolFehler> {
        self.get_mit_grenze(url, TIMEOUT_S)
    }

    /// GET with a time limit of its own, for the one answer that is known
    /// to take longer than a page (the Gutenberg catalog dump).
    pub fn get_mit_grenze(&mut self, url: &str, timeout_s: u64) -> Result<Antwort, HolFehler> {
        let mut url = url.to_string();
        if !url.starts_with("https://") {
            return Err(HolFehler::NichtHttps(url));
        }
        let mut redirects = 0;
        loop {
            let host = host_of(&url);
            if let Some(&t) = self.last.get(&host) {
                // Never more than the gap: a clock set back would else hold
                // the request for as long as it lost.
                let wait = (t + MIN_GAP_MS - self.uhr.jetzt_ms()).min(MIN_GAP_MS);
                if wait > 0 {
                    self.uhr.schlafe_ms(wait);
                }
            }
            if self.frist_ms.is_some_and(|f| self.uhr.jetzt_ms() >= f) {
                return Err(HolFehler::Frist);
            }
            self.last.insert(host, self.uhr.jetzt_ms());
            let anfrage = Anfrage {
                url: url.clone(),
                user_agent: USER_AGENT.into(),
                max_bytes: MAX_BYTES,
                timeout_s,
            };
            let a = self.holer.hole(&anfrage)?;
            if a.koerper.len() > MAX_BYTES {
                return Err(HolFehler::ZuGross(a.koerper.len()));
            }
            match a.status {
                200..=299 | 304 => return Ok(a),
                301 | 302 | 303 | 307 | 308 => {
                    let Some(loc) = a.location.as_deref() else { return Err(HolFehler::Status(a.status)) };
                    let next = join(&url, loc);
                    if !next.starts_with("https://") {
                        return Err(HolFehler::UnsichereWeiterleitung(loc.to_string()));
                    }
                    redirects += 1;
                    if redirects > MAX_REDIRECTS {
                        return Err(HolFehler::ZuVieleWeiterleitungen);
                    }
                    url = next;
                }
                s => {
                    let jetzt = self.uhr.jetzt_ms().div_euclid(1000);
                    let bis = a.retry_after_am.map(|t| u64::try_from(t.saturating_sub(jetzt)).unwrap_or(0));
                    return Err(match a.retry_after_s.or(bis) {
                        Some(w) if matches!(s, 429 | 503) => HolFehler::SpaeterWieder(w),
                        _ => HolFehler::Status(s),
                    });
                }
            }
        }
    }
}

/// `Retry-After` as the header states it: a number of seconds (one too large
/// to hold is the largest there is), or a date in seconds since 1970;
/// neither for any other text.
pub fn wartezeit(kopf: &str) -> (Option<u64>, Option<i64>) {
    let k = kopf.trim();
    if !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()) {
        return (Some(k.parse().unwrap_or(u64::MAX)), None);
    }
    (None, http_datum(k))
}

/// A date as HTTP writes it today (`Wed, 21 Oct 2026 07:28:00 GMT`), in
/// seconds since 1970. The two older forms are not read.
fn http_datum(s: &str) -> Option<i64> {
    const MONATE: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    fn zahl(s: &str, stellen: usize, hoechstens: i64) -> Option<i64> {
        let ziffern = s.len() == stellen && s.bytes().all(|b| b.is_ascii_digit());
        s.parse().ok().filter(|n| ziffern && *n <= hoechstens)
    }
    let teile: Vec<&str> = s.split_once(", ")?.1.split(' ').collect();
    let [tag, monat, jahr, uhrzeit, "GMT"] = teile[..] else { return None };
    let (tag, jahr) = (zahl(tag, 2, 31).filter(|t| *t > 0)?, zahl(jahr, 4, 9999)?);
    let monat = MONATE.iter().position(|m| *m == monat)? as i64 + 1;
    let zeit: Vec<&str> = uhrzeit.split(':').collect();
    let [h, m, s] = zeit[..] else { return None };
    let sekunden = zahl(h, 2, 23)? * 3_600 + zahl(m, 2, 59)? * 60 + zahl(s, 2, 60)?;
    // Days from the civil date, the way back of `lauf::datum`.
    let y = if monat <= 2 { jahr - 1 } else { jahr };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if monat > 2 { monat - 3 } else { monat + 9 }) + 2) / 5 + tag - 1;
    let tage = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(tage * 86_400 + sekunden)
}

/// Percent-encode a query value: everything but the unreserved characters.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
