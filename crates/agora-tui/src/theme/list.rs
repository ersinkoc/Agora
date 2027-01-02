//! The terminal client's theme list (`t`, or "Theme…" in the commands): every theme it can use, whole-screen, drawn in the theme the
//! keyboard is on so it shows at once; below the list, what that theme sets that this client does not draw ("not used in the
//! terminal client", ADR-0113 decision 4), its warnings, or every reason a file cannot be used. A pure function of what it is
//! given (render never mutates state); the words come from `locales/<lang>/tui.ftl`.

use agora_i18n::{key, Arg};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget, Wrap};
use ratatui::Frame;

use super::colour::shown_ratio;
use super::file::{Expect, Issue, Problem, Read, RegionFg};
use super::folder::{Choice, Entry, Source};
use super::map::Shell;
use super::{FloorItem, Scheme, Unused, CHROME, MAX_NAME, MIN_BASE_TEXT, SHAPE_TOKENS};
use crate::pane::ColorMode;
use crate::render::Text;

/// What one frame of the list shows.
pub struct ListView<'a> {
    pub entries: &'a [Entry],
    pub selected: usize,
    /// The theme in use, marked in the list.
    pub current: &'a Choice,
    /// The themes folder, as the person would type it.
    pub folder: &'a str,
    pub notice: &'a str,
    /// A request arrived meanwhile (the console's banner): drawn in the "needs you" style, never the theme's.
    pub banner: &'a str,
    pub colors: ColorMode,
    pub t: Text<'a>,
}

fn n(v: usize) -> Arg {
    Arg::Num(i64::try_from(v).unwrap_or(i64::MAX))
}

/// A scheme as a person reads it.
pub fn scheme_text(s: Scheme, t: Text<'_>) -> String {
    t(
        match s {
            Scheme::Dark => key!("tui-theme-scheme-dark"),
            Scheme::Light => key!("tui-theme-scheme-light"),
        },
        &[],
    )
}

/// A built-in theme's name.
pub fn built_in_name(id: &str, t: Text<'_>) -> String {
    let k = match id {
        "dark" => key!("tui-theme-name-dark"),
        "light" => key!("tui-theme-name-light"),
        "high-contrast" => key!("tui-theme-name-high-contrast"),
        "large-text" => key!("tui-theme-name-large-text"),
        "slate" => key!("tui-theme-name-slate"),
        _ => key!("tui-theme-name-sand"),
    };
    t(k, &[])
}

/// An entry's name in the list: a file's theme with both schemes names the scheme of its row.
pub fn entry_label(e: &Entry, t: Text<'_>) -> String {
    match &e.source {
        Source::Terminal => t(key!("tui-theme-terminal"), &[]),
        Source::BuiltIn(id) => built_in_name(id, t),
        Source::Starter(s) => theme_label(&s.theme, e.scheme, t),
        Source::File {
            read: Read::Ok { theme, .. },
            ..
        }
        | Source::Pack {
            read: Read::Ok { theme, .. },
            ..
        } => theme_label(theme, e.scheme, t),
        Source::File { name, .. } | Source::Pack { name, .. } => t(
            key!("tui-theme-refused-row"),
            &[("file", Arg::Str(name.clone()))],
        ),
    }
}

/// A theme's own name; one with both schemes names the scheme of its row.
fn theme_label(theme: &super::Theme, scheme: Scheme, t: Text<'_>) -> String {
    let shown: String = theme.name.chars().take(MAX_NAME).collect();
    if theme.schemes().len() > 1 {
        t(
            key!("tui-theme-with-scheme"),
            &[
                ("name", Arg::Str(shown)),
                ("scheme", Arg::Str(scheme_text(scheme, t))),
            ],
        )
    } else {
        shown
    }
}

fn token_label(name: &str, t: Text<'_>) -> String {
    let k = match name {
        "surface-0" => key!("tui-theme-token-surface-0"),
        "surface-1" => key!("tui-theme-token-surface-1"),
        "surface-2" => key!("tui-theme-token-surface-2"),
        "border" => key!("tui-theme-token-border"),
        "text" => key!("tui-theme-token-text"),
        "text-muted" => key!("tui-theme-token-text-muted"),
        "accent" => key!("tui-theme-token-accent"),
        "on-accent" => key!("tui-theme-token-on-accent"),
        "state-working" => key!("tui-theme-token-state-working"),
        "state-needs-you" => key!("tui-theme-token-state-needs-you"),
        "state-finished" => key!("tui-theme-token-state-finished"),
        "state-idle" => key!("tui-theme-token-state-idle"),
        "state-unknown" => key!("tui-theme-token-state-unknown"),
        "font-ui" => key!("tui-theme-token-font-ui"),
        "font-mono" => key!("tui-theme-token-font-mono"),
        "text-16" => key!("tui-theme-token-text-16"),
        "space-1" => key!("tui-theme-token-space-1"),
        "radius-xs" => key!("tui-theme-token-radius-xs"),
        "radius-s" => key!("tui-theme-token-radius-s"),
        "radius-m" => key!("tui-theme-token-radius-m"),
        _ => key!("tui-theme-token-radius-l"),
    };
    t(k, &[])
}

