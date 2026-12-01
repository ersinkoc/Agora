//! ADR-0096 in the terminal client: Helper, a ready agent started from the bundled preset (`manifests/agents/presets/helper.json`, the
//! one the window uses). The preset is data, read through the same checks the window makes: which kinds to start, in order of
//! preference, the launch settings to preselect, and the first message. A preset never holds launch options: whether an agent may act
//! without asking is asked and confirmed at the start, as for any start. Pure: no I/O, no time but what is given.
//!
//! The first message goes, as the window sends it, with the ordinary `agent.prompt` once the new agent is in the snapshot and between
//! turns, only to an agent with a conversation (an ACP or adapter kind): a prompt typed into a terminal agent at once could land in a
//! sign-in or trust dialog while the program starts, so a terminal agent starts without it.

use std::time::{Duration, Instant};

use agora_protocol::v1::{AgentState, IntegrationLevel};

/// The preset the window bundles too.
const BUNDLED: &str = include_str!("../../../manifests/agents/presets/helper.json");

/// The most kinds a preset lists, the longest first message (characters) and the most settings.
pub const MAX_KINDS: usize = 8;
pub const INSTRUCTION_MAX: usize = 2000;
const MAX_SETTINGS: usize = 8;
/// How long the client waits for a started Helper to be ready before it gives the first message up.
pub const READY_WAIT: Duration = Duration::from_secs(5 * 60);

/// A ready agent's preset, as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    /// Agent kinds in order of preference: the first one a machine has installed is chosen.
    pub kinds: Vec<String>,
    /// `true`: in a separate workspace (the window's `workspace` rule), which this client's folder start does not offer yet.
    pub workspace: bool,
    /// Launch settings (`[[launch.setting]]` ids and values), preselected where the kind lists them.
    pub settings: Vec<(String, String)>,
    /// The first message, for agents with a conversation.
    pub instruction: String,
}

fn kind_ok(k: &str) -> bool {
    let mut b = k.bytes();
    k.len() <= 64
        && k != "shell"
        && b.next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && b.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
}

fn setting_id_ok(k: &str) -> bool {
    !k.is_empty()
        && k.len() <= 32
        && k.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// A setting's value as the window allows it: letters, digits and `. _ : / @ + -`, no spaces (ADR-0066).
fn value_ok(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 128
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._:/@+-".contains(&c))
}

/// The first message as it is sent: control and bidirectional characters out (line breaks and tabs kept), Windows line ends folded,
/// trimmed, cut to [`INSTRUCTION_MAX`] characters.
pub fn clean_instruction(text: &str) -> String {
    let folded = text.replace("\r\n", "\n").replace('\r', "\n");
    let kept: String = folded
        .chars()
        .filter(|c| {
            (*c == '\n' || *c == '\t' || !c.is_control())
                && !matches!(*c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect();
    let trimmed = kept.trim();
    let cut: String = trimmed.chars().take(INSTRUCTION_MAX).collect();
    cut.trim_end().to_string()
}

/// A preset from untrusted JSON; `None` when it is not one (no kind it may start).
pub fn read(text: &str) -> Option<Preset> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let o = v.as_object()?;
    let mut kinds: Vec<String> = Vec::new();
    for k in o.get("kinds")?.as_array()? {
        if let Some(k) = k.as_str().filter(|k| kind_ok(k)) {
            if !kinds.iter().any(|x| x == k) && kinds.len() < MAX_KINDS {
                kinds.push(k.to_string());
            }
        }
    }
    if kinds.is_empty() {
        return None;
    }
    let mut settings = Vec::new();
    if let Some(map) = o.get("settings").and_then(|s| s.as_object()) {
        for (id, value) in map {
            if let Some(value) = value.as_str() {
                if setting_id_ok(id) && value_ok(value) && settings.len() < MAX_SETTINGS {
                    settings.push((id.clone(), value.to_string()));
                }
            }
        }
    }
    Some(Preset {
        kinds,
        workspace: o.get("folder").and_then(|f| f.as_str()) == Some("workspace"),
        settings,
        instruction: clean_instruction(o.get("instruction").and_then(|i| i.as_str()).unwrap_or("")),
    })
}

/// The bundled preset, or `None` when its file is broken (no Helper then, never a wrong one).
pub fn bundled() -> Option<Preset> {
    read(BUNDLED)
}

/// The kind to start on a machine: the first of the preset's kinds it has installed. `installed` lists the machine's kinds that are.
pub fn pick<'a>(preset: &Preset, installed: &[&'a str]) -> Option<&'a str> {
    preset
        .kinds
        .iter()
        .find_map(|k| installed.iter().copied().find(|i| *i == k))
}

