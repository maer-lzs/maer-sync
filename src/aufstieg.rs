// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The upgrade from HTTP to the socket: `Sec-WebSocket-Accept`.
//!
//! **Why SHA-1 is written out here.** `tokio-tungstenite` without its default
//! features has no `handshake` module and brings no `sha1`; the feature would
//! bring more crates for forty lines.
//!
//! **Nothing is protected by it.** RFC 6455, section 4.2.2, has the service
//! append a fixed, public GUID to the key of the caller and give back the
//! digest. Everybody can compute that, and that is the purpose: it shows that
//! the other side understood the upgrade and that no cache answered. What does
//! protect is Noise in `handshake.rs`, and nothing there is written by hand.
//!
//! The vectors in `tests/aufstieg.rs` are the published ones: RFC 3174 for
//! SHA-1, RFC 6455 for the upgrade.

use crate::wege::base64;

/// The fixed GUID of RFC 6455, section 1.3. Part of the protocol, not a choice.
pub const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// The answer to `Sec-WebSocket-Key`.
pub fn accept_key(schluessel: &str) -> String {
    let mut roh = schluessel.trim().as_bytes().to_vec();
    roh.extend_from_slice(GUID.as_bytes());
    base64(&sha1(&roh))
}

/// SHA-1 as RFC 3174 describes it.
pub fn sha1(daten: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];

    // Padding: one set bit, zeros, then the length in BITS as 64 bit big endian.
    let mut nachricht = daten.to_vec();
    let bits = (daten.len() as u64) * 8;
    nachricht.push(0x80);
    while nachricht.len() % 64 != 56 {
        nachricht.push(0);
    }
    nachricht.extend_from_slice(&bits.to_be_bytes());

    for block in nachricht.chunks(64) {
        let mut w = [0u32; 80];
        for (i, vier) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([vier[0], vier[1], vier[2], vier[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, wort) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a.rotate_left(5)
                .wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wort);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut aus = [0u8; 20];
    for (i, wort) in h.iter().enumerate() {
        aus[i * 4..i * 4 + 4].copy_from_slice(&wort.to_be_bytes());
    }
    aus
}