fn region_label(r: usize, t: Text<'_>) -> String {
    let k = match r {
        0 => key!("tui-theme-region-sidebar"),
        1 => key!("tui-theme-region-tab-bar"),
        2 => key!("tui-theme-region-pane-bar"),
        3 => key!("tui-theme-region-status-line"),
        4 => key!("tui-theme-region-cards"),
        5 => key!("tui-theme-region-inputs"),
        6 => key!("tui-theme-region-buttons"),
        7 => key!("tui-theme-region-agent-entries"),
        8 => key!("tui-theme-region-person-entries"),
        _ => key!("tui-theme-region-code-blocks"),
    };
    t(k, &[])
}

fn ansi_label(i: usize, t: Text<'_>) -> String {
    let k = match i {
        0 => key!("tui-theme-terminal-black"),
        1 => key!("tui-theme-terminal-red"),
        2 => key!("tui-theme-terminal-green"),
        3 => key!("tui-theme-terminal-yellow"),
        4 => key!("tui-theme-terminal-blue"),
        5 => key!("tui-theme-terminal-magenta"),
        6 => key!("tui-theme-terminal-cyan"),
        7 => key!("tui-theme-terminal-white"),
        8 => key!("tui-theme-terminal-bright-black"),
        9 => key!("tui-theme-terminal-bright-red"),
        10 => key!("tui-theme-terminal-bright-green"),
        11 => key!("tui-theme-terminal-bright-yellow"),
        12 => key!("tui-theme-terminal-bright-blue"),
        13 => key!("tui-theme-terminal-bright-magenta"),
        14 => key!("tui-theme-terminal-bright-cyan"),
        _ => key!("tui-theme-terminal-bright-white"),
    };
    t(k, &[])
}

fn floor_reason(item: FloorItem, t: Text<'_>) -> String {
    let k = match item {
        FloorItem::Danger => key!("tui-theme-floor-danger"),
        FloorItem::DiffRemoved => key!("tui-theme-floor-diff-removed"),
        FloorItem::ApprovalCard => key!("tui-theme-floor-approval-card"),
        FloorItem::FocusRing => key!("tui-theme-floor-focus-ring"),
        FloorItem::NeedsYou => key!("tui-theme-floor-needs-you"),
        FloorItem::PluginMarker => key!("tui-theme-floor-plugin-marker"),
    };
    t(k, &[])
}

fn pair(fg: String, bg: String, ratio: f64, min: f64, seen: bool, t: Text<'_>) -> String {
    t(
        if seen {
            key!("tui-theme-error-seen")
        } else {
            key!("tui-theme-error-contrast")
        },
        &[
            ("fg", Arg::Str(fg)),
            ("bg", Arg::Str(bg)),
            ("ratio", Arg::Str(shown_ratio(ratio))),
            ("min", Arg::Str(format!("{min}"))),
        ],
    )
}

/// A problem as a sentence (the web's wording); one in a theme with both schemes says which.
pub fn issue_text(p: &Problem, t: Text<'_>) -> String {
    let text = issue_sentence(&p.issue, t);
    match p.scheme {
        Some(s) => t(
            key!("tui-theme-issue-in-scheme"),
            &[
                ("scheme", Arg::Str(scheme_text(s, t))),
                ("text", Arg::Str(text)),
            ],
        ),
        None => text,
    }
}

