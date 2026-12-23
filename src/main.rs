// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The wire: here the decisions meet the network.
//!
//! Everything that is decided stands in the library and is witnessed without a
//! network. Here is only what cannot be had without one:
//!
//! - **Reading a body.** One that breaks off, or is shorter than announced, can
//!   only be told here. `wege.rs` gets a WHOLE body or none.
//! - **The upgrade to a socket.** The headers, the key, the 101.
//! - **Carrying an announcement away.** `wege.rs` puts it into the answer.
//!
//! **No `#[tokio::main]`:** the feature `macros` would bring a crate to save
//! one line, so the runtime is built by hand.

use std::collections::HashMap;
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use hyper::body::{Body, Bytes, Frame, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::TcpListener;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tokio::sync::Semaphore;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, Message, Role, WebSocketConfig};
use tokio_tungstenite::WebSocketStream;

use maer_sync::aufstieg::accept_key;
use maer_sync::befehle;
use maer_sync::clock;
use maer_sync::horcher::{Tat, Wort};
use maer_sync::load::{self, NotRead, Place, Places, Pot};
use maer_sync::kennung::{key_path, open_identity};
use maer_sync::protokoll::{Access, Art, Zeile};
use maer_sync::store::{Store, DEFAULT_KEEP};
use maer_sync::wege::{busy, read_settings, Anfrage, Ansage, Antwort, App, Step, GRENZE, PLAIN_WAYS};

/// A body that is there in one piece. `http-body-util` would be a crate more
/// for these lines.
struct Voll(Option<Bytes>);

impl Body for Voll {
    type Data = Bytes;
    type Error = Infallible;
    fn poll_frame(mut self: Pin<&mut Self>, _: &mut Context<'_>)
        -> Poll<Option<Result<Frame<Bytes>, Self::Error>>>
    {
        Poll::Ready(self.0.take().map(|b| Ok(Frame::data(b))))
    }
}

/// The running service: the decisions, and the wires somebody listens on.
struct Dienst {
    app: Mutex<App>,
    /// A way out for every open listener, under the name the listener itself has.
    /// **Apart from the list in `App`**: that one is a decision and can be checked
    /// without a network, this one is a wire.
    draehte: Mutex<HashMap<String, UnboundedSender<Tat>>>,
    /// Memory for bodies, apart for callers that have shown who they are: what
    /// strangers send never takes the place of a signed-in device.
    unproven: Pot,
    proven: Pot,
    /// So many derivations at once; the others wait their turn.
    derivations: Semaphore,
    /// Places per address behind a trusted proxy, where every connection comes
    /// from the proxy and only the request says for whom.
    behind_proxy: Arc<Places>,
    trusted: Vec<std::net::IpAddr>,
    /// Whether the sentence about an untrusted proxy has been said.
    proxy_said: std::sync::atomic::AtomicBool,
}

impl Dienst {
    /// The place of a request that comes through a trusted proxy; None where
    /// the connection itself has one for its address already.
    ///
    /// A peer that names a caller but is not trusted is a proxy nobody has told
    /// this service about. Said once: every device behind it then counts as one
    /// address, for the places and for the failed sign-ins.
    fn place_for(&self, von: &str, kopfzeilen: &std::collections::BTreeMap<String, String>)
        -> Result<Option<Place>, Antwort>
    {
        use std::sync::atomic::Ordering;
        let peer = von.parse::<std::net::SocketAddr>().ok().map(|a| a.ip());
        let named = kopfzeilen.get("x-real-ip").map(|s| s.as_str());
        if peer.is_some_and(|p| self.trusted.contains(&p)) {
            let address = maer_sync::versuche::adresse_aus(Some(von), named, &self.trusted);
            return self.behind_proxy.take(Some(&address)).map(Some).ok_or_else(busy);
        }
        if named.is_some() && !self.proxy_said.swap(true, Ordering::Relaxed) {
            zeile_schreiben(&format!("{} WARNING maer.sync X-Real-IP from a peer that is not trusted is ignored; \
if that is your proxy, name it in {}, or all devices behind it count as one address",
                clock::stamp(), maer_sync::versuche::VERTRAUT_VAR));
        }
        Ok(None)
    }

