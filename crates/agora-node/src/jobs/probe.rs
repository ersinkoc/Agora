//! ADR-0197 section 5 step 3 (slice b3c, t-11275): whether this machine can cap a job's memory, asked once when the node starts, off
//! its start path (a node never waits on it to start: until it answers, jobs stay off), and the runner's settings from the owner's
//! policy and the machine.

use std::time::{Duration, Instant};

use super::runner::{Caps, Config};
use crate::daemon::JobsPolicy;
use crate::job_queue::Slots;

/// How long the probe is waited for: an answer after it, or none at all, means the machine cannot cap a job's memory.
pub const PROBE_LIMIT: Duration = Duration::from_secs(10);
/// The target folders' budget when the policy gives none.
pub const TARGET_BUDGET: u64 = 50 << 30;
/// The cap the probe asks for and reads back.
const PROBE_CAP: u64 = 64 << 20;

/// Whether a job started now gets the memory cap it asks for: on Linux, a short program in a job scope capped at 64 MiB, its cap read
/// back from that scope; the scope's name ends in this node's own number, so the sweep of a gone node's scopes never takes it, and its
/// record is cleared after. On a system that caps a job's whole tree (Windows) yes; elsewhere no.
pub fn can_cap() -> bool {
    if agora_platform::TREE_CAPS_MEMORY {
        return true;
    }
    let name = format!("agora-job-probe-{}", std::process::id());
    let (argv, unit) =
        agora_platform::in_job_scope(vec!["sleep".into(), "5".into()], &name, Some(PROBE_CAP));
    let Some(unit) = unit else {
        return false;
    };
    let Some((program, args)) = argv.split_first() else {
        return false;
    };
    let Ok(mut child) = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return false;
    };
    let until = Instant::now() + PROBE_LIMIT;
    let mut capped = false;
    loop {
        if let Some(scope) = agora_platform::job_scope_named(child.id(), &unit) {
            capped = std::fs::read_to_string(scope.dir.join("memory.max"))
                .is_ok_and(|m| m.trim() == PROBE_CAP.to_string());
            break;
        }
        if Instant::now() > until || child.try_wait().ok().flatten().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    agora_platform::job_scope_ended_by_memory(&unit, Duration::ZERO);
    capped
}

/// `probe`'s answer, waited for at most `limit` on a thread of its own: no answer in time is `false` (the probe is left to end by
/// itself; its answer is dropped).
pub fn answer(probe: impl FnOnce() -> bool + Send + 'static, limit: Duration) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let started = std::thread::Builder::new()
        .name("agora-job-probe".into())
        .spawn(move || {
            let _ = tx.send(probe());
        });
    started.is_ok() && rx.recv_timeout(limit).unwrap_or(false)
}

/// What every cap is a whole number of: 1 MiB, which every page size divides.
const CAP_GRAIN: u64 = 1 << 20;

