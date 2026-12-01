//! ADR-0113 amendment: a frame colour per machine, so a person does not type into the wrong machine. The same colours as the web
//! window's (`apps/web/src/net/machineColour.ts`): each machine's hash colour (FNV-1a over its id, modulo the palette), then, among the
//! machines the client knows, in id order, the next free one, so four machines are four colours. Shared vectors:
//! `schema/fixtures/machine-colour/vectors.json`. The terminal client keeps no choice of its own yet, so it shows each machine's
//! default; a colour chosen in a browser stays in that browser.
use std::collections::{BTreeSet, HashMap};

use agora_protocol::v1::Snapshot;
use ratatui::style::Color;

use crate::pane::ColorMode;

/// The palette, in the web window's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MachineColour {
    Teal,
    Violet,
    Sky,
    Mint,
}

pub const PALETTE: [MachineColour; 4] = [
    MachineColour::Teal,
    MachineColour::Violet,
    MachineColour::Sky,
    MachineColour::Mint,
];

impl MachineColour {
    /// The word the vectors and the web window use.
    pub fn name(self) -> &'static str {
        match self {
            Self::Teal => "teal",
            Self::Violet => "violet",
            Self::Sky => "sky",
            Self::Mint => "mint",
        }
    }

    /// The colour on this terminal: nothing without colours, the nearest of the 16 colours, otherwise a fixed palette entry close to
    /// the window's token (it reads on dark and light terminals alike).
    pub fn color(self, mode: ColorMode) -> Option<Color> {
        match mode {
            ColorMode::Mono => None,
            ColorMode::Ansi16 => Some(match self {
                Self::Teal => Color::Cyan,
                Self::Violet => Color::Magenta,
                Self::Sky => Color::LightBlue,
                Self::Mint => Color::Green,
            }),
            ColorMode::Ansi256 | ColorMode::Full => Some(Color::Indexed(match self {
                Self::Teal => 37,
                Self::Violet => 141,
                Self::Sky => 117,
                Self::Mint => 78,
            })),
        }
    }
}

/// A machine's hash colour: FNV-1a (32 bit) over its id's UTF-8 bytes, modulo the palette.
pub fn hash_colour(machine_id: &str) -> MachineColour {
    let mut h: u32 = 0x811c_9dc5;
    for b in machine_id.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    PALETTE[(h % PALETTE.len() as u32) as usize]
}

/// The colours of the machines a client knows: the chosen ones first, then the others in id order, each its hash colour or, when a
/// machine before it has that one, the next free one in the palette; with every colour taken, its own.
pub fn assign(
    machine_ids: &[&str],
    chosen: &HashMap<String, MachineColour>,
) -> HashMap<String, MachineColour> {
    let mut out = HashMap::new();
    let mut taken = Vec::new();
    for id in machine_ids {
        if let Some(c) = chosen.get(*id) {
            out.insert((*id).to_string(), *c);
            taken.push(*c);
        }
    }
    let rest: BTreeSet<&str> = machine_ids
        .iter()
        .copied()
        .filter(|id| !chosen.contains_key(*id))
        .collect();
    for id in rest {
        let own = PALETTE
            .iter()
            .position(|c| *c == hash_colour(id))
            .unwrap_or(0);
        let pick = (0..PALETTE.len())
            .map(|step| PALETTE[(own + step) % PALETTE.len()])
            .find(|c| !taken.contains(c))
            .unwrap_or(PALETTE[own]);
        out.insert(id.to_string(), pick);
        taken.push(pick);
    }
    out
}

/// The frame colour of the machine an agent runs on, when the client knows two machines or more (with one it would say nothing).
/// The machines known are those the snapshot lists and those its agents run on, as in the web window.
pub fn frame_of(s: &Snapshot, agent_id: &str) -> Option<MachineColour> {
    let mut ids: BTreeSet<&str> = s.nodes.iter().map(|n| n.node_id.as_str()).collect();
    ids.extend(s.agents.iter().map(|a| a.node_id.as_str()));
    ids.remove("");
    if ids.len() < 2 {
        return None;
    }
    let node = s
        .agents
        .iter()
        .find(|a| a.agent_id == agent_id)?
        .node_id
        .as_str();
    let ids: Vec<&str> = ids.into_iter().collect();
    assign(&ids, &HashMap::new()).get(node).copied()
}

/// The project an agent works in, as the web window takes it (`apps/web/src/net/view.ts`): its workspace's project, else the project
/// of its worktree's checkout. None when it has neither (a folder outside any project).
fn project_id_of<'a>(s: &'a Snapshot, agent_id: &str, worktree_id: &str) -> Option<&'a str> {
    let workspace = s
        .agent_workspaces
        .iter()
        .find(|b| b.agent_id == agent_id)
        .and_then(|b| {
            s.workspaces
                .iter()
                .find(|w| w.workspace_id == b.workspace_id)
        })
        .map(|w| w.project_id.as_str());
    let checkout = || {
        s.worktrees
            .iter()
            .find(|w| !worktree_id.is_empty() && w.worktree_id == worktree_id)
            .and_then(|w| s.checkouts.iter().find(|c| c.checkout_id == w.checkout_id))
            .map(|c| c.project_id.as_str())
    };
    workspace.or_else(checkout).filter(|p| !p.is_empty())
}

