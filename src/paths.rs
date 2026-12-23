// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Read a request path without knowing what any of it means.
//!
//! The service checks the FORM of a kind and of a scope, never whether it knows
//! them: a list of the known kinds would make every new one an update of the
//! service.

pub const VERSION: &str = "v1";

/// Short, lower case, no punctuation but a dash: a letter from a to z, then up
/// to 31 more of a to z, 0 to 9 and dash.
fn ist_name(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() || b.len() > 32 { return false; }
    if !b[0].is_ascii_lowercase() { return false; }
    b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// A scope is the name of a device today, so it may take more forms and may be
/// missing. It must only not be long enough to carry a load.
fn ist_bereich(s: &str) -> bool {
    if s.len() > 64 { return false; }
    s.as_bytes().iter().all(|c| {
        c.is_ascii_alphanumeric() || matches!(*c, b'.' | b'_' | b':' | b'-')
    })
}

fn teile(path: &str) -> Vec<&str> {
    path.split('/').filter(|p| !p.is_empty()).collect()
}

fn sorte_aus(path: &str, mitte: &str) -> Option<String> {
    let parts = teile(path);
    if parts.len() != 3 || parts[0] != VERSION || parts[1] != mitte {
        return None;
    }
    if ist_name(parts[2]) { Some(parts[2].to_string()) } else { None }
}

/// The kind of a document path, or None when it is none. A path that does not
/// fit is an ordinary 404 and no error.
pub fn parse_document_path(path: &str) -> Option<String> {
    sorte_aus(path, "doc")
}

/// The kind of a listing path. A listing gives names and versions, never
/// bodies.
pub fn parse_listing_path(path: &str) -> Option<String> {
    sorte_aus(path, "docs")
}

/// Whether a scope is fit for an address. The empty one is the ordinary case: a
/// document that is not kept per device has it.
pub fn valid_scope(scope: Option<&str>) -> bool {
    ist_bereich(scope.unwrap_or(""))
}

/// The catalog path of the addition katalog-1 to contract version 6: `/v1/katalog/<source>` for a
/// source the catalog knows, else None (a 404).
pub const KATALOG_PATH: &str = "/v1/katalog";

pub fn parse_katalog_path(path: &str) -> Option<String> {
    let parts = teile(path);
    if parts.len() != 3 || parts[0] != VERSION || parts[1] != "katalog" {
        return None;
    }
    crate::katalog::SOURCES.contains(&parts[2]).then(|| parts[2].to_string())
}
