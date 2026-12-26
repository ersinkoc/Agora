//! ADR-0213: whether an agent whose own tool asks before each call of the mesh server (Claude Code) may read and send messages without
//! that question. The machine's person says so in one policy line, `mesh.unasked_tools = off | messages` (default off), with
//! `agora node message-tools`. The node follows the line while it runs; an agent has what it was started with until its next start.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::daemon::{policy_of, POLICY_FILE};

const KEY: &str = "mesh.unasked_tools";

/// Whether the policy `text` lets them.
pub fn allowed_by(text: &str) -> bool {
    policy_of(text).unasked_tools
}

/// The policy `text` saying `allow`, every other line as it was; `None` when it says so already. The choice stands in one line: earlier
/// ones of the same name go.
pub fn set(text: &str, allow: bool) -> Option<String> {
    if allowed_by(text) == allow {
        return None;
    }
    let mut out = String::with_capacity(text.len() + 40);
    for line in text.split_inclusive('\n') {
        let named = line.split_once('=').is_some_and(|(k, _)| k.trim() == KEY);
        if !named {
            out.push_str(line);
        }
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(KEY);
    out.push_str(if allow { " = messages\n" } else { " = off\n" });
    Some(out)
}

/// The agents of the data folder `data` that run now, by the session ledger.
fn running(data: &Path) -> Vec<crate::ledger::Entry> {
    crate::ledger::read_entries(data)
        .unwrap_or_default()
        .into_iter()
        .filter(crate::ledger::Entry::still_running)
        .collect()
}

/// How many agents of the kinds `kinds` run now: each keeps what it was started with.
pub fn running_of(data: &Path, kinds: &[&str]) -> usize {
    running(data)
        .iter()
        .filter(|e| kinds.contains(&e.kind.as_str()))
        .count()
}

/// Whether this process was started by an agent: the environment the node gives one, or a parent that is an agent's own process (as
/// ADR-0158 judges it). A plain terminal (`shell`) is the person's. It keeps an honest agent from choosing for the person; a process of
/// the same user can write the policy file all the same, which is why the change is recorded ([`Follow`]) and shown.
pub fn started_by_agent(data: &Path) -> bool {
    if ["AGORA_AGENT_SOCKET", "AGORA_REPORT_TOKEN"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
    {
        return true;
    }
    let agents = running(data);
    below_an_agent(
        std::process::id(),
        agents
            .iter()
            .filter_map(|e| Some((e.kind.as_str(), e.process()?.pid))),
    )
}

/// Whether `me` is, or runs below, one of the `agents` (kind and process) that is no plain terminal.
fn below_an_agent<'a>(me: u32, agents: impl Iterator<Item = (&'a str, u32)>) -> bool {
    agents
        .filter(|(kind, _)| *kind != crate::manifests::SHELL_KIND)
        .any(|(_, pid)| agora_platform::descends_from(me, pid, agora_platform::ANCESTRY_DEPTH))
}

/// The node's side: the line as it stands, looked at again while the node runs. Every change is written to the mesh's audit file.
pub struct Follow {
    policy: PathBuf,
    audit: PathBuf,
    on: Arc<AtomicBool>,
    /// The policy file as it was last read: when it was written and how long it was.
    seen: Option<(std::time::SystemTime, u64)>,
}

impl Follow {
    /// Reads the line of the data folder `data`.
    pub fn new(data: &Path) -> Self {
        let mut me = Self {
            policy: data.join(POLICY_FILE),
            audit: data.join(crate::mesh_notice::AUDIT_FILE),
            on: Arc::default(),
            seen: None,
        };
        // A change made while no node ran is seen by what the audit file said last.
        me.read(crate::mesh_notice::last_unasked(&me.audit));
        me
    }

