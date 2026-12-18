//! ADR-0192. One draft for the owner, opened from Team chat.
use super::*;
use crate::broadcastcmd::{
    self,
    input::{self, Draft},
};
use agora_tui::app::Key;

pub(super) fn visible(app: &App, area: Area) -> bool {
    let Some(placement) = app.placement(area) else {
        return false;
    };
    let workspace = app.workspace();
    agora_tui::layout::tree::panes_of(&workspace.layout.root)
        .into_iter()
        .any(|pane| {
            agora_tui::layout::view::draws(&pane.panel) == agora_tui::layout::view::Draws::Messages
                && placement
                    .get(&pane.id)
                    .is_some_and(|p| p.body.width > 0 && p.body.height > 0)
        })
}

#[derive(Default)]
struct Editor {
    fields: [String; 5],
    wake: bool,
    at: usize,
    rejected: bool,
}

enum Step {
    Edit,
    Cancel,
    Review,
}

impl Editor {
    fn draft(&self) -> Option<Draft> {
        if self.rejected {
            return None;
        }
        let [projects, machines, kinds, keep, text] = &self.fields;
        let mut d = Draft {
            wake: self.wake,
            ..Default::default()
        };
        for (src, dest, max) in [
            (projects, &mut d.projects, 64),
            (machines, &mut d.machines, 32),
            (kinds, &mut d.kinds, 32),
        ] {
            for id in src.split_whitespace() {
                input::filter(dest, id, max)?;
            }
        }
        if !keep.trim().is_empty() {
            d.keep_ms = Some(input::duration_ms(keep.trim())?);
        }
        d.text = input::body(Some(text), std::io::empty());
        Some(d)
    }

    fn edit(&mut self, e: &AppEvent) -> Step {
        match e {
            AppEvent::Key(Key::Esc) => return Step::Cancel,
            AppEvent::Key(Key::Tab | Key::Down) => self.at = (self.at + 1) % 6,
            AppEvent::Key(Key::BackTab | Key::Up) => self.at = (self.at + 5) % 6,
            AppEvent::Key(Key::Enter) if self.at == 4 => return Step::Review,
            AppEvent::Key(Key::Char(' ') | Key::Enter) if self.at == 5 => self.wake = !self.wake,
            AppEvent::Key(Key::Enter) => self.at += 1,
            AppEvent::Key(Key::Backspace) if self.at < 5 => {
                self.rejected = false;
                self.fields[self.at].pop();
            }
            AppEvent::Key(Key::Char(c)) if self.at < 5 && !c.is_control() => {
                if self.fields[self.at].len() < 65536 {
                    self.fields[self.at].push(*c);
                } else {
                    self.rejected = true;
                }
            }
            AppEvent::Paste(s) if self.at < 5 => {
                let into = &mut self.fields[self.at];
                if into.len() + s.len() <= 65536 {
                    into.push_str(s);
                } else {
                    self.rejected = true;
                }
            }
            _ => {}
        }
        Step::Edit
    }
}

fn audience(s: &Snapshot, d: &Draft) -> (i64, i64) {
    use agora_protocol::handshake::{MESH_BROADCAST_V1, TEAM_CHAT_POST_V1};
    let eligible: std::collections::BTreeSet<_> = s
        .nodes
        .iter()
        .filter(|n| {
            n.online
                && (d.machines.is_empty() || d.machines.contains(&n.node_id))
                && n.capabilities.as_ref().is_some_and(|caps| {
                    caps.names
                        .iter()
                        .any(|c| matches!(c.as_str(), MESH_BROADCAST_V1 | TEAM_CHAT_POST_V1))
                })
        })
        .map(|n| &n.node_id)
        .collect();
    let projects: std::collections::BTreeSet<_> = d
        .projects
        .iter()
        .map(|p| agora_core::fold_project_id(p))
        .collect();
    let mut machines = std::collections::BTreeSet::new();
    let mut count = 0;
    for a in &s.agents {
        if a.running
            && eligible.contains(&a.node_id)
            && (d.kinds.is_empty() || d.kinds.contains(&a.kind))
            && (projects.is_empty()
                || projects.contains(&agora_core::fold_project_id(&a.project_id)))
        {
            machines.insert(&a.node_id);
            count += 1;
        }
    }
    (count, machines.len() as i64)
}

