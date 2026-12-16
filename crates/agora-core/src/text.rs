//! Text an agent wrote, as a person is shown it (ADR-0057). Characters that change how text looks without being seen (format
//! characters, tags, variation selectors, invisible fillers) can make an approval show something other than what is signed and run:
//! the node refuses them in a start request, and clients show any that reach them as visible escapes.

/// Code point ranges (inclusive) of characters that are invisible or change how text around them looks: Default_Ignorable_Code_Point
/// and every format character (Cf), the line and paragraph separators, and the private use areas. Pinned to `hidden-characters.txt`,
/// which the web client is tested against too.
pub const HIDDEN: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),
    (0x034F, 0x034F),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180F),
    (0x200B, 0x200F),
    (0x2028, 0x202E),
    (0x2060, 0x206F),
    (0x2800, 0x2800),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFEFF, 0xFEFF),
    (0xFFA0, 0xFFA0),
    (0xFFF0, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0000, 0xE0FFF),
    (0xE000, 0xF8FF),
    (0xF0000, 0xFFFFD),
    (0x100000, 0x10FFFD),
];

/// A character in [`HIDDEN`].
pub fn is_hidden(c: char) -> bool {
    let c = u32::from(c);
    HIDDEN.iter().any(|(lo, hi)| (*lo..=*hi).contains(&c))
}

