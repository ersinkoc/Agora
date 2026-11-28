#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_adapters::{Detector, Manifest, ManifestError, Pacer};
use agora_core::AgentState;
use agora_vt::{AlacrittyTerminal, Size, Terminal};

const MANIFEST: &str = include_str!("fixtures/example-agent.toml");

/// A terminal as it looks mid-session: earlier output has scrolled, so the agent's current screen sits at
/// the bottom of the grid (`bottom_lines(n)` is the literal bottom of the screen, not the last text).
fn term_with(bytes: &[u8]) -> AlacrittyTerminal {
    let mut t = AlacrittyTerminal::new(Size { cols: 80, rows: 24 });
    t.feed(&b"\r\n".repeat(30));
    t.feed(bytes);
    t
}

fn detector() -> Detector {
    Detector::new(&Manifest::parse(MANIFEST).expect("valid manifest"))
}

fn detect_screen(name: &str) -> Option<(AgentState, String)> {
    let path = format!(
        "{}/tests/fixtures/screens/{name}.screen",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path).expect("fixture");
    detector()
        .detect(&term_with(&bytes))
        .map(|d| (d.state, d.rule_id))
}

#[test]
fn fixture_screens_produce_the_expected_states() {
    let cases = [
        ("blocked", Some((AgentState::Blocked, "permission_prompt"))),
        ("working-title", Some((AgentState::Working, "spinner"))),
        (
            "working-hint",
            Some((AgentState::Working, "interrupt_hint")),
        ),
        ("done", Some((AgentState::Done, "finished"))),
        ("idle", Some((AgentState::Idle, "prompt"))),
        ("unknown", None),
    ];
    for (name, want) in cases {
        let want = want.map(|(s, id)| (s, id.to_string()));
        assert_eq!(detect_screen(name), want, "screen {name}");
    }
}

#[test]
fn higher_priority_wins_when_several_rules_match() {
    // Both the permission prompt (900) and the interrupt hint (700) are on screen.
    let t = term_with(b"* Working (esc to interrupt)\r\nAllow this? [y/n] ");
    let d = detector().detect(&t).unwrap();
    assert_eq!(
        (d.state, d.rule_id.as_str()),
        (AgentState::Blocked, "permission_prompt")
    );
}

#[test]
fn not_conditions_exclude_a_rule() {
    // "esc to interrupt" with a [y/n] prompt must not report the lower-priority working rule alone.
    let manifest = Manifest::parse(&MANIFEST.replace("priority = 900", "priority = 50")).unwrap();
    let t = term_with(b"esc to interrupt\r\nAllow? [y/n] ");
    let d = Detector::new(&manifest).detect(&t).unwrap();
    assert_ne!(d.rule_id, "interrupt_hint");
}

#[test]
fn scrolled_back_output_is_never_read() {
    // The permission prompt scrolls off the 24-row screen into scrollback; it must not be detected.
    let mut t = AlacrittyTerminal::new(Size { cols: 80, rows: 24 });
    t.feed(b"Allow this command? [y/n]\r\n");
    for i in 0..100 {
        t.feed(format!("output line {i}\r\n").as_bytes());
    }
    assert_eq!(detector().detect(&t), None);
}

