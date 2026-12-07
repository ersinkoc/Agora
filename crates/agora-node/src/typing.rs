//! ADR-0041 Amendment B, A2 (t-3740): whether typing into this machine's terminal agents through the hub asks for a grant each
//! time or never, chosen at the machine itself.
//!
//! `agora node typing ask|free|status` rewrites the `signed_commands` line of `<data>/policy` with these functions, and the node
//! follows that line ([`crate::grants::Grants::follow_policy`]), so the change applies within seconds with no restart. Nothing reaches
//! it through the hub: no command changes it, and the window only shows the state.
//!
//! - `free` takes the exact members of the effect class ([`TERMINAL_INPUT`]) out of the line, and nothing else. A pattern that covers a
//!   member (`terminal.*`, `agent.*`, `task.*`, `*`) is refused, naming it: dropping it would ungate more than typing, and keeping it
//!   keeps typing gated. A machine with a device limited to projects (ADR-0049) is refused: there typing stays gated.
//! - `ask` adds `terminal.input` (which gates the whole class) unless typing is gated already, writing the line when there is none.
//! - Every other line of the file is kept byte for byte. The line in force is the last `signed_commands` line, as the node reads it.
//! - A `signed_commands` line without `=` makes the node gate everything that changes something ([`crate::daemon::SignedUnread`]):
//!   typing asks, the state says why, and `free` is refused until the line is fixed.

use crate::daemon::{policy_of, Policy, SignedUnread};
use crate::grants::{matches, TERMINAL_INPUT};

const KEY: &str = "signed_commands";

/// Whether typing into a terminal agent asks for a grant here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typing {
    /// The policy gates it: each routed keystroke needs a live grant.
    Asks,
    /// Not gated: routed typing needs no grant (the state of a node whose owner never listed it).
    NeverAsks,
    /// Gated because a device here is limited to projects; `free` is refused.
    TeamAsks,
    /// Gated, with everything that changes something, because the node cannot read the `signed_commands` line (the policy file, or a
    /// line without `=` or with a value that is not a list of command names); `free` is refused until the line is fixed.
    UnreadAsks(SignedUnread),
}

/// Why `free` leaves the file as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// A device here is limited to projects (ADR-0049).
    TeamMode,
    /// This pattern of the line covers a member of the class, and more than it.
    Covers(String),
    /// The node cannot read a `signed_commands` line (no `=`, or a value that is not a list of command names): it gates everything
    /// that changes something until the line is fixed.
    Unparseable,
}

/// What `policy` makes of typing, as the node applies it.
pub fn typing_of(policy: &Policy) -> Typing {
    if let Some(unread) = policy.signed_unread {
        Typing::UnreadAsks(unread)
    } else if !policy.device_projects.is_empty() {
        Typing::TeamAsks
    } else if policy
        .effective_signed_commands()
        .requires_as(TERMINAL_INPUT[0], true)
    {
        Typing::Asks
    } else {
        Typing::NeverAsks
    }
}

/// ADR-0041 Amendment C (t-3922): `typing` as the node says it (`NodeTyping`): the mode, and for a line it cannot read only the reason
/// code ([`SignedUnread::code`]), never the file's text, a path or a pattern.
pub fn report(typing: Typing) -> agora_protocol::v1::NodeTyping {
    use agora_protocol::v1::{NodeTyping, NodeTypingMode};
    let (mode, reason) = match typing {
        Typing::Asks => (NodeTypingMode::Asks, ""),
        Typing::NeverAsks => (NodeTypingMode::Free, ""),
        Typing::TeamAsks => (NodeTypingMode::Team, ""),
        Typing::UnreadAsks(unread) => (NodeTypingMode::Unread, unread.code()),
    };
    NodeTyping {
        mode: mode.into(),
        reason: reason.to_string(),
    }
}

/// The policy `text` with typing gated again, or `None` when it already is (a device limited to projects included).
pub fn ask(text: &str) -> Option<String> {
    if typing_of(&policy_of(text)) != Typing::NeverAsks {
        return None;
    }
    Some(match last_line(text) {
        Some(line) => {
            let mut patterns = line.patterns.clone();
            patterns.push(TERMINAL_INPUT[0].to_string());
            line.rewritten(text, &patterns)
        }
        None => {
            let mut out = text.to_string();
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(KEY);
            out.push_str(" = ");
            out.push_str(TERMINAL_INPUT[0]);
            out.push('\n');
            out
        }
    })
}

