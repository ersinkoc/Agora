//! What an agent changed (the web's review screen, in the terminal): a unified diff drawn whole-screen with ratatui, coloured by
//! line, scrolled by the caller. Pure: the diff text in, a frame out.

use agora_i18n::{key, Arg};
use agora_protocol::v1;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use ratatui::Frame;

use crate::pane::ColorMode;
use crate::render::{plain, Text};

/// What kind of line of a unified diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `diff --git`, `index`, `---`, `+++`: which file.
    File,
    /// `@@ … @@`: where in it.
    Hunk,
    Added,
    Removed,
    Context,
    /// A changed secret file's content is not shown (ADR-0080): this row says so, with its counts.
    Hidden,
    /// ADR-0071: a changed file the machine names that the diff text does not reach (it was cut at 512 KiB, or the file is a new one
    /// past the 50 the text shows): its name and how it changed, no lines.
    Unread,
}

/// The diff's lines with their kind, as plain text (an agent's file can hold control characters: they never reach the screen).
pub fn lines(diff: &str) -> Vec<(Kind, String)> {
    let mut in_hunk = false;
    diff.lines()
        .map(|l| {
            let kind = if l.starts_with("diff ") {
                in_hunk = false;
                Kind::File
            } else if l.starts_with("@@") {
                in_hunk = true;
                Kind::Hunk
            } else if !in_hunk
                && (l.starts_with("index ")
                    || l.starts_with("--- ")
                    || l.starts_with("+++ ")
                    || l.starts_with("new file")
                    || l.starts_with("deleted file")
                    || l.starts_with("rename "))
            {
                Kind::File
            } else if l.starts_with('+') {
                Kind::Added
            } else if l.starts_with('-') {
                Kind::Removed
            } else {
                Kind::Context
            };
            (kind, plain(&l.replace('\t', "    ")))
        })
        .collect()
}

/// The diff's lines, with a row saying "content hidden" after the header of each changed secret file (`secret_files` of `git.diff`):
/// the node sends such a file with no hunk, and its counts, which hold no value.
pub fn lines_with_secret(
    diff: &str,
    secret: &[agora_protocol::v1::SecretFileChange],
    t: Text<'_>,
) -> Vec<(Kind, String)> {
    let mut out = lines(diff);
    if secret.is_empty() {
        return out;
    }
    let raw: Vec<&str> = diff.lines().collect();
    let mut raw_i = 0;
    let mut i = 0;
    while i < out.len() {
        let path = raw
            .get(raw_i)
            .and_then(|l| l.strip_prefix("diff --git "))
            .map(header_name);
        raw_i += 1;
        if let Some(c) = path.and_then(|p| secret.iter().find(|c| c.path == p)) {
            // After the header lines of this file (up to the next file or hunk).
            let mut end = i + 1;
            while out
                .get(end)
                .is_some_and(|(k, l)| *k == Kind::File && !l.starts_with("diff "))
            {
                end += 1;
                raw_i += 1;
            }
            let say = t(
                key!("tui-review-hidden"),
                &[
                    ("added", Arg::Num(i64::from(c.added))),
                    ("removed", Arg::Num(i64::from(c.removed))),
                ],
            );
            out.insert(end, (Kind::Hidden, say));
            i = end;
        }
        i += 1;
    }
    out
}

/// One file of a diff as the Changes panel lists it (M8.9): its path (plain, as the diff's `b/` side names it), the lines added and
/// removed, whether its content is a secret's (ADR-0080: counted, never shown), and whether the diff text does not reach it
/// (ADR-0071: named by the machine, no counts).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    pub hidden: bool,
    pub unread: bool,
}

