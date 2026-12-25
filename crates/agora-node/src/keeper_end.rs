//! ADR-0202 decision 2: the way out when the terminal holder (the agents' keeper) never answers again. Only the person's own
//! `agora down --agents` comes here, after the holder was asked to end and was still there: it ends each agent the node's ledger
//! names in that holder, one proved process at a time (ADR-0079 decision 8), then the holder by force, checked the same way.

use std::time::{Duration, Instant};

use agora_platform::ProcessIdentity;

use crate::ledger::Entry;

/// How long an agent's processes have to end by themselves once asked, as when a holder died (ADR-0079 decision 8).
const TERM_WAIT: Duration = Duration::from_secs(5);
/// How long one forced round is waited for, and how many there are at most.
const KILL_WAIT: Duration = Duration::from_secs(5);
const ROUNDS: u32 = 5;

/// One agent of the holder, and the process the ledger recorded for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub agent: String,
    pub pid: u32,
}

/// What [`end_by_force`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Forced {
    /// Agents whose recorded process was ended with its group.
    pub ended: Vec<Named>,
    /// Agents left alone: their process could not be proved to be the recorded one while something may still run.
    pub unproved: Vec<Named>,
    /// Agents whose proved processes were told to end and still run.
    pub running: Vec<Named>,
    /// The holder itself ended.
    pub holder_ended: bool,
}

/// What the ledger's entry says of the process that runs now.
enum Found {
    /// The recorded process, and every member of its group with it, listed before anything is told to end.
    Proved(ProcessIdentity, Vec<ProcessIdentity>),
    /// Nothing of it runs.
    Gone,
    Unproved,
}

/// The processes `entry`'s agent consists of. A leader that is not the recorded process yields no members (ADR-0079 decision 8).
fn find(entry: &Entry) -> Found {
    let Some(was) = entry.process() else {
        return Found::Unproved;
    };
    // `None`: a system without process groups; the leader alone is ended here, the rest goes with the holder's job.
    let members = || agora_platform::group_members(was.group).ok();
    match agora_platform::process_identity(was.pid) {
        Ok(now) if crate::spawn_record::same_process(&was, &now) => {
            let mut all = vec![now.clone()];
            if now.group == was.pid {
                all.extend(members().into_iter().flatten().filter(|m| m.pid != now.pid));
            }
            Found::Proved(now, all)
        }
        // The number is free and nobody is in the group that had it: nothing of the agent is left.
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && members().is_none_or(|m| m.is_empty()) =>
        {
            Found::Gone
        }
        _ => Found::Unproved,
    }
}

/// The process `m` names, as it is now: `None` once it ended, whoever has its number then.
fn now(m: &ProcessIdentity) -> Option<ProcessIdentity> {
    agora_platform::process_identity(m.pid)
        .ok()
        .filter(|n| crate::spawn_record::same_process(m, n))
}

/// Ends the one process `m` names if it still is that process. Never a whole group: `m` may lead one that has others in it by now.
fn kill(m: &ProcessIdentity) {
    if let Some(n) = now(m) {
        let _ = agora_platform::kill_one_if_same(&n);
    }
}

/// The members `leader`'s group has now that are not in `known`: made after the first list, by a process that was still running then.
/// None once another process has the leader's number: the group is then that one's.
fn made_since(leader: &ProcessIdentity, known: &[ProcessIdentity]) -> Vec<ProcessIdentity> {
    if leader.group != leader.pid {
        return Vec::new();
    }
    let members = agora_platform::group_members(leader.pid).unwrap_or_default();
    // Read after the list: a process that took the number before the list was read is seen here.
    if agora_platform::process_identity(leader.pid)
        .is_ok_and(|n| !crate::spawn_record::same_process(leader, &n))
    {
        return Vec::new();
    }
    members
        .into_iter()
        .filter(|m| {
            m.boot == leader.boot
                && m.started >= leader.started
                && !known
                    .iter()
                    .any(|k| crate::spawn_record::same_process(k, m))
        })
        .collect()
}

fn wait_gone(of: &[ProcessIdentity], wait: Duration) {
    let end = Instant::now() + wait;
    while of.iter().any(|m| now(m).is_some()) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Ends what the ledger's `entries` name in the holder `(pid, start time)`, then that holder. Everything is listed before the first
/// signal, and each process is checked again before each one.
pub fn end_by_force(entries: &[Entry], holder: (u32, u64)) -> Forced {
    let mut done = Forced::default();
    // Run in one of these agents' terminals, this command does not end itself before it has said what it did.
    let me = std::process::id();
    let mut proved: Vec<(Named, ProcessIdentity, Vec<ProcessIdentity>)> = Vec::new();
    for e in entries {
        if e.ended || (e.holder_pid, e.holder_started) != holder {
            continue;
        }
        let named = Named {
            agent: e.agent_id.clone(),
            pid: e.pid,
        };
        match find(e) {
            Found::Proved(leader, mut all) => {
                all.retain(|m| m.pid != me && m.pid != holder.0);
                proved.push((named, leader, all));
            }
            Found::Gone => {}
            Found::Unproved => done.unproved.push(named),
        }
    }
    let first: Vec<ProcessIdentity> = proved.iter().flat_map(|(_, _, m)| m.clone()).collect();
    for m in &first {
        let _ = agora_platform::terminate_if_started(m.pid, m.started);
    }
    wait_gone(&first, TERM_WAIT);
    // The groups are read again after each forced round: a member may have made a process since they were listed.
    for _ in 0..ROUNDS {
        let mut told = Vec::new();
        for (_, leader, members) in &mut proved {
            let since = made_since(leader, members);
            members.extend(
                since
                    .into_iter()
                    .filter(|m| m.pid != me && m.pid != holder.0),
            );
            told.extend(members.iter().filter(|m| now(m).is_some()).cloned());
        }
        if told.is_empty() {
            break;
        }
        told.iter().for_each(kill);
        wait_gone(&told, KILL_WAIT);
    }
    if let Ok(h) = agora_platform::process_identity(holder.0) {
        if h.started == holder.1 {
            kill(&h);
            wait_gone(std::slice::from_ref(&h), KILL_WAIT);
        }
    }
    done.holder_ended = agora_platform::process_start_time(holder.0) != Some(holder.1);
    for (named, _, members) in proved {
        if members.iter().any(|m| now(m).is_some()) {
            done.running.push(named);
        } else {
            done.ended.push(named);
        }
    }
    done
}
