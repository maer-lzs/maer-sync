// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Scheibe 3, reine Haelfte: Abdruecke, Kopfzeilen, und die Zerlegung der
//! gespeicherten Form.
//!
//! Der Kniff in diesem Werk: wo die scrypt-Rechnung stehen wird, steht hier
//! eine eingesetzte Ableitung. Fuer die Abweisungen wird sie so gewaehlt, dass
//! sie IMMER den richtigen Schluessel liefert. Was dann trotzdem abgewiesen
//! wird, wird von der Zerlegung abgewiesen und nicht vom Vergleich, und genau
//! das ist die Zusicherung, die geprueft gehoert.

use maer_sync::authorization as az;
use serde_json::Value;

fn lese() -> Value {
    let t = std::fs::read_to_string("vektoren/zeichen.json").expect("zeichen.json");
    serde_json::from_str(&t).expect("JSON")
}

fn text(v: &Value) -> Option<&str> { if v.is_null() { None } else { v.as_str() } }

#[test]
fn die_datei_traegt_alle_gruppen_und_den_einen_satz() {
    let v = lese();
    assert_eq!(v["DENIED"].as_str(), Some(az::DENIED),
               "der eine Satz muss auf beiden Seiten derselbe sein");
    for (name, soll) in [("token_digest", 6), ("caller_for", 12),
                         ("gespeicherte_formen", 2), ("unlesbare_formen", 8)] {
        assert_eq!(v[name].as_array().map(|a| a.len()), Some(soll), "Gruppe {name}");
    }
}

#[test]
fn abdruecke_von_zeichen_stimmen() {
    let v = lese();
    for f in v["token_digest"].as_array().unwrap() {
        assert_eq!(az::token_digest(f["token"].as_str().unwrap()),
                   f["digest"].as_str().unwrap(), "Abdruck von {:?}", f["token"]);
    }
}

#[test]
fn kopfzeilen_werden_gelesen_wie_von_der_python_seite() {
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
fn die_gespeicherte_form_wird_zerlegt_wie_sie_geschrieben_wurde() {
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
fn always(key: Vec<u8>) -> impl Fn(&str, &[u8], u64, u32, u32, usize) -> Option<Vec<u8>> {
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
            assert!(!az::secret_matches_with(stored, "anything", always(key)), "let through: {stored:?}");
        }
        assert!(!az::secret_matches_with(stored, "anything", always(vec![])), "let through: {stored:?}");
        assert!(!f["matches"].as_bool().unwrap());
    }
    assert!(offered >= forms.len(), "only {offered} keys were read out of the forms");
}

#[test]
fn an_empty_offer_is_refused_even_when_the_key_would_fit() {
    let v = lese();
    let stored = v["gespeicherte_formen"][0]["stored"].as_str().unwrap();
    let key = az::parse_stored(stored).unwrap().key;
    assert!(az::secret_matches_with(stored, "something", always(key.clone())), "the lever holds: this key fits");
    assert!(!az::secret_matches_with(stored, "", always(key.clone())));
    assert!(!az::secret_matches_with("", "something", always(vec![])));
}

#[test]
fn der_vergleich_sagt_ja_nur_beim_richtigen_schluessel() {
    let v = lese();
    let stored = v["gespeicherte_formen"][0]["stored"].as_str().unwrap();
    let echt = az::parse_stored(stored).unwrap().key;
    let richtig = |_: &str, _: &[u8], _: u64, _: u32, _: u32, _: usize| Some(echt.clone());
    assert!(az::secret_matches_with(stored, "hallo", richtig));

    // Gegenrichtung: ein Schluessel, der um EIN Byte abweicht, ist nein.
    let mut fast = echt.clone();
    let letztes = fast.len() - 1;
    fast[letztes] ^= 0x01;
    let knapp_daneben = |_: &str, _: &[u8], _: u64, _: u32, _: u32, _: usize| Some(fast.clone());
    assert!(!az::secret_matches_with(stored, "hallo", knapp_daneben));

    // Und eine Ableitung, die scheitert, ist ebenfalls nein und kein Fehler.
    let scheitert = |_: &str, _: &[u8], _: u64, _: u32, _: u32, _: usize| None;
    assert!(!az::secret_matches_with(stored, "hallo", scheitert));
}

// --------------------------------------------- Die echte Ableitung

#[test]
fn ein_von_python_erzeugter_hash_wird_von_rust_bestaetigt() {
    // DIE Probe dieser Scheibe. Die gespeicherten Formen in der Vektordatei
    // hat die Python-Seite mit ihrem scrypt erzeugt. Wenn Rust sie bestaetigt,
    // rechnen beide Seiten dieselbe Ableitung, und zwar an echten Zahlen und
    // nicht an einer eingesetzten Attrappe.
    let v = lese();
    let faelle = v["gespeicherte_formen"].as_array().unwrap();
    assert_eq!(faelle.len(), 2, "zwei echte Formen, sonst messe ich zu wenig");
    for f in faelle {
        let stored = f["stored"].as_str().unwrap();
        let secret = f["secret"].as_str().unwrap();
        assert!(az::secret_matches(stored, secret),
                "Rust bestaetigt Pythons Hash nicht: {secret}");
        assert!(!az::secret_matches(stored, &format!("{secret}x")),
                "ein falsches Geheimnis darf nicht passen");
        assert_eq!(f["passt"].as_bool().unwrap(), true);
        assert_eq!(f["passt_nicht"].as_bool().unwrap(), false);
    }
}

#[test]
fn rust_erzeugt_dieselbe_gespeicherte_form_wie_python() {
    // Die andere Richtung: nicht nur pruefen, sondern mit demselben Salz
    // dieselbe Zeichenkette erzeugen. Byte-gleich, Parameter eingeschlossen.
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
fn ein_leeres_geheimnis_ist_keins() {
    assert!(az::hash_secret("", &[0u8; 16]).is_err());
}

#[test]
fn ein_frisches_zeichen_ist_lang_genug_und_nie_zweimal_dasselbe() {
    let a = az::new_token().expect("Zufallsquelle");
    let b = az::new_token().expect("Zufallsquelle");
    assert_eq!(a.len(), 64, "32 Byte als Hex");
    assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(a, b, "zwei Zeichen hintereinander duerfen nicht gleich sein");
}
