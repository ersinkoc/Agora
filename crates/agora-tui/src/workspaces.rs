//! ADR-0064 decision 3 (t-617): the terminal client's clean-up of the workspaces one machine made for agents that ended, as the web
//! window's "Clean up workspaces" does. The machine says what may go (nothing would be lost) and what stays and why; the person removes
//! all that may go, or only build output, and the client signs exactly those paths. Pure: the words come through `text`.

use agora_i18n::{key, Arg};
use agora_protocol::v1::{WorkspaceCleanOutcome, WorkspaceEntry};

/// How the caller words a message: a locale id and its arguments.
pub type Text<'a> = &'a dyn Fn(&str, &[(&str, Arg)]) -> String;

/// The capability of a machine that answers the clean-up (the hub publishes it).
pub const CAPABILITY: &str = "workspaces.v1";

/// A workspace that can go at a person's word: nothing would be lost (`waiting` is only the machine's own grace period).
pub fn removable(w: &WorkspaceEntry) -> bool {
    w.state == "cleanable" || w.state == "waiting"
}

/// A workspace whose build output alone can go: not in use, and with some.
pub fn build_output_only(w: &WorkspaceEntry) -> bool {
    w.state != "in-use" && w.build_output_bytes > 0
}

/// Sizes as people read them (one decimal from GB down, whole MB below, at least 1 MB for anything).
pub fn size_text(b: u64) -> String {
    const MB: u64 = 1 << 20;
    const GB: u64 = 1 << 30;
    if b >= GB {
        format!("{:.1} GB", b as f64 / GB as f64)
    } else {
        format!("{} MB", b.div_ceil(MB))
    }
}

/// The locale key that says why a workspace stays.
pub fn kept_key(state: &str, reason: &str) -> &'static str {
    if state == "in-use" {
        return key!("tui-workspaces-kept-in-use");
    }
    match reason {
        "changes" => key!("tui-workspaces-kept-changes"),
        "submodules" => key!("tui-workspaces-kept-submodules"),
        "unmerged" => key!("tui-workspaces-kept-unmerged"),
        "links-moved" => key!("tui-workspaces-kept-links-moved"),
        "moved" => key!("tui-workspaces-kept-moved"),
        "git-failed" => key!("tui-workspaces-kept-git-failed"),
        "ignored" => key!("tui-workspaces-kept-ignored"),
        _ => key!("tui-workspaces-kept-other"),
    }
}

/// The locale key of a refusal of the listing or the clean-up.
pub fn error_key(code: &str) -> &'static str {
    match code {
        "protocol.capability_missing" => key!("tui-workspaces-failed-unsupported"),
        "auth.forbidden" => key!("tui-workspaces-failed-forbidden"),
        "workspace.unknown" => key!("tui-workspaces-failed-unknown"),
        "node.offline" | "node.unreachable" | "node.timeout" => {
            key!("tui-workspaces-failed-offline")
        }
        _ => key!("tui-workspaces-failed"),
    }
}

/// The folder's own name, by which a workspace is told (its full path is not shown).
fn folder(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .find(|s| !s.is_empty())
        .unwrap_or(path)
}

fn plain(s: &str, max: usize) -> String {
    crate::render::plain(s).chars().take(max).collect()
}

/// What a clean-up of `list` offers: the paths that may go and the paths whose build output alone may go (of those that stay), in the
/// machine's order, with the bytes each frees.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Offer {
    pub goes: Vec<String>,
    pub goes_bytes: u64,
    pub builds: Vec<String>,
    pub build_bytes: u64,
}

pub fn offer(list: &[WorkspaceEntry]) -> Offer {
    let mut o = Offer::default();
    for w in list {
        if removable(w) {
            o.goes.push(w.path.clone());
            o.goes_bytes += w.size_bytes;
        } else if build_output_only(w) {
            o.builds.push(w.path.clone());
            o.build_bytes += w.build_output_bytes;
        }
    }
    o
}