/// Whether a kind of this integration level (`IntegrationLevel`) has a conversation (ACP or adapter), and so gets the first message.
pub fn takes_first_message(level: i32) -> bool {
    level == IntegrationLevel::L2Acp as i32 || level == IntegrationLevel::L3Adapter as i32
}

/// One agent as the snapshot says it: its hub-wide id, its state, whether it has a terminal, whether it runs.
#[derive(Debug, Clone, Copy)]
pub struct Seen<'a> {
    pub id: &'a str,
    pub state: AgentState,
    pub terminal: bool,
    pub running: bool,
}

#[derive(Debug, Clone)]
struct Waiting {
    agent: String,
    text: String,
    until: Instant,
    sending: bool,
}

/// The first messages waiting for their agents (this client's memory only: a client closed before the agent is ready sends nothing).
#[derive(Debug, Default)]
pub struct FirstMessages {
    waiting: Vec<Waiting>,
}

impl FirstMessages {
    /// Waits to send `text` to `agent` (hub-wide id) once it is ready. An empty text waits for nothing.
    pub fn queue(&mut self, agent: &str, text: &str, now: Instant) {
        if agent.is_empty() || text.is_empty() {
            return;
        }
        self.waiting.retain(|w| w.agent != agent);
        self.waiting.push(Waiting {
            agent: agent.to_string(),
            text: text.to_string(),
            until: now + READY_WAIT,
            sending: false,
        });
    }

    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// The messages to send now: agents in the snapshot without a terminal, running and between turns. Each is marked as being sent
    /// until [`Self::settle`]. One that turned out to have a terminal, stopped, or was not ready in time is dropped with no message.
    pub fn due(&mut self, agents: &[Seen<'_>], now: Instant) -> Vec<(String, String)> {
        let mut out = Vec::new();
        self.waiting.retain_mut(|w| {
            if w.sending {
                return true;
            }
            let agent = agents.iter().find(|a| a.id == w.agent);
            if now > w.until || agent.is_some_and(|a| a.terminal || !a.running) {
                return false;
            }
            if agent.is_some_and(|a| matches!(a.state, AgentState::Idle | AgentState::Done)) {
                w.sending = true;
                out.push((w.agent.clone(), w.text.clone()));
            }
            true
        });
        out
    }

    /// How a send went: it `reached` the machine (done, whatever it answered), or not (it waits for the next chance).
    pub fn settle(&mut self, agent: &str, reached: bool) {
        if reached {
            self.waiting.retain(|w| w.agent != agent);
        } else if let Some(w) = self.waiting.iter_mut().find(|w| w.agent == agent) {
            w.sending = false;
        }
    }
}

/// Whether a refused `agent.prompt` leaves the first message waiting for the next chance (within [`READY_WAIT`]) instead of dropping
/// it, as the window does: the machine was not reached, or the agent waits for an answer first. A full queue is not retried.
pub fn not_sent(code: &str) -> bool {
    code.is_empty() || code == "node.offline" || code == "agent.blocked"
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_preset_reads_as_the_window_reads_it() {
        let p = bundled().expect("the bundled preset");
        assert_eq!(
            p.kinds,
            ["wrongstack-acp", "opencode-acp", "claude-code", "codex"]
        );
        assert!(!p.workspace);
        assert!(p
            .instruction
            .starts_with("You are the helper agent of this project."));
        assert!(p.instruction.chars().count() <= INSTRUCTION_MAX);
    }

    #[test]
    fn a_preset_is_checked_and_holds_nothing_but_kinds_settings_and_a_message() {
        let p = read(
            r#"{"kinds": ["Bad", "shell", "codex", "codex", "a b", "claude-code"], "folder": "workspace",
                "settings": {"model": "o3", "effort": "high low", "Bad": "x", "options": "skip"},
                "options": ["skip-permissions"], "instruction": "  Hi\r\nthere\u202e\u0007 "}"#,
        )
        .unwrap();
        assert_eq!(p.kinds, ["codex", "claude-code"]);
        assert!(p.workspace);
        // `options` is a setting id here (a value of its own), never a launch option: the preset has no field for those.
        assert_eq!(
            p.settings,
            [
                ("model".to_string(), "o3".to_string()),
                ("options".to_string(), "skip".to_string())
            ]
        );
        assert_eq!(p.instruction, "Hi\nthere");
        assert!(read(r#"{"kinds": ["shell"]}"#).is_none());
        assert!(read("not json").is_none());
        let long = format!(
            r#"{{"kinds": ["codex"], "instruction": "{}"}}"#,
            "x".repeat(3000)
        );
        assert_eq!(
            read(&long).unwrap().instruction.chars().count(),
            INSTRUCTION_MAX
        );
    }

    #[test]
    fn the_first_installed_kind_of_the_preset_is_picked_or_none() {
        let p = bundled().unwrap();
        assert_eq!(pick(&p, &["codex", "claude-code"]), Some("claude-code"));
        assert_eq!(pick(&p, &["shell", "other"]), None);
        assert!(takes_first_message(3) && takes_first_message(4));
        assert!(!takes_first_message(1) && !takes_first_message(2));
    }

    #[test]
    fn the_first_message_waits_for_a_chat_agent_between_turns_and_is_sent_once() {
        let t0 = Instant::now();
        let mut m = FirstMessages::default();
        m.queue("n/agent-1", "brief", t0);
        let seen = |state, terminal, running| Seen {
            id: "n/agent-1",
            state,
            terminal,
            running,
        };
        // Not in the snapshot yet, then working: nothing.
        assert!(m.due(&[], t0).is_empty());
        assert!(m
            .due(&[seen(AgentState::Working, false, true)], t0)
            .is_empty());
        // Between turns: once, and not offered again while it is sent.
        let idle = [seen(AgentState::Idle, false, true)];
        assert_eq!(
            m.due(&idle, t0),
            [("n/agent-1".to_string(), "brief".to_string())]
        );
        assert!(m.due(&idle, t0).is_empty());
        // The machine was away: it waits for the next chance; it reached: done.
        m.settle("n/agent-1", false);
        assert_eq!(m.due(&idle, t0).len(), 1);
        m.settle("n/agent-1", true);
        assert!(m.is_empty());
        // A terminal agent, one that stopped, and one not ready in time get nothing.
        for agents in [
            vec![seen(AgentState::Idle, true, true)],
            vec![seen(AgentState::Idle, false, false)],
        ] {
            m.queue("n/agent-1", "brief", t0);
            assert!(m.due(&agents, t0).is_empty());
            assert!(m.is_empty());
        }
        m.queue("n/agent-1", "brief", t0);
        assert!(m
            .due(&idle, t0 + READY_WAIT + Duration::from_secs(1))
            .is_empty());
        assert!(m.is_empty());
        assert!(
            not_sent("node.offline") && not_sent("agent.blocked") && !not_sent("agent.queue_full")
        );
    }
}
