// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The wire: here the decisions meet the network.
//!
//! What is decided stands elsewhere and is witnessed without a network. Here is
//! only what cannot be had without one:
//!
//! - **Reading a body.** One that breaks off, or is shorter than announced, can
//!   only be told here. `wege.rs` gets a WHOLE body or none.
//! - **The upgrade to a socket.** The headers, the key, the 101.
//! - **Carrying an announcement away.** `wege.rs` puts it into the answer.
//!
//! It takes any stream of bytes and waits on the clock of the runtime, so a
//! witness drives it whole, on a clock that stands still.

use std::collections::HashMap;
use std::convert::Infallible;
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use hyper::body::{Body, Bytes, Frame, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tokio::sync::Semaphore;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, Message, Role, WebSocketConfig};
use tokio_tungstenite::WebSocketStream;

use crate::aufstieg::accept_key;
use crate::clock;
use crate::horcher::{Tat, Wort};
use crate::load::{self, NotRead, Place, Places, Pot};
use crate::protokoll::{woher, Access, Art, Zeile};
use crate::store::StoreError;
use crate::wege::{busy, leer, Anfrage, Antwort, App, Step};

/// A body that is there, its last part first. `http-body-util` would be a crate
/// more for these lines.
struct Voll(Vec<Bytes>);

impl Body for Voll {
    type Data = Bytes;
    type Error = Infallible;
    fn poll_frame(mut self: Pin<&mut Self>, _: &mut Context<'_>)
        -> Poll<Option<Result<Frame<Bytes>, Self::Error>>>
    {
        Poll::Ready(self.0.pop().map(|b| Ok(Frame::data(b))))
    }
}

/// A wire that is given up when what waits on it is not read: while something
/// waits, the pace of `PACE` holds. Between two answers nothing waits.
struct Paced<I> {
    wire: I,
    /// When the window ends, and what has gone out in it.
    waiting: Option<(Pin<Box<tokio::time::Sleep>>, usize)>,
}

impl<I> Paced<I> {
    fn went(&mut self, sent: Poll<std::io::Result<usize>>, cx: &mut Context<'_>) -> Poll<std::io::Result<usize>> {
        match sent {
            Poll::Ready(Ok(n)) => {
                if let Some((_, gone)) = &mut self.waiting {
                    *gone += n;
                    if *gone >= load::PACE.least { self.waiting = None; }
                }
                Poll::Ready(Ok(n))
            }
            Poll::Ready(Err(e)) => Poll::Ready(Err(e)),
            Poll::Pending => {
                let (end, _) = self.waiting.get_or_insert_with(|| (Box::pin(tokio::time::sleep(load::PACE.window)), 0));
                end.as_mut().poll(cx).map(|()| Err(std::io::ErrorKind::TimedOut.into()))
            }
        }
    }
}

impl<I: AsyncRead + Unpin> AsyncRead for Paced<I> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, into: &mut tokio::io::ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.wire).poll_read(cx, into)
    }
}

impl<I: AsyncWrite + Unpin> AsyncWrite for Paced<I> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<std::io::Result<usize>> {
        let sent = Pin::new(&mut self.wire).poll_write(cx, bytes);
        self.went(sent, cx)
    }
    /// Passed on: without it every answer would be copied once more.
    fn poll_write_vectored(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bytes: &[std::io::IoSlice<'_>]) -> Poll<std::io::Result<usize>> {
        let sent = Pin::new(&mut self.wire).poll_write_vectored(cx, bytes);
        self.went(sent, cx)
    }
    fn is_write_vectored(&self) -> bool { self.wire.is_write_vectored() }
    /// Flushed once all of it has been written: nothing waits any more.
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let done = Pin::new(&mut self.wire).poll_flush(cx);
        if matches!(done, Poll::Ready(Ok(()))) { self.waiting = None; }
        done
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.wire).poll_shutdown(cx)
    }
}

fn is_not_read(e: &(dyn std::error::Error + 'static)) -> bool {
    e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::TimedOut)
}

/// The running service: the decisions, and the wires somebody listens on.
pub struct Dienst {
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
    pub derivations: Semaphore,
    /// Places for connections, all together and per address.
    connections: Arc<Places>,
    /// Places per address behind a trusted proxy, where every connection comes
    /// from the proxy and only the request says for whom.
    behind_proxy: Arc<Places>,
    trusted: Vec<std::net::IpAddr>,
    /// Where the lines of the log go.
    log: Box<dyn Fn(&str) + Send + Sync>,
    /// Whether the sentence about an untrusted proxy has been said.
    proxy_said: std::sync::atomic::AtomicBool,
}