fn issue_sentence(i: &Issue, t: Text<'_>) -> String {
    let s = |v: &str| Arg::Str(v.to_string());
    let terminal_bg = || t(key!("tui-theme-terminal-background"), &[]);
    match i {
        Issue::Json(line) => t(
            key!("tui-theme-error-json"),
            &[("line", Arg::Str(line.to_string()))],
        ),
        Issue::Invalid => t(key!("tui-theme-error-invalid"), &[]),
        Issue::Newer => t(key!("tui-theme-error-newer"), &[]),
        Issue::Name => t(key!("tui-theme-error-name"), &[("max", n(MAX_NAME))]),
        Issue::Scheme => t(key!("tui-theme-error-scheme"), &[]),
        Issue::NoLook => t(key!("tui-theme-error-no-look"), &[]),
        Issue::UnknownField(f) => t(key!("tui-theme-error-unknown-field"), &[("field", s(f))]),
        Issue::UnknownToken(k) => t(key!("tui-theme-error-unknown-token"), &[("token", s(k))]),
        Issue::DerivedToken { token, base } => t(
            key!("tui-theme-error-derived-token"),
            &[("token", s(token)), ("base", s(base))],
        ),
        Issue::MovedToken { field, token, to } => t(
            key!("tui-theme-error-moved-token"),
            &[("field", s(field)), ("token", s(token)), ("to", s(to))],
        ),
        Issue::BadValue(token) => {
            let label = Arg::Str(token_label(token, t));
            match SHAPE_TOKENS.iter().find(|(n, _, _)| n == token) {
                Some((_, min, max)) => t(
                    key!("tui-theme-error-bad-size"),
                    &[
                        ("label", label),
                        ("token", s(token)),
                        ("min", Arg::Str(format!("{min}"))),
                        ("max", Arg::Str(format!("{max}"))),
                    ],
                ),
                None if token.starts_with("font-") => t(
                    key!("tui-theme-error-bad-font"),
                    &[("label", label), ("token", s(token))],
                ),
                None => t(
                    key!("tui-theme-error-bad-color"),
                    &[("label", label), ("token", s(token))],
                ),
            }
        }
        Issue::BadField { field, expect } => match expect {
            Expect::Group => t(key!("tui-theme-error-field-group"), &[("field", s(field))]),
            Expect::Colour => t(key!("tui-theme-error-field-color"), &[("field", s(field))]),
            Expect::Switch => t(key!("tui-theme-error-field-switch"), &[("field", s(field))]),
            Expect::LineHeight => t(
                key!("tui-theme-error-field-line-height"),
                &[("field", s(field)), ("min", s("1.2")), ("max", s("1.8"))],
            ),
            Expect::Size { min, max } => t(
                key!("tui-theme-error-field-size"),
                &[
                    ("field", s(field)),
                    ("min", n(usize::from(*min))),
                    ("max", n(usize::from(*max))),
                ],
            ),
            Expect::List(values) => t(
                key!("tui-theme-error-field-list"),
                &[("field", s(field)), ("values", s(values))],
            ),
        },
        Issue::Unsafe(f) => t(key!("tui-theme-error-unsafe"), &[("field", s(f))]),
        Issue::Floor { field, item } => t(
            key!("tui-theme-error-floor"),
            &[
                ("field", s(field)),
                ("reason", Arg::Str(floor_reason(*item, t))),
            ],
        ),
        Issue::TextFloor { field } => t(
            key!("tui-theme-error-text-floor"),
            &[
                ("field", s(field)),
                ("min", Arg::Str(format!("{MIN_BASE_TEXT}"))),
            ],
        ),
        Issue::TextLifted { from } => t(
            key!("tui-theme-warning-text-lifted"),
            &[
                ("from", s(from)),
                ("to", Arg::Str(format!("{MIN_BASE_TEXT}px"))),
            ],
        ),
        Issue::Inherits(id) => t(key!("tui-theme-error-inherits"), &[("id", s(id))]),
        Issue::Contrast { fg, bg, ratio, min } => pair(
            token_label(super::COLOUR_TOKENS[*fg], t),
            token_label(super::COLOUR_TOKENS[*bg], t),
            *ratio,
            *min,
            false,
            t,
        ),
        Issue::RegionContrast {
            region,
            fg,
            ratio,
            min,
        } => {
            let region_name = Arg::Str(region_label(*region, t));
            let fg = match fg {
                RegionFg::Text => t(
                    key!("tui-theme-region-part-text"),
                    &[("region", region_name.clone())],
                ),
                RegionFg::Token(i) => token_label(super::COLOUR_TOKENS[*i], t),
            };
            let bg = t(
                key!("tui-theme-region-part-surface"),
                &[("region", region_name)],
            );
            pair(fg, bg, *ratio, *min, *min < 4.5, t)
        }
        Issue::TerminalContrast { ratio } => pair(
            t(key!("tui-theme-terminal-foreground"), &[]),
            terminal_bg(),
            *ratio,
            4.5,
            false,
            t,
        ),
        Issue::AnsiContrast { colour, ratio } => {
            pair(ansi_label(*colour, t), terminal_bg(), *ratio, 3.0, true, t)
        }
        Issue::SelectionContrast { ratio } => pair(
            t(key!("tui-theme-terminal-selection"), &[]),
            terminal_bg(),
            *ratio,
            1.3,
            true,
            t,
        ),
        Issue::TooLarge => t(
            key!("tui-theme-error-too-large"),
            &[(
                "max",
                n(usize::try_from(super::file::MAX_FILE_BYTES / 1024).unwrap_or(256)),
            )],
        ),
        Issue::Unreadable => t(key!("tui-theme-error-unreadable"), &[]),
        Issue::More(count) => t(key!("tui-theme-error-more"), &[("count", n(*count))]),
        Issue::PackField(f) => t(key!("tui-theme-error-pack-field"), &[("field", s(f))]),
        Issue::PackName => t(key!("tui-theme-error-pack-name"), &[("max", n(MAX_NAME))]),
        Issue::PackPart(part) => t(key!("tui-theme-error-pack-part"), &[("part", s(part))]),
        Issue::PackTooMany { part, max } => t(
            if *part == "themes" {
                key!("tui-theme-error-pack-too-many-themes")
            } else {
                key!("tui-theme-error-pack-too-many-layouts")
            },
            &[("max", n(*max))],
        ),
        Issue::PackThemeFormat(i) => t(key!("tui-theme-error-pack-theme-format"), &[("n", n(*i))]),
        Issue::InPackTheme { n: i, problem } => t(
            key!("tui-theme-error-in-pack-theme"),
            &[("n", n(*i)), ("text", Arg::Str(issue_text(problem, t)))],
        ),
        Issue::PackNoThemes { layouts, keys } => t(
            key!("tui-theme-error-pack-no-themes"),
            &[("layouts", n(*layouts)), ("keys", n(*keys))],
        ),
    }
}

