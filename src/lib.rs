// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The Mär sync service as a library: everything it decides, and the wire
//! that carries it (`wire.rs`).
//!
//! Rules without a file, a socket or a clock: `admission`, `formats`, `frames`,
//! `handshake`, `identity`, `listeners`, `paths`, `readable`, `restore`, `sessions`,
//! `versions`, `versuche` and `writes`. The modules named like a rule with a
//! state behind it add what a rule cannot be: the store, the sessions with
//! their keys, the key file, the commands.

pub mod admission;
pub mod aufstieg;
pub mod befehle;
pub mod clock;
pub mod authorization;
pub mod contract;
pub mod formats;
pub mod frames;
pub mod handshake;
pub mod horcher;
pub mod katalog;
pub mod identity;
pub mod kennung;
pub mod listeners;
pub mod load;
pub mod paths;
pub mod protokoll;
pub mod readable;
pub mod restore;
pub mod sessions;
pub mod settings;
pub mod signin;
pub mod sitzungsladen;
pub mod store;
pub mod versions;
pub mod versuche;
pub mod wege;
pub mod wire;
pub mod writes;