    /// Ask the decisions something, and write the lines it left.
    ///
    /// The lines are taken before anybody else can ask: a line taken later
    /// could be the line of another request, and would be written with the
    /// time this one took.
    fn decide<T>(&self, begin: std::time::Instant, ask: impl FnOnce(&mut App) -> T) -> T {
        let (said, lines) = {
            let mut app = self.app.lock().unwrap();
            (ask(&mut app), std::mem::take(&mut app.protokoll))
        };
        for line in &lines { zeile_ausgeben(line, begin); }
        said
    }

    /// Give announcements to everybody who listens for their owner.
    ///
    /// The caller holds the service, from the write to the last wire: sealing
    /// counts the messages of a session, so they have to go out in the order
    /// they were sealed in. Nothing here waits, the wires take any number.
    ///
    /// A wire that is gone is dropped and nothing is repeated: an announcement
    /// makes things faster and is never the only truth.
    fn ansagen_austeilen(&self, app: &mut App, ansagen: &[Ansage]) {
        for ansage in ansagen {
            let zustellungen = app.zustellen(ansage);
            let mut draehte = self.draehte.lock().unwrap();
            for (id, tat) in zustellungen {
                if draehte.get(&id).is_some_and(|w| w.send(tat).is_err()) {
                    draehte.remove(&id);
                }
            }
        }
    }
}

/// A line to stdout, at once: whoever reads along does not wait for a buffer.
fn zeile_schreiben(zeile: &str) {
    use std::io::Write;
    let aus = std::io::stdout();
    let mut l = aus.lock();
    let _ = writeln!(l, "{zeile}");
    let _ = l.flush();
}

/// The access line of a request the decision never saw: its body broke off or
/// was too large, there was no place for it, or it is an upgrade.
fn zugriff_schreiben(von: &str, method: &str, pfad: &str, status: u16, grund: &str,
                     beginn: std::time::Instant)
{
    let line = Zeile::zugriff(&Access {
        from: von, session: None, inner: false, method, path: pfad, scope: "", status,
        reason: Some(grund),
    });
    zeile_ausgeben(&line, beginn);
}

/// One line with its time, and an access with how long it took.
fn zeile_ausgeben(z: &Zeile, beginn: std::time::Instant) {
    let dauer = if z.art == Art::Zugriff {
        format!(" ms={}", beginn.elapsed().as_millis())
    } else { String::new() };
    zeile_schreiben(&format!("{} {} maer.sync {}{}", clock::stamp(), z.stufe.name(), z.satz, dauer));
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
    app.vertraute_proxys = vertraut.clone();
    // The decoy is a derivation too. Made here, the first sign-in with an
    // unknown name costs what every other one costs, and nobody waits for it.
    if let Err(e) = app.store.decoy() {
        eprintln!("the store cannot be prepared: {e}");
        return std::process::ExitCode::from(2);
    }
    let largest = app.max_body_bytes;
    let dienst = Arc::new(Dienst {
        app: Mutex::new(app),
        draehte: Mutex::new(HashMap::new()),
        unproven: Pot::for_bodies(largest),
        proven: Pot::for_bodies(largest),
        derivations: Semaphore::new(load::DERIVATIONS),
        behind_proxy: Places::of(usize::MAX, load::PER_ADDRESS),
        trusted: vertraut,
        proxy_said: false.into(),
    });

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
        let connections = Places::of(load::CONNECTIONS, load::PER_ADDRESS);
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
            let address = wer.ip().to_string();
            let from_proxy = dienst.trusted.contains(&wer.ip());
            let Some(place) = connections.take((!from_proxy).then_some(address.as_str())) else {
                continue;
            };
            let place = Arc::new(place);
            let dienst = Arc::clone(&dienst);
            tokio::spawn(async move {
                // With the brackets an IPv6 address needs: without them its port
                // reads as part of the address, and every connection would be
                // counted as an address of its own.
                let von = wer.to_string();
                let dienen = service_fn(move |anfrage| {
                    bedienen(Arc::clone(&dienst), anfrage, von.clone(), Arc::clone(&place))
                });
                // Without `with_upgrades` the connection would end with the 101.
                if let Err(e) = http1::Builder::new()
                    .timer(TokioTimer::new())
                    .header_read_timeout(load::HEAD_WAIT)
                    .serve_connection(TokioIo::new(strom), dienen)
                    .with_upgrades()
                    .await
                {
                    // A caller that simply leaves is no fault of the host.
                    let text = e.to_string();
                    if !text.contains("closed") && !text.contains("reset") {
                        eprintln!("connection from {}: {text}", wer.ip());
                    }
                }
            });
        }
    })
}