/// What a theme sets that this client does not draw, as a person reads it.
pub fn unused_text(u: Unused, t: Text<'_>) -> String {
    match u {
        Unused::Sizes => t(key!("tui-theme-unused-sizes"), &[]),
        Unused::Text => t(key!("tui-theme-unused-text"), &[]),
        Unused::Region(r) => t(
            key!("tui-theme-unused-region"),
            &[("region", Arg::Str(region_label(r, t)))],
        ),
        Unused::Cursor => t(key!("tui-theme-unused-cursor"), &[]),
        Unused::Syntax => t(key!("tui-theme-unused-syntax"), &[]),
        Unused::Card => t(key!("tui-theme-unused-card"), &[]),
        Unused::Chrome(i) => t(
            match CHROME.get(i).map_or("", |c| c.0) {
                "tab-bar" => key!("tui-theme-chrome-tab-bar"),
                "tab-style" => key!("tui-theme-chrome-tab-style"),
                "state-display" => key!("tui-theme-chrome-state-display"),
                "icons" => key!("tui-theme-chrome-icons"),
                "shadow" => key!("tui-theme-chrome-shadow"),
                "glow" => key!("tui-theme-chrome-glow"),
                _ => key!("tui-theme-chrome-motion"),
            },
            &[],
        ),
    }
}

/// The lines under the list about the selected entry.
pub fn details(v: &ListView<'_>) -> Vec<String> {
    let t = v.t;
    let mut out = Vec::new();
    let Some(e) = v.entries.get(v.selected) else {
        return out;
    };
    match &e.source {
        Source::File { name, .. } => out.push(t(
            key!("tui-theme-in-file"),
            &[("file", Arg::Str(name.clone()))],
        )),
        Source::Pack {
            name, index, pack, ..
        } => {
            out.push(t(
                key!("tui-theme-in-pack"),
                &[
                    ("pack", Arg::Str(pack.pack.chars().take(MAX_NAME).collect())),
                    ("file", Arg::Str(name.clone())),
                    ("n", n(index + 1)),
                    ("count", n(pack.themes)),
                ],
            ));
            // The parts of a pack this client has no use for, said rather than dropped (ADR-0113 decision 4).
            let mut parts = Vec::new();
            if pack.layouts > 0 {
                parts.push(t(
                    key!("tui-theme-pack-layouts"),
                    &[("count", n(pack.layouts))],
                ));
            }
            if pack.keys > 0 {
                parts.push(t(key!("tui-theme-pack-keys"), &[("count", n(pack.keys))]));
            }
            if !parts.is_empty() {
                out.push(t(
                    key!("tui-theme-pack-unused"),
                    &[("list", Arg::Str(parts.join("; ")))],
                ));
            }
        }
        _ => {}
    }
    if let Source::Starter(s) = &e.source {
        out.push(t(
            key!("tui-theme-starter"),
            &[
                ("project", Arg::Str(s.project.to_string())),
                ("licence", Arg::Str(s.licence.to_string())),
            ],
        ));
    }
    match &e.source {
        Source::Terminal => out.push(t(key!("tui-theme-terminal-hint"), &[])),
        Source::File {
            read: Read::Refused(problems),
            ..
        } => {
            out.push(t(key!("tui-theme-refused"), &[]));
            out.extend(problems.iter().map(|p| format!("  - {}", issue_text(p, t))));
        }
        _ => {
            out.push(t(
                key!("tui-theme-shows"),
                &[("scheme", Arg::Str(scheme_text(e.scheme, t)))],
            ));
            if let Some(theme) = e.theme() {
                let unused: Vec<String> = theme
                    .unused()
                    .into_iter()
                    .map(|u| unused_text(u, t))
                    .collect();
                if !unused.is_empty() {
                    out.push(t(
                        key!("tui-theme-unused"),
                        &[("list", Arg::Str(unused.join("; ")))],
                    ));
                }
            }
            if let Source::File {
                read: Read::Ok { warnings, .. },
                ..
            }
            | Source::Pack {
                read: Read::Ok { warnings, .. },
                ..
            } = &e.source
            {
                if !warnings.is_empty() {
                    out.push(t(key!("tui-theme-warnings"), &[]));
                    out.extend(warnings.iter().map(|p| format!("  - {}", issue_text(p, t))));
                }
            }
        }
    }
    if v.colors == ColorMode::Mono {
        out.push(t(key!("tui-theme-no-colour"), &[]));
    }
    out
}