/// ADR-0150 with T106: the emoji code points (Extended_Pictographic, Unicode 17.0) that a variation selector may follow and a zero
/// width joiner may join, sorted. Pinned to `pictographic.txt`, which the web client is tested against too.
pub const PICTOGRAPHIC: &[(u32, u32)] = &[
    (0x00A9, 0x00A9),
    (0x00AE, 0x00AE),
    (0x203C, 0x203C),
    (0x2049, 0x2049),
    (0x2122, 0x2122),
    (0x2139, 0x2139),
    (0x2194, 0x2199),
    (0x21A9, 0x21AA),
    (0x231A, 0x231B),
    (0x2328, 0x2328),
    (0x23CF, 0x23CF),
    (0x23E9, 0x23F3),
    (0x23F8, 0x23FA),
    (0x24C2, 0x24C2),
    (0x25AA, 0x25AB),
    (0x25B6, 0x25B6),
    (0x25C0, 0x25C0),
    (0x25FB, 0x25FE),
    (0x2600, 0x2604),
    (0x260E, 0x260E),
    (0x2611, 0x2611),
    (0x2614, 0x2615),
    (0x2618, 0x2618),
    (0x261D, 0x261D),
    (0x2620, 0x2620),
    (0x2622, 0x2623),
    (0x2626, 0x2626),
    (0x262A, 0x262A),
    (0x262E, 0x262F),
    (0x2638, 0x263A),
    (0x2640, 0x2640),
    (0x2642, 0x2642),
    (0x2648, 0x2653),
    (0x265F, 0x2660),
    (0x2663, 0x2663),
    (0x2665, 0x2666),
    (0x2668, 0x2668),
    (0x267B, 0x267B),
    (0x267E, 0x267F),
    (0x2692, 0x2697),
    (0x2699, 0x2699),
    (0x269B, 0x269C),
    (0x26A0, 0x26A1),
    (0x26A7, 0x26A7),
    (0x26AA, 0x26AB),
    (0x26B0, 0x26B1),
    (0x26BD, 0x26BE),
    (0x26C4, 0x26C5),
    (0x26C8, 0x26C8),
    (0x26CE, 0x26CF),
    (0x26D1, 0x26D1),
    (0x26D3, 0x26D4),
    (0x26E9, 0x26EA),
    (0x26F0, 0x26F5),
    (0x26F7, 0x26FA),
    (0x26FD, 0x26FD),
    (0x2702, 0x2702),
    (0x2705, 0x2705),
    (0x2708, 0x270D),
    (0x270F, 0x270F),
    (0x2712, 0x2712),
    (0x2714, 0x2714),
    (0x2716, 0x2716),
    (0x271D, 0x271D),
    (0x2721, 0x2721),
    (0x2728, 0x2728),
    (0x2733, 0x2734),
    (0x2744, 0x2744),
    (0x2747, 0x2747),
    (0x274C, 0x274C),
    (0x274E, 0x274E),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2763, 0x2764),
    (0x2795, 0x2797),
    (0x27A1, 0x27A1),
    (0x27B0, 0x27B0),
    (0x27BF, 0x27BF),
    (0x2934, 0x2935),
    (0x2B05, 0x2B07),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
    (0x3030, 0x3030),
    (0x303D, 0x303D),
    (0x3297, 0x3297),
    (0x3299, 0x3299),
    (0x1F004, 0x1F004),
    (0x1F02C, 0x1F02F),
    (0x1F094, 0x1F09F),
    (0x1F0AF, 0x1F0B0),
    (0x1F0C0, 0x1F0C0),
    (0x1F0CF, 0x1F0D0),
    (0x1F0F6, 0x1F0FF),
    (0x1F170, 0x1F171),
    (0x1F17E, 0x1F17F),
    (0x1F18E, 0x1F18E),
    (0x1F191, 0x1F19A),
    (0x1F1AE, 0x1F1E5),
    (0x1F201, 0x1F20F),
    (0x1F21A, 0x1F21A),
    (0x1F22F, 0x1F22F),
    (0x1F232, 0x1F23A),
    (0x1F23C, 0x1F23F),
    (0x1F249, 0x1F25F),
    (0x1F266, 0x1F321),
    (0x1F324, 0x1F393),
    (0x1F396, 0x1F397),
    (0x1F399, 0x1F39B),
    (0x1F39E, 0x1F3F0),
    (0x1F3F3, 0x1F3F5),
    (0x1F3F7, 0x1F3FA),
    (0x1F400, 0x1F4FD),
    (0x1F4FF, 0x1F53D),
    (0x1F549, 0x1F54E),
    (0x1F550, 0x1F567),
    (0x1F56F, 0x1F570),
    (0x1F573, 0x1F57A),
    (0x1F587, 0x1F587),
    (0x1F58A, 0x1F58D),
    (0x1F590, 0x1F590),
    (0x1F595, 0x1F596),
    (0x1F5A4, 0x1F5A5),
    (0x1F5A8, 0x1F5A8),
    (0x1F5B1, 0x1F5B2),
    (0x1F5BC, 0x1F5BC),
    (0x1F5C2, 0x1F5C4),
    (0x1F5D1, 0x1F5D3),
    (0x1F5DC, 0x1F5DE),
    (0x1F5E1, 0x1F5E1),
    (0x1F5E3, 0x1F5E3),
    (0x1F5E8, 0x1F5E8),
    (0x1F5EF, 0x1F5EF),
    (0x1F5F3, 0x1F5F3),
    (0x1F5FA, 0x1F64F),
    (0x1F680, 0x1F6C5),
    (0x1F6CB, 0x1F6D2),
    (0x1F6D5, 0x1F6E5),
    (0x1F6E9, 0x1F6E9),
    (0x1F6EB, 0x1F6F0),
    (0x1F6F3, 0x1F6FF),
    (0x1F7DA, 0x1F7FF),
    (0x1F80C, 0x1F80F),
    (0x1F848, 0x1F84F),
    (0x1F85A, 0x1F85F),
    (0x1F888, 0x1F88F),
    (0x1F8AE, 0x1F8AF),
    (0x1F8BC, 0x1F8BF),
    (0x1F8C2, 0x1F8CF),
    (0x1F8D9, 0x1F8FF),
    (0x1F90C, 0x1F93A),
    (0x1F93C, 0x1F945),
    (0x1F947, 0x1F9FF),
    (0x1FA58, 0x1FA5F),
    (0x1FA6E, 0x1FAFF),
    (0x1FC00, 0x1FFFD),
];