/// The policy `text` with typing no longer gated, or `None` when it is not gated already.
pub fn free(text: &str) -> Result<Option<String>, Refusal> {
    match typing_of(&policy_of(text)) {
        Typing::UnreadAsks(_) => return Err(Refusal::Unparseable),
        Typing::TeamAsks => return Err(Refusal::TeamMode),
        Typing::Asks | Typing::NeverAsks => {}
    }
    let Some(line) = last_line(text) else {
        return Ok(None);
    };
    let mut kept = Vec::with_capacity(line.patterns.len());
    for pattern in &line.patterns {
        if TERMINAL_INPUT.contains(&pattern.as_str()) {
            continue;
        }
        if TERMINAL_INPUT.iter().any(|m| matches(pattern, m)) {
            return Err(Refusal::Covers(pattern.clone()));
        }
        kept.push(pattern.clone());
    }
    if kept.len() == line.patterns.len() {
        return Ok(None);
    }
    // An empty line is kept, not removed: an earlier `signed_commands` line would be in force again.
    Ok(Some(line.rewritten(text, &kept)))
}

/// The `signed_commands` line in force: where its text is (without its line end) and its patterns.
struct Line {
    start: usize,
    end: usize,
    patterns: Vec<String>,
}

impl Line {
    fn rewritten(&self, text: &str, patterns: &[String]) -> String {
        let line = if patterns.is_empty() {
            format!("{KEY} =")
        } else {
            format!("{KEY} = {}", patterns.join(", "))
        };
        format!("{}{line}{}", &text[..self.start], &text[self.end..])
    }
}

