//! `agora agent standby AGENT_ID on|off` and `agora agent standby show` (ADR-0167): the machine's owner enrolls a running agent in
//! Mesh standby for its current run, or ends it. Nothing goes to the node's socket or the hub: the command writes the owner's request
//! in the node's data folder and reads the node's answer there (the rules are [`agora_node::mesh_standby`]). Only someone who can
//! write this Agora home's data folder can enroll an agent, and no window or agent can.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use agora_i18n::key;
use agora_node::mesh_standby::{
    file_name_ok, prepare, request_path, result_path, Outcome, Refusal, Request,
};

use crate::trustcli::refuse_wrong_data_folder;
use crate::{home, Opts, Say};

/// How long the command waits for the node's answer (it looks once a second).
const ANSWER_WAIT: Duration = Duration::from_secs(5);

fn data_dir(o: &Opts) -> PathBuf {
    o.data.clone().unwrap_or_else(|| home().join("data"))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

pub(crate) fn standby(say: &Say, o: &Opts) -> ExitCode {
    if let Some(code) = refuse_wrong_data_folder(say, o) {
        return code;
    }
    let data = data_dir(o);
    match o
        .positional
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["show"] => show(say, &data),
        [id, word @ ("on" | "off")] if file_name_ok(id) => ask(say, &data, id, *word == "on"),
        _ => {
            say.err(key!("cli-agent-standby-usage"), &[]);
            ExitCode::from(2)
        }
    }
}