/// A name as git prints it in a diff: plain, or C-quoted (`"caf\303\251"`) when it holds unusual bytes.
pub fn unquote(s: &str) -> String {
    let Some(body) = s.strip_prefix('"').and_then(|b| b.strip_suffix('"')) else {
        return s.to_string();
    };
    let mut bytes = Vec::with_capacity(body.len());
    let mut it = body.bytes().peekable();
    while let Some(b) = it.next() {
        if b != b'\\' {
            bytes.push(b);
            continue;
        }
        match it.next() {
            Some(d @ b'0'..=b'7') => {
                let mut v = u32::from(d - b'0');
                for _ in 0..2 {
                    match it.peek() {
                        Some(&n @ b'0'..=b'7') => {
                            v = v * 8 + u32::from(n - b'0');
                            it.next();
                        }
                        _ => break,
                    }
                }
                bytes.push(u8::try_from(v & 0xff).unwrap_or(b'?'));
            }
            Some(b'a') => bytes.push(7),
            Some(b'b') => bytes.push(8),
            Some(b't') => bytes.push(b'\t'),
            Some(b'n') => bytes.push(b'\n'),
            Some(b'v') => bytes.push(11),
            Some(b'f') => bytes.push(12),
            Some(b'r') => bytes.push(b'\r'),
            Some(other) => bytes.push(other),
            None => bytes.push(b'\\'),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

// The new name of a `diff --git a/X b/Y` header (the rest after `diff --git `), quoted or not.
fn header_name(rest: &str) -> String {
    if rest.ends_with('"') {
        if let Some(at) = rest.rfind(" \"b/") {
            return unquote(&format!("\"{}", &rest[at + 4..]));
        }
    }
    // `a/P b/P` names one path twice; split it in the middle so a folder containing ` b/` (`a/x b/f b/x b/f`) is not cut at its own ` b/`.
    if let Some(after_a) = rest.strip_prefix("a/") {
        if after_a.len() > 3 && (after_a.len() - 3) % 2 == 0 {
            let half = (after_a.len() - 3) / 2;
            if after_a.is_char_boundary(half)
                && after_a.is_char_boundary(half + 3)
                && &after_a[half..half + 3] == " b/"
                && after_a[..half] == after_a[half + 3..]
            {
                return after_a[half + 3..].to_string();
            }
        }
    }
    rest.rsplit_once(" b/").map_or(rest, |(_, b)| b).to_string()
}

/// The files a diff touches, in its order, with their counts; a secret file takes the node's counts (it has no hunk).
pub fn summary(diff: &str, secret: &[agora_protocol::v1::SecretFileChange]) -> Vec<FileChange> {
    let mut out: Vec<FileChange> = Vec::new();
    let mut in_hunk = false;
    for l in diff.lines() {
        if let Some(rest) = l.strip_prefix("diff --git ") {
            in_hunk = false;
            let path = header_name(rest);
            let hit = secret.iter().find(|c| c.path == path);
            out.push(FileChange {
                path: plain(&path).replace('\n', " "),
                added: hit.map_or(0, |c| c.added),
                removed: hit.map_or(0, |c| c.removed),
                hidden: hit.is_some(),
                unread: false,
            });
        } else if l.starts_with("@@") {
            in_hunk = true;
        } else if in_hunk {
            if let Some(f) = out.last_mut().filter(|f| !f.hidden) {
                if l.starts_with('+') {
                    f.added = f.added.saturating_add(1);
                } else if l.starts_with('-') {
                    f.removed = f.removed.saturating_add(1);
                }
            }
        }
    }
    out
}

// ADR-0071: the changed files the machine names (`GitDiffResult.paths`) that the text does not reach, in the machine's order, with
// how each changed, and the name to ask `git.diff` for it alone (none for a name that is not UTF-8: a request cannot carry it).
fn unread(
    d: &v1::GitDiffResult,
    read: &[FileChange],
) -> Vec<(String, Option<String>, v1::ChangedPathStatus)> {
    let mut seen: std::collections::HashSet<String> = read.iter().map(|f| f.path.clone()).collect();
    d.paths
        .iter()
        .filter_map(|p| {
            let path = plain(&String::from_utf8_lossy(&p.path)).replace('\n', " ");
            let ask = String::from_utf8(p.path.clone()).ok();
            (!path.is_empty() && seen.insert(path.clone())).then(|| (path, ask, p.status()))
        })
        .collect()
}

/// For each unread row of [`lines_of`], in order, the name to ask `git.diff` for that file alone (the web's "Read only this file");
/// `None` where the name cannot be sent.
pub fn unread_paths(d: &v1::GitDiffResult) -> Vec<Option<String>> {
    unread(d, &summary(&d.diff, &d.secret_files))
        .into_iter()
        .map(|(_, ask, _)| ask)
        .collect()
}

/// The rows of `lines` that name an unread file, in order.
pub fn unread_rows(lines: &[(Kind, String)]) -> Vec<usize> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, (k, _))| *k == Kind::Unread)
        .map(|(i, _)| i)
        .collect()
}

