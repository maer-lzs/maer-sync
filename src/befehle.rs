// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The commands of the operator.
//!
//! Names, arguments and exit codes are fixed in `vektoren/befehle.json`: a
//! schedule that runs the backup reads its exit code, and a code that moved
//! would turn a good backup into a failed one.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use crate::clock;
use crate::kennung::{adopt, make_new, read_key, standing};
use crate::identity::{ADOPT, fingerprint, public_of};
use crate::restore::{restore_verdict, RestoreVerdict};
use crate::settings;
use crate::store::{CopyBeside, Forgotten, Of, Removed, Store, StoreError};
pub use crate::store::Moment;

/// A setting, or the end of the command that reads it.
macro_rules! set {
    ($setting:expr) => {
        match $setting {
            Ok(v) => v,
            Err(e) => { eprintln!("{e}"); return settings::UNREADABLE.into(); }
        }
    };
}

/// Copy the store and rehearse its return **in the same run**. A copy nobody
/// ever opened is a file and not yet a backup, and a second step of its own
/// would be forgotten.
///
/// The sizes of the living store are read **before** the copy. A write that
/// lands in between shows as `differs` with the name of the document.
///
/// The copy is rehearsed BESIDE its target and takes the place only when it
/// came back fitting. A copy that opened but holds no documents proves
/// nothing: it is laid down where nothing lies yet, and never over a backup
/// that is there.
pub fn backup_and_rehearse(lebend: &Store, kopie: &str) -> RestoreVerdict {
    backup_and_rehearse_with(lebend, kopie, &mut |_| ())
}

/// The same, with something that happens at each moment of it. For witnesses:
/// that is where a device writes, or another run lays down a backup.
pub fn backup_and_rehearse_with(lebend: &Store, kopie: &str, at: &mut dyn FnMut(Moment)) -> RestoreVerdict {
    let first = one_backup(lebend, kopie, at);
    if first.outcome != crate::restore::DIFFERS {
        return first;
    }
    // A device may have written between the sizes and the copy: then the copy is
    // good and only the comparison is old. Once more, with sizes read anew. What
    // differs again is said, and the backup that was there stays.
    one_backup(lebend, kopie, at)
}

/// A new folder for one rehearsal, inside `parent`. It holds a copy of the
/// whole store for a moment, so only the user who runs the command can enter
/// it, from the moment it exists, and one that is already there is not taken.
pub fn rehearsal_folder(parent: &Path) -> std::io::Result<std::path::PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let name = crate::authorization::zufall(16).map_err(std::io::Error::other)?;
    let folder = parent.join(format!("maer-probe-{}", crate::authorization::hex(&name)));
    std::fs::DirBuilder::new().mode(0o700).create(&folder)?;
    Ok(folder)
}

fn one_backup(lebend: &Store, kopie: &str, at: &mut dyn FnMut(Moment)) -> RestoreVerdict {
    match rehearsed_copy(lebend, kopie, &mut || at(Moment::Counted)) {
        (urteil, Some(beside)) => {
            at(Moment::BackedUp);
            // A copy of nothing takes no place that is taken.
            let placed = if urteil.passed() { beside.put_in_place() } else { beside.put_where_nothing_lies().map(|_| ()) };
            match placed {
                Ok(()) => urteil,
                Err(e @ StoreError::Unsettled(_)) => restore_verdict(None, None, Some(&e.to_string())),
                Err(e) => restore_verdict(None, None, Some(&format!("the copy did not get written: {e}"))),
            }
        }
        (urteil, None) => urteil,
    }
}

