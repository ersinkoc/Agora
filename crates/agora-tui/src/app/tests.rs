use super::*;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod app_tests {
    use super::*;
    use agora_vt::{AlacrittyTerminal, Size};
    use ratatui::backend::{Backend, TestBackend};
    use ratatui::Terminal as Tui;
    use std::fmt::Write as _;

    fn text(id: &str, args: &[(&str, Arg)]) -> String {
        let mut s = id.to_string();
        for (k, v) in args {
            let v = match v {
                Arg::Num(n) => n.to_string(),
                Arg::Str(s) => s.clone(),
                #[allow(unreachable_patterns)]
                _ => String::new(),
            };
            let _ = write!(s, " {k}={v}");
        }
        s
    }

    /// The sentences as the client has them, with the default keys in.
    pub(super) fn in_words(locale: &str) -> agora_i18n::Catalog {
        crate::keys::words::fill(
            &agora_i18n::Catalog::for_locale(locale),
            &crate::keys::Keymap::default(),
        )
    }

    #[test]
    fn matching_agent_names_and_numbers_on_two_machines_are_distinct_before_acting() {
        use crate::split::{agent_label, app_rows, decision_label};
        use agora_protocol::v1::{AgentSnapshot, NodeSnapshot, Snapshot};
        let mut s = Snapshot::default();
        for n in [1, 6] {
            let node = format!("node-{n}");
            s.nodes.push(NodeSnapshot {
                node_id: node.clone(),
                online: true,
                display_name: format!("東京統合検証機械-محطة-istanbul-integration-runner-{n}"),
                ..Default::default()
            });
            s.agents.push(AgentSnapshot {
                agent_id: format!("{node}/agent-1"),
                node_id: node,
                kind: "codex".into(),
                running: true,
                ..Default::default()
            });
        }
        let ids = ["node-1/agent-1", "node-6/agent-1"];
        assert_eq!(agent_label(&s, ids[0]), agent_label(&s, ids[1]));
        for lang in ["en", "tr"] {
            let catalog = in_words(lang);
            let t = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
            let rows = app_rows(&s, 0, &t);
            for w in [60, 80] {
                let area = Rect::new(0, 0, w, 24);
                let mut app = App::default();
                app.settle_selection(&rows);
                let lines = draw_at(&app, &rows, None, ColorMode::Mono, None, w, &t);
                for (i, id) in ids.iter().enumerate() {
                    let visible = id.strip_prefix("node-").unwrap();
                    assert!(lines[2 * i + 1].contains(visible), "{lang} {w}: {lines:?}");
                    for key in [
                        "tui-stop-confirm",
                        "tui-forget-confirm",
                        "tui-resume-confirm",
                        "tui-again-confirm",
                    ] {
                        let label = decision_label(
                            &s,
                            id,
                            matches!(key, "tui-resume-confirm" | "tui-again-confirm"),
                        );
                        assert!(label.contains(id) && label.contains(&s.nodes[i].display_name));
                        let question = t(key, &[("agent", Arg::Str(label))]);
                        assert!(dialog_fits(area, &[question]));
                    }
                }
            }
        }
        s.agents.pop();
        assert_eq!(decision_label(&s, ids[0], false), agent_label(&s, ids[0]));
        assert_eq!(decision_label(&s, ids[0], true), "agent-1");
    }

    #[test]
    fn narrow_picker_keeps_both_ends_of_names_and_the_cancel_key() {
        use crate::picker::{frame, Picker};
        use agora_protocol::v1::{DirectoryEntries, DirectoryEntry};
        for lang in ["en", "tr"] {
            let catalog = in_words(lang);
            let t = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
            for cols in [60, 80] {
                for stem in ["workstation-", "東京機械", "محطة الاختبار"] {
                    let long = stem.repeat(12);
                    let folder = DirectoryEntries {
                        path: format!("/srv/{long}/here"),
                        entries: ["east", "west"]
                            .map(|end| DirectoryEntry {
                                name: format!("/src/{long}/{end}"),
                                ..Default::default()
                            })
                            .into(),
                        ..Default::default()
                    };
                    for projects in [true, false] {
                        let picker = Picker {
                            machine: &format!("{long}-42"),
                            folder: &folder,
                            selected: 0,
                            notice: "",
                            projects,
                            color: true,
                            cols,
                            rows: 24,
                        };
                        let mut vt = AlacrittyTerminal::new(Size { cols, rows: 24 });
                        vt.feed(frame(&picker, &t).as_bytes());
                        assert!(vt.line(0).contains("-42"), "{}", vt.line(0));
                        if !projects {
                            assert!(vt.line(1).ends_with("/here"), "{}", vt.line(1));
                            assert!(vt.line(23).contains(if lang == "en" {
                                "Space"
                            } else {
                                "Boşluk"
                            }));
                        }
                        for (row, end) in [(3, "/east"), (4, "/west")] {
                            let line = vt.line(row);
                            assert!(line.contains("/src/") && line.ends_with(end), "{line}");
                        }
                        let keys = vt.line(23);
                        for key in ["Enter", "m ", "Esc"] {
                            assert!(keys.contains(key), "{keys}");
                        }
                        assert!(!keys.contains('…'), "{keys}");
                    }
                }
            }
        }
    }

    #[test]
    fn interrupted_rows_show_only_available_keys_in_a_narrow_tree() {
        use crate::split::app_rows_with_signs;
        use agora_protocol::v1::{AgentSnapshot, Snapshot};
        let mut s = Snapshot::default();
        for (i, (resumable, still_running)) in [(true, false), (false, false), (true, true)]
            .into_iter()
            .enumerate()
        {
            s.agents.push(AgentSnapshot {
                agent_id: format!("mac/agent-{i}"),
                interrupted: true,
                resumable,
                still_running,
                ..Default::default()
            });
        }
        let signs = crate::client::SessionSigns::from_reports(&s, &Default::default());
        for lang in ["en", "tr"] {
            let catalog = in_words(lang);
            let t = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
            for viewer in [false, true] {
                let rows = app_rows_with_signs(&s, 0, &t, &signs, viewer);
                let mut app = App {
                    viewer,
                    ..Default::default()
                };
                app.settle_selection(&rows);
                for width in [60, 80] {
                    let lines = draw_at(&app, &rows, None, ColorMode::Mono, None, width, &t);
                    for (i, line) in lines[..3].iter().enumerate() {
                        let tree = line.split('│').next().unwrap();
                        assert_eq!(tree.contains("u/U"), !viewer && i == 0, "{tree}");
                        assert_eq!(tree.trim_end().ends_with('U'), !viewer && i < 2, "{tree}");
                    }
                }
            }
        }
    }

    #[test]
    fn stopped_rows_keep_the_machine_and_agent_numbers_before_the_keys() {
        use agora_protocol::v1::{AgentSnapshot, NodeSnapshot, Snapshot};
        for machines in [&[1, 67][..], &[1][..]] {
            let mut s = Snapshot::default();
            for n in machines {
                let node = format!("node-{n}");
                s.nodes.push(NodeSnapshot {
                    node_id: node.clone(),
                    online: true,
                    ..Default::default()
                });
                for number in [1, 2, 8, 12] {
                    s.agents.push(AgentSnapshot {
                        node_id: node.clone(),
                        agent_id: format!("{node}/agent-{number}"),
                        kind: "codex".into(),
                        interrupted: true,
                        resumable: true,
                        ..Default::default()
                    });
                }
            }
            for (lang, state) in [("en", "stopped u/U"), ("tr", "durdu u/U")] {
                let catalog = in_words(lang);
                let t = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
                let rows = crate::split::app_rows(&s, 0, &t);
                let mut app = App::default();
                app.settle_selection(&rows);
                for width in [60, 80] {
                    let lines = draw_at(&app, &rows, None, ColorMode::Mono, None, width, &t);
                    for (r, line) in rows.iter().zip(lines).filter(|(r, _)| !r.header) {
                        let tree = line.split('│').next().unwrap();
                        let id = r.id.strip_prefix("node-").unwrap();
                        if machines.len() == 2 {
                            assert!(tree.contains(id), "{id}: {tree}");
                        } else if matches!(id, "1/agent-1" | "1/agent-8") {
                            assert!(tree.contains(&id[2..]), "{id}: {tree}");
                        }
                        assert!(tree.contains(state), "{tree}");
                    }
                }
            }
        }
    }

    fn rows() -> Vec<Row> {
        ["claude", "codex", "shell"]
            .iter()
            .enumerate()
            .map(|(i, name)| Row {
                id: format!("mac/agent-{}", i + 1),
                label: (*name).to_string(),
                state: if i == 2 {
                    "needs you".into()
                } else {
                    "idle".into()
                },
                needs_you: i == 2,
                terminal: true,
                header: false,
                group: false,
                request: false,
                request_always: false,
                approval: String::new(),
                running: true,
            })
            .collect()
    }

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        width: 120,
        height: 30,
    };

    fn cx(rows: &[Row]) -> Ctx<'_> {
        Ctx {
            rows,
            area: AREA,
            modes: Modes::default(),
            prog: ProgramModes::default(),
            covered: false,
            t: &text,
        }
    }

    fn key(app: &mut App, rows: &[Row], k: Key) -> Vec<Action> {
        app.handle(Event::Key(k), &cx(rows))
    }

    fn click(app: &mut App, rows: &[Row], kind: MouseKind, col: u16, row: u16) -> Vec<Action> {
        app.handle(
            Event::Mouse(Mouse {
                kind,
                col,
                row,
                ..Default::default()
            }),
            &cx(rows),
        )
    }

    fn draw(
        app: &App,
        rows: &[Row],
        term: Option<&dyn Terminal>,
        colors: ColorMode,
    ) -> Vec<String> {
        draw_with(app, rows, term, colors, None)
    }

    /// [`draw`] with what the active tab's agent is doing now (ADR-0161).
    fn draw_with(
        app: &App,
        rows: &[Row],
        term: Option<&dyn Terminal>,
        colors: ColorMode,
        activity: Option<&str>,
    ) -> Vec<String> {
        draw_at(app, rows, term, colors, activity, AREA.width, &text)
    }

    fn draw_at(
        app: &App,
        rows: &[Row],
        term: Option<&dyn Terminal>,
        colors: ColorMode,
        activity: Option<&str>,
        width: u16,
        t: Text<'_>,
    ) -> Vec<String> {
        let mut tui = Tui::new(TestBackend::new(width, AREA.height)).unwrap();
        let details = vec!["Machine: mac".to_string()];
        tui.draw(|f| {
            app.draw(
                f,
                &Screen {
                    rows,
                    terminal: term,
                    details: &details,
                    notice: "",
                    panels: None,
                    no_screen: None,
                    conversation: None,
                    dialog: None,
                    note: None,
                    tiles: &[],
                    frame: None,
                    projects: None,
                    activity,
                    colors,
                    t,
                },
            );
        })
        .unwrap();
        let buf = tui.backend().buffer().clone();
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn t18989_paused_picture_keeps_the_request_and_its_clock_at_eighty_columns() {
        let rows = rows();
        let app = App {
            tabs: vec![rows[0].id.clone()],
            focus: Focus::Terminal,
            ..Default::default()
        };
        let mut term = AlacrittyTerminal::new(Size { cols: 40, rows: 8 });
        term.feed(b"last output");
        let mut tui = Tui::new(TestBackend::new(80, 24)).unwrap();
        for lang in ["en", "tr"] {
            let catalog = in_words(lang);
            let say = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
            let lines = [
                say("tui-attention", &[]),
                "agent-1".into(),
                String::new(),
                say("tui-request-confirm-deny", &[]),
            ];
            let area = Rect::new(0, 0, 80, 24);
            let (r, _) = dialog_layout(area, &lines);
            let mark = PausedView::for_box(area, &lines, &say).unwrap();
            assert!(PausedView::for_box(Rect::new(0, 0, 12, 4), &lines, &say).is_none());
            tui.draw(|f| {
                app.draw_timed(
                    f,
                    &Screen {
                        rows: &rows,
                        terminal: Some(&term),
                        details: &[],
                        notice: "",
                        panels: None,
                        no_screen: None,
                        conversation: None,
                        dialog: Some(&lines),
                        note: None,
                        tiles: &[],
                        frame: None,
                        projects: None,
                        activity: None,
                        colors: ColorMode::Mono,
                        t: &say,
                    },
                    None,
                    1000,
                    61_000,
                );
                mark.paint(f);
            })
            .unwrap();
            let buf = tui.backend().buffer();
            let row = |y: u16| (0..80).map(|x| buf[(x, y)].symbol()).collect::<String>();
            assert!(row(r.y).contains("60"));
            assert!(row(r.bottom() - 1).contains(&say("tui-view-paused", &[])));
            assert!(row(r.bottom() - 2).contains(&lines[3]));
            assert!(row(r.y + 2).contains("agent-1"));
            assert!((0..24).any(|y| row(y).contains("last output")));
        }
    }

    #[test]
    fn t18983_dialog_does_not_report_a_terminal_or_chat_as_opening() {
        let mut rows = rows();
        let app = App {
            tabs: vec![rows[0].id.clone()],
            focus: Focus::Terminal,
            ..Default::default()
        };
        let mut tui = Tui::new(TestBackend::new(80, 24)).unwrap();
        let lines = ["question".to_owned()];
        for (terminal, box_open, reason, expected) in [
            (true, false, None, "tui-app-no-screen"),
            (true, true, None, ""),
            (false, true, None, ""),
            (true, true, Some("offline"), "offline"),
            (true, false, None, "tui-app-no-screen"),
        ] {
            rows[0].terminal = terminal;
            tui.draw(|f| {
                app.draw(
                    f,
                    &Screen {
                        rows: &rows,
                        terminal: None,
                        details: &[],
                        notice: "",
                        panels: None,
                        no_screen: reason,
                        conversation: None,
                        dialog: box_open.then_some(lines.as_slice()),
                        note: None,
                        tiles: &[],
                        frame: None,
                        projects: None,
                        activity: None,
                        colors: ColorMode::Mono,
                        t: &text,
                    },
                )
            })
            .unwrap();
            let buf = tui.backend().buffer();
            let r = app.areas(buf.area).terminal;
            let top = (r.x..r.right())
                .map(|x| buf[(x, r.y)].symbol())
                .collect::<String>();
            assert_eq!(top.trim(), expected);
        }
    }

    #[test]
    fn t18951_start_footer_names_each_answer_once_at_eighty_columns() {
        use agora_protocol::v1::{ApprovalSnapshot, Snapshot};
        let mut rows = rows();
        rows[2].request = true;
        rows[2].approval = "a".into();
        let app = App {
            tabs: vec![rows[2].id.clone()],
            focus: Focus::Terminal,
            ..Default::default()
        };
        let snapshot = Snapshot {
            approvals: vec![ApprovalSnapshot {
                approval_id: "a".into(),
                agent_id: rows[2].id.clone(),
                action: "agent.start".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        for lang in ["en", "tr"] {
            let catalog = in_words(lang);
            let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
            let mut tui = Tui::new(TestBackend::new(80, 24)).unwrap();
            for notice in [
                String::new(),
                text("tui-tab-answer-read-first", &[]),
                text("tui-tab-answer", &[]),
            ] {
                tui.draw(|f| {
                    app.draw_timed(
                        f,
                        &Screen {
                            rows: &rows,
                            terminal: None,
                            details: &[],
                            notice: &notice,
                            panels: None,
                            no_screen: None,
                            conversation: None,
                            dialog: None,
                            note: None,
                            tiles: &[],
                            frame: None,
                            projects: None,
                            activity: None,
                            colors: ColorMode::Mono,
                            t: &text,
                        },
                        Some(&snapshot),
                        0,
                        0,
                    );
                })
                .unwrap();
                let buf = tui.backend().buffer();
                let line = (0..80).map(|x| buf[(x, 23)].symbol()).collect::<String>();
                assert!(line.contains(notice.as_str()), "{line}");
                for key in ["Alt+Y", "Alt+N"] {
                    assert_eq!(line.matches(key).count(), 1, "{line}");
                }
                if notice.is_empty() {
                    assert!(
                        line.contains(if lang == "tr" { "oku" } else { "read" }),
                        "{line}"
                    );
                }
            }
        }
    }

    #[test]
    fn t18923_the_tree_and_dialog_clock_fit_at_eighty_columns() {
        use agora_protocol::v1::{ApprovalSnapshot, Snapshot};
        let catalog = in_words("tr");
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
        let mut rows = rows();
        rows[2].request = true;
        rows[2].approval = "a".into();
        rows[2].state = "Idle".into();
        let snapshot = Snapshot {
            approvals: vec![ApprovalSnapshot {
                approval_id: "a".into(),
                expires_at_ms: 59_001,
                ..Default::default()
            }],
            ..Default::default()
        };
        let app = App::default();
        let mut tui = Tui::new(TestBackend::new(80, 24)).unwrap();
        let lines = [
            text("tui-attention", &[]),
            String::new(),
            text("tui-look-again", &[]),
        ];
        for (in_box, now) in [(false, 1000), (true, 1000), (true, 59_001)] {
            let mut tick = 0;
            tui.draw(|f| {
                tick = app.draw_timed(
                    f,
                    &Screen {
                        rows: &rows,
                        terminal: None,
                        details: &[],
                        notice: "",
                        panels: None,
                        no_screen: None,
                        conversation: None,
                        dialog: in_box.then_some(lines.as_slice()),
                        note: None,
                        tiles: &[],
                        frame: None,
                        projects: None,
                        activity: None,
                        colors: ColorMode::Mono,
                        t: &text,
                    },
                    Some(&snapshot),
                    now,
                    if in_box { 59_001 } else { 0 },
                );
            })
            .unwrap();
            let buf = tui.backend().buffer();
            let screen = (0..24)
                .map(|y| (0..80).map(|x| buf[(x, y)].symbol()).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n");
            let active = now < 59_001;
            assert_eq!(
                screen.matches("59 sn kaldı").count(),
                if active { 1 + usize::from(in_box) } else { 0 },
                "{screen}"
            );
            if active {
                let row = screen.lines().find(|line| line.contains("shell")).unwrap();
                assert!(
                    row.contains('!') && row.contains("59 sn kaldı") && !row.contains("Idle"),
                    "{screen}"
                );
            }
            assert_eq!(tick, if active { 2_000 } else { u64::MAX });
            if !in_box {
                assert!(screen.contains("shell"), "{screen}");
            }
        }
    }

    #[test]
    fn the_palette_fits_the_bell_command_or_marks_the_cut_in_both_languages() {
        let rows = rows();
        for (locale, query) in [("en", "bell"), ("tr", "zil")] {
            let catalog = in_words(locale);
            let translate = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
            let bell = translate("tui-app-cmd-bell-off", &[]);
            let ctx = Ctx {
                t: &translate,
                ..cx(&rows)
            };
            for (width, left, room) in [(60, 2, 52), (80, 2, 72), (120, 20, 76)] {
                let mut app = App::default();
                let render =
                    |app: &App| draw_at(app, &rows, None, ColorMode::Mono, None, width, &translate);
                app.handle(Event::Key(Key::Ctrl('k')), &ctx);
                assert_eq!(render(&app)[1].chars().nth(left), Some('┌'));
                for c in query.chars() {
                    app.handle(Event::Key(Key::Char(c)), &ctx);
                }
                let lines = render(&app);
                assert_eq!(lines[1].chars().nth(left), Some('┌'));
                let expected = fit_width(&bell, room);
                assert!(
                    lines[3].contains(&expected),
                    "{locale} {width}: {}",
                    lines[3]
                );
            }
        }
    }

    #[test]
    fn the_turkish_task_shortcut_names_tasks_in_the_menu_and_the_footer() {
        let rows = rows();
        let catalog = in_words("tr");
        let translate = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
        let mut app = App::default();
        let render = |app: &App| draw_at(app, &rows, None, ColorMode::Mono, None, 320, &translate);
        assert!(render(&app).last().unwrap().contains("b görevler"));
        key(&mut app, &rows, Key::Ctrl('k'));
        assert!(render(&app)
            .iter()
            .any(|line| line.contains("proje görevlerini aç (b)")));
    }

    #[test]
    fn the_layout_replacement_warning_fits_eighty_columns_in_both_languages() {
        let rows = rows();
        let app = App {
            palette: Some(Palette {
                naming: true,
                ..Palette::default()
            }),
            ..App::default()
        };
        for locale in ["en", "tr"] {
            let catalog = in_words(locale);
            let translate = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
            let lines = draw_at(&app, &rows, None, ColorMode::Mono, None, 80, &translate);
            assert!(
                lines[3].contains(&translate("tui-layout-name-hint", &[])),
                "{}",
                lines[3]
            );
        }
    }

    #[test]
    fn the_window_is_tree_terminal_and_inspector_with_a_footer() {
        let a = App::default().areas(AREA);
        assert_eq!((a.tree.x, a.tree.width), (0, 28));
        assert_eq!(a.tree_divider, Some(28));
        assert_eq!((a.tabs.x, a.tabs.y, a.tabs.height), (29, 0, 1));
        assert_eq!(
            (
                a.terminal.x,
                a.terminal.y,
                a.terminal.width,
                a.terminal.height
            ),
            (29, 1, 60, 28)
        );
        // The inspector gives up two of its 32 columns so the terminal keeps ROOMY_MIDDLE.
        assert_eq!(a.inspector_divider, Some(89));
        assert_eq!((a.inspector.x, a.inspector.width), (90, 30));
        assert_eq!((a.footer.y, a.footer.height), (29, 1));
        // Every column is used exactly once.
        assert_eq!(
            a.tree.width + 1 + a.terminal.width + 1 + a.inspector.width,
            AREA.width
        );
    }

    #[test]
    fn the_inspector_shows_itself_only_beside_a_usable_terminal_and_i_forces_it() {
        let rows = rows();
        let mut app = App::default();
        let narrow = Rect { width: 100, ..AREA };
        // 100 columns: tree 28, terminal 71, no inspector (it would leave the terminal 38).
        let a = app.areas(narrow);
        assert_eq!((a.terminal.width, a.inspector.width), (71, 0));
        // i shows it anyway, then hides it; Tab reaches it only while it is in view.
        let at100 = Ctx {
            area: narrow,
            ..cx(&rows)
        };
        app.handle(Event::Key(Key::Char('i')), &at100);
        assert_eq!(app.inspector, Panel::Shown);
        let a = app.areas(narrow);
        assert!(a.inspector.width >= MIN_INSPECTOR, "{a:?}");
        assert!(a.terminal.width >= MIN_MIDDLE);
        app.handle(Event::Key(Key::Tab), &at100);
        assert_eq!(app.focus, Focus::Inspector);
        app.handle(Event::Key(Key::Char('i')), &at100);
        assert_eq!(app.inspector, Panel::Hidden);
        assert_eq!(
            app.focus,
            Focus::Tree,
            "the hidden inspector gives the keyboard back"
        );
        assert_eq!(app.areas(AREA).inspector.width, 0, "hidden at any width");
        // A window narrowed under the focused inspector gives the keyboard back to the tree.
        let mut app = App::default();
        app.handle(Event::Key(Key::Tab), &cx(&rows));
        assert_eq!(app.focus, Focus::Inspector);
        app.handle(
            Event::Resize {
                cols: 100,
                rows: 30,
            },
            &cx(&rows),
        );
        assert_eq!(app.focus, Focus::Tree);
    }

    #[test]
    fn the_footer_shows_whole_keys_and_the_mouse_when_there_is_room() {
        let keys = "Ctrl K commands · Enter open · s start · q quit";
        assert_eq!(
            footer_fit(200, "Started.  ", keys, "mouse on", "mouse on"),
            (keys.to_string(), Some(" · mouse on".to_string()))
        );
        // Narrow: the keys that fit whole, never a cut word; the mouse state waits for room.
        let (shown, mouse) = footer_fit(40, "Started.  ", keys, "mouse on", "mouse on");
        assert_eq!(shown, "Ctrl K commands · Enter open");
        assert_eq!(mouse, None);
        let (shown, _) = footer_fit(12, "", keys, "mouse on", "mouse on");
        assert_eq!(shown, "");
    }

    #[test]
    fn a_narrow_window_drops_the_inspector_then_narrows_the_tree() {
        let app = App::default();
        let a = app.areas(Rect { width: 60, ..AREA });
        assert_eq!(a.inspector.width, 0);
        assert_eq!(a.inspector_divider, None);
        assert_eq!(a.tree.width + 1 + a.terminal.width, 60);
        let a = app.areas(Rect { width: 30, ..AREA });
        assert_eq!(a.terminal.width, 20, "the terminal keeps its minimum");
        assert_eq!(a.tree.width + 1 + a.terminal.width, 30);
        let a = app.areas(Rect {
            width: 10,
            height: 1,
            ..AREA
        });
        assert_eq!(
            (a.terminal.width, a.terminal.height, a.footer.height),
            (10, 0, 1)
        );
    }

    #[test]
    fn enter_opens_a_tab_and_gives_the_keyboard_to_the_agent() {
        let rows = rows();
        let mut app = App::default();
        assert_eq!(key(&mut app, &rows, Key::Down), vec![]);
        let acts = key(&mut app, &rows, Key::Enter);
        assert_eq!(
            acts,
            vec![
                Action::Open("mac/agent-2".into()),
                Action::PaneSize { cols: 60, rows: 28 }
            ]
        );
        assert_eq!(app.focus, Focus::Terminal);
        // Typing goes to the agent, byte for byte, including the keys the shell would otherwise use.
        assert_eq!(
            key(&mut app, &rows, Key::Char('q')),
            vec![Action::Input(b"q".to_vec())]
        );
        assert_eq!(
            key(&mut app, &rows, Key::Ctrl('k')),
            vec![Action::Input(vec![0x0b])]
        );
        assert_eq!(
            key(&mut app, &rows, Key::Ctrl('c')),
            vec![Action::Input(vec![0x03])]
        );
        assert_eq!(
            key(&mut app, &rows, Key::Up),
            vec![Action::Input(b"\x1b[A".to_vec())]
        );
        // Ctrl-] leaves it, and so does F12 (for layouts where `]` needs AltGr); other function keys reach the agent.
        assert_eq!(key(&mut app, &rows, Key::Ctrl(']')), vec![]);
        assert_eq!(app.focus, Focus::Tree);
        key(&mut app, &rows, Key::Enter);
        assert_eq!(
            key(&mut app, &rows, Key::F(2)),
            vec![Action::Input(b"\x1bOQ".to_vec())]
        );
        assert_eq!(
            key(&mut app, &rows, Key::F(5)),
            vec![Action::Input(b"\x1b[15~".to_vec())]
        );
        assert_eq!(key(&mut app, &rows, Key::F(12)), vec![]);
        assert_eq!(app.focus, Focus::Tree);
        // Opening it again brings the same tab to the front without a second subscription.
        assert_eq!(key(&mut app, &rows, Key::Enter), vec![]);
        assert_eq!(app.tabs, vec!["mac/agent-2".to_string()]);
    }

    #[test]
    fn arrows_follow_the_agents_cursor_mode_and_paste_is_bracketed_only_when_asked() {
        let app_cursor = Modes {
            application_cursor: true,
            ..Modes::default()
        };
        assert_eq!(key_bytes(&Key::Up, app_cursor), Some(b"\x1bOA".to_vec()));
        assert_eq!(
            key_bytes(&Key::Left, Modes::default()),
            Some(b"\x1b[D".to_vec())
        );
        assert_eq!(
            key_bytes(&Key::Alt('x'), Modes::default()),
            Some(b"\x1bx".to_vec())
        );
        assert_eq!(key_bytes(&Key::Ctrl('é'), Modes::default()), None);
        assert_eq!(paste_bytes("a\nb", false), b"a\nb".to_vec());
        // A paste that carries the end marker cannot close the bracket and have the rest typed as keys: no escape is left in it.
        assert_eq!(
            paste_bytes("x\x1b[201~rm -rf ~\r", true),
            b"\x1b[200~x[201~rm -rf ~\r\x1b[201~".to_vec()
        );
    }

    #[test]
    fn alt_numbers_pick_tabs_and_w_closes_one() {
        let rows = rows();
        let mut app = App::default();
        for _ in 0..3 {
            key(&mut app, &rows, Key::Enter);
            key(&mut app, &rows, Key::Ctrl(']'));
            key(&mut app, &rows, Key::Down);
        }
        assert_eq!(app.tabs.len(), 3);
        assert_eq!(app.active, 2);
        key(&mut app, &rows, Key::Alt('1'));
        assert_eq!(app.active_agent(), Some("mac/agent-1"));
        key(&mut app, &rows, Key::Alt('9'));
        assert_eq!(app.active, 0, "a tab that does not exist changes nothing");
        assert_eq!(
            key(&mut app, &rows, Key::Char('w')),
            vec![Action::Close("mac/agent-1".into())]
        );
        assert_eq!(app.active_agent(), Some("mac/agent-2"));
    }

    #[test]
    fn n_goes_to_the_next_agent_that_needs_you() {
        let rows = rows();
        let mut app = App::default();
        let acts = key(&mut app, &rows, Key::Char('N'));
        assert_eq!(app.selected, 2);
        assert_eq!(acts[0], Action::Open("mac/agent-3".into()));
        assert_eq!(app.focus, Focus::Terminal);
        // Nobody else needs the user: from the agent that does, N stays on it.
        key(&mut app, &rows, Key::Ctrl(']'));
        key(&mut app, &rows, Key::Char('N'));
        assert_eq!(app.selected, 2);
        // A lowercase n is the caller's command, not "next".
        key(&mut app, &rows, Key::Ctrl(']'));
        assert_eq!(
            key(&mut app, &rows, Key::Char('n')),
            vec![Action::Command('n')]
        );
    }

    #[test]
    fn tab_moves_the_keyboard_between_the_parts_that_are_shown() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Tab);
        assert_eq!(
            app.focus,
            Focus::Inspector,
            "no tab is open: the terminal is skipped"
        );
        key(&mut app, &rows, Key::Esc);
        assert_eq!(app.focus, Focus::Tree);
        key(&mut app, &rows, Key::Char('i'));
        key(&mut app, &rows, Key::Tab);
        assert_eq!(app.focus, Focus::Tree, "the inspector is hidden");
    }

    #[test]
    fn the_palette_filters_runs_and_closes() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Ctrl('k'));
        assert!(app.palette.is_some());
        for c in "open codex".chars() {
            key(&mut app, &rows, Key::Char(c));
        }
        assert_eq!(app.commands(&cx(&rows)).len(), 1);
        let acts = key(&mut app, &rows, Key::Enter);
        assert_eq!(acts[0], Action::Open("mac/agent-2".into()));
        assert!(app.palette.is_none());
        assert_eq!(app.selected, 1);
        // Esc closes it without doing anything; keys typed in it never reach the tree.
        key(&mut app, &rows, Key::Ctrl(']'));
        key(&mut app, &rows, Key::Ctrl('k'));
        assert_eq!(key(&mut app, &rows, Key::Char('q')), vec![]);
        key(&mut app, &rows, Key::Esc);
        assert!(app.palette.is_none());
        assert_eq!(app.selected, 1);
    }

    /// t-19128 N1: allow and deny are offered only while a request waits.
    #[test]
    fn the_palette_offers_allow_and_deny_only_while_a_request_waits() {
        let answers = |rows: &[Row]| -> Vec<String> {
            App::default()
                .commands(&cx(rows))
                .into_iter()
                .map(|(_, label)| label)
                .filter(|l| l == "tui-app-cmd-allow" || l == "tui-app-cmd-deny")
                .collect()
        };
        let calm = rows();
        assert_eq!(answers(&calm), Vec::<String>::new());
        let mut waiting = rows();
        waiting[2].request = true;
        assert_eq!(answers(&waiting), ["tui-app-cmd-allow", "tui-app-cmd-deny"]);
    }

    /// t-19128 N6: at the start the open tab's agent is selected, so the inspector describes the conversation in front.
    #[test]
    fn the_open_tabs_agent_is_selected_at_the_start() {
        let rows = rows();
        let mut app = App {
            tabs: vec!["mac/agent-2".into()],
            ..App::default()
        };
        // Without it the first row is chosen, beside agent-2's conversation.
        assert_eq!(app.clone().settle_selection(&rows), Some("mac/agent-1"));
        assert_eq!(app.select_open(&rows), Some("mac/agent-2"));
        assert_eq!(app.selected, 1);
        // No tab open, or its agent gone: nothing changes.
        let mut none = App::default();
        assert_eq!(none.select_open(&rows), None);
        let mut gone = App {
            tabs: vec!["mac/agent-9".into()],
            ..App::default()
        };
        assert_eq!(gone.select_open(&rows), None);
        assert_eq!(gone.selected, 0);
    }

    /// t-19128 N4: Ctrl-U empties the palette's filter; PageDown and PageUp move a page of the list.
    #[test]
    fn the_palette_takes_ctrl_u_and_the_page_keys() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Ctrl('k'));
        for c in "zzz".chars() {
            key(&mut app, &rows, Key::Char(c));
        }
        assert!(app.commands(&cx(&rows)).is_empty());
        key(&mut app, &rows, Key::Ctrl('u'));
        assert_eq!(app.palette.as_ref().map(|p| p.query.as_str()), Some(""));
        let count = app.commands(&cx(&rows)).len();
        let page = usize::from(AREA.height - 6);
        assert!(count > page, "{count}");
        key(&mut app, &rows, Key::PageDown);
        assert_eq!(app.palette.as_ref().map(|p| p.selected), Some(page));
        key(&mut app, &rows, Key::PageDown);
        assert_eq!(
            app.palette.as_ref().map(|p| p.selected),
            Some((2 * page).min(count - 1))
        );
        key(&mut app, &rows, Key::PageUp);
        key(&mut app, &rows, Key::PageUp);
        assert_eq!(app.palette.as_ref().map(|p| p.selected), Some(0));
        // The palette still has the keyboard: nothing reached the tree.
        assert!(app.palette.is_some());
    }

    #[test]
    fn the_palette_also_runs_the_letters() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Ctrl('k'));
        // The test's words are the message ids: "tui-app-cmd-stop".
        for c in "cmd-stop".chars() {
            key(&mut app, &rows, Key::Char(c));
        }
        assert_eq!(app.commands(&cx(&rows)).len(), 1);
        assert_eq!(key(&mut app, &rows, Key::Enter), vec![Action::Command('x')]);
        assert!(app.palette.is_none());
    }

    /// ADR-0068 decision 6: a keybindings file moves a command's keys in the shell; the key it took no longer does what it did, a
    /// chord waits for its second key, and a key the client keeps for answering is left out.
    #[test]
    fn a_keybindings_file_moves_keys_in_the_shell() {
        let rows = rows();
        let file = crate::keys::file::read(
            r#"{"version":1,"bindings":[
                {"command":"agent.stop","keys":["ctrl+s"]},
                {"command":"palette.open","keys":["ctrl+p","alt+p"]},
                {"command":"layout.preset-2x2","keys":["ctrl+g 4"]},
                {"command":"app.quit","keys":["y"]}
            ]}"#,
        )
        .unwrap();
        let mut app = App {
            keys: crate::keys::Keymap::new(&file),
            ..App::default()
        };
        assert_eq!(
            key(&mut app, &rows, Key::Ctrl('s')),
            vec![Action::Command('x')]
        );
        assert_eq!(key(&mut app, &rows, Key::Char('x')), vec![]);
        // `y` stays the answer: the file's binding of it is left out (and said, `keys::notes`).
        assert_eq!(
            key(&mut app, &rows, Key::Char('y')),
            vec![Action::Command('y')]
        );
        assert_eq!(key(&mut app, &rows, Key::Char('q')), vec![]);
        assert_eq!(crate::keys::notes(&app.keys, &text).len(), 1);
        key(&mut app, &rows, Key::Ctrl('k'));
        assert!(
            app.palette.is_none(),
            "Ctrl+K was the palette's default, moved to Ctrl+P"
        );
        key(&mut app, &rows, Key::Ctrl('p'));
        assert!(app.palette.is_some());
        key(&mut app, &rows, Key::Esc);
        let t0 = std::time::Instant::now();
        app.handle_at(Event::Key(Key::Ctrl('g')), &cx(&rows), t0);
        assert!(app.tiled.is_none());
        app.handle_at(
            Event::Key(Key::Char('4')),
            &cx(&rows),
            t0 + std::time::Duration::from_millis(300),
        );
        assert!(app.tiled.is_some(), "the chord applied the 2 x 2 layout");
    }

    /// Inside an agent's tab only the Alt keys of commands that act anywhere are the window's; the palette's moved Alt key is the agent's
    /// again.
    #[test]
    fn inside_a_tab_a_moved_alt_key_is_the_agents() {
        let rows = rows();
        let file = crate::keys::file::read(
            r#"{"version":1,"bindings":[{"command":"palette.open","keys":["alt+p"]}]}"#,
        )
        .unwrap();
        let mut app = App {
            keys: crate::keys::Keymap::new(&file),
            ..App::default()
        };
        key(&mut app, &rows, Key::Enter);
        assert_eq!(app.focus, Focus::Terminal);
        let acts = key(&mut app, &rows, Key::Alt('k'));
        assert!(app.palette.is_none());
        assert!(
            acts.iter().any(|a| matches!(a, Action::Input(_))),
            "{acts:?}"
        );
        key(&mut app, &rows, Key::Alt('p'));
        assert!(app.palette.is_some());
    }

    /// #829: the grant key is in the command list (Ctrl-K) and runs as the letter `g`.
    #[test]
    fn the_palette_lists_the_grant_key() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Ctrl('k'));
        for c in "cmd-grant".chars() {
            key(&mut app, &rows, Key::Char(c));
        }
        assert_eq!(app.commands(&cx(&rows)).len(), 1);
        assert_eq!(key(&mut app, &rows, Key::Enter), vec![Action::Command('g')]);
    }

    #[test]
    fn m_releases_the_mouse_and_a_released_mouse_does_nothing() {
        let rows = rows();
        let mut app = App::default();
        assert_eq!(
            key(&mut app, &rows, Key::Char('m')),
            vec![Action::MouseCapture(false)]
        );
        assert_eq!(click(&mut app, &rows, MouseKind::Down, 2, 1), vec![]);
        assert_eq!(app.selected, 0);
        assert_eq!(
            key(&mut app, &rows, Key::Char('m')),
            vec![Action::MouseCapture(true)]
        );
        click(&mut app, &rows, MouseKind::Down, 2, 1);
        assert_eq!(app.selected, 1);
        // A second click on the selected row opens it.
        assert_eq!(
            click(&mut app, &rows, MouseKind::Down, 2, 1)[0],
            Action::Open("mac/agent-2".into())
        );
    }

    #[test]
    fn dragging_a_divider_resizes_and_reports_the_new_pane_size() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        click(&mut app, &rows, MouseKind::Down, 28, 5);
        let acts = click(&mut app, &rows, MouseKind::Drag, 40, 5);
        assert_eq!(app.tree_width, 40);
        // A wider tree narrows the inspector first: the terminal keeps its ROOMY_MIDDLE columns, so its size is not sent again.
        assert_eq!(acts, vec![]);
        assert_eq!(app.areas(AREA).terminal.width, ROOMY_MIDDLE);
        click(&mut app, &rows, MouseKind::Up, 40, 5);
        // The inspector's divider: a width the user drags is kept even if the terminal gets less.
        let x = app.areas(AREA).inspector_divider.unwrap();
        assert_eq!(app.areas(AREA).inspector.width, 18);
        click(&mut app, &rows, MouseKind::Down, x, 3);
        let acts = click(&mut app, &rows, MouseKind::Drag, x - 10, 3);
        assert_eq!(app.inspector_width, 28);
        assert_eq!(app.inspector, Panel::Shown);
        assert_eq!(acts, vec![Action::PaneSize { cols: 50, rows: 28 }]);
        click(&mut app, &rows, MouseKind::Up, x - 10, 3);
        // The tree cannot squeeze the terminal below its minimum.
        click(&mut app, &rows, MouseKind::Down, 40, 5);
        click(&mut app, &rows, MouseKind::Drag, 110, 5);
        let a = app.areas(AREA);
        assert_eq!(a.terminal.width, MIN_MIDDLE);
        click(&mut app, &rows, MouseKind::Up, 110, 5);
        assert_eq!(a.inspector.width, 0, "no room is left for the inspector");
    }

    #[test]
    fn dragging_inspector_divider_to_u16_max_does_not_overflow() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        let x = app.areas(AREA).inspector_divider.unwrap();
        click(&mut app, &rows, MouseKind::Down, x, 3);
        click(&mut app, &rows, MouseKind::Drag, u16::MAX, 3);
        assert_eq!(app.inspector_width, MIN_INSPECTOR);
    }

    #[test]
    fn the_wheel_scrolls_the_agents_screen_and_clicks_pick_tabs() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        key(&mut app, &rows, Key::Ctrl(']'));
        key(&mut app, &rows, Key::Down);
        key(&mut app, &rows, Key::Enter);
        assert_eq!(
            click(&mut app, &rows, MouseKind::ScrollUp, 50, 10),
            vec![Action::Scroll(-3)]
        );
        assert_eq!(
            click(&mut app, &rows, MouseKind::ScrollDown, 50, 10),
            vec![Action::Scroll(3)]
        );
        // The first tab, " 1 claude ", starts at the terminal's left edge.
        click(&mut app, &rows, MouseKind::Down, 31, 0);
        assert_eq!(app.active_agent(), Some("mac/agent-1"));
        assert_eq!(app.focus, Focus::Terminal);
    }

    #[test]
    fn a_resize_reports_the_new_pane_size_once() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        let acts = app.handle(
            Event::Resize {
                cols: 100,
                rows: 20,
            },
            &cx(&rows),
        );
        // 100 columns: no room for the inspector beside a usable terminal, so the terminal gets all but the tree.
        assert_eq!(acts, vec![Action::PaneSize { cols: 71, rows: 18 }]);
        let again = app.handle(
            Event::Resize {
                cols: 100,
                rows: 20,
            },
            &cx(&rows),
        );
        assert_eq!(again, vec![]);
    }

    #[test]
    fn the_frame_shows_tree_tabs_terminal_inspector_and_keys() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        let mut vt = AlacrittyTerminal::new(Size { cols: 58, rows: 28 });
        vt.feed(b"$ echo hi\r\nhi\r\n$ ");
        let lines = draw(&app, &rows, Some(&vt), ColorMode::Full);
        assert!(
            lines[0].starts_with("• claude                idle│"),
            "{lines:#?}"
        );
        assert!(
            lines[2].starts_with("! shell            needs you│"),
            "{lines:#?}"
        );
        assert!(lines[0].contains("│ 1 claude "), "{lines:#?}");
        assert!(lines[1].contains("│$ echo hi"), "{lines:#?}");
        assert!(lines[2].contains("│hi"), "{lines:#?}");
        assert!(lines[0].contains("│Machine: mac"), "{lines:#?}");
        assert!(
            lines[29].starts_with("tui-app-keys-terminal · tui-app-mouse-on"),
            "{lines:#?}"
        );
    }

    /// t-19446: before any hub has answered there are no rows: a tab kept from last time is not drawn as its raw id, and no click
    /// lands on it; with the rows it is back by name.
    #[test]
    fn a_kept_tab_is_not_drawn_as_its_raw_id_before_the_hub_answers() {
        let app = App {
            tabs: vec!["mac/agent-2".into()],
            ..App::default()
        };
        let lines = draw(&app, &[], None, ColorMode::Full);
        assert!(
            lines.iter().all(|l| !l.contains("mac/agent-2")),
            "{lines:#?}"
        );
        assert_eq!(tabs_width(&app.tabs, &[]), 0);
        let bar = Rect {
            x: 30,
            y: 0,
            width: 60,
            height: 1,
        };
        assert_eq!(
            (30..90).find_map(|col| tab_at(&app.tabs, &[], bar, col)),
            None
        );
        let rows = rows();
        let lines = draw(&app, &rows, None, ColorMode::Full);
        assert!(lines[0].contains(" 1 codex "), "{lines:#?}");
    }

    /// t-19128 N1: the list's footer offers "y / n answer" only while a request waits.
    #[test]
    fn the_footer_offers_an_answer_only_while_a_request_waits() {
        let calm = rows();
        let app = App::default();
        let lines = draw(&app, &calm, None, ColorMode::Full);
        assert!(
            lines[29].starts_with("tui-app-keys-tree-calm · "),
            "{lines:#?}"
        );
        let mut waiting = rows();
        waiting[2].request = true;
        let lines = draw(&app, &waiting, None, ColorMode::Full);
        assert!(lines[29].starts_with("tui-app-keys-tree · "), "{lines:#?}");
    }

    #[test]
    fn a_viewers_footer_shows_only_the_keys_that_read() {
        // ADR-0106: the hub said the person is a viewer.
        let rows = rows();
        let mut app = App {
            viewer: true,
            ..App::default()
        };
        let lines = draw(&app, &rows, None, ColorMode::Full);
        assert!(
            lines[29].starts_with("tui-app-keys-tree-viewer · "),
            "{lines:#?}"
        );
        key(&mut app, &rows, Key::Enter);
        let vt = AlacrittyTerminal::new(Size { cols: 58, rows: 28 });
        let lines = draw(&app, &rows, Some(&vt), ColorMode::Full);
        assert!(
            lines[29].starts_with("tui-app-keys-terminal-viewer · "),
            "{lines:#?}"
        );
    }

    #[test]
    fn the_palette_draws_over_the_window_with_its_cursor_in_the_query() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Ctrl('k'));
        key(&mut app, &rows, Key::Char('q'));
        let mut tui = Tui::new(TestBackend::new(AREA.width, AREA.height)).unwrap();
        tui.draw(|f| {
            app.draw(
                f,
                &Screen {
                    rows: &rows,
                    terminal: None,
                    details: &[],
                    notice: "",
                    panels: None,
                    no_screen: None,
                    conversation: None,
                    dialog: None,
                    note: None,
                    tiles: &[],
                    frame: None,
                    projects: None,
                    activity: None,
                    colors: ColorMode::Mono,
                    t: &text,
                },
            );
        })
        .unwrap();
        let buf = tui.backend().buffer().clone();
        let line = |y: u16| {
            (0..AREA.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        };
        assert!(line(1).contains("tui-app-palette-title"));
        assert!(line(2).contains("> q"));
        assert!(line(3).contains("tui-app-cmd-quit"));
        let cursor = tui.backend_mut().get_cursor_position().unwrap();
        assert_eq!((cursor.x, cursor.y), (24, 2));
    }

    #[test]
    fn the_typing_permission_command_fits_an_eighty_column_screen_in_both_languages() {
        let rows = rows();
        let mut displayed = Vec::new();
        for (locale, query, marker) in [("en", "typing", "hour"), ("tr", "yazmaya", "saat")] {
            let catalog = in_words(locale);
            let text =
                |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
            let mut app = App::default();
            key(&mut app, &rows, Key::Ctrl('k'));
            for c in query.chars() {
                key(&mut app, &rows, Key::Char(c));
            }
            let mut tui = Tui::new(TestBackend::new(80, 24)).unwrap();
            tui.draw(|f| {
                app.draw(
                    f,
                    &Screen {
                        rows: &rows,
                        terminal: None,
                        details: &[],
                        notice: "",
                        panels: None,
                        no_screen: None,
                        conversation: None,
                        dialog: None,
                        note: None,
                        tiles: &[],
                        frame: None,
                        projects: None,
                        activity: None,
                        colors: ColorMode::Mono,
                        t: &text,
                    },
                );
            })
            .unwrap();
            let buf = tui.backend().buffer();
            let line = (3..buf.area.height)
                .map(|y| (3..77).map(|x| buf[(x, y)].symbol()).collect::<String>())
                .find(|line| line.contains(marker))
                .unwrap_or_default();
            displayed.push(line.trim().to_owned());
        }
        assert_eq!(
            displayed,
            [
                "Allow typing for 1 hour if the machine refused (g)",
                "Makine reddettiyse 1 saat yazmaya izin ver (g)",
            ],
        );
    }

    #[test]
    fn dividers_are_a_fixed_grey_with_256_colours_and_dim_with_16() {
        let rows = rows();
        let app = App::default();
        for (colors, want) in [
            (ColorMode::Full, Style::default().fg(Color::Indexed(244))),
            (
                ColorMode::Ansi16,
                Style::default().add_modifier(Modifier::DIM),
            ),
            (ColorMode::Mono, Style::default()),
        ] {
            let mut tui = Tui::new(TestBackend::new(AREA.width, AREA.height)).unwrap();
            tui.draw(|f| {
                app.draw(
                    f,
                    &Screen {
                        rows: &rows,
                        terminal: None,
                        details: &[],
                        notice: "",
                        panels: None,
                        no_screen: None,
                        conversation: None,
                        dialog: None,
                        note: None,
                        tiles: &[],
                        frame: None,
                        projects: None,
                        activity: None,
                        colors,
                        t: &text,
                    },
                )
            })
            .unwrap();
            let cell = tui.backend().buffer()[(28, 5)].clone();
            assert_eq!(cell.symbol(), "│");
            assert_eq!(
                (cell.fg, cell.modifier),
                (want.fg.unwrap_or(Color::Reset), want.add_modifier),
                "{colors:?}"
            );
        }
    }

    #[test]
    fn nothing_open_says_how_to_open_and_monochrome_still_spells_states() {
        let rows = rows();
        let app = App::default();
        let lines = draw(&app, &rows, None, ColorMode::Mono);
        // The welcome, as the web's: what to do, the start key, who runs (the one that needs you first), the two keys.
        let all = lines.join("\n");
        for want in [
            "│tui-app-welcome-title",
            "│tui-app-no-agent",
            "│s  tui-app-welcome-start",
            "│Ctrl K  tui-app-welcome-search",
            "│N       tui-app-welcome-next",
        ] {
            assert!(all.contains(want), "{want}: {all}");
        }
        let running = lines
            .iter()
            .position(|l| l.contains("│tui-app-welcome-running"))
            .unwrap();
        assert!(lines[running + 1].contains("│! shell"), "{all}");
        assert!(lines[running + 1].contains("needs you│"), "{all}");
        assert!(lines[2].contains("needs you"));
        let empty = draw(&app, &[], None, ColorMode::Full);
        assert!(empty[0].starts_with("tui-app-tree-empty"));
    }

    /// t-979 F2a: "Running now" lists only agents that run; a finished or failed one stays in the tree but not there.
    #[test]
    fn running_now_lists_only_running_agents() {
        let mut rows = rows();
        rows[1].running = false;
        rows[1].state = "tui-state-failed".into();
        let app = App::default();
        let lines = draw(&app, &rows, None, ColorMode::Mono);
        let all = lines.join("\n");
        let running = lines
            .iter()
            .position(|l| l.contains("│tui-app-welcome-running"))
            .unwrap();
        // The one that needs you first, then the others that run.
        let listed = &lines[running + 1..running + 4];
        assert!(listed[0].contains("! shell"), "{all}");
        assert!(listed[1].contains("claude"), "{all}");
        assert!(
            !listed.iter().any(|l| l.contains("codex")),
            "a failed agent is not running now: {all}"
        );
        // Nothing running: the panel says so.
        for r in &mut rows {
            r.running = false;
        }
        let none = draw(&app, &rows, None, ColorMode::Mono).join("\n");
        assert!(none.contains("tui-app-welcome-none"), "{none}");
    }

    #[test]
    fn crossterm_events_become_the_shells_events() {
        use crossterm::event::{
            Event as E, KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers, MouseButton,
            MouseEvent, MouseEventKind,
        };
        let k = |code, modifiers| {
            E::Key(KeyEvent {
                code,
                modifiers,
                kind: KeyEventKind::Press,
                state: KeyEventState::NONE,
            })
        };
        // What a real terminal sends for Ctrl-] (0x1d) reaches crossterm as Ctrl+5.
        assert_eq!(
            event_from(&k(KeyCode::Char('5'), KeyModifiers::CONTROL)),
            Some(Event::Key(Key::Ctrl(']')))
        );
        // AltGr (Ctrl+Alt) makes text: `i` on Turkish Q, `]` on German.
        let altgr = KeyModifiers::CONTROL | KeyModifiers::ALT;
        assert_eq!(
            event_from(&k(KeyCode::Char('i'), altgr)),
            Some(Event::Key(Key::Char('i')))
        );
        assert_eq!(
            event_from(&k(KeyCode::Char(']'), altgr)),
            Some(Event::Key(Key::Char(']')))
        );
        assert_eq!(
            event_from(&k(KeyCode::F(12), KeyModifiers::NONE)),
            Some(Event::Key(Key::F(12)))
        );
        assert_eq!(
            event_from(&k(KeyCode::Char(']'), KeyModifiers::CONTROL)),
            Some(Event::Key(Key::Ctrl(']')))
        );
        assert_eq!(
            event_from(&k(KeyCode::Char('K'), KeyModifiers::CONTROL)),
            Some(Event::Key(Key::Ctrl('k')))
        );
        assert_eq!(
            event_from(&k(KeyCode::Char('3'), KeyModifiers::ALT)),
            Some(Event::Key(Key::Alt('3')))
        );
        assert_eq!(
            event_from(&k(KeyCode::Char('é'), KeyModifiers::NONE)),
            Some(Event::Key(Key::Char('é')))
        );
        let release = E::Key(KeyEvent {
            code: KeyCode::Char('a'),
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Release,
            state: KeyEventState::NONE,
        });
        assert_eq!(event_from(&release), None);
        let drag = E::Mouse(MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column: 4,
            row: 2,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(
            event_from(&drag),
            Some(Event::Mouse(Mouse {
                kind: MouseKind::Drag,
                col: 4,
                row: 2,
                ..Default::default()
            }))
        );
        let moved = E::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: 4,
            row: 2,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(event_from(&moved), None);
        assert_eq!(
            event_from(&E::Resize(80, 24)),
            Some(Event::Resize { cols: 80, rows: 24 })
        );
        assert_eq!(
            event_from(&E::Paste("x".into())),
            Some(Event::Paste("x".into()))
        );
    }

    #[test]
    fn a_long_palette_list_keeps_the_chosen_command_in_view() {
        let rows: Vec<Row> = (1..=20)
            .map(|i| Row {
                id: format!("mac/agent-{i}"),
                label: format!("agent{i}"),
                state: "idle".into(),
                needs_you: false,
                terminal: true,
                header: false,
                group: false,
                request: false,
                request_always: false,
                approval: String::new(),
                running: true,
            })
            .collect();
        let mut app = App::default();
        key(&mut app, &rows, Key::Ctrl('k'));
        for _ in 0..15 {
            key(&mut app, &rows, Key::Down);
        }
        let small = Rect { height: 10, ..AREA };
        let mut tui = Tui::new(TestBackend::new(small.width, small.height)).unwrap();
        tui.draw(|f| {
            app.draw(
                f,
                &Screen {
                    rows: &rows,
                    terminal: None,
                    details: &[],
                    notice: "",
                    panels: None,
                    no_screen: None,
                    conversation: None,
                    dialog: None,
                    note: None,
                    tiles: &[],
                    frame: None,
                    projects: None,
                    activity: None,
                    colors: ColorMode::Full,
                    t: &text,
                },
            )
        })
        .unwrap();
        let buf = tui.backend().buffer().clone();
        let screen: String = (0..small.height)
            .map(|y| {
                (0..small.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
                    + "\n"
            })
            .collect();
        assert!(screen.contains("name=agent16"), "{screen}");
        assert!(!screen.contains("name=agent1 "), "{screen}");
    }

    #[test]
    fn a_question_is_drawn_in_a_box_over_the_shell() {
        let rows = vec![Row {
            id: "mac/agent-1".into(),
            label: "agent1".into(),
            state: "idle".into(),
            needs_you: false,
            terminal: true,
            header: false,
            group: false,
            request: false,
            request_always: false,
            approval: String::new(),
            running: true,
        }];
        let app = App::default();
        let question = vec![
            "Start which agent on mac?".to_string(),
            String::new(),
            "1  Claude Code".to_string(),
            "2  Codex".to_string(),
        ];
        let mut tui = Tui::new(TestBackend::new(AREA.width, AREA.height)).unwrap();
        tui.draw(|f| {
            app.draw(
                f,
                &Screen {
                    rows: &rows,
                    terminal: None,
                    details: &[],
                    notice: "",
                    panels: None,
                    no_screen: None,
                    conversation: None,
                    dialog: Some(&question),
                    note: None,
                    tiles: &[],
                    frame: None,
                    projects: None,
                    activity: None,
                    colors: ColorMode::Full,
                    t: &text,
                },
            )
        })
        .unwrap();
        let buf = tui.backend().buffer().clone();
        let line = |y: u16| -> String {
            (0..AREA.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect()
        };
        let screen: Vec<String> = (0..AREA.height).map(line).collect();
        let all = screen.join("\n");
        // The shell stays in view around the box: its tree row is still there.
        assert!(all.contains("agent1"), "{all}");
        let (r, _) = dialog_layout(AREA, &question);
        assert!(screen[usize::from(r.y)].contains('┌'), "{all}");
        for (i, q) in question.iter().enumerate() {
            assert!(
                screen[usize::from(r.y) + 1 + i].contains(q.as_str()),
                "{all}"
            );
        }
        assert_eq!(r.height, 6);
        // In the middle of the screen.
        assert_eq!(r.x, (AREA.width - r.width) / 2);
        assert_eq!(r.y, (AREA.height - r.height) / 2);
    }

    #[test]
    fn a_long_question_wraps_inside_its_box() {
        let area = Rect::new(0, 0, 30, 20);
        let long = vec![
            "This machine has not been allowed to take orders from this terminal yet".to_string(),
        ];
        let (r, wrapped) = dialog_layout(area, &long);
        assert_eq!(r.width, 26);
        assert!(
            wrapped.iter().all(|l| Span::raw(l.as_str()).width() <= 22),
            "{wrapped:?}"
        );
        assert_eq!(wrapped.join(" "), long[0]);
        assert_eq!(usize::from(r.height), wrapped.len() + 2);
        // A word longer than the box is broken at its edge; a screen too low for the question cuts it.
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("", 4), [""]);
        let (low, _) = dialog_layout(Rect::new(0, 0, 30, 5), &long);
        assert_eq!(low.height, 3);
    }

    /// Review of #1242: in a box with a typed line the arrows type nothing; letters, Enter, Backspace and Esc are as in any box.
    #[test]
    fn arrows_type_nothing_into_a_typed_line() {
        let lines = vec!["Model".to_string()];
        for k in [Key::Up, Key::Down, Key::Left, Key::Right] {
            assert_eq!(text_dialog_key(&Event::Key(k.clone()), AREA, &lines), None);
            assert!(dialog_key(&Event::Key(k), AREA, &lines).is_some());
        }
        for (k, b) in [
            (Key::Char('k'), b'k'),
            (Key::Enter, b'\r'),
            (Key::Backspace, 0x7f),
            (Key::Esc, 0x1b),
        ] {
            assert_eq!(text_dialog_key(&Event::Key(k), AREA, &lines), Some(b));
        }
    }

    #[test]
    fn a_click_on_a_numbered_line_picks_it_and_a_click_outside_cancels() {
        let question = vec![
            "Start which agent on mac? Press its number, any other key cancels.".to_string(),
            String::new(),
            "1  Claude Code".to_string(),
            "2  Codex".to_string(),
        ];
        let area = Rect::new(0, 0, 40, 20);
        let (r, wrapped) = dialog_layout(area, &question);
        // The first line wraps; the numbered lines come after its rows and the empty line.
        let first_rows = wrapped.len() - 3;
        assert!(first_rows > 1, "{wrapped:?}");
        let click = |col: u16, row: u16| {
            dialog_key(
                &Event::Mouse(Mouse {
                    kind: MouseKind::Down,
                    col,
                    row,
                    ..Default::default()
                }),
                area,
                &question,
            )
        };
        let x = r.x + 3;
        let codex = r.y + 1 + u16::try_from(first_rows + 2).unwrap();
        assert_eq!(click(x, codex), Some(b'2'));
        assert_eq!(click(x, codex - 1), Some(b'1'));
        // The question's text, the empty line and the border pick nothing; outside the box is Esc.
        assert_eq!(click(x, r.y + 1), None);
        assert_eq!(click(x, r.y + 1 + u16::try_from(first_rows).unwrap()), None);
        assert_eq!(click(x, r.y), None);
        assert_eq!(click(0, 0), Some(0x1b));
        // A release, a drag or the wheel do nothing.
        let up = Event::Mouse(Mouse {
            kind: MouseKind::Up,
            col: x,
            row: codex,
            ..Default::default()
        });
        assert_eq!(dialog_key(&up, area, &question), None);
        // Keys read as the questions read them.
        let k = |k: Key| dialog_key(&Event::Key(k), area, &question);
        assert_eq!(k(Key::Char('y')), Some(b'y'));
        assert_eq!(k(Key::Ctrl('c')), Some(3));
        assert_eq!(k(Key::Esc), Some(0x1b));
        assert_eq!(k(Key::Enter), Some(b'\r'));
        assert_eq!(k(Key::Down), Some(b'j'));
        assert_eq!(k(Key::Backspace), Some(0x7f));
        assert_eq!(k(Key::Char('é')), None);
    }

    #[test]
    fn narrow_trees_identify_waiting_agents_even_with_a_long_translated_state() {
        let app = App::default();
        for locale in ["en", "tr"] {
            let catalog = in_words(locale);
            let translate = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
            let mut rows = rows();
            for (row, name) in rows.iter_mut().zip(["Ada", "Bob"]) {
                row.label = format!(" {name}");
                row.state = translate("tui-state-needs-you", &[]);
                row.needs_you = true;
            }
            for (width, columns) in [(22, 1), (30, 9), (33, 12), (80, 28)] {
                let tree = app.areas(Rect { width, ..AREA }).tree;
                assert_eq!(tree.width, columns);
                let lines = draw_at(&app, &rows, None, ColorMode::Mono, None, width, &translate);
                for (i, name) in ["Ada", "Bob"].iter().enumerate() {
                    let line = lines[usize::from(tree.y) + i]
                        .chars()
                        .skip(usize::from(tree.x))
                        .take(usize::from(tree.width))
                        .collect::<String>();
                    assert!(line.starts_with('!'), "{line}");
                    if columns > 1 {
                        assert!(line.contains(name), "{line}");
                        assert!(
                            line.contains(if locale == "tr" { "Si" } else { "Ne" }),
                            "{line}"
                        );
                    }
                    if width == 80 {
                        assert!(line.ends_with(&rows[i].state), "{line}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_row_keeps_needs_you_and_shortens_its_label_instead() {
        // 28 columns: both fit with a one-column gap (the old rule wanted two and dropped the state).
        let (label, gap, state) = tree_row_fit(28, "acp-fake · amber", "Needs you", true);
        assert_eq!(
            (label.as_str(), gap, state.as_str()),
            ("acp-fake · amber", 1, "Needs you")
        );
        // 24 columns: the label gives way, the state stays.
        let (label, gap, state) = tree_row_fit(24, "acp-fake · amber", "Needs you", true);
        assert_eq!(state, "Needs you");
        assert_eq!(text_width(&label) + gap + text_width(&state), 22);
        assert!(label.ends_with('…'), "{label}");
        // Room for both: the state at the right edge.
        let (label, gap, state) = tree_row_fit(40, "shell · amber", "Idle", false);
        assert_eq!((label.as_str(), state.as_str()), ("shell · amber", "Idle"));
        assert_eq!(text_width(&label) + gap + text_width(&state), 38);
        // A long state is shortened, not dropped: the label keeps 10 columns.
        let (label, _, state) =
            tree_row_fit(28, "acp-fake · amber", "stopped with its machine", false);
        assert_eq!(text_width(&label), 10, "{label}");
        assert!(
            state.starts_with("stopped") && state.ends_with('…'),
            "{state}"
        );
        // Very narrow: an ordinary state goes, "needs you" stays.
        assert_eq!(tree_row_fit(10, "shell · amber", "Idle", false).2, "");
        let (label, gap, state) = tree_row_fit(10, "shell · amber", "Needs you", true);
        assert_eq!((label.as_str(), gap, state.as_str()), ("she…", 1, "Ne…"));
        // Display width, not characters: a wide name is cut by columns.
        // (Too narrow for "Idle" too: the label takes the row, four wide characters and the ellipsis in 10 columns.)
        let (label, _, state) = tree_row_fit(12, "東京東京東京", "Idle", false);
        assert_eq!((label.as_str(), state.as_str()), ("東京東京…", ""));
        assert_eq!(text_width(&label), 9);
    }

    #[test]
    fn alt_k_and_alt_m_work_inside_a_tab_where_plain_keys_go_to_the_agent() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        assert_eq!(app.focus, Focus::Terminal);
        // A plain k or m is the agent's.
        assert_eq!(
            key(&mut app, &rows, Key::Char('k')),
            vec![Action::Input(b"k".to_vec())]
        );
        assert!(app.palette.is_none());
        // Alt+K opens the commands, Alt+M releases the mouse; neither reaches the agent.
        assert_eq!(key(&mut app, &rows, Key::Alt('k')), vec![]);
        assert!(app.palette.is_some());
        key(&mut app, &rows, Key::Esc);
        assert_eq!(
            key(&mut app, &rows, Key::Alt('m')),
            vec![Action::MouseCapture(false)]
        );
        assert_eq!(app.focus, Focus::Terminal, "the tab keeps the keyboard");
        // Alt+Y / Alt+N answer the request of the agent in front, as y / n do in the list; without a request (an agent that asks on
        // its own screen, as Claude Code's folder trust question) they are the agent's keys, never an answer to another's request.
        assert_eq!(
            key(&mut app, &rows, Key::Alt('y')),
            vec![Action::Input(b"\x1by".to_vec())]
        );
        let mut asking = rows.clone();
        asking[0].request = true;
        asking[0].needs_you = true;
        asking[0].approval = "mac/ap-1".into();
        // Plain letters are typing, even with a request waiting (a word with y or n never answers it: the TUI review's MUST A).
        assert_eq!(
            key(&mut app, &asking, Key::Char('y')),
            vec![Action::Input(b"y".to_vec())]
        );
        assert_eq!(
            key(&mut app, &asking, Key::Char('n')),
            vec![Action::Input(b"n".to_vec())]
        );
        let answer = |answer| Action::Answer {
            agent: "mac/agent-1".into(),
            approval: "mac/ap-1".into(),
            answer,
        };
        assert_eq!(
            key(&mut app, &asking, Key::Alt('y')),
            vec![answer(crate::client::Answer::Allow)]
        );
        assert_eq!(
            key(&mut app, &asking, Key::Alt('N')),
            vec![answer(crate::client::Answer::Deny)]
        );
    }

    /// Codex's review of ADR-0101 part B: with the keyboard in one agent's tab and the tree on another agent, Alt+Y, Alt+N and Alt+A
    /// answer the TAB's request (carried with its id), never the tree's selection or the first request waiting.
    #[test]
    fn the_alt_keys_answer_the_tabs_own_request_whatever_the_tree_selects() {
        use crate::client::Answer;
        let mut rows = rows();
        for (i, r) in rows.iter_mut().take(2).enumerate() {
            r.request = true;
            r.request_always = true;
            r.needs_you = true;
            r.approval = format!("mac/ap-{}", i + 1);
        }
        let mut app = App::default();
        // The tab of agent-2, then the tree moves to agent-1 (Ctrl+] gives the tree the keyboard), then back into the tab with Tab.
        key(&mut app, &rows, Key::Down);
        key(&mut app, &rows, Key::Enter);
        assert_eq!(app.active_agent(), Some("mac/agent-2"));
        key(&mut app, &rows, Key::Ctrl(']'));
        key(&mut app, &rows, Key::Up);
        assert_eq!(app.selected, 0, "the tree is on agent-1");
        app.focus = Focus::Terminal;
        let tab = |answer| Action::Answer {
            agent: "mac/agent-2".into(),
            approval: "mac/ap-2".into(),
            answer,
        };
        assert_eq!(
            key(&mut app, &rows, Key::Alt('a')),
            vec![tab(Answer::AllowAlways)]
        );
        assert_eq!(
            key(&mut app, &rows, Key::Alt('y')),
            vec![tab(Answer::Allow)]
        );
        assert_eq!(key(&mut app, &rows, Key::Alt('n')), vec![tab(Answer::Deny)]);
        // The tab's agent has no request: its keys, never agent-1's request.
        rows[1].request = false;
        rows[1].request_always = false;
        rows[1].approval.clear();
        assert_eq!(
            key(&mut app, &rows, Key::Alt('a')),
            vec![Action::Input(b"\x1ba".to_vec())]
        );
        assert_eq!(
            key(&mut app, &rows, Key::Alt('y')),
            vec![Action::Input(b"\x1by".to_vec())]
        );
    }

    #[test]
    fn the_tree_follows_the_tab_brought_to_the_front() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        key(&mut app, &rows, Key::Ctrl(']'));
        key(&mut app, &rows, Key::Down);
        key(&mut app, &rows, Key::Enter);
        assert_eq!(app.selected, 1);
        // Alt+1 brings the first tab back: the tree (and the inspector) is on its agent again.
        key(&mut app, &rows, Key::Alt('1'));
        assert_eq!(app.active_agent(), Some("mac/agent-1"));
        assert_eq!(app.selected, 0);
    }

    #[test]
    fn the_first_agent_is_selected_before_any_key() {
        let mut rows = rows();
        rows.insert(
            0,
            Row {
                id: "mac".into(),
                label: "mac".into(),
                state: String::new(),
                needs_you: false,
                terminal: false,
                header: true,
                group: false,
                request: false,
                request_always: false,
                approval: String::new(),
                running: true,
            },
        );
        let mut app = App::default();
        assert_eq!(app.settle_selection(&rows), Some("mac/agent-1"));
        assert_eq!(app.selected, 1);
        assert_eq!(app.settle_selection(&[]), None);
    }

    #[test]
    fn a_drag_in_the_pane_selects_and_copies_a_click_does_not() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        let t = app.areas(AREA).terminal;
        // A plain click: nothing to copy, no selection left.
        assert_eq!(
            click(&mut app, &rows, MouseKind::Down, t.x + 2, t.y + 1),
            vec![]
        );
        assert_eq!(
            click(&mut app, &rows, MouseKind::Up, t.x + 2, t.y + 1),
            vec![]
        );
        assert_eq!(app.selection, None);
        // Press, drag (past the pane's edge: clamped), release: copied, in the pane's rows and columns.
        click(&mut app, &rows, MouseKind::Down, t.x + 2, t.y + 1);
        click(&mut app, &rows, MouseKind::Drag, t.right() + 5, t.y + 3);
        let sel = Selection {
            from: (1, 2),
            to: (3, t.width - 1),
        };
        assert_eq!(
            click(&mut app, &rows, MouseKind::Up, t.right() + 5, t.y + 3),
            vec![Action::Copy(sel)]
        );
        // It stays shown until the next key.
        assert_eq!(app.selection, Some(sel));
        key(&mut app, &rows, Key::Char('a'));
        assert_eq!(app.selection, None);
    }

    #[test]
    fn inside_a_tab_the_bar_says_who_else_needs_you() {
        let rows = rows();
        let mut app = App::default();
        // The first agent in front; the third ("shell") needs the user.
        key(&mut app, &rows, Key::Enter);
        let lines = draw(&app, &rows, None, ColorMode::Mono);
        assert!(
            // At the bar's right end, just before the inspector's divider.
            lines[0].contains("! tui-app-tabs-waiting count=1│"),
            "{}",
            lines[0]
        );
        // Its own tab says it too, and the count leaves out the agent in front.
        key(&mut app, &rows, Key::Ctrl(']'));
        key(&mut app, &rows, Key::End);
        key(&mut app, &rows, Key::Enter);
        let lines = draw(&app, &rows, None, ColorMode::Mono);
        assert!(lines[0].contains(" 2 ! shell "), "{}", lines[0]);
        assert!(!lines[0].contains("tui-app-tabs-waiting"), "{}", lines[0]);
    }

    #[test]
    fn needs_you_reads_on_light_and_dark_backgrounds_in_every_mode() {
        // Never the theme's yellow (pale on white); bold everywhere, so monochrome still stands out.
        for mode in [
            ColorMode::Full,
            ColorMode::Ansi256,
            ColorMode::Ansi16,
            ColorMode::Mono,
        ] {
            let st = attention_style(mode);
            assert!(st.add_modifier.contains(Modifier::BOLD), "{mode:?}");
            assert_ne!(st.fg, Some(Color::Yellow), "{mode:?}");
            assert_ne!(st.fg, Some(Color::LightYellow), "{mode:?}");
        }
        assert_eq!(
            attention_style(ColorMode::Full).fg,
            Some(Color::Indexed(166))
        );
        assert_eq!(attention_style(ColorMode::Ansi16).fg, Some(Color::Red));
        assert_eq!(attention_style(ColorMode::Mono).fg, None);
        // #d75f00 against white and black: at least 3:1 both ways (WCAG for bold text).
        let lum = |c: f64| {
            let c = c / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let l = 0.2126 * lum(215.0) + 0.7152 * lum(95.0) + 0.0722 * lum(0.0);
        assert!(1.05 / (l + 0.05) >= 3.0, "on white");
        assert!((l + 0.05) / 0.05 >= 3.0, "on black");
    }

    #[test]
    fn the_wheel_scrolls_a_tab_back_and_typing_returns_to_the_bottom() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        let t = app.areas(AREA).terminal;
        click(&mut app, &rows, MouseKind::ScrollUp, t.x + 2, t.y + 2);
        click(&mut app, &rows, MouseKind::ScrollUp, t.x + 2, t.y + 2);
        assert_eq!(app.scroll, 6);
        click(&mut app, &rows, MouseKind::ScrollDown, t.x + 2, t.y + 2);
        assert_eq!(app.scroll, 3);
        // A key for the agent goes to its live bottom.
        assert_eq!(
            key(&mut app, &rows, Key::Char('a')),
            vec![Action::Input(b"a".to_vec())]
        );
        assert_eq!(app.scroll, 0);
        // Another tab starts at its bottom too.
        click(&mut app, &rows, MouseKind::ScrollUp, t.x + 2, t.y + 2);
        key(&mut app, &rows, Key::Ctrl(']'));
        key(&mut app, &rows, Key::Down);
        key(&mut app, &rows, Key::Enter);
        assert_eq!(app.scroll, 0);
    }

    #[test]
    fn the_machine_heading_stays_in_view_while_its_agents_scroll() {
        let mut rows = vec![Row {
            id: "mac".into(),
            label: "● mac".into(),
            state: String::new(),
            needs_you: false,
            terminal: false,
            header: true,
            group: false,
            request: false,
            request_always: false,
            approval: String::new(),
            running: true,
        }];
        rows.extend((1..=40).map(|i| Row {
            id: format!("mac/agent-{i}"),
            label: format!("shell {i}"),
            state: "idle".into(),
            needs_you: false,
            terminal: true,
            header: false,
            group: false,
            request: false,
            request_always: false,
            approval: String::new(),
            running: true,
        }));
        // Near the top nothing is kept; far down the heading is on the first line and the chosen row still in view.
        assert_eq!(tree_window(3, 10, &rows), (0, None));
        let (top, kept) = tree_window(30, 10, &rows);
        assert_eq!(kept, Some(0));
        assert!(top <= 30 && 30 < top + 9, "{top}");
        let mut app = App {
            selected: 30,
            ..App::default()
        };
        let cx = Ctx {
            area: Rect::new(0, 0, 80, 11),
            ..cx(&rows)
        };
        let lines = {
            let mut tui = Tui::new(TestBackend::new(80, 11)).unwrap();
            tui.draw(|f| {
                app.draw(
                    f,
                    &Screen {
                        rows: &rows,
                        terminal: None,
                        details: &[],
                        notice: "",
                        panels: None,
                        no_screen: None,
                        conversation: None,
                        dialog: None,
                        note: None,
                        tiles: &[],
                        frame: None,
                        projects: None,
                        activity: None,
                        colors: ColorMode::Mono,
                        t: &text,
                    },
                )
            })
            .unwrap();
            let buf = tui.backend().buffer().clone();
            (0..11)
                .map(|y| {
                    (0..28)
                        .map(|x| buf[(x, y)].symbol().to_string())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
        };
        assert!(lines[0].starts_with("● mac"), "{lines:#?}");
        assert!(lines.iter().any(|l| l.contains("shell 30")), "{lines:#?}");
        // A click on the kept heading selects nothing; one on the line below selects the first row shown.
        app.handle(
            Event::Mouse(Mouse {
                kind: MouseKind::Down,
                col: 2,
                row: 0,
                ..Default::default()
            }),
            &cx,
        );
        assert_eq!(app.selected, 30);
        app.handle(
            Event::Mouse(Mouse {
                kind: MouseKind::Down,
                col: 2,
                row: 1,
                ..Default::default()
            }),
            &cx,
        );
        assert_eq!(app.selected, top);
    }

    #[test]
    fn alt_y_and_alt_n_answer_in_the_list_too() {
        let rows = rows();
        let mut app = App::default();
        assert_eq!(
            key(&mut app, &rows, Key::Alt('n')),
            vec![Action::Command('n')]
        );
        assert_eq!(
            key(&mut app, &rows, Key::Alt('Y')),
            vec![Action::Command('y')]
        );
    }

    /// ADR-0101: Alt+A allows always only in a tab whose request offers it; otherwise it is the agent's key. The list never sends it
    /// (there `a` is Ask), and the commands offer it only while a request does.
    #[test]
    fn alt_a_allows_always_only_in_a_tab_whose_request_offers_it() {
        let rows = rows();
        let mut app = App::default();
        // In the list: a typed A or Alt+A is nothing, and a is still Ask.
        assert_eq!(key(&mut app, &rows, Key::Char('A')), vec![]);
        assert_eq!(key(&mut app, &rows, Key::Alt('a')), vec![]);
        assert_eq!(key(&mut app, &rows, Key::Alt('A')), vec![]);
        assert_eq!(
            key(&mut app, &rows, Key::Char('a')),
            vec![Action::Command('a')]
        );
        let mut offering = rows.clone();
        offering[0].request = true;
        offering[0].request_always = true;
        offering[0].approval = "mac/ap-1".into();
        let always = |answer| Action::Answer {
            agent: "mac/agent-1".into(),
            approval: "mac/ap-1".into(),
            answer,
        };
        assert_eq!(key(&mut app, &offering, Key::Char('A')), vec![]);
        // In the tab.
        key(&mut app, &rows, Key::Enter);
        assert_eq!(app.focus, Focus::Terminal);
        // No request: the agent's key.
        assert_eq!(
            key(&mut app, &rows, Key::Alt('a')),
            vec![Action::Input(b"\x1ba".to_vec())]
        );
        // A request that offers only a single answer: still the agent's key, never an answer.
        let mut once = rows.clone();
        once[0].request = true;
        once[0].approval = "mac/ap-1".into();
        assert_eq!(
            key(&mut app, &once, Key::Alt('a')),
            vec![Action::Input(b"\x1ba".to_vec())]
        );
        assert_eq!(
            key(&mut app, &offering, Key::Alt('a')),
            vec![always(crate::client::Answer::AllowAlways)]
        );
        assert_eq!(
            key(&mut app, &offering, Key::Alt('A')),
            vec![always(crate::client::Answer::AllowAlways)]
        );
        // A plain A is typing.
        assert_eq!(
            key(&mut app, &offering, Key::Char('A')),
            vec![Action::Input(b"A".to_vec())]
        );
        // Alt+Y still allows once.
        assert_eq!(
            key(&mut app, &offering, Key::Alt('y')),
            vec![always(crate::client::Answer::Allow)]
        );
    }

    /// ADR-0096: Helper is started from the commands only: they offer it, and a typed `H` in the tree sends nothing.
    #[test]
    fn helper_is_a_command_and_never_a_typed_key() {
        let rows = rows();
        let mut app = App::default();
        let offered: Vec<_> = app
            .commands(&cx(&rows))
            .into_iter()
            .filter(|(c, _)| *c == Command::Letter(START_HELPER))
            .collect();
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].1, "tui-app-cmd-helper");
        assert_eq!(key(&mut app, &rows, Key::Char(START_HELPER)), vec![]);
        assert!(
            crate::role::changes(START_HELPER),
            "a viewer is not offered it"
        );
    }

    /// t-14323: Shift+F asks for the changes and files shown again from the list, for a viewer too; typed in an agent's tab it is the
    /// agent's, and nothing is asked.
    #[test]
    fn shift_f_reads_the_files_from_the_list_and_is_typed_in_a_tab() {
        let rows = rows();
        let mut app = App::default();
        assert_eq!(
            key(&mut app, &rows, Key::Char('F')),
            vec![Action::Command(READ_FILES)]
        );
        assert!(!crate::role::changes(READ_FILES));
        // A plain letter reaches its command without the table, so the default key is checked in it: the menu and the key page show it.
        let commands = crate::keys::commands::commands();
        let def = commands
            .iter()
            .find(|c| c.id == "panes.read-files")
            .unwrap();
        assert_eq!(def.keys, ["shift+f"]);
        key(&mut app, &rows, Key::Enter);
        assert_eq!(app.focus, Focus::Terminal);
        assert_eq!(
            key(&mut app, &rows, Key::Char('F')),
            vec![Action::Input(b"F".to_vec())]
        );
    }

    /// ADR-0101: the always command's letter folds into no other: not Ask (`a`), not any other command.
    #[test]
    fn the_always_key_folds_into_no_other_command() {
        let rows = rows();
        let app = App::default();
        let letters: Vec<char> = app
            .commands(&cx(&rows))
            .into_iter()
            .filter_map(|(c, _)| match c {
                Command::Letter(l) => Some(l),
                _ => None,
            })
            .collect();
        assert!(letters.contains(&'a'));
        assert!(
            !letters.contains(&ALLOW_ALWAYS),
            "offered only while a request offers it"
        );
        assert_ne!(ALLOW_ALWAYS, ALLOW_ALWAYS.to_ascii_lowercase());
        let mut offering = rows.clone();
        offering[0].request = true;
        offering[0].request_always = true;
        let all = app.commands(&cx(&offering));
        let always: Vec<_> = all
            .iter()
            .filter(|(c, _)| *c == Command::Letter(ALLOW_ALWAYS))
            .collect();
        assert_eq!(always.len(), 1);
        assert_eq!(always[0].1, "tui-app-cmd-allow-always-kept");
        // No other command uses the same letter in either case.
        let others: Vec<char> = all
            .iter()
            .filter_map(|(c, _)| match c {
                Command::Letter(l) if *l != ALLOW_ALWAYS => Some(*l),
                _ => None,
            })
            .collect();
        assert!(!others.contains(&ALLOW_ALWAYS));
    }

    #[test]
    fn a_box_fits_only_when_every_line_is_on_screen() {
        let lines: Vec<String> = (0..10).map(|i| format!("line {i}")).collect();
        let area = |height| Rect {
            x: 0,
            y: 0,
            width: 80,
            height,
        };
        assert!(
            dialog_fits(area(14), &lines),
            "10 lines, the border and the margin"
        );
        assert!(!dialog_fits(area(13), &lines));
        // A long line wraps in a narrow window and takes more rows.
        let long = vec!["word ".repeat(40)];
        assert!(dialog_fits(
            Rect {
                x: 0,
                y: 0,
                width: 80,
                height: 10
            },
            &long
        ));
        assert!(!dialog_fits(
            Rect {
                x: 0,
                y: 0,
                width: 30,
                height: 10
            },
            &long
        ));
    }

    #[test]
    fn the_palette_offers_to_clean_up_old_machines_only_when_there_are_some() {
        let mut rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Ctrl('k'));
        for c in "cmd-cleanup".chars() {
            key(&mut app, &rows, Key::Char(c));
        }
        assert!(app.commands(&cx(&rows)).is_empty());
        rows.push(Row {
            id: crate::split::OLD_MACHINES.into(),
            label: "1 old machine".into(),
            state: String::new(),
            needs_you: false,
            terminal: false,
            header: true,
            group: true,
            request: false,
            request_always: false,
            approval: String::new(),
            running: true,
        });
        assert_eq!(app.commands(&cx(&rows)).len(), 1);
        assert_eq!(key(&mut app, &rows, Key::Enter), vec![Action::CleanUpOld]);
    }

    #[test]
    fn machine_headings_are_drawn_and_never_selected() {
        let row = |id: &str, header: bool| Row {
            id: id.into(),
            label: id.into(),
            state: String::new(),
            needs_you: false,
            terminal: true,
            header,
            group: false,
            request: false,
            request_always: false,
            approval: String::new(),
            running: true,
        };
        let rows = vec![
            row("mac", true),
            row("mac/agent-1", false),
            row("win", true),
            row("win/agent-2", false),
        ];
        let mut app = App::default();
        // The very first key acts on the first agent, never on the heading above it (seen on macOS: Enter opened "mac" as a chat).
        assert_eq!(
            key(&mut app, &rows, Key::Enter)[0],
            Action::Open("mac/agent-1".into())
        );
        key(&mut app, &rows, Key::Ctrl(']'));
        // The first selectable row is chosen, not the heading.
        app.handle(
            Event::Resize {
                cols: AREA.width,
                rows: AREA.height,
            },
            &cx(&rows),
        );
        assert_eq!(app.selected, 1);
        key(&mut app, &rows, Key::Down);
        assert_eq!(app.selected, 3, "the heading between is skipped");
        key(&mut app, &rows, Key::Down);
        assert_eq!(app.selected, 3, "nothing selectable below");
        key(&mut app, &rows, Key::Up);
        assert_eq!(app.selected, 1);
        key(&mut app, &rows, Key::Home);
        assert_eq!(app.selected, 1);
        // A click on a heading does nothing.
        click(&mut app, &rows, MouseKind::Down, 2, 2);
        assert_eq!(app.selected, 1);
        // Headings are not offered in the palette.
        key(&mut app, &rows, Key::Ctrl('k'));
        for c in "open win".chars() {
            key(&mut app, &rows, Key::Char(c));
        }
        assert_eq!(app.commands(&cx(&rows)).len(), 1);
    }

    #[test]
    fn a_chat_agent_opens_as_a_tab_with_its_conversation_and_the_cursor_on_the_typed_line() {
        let mut rows = rows();
        rows[1].terminal = false;
        let mut app = App::default();
        key(&mut app, &rows, Key::Down);
        assert_eq!(
            key(&mut app, &rows, Key::Enter)[0],
            Action::Open("mac/agent-2".into())
        );
        assert_eq!(app.focus, Focus::Terminal);
        let conversation = vec!["You: hello".to_string(), "codex: hi".into(), "> wri".into()];
        let mut tui = Tui::new(TestBackend::new(AREA.width, AREA.height)).unwrap();
        tui.draw(|f| {
            app.draw(
                f,
                &Screen {
                    rows: &rows,
                    terminal: None,
                    details: &[],
                    notice: "",
                    panels: None,
                    no_screen: None,
                    conversation: Some(&conversation),
                    dialog: None,
                    note: None,
                    tiles: &[],
                    frame: None,
                    projects: None,
                    activity: None,
                    colors: ColorMode::Full,
                    t: &text,
                },
            )
        })
        .unwrap();
        let buf = tui.backend().buffer().clone();
        let line = |y: u16| {
            (0..AREA.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        };
        assert!(line(1).contains("│You: hello"), "{}", line(1));
        assert!(line(3).contains("│> wri"));
        let cursor = tui.backend_mut().get_cursor_position().unwrap();
        assert_eq!((cursor.x, cursor.y), (29 + 5, 3));
    }

    #[test]
    fn a_bracketed_paste_ends_only_where_the_client_ends_it_whatever_is_pasted() {
        // Fragments that build markers, control characters and wide text, glued at random.
        const PARTS: [&str; 12] = [
            "\x1b",
            "[",
            "2",
            "0",
            "1",
            "~",
            "\r",
            "é",
            "日",
            "\x1b[200~",
            "\x1b[201~",
            "\u{9b}201~",
        ];
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..20_000 {
            let len = usize::try_from(next() % 40).unwrap();
            let mut text = String::new();
            for _ in 0..len {
                text.push_str(PARTS[usize::try_from(next() % 12).unwrap()]);
            }
            let got = paste_bytes(&text, true);
            let body = &got[6..got.len() - 6];
            assert!(got.starts_with(b"\x1b[200~") && got.ends_with(b"\x1b[201~"));
            assert!(!body.contains(&0x1b), "an escape is left from {text:?}");
            assert!(std::str::from_utf8(body).is_ok());
        }
    }

    // The pane and the program (termio.rs): a fake program's output is read by the mode scanner, as `Preview` does, and the pointer
    // events that follow are what the program is sent.

    /// What a program that wrote `output` has switched on.
    fn program(output: &[&[u8]]) -> ProgramModes {
        let mut s = crate::termio::ModeScanner::default();
        for chunk in output {
            s.feed(chunk);
        }
        s.modes()
    }

    /// A pointer event in the open pane of a one-tab window, at the pane's column `x`, row `y`, with the program's modes.
    fn point(
        app: &mut App,
        prog: ProgramModes,
        modes: Modes,
        (kind, button, mods): (MouseKind, u8, u8),
        (x, y): (u16, u16),
    ) -> Vec<Action> {
        let pane = app.areas(AREA).terminal;
        let rows = rows();
        app.handle(
            Event::Mouse(Mouse {
                kind,
                col: pane.x + x,
                row: pane.y + y,
                button,
                mods,
            }),
            &Ctx {
                prog,
                modes,
                ..cx(&rows)
            },
        )
    }

    fn open_one() -> App {
        let mut app = App::default();
        key(&mut app, &rows(), Key::Enter);
        assert_eq!(app.focus, Focus::Terminal);
        app
    }

    fn input(bytes: &[u8]) -> Vec<Action> {
        vec![Action::Input(bytes.to_vec())]
    }

    #[test]
    fn a_program_with_the_mouse_on_gets_clicks_drags_and_releases_in_its_encoding() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?10", b"02h\x1b[?1006", b"h"]);
        let left = |k| (k, 0, 0);
        assert_eq!(
            point(
                &mut app,
                on,
                Modes::default(),
                left(MouseKind::Down),
                (2, 1)
            ),
            input(b"\x1b[<0;3;2M")
        );
        assert_eq!(
            app.selection, None,
            "a forwarded press selects nothing here"
        );
        assert_eq!(
            point(
                &mut app,
                on,
                Modes::default(),
                left(MouseKind::Drag),
                (5, 1)
            ),
            input(b"\x1b[<32;6;2M")
        );
        assert_eq!(
            point(&mut app, on, Modes::default(), left(MouseKind::Up), (5, 1)),
            input(b"\x1b[<0;6;2m")
        );
        // Right button: the program's own business.
        assert_eq!(
            point(
                &mut app,
                on,
                Modes::default(),
                (MouseKind::Down, 2, 0),
                (0, 0)
            ),
            input(b"\x1b[<2;1;1M")
        );
        // A drag outside the pane stays on the pane's edge, never another cell.
        let pane = app.areas(AREA).terminal;
        let outside = app.handle(
            Event::Mouse(Mouse {
                kind: MouseKind::Drag,
                col: AREA.width - 1,
                row: AREA.height - 1,
                button: 2,
                mods: 0,
            }),
            &Ctx {
                prog: on,
                ..cx(&rows())
            },
        );
        let want = format!("\x1b[<34;{};{}M", pane.width, pane.height);
        assert_eq!(outside, input(want.as_bytes()));
    }

    #[test]
    fn a_program_with_no_mouse_mode_gets_no_pointer_event_and_the_window_selects() {
        let mut app = open_one();
        let off = program(&[b"plain output\r\n"]);
        let down = point(
            &mut app,
            off,
            Modes::default(),
            (MouseKind::Down, 0, 0),
            (2, 1),
        );
        assert_eq!(down, vec![]);
        assert!(
            app.selection.is_some(),
            "the press started a local selection"
        );
        let up = point(
            &mut app,
            off,
            Modes::default(),
            (MouseKind::Drag, 0, 0),
            (6, 1),
        );
        assert_eq!(up, vec![]);
        // Mouse mode switched on, then off again: the same.
        let was_on = program(&[b"\x1b[?1000h\x1b[?1006h\x1b[?1000l"]);
        assert_eq!(was_on.track, Track::Off);
        // Middle and right buttons do nothing in the window itself.
        let mut app = open_one();
        assert_eq!(
            point(
                &mut app,
                off,
                Modes::default(),
                (MouseKind::Down, 1, 0),
                (2, 1)
            ),
            vec![]
        );
        assert_eq!(app.selection, None);
    }

    #[test]
    fn a_held_shift_keeps_the_pointer_local_and_is_never_forwarded() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?1003h\x1b[?1006h"]);
        // Shift+press: local selection.
        let down = point(
            &mut app,
            on,
            Modes::default(),
            (MouseKind::Down, 0, crate::termio::SHIFT),
            (2, 1),
        );
        assert_eq!(down, vec![]);
        assert!(app.selection.is_some());
        let up = point(
            &mut app,
            on,
            Modes::default(),
            (MouseKind::Up, 0, crate::termio::SHIFT),
            (6, 1),
        );
        assert!(matches!(up.as_slice(), [] | [Action::Copy(_)]), "{up:?}");
        // Shift+wheel scrolls the window's history and sends nothing, even on the alternate screen.
        let alt = Modes {
            alt_screen: true,
            ..Modes::default()
        };
        let wheel = point(
            &mut app,
            on,
            alt,
            (MouseKind::ScrollUp, 0, crate::termio::SHIFT),
            (2, 1),
        );
        assert_eq!(wheel, vec![Action::Scroll(-3)]);
    }

    #[test]
    fn a_press_the_program_got_keeps_its_release_with_the_program() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?1000h"]);
        point(
            &mut app,
            on,
            Modes::default(),
            (MouseKind::Down, 0, 0),
            (1, 1),
        );
        // The program switched the mouse off meanwhile: the release is not turned into a selection or a copy.
        let off = ProgramModes::default();
        let rel = point(
            &mut app,
            off,
            Modes::default(),
            (MouseKind::Up, 0, 0),
            (3, 1),
        );
        assert_eq!(rel, vec![]);
        assert_eq!(app.selection, None);
        // And the next press is local again.
        point(
            &mut app,
            off,
            Modes::default(),
            (MouseKind::Down, 0, 0),
            (3, 1),
        );
        assert!(app.selection.is_some());
    }

    #[test]
    fn the_wheel_goes_to_a_program_with_the_mouse_on_one_report_a_notch() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?1000h\x1b[?1006h"]);
        assert_eq!(
            point(
                &mut app,
                on,
                Modes::default(),
                (MouseKind::ScrollUp, 0, 0),
                (4, 4)
            ),
            input(b"\x1b[<64;5;5M")
        );
        assert_eq!(
            point(
                &mut app,
                on,
                Modes::default(),
                (MouseKind::ScrollDown, 0, 0),
                (4, 4)
            ),
            input(b"\x1b[<65;5;5M")
        );
        assert_eq!(app.scroll, 0, "the window's own history did not move");
    }

    #[test]
    fn the_wheel_on_a_full_screen_program_without_the_mouse_is_three_arrows() {
        let mut app = open_one();
        let off = ProgramModes::default();
        let alt = Modes {
            alt_screen: true,
            ..Modes::default()
        };
        assert_eq!(
            point(&mut app, off, alt, (MouseKind::ScrollUp, 0, 0), (4, 4)),
            input(b"\x1b[A\x1b[A\x1b[A")
        );
        let alt_app = Modes {
            application_cursor: true,
            ..alt
        };
        assert_eq!(
            point(
                &mut app,
                off,
                alt_app,
                (MouseKind::ScrollDown, 0, 0),
                (4, 4)
            ),
            input(b"\x1bOB\x1bOB\x1bOB")
        );
        // On the normal screen the window's own history moves instead.
        assert_eq!(
            point(
                &mut app,
                off,
                Modes::default(),
                (MouseKind::ScrollUp, 0, 0),
                (4, 4)
            ),
            vec![Action::Scroll(-3)]
        );
    }

    #[test]
    fn a_scrolled_back_pane_keeps_the_pointer_local() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?1000h"]);
        app.scroll = 5;
        let down = point(
            &mut app,
            on,
            Modes::default(),
            (MouseKind::Down, 0, 0),
            (2, 1),
        );
        assert_eq!(down, vec![]);
        assert!(app.selection.is_some());
    }

    #[test]
    fn ctrl_click_asks_for_the_link_and_is_never_a_plain_click_or_a_report() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?1000h\x1b[?1006h"]);
        let ctrl = crate::termio::CTRL;
        assert_eq!(
            point(
                &mut app,
                on,
                Modes::default(),
                (MouseKind::Down, 0, ctrl),
                (7, 3)
            ),
            vec![Action::OpenLink { row: 3, col: 7 }]
        );
        // Its release and drag are swallowed too: nothing reaches the program.
        assert_eq!(
            point(
                &mut app,
                on,
                Modes::default(),
                (MouseKind::Up, 0, ctrl),
                (7, 3)
            ),
            vec![]
        );
        // A plain click never asks for a link, with the mouse on or off.
        for prog in [on, ProgramModes::default()] {
            let acts = point(
                &mut app,
                prog,
                Modes::default(),
                (MouseKind::Down, 0, 0),
                (7, 3),
            );
            assert!(
                !acts.iter().any(|a| matches!(a, Action::OpenLink { .. })),
                "{acts:?}"
            );
            point(
                &mut app,
                prog,
                Modes::default(),
                (MouseKind::Up, 0, 0),
                (7, 3),
            );
        }
    }

    #[test]
    fn the_pane_tells_which_agent_gained_or_lost_the_keyboard() {
        let rows = rows();
        let mut app = App::default();
        assert_eq!(app.take_pane_focus(), vec![]);
        key(&mut app, &rows, Key::Enter);
        assert_eq!(
            app.take_pane_focus(),
            vec![("mac/agent-1".to_string(), true)]
        );
        assert_eq!(app.take_pane_focus(), vec![]);
        // Back to the tree: lost.
        key(&mut app, &rows, Key::Ctrl(']'));
        assert_eq!(
            app.take_pane_focus(),
            vec![("mac/agent-1".to_string(), false)]
        );
        // A second tab in front while the pane has the keyboard: the first lost it, the second gained it.
        key(&mut app, &rows, Key::Enter);
        key(&mut app, &rows, Key::Ctrl(']'));
        key(&mut app, &rows, Key::Down);
        key(&mut app, &rows, Key::Enter);
        app.take_pane_focus();
        key(&mut app, &rows, Key::Alt('1'));
        assert_eq!(
            app.take_pane_focus(),
            vec![
                ("mac/agent-2".to_string(), false),
                ("mac/agent-1".to_string(), true)
            ]
        );
    }

    #[test]
    fn the_programs_title_is_drawn_after_the_tabs_escaped_and_cut() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        let mut vt = AlacrittyTerminal::new(Size { cols: 58, rows: 28 });
        vt.feed("\x1b]0;vim \u{202e}gpj\x07".as_bytes());
        let lines = draw(&app, &rows, Some(&vt), ColorMode::Mono);
        let bar = &lines[0];
        assert!(bar.contains("\u{2014} vim \\u{202e}gpj"), "{bar}");
        assert!(!bar.contains('\u{202e}') && !bar.contains('\x1b'));
        // A long title is cut and says so; the bar keeps its tab.
        let mut vt = AlacrittyTerminal::new(Size { cols: 58, rows: 28 });
        vt.feed(format!("\x1b]2;{}\x07", "w".repeat(300)).as_bytes());
        let bar = draw(&app, &rows, Some(&vt), ColorMode::Mono)[0].clone();
        assert!(bar.contains("claude") && bar.contains('…'), "{bar}");
        assert!(bar.chars().filter(|&c| c == 'w').count() <= crate::termio::MAX_TITLE);
    }

    /// ADR-0161: where the program set no title of its own, the tab bar's title says what the agent is doing now, made plain; a
    /// program's own title comes first.
    #[test]
    fn the_tab_bar_says_what_the_agent_is_doing_where_the_program_set_no_title() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        let vt = AlacrittyTerminal::new(Size { cols: 58, rows: 28 });
        let doing = Some("Edit a.rs\u{1b}x");
        let bar = draw_with(&app, &rows, Some(&vt), ColorMode::Mono, doing)[0].clone();
        assert!(bar.contains("\u{2014} Edit a.rs\\x1bx"), "{bar}");
        assert!(!bar.contains('\x1b'), "{bar}");
        let mut titled = AlacrittyTerminal::new(Size { cols: 58, rows: 28 });
        titled.feed(b"\x1b]0;vim\x07");
        let bar = draw_with(&app, &rows, Some(&titled), ColorMode::Mono, doing)[0].clone();
        assert!(
            bar.contains("\u{2014} vim") && !bar.contains("Edit a.rs"),
            "{bar}"
        );
        let bar = draw(&app, &rows, Some(&vt), ColorMode::Mono)[0].clone();
        assert!(!bar.contains('\u{2014}'), "{bar}");
    }

    #[test]
    fn a_paste_is_bracketed_only_for_a_program_that_asked_and_always_cleaned() {
        let rows = rows();
        let mut app = open_one();
        let paste = |app: &mut App, modes: Modes| {
            app.handle(
                Event::Paste("a\x1b[201~b\x07\r".into()),
                &Ctx { modes, ..cx(&rows) },
            )
        };
        assert_eq!(paste(&mut app, Modes::default()), input(b"a[201~b\r"));
        let asked = Modes {
            bracketed_paste: true,
            ..Modes::default()
        };
        assert_eq!(
            paste(&mut app, asked),
            input(b"\x1b[200~a[201~b\r\x1b[201~")
        );
    }

    #[test]
    fn a_shift_or_ctrl_held_drag_is_never_sent_and_a_held_release_is_sent_plain() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?1002h\x1b[?1006h"]);
        let m = Modes::default();
        point(&mut app, on, m, (MouseKind::Down, 0, 0), (1, 1));
        for held in [
            crate::termio::SHIFT,
            crate::termio::CTRL,
            crate::termio::SHIFT | crate::termio::ALT,
        ] {
            assert_eq!(
                point(&mut app, on, m, (MouseKind::Drag, 0, held), (3, 1)),
                vec![],
                "{held}"
            );
        }
        // The release is sent without the modifier, so the program's button does not stay down; it ends the forwarding.
        assert_eq!(
            point(
                &mut app,
                on,
                m,
                (MouseKind::Up, 0, crate::termio::SHIFT),
                (3, 1)
            ),
            input(b"\x1b[<0;4;2m")
        );
        assert_eq!(
            point(&mut app, on, m, (MouseKind::Drag, 0, 0), (3, 1)),
            vec![],
            "a drag with no press in progress is not the program's"
        );
    }

    #[test]
    fn a_press_the_program_got_is_forgotten_when_it_switches_the_mouse_off() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?1002h"]);
        let m = Modes::default();
        point(&mut app, on, m, (MouseKind::Down, 0, 0), (1, 1));
        // The program turned the mouse off, then on again: the old press is not carried over.
        point(
            &mut app,
            ProgramModes::default(),
            m,
            (MouseKind::Move, 0, 0),
            (1, 1),
        );
        assert_eq!(
            point(&mut app, on, m, (MouseKind::Drag, 0, 0), (3, 1)),
            vec![]
        );
    }

    #[test]
    fn a_press_the_program_got_is_forgotten_on_a_tab_switch() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        key(&mut app, &rows, Key::Ctrl(']'));
        key(&mut app, &rows, Key::Down);
        key(&mut app, &rows, Key::Enter);
        let on = program(&[b"\x1b[?1002h"]);
        let m = Modes::default();
        point(&mut app, on, m, (MouseKind::Down, 0, 0), (1, 1));
        // The program still has the mouse on (so only the tab switch can end the press).
        app.handle(
            Event::Key(Key::Alt('1')),
            &Ctx {
                prog: on,
                ..cx(&rows)
            },
        );
        assert_eq!(
            point(&mut app, on, m, (MouseKind::Drag, 0, 0), (3, 1)),
            vec![]
        );
    }

    #[test]
    fn no_motion_is_sent_while_scrolled_back_or_under_the_palette() {
        let mut app = open_one();
        let any = program(&[b"\x1b[?1003h\x1b[?1006h"]);
        let m = Modes::default();
        assert_eq!(
            point(&mut app, any, m, (MouseKind::Move, 0, 0), (2, 2)),
            input(b"\x1b[<35;3;3M")
        );
        app.scroll = 4;
        assert_eq!(
            point(&mut app, any, m, (MouseKind::Move, 0, 0), (2, 2)),
            vec![]
        );
        app.scroll = 0;
        key(&mut app, &rows(), Key::Alt('k'));
        assert!(app.palette.is_some());
        for kind in [MouseKind::Down, MouseKind::Move, MouseKind::ScrollUp] {
            let acts = point(&mut app, any, m, (kind, 0, 0), (2, 2));
            assert!(
                !acts.iter().any(|a| matches!(a, Action::Input(_))),
                "{kind:?}: {acts:?}"
            );
        }
    }

    #[test]
    fn only_the_left_button_with_ctrl_asks_for_a_link() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?1000h"]);
        for button in [1, 2] {
            let acts = point(
                &mut app,
                on,
                Modes::default(),
                (MouseKind::Down, button, crate::termio::CTRL),
                (3, 3),
            );
            assert_eq!(acts, vec![], "button {button}");
        }
    }

    #[test]
    fn a_wide_title_never_pushes_the_waiting_count_off_the_bar() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        for title in [
            "\u{6f22}".repeat(60),
            "w".repeat(200),
            "\u{1f600}".repeat(40),
        ] {
            let mut vt = AlacrittyTerminal::new(Size { cols: 58, rows: 28 });
            vt.feed(format!("\x1b]0;{title}\x07").as_bytes());
            let bar = draw(&app, &rows, Some(&vt), ColorMode::Mono)[0].clone();
            // The count of agents that wait is always there, at the bar's end, and the title is cut by display width to leave room.
            let note = bar.find("! tui-app-tabs-waiting count=1").expect(&bar);
            let cut = bar.find('\u{2026}').expect(&bar);
            assert!(cut < note, "{bar}");
        }
    }

    /// An event with the program's modes and whether a box covers the pane.
    fn handle_with(app: &mut App, ev: Event, prog: ProgramModes, covered: bool) -> Vec<Action> {
        let rows = rows();
        app.handle(
            ev,
            &Ctx {
                prog,
                covered,
                ..cx(&rows)
            },
        )
    }

    fn release_for(agent: &str, bytes: &[u8]) -> Vec<Action> {
        vec![Action::InputFor {
            agent: agent.to_string(),
            bytes: bytes.to_vec(),
        }]
    }

    #[test]
    fn the_wheel_in_the_middle_of_a_press_does_not_lose_the_release() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?1002h\x1b[?1006h"]);
        let m = Modes::default();
        point(&mut app, on, m, (MouseKind::Down, 0, 0), (1, 1));
        assert_eq!(
            point(&mut app, on, m, (MouseKind::ScrollUp, 0, 0), (1, 1)),
            input(b"\x1b[<64;2;2M")
        );
        assert_eq!(
            point(&mut app, on, m, (MouseKind::Up, 0, 0), (1, 1)),
            input(b"\x1b[<0;2;2m")
        );
    }

    #[test]
    fn a_press_the_program_has_gets_its_release_when_the_palette_opens() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?1002h\x1b[?1006h"]);
        point(
            &mut app,
            on,
            Modes::default(),
            (MouseKind::Down, 0, 0),
            (1, 1),
        );
        point(
            &mut app,
            on,
            Modes::default(),
            (MouseKind::Drag, 0, 0),
            (4, 2),
        );
        let acts = handle_with(&mut app, Event::Key(Key::Alt('k')), on, false);
        assert!(app.palette.is_some());
        // Where it last was, no modifiers, for the pane that had the press.
        assert_eq!(acts, release_for("mac/agent-1", b"\x1b[<0;5;3m"));
        // Only once.
        let again = handle_with(&mut app, Event::Key(Key::Char('x')), on, false);
        assert!(!again.iter().any(|a| matches!(a, Action::InputFor { .. })));
    }

    #[test]
    fn a_press_the_program_has_gets_its_release_when_another_tab_comes_to_the_front() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        key(&mut app, &rows, Key::Ctrl(']'));
        key(&mut app, &rows, Key::Down);
        key(&mut app, &rows, Key::Enter);
        let on = program(&[b"\x1b[?1000h\x1b[?1006h"]);
        point(
            &mut app,
            on,
            Modes::default(),
            (MouseKind::Down, 0, 0),
            (2, 1),
        );
        let acts = handle_with(&mut app, Event::Key(Key::Alt('1')), on, false);
        assert_eq!(app.active_agent(), Some("mac/agent-1"));
        // To the pane that had the press (the second tab), not the one now in front.
        assert_eq!(acts, release_for("mac/agent-2", b"\x1b[<0;3;2m"));
    }

    #[test]
    fn a_press_the_program_has_gets_its_release_when_a_box_covers_the_pane() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?1002h"]);
        point(
            &mut app,
            on,
            Modes::default(),
            (MouseKind::Down, 0, 0),
            (1, 1),
        );
        let pane = app.areas(AREA).terminal;
        let click = Event::Mouse(Mouse {
            kind: MouseKind::Drag,
            col: pane.x + 3,
            row: pane.y + 3,
            ..Default::default()
        });
        let acts = handle_with(&mut app, click, on, true);
        // Default encoding: ESC [ M, button 3 + 32, column 2 + 32, row 2 + 32.
        assert_eq!(acts, release_for("mac/agent-1", b"\x1b[M#\"\""));
        // The box's own event is not the program's: with the press gone, a drag under it sends nothing.
        let acts = handle_with(
            &mut app,
            Event::Mouse(Mouse {
                kind: MouseKind::Down,
                col: pane.x + 1,
                row: pane.y + 1,
                ..Default::default()
            }),
            on,
            true,
        );
        assert!(
            !acts.iter().any(|a| matches!(a, Action::Input(_))),
            "{acts:?}"
        );
    }

    #[test]
    fn a_press_the_program_has_gets_its_release_when_the_mouse_is_given_back() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?1000h\x1b[?1006h"]);
        point(
            &mut app,
            on,
            Modes::default(),
            (MouseKind::Down, 0, 0),
            (1, 1),
        );
        let acts = handle_with(&mut app, Event::Key(Key::Alt('m')), on, false);
        assert!(!app.mouse);
        assert_eq!(
            acts.last(),
            release_for("mac/agent-1", b"\x1b[<0;2;2m").first()
        );
    }

    #[test]
    fn no_release_is_sent_to_a_program_that_switched_the_mouse_off() {
        let mut app = open_one();
        let on = program(&[b"\x1b[?1000h\x1b[?1006h"]);
        point(
            &mut app,
            on,
            Modes::default(),
            (MouseKind::Down, 0, 0),
            (1, 1),
        );
        // The program switched it off; then the palette opens.
        let off = ProgramModes::default();
        let acts = handle_with(&mut app, Event::Key(Key::Alt('k')), off, false);
        assert!(
            !acts.iter().any(|a| matches!(a, Action::InputFor { .. })),
            "{acts:?}"
        );
    }

    #[test]
    fn a_drag_after_the_window_left_the_pane_no_rows_is_ignored() {
        let rows = rows();
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        let pane = app.areas(AREA).terminal;
        click(&mut app, &rows, MouseKind::Down, pane.x + 2, pane.y + 2);
        assert!(app.selection.is_some());
        // The window shrinks to two rows while the button is held: the pane has none left.
        let short = Rect::new(0, 0, 120, 2);
        let small = Ctx {
            area: short,
            ..cx(&rows)
        };
        app.handle(Event::Resize { cols: 120, rows: 2 }, &small);
        assert!(app.areas(short).terminal.is_empty());
        let drag = Event::Mouse(Mouse {
            kind: MouseKind::Drag,
            col: 1,
            row: 1,
            ..Default::default()
        });
        app.handle(drag, &small);
        let up = Event::Mouse(Mouse {
            kind: MouseKind::Up,
            col: 1,
            row: 1,
            ..Default::default()
        });
        assert_eq!(app.handle(up, &small), vec![], "nothing was dragged over");
    }

    /// M6.7: an agent that finished while it was not on screen has the check in its row's marker place until it is seen; "needs you"
    /// outranks it, and the label and state are where they always are.
    #[test]
    fn the_finished_mark_is_drawn_in_the_tree_until_it_is_seen() {
        let rows = rows();
        let mut app = App {
            finished_unseen: ["mac/agent-2".to_string(), "mac/agent-3".to_string()]
                .into_iter()
                .collect(),
            ..App::default()
        };
        let lines = draw(&app, &rows, None, ColorMode::Mono);
        let row = |lines: &[String], name: &str| {
            lines
                .iter()
                .find(|l| l.contains(name))
                .cloned()
                .unwrap_or_default()
        };
        assert!(row(&lines, "codex").starts_with("✓ codex"), "{lines:?}");
        assert!(row(&lines, "claude").starts_with("  claude"), "{lines:?}");
        // The third needs the user: its "!" stays, never the check.
        assert!(row(&lines, "shell").starts_with("! shell"), "{lines:?}");
        // Seen: the caller takes it out of the set, and the row is as before.
        app.finished_unseen.clear();
        let lines = draw(&app, &rows, None, ColorMode::Mono);
        assert!(row(&lines, "codex").starts_with("  codex"), "{lines:?}");
    }

    /// M6.7: what is on screen, for the mark: the active tab's agent; none with no tab.
    #[test]
    fn on_screen_is_the_agent_in_front() {
        let rows = rows();
        let mut app = App::default();
        assert!(app.on_screen(AREA).is_empty());
        key(&mut app, &rows, Key::Down);
        key(&mut app, &rows, Key::Enter);
        assert_eq!(app.on_screen(AREA), vec!["mac/agent-2".to_string()]);
    }

    /// M6.7: the palette offers to turn the bell off while it is on, and on while it is off; the caller keeps the setting.
    #[test]
    fn the_palette_turns_the_bell_off_and_on() {
        let rows = rows();
        for (bell, offered, other) in [
            (true, "tui-app-cmd-bell-off", "tui-app-cmd-bell-on"),
            (false, "tui-app-cmd-bell-on", "tui-app-cmd-bell-off"),
        ] {
            let mut app = App {
                bell,
                ..App::default()
            };
            key(&mut app, &rows, Key::Ctrl('k'));
            for c in "cmd-bell".chars() {
                key(&mut app, &rows, Key::Char(c));
            }
            let labels: Vec<String> = app
                .commands(&cx(&rows))
                .into_iter()
                .map(|(_, l)| l)
                .collect();
            assert_eq!(labels, vec![offered.to_string()], "{other}");
            assert_eq!(key(&mut app, &rows, Key::Enter), vec![Action::ToggleBell]);
            assert!(app.palette.is_none());
        }
    }
}

