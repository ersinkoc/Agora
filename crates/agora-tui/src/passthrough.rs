//! What of a program's raw terminal output may reach the person's own terminal when it is passed through as it is (the plain
//! view's attach, t-832 F2250): text and CSI sequences pass, so a full-screen program still draws; the control strings are dropped
//! whole, wherever a chunk ends: OSC (`ESC ]`, which sets the clipboard, OSC 52, the window title, OSC 0/2, and links, OSC 8), DCS
//! (`ESC P`), SOS (`ESC X`), PM (`ESC ^`) and APC (`ESC _`), with their 8-bit C1 introducers as UTF-8 encodes them (U+009D, U+0090,
//! U+0098, U+009E, U+009F) and the C1 string terminator (U+009C). CSI queries (device status, device attributes) still pass, and the
//! person's terminal answers them to the program as any terminal does.

/// The most of one control string that is held as such: past it the string is given up (dropped) and the filter is back on text, so
/// a string that never ends cannot make it swallow everything after.
pub const MAX_STRING: usize = 64 * 1024;

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;
/// The first byte of the UTF-8 encoding of U+0080..=U+00BF, the C1 controls among them.
const C2: u8 = 0xc2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Text,
    /// After ESC in text.
    Esc,
    /// After the first byte of a U+0080..=U+00BF character in text.
    C2,
    /// Inside a control string: `bel` says whether BEL ends it (OSC only), `len` how many of its bytes were dropped.
    Str { bel: bool, len: usize },
    /// After ESC inside a control string (ST is `ESC \`).
    StrEsc,
    /// After 0xC2 inside a control string (ST is U+009C).
    StrC2 { bel: bool, len: usize },
}

/// The filter of one passed-through stream; its state carries from one chunk to the next.
#[derive(Debug, Default)]
pub struct StringFilter {
    state: State,
}

/// Whether `b`, after ESC, opens a control string, and whether BEL ends it.
fn opens_after_esc(b: u8) -> Option<bool> {
    match b {
        b']' => Some(true),
        b'P' | b'X' | b'^' | b'_' => Some(false),
        _ => None,
    }
}

/// Whether `b`, the second byte after 0xC2, is a C1 introducer of a control string (U+0090 DCS, U+0098 SOS, U+009D OSC, U+009E PM,
/// U+009F APC), and whether BEL ends it.
fn opens_after_c2(b: u8) -> Option<bool> {
    match b {
        0x9d => Some(true),
        0x90 | 0x98 | 0x9e | 0x9f => Some(false),
        _ => None,
    }
}