/// The verdict, and the copy still beside its target when it may be kept: it
/// came back fitting, or neither it nor the store holds a document.
fn rehearsed_copy(lebend: &Store, kopie: &str, between: &mut dyn FnMut()) -> (RestoreVerdict, Option<CopyBeside>) {
    let none = |held: Option<&BTreeMap<String, i64>>, why: String| (restore_verdict(held, None, Some(&why)), None);
    let gesichert: BTreeMap<String, i64> = match lebend.sizes() {
        Ok(g) => g,
        Err(e) => return none(None, format!("the copy did not get written: {e}")),
    };
    between();
    let beside = match lebend.copy_beside(kopie) {
        Ok(c) => c,
        Err(e) => return none(None, format!("the copy did not get written: {e}")),
    };

    // Opened in a folder of its own, the way a return would open it, and through
    // the same check of its form as every store.
    let wegwerf = match rehearsal_folder(&std::env::temp_dir()) {
        Ok(w) => w,
        Err(e) => return none(Some(&gesichert), format!("the copy did not open as a store: {e}")),
    };
    let zurueck = wegwerf.join("restored.sqlite");
    let ergebnis = (|| -> Result<BTreeMap<String, i64>, String> {
        std::fs::copy(beside.path(), &zurueck).map_err(|e| e.to_string())?;
        let laden = Store::open(zurueck.to_str().unwrap_or(""), crate::store::DEFAULT_KEEP, None)
            .map_err(|e| format!("{e}"))?;
        laden.sizes().map_err(|e| format!("{e}"))
    })();
    let _ = std::fs::remove_dir_all(&wegwerf);

    let gelesen = match ergebnis {
        Err(e) => return none(Some(&gesichert), format!("the copy did not open as a store: {e}")),
        Ok(g) => g,
    };
    let urteil = restore_verdict(Some(&gesichert), Some(&gelesen), None);
    let kept = urteil.passed() || (gesichert.is_empty() && gelesen.is_empty());
    (urteil, kept.then_some(beside))
}

/// `backup <kopie.sqlite>`
pub fn befehl_backup(pfad: Option<&str>) -> i32 {
    let Some(pfad) = pfad.filter(|p| !p.is_empty()) else {
        eprintln!("usage: maer-sync backup <copy.sqlite>");
        return 2;
    };
    let laden = match Store::open_reading(&set!(settings::store())) {
        Ok(l) => l,
        Err(e) => { eprintln!("the store cannot be opened: {e}"); return 2; }
    };
    let urteil = backup_and_rehearse(&laden, pfad);
    println!("{}: {}", urteil.outcome, urteil.reason);
    if urteil.passed() { 0 } else { 1 }
}

/// `account <owner>`, the secret from the input.
///
/// **Never from the command line**: an argument stands in the list of processes
/// everybody on the host can read, and in the history of the shell.
pub fn befehl_account(owner: Option<&str>) -> i32 {
    let Some(owner) = owner.filter(|o| !o.is_empty()) else {
        eprintln!("usage: maer-sync account <owner>   (secret on stdin)");
        return 2;
    };
    let db = set!(settings::store());
    let mut roh = String::new();
    if std::io::stdin().read_to_string(&mut roh).is_err() {
        eprintln!("no secret given");
        return 2;
    }
    let geheimnis = roh.lines().next().unwrap_or("").to_string();
    if geheimnis.is_empty() {
        eprintln!("no secret given");
        return 2;
    }
    let mut laden = match Store::open(&db, crate::store::DEFAULT_KEEP, None) {
        Ok(l) => l,
        Err(e) => { eprintln!("the store cannot be opened: {e}"); return 2; }
    };
    match laden.create_account(owner, &geheimnis) {
        Err(e) => { eprintln!("refused: {e}"); 1 }
        Ok(()) => { println!("account {owner} laid down"); 0 }
    }
}

/// The name of an account as a piece of the name of a file. Letters, digits and
/// a few marks stand as they are, every other byte as `%` and its number, so no
/// name leads out of the folder and two names never read the same. One that is
/// too long for a file is cut and closed with `%~` and its digest.
fn name_in_file(owner: &str) -> String {
    const MOST: usize = 96;
    let whole: String = owner.bytes().map(|b| match b {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'_' | b'@' | b'-' => char::from(b).to_string(),
        b => format!("%{b:02X}"),
    }).collect();
    if whole.len() <= MOST { return whole; }
    format!("{}%~{}", &whole[..MOST / 3], crate::authorization::token_digest(owner))
}

/// How often a removal makes its backup before it gives up. A device writes for
/// a moment and is quiet again; an account that is written to through all of
/// these is in use.
pub const REMOVAL_TRIES: usize = 5;