/// ADR-0113 amendment (t-571): the colour of each project heading in the tree (a machine's folder, keyed by its row id
/// `<machine>#<folder>`), from the projects the snapshot's agents work in, as in the web window (shared vectors:
/// `schema/fixtures/project-colour/vectors.json`). Empty with fewer than two projects, where a colour would tell nothing apart.
pub fn project_rows(s: &Snapshot) -> HashMap<String, MachineColour> {
    let of: Vec<(&agora_protocol::v1::AgentSnapshot, &str)> = s
        .agents
        .iter()
        .filter_map(|a| project_id_of(s, &a.agent_id, &a.worktree_id).map(|p| (a, p)))
        .collect();
    let known: BTreeSet<&str> = of.iter().map(|(_, p)| *p).collect();
    if known.len() < 2 {
        return HashMap::new();
    }
    let known: Vec<&str> = known.into_iter().collect();
    let colours = assign(&known, &HashMap::new());
    let mut out = HashMap::new();
    for (a, p) in of {
        if let Some(c) = colours.get(p) {
            out.entry(format!(
                "{}#{}",
                a.node_id,
                crate::split::project_name(s, a)
            ))
            .or_insert(*c);
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn colour(name: &str) -> MachineColour {
        *PALETTE.iter().find(|c| c.name() == name).unwrap()
    }

    /// Checks `assign` and `hash_colour` against a shared vectors file whose ids sit under `field` ("machine" or "project").
    fn check_vectors(text: &str, field: &str) {
        let v: serde_json::Value = serde_json::from_str(text).unwrap();
        let palette: Vec<&str> = v["palette"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap())
            .collect();
        assert_eq!(palette, PALETTE.map(MachineColour::name));
        for c in v["cases"].as_array().unwrap() {
            let id = c[field].as_str().unwrap();
            assert_eq!(
                hash_colour(id).name(),
                c["colour"].as_str().unwrap(),
                "{id}"
            );
        }
        for f in v["fleets"].as_array().unwrap() {
            let ids: Vec<&str> = f[format!("{field}s").as_str()]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m.as_str().unwrap())
                .collect();
            assert!(!ids.is_empty(), "{}", f["name"]);
            let chosen: HashMap<String, MachineColour> = f["chosen"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, c)| (k.clone(), colour(c.as_str().unwrap())))
                .collect();
            let got = assign(&ids, &chosen);
            for (id, want) in f["colours"].as_object().unwrap() {
                assert_eq!(
                    got[id.as_str()].name(),
                    want.as_str().unwrap(),
                    "{}: {id}",
                    f["name"]
                );
            }
        }
    }

    /// The same colours as the web window's, from the shared vectors.
    #[test]
    fn the_colours_match_the_shared_vectors() {
        check_vectors(
            include_str!("../../../schema/fixtures/machine-colour/vectors.json"),
            "machine",
        );
    }

    /// Projects take their colours the same way, in code point order (ADR-0113 amendment, t-571).
    #[test]
    fn project_colours_match_their_shared_vectors() {
        check_vectors(
            include_str!("../../../schema/fixtures/project-colour/vectors.json"),
            "project",
        );
    }

    /// t-571: each project heading takes its project's colour, from the projects the agents work in, only with two or more.
    #[test]
    fn project_headings_take_their_projects_colours() {
        use agora_protocol::v1::{
            AgentSnapshot, AgentWorkspaceBound, NodeSnapshot, WorkspaceRegistered,
        };
        let agent = |id: &str, folder: &str| AgentSnapshot {
            agent_id: id.into(),
            node_id: "mac".into(),
            folder: folder.into(),
            ..Default::default()
        };
        let workspace = |id: &str, project: &str| WorkspaceRegistered {
            workspace_id: id.into(),
            project_id: project.into(),
            ..Default::default()
        };
        let bound = |agent: &str, workspace: &str| AgentWorkspaceBound {
            agent_id: agent.into(),
            workspace_id: workspace.into(),
        };
        let mut s = Snapshot {
            nodes: vec![NodeSnapshot {
                node_id: "mac".into(),
                ..Default::default()
            }],
            agents: vec![
                agent("mac/a1", "/w/alpha"),
                agent("mac/a2", "/w/beta"),
                agent("mac/a3", "/w/loose"),
            ],
            workspaces: vec![workspace("w1", "id:alpha"), workspace("w2", "id:beta")],
            agent_workspaces: vec![bound("mac/a1", "w1"), bound("mac/a2", "w2")],
            ..Default::default()
        };
        let want = assign(&["id:alpha", "id:beta"], &HashMap::new());
        let got = project_rows(&s);
        assert_eq!(got.get("mac#alpha"), want.get("id:alpha"));
        assert_eq!(got.get("mac#beta"), want.get("id:beta"));
        assert_ne!(got.get("mac#alpha"), got.get("mac#beta"));
        // A folder outside any project takes none.
        assert_eq!(got.get("mac#loose"), None);
        // With one project a colour would tell nothing apart.
        s.agent_workspaces.pop();
        assert!(project_rows(&s).is_empty());
    }

    #[test]
    fn a_frame_colour_needs_two_machines() {
        let node = |id: &str| agora_protocol::v1::NodeSnapshot {
            node_id: id.into(),
            ..Default::default()
        };
        let agent = |id: &str, node: &str| agora_protocol::v1::AgentSnapshot {
            agent_id: id.into(),
            node_id: node.into(),
            ..Default::default()
        };
        let one = Snapshot {
            nodes: vec![node("mac")],
            agents: vec![agent("mac/a1", "mac")],
            ..Default::default()
        };
        assert_eq!(frame_of(&one, "mac/a1"), None);
        let two = Snapshot {
            nodes: vec![node("mac"), node("white")],
            agents: vec![agent("mac/a1", "mac")],
            ..Default::default()
        };
        assert_eq!(
            frame_of(&two, "mac/a1"),
            assign(&["mac", "white"], &HashMap::new())
                .get("mac")
                .copied()
        );
        assert_eq!(frame_of(&two, "unknown"), None);
        assert_eq!(MachineColour::Teal.color(ColorMode::Mono), None);
    }
}