#[test]
fn detection_does_not_depend_on_anyone_watching() {
    // The detector takes only the terminal; there is no visibility input. A hidden terminal is still
    // detected, and the pacer merely checks it less often.
    let t = term_with(
        &std::fs::read(format!(
            "{}/tests/fixtures/screens/blocked.screen",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap(),
    );
    assert_eq!(detector().detect(&t).unwrap().state, AgentState::Blocked);
    let p = Pacer::default();
    assert!(p.interval(false) > p.interval(true));
}

fn bad(replacement: (&str, &str)) -> ManifestError {
    Manifest::parse(&MANIFEST.replacen(replacement.0, replacement.1, 1)).unwrap_err()
}

fn field(e: &ManifestError) -> &str {
    match e {
        ManifestError::Invalid { field } => field,
        other => panic!("expected Invalid, got {other:?}"),
    }
}

#[test]
fn manifest_validation_rejects_bad_input() {
    assert!(matches!(
        bad(("min_engine = 1", "min_engine = 99")),
        ManifestError::EngineTooOld { required: 99, .. }
    ));
    assert_eq!(
        field(&bad((
            "kind = \"example-agent\"",
            "kind = \"Example Agent\""
        ))),
        "kind"
    );
    assert_eq!(
        field(&bad(("bottom_lines(8)", "bottom_lines(0)"))),
        "rules[0].region"
    );
    assert_eq!(
        field(&bad(("bottom_lines(8)", "viewport"))),
        "rules[0].region"
    );
    assert_eq!(
        field(&bad(("id = \"spinner\"", "id = \"permission_prompt\""))),
        "rules[1].id"
    );
    assert_eq!(
        field(&bad(("regex = '^[⠋", "regex = '(["))),
        "rules[1].regex"
    );
    assert!(matches!(
        bad(("state = \"blocked\"", "state = \"exploding\"")),
        ManifestError::Parse(_)
    ));
    assert!(matches!(
        bad(("priority = 900", "prioritee = 900")),
        ManifestError::Parse(_)
    ));
}

#[test]
fn a_rule_with_only_exclusions_is_rejected() {
    let src = r#"
kind = "k"
display_name = "K"
version = "1"
min_engine = 1
[process]
launch = ["k"]
[[rules]]
id = "r"
state = "idle"
priority = 1
region = "title"
not = [{ contains = "x" }]
"#;
    assert_eq!(
        field(&Manifest::parse(src).unwrap_err()),
        "rules[0].conditions"
    );
}

/// A manifest with one `[[ready]]` and one `[[typed]]` rule, each given by its conditions (lines of TOML).
fn with_typed(ready: &str, typed: &str) -> Result<Manifest, ManifestError> {
    let rule = |section: &str, conditions: &str| {
        format!("[[{section}]]\nid = \"r\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\n{conditions}\n")
    };
    Manifest::parse(&format!(
        "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"k\"]\n{}{}",
        rule("ready", ready),
        rule("typed", typed)
    ))
}

#[test]
fn a_typed_rule_must_need_a_regex_on_screen() {
    // ADR-0057, #1150: phrases are found with whitespace collapsed, so a prompt holding a footer word the box breaks in its middle
    // (`Entersend` wrapped after `Enter`) would read as the footer. Only a regex sees the rows as they are, so every `[[typed]]` rule
    // must need one to match: its own `regex` or one in `all`.
    let footer = "contains = \"Enter send\"";
    for ok in [
        "regex = '^> .*\\n.*Enter send'".to_string(),
        "all = [{ regex = '^.*Enter send' }]".to_string(),
        format!("{footer}\nall = [{{ regex = 'Enter send$' }}]"),
        format!("{footer}\nall = [{{ contains = \"x\" }}, {{ regex = 'Enter send$' }}]\nnot = [{{ regex = 'y' }}]"),
        // An own regex still has to match beside an `any`.
        "regex = 'Enter send$'\nany = [{ contains = \"x\" }, { contains = \"y\" }]".to_string(),
    ] {
        assert!(with_typed(footer, &ok).is_ok(), "{ok}");
    }
    for bad in [
        footer.to_string(),
        format!("{footer}\nall = [{{ contains = \"x\" }}]"),
        // A regex in `any` need not match (a phrase beside it can), and one in `not` only excludes.
        format!("{footer}\nany = [{{ regex = 'Enter send$' }}, {{ contains = \"x\" }}]"),
        "any = [{ regex = 'Enter send$' }]".to_string(),
        format!("{footer}\nnot = [{{ regex = 'Enter send$' }}]"),
        // A regex that matches empty text matches every screen.
        "regex = ''".to_string(),
        format!("{footer}\nall = [{{ regex = '' }}]"),
        "regex = '^'".to_string(),
        "regex = '.*'".to_string(),
        "regex = '(?:)'".to_string(),
        format!("{footer}\nall = [{{ regex = '\\s*' }}]"),
    ] {
        assert_eq!(
            field(&with_typed(footer, &bad).unwrap_err()),
            "typed[0].regex",
            "{bad}"
        );
    }
    // Other rule lists keep their rules: a `[[ready]]` or `[[rules]]` rule may be phrases only (the example has such a `[[rules]]`
    // rule, `with_typed` such a `[[ready]]` one).
    assert!(Manifest::parse(MANIFEST).is_ok());
    assert!(with_typed(footer, "regex = 'Enter send$'").is_ok());
    // A malformed `[[typed]]` rule still names what is wrong with it first.
    assert_eq!(
        field(&with_typed(footer, "not = [{ contains = \"x\" }]").unwrap_err()),
        "typed[0].conditions"
    );
}

#[test]
fn a_rule_that_names_both_a_phrase_and_a_regex_is_rejected() {
    // Exactly one of `contains`/`regex`, like every condition in `all`/`any`/`not`: the detector would
    // silently drop a rule that names both, and a lost Blocked rule reads as free.
    let src = r#"
kind = "k"
display_name = "K"
version = "1"
min_engine = 1
[process]
launch = ["k"]
[[rules]]
id = "r"
state = "idle"
priority = 1
region = "title"
contains = "x"
regex = "x"
"#;
    assert_eq!(
        field(&Manifest::parse(src).unwrap_err()),
        "rules[0].conditions"
    );
}

#[test]
fn unknown_sections_are_ignored_so_newer_manifests_load() {
    let src =
        format!("{MANIFEST}\n[usage]\nsource = \"otel\"\n[accounts]\nconfig_dir_env = \"X\"\n");
    assert!(Manifest::parse(&src).is_ok());
}

#[test]
fn pathological_regexes_cannot_hang_the_node() {
    // Linear-time engine: this classic backtracking bomb finishes instantly.
    let src = MANIFEST.replace("contains = \"esc to interrupt\"", "regex = '(a+)+$'");
    let m = Manifest::parse(&src).unwrap();
    let t = term_with(format!("{}\r\n", "a".repeat(5000)).as_bytes());
    let start = std::time::Instant::now();
    let _ = Detector::new(&m).detect(&t);
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn a_phrase_the_agent_wraps_across_lines_on_a_narrow_screen_is_still_found() {
    // A terminal user interface that wraps its own text puts the phrase on two rows: no row holds it whole. A narrow window must not
    // turn "waiting for you" into Idle (the lower-priority prompt rule matches the `❯` of the first option).
    let manifest = Manifest::parse(
        "kind = \"wrap\"\ndisplay_name = \"Wrap\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"x\"]\n\
         [[rules]]\nid = \"trust\"\nstate = \"blocked\"\npriority = 950\nregion = \"bottom_non_empty_lines(12)\"\n\
         all = [{ contains = \"Yes, I trust this folder\" }]\n\
         [[rules]]\nid = \"prompt\"\nstate = \"idle\"\npriority = 100\nregion = \"bottom_non_empty_lines(12)\"\n\
         all = [{ regex = \"^\\\\s*❯\" }]\n",
    )
    .unwrap();
    let detector = Detector::new(&manifest);
    let wide = term_with("❯ No, exit\r\n  Yes, I trust this folder\r\n".as_bytes());
    let narrow = term_with("❯ No, exit\r\n  Yes, I trust this\r\n  folder\r\n".as_bytes());
    let other = term_with("❯ No, exit\r\n  Yes, I trust this\r\n  place\r\n".as_bytes());
    assert_eq!(detector.detect(&wide).unwrap().rule_id, "trust");
    assert_eq!(detector.detect(&narrow).unwrap().rule_id, "trust");
    // Only whitespace is collapsed: different words still do not match.
    assert_eq!(detector.detect(&other).unwrap().rule_id, "prompt");
}

#[test]
fn a_wrapped_phrase_still_requires_the_whitespace_at_each_end() {
    let manifest = Manifest::parse(
        r#"
kind = "wrap"
display_name = "Wrap"
version = "1"
min_engine = 1
[process]
launch = ["fake"]
[[rules]]
id = "finished"
state = "done"
priority = 1
region = "bottom_non_empty_lines(12)"
contains = " build done "
"#,
    )
    .unwrap();
    let detector = Detector::new(&manifest);
    for text in ["note build done next", "note build\r\n  done next"] {
        assert_eq!(
            detector
                .detect(&term_with(text.as_bytes()))
                .map(|d| d.state),
            Some(AgentState::Done),
            "{text:?}"
        );
    }
    // The region's edges are boundaries too: rows are read without their trailing blanks.
    for text in ["note build done", "build done next"] {
        assert_eq!(
            detector
                .detect(&term_with(text.as_bytes()))
                .map(|d| d.state),
            Some(AgentState::Done),
            "{text:?}"
        );
    }
    for text in ["note prebuild done next", "note build done-ish next"] {
        assert_eq!(
            detector.detect(&term_with(text.as_bytes())),
            None,
            "{text:?}"
        );
    }
}

#[test]
fn a_padded_single_word_is_found_wrapped_and_only_as_a_whole_word() {
    let manifest = Manifest::parse(
        r#"
kind = "wrap"
display_name = "Wrap"
version = "1"
min_engine = 1
[process]
launch = ["fake"]
[[rules]]
id = "finished"
state = "done"
priority = 1
region = "bottom_non_empty_lines(12)"
contains = " done "
"#,
    )
    .unwrap();
    let detector = Detector::new(&manifest);
    for text in ["build\r\ndone next", "build done", "done"] {
        assert_eq!(
            detector
                .detect(&term_with(text.as_bytes()))
                .map(|d| d.state),
            Some(AgentState::Done),
            "{text:?}"
        );
    }
    for text in ["undone next", "build doneish"] {
        assert_eq!(
            detector.detect(&term_with(text.as_bytes())),
            None,
            "{text:?}"
        );
    }
}

#[test]
fn a_phrase_of_only_whitespace_does_not_match_every_screen() {
    let manifest = Manifest::parse(
        r#"
kind = "wrap"
display_name = "Wrap"
version = "1"
min_engine = 1
[process]
launch = ["fake"]
[[rules]]
id = "blank"
state = "done"
priority = 1
region = "bottom_non_empty_lines(12)"
contains = " "
"#,
    )
    .unwrap();
    let detector = Detector::new(&manifest);
    assert_eq!(detector.detect(&term_with(b"oneword")), None);
}

/// `agora agent explain`: every rule is checked (not only up to the first match), each with the first condition that failed, in the
/// order detection reads them; the decision is detection's own.
#[test]
fn explain_lists_every_rule_with_why_it_failed() {
    use agora_adapters::{Region, RuleOutcome};
    let m = Manifest::parse(
        r#"
kind = "x"
display_name = "X"
version = "1"
min_engine = 1
[process]
launch = ["x"]

[[rules]]
id = "own"
state = "blocked"
priority = 900
region = "bottom_lines(4)"
contains = "Allow"

[[rules]]
id = "all"
state = "blocked"
priority = 800
region = "bottom_lines(4)"
all = [{ contains = "ready" }, { contains = "missing" }]

[[rules]]
id = "any"
state = "working"
priority = 700
region = "bottom_lines(4)"
contains = "ready"
any = [{ contains = "nope" }, { contains = "never" }]

[[rules]]
id = "not"
state = "working"
priority = 600
region = "title"
contains = "busy"
not = [{ contains = "spin" }, { contains = "done" }]

[[rules]]
id = "idle"
state = "idle"
priority = 100
region = "bottom_lines(4)"
contains = "ready"

[[rules]]
id = "later"
state = "idle"
priority = 50
region = "bottom_lines(4)"
contains = "ready"
"#,
    )
    .unwrap();
    let d = Detector::new(&m);
    let t = term_with(b"\x1b]0;busy done\x07ready >");
    let why = d.explain(&t);
    let got: Vec<(&str, RuleOutcome)> = why
        .checks
        .iter()
        .map(|c| (c.id.as_str(), c.outcome))
        .collect();
    assert_eq!(
        got,
        [
            ("own", RuleOutcome::OwnMissing),
            ("all", RuleOutcome::AllMissing(1)),
            ("any", RuleOutcome::AnyMissing),
            ("not", RuleOutcome::NotPresent(1)),
            ("idle", RuleOutcome::Matched),
            ("later", RuleOutcome::Matched),
        ]
    );
    assert_eq!(why.decided, d.detect(&t));
    assert_eq!(
        why.decided.as_ref().map(|d| d.rule_id.as_str()),
        Some("idle")
    );
    let regions: Vec<&Region> = why.regions.iter().map(|(r, _)| r).collect();
    assert_eq!(regions.len(), 2, "each region read once: {regions:?}");
    assert_eq!(why.regions[1].1, "busy done");
    assert_eq!(why.regions[0].0.name(&why.anchors), "bottom_lines(4)");
}

/// ADR-0117 decision 2: a hold rule that matches first stops detection there (the state stays as it is), even when a lower rule would
/// match old text; a blocked rule above it still wins; `explain` names it. A manifest needs engine 8 for it, and a hold at or above a
/// blocked rule is refused.
#[test]
fn a_hold_rule_stops_detection_below_every_blocked_rule() {
    let manifest = |min_engine: u32, hold_priority: i32| {
        format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {min_engine}\n[process]\nlaunch = [\"k\"]\n\
             [[rules]]\nid = \"ask\"\nstate = \"blocked\"\npriority = 900\nregion = \"bottom_lines(5)\"\ncontains = \"Allow?\"\n\
             [[rules]]\nid = \"viewer\"\nstate = \"hold\"\npriority = {hold_priority}\nregion = \"bottom_lines(5)\"\ncontains = \"TRANSCRIPT\"\n\
             [[rules]]\nid = \"busy\"\nstate = \"working\"\npriority = 800\nregion = \"bottom_lines(5)\"\ncontains = \"esc to interrupt\"\n"
        )
    };
    assert!(
        Manifest::parse(&manifest(7, 850)).is_err(),
        "needs engine 8"
    );
    assert!(
        Manifest::parse(&manifest(8, 900)).is_err(),
        "at a blocked rule's priority"
    );
    assert!(
        Manifest::parse(&manifest(8, 950)).is_err(),
        "above a blocked rule"
    );
    let m = Manifest::parse(&manifest(8, 850)).unwrap();
    let d = Detector::new(&m);
    // A transcript viewer showing old "esc to interrupt" text: held, not working.
    let viewer = term_with(b"TRANSCRIPT\r\nold line: esc to interrupt");
    assert_eq!(d.detect(&viewer), None);
    let why = d.explain(&viewer);
    assert_eq!(
        (why.decided.clone(), why.held.as_deref()),
        (None, Some("viewer"))
    );
    assert!(why.checks.iter().any(|c| c.id == "viewer" && c.hold));
    // A permission question drawn over the viewer: blocked.
    let asked = term_with(b"TRANSCRIPT\r\nAllow? (y/n)");
    assert_eq!(d.detect(&asked).map(|x| x.state), Some(AgentState::Blocked));
    // Without the viewer, the working rule reads as before.
    let busy = term_with(b"working... esc to interrupt");
    assert_eq!(d.detect(&busy).map(|x| x.state), Some(AgentState::Working));
    // Hold is not allowed where a prompt is typed.
    let ready = format!("{}[[ready]]\nid = \"r\"\nstate = \"hold\"\npriority = 1\nregion = \"bottom_lines(1)\"\ncontains = \"> \"\n", manifest(8, 850));
    assert!(Manifest::parse(&ready).is_err());
}

const ANCHORED: &str = "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 9\n[process]\nlaunch = [\"k\"]\n\
[[anchor]]\nid = \"box_top\"\nregex = '^╭─'\n\
[[anchor]]\nid = \"box_bottom\"\nregex = '^╰─'\n\
[[rules]]\nid = \"permission_in_box\"\nstate = \"blocked\"\npriority = 900\nregion = \"between(box_top, box_bottom)\"\ncontains = \"Do you want\"\n\
[[rules]]\nid = \"footer_busy\"\nstate = \"working\"\npriority = 800\nregion = \"below(box_bottom)\"\ncontains = \"esc to interrupt\"\n\
[[rules]]\nid = \"answered_above\"\nstate = \"idle\"\npriority = 700\nregion = \"above(box_top, 2)\"\ncontains = \"Do you want\"\n\
[[rules]]\nid = \"empty_box\"\nstate = \"idle\"\npriority = 600\nregion = \"between(box_top, box_bottom)\"\nregex = '^│ > *│?$'\n";

#[test]
fn anchored_regions_read_relative_to_rows_found_on_the_live_screen() {
    let m = Manifest::parse(ANCHORED).unwrap();
    let d = Detector::new(&m);
    let state = |bytes: &[u8]| d.detect(&term_with(bytes)).map(|x| (x.state, x.rule_id));
    // A question inside the box: blocked.
    assert_eq!(
        state("╭──────╮\r\n│ Do you want to run it? │\r\n╰──────╯".as_bytes()),
        Some((AgentState::Blocked, "permission_in_box".into()))
    );
    // The same question answered and left above an empty box: not blocked (a bottom-only region would read it as blocked).
    let answered = "Do you want to run it? yes\r\n╭──────╮\r\n│ > │\r\n╰──────╯";
    assert_eq!(
        state(answered.as_bytes()),
        Some((AgentState::Idle, "answered_above".into()))
    );
    // The footer under the box: working.
    assert_eq!(
        state("╭──────╮\r\n│ > │\r\n╰──────╯\r\n  esc to interrupt".as_bytes()),
        Some((AgentState::Working, "footer_busy".into()))
    );
    // `between` uses the lowest bottom border and the lowest top border above it: an old box higher up is not read.
    let two = "╭─╮\r\n│ Do you want x │\r\n╰─╯\r\nlater output\r\n╭─╮\r\n│ > │\r\n╰─╯";
    assert_eq!(
        state(two.as_bytes()),
        Some((AgentState::Idle, "empty_box".into()))
    );
    // No box on the screen: every anchored region is absent, so no rule matches, even a regex that matches empty text.
    assert_eq!(state(b"plain output\r\nDo you want it?"), None);
    let why = d.explain(&term_with(b"plain output"));
    assert!(why
        .checks
        .iter()
        .all(|c| c.outcome == agora_adapters::RuleOutcome::AnchorMissing));
    assert_eq!(why.anchors, ["box_top", "box_bottom"]);
    assert_eq!(
        why.checks[0].region.name(&why.anchors),
        "between(box_top, box_bottom)"
    );
    // `above(a, n)` is `n` non-empty rows, however many blank rows lie between them and the anchor (beyond the snapshot too).
    let gap = format!(
        "Do you want to run it? yes\r\n{}╭──────╮\r\n│ > │\r\n╰──────╯",
        "\r\n".repeat(12)
    );
    assert_eq!(
        state(gap.as_bytes()),
        Some((AgentState::Idle, "answered_above".into()))
    );
    // Both anchors with `search = 4`: the snapshot is 6 rows, and the question 15 rows up is still read.
    let tight = ANCHORED
        .replace("regex = '^╭─'\n", "regex = '^╭─'\nsearch = 4\n")
        .replace("regex = '^╰─'\n", "regex = '^╰─'\nsearch = 4\n");
    let dt = Detector::new(&Manifest::parse(&tight).unwrap());
    assert_eq!(
        dt.detect(&term_with(gap.as_bytes())).map(|x| x.rule_id),
        Some("answered_above".into())
    );
    // An anchor is looked for only in its bottom `search` rows: the box scrolled up out of a `search = 3` window is not found.
    let narrow = ANCHORED.replace("regex = '^╰─'\n", "regex = '^╰─'\nsearch = 3\n");
    let dn = Detector::new(&Manifest::parse(&narrow).unwrap());
    let scrolled = "╭─╮\r\n│ Do you want x │\r\n╰─╯\r\none\r\ntwo\r\nthree";
    assert_eq!(dn.detect(&term_with(scrolled.as_bytes())), None);
}

#[test]
fn anchors_are_bounded_named_once_and_only_for_rules() {
    let ok = |m: &str| Manifest::parse(m).is_ok();
    assert!(ok(ANCHORED));
    assert!(
        !ok(&ANCHORED.replace("min_engine = 9", "min_engine = 8")),
        "needs engine 9"
    );
    assert!(
        !ok(&ANCHORED.replace("between(box_top, box_bottom)", "between(box_top, nowhere)")),
        "unknown anchor"
    );
    assert!(
        !ok(&ANCHORED.replace("id = \"box_bottom\"", "id = \"box_top\"")),
        "duplicate id"
    );
    assert!(
        !ok(&ANCHORED.replace("id = \"box_bottom\"", "id = \"Box-Bottom\"")),
        "id charset"
    );
    assert!(
        !ok(&ANCHORED.replace("regex = '^╰─'", "regex = '(('")),
        "regex compiles"
    );
    assert!(
        !ok(&ANCHORED.replace("regex = '^╰─'\n", "regex = '^╰─'\nsearch = 201\n")),
        "search 1..=200"
    );
    assert!(
        !ok(&ANCHORED.replace("regex = '^╰─'\n", "regex = '^╰─'\nsearch = 0\n")),
        "search 1..=200"
    );
    assert!(
        !ok(&ANCHORED.replace("above(box_top, 2)", "above(box_top, 201)")),
        "above n 1..=200"
    );
    assert!(
        !ok(&ANCHORED.replace("below(box_bottom)", "below(box_bottom, box_top)")),
        "below takes one anchor"
    );
    let nine: String = (0..9)
        .map(|i| format!("[[anchor]]\nid = \"a{i}\"\nregex = 'x'\n"))
        .collect();
    assert!(!ok(&format!("{ANCHORED}{nine}")), "at most 8 anchors");
    let ready = format!("{ANCHORED}[[ready]]\nid = \"r\"\nstate = \"idle\"\npriority = 1\nregion = \"below(box_bottom)\"\ncontains = \"> \"\n");
    assert!(!ok(&ready), "not in [[ready]]");
}