/// A request from the wire. The upgrade first, then the ordinary paths.
async fn bedienen(dienst: Arc<Dienst>, anfrage: Request<Incoming>, von: String, connection: Arc<Place>)
    -> Result<Response<Voll>, Infallible>
{
    let beginn = std::time::Instant::now();
    let kopfzeilen: std::collections::BTreeMap<String, String> = anfrage.headers().iter()
        .map(|(k, v)| (k.as_str().to_ascii_lowercase(),
                       v.to_str().unwrap_or("").to_string()))
        .collect();

    let method = anfrage.method().as_str().to_string();
    let pfad = anfrage.uri().path().to_string();
    let held = match dienst.place_for(&von, &kopfzeilen) {
        Ok(p) => (connection, p),
        Err(gab) => {
            zugriff_schreiben(&von, &method, &pfad, gab.status, "too many at once from this address", beginn);
            return Ok(hinaus(gab));
        }
    };

    if ist_aufstieg(&kopfzeilen) {
        return Ok(aufsteigen(dienst, anfrage, kopfzeilen, von, held, beginn));
    }

    let frage = anfrage.uri().query().unwrap_or("").as_bytes().to_vec();
    let allowed = { dienst.app.lock().unwrap().allowance(&method, &pfad, &kopfzeilen) };
    let pot = if allowed.proven { &dienst.proven } else { &dienst.unproven };
    let angekuendigt = kopfzeilen.get("content-length").and_then(|v| v.parse::<usize>().ok());

    let read = match load::read(anfrage.into_body(), allowed.limit, angekuendigt, pot, allowed.pace()).await {
        Ok(k) => k,
        Err(NotRead::Busy) => {
            let gab = busy();
            zugriff_schreiben(&von, &method, &pfad, gab.status, "no memory left for this body", beginn);
            return Ok(hinaus(gab));
        }
        Err(NotRead::Incomplete) => {
            let satz = satz_unvollstaendig(&pfad);
            zugriff_schreiben(&von, &method, &pfad, 400, satz.1, beginn);
            return Ok(einfach(400, satz));
        }
        Err(NotRead::TooLarge) => {
            let satz = satz_zu_gross(&pfad);
            zugriff_schreiben(&von, &method, &pfad, 413, satz.1, beginn);
            return Ok(einfach(413, satz));
        }
    };

    let step = dienst.decide(beginn, |app| {
        let step = app.begin(Anfrage {
            method, path: pfad, query: frage, headers: kopfzeilen,
            body: read.bytes, innen: false, client: Some(von), sitzung: None, adresse: None,
        });
        if let Step::Done(gab) = &step {
            dienst.ansagen_austeilen(app, &gab.ansagen);
        }
        step
    });
    drop(read.share);
    let gab = match step {
        Step::Done(gab) => gab,
        // A task of its own, so it comes to its end when the caller leaves: the
        // attempt counts as under way until `finish`.
        Step::Derive(mut parked) => {
            let dienst = Arc::clone(&dienst);
            let done = tokio::spawn(async move {
                let check = parked.check.take();
                let turn = dienst.derivations.acquire().await;
                let checked = match check {
                    Some(c) => tokio::task::spawn_blocking(move || c.derive()).await.ok(),
                    None => None,
                };
                drop(turn);
                dienst.decide(beginn, |app| {
                    let gab = app.finish(*parked, checked);
                    dienst.ansagen_austeilen(app, &gab.ansagen);
                    gab
                })
            }).await;
            match done {
                Ok(gab) => gab,
                Err(_) => return Ok(einfach(500, ("reason", "the sign-in did not come to an end"))),
            }
        }
    };
    drop(held);
    Ok(hinaus(gab))
}

/// An answer of the service on its way out.
fn hinaus(gab: Antwort) -> Response<Voll> {
    let mut bau = Response::builder().status(gab.status);
    for (k, v) in &gab.headers {
        bau = bau.header(k.as_str(), v.as_str());
    }
    bau.body(Voll(Some(Bytes::from(gab.body)))).expect("the answer is well formed")
}

/// The sentences for a body that broke off or was too large, by path. They
/// stand HERE because only here it can be noticed.
fn satz_unvollstaendig(pfad: &str) -> (&'static str, &'static str) {
    match pfad {
        "/v1/session" | "/v2/session" => ("reason", "the handshake broke off mid request"),
        "/v1/token" | "/v1/password" => ("reason", "the request ended before it was whole"),
        _ => ("reason", "the write ended before the body did"),
    }
}

