// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The key of the upgrade against published vectors.
//!
//! The numbers come from outside (RFC 3174 and RFC 6455) and know nothing of
//! this implementation. A SHA-1 worked out here would only show that the
//! service agrees with itself.

use maer_sync::aufstieg::{accept_key, sha1};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn sha1_gives_the_published_digests() {
    // RFC 3174, section 7.3, and the empty case of the same family.
    assert_eq!(hex(&sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    assert_eq!(hex(&sha1(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")),
               "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    // A million times 'a': checks the blocks and the length in bits, not only
    // the first block.
    let million = vec![b'a'; 1_000_000];
    assert_eq!(hex(&sha1(&million)), "34aa973cd4c4daa4f61eeb2bdbad27316534016f");
}

/// The places at which a padding goes wrong: 55 bytes (the length just fits into
/// the block), 56 (it no longer fits and takes a second one), 63 and 64 (the
/// edge of the block itself), and the same one round later at 119 to 128. An
/// implementation that is only checked with "abc" never shows it.
///
/// The eight numbers come from Python's `hashlib`, a third implementation.
#[test]
fn the_padding_is_right_at_every_edge_of_a_block() {
    let erwartet = [
        (55, "c1c8bbdc22796e28c0e15163d20899b65621d65a"),
        (56, "c2db330f6083854c99d4b5bfb6e8f29f201be699"),
        (63, "03f09f5b158a7a8cdad920bddc29b81c18a551f5"),
        (64, "0098ba824b5c16427bd7a1122a5a442a25ec644d"),
        (119, "ee971065aaa017e0632a8ca6c77bb3bf8b1dfc56"),
        (120, "f34c1488385346a55709ba056ddd08280dd4c6d6"),
        (127, "89d95fa32ed44a7c610b7ee38517ddf57e0bb975"),
        (128, "ad5b3fdbcb526778c2839d2f151ea753995e26a0"),
    ];
    for (n, will) in erwartet {
        assert_eq!(hex(&sha1(&vec![b'a'; n])), will, "{n} Byte");
    }
}

#[test]
fn the_key_of_the_upgrade_is_the_one_of_rfc_6455() {
    // RFC 6455, section 1.3: the caller sends this key and the service answers
    // with this value.
    assert_eq!(accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
}

/// A key with whitespace around it is the same key: headers come with a space
/// behind the colon.
#[test]
fn whitespace_around_the_key_changes_nothing() {
    assert_eq!(accept_key(" dGhlIHNhbXBsZSBub25jZQ== "),
               accept_key("dGhlIHNhbXBsZSBub25jZQ=="));
}
