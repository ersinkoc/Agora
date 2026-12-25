//! The manifests in `manifests/agents/` against the screens captured from the real agents in `fixtures/<kind>/`
//! (`docs/specs/agent-manifest.md`). Each `<name>.screen` is raw terminal output; `<name>.expect` is `<state> <rule id>` or `none`.
//! A screen captured on another size than 120x40 says so in its name: `<name>@<cols>x<rows>.screen` (and `<name>@<cols>x<rows>.expect`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use agora_adapters::rules_update::{apply_for_replay, assemble_rules_list, RulesEntry};
use agora_adapters::{Detector, Manifest, RuleOutcome};
use agora_vt::{AlacrittyTerminal, Size, Terminal};

const MESH_NOTICE: &str =
    "[Agora] 1 new message(s) are waiting in your inbox. Read them with the agora-mesh inbox tool.";
const CURRENT_NOTICE: &str =
    "[Agora] New messages are waiting in your inbox. Read them with the agora-mesh inbox tool.";

/// The node's notice for a one-line box that has no room for the one above.
const SHORT_NOTICE: &str = "[Agora] Read your agora-mesh inbox.";

/// What `typed_manual.screen` (cut from Claude Code's `permission.screen` capture) has in its input box.
const MANUAL_TEXT: &str = "Use the Bash tool to run exactly: touch probe.txt";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../manifests/agents")
}

/// The terminal size a screen was captured on, from its file name (`trust@24x20.screen`); 120x40 when the name has none.
/// A size that does not parse fails the test rather than silently falling back.
fn screen_size(f: &std::path::Path) -> Size {
    let stem = f.file_stem().unwrap().to_string_lossy();
    let Some((_, size)) = stem.split_once('@') else {
        return Size {
            cols: 120,
            rows: 40,
        };
    };
    let parsed = size
        .split_once('x')
        .and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)));
    let (cols, rows) =
        parsed.unwrap_or_else(|| panic!("{}: size must be <cols>x<rows>", f.display()));
    Size { cols, rows }
}

#[test]
fn every_shipped_manifest_loads_and_its_captured_screens_produce_the_expected_state() {
    let mut kinds = 0;
    for entry in std::fs::read_dir(root()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let manifest = Manifest::parse(&std::fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
        let kind = path.file_stem().unwrap().to_string_lossy().into_owned();
        check_screens(&kind, &manifest);
        kinds += 1;
    }
    assert!(kinds >= 1);
}

#[test]
fn both_wrongstack_kinds_keep_shared_helpers() {
    for kind in ["wrongstack", "wrongstack-acp"] {
        let src = std::fs::read_to_string(root().join(format!("{kind}.toml"))).unwrap();
        let m = Manifest::parse(&src).unwrap();
        assert_eq!(m.process.end_own_scope, Some(false), "{kind}");
    }
}

/// t-12713: the ACP server's shared helpers end a second after their last client. By variables, never by a flag: the sign-in command
/// the person is shown is this command line with the agent's own arguments after it.
#[test]
fn wrongstack_acp_shortens_its_helpers_idle_time_and_keeps_its_command_line() {
    let src = std::fs::read_to_string(root().join("wrongstack-acp.toml")).unwrap();
    let driver = Manifest::parse(&src)
        .unwrap()
        .driver(Path::new("/x/agora"))
        .unwrap();
    // ADR-0154 Amendment A: the bridge resumes only by loading (`--strict-resume`, before the `--`); the agent's command follows.
    assert_eq!(
        driver.command[1..],
        [
            "acp-bridge",
            "--strict-resume",
            "--",
            "wstack",
            "acp",
            "serve"
        ]
    );
    for helper in ["CHRONICLE", "INDEX", "KANBAN", "MAILBOX", "SAGE"] {
        let name = format!("WRONGSTACK_{helper}_SERVER_IDLE_MS");
        assert_eq!(
            driver.env.get(&name).map(String::as_str),
            Some("1000"),
            "{name}"
        );
    }
}

#[test]
fn the_shipped_kinds_say_how_they_take_an_image() {
    // ADR-0199: what each kind says is a decision, not a default: it changes only with a measurement or the maintainer's word.
    let says = |kind: &str| {
        let src = std::fs::read_to_string(root().join(format!("{kind}.toml"))).unwrap();
        let m = Manifest::parse(&src).unwrap();
        let p = m.paste.unwrap_or_else(|| panic!("{kind} has no [paste]"));
        (p.image, p.image_prefix)
    };
    for (kind, image) in [
        ("claude-code", "path"),
        ("codex", "path"),
        // From 1.8.18 it attaches an image whose path is typed into its prompt (read from its source; the maintainer, 2026-12-21).
        ("wrongstack", "path"),
        ("antigravity", "none"),
        ("opencode-acp", "acp"),
        ("wrongstack-acp", "acp"),
        ("antigravity-acp", "acp"),
    ] {
        assert_eq!(says(kind), (image.to_string(), String::new()), "{kind}");
    }
}

/// ADR-0117 Amendment A (step 6, S3): the release's fixture replay. The detection-rule list, laid over each built-in manifest
/// (`apply_for_replay`, the node's own `apply` over the manifest of the list's release), reads every captured screen as the screen
/// expects. The list is the one assembled from the shipped manifests, or in the release step the payload it is about to sign
/// (`AGORA_RULES_LIST=<path>`, `scripts/build-rules-list.sh`). Every shipped manifest with rules has its entry and the list names no
/// other kind, so no shipped kind goes unreplayed.
#[test]
fn the_detection_rule_list_replays_every_shipped_fixture() {
    let mut shipped: Vec<(String, String)> = std::fs::read_dir(root())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .map(|p| {
            (
                p.file_stem().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).unwrap(),
            )
        })
        .collect();
    shipped.sort();
    let payload = match std::env::var("AGORA_RULES_LIST") {
        Ok(path) => std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}")),
        Err(_) => {
            let texts: Vec<&str> = shipped.iter().map(|(_, t)| t.as_str()).collect();
            assemble_rules_list(1, 2, &texts).unwrap()
        }
    };
    let list: serde_json::Value = serde_json::from_str(&payload).unwrap();
    let entries: Vec<RulesEntry> = serde_json::from_value(list["kinds"].clone()).unwrap();
    let mut replayed = 0;
    for (kind, text) in &shipped {
        let manifest = Manifest::parse(text).unwrap();
        let has_rules = !manifest.rules.is_empty()
            || manifest.detection.is_some()
            || !manifest.anchor.is_empty();
        let entry = entries.iter().find(|e| &e.kind == kind);
        assert_eq!(
            entry.is_some(),
            has_rules,
            "{kind}: an entry exactly when it has rules"
        );
        let Some(entry) = entry else {
            continue;
        };
        let laid = apply_for_replay(text, entry).unwrap_or_else(|e| panic!("{kind}: {e:?}"));
        check_screens(kind, &laid);
        replayed += 1;
    }
    assert_eq!(
        replayed,
        entries.len(),
        "the list names a kind that is not shipped"
    );
    assert!(replayed >= 1);
}