/// A character in [`PICTOGRAPHIC`].
pub fn is_pictographic(c: char) -> bool {
    let c = u32::from(c);
    PICTOGRAPHIC
        .binary_search_by(|(lo, hi)| {
            if *hi < c {
                std::cmp::Ordering::Less
            } else if *lo > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Whether the hidden character at `i` of `chars` is part of an emoji sequence, so a clipboard offer or a last reply may keep it
/// (ADR-0150 with T106): a variation selector (U+FE0E, U+FE0F) right after an emoji, or U+FE0F in a keycap (`[0-9#*]`, U+FE0F,
/// U+20E3); a zero width joiner (U+200D) between two emoji, the first of them maybe with its skin tone (U+1F3FB–1F3FF) or its
/// U+FE0F. Any other hidden character, and these anywhere else, is not.
pub fn in_emoji_sequence(chars: &[char], i: usize) -> bool {
    let at = |k: Option<usize>| k.and_then(|k| chars.get(k)).copied();
    let (prev, next) = (at(i.checked_sub(1)), at(i.checked_add(1)));
    let emoji = |c: Option<char>| c.is_some_and(is_pictographic);
    match chars.get(i) {
        Some('\u{fe0e}') => emoji(prev),
        Some('\u{fe0f}') => {
            emoji(prev)
                || (prev.is_some_and(|p| p.is_ascii_digit() || p == '#' || p == '*')
                    && next == Some('\u{20e3}'))
        }
        Some('\u{200d}') => {
            let skin = prev.is_some_and(|p| ('\u{1f3fb}'..='\u{1f3ff}').contains(&p))
                && emoji(at(i.checked_sub(2)));
            let selected = prev == Some('\u{fe0f}') && emoji(at(i.checked_sub(2)));
            emoji(next) && (emoji(prev) || skin || selected)
        }
        _ => false,
    }
}

/// `text` with every hidden character and every control character other than a line break or a tab written as a visible `\u{…}`
/// escape, so what is shown is what was sent.
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if is_hidden(c) || (c.is_control() && c != '\n' && c != '\t') {
            out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

/// The text of a file that is UTF-16 with a byte-order mark (little-endian `FF FE` or big-endian `FE FF`; Windows PowerShell 5.1's
/// `>` writes the former), without the mark, for showing it (#940). `None` for anything else: no mark, an odd length, a lone
/// surrogate, or a control character other than a tab, a line break, a carriage return or a form feed (a NUL among them), so
/// binary data that happens to start with a mark is still not text. The bytes themselves are never changed or written back.
pub fn utf16_text(data: &[u8]) -> Option<String> {
    let little = match data.get(..2)? {
        [0xff, 0xfe] => true,
        [0xfe, 0xff] => false,
        _ => return None,
    };
    let (pairs, odd) = data[2..].as_chunks::<2>();
    if !odd.is_empty() {
        return None;
    }
    let units = pairs.iter().map(|&p| {
        if little {
            u16::from_le_bytes(p)
        } else {
            u16::from_be_bytes(p)
        }
    });
    let mut out = String::with_capacity(data.len());
    for c in char::decode_utf16(units) {
        let c = c.ok()?;
        if c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\x0c') {
            return None;
        }
        out.push(c);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_with_a_byte_order_mark_is_text_and_nothing_else_is() {
        let enc = |text: &str, little: bool| {
            let mut out = if little {
                vec![0xff, 0xfe]
            } else {
                vec![0xfe, 0xff]
            };
            for u in text.encode_utf16() {
                out.extend(if little {
                    u.to_le_bytes()
                } else {
                    u.to_be_bytes()
                });
            }
            out
        };
        assert_eq!(
            utf16_text(&enc("hello\r\n", true)).as_deref(),
            Some("hello\r\n")
        );
        assert_eq!(
            utf16_text(&enc("h\u{e9}llo \u{1f600}\tx\x0c", false)).as_deref(),
            Some("h\u{e9}llo \u{1f600}\tx\x0c")
        );
        assert_eq!(utf16_text(&[0xff, 0xfe]).as_deref(), Some(""));
        // No mark, an odd length, a lone surrogate, a NUL, another control character: not text.
        assert_eq!(utf16_text(b"h\0i\0"), None);
        assert_eq!(utf16_text(&[0xff, 0xfe, b'h', 0, b'i']), None);
        assert_eq!(utf16_text(&[0xff, 0xfe, 0x00, 0xd8, b'h', 0]), None);
        assert_eq!(utf16_text(&enc("a\0b", true)), None);
        assert_eq!(utf16_text(&enc("a\u{1}b", true)), None);
        assert_eq!(utf16_text(&enc("a\u{85}b", false)), None);
        assert_eq!(utf16_text(&[]), None);
    }

    #[test]
    fn the_list_is_the_shared_file() {
        let file: Vec<(u32, u32)> = include_str!("hidden-characters.txt")
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| {
                let (lo, hi) = l.split_once('-').unwrap_or((l, l));
                (
                    u32::from_str_radix(lo, 16).unwrap_or(0),
                    u32::from_str_radix(hi, 16).unwrap_or(0),
                )
            })
            .collect();
        assert_eq!(file, HIDDEN);
    }

    #[test]
    fn the_pictographic_list_is_the_shared_file() {
        let file: Vec<(u32, u32)> = include_str!("pictographic.txt")
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| {
                let (lo, hi) = l.split_once('-').unwrap_or((l, l));
                (
                    u32::from_str_radix(lo, 16).unwrap_or(0),
                    u32::from_str_radix(hi, 16).unwrap_or(0),
                )
            })
            .collect();
        assert_eq!(file, PICTOGRAPHIC);
        assert!(PICTOGRAPHIC.windows(2).all(|w| w[0].1 < w[1].0));
        assert!(
            is_pictographic('\u{2714}')
                && is_pictographic('\u{1f4bb}')
                && is_pictographic('\u{1ffd0}')
        );
        assert!(!is_pictographic('a') && !is_pictographic('1') && !is_pictographic('\u{1f3fb}'));
    }

    #[test]
    fn a_joiner_needs_an_emoji_before_its_skin_tone() {
        // A joiner sits between two emoji; a bare modifier is not the first emoji.
        assert!(in_emoji_sequence(
            &['\u{1f469}', '\u{1f3fd}', '\u{200d}', '\u{1f4bb}'],
            2
        ));
        assert!(!in_emoji_sequence(
            &['\u{1f3fd}', '\u{200d}', '\u{1f4bb}'],
            1
        ));
        assert!(!in_emoji_sequence(&['a', '\u{200d}', '\u{1f4bb}'], 1));
    }

    #[test]
    fn hidden_characters_are_named_and_shown() {
        assert_eq!(visible("a\tb\r\nc"), "a\tb\\u{d}\nc");
        for c in [
            '\u{ad}',
            '\u{61c}',
            '\u{180e}',
            '\u{200b}',
            '\u{200f}',
            '\u{202e}',
            '\u{2060}',
            '\u{2064}',
            '\u{2066}',
            '\u{2069}',
            '\u{feff}',
            '\u{e0041}',
            '\u{fe0f}',
            '\u{115f}',
            '\u{1160}',
            '\u{2800}',
            '\u{3164}',
            '\u{ffa0}',
        ] {
            assert!(is_hidden(c), "{:x}", u32::from(c));
        }
        for c in ['a', 'ü', 'ş', '🚀', ' ', '\u{a0}'] {
            assert!(!is_hidden(c), "{:x}", u32::from(c));
        }
        assert_eq!(visible("a\u{200b}b\u{1b}c\nd"), "a\\u{200b}b\\u{1b}c\nd");
    }

    #[test]
    fn keycaps_need_a_supported_base_and_the_enclosing_mark() {
        for base in ['0', '9', '#', '*'] {
            assert!(in_emoji_sequence(&[base, '\u{fe0f}', '\u{20e3}'], 1));
            assert!(!in_emoji_sequence(&[base, '\u{fe0f}'], 1));
            assert!(!in_emoji_sequence(&[base, '\u{fe0f}', 'x'], 1));
        }
        assert!(!in_emoji_sequence(&['a', '\u{fe0f}', '\u{20e3}'], 1));
    }

    #[test]
    fn a_joiner_can_follow_an_emoji_with_a_variation_selector() {
        let joined = |middle| in_emoji_sequence(&['❤', middle, '\u{200d}', '🔥'], 2);
        assert!(joined('\u{fe0f}'));
        assert!(!joined('x'));
        assert!(!in_emoji_sequence(&['❤', '\u{fe0f}', '\u{200d}'], 2));
    }
}