/// One frame of the list, drawn in the selected entry's theme (the user's terminal's colours for no theme or a file that cannot be
/// used).
pub fn draw(f: &mut Frame<'_>, v: &ListView<'_>) {
    let t = v.t;
    let area = f.area();
    let shell = v
        .entries
        .get(v.selected)
        .and_then(|e| e.theme().and_then(|th| Shell::new(&th, e.scheme, v.colors)));
    let (fill, dim, chosen) = match &shell {
        Some(s) => (s.styles.base.fill, s.styles.base.dim, s.styles.chosen),
        None => (
            Style::default(),
            Style::default().add_modifier(Modifier::DIM),
            Style::default().add_modifier(Modifier::REVERSED),
        ),
    };
    let strong = Style::default().add_modifier(Modifier::BOLD);
    let buf = f.buffer_mut();
    buf.set_style(area, fill);

    let width = area.width.max(1);
    let wrapped = |lines: &[String]| -> u16 {
        lines
            .iter()
            .map(|l| {
                let w = u16::try_from(Span::raw(l.as_str()).width()).unwrap_or(u16::MAX);
                w.div_ceil(width).max(1)
            })
            .fold(0u16, |acc, n| acc.saturating_add(n))
    };
    // t-19128 N10: the title and the folder sentence broken into rows here, as they are drawn, so the height counted is the height
    // needed (a folder path is one long word: counted by cells it took a row less than it needs at 80 columns).
    let rows_of =
        |text: String| crate::render::wrap_row(&text, usize::from(width), usize::from(width));
    let mut head: Vec<Line<'_>> = rows_of(t(key!("tui-theme-title"), &[]))
        .into_iter()
        .map(|r| Line::styled(r, strong))
        .collect();
    head.extend(
        rows_of(t(
            key!("tui-theme-folder"),
            &[("folder", Arg::Str(v.folder.to_string()))],
        ))
        .into_iter()
        .map(|r| Line::styled(r, dim)),
    );
    let about = details(v);
    // t-19128 N10: the title and the folder sentence wrap (a long folder path at 80 columns was cut mid-sentence), in at most a third
    // of the screen and never fewer than their two lines.
    let head_h = u16::try_from(head.len().max(1))
        .unwrap_or(u16::MAX)
        .min((area.height / 3).max(2))
        .min(area.height);
    // The details take at most half the screen; the list takes the rest, scrolled so the selected row stays in view.
    let body = area.height.saturating_sub(head_h + 1);
    let about_h = wrapped(&about).min(body / 2);
    let list_h = body.saturating_sub(about_h + u16::from(about_h > 0));
    Paragraph::new(head).render(
        Rect {
            height: head_h,
            ..area
        },
        buf,
    );
    let room = usize::from(list_h).max(1);
    let top = v.selected.saturating_sub(room - 1);
    let rows: Vec<Line<'_>> = v
        .entries
        .iter()
        .enumerate()
        .skip(top)
        .take(room)
        .map(|(i, e)| {
            let mark = if e.choice().as_ref() == Some(v.current) {
                "\u{2022} "
            } else {
                "  "
            };
            let line = Line::raw(format!("{mark}{}", entry_label(e, t)));
            if i == v.selected {
                line.style(chosen)
            } else if e.choice().is_none() {
                line.style(dim)
            } else {
                line
            }
        })
        .collect();
    Paragraph::new(rows).render(
        Rect {
            y: area.y.saturating_add(head_h),
            height: list_h,
            ..area
        },
        buf,
    );
    if about_h > 0 {
        Paragraph::new(about.into_iter().map(Line::raw).collect::<Vec<_>>())
            .wrap(Wrap { trim: false })
            .render(
                Rect {
                    y: area
                        .y
                        .saturating_add(head_h)
                        .saturating_add(list_h)
                        .saturating_add(1),
                    height: about_h,
                    ..area
                },
                buf,
            );
    }
    let mut foot = Vec::new();
    if !v.banner.is_empty() {
        foot.push(Span::styled(
            format!("{}  ", v.banner),
            crate::app::attention_style(v.colors),
        ));
    }
    if !v.notice.is_empty() {
        foot.push(Span::styled(format!("{}  ", v.notice), strong));
    }
    foot.push(Span::styled(t(key!("tui-theme-keys"), &[]), dim));
    Line::from(foot).render(
        Rect {
            y: area.bottom().saturating_sub(1),
            height: area.height.min(1),
            ..area
        },
        buf,
    );
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::theme::built_ins;
    use crate::theme::file::read_text;
    use crate::theme::folder::entries;
    use agora_i18n::Catalog;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal as Tui;

    fn every_issue() -> Vec<Problem> {
        let mut out: Vec<Problem> = vec![
            Issue::Json(3),
            Issue::Invalid,
            Issue::Newer,
            Issue::Name,
            Issue::Scheme,
            Issue::NoLook,
            Issue::UnknownField("x".into()),
            Issue::UnknownToken("x".into()),
            Issue::DerivedToken {
                token: "text-12".into(),
                base: "text-16",
            },
            Issue::MovedToken {
                field: "shape.font-ui".into(),
                token: "font-ui".into(),
                to: "text",
            },
            Issue::BadValue("accent"),
            Issue::BadValue("font-ui"),
            Issue::BadValue("space-1"),
            Issue::BadField {
                field: "f".into(),
                expect: Expect::Group,
            },
            Issue::BadField {
                field: "f".into(),
                expect: Expect::Colour,
            },
            Issue::BadField {
                field: "f".into(),
                expect: Expect::Size { min: 0, max: 16 },
            },
            Issue::BadField {
                field: "f".into(),
                expect: Expect::List("a, b".into()),
            },
            Issue::BadField {
                field: "f".into(),
                expect: Expect::LineHeight,
            },
            Issue::BadField {
                field: "f".into(),
                expect: Expect::Switch,
            },
            Issue::Unsafe("name".into()),
            Issue::TextFloor {
                field: "shape.text-16".into(),
            },
            Issue::TextLifted {
                from: "12px".into(),
            },
            Issue::Inherits("nope".into()),
            Issue::Contrast {
                fg: 4,
                bg: 0,
                ratio: 1.6,
                min: 4.5,
            },
            Issue::RegionContrast {
                region: 3,
                fg: RegionFg::Text,
                ratio: 1.2,
                min: 4.5,
            },
            Issue::RegionContrast {
                region: 0,
                fg: RegionFg::Token(8),
                ratio: 1.2,
                min: 3.0,
            },
            Issue::TerminalContrast { ratio: 2.0 },
            Issue::AnsiContrast {
                colour: 4,
                ratio: 1.1,
            },
            Issue::SelectionContrast { ratio: 1.0 },
            Issue::TooLarge,
            Issue::Unreadable,
            Issue::More(3),
            Issue::More(1),
            Issue::PackField("script".into()),
            Issue::PackName,
            Issue::PackPart("layouts"),
            Issue::PackTooMany {
                part: "themes",
                max: 20,
            },
            Issue::PackTooMany {
                part: "layouts",
                max: 50,
            },
            Issue::PackThemeFormat(2),
            Issue::InPackTheme {
                n: 1,
                problem: Box::new(Issue::Unsafe("name".into()).into()),
            },
            Issue::PackNoThemes {
                layouts: 1,
                keys: 3,
            },
            Issue::PackNoThemes {
                layouts: 2,
                keys: 1,
            },
        ]
        .into_iter()
        .map(Problem::from)
        .collect();
        for item in [
            FloorItem::Danger,
            FloorItem::DiffRemoved,
            FloorItem::ApprovalCard,
            FloorItem::FocusRing,
            FloorItem::NeedsYou,
            FloorItem::PluginMarker,
        ] {
            out.push(
                Issue::Floor {
                    field: "x".into(),
                    item,
                }
                .into(),
            );
        }
        out.push(Problem {
            issue: Issue::Name,
            scheme: Some(Scheme::Light),
        });
        out
    }

    /// Every problem, every name of what is not used, and every built-in theme reads as a whole sentence in English and Turkish.
    #[test]
    fn every_message_is_a_whole_sentence_in_every_language() {
        for cat in [Catalog::english(), Catalog::turkish()] {
            let t = |id: &str, args: &[(&str, Arg)]| {
                cat.render(id, args)
                    .unwrap_or_else(|| panic!("missing {id}"))
            };
            let mut all: Vec<String> = every_issue().iter().map(|p| issue_text(p, &t)).collect();
            let unused = [
                Unused::Sizes,
                Unused::Text,
                Unused::Cursor,
                Unused::Syntax,
                Unused::Card,
            ]
            .into_iter()
            .chain((0..10).map(Unused::Region))
            .chain((0..10).map(Unused::Chrome));
            all.extend(unused.map(|u| unused_text(u, &t)));
            all.extend(built_ins().iter().map(|b| built_in_name(b.id, &t)));
            all.push(t(
                "tui-theme-starter",
                &[
                    ("project", Arg::Str("Gruvbox".into())),
                    ("licence", Arg::Str("MIT".into())),
                ],
            ));
            for s in all {
                assert!(
                    !s.is_empty() && !s.contains("{ $") && !s.contains("tui-theme-"),
                    "{s}"
                );
            }
        }
    }

    #[test]
    fn a_pack_theme_says_which_pack_it_is_in_and_what_of_the_pack_is_not_used_here() {
        let d =
            std::env::temp_dir().join(format!("agora-tui-theme-pack-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let pack = format!(
            r#"{{"agora-pack": 1, "name": "Harbour set", "themes": [{}],
               "layouts": [{{"name": "A", "layout": {{"version": 1, "root": {{"type": "pane", "panel": "usage"}}}}}}, {{"name": "B", "layout": {{"version": 1, "root": {{"type": "pane", "panel": "plugin.clock.face"}}}}}}],
               "keybindings": {{"version": 1, "bindings": [{{"command": "palette.open", "keys": ["ctrl+p"]}}]}}}}"#,
            include_str!("testdata/harbour.json")
        );
        std::fs::write(d.join("set.json"), pack).unwrap();
        let rows = entries(&d);
        let cat = Catalog::english();
        let t =
            |id: &str, args: &[(&str, Arg)]| cat.render(id, args).unwrap_or_else(|| id.to_string());
        let current = Choice::Terminal;
        // The pack's first row comes after no theme, the built-in themes and the starter themes.
        let first = rows
            .iter()
            .position(|e| matches!(e.source, Source::Pack { .. }))
            .unwrap();
        let v = ListView {
            entries: &rows,
            selected: first,
            current: &current,
            folder: "~/.agora/themes",
            notice: "",
            banner: "",
            colors: ColorMode::Full,
            t: &t,
        };
        assert_eq!(entry_label(&rows[first], &t), "Harbour · dark");
        let about = details(&v).join("\n");
        assert!(
            about.contains("In the pack \"Harbour set\" (file set.json): theme 1 of 1."),
            "{about}"
        );
        assert!(about.contains("Also in the pack, not used in the terminal client: 2 saved layouts; keys for 1 command."), "{about}");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn screen(v: &ListView<'_>) -> (Vec<String>, ratatui::buffer::Buffer) {
        screen_sized(v, 110, 30)
    }

    fn screen_sized(v: &ListView<'_>, w: u16, h: u16) -> (Vec<String>, ratatui::buffer::Buffer) {
        let mut tui = Tui::new(TestBackend::new(w, h)).unwrap();
        tui.draw(|f| draw(f, v)).unwrap();
        let buf = tui.backend().buffer().clone();
        let lines = (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect();
        (lines, buf)
    }

    /// t-19128 N10: at 80 columns a long folder path wraps the folder sentence instead of cutting it; the list still begins under it.
    #[test]
    fn the_folder_sentence_wraps_whole_at_80_columns() {
        let d = std::env::temp_dir().join(format!("agora-tui-theme-wrap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let rows = entries(&d);
        let cat = Catalog::english();
        let t =
            |id: &str, args: &[(&str, Arg)]| cat.render(id, args).unwrap_or_else(|| id.to_string());
        let current = Choice::Terminal;
        let folder = r"C:\Users\someone\AppData\Local\Temp\agt-OIriqL\h\themes";
        let view = ListView {
            entries: &rows,
            selected: 0,
            current: &current,
            folder,
            notice: "",
            banner: "",
            colors: ColorMode::Full,
            t: &t,
        };
        // That folder, and folders of every length up to one that fills a row (a path is one long word): the sentence is whole
        // (its rows joined, spaces aside) and the list begins under it.
        let longer: Vec<String> = [62usize, 63, 70, 78]
            .iter()
            .map(|n| format!("C:\\{}", "f".repeat(n - 3)))
            .collect();
        for folder in std::iter::once(folder).chain(longer.iter().map(String::as_str)) {
            let view = ListView { folder, ..view };
            let (lines, _) = screen_sized(&view, 80, 24);
            let head: String = lines[1..6].iter().map(|l| l.replace(' ', "")).collect();
            let want = format!(
                "Theme files go in {folder}. A theme file in use is read again when it changes."
            )
            .replace(' ', "");
            assert!(head.contains(&want), "{}: {lines:#?}", folder.len());
            assert!(
                lines.iter().any(|l| l.contains("Dark")),
                "{}: {lines:#?}",
                folder.len()
            );
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_list_shows_every_theme_what_it_does_not_use_and_why_a_file_cannot_be_used() {
        let d = std::env::temp_dir().join(format!("agora-tui-theme-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("harbour.json"),
            include_str!("testdata/harbour.json"),
        )
        .unwrap();
        std::fs::write(d.join("broken.json"), r#"{"agora-theme": 2, "name": "B", "inherits": "dark", "chrome": {"needs-you": "off"}}"#).unwrap();
        let rows = entries(&d);
        let cat = Catalog::english();
        let t =
            |id: &str, args: &[(&str, Arg)]| cat.render(id, args).unwrap_or_else(|| id.to_string());
        let current = Choice::BuiltIn("slate".into());
        let at = |pred: &dyn Fn(&Entry) -> bool| rows.iter().position(pred).unwrap();
        let view = |selected: usize, colors: ColorMode| ListView {
            entries: &rows,
            selected,
            current: &current,
            folder: "~/.agora/themes",
            notice: "",
            banner: "",
            colors,
            t: &t,
        };
        // The first screen shows the built-in choices and the beginning of the starter themes.
        let (lines, _) = screen(&view(0, ColorMode::Full));
        let all = lines.join("\n");
        for want in [
            "Your terminal's colours",
            "High contrast",
            "\u{2022} Slate",
            "~/.agora/themes",
            "Abyss",
            "Catppuccin Mocha",
            "Gruvbox · dark",
            "Gruvbox · light",
        ] {
            assert!(all.contains(want), "{want} in\n{all}");
        }
        // A starter theme says where its colours come from, and is drawn in its own colours.
        let gruvbox = at(&|e| {
            e.choice()
                == Some(Choice::Starter {
                    id: "gruvbox".into(),
                    scheme: Scheme::Light,
                })
        });
        let (lines, buf) = screen(&view(gruvbox, ColorMode::Full));
        let all = lines.join("\n");
        assert!(
            all.contains("A starter theme. Palette: Gruvbox (MIT licence)."),
            "{all}"
        );
        // On its ground (N2d): Gruvbox light's `surface-0` #fbf1c7 5 % toward its text.
        let gruvbox_light = crate::theme::starter::starter("gruvbox", Scheme::Light)
            .unwrap()
            .0
            .theme;
        let [r, g, b] = crate::theme::ground(
            gruvbox_light.look(Scheme::Light).unwrap(),
            Scheme::Light,
            false,
        );
        assert_eq!(buf[(100, 5)].bg, ratatui::style::Color::Rgb(r, g, b));
        // Large text: its sizes are the terminal's own here, and the list says so.
        let large = at(&|e| matches!(e.source, Source::BuiltIn("large-text")));
        let all = screen(&view(large, ColorMode::Full)).0.join("\n");
        assert!(
            all.contains("Not used in the terminal client: text size, spacing and corners."),
            "{all}"
        );
        // Harbour: what it sets that the terminal client does not draw, by name.
        let harbour = at(&|e| {
            e.choice()
                == Some(Choice::File {
                    name: "harbour.json".into(),
                    scheme: Scheme::Dark,
                })
        });
        let all = screen(&view(harbour, ColorMode::Full)).0.join("\n");
        for want in [
            "Ultraviolet",
            "broken.json · can't be used",
            "Harbour · dark",
            "corners",
            "fonts and text style",
            "colours of your",
            "code colours",
            "tab style",
        ] {
            assert!(all.contains(want), "{want} in\n{all}");
        }
        assert!(
            !all.contains("density") && !all.contains("Space between"),
            "{all}"
        );
        let harbour_light = at(&|e| {
            e.choice()
                == Some(Choice::File {
                    name: "harbour.json".into(),
                    scheme: Scheme::Light,
                })
        });
        let all = screen(&view(harbour_light, ColorMode::Full)).0.join("\n");
        assert!(all.contains("Harbour · light"), "{all}");
        // The broken file: every reason, in words.
        let broken = at(&|e| {
            e.choice().is_none() && !matches!(e.source, Source::Terminal | Source::BuiltIn(_))
        });
        let all = screen(&view(broken, ColorMode::Full)).0.join("\n");
        assert!(
            all.contains("This file can't be used:")
                && all.contains("\"chrome.needs-you\" can't be set."),
            "{all}"
        );
        // The list is drawn in the theme the keyboard is on: Slate's ground, its `surface-0` #0f1419 45 % toward black (N2d).
        let slate = at(&|e| matches!(e.source, Source::BuiltIn("slate")));
        let (_, buf) = screen(&view(slate, ColorMode::Full));
        assert_eq!(
            buf[(100, 5)].bg,
            ratatui::style::Color::Rgb(0x08, 0x0b, 0x0e)
        );
        // Without colour it says why nothing changes.
        let all = screen(&view(slate, ColorMode::Mono)).0.join("\n");
        assert!(all.contains("NO_COLOR"), "{all}");
        let _ = std::fs::remove_dir_all(&d);
        let _ = read_text;
    }
}
