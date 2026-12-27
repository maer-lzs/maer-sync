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
use tokio::net::{lookup_host, TcpListener, TcpSocket};

use maer_sync::befehle;
use maer_sync::kennung::open_identity;
use maer_sync::settings;
use maer_sync::store::{Store, DEFAULT_KEEP};
use maer_sync::wege::App;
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
    let args = match settings::arguments() {
        Ok(a) => a,
        Err(satz) => {
            eprintln!("{satz}");
            return std::process::ExitCode::from(2);
        }
    };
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
        Some("forget-versions") =>
            return std::process::ExitCode::from(befehle::befehl_forget_versions(&args[1..]) as u8),
        Some("after-restore") =>
            return std::process::ExitCode::from(befehle::befehl_after_restore() as u8),
        Some("key") => {
            let hat = |f: &str| args.iter().any(|a| a == f);
            return std::process::ExitCode::from(
                befehle::befehl_key(hat("--adopt"), hat("--new")) as u8);
        }
        Some("--help") | Some("-h") | Some("help") => {
            // Name the form and leave with 0. It must never start the service.
            println!("usage: maer-sync [serve|backup <copy.sqlite>|account <owner>|\
account-remove <owner>|reset <owner>|devices <owner>|forget-versions <owner> [<kind> [<scope>]] [--yes]|after-restore|health|key [--adopt|--new]]");
            println!();
            println!("The Mar sync service and its operator commands.");
            println!("  serve            run the service (the default with no command)");
            println!("  backup PATH      copy the store and rehearse the restore");
            println!("  account OWNER    lay down an account (secret on stdin)");
            println!("  account-remove OWNER");
            println!("  health           ask the running service, exit 0 when it answers well");
            println!("  reset OWNER      a one-time password that only changes the password");
            println!("  devices OWNER    how each device of an account signed in last");
            println!("  forget-versions OWNER [KIND [SCOPE]] [--yes]");
            println!("                   only the newest version of each document stays, after a backup;");
            println!("                   without --yes it only counts");
            println!("  after-restore    once, after a store came back from a copy that `backup` did not make");
            println!("  key [--adopt|--new]");
            return std::process::ExitCode::SUCCESS;
        }
        Some("serve") | None => {}
        Some(anderes) => {
            eprintln!("no such command: {anderes}");
            eprintln!("usage: maer-sync [serve|backup <copy.sqlite>|account <owner>|\
account-remove <owner>|reset <owner>|devices <owner>|forget-versions <owner> [<kind> [<scope>]] [--yes]|after-restore|health|key [--adopt|--new]]");
            return std::process::ExitCode::from(2);
        }
    }

    // Before everything else: a value that cannot be read stops the start instead
    // of standing for its default, and a list instead of growing shorter silently.
    let settings::Serve { store: wo, bind: adresse, key: pfad, catalog, trusted, switches } = match settings::serve() {
        Ok(s) => s,
        Err(satz) => {
            eprintln!("{satz}");
            return std::process::ExitCode::from(settings::UNREADABLE);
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
    let (privat, abdruck) = match open_identity(&mut laden, &pfad) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("{}", e.0);
            return std::process::ExitCode::from(3);
        }
    };

    let mut app = App::neu(laden).mit_kennung(privat, &abdruck);
    for sentence in &switches.unread { eprintln!("{sentence}"); }
    app.plain_ways = switches.plain_ways;
    app.max_body_bytes = switches.max_body_bytes;
    // The catalog (addition katalog-1 to contract version 6), read only; without
    // one its paths answer 404.
    if let Some(k) = catalog { app = app.mit_katalog(&k); }
    eprintln!("trusting X-Real-IP from: {}",
              trusted.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", "));
    app.vertraute_proxys = trusted;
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
        let horcht = match listen(&adresse).await {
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

/// Listens on the first address the name stands for that can be had. What is set
/// on the socket holds for every connection it takes.
async fn listen(name: &str) -> std::io::Result<TcpListener> {
    let mut last = std::io::Error::new(std::io::ErrorKind::InvalidInput, "the name stands for no address");
    for address in lookup_host(name).await? {
        let one = || {
            let socket = if address.is_ipv4() { TcpSocket::new_v4() } else { TcpSocket::new_v6() }?;
            socket.set_reuseaddr(true)?;
            socket.set_send_buffer_size(maer_sync::load::SYSTEM_HOLDS)?;
            socket.bind(address)?;
            socket.listen(1024)
        };
        match one() {
            Ok(l) => return Ok(l),
            Err(e) => last = e,
        }
    }
    Err(last)
}
