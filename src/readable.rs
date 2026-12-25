// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Whether a document can be read. The answer is all that is wanted here,
//! nothing of the document is kept.

use serde_json::Value;

/// Whether these bytes are one JSON document and nothing behind it.
pub fn is_document(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body).is_ok()
}