fn satz_zu_gross(pfad: &str) -> (&'static str, &'static str) {
    match pfad {
        "/v1/session" | "/v2/session" => ("reason", "a handshake is not this large"),
        "/v1/token" | "/v1/password" => ("reason", "the request is larger than this host takes"),
        _ => ("reason", "the document is larger than this host takes"),
    }
}

fn einfach(status: u16, (feld, satz): (&str, &str)) -> Response<Voll> {
    let koerper = serde_json::json!({ feld: satz }).to_string();
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .header("content-length", koerper.len().to_string())
        .body(Voll(Some(Bytes::from(koerper))))
        .expect("the answer is well formed")
}

// ------------------------------------------------------------ The upgrade

fn ist_aufstieg(kopfzeilen: &std::collections::BTreeMap<String, String>) -> bool {
    let sagt = |name: &str, wort: &str| kopfzeilen.get(name)
        .map(|v| v.to_ascii_lowercase().split(',').any(|t| t.trim() == wort))
        .unwrap_or(false);
    sagt("upgrade", "websocket") && sagt("connection", "upgrade")
}

/// Build the 101 and start the listener behind the connection.
///
/// **The listener is opened BEFORE the 101 goes out**: whether this caller may
/// listen at all is decided before accepting. If not, nothing is upgraded, and
/// it gets its status and no open wire.
fn aufsteigen(dienst: Arc<Dienst>, anfrage: Request<Incoming>,
              kopfzeilen: std::collections::BTreeMap<String, String>, _von: String,
              held: (Arc<Place>, Option<Place>), beginn: std::time::Instant)
    -> Response<Voll>
{
    let pfad = anfrage.uri().path().to_string();
    let Some(schluessel) = kopfzeilen.get("sec-websocket-key").cloned() else {
        zugriff_schreiben(&_von, "GET", &pfad, 400, "this upgrade names no key", beginn);
        return einfach(400, ("reason", "this upgrade names no key"));
    };

    let (mut horcher, taten) = dienst.decide(beginn, |app| app.horcher_oeffnen(&pfad, &kopfzeilen, Some(&_von)));
    // A refusal travels as a close code, and without the upgrade there is no wire
    // for one. The status says it instead.
    if let Some(Tat::Schliessen(code)) = taten.first() {
        // The caller never sees the close code, so it stands in the log.
        let refused = abgewiesener_aufstieg(*code);
        zugriff_schreiben(&_von, "GET", &pfad, refused.status().as_u16(),
                          &format!("{} code={code}", grund_fuer(*code)), beginn);
        return refused;
    }
    zugriff_schreiben(&_von, "GET", &pfad, 101, "", beginn);

    let (an_den_draht, mut vom_dienst) = unbounded_channel::<Tat>();
    {
        let mut draehte = dienst.draehte.lock().unwrap();
        draehte.insert(horcher.id.clone(), an_den_draht.clone());
    }

    let id = horcher.id.clone();
    let mitschrift = Arc::clone(&dienst);
    let von_h = _von.clone();
    tokio::spawn(async move {
        // The socket keeps its places for as long as it is open.
        let _held = held;
        let aufgestiegen = match hyper::upgrade::on(anfrage).await {
            Ok(a) => a,
            Err(_) => return aufraeumen(&mitschrift, &mut horcher, &id),
        };
        let leitung = WebSocketStream::from_raw_socket(
            TokioIo::new(aufgestiegen), Role::Server,
            // A listener says one sealed line at the start and nothing after.
            Some(WebSocketConfig::default()
                .max_message_size(Some(load::SMALL_BODY)).max_frame_size(Some(load::SMALL_BODY)))).await;

        // **Two tasks instead of `select!`**, which would take the feature `macros`.
        // One holds the writing side and empties the channel, the other reads and
        // puts in what follows from it. So there is exactly one writer, and the order
        // on the wire is the order of the channel.
        use futures_util::StreamExt;
        let (mut schreibt, mut liest) = leitung.split();
        let von_s = von_h.clone();
        let mut schreiber = tokio::spawn(async move {
            use futures_util::SinkExt;
            while let Some(tat) = vom_dienst.recv().await {
                let nachricht = match tat {
                    // That was the 101, which has gone out already.
                    Tat::Annehmen => continue,
                    Tat::SendeText(t) => Message::Text(t.into()),
                    Tat::SendeBytes(b) => Message::Binary(b.into()),
                    Tat::Schliessen(code) => {
                        zeile_schreiben(&format!(
                            "{} INFO maer.sync socket close from={von_s} code={code} reason={}",
                            clock::stamp(), grund_fuer(code)));
                        let _ = schreibt.send(Message::Close(Some(CloseFrame {
                            code: code.into(), reason: grund_fuer(code).into(),
                        }))).await;
                        break;
                    }
                };
                if schreibt.send(nachricht).await.is_err() {
                    break;
                }
            }
            let _ = schreibt.close().await;
        });

        // The connection is a word of its own for the machine: only after it the
        // listener is on the list.
        let taten = mitschrift.decide(beginn, |app| app.horcher_wort(&mut horcher, Wort::Verbunden));
        for tat in taten {
            let _ = an_den_draht.send(tat);
        }

        // Inside a session the first line shows who listens. Until it is here,
        // the socket is a stranger's, and a stranger does not keep a place.
        let mut known = horcher.besitzer().is_some();
        let mut written = false;
        loop {
            let next = async {
                if known { liest.next().await } else {
                    tokio::time::timeout(load::FIRST_LINE_WAIT, liest.next()).await.unwrap_or(None)
                }
            };
            // The writer ends when an announcement closed this socket. Then the
            // connection ends too, whether or not the device answers the close.
            let next = match futures_util::future::select(std::pin::pin!(next), &mut schreiber).await {
                futures_util::future::Either::Left((next, _)) => next,
                futures_util::future::Either::Right(_) => { written = true; break; }
            };
            let Some(herein) = next else { break };
            let wort = match herein {
                Err(_) => Wort::Getrennt,
                Ok(Message::Binary(b)) => Wort::Bytes(b.to_vec()),
                Ok(Message::Text(t)) => Wort::Text(t.to_string()),
                Ok(Message::Close(_)) => Wort::Getrennt,
                // The WebSocket itself answers control frames.
                Ok(_) => continue,
            };
            let fertig = wort == Wort::Getrennt;
            let taten = mitschrift.decide(beginn, |app| app.horcher_wort(&mut horcher, wort));
            known = horcher.besitzer().is_some();
            let schliesst = taten.iter().any(|t| matches!(t, Tat::Schliessen(_)));
            for tat in taten {
                let _ = an_den_draht.send(tat);
            }
            if fertig || schliesst {
                break;
            }
        }
        // Drop both halves of the channel, or the writer waits forever for a word that
        // does not come.
        drop(an_den_draht);
        aufraeumen(&mitschrift, &mut horcher, &id);
        zeile_schreiben(&format!("{} INFO maer.sync socket closed from={von_h}", clock::stamp()));
        if !written {
            let _ = schreiber.await;
        }
    });

    Response::builder()
        .status(StatusCode::SWITCHING_PROTOCOLS)
        .header("upgrade", "websocket")
        .header("connection", "Upgrade")
        .header("sec-websocket-accept", accept_key(&schluessel))
        .body(Voll(None))
        .expect("the answer is well formed")
}