/// Checks `manifest`'s rules (the shipped manifest's own, or a rule list's laid over it) against the screens captured for `kind`.
fn check_screens(kind: &str, manifest: &Manifest) {
    // A kind the node drives without a terminal (an ACP agent, L2) has no screens to check, unless it reads its program's own
    // screen when a person runs that program in a Shell (t-572: `opencode-acp`); then its captured screens are checked as any.
    let dir = root().join("fixtures").join(kind);
    if manifest.driver(std::path::Path::new("agora")).is_some() && !dir.is_dir() {
        assert!(
            manifest.rules.is_empty(),
            "{kind}: screen rules need captured screens"
        );
        return;
    }
    let detector = Detector::new(manifest);
    let ready = Detector::ready(manifest);
    let typed = Detector::typed(manifest);
    // The node types a helper's first prompt only into a terminal kind it started; a Shell's program is the person's own.
    let in_shell_only = manifest.driver(std::path::Path::new("agora")).is_some();
    assert!(
        in_shell_only || !manifest.ready.is_empty(),
        "{kind} needs [[ready]] rules (ADR-0057)"
    );
    let pasted = std::fs::read_to_string(dir.join("typed_pasted.text")).ok();
    let mut screens = 0;
    for f in std::fs::read_dir(&dir).unwrap() {
        let f = f.unwrap().path();
        if f.extension().is_none_or(|e| e != "screen") {
            continue;
        }
        // A screen is replayed on the terminal size it was captured on: `<name>@<cols>x<rows>.screen`, or 120x40 without one.
        let mut term = AlacrittyTerminal::new(screen_size(&f));
        term.feed(&std::fs::read(&f).unwrap());
        // `agora agent explain` decides exactly as detection does, and every rule it lists before the decision failed. A screen a
        // hold rule stops at (ADR-0117) expects `hold <rule id>`.
        let why = detector.explain(&term);
        let got = match (detector.detect(&term), &why.held) {
            (Some(d), _) => format!("{:?} {}", d.state, d.rule_id),
            (None, Some(id)) => format!("hold {id}"),
            (None, None) => "none".to_string(),
        };
        assert_eq!(why.decided, detector.detect(&term), "{}", f.display());
        let first = why
            .checks
            .iter()
            .position(|c| c.outcome == RuleOutcome::Matched);
        assert_eq!(
            first.map(|i| why.checks[i].id.clone()),
            why.decided
                .as_ref()
                .map(|d| d.rule_id.clone())
                .or_else(|| why.held.clone()),
            "{}",
            f.display()
        );
        assert_eq!(why.checks.len(), manifest.rules.len(), "{}", f.display());
        // ADR-0117 decision 5: file order breaks ties in priority, so two matching rules at the highest matching priority that say
        // different states would be decided silently by their order in the file; no shipped screen may have that.
        let matched: Vec<_> = why
            .checks
            .iter()
            .filter(|c| c.outcome == RuleOutcome::Matched)
            .collect();
        if let Some(top) = matched.iter().map(|c| c.priority).max() {
            let states: std::collections::BTreeSet<String> = matched
                .iter()
                .filter(|c| c.priority == top)
                .map(|c| format!("{:?}", c.state))
                .collect();
            assert_eq!(
                states.len(),
                1,
                "{}: rules at priority {top} say {states:?}; file order would decide",
                f.display()
            );
        }
        let want = std::fs::read_to_string(f.with_extension("expect"));
        let screen = term.bottom_non_empty_lines(12).join("\n");
        let want = want.unwrap_or_else(|_| {
            panic!(
                "{} has no .expect; it shows:\n{screen}\nand detects: {got}",
                f.display()
            )
        });
        assert_eq!(got, want.trim(), "{}\n{screen}", f.display());
        // ADR-0057: a helper's first prompt is typed only into a screen the `[[ready]]` rules match. They must match the captured
        // idle and answered screens (an empty input box) and nothing else: not a working screen, not a dialog, and not a menu whose
        // selected row an `idle` rule also matches (`menu.screen`, written to show that difference).
        let name = f.file_stem().unwrap().to_string_lossy().into_owned();
        // A Shell-only kind has no `[[ready]]` rules (see above), so they match nothing there.
        // t-6193: `idle_<version>` is the same empty box captured on another version of the tool.
        let empty_box = (name == "idle"
            || name.starts_with("idle_")
            || name == "answered"
            || name == "ready_shell"
            || name == "ready_shell_manual"
            || name == "ready_monitor"
            || name == "ready_background_tasks"
            || name == "ready_manual"
            || name == "ready_manual_statusline"
            || name == "ready_manual_statusline_linux"
            || name.starts_with("ready_framed@")
            // t-6520: the person's status line under the box, up to three rows (a wide one wraps); four or more is not ready, as
            // typed text in that box could not be confirmed (`typed_status_*`).
            || name.starts_with("ready_status_2@")
            || name.starts_with("ready_status_3@"))
            && !in_shell_only;
        let typed_text = match name.split('@').next() {
            Some(
                "typed"
                | "typed_manual_statusline"
                | "typed_status_2"
                | "typed_status_3"
                | "typed_monitor"
                | "typed_background_tasks",
            ) => Some("write the tests"),
            Some("typed_manual") => Some(MANUAL_TEXT),
            Some("typed_framed" | "typed_unframed" | "typed_shell" | "wrapped_framed") => {
                Some(MESH_NOTICE)
            }
            Some("typed_shell_manual" | "typed_wrapped") => Some(CURRENT_NOTICE),
            // A kind's long text typed at once is its own folder's `typed_pasted.text`.
            Some("typed_pasted" | "typed_pasted_after_text" | "typed_pasted_prefix") => {
                Some(pasted.as_deref().expect("typed_pasted.text"))
            }
            _ => None,
        };
        // t-3275: a box scrolled to its last rows matches its own typed rule here; whether it holds the text is read from the
        // whole height (`claude_a_box_taller_than_the_read_is_read_whole_and_a_scrolled_one_only_by_its_exact_wrap`).
        let scrolled = name.starts_with("scrolled_");
        assert_eq!(
            typed.detect(&term).is_some(),
            typed_text.is_some() || scrolled,
            "{}: typed rules\n{screen}",
            f.display()
        );
        // The node types a prompt's first character alone and goes on only when the box is seen to hold it: the same screen with one
        // character in place of the text must be read as typed text and nothing else.
        let raw = std::fs::read_to_string(&f).unwrap_or_default();
        if typed_text == Some("write the tests") && raw.contains("write the tests") {
            for one in ["w", "[", "1", "\u{f6}"] {
                let mut term = AlacrittyTerminal::new(screen_size(&f));
                let padded = format!("{one}{}", " ".repeat("write the tests".len() - 1));
                term.feed(raw.replace("write the tests", &padded).as_bytes());
                assert!(
                    typed.detect(&term).is_some(),
                    "{}: {one:?} alone in the box",
                    f.display()
                );
                let pattern = manifest.input_box.as_deref().expect("input_box");
                let got = Detector::input_box(pattern, &term).expect("the input box");
                assert!(manifest.box_holds(&got, one), "{}: {got:?}", f.display());
            }
        }
        if let Some(text) = typed_text {
            let pattern = manifest.input_box.as_deref().expect("input_box");
            let captured = Detector::input_box(pattern, &term).expect("the input box");
            if name.starts_with("typed_pasted") {
                // t-3219: the box shows the placeholder, not the text. It holds the text only alone, not after someone's own. t-6193:
                // or after the text's own first characters, when the placeholder counts the rest.
                assert_eq!(
                    manifest.box_holds(&captured, text),
                    name == "typed_pasted" || name == "typed_pasted_prefix",
                    "{}: {captured}\n{screen}",
                    f.display()
                );
            } else if name.starts_with("typed_wrapped@") || name.starts_with("wrapped_framed@") {
                assert_eq!(
                    without_spacing(&captured),
                    without_spacing(text),
                    "{}\n{screen}",
                    f.display()
                );
            } else {
                assert_eq!(captured, text, "{}\n{screen}", f.display());
            }
        }
        assert_eq!(
            ready.detect(&term).is_some(),
            empty_box,
            "{}: ready rules\n{screen}",
            f.display()
        );
        screens += 1;
    }
    assert!(screens >= 3, "{kind} needs captured screens");
}

