//! M8.9: a Review-enabled shared board's owner settings in the terminal client, as the web window's board card has them
//! (`apps/web/src/components/BoardNotices.tsx`, `BoardPickup.tsx`): where accepted tasks are posted (nowhere, or one of the project's
//! existing channels, ADR-0130 Amendment A), whether whoever gave a task hears it was accepted (Amendment B), and whether idle agents
//! take marked tasks, from which machines and kinds (ADR-0131). Pure: the snapshot and the hub's settings in, the choices, lines and
//! the next settings out; the caller saves each change and reads it back.

use agora_i18n::{key, Arg};
use agora_protocol::v1::{ProjectNoticesSettings, Snapshot, TaskPickupSettings};

use crate::board::one_line;
use crate::render::Text;

/// One line of the settings the keyboard can stand on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// Tell whoever gave a task when it is accepted.
    Dispatcher,
    /// Where accepted tasks are posted: Enter moves to the next choice (nowhere, then each channel).
    Channel,
    /// Idle agents take marked tasks.
    Pickup,
    /// A machine that may (its node id).
    Machine(String),
    /// An agent kind that may.
    Kind(String),
}

/// What the settings offer for `project_id`: its existing channels, the machines that have it (id, name) and the kinds seen in it,
/// each with the saved ones added, as the web card does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    pub channels: Vec<String>,
    pub machines: Vec<(String, String)>,
    pub kinds: Vec<String>,
}

fn valid_channel(c: &str) -> bool {
    c.strip_prefix('#').is_some_and(|n| {
        (1..=32).contains(&n.len())
            && n.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    })
}

/// The choices for `project_id`, from the snapshot and the saved settings.
pub fn choices(
    s: &Snapshot,
    project_id: &str,
    notices: Option<&ProjectNoticesSettings>,
    pickup: Option<&TaskPickupSettings>,
) -> Choices {
    let in_project = |agent: &str| {
        crate::board::project_of(s, agent)
            .as_deref()
            .is_some_and(|p| agora_core::same_project(p, project_id))
    };
    // A channel an agent of the project wrote to, in the messages the snapshot holds.
    let mut channels: Vec<String> = crate::traffic::messages(s)
        .into_iter()
        .filter(|m| valid_channel(&m.to) && in_project(&m.from))
        .map(|m| m.to)
        .collect();
    channels.extend(
        notices
            .map(|n| n.channel.clone())
            .filter(|c| valid_channel(c)),
    );
    channels.sort();
    channels.dedup();
    let mut machines: Vec<(String, String)> = s
        .checkouts
        .iter()
        .filter(|c| agora_core::same_project(&c.project_id, project_id))
        .map(|c| c.node_id.clone())
        .chain(
            s.workspaces
                .iter()
                .filter(|w| agora_core::same_project(&w.project_id, project_id))
                .map(|w| w.node_id.clone()),
        )
        .chain(
            s.agents
                .iter()
                .filter(|a| in_project(&a.agent_id))
                .map(|a| a.node_id.clone()),
        )
        .chain(pickup.into_iter().flat_map(|p| p.node_ids.iter().cloned()))
        .filter(|n| !n.is_empty())
        .map(|n| {
            let name = s
                .nodes
                .iter()
                .find(|x| x.node_id == n)
                .map_or_else(|| n.clone(), |x| crate::split::machine_name(x).to_string());
            (n, one_line(&name, 48))
        })
        .collect();
    machines.sort();
    machines.dedup_by(|a, b| a.0 == b.0);
    let mut kinds: Vec<String> = s
        .agents
        .iter()
        .filter(|a| in_project(&a.agent_id))
        .map(|a| a.kind.clone())
        .chain(
            pickup
                .into_iter()
                .flat_map(|p| p.agent_kinds.iter().cloned()),
        )
        .filter(|k| !k.is_empty())
        .collect();
    kinds.sort();
    kinds.dedup();
    Choices {
        channels,
        machines,
        kinds,
    }
}

