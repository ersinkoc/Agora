//! ADR-0096 in the terminal client: Helper, a ready agent started from the bundled preset (`manifests/agents/presets/helper.json`, the
//! one the window uses). The preset is data, read through the same checks the window makes: which kinds to start, in order of
//! preference, the launch settings to preselect, and the first message. A preset never holds launch options: whether an agent may act
//! without asking is asked and confirmed at the start, as for any start. Pure: no I/O, no time but what is given.
//!
//! The first message goes, as the window sends it, with the ordinary `agent.prompt` once the new agent is in the snapshot and between
//! turns: to an agent with a conversation (an ACP or adapter kind), and to a terminal agent only of a kind with ready and typed screen
//! rules on a machine that offers `prompt.startup` (ADR-0145: the node types it only once the agent's input box is seen ready). Any other
//! terminal agent starts without it: a prompt typed at once could land in a sign-in or trust dialog while the program starts.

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

/// ADR-0145 point 2: the terminal kinds whose manifest has `[[ready]]` and `[[typed]]` screen rules (the kind list does not say so yet).
pub const READY_SCREEN_KINDS: &[&str] = &["claude-code", "codex", "wrongstack"];
/// ADR-0145 point 1: the node holds a starting terminal agent's prompt until its screen is ready.
pub const PROMPT_STARTUP: &str = "prompt.startup";
/// After a `not_ready` answer, a terminal agent's first message is sent again no sooner than this.
pub const NOT_READY_AGAIN: Duration = Duration::from_secs(3);

/// How a new agent gets its first message: in its conversation, or typed by its node's ready-screen rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum First {
    Chat,
    Terminal,
}

/// How a new agent of `kind`, at integration `level` (`IntegrationLevel`), on a machine whose published capabilities are
/// `capabilities` (`None`: not known), gets its first message, or `None`: it is not sent.
pub fn first_message(kind: &str, level: i32, capabilities: Option<&[String]>) -> Option<First> {
    if level == IntegrationLevel::L2Acp as i32 || level == IntegrationLevel::L3Adapter as i32 {
        return Some(First::Chat);
    }
    (READY_SCREEN_KINDS.contains(&kind)
        && capabilities.is_some_and(|c| c.iter().any(|n| n == PROMPT_STARTUP)))
    .then_some(First::Terminal)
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
    /// Typed by the node's ready-screen rule into the agent's terminal (ADR-0145), not sent to a conversation.
    terminal: bool,
    /// Not sent again before this (after a `not_ready` answer).
    not_before: Option<Instant>,
}

/// The first messages waiting for their agents (this client's memory only: a client closed before the agent is ready sends nothing).
#[derive(Debug, Default)]
pub struct FirstMessages {
    waiting: Vec<Waiting>,
}

impl FirstMessages {
    /// Waits to send `text` to `agent` (hub-wide id) once it is ready: to its conversation, or (`First::Terminal`) typed by its node's
    /// ready-screen rule. An empty text waits for nothing.
    pub fn queue(&mut self, agent: &str, text: &str, now: Instant, first: First) {
        if agent.is_empty() || text.is_empty() {
            return;
        }
        self.waiting.retain(|w| w.agent != agent);
        self.waiting.push(Waiting {
            agent: agent.to_string(),
            text: text.to_string(),
            until: now + READY_WAIT,
            sending: false,
            terminal: first == First::Terminal,
            not_before: None,
        });
    }

    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// The messages to send now: agents in the snapshot running and between turns, without a terminal (a conversation) or, for one
    /// typed by the ready-screen rule, with its terminal and not sooner than a `not_ready` answer allows. Each is marked as being sent
    /// until [`Self::settle`]. One for a conversation that turned out to have a terminal, one that stopped, or one not ready in time is
    /// dropped with no message.
    pub fn due(&mut self, agents: &[Seen<'_>], now: Instant) -> Vec<(String, String)> {
        let mut out = Vec::new();
        self.waiting.retain_mut(|w| {
            if w.sending {
                return true;
            }
            let agent = agents.iter().find(|a| a.id == w.agent);
            if now > w.until || agent.is_some_and(|a| (a.terminal && !w.terminal) || !a.running) {
                return false;
            }
            if w.terminal
                && (agent.is_some_and(|a| !a.terminal) || w.not_before.is_some_and(|t| now < t))
            {
                return true;
            }
            if agent.is_some_and(|a| matches!(a.state, AgentState::Idle | AgentState::Done)) {
                w.sending = true;
                out.push((w.agent.clone(), w.text.clone()));
            }
            true
        });
        out
    }

    /// How a send went: it `reached` the machine (done, whatever it answered), or not (it waits for the next chance; one typed by the
    /// ready-screen rule at least [`NOT_READY_AGAIN`] after `now`).
    pub fn settle(&mut self, agent: &str, reached: bool, now: Instant) {
        if reached {
            self.waiting.retain(|w| w.agent != agent);
        } else if let Some(w) = self.waiting.iter_mut().find(|w| w.agent == agent) {
            w.sending = false;
            if w.terminal {
                w.not_before = Some(now + NOT_READY_AGAIN);
            }
        }
    }
}

/// Whether a refused `agent.prompt` leaves the first message waiting for the next chance (within [`READY_WAIT`]) instead of dropping
/// it, as the window does: the machine was not reached, or the agent waits for an answer first (`reason`: the error's, empty when it
/// has none). A full queue is not retried, nor a message [`left_typed`].
pub fn not_sent(code: &str, reason: &str) -> bool {
    code.is_empty()
        || code == "node.offline"
        || (code == "agent.blocked" && !left_typed(code, reason))
}

/// ADR-0145: the first message was typed into a terminal agent's input box but could not be confirmed there, so it was not entered:
/// it is left there for the person and never sent again.
pub fn left_typed(code: &str, reason: &str) -> bool {
    code == "agent.blocked" && reason == "typed"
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
        assert!((3..=4).all(|l| first_message("x", l, None) == Some(First::Chat)));
        assert!((1..=2).all(|l| first_message("claude-code", l, None).is_none()));
    }