fn without_spacing(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

#[test]
fn wrongstack_reads_every_character_up_to_the_borders_and_ignores_the_sidebar() {
    let root = root();
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root.join("wrongstack.toml")).unwrap()).unwrap();
    let pattern = manifest.input_box.as_deref().unwrap();
    let path = root.join("fixtures/wrongstack/typed_wrapped@80x24.screen");
    let captured = std::fs::read_to_string(&path).unwrap();
    let rows: Vec<_> = captured.lines().collect();
    let inspect = |continuation: &str| {
        let screen = [rows[0], rows[1], continuation, rows[3], rows[4]].join("\r\n");
        let mut term = AlacrittyTerminal::new(screen_size(&path));
        term.feed(screen.as_bytes());
        Detector::input_box(pattern, &term)
    };
    let with_sidebar = format!("{}  │ session │", rows[2]);
    assert_eq!(
        without_spacing(&inspect(&with_sidebar).unwrap()),
        without_spacing(CURRENT_NOTICE)
    );
    let edited = with_sidebar.replacen("tool. ", "tool.│", 1);
    assert_eq!(
        without_spacing(&inspect(&edited).unwrap()),
        format!("{}│", without_spacing(CURRENT_NOTICE))
    );
    let wide_edit = with_sidebar.replacen("hem", "界m", 1);
    assert_eq!(
        without_spacing(&inspect(&wide_edit).unwrap()),
        without_spacing(&CURRENT_NOTICE.replace("them", "t界m"))
    );

    // A sidebar border cannot stand in for the box's own right edge.
    let broken = with_sidebar.replacen("│  │ session", "   │ session", 1);
    assert!(inspect(&broken).is_none());
}

#[test]
fn only_the_framed_codex_composer_can_confirm_wrapped_text() {
    let root = root();
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root.join("codex.toml")).unwrap()).unwrap();
    let pattern = manifest.input_box.as_deref().unwrap();
    let typed = Detector::typed(&manifest);
    let path = root.join("fixtures/codex/typed_wrapped@80x24.screen");
    let capture = std::fs::read_to_string(&path).unwrap();
    let mut term = AlacrittyTerminal::new(screen_size(&path));
    term.feed(capture.as_bytes());
    assert!(Detector::input_box_uses_multiline_alternative(
        pattern,
        &Detector::input_box_text(&term)
    ));

    let unframed = capture
        .lines()
        .filter(|line| !line.starts_with('─'))
        .collect::<Vec<_>>()
        .join("\r\n");
    let mut term = AlacrittyTerminal::new(screen_size(&path));
    term.feed(unframed.as_bytes());
    assert!(!Detector::input_box_uses_multiline_alternative(
        pattern,
        &Detector::input_box_text(&term)
    ));
    assert!(typed.detect(&term).is_none());
}

#[test]
fn claude_shell_footer_without_a_mode_requires_the_same_ready_and_typed_shapes() {
    let root = root();
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root.join("claude-code.toml")).unwrap()).unwrap();
    let ready = Detector::ready(&manifest);
    let typed = Detector::typed(&manifest);
    let pattern = manifest.input_box.as_deref().unwrap();
    for (name, empty) in [("ready_shell_manual", true), ("typed_shell_manual", false)] {
        let path = root.join(format!("fixtures/claude-code/{name}.screen"));
        let capture = std::fs::read_to_string(&path).unwrap();
        let modelled = capture.replace("⏸ manual mode on · ", "");
        assert_ne!(modelled, capture);
        let mut term = AlacrittyTerminal::new(screen_size(&path));
        term.feed(modelled.as_bytes());
        assert_eq!(ready.detect(&term).is_some(), empty);
        assert_eq!(typed.detect(&term).is_some(), !empty);
        assert_eq!(
            Detector::input_box(pattern, &term).as_deref(),
            Some(if empty { "" } else { CURRENT_NOTICE })
        );
        term.feed(b"\r\nEsc to cancel");
        assert!(ready.detect(&term).is_none());
        assert!(typed.detect(&term).is_none());
    }
}

/// t-15498: what the footer counts in place of the mode hint, one kind of thing or several, and a dialog's key hints in capitals or in
/// small letters: a box under one is neither ready nor typed.
#[test]
fn claude_counts_of_background_work_are_ready_and_no_dialog_is() {
    let root = root();
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root.join("claude-code.toml")).unwrap()).unwrap();
    let ready = Detector::ready(&manifest);
    let typed = Detector::typed(&manifest);
    let bar = "─".repeat(60);
    let screen = |text: &str, footer: &str, more: &str| {
        let mut term = AlacrittyTerminal::new(Size {
            cols: 120,
            rows: 40,
        });
        term.feed(format!("{bar}\r\n❯ {text}\r\n{bar}\r\n  {footer}{more}").as_bytes());
        (ready.detect(&term).is_some(), typed.detect(&term).is_some())
    };
    let counts = [
        "1 shell",
        "1 monitor",
        "2 shells, 1 monitor",
        "3 background tasks",
    ];
    for count in counts {
        for mode in ["", "⏵⏵ auto mode on · ", "⏸ manual mode on · "] {
            let footer = format!("{mode}{count}");
            let menu = format!("{footer} · ↓ to manage");
            assert_eq!(screen("", &menu, ""), (true, false), "{menu}");
            assert_eq!(screen("hello", &footer, ""), (false, true), "{footer}");
            let busy = format!("{footer} · esc to interrupt · ↓ to manage");
            assert_eq!(screen("", &busy, ""), (false, false), "{busy}");
        }
    }
    let modes = [
        "⏵⏵ auto mode on (shift+tab to cycle)",
        "⏸ manual mode on",
        "⏸ manual mode on · ? for shortcuts",
        "⏵⏵ auto mode on · 1 shell",
    ];
    for footer in modes {
        assert!(screen("", footer, "").0, "{footer}");
        for hint in ["Esc", "esc", "Enter", "enter"] {
            let does = if hint.eq_ignore_ascii_case("esc") {
                "cancel"
            } else {
                "confirm"
            };
            let more = format!("\r\n{hint} to {does}");
            for text in ["", "hello"] {
                let got = screen(text, footer, &more);
                assert_eq!(got, (false, false), "{footer}: {hint} to {does}");
            }
        }
    }
}