/// The lines the keyboard steps through, in order.
pub fn items(c: &Choices) -> Vec<Item> {
    let mut out = vec![Item::Dispatcher, Item::Channel, Item::Pickup];
    out.extend(c.machines.iter().map(|(id, _)| Item::Machine(id.clone())));
    out.extend(c.kinds.iter().map(|k| Item::Kind(k.clone())));
    out
}

/// The notice settings after Enter on `item` (the dispatcher's switch, or the next channel); `None` for an item that is not theirs.
pub fn next_notices(
    n: &ProjectNoticesSettings,
    c: &Choices,
    item: &Item,
) -> Option<ProjectNoticesSettings> {
    let mut next = n.clone();
    match item {
        Item::Dispatcher => next.dispatcher = !n.dispatcher,
        Item::Channel => {
            // Nowhere, then each channel in turn, then nowhere again.
            next.channel = match c.channels.iter().position(|x| *x == n.channel) {
                None => c.channels.first().cloned().unwrap_or_default(),
                Some(i) => c.channels.get(i + 1).cloned().unwrap_or_default(),
            };
        }
        _ => return None,
    }
    Some(next)
}

/// The pickup settings after Enter on `item`: the switch, or a machine or kind added to or taken from the allow-list (at most 32 each,
/// as the hub takes them).
pub fn next_pickup(p: &TaskPickupSettings, item: &Item) -> Option<TaskPickupSettings> {
    let mut next = p.clone();
    let flip = |list: &mut Vec<String>, v: &str| {
        if let Some(i) = list.iter().position(|x| x == v) {
            list.remove(i);
        } else if list.len() < 32 {
            list.push(v.to_string());
            list.sort();
        }
    };
    match item {
        Item::Pickup => next.enabled = !p.enabled,
        Item::Machine(n) => flip(&mut next.node_ids, n),
        Item::Kind(k) => flip(&mut next.agent_kinds, k),
        _ => return None,
    }
    Some(next)
}

fn paused(reason: &str, t: Text<'_>) -> String {
    t(
        match reason {
            "review_off" => key!("tui-settings-paused-review"),
            "not_shared" => key!("tui-settings-paused-shared"),
            _ => key!("tui-settings-paused"),
        },
        &[],
    )
}