impl Dienst {
    /// Everything the wire is told comes from the decisions it carries: the size
    /// of a body, the proxies that are believed.
    pub fn new(mut app: App, log: Box<dyn Fn(&str) + Send + Sync>) -> Result<Arc<Self>, StoreError> {
        // The decoy is a derivation too. Made here, the first sign-in with an
        // unknown name costs what every other one costs, and nobody waits for it.
        app.store.decoy()?;
        let largest = app.max_body_bytes;
        let proven = Pot::for_bodies(largest);
        app.answers = Some(proven.clone());
        Ok(Arc::new(Dienst {
            draehte: Mutex::new(HashMap::new()),
            unproven: Pot::for_bodies(largest),
            proven,
            derivations: Semaphore::new(load::DERIVATIONS),
            connections: Places::of(load::CONNECTIONS, load::PER_ADDRESS),
            behind_proxy: Places::of(usize::MAX, load::PER_ADDRESS),
            trusted: app.vertraute_proxys.clone(),
            proxy_said: false.into(),
            log,
            app: Mutex::new(app),
        }))
    }

    /// Serve one connection from its first byte to its last. One that has no
    /// place is dropped without an answer.
    pub async fn serve<I>(self: Arc<Self>, wire: I, peer: SocketAddr)
    where I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let address = peer.ip().to_string();
        let from_proxy = self.trusted.contains(&peer.ip());
        let Some(place) = self.connections.take((!from_proxy).then_some(address.as_str())) else { return };
        let place = Arc::new(place);
        // With the brackets an IPv6 address needs: without them its port
        // reads as part of the address, and every connection would be
        // counted as an address of its own.
        let von = peer.to_string();
        let here = Arc::clone(&self);
        let dienen = service_fn(move |anfrage| {
            bedienen(Arc::clone(&self), anfrage, von.clone(), Arc::clone(&place))
        });
        // Without `with_upgrades` the connection would end with the 101.
        if let Err(e) = http1::Builder::new()
            .timer(TokioTimer::new())
            .header_read_timeout(load::HEAD_WAIT)
            .serve_connection(TokioIo::new(Paced { wire, waiting: None }), dienen)
            .with_upgrades()
            .await
        {
            if std::error::Error::source(&e).is_some_and(is_not_read) {
                return (here.log)(&format!("{} INFO maer.sync answer given up from={peer} reason=it is not read", clock::stamp()));
            }
            // A caller that simply leaves is no fault of the host.
            let text = e.to_string();
            if !text.contains("closed") && !text.contains("reset") {
                eprintln!("connection from {}: {text}", peer.ip());
            }
        }
    }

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
            let address = crate::versuche::adresse_aus(Some(von), named, &self.trusted);
            return self.behind_proxy.take(Some(&address)).map(Some).ok_or_else(busy);
        }
        if named.is_some() && !self.proxy_said.swap(true, Ordering::Relaxed) {
            (self.log)(&format!("{} WARNING maer.sync X-Real-IP from a peer that is not trusted is ignored; \
if that is your proxy, name it in {}, or all devices behind it count as one address",
                clock::stamp(), crate::versuche::VERTRAUT_VAR));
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
        for line in &lines { self.write_line(line, begin); }
        said
    }

    /// One line with its time, and an access with how long it took.
    fn write_line(&self, z: &Zeile, beginn: std::time::Instant) {
        let dauer = if z.art == Art::Zugriff {
            format!(" ms={}", beginn.elapsed().as_millis())
        } else { String::new() };
        (self.log)(&format!("{} {} maer.sync {}{}", clock::stamp(), z.stufe.name(), z.satz, dauer));
    }

    /// Give what an answer brings to everybody who listens: its announcements to
    /// the listeners of their owner, and the close to those it signed out.
    ///
    /// The caller holds the service, from the write to the last wire: sealing
    /// counts the messages of a session, so they have to go out in the order
    /// they were sealed in. Nothing here waits, the wires take any number.
    ///
    /// A wire that is gone is dropped and nothing is repeated: an announcement
    /// makes things faster and is never the only truth.
    fn send_out(&self, app: &mut App, gab: &mut Antwort) {
        for ansage in &gab.ansagen { self.hand_out(app.zustellen(ansage)); }
        self.hand_out(std::mem::take(&mut gab.closes));
    }

    fn hand_out(&self, deeds: Vec<(String, Tat)>) {
        if deeds.is_empty() { return; }
        let mut draehte = self.draehte.lock().unwrap();
        for (id, tat) in deeds {
            if draehte.get(&id).is_some_and(|w| w.send(tat).is_err()) {
                draehte.remove(&id);
            }
        }
    }
}