/// The runner's settings: the owner's slots and caps where the policy gives them, else the machine's own (taken now, never from each
/// reading). Where the machine cannot cap a job (`capped` false: only reached with `jobs.uncapped = on`), there is no cap at all, but on a
/// system whose runner can watch a job's memory (macOS, t-12690) the same numbers are the limits it ends a job over. A cap
/// over the machine's memory is taken as the machine's memory; every cap is a whole number of [`CAP_GRAIN`].
pub fn config(
    policy: &JobsPolicy,
    machine: &agora_platform::MachineStats,
    capped: bool,
    data: std::path::PathBuf,
) -> Config {
    let defaults = Slots::defaults(machine.cpu_count, machine.memory_available_bytes);
    let pick = |i: usize, d: u32| policy.slots[i].unwrap_or(d);
    let slots = Slots {
        build: pick(0, defaults.build),
        test: pick(1, defaults.test),
        browser: pick(2, defaults.browser),
        bench: pick(3, defaults.bench),
    };
    let fallback = Caps::defaults(machine.memory_total_bytes, slots);
    let total = machine.memory_total_bytes.max(1);
    // The kernel keeps a cgroup's `memory.max` in whole pages, and a job's cap is read back from it (`run::Scope`): a cap that is not
    // a whole number of pages reads back smaller, and the job would be ended as uncapped. Every page size divides 1 MiB.
    let cap = |i: usize, d: Option<u64>| {
        policy.memory[i]
            .map(|m| m.min(total))
            .or(d)
            .map(|c| (c / CAP_GRAIN).max(1) * CAP_GRAIN)
    };
    let watched = !capped && agora_platform::TREE_MEMORY_WATCHED;
    let caps = if capped || watched {
        Caps {
            build: cap(0, fallback.build),
            test: cap(1, fallback.test),
            browser: cap(2, fallback.browser),
            bench: None,
        }
    } else {
        Caps::default()
    };
    Config {
        data,
        target_budget: policy.target_budget.unwrap_or(TARGET_BUDGET),
        slots,
        caps,
        watched,
        node_pid: std::process::id(),
        sweep_orphans: true,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A probe that never answers is no answer, in about the time allowed, never a wait for it.
    #[test]
    fn a_probe_that_never_answers_means_no_cap() {
        let at = Instant::now();
        assert!(!answer(
            || {
                std::thread::sleep(Duration::from_secs(60));
                true
            },
            Duration::from_millis(200)
        ));
        assert!(at.elapsed() < Duration::from_secs(2));
        assert!(answer(|| true, Duration::from_secs(5)));
    }

    /// The owner's numbers win, a cap over the machine's memory is the machine's, a bench never has a cap, and a machine that cannot
    /// cap gives none at all.
    #[test]
    fn the_owners_numbers_win_and_no_cap_is_ever_pretended() {
        let machine = agora_platform::MachineStats {
            cpu_count: 16,
            cpu_busy_ticks: 0,
            cpu_total_ticks: 0,
            memory_total_bytes: 32 << 30,
            memory_available_bytes: 24 << 30,
        };
        let mut policy = JobsPolicy {
            on: true,
            ..Default::default()
        };
        policy.slots[0] = Some(1);
        policy.memory[1] = Some(100 << 30);
        let c = config(&policy, &machine, true, "/d".into());
        assert_eq!((c.slots.build, c.slots.test), (1, 2));
        assert_eq!(c.caps.test, Some(32 << 30), "never more than the machine");
        assert_eq!(c.caps.bench, None);
        assert!(c.caps.build.is_some_and(|b| b >= 6 << 30));
        assert_eq!(c.target_budget, TARGET_BUDGET);
        let none = config(&policy, &machine, false, "/d".into());
        // Where the runner watches a job's memory itself (macOS), the same numbers are its limits, never said as caps.
        assert_eq!(none.watched, agora_platform::TREE_MEMORY_WATCHED);
        let limits = if none.watched {
            c.caps
        } else {
            Caps::default()
        };
        assert_eq!(none.caps, limits);
        assert!(!c.watched);
    }

    /// A cap is read back from the kernel, which keeps it in whole pages: every cap, the machine's own share or the owner's, is a whole
    /// number of MiB, whatever the machine's memory and slots (a share of 29,707,718,656 bytes over 3 slots is not).
    #[test]
    fn every_cap_is_whole_pages_so_it_reads_back_as_asked() {
        for (total, build) in [(29_707_718_656u64, 1), (33_316_904_960, 2), (8 << 30, 1)] {
            let machine = agora_platform::MachineStats {
                cpu_count: 8,
                cpu_busy_ticks: 0,
                cpu_total_ticks: 0,
                memory_total_bytes: total,
                memory_available_bytes: total / 2,
            };
            let mut policy = JobsPolicy {
                on: true,
                ..Default::default()
            };
            policy.slots[0] = Some(build);
            policy.memory[2] = Some((3 << 30) + 12_345);
            let c = config(&policy, &machine, true, "/d".into());
            for cap in [c.caps.build, c.caps.test, c.caps.browser] {
                let cap = cap.unwrap();
                assert_eq!(cap % CAP_GRAIN, 0, "{total}: {cap}");
            }
            assert_eq!(c.caps.browser, Some(3 << 30), "the owner's, rounded down");
        }
        // The smallest cap the owner's policy takes (64 MiB) stays a cap, never rounded to nothing.
        let mut policy = JobsPolicy {
            on: true,
            ..Default::default()
        };
        policy.memory[0] = Some((64 << 20) + 12_345);
        let machine = agora_platform::MachineStats {
            cpu_count: 8,
            cpu_busy_ticks: 0,
            cpu_total_ticks: 0,
            memory_total_bytes: 8 << 30,
            memory_available_bytes: 4 << 30,
        };
        assert_eq!(
            config(&policy, &machine, true, "/d".into()).caps.build,
            Some(64 << 20)
        );
    }

    /// Where this machine has a user manager, the probe reads its cap back; its scope is never left behind.
    #[test]
    fn the_probe_reads_its_cap_back_where_scopes_are_offered() {
        if !agora_platform::JOB_SCOPES_SUPPORTED {
            assert_eq!(can_cap(), agora_platform::TREE_CAPS_MEMORY);
            return;
        }
        agora_platform::prepare_own_scopes();
        let until = Instant::now() + Duration::from_secs(10);
        while agora_platform::in_job_scope(vec!["/bin/sh".into()], "agora-job-x", None)
            .1
            .is_none()
            && Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        if agora_platform::in_job_scope(vec!["/bin/sh".into()], "agora-job-x", None)
            .1
            .is_none()
        {
            return;
        }
        assert!(can_cap());
    }
}