/// The last `signed_commands` line of `text`, read as [`policy_of`] reads it (trimmed, `#` lines skipped, the key before the first
/// `=`).
fn last_line(text: &str) -> Option<Line> {
    let mut found = None;
    let mut start = 0;
    for raw in text.split_inclusive('\n') {
        let content = raw.trim_end_matches(['\n', '\r']);
        let line = content.trim();
        if !line.is_empty() && !line.starts_with('#') {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == KEY {
                    found = Some(Line {
                        start,
                        end: start + content.len(),
                        patterns: v
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .collect(),
                    });
                }
            }
        }
        start += raw.len();
    }
    found
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn typing(text: &str) -> Typing {
        typing_of(&policy_of(text))
    }

    #[test]
    fn free_takes_out_only_the_typing_commands_and_keeps_every_other_line_byte_for_byte() {
        let text = "# mine\r\nskip_permissions = confined_only\r\n  signed_commands = agent.start, terminal.input,agent.prompt, \
                    task.dispatch, files.write\r\nmesh.remote = true";
        assert_eq!(typing(text), Typing::Asks);
        let freed = free(text).unwrap().unwrap();
        assert_eq!(
            freed,
            "# mine\r\nskip_permissions = confined_only\r\nsigned_commands = agent.start, files.write\r\nmesh.remote = true"
        );
        assert_eq!(typing(&freed), Typing::NeverAsks);
        assert_eq!(
            policy_of(&freed).effective_signed_commands().0,
            ["agent.start", "files.write"]
        );
        assert_eq!(free(&freed), Ok(None), "already never asks");
        // Back: the line gets `terminal.input`, which gates the whole class, and nothing else moves.
        let asked = ask(&freed).unwrap();
        assert_eq!(
            asked,
            "# mine\r\nskip_permissions = confined_only\r\nsigned_commands = agent.start, files.write, terminal.input\r\nmesh.remote = true"
        );
        assert_eq!(typing(&asked), Typing::Asks);
        assert!(policy_of(&asked)
            .effective_signed_commands()
            .requires_as("task.dispatch", true));
        assert_eq!(ask(&asked), None, "already asks");
    }

    #[test]
    fn a_pattern_that_covers_typing_and_more_is_refused_by_name() {
        for (line, pattern) in [
            ("signed_commands = terminal.*", "terminal.*"),
            ("signed_commands = agent.start, agent.*", "agent.*"),
            ("signed_commands = task.*, files.write", "task.*"),
            ("signed_commands = terminal.input, *", "*"),
        ] {
            assert_eq!(free(line), Err(Refusal::Covers(pattern.into())), "{line}");
        }
    }

    #[test]
    fn with_no_line_free_has_nothing_to_do_and_ask_writes_one() {
        assert_eq!(free(""), Ok(None));
        assert_eq!(free("mesh.remote = true\n"), Ok(None));
        assert_eq!(typing(""), Typing::NeverAsks);
        assert_eq!(ask("").unwrap(), "signed_commands = terminal.input\n");
        assert_eq!(
            ask("mesh.remote = true").unwrap(),
            "mesh.remote = true\nsigned_commands = terminal.input\n"
        );
        assert_eq!(
            ask("# signed_commands = files.write\n").unwrap(),
            "# signed_commands = files.write\nsigned_commands = terminal.input\n",
            "a comment is not a line in force"
        );
    }

    #[test]
    fn the_last_line_is_the_one_in_force_and_an_emptied_one_stays() {
        let text =
            "signed_commands = terminal.input, files.write\nsigned_commands = terminal.input\n";
        let freed = free(text).unwrap().unwrap();
        assert_eq!(
            freed,
            "signed_commands = terminal.input, files.write\nsigned_commands =\n"
        );
        assert_eq!(typing(&freed), Typing::NeverAsks);
        assert!(policy_of(&freed).effective_signed_commands().0.is_empty());
    }

    /// The step after t-3740: a `signed_commands` line the node cannot read gates everything that changes something, typing included,
    /// so typing asks, says why, and cannot be turned off alone: `free` is refused until the line is fixed, and `ask` has nothing to do.
    #[test]
    fn a_signed_commands_line_the_node_cannot_read_keeps_typing_asking_and_says_why() {
        let text = "mesh.remote = true\nsigned_commands terminal.input\n";
        assert_eq!(
            typing(text),
            Typing::UnreadAsks(crate::daemon::SignedUnread::Line)
        );
        assert_eq!(free(text), Err(Refusal::Unparseable));
        assert_eq!(ask(text), None);
        // A readable line that leaves typing out does not help while the broken one is there.
        let both = "signed_commands = files.write\nsigned_commands: agent.start\n";
        assert_eq!(
            typing(both),
            Typing::UnreadAsks(crate::daemon::SignedUnread::Line)
        );
        assert_eq!(free(both), Err(Refusal::Unparseable));
        // A value it cannot take is the same (agora-ac's F1): spaces between the commands match nothing.
        let spaced = "signed_commands = terminal.input files.write\n";
        assert_eq!(
            typing(spaced),
            Typing::UnreadAsks(crate::daemon::SignedUnread::Line)
        );
        assert_eq!(free(spaced), Err(Refusal::Unparseable));
        assert_eq!(ask(spaced), None);
    }

    #[test]
    fn a_device_limited_to_projects_keeps_typing_asking() {
        let team = "device.web-1.projects = shop\n";
        assert_eq!(typing(team), Typing::TeamAsks);
        assert_eq!(free(team), Err(Refusal::TeamMode));
        assert_eq!(ask(team), None, "the team default gates it");
        // A line written by hand without typing: the node gates it anyway, and `free` is still refused.
        let hand = "device.web-1.projects = shop\nsigned_commands = files.write\n";
        assert_eq!(typing(hand), Typing::TeamAsks);
        assert!(policy_of(hand)
            .effective_signed_commands()
            .requires_as("agent.prompt", true));
        assert_eq!(free(hand), Err(Refusal::TeamMode));
        assert_eq!(ask(hand), None);
    }

    /// ADR-0041 Amendment C (t-3922): each mode as the node says it, the reason only for a line it cannot read and only as its code.
    #[test]
    fn each_mode_is_said_with_a_reason_code_only_when_unread() {
        use agora_protocol::v1::NodeTypingMode;
        for (typing, mode, reason) in [
            (Typing::Asks, NodeTypingMode::Asks, ""),
            (Typing::NeverAsks, NodeTypingMode::Free, ""),
            (Typing::TeamAsks, NodeTypingMode::Team, ""),
            (
                Typing::UnreadAsks(SignedUnread::File),
                NodeTypingMode::Unread,
                "policy.unreadable",
            ),
            (
                Typing::UnreadAsks(SignedUnread::Line),
                NodeTypingMode::Unread,
                "policy.signed_commands_unparseable",
            ),
        ] {
            let said = report(typing);
            assert_eq!(said.mode(), mode, "{typing:?}");
            assert_eq!(said.reason, reason, "{typing:?}");
        }
    }
}