/// Take a listener off both lists: the announcements of `App` and the wires.
fn aufraeumen(dienst: &Dienst, horcher: &mut maer_sync::horcher::Horcher, id: &str) {
    {
        let mut app = dienst.app.lock().unwrap();
        app.horcher_austragen(horcher);
    }
    dienst.draehte.lock().unwrap().remove(id);
}

/// A refused upgrade: `403` with an EMPTY body, whatever the reason. The
/// contract describes it so, and the app does not read the status; a finer
/// answer would have to stand in the contract first.
fn abgewiesener_aufstieg(code: u16) -> Response<Voll> {
    // Without `content-length: 0` hyper would choose `chunked` and send five bytes
    // for an empty body. A store that did not answer refused nobody, and 403 here
    // means "not authorized".
    let bau = if code == maer_sync::horcher::FAILED { Response::builder().status(500) }
              else { Response::builder().status(403) };
    bau.header("content-length", "0")
        .body(Voll(None))
        .expect("the answer is well formed")
}

fn grund_fuer(code: u16) -> &'static str {
    match code {
        maer_sync::horcher::NICHT_DER_WEG => "no such path",
        maer_sync::horcher::NICHT_BERECHTIGT => "not authorized",
        maer_sync::horcher::NUR_INNEN => "this service speaks only inside a session",
        maer_sync::horcher::SITZUNG_ZU_ENDE => "this session has ended",
        maer_sync::horcher::FAILED => "the service could not answer",
        _ => "this is not a sealed request",
    }
}