/// What became of a removal.
pub enum Removal {
    /// There is no account of this name, and no document under it.
    Nobody,
    Done(Removed),
    /// Everything is as it was, for this reason.
    Refused(String),
}

/// Take away an account and everything under it, but only after a backup that
/// has rehearsed its own return: a slip in the name must not cost a history
/// there is no way back to.
///
/// **Only what the backup holds goes.** The service may be running, and what a
/// device writes after the copy was made is not in it. So the store compares the
/// two in the step that removes, and where they differ the backup is made anew.
///
/// **The backup guards documents that exist.** An empty store has nothing to
/// lose, and its rehearsal says `not measured` and not `fits`; looking only at
/// `passed` would refuse a harmless removal.
///
/// "The documents could not be read" is a third answer and never "there are
/// none": the account stays. It also stays when the backup did not reach its
/// place, since the answer names that file.
///
/// `at` is called at each moment of it. For witnesses: that is where a device
/// writes.
pub fn remove_with_backup(laden: &mut Store, owner: &str, kopie: &str, at: &mut dyn FnMut(Moment)) -> Removal {
    let mut why = String::new();
    for _ in 0..REMOVAL_TRIES {
        // Asked before the backup: without the account there is nothing to guard.
        match laden.knows(owner) {
            Ok(true) => {}
            Ok(false) => return Removal::Nobody,
            Err(e) => return Removal::Refused(format!("the store could not be read ({e})")),
        }
        if let Err(e) = laden.sizes() {
            return Removal::Refused(format!("the documents could not be read ({e})"));
        }
        let (urteil, copy) = rehearsed_copy(laden, kopie, &mut || at(Moment::Counted));
        let Some(copy) = copy else {
            why = format!("the safety backup did not verify ({})", urteil.reason);
            if urteil.outcome == crate::restore::DIFFERS { continue; }
            return Removal::Refused(why);
        };
        at(Moment::BackedUp);
        match laden.remove_account_held_in_with(owner, copy, &mut || at(Moment::Compared)) {
            Ok(Some(gone)) => return Removal::Done(gone),
            Ok(None) => why = format!("the account '{owner}' was written to during each of {REMOVAL_TRIES} backups; \
`reset` signs its devices out, or stop the service"),
            Err(e) => return Removal::Refused(e.to_string()),
        }
    }
    Removal::Refused(why)
}

/// `account-remove <owner>`. See `remove_with_backup`.
pub fn befehl_account_remove(owner: Option<&str>) -> i32 {
    let Some(owner) = owner.filter(|o| !o.is_empty()) else {
        eprintln!("usage: maer-sync account-remove <owner>");
        return 2;
    };
    let db = set!(settings::store());
    let kopie = format!("{db}.before-remove-{}-{}.sqlite", name_in_file(owner), clock::mark());
    let mut laden = match Store::open_existing(&db, crate::store::DEFAULT_KEEP, None) {
        Ok(l) => l,
        Err(e) => { eprintln!("the store cannot be opened: {e}"); return 2; }
    };
    let Removed { accounts, documents, backup } = match remove_with_backup(&mut laden, owner, &kopie, &mut |_| ()) {
        Removal::Done(gone) => gone,
        Removal::Nobody => { println!("no account named '{owner}', nothing removed"); return 0; }
        Removal::Refused(why) => { eprintln!("refused: {why}; nothing removed"); return 1; }
    };
    if accounts == 0 {
        println!("no account named '{owner}', but documents under that name dropped: {documents}; backup at {backup}");
    } else {
        println!("account {owner} removed, documents dropped: {documents} \
(its tokens fell with it); backup at {backup}");
    }
    if let Some(why) = text_that_stays(&laden) { eprintln!("{why}"); }
    0
}

/// What became of dropping older versions.
pub enum Forgetting {
    /// There is no account of this name, and no document under it.
    Nobody,
    /// Every document asked about has one version.
    Nothing,
    Done(Forgotten),
    /// Everything is as it was, for this reason.
    Refused(String),
}

