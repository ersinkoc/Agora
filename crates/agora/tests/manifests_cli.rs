//! t-15503: `agora manifests older` and `agora manifests set-aside KIND` in a scratch home. A changed own copy older than the built-in
//! kind is named (also as the JSON `agora update` reads from the new program) and set aside under a new name, never deleted and never
//! over another file; one as new as the built-in kind or newer is refused and stays; an unchanged copy of an older shipped manifest is
//! passed over by itself, so there is nothing to set aside.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

const AGORA: &str = env!("CARGO_BIN_EXE_agora");
const CLAUDE: &str = include_str!("../../../manifests/agents/claude-code.toml");

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn home(tag: &str) -> Home {
    let h = std::env::temp_dir().join(format!("agora-manifests-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&h);
    std::fs::create_dir_all(h.join("manifests")).unwrap();
    Home(h)
}

fn agora(home: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(AGORA)
        .args(args)
        .env("AGORA_HOME", home)
        .env("AGORA_LANG", "en")
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

/// The built-in claude-code manifest with `version` in place of its own, and one comment line more (a person's change).
fn claude_at(version: &str) -> String {
    let line = CLAUDE
        .lines()
        .find(|l| l.starts_with("version = "))
        .unwrap();
    format!(
        "{}# kept by hand\n",
        CLAUDE.replace(line, &format!("version = \"{version}\""))
    )
}

#[test]
fn a_changed_older_copy_is_named_and_set_aside_and_a_newer_one_stays() {
    let h = home("older");
    let file = h.0.join("manifests/claude-code.toml");
    std::fs::write(&file, claude_at("2026.01.01.1")).unwrap();
    // Someone's file already has the first name it would be set aside under.
    let taken = h.0.join("manifests/claude-code.toml.older-2026.01.01.1");
    std::fs::write(&taken, "someone's").unwrap();

    let (code, out) = agora(&h.0, &["manifests", "older", "--json"]);
    assert_eq!(code, 0, "{out}");
    let list: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(list[0]["kind"], "claude-code", "{out}");
    assert_eq!(list[0]["file"], "claude-code.toml");
    assert_eq!(list[0]["from"], "2026.01.01.1");
    assert_eq!(list.as_array().unwrap().len(), 1);

    let (code, out) = agora(&h.0, &["manifests", "set-aside", "claude-code"]);
    assert_eq!(code, 0, "{out}");
    assert!(!file.exists());
    assert_eq!(std::fs::read_to_string(&taken).unwrap(), "someone's");
    let aside = h.0.join("manifests/claude-code.toml.older-2026.01.01.1-2");
    assert_eq!(
        std::fs::read_to_string(&aside).unwrap(),
        claude_at("2026.01.01.1")
    );
    let (_, out) = agora(&h.0, &["manifests", "older", "--json"]);
    assert_eq!(out.trim(), "[]");

    // Nothing older is left: refused, nothing renamed.
    let (code, _) = agora(&h.0, &["manifests", "set-aside", "claude-code"]);
    assert_eq!(code, 1);

    // A newer own copy is not older: refused, and it stays.
    std::fs::write(&file, claude_at("2099.01.01.1")).unwrap();
    let (code, _) = agora(&h.0, &["manifests", "set-aside", "claude-code"]);
    assert_eq!(code, 1);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        claude_at("2099.01.01.1")
    );
}

#[test]
fn an_unchanged_shipped_copy_needs_no_step() {
    let h = home("unchanged");
    std::fs::write(
        h.0.join("manifests/wrongstack.toml"),
        include_str!("../../agora-node/src/manifests/fixtures/wrongstack-v0.2.0.toml"),
    )
    .unwrap();
    let (code, out) = agora(&h.0, &["manifests", "older", "--json"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(out.trim(), "[]", "passed over by itself");
    assert!(
        h.0.join("manifests/wrongstack.toml").exists(),
        "left where it is"
    );
}
