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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn colour(name: &str) -> MachineColour {
        *PALETTE.iter().find(|c| c.name() == name).unwrap()
    }

    /// The same colours as the web window's, from the shared vectors.
    #[test]
    fn the_colours_match_the_shared_vectors() {
        let v: serde_json::Value = serde_json::from_str(include_str!(
            "../../../schema/fixtures/machine-colour/vectors.json"
        ))
        .unwrap();
        let palette: Vec<&str> = v["palette"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap())
            .collect();
        assert_eq!(palette, PALETTE.map(MachineColour::name));
        for c in v["cases"].as_array().unwrap() {
            let id = c["machine"].as_str().unwrap();
            assert_eq!(
                hash_colour(id).name(),
                c["colour"].as_str().unwrap(),
                "{id}"
            );
        }
        for f in v["fleets"].as_array().unwrap() {
            let ids: Vec<&str> = f["machines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m.as_str().unwrap())
                .collect();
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
