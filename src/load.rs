// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! What one caller may take of the host before it has shown who it is, and
//! what all of them may take together.
//!
//! Nothing here opens a socket. The transport asks, and the numbers come in as
//! arguments, so a witness needs neither a full host nor a long wait.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hyper::body::{Body, Bytes};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// How many connections are held at once.
pub const CONNECTIONS: usize = 512;
/// How many of them, or of the requests a trusted proxy carries, one address
/// may have. A socket on `/v1/changes` counts for as long as it is open.
pub const PER_ADDRESS: usize = 64;
/// Bodies that are read or worked on at once: so much for callers that have not
/// shown who they are, and as much again for signed-in devices.
///
/// Both pots full, one of the bodies being stored (it stands there three times
/// for a moment) and all derivations running have to stay below `mem_limit` in
/// `compose.yaml`; a witness measures it.
pub const POT_BYTES: usize = 64 * 1024 * 1024;
/// How many derivations run at once, and what each of them takes.
pub const DERIVATIONS: usize = 2;
pub const DERIVATION_BYTES: usize = 32 * 1024 * 1024;
/// A handshake, and anything else that carries no document.
pub const SMALL_BODY: usize = 64 * 1024;
/// A sign-in or a change of password inside a session.
pub const SIGN_IN_BODY: usize = 16 * 1024;
/// How long a connection may go without a whole head. It also ends one that
/// rests between two requests, so it is as long as proxies keep those: a device
/// that asks every minute finds its connection open.
pub const HEAD_WAIT: Duration = Duration::from_secs(75);
/// How long a socket inside a session may take for its first line.
pub const FIRST_LINE_WAIT: Duration = Duration::from_secs(10);
/// How long a socket may take for one message that goes out to it. Whoever reads
/// nothing for so long has gone, or keeps a place and a growing queue for nothing.
/// It is the window of `PACE` too, which an answer has to keep on its way out.
pub const WRITE_WAIT: Duration = Duration::from_secs(30);
/// How much of an answer the system is asked to hold for one connection. Left to
/// itself it takes several megabytes from the service for a device that does not
/// read, and neither the pace nor the pot sees them.
pub const SYSTEM_HOLDS: u32 = 128 * 1024;
/// When a caller that was turned away because the host is full asks again.
pub const BUSY_SECONDS: u64 = 5;

/// Bodies are counted in pieces of this size. The first piece of every body is
/// free, so a host whose pot is full still answers handshakes and sign-ins.
pub const PIECE: usize = 16 * 1024;

/// How fast a body has to arrive: at least `least` bytes in every `window`.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    pub window: Duration,
    pub least: usize,
    /// How long the whole body may take, if that has an end.
    pub whole: Option<Duration>,
}

/// For signed-in devices: a large document over a slow line takes its time.
pub const PACE: Pace = Pace { window: Duration::from_secs(30), least: 32 * 1024, whole: None };
/// For everybody else the whole has an end too, or a body that arrives just
/// fast enough would keep its share of their pot for hours.
pub const PACE_UNPROVEN: Pace = Pace { whole: Some(Duration::from_secs(600)), ..PACE };

/// An answer that has to wait for its reader goes out in parts of this size, and
/// each gives its room back once it is gone.
const PART: usize = 1024 * 1024;
/// What one answer counts for at most: half the pot, however large it is. It
/// gives back first what was not counted.
const ONE_ANSWER: usize = 2;
/// What answers leave free in any case, so a write finds room beside them: an
/// eighth of the pot.
const LEFT_FOR_WRITES: usize = 8;

/// The most a body reserves ahead of its bytes.
const AHEAD: usize = 1024 * 1024;

/// Memory for bodies that are being read or worked on, and for answers that
/// nobody has read yet.
#[derive(Clone)]
pub struct Pot { pieces: usize, open: Arc<Semaphore> }

impl Pot {
    /// A pot for bodies up to `largest`. One of those always fits: a host that
    /// takes larger documents would otherwise turn them away forever.
    pub fn for_bodies(largest: usize) -> Self { Self::of(POT_BYTES.max(largest).next_multiple_of(PIECE)) }
    pub fn of(bytes: usize) -> Self {
        let pieces = bytes / PIECE;
        Pot { pieces, open: Arc::new(Semaphore::new(pieces)) }
    }
    /// How many bytes are free. For witnesses.
    pub fn free(&self) -> usize { self.open.available_permits() * PIECE }
    /// Room for an answer of this size, or none for now.
    pub fn answer(&self, bytes: usize) -> Option<OwnedSemaphorePermit> {
        let need = bytes.div_ceil(PIECE).min(self.pieces / ONE_ANSWER);
        if self.open.available_permits() < need + self.pieces / LEFT_FOR_WRITES { return None; }
        Arc::clone(&self.open).try_acquire_many_owned(need as u32).ok()
    }
}

/// A part of an answer and its share of the pot.
struct Part { bytes: Vec<u8>, _share: Option<OwnedSemaphorePermit> }

impl AsRef<[u8]> for Part {
    fn as_ref(&self) -> &[u8] { &self.bytes }
}

/// An answer in parts, the LAST one first. Cut from its end, so there are never
/// more than the bytes themselves and one part.
pub fn in_parts(mut bytes: Vec<u8>, mut share: OwnedSemaphorePermit) -> Vec<Bytes> {
    let mut parts = Vec::with_capacity(bytes.len().div_ceil(PART));
    while !bytes.is_empty() {
        let part = bytes.split_off((bytes.len() - 1) / PART * PART);
        bytes.shrink_to_fit();
        let pieces = part.len().div_ceil(PIECE).min(share.num_permits());
        parts.push(Bytes::from_owner(Part { bytes: part, _share: share.split(pieces) }));
    }
    parts
}