/// agent-188's follow-up: Claude Code in manual mode with no shell. An empty box says `? for shortcuts` under it, typed text only
/// `⏸ manual mode on` (`ready_manual.screen` and `typed_manual.screen` are the real 2.1.319 frames); later versions put the effort
/// hint on the footer line instead of above the box. t-5271: with a status line set (as the node sets one), 2.1.340 drops `? for
/// shortcuts`, so an empty box says the bare mode line too (`ready_manual_statusline.screen`, `typed_manual_statusline.screen`); the box
/// itself tells the two apart. Nothing else counts: no shortcuts hint under typed text, and never with a dialog's `Esc to cancel` on
/// screen.
/// t-3275: real Claude Code 2.1.337 frames of a first message taller than the box. On 24 rows the box scrolls to its last rows (`↑ N
/// more` in its top rule, the `❯` row gone); on 40 rows a box of eleven rows is whole but taller than the twelve rows the per-frame
/// rules read. The startup check reads the screen's whole height: an ordinary box there holds the text as before; a scrolled one only
/// when its rows are exactly the last rows of the text's wrap and its count exactly the rest. Never one under a dialog, one with a box
/// below it, or one whose count is off by one.
#[test]
fn claude_a_box_taller_than_the_read_is_read_whole_and_a_scrolled_one_only_by_its_exact_wrap() {
    let dir = root().join("fixtures/claude-code");
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root().join("claude-code.toml")).unwrap())
            .unwrap();
    let typed = Detector::typed(&manifest);
    let text = |name: &str| std::fs::read_to_string(dir.join(format!("{name}.text"))).unwrap();
    let (t790, helper) = (text("scrolled_t790"), text("scrolled_helper"));
    let screen = |file: &str, extra: &[u8], edit: Option<(&str, &str)>| {
        let path = dir.join(file);
        let mut raw = std::fs::read(&path).unwrap();
        if let Some((from, to)) = edit {
            let s = String::from_utf8(raw).unwrap();
            assert!(s.contains(from), "{file}: {from}");
            raw = s.replacen(from, to, 1).into_bytes();
        }
        let size = screen_size(&path);
        let mut term = AlacrittyTerminal::new(size);
        term.feed(&raw);
        term.feed(extra);
        (Detector::input_box_text_deep(&term), size.cols)
    };
    // What the startup check reads of a scrolled box: whether its typed rule matches from its marked rule down, and whether it holds.
    let scrolled = |deep: &str, cols: u16, text: &str| {
        let Some((top, above, shown)) = manifest.scrolled_box(deep) else {
            return (false, false);
        };
        (
            typed.decide_box(&deep[top..], deep).is_some(),
            manifest.scrolled_box_holds(above, &shown, text, cols),
        )
    };
    for (file, text, above) in [
        ("scrolled_t790@80x24.screen", &t790, "↑ 4 more"),
        ("scrolled_t790@50x24.screen", &t790, "↑ 13 more"),
        ("scrolled_helper@50x24.screen", &helper, "↑ 4 more"),
    ] {
        let (deep, cols) = screen(file, b"", None);
        assert_eq!(scrolled(&deep, cols, text), (true, true), "{file}\n{deep}");
        // Not another text, nor the right rows under a count off by one either way.
        assert!(!scrolled(&deep, cols, &format!("{text} x")).1, "{file}");
        assert!(
            !scrolled(&deep, cols, &text.replacen(' ', "  ", 1)).1,
            "{file}"
        );
        // The residual (threat model T95): a change only in the rows scrolled out of sight, with the same count, cannot be seen.
        let head = format!("Z{}", &text[1..]);
        assert!(scrolled(&deep, cols, &head).1, "{file}");
        // A character not one column wide puts the wrap in doubt, even out of sight: never held.
        let wide = format!("日{}", &text[1..]);
        assert!(!scrolled(&deep, cols, &wide).1, "{file}");
        let n: usize = above[4..above.len() - 5].parse().unwrap();
        for wrong in [n + 1, n - 1] {
            let (deep, cols) = screen(file, b"", Some((above, &format!("↑ {wrong} more"))));
            assert!(!scrolled(&deep, cols, text).1, "{file}: {wrong}");
        }
        // A dialog over the box: its typed rule refuses the screen.
        let (deep, cols) = screen(file, b"\r\nEsc to cancel", None);
        assert!(!scrolled(&deep, cols, text).0, "{file}");
        // An old scrolled box above a fresh empty one: the box read is the bottom one, and the old one holds nothing.
        let rule = "─".repeat(usize::from(cols));
        let fresh =
            format!("\r\n{rule}\r\n❯ \r\n{rule}\r\n  ⏵⏵ accept edits on (shift+tab to cycle)");
        let (deep, _) = screen(file, fresh.as_bytes(), None);
        assert!(manifest.scrolled_box(&deep).is_none(), "{file}\n{deep}");
    }
    // A whole box of eleven rows on 40 rows: the per-frame read sees neither its top rule nor its prompt row, the deep read the box.
    let (deep, _) = screen("tall_helper@50x40.screen", b"", None);
    let pattern = manifest.input_box.as_deref().unwrap();
    let (at, got) = Detector::input_box_span(pattern, &deep).unwrap();
    assert!(manifest.box_holds(&got, &helper), "{got}");
    assert!(typed.decide_box(&deep[at..], &deep).is_some(), "{deep}");
    assert!(manifest.scrolled_box(&deep).is_none());
    // Its prompt row is there, so the state rules read a real idle from its top rule down (agora-ac: no unknown state for it).
    let state = Detector::new(&manifest);
    assert_eq!(
        state.decide_box(&deep[at..], &deep).map(|d| d.state),
        Some(agora_core::AgentState::Idle)
    );
    // A dialog's line above the box: the state rules, reading from the box down, do not see it, but the typed rules' `not` does.
    let dialog = format!("{}Do you want to proceed?\n{}", &deep[..at], &deep[at..]);
    let (at, got) = Detector::input_box_span(pattern, &dialog).unwrap();
    assert!(manifest.box_holds(&got, &helper));
    assert!(
        typed.decide_box(&dialog[at..], &dialog).is_none(),
        "{dialog}"
    );
}

#[test]
fn claude_manual_mode_without_a_shell_is_ready_and_confirms_typed_text() {
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root().join("claude-code.toml")).unwrap())
            .unwrap();
    let ready = Detector::ready(&manifest);
    let typed = Detector::typed(&manifest);
    let effort = format!("{}◐ medium · /effort", " ".repeat(40));
    let shortcuts = "  ⏸ manual mode on · ? for shortcuts · ← for agents";
    let cases = [
        (shortcuts.to_owned(), "", true, false),
        (format!("{shortcuts}{effort}"), "", true, false),
        ("  ? for shortcuts".to_owned(), "", true, false),
        (
            "  ⏸ manual mode on".to_owned(),
            "write the tests",
            false,
            true,
        ),
        (
            format!("  ⏸ manual mode on{effort}"),
            "write the tests",
            false,
            true,
        ),
        // t-5271: with a status line set, 2.1.340 drops `? for shortcuts`, so an empty box says the mode alone (with or without
        // `← for agents`): ready, since the box is empty (`ready_manual_statusline.screen`).
        ("  ⏸ manual mode on".to_owned(), "", true, false),
        (
            "  ⏸ manual mode on · ← for agents".to_owned(),
            "",
            true,
            false,
        ),
        (format!("  ⏸ manual mode on{effort}"), "", true, false),
        (
            "  ⏸ manual mode on · ← for agents".to_owned(),
            "write the tests",
            false,
            true,
        ),
        (shortcuts.to_owned(), "write the tests", false, false),
        (
            "  ⏸ manual mode on · 2 files changed".to_owned(),
            "write the tests",
            false,
            false,
        ),
    ];
    for (footer, text, is_ready, is_typed) in cases {
        let rule = "─".repeat(120);
        let screen = format!("{rule}\r\n❯ {text}\r\n{rule}\r\n{footer}");
        let mut term = AlacrittyTerminal::new(Size {
            cols: 120,
            rows: 40,
        });
        term.feed(screen.as_bytes());
        assert_eq!(
            ready.detect(&term).is_some(),
            is_ready,
            "ready: {footer:?} {text:?}"
        );
        assert_eq!(
            typed.detect(&term).is_some(),
            is_typed,
            "typed: {footer:?} {text:?}"
        );
        term.feed(b"\r\nEsc to cancel");
        assert!(ready.detect(&term).is_none(), "{footer:?}");
        assert!(typed.detect(&term).is_none(), "{footer:?}");
    }
}

#[test]
fn codex_framed_composer_does_not_confirm_an_edit_or_two_prompt_rows() {
    let root = root();
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root.join("codex.toml")).unwrap()).unwrap();
    let typed = Detector::typed(&manifest);
    let input_box = manifest.input_box.as_deref().unwrap();
    let path = root.join("fixtures/codex/typed_framed@100x24.screen");
    let captured = std::fs::read_to_string(&path).unwrap();
    let inspect = |screen: &str| {
        let mut term = AlacrittyTerminal::new(screen_size(&path));
        term.feed(screen.as_bytes());
        (
            typed.detect(&term).is_some(),
            Detector::input_box(input_box, &term),
        )
    };

    let edited = MESH_NOTICE.replace("your inbox", "our inbox");
    assert_eq!(
        inspect(&captured.replace(MESH_NOTICE, &edited)),
        (true, Some(edited))
    );
    let two_rows = captured.replace(MESH_NOTICE, &format!("{MESH_NOTICE}\r\n› Other draft"));
    assert!(!inspect(&two_rows).0);
}