/// Drop every version but the newest of the documents asked about, after a backup
/// that has rehearsed its own return.
///
/// **Only what the backup holds goes**, as with `remove_with_backup`. Here a
/// device that writes in between costs no new backup: what it wrote stays, and
/// `Forgotten::left` counts what is older by now and not in the backup. Only a
/// write while the copy is made lets it be made anew.
pub fn forget_with_backup(laden: &mut Store, of: &Of, kopie: &str, at: &mut dyn FnMut(Moment)) -> Forgetting {
    let mut why = String::new();
    for _ in 0..REMOVAL_TRIES {
        match laden.knows(of.owner).and_then(|known| Ok((known, laden.older(of)?.is_empty()))) {
            Ok((false, _)) => return Forgetting::Nobody,
            Ok((true, true)) => return Forgetting::Nothing,
            Ok((true, false)) => {}
            Err(e) => return Forgetting::Refused(format!("the store could not be read ({e})")),
        }
        let (urteil, copy) = rehearsed_copy(laden, kopie, &mut || at(Moment::Counted));
        let Some(copy) = copy else {
            why = format!("the safety backup did not verify ({})", urteil.reason);
            if urteil.outcome == crate::restore::DIFFERS { continue; }
            return Forgetting::Refused(why);
        };
        at(Moment::BackedUp);
        match laden.drop_older_held_in(of, copy, at) {
            Ok(Some(gone)) => return Forgetting::Done(gone),
            Ok(None) => why = "what was older is no longer in the store as the backup holds it".into(),
            Err(e) => return Forgetting::Refused(e.to_string()),
        }
    }
    Forgetting::Refused(why)
}

/// Why deleted text may still stand in the files of the store, or nothing when
/// it is out of them.
pub fn text_that_stays(laden: &Store) -> Option<String> {
    match laden.settle() {
        Ok(true) => None,
        Ok(false) => Some("the store is being read right now; the deleted text leaves its files \
with the next checkpoint of the service".into()),
        Err(e) => Some(format!("the deleted text may still stand in the files of the store: {e}")),
    }
}

/// `forget-versions <owner> [<kind> [<scope>]] [--yes]`. Without `--yes` it only
/// counts. `--yes` stands last, and no other word that begins like a switch is
/// taken for a name: a slip there must not widen what goes.
pub fn befehl_forget_versions(words: &[String]) -> i32 {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let (names, yes) = match words.split_last() {
        Some((&"--yes", names)) => (names, true),
        _ => (&words[..], false),
    };
    let of = match *names {
        [owner] => Of { owner, kind: None, scope: None },
        [owner, kind] => Of { owner, kind: Some(kind), scope: None },
        [owner, kind, scope] => Of { owner, kind: Some(kind), scope: Some(scope) },
        _ => Of { owner: "", kind: None, scope: None },
    };
    if of.owner.is_empty() || names.iter().any(|n| n.starts_with("--")) {
        eprintln!("usage: maer-sync forget-versions <owner> [<kind> [<scope>]] [--yes]");
        return 2;
    }
    let owner = of.owner;
    let db = set!(settings::store());
    let opened = if yes { Store::open_existing(&db, crate::store::DEFAULT_KEEP, None) } else { Store::open_reading(&db) };
    let mut laden = match opened {
        Ok(l) => l,
        Err(e) => { eprintln!("the store cannot be opened: {e}"); return 2; }
    };
    let nobody = || { eprintln!("no account named '{owner}'"); 1 };
    let nothing = || { println!("there are no older versions here, nothing to drop"); 0 };
    if !yes {
        let older = match laden.knows(owner).and_then(|known| Ok((known, laden.older(&of)?))) {
            Ok((false, _)) => return nobody(),
            Ok((true, older)) if older.is_empty() => return nothing(),
            Ok((true, older)) => older,
            Err(e) => { eprintln!("refused: the store could not be read ({e})"); return 1; }
        };
        for (kind, scope, n) in &older {
            let scope = if scope.is_empty() { "-".to_string() } else { crate::protokoll::field(scope) };
            println!("document={} scope={scope} older={n}", crate::protokoll::field(kind));
        }
        println!("{} older versions of {owner} would go, and nothing was changed. With --yes they go, after a \
backup of the whole store. That backup still holds them, and so does every backup made before.",
                 older.iter().map(|(_, _, n)| n).sum::<i64>());
        return 0;
    }
    let kopie = format!("{db}.before-forget-{}-{}.sqlite", name_in_file(owner), clock::mark());
    let Forgotten { versions, left, backup } = match forget_with_backup(&mut laden, &of, &kopie, &mut |_| ()) {
        Forgetting::Done(gone) => gone,
        Forgetting::Nobody => return nobody(),
        Forgetting::Nothing => return nothing(),
        Forgetting::Refused(why) => { eprintln!("refused: {why}; nothing was dropped"); return 1; }
    };
    if left > 0 {
        println!("older versions of {owner} that stay: {left}, written after the backup was made; \
run the command again to drop them");
    }
    println!("older versions of {owner} dropped: {versions}; the backup still holds what was dropped; \
delete it once the store is as you want it: {backup}");
    if let Some(why) = text_that_stays(&laden) { eprintln!("{why}"); }
    0
}