fn lines(
    say: &Say,
    s: &Snapshot,
    editor: &Editor,
    draft: Option<&Draft>,
    full: bool,
) -> Vec<String> {
    let mut out = vec![say.text(key!("tui-everyone-title"), &[])];
    let all = say.text(key!("tui-everyone-all"), &[]);
    for (i, key) in [
        key!("tui-everyone-projects"),
        key!("tui-everyone-machines"),
        key!("tui-everyone-kinds"),
        key!("tui-everyone-keep"),
        key!("tui-everyone-text"),
        key!("tui-everyone-wake"),
    ]
    .iter()
    .enumerate()
    {
        let value = match i {
            5 => say.text(
                if editor.wake {
                    key!("tui-everyone-on")
                } else {
                    key!("tui-everyone-off")
                },
                &[],
            ),
            3 if editor.fields[i].is_empty() => "1h".into(),
            0..=2 if editor.fields[i].is_empty() => all.clone(),
            _ => {
                let text = plain(&editor.fields[i]).replace('\n', " ↵ ");
                if !full {
                    if let Some((at, _)) = text.char_indices().rev().nth(36) {
                        format!("…{}", &text[at..])
                    } else {
                        text
                    }
                } else {
                    text
                }
            }
        };
        let mark = if editor.at == i { ">" } else { " " };
        out.push(format!(
            "{mark} {}",
            say.text(key, &[("value", value.into())])
        ));
    }
    if let Some(d) = draft {
        let (agents, machines) = audience(s, d);
        out.push(say.text(
            key!("tui-everyone-preview"),
            &[("agents", agents.into()), ("machines", machines.into())],
        ));
        if d.text.is_none() && !editor.fields[4].is_empty() {
            out.push(say.text(key!("cli-everyone-body"), &[]));
        }
    } else {
        out.push(say.text(key!("tui-everyone-invalid"), &[]));
    }
    out.push(say.text(key!("tui-everyone-keys"), &[]));
    out
}

// A long message can take several pages. Only a fresh answer on the last page can send it.
fn page(say: &Say, area: Area, review: &[String], top: usize) -> (Vec<String>, usize, usize, bool) {
    use agora_tui::app::{dialog_fits, text_page};
    let foot = [say.text(key!("tui-everyone-confirm"), &[])];
    let (screen, at, room) = text_page(area, &[], review, top, &foot);
    let (_, last, _) = text_page(area, &[], review, usize::MAX, &foot);
    let ready = at == last && dialog_fits(area, &screen);
    (screen, at, room, ready)
}

fn confirm(say: &Say, ask: &mut Over<'_>, review: &[String]) -> bool {
    let mut top = 0;
    loop {
        let area = window_area();
        let (screen, at, room, ready) = page(say, area, review, top);
        match ask.answer(&screen, CONFIRM_WAIT) {
            Some(b' ') => top = at.saturating_add(room),
            Some(b'b') => top = at.saturating_sub(room),
            Some(b'y') if ready && area == window_area() => return true,
            _ => return false,
        }
    }
}

