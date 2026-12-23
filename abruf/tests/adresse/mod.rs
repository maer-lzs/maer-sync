// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The address of a request read back, for the fakes and for the witnesses
//! of what was asked. The program writes addresses and never reads one.

/// The query parameters of an address, decoded ('+' as space).
pub fn decode_params(url: &str) -> Vec<(String, String)> {
    let Some((_, q)) = url.split_once('?') else { return vec![] };
    let dec = |s: &str| {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'+' => { out.push(b' '); i += 1; }
                b'%' if i + 2 < b.len() => {
                    match std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                        Some(v) => { out.push(v); i += 3; }
                        None => { out.push(b'%'); i += 1; }
                    }
                }
                c => { out.push(c); i += 1; }
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    q.split('&').filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') { Some((k, v)) => (dec(k), dec(v)), None => (dec(p), String::new()) })
        .collect()
}