/// The question's lines for machine `name`: what can go, what stays and why, and the keys (`y`, `b` when there is build output, `m`
/// when there is another machine, anything else keeps them).
pub fn question(
    name: &str,
    list: &[WorkspaceEntry],
    more_machines: bool,
    text: Text<'_>,
) -> Vec<String> {
    let name = plain(name, 40);
    let mut lines = vec![
        text(
            key!("tui-workspaces-title"),
            &[("name", Arg::Str(name.clone()))],
        ),
        String::new(),
    ];
    if list.is_empty() {
        lines.push(text(
            key!("tui-workspaces-none"),
            &[("name", Arg::Str(name))],
        ));
    }
    let count = |n: usize| Arg::Num(i64::try_from(n).unwrap_or(i64::MAX));
    let goes: Vec<&WorkspaceEntry> = list.iter().filter(|w| removable(w)).collect();
    let stays: Vec<&WorkspaceEntry> = list.iter().filter(|w| !removable(w)).collect();
    if !goes.is_empty() {
        lines.push(text(
            key!("tui-workspaces-can-go"),
            &[("count", count(goes.len()))],
        ));
        for w in &goes {
            lines.push(format!(
                "  {}  {}  {}",
                plain(folder(&w.path), 40),
                plain(&w.branch, 40),
                size_text(w.size_bytes)
            ));
        }
    }
    if !stays.is_empty() {
        lines.push(text(
            key!("tui-workspaces-stays"),
            &[("count", count(stays.len()))],
        ));
        for w in &stays {
            // The branch too, as for those that go: two worktrees may share a folder name under different roots.
            lines.push(format!(
                "  {}  {}  {}",
                plain(folder(&w.path), 40),
                plain(&w.branch, 40),
                text(kept_key(&w.state, &w.reason), &[])
            ));
        }
    }
    lines.push(String::new());
    let o = offer(list);
    if !o.goes.is_empty() {
        lines.push(text(
            key!("tui-workspaces-key-remove"),
            &[
                ("count", count(o.goes.len())),
                ("size", Arg::Str(size_text(o.goes_bytes))),
            ],
        ));
    }
    if !o.builds.is_empty() {
        lines.push(text(
            key!("tui-workspaces-key-build"),
            &[("size", Arg::Str(size_text(o.build_bytes)))],
        ));
    }
    if more_machines {
        lines.push(text(key!("tui-workspaces-key-machine"), &[]));
    }
    lines.push(text(key!("tui-workspaces-key-keep"), &[]));
    lines
}

/// What a clean-up did, in one line.
pub fn done(outcomes: &[WorkspaceCleanOutcome], text: Text<'_>) -> String {
    let freed: u64 = outcomes.iter().map(|o| o.freed_bytes).sum();
    let kept = outcomes.iter().filter(|o| o.action == "kept").count();
    text(
        key!("tui-workspaces-done"),
        &[
            ("size", Arg::Str(size_text(freed))),
            ("kept", Arg::Num(i64::try_from(kept).unwrap_or(i64::MAX))),
        ],
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn ws(path: &str, state: &str, size: u64, build: u64) -> WorkspaceEntry {
        WorkspaceEntry {
            path: path.into(),
            branch: format!("agent/{}", folder(path)),
            state: state.into(),
            size_bytes: size,
            build_output_bytes: build,
            ..Default::default()
        }
    }

    #[test]
    fn only_what_loses_nothing_goes_and_build_output_is_offered_apart() {
        let list = vec![
            ws("/w/claude-1", "cleanable", 2 << 20, 0),
            ws("/w/codex-2", "waiting", 3 << 20, 0),
            ws("/w/codex-3", "left-behind", 9 << 20, 300 << 20),
            ws("/w/claude-4", "in-use", 1 << 20, 50 << 20),
        ];
        let o = offer(&list);
        assert_eq!(
            o.goes,
            vec!["/w/claude-1".to_string(), "/w/codex-2".to_string()]
        );
        assert_eq!(o.goes_bytes, 5 << 20);
        // The one in use keeps its build output too.
        assert_eq!(o.builds, vec!["/w/codex-3".to_string()]);
        assert_eq!(o.build_bytes, 300 << 20);
    }

    #[test]
    fn the_question_says_what_goes_what_stays_and_why_in_words() {
        let say = agora_i18n::Catalog::english();
        let text =
            |id: &str, args: &[(&str, Arg)]| say.render(id, args).unwrap_or_else(|| id.to_string());
        let mut left = ws("/w/codex-3", "left-behind", 9 << 20, 300 << 20);
        left.reason = "changes".into();
        let list = vec![ws("/w/claude-1", "cleanable", 2 << 20, 0), left];
        let lines = question("laptop", &list, true, &text).join("\n");
        assert!(lines.contains("laptop"), "{lines}");
        assert!(lines.contains("claude-1"), "{lines}");
        assert!(
            !lines.contains("/w/"),
            "only folder names are shown: {lines}"
        );
        for shown in [
            "has changes that are not committed",
            "y  remove the one that can go (frees 2 MB)",
            "b  clean only the build output",
            "m  another machine",
            "any other key keeps them",
        ] {
            assert!(lines.contains(shown), "{shown}: {lines}");
        }
        // Every key this module names has words.
        for id in [
            kept_key("in-use", ""),
            kept_key("", "moved"),
            kept_key("", "x"),
            error_key("auth.forbidden"),
            error_key("x"),
            error_key("node.offline"),
        ] {
            assert!(say.render(id, &[]).is_some(), "{id}");
        }
    }

    #[test]
    fn sizes_read_as_people_read_them() {
        assert_eq!(size_text(1), "1 MB");
        assert_eq!(size_text(3 << 20), "3 MB");
        assert_eq!(size_text(3 << 30), "3.0 GB");
    }
}