    /// What the supervisor reads at each start.
    pub fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.on)
    }

    /// Looks at the file again when it changed.
    pub fn look(&mut self) {
        let before = self.on.load(Ordering::Acquire);
        self.read(before);
    }

    fn read(&mut self, before: bool) {
        let stamp = std::fs::metadata(&self.policy)
            .and_then(|m| Ok((m.modified()?, m.len())))
            .ok();
        if stamp.is_some() && stamp == self.seen {
            return;
        }
        self.seen = stamp;
        // A file that cannot be read says nothing, and nothing is off.
        let on = std::fs::read_to_string(&self.policy).is_ok_and(|text| allowed_by(&text));
        self.on.store(on, Ordering::Release);
        if on != before {
            crate::mesh_notice::audit_unasked(&self.audit, crate::daemon::now_ms(), None, on);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_the_word_messages_lets_them() {
        for (text, on) in [
            ("", false),
            ("mesh.unasked_tools = off\n", false),
            ("mesh.unasked_tools = messages\n", true),
            ("mesh.unasked_tools = \"messages\"\n", true),
            ("mesh.unasked_tools = all\n", false),
            (
                "mesh.unasked_tools = messages\nmesh.unasked_tools = on\n",
                false,
            ),
            ("# mesh.unasked_tools = messages\n", false),
        ] {
            assert_eq!(allowed_by(text), on, "{text}");
        }
        assert_eq!(
            policy_of("mesh.unasked_tools = all\n").problems,
            ["mesh.unasked_tools = all"]
        );
    }

    #[test]
    fn the_choice_is_one_line_and_every_other_line_stays() {
        let text = "# mine\nmesh.standby = on\nmesh.unasked_tools = off\r\nagents.self_report = on";
        let on = set(text, true).unwrap();
        assert_eq!(
            on,
            "# mine\nmesh.standby = on\nagents.self_report = on\nmesh.unasked_tools = messages\n"
        );
        assert_eq!(set(&on, true), None);
        let off = set(&on, false).unwrap();
        assert!(!allowed_by(&off) && !off.contains("messages"), "{off}");
        assert_eq!(set("", false), None, "off already");
    }

    /// A person who types the command in a plain terminal of Agora is a person.
    #[test]
    fn below_a_plain_terminal_is_the_person_and_below_an_agent_is_not() {
        let me = std::process::id();
        assert!(!below_an_agent(me, [("shell", me)].into_iter()));
        assert!(below_an_agent(me, [("claude-code", me)].into_iter()));
        assert!(!below_an_agent(me, std::iter::empty()));
    }

    #[test]
    fn a_change_of_the_line_is_followed_and_written_down_once() {
        let dir = std::env::temp_dir().join(format!("agora-unasked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(POLICY_FILE);
        let lines = || {
            std::fs::read_to_string(dir.join(crate::mesh_notice::AUDIT_FILE))
                .unwrap_or_default()
                .lines()
                .map(|l| l.split_once(' ').unwrap().1.to_string())
                .collect::<Vec<_>>()
        };
        let mut f = Follow::new(&dir);
        let flag = f.flag();
        assert!(!flag.load(Ordering::Acquire) && lines().is_empty());
        std::fs::write(&file, "mesh.unasked_tools = messages\n").unwrap();
        f.look();
        f.look();
        assert!(flag.load(Ordering::Acquire));
        let on = "unasked_tools machine count=0 messages";
        assert_eq!(lines(), [on]);
        // The next node finds it as it was: nothing changed.
        drop(f);
        let mut f = Follow::new(&dir);
        assert!(f.flag().load(Ordering::Acquire));
        assert_eq!(lines(), [on]);
        // Taken away with the whole file.
        std::fs::remove_file(&file).unwrap();
        f.look();
        assert!(!f.flag().load(Ordering::Acquire));
        assert_eq!(lines(), [on, "unasked_tools machine count=0 off"]);
        drop(f);
        // Changed while no node ran.
        std::fs::write(&file, "mesh.unasked_tools = messages\n").unwrap();
        assert!(Follow::new(&dir).flag().load(Ordering::Acquire));
        assert_eq!(lines().len(), 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
