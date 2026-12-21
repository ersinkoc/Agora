//! File names Windows reads two ways. One rule for every user of it: the platform layer's names (`valid_component` on Windows and
//! `portable_component` everywhere) and the paths a new lease names (t-581), so the two cannot drift apart.

/// Whether `name`, one component already free of `/`, `\` and NUL, means only itself on Windows: no `:` stream (`a.rs::$DATA` is
/// `a.rs`), no trailing dot or space (dropped when a path is opened: `a.rs.` is `a.rs`), no `~digit` short-name shape (`LONGFI~1.TXT`
/// opens `LongFileName.txt` where short names are made), no wildcard or other character Windows refuses or treats specially, and no
/// reserved device name (`CON`, `aux.rs`, `com¹`). Measured on NTFS (t-581): each of the first three opens the same file as the plain
/// name; Windows also treats the ISO-8859-1 superscript digits ¹ ² ³ as device-number digits.
pub fn windows_plain(name: &str) -> bool {
    if name.contains([':', '<', '>', '"', '|', '?', '*']) || name.chars().any(|c| c < ' ') {
        return false;
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return false;
    }
    // `NAME~1`: an 8.3 alias that names another file under a spelling the secret policy does not know.
    let bytes = name.as_bytes();
    if bytes
        .windows(2)
        .any(|w| w[0] == b'~' && w[1].is_ascii_digit())
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.chars().count() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && matches!(
            stem.chars().last(),
            Some('0'..='9' | '\u{00b9}' | '\u{00b2}' | '\u{00b3}')
        ));
    !reserved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_ntfs_aliases_device_names_superscripts_and_short_names() {
        for bad in [
            "CON",
            "con.rs",
            "aux.txt",
            "nul",
            "prn.md",
            "CONIN$",
            "conout$.log",
            "COM0",
            "LPT9.rs",
            "com\u{00b9}",
            "lpt\u{00b2}.txt",
            "COM\u{00b3}.rs",
            "LONGFI~1.TXT",
            "a~0.rs",
            "a.rs.",
            "a.rs ",
            "a.rs::$DATA",
            "bad\x1fname",
            // t-12214: a device name with spaces before its extension is still the device (Windows drops them).
            "CON .txt",
            "nul  .rs",
            "COM1 .log",
        ] {
            assert!(!windows_plain(bad), "{bad} must be rejected");
        }
    }

    #[test]
    fn allows_plain_names_and_non_alias_lookalikes() {
        for ok in [
            "COM10.rs",
            "LPT.rs",
            "console.rs",
            "~tilde.txt",
            "file~.txt",
            "a~b.txt",
            "pages/[id].tsx",
            "résumé.md",
            "release notes.txt",
        ] {
            assert!(windows_plain(ok), "{ok} should be allowed");
        }
    }
}
