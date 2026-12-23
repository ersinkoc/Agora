//! The Turkish UI reserves “pano” for the clipboard (docs/ux/visual-language.md).
use std::{fs, io, path::Path};

#[test]
fn pano_only_names_the_clipboard() -> io::Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales/tr");
    let clipboard = std::collections::BTreeSet::from([
        "audit-action-clipboard",
        "clipboard-copy-failed",
        "clipboard-setup-line",
        "clipboard-window-add",
        "clipboard-window-clear",
        "clipboard-window-devices",
        "clipboard-window-empty",
        "clipboard-window-error",
        "clipboard-window-loading",
        "clipboard-window-local-only",
        "clipboard-window-native-paste",
        "clipboard-window-title",
        "paste-refused-keys",
        "paste-refused-touch",
        "terminal-copy-offer",
        "tui-copied",
        "tui-copied-text",
    ]);
    let mut found = std::collections::BTreeSet::new();
    for file in fs::read_dir(dir)? {
        let path = file?.path();
        if path.extension().is_none_or(|ext| ext != "ftl") {
            continue;
        }
        let source = fs::read_to_string(&path)?;
        let mut key = "";
        for (i, line) in source.lines().enumerate() {
            if line.trim_start().starts_with('#') {
                continue;
            }
            if !line.starts_with(char::is_whitespace) {
                key = line.split_once('=').map_or("", |(id, _)| id.trim());
            }
            if line
                .split(|c: char| !c.is_alphabetic())
                .any(|word| word.to_ascii_lowercase().starts_with("pano"))
            {
                assert!(
                    clipboard.contains(key),
                    "{}:{} {key}",
                    path.display(),
                    i + 1
                );
                found.insert(key.to_owned());
            }
        }
    }
    for key in clipboard {
        assert!(found.contains(key), "Unused clipboard exception: {key}");
    }
    Ok(())
}
