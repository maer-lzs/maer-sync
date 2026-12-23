// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The limit on attempts at the sign-in paths.
//!
//! The password carries both the sign-in and the key of the feed credentials, so
//! guessing it over the wire must not go at any speed.
//!
//! What counts are **failed attempts** for each PAIR of account and address: ten
//! in a window of fifteen minutes, then the pair is locked until the window
//! ends. Beside it every address has a limit of its own over all names.
//!
//! - **An unknown account counts the same.** Otherwise the limit would tell who
//!   exists.
//! - **Not the account alone.** With a limit for an account over all addresses a
//!   stranger could lock out its owner.
//! - **It is checked BEFORE any derivation.** A lock after the expensive
//!   comparison spares the host nothing.
//!
//! The counts live in memory and not in the store: after a restart they are
//! empty. A count in the store would mean a write for every failed attempt, and
//! whoever guesses would make the file grow.
//!
//! The clock comes from outside as a number, so a witness need not wait.

use std::collections::HashMap;

/// How many failed attempts a pair has in a window.
pub const GRENZE: u32 = 10;

/// How long a window is, in seconds.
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

/// How many pairs are held at most. Every new name somebody tries adds one, so
/// without a cap the limit itself would be the way to fill the memory of the
/// host.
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

    /// How long the pair is still locked, in whole seconds, or nothing.
    ///
    /// Rounded up: `Retry-After: 0` would mean at once, and a device that asks
    /// again at once would still meet the lock.
    pub fn gesperrt(&self, konto: &str, adresse: &str, jetzt: f64) -> Option<u64> {
        let of_pair = locked(self.paare.get(&pair(konto, adresse)), GRENZE, jetzt);
        let of_address = locked(self.addresses.get(adresse), PER_ADDRESS, jetzt);
        of_pair.max(of_address)
    }

    /// A failed attempt. A window that has run out begins anew.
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

    /// How many pairs are held. For witnesses.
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

/// Which peers are believed about `X-Real-IP` when nobody says otherwise: the
/// loopback, so the proxy on the same host.
pub const VERTRAUT_VORGABE: &str = "127.0.0.1,::1";

/// What the operator calls the list.
pub const VERTRAUT_VAR: &str = "MAER_SYNC_TRUSTED_PROXIES";

/// The list of trusted proxies from the value of the variable.
///
/// **An entry that is no address is an error and is not left out.** A list that
/// silently grows shorter stops believing a proxy, and then all devices behind
/// it count as one address; from the inside that looks healthy. So the start
/// stops and names the entry. An empty entry counts as unreadable too, and there
/// are no networks (`10.0.0.0/8`) on purpose: what is trusted is a host.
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

/// The address an attempt counts for.
///
/// Behind a proxy the peer is the proxy itself, and a limit on its address would
/// meet everybody at once. The proxy sets `X-Real-IP`. **The header is only
/// believed when the peer is in `vertraut`**: anybody else could give itself any
/// address with it and reset the limit at will.
///
/// The peer comes as `ip:port`; what counts is the address without the port, or
/// every new connection would be a new pair.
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
    // `[::1]:4711` and `1.2.3.4:4711`. An IPv6 address without brackets has
    // several colons and no port.
    if let Some(rest) = s.strip_prefix('[') {
        return rest.split(']').next().unwrap_or("").to_string();
    }
    if s.matches(':').count() == 1 {
        return s.split(':').next().unwrap_or("").to_string();
    }
    s.to_string()
}
