// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Which bytes the service takes as a document, one row for each kind, and
//! what becomes of those it does not take.

mod common;

use common::*;
use maer_sync::readable::is_document;
use maer_sync::wege::{Anfrage, Antwort};
use serde_json::Value;

fn arrays(depth: usize) -> Vec<u8> { [vec![b'['; depth], vec![b']'; depth]].concat() }
fn objects(depth: usize) -> Vec<u8> { [b"{\"a\":".repeat(depth), b"0".to_vec(), vec![b'}'; depth]].concat() }
/// Arrays and objects in turn, `depth` levels in all.
fn mixed(depth: usize) -> Vec<u8> {
    let (mut open, mut close) = (vec![], vec![]);
    for n in 0..depth {
        open.extend_from_slice(if n % 2 == 0 { b"[" } else { b"{\"a\":" });
        close.push(if n % 2 == 0 { b']' } else { b'}' });
    }
    close.reverse();
    [open, b"0".to_vec(), close].concat()
}

/// What a document is called, its bytes, and whether it is taken.
fn table() -> Vec<(&'static str, Vec<u8>, bool)> {
    let mut rows = vec![
        ("arrays, 127 deep", arrays(127), true),
        ("arrays, 128 deep", arrays(128), false),
        ("objects, 127 deep", objects(127), true),
        ("objects, 128 deep", objects(128), false),
        ("arrays and objects in turn, 127 deep", mixed(127), true),
        ("arrays and objects in turn, 128 deep", mixed(128), false),
        ("400 digits", vec![b'9'; 400], false),
    ];
    let short: [(&'static str, &[u8], bool); 43] = [
        ("an object", b"{}", true),
        ("an array", b"[]", true),
        ("a text", b"\"x\"", true),
        ("null", b"null", true),
        ("true and false", b"[true,false]", true),
        ("a surrogate pair", b"\"\\ud83d\\ude00\"", true),
        ("the same key twice", b"{\"a\":1,\"a\":2}", true),
        ("blanks around", b" \t\r\n{ \"a\" : 1 } \n", true),
        ("the largest power of ten", b"1e308", true),
        ("a number too small to tell from zero", b"1e-999", true),
        ("zero with a large exponent", b"0e999999999999", true),
        ("30 digits", b"123456789012345678901234567890", true),
        ("bytes in a value that are no UTF-8", b"{\"a\":\"\xff\"}", false),
        ("bytes in a key that are no UTF-8", b"{\"\xc3\":1}", false),
        ("UTF-8 longer than it has to be", b"\"\xc0\x80\"", false),
        ("a surrogate as UTF-8", b"\"\xed\xa0\x80\"", false),
        ("half a surrogate pair", b"\"\\ud800\"", false),
        ("half a surrogate pair in a key", b"{\"\\ud800\":1}", false),
        ("the second half alone", b"\"\\udc00\"", false),
        ("a number too large", b"[1e309]", false),
        ("a number too large below zero", b"-1e999", false),
        ("text behind the document", b"{} x", false),
        ("a second document", b"{}{}", false),
        ("a NUL behind the document", b"{}\0", false),
        ("a byte order mark", b"\xef\xbb\xbf{}", false),
        ("blanks only", b"  ", false),
        ("NaN", b"NaN", false),
        ("Infinity", b"[Infinity]", false),
        ("a minus alone", b"-", false),
        ("a leading zero", b"01", false),
        ("a dot at the end", b"1.", false),
        ("a dot at the start", b".5", false),
        ("a plus", b"+1", false),
        ("a comma at the end of an array", b"[1,]", false),
        ("a comma at the end of an object", b"{\"a\":1,}", false),
        ("a key that is no text", b"{1:2}", false),
        ("a key without a value", b"{\"a\"}", false),
        ("a control character in a text", b"\"\x01\"", false),
        ("a control character in a key", b"{\"\n\":1}", false),
        ("an unknown escape", b"\"\\x\"", false),
        ("a document cut off", b"{\"a\":[1", false),
        ("the wrong bracket", b"[1}", false),
        ("a comment", b"{}//", false),
    ];
    rows.extend(short.map(|(name, body, taken)| (name, body.to_vec(), taken)));
    rows
}

fn request(h: &mut Host, method: &str, scope: &str, token: &str, held: Option<&str>, body: &[u8]) -> Antwort {
    let mut a = Anfrage::neu(method, "/v1/doc/stands").mit_frage(&format!("scope={scope}")).mit_kopf("x-maer-format", "1")
        .mit_kopf("authorization", &format!("Bearer {token}")).mit_kopf("x-maer-declared-shrink", "1").mit_koerper(body);
    if let Some(tag) = held { a = a.mit_kopf("if-match", tag); }
    a.client = Some(HERE.into());
    h.app.http(&a)
}

#[test]
fn each_kind_of_document_is_judged_as_recorded() {
    for (name, body, taken) in table() {
        assert_eq!(is_document(&body), taken, "{name}");
    }
}

#[test]
fn what_is_taken_comes_back_byte_for_byte() {
    let mut h = Host::new();
    let token = h.token();
    for (n, (name, body, _)) in table().into_iter().filter(|row| row.2).enumerate() {
        let scope = format!("s{n}");
        assert_eq!(request(&mut h, "PUT", &scope, &token, None, &body).status, 200, "{name}");
        let held = request(&mut h, "GET", &scope, &token, None, b"");
        assert_eq!((held.status, held.body), (200, body), "{name}");
    }
}

#[test]
fn what_is_not_taken_changes_nothing_and_says_so() {
    let mut h = Host::new();
    let token = h.token();
    let first = request(&mut h, "PUT", "g1", &token, None, b"{\"kept\":1}");
    assert_eq!(first.status, 200);
    let tag = first.kopf("etag").unwrap().to_string();
    for (name, body, _) in table().into_iter().filter(|row| !row.2) {
        h.lines();
        let refused = request(&mut h, "PUT", "g1", &token, Some(&tag), &body);
        assert_eq!((refused.status, refused.grund().as_deref()), (400, Some("the write is not readable as a document")), "{name}");
        assert!(refused.ansagen.is_empty(), "{name}");
        assert_eq!(h.lines().1, [format!("unreadable write from={HERE} owner=anna kind=stands scope=g1 bytes={}", body.len())], "{name}");
        let held = request(&mut h, "GET", "g1", &token, None, b"");
        assert_eq!((held.kopf("etag"), &held.body[..]), (Some(&tag[..]), &b"{\"kept\":1}"[..]), "{name}");
    }
    // The tag was good all the time: a document that can be read goes in with it.
    assert_eq!(request(&mut h, "PUT", "g1", &token, Some(&tag), b"[]").status, 200);
}

/// No body is the empty state and no document that cannot be read.
#[test]
fn an_empty_body_is_no_unreadable_document() {
    let mut h = Host::new();
    let token = h.token();
    h.lines();
    assert_eq!(request(&mut h, "PUT", "g1", &token, None, b"").status, 200);
    assert!(h.lines().1.is_empty());
}

/// Documents changed at random places, the same ones in every run: each is
/// judged as by reading it into a value.
#[test]
fn a_changed_document_is_judged_as_by_its_value() {
    let whole: [&[u8]; 3] = [
        b"{\"a\":[1,-2.5e3,true,null,\"x\\u00e4\\ud83d\\ude00\"],\"b\":{\"c\":\"\xc3\xa4\",\"d\":[]},\"e\":1e300}",
        b"[[[]],{},\"\\n\",0,12345678901234567890,{\"\":\"\"}]",
        b" {\"k\" : \"\xf0\x9f\x98\x80\" , \"l\": -0.0 } ",
    ];
    let pieces: [&[u8]; 24] = [b"[", b"]", b"{", b"}", b",", b":", b"\"", b"\\", b"\\u", b"d800", b"e", b"9", b"0", b"-", b".",
        b"\xff", b"\xc3", b"\xa0", b" ", b"\0", b"null", b"1e400", b"\"\"", b"\xed\xa0\x80"];
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut below = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    let mut seen = [0, 0];
    for _ in 0..200_000 {
        let mut body = whole[below(whole.len())].to_vec();
        for _ in 0..1 + below(3) {
            let at = below(body.len());
            match below(3) {
                0 => { body.remove(at); }
                1 => body[at] = below(256) as u8,
                _ => { body.splice(at..at, pieces[below(pieces.len())].iter().copied()); }
            }
        }
        let taken = serde_json::from_slice::<Value>(&body).is_ok();
        assert_eq!(is_document(&body), taken, "{:?}", String::from_utf8_lossy(&body));
        seen[usize::from(taken)] += 1;
    }
    assert!(seen.iter().all(|n| *n > 10_000), "refused and taken: {seen:?}");
}

/// The threads of the service have 2 MiB, what the standard library and the
/// runtime give one unless told otherwise. The deepest document needs less
/// than an eighth of it.
#[test]
fn the_deepest_document_needs_little_of_a_stack() {
    let deepest = [arrays(127), objects(127), mixed(127)].map(|body| (body, true));
    let deeper = [mixed(128), arrays(100_000), mixed(200_000)].map(|body| (body, false));
    for (body, taken) in deepest.into_iter().chain(deeper) {
        let small = std::thread::Builder::new().stack_size(2 * 1024 * 1024 / 8);
        assert_eq!(small.spawn(move || is_document(&body)).unwrap().join().unwrap(), taken);
    }
}
