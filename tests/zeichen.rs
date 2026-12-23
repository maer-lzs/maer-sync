// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Digests, headers and the parts of a stored form.
//!
//! Most cases replace the scrypt derivation. For a refusal it is chosen so that
//! it always gives the right key: what is refused all the same is refused by the
//! parts and not by the comparison.

use maer_sync::authorization as az;
use serde_json::Value;

fn lese() -> Value {
    let t = std::fs::read_to_string("vektoren/zeichen.json").expect("zeichen.json");
    serde_json::from_str(&t).expect("JSON")
}

fn text(v: &Value) -> Option<&str> { if v.is_null() { None } else { v.as_str() } }

#[test]
fn the_file_has_all_of_its_groups_and_the_one_sentence() {
    let v = lese();
    assert_eq!(v["DENIED"].as_str(), Some(az::DENIED),
               "der eine Satz muss auf beiden Seiten derselbe sein");
    for (name, soll) in [("token_digest", 6), ("caller_for", 12),
                         ("gespeicherte_formen", 2), ("unlesbare_formen", 8)] {
        assert_eq!(v[name].as_array().map(|a| a.len()), Some(soll), "Gruppe {name}");
    }
}

#[test]
fn digests_of_tokens_are_the_recorded_ones() {
    let v = lese();
    for f in v["token_digest"].as_array().unwrap() {
        assert_eq!(az::token_digest(f["token"].as_str().unwrap()),
                   f["digest"].as_str().unwrap(), "Abdruck von {:?}", f["token"]);
    }
}

#[test]
fn headers_are_read_as_recorded() {
    let v = lese();
    let bekannt = az::token_digest("gueltiges-zeichen");
    let sucher = |d: &str| if d == bekannt { Some("lzs".to_string()) } else { None };
    for f in v["caller_for"].as_array().unwrap() {
        let c = az::caller_for(text(&f["header"]), sucher);
        assert_eq!(c.owner.as_deref(), text(&f["owner"]), "Besitzer bei {:?}", f["header"]);
        assert_eq!(c.reason, f["reason"].as_str().unwrap(), "Satz bei {:?}", f["header"]);
        assert_eq!(c.authorized(), f["authorized"].as_bool().unwrap());
    }
}

#[test]
fn a_stored_form_comes_apart_as_it_was_written() {
    let v = lese();
    let p = &v["parameter"];
    for f in v["gespeicherte_formen"].as_array().unwrap() {
        let s = az::parse_stored(f["stored"].as_str().unwrap()).expect("lesbar");
        assert_eq!(s.n, p["n"].as_u64().unwrap());
        assert_eq!(s.r as u64, p["r"].as_u64().unwrap());
        assert_eq!(s.p as u64, p["p"].as_u64().unwrap());
        assert_eq!(s.salt.len() as u64, p["salt_bytes"].as_u64().unwrap());
        assert_eq!(s.key.len() as u64, p["key_bytes"].as_u64().unwrap());
    }
}

/// A derivation that always gives this key: what is refused all the same is
/// refused before the comparison.
fn always(key: Vec<u8>) -> impl Fn(&[u8], &[u8], u64, u32, u32, usize) -> Option<Vec<u8>> {
    move |_, _, _, _, _, _| Some(key.clone())
}

#[test]
fn an_unreadable_form_is_refused_whatever_the_derivation_says() {
    // Every field that reads as a key is offered as one, so the refusal cannot
    // come from a comparison with the wrong field.
    let v = lese();
    let forms = v["unlesbare_formen"].as_array().unwrap();
    let mut offered = 0;
    for f in forms {
        let stored = f["stored"].as_str().unwrap();
        for key in stored.split('$').filter_map(az::hex_lesen) {
            offered += usize::from(!key.is_empty());
            assert!(!az::matches_with(stored, b"anything", always(key)), "let through: {stored:?}");
        }
        assert!(!az::matches_with(stored, b"anything", always(vec![])), "let through: {stored:?}");
        assert!(!f["matches"].as_bool().unwrap());
    }
    assert!(offered >= forms.len(), "only {offered} keys were read out of the forms");
}

#[test]
fn an_empty_offer_is_refused_even_when_the_key_would_fit() {
    let v = lese();
    let stored = v["gespeicherte_formen"][0]["stored"].as_str().unwrap();
    let key = az::parse_stored(stored).unwrap().key;
    assert!(az::matches_with(stored, b"something", always(key.clone())), "the lever holds: this key fits");
    assert!(!az::matches_with(stored, b"", always(key.clone())));
    assert!(!az::matches_with("", b"something", always(vec![])));
}

