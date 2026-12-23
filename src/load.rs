// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! What one caller may take of the host before it has shown who it is, and
//! what all of them may take together.

/// How many of them, or of the requests a trusted proxy carries, one address
/// may have. A socket on `/v1/changes` counts for as long as it is open.
pub const PER_ADDRESS: usize = 64;
/// Bodies that are read or worked on at once: so much for callers that have not
/// shown who they are, and as much again for signed-in devices.
///
/// Both pots full, one of the bodies being stored (it stands there three times
/// for a moment) and all derivations running have to stay below `mem_limit` in
/// `compose.yaml`; a witness measures it.
pub const POT_BYTES: usize = 64 * 1024 * 1024;
/// How many derivations run at once, and what each of them takes.
pub const DERIVATIONS: usize = 2;
pub const DERIVATION_BYTES: usize = 32 * 1024 * 1024;
/// A handshake, and anything else that carries no document.
pub const SMALL_BODY: usize = 64 * 1024;