/// ADR-0113 in the shell: a theme colours the parts of the window and its chrome, and never what needs the user.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod theme_tests {
    use super::*;
    use crate::theme::map::{Borders, Shell};
    use crate::theme::{built_ins, every_look, file::read_text, Scheme};
    use ratatui::buffer::Buffer;
    use ratatui::Terminal as Tui;

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        width: 100,
        height: 24,
    };

    fn text(id: &str, _: &[(&str, Arg)]) -> String {
        id.to_string()
    }

    fn rows() -> Vec<Row> {
        ["claude", "codex", "shell"]
            .iter()
            .enumerate()
            .map(|(i, name)| Row {
                id: format!("mac/agent-{}", i + 1),
                label: (*name).to_string(),
                state: if i == 2 {
                    "needs you".into()
                } else {
                    "idle".into()
                },
                needs_you: i == 2,
                terminal: true,
                header: false,
                group: false,
                request: i == 2,
                request_always: false,
                approval: String::new(),
                running: true,
            })
            .collect()
    }

    fn shell(id: &str, mode: ColorMode) -> Shell {
        let b = built_ins().into_iter().find(|b| b.id == id).unwrap();
        Shell::new(&b.theme, b.scheme, mode).unwrap()
    }

    /// The window with two tabs open (the one in front does not need the user, the other does) and a request's box on top.
    fn frame(look: Option<Shell>, colors: ColorMode, dialog: Option<&[String]>) -> (App, Buffer) {
        frame_in_front(look, colors, dialog, 0)
    }

    /// ADR-0113 amendment: with a frame colour, the tab in front is followed by a block in that colour, where a space was (so the
    /// tabs keep their columns); without one, or on a terminal without colours, the space stays.
    #[test]
    fn the_tab_in_front_carries_its_machines_frame_colour() {
        let rows = rows();
        let app = App {
            tabs: vec!["mac/agent-1".into(), "mac/agent-2".into()],
            active: 0,
            selected: 0,
            ..App::default()
        };
        let tabs_row = |frame, colors| {
            let mut tui =
                Tui::new(ratatui::backend::TestBackend::new(AREA.width, AREA.height)).unwrap();
            let details = vec![String::new()];
            let text = |_: &str, _: &[(&str, agora_i18n::Arg)]| String::new();
            tui.draw(|f| {
                app.draw(
                    f,
                    &Screen {
                        rows: &rows,
                        terminal: None,
                        details: &details,
                        notice: "",
                        panels: None,
                        no_screen: None,
                        conversation: None,
                        dialog: None,
                        note: None,
                        tiles: &[],
                        frame,
                        projects: None,
                        activity: None,
                        colors,
                        t: &text,
                    },
                );
            })
            .unwrap();
            let buf = tui.backend().buffer().clone();
            let y = app.areas(AREA).tabs.y;
            (0..AREA.width)
                .map(|x| (buf[(x, y)].symbol().to_string(), buf[(x, y)].fg))
                .collect::<Vec<_>>()
        };
        let teal = crate::machine_colour::MachineColour::Teal;
        let with = tabs_row(Some(teal), ColorMode::Full);
        let blocks: Vec<_> = with.iter().filter(|(c, _)| c == "\u{258c}").collect();
        assert_eq!(blocks.len(), 1, "{with:?}");
        assert_eq!(blocks[0].1, teal.color(ColorMode::Full).unwrap());
        let without = tabs_row(None, ColorMode::Full);
        assert!(!without.iter().any(|(c, _)| c == "\u{258c}"));
        // The block takes the space's place: everything after it is where it was.
        let symbols = |r: &[(String, Color)]| {
            r.iter()
                .map(|(c, _)| c.replace('\u{258c}', " "))
                .collect::<String>()
        };
        assert_eq!(symbols(&with), symbols(&without));
        assert!(!tabs_row(Some(teal), ColorMode::Mono)
            .iter()
            .any(|(c, _)| c == "\u{258c}"));
    }

    /// t-571: a project heading's name is drawn in its project's colour; the machine's heading and a heading without one keep theirs.
    #[test]
    fn a_project_heading_takes_its_projects_colour() {
        let row = |id: &str, label: &str, header: bool, group: bool| Row {
            id: id.into(),
            label: label.into(),
            state: String::new(),
            needs_you: false,
            terminal: false,
            header,
            group,
            request: false,
            request_always: false,
            approval: String::new(),
            running: true,
        };
        let rows = vec![
            row("mac", "\u{25cf} mac", true, false),
            row("mac#alpha", "  alpha/", true, true),
            row("mac/agent-1", " claude", false, false),
            row("mac#beta", "  beta/", true, true),
            row("mac/agent-2", " codex", false, false),
        ];
        let app = App::default();
        let teal = crate::machine_colour::MachineColour::Teal;
        let projects: std::collections::HashMap<_, _> = [("mac#alpha".to_string(), teal)].into();
        let colour_of = |projects, colors, label: &str| {
            let mut tui =
                Tui::new(ratatui::backend::TestBackend::new(AREA.width, AREA.height)).unwrap();
            let details = vec![String::new()];
            let text = |_: &str, _: &[(&str, agora_i18n::Arg)]| String::new();
            tui.draw(|f| {
                app.draw(
                    f,
                    &Screen {
                        rows: &rows,
                        terminal: None,
                        details: &details,
                        notice: "",
                        panels: None,
                        no_screen: None,
                        conversation: None,
                        dialog: None,
                        note: None,
                        tiles: &[],
                        frame: None,
                        projects,
                        activity: None,
                        colors,
                        t: &text,
                    },
                );
            })
            .unwrap();
            let buf = tui.backend().buffer().clone();
            let tree = app.areas(AREA).tree;
            let first = label.trim().chars().next().unwrap().to_string();
            (tree.y..tree.y + tree.height)
                .find_map(|y| {
                    let line: String = (tree.x..tree.x + tree.width)
                        .map(|x| buf[(x, y)].symbol().to_string())
                        .collect();
                    let at = line.find(label.trim())?;
                    let x = tree.x + u16::try_from(line[..at].chars().count()).unwrap();
                    assert_eq!(buf[(x, y)].symbol(), first);
                    Some(buf[(x, y)].fg)
                })
                .unwrap()
        };
        let alpha = colour_of(Some(&projects), ColorMode::Full, "alpha/");
        assert_eq!(alpha, teal.color(ColorMode::Full).unwrap());
        assert_ne!(colour_of(Some(&projects), ColorMode::Full, "beta/"), alpha);
        assert_ne!(colour_of(None, ColorMode::Full, "alpha/"), alpha);
        // A terminal without colours draws no colour at all.
        assert_eq!(
            colour_of(Some(&projects), ColorMode::Mono, "alpha/"),
            colour_of(None, ColorMode::Mono, "alpha/")
        );
    }

    /// [`frame`] with tab `active` in front (1: the tab of the agent that needs the user).
    fn frame_in_front(
        look: Option<Shell>,
        colors: ColorMode,
        dialog: Option<&[String]>,
        active: usize,
    ) -> (App, Buffer) {
        let rows = rows();
        let app = App {
            tabs: vec!["mac/agent-1".into(), "mac/agent-3".into()],
            active,
            selected: 1,
            look,
            ..App::default()
        };
        let mut tui =
            Tui::new(ratatui::backend::TestBackend::new(AREA.width, AREA.height)).unwrap();
        let details = vec!["Machine: mac".to_string()];
        tui.draw(|f| {
            app.draw(
                f,
                &Screen {
                    rows: &rows,
                    terminal: None,
                    details: &details,
                    notice: "",
                    panels: None,
                    no_screen: None,
                    conversation: None,
                    dialog,
                    note: None,
                    tiles: &[],
                    frame: None,
                    projects: None,
                    activity: None,
                    colors,
                    t: &text,
                },
            );
        })
        .unwrap();
        let buf = tui.backend().buffer().clone();
        (app, buf)
    }

    fn row_text(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width)
            .map(|x| buf[(x, y)].symbol().to_string())
            .collect()
    }

    /// The cells of `needle` on row `y` (by display column: these are ASCII).
    fn cells_of(buf: &Buffer, y: u16, needle: &str) -> Vec<(u16, u16)> {
        let row = row_text(buf, y);
        let at = row
            .find(needle)
            .unwrap_or_else(|| panic!("{needle:?} not in {row:?}"));
        let x0 = u16::try_from(row[..at].chars().count()).unwrap();
        (0..u16::try_from(needle.chars().count()).unwrap())
            .map(|i| (x0 + i, y))
            .collect()
    }

    /// ADR-0113 decision 3 and its verification: under any theme, the request's box and every "needs you" mark off the selected row
    /// are drawn exactly as without one: the same character, colours and attributes in every cell. (On the selected row the row's
    /// highlight is the accent instead of inverted; the mark keeps its colour and the terminal's own background there too.)
    #[test]
    fn the_request_box_and_the_needs_you_marks_are_the_same_under_every_theme() {
        let question = vec![
            "codex asks: run `rm -rf build`".to_string(),
            String::new(),
            "y allow · n deny".to_string(),
        ];
        for colors in [ColorMode::Full, ColorMode::Ansi256, ColorMode::Ansi16] {
            let (_, plain) = frame(None, colors, Some(&question));
            let (app, _) = frame(None, colors, None);
            let a = app.areas(AREA);
            let (box_rect, _) = dialog_layout(AREA, &question);
            // The tree row of the agent that needs the user (not the selected one), its tab, and the bar's count.
            let tree_y = a.tree.y + 2;
            let tab_y = a.tabs.y;
            let mut marks = cells_of(&plain, tree_y, "! ");
            marks.extend(cells_of(&plain, tree_y, "needs you"));
            marks.extend(cells_of(&plain, tab_y, "2 ! shell"));
            marks.extend(cells_of(&plain, tab_y, "! tui-app-tabs-waiting"));
            for (id, theme, scheme) in every_look() {
                let (_, themed) = frame(
                    Some(Shell::new(&theme, scheme, colors).unwrap()),
                    colors,
                    Some(&question),
                );
                for y in box_rect.y..box_rect.bottom() {
                    for x in box_rect.x..box_rect.right() {
                        assert_eq!(
                            themed[(x, y)],
                            plain[(x, y)],
                            "{} {colors:?}: the box at {x},{y}",
                            id
                        );
                    }
                }
                for &(x, y) in &marks {
                    assert_eq!(
                        themed[(x, y)],
                        plain[(x, y)],
                        "{} {colors:?}: needs you at {x},{y}",
                        id
                    );
                }
            }
            // The same holds for a theme file with its own terminal palette, regions and chrome.
            let harbour = read_text(include_str!("../theme/testdata/harbour.json"));
            let theme = harbour.theme().unwrap();
            for scheme in [Scheme::Dark, Scheme::Light] {
                let look = Shell::new(theme, scheme, colors).unwrap();
                let (_, themed) = frame(Some(look), colors, Some(&question));
                let (_, themed_plain) = frame(None, colors, Some(&question));
                for y in box_rect.y..box_rect.bottom() {
                    for x in box_rect.x..box_rect.right() {
                        assert_eq!(
                            themed[(x, y)],
                            themed_plain[(x, y)],
                            "harbour {scheme:?} {colors:?}: the box"
                        );
                    }
                }
            }
        }
    }

    /// Audit F1804: the tab in front whose agent needs the user keeps its "!" in the "needs you" style on the terminal's own background
    /// under every theme (the floor); the rest of its label is in the accent, so it still reads as the tab in front. Without a theme it
    /// is drawn as it always was.
    #[test]
    fn the_needs_you_mark_of_the_tab_in_front_keeps_the_floor_under_every_theme() {
        for colors in [ColorMode::Full, ColorMode::Ansi256, ColorMode::Ansi16] {
            let (app, plain) = frame_in_front(None, colors, None, 1);
            let tab_y = app.areas(AREA).tabs.y;
            let cells = cells_of(&plain, tab_y, "2 ! shell");
            let (mark, name) = (cells[2], cells[4]);
            let attention = attention_style(colors);
            for (id, theme, scheme) in every_look() {
                let look = Shell::new(&theme, scheme, colors).unwrap();
                let (_, themed) = frame_in_front(Some(look), colors, None, 1);
                let c = &themed[mark];
                assert_eq!(
                    (c.symbol(), c.fg, c.bg, c.modifier.contains(Modifier::BOLD)),
                    ("!", attention.fg.unwrap(), Color::Reset, true),
                    "{} {colors:?}: the mark of the tab in front",
                    id
                );
                assert_eq!(
                    themed[name].bg,
                    look.styles.chosen.bg.unwrap(),
                    "{} {colors:?}: the tab in front",
                    id
                );
            }
            // Without a theme, the tab in front is inverted as before themes, its mark too.
            assert!(plain[mark].modifier.contains(Modifier::REVERSED));
            assert_eq!(
                (plain[mark].fg, plain[mark].bg),
                (Color::Reset, Color::Reset)
            );
        }
    }

    /// Audit F1804 in a tiled layout (ADR-0068): the pane in focus has the keyboard, so its bar is in the accent; the "!" of its tab in
    /// front (a group of tabs) and of a pane's own name (no tabs) keeps the "needs you" style on the terminal's own background.
    #[test]
    fn the_needs_you_mark_in_a_tiled_bar_in_focus_keeps_the_floor_under_every_theme() {
        let mut rows = rows();
        for r in &mut rows {
            r.needs_you = true;
            r.state = "needs you".into();
        }
        let first = rows[0].clone();
        rows.extend((4..=5).map(|i| Row {
            id: format!("mac/agent-{i}"),
            label: format!("agent{i}"),
            ..first.clone()
        }));
        let draw = |look: Option<Shell>, colors: ColorMode, focus: usize| -> Buffer {
            let mut app = App {
                look,
                ..App::default()
            };
            // 2 x 2 with five agents: agent-5 is a tab behind agent-4 in the last pane.
            app.layout_act(layout_engine::Action::Preset {
                preset: Preset::TwoByTwo,
                agents: rows.iter().map(|r| r.id.clone()).collect(),
            });
            let ids: Vec<String> = layout_tree::panes_of(&app.workspace().layout.root)
                .iter()
                .map(|p| p.id.clone())
                .collect();
            app.layout_act(layout_engine::Action::Activate {
                pane: ids[focus].clone(),
            });
            app.layout_act(layout_engine::Action::Focus {
                pane: ids[focus].clone(),
            });
            app.focus = Focus::Terminal;
            let mut tui =
                Tui::new(ratatui::backend::TestBackend::new(AREA.width, AREA.height)).unwrap();
            let details: Vec<String> = Vec::new();
            tui.draw(|f| {
                app.draw(
                    f,
                    &Screen {
                        rows: &rows,
                        terminal: None,
                        details: &details,
                        notice: "",
                        panels: None,
                        no_screen: None,
                        conversation: None,
                        dialog: None,
                        note: None,
                        tiles: &[],
                        frame: None,
                        projects: None,
                        activity: None,
                        colors,
                        t: &text,
                    },
                );
            })
            .unwrap();
            tui.backend().buffer().clone()
        };
        let find = |buf: &Buffer, needle: &str| -> (u16, u16) {
            (0..buf.area.height)
                .find_map(|y| {
                    let row: String = (0..buf.area.width)
                        .map(|x| buf[(x, y)].symbol().to_string())
                        .collect();
                    row.find(needle)
                        .map(|at| (u16::try_from(row[..at].chars().count()).unwrap(), y))
                })
                .unwrap_or_else(|| panic!("{needle:?} not drawn"))
        };
        for colors in [ColorMode::Full, ColorMode::Ansi256, ColorMode::Ansi16] {
            let attention = attention_style(colors);
            for (id, theme, scheme) in every_look() {
                let look = Shell::new(&theme, scheme, colors).unwrap();
                // The last pane in focus, its tab in front being agent-5's (tabs of a group); then the first pane (its own name, which
                // the bar starts with a space: the agents list has "! claude" too).
                for (focus, needle, at) in [(4, "! 2:agent5", 0), (0, " ! claude", 1)] {
                    let buf = draw(Some(look), colors, focus);
                    let (x, y) = find(&buf, needle);
                    let x = x + at;
                    let c = &buf[(x, y)];
                    assert_eq!(
                        (c.symbol(), c.fg, c.bg, c.modifier.contains(Modifier::BOLD)),
                        ("!", attention.fg.unwrap(), Color::Reset, true),
                        "{} {colors:?} {needle}: the mark in the bar in focus",
                        id
                    );
                    assert_eq!(
                        buf[(x + 3, y)].bg,
                        look.styles.chosen.bg.unwrap(),
                        "{} {colors:?} {needle}: the bar in focus",
                        id
                    );
                }
            }
        }
    }

    #[test]
    fn a_theme_colours_the_parts_of_the_window() {
        let look = shell("slate", ColorMode::Full);
        let (app, buf) = frame(Some(look), ColorMode::Full, None);
        let a = app.areas(AREA);
        let bg = |x: u16, y: u16| buf[(x, y)].bg;
        assert_eq!(
            bg(a.terminal.x + 5, a.terminal.y + 5),
            look.styles.base.fill.bg.unwrap()
        );
        assert_eq!(
            bg(a.tree.x + 20, a.tree.bottom() - 1),
            look.styles.tree.fill.bg.unwrap()
        );
        assert_eq!(
            bg(a.footer.right() - 1, a.footer.y),
            look.styles.footer.fill.bg.unwrap()
        );
        // The selected row is in the accent, not inverted.
        let sel = &buf[(a.tree.x + 3, a.tree.y + 1)];
        assert_eq!(sel.bg, look.styles.chosen.bg.unwrap());
        assert!(!sel.modifier.contains(Modifier::REVERSED));
        // Its secondary text (the state) takes the text on the accent, not the secondary colour that may not read on the accent.
        assert_eq!(
            buf[(a.tree.right() - 1, a.tree.y + 1)].fg,
            look.styles.chosen.fg.unwrap()
        );
        // Without a theme nothing is filled: the terminal's own colours.
        let (_, plain) = frame(None, ColorMode::Full, None);
        assert_eq!(plain[(a.terminal.x + 5, a.terminal.y + 5)].bg, Color::Reset);
    }

    #[test]
    fn the_chrome_moves_through_the_areas() {
        let read = |chrome: &str| {
            let t = format!(
                r#"{{"agora-theme": 2, "name": "x", "inherits": "dark", "chrome": {chrome}}}"#
            );
            let r = read_text(&t);
            Shell::new(r.theme().unwrap(), Scheme::Dark, ColorMode::Full).unwrap()
        };
        let plain = App::default().areas(AREA);
        let with = |look: Shell| App {
            look: Some(look),
            ..App::default()
        };
        // A theme with today's chrome leaves every area where it was.
        assert_eq!(with(read("{}")).areas(AREA), plain);
        // Always: a line under the tab bar and above the footer; the terminal is a row shorter at each.
        let always = with(read(r#"{"pane-borders": "always"}"#));
        let a = always.areas(AREA);
        assert_eq!(a.tab_rule.map(|r| r.y), Some(plain.tabs.y + 1));
        assert_eq!(a.footer_rule.map(|r| r.y), Some(plain.footer.y - 1));
        assert_eq!(
            (a.terminal.y, a.terminal.height),
            (plain.terminal.y + 1, plain.terminal.height - 2)
        );
        assert_eq!(always.look.unwrap().chrome.borders, Borders::Always);
        let (_, buf) = frame(always.look, ColorMode::Full, None);
        assert_eq!(
            buf[(a.terminal.x + 1, a.tab_rule.unwrap().y)].symbol(),
            "\u{2500}"
        );
        // Roomy: a column clear on each side of the tree's and the inspector's text; the dividers stay where they were.
        let roomy = with(read(r#"{"density": "roomy"}"#)).areas(AREA);
        assert_eq!(
            (roomy.tree.x, roomy.tree.width),
            (plain.tree.x + 1, plain.tree.width - 2)
        );
        assert_eq!(roomy.tree_box, plain.tree);
        assert_eq!(
            (roomy.tree_divider, roomy.terminal),
            (plain.tree_divider, plain.terminal)
        );
        // Off, or a gap: the divider column is blank; a heavy line is drawn heavy.
        for (chrome, glyph) in [
            (r#"{"pane-borders": "off"}"#, " "),
            (r#"{"pane-gap": 6}"#, " "),
            (r#"{"line-width": 2}"#, "\u{2503}"),
            ("{}", "\u{2502}"),
        ] {
            let (_, buf) = frame(Some(read(chrome)), ColorMode::Full, None);
            assert_eq!(
                buf[(plain.tree_divider.unwrap(), 3)].symbol(),
                glyph,
                "{chrome}"
            );
        }
    }

    /// M6.7: the finished mark is the Finished green (the terminal's own without a theme, the theme's `state-finished` under one), plain in
    /// monochrome, never the attention style; on the selected row under a theme it takes the row's own colours.
    #[test]
    fn the_finished_mark_is_green_and_never_the_attention_colour() {
        let rows = rows();
        for colors in [
            ColorMode::Full,
            ColorMode::Ansi256,
            ColorMode::Ansi16,
            ColorMode::Mono,
        ] {
            // A theme is not used without colours.
            let themed = (colors != ColorMode::Mono).then(|| shell("slate", colors));
            for look in std::iter::once(None).chain(themed.map(Some)) {
                let app = App {
                    finished_unseen: ["mac/agent-2".to_string(), "mac/agent-1".to_string()]
                        .into_iter()
                        .collect(),
                    // The first row is selected.
                    selected: 0,
                    look,
                    ..App::default()
                };
                let mut tui =
                    Tui::new(ratatui::backend::TestBackend::new(AREA.width, AREA.height)).unwrap();
                tui.draw(|f| {
                    app.draw(
                        f,
                        &Screen {
                            rows: &rows,
                            terminal: None,
                            details: &[],
                            notice: "",
                            panels: None,
                            no_screen: None,
                            conversation: None,
                            dialog: None,
                            note: None,
                            tiles: &[],
                            frame: None,
                            projects: None,
                            activity: None,
                            colors,
                            t: &text,
                        },
                    );
                })
                .unwrap();
                let buf = tui.backend().buffer().clone();
                let y = (0..buf.area.height)
                    .find(|&y| row_text(&buf, y).contains("codex"))
                    .unwrap();
                let x = u16::try_from(row_text(&buf, y).chars().position(|c| c == '✓').unwrap())
                    .unwrap();
                let cell = &buf[(x, y)];
                let want = finished_style(colors, look.as_ref());
                assert_eq!(
                    cell.fg,
                    want.fg.unwrap_or(Color::Reset),
                    "{colors:?} {}",
                    look.is_some()
                );
                if colors == ColorMode::Mono {
                    // Without colours the check alone says it: plain, where "needs you" is bold.
                    assert!(!cell.modifier.contains(Modifier::BOLD));
                } else {
                    assert_ne!(cell.fg, attention_style(colors).fg.unwrap_or(Color::Reset));
                    assert_ne!(cell.fg, Color::Reset);
                }
                // The selected row's mark under a theme: the row's own colours (the accent's text), not the green.
                if look.is_some() {
                    let y0 = (0..buf.area.height)
                        .find(|&y| row_text(&buf, y).contains("claude"))
                        .unwrap();
                    let x0 =
                        u16::try_from(row_text(&buf, y0).chars().position(|c| c == '✓').unwrap())
                            .unwrap();
                    let label = cells_of(&buf, y0, "claude")[0];
                    assert_eq!(buf[(x0, y0)].fg, buf[label].fg);
                }
            }
        }
    }
}

/// ADR-0068 rung 5: the layout in the app shell.
#[cfg(test)]
mod layout_tests {
    use super::*;
    use crate::layout::tree::panes_of;
    use agora_vt::{AlacrittyTerminal, Size};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal as Tui;
    use std::fmt::Write as _;

    fn text(id: &str, args: &[(&str, Arg)]) -> String {
        let mut s = id.to_string();
        for (k, v) in args {
            let v = match v {
                Arg::Num(n) => n.to_string(),
                Arg::Str(s) => s.clone(),
                #[allow(unreachable_patterns)]
                _ => String::new(),
            };
            let _ = write!(s, " {k}={v}");
        }
        s
    }

    fn rows(n: usize) -> Vec<Row> {
        (1..=n)
            .map(|i| Row {
                id: format!("mac/agent-{i}"),
                label: format!("agent{i}"),
                state: "idle".into(),
                needs_you: false,
                terminal: true,
                header: false,
                group: false,
                request: false,
                request_always: false,
                approval: String::new(),
                running: true,
            })
            .collect()
    }

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        width: 120,
        height: 30,
    };

    fn cx(rows: &[Row], area: Rect) -> Ctx<'_> {
        Ctx {
            rows,
            area,
            modes: Modes::default(),
            prog: ProgramModes::default(),
            covered: false,
            t: &text,
        }
    }

    fn key(app: &mut App, rows: &[Row], k: Key) -> Vec<Action> {
        app.handle(Event::Key(k), &cx(rows, AREA))
    }

    fn click(app: &mut App, rows: &[Row], col: u16, row: u16) -> Vec<Action> {
        app.handle(
            Event::Mouse(Mouse {
                kind: MouseKind::Down,
                col,
                row,
                ..Default::default()
            }),
            &cx(rows, AREA),
        )
    }

    fn agents(app: &App) -> Vec<String> {
        panes_of(&app.workspace().layout.root)
            .iter()
            .map(|p| p.bound_agent().unwrap_or(&p.panel).to_string())
            .collect()
    }

    fn pane_ids(app: &App) -> Vec<String> {
        panes_of(&app.workspace().layout.root)
            .iter()
            .map(|p| p.id.clone())
            .collect()
    }

    #[test]
    fn a_digit_in_the_list_applies_a_preset_and_one_goes_back_to_the_tabs() {
        let rows = rows(3);
        let mut app = App::default();
        // The tabs open before tiling come first, then the other agents with a terminal.
        key(&mut app, &rows, Key::Down);
        key(&mut app, &rows, Key::Enter);
        key(&mut app, &rows, Key::Ctrl(']'));
        assert_eq!(app.tabs, ["mac/agent-2"]);
        key(&mut app, &rows, Key::Char('4'));
        assert!(app.tiled.is_some());
        assert!(app.tabs.is_empty());
        assert_eq!(
            agents(&app),
            ["mac/agent-2", "mac/agent-1", "mac/agent-3", "empty"]
        );
        assert_eq!(
            layout_engine::preset_of(&app.workspace().layout.root),
            Some(Preset::TwoByTwo)
        );
        for (c, preset) in [
            ('2', Preset::TwoByOne),
            ('3', Preset::OneByTwo),
            ('5', Preset::Focus),
            ('6', Preset::ThreeByTwo),
        ] {
            key(&mut app, &rows, Key::Char(c));
            assert_eq!(
                layout_engine::preset_of(&app.workspace().layout.root),
                Some(preset),
                "{c}"
            );
        }
        // 1x1 is one tab group of agents: the tabs as before layouts.
        key(&mut app, &rows, Key::Char('1'));
        assert!(app.tiled.is_none());
        assert_eq!(app.tabs, ["mac/agent-2", "mac/agent-1", "mac/agent-3"]);
        // Digits never reach the caller as letters.
        assert!(!key(&mut app, &rows, Key::Char('2'))
            .iter()
            .any(|a| matches!(a, Action::Command(_))));
    }

    #[test]
    fn a_click_moves_the_keyboard_to_a_pane_and_enter_shows_an_agent_there() {
        let rows = rows(3);
        let mut app = App::default();
        key(&mut app, &rows, Key::Enter);
        key(&mut app, &rows, Key::Ctrl(']'));
        key(&mut app, &rows, Key::Char('2'));
        // Three agents in two panes: agent-1 alone, agent-2 and agent-3 as tabs in the second.
        assert_eq!(agents(&app), ["mac/agent-1", "mac/agent-2", "mac/agent-3"]);
        let placement = app.placement(AREA).unwrap_or_default();
        assert_eq!(placement.panes.len(), 2);
        let right = placement.panes[1].body;
        click(&mut app, &rows, right.x + 2, right.y + 2);
        assert_eq!(app.active_agent(), Some("mac/agent-2"));
        assert_eq!(app.focus, Focus::Terminal);
        // A click on the second tab in that pane's bar brings it to the front.
        let bar = placement.panes[1].bar;
        let tabs = crate::layout::view::bar_items(
            &placement.panes[1],
            &panes_of(&app.workspace().layout.root),
            &crate::layout::view::Tiles {
                rows: &rows,
                terminals: &[],
                bindings: &Bindings::default(),
                focus: None,
                keyboard: false,
                zoomed: false,
                panels: None,
                t: &text,
            },
        );
        let first = u16::try_from(tabs[0].1.chars().count()).unwrap_or(0);
        click(&mut app, &rows, bar.x + first + 1, bar.y);
        assert_eq!(app.active_agent(), Some("mac/agent-3"));
        // Typing goes to the agent of the pane in focus.
        assert_eq!(
            key(&mut app, &rows, Key::Char('x')),
            vec![Action::Input(b"x".to_vec())]
        );
        // Back in the list, the first pane, and Enter on an agent already shown brings it to the front where it is.
        key(&mut app, &rows, Key::Ctrl(']'));
        key(&mut app, &rows, Key::Char('h'));
        assert_eq!(app.active_agent(), Some("mac/agent-1"));
        app.selected = 1;
        key(&mut app, &rows, Key::Enter);
        assert_eq!(app.active_agent(), Some("mac/agent-2"));
        assert_eq!(agents(&app).len(), 3);
    }

    #[test]
    fn enter_fills_the_empty_pane_in_focus_and_w_closes_the_pane() {
        let rows = rows(4);
        let mut app = App::default();
        app.layout_act(layout_engine::Action::Preset {
            preset: Preset::TwoByTwo,
            agents: vec!["mac/agent-1".into()],
        });
        let ids = pane_ids(&app);
        app.layout_act(layout_engine::Action::Focus {
            pane: ids[3].clone(),
        });
        app.selected = 3;
        key(&mut app, &rows, Key::Enter);
        assert_eq!(
            agents(&app),
            ["mac/agent-1", "empty", "empty", "mac/agent-4"]
        );
        assert_eq!(pane_ids(&app), ids, "the pane keeps its id");
        assert_eq!(app.active_agent(), Some("mac/agent-4"));
        key(&mut app, &rows, Key::Ctrl(']'));
        // w closes the pane in focus; the agent keeps running (the caller says so).
        let acts = key(&mut app, &rows, Key::Char('w'));
        assert_eq!(acts.first(), Some(&Action::Close("mac/agent-4".into())));
        assert_eq!(agents(&app), ["mac/agent-1", "empty", "empty"]);
    }

    #[test]
    fn z_maximizes_the_pane_in_focus_and_restores_the_layout() {
        let rows = rows(4);
        let mut app = App::default();
        key(&mut app, &rows, Key::Char('4'));
        let before = app.workspace().layout;
        key(&mut app, &rows, Key::Char('l'));
        key(&mut app, &rows, Key::Char('z'));
        let placement = app.placement(AREA).unwrap_or_default();
        assert_eq!(placement.panes.len(), 1);
        assert_eq!(app.active_agent(), Some("mac/agent-2"));
        // The one pane takes the whole middle.
        assert_eq!(placement.panes[0].body, Rect::new(29, 1, 91, 28));
        key(&mut app, &rows, Key::Char('z'));
        assert_eq!(app.workspace().layout, before);
        assert_eq!(app.placement(AREA).map(|p| p.panes.len()), Some(4));
    }

    /// ADR-0068 decision 7: only the panes on screen are watched.
    /// M6.7: on screen, for the finished mark, is every agent drawn in a visible pane of a tiled layout (a chat agent's too, which has
    /// no terminal to watch) and the agent in focus; never a tab behind another, a pane hidden by a maximized one, or another panel.
    #[test]
    fn on_screen_in_a_tiled_layout_is_every_visible_agent() {
        let rows = rows(5);
        let mut app = App::default();
        key(&mut app, &rows, Key::Char('4'));
        let sorted = |mut v: Vec<String>| {
            v.sort();
            v
        };
        // agent-5 is a tab behind agent-4.
        assert_eq!(
            sorted(app.on_screen(AREA)),
            ["mac/agent-1", "mac/agent-2", "mac/agent-3", "mac/agent-4"]
        );
        // Maximized: the one in focus.
        let focus = app.active_agent().map(str::to_string).unwrap_or_default();
        key(&mut app, &rows, Key::Char('z'));
        assert_eq!(app.on_screen(AREA), [focus]);
        key(&mut app, &rows, Key::Char('z'));
        // A pane of another panel shows no agent.
        let first = pane_ids(&app)[0].clone();
        app.layout_act(layout_engine::Action::Bind {
            pane: first,
            bind: None,
            panel: Some("approvals".into()),
        });
        assert!(!app.on_screen(AREA).contains(&"mac/agent-1".to_string()));
    }

    #[test]
    fn only_the_panes_on_screen_are_watched() {
        let rows = rows(5);
        let mut app = App::default();
        key(&mut app, &rows, Key::Char('4'));
        let all = |_: &str| true;
        let watched = |app: &App, area: Rect| -> Vec<String> {
            app.tile_streams(area, all)
                .into_iter()
                .map(|(a, _)| a)
                .collect()
        };
        // agent-5 is a tab behind agent-4.
        assert_eq!(
            watched(&app, AREA),
            ["mac/agent-1", "mac/agent-2", "mac/agent-3", "mac/agent-4"]
        );
        let behind = pane_ids(&app)[4].clone();
        app.layout_act(layout_engine::Action::Activate { pane: behind });
        assert_eq!(
            watched(&app, AREA),
            ["mac/agent-1", "mac/agent-2", "mac/agent-3", "mac/agent-5"]
        );
        // Maximized: one.
        key(&mut app, &rows, Key::Char('z'));
        assert_eq!(watched(&app, AREA), ["mac/agent-5"]);
        key(&mut app, &rows, Key::Char('z'));
        // A window too small to tile: the pane in focus only.
        let small = Rect::new(0, 0, 50, 12);
        assert_eq!(watched(&app, small), ["mac/agent-5"]);
        // An agent with no terminal (a chat) and a pane of another panel are not watched.
        let first = pane_ids(&app)[0].clone();
        app.layout_act(layout_engine::Action::Bind {
            pane: first,
            bind: None,
            panel: Some("approvals".into()),
        });
        let no_chat = |a: &str| a != "mac/agent-2";
        let left: Vec<String> = app
            .tile_streams(AREA, no_chat)
            .into_iter()
            .map(|(a, _)| a)
            .collect();
        assert_eq!(left, ["mac/agent-3", "mac/agent-5"]);
        // The tabs (before any tiling): none; the active tab's terminal is the caller's as before.
        key(&mut app, &rows, Key::Char('1'));
        assert!(app.tile_streams(AREA, all).is_empty());
    }

    #[test]
    fn save_layout_as_asks_for_a_name_then_saves_under_it() {
        let rows = rows(2);
        let mut app = App::default();
        key(&mut app, &rows, Key::Char('2'));
        key(&mut app, &rows, Key::Ctrl('k'));
        for c in "cmd-save-as".chars() {
            key(&mut app, &rows, Key::Char(c));
        }
        assert!(key(&mut app, &rows, Key::Enter).is_empty());
        assert!(app.palette.as_ref().is_some_and(|p| p.naming));
        // A name that cannot be a file is not saved.
        key(&mut app, &rows, Key::Char('/'));
        assert!(key(&mut app, &rows, Key::Enter).is_empty());
        key(&mut app, &rows, Key::Ctrl('k'));
        for c in "cmd-save-as".chars() {
            key(&mut app, &rows, Key::Char(c));
        }
        key(&mut app, &rows, Key::Enter);
        for c in "Two".chars() {
            key(&mut app, &rows, Key::Char(c));
        }
        assert_eq!(
            key(&mut app, &rows, Key::Enter),
            vec![Action::SaveLayout("Two".into())]
        );
        assert!(app.palette.is_none());
        // Saved layouts are offered to use and to delete.
        app.saved_layouts = vec!["Two".into()];
        key(&mut app, &rows, Key::Ctrl('k'));
        for c in "cmd-use".chars() {
            key(&mut app, &rows, Key::Char(c));
        }
        assert_eq!(
            key(&mut app, &rows, Key::Enter),
            vec![Action::UseLayout("Two".into())]
        );
    }

    #[test]
    fn panes_that_follow_what_needs_you_show_a_different_agent_each() {
        let mut rows = rows(3);
        let mut app = App::default();
        key(&mut app, &rows, Key::Char('2'));
        let ids = pane_ids(&app);
        for id in &ids[..2] {
            app.layout_act(layout_engine::Action::Bind {
                pane: id.clone(),
                bind: Some(Bind::Follow(Follow::Attention)),
                panel: None,
            });
        }
        assert!(!app.settle_layout(&rows));
        rows[2].needs_you = true;
        rows[0].needs_you = true;
        assert!(app.settle_layout(&rows));
        app.layout_act(layout_engine::Action::Focus {
            pane: ids[0].clone(),
        });
        assert_eq!(app.active_agent(), Some("mac/agent-1"));
        app.layout_act(layout_engine::Action::Focus {
            pane: ids[1].clone(),
        });
        assert_eq!(app.active_agent(), Some("mac/agent-3"));
    }

    fn screen(text: &str) -> AlacrittyTerminal {
        let mut vt = AlacrittyTerminal::new(Size { cols: 45, rows: 13 });
        vt.feed(text.as_bytes());
        vt
    }

    /// A 2 × 2 layout drawn: four panes, each with its bar and its own agent's screen, the line between the columns, and a panel this
    /// client cannot draw shown as a placeholder.
    #[test]
    fn a_two_by_two_layout_is_drawn_pane_by_pane() {
        let rows = rows(4);
        let mut app = App::default();
        key(&mut app, &rows, Key::Char('4'));
        let ids = pane_ids(&app);
        app.layout_act(layout_engine::Action::Bind {
            pane: ids[3].clone(),
            bind: None,
            panel: Some("theme".into()),
        });
        app.layout_act(layout_engine::Action::Focus {
            pane: ids[0].clone(),
        });
        let (one, two, three) = (
            screen("screen one"),
            screen("screen two"),
            screen("screen three"),
        );
        let tiles: Vec<(&str, &dyn Terminal)> = vec![
            ("mac/agent-2", &two as &dyn Terminal),
            ("mac/agent-3", &three as &dyn Terminal),
        ];
        let details: Vec<String> = Vec::new();
        let mut tui = match Tui::new(TestBackend::new(AREA.width, AREA.height)) {
            Ok(t) => t,
            Err(e) => panic!("{e}"),
        };
        let drawn = tui.draw(|f| {
            app.draw(
                f,
                &Screen {
                    rows: &rows,
                    terminal: Some(&one),
                    details: &details,
                    notice: "",
                    panels: None,
                    no_screen: None,
                    conversation: None,
                    dialog: None,
                    note: None,
                    tiles: &tiles,
                    frame: None,
                    projects: None,
                    activity: None,
                    colors: ColorMode::Mono,
                    t: &text,
                },
            );
        });
        assert!(drawn.is_ok());
        let buf = tui.backend().buffer().clone();
        let line = |y: u16| -> String {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        };
        // The middle starts after the tree (28) and its line; the panes are 45 columns with a line between them at 74, and the 29 rows
        // above the footer make two rows of panes, 15 and 14 (each a bar, then the screen).
        let (left, right) = (29usize, 75usize);
        let cell = |y: u16, x: usize, n: usize| line(y).chars().skip(x).take(n).collect::<String>();

        assert!(cell(0, left, 45).starts_with(" agent1"), "{:?}", line(0));
        assert!(cell(0, right, 45).starts_with(" agent2"), "{:?}", line(0));
        assert_eq!(cell(1, left, 12), "screen one  ");
        assert_eq!(cell(1, right, 12), "screen two  ");
        assert!(cell(15, left, 45).starts_with(" agent3"), "{:?}", line(15));
        assert!(
            cell(15, right, 45).starts_with(" tui-layout-panel-theme"),
            "{:?}",
            line(15)
        );
        assert_eq!(cell(16, left, 12), "screen three");
        // The panel this client cannot draw: its name and "open in the window".
        assert!(
            cell(16, right, 45).starts_with("tui-layout-elsewhere"),
            "{:?}",
            line(16)
        );
        assert!(
            cell(17, right, 45).starts_with("panel=tui-layout-panel-theme"),
            "{:?}",
            line(17)
        );
        // The tree marks the agents shown.
        assert!(line(0).starts_with("• agent1") && line(3).starts_with("  agent4"));
        for y in 0..29 {
            assert_eq!(line(y).chars().nth(74), Some('│'), "row {y}");
        }
        // The footer names the layout's keys.
        assert!(
            line(29).contains("tui-app-keys-tree-tiled"),
            "{:?}",
            line(29)
        );
    }

    #[test]
    fn narrow_notice_uses_the_space_above_the_footer_and_keeps_its_hint() -> Result<(), &'static str>
    {
        for locale in ["en", "tr"] {
            let catalog = super::app_tests::in_words(locale);
            let notice = catalog
                .render(
                    "tui-not-trusted",
                    &[
                        ("id", Arg::Str("device-demo".into())),
                        ("key", Arg::Str("x".repeat(64))),
                        ("fingerprint", Arg::Str("DEMO1234".into())),
                    ],
                )
                .ok_or("missing notice")?;
            let hint = catalog.render("tui-note-copy", &[]).ok_or("missing hint")?;
            let lines = [notice, hint.clone()];
            for width in [40, 80] {
                let area = note_area(Rect::new(0, 0, width, 23), &lines);
                let inner = usize::from(area.width - 4);
                let expected: Vec<_> = lines.iter().flat_map(|line| wrap(line, inner)).collect();
                assert_eq!(usize::from(area.height), expected.len() + 2);
                assert_eq!(note_rows(&lines, inner, expected.len()), expected);
                assert_eq!(area.bottom(), 23);
                let short = note_rows(&lines, inner, 5);
                let keys = wrap(&hint, inner);
                assert!(short.ends_with(&keys));
                assert!(short[short.len() - keys.len() - 1].ends_with('…'));
                assert!(short.iter().all(|l| text_width(l) <= inner));
            }
        }
        Ok(())
    }

    #[test]
    fn dialog_layout_and_note_area_handle_zero_sized_rect() {
        let (r, _) = dialog_layout(Rect::ZERO, &["hi".into()]);
        assert_eq!(r, Rect::ZERO);
        let n = note_area(Rect::ZERO, &["notice".into()]);
        assert_eq!(n, Rect::ZERO);
        assert!(note_rows(&["hint".into()], 1, 0).is_empty());
    }

    #[test]
    fn f362_dialog_line_at_u16_max_no_overflow() {
        let res = dialog_line_at(
            Rect {
                x: 0,
                y: u16::MAX - 3,
                width: 40,
                height: 6,
            },
            &["a".into(), "b".into()],
            10,
            u16::MAX - 1,
        );
        assert_eq!(res, Some(Some(0)));
    }

    #[test]
    fn f364_f365_chat_cursor_wide_width_and_welcome_u16_max() {
        let t: crate::render::Text<'_> = &|k, _| k.to_string();
        let mut app = App::default();
        app.tabs.push("n/a1".into());
        app.focus = Focus::Terminal;
        let conv = vec!["日本語".to_string()];
        let screen = Screen {
            rows: &[],
            terminal: None,
            details: &[],
            notice: "",
            no_screen: None,
            conversation: Some(&conv),
            dialog: None,
            note: None,
            tiles: &[],
            frame: None,
            projects: None,
            panels: None,
            activity: None,
            colors: ColorMode::default(),
            t,
        };
        let backend = ratatui::backend::TestBackend::new(80, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|f| {
                app.draw(f, &screen);
            })
            .unwrap();
        let term_area = app.areas(Rect::new(0, 0, 80, 24)).terminal;
        assert_eq!(
            terminal.get_cursor_position().ok(),
            Some(ratatui::layout::Position::new(term_area.x + 6, term_area.y))
        );

        let mut buf = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 80, 24));
        welcome(
            &screen,
            Rect::new(u16::MAX, u16::MAX, 80, 24),
            &mut buf,
            (
                ratatui::style::Style::default(),
                ratatui::style::Style::default(),
                ratatui::style::Style::default(),
            ),
        );
    }

    #[test]
    fn f367_shift_ctrl_click_stays_local() {
        let t: crate::render::Text<'_> = &|_, _| String::from("ok");
        let area = Rect::new(0, 0, 120, 40);
        let cx = Ctx {
            rows: &[],
            area,
            modes: Default::default(),
            prog: crate::termio::ProgramModes::default(),
            covered: false,
            t,
        };
        let mut app = App::default();
        app.tabs.push("n/a1".into());
        let term = app.areas(area).terminal;
        let acts = app.handle(
            Event::Mouse(Mouse {
                kind: MouseKind::Down,
                col: term.x,
                row: term.y,
                button: 0,
                mods: SHIFT | CTRL,
            }),
            &cx,
        );
        assert!(
            !acts.iter().any(|a| matches!(a, Action::OpenLink { .. })),
            "Shift+Ctrl+Click must stay local, got {acts:?}"
        );
    }

    #[test]
    fn f389_f390_grow_single_child_and_dialog_key_right_click() {
        assert_eq!(
            dialog_key(
                &Event::Mouse(Mouse {
                    kind: MouseKind::Down,
                    col: 0,
                    row: 0,
                    button: 2,
                    mods: 0,
                }),
                Rect::new(0, 0, 80, 24),
                &["1  Allow".into()],
            ),
            None
        );
    }

    /// ADR-0150: a page of a long reply fits the box whole (nothing cut at its bottom), however long its lines; the last page stops at
    /// the end, and an indented line keeps its indent.
    #[test]
    fn a_text_page_fits_its_box_and_keeps_indents() {
        let area = Rect::new(0, 0, 60, 20);
        let head = vec!["Last reply of claude".to_string(), "a long note ".repeat(9)];
        let mut body: Vec<String> = (0..80)
            .map(|i| format!("line {i} {}", "word ".repeat(i % 30)))
            .collect();
        body[1] = "    npm test".to_string();
        let foot = vec!["c copy · q back".to_string()];
        let (page, top, room) = text_page(area, &head, &body, 0, &foot);
        assert!(dialog_fits(area, &page), "{page:?}");
        assert_eq!(top, 0);
        assert_eq!(page.len(), usize::from(area.height) - 4);
        assert!(page.iter().any(|l| l == "\u{a0}\u{a0}\u{a0}\u{a0}npm test"));
        let (end, last_top, _) = text_page(area, &head, &body, usize::MAX, &foot);
        assert!(dialog_fits(area, &end) && last_top > 0);
        let alone = text_page(area, &[], &body, usize::MAX, &[]).0;
        assert_eq!(end.get(end.len() - 2), alone.last());
        assert!(room >= 1);
        // A window too small for the head still shows one row of the text.
        let (tiny, _, room) = text_page(Rect::new(0, 0, 30, 6), &head, &body, 0, &foot);
        assert_eq!(room, 1);
        assert!(tiny.len() > 1);
    }
}
