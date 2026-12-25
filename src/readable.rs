// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Whether a document can be read, without building it. A value of many small
//! parts takes a hundred times the memory of its text; here each part is read
//! and dropped before the next one.
//!
//! `serde::de::IgnoredAny` is no short cut: it skips what it does not want and
//! takes bytes that are no UTF-8, half a surrogate pair, a number too large and
//! any depth.

use serde_core::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::fmt;

/// Whether these bytes are one JSON document and nothing behind it.
pub fn is_document(body: &[u8]) -> bool {
    serde_json::from_slice::<Read>(body).is_ok()
}

/// A value that was read and dropped.
struct Read;

impl<'de> Deserialize<'de> for Read {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Read, D::Error> { d.deserialize_any(Reader) }
}

struct Reader;

impl<'de> Visitor<'de> for Reader {
    type Value = Read;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("a JSON value") }
    fn visit_unit<E>(self) -> Result<Read, E> { Ok(Read) }
    fn visit_bool<E>(self, _: bool) -> Result<Read, E> { Ok(Read) }
    fn visit_i64<E>(self, _: i64) -> Result<Read, E> { Ok(Read) }
    fn visit_u64<E>(self, _: u64) -> Result<Read, E> { Ok(Read) }
    fn visit_f64<E>(self, _: f64) -> Result<Read, E> { Ok(Read) }
    fn visit_str<E>(self, _: &str) -> Result<Read, E> { Ok(Read) }

    fn visit_seq<A: SeqAccess<'de>>(self, mut parts: A) -> Result<Read, A::Error> {
        while parts.next_element::<Read>()?.is_some() {}
        Ok(Read)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut parts: A) -> Result<Read, A::Error> {
        while parts.next_entry::<Read, Read>()?.is_some() {}
        Ok(Read)
    }
}
