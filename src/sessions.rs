// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! When an encrypted session ends, and which one gives way when there is no
//! room left.
//!
//! 1. The handshake is ANONYMOUS: with `NK` the caller proves nothing before it
//!    is inside, which is what protects the SIGN-IN. So everybody who reaches
//!    the service may ask for a session. **A cap alone does not answer that**: a
//!    stranger that keeps asking would push out real devices one by one, without
//!    a crash and without a line in the log. So the rule asks first whether a
//!    session ever carried a request that showed who asks. One that did not is a
//!    handshake and nothing more, and handshakes give way first.
//! 2. A session that ends must not look like a fault. The device answers with a
//!    new handshake and a second attempt, never with a sentence to a person.

/// An hour without a word. A device that works asks every 10 to 60 seconds and
/// never gets there.
pub const IDLE_SECONDS: f64 = 3600.0;
/// A session that never proved anything gets a MINUTE.
pub const UNPROVEN_IDLE_SECONDS: f64 = 60.0;
/// A day, also for a session that is never silent.
pub const MAX_AGE_SECONDS: f64 = 86400.0;
/// How many are held at once: a cap for anonymous callers.
pub const CAPACITY: usize = 4096;

pub const LIVE: &str = "live";
pub const IDLE: &str = "idle";
pub const OLD: &str = "old";

/// The numbers together, so a witness can lower them.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub idle_seconds: f64,
    pub unproven_idle_seconds: f64,
    pub max_age_seconds: f64,
    pub capacity: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            idle_seconds: IDLE_SECONDS,
            unproven_idle_seconds: UNPROVEN_IDLE_SECONDS,
            max_age_seconds: MAX_AGE_SECONDS,
            capacity: CAPACITY,
        }
    }
}

/// A session as the rules see it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sitzung {
    pub id: String,
    pub created_at: f64,
    pub last_used_at: f64,
    pub proven: bool,
}

/// Whether a session may still be used, and if not, why not.
///
/// `proven` has NO default on purpose: it would be a guess at the one input
/// here that security depends on.
///
/// The age is checked BEFORE the silence: a session can be both.
pub fn standing(created_at: f64, last_used_at: f64, now: f64, proven: bool, limits: &Limits)
    -> &'static str
{
    if now - created_at >= limits.max_age_seconds {
        return OLD;
    }
    let stille = if proven { limits.idle_seconds } else { limits.unproven_idle_seconds };
    if now - last_used_at >= stille {
        return IDLE;
    }
    LIVE
}

/// Which sessions go, so that ONE more fits.
///
/// **The unproven first.** "Least recently used" alone is wrong under the one
/// pressure this store really meets: every new session of a stranger is the
/// most recently used one, so only the strangers would survive.
///
/// **The limit of it:** a flood still competes with the first handshake of a
/// real device, which is unproven too. So a stranger can delay a sign-in, but
/// cannot push out a device that has signed in.
pub fn give_way(sessions: &[(String, f64, bool)], limits: &Limits) -> Vec<String> {
    if sessions.len() < limits.capacity {
        return Vec::new();
    }
    let surplus = sessions.len() - limits.capacity + 1;
    let mut order: Vec<&(String, f64, bool)> = sessions.iter().collect();
    // The unproven before the proven, then the least recently used in each group.
    // With the same key the order stays.
    order.sort_by(|a, b| {
        a.2.cmp(&b.2).then(a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    order.into_iter().take(surplus).map(|r| r.0.clone()).collect()
}

/// The names that fall NOW: everything that is not `live`, whether somebody
/// wants room or not.
pub fn sweep(sessions: &[Sitzung], now: f64, limits: &Limits) -> Vec<String> {
    sessions.iter()
        .filter(|s| standing(s.created_at, s.last_used_at, now, s.proven, limits) != LIVE)
        .map(|s| s.id.clone())
        .collect()
}

/// Everything that has to go, so that one more fits. ONE door, because the
/// ORDER is what matters: first the dead, then those that give way.
///
/// Take two proven sessions, silent for hours, and a real device in its
/// handshake, in a store for three. The other way round the device would be
/// thrown out, because a handshake gives way before a proven session and both
/// dead ones still hold their places. **A dead session must never cost a living
/// one its place.**
pub fn room_for_one(sessions: &[Sitzung], now: f64, limits: &Limits) -> Vec<String> {
    let mut tot: Vec<String> = sweep(sessions, now, limits);
    tot.sort();
    let lebend: Vec<(String, f64, bool)> = sessions.iter()
        .filter(|s| !tot.contains(&s.id))
        .map(|s| (s.id.clone(), s.last_used_at, s.proven))
        .collect();
    let mut aus = tot;
    aus.extend(give_way(&lebend, limits));
    aus
}