/// The settings box: the project, the notices, the pickup rule with its machines and kinds (the chosen line marked), why either is
/// paused, and the keys. `notice`: what the last change came to.
pub fn lines(
    project: &str,
    n: &ProjectNoticesSettings,
    p: &TaskPickupSettings,
    c: &Choices,
    selected: usize,
    notice: &str,
    t: Text<'_>,
) -> Vec<String> {
    let box_ = |on: bool| if on { "[x]" } else { "[ ]" };
    let mut out = vec![t(
        key!("tui-settings-title"),
        &[("project", Arg::Str(one_line(project, 64)))],
    )];
    if !notice.is_empty() {
        out.push(notice.to_string());
    }
    out.push(String::new());
    let mut rows: Vec<String> = Vec::new();
    rows.push(format!(
        "{} {}",
        box_(n.dispatcher),
        t(key!("tui-settings-dispatcher"), &[])
    ));
    let channel = if n.channel.is_empty() {
        t(key!("tui-settings-nowhere"), &[])
    } else {
        one_line(&n.channel, 40)
    };
    rows.push(format!(
        "{} {channel}",
        t(key!("tui-settings-channel"), &[])
    ));
    rows.push(format!(
        "{} {}",
        box_(p.enabled),
        t(key!("tui-settings-pickup"), &[])
    ));
    for (id, name) in &c.machines {
        rows.push(format!(
            "    {} {}",
            box_(p.node_ids.contains(id)),
            t(
                key!("tui-settings-machine"),
                &[("name", Arg::Str(name.clone()))]
            )
        ));
    }
    for k in &c.kinds {
        rows.push(format!(
            "    {} {}",
            box_(p.agent_kinds.contains(k)),
            t(
                key!("tui-settings-kind"),
                &[("kind", Arg::Str(one_line(k, 32)))]
            )
        ));
    }
    for (i, r) in rows.into_iter().enumerate() {
        out.push(format!("{} {r}", if i == selected { "▶" } else { " " }));
    }
    if c.channels.is_empty() {
        out.push(format!("  {}", t(key!("tui-settings-no-channels"), &[])));
    }
    if c.machines.is_empty() && c.kinds.is_empty() {
        out.push(format!("  {}", t(key!("tui-settings-none-seen"), &[])));
    }
    if !n.active && (!n.channel.is_empty() || n.dispatcher) {
        out.push(format!("  {}", paused(&n.inactive_reason, t)));
    } else if !p.active && p.enabled {
        out.push(format!("  {}", paused(&p.inactive_reason, t)));
    }
    out.push(String::new());
    out.push(t(key!("tui-settings-hint"), &[]));
    out.push(t(key!("tui-settings-keys"), &[]));
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{
        event::Body, AgentSnapshot, CheckoutSnapshot, Event, MessagePosted, NodeSnapshot,
        PositionedEvent,
    };

    fn text(id: &str, args: &[(&str, Arg)]) -> String {
        let mut s = id.to_string();
        for (k, v) in args {
            match v {
                Arg::Num(n) => s.push_str(&format!(" {k}={n}")),
                Arg::Str(v) => s.push_str(&format!(" {k}={v}")),
            }
        }
        s
    }

    fn snapshot() -> Snapshot {
        let post = |pos: u64, to: &str| PositionedEvent {
            pos,
            event: Some(Event {
                producer_id: "mac".into(),
                body: Some(Body::MessagePosted(MessagePosted {
                    from_agent_id: "agent-1".into(),
                    to: to.into(),
                    body: "x".into(),
                    ..Default::default()
                })),
                ..Default::default()
            }),
        };
        Snapshot {
            pos: 10,
            nodes: vec![NodeSnapshot {
                node_id: "mac".into(),
                hostname: "macbook".into(),
                ..Default::default()
            }],
            checkouts: vec![CheckoutSnapshot {
                node_id: "vps".into(),
                project_id: "p".into(),
                ..Default::default()
            }],
            agents: vec![
                AgentSnapshot {
                    agent_id: "mac/agent-1".into(),
                    node_id: "mac".into(),
                    project_id: "p".into(),
                    kind: "codex".into(),
                    ..Default::default()
                },
                AgentSnapshot {
                    agent_id: "mac/agent-2".into(),
                    node_id: "mac".into(),
                    project_id: "q".into(),
                    kind: "gemini".into(),
                    ..Default::default()
                },
            ],
            // A channel, a bad name, and a direct message: only the channel is offered.
            recent_messages: vec![post(1, "#build"), post(2, "#Bad!"), post(3, "agent-2")],
            ..Default::default()
        }
    }

    #[test]
    fn the_choices_are_the_projects_channels_machines_and_kinds_with_the_saved_ones() {
        let s = snapshot();
        let saved = TaskPickupSettings {
            node_ids: vec!["old".into()],
            agent_kinds: vec!["claude-code".into()],
            ..Default::default()
        };
        let notices = ProjectNoticesSettings {
            channel: "#release".into(),
            ..Default::default()
        };
        let c = choices(&s, "p", Some(&notices), Some(&saved));
        assert_eq!(c.channels, ["#build", "#release"]);
        assert_eq!(
            c.machines,
            [
                ("mac".to_string(), "macbook".to_string()),
                ("old".into(), "old".into()),
                ("vps".into(), "vps".into())
            ]
        );
        assert_eq!(
            c.kinds,
            ["claude-code", "codex"],
            "another project's kind is not offered"
        );
        assert_eq!(items(&c).len(), 3 + 3 + 2);
    }

    #[test]
    fn enter_flips_a_switch_cycles_the_channel_and_adds_or_takes_an_allowed_machine() {
        let c = Choices {
            channels: vec!["#a".into(), "#b".into()],
            machines: vec![("mac".into(), "mac".into())],
            kinds: vec!["codex".into()],
        };
        let n = ProjectNoticesSettings::default();
        let n1 = next_notices(&n, &c, &Item::Channel).unwrap();
        assert_eq!(n1.channel, "#a");
        let n2 = next_notices(&n1, &c, &Item::Channel).unwrap();
        assert_eq!(n2.channel, "#b");
        assert_eq!(
            next_notices(&n2, &c, &Item::Channel).unwrap().channel,
            "",
            "back to nowhere"
        );
        assert!(next_notices(&n, &c, &Item::Dispatcher).unwrap().dispatcher);
        assert_eq!(next_notices(&n, &c, &Item::Pickup), None);
        let p = TaskPickupSettings::default();
        let p1 = next_pickup(&p, &Item::Machine("mac".into())).unwrap();
        assert_eq!(p1.node_ids, ["mac"]);
        assert!(next_pickup(&p1, &Item::Machine("mac".into()))
            .unwrap()
            .node_ids
            .is_empty());
        assert!(next_pickup(&p, &Item::Pickup).unwrap().enabled);
        assert_eq!(next_pickup(&p, &Item::Channel), None);
        let full = TaskPickupSettings {
            agent_kinds: (0..32).map(|i| format!("k{i}")).collect(),
            ..Default::default()
        };
        assert_eq!(
            next_pickup(&full, &Item::Kind("new".into()))
                .unwrap()
                .agent_kinds
                .len(),
            32
        );
    }

    #[test]
    fn the_box_marks_the_chosen_line_and_says_why_a_setting_is_paused() {
        let c = Choices {
            channels: vec![],
            machines: vec![("mac".into(), "macbook".into())],
            kinds: vec![],
        };
        let n = ProjectNoticesSettings {
            dispatcher: true,
            inactive_reason: "not_shared".into(),
            ..Default::default()
        };
        let p = TaskPickupSettings {
            node_ids: vec!["mac".into()],
            ..Default::default()
        };
        let l = lines("web", &n, &p, &c, 3, "", &text);
        assert_eq!(l[0], "tui-settings-title project=web");
        assert_eq!(l[2], "  [x] tui-settings-dispatcher");
        assert_eq!(l[3], "  tui-settings-channel tui-settings-nowhere");
        assert_eq!(l[5], "▶     [x] tui-settings-machine name=macbook");
        assert!(l.contains(&"  tui-settings-no-channels".to_string()));
        assert!(l.contains(&"  tui-settings-paused-shared".to_string()));
        assert_eq!(l.last().map(String::as_str), Some("tui-settings-keys"));
    }

    #[test]
    fn matches_choices_when_project_id_differs_by_case_or_git_suffix() {
        let mut s = snapshot();
        for c in &mut s.checkouts {
            if c.project_id == "p" {
                c.project_id = "github.com/Org/Repo.git#1".into();
            }
        }
        for w in &mut s.workspaces {
            if w.project_id == "p" {
                w.project_id = "github.com/Org/Repo.git#1".into();
            }
        }
        for a in &mut s.agents {
            if a.project_id == "p" {
                a.project_id = "github.com/Org/Repo.git#1".into();
            }
        }
        let c = choices(&s, "github.com/org/repo#1", None, None);
        assert_eq!(c.channels, ["#build"]);
        assert_eq!(
            c.machines,
            [
                ("mac".to_string(), "macbook".to_string()),
                ("vps".into(), "vps".into())
            ]
        );
        assert_eq!(c.kinds, ["codex"]);
    }
}