/// t-2311: codex 0.174 without the frame. The box with the notice over the status line is confirmed (an edit shows as the edit), and
/// neither a second `›` row nor a line between the box and the status line passes for one box. Codex draws the box's text in pieces, so
/// each variant is drawn over the captured screen by cursor moves.
#[test]
fn codex_unframed_composer_does_not_confirm_two_prompt_rows() {
    let root = root();
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root.join("codex.toml")).unwrap()).unwrap();
    let typed = Detector::typed(&manifest);
    let input_box = manifest.input_box.as_deref().unwrap();
    let path = root.join("fixtures/codex/typed_unframed@120x24.screen");
    let captured = std::fs::read(&path).unwrap();
    let size = screen_size(&path);
    // `rows`: lines drawn from the box's row down, each over a cleared row (the screen's status line is drawn again under them).
    let inspect = |rows: &[&str]| {
        let mut term = AlacrittyTerminal::new(size);
        term.feed(&captured);
        let at = (0..size.rows)
            .find(|&r| term.line(r).starts_with("› "))
            .expect("the box's row");
        let status = term.line(at + 1);
        let mut draw = String::new();
        for (i, line) in rows.iter().chain([&status.as_str()]).enumerate() {
            draw.push_str(&format!("\x1b[{};1H\x1b[2K{line}", usize::from(at) + 1 + i));
        }
        term.feed(draw.as_bytes());
        (
            typed.detect(&term).is_some(),
            Detector::input_box(input_box, &term),
        )
    };

    let boxed = |text: &str| format!("› {text}");
    let notice = boxed(MESH_NOTICE);
    assert_eq!(inspect(&[&notice]), (true, Some(MESH_NOTICE.to_string())));
    assert_eq!(
        inspect(&[&boxed(SHORT_NOTICE)]),
        (true, Some(SHORT_NOTICE.to_string()))
    );
    let edited = MESH_NOTICE.replace("your inbox", "our inbox");
    assert_eq!(inspect(&[&boxed(&edited)]), (true, Some(edited)));
    assert!(!inspect(&[&notice, "› Other draft"]).0);
    assert!(!inspect(&[&notice, "  more text"]).0);
}

/// The short notice is typed where the long one has no room: codex's unframed box at 38 to 91 columns. No screen was captured there, so
/// the captured box and status line are drawn at those widths: the status line in one row, as captured, is confirmed by the rules; cut
/// or wrapped onto a second row, the box is still read as exactly the notice (the node's second way to its Enter, t-6321).
#[test]
fn codex_unframed_composer_reads_the_short_notice_in_a_narrow_pane() {
    let root = root();
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root.join("codex.toml")).unwrap()).unwrap();
    let typed = Detector::typed(&manifest);
    let input_box = manifest.input_box.as_deref().unwrap();
    let inspect = |cols: u16, status: &str| {
        let mut term = AlacrittyTerminal::new(Size { cols, rows: 24 });
        term.feed(format!("\r\n› {SHORT_NOTICE}\r\n{status}").as_bytes());
        (
            typed.detect(&term).is_some(),
            Detector::input_box(input_box, &term),
        )
    };
    let read = Some(SHORT_NOTICE.to_string());
    for cols in [38, 60, 80, 91] {
        assert_eq!(
            inspect(cols, "  GPT-6.2-Sol · /home/user"),
            (true, read.clone()),
            "{cols}"
        );
    }
    let wrapped = "  GPT-6.2-Sol default ·\r\n  /home/user/a-folder";
    assert_eq!(inspect(38, wrapped), (false, read), "two rows");
}

#[test]
fn codex_queued_follow_up_questions_read_blocked_without_matching_user_queued_messages() {
    use agora_core::AgentState;
    let root = root();
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root.join("codex.toml")).unwrap()).unwrap();
    let detector = Detector::new(&manifest);
    let ready = Detector::ready(&manifest);
    let typed = Detector::typed(&manifest);
    let rule = "─".repeat(120);
    let inspect = |above: &str, composer: &str, footer: &str| {
        let screen = format!("{above}\r\n{rule}\r\n› {composer}\r\n{rule}\r\n{footer}");
        let mut term = AlacrittyTerminal::new(Size {
            cols: 120,
            rows: 40,
        });
        term.feed(screen.as_bytes());
        (
            detector.detect(&term).map(|d| (d.state, d.rule_id)),
            ready.detect(&term).is_some(),
            typed.detect(&term).is_some(),
        )
    };
    let idle_footer =
        "  GPT-6.2-Sol default · /home/user/project\r\n  ← for agents · ? for shortcuts";

    // Singular, plural, remapped keybinding, and queued questions shown while Codex is still working.
    for (above, label) in [
        (
            "Queued follow-up inputs\r\n  ? 1 question\r\n    shift+← to answer",
            "singular",
        ),
        (
            "Queued follow-up inputs\r\n  ? 2 questions\r\n    shift+← to answer",
            "plural",
        ),
        (
            "Queued follow-up inputs\r\n  ? 3 questions\r\n    alt+up to answer",
            "remapped shortcut",
        ),
        (
            "• Working (4s • esc to interrupt)\r\nQueued follow-up inputs\r\n  ? 2 questions\r\n    shift+← to answer",
            "working with queued questions",
        ),
    ] {
        let (state, is_ready, is_typed) = inspect(above, "Ask a follow-up question", idle_footer);
        assert_eq!(
            state,
            Some((AgentState::Blocked, "queued_questions".to_string())),
            "{label}"
        );
        assert!(!is_ready, "{label}: must not read ready");
        assert!(!is_typed, "{label}: must not read typed");
        // Even with text in the composer, queued questions keep typed rules from matching.
        let (state, _, is_typed) = inspect(
            above,
            CURRENT_NOTICE,
            "  GPT-6.2-Sol default · /home/user/project",
        );
        assert_eq!(
            state,
            Some((AgentState::Blocked, "queued_questions".to_string())),
            "{label} typed"
        );
        assert!(!is_typed, "{label}: typed must not match while blocked");
    }

    // A user's own queued follow-up message (no questions) stays working/idle, never blocked.
    let (state, _, _) = inspect(
        "• Working (4s • esc to interrupt)\r\nQueued follow-up inputs\r\n  › also run clippy\r\n    shift+← edit last queued message",
        "Ask a follow-up question",
        idle_footer,
    );
    assert_eq!(
        state,
        Some((AgentState::Working, "esc_to_interrupt".to_string()))
    );

    // Ordinary prose mentioning "to answer" does not trip the rule or block ready/typed detection.
    let (state, is_ready, _) = inspect(
        "Let me know when you are ready to answer.",
        "Ask a follow-up question",
        idle_footer,
    );
    assert_eq!(state, Some((AgentState::Idle, "prompt_box".to_string())));
    assert!(is_ready);
    let (_, _, is_typed) = inspect(
        "Let me know when you are ready to answer.",
        "Ask the user to answer",
        "  GPT-6.2-Sol default · /home/user/project",
    );
    assert!(is_typed);
}

#[test]
fn codex_last_reply_contains_only_assistant_text_after_the_last_person_turn() {
    use agora_adapters::reply::ReplyState;
    let root = root();
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root.join("codex.toml")).unwrap()).unwrap();
    let spec = manifest.reply.expect("Codex has [reply]");
    let session = std::fs::read_to_string(root.join("fixtures/codex/reply.jsonl")).unwrap();
    let read = |count| agora_adapters::reply::last_reply(session.lines().take(count), &spec);

    let ReplyState::Ready(first) = read(2) else {
        panic!("expected the first reply");
    };
    assert_eq!(first.text, "Earlier synthetic answer");
    // The second question and a reasoning record have arrived. Neither is a reply.
    assert_eq!(read(4), ReplyState::Pending);
    let ReplyState::Ready(partial) = read(6) else {
        panic!("expected commentary before the interruption");
    };
    assert_eq!(partial.text, "I started on the second example.");
    // The person's message interrupted the turn. Even the old tool's result does not supply a reply.
    assert_eq!(read(8), ReplyState::Pending);
    let ReplyState::Ready(latest) = read(usize::MAX) else {
        panic!("expected the latest reply");
    };
    assert_eq!(
        latest.text,
        "I checked the example.\n\nThe example contains two rows."
    );
    assert_eq!(
        latest.at_ms,
        agora_adapters::usage::parse_rfc3339_ms("2026-01-01T10:01:11Z")
    );
}

