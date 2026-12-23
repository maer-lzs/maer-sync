// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The form of what travels INSIDE a session.
//!
//! Two bytes for the length of the head, big endian, a small JSON head, then
//! the raw body. The body does not go through JSON: documents are most of the
//! traffic, and base64 would make each of them a third larger.

use serde_json::Value;

pub const LENGTH_BYTES: usize = 2;
pub const LONGEST_HEAD: usize = (1 << (8 * LENGTH_BYTES)) - 1;

/// These bytes are no frame. ONE error for every way to be wrong: the caller
/// gets the same answer, and telling them apart would describe the reader to
/// whoever probes it.
#[derive(Debug, PartialEq, Eq)]
pub struct NotAFrame(pub String);

impl std::fmt::Display for NotAFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The head as both sides write it: keys in order, no spaces. `serde_json`
/// orders them by itself, because its map is an ordered one.
pub fn head_bytes(head: &Value) -> Result<Vec<u8>, NotAFrame> {
    serde_json::to_vec(head).map_err(|e| NotAFrame(format!("the head is not writable: {e}")))
}

pub fn pack(head: &Value, body: &[u8]) -> Result<Vec<u8>, NotAFrame> {
    let encoded = head_bytes(head)?;
    if encoded.len() > LONGEST_HEAD {
        return Err(NotAFrame(
            "the head is longer than the length field can say".into(),
        ));
    }
    let mut out = Vec::with_capacity(LENGTH_BYTES + encoded.len() + body.len());
    out.extend_from_slice(&(encoded.len() as u16).to_be_bytes());
    out.extend_from_slice(&encoded);
    out.extend_from_slice(body);
    Ok(out)
}

pub fn unpack(frame: &[u8]) -> Result<(Value, Vec<u8>), NotAFrame> {
    if frame.len() < LENGTH_BYTES {
        return Err(NotAFrame("shorter than a length".into()));
    }
    let length = u16::from_be_bytes([frame[0], frame[1]]) as usize;
    let end = LENGTH_BYTES + length;
    if frame.len() < end {
        return Err(NotAFrame("the head is cut short".into()));
    }
    let head: Value = serde_json::from_slice(&frame[LENGTH_BYTES..end])
        .map_err(|_| NotAFrame("the head is not a head".into()))?;
    if !head.is_object() {
        return Err(NotAFrame("the head is not a head".into()));
    }
    Ok((head, frame[end..].to_vec()))
}

/// Like `unpack`, for a frame nobody needs afterwards: the body stays in the
/// memory of the frame instead of standing there twice.
pub fn unpack_owned(mut frame: Vec<u8>) -> Result<(Value, Vec<u8>), NotAFrame> {
    if frame.len() < LENGTH_BYTES {
        return Err(NotAFrame("shorter than a length".into()));
    }
    let end = LENGTH_BYTES + u16::from_be_bytes([frame[0], frame[1]]) as usize;
    let head = unpack(&frame[..end.min(frame.len())])?.0;
    frame.drain(..end);
    Ok((head, frame))
}

/// The headers of a head, their names in lower case, as they come off the wire.
pub fn headers_of(head: &Value) -> Result<std::collections::BTreeMap<String, String>, NotAFrame> {
    let mut aus = std::collections::BTreeMap::new();
    let Some(obj) = head.get("headers") else { return Ok(aus) };
    let Some(map) = obj.as_object() else {
        return Err(NotAFrame("the headers are not headers".into()));
    };
    for (k, v) in map {
        let Some(s) = v.as_str() else {
            return Err(NotAFrame("a header is not a pair of strings".into()));
        };
        aus.insert(k.to_lowercase(), s.to_string());
    }
    Ok(aus)
}

/// The methods a sealed request may carry.
pub const METHODS: [&str; 3] = ["GET", "PUT", "POST"];

/// Method, path, query and headers of the head of a request.
///
/// The target is cut at the FIRST `?`, the way a server cuts a request line,
/// and the query comes back as BYTES, because the rest of the service reads it
/// that way.
pub fn request_of(head: &Value)
    -> Result<(String, String, Vec<u8>, std::collections::BTreeMap<String, String>), NotAFrame>
{
    let method = head.get("method").and_then(|m| m.as_str()).unwrap_or("");
    if !METHODS.contains(&method) {
        return Err(NotAFrame("not a method this service takes".into()));
    }
    let Some(target) = head.get("target").and_then(|t| t.as_str()) else {
        return Err(NotAFrame("not a target".into()));
    };
    if !target.starts_with('/') {
        return Err(NotAFrame("not a target".into()));
    }
    let (pfad, frage) = match target.find('?') {
        Some(i) => (&target[..i], &target[i + 1..]),
        None => (target, ""),
    };
    Ok((method.to_string(), pfad.to_string(), frage.as_bytes().to_vec(), headers_of(head)?))
}
