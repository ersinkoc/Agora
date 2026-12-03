//! Copying text to the user's clipboard through the terminal (OSC 52): works over SSH and in most terminals, with nothing to
//! install. A terminal that does not support it ignores the sequence.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The bytes that put `text` on the clipboard.
pub fn osc52(text: &str) -> Vec<u8> {
    let mut out = b"\x1b]52;c;".to_vec();
    out.extend(base64(text.as_bytes()));
    out.push(0x07);
    out
}

/// The longest text offered for copying, in bytes of UTF-8: a whole agent reply, as the node cuts it (ADR-0150, the web's `MAX_OFFER`).
pub const MAX_OFFER: usize = 256 * 1024;

/// `text` cut to [`MAX_OFFER`] bytes on a character boundary, and whether it was cut.
pub fn bounded(text: &str) -> (&str, bool) {
    if text.len() <= MAX_OFFER {
        return (text, false);
    }
    let mut end = MAX_OFFER;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], true)
}

/// Text the client may offer for copying (ADR-0150, as the web's clipboard offer, T106): `\r\n` made `\n`, or `None` when it is empty
/// (or only line breaks and tabs) or holds a control character other than a line break or a tab (a lone `\r` among them), or an
/// invisible or direction-changing character outside an emoji sequence (`agora_core::text::in_emoji_sequence`: a variation selector
/// after an emoji or in a keycap, a joiner between two emoji): what is copied must read as what it does.
pub fn offerable(raw: &str) -> Option<String> {
    use agora_core::text::{in_emoji_sequence, is_hidden};
    let text = raw.replace("\r\n", "\n");
    if text.chars().all(|c| c == '\n' || c == '\t') {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let refused = |(i, &c): (usize, &char)| {
        (c.is_control() && c != '\n' && c != '\t')
            || (is_hidden(c) && !in_emoji_sequence(&chars, i))
    };
    (!chars.iter().enumerate().any(refused)).then_some(text)
}

/// How many lines a text spans (a last line break ends the last line, it does not start another), as the web counts them.
pub fn line_count(text: &str) -> usize {
    1 + text
        .strip_suffix('\n')
        .unwrap_or(text)
        .matches('\n')
        .count()
}

fn base64(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]);
            } else {
                out.push(b'=');
            }
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_alphabet_and_padding() {
        let enc = |s: &str| String::from_utf8(base64(s.as_bytes())).unwrap();
        assert_eq!(enc(""), "");
        assert_eq!(enc("f"), "Zg==");
        assert_eq!(enc("fo"), "Zm8=");
        assert_eq!(enc("foo"), "Zm9v");
        assert_eq!(enc("foobar"), "Zm9vYmFy");
        assert_eq!(enc("ağ"), "YcSf");
    }

    /// ADR-0150: line breaks and tabs stay (`\r\n` is one break); a lone `\r`, another control, a direction change or an invisible
    /// character refuses the text, and so does one of only breaks and tabs.
    #[test]
    fn only_text_that_reads_as_it_does_is_offered() {
        assert_eq!(offerable("a\r\nb\tc\n").as_deref(), Some("a\nb\tc\n"));
        for refused in [
            "a\rb",
            "a\u{1b}[2Jb",
            "run\u{202e}txt",
            "x\u{200b}y",
            "\n\t",
            "",
        ] {
            assert_eq!(offerable(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn a_longer_text_is_cut_on_a_character() {
        assert_eq!(bounded("short"), ("short", false));
        let long = "é".repeat(MAX_OFFER);
        let (cut, was) = bounded(&long);
        assert!(was && cut.len() <= MAX_OFFER && cut.chars().all(|c| c == 'é'));
    }

    /// agent-113's decision on ADR-0150 with T106: emoji sequences are offered (a variation selector after an emoji, a keycap, a joiner
    /// between emoji, a skin tone); a joiner or selector anywhere else, and a direction change inside a sequence, still refuse the text.
    #[test]
    fn emoji_sequences_are_offered_and_nothing_else_hidden() {
        for ok in [
            "Done \u{2714}\u{fe0f}",
            "\u{26a0}\u{fe0f} careful",
            "step 1\u{fe0f}\u{20e3}",
            "\u{1f469}\u{200d}\u{1f4bb} at work",
            "\u{1f44d}\u{1f3fd}",
            "\u{1f469}\u{1f3fd}\u{200d}\u{1f4bb}",
            "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}",
            "\u{2764}\u{fe0e}",
        ] {
            assert_eq!(offerable(ok).as_deref(), Some(ok), "{ok:?}");
        }
        for refused in [
            "a\u{200d}b",
            "\u{fe0f}x",
            "x\u{fe0f}",
            "\u{1f469}\u{200d}",
            "\u{200d}\u{1f4bb}",
            "\u{1f469}\u{200d}\u{202e}\u{1f4bb}",
            "\u{1f469}\u{202e}\u{200d}\u{1f4bb}",
            "1\u{fe0f}",
            "\u{2714}\u{fe00}",
            "\u{2714}\u{200b}",
            "\u{1f469}\u{200c}\u{1f4bb}",
        ] {
            assert_eq!(offerable(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn lines_are_counted_as_the_window_counts_them() {
        assert_eq!(line_count("one"), 1);
        assert_eq!(line_count("one\n"), 1);
        assert_eq!(line_count("one\ntwo"), 2);
        assert_eq!(line_count("a\n\n"), 2);
    }

    #[test]
    fn the_sequence_is_osc_52_ended_by_bel() {
        assert_eq!(osc52("hi"), b"\x1b]52;c;aGk=\x07");
    }
}