#[test]
fn claude_code_last_reply_skips_the_notices_it_writes_as_the_person() {
    use agora_adapters::reply::ReplyState;
    let root = root();
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root.join("claude-code.toml")).unwrap()).unwrap();
    let spec = manifest.reply.expect("Claude Code has [reply]");
    let session = std::fs::read_to_string(root.join("fixtures/claude-code/reply.jsonl")).unwrap();
    let read = |count| agora_adapters::reply::last_reply(session.lines().take(count), &spec);

    let ReplyState::Ready(first) = read(2) else {
        panic!("expected the first reply");
    };
    assert_eq!(first.text, "Earlier synthetic answer");
    // The second question, a skill's text and the agent's thinking: no reply yet.
    assert_eq!(read(5), ReplyState::Pending);
    // Tool output, the API's copy of the request, a background task's end and a helper's report are not the person's: the reply
    // runs on past them.
    let ReplyState::Ready(latest) = read(12) else {
        panic!("expected the reply to the second question");
    };
    assert_eq!(
        latest.text,
        "I started a synthetic check.\n\nThe synthetic check passed."
    );
    assert_eq!(
        latest.at_ms,
        agora_adapters::usage::parse_rfc3339_ms("2026-01-01T10:01:35.000Z")
    );
    // A compaction summary is not the person's either; a message without an origin (an older version) is.
    assert_eq!(read(13), ReplyState::Ready(latest));
    assert_eq!(read(usize::MAX), ReplyState::Pending);
}

/// t-5520 S4b: WrongStack's note beside its tool results (a text part with no origin, in the same `user` message) is not the person's,
/// so the reply runs on past it from the person's request; its own runtime notice is not the person's either, and a message without
/// an origin and without tool output (an older version) is.
#[test]
fn wrongstack_last_reply_runs_past_its_note_beside_tool_results() {
    use agora_adapters::reply::ReplyState;
    let root = root();
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root.join("wrongstack.toml")).unwrap()).unwrap();
    let spec = manifest.reply.expect("WrongStack has [reply]");
    let session =
        std::fs::read_to_string(root.join("fixtures/wrongstack/transcript.jsonl")).unwrap();
    let read = |count| agora_adapters::reply::last_reply(session.lines().take(count), &spec);
    assert_eq!(
        read(4),
        ReplyState::Pending,
        "the request and a runtime notice"
    );
    let note = session.lines().nth(8).unwrap();
    assert!(note.contains(r#""type":"tool_result""#) && note.contains(r#""type":"text""#));
    assert!(!agora_adapters::reply::starts_turn(note, &spec));
    let ReplyState::Ready(reply) = read(19) else {
        panic!("expected the reply to the request");
    };
    assert_eq!(
        reply.text,
        "I'll find every use first.\n\nRenamed parse_all to parse_items in both files; the 12 tests pass."
    );
    assert_eq!(read(usize::MAX), ReplyState::Pending, "the next request");
}

/// The usage files the manifests describe (ADR-0042): lines of the real shape (scrubbed) read through the manifest's own paths.
#[test]
fn the_usage_fixtures_add_up_to_what_the_files_say() {
    let mut checked = 0;
    for entry in std::fs::read_dir(root()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let manifest = Manifest::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let Some(spec) = manifest.usage.and_then(|u| u.file) else {
            continue;
        };
        let dir = root().join("fixtures").join(&manifest.kind);
        let mut reader = agora_adapters::usage::FileReader::new(spec);
        let (mut input, mut output, mut model) = (0, 0, String::new());
        for line in std::fs::read_to_string(dir.join("usage.jsonl"))
            .unwrap()
            .lines()
        {
            if let Some(s) = reader.line(line) {
                input += s.input;
                output += s.output;
                model = s.model;
            }
        }
        let got = format!(
            "input {input} output {output} model {model} cwd {}",
            reader.cwd().unwrap_or("")
        );
        let want = std::fs::read_to_string(dir.join("usage.expect")).unwrap();
        assert_eq!(got, want.trim(), "{}", manifest.kind);
        checked += 1;
    }
    assert!(
        checked >= 3,
        "claude-code, codex and wrongstack read usage files"
    );
}

/// ADR-0091: the plan windows a shipped manifest maps (`[quota]`), read from a sanitized line of the real shape (invented values).
/// The line also carries credits and a plan name: only `minutes percent resets_ms` come out.
#[test]
fn the_quota_fixtures_give_the_windows_the_files_say() {
    let mut checked = 0;
    for entry in std::fs::read_dir(root()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let manifest = Manifest::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        // A command source (ADR-0091 Amendment A) has its own fixture test below.
        let Some(quota) = manifest.quota.clone().filter(|q| q.command.is_none()) else {
            continue;
        };
        let spec = manifest.usage.and_then(|u| u.file).unwrap();
        let dir = root().join("fixtures").join(&manifest.kind);
        let mut reader = agora_adapters::usage::FileReader::new(spec).with_quota(Some(quota));
        let mut got = String::new();
        // Fed as a Windows checkout may give it: every line ends in `\r` (the reader must tolerate it).
        for line in std::fs::read_to_string(dir.join("quota.jsonl"))
            .unwrap()
            .lines()
            .map(|l| format!("{l}\r"))
        {
            reader.line(&line);
            for q in reader.take_quota() {
                got.push_str(&format!("{} {} {}\n", q.minutes, q.percent, q.resets_ms));
            }
        }
        let want = std::fs::read_to_string(dir.join("quota.expect")).unwrap();
        // A checkout may have changed the line endings of the expected text; its content is what counts.
        assert_eq!(
            got.trim_end(),
            want.replace("\r\n", "\n").trim_end(),
            "{}",
            manifest.kind
        );
        checked += 1;
    }
    assert_eq!(checked, 1, "codex maps its rate limits");
}

/// ADR-0091 Amendment A: the plan windows a shipped manifest reads from a command (`[quota.command]`), from a sanitized output of the
/// real shape (the key paths as read on a real agy, invented values, names and ids). Names, ids and other fields never come out.
#[test]
fn the_quota_command_fixtures_give_the_windows_the_output_says() {
    let mut checked = 0;
    for entry in std::fs::read_dir(root()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let manifest = Manifest::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let Some(command) = manifest.quota.clone().and_then(|q| q.command) else {
            continue;
        };
        // Amendment B: the kind's own program, a terminal kind's launch or a structured kind's ACP one.
        assert_eq!(
            command.argv.first().map(String::as_str),
            manifest.own_program(),
            "{}",
            manifest.kind
        );
        // A structured kind that shares the program of a terminal kind (`antigravity-acp` and `antigravity`: the same `agy usage --json`)
        // names the same command and reads the same output: the terminal kind's fixture covers both, and the two must not drift apart.
        if manifest.process.launch.is_empty() {
            let terminal =
                Manifest::parse(&std::fs::read_to_string(root().join("antigravity.toml")).unwrap())
                    .unwrap();
            assert_eq!(
                Some(&command),
                terminal.quota.as_ref().and_then(|q| q.command.as_ref()),
                "{} names the terminal kind's command",
                manifest.kind
            );
            checked += 1;
            continue;
        }
        let dir = root().join("fixtures").join(&manifest.kind);
        let output = std::fs::read(dir.join("quota-command.json")).unwrap();
        let got: String = agora_adapters::usage::quota_from_command(&output, &command)
            .iter()
            .map(|q| format!("{} {} {}\n", q.minutes, q.percent.round(), q.resets_ms))
            .collect();
        let want = std::fs::read_to_string(dir.join("quota-command.expect")).unwrap();
        assert_eq!(
            got.trim_end(),
            want.replace("\r\n", "\n").trim_end(),
            "{}",
            manifest.kind
        );
        checked += 1;
    }
    assert_eq!(
        checked, 2,
        "antigravity and antigravity-acp read `agy usage --json`"
    );
}

/// ADR-0059: every shipped `[[launch.option]]` label (and ADR-0066 `[[launch.setting]]` label) is a message the windows can show: it is
/// in the English web and terminal-client locale files (the clients that list them), so no window shows a bare id.
#[test]
fn every_shipped_launch_option_label_is_in_the_english_locales() {
    let locales = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../locales/en");
    let ids = |file: &str| -> Vec<String> {
        std::fs::read_to_string(locales.join(file))
            .unwrap()
            .lines()
            .filter(|l| !l.starts_with(char::is_whitespace))
            .filter_map(|l| l.split_once('=').map(|(id, _)| id.trim().to_string()))
            .collect()
    };
    let (web, tui) = (ids("web.ftl"), ids("tui.ftl"));
    let mut options = 0;
    for entry in std::fs::read_dir(root()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let manifest = Manifest::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let labels = manifest
            .launch
            .option
            .iter()
            .map(|o| &o.label)
            .chain(manifest.launch.setting.iter().map(|s| &s.label));
        for label in labels {
            options += 1;
            for (file, have) in [("web.ftl", &web), ("tui.ftl", &tui)] {
                assert!(
                    have.contains(label),
                    "{}: label {label} is not in locales/en/{file}",
                    path.display(),
                );
            }
        }
    }
    assert!(options > 0, "no shipped manifest declares a launch option");
}

/// F8 (M8.4, 2026-12-04): Codex's terminal UI joins a running shared background server unless told not to, and its thread and tools
/// then run in that server's process, outside the agent's process group and the node's confinement. The shipped manifest starts, resumes
/// and carries on every Codex agent with `--no-daemon` (codex-cli 0.156.0 and later; an older one refuses to start, loudly).
#[test]
fn every_codex_launch_runs_without_the_shared_background_server() {
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root().join("codex.toml")).unwrap()).unwrap();
    let resume = manifest
        .resume
        .as_ref()
        .expect("codex resumes its sessions");
    for (what, argv) in [
        ("launch", &manifest.process.launch),
        ("resume", &resume.argv),
        ("continue", &resume.continue_argv),
    ] {
        assert!(argv.iter().any(|a| a == "--no-daemon"), "{what}: {argv:?}");
        assert_eq!(argv.first().map(String::as_str), Some("codex"), "{what}");
    }
}

