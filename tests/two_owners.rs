// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! Two accounts with the same kinds, the same scopes and the same device, so
//! nothing but the owner tells their rows apart. With one account in the store
//! a question that forgets the owner still finds the right rows.

mod common;

use common::*;
use maer_sync::authorization::token_digest;
use maer_sync::horcher::Tat;
use maer_sync::signin::{NewPassword, Offer};
use maer_sync::store::{Anmeldung, Store};
use serde_json::{json, Value};

/// A host with a second account and a token for each. The account is laid
/// beside the first with the same stored form: nothing is derived for it.
fn two() -> (Host, [(&'static str, String); 2]) {
    let h = Host::new();
    let db = &h.app.store.db;
    db.execute("INSERT INTO accounts (owner, secret, made_at) SELECT 'bodo', secret, made_at FROM accounts WHERE owner='anna'", []).unwrap();
    let tokens = ["anna", "bodo"].map(|owner| {
        let token = format!("token-of-{owner}");
        db.execute("INSERT INTO tokens (digest, owner, device, made_at) VALUES (?1, ?2, 'd', 1.0)", [&token_digest(&token), owner]).unwrap();
        (owner, token)
    });
    (h, tokens)
}

/// What one owner should have in one scope: every version that is kept.
#[derive(Default, Clone)]
struct Kept { versions: Vec<i64>, body: String, format: i64 }

#[test]
fn documents_of_one_name_under_two_owners_never_meet() {
    let (mut h, tokens) = two();
    h.app.store.keep = 3;
    let listeners = tokens.clone().map(|(_, token)| h.listener(&token).0.id);
    let mut kept: [[Kept; 2]; 2] = Default::default();
    // Who writes into which scope. The first runs ahead of the second and drops
    // versions the second still holds; then the second does the same.
    for (n, (who, scope)) in [(0, 0), (0, 0), (1, 0), (0, 0), (0, 0), (0, 0), (1, 1), (1, 1), (0, 1), (1, 0), (1, 1), (1, 1), (0, 0)].into_iter().enumerate() {
        let (owner, token) = &tokens[who];
        let k = &mut kept[who][scope];
        let (body, format) = (format!("{{\"{owner}\": {n}}}"), if who == 0 { "1" } else { "2" });
        let next = k.versions.last().map_or(1, |v| v + 1);
        let mut a = maer_sync::wege::Anfrage::neu("PUT", "/v1/doc/stands").mit_frage(&format!("scope=g{scope}"))
            .mit_kopf("x-maer-format", format).mit_kopf("authorization", &format!("Bearer {token}")).mit_koerper(body.as_bytes());
        if let Some(v) = k.versions.last() { a = a.mit_kopf("if-match", &v.to_string()); }
        let gab = h.app.http(&a);
        assert_eq!((gab.status, gab.kopf("etag")), (200, Some(next.to_string().as_str())), "write {n} by {owner}");
        k.versions.push(next);
        if k.versions.len() > 3 { k.versions.remove(0); }
        (k.body, k.format) = (body, format.parse().unwrap());

        let [news] = gab.ansagen.as_slice() else { panic!("write {n}: {:?}", gab.ansagen) };
        let heard: Vec<(String, Value)> = h.app.zustellen(news).into_iter().map(|(id, tat)| {
            let Tat::SendeText(t) = tat else { panic!("write {n}: {tat:?}") };
            (id, serde_json::from_str(&t).unwrap())
        }).collect();
        assert_eq!(heard, [(listeners[who].clone(), json!({ "kind": "stands", "scope": format!("g{scope}"), "version": next.to_string() }))]);

        let mut sizes = std::collections::BTreeMap::new();
        for ((owner, token), scopes) in tokens.iter().zip(&kept) {
            let mut listed = vec![];
            for (scope, k) in scopes.iter().enumerate() {
                let scope = format!("g{scope}");
                assert_eq!(h.app.store.versions(owner, "stands", &scope).unwrap(), k.versions, "write {n}: {owner} {scope}");
                let got = h.plain("GET", "/v1/doc/stands", &format!("scope={scope}"), token, b"");
                let Some(last) = k.versions.last() else { assert_eq!(got.status, 404); continue };
                assert_eq!((got.status, String::from_utf8(got.body.clone()).unwrap()), (200, k.body.clone()), "write {n}: {owner} {scope}");
                assert_eq!((got.kopf("etag"), got.kopf("x-maer-format")), (Some(last.to_string().as_str()), Some(k.format.to_string().as_str())));
                listed.push(json!({ "scope": scope, "version": last.to_string(), "format": k.format }));
                for v in &k.versions { sizes.insert(format!("{owner}/stands/{scope}/{v}"), ()); }
            }
            let list = h.plain("GET", "/v1/docs/stands", "", token, b"").als_json().unwrap();
            assert_eq!(list, json!({ "kind": "stands", "documents": listed }), "write {n}: the list of {owner}");
        }
        assert!(h.app.store.sizes().unwrap().keys().eq(sizes.keys()), "write {n}: the names for a return");
    }
}

/// Every row of an account, in every table that has an owner.
fn rows_of(store: &Store, owner: &str) -> Vec<String> {
    let mut all = vec![];
    let mut tables = 0;
    let names: Vec<String> = store.db.prepare("SELECT name FROM sqlite_master WHERE type='table'").unwrap()
        .query_map([], |r| r.get(0)).unwrap().map(|n| n.unwrap()).collect();
    for table in names {
        let mut s = store.db.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let columns: Vec<String> = s.column_names().into_iter().map(str::to_string).collect();
        let Some(at) = columns.iter().position(|c| c == "owner") else { continue };
        tables += 1;
        let mut rows = s.query([]).unwrap();
        while let Some(r) = rows.next().unwrap() {
            if r.get::<_, String>(at).unwrap() == owner {
                all.push((0..columns.len()).map(|i| format!("{table}.{}={:?} ", columns[i], r.get_ref(i).unwrap())).collect());
            }
        }
    }
    assert_eq!(tables, 4, "accounts, tokens, documents, sign_ins: a new one needs its place in this witness");
    all.sort();
    all
}

/// Whatever happens to one account moves its own rows and none of the other.
#[test]
fn what_happens_to_one_account_leaves_every_row_of_the_other() {
    let (mut h, tokens) = two();
    for (owner, token) in &tokens {
        h.app.store.db.execute("INSERT INTO sign_ins VALUES (?1, 'd', 'secret', 1.0)", [owner]).unwrap();
        assert_eq!(h.plain("PUT", "/v1/doc/stands", "scope=g1", token, b"{}").status, 200);
    }
    // The other one has moved, with a salt of its own.
    h.app.store.db.execute("UPDATE accounts SET form='proof', salt=?1, rounds=600001, moved_at=3.0 WHERE owner='bodo'", ["0b".repeat(16)]).unwrap();
    h.app.store.db.execute("UPDATE sign_ins SET form='proof', at=2.0 WHERE owner='bodo'", []).unwrap();
    let change = || NewPassword { salt: vec![7; 16], rounds: 600_000, proof: vec![9; 32] };
    let sign_in = |s: &mut Store, offer: Offer, new: Option<NewPassword>| {
        let check = s.sign_in_check("anna", "d", offer, new).unwrap();
        assert!(matches!(s.sign_in_finish(check.derive()).unwrap(), Anmeldung::Zeichen(_)));
    };
    let steps: [(&str, &dyn Fn(&mut Store)); 4] = [
        ("a change of password", &|s| sign_in(s, Offer::Secret(SECRET.into()), Some(change()))),
        ("a sign-in", &|s| sign_in(s, Offer::Proof(vec![9; 32]), None)),
        ("a reset", &|s| { s.zuruecksetzen("anna").unwrap().unwrap(); }),
        ("the end of the account", &|s| assert_eq!(s.remove_account("anna").unwrap(), (1, 1))),
    ];
    let other = rows_of(&h.app.store, "bodo");
    assert_eq!(other.len(), 4, "{other:?}");
    for (what, step) in steps {
        let own = rows_of(&h.app.store, "anna");
        step(&mut h.app.store);
        assert_ne!(rows_of(&h.app.store, "anna"), own, "{what} does something");
        assert_eq!(rows_of(&h.app.store, "bodo"), other, "{what}");

        let s = &mut h.app.store;
        let account = s.konto("bodo").unwrap().unwrap();
        assert_eq!((account.form.as_str(), account.betreiber, account.umgezogen), ("proof", false, Some(3.0)), "{what}");
        assert_eq!(s.geraete("bodo").unwrap(), [("d".to_string(), "proof".to_string(), 2.0)], "{what}");
        let salt = s.salz_fuer("bodo").unwrap();
        assert_eq!((salt.salt, salt.rounds, salt.form), (vec![0x0b; 16], 600_001, "proof"), "{what}");
        assert_eq!(s.owner_of_token(&token_digest(&tokens[1].1)).unwrap().as_deref(), Some("bodo"), "{what}");
        assert_eq!(s.grund_des_rueckzugs(&token_digest(&tokens[1].1)).unwrap(), None, "{what}");
        assert_eq!(h.plain("GET", "/v1/doc/stands", "scope=g1", &tokens[1].1, b"").status, 200, "{what}");
        assert_eq!(h.plain("GET", "/v1/doc/stands", "scope=g1", &tokens[0].1, b"").status, 401, "{what}: its own token fell");
    }
    assert!(rows_of(&h.app.store, "anna").is_empty(), "nothing of it is left");
}
