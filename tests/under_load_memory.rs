// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! What an announced length costs before its bytes are there. Counted at the
//! allocator, because address space nobody touches does not show as memory in
//! use, and on a small host it runs out all the same.

use maer_sync::load::{read, NotRead, Pot, PACE, POT_BYTES};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counted;
static HELD: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

fn more(n: usize) {
    let now = HELD.fetch_add(n, Ordering::SeqCst) + n;
    MOST.fetch_max(now, Ordering::SeqCst);
}

unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { more(l.size()); System.alloc(l) }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { HELD.fetch_sub(l.size(), Ordering::SeqCst); System.dealloc(p, l) }
}

#[global_allocator]
static ALLOCATOR: Counted = Counted;

/// Sends its pieces and then stands still, or ends.
struct Sends { left: usize, piece: usize, ends: bool }

impl hyper::body::Body for Sends {
    type Data = hyper::body::Bytes;
    type Error = std::io::Error;
    fn poll_frame(mut self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>)
        -> std::task::Poll<Option<Result<hyper::body::Frame<Self::Data>, Self::Error>>>
    {
        use std::task::Poll;
        if self.left == 0 {
            return if self.ends { Poll::Ready(None) } else { Poll::Pending };
        }
        let n = self.piece.min(self.left);
        self.left -= n;
        Poll::Ready(Some(Ok(hyper::body::Frame::data(vec![0; n].into()))))
    }
}

/// One witness, so nothing else in this program allocates beside it.
#[test]
fn announcements_without_bytes_take_no_memory_and_a_body_takes_little_more_than_itself() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().start_paused(true).build().unwrap();
    runtime.block_on(async {
        let pot = Pot::of(POT_BYTES);
        let before = HELD.load(Ordering::SeqCst);
        let waiting: Vec<_> = (0..200).map(|_| {
            let pot = pot.clone();
            tokio::spawn(async move {
                read(Sends { left: 1, piece: 1, ends: false }, POT_BYTES, Some(POT_BYTES), &pot, PACE).await
            })
        }).collect();
        for _ in 0..1000 { tokio::task::yield_now().await; }
        let held = HELD.load(Ordering::SeqCst) - before;
        assert!(waiting.iter().all(|w| !w.is_finished()), "one of them ended, so this measured nothing");
        assert!(held > 0);
        assert!(held < 8 * 1024 * 1024, "200 announcements hold {} MiB", held >> 20);
        for w in &waiting { w.abort(); }
        for w in waiting { let _ = w.await; }

        let size = POT_BYTES / 2;
        MOST.store(HELD.load(Ordering::SeqCst), Ordering::SeqCst);
        let before = HELD.load(Ordering::SeqCst);
        let done = read(Sends { left: size, piece: 16 * 1024, ends: true }, POT_BYTES, Some(size), &pot, PACE).await;
        assert_eq!(done.as_ref().map(|r| r.bytes.len()).map_err(|e| match e { NotRead::Busy => "busy", _ => "not read" }), Ok(size));
        let most = MOST.load(Ordering::SeqCst) - before;
        assert!(most < 2 * size + 4 * 1024 * 1024, "{} MiB for a body of {} MiB", most >> 20, size >> 20);
    });
}
