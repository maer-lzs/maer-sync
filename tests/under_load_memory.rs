// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! What an announced length costs before its bytes are there. Counted at the
//! allocator, because address space nobody touches does not show as memory in
//! use, and on a small host it runs out all the same.

mod common;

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
    /// Handed on, because the allocator gives the end of a large piece back where it
    /// lies. What a process holds in the end is measured in `under_load_wire.rs`.
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        HELD.fetch_sub(l.size(), Ordering::SeqCst);
        more(n);
        System.realloc(p, l, n)
    }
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

/// What a refusal takes where nothing may be compared is what a comparison
/// takes. The memory of a derivation is its cost, so this tells without a clock
/// that the time does not give the case away.
fn a_refusal_without_a_comparison_costs_what_one_with_it_costs() {
    use maer_sync::authorization::{secret_matches, zeit_verbrauchen};
    let most = |f: &dyn Fn()| {
        let before = HELD.load(Ordering::SeqCst);
        MOST.store(before, Ordering::SeqCst);
        f();
        MOST.load(Ordering::SeqCst) - before
    };
    let form = format!("scrypt$32768$8$1${}${}", "05".repeat(16), "06".repeat(32));
    let compared = most(&|| assert!(!secret_matches(&form, "wrong")));
    let spent = most(&zeit_verbrauchen);
    assert!(compared >= 32 << 20, "{compared} bytes: nothing was derived");
    assert!(compared.abs_diff(spent) < 1 << 20, "{compared} bytes against {spent}");
}

/// A document inside a session stands sealed and open for a moment, and never
/// a third time: the sealed one is given up before it is stored.
fn a_sealed_document_is_given_up_once_it_is_open() {
    use common::{outer, Host};
    const SIZE: usize = 8 * 1024 * 1024;
    let mut h = Host::new();
    let token = h.token();
    let mut s = h.session();
    let mut body = vec![b'a'; SIZE];
    (body[0], body[SIZE - 1]) = (b'"', b'"');
    let head = serde_json::json!({ "method": "PUT", "target": "/v1/doc/stands",
        "headers": { "x-maer-format": "1", "authorization": format!("Bearer {token}") } });
    let frame = maer_sync::frames::pack(&head, &body).unwrap();
    drop(body);
    let request = outer(&s.send.encrypt_with_ad(b"", &frame).unwrap(), Some(&s.name));
    drop(frame);
    let before = HELD.load(Ordering::SeqCst) - SIZE;
    MOST.store(before, Ordering::SeqCst);
    let maer_sync::wege::Step::Done(a) = h.app.begin(request) else { panic!("parked") };
    let most = MOST.load(Ordering::SeqCst) - before;
    assert_eq!(common::open(&mut s, &a).0, 200);
    assert!(most >= 2 * SIZE && most < 2 * SIZE + SIZE / 2, "{} MiB for a document of {} MiB", most >> 20, SIZE >> 20);
}

/// One witness for all of them, so nothing else in this program allocates beside it.
#[test]
fn what_is_counted_at_the_allocator_stays_small_and_even() {
    announcements_without_bytes_take_no_memory_and_a_body_takes_little_more_than_itself();
    a_refusal_without_a_comparison_costs_what_one_with_it_costs();
    a_sealed_document_is_given_up_once_it_is_open();
    an_answer_is_cut_without_a_second_copy_and_shrinks_as_it_goes();
}

/// Cut into its parts an answer never stands there twice, and what is gone is no
/// longer held, neither at the allocator nor in the pot.
fn an_answer_is_cut_without_a_second_copy_and_shrinks_as_it_goes() {
    const SIZE: usize = 32 * 1024 * 1024 + 5;
    let pot = Pot::of(POT_BYTES);
    let answer: Vec<u8> = (0..SIZE).map(|n| (n % 251) as u8).collect();
    let before = HELD.load(Ordering::SeqCst) - SIZE;
    MOST.store(before, Ordering::SeqCst);
    let share = pot.answer(SIZE).expect("an empty pot has room");
    let mut parts = maer_sync::load::in_parts(answer, share);
    let most = MOST.load(Ordering::SeqCst) - before;
    assert!(most < SIZE + SIZE / 8, "{} bytes for {SIZE}", most);
    assert_eq!(pot.free(), POT_BYTES / 2);
    let (mut gone, half) = (0, SIZE / 2);
    while gone < half {
        let part = parts.pop().unwrap();
        assert!(part.iter().enumerate().all(|(n, b)| *b == ((gone + n) % 251) as u8), "in its order");
        gone += part.len();
    }
    let held = HELD.load(Ordering::SeqCst) - before;
    assert!(held < SIZE - gone + SIZE / 16, "{held} bytes held, {} left to go", SIZE - gone);
    assert!(pot.free() >= POT_BYTES / 2 + gone - SIZE / 16, "{} free", pot.free());
    assert_eq!(parts.drain(..).map(|p| p.len()).sum::<usize>(), SIZE - gone);
    assert_eq!(pot.free(), POT_BYTES);
}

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