/// Where `health` asks: the address the service is bound to. A service bound to
/// ALL addresses, as in a container, is asked over the loopback.
///
/// A binding that cannot be read is `None` and no guessed port: a check that
/// asks just anywhere finds another service and calls this one healthy.
pub fn ziel_aus_bindung(bindung: &str) -> Option<std::net::SocketAddr> {
    let a: std::net::SocketAddr = bindung.trim().parse().ok()?;
    let ip = match a.ip() {
        std::net::IpAddr::V4(v) if v.is_unspecified() => std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
        std::net::IpAddr::V6(v) if v.is_unspecified() => std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST),
        andere => andere,
    };
    Some(std::net::SocketAddr::new(ip, a.port()))
}

/// Whether an answer to `/v1/health` is a healthy one: status 200 AND the body
/// this service gives there. Another service on the same port answers 200 too.
pub fn gesund(antwort: &[u8]) -> bool {
    let text = String::from_utf8_lossy(antwort);
    let mut zeilen = text.lines();
    let status_ok = zeilen.next()
        .map(|z| z.starts_with("HTTP/1.1 200") || z.starts_with("HTTP/1.0 200"))
        .unwrap_or(false);
    let koerper = text.split("\r\n\r\n").nth(1).unwrap_or("");
    let koerper_ok = serde_json::from_str::<serde_json::Value>(koerper.trim())
        .ok()
        .and_then(|v| v.get("ok").and_then(|o| o.as_bool()))
        .unwrap_or(false);
    status_ok && koerper_ok
}

/// `health`: asks the running service for `/v1/health`, 0 for healthy, 1 for
/// everything else.
///
/// **For the container**, which holds this program and nothing else, so it asks
/// itself. Written out over TCP: one request, one answer, three seconds.
pub fn befehl_health() -> i32 {
    let bindung = set!(settings::bind());
    let Some(ziel) = ziel_aus_bindung(&bindung) else {
        eprintln!("not healthy: MAER_SYNC_BIND is not an address: {bindung}");
        return 1;
    };
    match gesundheit_fragen(ziel, std::time::Duration::from_secs(3)) {
        Ok(satz) => { println!("{satz}"); 0 }
        Err(satz) => { eprintln!("{satz}"); 1 }
    }
}

/// The question to `ziel`, without the environment: `Ok` with the sentence for
/// healthy, `Err` with the reason for everything else. No step of it waits
/// longer than `frist`.
pub fn gesundheit_fragen(ziel: std::net::SocketAddr, frist: std::time::Duration) -> Result<String, String> {
    use std::io::{Read as _, Write as _};
    let mut leitung = std::net::TcpStream::connect_timeout(&ziel, frist)
        .map_err(|e| format!("not healthy: nothing answers on {ziel}: {e}"))?;
    let _ = leitung.set_read_timeout(Some(frist));
    let _ = leitung.set_write_timeout(Some(frist));
    let frage = format!("GET /v1/health HTTP/1.1\r\nHost: {ziel}\r\nConnection: close\r\n\r\n");
    leitung.write_all(frage.as_bytes())
        .map_err(|e| format!("not healthy: the question did not go out: {e}"))?;
    let mut antwort = Vec::new();
    let _ = leitung.take(4096).read_to_end(&mut antwort);
    if gesund(&antwort) {
        Ok(format!("healthy: {ziel}"))
    } else {
        let erste = String::from_utf8_lossy(&antwort).lines().next().unwrap_or("").to_string();
        Err(format!("not healthy: {ziel} answered {erste:?}"))
    }
}

