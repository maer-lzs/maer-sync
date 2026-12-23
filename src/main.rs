// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The program: the commands of the operator, the settings, and the address the
//! service listens on. Everything behind an accepted connection is `wire.rs`.
//!
//! **No `#[tokio::main]`:** the feature `macros` would bring a crate to save
//! one line, so the runtime is built by hand.

use std::sync::Arc;
use tokio::net::TcpListener;

use maer_sync::befehle;
use maer_sync::kennung::{key_path, open_identity};
use maer_sync::store::{Store, DEFAULT_KEEP};
use maer_sync::wege::{read_settings, App, GRENZE, PLAIN_WAYS};
use maer_sync::wire::Dienst;

/// A line to stdout, at once: whoever reads along does not wait for a buffer.
fn zeile_schreiben(zeile: &str) {
    use std::io::Write;
    let aus = std::io::stdout();
    let mut l = aus.lock();
    let _ = writeln!(l, "{zeile}");
    let _ = l.flush();
}

/// The commands of the operator, and `serve` as the default without one.
///
/// Names, arguments and **exit codes** are fixed in `vektoren/befehle.json`.
fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let wort = |i: usize| args.get(i).map(|s| s.as_str());
    match wort(0) {
        Some("backup") =>
            return std::process::ExitCode::from(befehle::befehl_backup(wort(1)) as u8),
        Some("account") =>
            return std::process::ExitCode::from(befehle::befehl_account(wort(1)) as u8),
        Some("account-remove") =>
            return std::process::ExitCode::from(befehle::befehl_account_remove(wort(1)) as u8),
        Some("health") =>
            return std::process::ExitCode::from(befehle::befehl_health() as u8),
        Some("reset") =>
            return std::process::ExitCode::from(befehle::befehl_reset(wort(1)) as u8),
        Some("devices") =>
            return std::process::ExitCode::from(befehle::befehl_devices(wort(1)) as u8),
        Some("key") => {
            let hat = |f: &str| args.iter().any(|a| a == f);
            return std::process::ExitCode::from(
                befehle::befehl_key(hat("--adopt"), hat("--new")) as u8);
        }
        Some("--help") | Some("-h") | Some("help") => {
            // Name the form and leave with 0. It must never start the service.
            println!("usage: maer-sync [serve|backup <copy.sqlite>|account <owner>|\
account-remove <owner>|reset <owner>|devices <owner>|health|key [--adopt|--new]]");
            println!();
            println!("The Mar sync service and its operator commands.");
            println!("  serve            run the service (the default with no command)");
            println!("  backup PATH      copy the store and rehearse the restore");
            println!("  account OWNER    lay down an account (secret on stdin)");
            println!("  account-remove OWNER");
            println!("  health           ask the running service, exit 0 when it answers well");
            println!("  reset OWNER      a one-time password that only changes the password");
            println!("  devices OWNER    how each device of an account signed in last");
            println!("  key [--adopt|--new]");
            return std::process::ExitCode::SUCCESS;
        }
        Some("serve") | None => {}
        Some(anderes) => {
            eprintln!("no such command: {anderes}");
            eprintln!("usage: maer-sync [serve|backup <copy.sqlite>|account <owner>|\
account-remove <owner>|reset <owner>|devices <owner>|health|key [--adopt|--new]]");
            return std::process::ExitCode::from(2);
        }
    }

    let wo = std::env::var("MAER_SYNC_DB").unwrap_or_else(|_| "maer-sync.sqlite".into());
    let adresse = std::env::var("MAER_SYNC_BIND").unwrap_or_else(|_| "127.0.0.1:8081".into());
    // Before everything else: a list that cannot be read stops the start instead
    // of growing shorter silently (see `versuche::vertraute_aus`).
    let vertraut = match maer_sync::versuche::vertraute_aus(
        std::env::var(maer_sync::versuche::VERTRAUT_VAR).ok().as_deref())
    {
        Ok(v) => v,
        Err(satz) => {
            eprintln!("{satz}");
            return std::process::ExitCode::from(6);
        }
    };

    let mut laden = match Store::open(&wo, DEFAULT_KEEP, None) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("the store {wo} cannot be opened: {e}");
            return std::process::ExitCode::from(2);
        }
    };
    // The identity is opened HERE and not in `App`: making one has consequences
    // for every device, so it belongs where a service is put together on purpose. A
    // service that cannot say who it is must not come up.
    let pfad = key_path(Some(&wo));
    let (privat, abdruck) = match open_identity(&mut laden, &pfad) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("{}", e.0);
            return std::process::ExitCode::from(3);
        }
    };

    let mut app = App::neu(laden).mit_kennung(privat, &abdruck);
    let settings = {
        // A value that is no text at all is as unreadable as a wrong word.
        let of = |name: &str| std::env::var_os(name).map(|v| v.to_string_lossy().into_owned());
        read_settings(of(PLAIN_WAYS).as_deref(), of(GRENZE).as_deref())
    };
    for sentence in &settings.unread { eprintln!("{sentence}"); }
    app.plain_ways = settings.plain_ways;
    app.max_body_bytes = settings.max_body_bytes;
    // The catalog (addition katalog-1 to contract version 6), read only; without the variable the
    // service carries none and answers its paths with 404.
    if let Some(k) = std::env::var("MAER_SYNC_KATALOG").ok().filter(|k| !k.is_empty()) {
        app = app.mit_katalog(&k);
    }
    eprintln!("trusting X-Real-IP from: {}",
              vertraut.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", "));
    app.vertraute_proxys = vertraut;
    let dienst = match Dienst::new(app, Box::new(zeile_schreiben)) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("the store cannot be prepared: {e}");
            return std::process::ExitCode::from(2);
        }
    };

    let laufzeit = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("the runtime cannot be built: {e}");
            return std::process::ExitCode::from(4);
        }
    };

    laufzeit.block_on(async move {
        let horcht = match TcpListener::bind(&adresse).await {
            Ok(h) => h,
            Err(e) => {
                eprintln!("{adresse} cannot be listened on: {e}");
                return std::process::ExitCode::from(5);
            }
        };
        // The address it got: with port 0 the host chooses one.
        eprintln!("serving on {}", horcht.local_addr().map(|a| a.to_string()).unwrap_or(adresse));
        loop {
            let (strom, wer) = match horcht.accept().await {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("a connection could not be accepted: {e}");
                    // The usual cause stays for a while; asking again at once
                    // would only spin.
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    continue;
                }
            };
            tokio::spawn(Arc::clone(&dienst).serve(strom, wer));
        }
    })
}