/// The access line of a request the decision never saw: its body broke off or
/// was too large, there was no place for it, or it is an upgrade.
fn zugriff_schreiben(dienst: &Dienst, von: &str, method: &str, pfad: &str, status: u16, grund: &str,
                     beginn: std::time::Instant)
{
    let line = Zeile::zugriff(&Access {
        from: von, session: None, inner: false, method, path: pfad, scope: "", status,
        reason: Some(grund),
    });
    dienst.write_line(&line, beginn);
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
            zugriff_schreiben(&dienst, &von, &method, &pfad, gab.status, "too many at once from this address", beginn);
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

    let body = anfrage.into_body();
    let read = if allowed.kept { load::read(body, allowed.limit, angekuendigt, pot, allowed.pace()).await }
               else { load::pass(body, allowed.limit, angekuendigt, allowed.pace()).await };
    let read = match read {
        Ok(k) => k,
        Err(NotRead::Busy) => {
            let gab = busy();
            zugriff_schreiben(&dienst, &von, &method, &pfad, gab.status, "no memory left for this body", beginn);
            return Ok(hinaus(gab));
        }
        Err(NotRead::Incomplete) => {
            let satz = satz_unvollstaendig(&pfad);
            zugriff_schreiben(&dienst, &von, &method, &pfad, 400, satz.1, beginn);
            return Ok(einfach(400, satz));
        }
        Err(NotRead::TooLarge) => {
            let satz = satz_zu_gross(&pfad);
            zugriff_schreiben(&dienst, &von, &method, &pfad, 413, satz.1, beginn);
            return Ok(einfach(413, satz));
        }
    };

    let from = von.clone();
    let step = dienst.decide(beginn, |app| {
        // What was read past is not there to be judged. If the caller has become
        // somebody in the meantime, it asks again.
        if !allowed.kept && app.allowance(&method, &pfad, &kopfzeilen).kept {
            return Step::Done(busy());
        }
        let mut step = app.begin(Anfrage {
            method, path: pfad, query: frage, headers: kopfzeilen,
            body: read.bytes, innen: false, client: Some(von), sitzung: None, adresse: None,
        });
        if let Step::Done(gab) = &mut step {
            dienst.send_out(app, gab);
        }
        step
    });
    drop(read.share);
    let gab = match step {
        Step::Done(gab) => gab,
        // A task of its own, so it comes to its end when the caller leaves: the
        // attempt counts as under way until `finish`.
        Step::Derive(mut parked) => {
            let service = Arc::clone(&dienst);
            let done = tokio::spawn(async move {
                let check = parked.check.take();
                let turn = service.derivations.acquire().await;
                let checked = match check {
                    Some(c) => tokio::task::spawn_blocking(move || c.derive()).await.ok(),
                    None => None,
                };
                drop(turn);
                service.decide(beginn, |app| {
                    let mut gab = app.finish(*parked, checked);
                    service.send_out(app, &mut gab);
                    gab
                })
            }).await;
            match done {
                Ok(gab) => gab,
                Err(_) => {
                    dienst.write_line(&Zeile::warnung(format!("a sign-in did not come to an end from={}", woher(Some(&from)))), beginn);
                    return Ok(hinaus(leer(500)));
                }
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
    let parts = match gab.share {
        Some(share) => load::in_parts(gab.body, share),
        None => vec![Bytes::from(gab.body)],
    };
    bau.body(Voll(parts)).expect("the answer is well formed")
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
        .body(Voll(vec![Bytes::from(koerper)]))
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
        zugriff_schreiben(&dienst, &_von, "GET", &pfad, 400, "this upgrade names no key", beginn);
        return einfach(400, ("reason", "this upgrade names no key"));
    };

    let (mut horcher, taten) = dienst.decide(beginn, |app| app.horcher_oeffnen(&pfad, &kopfzeilen, Some(&_von)));
    // A refusal travels as a close code, and without the upgrade there is no wire
    // for one. The status says it instead.
    if let Some(Tat::Schliessen(code)) = taten.first() {
        // The caller never sees the close code, so it stands in the log.
        let refused = abgewiesener_aufstieg(*code);
        zugriff_schreiben(&dienst, &_von, "GET", &pfad, refused.status().as_u16(),
                          &format!("{} code={code}", grund_fuer(*code)), beginn);
        return refused;
    }
    zugriff_schreiben(&dienst, &_von, "GET", &pfad, 101, "", beginn);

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
        let log = Arc::clone(&mitschrift);
        let mut schreiber = tokio::spawn(async move {
            use futures_util::SinkExt;
            use tokio::time::timeout;
            while let Some(tat) = vom_dienst.recv().await {
                let nachricht = match tat {
                    // That was the 101, which has gone out already.
                    Tat::Annehmen => continue,
                    Tat::SendeText(t) => Message::Text(t.into()),
                    Tat::SendeBytes(b) => Message::Binary(b.into()),
                    Tat::Schliessen(code) => {
                        (log.log)(&format!(
                            "{} INFO maer.sync socket close from={von_s} code={code} reason={}",
                            clock::stamp(), grund_fuer(code)));
                        let _ = timeout(load::WRITE_WAIT, schreibt.send(Message::Close(Some(CloseFrame {
                            code: code.into(), reason: grund_fuer(code).into(),
                        })))).await;
                        break;
                    }
                };
                match timeout(load::WRITE_WAIT, schreibt.send(nachricht)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(tokio_tungstenite::tungstenite::Error::Io(e))) if !is_not_read(&e) => break,
                    Ok(Err(e)) if !matches!(e, tokio_tungstenite::tungstenite::Error::Io(_)) => break,
                    // Nothing more goes out here, a close neither.
                    _ => {
                        (log.log)(&format!("{} INFO maer.sync socket given up from={von_s} reason=nothing is read there",
                                           clock::stamp()));
                        return;
                    }
                }
            }
            let _ = timeout(load::WRITE_WAIT, schreibt.close()).await;
        });

        // The connection is a word of its own for the machine: only after it the
        // listener is on the list.
        let taten = mitschrift.decide(beginn, |app| app.horcher_wort(&mut horcher, Wort::Verbunden));
        for tat in taten {
            let _ = an_den_draht.send(tat);
        }

        // Inside a session the first line shows who listens. Until it is here,
        // the socket is a stranger's, and a stranger does not keep a place. The
        // wait ends once: a ping is no line, and buys no time.
        let end = tokio::time::Instant::now() + load::FIRST_LINE_WAIT;
        let mut known = horcher.besitzer().is_some();
        let mut written = false;
        loop {
            let next = async {
                if known { liest.next().await } else {
                    tokio::time::timeout_at(end, liest.next()).await.unwrap_or(None)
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
        (mitschrift.log)(&format!("{} INFO maer.sync socket closed from={von_h}", clock::stamp()));
        if !written {
            let _ = schreiber.await;
        }
    });

    Response::builder()
        .status(StatusCode::SWITCHING_PROTOCOLS)
        .header("upgrade", "websocket")
        .header("connection", "Upgrade")
        .header("sec-websocket-accept", accept_key(&schluessel))
        .body(Voll(vec![]))
        .expect("the answer is well formed")
}

/// Take a listener off both lists: the announcements of `App` and the wires.
fn aufraeumen(dienst: &Dienst, horcher: &mut crate::horcher::Horcher, id: &str) {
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
    let bau = if code == crate::horcher::FAILED { Response::builder().status(500) }
              else { Response::builder().status(403) };
    bau.header("content-length", "0")
        .body(Voll(vec![]))
        .expect("the answer is well formed")
}

fn grund_fuer(code: u16) -> &'static str {
    match code {
        crate::horcher::NICHT_DER_WEG => "no such path",
        crate::horcher::NICHT_BERECHTIGT => "not authorized",
        crate::horcher::NUR_INNEN => "this service speaks only inside a session",
        crate::horcher::SITZUNG_ZU_ENDE => "this session has ended",
        crate::horcher::FAILED => "the service could not answer",
        _ => "this is not a sealed request",
    }
}