/// `reset <owner>`: a one-time password for an account whose password is lost.
///
/// **The service makes it, not the operator**, and shows it exactly once. It is
/// only good for a change: a sign-in with it answers 428, no token comes of it,
/// and the device asks for a new password at once. Every token of the account
/// is withdrawn. The operator knows this password, so it must never become the
/// key of the feed credentials; the form `secret` the account falls back to
/// prevents that.
pub fn befehl_reset(owner: Option<&str>) -> i32 {
    let Some(owner) = owner.filter(|o| !o.is_empty()) else {
        eprintln!("usage: maer-sync reset <owner>");
        return 2;
    };
    let mut laden = match Store::open_existing(&set!(settings::store()), crate::store::DEFAULT_KEEP, None) {
        Ok(l) => l,
        Err(e) => { eprintln!("the store cannot be opened: {e}"); return 2; }
    };
    match laden.zuruecksetzen(owner) {
        Err(e) => { eprintln!("refused: {e}"); 1 }
        Ok(None) => { eprintln!("no account named '{owner}'"); 1 }
        Ok(Some(einmal)) => {
            println!("one-time password for {owner}: {einmal}");
            println!("it only changes the password; every token of {owner} is withdrawn");
            0
        }
    }
}

/// `after-restore`: once, after a store came back from a copy of the disk.
///
/// A copy that `backup` made says so itself, and its first write needs no
/// command. It happens under the lock every write takes, so it holds beside a
/// running service; run twice, it costs numbers and nothing else. It signs nobody
/// out: what happened after the copy was made, the store cannot know. It names the
/// accounts, and the operator decides.
pub fn befehl_after_restore() -> i32 {
    let mut laden = match Store::open_existing(&set!(settings::store()), crate::store::DEFAULT_KEEP, None) {
        Ok(l) => l,
        Err(e) => { eprintln!("the store cannot be opened: {e}"); return 2; }
    };
    match laden.raise_versions() {
        Err(e) => { eprintln!("refused: {e}"); return 1; }
        Ok(()) => println!("from here on every document gets versions no device has seen; nothing else was changed"),
    }
    match laden.owners() {
        Err(e) => { eprintln!("the accounts cannot be read: {e}"); 1 }
        Ok(owners) if owners.is_empty() => 0,
        Ok(owners) => {
            println!("the passwords and sign-ins of the copy count again, also those ended since it was made; to end them: maer-sync reset <owner>");
            println!("accounts: {}", owners.iter().map(|o| crate::protokoll::field(o)).collect::<Vec<_>>().join(" "));
            0
        }
    }
}

/// `devices <owner>`: for every device the form of its last sign-in.
///
/// An account may take the key of its feed credentials from the password only
/// when, since the change, no device has signed in with a password the service
/// knows. The forms: `proof` (version 6), `secret` (version 5), `move` (the
/// move of the account), `change` (a change), `reset` (a change after the
/// one-time password), `own-token` (no sign-in: a device that got a token by a
/// backup took one of its own).
pub fn befehl_devices(owner: Option<&str>) -> i32 {
    let Some(owner) = owner.filter(|o| !o.is_empty()) else {
        eprintln!("usage: maer-sync devices <owner>");
        return 2;
    };
    let laden = match Store::open_reading(&set!(settings::store())) {
        Ok(l) => l,
        Err(e) => { eprintln!("the store cannot be opened: {e}"); return 2; }
    };
    let konto = match laden.konto(owner) {
        Ok(Some(k)) => k,
        Ok(None) => { eprintln!("no account named '{owner}'"); return 1; }
        Err(e) => { eprintln!("refused: {e}"); return 1; }
    };
    let umgezogen = konto.umgezogen.map(|t| format!("{t:.0}")).unwrap_or_else(|| "not yet".into());
    println!("account {owner}: form={} set-by-operator={} moved-at={umgezogen}",
             konto.form, if konto.betreiber { "yes" } else { "no" });
    match laden.geraete(owner) {
        Err(e) => { eprintln!("refused: {e}"); 1 }
        Ok(g) if g.is_empty() => { println!("no device has signed in since version 6"); 0 }
        Ok(g) => {
            for (geraet, form, zeit) in g {
                let name = if geraet.is_empty() { "-".to_string() } else { crate::protokoll::field(&geraet) };
                println!("device={name} form={form} at={zeit:.0}");
            }
            0
        }
    }
}