/// Writes the request and waits for the node's answer to it.
fn ask(say: &Say, data: &Path, id: &str, on: bool) -> ExitCode {
    let at = now_ms();
    let request = if on {
        Request::On(at)
    } else {
        Request::Off(at)
    };
    if prepare(data)
        .and_then(|()| {
            agora_platform::write_private(&request_path(data, id), request.line().as_bytes())
        })
        .is_err()
    {
        say.err(
            key!("cli-agent-standby-unwritable"),
            &[("dir", data.display().to_string().into())],
        );
        return ExitCode::from(1);
    }
    let end = Instant::now() + ANSWER_WAIT;
    let outcome = loop {
        // The node's answer to this request: one written at or after it.
        if let Some(outcome) = answer_since(data, id, at) {
            break Some(outcome);
        }
        if Instant::now() >= end {
            break None;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    match outcome {
        Some(outcome) => say_outcome(say, id, outcome),
        None => {
            // Not taken up: the request is removed, so a node that starts later never binds whatever runs then. The node may have
            // taken it in that same moment: its answer, if one is there now, is what is said.
            let _ = std::fs::remove_file(request_path(data, id));
            match answer_since(data, id, at) {
                Some(outcome) => say_outcome(say, id, outcome),
                None => {
                    say.err(
                        key!("cli-agent-standby-no-answer"),
                        &[("agent_id", id.to_string().into())],
                    );
                    ExitCode::from(1)
                }
            }
        }
    }
}

/// Says what the node did with the request, and the exit code for it.
fn say_outcome(say: &Say, id: &str, outcome: Outcome) -> ExitCode {
    let agent = [("agent_id", id.to_string().into())];
    match outcome {
        Outcome::Bound(_) => {
            say.out(key!("cli-agent-standby-on"), &agent);
            ExitCode::SUCCESS
        }
        Outcome::Off => {
            say.out(key!("cli-agent-standby-off"), &agent);
            ExitCode::SUCCESS
        }
        Outcome::Refused(why) => {
            let k = match why {
                Refusal::Policy => key!("cli-agent-standby-refused-policy"),
                Refusal::NotRunning => key!("cli-agent-standby-refused-not_running"),
                Refusal::Unsupported => key!("cli-agent-standby-refused-unsupported"),
                Refusal::Stale => key!("cli-agent-standby-refused-stale"),
                Refusal::Unreadable => key!("cli-agent-standby-refused-unreadable"),
            };
            say.err(k, &agent);
            ExitCode::from(1)
        }
    }
}

/// The node's answer for `id` written at or after `at` (the same machine's clock).
fn answer_since(data: &Path, id: &str, at: u64) -> Option<Outcome> {
    std::fs::read_to_string(result_path(data, id))
        .ok()
        .and_then(|t| Outcome::parse(&t))
        .filter(|(_, written)| *written >= at)
        .map(|(o, _)| o)
}

/// The agents enrolled now, one id a line, as the node wrote them.
fn show(say: &Say, data: &Path) -> ExitCode {
    let ids = agora_node::mesh_standby::read_bound(data);
    // ADR-0167 point 4: while a run is enrolled the node writes how each of its agents is reached; otherwise only the ids.
    let reach = agora_node::mesh_standby::read_reach(data);
    if ids.is_empty() && reach.is_empty() {
        say.out(key!("cli-agent-standby-none"), &[]);
    }
    if reach.is_empty() {
        for id in ids {
            println!("{id}");
        }
    }
    for (id, word) in reach {
        let k = match word.as_str() {
            "waiting" => key!("cli-agent-standby-reach-waiting"),
            "wake" => key!("cli-agent-standby-reach-wake"),
            _ => key!("cli-agent-standby-reach-unread"),
        };
        say.out(k, &[("agent_id", id.into())]);
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_core::AgentId;
    use agora_i18n::Catalog;
    use agora_node::mesh_standby::{Live, Standby};
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    /// The command against a stand-in for the node's look (the real rules, on the same folder): it answers, and `show` lists.
    #[test]
    fn the_command_writes_the_request_and_says_the_nodes_answer() {
        let dir = std::env::temp_dir().join(format!("agora-standby-cmd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A node's data folder (the commands refuse a folder that holds none of a node's files).
        std::fs::write(dir.join(agora_node::daemon::POLICY_FILE), "").unwrap();
        let o = |words: &[&str]| Opts {
            data: Some(dir.clone()),
            positional: words.iter().map(|w| w.to_string()).collect(),
            ..Opts::default()
        };
        let say = Say(Catalog::english());
        // Words it does not take, and an id that is no file name.
        assert_eq!(standby(&say, &o(&["agent-1"])), ExitCode::from(2));
        assert_eq!(standby(&say, &o(&["../x", "on"])), ExitCode::from(2));
        assert_eq!(standby(&say, &o(&["show"])), ExitCode::SUCCESS);

        let stop = Arc::new(AtomicBool::new(false));
        let node = {
            let (dir, stop) = (dir.clone(), Arc::clone(&stop));
            std::thread::spawn(move || {
                let mut s = Standby::open(Some(&dir));
                let live: BTreeMap<AgentId, Live> = [
                    (
                        AgentId::new("agent-1"),
                        Live {
                            run: [1; 16],
                            structured: true,
                            terminal: false,
                        },
                    ),
                    (
                        AgentId::new("agent-2"),
                        Live {
                            run: [2; 16],
                            structured: false,
                            // A terminal agent Agora cannot type its note into.
                            terminal: false,
                        },
                    ),
                ]
                .into();
                // Runs noted before any request, as the node's look does.
                s.note_runs(
                    live.values().map(|l| l.run),
                    now_ms().saturating_sub(10_000),
                );
                while !stop.load(Ordering::Relaxed) {
                    s.look(true, &live, now_ms());
                    std::thread::sleep(Duration::from_millis(50));
                }
            })
        };
        assert_eq!(standby(&say, &o(&["agent-1", "on"])), ExitCode::SUCCESS);
        assert_eq!(agora_node::mesh_standby::read_bound(&dir), ["agent-1"]);
        assert_eq!(standby(&say, &o(&["agent-2", "on"])), ExitCode::from(1));
        assert_eq!(standby(&say, &o(&["agent-3", "on"])), ExitCode::from(1));
        assert_eq!(standby(&say, &o(&["agent-1", "off"])), ExitCode::SUCCESS);
        assert!(agora_node::mesh_standby::read_bound(&dir).is_empty());
        stop.store(true, Ordering::Relaxed);
        node.join().unwrap();

        // No node: no answer, and the request is taken back so a node that starts later never binds anything with it.
        assert_eq!(standby(&say, &o(&["agent-1", "on"])), ExitCode::from(1));
        assert!(!request_path(&dir, "agent-1").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