impl StringFilter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends to `out` what of `input` may reach the person's terminal.
    pub fn feed(&mut self, input: &[u8], out: &mut Vec<u8>) {
        for &b in input {
            self.state = self.step(b, out);
        }
    }

    fn step(&self, b: u8, out: &mut Vec<u8>) -> State {
        let string = |bel: bool, len: usize| {
            if len >= MAX_STRING {
                State::Text
            } else {
                State::Str { bel, len }
            }
        };
        match self.state {
            State::Text => match b {
                ESC => State::Esc,
                C2 => State::C2,
                _ => {
                    out.push(b);
                    State::Text
                }
            },
            State::Esc => match opens_after_esc(b) {
                Some(bel) => State::Str { bel, len: 0 },
                None => {
                    out.extend_from_slice(&[ESC, b]);
                    State::Text
                }
            },
            State::C2 => match opens_after_c2(b) {
                Some(bel) => State::Str { bel, len: 0 },
                // A string terminator with no string: nothing to end, and nothing a terminal should see.
                None if b == 0x9c => State::Text,
                None => {
                    out.extend_from_slice(&[C2, b]);
                    State::Text
                }
            },
            State::Str { bel, len } => match b {
                BEL if bel => State::Text,
                ESC => State::StrEsc,
                C2 => State::StrC2 { bel, len },
                _ => string(bel, len + 1),
            },
            State::StrEsc => match b {
                b'\\' => State::Text,
                // Another escape cuts the string short, as a terminal takes it: the string is gone and the escape is read anew.
                _ => match opens_after_esc(b) {
                    Some(bel) => State::Str { bel, len: 0 },
                    None => {
                        out.extend_from_slice(&[ESC, b]);
                        State::Text
                    }
                },
            },
            State::StrC2 { bel, len } => match b {
                0x9c => State::Text,
                _ => string(bel, len + 2),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `input` through a new filter in two chunks split at `at`, and byte by byte.
    fn split_everywhere(input: &[u8]) -> Vec<Vec<u8>> {
        let mut outs = Vec::new();
        for at in 0..=input.len() {
            let mut f = StringFilter::new();
            let mut out = Vec::new();
            f.feed(&input[..at], &mut out);
            f.feed(&input[at..], &mut out);
            outs.push(out);
        }
        let mut f = StringFilter::new();
        let mut out = Vec::new();
        for b in input {
            f.feed(std::slice::from_ref(b), &mut out);
        }
        outs.push(out);
        outs
    }

    fn check(case: &str, input: &[u8], expected: &[u8]) {
        for (i, out) in split_everywhere(input).into_iter().enumerate() {
            assert_eq!(
                out,
                expected,
                "{case}, split {i}: {:?}",
                String::from_utf8_lossy(&out)
            );
        }
    }

    #[test]
    fn control_strings_are_dropped_whole_wherever_a_chunk_ends() {
        let dropped: [(&str, &[u8]); 12] = [
            ("OSC 52, BEL", b"\x1b]52;c;ZXZpbA==\x07"),
            ("OSC 52, ST", b"\x1b]52;c;ZXZpbA==\x1b\\"),
            ("OSC 0 title", b"\x1b]0;owned\x07"),
            ("OSC 2 title, ST", b"\x1b]2;owned\x1b\\"),
            ("OSC 8 link", b"\x1b]8;;https://x.example\x1b\\"),
            ("DCS", b"\x1bP$qm\x1b\\"),
            ("SOS", b"\x1bXhidden\x1b\\"),
            ("PM", b"\x1b^hidden\x1b\\"),
            ("APC", b"\x1b_hidden\x1b\\"),
            ("C1 OSC, C1 ST", "\u{9d}52;c;ZXZpbA==\u{9c}".as_bytes()),
            ("C1 OSC, BEL", "\u{9d}0;owned\u{7}".as_bytes()),
            ("C1 DCS, ESC ST", "\u{90}$qm\u{1b}\\".as_bytes()),
        ];
        for (case, seq) in dropped {
            let input = [b"a".as_slice(), seq, b"b"].concat();
            check(case, &input, b"ab");
        }
        for (case, seq) in [
            ("C1 SOS", "\u{98}x\u{9c}"),
            ("C1 PM", "\u{9e}x\u{9c}"),
            ("C1 APC", "\u{9f}x\u{9c}"),
            ("a lone C1 ST", "\u{9c}"),
        ] {
            let input = [b"a".as_slice(), seq.as_bytes(), b"b"].concat();
            check(case, &input, b"ab");
        }
    }

    #[test]
    fn text_and_csi_pass_so_a_full_screen_program_still_draws() {
        let passed: [(&str, &[u8]); 7] = [
            ("text", b"plain text\r\n"),
            (
                "CSI colour and cursor",
                b"\x1b[31mred\x1b[0m\x1b[2J\x1b[H\x1b[10;5H",
            ),
            ("CSI queries", b"\x1b[6n\x1b[c"),
            ("other ESC sequences", b"\x1b7\x1b8\x1b(B\x1b="),
            ("UTF-8 text", "é © ü 漢字 ✓".as_bytes()),
            ("C1 CSI", "\u{9b}31m".as_bytes()),
            ("BEL in text", b"ding\x07"),
        ];
        for (case, seq) in passed {
            check(case, seq, seq);
        }
    }

    #[test]
    fn a_string_cut_short_by_another_escape_is_dropped_and_the_escape_read_anew() {
        check("OSC then CSI", b"a\x1b]0;owned\x1b[31mred", b"a\x1b[31mred");
        check("OSC then OSC", b"a\x1b]0;x\x1b]52;c;ZQ==\x07b", b"ab");
        // BEL ends only an OSC: inside a DCS it is part of the string.
        check("BEL inside DCS", b"a\x1bPx\x07y\x1b\\b", b"ab");
    }

    #[test]
    fn a_string_that_never_ends_is_given_up_at_the_cap() {
        let mut f = StringFilter::new();
        let mut out = Vec::new();
        f.feed(b"x\x1b]52;c;", &mut out);
        f.feed(&vec![b'A'; MAX_STRING + 10], &mut out);
        // Back on text: what follows the cap is passed, a CSI included, and nothing of the string's head ever is.
        f.feed(b"\x1b[31mz", &mut out);
        let text = String::from_utf8_lossy(&out);
        assert!(text.starts_with('x'), "{text:?}");
        assert!(!text.contains("52;c;"), "{text:?}");
        assert!(text.ends_with("\x1b[31mz"), "{text:?}");
        assert!(out.len() < 32, "only the tail past the cap: {}", out.len());
        // The same with C1 bytes inside the string counted too.
        let mut f = StringFilter::new();
        let mut out = Vec::new();
        f.feed("\u{9d}".as_bytes(), &mut out);
        f.feed("é".repeat(MAX_STRING).as_bytes(), &mut out);
        f.feed(b"z", &mut out);
        assert!(
            out.ends_with(b"z") && out.len() < MAX_STRING + 2,
            "{}",
            out.len()
        );
    }
}