/// What a changed key costs. An app may take the service with the new key for
/// another one and start over, and then what only the device held is gone.
fn cost_of_another_key(before: &str) -> String {
    format!("it answered as {before} before. EVERY device that pinned that one \
will refuse this service until somebody accepts the new key, and an app may then start over \
and lose what only that device held, its listening history for example. If you still have the \
old key file, put it back instead and run `{ADOPT}`.")
}

/// `key`, `key --adopt`, `key --new`: who this service is. Showing it is the
/// ordinary case and changes nothing, so it is the form without a switch.
pub fn befehl_key(uebernehmen: bool, neu: bool) -> i32 {
    if uebernehmen && neu {
        eprintln!("--adopt takes the key that is there, --new makes one. Not both.");
        return 2;
    }
    let db = set!(settings::store());
    let pfad = set!(settings::key(&db));
    if !uebernehmen && !neu {
        return show_key(&db, &pfad);
    }
    let mut laden = match Store::open(&db, crate::store::DEFAULT_KEEP, None) {
        Ok(l) => l,
        Err(e) => { eprintln!("the store cannot be opened: {e}"); return 2; }
    };

    if uebernehmen {
        return match adopt(&mut laden, &pfad) {
            Err(e) => { eprintln!("refused: {}", e.0); 1 }
            Ok((gefunden, war)) => {
                println!("this service now answers as {gefunden}");
                if let Some(w) = war.filter(|w| *w != gefunden) {
                    println!("{}", cost_of_another_key(&w));
                }
                0
            }
        };
    }
    match make_new(&mut laden, &pfad) {
        Err(e) => { eprintln!("refused: {}", e.0); 1 }
        Ok(made) => {
            println!("a new identity was made: {}", made.fingerprint);
            if let Some(w) = made.before {
                println!("{}", cost_of_another_key(&w));
            }
            if let Some(b) = made.kept {
                println!("the previous key file was kept at {b}, not overwritten");
            }
            match made.unsettled {
                None => 0,
                Some(why) => { eprintln!("{why}"); 1 }
            }
        }
    }
}

/// `key` without a switch only reads: it lays down no store, records nothing,
/// and does not say it had.
fn show_key(db: &str, pfad: &Path) -> i32 {
    let privat = match read_key(pfad) {
        Ok(p) => p,
        Err(e) => { eprintln!("refused: {}", e.0); return 1; }
    };
    let gefunden = match privat.map(|p| fingerprint(&public_of(&p))).transpose() {
        Ok(g) => g,
        Err(e) => { eprintln!("refused: {e}"); return 1; }
    };
    // A store that is not there remembers nothing. One that is there and does
    // not answer is something else.
    let gemerkt = if Path::new(db).try_exists().unwrap_or(true) {
        match Store::open_reading(db).and_then(|s| s.remembered_key()) {
            Ok(g) => g,
            Err(e) => { eprintln!("refused: the store cannot be read: {e}"); return 1; }
        }
    } else {
        None
    };
    let urteil = standing(gefunden.as_deref(), gemerkt.as_deref(), pfad);
    println!("key file: {}", pfad.display());
    println!("fingerprint: {}", gefunden.as_deref().unwrap_or("none here"));
    println!("this store expects: {}", gemerkt.as_deref().unwrap_or("nothing yet"));
    if urteil.name == "remember" {
        println!("this store has never recorded a key; the next start of the service records this one");
    } else {
        println!("{}", urteil.reason);
    }
    if urteil.may_serve { 0 } else { 1 }
}