/// The unread file picked after `at` (an index into [`unread_rows`]) when stepping `forward` or back: the first one when none is
/// picked, and it stays at either end.
pub fn step(at: Option<usize>, count: usize, forward: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match at {
        None => 0,
        Some(i) if forward => (i + 1).min(count - 1),
        Some(i) => i.saturating_sub(1),
    })
}

/// The first line to show so that `row` is on screen in a body of `room` rows starting at `top`: `top` when it already is, else
/// with the row a third of the way down.
pub fn reveal(top: usize, row: usize, room: usize) -> usize {
    if row >= top && row < top.saturating_add(room) {
        top
    } else {
        row.saturating_sub(room / 3)
    }
}

/// The files of a `git.diff` answer as the Changes panel lists them: those in the text with their counts, then each file the machine
/// names that the text does not reach (ADR-0071), marked unread.
pub fn summary_of(d: &v1::GitDiffResult) -> Vec<FileChange> {
    let mut out = summary(&d.diff, &d.secret_files);
    let rest = unread(d, &out);
    out.extend(rest.into_iter().map(|(path, _, _)| FileChange {
        path,
        unread: true,
        ..FileChange::default()
    }));
    out
}

/// The review's lines of a `git.diff` answer: the diff's (a secret file's content said hidden), then, when the machine names files
/// the text does not reach (ADR-0071), a heading that says how many and one row for each with how it changed.
pub fn lines_of(d: &v1::GitDiffResult, t: Text<'_>) -> Vec<(Kind, String)> {
    let mut out = lines_with_secret(&d.diff, &d.secret_files, t);
    let read = summary(&d.diff, &d.secret_files);
    let rest = unread(d, &read);
    if rest.is_empty() {
        return out;
    }
    let count = |n: usize| Arg::Num(i64::try_from(n).unwrap_or(i64::MAX));
    out.push((
        Kind::Hunk,
        t(
            key!("tui-review-unread"),
            &[
                ("count", count(rest.len())),
                ("total", count(read.len() + rest.len())),
            ],
        ),
    ));
    for (path, _, status) in rest {
        let how = match status {
            v1::ChangedPathStatus::Added | v1::ChangedPathStatus::Copied => {
                key!("tui-review-status-added")
            }
            v1::ChangedPathStatus::Deleted => key!("tui-review-status-deleted"),
            v1::ChangedPathStatus::Renamed => key!("tui-review-status-renamed"),
            _ => key!("tui-review-status-modified"),
        };
        out.push((Kind::Unread, format!("  {path}  ({})", t(how, &[]))));
    }
    out
}

/// How many files the diff touches (those the text does not reach included).
pub fn files(lines: &[(Kind, String)]) -> usize {
    lines
        .iter()
        .filter(|(k, l)| (*k == Kind::File && l.starts_with("diff ")) || *k == Kind::Unread)
        .count()
}