#[test]
fn every_codex_terminal_launch_disables_its_startup_update_check() {
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root().join("codex.toml")).unwrap()).unwrap();
    let resume = manifest
        .resume
        .as_ref()
        .expect("codex resumes its sessions");
    for (what, argv) in [
        ("launch", &manifest.process.launch),
        ("resume", &resume.argv),
        ("continue", &resume.continue_argv),
    ] {
        assert!(
            argv.windows(2)
                .any(|args| args == ["-c", "check_for_update_on_startup=false"]),
            "{what}: {argv:?}"
        );
    }
}

/// ADR-0122 Amendment B: Codex takes the owner's shared skills as its own plugin in its plugin cache, enabled by exactly the inline
/// table checked on codex-cli 0.174.0 (`-c plugins={"<plugin>@agora-shared"={enabled=true}}`), never by a path.
#[test]
fn codex_loads_shared_skills_as_its_own_plugin_enabled_by_its_flag() {
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root().join("codex.toml")).unwrap()).unwrap();
    let skills = manifest.skills.as_ref().expect("codex takes shared skills");
    assert_eq!(
        skills.layout,
        agora_adapters::manifest::SkillsLayout::CodexPluginCache
    );
    assert!(manifest.min_engine >= 20, "the layout needs engine 20");
    assert_eq!(
        agora_adapters::inject::plugin_args(skills, "shared-with-agents-agent-7@agora-shared")
            .unwrap(),
        [
            "-c",
            r#"plugins={"shared-with-agents-agent-7@agora-shared"={enabled=true}}"#
        ]
    );
}

/// ADR-0122 (M8.4, t-2398): WrongStack takes the owner's shared skills through `--skills-dir`, naming the `skills/` folder the node
/// writes (`layout = "skills_folder"`), since WrongStack reads `<folder>/<name>/SKILL.md` there (probed on 1.8.3). Its structured kind
/// (`wrongstack-acp`, started through an adapter) takes the same folder through `WRONGSTACK_SKILLS_DIRS` (t-4539), a variable of the
/// closed list (`SKILLS_ENV`) that names the `skills/` folder below the node's folder, from engine 24.
#[test]
fn wrongstack_loads_shared_skills_from_the_skills_folder_its_flag_names() {
    let manifest =
        Manifest::parse(&std::fs::read_to_string(root().join("wrongstack.toml")).unwrap()).unwrap();
    let skills = manifest
        .skills
        .as_ref()
        .expect("wrongstack takes shared skills");
    assert_eq!(
        skills.layout,
        agora_adapters::manifest::SkillsLayout::SkillsFolder
    );
    assert!(skills.env.is_none());
    assert!(
        manifest.min_engine >= 17,
        "the skills_folder layout needs engine 17"
    );
    let dir = std::path::Path::new("/data/shared-items/skills/agent-1");
    assert_eq!(
        agora_adapters::inject::skills_args(skills, dir).unwrap(),
        [
            "--skills-dir".to_string(),
            format!("{}/skills", dir.to_string_lossy())
        ]
    );
    let acp =
        Manifest::parse(&std::fs::read_to_string(root().join("wrongstack-acp.toml")).unwrap())
            .unwrap();
    let acp_skills = acp
        .skills
        .as_ref()
        .expect("wrongstack-acp takes shared skills");
    assert_eq!(
        acp_skills.layout,
        agora_adapters::manifest::SkillsLayout::SkillsFolder
    );
    assert!(
        acp.min_engine >= 24,
        "WRONGSTACK_SKILLS_DIRS needs engine 24"
    );
    assert_eq!(
        agora_adapters::inject::skills_env(acp_skills, dir),
        Some((
            "WRONGSTACK_SKILLS_DIRS".to_string(),
            dir.join("skills").to_string_lossy().into_owned()
        ))
    );
}

/// ADR-0175 decision 1 (t-6330): Claude Code and Codex mark the same events for mail (a line during a turn on `UserPromptSubmit` and
/// `PostToolUse`, a held stop on `Stop`), and the key is the node's alone. With it removed, the written hooks file and the `-c hooks.*`
/// arguments are byte for byte the same, so a machine that reviewed Codex's hooks is not asked again.
#[test]
fn claude_code_and_codex_mark_their_mail_events_without_changing_their_hook_commands() {
    use agora_adapters::manifest::HookMail;
    let agora = std::path::Path::new("/opt/agora/bin/agora");
    for kind in ["claude-code", "codex"] {
        let text = std::fs::read_to_string(root().join(format!("{kind}.toml"))).unwrap();
        let m = Manifest::parse(&text).unwrap();
        let hooks = m.hooks.as_ref().unwrap();
        assert_eq!(
            hooks.mail_of("UserPromptSubmit"),
            Some(HookMail::Context),
            "{kind}"
        );
        assert_eq!(
            hooks.mail_of("PostToolUse"),
            Some(HookMail::Context),
            "{kind}"
        );
        assert_eq!(hooks.mail_of("Stop"), Some(HookMail::Stop), "{kind}");
        for quiet in [
            "PreToolUse",
            "PermissionRequest",
            "Notification",
            "Interrupt",
            "SessionStart",
        ] {
            assert_eq!(hooks.mail_of(quiet), None, "{kind} {quiet}");
        }
        // t-6331: the stand (below) is the only change a mail part brings with it.
        let mut hooks = hooks.clone();
        hooks.stand = None;
        hooks.stand_max_s = None;
        let hooks = &hooks;
        let mut plain = hooks.clone();
        for e in &mut plain.event {
            e.mail = None;
        }
        assert_eq!(
            agora_adapters::inject::claude_settings_json(hooks, agora),
            agora_adapters::inject::claude_settings_json(&plain, agora),
            "{kind}"
        );
        assert_eq!(
            agora_adapters::inject::codex_config_flags(hooks, agora),
            agora_adapters::inject::codex_config_flags(&plain, agora),
            "{kind}"
        );
    }
}

