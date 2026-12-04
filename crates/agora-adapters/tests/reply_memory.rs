//! F2416 (ADR-0150): reading a long turn's last reply holds the reply and a line at a time, never every part of the turn and then
//! their join. A counting allocator (this test binary's own) measures the most memory held during the read.

#![allow(clippy::unwrap_used)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is passed to the system allocator unchanged; only two counters are kept beside it.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract for `alloc`, passed on.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            let now = NOW.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract for `dealloc`, passed on.
        unsafe { System.dealloc(ptr, layout) };
        NOW.fetch_sub(layout.size(), Ordering::Relaxed);
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

#[test]
fn a_long_turns_reply_is_read_in_bounded_memory() {
    let spec =
        agora_adapters::Manifest::parse(include_str!("../../../manifests/agents/wrongstack.toml"))
            .unwrap()
            .reply
            .unwrap();
    let line = |role: &str, text: &str| {
        format!(
            r#"{{"type":"message_appended","ts":"2026-12-03T10:00:00.000Z","message":{{"role":"{role}","content":[{{"type":"text","text":"{text}"}}]}}}}"#
        )
    };
    // 16 MiB of the agent's text after the person's question, in parts of about 4 KiB (as tool-heavy turns write them).
    let part = line("assistant", &"w".repeat(4000));
    let mut session = line("user", "the long task") + "\n";
    while session.len() < 16 * 1024 * 1024 {
        session.push_str(&part);
        session.push('\n');
    }
    session.push_str(&line("assistant", "All done."));
    let before = NOW.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let state = agora_adapters::reply::last_reply(session.lines(), &spec);
    let held = PEAK.load(Ordering::Relaxed) - before;
    let agora_adapters::reply::ReplyState::Ready(reply) = state else {
        panic!("expected a reply");
    };
    assert!(reply.cut && reply.text.len() <= agora_adapters::reply::MAX_REPLY_BYTES);
    assert!(reply.text.starts_with(&"w".repeat(4000)));
    // The reply (256 KiB), the parts kept up to it and one line's parse: well under 4 MiB. Collecting every part and joining them held
    // about twice the turn's text (32 MiB here).
    assert!(
        held < 4 * 1024 * 1024,
        "held {} KiB while reading",
        held / 1024
    );
}