pub(super) fn compose(
    say: &Say,
    session: &mut Session,
    s: &Snapshot,
    ask: &mut Over<'_>,
) -> String {
    let mut editor = Editor {
        at: 4,
        ..Default::default()
    };
    loop {
        let d = editor.draft();
        let screen = lines(say, s, &editor, d.as_ref(), false);
        ask.show(&screen);
        let Some(events) = ask.read(&screen, Duration::from_secs(180), |events, _, _| {
            events
                .iter()
                .any(|e| matches!(e, AppEvent::Key(_) | AppEvent::Paste(_)))
                .then(|| events.to_vec())
        }) else {
            return String::new();
        };
        for e in events {
            match editor.edit(&e) {
                Step::Cancel => return String::new(),
                Step::Edit => {}
                Step::Review => {
                    let Some(mut draft) = editor.draft() else {
                        break;
                    };
                    let mut review = lines(say, s, &editor, Some(&draft), true);
                    let Some(body) = draft.text.take() else {
                        break;
                    };
                    review.pop();
                    if confirm(say, ask, &review) {
                        return broadcastcmd::send(say, session, &draft, body)
                            .unwrap_or_else(|e| e);
                    }
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{AgentSnapshot, NodeSnapshot};

    fn sample() -> Snapshot {
        let agents = [
            ("a", "p", "k", true),
            ("a", "q", "k", true),
            ("b", "p", "k", true),
            ("a", "p", "other", true),
            ("a", "p", "k", false),
            ("c", "", "k", true),
        ];
        Snapshot {
            nodes: ["a", "b", "c"]
                .into_iter()
                .map(|id| NodeSnapshot {
                    node_id: id.into(),
                    online: id != "b",
                    capabilities: Some(agora_protocol::v1::NodeCapabilities {
                        names: vec![if id == "c" {
                            agora_protocol::handshake::TEAM_CHAT_POST_V1
                        } else {
                            agora_protocol::handshake::MESH_BROADCAST_V1
                        }
                        .into()],
                    }),
                    ..Default::default()
                })
                .collect(),
            agents: agents
                .into_iter()
                .map(|(node, project, kind, running)| AgentSnapshot {
                    node_id: node.into(),
                    project_id: project.into(),
                    kind: kind.into(),
                    running,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn everyone_matches_the_hubs_project_spelling_and_supported_links() {
        let mut s = sample();
        s.agents[0].project_id = "github.com/acme/app#a1b2".into();
        let scoped = Draft {
            projects: vec!["github.com/Acme/App#a1b2".into()],
            ..Default::default()
        };
        assert_eq!(audience(&s, &scoped), (1, 1));
        s.nodes[0].capabilities = Some(Default::default());
        assert_eq!(audience(&s, &Draft::default()), (1, 1));
        s.nodes[2].capabilities = None;
        assert_eq!(audience(&s, &Draft::default()), (0, 0));
    }

    #[test]
    fn everyone_only_opens_from_a_visible_team_chat() {
        use agora_tui::layout::tree::{Layout, Node};
        let area = Area {
            width: 80,
            height: 24,
            ..Default::default()
        };
        let mut app = App::default();
        assert!(!visible(&app, area));
        let mut layout = Layout::default_layout();
        if let Node::Pane(p) = &mut layout.root {
            p.panel = "messages".into();
        }
        app.use_layout(layout);
        assert!(visible(&app, area));
        assert!(!visible(&app, Area::default()));
    }

    #[test]
    fn everyone_preview_combines_filters_and_excludes_finished_and_offline_agents() {
        let mut editor = Editor::default();
        assert_eq!(audience(&sample(), &editor.draft().unwrap()), (4, 2));
        editor.fields[0] = "p".into();
        editor.fields[1] = "a b".into();
        editor.fields[2] = "k".into();
        assert_eq!(audience(&sample(), &editor.draft().unwrap()), (1, 1));
        editor.fields[0] = "unknown".into();
        assert_eq!(audience(&sample(), &editor.draft().unwrap()), (0, 0));
        editor.fields[3] = "2m".into();
        assert!(editor.draft().is_none());
    }

    #[test]
    fn everyone_keeps_pasted_text_separate_from_wake_and_confirmation() {
        let mut editor = Editor {
            at: 4,
            ..Default::default()
        };
        assert!(matches!(
            editor.edit(&AppEvent::Paste("Yarın\ny".into())),
            Step::Edit
        ));
        assert_eq!(editor.draft().unwrap().text.as_deref(), Some("Yarın\ny"));
        assert!(!editor.wake);
        editor.edit(&AppEvent::Key(Key::Down));
        editor.edit(&AppEvent::Key(Key::Char(' ')));
        assert!(editor.draft().unwrap().wake);
        editor.edit(&AppEvent::Key(Key::Up));
        assert!(matches!(
            editor.edit(&AppEvent::Key(Key::Enter)),
            Step::Review
        ));
        assert!(matches!(
            editor.edit(&AppEvent::Key(Key::Esc)),
            Step::Cancel
        ));
    }

    #[test]
    fn everyone_fields_are_visible_in_both_languages() {
        for lang in ["en", "tr"] {
            let say = Say(agora_i18n::Catalog::for_locale(lang));
            let mut editor = Editor {
                at: 4,
                ..Default::default()
            };
            editor.fields[4] = "Merhaba".into();
            let screen = lines(&say, &sample(), &editor, editor.draft().as_ref(), false);
            assert!(screen.iter().all(|l| !l.contains("tui-everyone-")));
            assert!(screen.iter().any(|l| l.contains("Merhaba")));
            assert!(agora_tui::app::dialog_fits(
                Area {
                    width: 80,
                    height: 24,
                    ..Default::default()
                },
                &screen
            ));
        }
    }
    #[test]
    fn everyone_reviews_long_messages_before_a_fresh_answer_can_send() {
        let say = Say(agora_i18n::Catalog::for_locale("tr"));
        let area = Area {
            width: 60,
            height: 15,
            ..Default::default()
        };
        let mut editor = Editor::default();
        editor.fields[4] = format!("{}son", "ş ".repeat(1100));
        let review = lines(&say, &sample(), &editor, editor.draft().as_ref(), true);
        assert!(!page(&say, area, &review, 0).3);
        let (last, _, _, ready) = page(&say, area, &review, usize::MAX);
        assert!(ready && last.iter().any(|l| l.contains("son")));
        assert!(
            !page(
                &say,
                Area {
                    width: 10,
                    height: 4,
                    ..Default::default()
                },
                &review,
                usize::MAX
            )
            .3
        );
        editor.edit(&AppEvent::Paste("x".repeat(65537)));
        assert!(editor.draft().is_none());
    }
}