/// ADR-0161 Amendment B: both kinds name a tool call, and their hook commands are byte for byte what they are without it.
#[test]
fn claude_code_and_codex_name_their_tool_calls_without_changing_their_hook_commands() {
    use agora_adapters::manifest::HookCall;
    let agora = std::path::Path::new("/opt/agora/bin/agora");
    for kind in ["claude-code", "codex"] {
        let text = std::fs::read_to_string(root().join(format!("{kind}.toml"))).unwrap();
        let hooks = Manifest::parse(&text).unwrap().hooks.unwrap();
        assert_eq!(
            (hooks.tool.as_deref(), hooks.call.as_deref()),
            (Some("tool_name"), Some("tool_use_id")),
            "{kind}"
        );
        assert_eq!(hooks.call_of("PreToolUse"), Some(HookCall::Start), "{kind}");
        assert_eq!(hooks.call_of("PostToolUse"), Some(HookCall::End), "{kind}");
        for other in ["UserPromptSubmit", "PermissionRequest", "Stop"] {
            assert_eq!(hooks.call_of(other), None, "{kind} {other}");
        }
        // Claude Code says a call that failed with an event of its own; it is the one entry this added.
        let mut names: Vec<&str> = hooks.event.iter().map(|e| e.name.as_str()).collect();
        if kind == "claude-code" {
            assert_eq!(hooks.call_of("PostToolUseFailure"), Some(HookCall::End));
            names.retain(|n| *n != "PostToolUseFailure");
        }
        let before: &[&str] = if kind == "claude-code" {
            &[
                "SessionStart",
                "UserPromptSubmit",
                "PreToolUse",
                "PermissionRequest",
                "Notification",
                "PostToolUse",
                "Stop",
            ]
        } else {
            &[
                "UserPromptSubmit",
                "PreToolUse",
                "PermissionRequest",
                "PostToolUse",
                "Stop",
                "Interrupt",
            ]
        };
        assert_eq!(names, before, "{kind}");
        // Codex says no end of a call whose tool failed: only commands and the mesh tools that wait are named.
        let codex = kind == "codex";
        for (tool, named) in [
            ("Bash", true),
            ("mcp__agora-mesh__inbox_wait", true),
            ("mcp__agora-mesh__ask", true),
            ("mcp__other__tool", !codex),
            ("apply_patch", !codex),
        ] {
            assert_eq!(hooks.says_end_of(tool), named, "{kind} {tool}");
        }
        let mut plain = hooks.clone();
        (plain.tool, plain.call, plain.ended_tools) = (None, None, None);
        for e in &mut plain.event {
            e.call = None;
        }
        assert_eq!(
            agora_adapters::inject::claude_settings_json(&hooks, agora),
            agora_adapters::inject::claude_settings_json(&plain, agora),
            "{kind}"
        );
        assert_eq!(
            agora_adapters::inject::codex_config_flags(&hooks, agora),
            agora_adapters::inject::codex_config_flags(&plain, agora),
            "{kind}"
        );
    }
}

/// t-6331 (ADR-0175 decision 1): Claude Code stands by in a background `Stop` entry of its own, beside the turn's report; Codex's
/// `Stop` report stands by itself. Every other entry is byte for byte what it was, so only Codex's `Stop` entry is new to review.
#[test]
fn claude_code_and_codex_stand_by_in_stop_and_change_no_other_hook() {
    use agora_adapters::manifest::HookStand;
    let agora = std::path::Path::new("/opt/agora/bin/agora");
    let load = |kind: &str| {
        let text = std::fs::read_to_string(root().join(format!("{kind}.toml"))).unwrap();
        let m = Manifest::parse(&text).unwrap();
        assert!(m.min_engine >= 34, "{kind}: stand needs engine 34");
        let hooks = m.hooks.unwrap();
        let mut before = hooks.clone();
        before.stand = None;
        before.stand_max_s = None;
        (hooks, before)
    };

    let (hooks, before) = load("claude-code");
    assert_eq!(hooks.stand_route(), Some((HookStand::AsyncRewake, 1800)));
    let file = |h| {
        serde_json::from_str::<serde_json::Value>(&agora_adapters::inject::claude_settings_json(
            h, agora,
        ))
        .unwrap()
    };
    let (now, was) = (file(&hooks), file(&before));
    for (name, entries) in was["hooks"].as_object().unwrap() {
        if name != "Stop" {
            assert_eq!(now["hooks"][name], *entries, "{name}");
        }
    }
    let stop = now["hooks"]["Stop"].as_array().unwrap();
    assert_eq!(stop.len(), 2);
    assert_eq!(
        stop[0], was["hooks"]["Stop"][0],
        "the turn's own report is unchanged"
    );
    assert_eq!(
        stop[1],
        serde_json::json!({"hooks": [{
            "type": "command",
            "command": "'/opt/agora/bin/agora' agent report --event 'Stop' --session-from 'session_id' --stand 1800",
            "timeout": 1800,
            "async": true,
            "asyncRewake": true
        }]})
    );
    let mut rest = now.clone();
    let mut rest_was = was.clone();
    rest["hooks"] = serde_json::Value::Null;
    rest_was["hooks"] = serde_json::Value::Null;
    assert_eq!(rest, rest_was, "the file's other keys");

    let (hooks, before) = load("codex");
    assert_eq!(hooks.stand_route(), Some((HookStand::BlockingStop, 1800)));
    let (now, was) = (
        agora_adapters::inject::codex_config_flags(&hooks, agora),
        agora_adapters::inject::codex_config_flags(&before, agora),
    );
    assert_eq!(now.len(), was.len());
    let mut changed = 0;
    for (n, w) in now.iter().zip(&was) {
        if n == w {
            continue;
        }
        changed += 1;
        assert!(w.starts_with("hooks.Stop=["), "only Stop changes: {w}");
        assert_eq!(
            *n,
            w.replace(
                " --session-from 'session_id'\",timeout=5}",
                " --session-from 'session_id' --stand 1800\",timeout=1800}"
            ),
            "its command gains --stand and its timeout is the stand's"
        );
    }
    assert_eq!(changed, 1);
}

/// ADR-0134 (t-6641): a shipped kind names the variable for its configuration folder only after it was checked on a real release that
/// the tool keeps its whole login there, and once the node reads its session and usage files from the run's folder (engine 43). This
/// list is the record of which kinds were; another kind joins it only with that check.
#[test]
fn only_the_checked_kinds_name_their_account_folder_variable() {
    let mut named = Vec::new();
    for entry in std::fs::read_dir(root()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "toml") {
            let manifest = Manifest::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
            if let Some(var) = manifest
                .accounts
                .as_ref()
                .and_then(|a| a.config_dir_env.clone())
            {
                // Its files are read where an account's run writes them.
                for glob in [
                    manifest
                        .usage
                        .as_ref()
                        .and_then(|u| u.file.as_ref())
                        .map(|f| &f.glob),
                    manifest
                        .session
                        .as_ref()
                        .and_then(|s| s.file.as_ref())
                        .map(|f| &f.glob),
                    manifest.sessions.as_ref().map(|s| &s.glob),
                ]
                .into_iter()
                .flatten()
                {
                    assert!(
                        glob.starts_with("{config_dir}/"),
                        "{}: {glob}",
                        manifest.kind
                    );
                }
                named.push((manifest.kind.clone(), var));
            }
        }
    }
    named.sort();
    assert_eq!(
        named,
        [
            ("claude-code".to_string(), "CLAUDE_CONFIG_DIR".to_string()),
            ("codex".to_string(), "CODEX_HOME".to_string()),
        ]
    );
}
