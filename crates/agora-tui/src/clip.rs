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
/// invisible or direction-changing character: what is copied must read as what it does.
pub fn offerable(raw: &str) -> Option<String> {
    let text = raw.replace("\r\n", "\n");
    let refused =
        |c: char| (c.is_control() && c != '\n' && c != '\t') || agora_core::text::is_hidden(c);
    (!text.chars().all(|c| c == '\n' || c == '\t') && !text.chars().any(refused)).then_some(text)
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

    /// Pinned on purpose (ADR-0150 as written, a question for the maintainer): an emoji with a variation selector or a joiner is
    /// refused like any invisible character.
    #[test]
    fn an_emoji_with_a_variation_selector_is_refused_for_now() {
        assert_eq!(offerable("Done \u{2714}\u{fe0f}"), None);
        assert_eq!(offerable("team \u{1f468}\u{200d}\u{1f4bb}"), None);
        assert_eq!(offerable("Done \u{2714}").as_deref(), Some("Done \u{2714}"));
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
