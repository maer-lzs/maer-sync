// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Who is waiting to hear that something has changed. Only the bookkeeping: the
//! socket is in `horcher` and `main`, and so is the sending.
//!
//! **A listener that has gone is dropped, and nothing is repeated.** An
//! announcement makes things FASTER and is never the only truth: a device that
//! missed one catches up when it asks next. A queue for absent devices would
//! grow for nothing.

use std::collections::BTreeMap;

/// The names of the open connections of every owner.
#[derive(Debug, Default)]
pub struct Listeners {
    nach_besitzer: BTreeMap<String, Vec<String>>,
}

impl Listeners {
    pub fn new() -> Self { Self::default() }

    pub fn add(&mut self, owner: &str, verbindung: &str) {
        self.nach_besitzer.entry(owner.to_string()).or_default().push(verbindung.to_string());
    }

    /// Take a connection off. An owner without one is dropped too, or the list
    /// would grow with every device that was ever here.
    pub fn remove(&mut self, owner: &str, verbindung: &str) {
        let leer = match self.nach_besitzer.get_mut(owner) {
            None => return,
            Some(wartend) => {
                if let Some(i) = wartend.iter().position(|v| v == verbindung) {
                    wartend.remove(i);
                }
                wartend.is_empty()
            }
        };
        if leer { self.nach_besitzer.remove(owner); }
    }

    pub fn count(&self, owner: &str) -> usize {
        self.nach_besitzer.get(owner).map_or(0, |v| v.len())
    }

    /// Who hears about a change of this owner.
    pub fn audience(&self, owner: &str) -> Vec<String> {
        self.nach_besitzer.get(owner).cloned().unwrap_or_default()
    }

    /// How many owners are held. For witnesses: it shows that nothing stays behind.
    pub fn owners(&self) -> usize { self.nach_besitzer.len() }
}
