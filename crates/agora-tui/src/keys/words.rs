//! The keys the terminal client's sentences name (F518975): the footer, the command list and any "press x" take them from the keys in
//! force ([`Keymap`]), never from the text. A sentence of `locales/*/tui.ftl` carries `{ $key-… }`; [`fill`] puts the keys in once, when
//! the client starts, so nothing is looked up while drawing. Pure.
//!
//! A command that has no key now shows none: its item leaves the footer and its brackets leave the command list. A sentence that needs
//! the action to make sense ("Press t to see why") names the way that is left instead, the command list and the command's name there.

use agora_i18n::{key, Catalog};

use super::map::Keymap;
use super::strokes::{Binding, Stroke};

/// How a key is written, as each kind of sentence writes it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cap {
    /// `z`, `N`, `Ctrl+G z`.
    Letter,
    /// `Shift+R`.
    Named,
    /// `Ctrl K`.
    Spaced,
}

/// What a sentence's parameter stands for: the first key of the first of these commands that has one, or (`all`) the keys of all.
struct Param {
    name: &'static str,
    commands: &'static [&'static str],
    all: bool,
    /// Inside an agent's tab, where only an Alt key is not the agent's.
    tab: bool,
    cap: Cap,
}

const fn one(name: &'static str, commands: &'static [&'static str]) -> Param {
    Param {
        name,
        commands,
        all: false,
        tab: false,
        cap: Cap::Letter,
    }
}

const PARAMS: &[Param] = &[
    Param {
        cap: Cap::Spaced,
        ..one("key-commands", &["palette.open"])
    },
    Param {
        tab: true,
        ..one("key-commands-tab", &["palette.open"])
    },
    one("key-mouse", &["window.mouse"]),
    Param {
        tab: true,
        ..one("key-mouse-tab", &["window.mouse"])
    },
    Param {
        all: true,
        tab: true,
        ..one(
            "key-tabs",
            &[
                "pane.tab-1",
                "pane.tab-2",
                "pane.tab-3",
                "pane.tab-4",
                "pane.tab-5",
                "pane.tab-6",
                "pane.tab-7",
                "pane.tab-8",
                "pane.tab-9",
            ],
        )
    },
    Param {
        all: true,
        ..one("key-panes", &["layout.pane-previous", "layout.pane-next"])
    },
    Param {
        all: true,
        ..one(
            "key-layouts",
            &[
                "layout.preset-1x1",
                "layout.preset-2x1",
                "layout.preset-1x2",
                "layout.preset-2x2",
                "layout.preset-focus",
                "layout.preset-3x2",
            ],
        )
    },
    one("key-layout-1x1", &["layout.preset-1x1"]),
    one("key-layout-2x1", &["layout.preset-2x1"]),
    one("key-layout-1x2", &["layout.preset-1x2"]),
    one("key-layout-2x2", &["layout.preset-2x2"]),
    one("key-layout-focus", &["layout.preset-focus"]),
    one("key-layout-3x2", &["layout.preset-3x2"]),
    one("key-pane-next", &["layout.pane-next"]),
    one("key-maximize", &["layout.maximize"]),
    // In a tiled layout the key that closes a tab closes the pane.
    one("key-close-pane", &["layout.close-pane", "tab.close"]),
    one("key-quit", &["app.quit"]),
    one("key-next", &["attention.next"]),
    one("key-details", &["window.details"]),
    one("key-start", &["agent.start"]),
    one("key-folder", &["agent.start-in-folder"]),
    one("key-stop", &["agent.stop"]),
    one("key-resume", &["agent.resume"]),
    one("key-again", &["agent.start-again"]),
    one("key-changes", &["agent.review"]),
    one("key-files", &["agent.files"]),
    one("key-board", &["board.open"]),
    one("key-remove", &["agent.remove"]),
    one("key-ask", &["device.ask"]),
    one("key-devices", &["devices.approve"]),
    one("key-grant", &["typing.grant"]),
    one("key-pair", &["machines.pair"]),
    one("key-theme", &["theme.choose"]),
    Param {
        cap: Cap::Named,
        ..one("key-last-reply", &["agent.last-reply"])
    },
    Param {
        cap: Cap::Named,
        ..one("key-open-url", &["open-url.open"])
    },
    Param {
        cap: Cap::Named,
        ..one("key-read-files", &["panes.read-files"])
    },
];

/// The command list's name of each command it lists. A name without a key of its own in the text gets the person's key when the file
/// gives the command one.
const NAMES: &[(&str, &str)] = &[
    ("attention.next", key!("tui-app-cmd-next")),
    ("agent.start", key!("tui-app-cmd-start")),
    ("agent.start-in-folder", key!("tui-app-cmd-folder")),
    ("agent.stop", key!("tui-app-cmd-stop")),
    ("agent.resume", key!("tui-app-cmd-resume")),
    ("agent.start-again", key!("tui-app-cmd-again")),
    ("agent.remove", key!("tui-app-cmd-remove")),
    ("agent.review", key!("tui-app-cmd-review")),
    ("agent.files", key!("tui-app-cmd-files")),
    ("agent.helpers", key!("tui-app-cmd-helpers")),
    ("board.open", key!("tui-app-cmd-board")),
    ("device.ask", key!("tui-app-cmd-ask")),
    ("devices.approve", key!("tui-app-cmd-devices")),
    ("typing.grant", key!("tui-app-cmd-grant")),
    ("machines.pair", key!("tui-app-cmd-pair")),
    ("theme.choose", key!("tui-app-cmd-theme")),
    ("agent.last-reply", key!("tui-app-cmd-last-reply")),
    ("panes.read-files", key!("tui-app-cmd-read-files")),
    ("open-url.open", key!("tui-app-cmd-open-offered")),
    ("window.mouse", key!("tui-app-cmd-mouse")),
    ("window.details", key!("tui-app-cmd-inspector")),
    ("tab.close", key!("tui-app-cmd-close")),
    ("machines.clean-up", key!("tui-app-cmd-cleanup")),
    ("machines.rename", key!("tui-app-cmd-rename-machine")),
    ("machines.workspaces", key!("tui-app-cmd-workspaces")),
    (
        "agent.remove-workspace",
        key!("tui-app-cmd-remove-workspace"),
    ),
    ("app.quit", key!("tui-app-cmd-quit")),
    ("layout.preset-1x1", key!("tui-layout-cmd-1x1")),
    ("layout.preset-2x1", key!("tui-layout-cmd-2x1")),
    ("layout.preset-1x2", key!("tui-layout-cmd-1x2")),
    ("layout.preset-2x2", key!("tui-layout-cmd-2x2")),
    ("layout.preset-focus", key!("tui-layout-cmd-focus")),
    ("layout.preset-3x2", key!("tui-layout-cmd-3x2")),
    ("layout.maximize", key!("tui-layout-cmd-maximize")),
    ("layout.maximize", key!("tui-layout-cmd-restore")),
    ("layout.pane-next", key!("tui-layout-cmd-next-pane")),
    ("layout.split-right", key!("tui-layout-cmd-split-right")),
    ("layout.split-down", key!("tui-layout-cmd-split-down")),
    ("layout.close-pane", key!("tui-layout-cmd-close-pane")),
    ("layout.swap-next", key!("tui-layout-cmd-swap")),
    ("layout.move-next", key!("tui-layout-cmd-move")),
    ("layout.take-out", key!("tui-layout-cmd-take-out")),
    ("layout.wider", key!("tui-layout-cmd-wider")),
    ("layout.narrower", key!("tui-layout-cmd-narrower")),
    ("layout.taller", key!("tui-layout-cmd-taller")),
    ("layout.shorter", key!("tui-layout-cmd-shorter")),
    ("layout.save-as", key!("tui-layout-cmd-save-as")),
    ("layout.reset", key!("tui-layout-cmd-reset")),
];

fn stroke(s: &Stroke, cap: Cap) -> String {
    let letter = s.key.len() == 1 && s.key.as_bytes()[0].is_ascii_alphabetic();
    if cap != Cap::Named && letter && !s.ctrl && !s.alt && !s.meta {
        return if s.shift {
            s.key.to_uppercase()
        } else {
            s.key.clone()
        };
    }
    super::strokes::stroke_label(s)
}

fn written(b: &Binding, cap: Cap) -> String {
    let text = b
        .iter()
        .map(|s| stroke(s, cap))
        .collect::<Vec<_>>()
        .join(" ");
    // `Ctrl K`, for a key held with one other; a chord keeps its plus signs, or the two keys would read as one.
    if cap == Cap::Spaced && b.len() == 1 {
        text.replacen('+', " ", usize::MAX)
    } else {
        text
    }
}

/// Several keys as one hint: `h / l`, and digits in a row as `1…6` (`Alt+1…9`).
fn together(keys: &[String]) -> String {
    let split = |k: &String| {
        let digit = k.chars().last().and_then(|c| c.to_digit(10))?;
        Some((k[..k.len() - 1].to_string(), digit))
    };
    let parts: Option<Vec<(String, u32)>> = keys.iter().map(split).collect();
    match parts {
        Some(p)
            if p.len() > 2
                && p.windows(2)
                    .all(|w| w[0].0 == w[1].0 && w[0].1 + 1 == w[1].1) =>
        {
            format!("{}…{}", keys[0], p[p.len() - 1].1)
        }
        _ => keys.join(" / "),
    }
}

fn value(p: &Param, map: &Keymap) -> Option<String> {
    let mut keys = p
        .commands
        .iter()
        .filter_map(|c| map.reachable(c, p.tab).map(|b| written(b, p.cap)));
    if p.all {
        let all: Vec<String> = keys.collect();
        (!all.is_empty()).then(|| together(&all))
    } else {
        keys.next()
    }
}

/// The command list's name of a command, without a key: `Theme…`.
fn name_of(catalog: &Catalog, command: &str) -> Option<String> {
    let (_, id) = NAMES.iter().find(|(c, _)| *c == command)?;
    let body = catalog.source(id)?;
    Some(match body.find(" ({ $key-") {
        Some(at) => body[..at].to_string(),
        None => body.to_string(),
    })
}

/// `catalog` with the keys in force in every sentence that names one.
pub fn fill(catalog: &Catalog, map: &Keymap) -> Catalog {
    let mut out = catalog.clone();
    let keyed: Vec<(String, String)> = catalog
        .ids()
        .filter_map(|id| Some((id.to_string(), catalog.source(id)?.to_string())))
        .filter(|(_, body)| body.contains("{ $key-"))
        .collect();
    for (id, mut body) in keyed {
        for p in PARAMS {
            let hole = format!("{{ ${} }}", p.name);
            if !body.contains(&hole) {
                continue;
            }
            body = match value(p, map) {
                Some(key) => body.replace(&hole, &key),
                None => without(catalog, &id, &body, &hole, p, map),
            };
        }
        out.set(&id, body);
    }
    for (command, id) in NAMES {
        let own = map
            .reachable(command, false)
            .filter(|b| map.is_own(command, b));
        if let (Some(b), Some(body)) = (own, catalog.source(id)) {
            if !body.contains("{ $key-") {
                let key = written(b, Cap::Letter);
                out.set(id, format!("{body} ({key})"));
            }
        }
    }
    out
}

/// A sentence whose parameter `hole` has no key.
fn without(catalog: &Catalog, id: &str, body: &str, hole: &str, p: &Param, map: &Keymap) -> String {
    // The mouse's state, and what its key does in brackets; a command's name, and its key in brackets.
    let bracketed = id.starts_with("tui-app-mouse-")
        || id.starts_with("tui-app-cmd-")
        || id.starts_with("tui-layout-cmd-");
    if bracketed {
        return body.find(" (").map_or(body, |at| &body[..at]).to_string();
    }
    if body.contains(" · ") {
        return body
            .split(" · ")
            .filter(|item| !item.contains(hole))
            .collect::<Vec<_>>()
            .join(" · ");
    }
    let name = p.commands.iter().find_map(|c| name_of(catalog, c));
    let list = map
        .reachable("palette.open", false)
        .map(|b| written(b, Cap::Spaced));
    let way: Vec<String> = list.into_iter().chain(name).collect();
    body.replace(hole, &way.join(" › "))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::keys::commands::commands;
    use crate::keys::file::read;
    use agora_i18n::Arg;

    fn map(bindings: &str) -> Keymap {
        Keymap::new(&read(&format!(r#"{{"version":1,"bindings":[{bindings}]}}"#)).unwrap())
    }

    fn says(c: &Catalog, id: &str) -> String {
        c.render(
            id,
            &[("count", Arg::Num(3)), ("agent", Arg::Str("codex".into()))],
        )
        .unwrap()
    }

    /// The default setup reads as it did when the keys stood in the text.
    #[test]
    fn the_default_keys_read_as_they_did() {
        let en = fill(&Catalog::english(), &Keymap::default());
        for (id, text) in [
            ("tui-app-keys-tree", "Ctrl K commands · Enter open · q quit · N next that needs you · y / n answer · s start · f folder · x stop · u resume · r changes · o files · b board · d remove · a ask · v devices · Tab next part · i details"),
            ("tui-app-keys-tree-viewer", "Ctrl K commands · Enter open · q quit · N next that needs you · r changes · o files · b board · a ask · Tab next part · i details"),
            ("tui-app-keys-tree-tiled", "Ctrl K commands · Enter show here · q quit · h / l pane · z maximize · 1…6 layout · w close pane · N next that needs you · y / n answer · s start · f folder · x stop · u resume · r changes · o files · b board · d remove · a ask · v devices · Tab next part · i details"),
            ("tui-app-keys-terminal", "Ctrl-] or F12 back to the list · Your keys go to the agent · Alt+K commands · Alt+1…9 tabs · Alt+M mouse"),
            ("tui-app-keys-inspector", "Tab next part · Esc back to the list · Ctrl K commands"),
            ("tui-app-mouse-on", "mouse on (m releases it to select text)"),
            ("tui-app-tabs-waiting", "3 waiting · Ctrl-] N"),
            ("tui-interrupted-resume", "stopped with its machine · u resume · U start again"),
            ("tui-paused-resume", "paused · u resume · U start again"),
            ("tui-tree-paused", "paused u/U"),
            ("tui-app-cmd-next", "Go to the next agent that needs you"),
            ("tui-app-cmd-again", "Start the selected agent again (U)"),
            ("tui-app-cmd-last-reply", "Copy last reply… (Shift+R)"),
            ("tui-app-cmd-read-files", "Refresh the changes and files shown (Shift+F)"),
            ("tui-layout-cmd-close-pane", "Close pane (w)"),
            ("tui-layout-cmd-split-right", "Split right"),
            ("tui-layout-cmd-3x2", "Layout: six, 3 × 2 (6)"),
            ("tui-typing-needs-ok", "Ctrl-] then g: allow typing into codex for one hour. It needs your OK first."),
        ] {
            assert_eq!(says(&en, id), text, "{id}");
        }
        // t-19128 N1: the calm footers are the full ones without " · y / n answer", so a key added to one is not forgotten in the other.
        for id in ["tui-app-keys-tree", "tui-app-keys-tree-tiled"] {
            let full = says(&en, id);
            assert!(full.contains(" · y / n answer"), "{id}: {full}");
            assert_eq!(
                says(&en, &format!("{id}-calm")),
                full.replacen(" · y / n answer", "", 1),
                "{id}-calm"
            );
        }
    }

    #[test]
    fn a_moved_key_is_the_one_every_sentence_names() {
        let own = map(
            r#"{"command":"layout.maximize","keys":["ctrl+g z"]},{"command":"app.quit","keys":["shift+q"]},
               {"command":"theme.choose","keys":["ctrl+t"]},{"command":"layout.split-right","keys":["ctrl+g s"]},
               {"command":"window.mouse","keys":["f9"]},{"command":"palette.open","keys":["alt+p"]}"#,
        );
        let en = fill(&Catalog::english(), &own);
        let tiled = says(&en, "tui-app-keys-tree-tiled");
        assert!(
            tiled.starts_with("Alt P commands · Enter show here · Q quit · h / l pane · Ctrl+G z maximize · 1…6 layout"),
            "{tiled}"
        );
        assert_eq!(
            says(&en, "tui-layout-maximized"),
            "maximized · Ctrl+G z restores"
        );
        assert_eq!(
            says(&en, "tui-layout-cmd-restore"),
            "Restore the layout (Ctrl+G z)"
        );
        assert_eq!(
            says(&en, "tui-layout-cmd-split-right"),
            "Split right (Ctrl+G s)"
        );
        assert!(says(&en, "tui-theme-fell-back").ends_with("Press Ctrl+T to see why."));
        assert_eq!(
            says(&en, "tui-app-mouse-off"),
            "mouse off (F9 takes it back)"
        );
        // Inside an agent's tab only an Alt key is not the agent's: F9 is not named there.
        let tab = says(&en, "tui-app-keys-terminal");
        assert!(tab.ends_with("Alt+P commands · Alt+1…9 tabs"), "{tab}");
    }

    #[test]
    fn a_command_without_a_key_shows_none() {
        let own = map(
            r#"{"command":"layout.maximize","keys":[]},{"command":"theme.choose","keys":[]},{"command":"window.mouse","keys":[]},
               {"command":"layout.preset-1x2","keys":[]},{"command":"layout.pane-previous","keys":[]},{"command":"attention.next","keys":[]},
               {"command":"agent.stop","keys":[]}"#,
        );
        let en = fill(&Catalog::english(), &own);
        let tiled = says(&en, "tui-app-keys-tree-tiled");
        assert!(
            tiled.starts_with("Ctrl K commands · Enter show here · q quit · l pane · 1 / 2 / 4 / 5 / 6 layout · w close pane · y / n answer · s start · f folder · u resume"),
            "{tiled}"
        );
        assert_eq!(says(&en, "tui-layout-maximized"), "maximized");
        assert_eq!(says(&en, "tui-app-tabs-waiting"), "3 waiting");
        assert_eq!(says(&en, "tui-app-mouse-on"), "mouse on");
        assert_eq!(says(&en, "tui-layout-cmd-maximize"), "Maximize this pane");
        assert_eq!(says(&en, "tui-app-cmd-theme"), "Theme…");
        // A sentence that is about the action names the way that is left.
        assert!(
            says(&en, "tui-theme-fell-back").ends_with("Press Ctrl K › Theme… to see why."),
            "{}",
            says(&en, "tui-theme-fell-back")
        );
        let tr = fill(&Catalog::turkish(), &own);
        assert_eq!(
            says(&tr, "tui-forget-running"),
            "Hâlâ çalışıyor: önce durdurun (Ctrl K › Seçili ajanı durdur)."
        );
    }

    /// A default key another command's own key took is not named for the first any more.
    #[test]
    fn a_key_taken_by_another_command_is_not_shown_for_the_first() {
        let own = map(
            r#"{"command":"layout.split-right","keys":["z"]},{"command":"layout.split-down","keys":["s x"]}"#,
        );
        let en = fill(&Catalog::english(), &own);
        assert_eq!(says(&en, "tui-layout-cmd-maximize"), "Maximize this pane");
        assert_eq!(says(&en, "tui-layout-cmd-split-right"), "Split right (z)");
        // `s` now begins a chord and starts nothing.
        assert_eq!(says(&en, "tui-app-cmd-start"), "Start an agent");
    }

    /// A label stands in the message's source as it is: no key the file format allows opens a placeholder or a string there, and none is
    /// the dot the footer's items are split at. The signs that would are no keys.
    #[test]
    fn every_sign_a_key_may_be_renders_in_every_sentence() {
        for no in ["{", "}", "\\\"", "·", "$"] {
            let file =
                format!(r#"{{"version":1,"bindings":[{{"command":"app.quit","keys":["{no}"]}}]}}"#);
            assert!(read(&file).is_err(), "{no} is a key");
        }
        let mut signs = 0;
        // A capital is the small letter with Shift in the file (`shift+q`), so only what is written as itself is tried.
        for c in (0x21u8..0x7f)
            .map(char::from)
            .filter(|c| !c.is_ascii_uppercase())
        {
            let json = serde_json::to_string(&c.to_string()).unwrap();
            let file = format!(
                r#"{{"version":1,"bindings":[{{"command":"app.quit","keys":[{json}]}},{{"command":"theme.choose","keys":["ctrl+g {}"]}}]}}"#,
                json.trim_matches('"')
            );
            let Ok(file) = read(&file) else { continue };
            let m = Keymap::new(&file);
            if m.reachable("app.quit", false).is_none() {
                continue;
            }
            signs += 1;
            let en = fill(&Catalog::english(), &m);
            let (quit, theme) = (format!(" · {c} quit · "), format!("Theme… (Ctrl+G {c})"));
            assert!(says(&en, "tui-app-keys-tree").contains(&quit), "{c}");
            assert_eq!(says(&en, "tui-app-cmd-theme"), theme);
        }
        assert!(signs >= 11 + 10, "the signs and the digits: {signs}");
    }

    /// What a sentence shows runs the command when it is pressed.
    #[test]
    fn every_key_shown_runs_its_command() {
        use crate::keys::map::Press;
        let now = std::time::Instant::now();
        for file in [
            "",
            r#"{"command":"layout.maximize","keys":["ctrl+g z"]},{"command":"agent.start","keys":["l","ctrl+g s"]}"#,
            r#"{"command":"agent.stop","keys":["u"]},{"command":"palette.open","keys":["alt+1","ctrl+p"]}"#,
        ] {
            let m = map(file);
            for c in commands() {
                for tab in [false, true] {
                    let Some(b) = m.reachable(&c.id, tab) else {
                        continue;
                    };
                    let (mut chord, mut last) = (None, Press::Pass);
                    for s in b {
                        last = m.press(Some(s), true, tab, now, &mut chord);
                    }
                    assert_eq!(last, Press::Run(c.act), "{} {b:?} tab {tab}", c.id);
                }
            }
        }
    }

    /// The keys that are not commands, and so stand in the text: the answers to a request, moving about, a dialog's own keys and the
    /// plain list's. A sentence is here by its whole id, or by a beginning that ends in `-`.
    const FIXED: &[&str] = &[
        // Answers to one question on screen.
        "tui-hint-answer",
        "tui-allow-once-not-offered",
        "tui-allow-once-not-offered-kept",
        "tui-app-cmd-allow",
        "tui-app-cmd-deny",
        "tui-app-start-read",
        "tui-app-start-read-first",
        "tui-tab-answer",
        "tui-tab-answer-",
        "tui-chat-answer",
        "tui-chat-answer-",
        "tui-stop-",
        "tui-forget-confirm",
        "tui-grant-ask",
        "tui-grant-ask-",
        "tui-start-pick-page",
        "tui-start-approval-confirm-skip",
        "tui-start-confirm-skip",
        "tui-session-page",
        "tui-folder-identity",
        "tui-cleanup-keys",
        "tui-pair-keys",
        "tui-pair-keys-",
        // Lists and dialogs with keys of their own.
        "tui-reader-keys",
        "tui-folder-keys",
        "tui-folder-keys-short",
        "tui-folder-projects-keys",
        "tui-files-keys",
        "tui-files-file-keys",
        "tui-review-",
        "tui-board-",
        "tui-give-",
        "tui-theme-keys",
        "tui-settings-hint",
        "tui-settings-keys",
        "tui-workspaces-",
        "tui-everyone-",
        "tui-last-reply-keys",
        "tui-last-reply-keys-refused",
        "tui-batch-",
        "tui-device-card",
        "tui-helpers-keys",
        "tui-helpers-keys-empty",
        "tui-note-copy",
        "tui-reader-keys-short",
        "tui-report-keys",
        "tui-report-keys-flow",
        "tui-report-keys-flow-note",
        "tui-report-keys-note",
        "tui-report-keys-read",
        "tui-request-",
        "tui-split-answer",
        "tui-split-answer-read",
        "tui-start-settings-more",
        "tui-view-asked",
        // A click, and a key of another device's terminal client, which this one does not know.
        "tui-link-confirm",
        "tui-device-asked",
        "tui-task-",
        // The plain list, which reads no keybindings file.
        "tui-hint-open",
        "tui-split-keys",
        "tui-split-keys-viewer",
        // Not keys: units, and an article.
        "tui-ago",
        "tui-last-seen",
        "tui-quota-span-",
        "tui-tool-seconds",
        "tui-keys-fixed-terminal",
    ];

    /// The keys a text names: a letter or digit on its own where a key stands, and anything held with Ctrl, Alt or Shift.
    fn keys_in(lang: &str, text: &str) -> Vec<String> {
        let words: Vec<&str> = text
            .split([' ', '\n', '/'])
            .filter(|w| !w.is_empty())
            .collect();
        let bare = |w: &str| {
            w.trim_matches(|c: char| "().,:;\u{201c}\u{201d}?!".contains(c))
                .to_string()
        };
        let mut found = Vec::new();
        for (i, w) in words.iter().enumerate() {
            let b = bare(w);
            let before = i.checked_sub(1).map(|j| words[j]);
            let single = b.chars().count() == 1 && b.chars().all(|c| c.is_ascii_alphanumeric());
            // The article and the pronoun are words, except where only a key can stand.
            let article = match b.as_str() {
                // Shift+A answers a request and is no command's key.
                "A" | "I" => true,
                "a" => {
                    *w == "(a"
                        || !(w.starts_with('(')
                            || matches!(before, None | Some("·" | "press" | "Press" | "then")))
                }
                // Turkish for "that".
                "o" | "O" if lang == "tr" => {
                    !w.starts_with('(')
                        && before != Some("·")
                        && !words.get(i + 1).is_some_and(|n| n.starts_with("tuş"))
                }
                _ => false,
            };
            // A number counts only in brackets, first, or after a dot.
            let number = b.chars().all(|c| c.is_ascii_digit())
                && !w.starts_with('(')
                && !matches!(before, None | Some("·"));
            let held = ["Ctrl+", "Alt+", "Shift+", "Meta+"]
                .iter()
                .any(|m| b.starts_with(m))
                || (matches!(before, Some("Ctrl" | "Alt")) && b.chars().count() == 1);
            if (single && !article && !number) || held || (b.contains('…') && b.starts_with('1'))
            {
                found.push(b);
            }
        }
        found
    }

    /// Every sentence that names a key takes it from the keys in force, or is one of [`FIXED`]: a new one cannot slip past.
    #[test]
    fn a_sentence_never_writes_a_commands_key_itself() {
        for (lang, c) in [("en", Catalog::english()), ("tr", Catalog::turkish())] {
            let bad: Vec<String> = c
                .ids()
                .filter(|id| id.starts_with("tui-"))
                .filter(|id| {
                    !FIXED
                        .iter()
                        .any(|f| f == id || f.ends_with('-') && id.starts_with(f))
                })
                .filter_map(|id| {
                    // Placeholders and the two answers of the footer, which no file may move, are not a command's key.
                    let mut text = c.source(id)?.to_string();
                    while let Some(at) = text.find("{ $") {
                        let end = at + text[at..].find('}')?;
                        text.replace_range(at..=end, "◌");
                    }
                    let text = text
                        .replace("y / n ", "")
                        .replace("Alt+Y", "")
                        .replace("Alt+N", "");
                    let keys = keys_in(lang, &text);
                    (!keys.is_empty()).then(|| format!("{id}: {keys:?}"))
                })
                .collect();
            assert!(bad.is_empty(), "{lang}: {bad:#?}");
        }
    }

    /// No parameter is left open, in either language, whatever the file says.
    #[test]
    fn every_parameter_is_known_and_every_name_is_a_command() {
        let all: Vec<String> = commands().into_iter().map(|c| c.id).collect();
        for p in PARAMS {
            for c in p.commands {
                assert!(all.iter().any(|a| a == c), "{c}");
            }
        }
        for (c, _) in NAMES {
            assert!(all.iter().any(|a| a == c), "{c}");
        }
        let none = commands()
            .iter()
            .map(|c| format!(r#"{{"command":"{}","keys":[]}}"#, c.id))
            .collect::<Vec<_>>()
            .join(",");
        for c in [Catalog::english(), Catalog::turkish()] {
            for m in [Keymap::default(), map(&none)] {
                let filled = fill(&c, &m);
                for id in c.ids() {
                    let body = filled.source(id).unwrap();
                    assert!(!body.contains("$key-"), "{id}: {body}");
                }
            }
        }
    }
}
