//! ADR-0183. A bounded replay of a held terminal from its initial size. Replaying into a fresh
//! parser preserves both screens and partial escape sequences without serializing backend internals.
//! The holder keeps this in memory only. Once the budget is exceeded, discard the entire prefix.

use super::{AlacrittyTerminal, Size, Terminal};

const MAGIC: &[u8] = b"VT01";
const MAX_BYTES: usize = 1 << 20;
/// What a recording takes beside the bytes fed: its mark and size once, and this for each feed.
const HEAD_BYTES: usize = 8;
const FEED_BYTES: usize = 5;
const MAX_RESIZES: usize = 64;
const FEED: u8 = 1;
const RESIZE: u8 = 2;
const SETTLE: u8 = 3;

pub(super) struct Recording {
    bytes: Vec<u8>,
    resizes: usize,
}

impl Recording {
    fn reserve(&mut self, additional: usize) {
        let target = self.bytes.len() + additional;
        if target > self.bytes.capacity() {
            let capacity = target.max(self.bytes.capacity() * 2).min(MAX_BYTES);
            self.bytes.reserve_exact(capacity - self.bytes.len());
        }
    }
}

fn allowed(size: Size) -> bool {
    size.rows > 0 && size.cols >= 2 && usize::from(size.cols) * usize::from(size.rows) <= 65536
}

fn dimensions(size: Size) -> [u8; 4] {
    let [a, b] = size.cols.to_le_bytes();
    let [c, d] = size.rows.to_le_bytes();
    [a, b, c, d]
}

fn size_of(input: &[u8]) -> Option<Size> {
    let [a, b, c, d] = *input else { return None };
    let size = Size {
        cols: u16::from_le_bytes([a, b]),
        rows: u16::from_le_bytes([c, d]),
    };
    allowed(size).then_some(size)
}

impl AlacrittyTerminal {
    /// The bytes that fit in the recording of a new terminal, fed in `feeds` pieces.
    pub fn handoff_room(feeds: usize) -> usize {
        MAX_BYTES.saturating_sub(HEAD_BYTES + FEED_BYTES * feeds)
    }

    /// Enable only at creation, before the first byte arrives.
    pub fn new_held(size: Size, scrollback: usize) -> Self {
        let mut term = Self::with_scrollback(size, scrollback);
        if allowed(term.size) {
            term.recording = Some(Recording {
                bytes: [MAGIC, &dimensions(term.size)].concat(),
                resizes: 0,
            });
        }
        term
    }

    pub(super) fn record_feed(&mut self, data: &[u8]) {
        let Some(r) = self.recording.as_mut() else {
            return;
        };
        if data.len() > MAX_BYTES.saturating_sub(r.bytes.len() + FEED_BYTES) || data.is_empty() {
            if !data.is_empty() {
                self.recording = None;
            }
            return;
        }
        r.reserve(FEED_BYTES + data.len());
        r.bytes.push(FEED);
        r.bytes
            .extend_from_slice(&(data.len() as u32).to_le_bytes());
        r.bytes.extend_from_slice(data);
    }

    pub(super) fn record_resize(&mut self, size: Size) {
        let Some(r) = self.recording.as_mut() else {
            return;
        };
        if !allowed(size) || r.resizes >= MAX_RESIZES || r.bytes.len() + 5 > MAX_BYTES {
            self.recording = None;
            return;
        }
        r.resizes += 1;
        r.reserve(5);
        r.bytes.push(RESIZE);
        r.bytes.extend_from_slice(&dimensions(size));
    }

    pub(super) fn record_settle(&mut self) {
        if let Some(r) = self.recording.as_mut() {
            if r.bytes.len() >= MAX_BYTES {
                self.recording = None;
            } else {
                r.reserve(1);
                r.bytes.push(SETTLE);
            }
        }
    }

    pub(super) fn finish_recording(&mut self) -> Option<Vec<u8>> {
        self.recording.take().map(|r| r.bytes)
    }

    /// The caller checks the holder's digest and run identity before decoding.
    pub fn from_handoff(bytes: Vec<u8>, scrollback: usize) -> Option<Self> {
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let mut input = bytes.strip_prefix(MAGIC)?;
        let mut term = Self::with_scrollback(size_of(input.get(..4)?)?, scrollback);
        input = &input[4..];
        let mut resizes = 0;
        while let Some((&tag, rest)) = input.split_first() {
            input = match tag {
                FEED => {
                    let len = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
                    if len == 0 || len > MAX_BYTES {
                        return None;
                    }
                    term.advance_bounded(rest.get(4..4 + len)?);
                    &rest[4 + len..]
                }
                RESIZE => {
                    resizes += 1;
                    if resizes > MAX_RESIZES {
                        return None;
                    }
                    term.resize(size_of(rest.get(..4)?)?);
                    &rest[4..]
                }
                SETTLE => {
                    term.parser.stop_sync(&mut term.term);
                    rest
                }
                _ => return None,
            };
        }
        term.recording = Some(Recording { bytes, resizes });
        Some(term)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    const SIZE: Size = Size { cols: 80, rows: 24 };

    #[test]
    fn both_screens_modes_and_an_incomplete_sequence_survive_two_handoffs() {
        let mut t = AlacrittyTerminal::new_held(SIZE, 100);
        t.feed(b"quiet shell\x1b[?1049h\x1b[2J\x1b[H\x1b[31mactive");
        t.resize(Size { cols: 88, rows: 25 });
        t.feed(b"\x1b[3;16r\x1b[?1002h\x1b[?100");
        let mut restored = AlacrittyTerminal::from_handoff(t.take_handoff().unwrap(), 100).unwrap();
        for term in [&mut t, &mut restored] {
            term.feed(b"6h\x1b[8;4H!");
        }
        assert_eq!(t.size(), restored.size());
        assert_eq!(t.cursor(), restored.cursor());
        assert_eq!(t.pen(), restored.pen());
        assert_eq!(t.modes(), restored.modes());
        assert_eq!(t.margins(), restored.margins());
        assert_eq!(t.line(0), restored.line(0));
        assert_eq!(t.line(7), restored.line(7));
        let mut again =
            AlacrittyTerminal::from_handoff(restored.take_handoff().unwrap(), 100).unwrap();
        again.feed(b"\x1b[?1049l");
        assert!(again.line(0).starts_with("quiet shell"));
    }

    #[test]
    fn truncation_and_overflow_never_return_a_partial_screen() {
        let mut t = AlacrittyTerminal::new_held(SIZE, 0);
        t.feed(b"hello");
        let mut bytes = t.take_handoff().unwrap();
        bytes.pop();
        assert!(AlacrittyTerminal::from_handoff(bytes, 0).is_none());
        let mut t = AlacrittyTerminal::new_held(SIZE, 0);
        t.record_feed(&vec![0; MAX_BYTES]);
        assert!(t.take_handoff().is_none());
    }
}