/// A body and its share of the pot. The share goes back when this is dropped.
#[derive(Debug)]
pub struct Read {
    pub bytes: Vec<u8>,
    pub share: Option<OwnedSemaphorePermit>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum NotRead {
    /// The caller left, sent less than it announced, or was too slow. Nothing
    /// is stored: half a document is not a smaller one.
    Incomplete,
    TooLarge,
    /// The pot is empty. The caller asks again later.
    Busy,
}

/// Read a body, never more than `limit`, and never more than the pot holds.
///
/// The limit holds WHILE it is read: a body above it is never in memory as a
/// whole. The share is taken piece by piece as bytes arrive, and memory is
/// reserved after it, so announcing a length takes nothing from anybody. A host
/// that has no memory left answers that it is busy instead of ending.
pub async fn read<B>(body: B, limit: usize, announced: Option<usize>, pot: &Pot, pace: Pace)
    -> Result<Read, NotRead>
where
    B: Body<Data = Bytes> + Unpin,
{
    take(body, limit, announced, Some(pot), pace).await
}

/// Read a body to its end and keep nothing of it, for a request that is refused
/// whatever it says. Leaving it unread would end the connection under a caller
/// that still sends, and the refusal would be lost.
pub async fn pass<B>(body: B, limit: usize, announced: Option<usize>, pace: Pace) -> Result<Read, NotRead>
where
    B: Body<Data = Bytes> + Unpin,
{
    take(body, limit, announced, None, pace).await
}

/// Without a pot nothing is kept.
async fn take<B>(mut body: B, limit: usize, announced: Option<usize>, pot: Option<&Pot>, pace: Pace)
    -> Result<Read, NotRead>
where
    B: Body<Data = Bytes> + Unpin,
{
    if announced.is_some_and(|n| n > limit) {
        return Err(NotRead::TooLarge);
    }
    let mut bytes: Vec<u8> = Vec::new();
    let mut share: Option<OwnedSemaphorePermit> = None;
    let mut held = 1;
    let mut size = 0;
    let begin = tokio::time::Instant::now();
    let last = pace.whole.map(|w| begin + w);
    let mut end = begin + pace.window;
    let mut arrived = 0;
    loop {
        let next = std::future::poll_fn(|cx| std::pin::Pin::new(&mut body).poll_frame(cx));
        let frame = tokio::time::timeout_at(last.map_or(end, |l| l.min(end)), next).await;
        let now = tokio::time::Instant::now();
        if last.is_some_and(|l| now >= l) && !matches!(frame, Ok(None)) {
            return Err(NotRead::Incomplete);
        }
        if now >= end {
            if arrived < pace.least && !matches!(frame, Ok(None)) {
                return Err(NotRead::Incomplete);
            }
            end = now + pace.window;
            arrived = 0;
        }
        let data = match frame {
            Err(_) => continue,
            Ok(None) => break,
            Ok(Some(Err(_))) => return Err(NotRead::Incomplete),
            Ok(Some(Ok(f))) => match f.into_data() { Ok(d) => d, Err(_) => continue },
        };
        size += data.len();
        if size > limit {
            return Err(NotRead::TooLarge);
        }
        arrived += data.len();
        let Some(pot) = pot else { continue };
        let need = size.div_ceil(PIECE);
        if need > held {
            let more = Arc::clone(&pot.open).try_acquire_many_owned((need - held) as u32)
                .map_err(|_| NotRead::Busy)?;
            match &mut share {
                Some(s) => s.merge(more),
                None => share = Some(more),
            }
            held = need;
        }
        if size > bytes.capacity() {
            // Doubling while it is small, then a fixed step: never more ahead
            // than has arrived, and never more than AHEAD.
            let ahead = bytes.len().min(AHEAD).min(announced.unwrap_or(limit).saturating_sub(size));
            bytes.try_reserve_exact(data.len() + ahead).map_err(|_| NotRead::Busy)?;
        }
        bytes.extend_from_slice(&data);
    }
    if announced.is_some_and(|n| n != size) {
        return Err(NotRead::Incomplete);
    }
    Ok(Read { bytes, share })
}

/// Who holds how many places, all together and per address.
pub struct Places {
    total: usize,
    per_address: usize,
    held: Mutex<(usize, HashMap<String, usize>)>,
}

/// One place. It is given back when this is dropped.
pub struct Place {
    of: Arc<Places>,
    address: Option<String>,
}

impl Places {
    pub fn of(total: usize, per_address: usize) -> Arc<Self> {
        Arc::new(Places { total, per_address, held: Mutex::new((0, HashMap::new())) })
    }

    /// A place for this address, or none when it or all places are taken. An
    /// address of `None` counts only towards the total.
    pub fn take(self: &Arc<Self>, address: Option<&str>) -> Option<Place> {
        let mut held = self.held.lock().unwrap();
        if held.0 >= self.total {
            return None;
        }
        if let Some(a) = address {
            let mine = held.1.get(a).copied().unwrap_or(0);
            if mine >= self.per_address {
                return None;
            }
            held.1.insert(a.to_string(), mine + 1);
        }
        held.0 += 1;
        Some(Place { of: Arc::clone(self), address: address.map(|a| a.to_string()) })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut held = self.of.held.lock().unwrap();
        held.0 -= 1;
        if let Some(a) = &self.address {
            match held.1.get_mut(a) {
                Some(n) if *n > 1 => *n -= 1,
                _ => { held.1.remove(a); }
            }
        }
    }
}