fn style(kind: Kind, colors: ColorMode) -> Style {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    if colors == ColorMode::Mono {
        return if kind == Kind::File {
            bold
        } else {
            Style::default()
        };
    }
    match kind {
        Kind::File => bold,
        Kind::Hunk => Style::default().fg(Color::Cyan),
        Kind::Added => Style::default().fg(Color::Green),
        Kind::Removed => Style::default().fg(Color::Red),
        Kind::Context => Style::default(),
        Kind::Hidden | Kind::Unread => Style::default().add_modifier(Modifier::ITALIC),
    }
}

/// The first line shown for a wanted `top` in a body of `room` rows: never past the last screenful.
pub fn clamp_top(top: usize, count: usize, room: usize) -> usize {
    top.min(count.saturating_sub(room))
}

/// Draws the review: a title (whose changes, how many files), the diff from `top` with the row `picked` (an unread file chosen to be
/// read alone) shown reversed, and the keys.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    f: &mut Frame<'_>,
    title: &str,
    lines: &[(Kind, String)],
    top: usize,
    picked: Option<usize>,
    banner: &str,
    colors: ColorMode,
    t: Text<'_>,
) {
    let area = f.area();
    let buf = f.buffer_mut();
    let strong = Style::default().add_modifier(Modifier::BOLD);
    let dim = Style::default().add_modifier(Modifier::DIM);
    let head = Rect {
        height: area.height.min(1),
        ..area
    };
    Line::from(vec![
        Span::styled(title.to_string(), strong),
        Span::styled(
            format!(
                "  {}",
                t(
                    key!("tui-review-files"),
                    &[(
                        "count",
                        Arg::Num(i64::try_from(files(lines)).unwrap_or(i64::MAX))
                    )]
                )
            ),
            dim,
        ),
    ])
    .render(head, buf);
    let body = Rect {
        y: area.y.saturating_add(head.height),
        height: area.height.saturating_sub(head.height.saturating_add(1)),
        ..area
    };
    let shown: Vec<Line<'_>> = if lines.is_empty() {
        vec![Line::styled(t(key!("tui-review-none"), &[]), dim)]
    } else {
        lines
            .iter()
            .enumerate()
            .skip(top)
            .take(usize::from(body.height))
            .map(|(i, (k, l))| {
                let s = style(*k, colors);
                let s = if picked == Some(i) {
                    s.add_modifier(Modifier::REVERSED)
                } else {
                    s
                };
                Line::styled(l.clone(), s)
            })
            .collect()
    };
    Paragraph::new(shown).render(body, buf);
    let foot = Rect {
        y: area.bottom().saturating_sub(1),
        height: area.height.min(1),
        ..area
    };
    let at = if lines.is_empty() {
        String::new()
    } else {
        format!(
            "{}–{}/{}  ",
            top.saturating_add(1),
            top.saturating_add(usize::from(body.height))
                .min(lines.len()),
            lines.len()
        )
    };
    // Something that wants the user meanwhile (a new request) leads the footer.
    let mut spans = Vec::new();
    if !banner.is_empty() {
        spans.push(Span::styled(format!("{banner}  "), strong));
    }
    spans.push(Span::styled(at, dim));
    let keys = if lines.iter().any(|(k, _)| *k == Kind::Unread) {
        key!("tui-review-keys-unread")
    } else {
        key!("tui-review-keys")
    };
    spans.push(Span::styled(t(keys, &[]), dim));
    Line::from(spans).render(foot, buf);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,2 @@\n fn a() {}\n-old\x1b[2J\n+new\tline\n";

    #[test]
    fn a_summary_lists_each_file_with_its_counts_and_a_secret_ones_from_the_node() {
        let diff = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,3 @@\n ctx\n-old\n+new\n+more\ndiff --git a/.env b/.env\nindex 3..4 100644\ndiff --git a/x\u{1b}[2J.txt b/x\u{1b}[2J.txt\nnew file mode 100644\n--- /dev/null\n+++ b/x\u{1b}[2J.txt\n@@ -0,0 +1 @@\n+hello\n";
        let secret = [agora_protocol::v1::SecretFileChange {
            path: ".env".into(),
            added: 4,
            removed: 1,
        }];
        let s = summary(diff, &secret);
        assert_eq!(
            s,
            [
                FileChange {
                    path: "src/a.rs".into(),
                    added: 2,
                    removed: 1,
                    hidden: false,
                    unread: false
                },
                FileChange {
                    path: ".env".into(),
                    added: 4,
                    removed: 1,
                    hidden: true,
                    unread: false
                },
                FileChange {
                    path: "x[2J.txt".into(),
                    added: 1,
                    removed: 0,
                    hidden: false,
                    unread: false
                },
            ]
        );
        assert!(summary("", &[]).is_empty());
    }

    #[test]
    fn a_diff_is_read_line_by_line_with_control_characters_removed() {
        let l = lines(DIFF);
        let kinds: Vec<Kind> = l.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            kinds,
            [
                Kind::File,
                Kind::File,
                Kind::File,
                Kind::File,
                Kind::Hunk,
                Kind::Context,
                Kind::Removed,
                Kind::Added
            ]
        );
        assert_eq!(files(&l), 1);
        assert!(!l.iter().any(|(_, s)| s.contains('\x1b')), "{l:?}");
        assert_eq!(l[7].1, "+new    line");
    }

    #[test]
    fn a_changed_secret_file_shows_a_content_hidden_row_with_its_counts_and_no_content() {
        use agora_protocol::v1::SecretFileChange;
        let diff = "diff --git a/.env b/.env\nindex 1..2 100644\ndiff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-old\n+new\n";
        let text = |id: &str, a: &[(&str, Arg)]| {
            format!(
                "{id}{}",
                a.iter()
                    .map(|(k, v)| match v {
                        Arg::Num(n) => format!(" {k}={n}"),
                        _ => String::new(),
                    })
                    .collect::<String>()
            )
        };
        let secret = [SecretFileChange {
            path: ".env".into(),
            added: 2,
            removed: 1,
        }];
        let l = lines_with_secret(diff, &secret, &text);
        assert_eq!(
            l[2],
            (Kind::Hidden, "tui-review-hidden added=2 removed=1".into())
        );
        assert_eq!(l[3].1, "diff --git a/src/a.rs b/src/a.rs");
        assert_eq!(files(&l), 2);
        // Negative control: with no secret file the lines are exactly the plain reading.
        assert_eq!(lines_with_secret(diff, &[], &text), lines(diff));
        assert_eq!(l.iter().filter(|(k, _)| *k == Kind::Hidden).count(), 1);
    }

    /// ADR-0071: the files the machine names that the cut text does not reach are listed (panel and review), counted, never twice.
    #[test]
    fn files_the_text_does_not_reach_are_listed_by_name() {
        let text = |id: &str, a: &[(&str, Arg)]| {
            format!(
                "{id}{}",
                a.iter()
                    .map(|(k, v)| match v {
                        Arg::Num(n) => format!(" {k}={n}"),
                        _ => String::new(),
                    })
                    .collect::<String>()
            )
        };
        let path = |p: &str, status: v1::ChangedPathStatus| v1::ChangedPath {
            path: p.as_bytes().to_vec(),
            status: status as i32,
            ..Default::default()
        };
        // A name git C-quotes in the text (a tab, a non-ASCII byte) is the same file as its bytes.
        let d = v1::GitDiffResult {
            diff: "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-x\n+y\ndiff --git \"a/t\\tb\\303\\251\" \"b/t\\tb\\303\\251\"\n".into(),
            paths: vec![
                path("a.txt", v1::ChangedPathStatus::Modified),
                path("t\tbé", v1::ChangedPathStatus::Modified),
                path("big.bin", v1::ChangedPathStatus::Added),
                path("gone.txt", v1::ChangedPathStatus::Deleted),
            ],
            diff_truncated: true,
            ..Default::default()
        };
        let panel = summary_of(&d);
        let quoted = plain("t\tbé");
        assert_eq!(
            panel
                .iter()
                .map(|f| (f.path.as_str(), f.unread))
                .collect::<Vec<_>>(),
            [
                ("a.txt", false),
                (quoted.as_str(), false),
                ("big.bin", true),
                ("gone.txt", true)
            ]
        );
        assert!(panel[1].path.contains('é'), "{}", panel[1].path);
        let l = lines_of(&d, &text);
        assert!(
            l.contains(&(Kind::Hunk, "tui-review-unread count=2 total=4".into())),
            "{l:?}"
        );
        assert!(l.contains(&(Kind::Unread, "  big.bin  (tui-review-status-added)".into())));
        assert!(l.contains(&(
            Kind::Unread,
            "  gone.txt  (tui-review-status-deleted)".into()
        )));
        assert_eq!(files(&l), 4);
        // Each unread row can be read alone by its own name (the bytes the machine sent, not the shown text).
        assert_eq!(
            unread_paths(&d),
            [Some("big.bin".to_string()), Some("gone.txt".to_string())]
        );
        let rows = unread_rows(&l);
        assert_eq!(rows.len(), 2);
        assert!(l[rows[0]].1.contains("big.bin") && l[rows[1]].1.contains("gone.txt"));
        let odd = v1::GitDiffResult {
            paths: vec![v1::ChangedPath {
                path: vec![b'x', 0xff],
                status: v1::ChangedPathStatus::Added as i32,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(unread_paths(&odd), [None]);
        // Negative control: an older node (no names) reads as before.
        let old = v1::GitDiffResult {
            diff: d.diff.clone(),
            ..Default::default()
        };
        assert_eq!(lines_of(&old, &text), lines(&old.diff));
        assert!(summary_of(&old).iter().all(|f| !f.unread));
    }

    #[test]
    fn picking_an_unread_file_steps_within_the_list_and_keeps_it_on_screen() {
        assert_eq!(step(None, 0, true), None);
        assert_eq!(step(None, 3, true), Some(0));
        assert_eq!(step(Some(0), 3, true), Some(1));
        assert_eq!(step(Some(2), 3, true), Some(2));
        assert_eq!(step(Some(0), 3, false), Some(0));
        assert_eq!(step(Some(2), 3, false), Some(1));
        assert_eq!(reveal(10, 12, 20), 10);
        assert_eq!(reveal(0, 50, 21), 43);
        assert_eq!(reveal(40, 5, 21), 0);
    }

    #[test]
    fn a_picked_row_is_reversed_and_the_keys_say_how_to_read_it() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;
        let text = |id: &str, _: &[(&str, Arg)]| id.to_string();
        let l = vec![
            (Kind::Hunk, "2 unread".to_string()),
            (Kind::Unread, "  big.bin  (added)".to_string()),
        ];
        let mut term = Terminal::new(TestBackend::new(60, 4)).unwrap();
        term.draw(|f| draw(f, "t", &l, 0, Some(1), "", ColorMode::Full, &text))
            .unwrap();
        let buf = term.backend().buffer().clone();
        assert!(buf[(2, 2)].modifier.contains(Modifier::REVERSED));
        assert!(!buf[(2, 1)].modifier.contains(Modifier::REVERSED));
        let foot: String = (0..60).map(|x| buf[(x, 3)].symbol().to_string()).collect();
        assert!(foot.contains("tui-review-keys-unread"), "{foot}");
    }

    #[test]
    fn scrolling_stops_at_the_last_screenful() {
        assert_eq!(clamp_top(0, 100, 20), 0);
        assert_eq!(clamp_top(95, 100, 20), 80);
        assert_eq!(clamp_top(5, 10, 20), 0);
    }

    #[test]
    fn the_review_is_drawn_with_its_title_lines_and_keys() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;
        let text = |id: &str, _: &[(&str, Arg)]| id.to_string();
        let l = lines(DIFF);
        let mut term = Terminal::new(TestBackend::new(40, 6)).unwrap();
        term.draw(|f| draw(f, "codex · amber", &l, 4, None, "", ColorMode::Full, &text))
            .unwrap();
        let buf = term.backend().buffer().clone();
        let row = |y: u16| {
            (0..40)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        };
        assert!(
            row(0).starts_with("codex · amber  tui-review-files"),
            "{}",
            row(0)
        );
        assert!(row(1).starts_with("@@ -1,2 +1,2 @@"), "{}", row(1));
        assert!(row(3).starts_with("-old"), "{}", row(3));
        assert_eq!(buf[(0, 3)].fg, Color::Red);
        assert_eq!(buf[(0, 4)].fg, Color::Green);
        assert!(row(5).starts_with("5–8/8  tui-review-keys"), "{}", row(5));
    }

    #[test]
    fn summary_keeps_folder_containing_space_b_slash_in_diff_header() {
        let diff = "diff --git a/x b/f.rs b/x b/f.rs\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/x b/.env b/x b/.env\nindex 1..2 100644\n";
        let secret = [agora_protocol::v1::SecretFileChange {
            path: "x b/.env".into(),
            added: 3,
            removed: 1,
        }];
        assert_eq!(
            summary(diff, &secret),
            [
                FileChange {
                    path: "x b/f.rs".into(),
                    added: 1,
                    removed: 1,
                    hidden: false,
                    unread: false,
                },
                FileChange {
                    path: "x b/.env".into(),
                    added: 3,
                    removed: 1,
                    hidden: true,
                    unread: false,
                },
            ]
        );
    }

    #[test]
    fn lines_with_secret_matches_quoted_paths_and_avoids_space_b_slash_false_match() {
        use agora_protocol::v1::SecretFileChange;
        let text = |id: &str, a: &[(&str, Arg)]| {
            format!(
                "{id}{}",
                a.iter()
                    .map(|(k, v)| match v {
                        Arg::Num(n) => format!(" {k}={n}"),
                        _ => String::new(),
                    })
                    .collect::<String>()
            )
        };
        let diff = "diff --git \"a/dir\\t1/.env\" \"b/dir\\t1/.env\"\nindex 1..2 100644\ndiff --git \"a/caf\\303\\251/.env\" \"b/caf\\303\\251/.env\"\nindex 2..3 100644\ndiff --git a/second.env b/second.env\nindex 3..4 100644\ndiff --git a/x b/.env b/x b/.env\nindex 4..5 100644\n--- a/x b/.env\n+++ b/x b/.env\n@@ -1 +1 @@\n-old\n+new\n";
        let secret = [
            SecretFileChange {
                path: "dir\t1/.env".into(),
                added: 5,
                removed: 2,
            },
            SecretFileChange {
                path: "café/.env".into(),
                added: 3,
                removed: 1,
            },
            SecretFileChange {
                path: "second.env".into(),
                added: 1,
                removed: 0,
            },
            SecretFileChange {
                path: ".env".into(),
                added: 9,
                removed: 4,
            },
        ];
        let l = lines_with_secret(diff, &secret, &text);
        let hidden: Vec<_> = l
            .iter()
            .enumerate()
            .filter(|(_, (k, _))| *k == Kind::Hidden)
            .collect();
        assert_eq!(
            hidden,
            vec![
                (
                    2,
                    &(Kind::Hidden, "tui-review-hidden added=5 removed=2".into())
                ),
                (
                    5,
                    &(Kind::Hidden, "tui-review-hidden added=3 removed=1".into())
                ),
                (
                    8,
                    &(Kind::Hidden, "tui-review-hidden added=1 removed=0".into())
                ),
            ],
            "{l:#?}"
        );
    }
}