#[test]
fn only_the_right_key_is_a_match() {
    let v = lese();
    let stored = v["gespeicherte_formen"][0]["stored"].as_str().unwrap();
    let echt = az::parse_stored(stored).unwrap().key;
    let richtig = |_: &[u8], _: &[u8], _: u64, _: u32, _: u32, _: usize| Some(echt.clone());
    assert!(az::matches_with(stored, b"hallo", richtig));

    // The other direction: a key that differs in one byte is a no.
    let mut fast = echt.clone();
    let letztes = fast.len() - 1;
    fast[letztes] ^= 0x01;
    let knapp_daneben = |_: &[u8], _: &[u8], _: u64, _: u32, _: u32, _: usize| Some(fast.clone());
    assert!(!az::matches_with(stored, b"hallo", knapp_daneben));

    // A derivation that fails is a no as well, and no error that reaches
    // the caller.
    let scheitert = |_: &[u8], _: &[u8], _: u64, _: u32, _: u32, _: usize| None;
    assert!(!az::matches_with(stored, b"hallo", scheitert));
}

// --------------------------------------------- The real derivation

#[test]
fn a_form_made_by_another_implementation_is_confirmed() {
    // The stored forms of the file were made by another implementation of scrypt.
    // When this one confirms them, both derive the same.
    let v = lese();
    let faelle = v["gespeicherte_formen"].as_array().unwrap();
    assert_eq!(faelle.len(), 2, "zwei echte Formen, sonst messe ich zu wenig");
    for f in faelle {
        let stored = f["stored"].as_str().unwrap();
        let secret = f["secret"].as_str().unwrap();
        assert!(az::secret_matches(stored, secret),
                "the stored form is not confirmed: {secret}");
        assert!(!az::secret_matches(stored, &format!("{secret}x")),
                "ein falsches Geheimnis darf nicht passen");
        assert_eq!(f["passt"].as_bool().unwrap(), true);
        assert_eq!(f["passt_nicht"].as_bool().unwrap(), false);
    }
}

#[test]
fn the_same_salt_makes_the_same_stored_form() {
    // The other direction: the same salt gives the same string, parameters
    // included.
    let v = lese();
    for f in v["gespeicherte_formen"].as_array().unwrap() {
        let stored = f["stored"].as_str().unwrap();
        let secret = f["secret"].as_str().unwrap();
        let salz = az::parse_stored(stored).expect("lesbar").salt;
        let unsere = az::hash_secret(secret, &salz).expect("ableitbar");
        assert_eq!(unsere, stored, "dieselbe Form, dieselben Bytes");
    }
}

#[test]
fn an_empty_secret_is_none() {
    assert!(az::hash_secret("", &[0u8; 16]).is_err());
}

#[test]
fn a_proof_of_another_length_is_not_stored() {
    for length in [0, 31, 33] { assert!(az::hash_proof(&vec![1; length], &[0u8; 16]).is_err(), "{length}"); }
}

/// The derivation counts in powers of two. A form that names another number was
/// not made here, and reading it as the next power below would confirm it.
#[test]
fn a_form_whose_number_is_no_power_of_two_fits_nothing() {
    let mut key = [0u8; 32];
    scrypt::scrypt(b"hello", &[5; 16], &scrypt::Params::new(4, 8, 1).unwrap(), &mut key).unwrap();
    let form = |n: u32| format!("scrypt${n}$8$1${}${}", az::hex(&[5; 16]), az::hex(&key));
    assert!(az::secret_matches(&form(16), "hello"), "or this measures nothing");
    for n in [0, 1, 17, 48] { assert!(!az::secret_matches(&form(n), "hello"), "{n}"); }
}

#[test]
fn hex_that_is_cut_off_or_foreign_is_no_bytes_at_all() {
    assert_eq!(az::hex_lesen(&az::hex(&[0, 1, 171, 255])), Some(vec![0, 1, 171, 255]));
    for bad in ["abc", "0", "0g", "g0", "+1", "\u{e4}"] {
        assert_eq!(az::hex_lesen(bad), None, "{bad:?}");
    }
    // An empty key would equal an empty derivation.
    assert!(!az::secret_matches("scrypt$32768$8$1$00$", "anything"));
}

#[test]
fn a_fresh_token_is_long_enough_and_never_the_same_twice() {
    let a = az::new_token().expect("Zufallsquelle");
    let b = az::new_token().expect("Zufallsquelle");
    assert_eq!(a.len(), 64, "32 Byte als Hex");
    assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(a, b, "zwei Zeichen hintereinander duerfen nicht gleich sein");
}