    #[test]
    fn the_first_message_waits_for_a_chat_agent_between_turns_and_is_sent_once() {
        let t0 = Instant::now();
        let mut m = FirstMessages::default();
        m.queue("n/agent-1", "brief", t0, First::Chat);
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
        m.settle("n/agent-1", false, t0);
        assert_eq!(m.due(&idle, t0).len(), 1);
        m.settle("n/agent-1", true, t0);
        assert!(m.is_empty());
        // A terminal agent, one that stopped, and one not ready in time get nothing.
        for agents in [
            vec![seen(AgentState::Idle, true, true)],
            vec![seen(AgentState::Idle, false, false)],
        ] {
            m.queue("n/agent-1", "brief", t0, First::Chat);
            assert!(m.due(&agents, t0).is_empty());
            assert!(m.is_empty());
        }
        m.queue("n/agent-1", "brief", t0, First::Chat);
        assert!(m
            .due(&idle, t0 + READY_WAIT + Duration::from_secs(1))
            .is_empty());
        assert!(m.is_empty());
        assert!(
            not_sent("node.offline", "")
                && not_sent("agent.blocked", "")
                && !not_sent("agent.queue_full", "")
        );
    }

    /// ADR-0145 point 2: a terminal agent gets it only of a kind with ready-screen rules on a machine that offers `prompt.startup`.
    #[test]
    fn a_terminal_agent_gets_the_first_message_only_where_its_machine_waits_for_its_ready_screen() {
        let caps = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let startup = caps(&["task.dispatch", PROMPT_STARTUP]);
        let older = caps(&["task.dispatch"]);
        let l1 = IntegrationLevel::L1Manifest as i32;
        for kind in ["claude-code", "codex", "wrongstack"] {
            assert_eq!(
                first_message(kind, l1, Some(&startup)),
                Some(First::Terminal)
            );
            assert_eq!(first_message(kind, l1, Some(&older)), None);
            assert_eq!(first_message(kind, l1, None), None);
        }
        assert_eq!(first_message("shell", l1, Some(&startup)), None);
        assert_eq!(first_message("aider", l1, Some(&startup)), None);
        for level in [IntegrationLevel::L2Acp, IntegrationLevel::L3Adapter] {
            assert_eq!(first_message("x", level as i32, None), Some(First::Chat));
        }
    }

    /// ADR-0145: typed by the node's rule once the agent has its terminal and is between turns; after `not_ready` again only a
    /// little later; after `typed` never again.
    #[test]
    fn a_terminal_agents_first_message_waits_for_its_terminal_and_a_not_ready_answer() {
        let t0 = Instant::now();
        let mut m = FirstMessages::default();
        m.queue("n/t", "brief", t0, First::Terminal);
        let seen = |state, terminal| Seen {
            id: "n/t",
            state,
            terminal,
            running: true,
        };
        // No terminal in the snapshot yet, or working: nothing, and it still waits.
        assert!(m.due(&[seen(AgentState::Idle, false)], t0).is_empty());
        assert!(m.due(&[seen(AgentState::Working, true)], t0).is_empty());
        assert!(!m.is_empty());
        let idle = [seen(AgentState::Idle, true)];
        assert_eq!(m.due(&idle, t0).len(), 1);
        // not_ready: not before NOT_READY_AGAIN.
        assert!(not_sent("agent.blocked", "not_ready"));
        m.settle("n/t", false, t0);
        assert!(m
            .due(&idle, t0 + NOT_READY_AGAIN - Duration::from_millis(1))
            .is_empty());
        assert_eq!(m.due(&idle, t0 + NOT_READY_AGAIN).len(), 1);
        // typed: reached, never again.
        assert!(left_typed("agent.blocked", "typed") && !not_sent("agent.blocked", "typed"));
        assert!(!left_typed("agent.blocked", "not_ready") && !left_typed("agent.blocked", ""));
        m.settle("n/t", true, t0);
        assert!(m.is_empty());
        // One that stopped is dropped.
        m.queue("n/t", "brief", t0, First::Terminal);
        let stopped = Seen {
            running: false,
            ..seen(AgentState::Idle, true)
        };
        assert!(m.due(&[stopped], t0).is_empty());
        assert!(m.is_empty());
    }
}
